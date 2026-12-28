//! Finding and opening devices. cpal everywhere; on Windows `win.rs` goes first for shorter
//! buffers.

use crate::mic::MicTx;
use crate::render::{DeviceMix, RenderCore};
use crate::shared::Shared;
use crate::{Error, Result, SAMPLE_RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, DeviceType, ErrorKind, FromSample, I24, Sample, SampleFormat, SizedSample,
    StreamConfig,
};
use crossbeam_channel::Sender;
use kara_core::AudioDevice;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;

const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// ALSA lists a dozen names for each card, most of them converters or parts of a surround set. The
/// system mixer and the cards themselves are enough. The other names still open when they are in
/// the settings.
fn worth_listing(id: &str) -> bool {
    id.strip_prefix("alsa:").is_none_or(|pcm| pcm == "default" || pcm.starts_with("hw:"))
}

/// The playback and capture devices of every driver type. A device that does both is listed twice.
pub fn list_devices() -> Vec<AudioDevice> {
    let mut out = vec![];
    for host_id in cpal::available_hosts() {
        let Ok(host) = cpal::host_from_id(host_id) else { continue };
        let main = host_id == cpal::default_host().id();
        let defaults = [host.default_output_device(), host.default_input_device()]
            .map(|d| d.and_then(|d| d.id().ok()));
        let Ok(devices) = host.devices() else { continue };
        for d in devices {
            let (Ok(id), Ok(desc)) = (d.id(), d.description()) else { continue };
            if !worth_listing(&id.to_string()) {
                continue;
            }
            for input in [false, true] {
                // WASAPI can also capture what a playback device plays; that is not a microphone.
                if if input { !desc.supports_input() } else { !desc.supports_output() } {
                    continue;
                }
                let ranges: Vec<_> = if input {
                    d.supported_input_configs().map(|c| c.collect()).unwrap_or_default()
                } else {
                    d.supported_output_configs().map(|c| c.collect()).unwrap_or_default()
                };
                let mut channels = ranges
                    .iter()
                    .map(|r: &cpal::SupportedStreamConfigRange| r.channels())
                    .max()
                    .unwrap_or(0);
                // The ALSA mixer claims 64 channels, but streams are opened with the default
                // configuration.
                if cfg!(target_os = "linux")
                    && let Ok(c) =
                        if input { d.default_input_config() } else { d.default_output_config() }
                {
                    channels = channels.min(c.channels());
                }
                if channels == 0 {
                    continue;
                }
                out.push(AudioDevice {
                    id: id.to_string(),
                    name: desc.name().to_owned(),
                    input,
                    channels,
                    sample_rates: RATES
                        .into_iter()
                        .filter(|r| {
                            ranges
                                .iter()
                                .any(|x| (x.min_sample_rate()..=x.max_sample_rate()).contains(r))
                        })
                        .collect(),
                    host: host_id.name().to_owned(),
                    is_default: main && defaults[input as usize].as_ref() == Some(&id),
                });
            }
        }
    }
    out
}

fn default_id(input: bool) -> Option<String> {
    let host = cpal::default_host();
    let d = if input { host.default_input_device() } else { host.default_output_device() }?;
    d.id().ok().map(|i| i.to_string())
}

fn find(id: &str) -> Result<cpal::Device> {
    let missing = || Error::DeviceNotFound(id.into());
    let parsed: cpal::DeviceId = id.parse().map_err(|_| missing())?;
    cpal::host_from_id(parsed.host())
        .map_err(|_| missing())?
        .device_by_id(&parsed)
        .ok_or_else(missing)
}

fn exists(id: &str, input: bool) -> bool {
    find(id).is_ok_and(|d| if input { d.supports_input() } else { d.supports_output() })
}

fn headphones(id: &str) -> bool {
    let Some(d) = find(id).ok().and_then(|d| d.description().ok()) else { return false };
    matches!(
        d.device_type(),
        DeviceType::Headphones
            | DeviceType::Headset
            | DeviceType::Earpiece
            | DeviceType::HearingAid
    ) || named_headphones(d.name())
}
/// Many drivers only say so in the name.
fn named_headphones(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "headphone",
        "headset",
        "earphone",
        "earbud",
        "airpods",
        "耳機",
        "耳麥",
        "耳机",
        "耳麦",
        "ヘッドホン",
        "ヘッドフォン",
        "ヘッドセット",
        "イヤホン",
        "이어폰",
        "헤드폰",
        "헤드셋",
    ]
    .iter()
    .any(|w| name.contains(w))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamMode {
    /// Through the system mixer at its normal period.
    Shared,
    /// Through the system mixer with the shortest period the driver offers.
    LowLatency,
    /// Sole owner of the device.
    Exclusive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    pub device_id: String,
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Frames per callback, if known.
    pub period_frames: Option<u32>,
    pub mode: StreamMode,
}

