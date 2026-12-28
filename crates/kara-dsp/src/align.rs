//! How late a recorded voice is against the song, for recordings whose latency was not measured, or
//! measured wrongly.
//!
//! Two things in a recording tell. What the microphone picked up of the loudspeakers was delayed by
//! the devices alone, so it gives the technical delay exactly ([`Leak`]). The voice itself also
//! contains the habits of the singer: somebody who is always 30 ms behind the beat cannot be told
//! from somebody whose microphone is 30 ms late ([`sung_lag`]).

use crate::fft::{C32, RealFft};
use crate::pitch::RawPitch;

const RATE: f64 = 48_000.0;
/// Delays that are searched for, both ways.
const REACH_MS: f64 = 620.0;

const SIZE: usize = 8192;
const HOP: usize = SIZE / 2;
/// How many hops the music may lie before or after the microphone.
const REACH: usize = 7;
/// 150 Hz to 12 kHz. There is little of the voice at the upper end, so the music shows there.
const BINS: std::ops::Range<usize> = 26..2048;
/// Frames that are looked at together, 12 s. The clocks of two devices drift apart, so longer
/// pieces would blur.
const PIECE: usize = 140;
const LAGS: usize = 2 * REACH * HOP + SIZE;
/// A peak in noise reaches 6.
const CLEAR: f32 = 10.0;
/// How high the second best delay may be, compared to the best. Music repeats itself with every
/// beat.
const RIVAL: f32 = 0.6;
/// Delays closer than this are the same one, in ms: reflections in the room.
const SAME_MS: f64 = 12.0;

