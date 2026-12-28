//! The real-time side: mixes prepared stems, microphones, reverb and test signal.
//!
//! No allocation, locks, files or logging in here. Buffers are allocated in `new`, microphone sets
//! arrive and leave through rings, everything else is atomics.

use crate::deck::{BLOCK, Block};
use crate::external::NetRx;
use crate::mic::MicRx;
use crate::shared::{GUARD_AUTO, GUARD_ON, MONITOR_FULL, MONITOR_OFF, Shared, now_ns};
use crate::{MAX_MICS, QUANTUM, SAMPLE_RATE};
use kara_core::VoiceFx;
use kara_dsp::voice::{GuardState, Limiter, Smooth, VoiceChain, VoiceGuide, db_to_gain};
use rtrb::{Consumer, Producer};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};
use std::sync::Arc;
use std::sync::atomic::Ordering::*;

/// A slice of everything the callback did, for the analysis thread. Microphone and music samples
/// with the same index were handled at the same instant.
#[derive(Clone)]
pub struct Tap {
    pub playing: bool,
    pub song: u32,
    /// Changes on every seek or restart.
    pub generation: u32,
    /// Song position of the first music frame.
    pub pos_ms: f64,
    pub rate: f32,
    /// Playback transposition in semitones.
    pub key: f32,
    /// Grows whenever a microphone comes or goes.
    pub mic_epoch: u32,
    /// Which microphone is in each place of `mics`, 0 for none. Stays the same when it reconnects.
    pub keys: [u32; MAX_MICS],
    /// How long ago the music was rendered that the singer was hearing, in milliseconds.
    pub trips: [f32; MAX_MICS],
    /// What the feedback protection is doing.
    pub howl: [GuardState; MAX_MICS],
    /// As sent to the speakers, stereo.
    pub music: [f32; QUANTUM * 2],
    /// Audible part of the original lead vocal, mono.
    pub guide: [f32; QUANTUM],
    /// Frames of calibration signal in this quantum.
    pub test_frames: usize,
    pub mics: [[f32; QUANTUM]; MAX_MICS],
}

impl Tap {
    pub const SILENT: Self = Self {
        playing: false,
        song: 0,
        generation: 0,
        pos_ms: 0.0,
        rate: 1.0,
        key: 0.0,
        mic_epoch: 0,
        keys: [0; MAX_MICS],
        trips: [0.0; MAX_MICS],
        howl: [GuardState::NONE; MAX_MICS],
        music: [0.0; QUANTUM * 2],
        guide: [0.0; QUANTUM],
        test_frames: 0,
        mics: [[0.0; QUANTUM]; MAX_MICS],
    };
}

// There are eight at most, and they live in a box.
#[allow(clippy::large_enum_variant)]
pub enum MicSource {
    Device(MicRx),
    External(Box<NetRx>),
}
pub struct MicChannel {
    pub key: u32,
    pub rx: MicSource,
    pub chain: VoiceChain,
    pub gain: f32,
    /// Level in the speakers. Always 1 for microphones on this machine, whose monitoring is
    /// `MonitorMode`'s business.
    pub speaker: f32,
    trip: f32,
    smooth: Smooth,
    speaker_smooth: Smooth,
}
/// A nonsensical gain counts as none.
pub fn mic_gain(db: f32) -> f32 {
    db_to_gain(if db.is_finite() { db.clamp(-60.0, 40.0) } else { 0.0 })
}
impl MicChannel {
    pub fn new(key: u32, rx: MicSource, gain: f32, fx: &VoiceFx) -> Self {
        let mut chain = VoiceChain::new(SAMPLE_RATE as f32);
        chain.set_fx(fx);
        let speaker = matches!(rx, MicSource::Device(_)) as u8 as f32;
        // Microphones usually have consecutive keys, so their analyses fall into different blocks.
        chain.stagger(key as usize, MAX_MICS);
        // A phone fades in slowly, which leaves time to react should it start to howl.
        Self {
            key,
            rx,
            chain,
            gain,
            speaker,
            trip: 0.0,
            smooth: smooth(0.0, 10.0),
            speaker_smooth: smooth(speaker, 150.0),
        }
    }
    fn is_device(&self) -> bool {
        matches!(self.rx, MicSource::Device(_))
    }
}
/// Microphones of this machine first, then external ones.
pub struct MicSet {
    pub epoch: u32,
    /// Room for `MAX_MICS`, so that adding one in the callback does not allocate. Boxed, so that
    /// moving them is cheap.
    #[allow(clippy::vec_box)]
    pub channels: Vec<Box<MicChannel>>,
}
impl MicSet {
    pub fn new(epoch: u32, devices: impl IntoIterator<Item = MicChannel>) -> Self {
        let mut channels = Vec::with_capacity(MAX_MICS);
        channels.extend(devices.into_iter().take(MAX_MICS).map(Box::new));
        Self { epoch, channels }
    }
}

