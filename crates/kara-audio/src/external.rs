//! Microphones that arrive over a network instead of a sound card, e.g. phones.
//!
//! The sender numbers its samples. [`ExternalMic::push`] runs on the network thread and measures how
//! irregularly packets arrive; [`NetRx`] runs in the playback callback, puts the samples in order and
//! plays them as early as that irregularity allows. The playing position is known exactly at any
//! time, and with it how long ago each sample was sung.

use crate::shared::{AtomicF32, SeqCell, now_ns};
use crate::{Error, QUANTUM, Result, SAMPLE_RATE};
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::*};

/// `MicConfig::device_id` of microphones that are fed through [`ExternalMic`].
pub const EXTERNAL_DEVICE: &str = "external";

/// Where a packet belongs in time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capture {
    /// Number of the packet's first sample, counted by the sender without gaps.
    pub index: u64,
    /// When that sample was picked up, on this machine's [`clock_ns`](crate::clock_ns). Without it
    /// the fastest packets are assumed to have taken no time, and scoring is late by that much.
    pub at_ns: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExternalStatus {
    pub mic_id: String,
    pub label: String,
    /// Heard in the speakers.
    pub speaker: bool,
    /// Audio arrived within the last half second.
    pub connected: bool,
    /// From the singer's mouth to the mixer. Used for scoring and recording.
    pub latency_ms: f32,
    /// How much later than the fastest packets the slow ones arrive.
    pub jitter_ms: f32,
    /// Difference between the clocks of sender and playback device.
    pub drift_ppm: f32,
    /// Audio that had to be made up because nothing had arrived.
    pub concealed_ms: f64,
    /// Packets that arrived after their turn.
    pub late_packets: u64,
}

const CHUNK: usize = 240;
struct Packet {
    /// Changes when the sender starts over.
    stream: u32,
    index: u64,
    len: usize,
    data: [f32; CHUNK],
}

#[derive(Default)]
pub(crate) struct Net {
    /// (fastest, lateness, capture, last arrival, stream, rate). The first and third are the arrival
    /// and capture times of sample 0 in nanoseconds; the first four are `f64`.
    timing: SeqCell<6>,
    pub latency_ms: AtomicF32,
    drift_ppm: AtomicF32,
    /// In microseconds.
    concealed: AtomicU64,
    late: AtomicU64,
}
#[derive(Clone, Copy)]
struct Timing {
    fastest: f64,
    lateness: f64,
    capture: f64,
    arrival: f64,
    stream: u32,
    rate: f64,
}
impl Net {
    fn timing(&self) -> Option<Timing> {
        let v = self.timing.read()?;
        let f = |i: usize| f64::from_bits(v[i]);
        (v[5] > 0).then(|| Timing {
            fastest: f(0),
            lateness: f(1),
            capture: f(2),
            arrival: f(3),
            stream: v[4] as u32,
            rate: v[5] as f64,
        })
    }
    pub fn status(&self, mic_id: String, label: String, now: u64) -> ExternalStatus {
        let t = self.timing();
        ExternalStatus {
            mic_id,
            label,
            speaker: false,
            connected: t.is_some_and(|t| now as f64 - t.arrival < STALL_NS),
            latency_ms: self.latency_ms.get(),
            jitter_ms: t.map_or(0.0, |t| (t.lateness / 1e6) as f32),
            drift_ppm: self.drift_ppm.get(),
            concealed_ms: self.concealed.load(Relaxed) as f64 / 1000.0,
            late_packets: self.late.load(Relaxed),
        }
    }
}

const STALL_NS: f64 = 5e8;
/// Lateness is judged by the worst packet of each 0.1 s over the last 8 s.
const SLOT_NS: u64 = 100_000_000;
const SLOTS: usize = 80;
/// Slots that are enough to tell a lasting change from a stall.
const RECENT: usize = 5;
/// Too far from the right position for anything gentle.
const FAR_OFF_NS: f64 = 8e7;
/// Beyond this it is better to lose a syllable than to make everyone wait.
const MAX_LATENESS_NS: f64 = 1.5e8;