/// Finds the music in a microphone, also far below the voice.
pub struct Leak {
    fft: RealFft,
    window: Vec<f32>,
    time: Vec<f32>,
    spec: Vec<C32>,
    mic: Vec<f32>,
    music: Vec<f32>,
    /// Phases of the last frames, `count % (REACH + 1)` is the next.
    mics: Vec<Vec<C32>>,
    musics: Vec<Vec<C32>>,
    /// Usual level of the music in every bin.
    usual: Vec<f32>,
    count: usize,
    /// Cross spectra of this piece, for every distance in hops.
    cross: Vec<Vec<C32>>,
    sum: Vec<f32>,
}
/// A delay in the music that a microphone picked up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leaked {
    /// Positive when the microphone is late.
    pub lag_ms: f64,
    /// Height of the peak over the noise, and of the next best one.
    pub height: f32,
    pub rival: f32,
}
impl Leaked {
    pub fn is_clear(&self) -> bool {
        self.height >= CLEAR && self.rival <= self.height * RIVAL
    }
}
impl Default for Leak {
    fn default() -> Self {
        Self::new()
    }
}
impl Leak {
    pub fn new() -> Self {
        let fft = RealFft::new(SIZE);
        let phases = || vec![vec![C32::ZERO; BINS.end]; REACH + 1];
        Self {
            window: (0..SIZE)
                .map(|i| (std::f32::consts::PI * (i as f32 + 0.5) / SIZE as f32).sin().powi(2))
                .collect(),
            time: vec![0.0; SIZE],
            spec: vec![C32::ZERO; fft.bins()],
            fft,
            mic: vec![],
            music: vec![],
            mics: phases(),
            musics: phases(),
            usual: vec![0.0; BINS.end],
            count: 0,
            cross: vec![vec![C32::ZERO; BINS.end]; 2 * REACH + 1],
            sum: vec![0.0; LAGS],
        }
    }
    /// Both mono with 48 kHz, equally long, from the same place in the song.
    pub fn push(&mut self, mic: &[f32], music: &[f32]) {
        self.mic.extend_from_slice(mic);
        self.music.extend_from_slice(music);
        let mut at = 0;
        while at + SIZE <= self.mic.len().min(self.music.len()) {
            self.frame(at);
            at += HOP;
        }
        self.mic.drain(..at);
        self.music.drain(..at);
    }
    fn spectrum(&mut self, at: usize, mic: bool) {
        let x = if mic { &self.mic } else { &self.music };
        for ((t, x), w) in self.time.iter_mut().zip(&x[at..at + SIZE]).zip(&self.window) {
            *t = x * w;
        }
        self.fft.forward(&self.time, &mut self.spec);
    }
    fn frame(&mut self, at: usize) {
        let slots = REACH + 1;
        let now = self.count % slots;
        // Only the phase of the microphone counts: the voice is loud in few bins, and the music is
        // in all of them.
        self.spectrum(at, true);
        for i in BINS {
            let e = self.spec[i].norm_sqr();
            self.mics[now][i] =
                if e > 1e-12 { self.spec[i].scale(1.0 / e.sqrt()) } else { C32::ZERO };
        }
        self.spectrum(at, false);
        for i in BINS {
            let e = self.spec[i].norm_sqr().sqrt();
            let u = &mut self.usual[i];
            *u = if self.count == 0 { e } else { *u + (e - *u) * 0.02 };
            self.musics[now][i] = if e > 1e-5 {
                self.spec[i].scale((e / u.max(1e-5)).sqrt().min(2.0) / e)
            } else {
                C32::ZERO
            };
        }
        for (k, cross) in self.cross.iter_mut().enumerate() {
            let back = k.abs_diff(REACH);
            if back > self.count {
                continue;
            }
            let then = (self.count - back) % slots;
            let (mic, music) = if k >= REACH {
                (&self.mics[now], &self.musics[then])
            } else {
                (&self.mics[then], &self.musics[now])
            };
            for ((c, a), b) in cross[BINS].iter_mut().zip(&mic[BINS]).zip(&music[BINS]) {
                *c += *a * b.conj();
            }
        }
        self.count += 1;
        if self.count.is_multiple_of(PIECE) {
            self.piece();
        }
    }
    fn piece(&mut self) {
        let mut lags = vec![0.0f32; LAGS];
        for (k, cross) in self.cross.iter_mut().enumerate() {
            self.spec.fill(C32::ZERO);
            self.spec[..BINS.end].copy_from_slice(cross);
            cross.fill(C32::ZERO);
            self.fft.inverse(&mut self.spec, &mut self.time);
            // The second half are negative times.
            for (l, t) in
                lags[k * HOP..].iter_mut().zip(self.time[HOP..].iter().chain(&self.time[..HOP]))
            {
                *l += t;
            }
        }
        // The loudspeaker may be connected the wrong way round.
        for (s, l) in self.sum.iter_mut().zip(lags) {
            *s += l.abs();
        }
    }
    /// The best delay, however doubtful, see [`Leaked::is_clear`].
    pub fn finish(mut self) -> Option<Leaked> {
        if self.count % PIECE >= PIECE / 3 || self.count < PIECE {
            self.piece();
        }
        let lag = |i: usize| (i as f64 - (REACH * HOP + HOP) as f64) * 1000.0 / RATE;
        let near: Vec<(f64, f32)> = self
            .sum
            .iter()
            .enumerate()
            .map(|(i, s)| (lag(i), *s))
            .filter(|x| x.0.abs() <= REACH_MS)
            .collect();
        let mut v: Vec<f32> = near.iter().map(|x| x.1).collect();
        let middle = median(&mut v);
        let mut d: Vec<f32> = near.iter().map(|x| (x.1 - middle).abs()).collect();
        let spread = median(&mut d) * 1.4826;
        if spread <= 0.0 {
            return None;
        }
        let best = near.iter().fold((0.0, 0.0), |b, x| if x.1 > b.1 { *x } else { b });
        let rival =
            near.iter().filter(|x| (x.0 - best.0).abs() > SAME_MS).fold(0.0f32, |b, x| b.max(x.1));
        Some(Leaked {
            lag_ms: best.0,
            height: (best.1 - middle) / spread,
            rival: (rival - middle) / spread,
        })
    }
}

const STEP_MS: f64 = 5.0;
/// Pitches further apart than this have nothing to do with each other, in semitones.
const NEAR: f32 = 1.5;
/// Quieter than the usual level of the voice by this much is not the singer.
const RANGE_DB: f32 = 28.0;
/// Length of the pieces that are left out in turn, to see whether the delay depends on a few notes.
const BLOCK_MS: f64 = 4000.0;
const GROUPS: usize = 8;

