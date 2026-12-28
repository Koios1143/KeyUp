//! Synthetic voices, songs, rooms and singers. Everything is seeded and generated here.
#![allow(dead_code)]

use kara_core::*;
use kara_dsp::*;
use std::f32::consts::PI;

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Self(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..20 {
            r.uniform();
        }
        r
    }
    pub fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.uniform()
    }
    pub fn normal(&mut self) -> f32 {
        (-2.0 * self.uniform().max(1e-9).ln()).sqrt() * (2.0 * PI * self.uniform()).cos()
    }
}

/// Harmonic voice with vowel formants. `contour(t_seconds)` gives (midi, amplitude); NaN is
/// silence.
pub fn voice(sr: f32, seconds: f32, contour: impl Fn(f32) -> (f32, f32)) -> Vec<f32> {
    const FORMANTS: [(f32, f32, f32); 4] =
        [(650.0, 90.0, 1.0), (1100.0, 110.0, 0.5), (2600.0, 160.0, 0.2), (3400.0, 200.0, 0.1)];
    let mut phase = 0.0f64;
    let mut level = 0.0f32;
    (0..(sr * seconds) as usize)
        .map(|i| {
            let (midi, amp) = contour(i as f32 / sr);
            let hz = if midi.is_nan() { 0.0 } else { midi_to_hz(midi) };
            // 5 ms attack and release
            level += (if midi.is_nan() { 0.0 } else { amp } - level) / (0.005 * sr);
            if hz == 0.0 {
                return 0.0;
            }
            phase = (phase + hz as f64 / sr as f64).fract();
            let mut y = 0.0;
            let mut h = 1;
            while (h as f32) * hz < (0.45 * sr).min(8000.0) && h <= 40 {
                let f = h as f32 * hz;
                let shape: f32 =
                    FORMANTS.iter().map(|(c, b, g)| g / (1.0 + ((f - c) / b).powi(2))).sum::<f32>()
                        + 0.08;
                y += shape / h as f32
                    * (2.0 * PI * (h as f64 * phase).fract() as f32 + 0.7 * h as f32).sin();
                h += 1;
            }
            y * level * 0.5
        })
        .collect()
}

pub fn detect(sr: f32, audio: &[f32]) -> Vec<RawPitch> {
    let mut d = PitchDetector::listening(sr);
    let mut out = vec![];
    for c in audio.chunks(128) {
        d.push(c, &mut out);
    }
    out
}

pub fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
pub fn add_noise(x: &mut [f32], level: f32, seed: u64) {
    let mut r = Rng::new(seed);
    for v in x {
        *v += level * r.normal();
    }
}

/// A verse/chorus song: 6–8 notes per line, a held last note, louder choruses, and its reference.
pub fn song(seed: u64, lines: usize) -> (Chart, F0Track) {
    const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let mut r = Rng::new(seed);
    let (mut t, mut degree) = (1000u32, 3i32);
    let (mut out, mut notes) = (vec![], vec![]);
    let mut loud = vec![];
    for l in 0..lines {
        let start = t;
        let chorus = (l / 4) % 2 == 1;
        let count = 6 + (r.uniform() * 3.0) as usize;
        for k in 0..count {
            let last = k + 1 == count;
            let ms = if last {
                r.range(900.0, 1500.0)
            } else {
                [220.0, 300.0, 300.0, 450.0, 600.0][(r.uniform() * 5.0) as usize]
            } as u32;
            degree = (degree + (r.uniform() * 7.0) as i32 - 3).clamp(0, 9);
            let midi = 57 + SCALE[(degree % 7) as usize] + 12 * (degree / 7);
            let db = if chorus { -12.0 } else { -19.0 }
                + if last { 2.0 } else { 0.0 }
                + r.range(-1.5, 1.5)
                + (k as f32 - 3.0) * 0.5;
            // Syllables are separated by a short gap about half the time.
            let gap = if !last && r.uniform() < 0.5 { 40 } else { 0 };
            notes.push(Note {
                start_ms: t,
                end_ms: t + ms - gap,
                midi: midi as f32,
                part: Part::A,
                line: Some(l as u32),
                token: Some(k as u32),
                confidence: 0.9,
            });
            loud.push((t, t + ms, db));
            t += ms;
        }
        out.push(Line {
            id: format!("L{l}"),
            start_ms: start,
            end_ms: t,
            part: Part::A,
            background: false,
            spoken: None,
            tokens: vec![],
            translations: Default::default(),
            origin: LyricOrigin::User,
            confidence: 1.0,
        });
        t += 700;
    }
    let hop = 10.0;
    let n = (t as f32 / hop) as usize + 200;
    let (mut cents, mut db) = (vec![0u16; n], vec![-90i8; n]);
    for ((a, b, l), note) in loud.iter().zip(&notes) {
        for i in (*a / 10)..(*b / 10) {
            cents[i as usize] = (note.midi * 100.0) as u16;
            db[i as usize] = *l as i8;
        }
    }
    let chart = Chart {
        version: 1,
        song_id: format!("synthetic-{seed}"),
        lines: out,
        notes,
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    };
    (chart, F0Track { hop_ms: hop, cents, rms_db: db })
}