type Detach = Box<dyn FnOnce() + Send>;

/// The sending end. Dropping it removes the microphone.
pub struct ExternalMic {
    ring: Producer<Packet>,
    net: Arc<Net>,
    id: String,
    detach: Option<Detach>,
    stream: u32,
    rate: u32,
    next: u64,
    /// (slot number, earliest, latest) arrival of sample 0.
    slots: VecDeque<(u64, f64, f64)>,
    capture: Option<f64>,
}
impl std::fmt::Debug for ExternalMic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalMic").field("id", &self.id).finish_non_exhaustive()
    }
}
impl ExternalMic {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Mono samples as soon as they arrive, in packets of 5 to 20 ms. Never blocks. Packets may be
    /// missing, late or out of order.
    pub fn push(&mut self, samples: &[f32], sample_rate: u32, capture: Capture) -> Result<()> {
        self.push_at(samples, sample_rate, capture, now_ns())
    }
    /// With an explicit arrival time, for simulations.
    pub fn push_at(
        &mut self,
        samples: &[f32],
        sample_rate: u32,
        capture: Capture,
        arrival_ns: u64,
    ) -> Result<()> {
        if !(8_000..=48_000).contains(&sample_rate) {
            return Err(Error::Invalid(format!("sample rate {sample_rate}")));
        }
        if samples.is_empty() || samples.len() > sample_rate as usize / 4 || capture.index > 1 << 52
        {
            return Err(Error::Invalid("packet size or number".into()));
        }
        let rate = sample_rate as u64;
        let n = samples.len() as u64;
        let far = capture.index > self.next + rate || capture.index + rate / 2 < self.next;
        if self.stream == 0 || sample_rate != self.rate || far {
            self.stream += 1;
            self.rate = sample_rate;
            self.slots.clear();
            self.capture = None;
            self.next = capture.index;
        }
        self.next = self.next.max(capture.index + n);
        let origin = capture.index as f64 * 1e9 / rate as f64;

        let rel = arrival_ns as f64 - origin;
        let slot = arrival_ns / SLOT_NS;
        match self.slots.back_mut() {
            Some(s) if s.0 == slot => (s.1, s.2) = (s.1.min(rel), s.2.max(rel)),
            _ => self.slots.push_back((slot, rel, rel)),
        }
        while self.slots.len() > SLOTS {
            self.slots.pop_front();
        }
        // A phone that paused goes on with the next number, so from then on everything is later.
        // Waiting for the old times to expire would lose seconds of the voice.
        if let Some(older) = self.slots.len().checked_sub(RECENT) {
            let first = |s: &(u64, f64, f64)| s.1;
            let recent = self.slots.iter().skip(older).map(first).fold(f64::INFINITY, f64::min);
            if self.slots.iter().take(older).map(first).fold(f64::INFINITY, f64::min)
                < recent - FAR_OFF_NS
            {
                self.slots.drain(..older);
                self.capture = None;
            }
        }
        if let Some(at) = capture.at_ns {
            // Nothing arrives before it was sung, and a wrong clock must not shift the score far.
            let at = (at as f64).clamp(arrival_ns as f64 - 1e9, arrival_ns as f64) - origin;
            let c = self.capture.get_or_insert(at);
            *c += (at - *c) * 0.03;
        }
        let fastest = self.slots.iter().fold(f64::INFINITY, |a, s| a.min(s.1));
        // Rare outliers, up to two in eight seconds, are covered up instead of waited for.
        let mut worst = [0.0f64; 3];
        for s in &self.slots {
            let mut v = s.2 - fastest;
            for w in &mut worst {
                if v > *w {
                    std::mem::swap(&mut v, w);
                }
            }
        }
        let lateness = worst[(self.slots.len() / 40).min(2)].min(MAX_LATENESS_NS);
        let capture_time = self.capture.unwrap_or(fastest);
        self.net.timing.write([
            fastest.to_bits(),
            lateness.to_bits(),
            capture_time.to_bits(),
            (arrival_ns as f64).to_bits(),
            self.stream as u64,
            rate,
        ]);

        for (k, part) in samples.chunks(CHUNK).enumerate() {
            let mut p = Packet {
                stream: self.stream,
                index: capture.index + (k * CHUNK) as u64,
                len: part.len(),
                data: [0.0; CHUNK],
            };
            for (d, s) in p.data.iter_mut().zip(part) {
                *d = if s.is_finite() { s.clamp(-4.0, 4.0) } else { 0.0 };
            }
            // Full only while playback is stopped.
            let _ = self.ring.push(p);
        }
        Ok(())
    }
    /// False once the engine is gone or has replaced this microphone.
    pub fn attached(&self) -> bool {
        !self.ring.is_abandoned()
    }
    pub fn status(&self) -> ExternalStatus {
        self.net.status(self.id.clone(), String::new(), now_ns())
    }
}
impl Drop for ExternalMic {
    fn drop(&mut self) {
        if let Some(f) = self.detach.take() {
            f();
        }
    }
}