/// Sent to the callback, in order.
pub enum ToRender {
    /// Replaces the microphones of this machine. External ones stay.
    Mics(Box<MicSet>),
    Attach {
        epoch: u32,
        channel: Box<MicChannel>,
    },
    Detach {
        epoch: u32,
        key: u32,
    },
    Guide(Option<Arc<VoiceGuide>>),
    Fx {
        key: u32,
        fx: VoiceFx,
    },
    Gain {
        key: u32,
        gain: f32,
    },
    Speaker {
        key: u32,
        gain: f32,
    },
}
/// Sent back to be freed, which the callback must not do.
pub enum Trash {
    Mics(#[allow(dead_code)] Box<MicSet>),
    Mic(#[allow(dead_code)] Box<MicChannel>),
    Guide(#[allow(dead_code)] Arc<VoiceGuide>),
}

fn smooth(v: f32, ms: f32) -> Smooth {
    Smooth::new(v, ms, SAMPLE_RATE as f32)
}

pub struct RenderCore {
    shared: Arc<Shared>,
    blocks: Consumer<Block>,
    mics: Box<MicSet>,
    inbox: Consumer<ToRender>,
    trash: Producer<Trash>,
    guide: Option<Arc<VoiceGuide>>,
    test: Consumer<f32>,
    tap: Producer<Tap>,
    /// Read offset inside the front block.
    offset: usize,
    env: f32,
    gains: [Smooth; 3],
    master: Smooth,
    mic_gain: Smooth,
    monitor: Smooth,
    limiter: Limiter,
    pos_ms: f64,
    // Scratch
    work: Tap,
}

const FADE_STEP: f32 = 1.0 / 240.0; // 5 ms

impl RenderCore {
    pub fn new(
        shared: Arc<Shared>,
        blocks: Consumer<Block>,
        inbox: Consumer<ToRender>,
        trash: Producer<Trash>,
        test: Consumer<f32>,
        tap: Producer<Tap>,
    ) -> Self {
        Self {
            gains: std::array::from_fn(|i| smooth(shared.gain[i].get(), 12.0)),
            master: smooth(shared.master.get(), 12.0),
            mic_gain: smooth(shared.mic_gain.get(), 12.0),
            monitor: smooth(0.0, 12.0),
            shared,
            blocks,
            mics: Box::new(MicSet::new(0, [])),
            inbox,
            trash,
            guide: None,
            test,
            tap,
            offset: 0,
            env: 0.0,
            limiter: Limiter::new(SAMPLE_RATE as f32),
            pos_ms: 0.0,
            work: Tap::SILENT,
        }
    }

    /// Start of a device callback that will produce `frames` frames at 48 kHz.
    pub fn begin(&mut self, now: u64, frames: usize) {
        // The trash ring is longer than the incoming one, so there is always room.
        while let Ok(m) = self.inbox.pop() {
            match m {
                ToRender::Mics(mut new) => {
                    new.channels
                        .iter_mut()
                        .for_each(|c| drop(c.chain.set_guide(self.guide.clone())));
                    let first = self
                        .mics
                        .channels
                        .iter()
                        .position(|c| !c.is_device())
                        .unwrap_or(self.mics.channels.len());
                    for c in self.mics.channels.drain(first..) {
                        if new.channels.len() < MAX_MICS {
                            new.channels.push(c);
                        } else {
                            let _ = self.trash.push(Trash::Mic(c));
                        }
                    }
                    let _ = self.trash.push(Trash::Mics(std::mem::replace(&mut self.mics, new)));
                }
                ToRender::Attach { epoch, mut channel } => {
                    self.mics.epoch = epoch;
                    if self.mics.channels.len() < MAX_MICS {
                        drop(channel.chain.set_guide(self.guide.clone()));
                        self.mics.channels.push(channel);
                    } else {
                        let _ = self.trash.push(Trash::Mic(channel));
                    }
                }
                ToRender::Detach { epoch, key } => {
                    self.mics.epoch = epoch;
                    if let Some(i) =
                        self.mics.channels.iter().position(|c| c.key == key && !c.is_device())
                    {
                        let _ = self.trash.push(Trash::Mic(self.mics.channels.remove(i)));
                    }
                }
                ToRender::Guide(new) => {
                    // Clones are only counters; the last one goes to the trash.
                    self.mics
                        .channels
                        .iter_mut()
                        .for_each(|c| drop(c.chain.set_guide(new.clone())));
                    if let Some(old) = std::mem::replace(&mut self.guide, new) {
                        let _ = self.trash.push(Trash::Guide(old));
                    }
                }
                ToRender::Fx { key, fx } => self
                    .mics
                    .channels
                    .iter_mut()
                    .filter(|c| c.key == key)
                    .for_each(|c| c.chain.set_fx(&fx)),
                ToRender::Gain { key, gain } => self
                    .mics
                    .channels
                    .iter_mut()
                    .filter(|c| c.key == key)
                    .for_each(|c| c.gain = gain),
                ToRender::Speaker { key, gain } => self
                    .mics
                    .channels
                    .iter_mut()
                    .filter(|c| c.key == key && !c.is_device())
                    .for_each(|c| c.speaker = gain),
            }
        }
        let mut latency = None;
        for m in &mut self.mics.channels {
            if let MicSource::Device(rx) = &mut m.rx {
                let before = rx.resyncs;
                rx.begin(now, frames);
                latency = Some(rx.latency_ms().max(latency.unwrap_or(0.0)));
                if rx.resyncs != before {
                    self.shared.mic_resyncs.fetch_add(1, Relaxed);
                }
            }
        }
        // Without any, the last value still tells which part of a calibration was the microphone.
        if let Some(l) = latency {
            self.shared.mic_latency_ms.set(l);
        }
        let (all, playback) = (self.shared.round_trip_ms(), self.shared.playback_ms());
        for m in &mut self.mics.channels {
            m.trip = match &mut m.rx {
                MicSource::Device(_) => all,
                MicSource::External(rx) => {
                    rx.begin(now, frames);
                    playback + rx.latency_ms()
                }
            };
        }
    }

    /// Next stale-free block at the front of the ring.
    fn front(&mut self, generation: u32) -> bool {
        while let Ok(b) = self.blocks.peek() {
            if b.generation == generation {
                return true;
            }
            // Playing out a stale block is allowed only during its fade-out.
            if self.env > 0.0 {
                return true;
            }
            self.offset = 0;
            if let Ok(c) = self.blocks.read_chunk(1) {
                c.commit_all();
            }
        }
        false
    }

    fn music(&mut self, heard_at: u64) {
        let shared = &*self.shared.clone();
        let generation = shared.generation.load(Acquire);
        let want_play = shared.playing.load(Relaxed);
        let t = &mut self.work;
        t.music.fill(0.0);
        t.guide.fill(0.0);
        t.playing = false;
        t.key = shared.key.get();

        if !self.front(generation) {
            if self.env > 0.0 {
                self.env = 0.0;
                shared.underruns.fetch_add(1, Relaxed);
            }
            shared.clock.push(heard_at, self.pos_ms, 0.0);
            self.work.pos_ms = self.pos_ms;
            return;
        }
        let Ok(b) = self.blocks.peek() else { return };
        let fresh = b.generation == generation;
        let step_ms = b.rate as f64 * 1000.0 / SAMPLE_RATE as f64;
        self.pos_ms = b.pos_ms + self.offset as f64 * step_ms;
        let t = &mut self.work;
        t.pos_ms = self.pos_ms;
        // A new key is asked for a little before it is heard.
        (t.rate, t.key) = (b.rate, b.key);
        (t.song, t.generation) = (b.song, b.generation);
        if fresh {
            shared.head.write([
                generation as u64,
                (b.v + self.offset as f64 * b.rate as f64).to_bits(),
                self.pos_ms.to_bits(),
            ]);
            if b.end && shared.ended.load(Relaxed) != generation {
                shared.ended_at_ns.store(heard_at, Relaxed);
                shared.ended.store(generation, Release);
            }
        }
        let go = want_play && fresh && !b.end;
        if !go && self.env <= 0.0 {
            shared.clock.push(heard_at, self.pos_ms, 0.0);
            return;
        }
        shared.clock.push(heard_at, self.pos_ms, b.rate as f64);
        t.playing = true;

        let fill = shared.fill.get().clamp(0.0, 1.0);
        let mut target = [shared.gain[0].get(), shared.gain[1].get(), shared.gain[2].get()];
        target[1] += (shared.fill_level.get().max(target[1]) - target[1]) * fill;
        let up = if go { FADE_STEP } else { -FADE_STEP };
        for i in 0..QUANTUM {
            self.env = (self.env + up).clamp(0.0, 1.0);
            let k = (self.offset + i) * 2;
            let (mut l, mut r) = (0.0, 0.0);
            for (s, stem) in b.stems.iter().enumerate() {
                let g = self.gains[s].next(target[s]) * self.env;
                l += stem[k] * g;
                r += stem[k + 1] * g;
                if s == 1 {
                    t.guide[i] = (stem[k] + stem[k + 1]) * 0.5 * g;
                }
            }
            t.music[i * 2] = l;
            t.music[i * 2 + 1] = r;
        }
        self.offset += QUANTUM;
        if self.offset >= BLOCK {
            self.offset = 0;
            if let Ok(c) = self.blocks.read_chunk(1) {
                c.commit_all();
            }
        }
    }

    /// Renders one quantum of interleaved stereo. `heard_at` is when its first frame reaches the
    /// listener.
    pub fn quantum(&mut self, heard_at: u64, out: &mut [f32]) {
        self.music(heard_at);
        let shared = &*self.shared;
        let master = shared.master.get();
        for i in 0..QUANTUM {
            let g = self.master.next(master);
            self.work.music[i * 2] *= g;
            self.work.music[i * 2 + 1] *= g;
            self.work.guide[i] *= g;
        }
        out.copy_from_slice(&self.work.music);

        let mode = shared.monitor.load(Relaxed);
        let mic_gain = shared.mic_gain.get();
        self.work.mic_epoch = self.mics.epoch;
        let (mix0, mon0) = (self.mic_gain.v, self.monitor.v);
        for _ in 0..QUANTUM {
            self.mic_gain.next(mic_gain * self.master.v);
            self.monitor.next(if mode == MONITOR_OFF { 0.0 } else { 1.0 });
        }
        (self.work.keys, self.work.trips, self.work.howl) =
            ([0; MAX_MICS], [0.0; MAX_MICS], [GuardState::NONE; MAX_MICS]);
        let guard = shared.guard.load(Relaxed);
        let speakers = !shared.headphones.load(Relaxed);
        for (k, m) in self.mics.channels.iter_mut().enumerate().take(MAX_MICS) {
            let buf = &mut self.work.mics[k];
            match &mut m.rx {
                MicSource::Device(rx) => rx.pull(buf),
                MicSource::External(rx) => rx.pull(buf),
            }
            buf.iter_mut().for_each(|s| *s *= m.smooth.next(m.gain));
            (self.work.keys[k], self.work.trips[k]) = (m.key, m.trip);
            let speaker0 = m.speaker_smooth.v;
            for _ in 0..QUANTUM {
                m.speaker_smooth.next(m.speaker);
            }
            if (mode == MONITOR_OFF && self.monitor.v == 0.0)
                || (m.speaker == 0.0 && speaker0 < 1e-4)
            {
                continue;
            }
            // The microphone now delivers what was sung to the music heard one round trip ago.
            let sung = self
                .work
                .playing
                .then_some(self.work.pos_ms - m.trip as f64 * self.work.rate as f64);
            // Nobody else plays a phone's own voice, unlike that of a microphone at a mixing desk.
            m.chain.set_wet_only(mode != MONITOR_FULL && m.is_device());
            // A directly monitored voice is the mixing desk's business, a phone is always ours.
            m.chain.set_feedback_guard(
                guard == GUARD_ON
                    || (guard == GUARD_AUTO
                        && speakers
                        && (mode == MONITOR_FULL || !m.is_device())),
            );
            m.chain.set_key(self.work.key);
            m.chain.set_position(sung, self.work.rate);
            let (mut l, mut r) = ([0.0; QUANTUM], [0.0; QUANTUM]);
            m.chain.process(buf, &mut l, &mut r);
            self.work.howl[k] = m.chain.feedback();
            for i in 0..QUANTUM {
                let x = i as f32 / QUANTUM as f32;
                let g = (mix0 + (self.mic_gain.v - mix0) * x)
                    * (mon0 + (self.monitor.v - mon0) * x)
                    * (speaker0 + (m.speaker_smooth.v - speaker0) * x);
                out[i * 2] += l[i] * g;
                out[i * 2 + 1] += r[i] * g;
            }
        }

        let n = self.test.slots().min(QUANTUM);
        self.work.test_frames = n;
        if let Ok(c) = self.test.read_chunk(n) {
            for (i, s) in c.into_iter().enumerate() {
                out[i * 2] += s;
                out[i * 2 + 1] += s;
            }
        }
        self.limiter.process(out);
        if self.tap.push(self.work.clone()).is_err() {
            shared.tap_drops.fetch_add(1, Relaxed);
        }
    }
}

/// Fits the fixed render quantum to whatever buffer size, rate and channel count a device has.
pub struct DeviceMix {
    core: Option<Box<RenderCore>>,
    /// Gives the core back when the stream is dropped, so playback can continue on another device.
    home: crossbeam_channel::Sender<Box<RenderCore>>,
    rate: f64,
    rs: Option<Async<f32>>,
    fifo: Vec<f32>,
    /// Frames in `fifo` and how many of them were already delivered.
    len: usize,
    used: usize,
    buf: [f32; QUANTUM * 2],
}
impl DeviceMix {
    pub fn new(
        core: Box<RenderCore>,
        home: crossbeam_channel::Sender<Box<RenderCore>>,
        rate: u32,
    ) -> Self {
        let rs = (rate != SAMPLE_RATE).then(|| {
            let p = SincInterpolationParameters::new(64, WindowFunction::Blackman2)
                .oversampling_factor(256)
                .interpolation(SincInterpolationType::Quadratic);
            Async::new_sinc(
                rate as f64 / SAMPLE_RATE as f64,
                1.0,
                &p,
                QUANTUM,
                2,
                FixedAsync::Input,
            )
            .expect("parameters are constant")
        });
        let cap = rs.as_ref().map_or(QUANTUM, |r| r.output_frames_max() + 8);
        Self {
            core: Some(core),
            home,
            rate: rate as f64,
            rs,
            fifo: vec![0.0; cap * 2],
            len: 0,
            used: 0,
            buf: [0.0; QUANTUM * 2],
        }
    }
    /// The same, for a device that turned out to run at another rate.
    pub fn at_rate(mut self, rate: u32) -> Self {
        let core = self.core.take().expect("only empty while dropping");
        Self::new(core, self.home.clone(), rate)
    }
    /// Takes the core out without sending it home.
    #[cfg(windows)]
    pub fn into_core(mut self) -> Option<Box<RenderCore>> {
        self.core.take()
    }
    /// Delay added here, in milliseconds: limiter plus resampler.
    pub fn extra_ms(&self) -> f32 {
        Limiter::LATENCY as f32 * 1000.0 / SAMPLE_RATE as f32
            + self.rs.as_ref().map_or(0.0, |r| r.output_delay() as f32 * 1000.0 / self.rate as f32)
    }
    /// `write(frame, left, right)` stores one device frame. `latency_ms` is the time from now until
    /// the first frame of this buffer is heard.
    pub fn render(
        &mut self,
        frames: usize,
        latency_ms: f32,
        mut write: impl FnMut(usize, f32, f32),
    ) {
        let started = now_ns();
        let extra = self.extra_ms();
        let Some(core) = &mut self.core else { return };
        let latency = latency_ms.clamp(0.0, 2000.0) + extra;
        let smooth = core.shared.output_latency_ms.get();
        // Driver timestamps wobble; positions should not. Real changes still get through quickly.
        let latency = if (smooth - latency).abs() > 3.0 {
            latency
        } else {
            smooth + (latency - smooth) * 0.05
        };
        core.shared.output_latency_ms.set(latency);
        core.begin(started, (frames as f64 * SAMPLE_RATE as f64 / self.rate) as usize);
        let mut done = 0;
        while done < frames {
            if self.used == self.len {
                let at =
                    started + ((latency as f64 / 1000.0 + done as f64 / self.rate) * 1e9) as u64;
                self.used = 0;
                match &mut self.rs {
                    None => {
                        core.quantum(at, &mut self.fifo[..QUANTUM * 2]);
                        self.len = QUANTUM;
                    }
                    Some(rs) => {
                        core.quantum(at, &mut self.buf);
                        let cap = self.fifo.len() / 2;
                        self.len = match (
                            InterleavedSlice::new(&self.buf[..], 2, QUANTUM),
                            InterleavedSlice::new_mut(&mut self.fifo[..], 2, cap),
                        ) {
                            (Ok(i), Ok(mut o)) => {
                                rs.process_into_buffer(&i, &mut o, None).map_or(0, |n| n.1)
                            }
                            _ => 0,
                        };
                        if self.len == 0 {
                            break;
                        }
                    }
                }
            }
            let n = (self.len - self.used).min(frames - done);
            for f in self.fifo[self.used * 2..(self.used + n) * 2].chunks_exact(2) {
                write(done, f[0], f[1]);
                done += 1;
            }
            self.used += n;
        }
        let budget = frames as f64 / self.rate * 1e9;
        let load = ((now_ns() - started) as f64 / budget.max(1.0)) as f32;
        let old = core.shared.callback_load.get();
        core.shared.callback_load.set(if load > old { load } else { old + (load - old) * 0.02 });
    }
}
impl Drop for DeviceMix {
    fn drop(&mut self) {
        if let Some(c) = self.core.take() {
            let _ = self.home.send(c);
        }
    }
}