/// How somebody sings the chart. Pitch errors in cents, times in ms.
#[derive(Clone)]
pub struct Style {
    pub note_sd: f32,
    pub drift_sd: f32,
    pub jitter_sd: f32,
    pub timing_sd: f32,
    pub glide_ms: f32,
    /// Fraction of long notes with vibrato, and its peak-to-peak size.
    pub vibrato: (f32, f32),
    pub scoops: f32,
    /// How much of the original dynamics is followed, plus random dB.
    pub dynamics: (f32, f32),
    pub miss: f32,
    /// Fraction of long notes let go early.
    pub cut: f32,
    pub transpose: f32,
}
pub const PERFECT: Style = Style {
    note_sd: 6.0,
    drift_sd: 4.0,
    jitter_sd: 2.0,
    timing_sd: 10.0,
    glide_ms: 50.0,
    vibrato: (0.8, 90.0),
    scoops: 0.1,
    dynamics: (0.95, 0.4),
    miss: 0.0,
    cut: 0.0,
    transpose: 0.0,
};
pub const AMATEUR: Style = Style {
    note_sd: 34.0,
    drift_sd: 18.0,
    jitter_sd: 8.0,
    timing_sd: 32.0,
    glide_ms: 80.0,
    vibrato: (0.25, 60.0),
    scoops: 0.12,
    dynamics: (0.55, 1.3),
    miss: 0.025,
    cut: 0.2,
    transpose: 0.0,
};
pub const POOR: Style = Style {
    note_sd: 110.0,
    drift_sd: 45.0,
    jitter_sd: 15.0,
    timing_sd: 70.0,
    glide_ms: 140.0,
    vibrato: (0.0, 0.0),
    scoops: 0.3,
    dynamics: (0.1, 2.0),
    miss: 0.1,
    cut: 0.6,
    transpose: 0.0,
};

pub fn sing(chart: &Chart, f0: &F0Track, s: &Style, seed: u64) -> Vec<PitchFrame> {
    let mut r = Rng::new(seed ^ 0xABCD);
    let end = chart.notes.last().unwrap().end_ms as usize / 10 + 60;
    let mut out: Vec<PitchFrame> = (0..end)
        .map(|i| PitchFrame {
            t_ms: i as f64 * 10.0 + 3.0,
            midi: None,
            confidence: 0.0,
            rms_db: -72.0,
        })
        .collect();
    let mut prev: Option<(f32, usize)> = None;
    let notes = &chart.notes;
    for (k, n) in notes.iter().enumerate() {
        if r.uniform() < s.miss {
            prev = None;
            continue;
        }
        let long = n.end_ms - n.start_ms > 600;
        let slide = if matches!(prev, Some((_, e)) if e + 6 >= n.start_ms as usize / 10) {
            s.glide_ms / 2.0
        } else {
            0.0
        };
        let a = ((n.start_ms as f32 - slide + s.timing_sd * r.normal()) / 10.0).max(0.0) as usize;
        let next = notes.get(k + 1).map(|n| n.start_ms as usize / 10).unwrap_or(usize::MAX);
        let mut b = n.end_ms as usize / 10 + if next > n.end_ms as usize / 10 + 20 { 4 } else { 0 };
        if long && r.uniform() < s.cut {
            b = a + ((b - a) as f32 * r.range(0.5, 0.8)) as usize;
        }
        let off = s.note_sd / 100.0 * r.normal();
        let vib = long && r.uniform() < s.vibrato.0;
        let scoop = r.uniform() < s.scoops;
        let (rate, slope) = (r.range(5.0, 6.6), s.drift_sd / 100.0 * r.normal());
        let db0 = f0.rms_db[(n.start_ms / 10 + 3) as usize] as f32;
        let db = -26.0 + s.dynamics.0 * (db0 + 16.0) + s.dynamics.1 * r.normal();
        let len = b.saturating_sub(a).max(1);
        for (i, frame) in out.iter_mut().enumerate().take(b).skip(a) {
            let t = (i - a) as f32 * 0.01;
            let mut m = n.midi
                + s.transpose
                + off
                + slope * 2.0 * ((i - a) as f32 / len as f32 - 0.5)
                + s.jitter_sd / 100.0 * r.normal();
            if vib && t > 0.25 {
                m += s.vibrato.1 / 200.0 * (2.0 * PI * rate * (t - 0.25)).sin();
            }
            let g = (t * 1000.0 / s.glide_ms).min(1.0);
            match prev {
                // The slide is centred on the written boundary.
                Some((p, e)) if e + 6 >= a => m = p + (m - p) * (0.5 - 0.5 * (PI * g).cos()),
                _ if scoop => m -= 1.8 * (1.0 - (t / 0.13).min(1.0)),
                _ => {}
            }
            *frame = PitchFrame {
                t_ms: i as f64 * 10.0 + 3.0,
                midi: Some(m),
                confidence: 0.9,
                rms_db: db + 0.5 * r.normal(),
            };
        }
        prev = Some((n.midi + s.transpose + off, b));
    }
    out
}