const RAW: usize = 32_768;
const HIST: usize = 2048;
/// Crossfade between two places of the recording, in samples.
const FADE: usize = 128;
const TAPS: usize = 32;
const PHASES: usize = 128;

/// Windowed sinc for any ratio near or below 1, so a new sample rate needs no allocation.
fn kernel() -> Box<[[f32; TAPS]]> {
    (0..=PHASES)
        .map(|p| {
            let frac = p as f64 / PHASES as f64;
            let mut h: [f64; TAPS] = std::array::from_fn(|k| {
                let x = k as f64 - (TAPS / 2 - 1) as f64 - frac;
                let w = (x / (TAPS / 2) as f64).clamp(-1.0, 1.0) * std::f64::consts::PI;
                let y = std::f64::consts::PI * x * 0.92;
                let sinc = if y.abs() < 1e-9 { 1.0 } else { y.sin() / y };
                sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
            });
            let sum: f64 = h.iter().sum();
            h.iter_mut().for_each(|v| *v /= sum);
            h.map(|v| v as f32)
        })
        .collect()
}

/// Continues the last sound for a moment when nothing has arrived.
struct Cover {
    period: Box<[f32]>,
    len: usize,
    at: usize,
    age: usize,
    /// Full level until, silent from.
    fade: (usize, usize),
    /// Step between the last sound and the cover, removed over a few samples.
    step: f32,
}

pub(crate) struct NetRx {
    ring: Consumer<Packet>,
    net: Arc<Net>,
    kernel: Box<[[f32; TAPS]]>,
    raw: Box<[f32]>,
    /// Which sample a slot of `raw` holds.
    tag: Box<[u64]>,
    stream: u32,
    rate: f64,
    running: bool,
    /// Next sample to take, and one past the newest that arrived.
    read: u64,
    newest: u64,
    hist: Box<[f32]>,
    hist_at: usize,
    cover: Cover,
    covering: bool,
    /// How long `read` has been waiting for a late packet.
    held: usize,
    tail: [f32; FADE],
    tail_at: usize,
    line: [f32; TAPS * 2],
    line_at: usize,
    frac: f64,
    speed: f64,
    err: f64,
    trim: f64,
    since_splice: f64,
    last: f32,
    concealed: u64,
    pub resyncs: u32,
}

pub(crate) fn external_link(id: &str, detach: Option<Detach>) -> (ExternalMic, NetRx, Arc<Net>) {
    let (tx, rx) = RingBuffer::new(256);
    let net = Arc::new(Net::default());
    let mic = ExternalMic {
        ring: tx,
        net: net.clone(),
        id: id.into(),
        detach,
        stream: 0,
        rate: 0,
        next: 0,
        slots: VecDeque::with_capacity(SLOTS + 1),
        capture: None,
    };
    let rx = NetRx {
        ring: rx,
        net: net.clone(),
        kernel: kernel(),
        raw: vec![0.0; RAW].into(),
        tag: vec![u64::MAX; RAW].into(),
        stream: 0,
        rate: SAMPLE_RATE as f64,
        running: false,
        read: 0,
        newest: 0,
        hist: vec![0.0; HIST].into(),
        hist_at: 0,
        cover: Cover {
            period: vec![0.0; HIST].into(),
            len: 1,
            at: 0,
            age: 0,
            fade: (0, 1),
            step: 0.0,
        },
        covering: false,
        held: 0,
        tail: [0.0; FADE],
        tail_at: FADE,
        line: [0.0; TAPS * 2],
        line_at: 0,
        frac: 0.0,
        speed: 1.0,
        err: 0.0,
        trim: 0.0,
        since_splice: 0.0,
        last: 0.0,
        concealed: 0,
        resyncs: 0,
    };
    (mic, rx, net)
}