/// How late somebody sings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sung {
    /// Positive when late. Includes the habits of the singer.
    pub lag_ms: f64,
    /// How well the singing fits the melody there, 0–1, and at the best delay far away from it.
    pub fit: f32,
    pub rival: f32,
    /// Uncertainty of `lag_ms`, without the habits.
    pub error_ms: f64,
    /// How long somebody sang.
    pub sung_ms: f64,
}
impl Sung {
    /// The singing follows the melody well enough to tell when.
    pub fn is_clear(&self) -> bool {
        self.sung_ms >= 8000.0
            && self.fit >= 0.3
            && self.rival <= self.fit * 0.88
            && self.error_ms <= 15.0
    }
}
/// Compares the pitch line of a voice with that of the original singer, in any octave. `melody` is
/// asked for the pitch that belongs to a time in the recording (ms).
pub fn sung_lag(voice: &[RawPitch], melody: impl Fn(f64) -> Option<f32>) -> Option<Sung> {
    let mut db: Vec<f32> = voice.iter().filter(|f| f.midi.is_some()).map(|f| f.rms_db).collect();
    let end = voice.last()?.t_ms;
    if db.is_empty() {
        return None;
    }
    let i = db.len() * 4 / 5;
    let floor = *db.select_nth_unstable_by(i, f32::total_cmp).1 - RANGE_DB;
    let line: Vec<f32> = (0..=(end / STEP_MS) as usize)
        .map(|i| melody(i as f64 * STEP_MS).unwrap_or(f32::NAN))
        .collect();
    let reach = (REACH_MS / STEP_MS) as i64;
    // Of every group: the fit at every delay.
    let mut fits = vec![vec![0.0f32; 2 * reach as usize + 1]; GROUPS];
    let mut frames = [0usize; GROUPS];
    for (f, midi) in voice.iter().filter(|f| f.rms_db > floor).filter_map(|f| Some((f, f.midi?))) {
        let g = (f.t_ms / BLOCK_MS) as usize % GROUPS;
        frames[g] += 1;
        let at = (f.t_ms / STEP_MS).round() as i64;
        for (k, fit) in fits[g].iter_mut().enumerate() {
            let Some(m) = usize::try_from(at + reach - k as i64).ok().and_then(|i| line.get(i))
            else {
                continue;
            };
            let d = midi - m;
            let d = (d - 12.0 * (d / 12.0).round()).abs();
            if d < NEAR {
                *fit += 1.0 - d / NEAR;
            }
        }
    }
    let all = frames.iter().sum::<usize>();
    if all == 0 {
        return None;
    }
    let total = |without: usize| {
        (0..=2 * reach as usize)
            .map(|k| {
                fits.iter().enumerate().filter(|(g, _)| *g != without).map(|(_, f)| f[k]).sum()
            })
            .collect::<Vec<f32>>()
    };
    let curve = total(GROUPS);
    let (lag, best) = top(&curve);
    let far = (150.0 / STEP_MS) as usize;
    let rival = curve
        .iter()
        .enumerate()
        .filter(|(k, _)| k.abs_diff(best) > far)
        .fold(0.0f32, |b, x| b.max(*x.1));
    let used: Vec<f64> = (0..GROUPS).filter(|g| frames[*g] > 0).map(|g| top(&total(g)).0).collect();
    let n = used.len() as f64;
    let mean = used.iter().sum::<f64>() / n;
    let error = if used.len() < 3 {
        f64::INFINITY
    } else {
        ((n - 1.0) / n * used.iter().map(|l| (l - mean).powi(2)).sum::<f64>()).sqrt()
    };
    let ms = |k: f64| (k - reach as f64) * STEP_MS;
    Some(Sung {
        lag_ms: ms(lag),
        fit: curve[best] / all as f32,
        rival: rival / all as f32,
        error_ms: error * STEP_MS,
        sung_ms: all as f64 * crate::HOP_MS,
    })
}
/// Middle of the rounded top of a curve, and where it is highest.
fn top(curve: &[f32]) -> (f64, usize) {
    let best = (0..curve.len()).fold(0, |b, i| if curve[i] > curve[b] { i } else { b });
    let floor = curve[best] * 0.985;
    let (mut sum, mut weight) = (0.0, 0.0);
    for (i, y) in curve.iter().enumerate().take(best + 13).skip(best.saturating_sub(12)) {
        let w = (y - floor).max(0.0) as f64;
        (sum, weight) = (sum + w * i as f64, weight + w);
    }
    (if weight > 0.0 { sum / weight } else { best as f64 }, best)
}
fn median(v: &mut [f32]) -> f32 {
    let i = v.len() / 2;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}

