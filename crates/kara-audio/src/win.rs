//! WASAPI beyond cpal: `IAudioClient3` shared streams with the driver's shortest period, and
//! exclusive mode. Each stream runs an event loop on its own thread with "Pro Audio" priority.

use crate::device::{Fault, OutputRequest, StreamInfo, StreamMode, Taps};
use crate::render::{DeviceMix, RenderCore};
use crate::shared::Shared;
use crate::{Error, Result, SAMPLE_RATE};
use crossbeam_channel::{Sender, bounded};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::thread::JoinHandle;
use wasapi::{
    AudioClient, Device, DeviceEnumerator, Direction, SampleType, ShareMode, StreamMode as WMode,
    TimingMode, WaveFormat,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, GetCurrentThread,
    SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::core::w;

pub(crate) struct Stream {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// For the thread that prepares stems: urgent, but below the callbacks.
pub(crate) fn raise_priority() {
    // SAFETY: affects only the calling thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

fn pro_audio<T>(f: impl FnOnce() -> T) -> T {
    let mut index = 0;
    // SAFETY: registers only the calling thread and reverts on the same thread below.
    let h = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index) };
    if h.is_err() {
        // SAFETY: affects only the calling thread.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
    }
    let r = f();
    if let Ok(h) = h {
        // SAFETY: `h` came from the call above.
        let _ = unsafe { AvRevertMmThreadCharacteristics(h) };
    }
    r
}

/// Performance counter in 100 ns units, the clock of WASAPI timestamps.
fn qpc_hns() -> u64 {
    let (mut c, mut f) = (0i64, 1i64);
    // SAFETY: both pointers are valid for the duration of the calls.
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (c as u128 * 10_000_000 / f.max(1) as u128) as u64
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error::DeviceUnavailable(e.to_string())
}

fn device(id: &str) -> Result<Device> {
    let raw = id.strip_prefix("wasapi:").unwrap_or(id);
    let _ = wasapi::initialize_mta().ok();
    DeviceEnumerator::new()
        .map_err(fail)?
        .get_device(raw)
        .map_err(|e| Error::DeviceNotFound(format!("{id}: {e}")))
}

#[derive(Clone, Copy)]
enum Pcm {
    F32,
    I16,
    I24,
    I32,
}
impl Pcm {
    fn of(f: &WaveFormat) -> Result<Self> {
        Ok(match (f.get_subformat().map_err(fail)?, f.get_bitspersample()) {
            (SampleType::Float, 32) => Self::F32,
            (SampleType::Int, 16) => Self::I16,
            (SampleType::Int, 24) => Self::I24,
            (SampleType::Int, 32) => Self::I32,
            (t, b) => return Err(fail(format!("unsupported format {t:?} {b}"))),
        })
    }
    fn bytes(self) -> usize {
        match self {
            Self::I16 => 2,
            Self::I24 => 3,
            _ => 4,
        }
    }
    #[inline]
    fn put(self, v: f32, out: &mut [u8]) {
        match self {
            Self::F32 => out.copy_from_slice(&v.to_le_bytes()),
            Self::I16 => out.copy_from_slice(&((v * 32767.0).round() as i16).to_le_bytes()),
            Self::I24 => {
                out.copy_from_slice(&((v.clamp(-1.0, 1.0) * 8_388_607.0) as i32).to_le_bytes()[..3])
            }
            // Also right for 24 valid bits, which sit at the top.
            Self::I32 => out.copy_from_slice(&((v as f64 * 2_147_483_647.0) as i32).to_le_bytes()),
        }
    }
    #[inline]
    fn get(self, b: &[u8]) -> f32 {
        match self {
            Self::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            Self::I16 => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
            Self::I24 => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
            Self::I32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
        }
    }
}

struct Client {
    client: AudioClient,
    pcm: Pcm,
    rate: u32,
    channels: usize,
    period: u32,
    buffer: u32,
    mode: StreamMode,
}

fn low_latency(dev: &Device, want: Option<u32>) -> Result<Client> {
    let mut client = dev.get_iaudioclient().map_err(fail)?;
    let f = client.get_mixformat().map_err(fail)?;
    let pcm = Pcm::of(&f)?;
    let p = client.get_shared_mode_engine_period(&f).map_err(fail)?;
    let step = p.fundamental.max(1);
    let period =
        want.map_or(p.min, |w| w.clamp(p.min, p.max).div_ceil(step) * step).clamp(p.min, p.max);
    client.initialize_shared_audio_stream(&f, TimingMode::Events, period).map_err(fail)?;
    let buffer = client.get_buffer_size().map_err(fail)?;
    let mode = if period < p.default { StreamMode::LowLatency } else { StreamMode::Shared };
    Ok(Client {
        client,
        pcm,
        rate: f.get_samplespersec(),
        channels: f.get_nchannels() as usize,
        period,
        buffer,
        mode,
    })
}

fn exclusive(dev: &Device, want: Option<u32>) -> Result<Client> {
    let probe = dev.get_iaudioclient().map_err(fail)?;
    let native = dev.get_device_format().or_else(|_| probe.get_mixformat()).map_err(fail)?;
    let mut format = None;
    'search: for rate in [SAMPLE_RATE, native.get_samplespersec()] {
        for ch in [2, native.get_nchannels() as usize] {
            for (store, valid, t) in [
                (32, 32, SampleType::Int),
                (32, 24, SampleType::Int),
                (24, 24, SampleType::Int),
                (32, 32, SampleType::Float),
                (16, 16, SampleType::Int),
            ] {
                let f = WaveFormat::new(store, valid, t, rate as usize, ch, None);
                if let Ok(f) = probe.is_supported_exclusive_with_quirks(&f) {
                    format = Some(f);
                    break 'search;
                }
            }
        }
    }
    let f = format.ok_or_else(|| fail("no exclusive format accepted"))?;
    let rate = f.get_samplespersec();
    let (_, min) = probe.get_device_period().map_err(fail)?;
    // Shorter than 3 ms is more likely to crackle than to be noticed.
    let mut period =
        want.map_or(30_000, |w| w as i64 * 10_000_000 / rate as i64).clamp(min, 5_000_000);
    for attempt in 0..2 {
        let mut client = dev.get_iaudioclient().map_err(fail)?;
        let r = client.initialize_client(
            &f,
            Direction::Render,
            WMode::EventsExclusive { period_hns: period },
            None,
        );
        match r {
            Ok(()) => {
                let buffer = client.get_buffer_size().map_err(fail)?;
                return Ok(Client {
                    client,
                    pcm: Pcm::of(&f)?,
                    rate,
                    channels: f.get_nchannels() as usize,
                    period: buffer,
                    buffer,
                    mode: StreamMode::Exclusive,
                });
            }
            Err(e) => {
                // AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED: the driver now knows the size it wants.
                match client.get_buffer_size() {
                    Ok(n) if attempt == 0 && n > 0 => {
                        period = (n as i64 * 10_000_000 + rate as i64 / 2) / rate as i64
                    }
                    _ => return Err(fail(e)),
                }
            }
        }
    }
    Err(fail("driver rejects its own buffer size"))
}