/// Offset at which `b` resembles `a` most, and how much (up to 1). Coarse first, then exact.
fn best_lag(
    len: usize,
    lags: std::ops::RangeInclusive<usize>,
    a: impl Fn(usize) -> f32,
    b: impl Fn(usize, usize) -> f32,
) -> (usize, f32) {
    let score = |lag: usize, stride: usize| {
        let (mut ab, mut aa, mut bb) = (0.0f32, 1e-9f32, 1e-9f32);
        for i in (0..len).step_by(stride) {
            let (x, y) = (a(i), b(lag, i));
            ab += x * y;
            aa += x * x;
            bb += y * y;
        }
        ab / (aa * bb).sqrt()
    };
    let pick = |r: std::ops::RangeInclusive<usize>, step: usize, stride: usize| {
        r.step_by(step)
            .map(|l| (l, score(l, stride)))
            .fold((0, -1.0f32), |m, v| if v.1 > m.1 { v } else { m })
    };
    let c = pick(lags.clone(), 4, 4).0;
    pick(c.saturating_sub(3).max(*lags.start())..=(c + 3).min(*lags.end()), 1, 1)
}

impl NetRx {
    /// Largest step the waiting time can grow by at once.
    const HOLD_MS: f64 = 20.0;
    const MAX_TRIM: f64 = 0.003;
    /// Reserve for irregular playback callbacks.
    const MARGIN_NS: f64 = 1.5e6;

