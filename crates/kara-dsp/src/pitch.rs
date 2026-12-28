//! Streaming monophonic pitch detection (McLeod pitch method, NSDF via FFT), for microphones
//! together with a small network that knows voices.

use crate::ear::{Ear, Heard};
use crate::fft::{C32, RealFft};
use crate::util::{hz_to_midi, midi_to_hz, power_db};
use kara_core::PitchFrame;

/// Time between two output frames.
pub const HOP_MS: f64 = 10.0;
const WINDOW_S: f64 = 0.040;
const MIN_HZ: f32 = 65.0;
const MAX_HZ: f32 = 1100.0;
/// Clarity needed to start and to keep a voiced run.
const VOICE_ON: f32 = 0.78;
const VOICE_OFF: f32 = 0.62;
/// Cost per octave of lag: a peak at twice the period must be clearly better to win.
const OCTAVE_COST: f32 = 0.05;
/// Noise, hum and music in the microphone lower all peaks and make their heights random, so then a
/// longer lag has to be better by more.
const DOUBT_COST: f32 = 0.5;
/// A voice does not leap an octave and back within 10 ms, but its period also shows at two, three
/// and four times its length, and noise or music in the microphone lets one or the other win. So
/// every peak carries what speaks for the line that leads to it, and a leap costs this much.
///
/// In a clean voice the peaks can be trusted at once, so there a leap costs only the first part of
/// it. The full cost is reached when the best peak is this much lower than a perfect one.
const LEAP: f32 = 0.4;
const LEAP_CLEAN: f32 = 0.0;
const LEAP_DOUBT: f32 = 0.08;
/// What a line has gathered counts this much one frame later, so a wrong start is given up soon.
const MEMORY: f32 = 0.9;
/// Movement within one frame that is free, and that costs a full leap, in semitones.
const GLIDE: (f32, f32) = (1.0, 4.0);
const LINES: usize = 10;
/// The ear is asked for every second frame.
const EAR_EVERY: u32 = 2;
/// How sure the ear has to be to start and to keep a voiced run.
const EAR_ON: f32 = 0.5;
const EAR_OFF: f32 = 0.4;
/// It also hears notes in wind and rumble. So there has to be some period, or the ear has to be
/// very sure.
const EAR_PERIOD: f32 = 0.3;
const EAR_CERTAIN: f32 = 0.8;
/// The ear is overruled when some period is at least this clear, and that of its own note is worse
/// by this much.
const PERFECT: f32 = 0.97;
const LACKING: f32 = 0.1;
/// Without it, the period must be this clear: nearly perfect, and less so the more the ear believes
/// in a voice. Clear periods alone are often an instrument from the loudspeaker.
const ALONE: f32 = 0.97;
const ALONE_BELIEF: f32 = 0.5;
/// The period closest to what the ear hears gives the exact pitch. Others cost this much, in full
/// from `EAR_FAR` on.
const EAR_PULL: f32 = 1.0;
const EAR_NEAR: f32 = 0.5;
const EAR_FAR: f32 = 2.5;
/// Further away than this, in semitones, it is another sound, and then the ear's own pitch counts.
const EAR_TRUST: f32 = 1.5;
const NOTHING: Heard = Heard { midi: 0.0, confidence: 0.0 };
const SINC_HALF: usize = 8;
/// An expected pitch counts as found within this many semitones, any octave,
const NEAR: f32 = 1.0;
/// at this clarity,
const EXPECTED_ON: f32 = 0.5;
/// and unless it is only a multiple of a period at least this strong in comparison.
const MULTIPLE: f32 = 0.92;

/// One analysis result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawPitch {
    /// Centre of the analysis window, in milliseconds of input audio since `new` or `reset`.
    pub t_ms: f64,
    pub midi: Option<f32>,
    /// 0 when unvoiced.
    pub confidence: f32,
    pub rms_db: f32,
}
impl RawPitch {
    /// `origin_ms` is the song time at which input sample 0 was sung (latency already removed).
    pub fn to_frame(self, origin_ms: f64, rate: f64) -> PitchFrame {
        PitchFrame {
            t_ms: origin_ms + self.t_ms * rate,
            midi: self.midi,
            confidence: self.confidence,
            rms_db: self.rms_db,
        }
    }
}