type Opened<T> = std::result::Result<(StreamInfo, Stream), (Error, Option<T>)>;

pub(crate) fn open_output(
    req: &OutputRequest,
    core: Box<RenderCore>,
    home: &Sender<Box<RenderCore>>,
    shared: &Arc<Shared>,
    fault: Fault,
) -> Opened<Box<RenderCore>> {
    let (id, want_exclusive, want) = (req.id.to_owned(), req.exclusive, req.buffer_frames);
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready) = bounded(1);
    let (halt, home, shared) = (stop.clone(), home.clone(), shared.clone());
    // COM objects stay on the thread that uses them.
    let run = move || {
        let setup = || -> Result<(Client, String)> {
            let dev = device(&id)?;
            let c = if want_exclusive {
                exclusive(&dev, want).or_else(|e| {
                    tracing::warn!("exclusive mode refused ({e}), sharing the device");
                    low_latency(&dev, want)
                })?
            } else {
                low_latency(&dev, want)?
            };
            Ok((c, dev.get_friendlyname().unwrap_or_default()))
        };
        let (c, name) = match setup() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready_tx.send(Err((e, Some(core))));
                return;
            }
        };
        let info = StreamInfo {
            device_id: id,
            name,
            sample_rate: c.rate,
            channels: c.channels as u16,
            period_frames: Some(c.period),
            mode: c.mode,
        };
        let mut mix = DeviceMix::new(core, home, c.rate);
        let started = std::cell::Cell::new(false);
        let r = pro_audio(|| {
            render_loop(&c, &mut mix, &halt, &shared, || {
                started.set(true);
                let _ = ready_tx.send(Ok(info.clone()));
            })
        });
        let _ = c.client.stop_stream();
        if let Err(e) = r {
            if started.get() {
                drop(mix); // core first, so the engine can reopen at once
                fault.report(e);
            } else {
                let _ = ready_tx.send(Err((e, mix.into_core())));
            }
        }
    };
    let thread = match std::thread::Builder::new().name("kara-out".into()).spawn(run) {
        Ok(t) => t,
        Err(e) => return Err((fail(e), None)),
    };
    match ready.recv() {
        Ok(Ok(info)) => Ok((info, Stream { stop, thread: Some(thread) })),
        Ok(Err(e)) => Err(e),
        Err(_) => Err((Error::Stopped, None)),
    }
}