    pub fn latency_ms(&self) -> f32 {
        self.net.latency_ms.get()
    }
    fn has(&self, i: u64) -> bool {
        self.tag[i as usize % RAW] == i
    }
    fn has_all(&self, from: u64, len: usize) -> bool {
        (from..from + len as u64).all(|i| self.has(i))
    }
    fn at(&self, i: u64) -> f32 {
        self.raw[i as usize % RAW]
    }
    /// Sample at the centre of the interpolator.
    fn position(&self) -> f64 {
        self.read as f64 - (TAPS / 2 + 1) as f64 + self.frac
    }
    fn receive(&mut self) {
        while let Ok(p) = self.ring.pop() {
            if p.stream != self.stream {
                self.stream = p.stream;
                self.tag.fill(u64::MAX);
                self.newest = 0;
                self.stop();
            }
            let end = p.index + p.len as u64;
            if self.running {
                if end <= self.read {
                    self.net.late.fetch_add(1, Relaxed);
                    continue;
                }
                if end > self.read + RAW as u64 / 2 {
                    continue;
                }
            }
            for (k, s) in p.data[..p.len].iter().enumerate() {
                let i = p.index + k as u64;
                if !self.running || i >= self.read {
                    self.raw[i as usize % RAW] = *s;
                    self.tag[i as usize % RAW] = i;
                }
            }
            self.newest = self.newest.max(end);
        }
    }
    fn stop(&mut self) {
        if self.running {
            self.resyncs += 1;
        }
        self.running = false;
    }
    /// Once per playback callback, before the first `pull`. `frames` is its length at 48 kHz.
    pub fn begin(&mut self, now: u64, frames: usize) {
        self.receive();
        let Some(t) = self.net.timing().filter(|t| t.stream == self.stream) else { return };
        if now as f64 - t.arrival > STALL_NS {
            self.stop();
            return;
        }
        let ns = 1e9 / t.rate;
        let dt = frames as f64 / SAMPLE_RATE as f64;
        // How much later than the fastest possible moment a sample should be played.
        let want = t.lateness + Self::MARGIN_NS + dt * 1e9 + (TAPS / 2 + 1) as f64 * ns;
        let wait = |position: f64| now as f64 - t.fastest - position * ns;
        if !self.running {
            let start = (wait(0.0) - want) / ns;
            if start < 0.0 || !self.has(start as u64) || !self.has(start as u64 + FADE as u64) {
                return;
            }
            self.rate = t.rate;
            self.read = start as u64;
            (self.running, self.covering, self.held) = (true, false, 0);
            (self.frac, self.err, self.since_splice) = (0.0, 0.0, 0.0);
            self.line = [0.0; TAPS * 2];
            // Fades in.
            (self.tail, self.tail_at) = ([0.0; FADE], 0);
        }
        let e = wait(self.position()) - want;
        self.since_splice += dt;
        self.err += (e - self.err) * (dt / 0.25).min(1.0);
        if self.covering && self.cover.age >= self.cover.fade.1 && e < -5e6 {
            // Ahead of the phone: whatever arrives counts as late, so the cover would never end.
            self.stop();
        } else if e.abs() > FAR_OFF_NS && !self.covering {
            // Too far off for anything gentle.
            let to = (self.read as f64 + e / ns).max(0.0) as u64;
            if self.has_all(self.read, FADE) && self.has_all(to, FADE) {
                self.jump(to);
            }
        } else if self.since_splice > 0.06
            && self.err.abs() > 4e6
            && e * self.err > 0.0
            && !self.covering
        {
            self.splice(e / ns);
        }
        if self.err.abs() < 6e6 {
            // Slow enough that irregular callbacks do not modulate the pitch.
            const BW: f64 = 0.15;
            let s = self.err / 1e9;
            self.trim = (self.trim + BW * BW * s * dt).clamp(-Self::MAX_TRIM, Self::MAX_TRIM);
            self.speed =
                (1.0 + self.trim + 2.0 * BW * s).clamp(1.0 - Self::MAX_TRIM, 1.0 + Self::MAX_TRIM);
        }
        self.net.drift_ppm.set((self.trim * 1e6) as f32);
        let latency = (now as f64 - t.capture - self.position() * ns) / 1e6;
        self.net.latency_ms.set(latency.clamp(0.0, 1000.0) as f32);
    }
    /// Continues at `to`, crossfading.
    fn jump(&mut self, to: u64) {
        for k in 0..FADE {
            self.tail[k] = self.at(self.read + k as u64);
        }
        self.read = to;
        self.tail_at = 0;
        self.since_splice = 0.0;
        self.err = 0.0;
    }
    /// Shortens or lengthens the wait by one cycle of the voice, or by silence. Inaudible and without
    /// any change of pitch.
    fn splice(&mut self, samples: f64) {
        let window = (self.rate * 0.008) as usize;
        let most = (samples.abs() as usize).min((self.rate / 70.0) as usize);
        let least = (self.rate / 500.0) as usize;
        let r = self.read;
        let ready = if samples > 0.0 {
            self.has_all(r, most + window)
        } else {
            r > most as u64 && self.has_all(r - most as u64, most + window)
        };
        if most < least || !ready {
            return;
        }
        let there = |lag: usize| if samples > 0.0 { r + lag as u64 } else { r - lag as u64 };
        let from = r.min(there(most));
        let loud = (from..from + (most + window) as u64)
            .step_by(4)
            .map(|i| self.at(i).abs())
            .fold(0.0, f32::max);
        if loud < 0.004 {
            self.jump(there(most));
            return;
        }
        let (lag, like) = best_lag(
            window,
            least..=most,
            |i| self.at(r + i as u64),
            |lag, i| self.at(there(lag) + i as u64),
        );
        if like > 0.92 {
            self.jump(there(lag));
        } else {
            // Try again soon, but not in every callback.
            self.since_splice = 0.03;
        }
    }