pub fn score(
    chart: &Chart,
    f0: Option<&F0Track>,
    key: i8,
    d: Difficulty,
    frames: &[PitchFrame],
) -> ScoreResult {
    let mut s = Scorer::new(chart, Part::A, key, d);
    if let Some(f) = f0 {
        s = s.with_reference(f);
    }
    for f in frames {
        s.push(f.clone());
    }
    s.finish()
}

/// Speaker-to-microphone response: delay, direct sound and a decaying diffuse tail.
pub fn room(sr: f32, delay_ms: f32, rt60: f32, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    let d = (sr * delay_ms / 1000.0) as usize;
    let n = (sr * rt60 * 0.9) as usize;
    let mut h = vec![0.0; d + n];
    for (i, v) in h[d..].iter_mut().enumerate() {
        let t = i as f32 / sr;
        *v = 0.02 * r.normal() * (-6.9 * t / rt60).exp();
    }
    h[d] += 0.5;
    h[d + (0.0031 * sr) as usize] += 0.22;
    h[d + (0.0074 * sr) as usize] -= 0.15;
    h
}
/// Direct convolution (test signals are short and low rate).
pub fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    let mut y = vec![0.0f32; x.len()];
    for (i, k) in h.iter().enumerate() {
        if *k != 0.0 && i < x.len() {
            for (o, v) in y[i..].iter_mut().zip(x) {
                *o += k * v;
            }
        }
    }
    y
}

/// Stereo backing: saw chords panned apart, bass, and noise drums.
pub fn backing(sr: f32, seconds: f32, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let mut r = Rng::new(seed);
    let n = (sr * seconds) as usize;
    let (mut l, mut rr) = (vec![0.0; n], vec![0.0; n]);
    let chords = [[45, 57, 60, 64], [41, 53, 57, 60], [48, 55, 60, 64], [43, 55, 59, 62]];
    let mut ph = [0.0f32; 4];
    for i in 0..n {
        let t = i as f32 / sr;
        let c = chords[(t / 1.6) as usize % 4];
        for (k, m) in c.iter().enumerate() {
            ph[k] = (ph[k] + midi_to_hz(*m as f32) / sr).fract();
            let v = (2.0 * ph[k] - 1.0) * 0.06;
            let pan = [0.5, 0.2, 0.8, 0.45][k];
            l[i] += v * (1.0 - pan);
            rr[i] += v * pan;
        }
        let beat = (t / 0.4).fract() * 0.4;
        let snare = 0.25 * r.normal() * (-beat * 40.0).exp();
        l[i] += snare * 0.6;
        rr[i] += snare * 0.4 + 0.03 * r.normal() * (-((t / 0.2).fract() * 0.2) * 60.0).exp();
    }
    (l, rr)
}