/// Reported by a stream that has stopped working.
#[derive(Debug)]
pub(crate) struct Lost {
    pub token: u64,
    pub reason: String,
}

pub(crate) struct Fault {
    pub tx: Sender<Lost>,
    pub token: u64,
}
impl Fault {
    pub fn report(&self, reason: impl ToString) {
        let _ = self.tx.send(Lost { token: self.token, reason: reason.to_string() });
    }
}

pub(crate) enum Handle {
    Cpal(#[allow(dead_code)] cpal::Stream),
    #[cfg(windows)]
    Win(#[allow(dead_code)] crate::win::Stream),
    #[cfg(test)]
    Fake(#[allow(dead_code)] Box<dyn std::any::Any + Send>),
}

pub(crate) struct Open {
    pub info: StreamInfo,
    pub token: u64,
    pub _handle: Handle,
}

pub(crate) struct OutputRequest<'a> {
    pub id: &'a str,
    /// Only WASAPI can take a device for itself.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub exclusive: bool,
    pub buffer_frames: Option<u32>,
}

/// One microphone's place in a capture stream.
pub(crate) type Taps = Vec<(u16, MicTx)>;

fn map(e: cpal::Error) -> Error {
    match e.kind() {
        ErrorKind::DeviceNotAvailable => Error::DeviceNotFound(e.to_string()),
        _ => Error::DeviceUnavailable(e.to_string()),
    }
}

fn on_error(fault: Fault, shared: Arc<Shared>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |e| match e.kind() {
        ErrorKind::Xrun => {
            shared.underruns.fetch_add(1, Relaxed);
        }
        ErrorKind::RealtimeDenied => tracing::warn!("{e}"),
        _ => fault.report(e),
    }
}

macro_rules! by_format {
    ($format:expr, $run:ident) => {
        match $format {
            SampleFormat::F32 => $run!(f32),
            SampleFormat::F64 => $run!(f64),
            SampleFormat::I16 => $run!(i16),
            SampleFormat::I24 => $run!(I24),
            SampleFormat::I32 => $run!(i32),
            SampleFormat::U16 => $run!(u16),
            SampleFormat::U8 => $run!(u8),
            SampleFormat::I8 => $run!(i8),
            other => Err(Error::DeviceUnavailable(format!("unsupported sample format {other}"))),
        }
    };
}

/// Prefers our own rate; otherwise whatever the device runs at.
fn pick(
    ranges: Vec<cpal::SupportedStreamConfigRange>,
    default: cpal::SupportedStreamConfig,
    low_latency_host: bool,
) -> cpal::SupportedStreamConfig {
    let same = |r: &&cpal::SupportedStreamConfigRange| {
        r.channels() == default.channels() && r.sample_format() == default.sample_format()
    };
    // On WASAPI the system converts capture only at the mix rate, and any rate on playback.
    if low_latency_host || default.sample_rate() == SAMPLE_RATE {
        return default;
    }
    ranges
        .iter()
        .find(|r| same(r) && r.contains_rate(SAMPLE_RATE))
        .map_or(default, |r| r.with_sample_rate(SAMPLE_RATE))
}

fn buffer(want: Option<u32>, range: &cpal::SupportedBufferSize) -> BufferSize {
    match (want, range) {
        (Some(n), cpal::SupportedBufferSize::Range { min, max }) => {
            BufferSize::Fixed(n.clamp(*min, *max))
        }
        (None, cpal::SupportedBufferSize::Range { min, max }) if cfg!(not(windows)) => {
            BufferSize::Fixed(256.clamp(*min, *max))
        }
        _ => BufferSize::Default,
    }
}

/// What the engine needs from the outside world. Tests put simulated devices here.
pub(crate) trait Backend: Send {
    fn default_id(&self, input: bool) -> Option<String>;
    fn exists(&self, id: &str, input: bool) -> bool;
    fn input_rate(&self, id: &str) -> Result<u32>;
    /// Whether this playback device is worn on the head and so cannot cause feedback.
    fn headphones(&self, id: &str) -> bool;
    /// On failure the core still comes back through `home`.
    fn open_output(
        &self,
        req: &OutputRequest,
        core: Box<RenderCore>,
        home: Sender<Box<RenderCore>>,
        shared: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open>;
    fn open_input(
        &self,
        id: &str,
        buffer_frames: Option<u32>,
        rate: u32,
        taps: Taps,
        shared: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open>;
}
pub(crate) struct Hardware;
impl Backend for Hardware {
    fn default_id(&self, input: bool) -> Option<String> {
        default_id(input)
    }
    fn exists(&self, id: &str, input: bool) -> bool {
        exists(id, input)
    }
    fn input_rate(&self, id: &str) -> Result<u32> {
        input_rate(id)
    }
    fn headphones(&self, id: &str) -> bool {
        headphones(id)
    }
    fn open_output(
        &self,
        req: &OutputRequest,
        core: Box<RenderCore>,
        home: Sender<Box<RenderCore>>,
        shared: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open> {
        open_output(req, core, home, shared, fault)
    }
    fn open_input(
        &self,
        id: &str,
        buffer_frames: Option<u32>,
        rate: u32,
        taps: Taps,
        shared: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open> {
        open_input(id, buffer_frames, rate, taps, shared, fault)
    }
}

fn open_output(
    req: &OutputRequest,
    core: Box<RenderCore>,
    home: Sender<Box<RenderCore>>,
    shared: &Arc<Shared>,
    fault: Fault,
) -> Result<Open> {
    let token = fault.token;
    #[cfg(windows)]
    let core = if req.id.starts_with("wasapi:") {
        match crate::win::open_output(
            req,
            core,
            &home,
            shared,
            Fault { tx: fault.tx.clone(), token },
        ) {
            Ok((info, s)) => return Ok(Open { info, token, _handle: Handle::Win(s) }),
            Err((e, core)) => {
                tracing::info!("low-latency playback not available, using the normal path: {e}");
                // The attempt may have started a thread that still holds the core.
                match core {
                    Some(c) => c,
                    None => return Err(e),
                }
            }
        }
    } else {
        core
    };
    // From here on every early return drops the mixer, which sends the core home.
    let mut mix = Some(DeviceMix::new(core, home, SAMPLE_RATE));
    let device = find(req.id)?;
    let default = device.default_output_config().map_err(map)?;
    let ranges = device.supported_output_configs().map(|c| c.collect()).unwrap_or_default();
    let config = pick(ranges, default, false);
    let (rate, ch) = (config.sample_rate(), config.channels() as usize);
    if rate != SAMPLE_RATE
        && let Some(m) = mix.take()
    {
        mix = Some(m.at_rate(rate));
    }
    let Some(mut mix) = mix else { return Err(Error::Stopped) };
    let stream_config = StreamConfig {
        channels: config.channels(),
        sample_rate: rate,
        buffer_size: buffer(req.buffer_frames, config.buffer_size()),
    };
    let shared = shared.clone();
    macro_rules! run {
        ($t:ty) => {{
            fn write<T: SizedSample + FromSample<f32>>(
                mix: &mut DeviceMix,
                data: &mut [T],
                ch: usize,
                latency: f32,
            ) {
                mix.render(data.len() / ch, latency, |i, l, r| {
                    let f = &mut data[i * ch..(i + 1) * ch];
                    match f {
                        [m] => *m = T::from_sample((l + r) * 0.5),
                        [a, b, rest @ ..] => {
                            (*a, *b) = (T::from_sample(l), T::from_sample(r));
                            rest.fill(T::EQUILIBRIUM);
                        }
                        [] => {}
                    }
                });
            }
            device
                .build_output_stream::<$t, _, _>(
                    stream_config,
                    move |data, info| {
                        let t = info.timestamp();
                        let latency =
                            t.playback.saturating_duration_since(t.callback).as_secs_f32() * 1000.0;
                        write(&mut mix, data, ch, latency)
                    },
                    on_error(fault, shared),
                    None,
                )
                .map_err(map)
        }};
    }
    let stream = by_format!(config.sample_format(), run)?;
    stream.play().map_err(map)?;
    let info = StreamInfo {
        device_id: req.id.into(),
        name: device.description().map(|d| d.name().to_owned()).unwrap_or_default(),
        sample_rate: rate,
        channels: ch as u16,
        period_frames: stream.buffer_size().ok(),
        mode: StreamMode::Shared,
    };
    Ok(Open { info, token, _handle: Handle::Cpal(stream) })
}

/// The rate a capture stream will run at, needed to build the resamplers before opening it.
fn input_rate(id: &str) -> Result<u32> {
    let d = find(id)?;
    let default = d.default_input_config().map_err(map)?;
    let ranges = d.supported_input_configs().map(|c| c.collect()).unwrap_or_default();
    Ok(pick(ranges, default, cfg!(windows) && id.starts_with("wasapi:")).sample_rate())
}

fn open_input(
    id: &str,
    buffer_frames: Option<u32>,
    rate: u32,
    taps: Taps,
    shared: &Arc<Shared>,
    fault: Fault,
) -> Result<Open> {
    let token = fault.token;
    #[cfg(windows)]
    let taps = if id.starts_with("wasapi:") {
        match crate::win::open_input(
            id,
            buffer_frames,
            rate,
            taps,
            Fault { tx: fault.tx.clone(), token },
        ) {
            Ok((info, s)) => return Ok(Open { info, token, _handle: Handle::Win(s) }),
            Err((e, taps)) => {
                tracing::info!("low-latency capture not available, using the normal path: {e}");
                match taps {
                    Some(t) => t,
                    None => return Err(e),
                }
            }
        }
    } else {
        taps
    };
    let mut taps = taps;
    let device = find(id)?;
    let default = device.default_input_config().map_err(map)?;
    let ranges: Vec<_> = device.supported_input_configs().map(|c| c.collect()).unwrap_or_default();
    let config = if default.sample_rate() == rate {
        default
    } else {
        ranges
            .iter()
            .find(|r| r.contains_rate(rate) && r.channels() == default.channels())
            .map(|r| r.with_sample_rate(rate))
            .ok_or_else(|| Error::DeviceUnavailable("sample rate changed".into()))?
    };
    let ch = config.channels() as usize;
    if let Some((c, _)) = taps.iter().find(|t| t.0 as usize >= ch) {
        return Err(Error::Invalid(format!("channel {} of a {ch}-channel device", c + 1)));
    }
    let stream_config = StreamConfig {
        channels: config.channels(),
        sample_rate: rate,
        buffer_size: buffer(buffer_frames, config.buffer_size()),
    };
    let shared = shared.clone();
    macro_rules! run {
        ($t:ty) => {
            device
                .build_input_stream::<$t, _, _>(
                    stream_config,
                    move |data, info| {
                        let t = info.timestamp();
                        // `capture` is the first frame of the buffer; the link wants the newest.
                        let first =
                            t.callback.saturating_duration_since(t.capture).as_secs_f32() * 1000.0;
                        let age = first - (data.len() / ch) as f32 * 1000.0 / rate as f32;
                        for (c, tx) in &mut taps {
                            tx.push_now(
                                data.chunks_exact(ch).map(|f| f32::from_sample(f[*c as usize])),
                                age,
                            );
                        }
                    },
                    on_error(fault, shared),
                    None,
                )
                .map_err(map)
        };
    }
    let stream = by_format!(config.sample_format(), run)?;
    stream.play().map_err(map)?;
    let info = StreamInfo {
        device_id: id.into(),
        name: device.description().map(|d| d.name().to_owned()).unwrap_or_default(),
        sample_rate: rate,
        channels: ch as u16,
        period_frames: stream.buffer_size().ok(),
        mode: StreamMode::Shared,
    };
    Ok(Open { info, token, _handle: Handle::Cpal(stream) })
}

#[cfg(test)]
mod tests {
    use super::{named_headphones, worth_listing};

    #[test]
    fn alsa_converters_are_not_listed() {
        for id in [
            "alsa:default",
            "alsa:hw:CARD=1,DEV=0",
            "wasapi:{0.0.0.00000000}.{abc}",
            "coreaudio:BuiltInSpeakerDevice",
        ] {
            assert!(worth_listing(id), "{id}");
        }
        for id in [
            "alsa:null",
            "alsa:jack",
            "alsa:pulse",
            "alsa:plughw:CARD=1,DEV=0",
            "alsa:sysdefault:CARD=PCH",
            "alsa:hdmi:CARD=NVidia,DEV=0",
        ] {
            assert!(!worth_listing(id), "{id}");
        }
    }

    #[test]
    fn headphones_are_recognised_by_name() {
        for n in [
            "耳機 (WH-1000XM5)",
            "Headset Earphone (HyperX)",
            "AirPods Pro",
            "ヘッドホン (Realtek)",
            "헤드폰",
        ] {
            assert!(named_headphones(n), "{n}");
        }
        for n in ["喇叭 (Realtek(R) Audio)", "Speakers (USB Audio CODEC)", "LG TV", "Line Out", ""]
        {
            assert!(!named_headphones(n), "{n}");
        }
    }
}