    fn past(&self, back: usize) -> f32 {
        self.hist[(self.hist_at + HIST - 1 - back) % HIST]
    }
    fn start_cover(&mut self) {
        let window = (self.rate * 0.009) as usize;
        let lags = (self.rate / 500.0) as usize..=(self.rate / 70.0) as usize;
        let (len, like) = best_lag(window, lags, |i| self.past(i), |lag, i| self.past(i + lag));
        let blend = len / 4;
        for i in 0..len {
            let mut v = self.past(len - 1 - i);
            // The end leads smoothly back into the beginning.
            if i >= len - blend {
                let w = (i - (len - blend) + 1) as f32 / (blend + 1) as f32;
                v += (self.past(2 * len - 1 - i) - v) * w;
            }
            self.cover.period[i] = v;
        }
        let ms = self.rate / 1000.0;
        // Consonants cannot be repeated for long without buzzing.
        let fade = if like > 0.6 { (12.0, 55.0) } else { (4.0, 22.0) };
        (self.cover.len, self.cover.at, self.cover.age) = (len, 0, 0);
        self.cover.fade = ((fade.0 * ms) as usize, (fade.1 * ms) as usize);
        self.cover.step = 2.0 * self.past(0) - self.past(1) - self.cover.period[0];
        self.covering = true;
        self.held = 0;
    }
    fn covered(&mut self) -> f32 {
        let c = &mut self.cover;
        let (from, to) = c.fade;
        let g = 1.0 - (c.age.saturating_sub(from) as f32 / (to - from) as f32).min(1.0);
        let v = (c.period[c.at] + c.step) * g;
        c.step *= 0.93;
        c.age += 1;
        c.at = if c.at + 1 >= c.len { 0 } else { c.at + 1 };
        v
    }
    /// The next sample at the sender's rate.
    fn next(&mut self) -> f32 {
        let here = self.has(self.read);
        if self.covering && here && self.has(self.read + FADE as u64 - 1) {
            self.covering = false;
            for k in 0..FADE {
                self.tail[k] = self.covered();
            }
            self.tail_at = 0;
        } else if !self.covering && !here {
            self.start_cover();
        }
        let y = if self.covering {
            self.concealed += 1;
            // Wait for a packet that is only late; go on if it is lost or takes too long.
            let late = self.newest <= self.read;
            if late && self.held < (Self::HOLD_MS * self.rate / 1000.0) as usize {
                self.held += 1;
            } else {
                self.read += 1;
            }
            self.covered()
        } else {
            let mut y = self.at(self.read);
            self.read += 1;
            if self.tail_at < FADE {
                let w = (self.tail_at + 1) as f32 / (FADE + 1) as f32;
                y = self.tail[self.tail_at] * (1.0 - w) + y * w;
                self.tail_at += 1;
            }
            y
        };
        self.hist[self.hist_at] = y;
        self.hist_at = (self.hist_at + 1) % HIST;
        y
    }
    pub fn pull(&mut self, out: &mut [f32; QUANTUM]) {
        if !self.running {
            // Glide to silence instead of clicking.
            for (i, s) in out.iter_mut().enumerate() {
                *s = self.last * (1.0 - (i + 1) as f32 / QUANTUM as f32);
            }
            self.last = 0.0;
            return;
        }
        let step = self.rate / SAMPLE_RATE as f64 * self.speed;
        for o in out.iter_mut() {
            self.frac += step;
            while self.frac >= 1.0 {
                self.frac -= 1.0;
                let y = self.next();
                self.line[self.line_at] = y;
                self.line[self.line_at + TAPS] = y;
                self.line_at = (self.line_at + 1) % TAPS;
            }
            let x = &self.line[self.line_at..self.line_at + TAPS];
            let p = self.frac * PHASES as f64;
            let (k, f) = (p as usize, p.fract() as f32);
            let (a, b) = (&self.kernel[k], &self.kernel[k + 1]);
            let (mut u, mut v) = (0.0f32, 0.0f32);
            for i in 0..TAPS {
                u += x[i] * a[i];
                v += x[i] * b[i];
            }
            *o = u + (v - u) * f;
        }
        self.last = out[QUANTUM - 1];
        self.net.concealed.store((self.concealed as f64 / self.rate * 1e6) as u64, Relaxed);
    }
}

#[cfg(test)]
#[path = "external_tests.rs"]
mod tests;