fn render_loop(
    c: &Client,
    mix: &mut DeviceMix,
    stop: &AtomicBool,
    shared: &Shared,
    on_start: impl FnOnce(),
) -> Result<()> {
    let event = c.client.set_get_eventhandle().map_err(fail)?;
    let render = c.client.get_audiorenderclient().map_err(fail)?;
    let clock = c.client.get_audioclock().map_err(fail)?;
    let freq = clock.get_frequency().map_err(fail)?.max(1) as f64;
    let frame = c.channels * c.pcm.bytes();
    let mut bytes = vec![0u8; c.buffer as usize * frame];
    let exclusive = c.mode == StreamMode::Exclusive;
    // Two periods in flight are enough; a full shared buffer would only add delay.
    let depth = if exclusive { c.buffer } else { (c.period * 2).min(c.buffer) };
    render.write_to_device(&bytes[..depth as usize * frame], None).map_err(fail)?;
    let mut written = depth as u64;
    let hardware = c.client.get_stream_latency().unwrap_or(0) as f64 / 10_000.0;
    c.client.start_stream().map_err(fail)?;
    on_start();
    let mut missed = 0;
    while !stop.load(Acquire) {
        if event.wait_for_event(200).is_err() {
            missed += 1;
            if missed > 5 {
                return Err(fail("device stopped responding"));
            }
            // Asks the device, so that an unplugged one is noticed at once.
            c.client.get_current_padding().map_err(fail)?;
            continue;
        }
        missed = 0;
        let n = if exclusive {
            c.buffer
        } else {
            let queued = c.client.get_current_padding().map_err(fail)?;
            if queued == 0 && shared.playing.load(Relaxed) {
                shared.underruns.fetch_add(1, Relaxed);
            }
            depth.saturating_sub(queued)
        } as usize;
        if n == 0 {
            continue;
        }
        // Frames written but not yet played, by the device's own clock.
        let latency = match clock.get_position() {
            Ok((pos, at)) => {
                let since = qpc_hns().saturating_sub(at) as f64 / 10_000.0;
                (written as f64 / c.rate as f64 - pos as f64 / freq) * 1000.0 - since
            }
            Err(_) => depth as f64 * 1000.0 / c.rate as f64 + hardware,
        };
        let (pcm, w) = (c.pcm, c.pcm.bytes());
        let out = &mut bytes[..n * frame];
        mix.render(n, latency as f32, |i, l, r| {
            let f = &mut out[i * frame..(i + 1) * frame];
            if f.len() == w {
                pcm.put((l + r) * 0.5, f);
            } else {
                // Other channels stay at the zeros they were created with.
                pcm.put(l, &mut f[..w]);
                pcm.put(r, &mut f[w..2 * w]);
            }
        });
        render.write_to_device(out, None).map_err(fail)?;
        written += n as u64;
    }
    Ok(())
}