/// Real-time safe after construction: `push` performs no allocation as long as `out` has spare
/// capacity (see [`PitchDetector::max_frames`]).
pub struct PitchDetector {
    in_rate: f64,
    rate: f64,
    decim: usize,
    fir: Vec<f32>,
    /// Input history stored twice so a contiguous slice is always available.
    hist: Vec<f32>,
    hist_pos: usize,
    phase: usize,
    hp: Biquad,
    buf: Vec<f32>,
    fill: usize,
    /// Internal index of `buf[0]`.
    base: u64,
    window: usize,
    next_end: f64,
    fft: RealFft,
    time: Vec<f32>,
    spec: Vec<C32>,
    nsdf: Vec<f32>,
    min_lag: usize,
    max_lag: usize,
    gate_db: f32,
    floor_db: f32,
    voiced: bool,
    /// Lines followed so far: pitch and what speaks for it.
    lines: [(f32, f32); LINES],
    line_count: usize,
    since_voiced: u32,
    expected: [f32; 4],
    ear: Option<Box<Ear>>,
    /// What the ear said last, and how many frames ago.
    heard: Heard,
    since_heard: u32,
}

impl PitchDetector {
    /// Any sample rate from 8 kHz up. Non-finite or lower rates are clamped to 8 kHz.
    pub fn new(sample_rate: f32) -> Self {
        let in_rate =
            if sample_rate.is_finite() { (sample_rate as f64).max(8000.0) } else { 48000.0 };
        let decim = ((in_rate / 16000.0).round() as usize).max(1);
        let rate = in_rate / decim as f64;
        // Blackman low-pass, 3 kHz transition around 4 kHz: sung fundamentals plus enough
        // harmonics.
        let taps = ((5.5 * in_rate / 3000.0) as usize) | 1;
        let cutoff = (4000.0 / in_rate).min(0.45);
        let mid = (taps / 2) as f64;
        let mut fir: Vec<f32> = (0..taps)
            .map(|i| {
                let x = i as f64 - mid;
                let sinc = if x == 0.0 {
                    2.0 * cutoff
                } else {
                    (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
                };
                let p = 2.0 * std::f64::consts::PI * (i as f64 + 1.0) / (taps as f64 + 1.0);
                (sinc * (0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos())) as f32
            })
            .collect();
        let gain: f32 = fir.iter().sum();
        fir.iter_mut().for_each(|v| *v /= gain);

        let window = (rate * WINDOW_S).round() as usize;
        let max_lag = (rate / (MIN_HZ as f64 * 0.97)).ceil() as usize;
        let min_lag = ((rate / (MAX_HZ as f64 * 1.03)).floor() as usize).max(3);
        let lags = max_lag + SINC_HALF + 2;
        let fft = RealFft::new((window + lags).next_power_of_two());
        Self {
            in_rate,
            rate,
            decim,
            hist: vec![0.0; fir.len() * 2],
            fir,
            hist_pos: 0,
            phase: 0,
            hp: Biquad::high_pass(50.0, rate),
            buf: vec![0.0; window * 4],
            fill: 0,
            base: 0,
            window,
            next_end: window as f64,
            time: vec![0.0; fft.len()],
            spec: vec![C32::ZERO; fft.bins()],
            fft,
            nsdf: vec![0.0; lags],
            min_lag,
            max_lag,
            gate_db: -64.0,
            floor_db: -75.0,
            voiced: false,
            lines: [(0.0, 0.0); LINES],
            line_count: 0,
            since_voiced: 0,
            expected: [f32::NAN; 4],
            ear: None,
            heard: NOTHING,
            since_heard: 0,
        }
    }

    /// With a small network that knows voices. It finds the right octave, and the singer below
    /// music or noise, for about 5 % of one processor core. For microphones; a clean guide track
    /// does not need it.
    pub fn listening(sample_rate: f32) -> Self {
        let mut d = Self::new(sample_rate);
        d.ear = Some(Box::new(Ear::new(d.in_rate)));
        d
    }

    /// For a microphone with several voices or an echo in it: pitches to look for from now on, up
    /// to four. If one of them is among the sounds (in any octave) it is reported, even when
    /// something else is clearer. Pass nothing to go back to the clearest sound.
    pub fn set_expected(&mut self, midi: &[f32]) {
        self.expected = std::array::from_fn(|i| midi.get(i).copied().unwrap_or(f32::NAN));
    }

    /// Lowest level treated as singing, whatever the measured noise floor. Default -64 dBFS.
    pub fn set_gate_db(&mut self, db: f32) {
        if db.is_finite() {
            self.gate_db = db.clamp(-90.0, -20.0);
        }
    }

    /// Upper bound of frames produced by one `push` of `samples`. Reserve this much in `out`.
    pub fn max_frames(&self, samples: usize) -> usize {
        (samples as f64 / self.in_rate * 1000.0 / HOP_MS) as usize + 2
    }

    /// Audio needed after the reported instant before a frame can be emitted.
    pub fn latency_ms(&self) -> f64 {
        let period = WINDOW_S * 500.0 + self.fir_delay() / self.in_rate * 1000.0;
        self.ear.as_ref().map_or(period, |e| period.max(e.latency_ms()))
    }

    /// Forget all audio and restart time at zero. Call after a device change or a dropout.
    pub fn reset(&mut self) {
        self.hist.fill(0.0);
        self.hp.reset();
        (self.hist_pos, self.phase, self.fill, self.base) = (0, 0, 0, 0);
        self.next_end = self.window as f64;
        self.voiced = false;
        self.line_count = 0;
        self.floor_db = -75.0;
        (self.heard, self.since_heard) = (NOTHING, 0);
        if let Some(ear) = &mut self.ear {
            ear.reset();
        }
    }

    fn fir_delay(&self) -> f64 {
        (self.fir.len() / 2) as f64
    }

    /// Feed any number of mono samples; appends zero or more frames to `out`.
    pub fn push(&mut self, mono: &[f32], out: &mut Vec<RawPitch>) {
        let taps = self.fir.len();
        for &s in mono {
            let s = if s.is_finite() { s.clamp(-8.0, 8.0) } else { 0.0 };
            if let Some(ear) = &mut self.ear {
                ear.push(s);
            }
            self.hist[self.hist_pos] = s;
            self.hist[self.hist_pos + taps] = s;
            self.hist_pos = (self.hist_pos + 1) % taps;
            self.phase += 1;
            if self.phase < self.decim {
                continue;
            }
            self.phase = 0;
            let recent = &self.hist[self.hist_pos..self.hist_pos + taps];
            let y: f32 = dot(recent, &self.fir);
            if self.fill == self.buf.len() {
                let drop = self.fill - self.window;
                self.buf.copy_within(drop.., 0);
                self.fill = self.window;
                self.base += drop as u64;
            }
            self.buf[self.fill] = self.hp.run(y);
            self.fill += 1;
            let end = self.base + self.fill as u64;
            if end as f64 >= self.next_end {
                self.next_end += self.rate * HOP_MS / 1000.0;
                let frame = self.analyse(end);
                out.push(frame);
            }
        }
    }

    fn analyse(&mut self, end: u64) -> RawPitch {
        let w = self.window;
        let x = &self.buf[self.fill - w..self.fill];
        let energy: f64 = x.iter().map(|v| (*v as f64) * (*v as f64)).sum();
        let rms_db = power_db((energy / w as f64) as f32);
        // Internal sample k sits at input index (k + 1) * decim - 1, minus the FIR delay.
        let centre = (end as f64 - w as f64 / 2.0) * self.decim as f64 - self.fir_delay();
        let mut frame =
            RawPitch { t_ms: centre / self.in_rate * 1000.0, midi: None, confidence: 0.0, rms_db };

        let gate = self.gate_db.max((self.floor_db + 8.0).min(-35.0))
            - if self.voiced { 3.0 } else { 0.0 };
        if let Some(ear) = &mut self.ear {
            if rms_db <= gate - 3.0 {
                (self.heard, self.since_heard) = (NOTHING, 0);
            } else if self.since_heard == 0 {
                self.heard = ear.listen(frame.t_ms);
            }
            self.since_heard = (self.since_heard + 1) % EAR_EVERY;
        }
        let sure = self.heard.confidence;
        let best = if rms_db > gate - 3.0 && energy > 0.0 { self.find_pitch(energy) } else { None };
        let clarity = best.map_or(0.0, |b| b.1);
        let wanted = best.is_some_and(|b| self.is_expected(hz_to_midi(b.0)));
        let (on, off) = if wanted {
            (EXPECTED_ON, EXPECTED_ON)
        } else if self.ear.is_some() {
            (ALONE - ALONE_BELIEF * sure, ALONE - 0.05 - ALONE_BELIEF * sure)
        } else {
            (VOICE_ON, VOICE_OFF)
        };
        let sung = best.is_some()
            && (clarity >= EAR_PERIOD || sure >= EAR_CERTAIN)
            && sure >= if self.voiced { EAR_OFF } else { EAR_ON };
        if clarity < 0.55 && sure < EAR_OFF {
            // Only noise-like frames teach the floor, so long notes never raise it.
            let k = if rms_db < self.floor_db { 0.2 } else { 0.01 };
            self.floor_db += k * (rms_db - self.floor_db);
        }
        // A window that only touches a note must not report it: the 16 ms around the reported
        // instant need sound of their own. Keeps onsets and releases within a few ms of the truth.
        let edge = w * 3 / 10;
        let core = &self.buf[self.fill - w + edge..self.fill - edge];
        let core_db = power_db(core.iter().map(|v| v * v).sum::<f32>() / core.len() as f32);
        self.voiced = rms_db > gate
            && core_db > rms_db - 15.0
            && (sung || clarity >= if self.voiced { off } else { on });
        if let (true, Some((hz, _))) = (self.voiced, best) {
            let midi = hz_to_midi(hz);
            frame.midi = Some(midi);
            frame.confidence =
                ((clarity - 0.55) / 0.4).max(if sung { sure } else { 0.0 }).clamp(0.05, 1.0);
            self.since_voiced = 0;
        } else {
            self.since_voiced += 1;
            if self.since_voiced > 8 {
                self.line_count = 0;
            }
        }
        frame
    }

    fn is_expected(&self, midi: f32) -> bool {
        self.expected.iter().any(|e| ((midi - e + 6.0).rem_euclid(12.0) - 6.0).abs() < NEAR)
    }

    /// Returns (frequency, clarity).
    fn find_pitch(&mut self, energy: f64) -> Option<(f32, f32)> {
        let w = self.window;
        let x = &self.buf[self.fill - w..self.fill];
        self.time[..w].copy_from_slice(x);
        self.time[w..].fill(0.0);
        self.fft.forward(&self.time, &mut self.spec);
        for s in &mut self.spec {
            *s = C32::new(s.norm_sqr(), 0.0);
        }
        self.fft.inverse(&mut self.spec, &mut self.time);
        let mut m = 2.0 * energy;
        self.nsdf[0] = 1.0;
        for lag in 1..self.nsdf.len() {
            m -= (x[lag - 1] as f64).powi(2) + (x[w - lag] as f64).powi(2);
            self.nsdf[lag] =
                if m > energy * 1e-6 { (2.0 * self.time[lag] as f64 / m) as f32 } else { 0.0 };
        }

        let heard = (self.heard.confidence >= EAR_OFF).then_some(self.heard);
        // Its own pitch, with as much of a period as there is.
        let given = |d: &Self, h: Heard| {
            let hz = midi_to_hz(h.midi);
            (hz, d.interp((d.rate as f32 / hz).min((d.nsdf.len() - 1) as f32)).clamp(0.0, 1.0))
        };
        let n = &self.nsdf;
        // Skip the lobe around lag zero.
        let Some(start) = (1..self.max_lag).find(|&i| n[i] < 0.2 || n[i] > n[i - 1]) else {
            return heard.map(|h| given(self, h));
        };
        let start = start.max(self.min_lag);
        let mut best: Option<(usize, f32)> = None;
        let mut lines = [(0.0f32, f32::NEG_INFINITY); LINES];
        let mut count = 0;
        let mut wanted: Option<(usize, f32)> = None;
        let top = (start..=self.max_lag)
            .filter(|&i| n[i] >= n[i - 1] && n[i] > n[i + 1])
            .map(|i| n[i])
            .fold(0.0f32, f32::max);
        let doubt = (1.0 - top).max(0.0);
        // A nearly perfect period that the ear's note does not have: a low voice with a weak
        // fundamental, heard an octave up.
        let heard = heard.filter(|h| {
            let at = self.rate as f32 / midi_to_hz(h.midi);
            let own = (at * 0.965) as usize..=((at * 1.035) as usize + 1).min(self.max_lag);
            top < PERFECT || own.map(|i| n[i]).fold(0.0, f32::max) > top - LACKING
        });
        let cost = OCTAVE_COST + DOUBT_COST * doubt;
        let leap = LEAP * (LEAP_CLEAN + doubt / LEAP_DOUBT).min(1.0);
        for i in start..=self.max_lag {
            if n[i] < 0.4 || n[i] < n[i - 1] || n[i] <= n[i + 1] {
                continue;
            }
            // Parabolic height, so short periods are not underrated by coarse sampling.
            let (a, b, c) = (n[i - 1], n[i], n[i + 1]);
            let curve = a - 2.0 * b + c;
            let height = if curve < 0.0 { b - (a - c) * (a - c) / (8.0 * curve) } else { b };
            if height >= EXPECTED_ON
                && self.is_expected(hz_to_midi(self.rate as f32 / i as f32))
                && wanted.is_none_or(|b| height - OCTAVE_COST * (i as f32 / b.0 as f32).log2() > b.1)
                // A sound also repeats after two or three of its periods, which would be another
                // note.
                && !(2..=6).any(|k| {
                    let at = i as f32 / k as f32;
                    at >= self.min_lag as f32 && ((at - 1.0) as usize..=(at + 1.0) as usize + 1).any(|j| n[j] > height * MULTIPLE)
                })
            {
                wanted = Some((i, height));
            }
            let midi = hz_to_midi(self.rate as f32 / i as f32);
            let past = self.lines[..self.line_count]
                .iter()
                .map(|l| {
                    l.1 - leap
                        * (((midi - l.0).abs() - GLIDE.0) / (GLIDE.1 - GLIDE.0)).clamp(0.0, 1.0)
                })
                .fold(f32::NEG_INFINITY, f32::max);
            let away = heard.map_or(0.0, |h| {
                EAR_PULL
                    * h.confidence
                    * (((midi - h.midi).abs() - EAR_NEAR) / (EAR_FAR - EAR_NEAR)).clamp(0.0, 1.0)
            });
            let score = height.min(1.0) - away - cost * (i as f32 / self.min_lag as f32).log2()
                + if self.line_count > 0 { MEMORY * past } else { 0.0 };
            if best.is_none_or(|b| score > b.1) {
                best = Some((i, score));
            }
            // Keep the strongest.
            let at = if count < LINES {
                count += 1;
                count - 1
            } else {
                (0..LINES).min_by(|a, b| lines[*a].1.total_cmp(&lines[*b].1)).unwrap_or(0)
            };
            if score > lines[at].1 {
                lines[at] = (midi, score);
            }
        }
        if let Some((_, top)) = best {
            // Relative to the best, so that nothing grows without end.
            lines[..count].iter_mut().for_each(|l| l.1 -= top);
            (self.lines, self.line_count) = (lines, count);
        }
        let Some((lag, _)) = wanted.or(best) else { return heard.map(|h| given(self, h)) };
        let mut pos = lag as f32;
        // Wide steps: the peak is symmetric, and dividing by a small step amplifies interpolation
        // error.
        for step in [1.0f32, 0.8, 0.8] {
            let (a, b, c) = (self.interp(pos - step), self.interp(pos), self.interp(pos + step));
            let curve = a - 2.0 * b + c;
            if curve < 0.0 {
                pos += (0.5 * step * (a - c) / curve).clamp(-0.75, 0.75);
            }
        }
        let hz = self.rate as f32 / pos;
        if let (Some(h), None) = (heard, wanted)
            && (hz_to_midi(hz) - h.midi).abs() > EAR_TRUST
        {
            return Some(given(self, h));
        }
        (MIN_HZ * 0.98..=MAX_HZ * 1.02)
            .contains(&hz)
            .then(|| (hz, self.interp(pos).clamp(0.0, 1.0)))
    }

    /// Band-limited interpolation of the NSDF.
    fn interp(&self, pos: f32) -> f32 {
        let i = pos.floor();
        let frac = pos - i;
        let i = i as isize;
        if frac < 1e-5 {
            return self.nsdf[i as usize];
        }
        let s = (std::f32::consts::PI * frac).sin() / std::f32::consts::PI;
        let half = SINC_HALF as isize;
        let (mut acc, mut norm) = (0.0, 0.0);
        for k in (1 - half)..=half {
            let d = frac - k as f32;
            let sign = if k & 1 == 0 { 1.0 } else { -1.0 };
            let window = 0.5 + 0.5 * (std::f32::consts::PI * d / half as f32).cos();
            let c = sign * s / d * window;
            acc += c * self.nsdf[(i + k).unsigned_abs().min(self.nsdf.len() - 1)];
            norm += c;
        }
        acc / norm
    }
}

/// Unrolled so it vectorises without fast-math.
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let tail: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + tail
}

struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Biquad {
    fn high_pass(hz: f64, rate: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let alpha = w.sin() / std::f64::consts::SQRT_2;
        let (c, a0) = (w.cos(), 1.0 + alpha);
        let b = ((1.0 + c) / 2.0 / a0) as f32;
        Self {
            b: [b, -2.0 * b, b],
            a: [(-2.0 * c / a0) as f32, ((1.0 - alpha) / a0) as f32],
            z: [0.0; 2],
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        // Keep denormals out of the recursion.
        if y.abs() < 1e-20 { 0.0 } else { y }
    }
    fn reset(&mut self) {
        self.z = [0.0; 2];
    }
}
