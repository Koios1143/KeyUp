//! Pitch-synchronous overlap-add: the voice is cut into grains of two periods which are put back
//! together at another spacing. The grains carry the formants, so pitch and vocal character move
//! independently. Pitch is measured in a window centred on the output, which costs [`LATENCY_MS`].

use super::prim::*;
use crate::{PitchDetector, RawPitch, midi_to_hz};

pub(crate) const LATENCY_MS: f32 = 20.0;
const MARKS: usize = 64;

#[derive(Clone, Copy, Default)]
struct Mark {
    at: f64,
    voiced: bool,
}

/// Follows pitch and glottal cycles. Shared by all voices made from one singer.
pub(crate) struct Tracker {
    sr: f32,
    detector: PitchDetector,
    found: Vec<RawPitch>,
    hist: Box<[f32]>,
    mask: usize,
    /// Samples received.
    pub n: i64,
    marks: [Mark; MARKS],
    count: usize,
    /// Latest measurement, and the same smoothed.
    heard: Option<f32>,
    pub midi: f32,
    pub voiced: bool,
    pub period: f32,
    pub latency: usize,
}
impl Tracker {
    pub fn new(sr: f32) -> Self {
        let detector = PitchDetector::new(sr);
        let len = ((sr * 0.15) as usize).next_power_of_two();
        let found = Vec::with_capacity(detector.max_frames(256));
        Self {
            sr,
            detector,
            found,
            hist: vec![0.0; len].into(),
            mask: len - 1,
            n: 0,
            marks: [Mark::default(); MARKS],
            count: 0,
            heard: None,
            midi: 57.0,
            voiced: false,
            period: sr / 220.0,
            latency: (LATENCY_MS * sr / 1000.0) as usize,
        }
    }
    /// Forgets pitch and cycles, keeps the audio.
    pub fn restart(&mut self) {
        self.detector.reset();
        (self.count, self.heard, self.voiced) = (0, None, false);
    }
    #[inline]
    fn x(&self, i: i64) -> f32 {
        self.hist[i as usize & self.mask]
    }
    #[inline]
    fn cubic(&self, at: f32, base: i64) -> f32 {
        let i = at.floor();
        let t = at - i;
        let p = base + i as i64;
        let (a, b, c, d) = (self.x(p - 1), self.x(p), self.x(p + 1), self.x(p + 2));
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }
    /// The input delayed by the latency, for sample `i` of the last chunk of `n`.
    pub fn delayed(&self, i: usize, n: usize) -> f32 {
        self.x(self.n - n as i64 + i as i64 - self.latency as i64)
    }
    /// `raw` is what the pitch is measured on, `voice` what the grains are made of.
    pub fn push(&mut self, raw: &[f32], voice: &[f32], track: bool) {
        for v in voice {
            self.hist[self.n as usize & self.mask] = *v;
            self.n += 1;
        }
        if !track {
            return;
        }
        self.found.clear();
        self.detector.push(raw, &mut self.found);
        if let Some(f) = self.found.last() {
            self.heard = f.midi;
        }
        let was = self.voiced;
        self.voiced = self.heard.is_some();
        if let Some(m) = self.heard {
            // Glide between measurements, but not across jumps.
            if !was || (m - self.midi).abs() > 0.8 {
                self.midi = m;
            } else {
                self.midi += (m - self.midi) * coef(4.0, self.sr / raw.len() as f32);
            }
            self.period = self.sr / midi_to_hz(self.midi);
        }
        self.mark(was);
    }
    fn mark(&mut self, was: bool) {
        let p = self.period;
        if !self.voiced {
            return;
        }
        let mut last = if was && self.count > 0 {
            self.marks[(self.count - 1) % MARKS].at
        } else {
            // First cycle: start at its strongest point.
            let from = self.n - self.latency as i64 - p as i64;
            let at = (from..from + p as i64)
                .max_by(|a, b| self.x(*a).abs().total_cmp(&self.x(*b).abs()))
                .unwrap_or(from);
            self.put(at as f64, true);
            at as f64
        };
        let range = (0.13 * p).max(2.0) as i64;
        let half = (p / 2.0) as i64;
        while (last + p as f64) as i64 + range + half + 3 < self.n {
            let (at, score) = self.refine(last, p, range, half);
            // Hiss and breath have no cycles worth following.
            self.put(at, score > 0.4);
            last = at;
        }
    }
    fn put(&mut self, at: f64, voiced: bool) {
        self.marks[self.count % MARKS] = Mark { at, voiced };
        self.count += 1;
    }
    /// Where, about one period on, the waveform looks most like it does around `last`. Fractions of
    /// a sample matter: rounding every cycle the same way would detune the voice by several cents.
    fn refine(&self, last: f64, period: f32, range: i64, half: i64) -> (f64, f32) {
        let whole = last.floor();
        let (offset, last) = (last - whole, whole as i64);
        let guess = last + period.round() as i64;
        let stride = (half / 32).max(1);
        let like = |at: i64| {
            let (mut ab, mut aa, mut bb) = (0.0f32, 1e-9f32, 1e-9f32);
            let mut j = -half;
            while j <= half {
                let (a, b) = (self.x(last + j), self.x(at + j));
                ab += a * b;
                aa += a * a;
                bb += b * b;
                j += stride;
            }
            ab / (aa * bb).sqrt()
        };
        let coarse = (range / 8).max(1);
        let mut best = (guess, like(guess));
        let mut search = |from: i64, to: i64, step: i64| {
            let mut at = from;
            while at <= to {
                let s = like(at);
                if s > best.1 {
                    best = (at, s);
                }
                at += step;
            }
            best.0
        };
        let c = search(guess - range, guess + range, coarse);
        if coarse > 1 {
            search(c - coarse + 1, c + coarse - 1, 1);
        }
        let (at, s) = best;
        let (a, b) = (like(at - 1), like(at + 1));
        let bend = a - 2.0 * s + b;
        let peak = if bend < 0.0 { (0.5 * (a - b) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        (at as f64 + peak as f64 + offset, s)
    }
    /// The known cycle nearest to `at`, if there is one within a period.
    fn cycle(&self, at: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for k in 0..self.count.min(MARKS) {
            let m = self.marks[(self.count - 1 - k) % MARKS];
            let d = m.at - at;
            if m.voiced && best.is_none_or(|b| d.abs() < (b - at).abs()) {
                best = Some(m.at);
            }
            if d < -2.0 * self.period as f64 {
                break;
            }
        }
        best.filter(|b| (*b - at).abs() < 1.5 * self.period as f64)
    }
}

#[derive(Clone, Copy, Default)]
struct Grain {
    /// Output samples since its start.
    age: f32,
    /// Half length in output samples; 0 is free.
    half: f32,
    /// Source position of its centre: integer part and fraction.
    at: i64,
    frac: f32,
    /// Source samples per output sample.
    speed: f32,
    gain: f32,
}

/// What a voice should sound like right now.
#[derive(Clone, Copy)]
pub(crate) struct Pitch {
    /// In semitones, absolute.
    pub midi: f32,
    /// Resonances, in semitones.
    pub formant: f32,
    /// Extra delay in samples.
    pub late: f32,
}

pub(crate) struct Resynth {
    grains: [Grain; 12],
    /// Centre of the next grain on the output time line (input samples).
    next: f64,
}
impl Resynth {
    pub fn new() -> Self {
        Self { grains: [Grain::default(); 12], next: f64::NAN }
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    /// Overwrites `out`, which lies [`LATENCY_MS`] behind the newest input.
    pub fn process(&mut self, t: &Tracker, want: Pitch, out: &mut [f32]) {
        let n = out.len();
        out.fill(0.0);
        let start = (t.n - n as i64 - t.latency as i64) as f64;
        if self.next.is_nan() || (self.next - start).abs() > 8192.0 {
            self.next = start;
        }
        let speed = 2f32.powf(want.formant / 12.0);
        let half = t.period / speed;
        // Every grain that begins within this chunk.
        while self.next - (half as f64) < start + n as f64 {
            let src = self.next - want.late as f64;
            let cycle = if t.voiced { t.cycle(src) } else { None };
            let space = if cycle.is_some() {
                t.sr / midi_to_hz(want.midi.clamp(20.0, 120.0))
            } else {
                t.period
            };
            let centre = cycle.unwrap_or(src);
            let (at, frac) = (centre.floor() as i64, (centre - centre.floor()) as f32);
            if let Some(g) = self.grains.iter_mut().find(|g| g.half == 0.0) {
                // Same loudness whatever the number and length of grains per second.
                *g = Grain {
                    age: (start - (self.next - half as f64)) as f32,
                    half,
                    at,
                    frac,
                    speed,
                    gain: (space * speed / t.period).sqrt(),
                };
            }
            self.next += space as f64;
        }
        for g in self.grains.iter_mut().filter(|g| g.half > 0.0) {
            let turn = std::f32::consts::PI / g.half;
            let from = (-g.age).ceil().max(0.0) as usize;
            for (i, o) in out.iter_mut().enumerate().skip(from) {
                let u = g.age + i as f32;
                if u >= 2.0 * g.half {
                    break;
                }
                let w = 0.5 - 0.5 * (u * turn).cos();
                *o += g.gain * w * t.cubic((u - g.half) * g.speed + g.frac, g.at);
            }
            g.age += n as f32;
            if g.age >= 2.0 * g.half {
                g.half = 0.0;
            }
        }
    }
}

/// Correction towards a target pitch. `strength` 0–1 sets how fast: gentle settings only move the
/// average and keep vibrato and slides, 1 locks on at once.
pub(crate) struct Tune {
    pub correction: f32,
    pub target: Option<f32>,
}
impl Tune {
    pub fn step(&mut self, error: f32, strength: f32, dt_ms: f32) {
        let ms = 1.0 + 260.0 * (1.0 - strength).powi(2);
        self.correction += (error - self.correction) * (1.0 - (-dt_ms / ms).exp());
    }
}