#[cfg(test)]
mod tests {
    use super::*;
    const SR: usize = 48_000;
    fn noise(seed: u64) -> impl FnMut() -> f32 {
        let mut s = seed;
        move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 40) as f32 / 8388608.0 - 1.0
        }
    }
    /// Hits at irregular times, or the same hit four times a second.
    fn music(secs: usize, regular: bool) -> Vec<f32> {
        let (mut n, mut e, mut next) = (noise(1), 0.0, 0);
        let hit: Vec<f32> = (0..SR / 4).map(|_| n()).collect();
        (0..secs * SR)
            .map(|i| {
                if i == next {
                    (e, next) = (
                        0.4,
                        i + if regular { SR / 4 } else { 6000 + (n().abs() * 20_000.0) as usize },
                    );
                }
                e *= 0.9998;
                e * if regular { hit[i % (SR / 4)] } else { n() }
            })
            .collect()
    }
    /// Notes of random length and height, with breaks: (start in ms, end, midi).
    fn melody(secs: usize, seed: u64) -> Vec<(f64, f64, f32)> {
        let (mut n, mut t, mut v) = (noise(seed), 300.0, vec![]);
        while t < secs as f64 * 1000.0 {
            let len = 180.0 + n().abs() as f64 * 500.0;
            v.push((t, t + len, 57.0 + (n().abs() * 14.0).floor()));
            t += len + if n() > 0.6 { 400.0 } else { 0.0 };
        }
        v
    }
    fn at(m: &[(f64, f64, f32)], ms: f64) -> Option<f32> {
        m.iter().find(|x| x.0 <= ms && ms < x.1).map(|x| x.2)
    }
    fn sing(m: &[(f64, f64, f32)], secs: usize, late_ms: f64, up: f32) -> Vec<f32> {
        let (mut phase, mut level, mut hz) = (0.0f32, 0.0f32, 220.0);
        (0..secs * SR)
            .map(|i| {
                let note = at(m, i as f64 / 48.0 - late_ms);
                if let Some(x) = note {
                    hz = crate::midi_to_hz(x + up);
                }
                level += (note.map_or(0.0, |_| 0.2) - level) * 0.002;
                phase = (phase + hz / SR as f32).fract();
                (1..6)
                    .map(|k| (std::f32::consts::TAU * phase * k as f32).sin() / k as f32)
                    .sum::<f32>()
                    * level
            })
            .collect()
    }
    fn late(x: &[f32], ms: f64) -> impl Fn(usize) -> f32 {
        let d = (ms * 48.0) as i64;
        move |i| usize::try_from(i as i64 - d).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0)
    }
    fn leak(mic: &[f32], music: &[f32]) -> Leaked {
        let mut l = Leak::new();
        for (a, b) in mic.chunks(1000).zip(music.chunks(1000)) {
            l.push(a, b);
        }
        l.finish().unwrap()
    }
    fn sung(voice: &[f32], m: &[(f64, f64, f32)]) -> Sung {
        let mut out = vec![];
        crate::PitchDetector::new(SR as f32).push(voice, &mut out);
        sung_lag(&out, |ms| at(m, ms)).unwrap()
    }

    #[test]
    fn music_far_below_the_voice_gives_the_delay() {
        let (song, voice) = (music(40, false), sing(&melody(40, 5), 40, 30.0, 0.0));
        for ms in [-300.0, 0.0, 87.0, 500.0] {
            let (heard, mut n) = (late(&song, ms), noise(9));
            let mic: Vec<f32> =
                voice.iter().enumerate().map(|(i, v)| v - 0.01 * heard(i) + 0.0005 * n()).collect();
            let l = leak(&mic, &song);
            assert!(l.is_clear() && (l.lag_ms - ms).abs() < 1.0, "{ms}: {l:?}");
        }
    }
    #[test]
    fn no_music_or_the_same_beat_all_the_time_is_not_clear() {
        let (song, voice) = (music(40, false), sing(&melody(40, 5), 40, 30.0, 0.0));
        let l = leak(&voice, &song);
        assert!(!l.is_clear(), "{l:?}");
        let beat = music(40, true);
        let heard = late(&beat, 100.0);
        let l = leak(&(0..beat.len()).map(|i| 0.1 * heard(i)).collect::<Vec<_>>(), &beat);
        assert!(!l.is_clear(), "{l:?}");
        assert_eq!(Leak::new().finish(), None);
    }
    #[test]
    fn the_melody_gives_the_delay_in_any_octave() {
        let m = melody(40, 5);
        for (ms, up) in [(-200.0, 0.0), (140.0, -12.3), (420.0, 12.2)] {
            let s = sung(&sing(&m, 40, ms, up), &m);
            assert!(s.is_clear() && (s.lag_ms - ms).abs() < 15.0, "{ms}: {s:?}");
        }
        let s = sung(&sing(&melody(40, 6), 40, 0.0, 0.0), &m);
        assert!(!s.is_clear(), "another song: {s:?}");
        let s = sung(&sing(&m[..8], 40, 100.0, 0.0), &m);
        assert!(!s.is_clear(), "only a few notes: {s:?}");
        assert_eq!(sung_lag(&[], |_| None), None);
    }
}