pub(crate) fn open_input(
    id: &str,
    want: Option<u32>,
    rate: u32,
    taps: Taps,
    fault: Fault,
) -> Opened<Taps> {
    let id = id.to_owned();
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready) = bounded(1);
    let halt = stop.clone();
    let run = move || {
        let mut taps = taps;
        let setup = || -> Result<(Client, String)> {
            let dev = device(&id)?;
            let c = low_latency(&dev, want)?;
            if c.rate != rate {
                return Err(fail("sample rate changed"));
            }
            if let Some((ch, _)) = taps.iter().find(|t| t.0 as usize >= c.channels) {
                return Err(Error::Invalid(format!(
                    "channel {} of a {}-channel device",
                    ch + 1,
                    c.channels
                )));
            }
            Ok((c, dev.get_friendlyname().unwrap_or_default()))
        };
        let (c, name) = match setup() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready_tx.send(Err((e, Some(taps))));
                return;
            }
        };
        let info = StreamInfo {
            device_id: id,
            name,
            sample_rate: c.rate,
            channels: c.channels as u16,
            period_frames: Some(c.period),
            mode: c.mode,
        };
        let started = std::cell::Cell::new(false);
        let r = pro_audio(|| {
            capture_loop(&c, &mut taps, &halt, || {
                started.set(true);
                let _ = ready_tx.send(Ok(info.clone()));
            })
        });
        let _ = c.client.stop_stream();
        if let Err(e) = r {
            if started.get() {
                fault.report(e);
            } else {
                let _ = ready_tx.send(Err((e, Some(taps))));
            }
        }
    };
    let thread = match std::thread::Builder::new().name("kara-in".into()).spawn(run) {
        Ok(t) => t,
        Err(e) => return Err((fail(e), None)),
    };
    match ready.recv() {
        Ok(Ok(info)) => Ok((info, Stream { stop, thread: Some(thread) })),
        Ok(Err(e)) => Err(e),
        Err(_) => Err((Error::Stopped, None)),
    }
}

fn capture_loop(
    c: &Client,
    taps: &mut Taps,
    stop: &AtomicBool,
    on_start: impl FnOnce(),
) -> Result<()> {
    let event = c.client.set_get_eventhandle().map_err(fail)?;
    let capture = c.client.get_audiocaptureclient().map_err(fail)?;
    debug_assert!(c.client.get_sharemode() == Some(ShareMode::Shared));
    let w = c.pcm.bytes();
    let frame = c.channels * w;
    let mut bytes = vec![0u8; c.buffer as usize * frame];
    c.client.start_stream().map_err(fail)?;
    on_start();
    while !stop.load(Acquire) {
        if event.wait_for_event(200).is_err() {
            c.client.get_current_padding().map_err(fail)?;
            continue;
        }
        while capture.get_next_packet_size().map_err(fail)?.unwrap_or(0) > 0 {
            let (n, info) = capture.read_from_device(&mut bytes).map_err(fail)?;
            let n = n as usize;
            let length = n as f32 * 1000.0 / c.rate as f32;
            let age = if info.flags.timestamp_error {
                0.0
            } else {
                qpc_hns().saturating_sub(info.timestamp) as f32 / 10_000.0 - length
            };
            for (ch, tx) in taps.iter_mut() {
                let at = *ch as usize * w;
                tx.push_now(
                    bytes[..n * frame].chunks_exact(frame).map(|f| c.pcm.get(&f[at..at + w])),
                    age,
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_formats_survive_a_round_trip() {
        for (p, tolerance) in
            [(Pcm::F32, 0.0), (Pcm::I16, 7e-5), (Pcm::I24, 3e-7), (Pcm::I32, 1e-7)]
        {
            for v in [0.0, 0.5, -0.5, 0.97, -0.97] {
                let mut b = [0u8; 4];
                p.put(v, &mut b[..p.bytes()]);
                assert!((p.get(&b[..p.bytes()]) - v).abs() <= tolerance, "{v}");
            }
        }
    }
}
