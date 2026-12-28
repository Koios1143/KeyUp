//! Tempo, beats, key and the most repeated part of a song, from the mix.

use crate::sections::{Curve, STEP_MS};
use realfft::RealFftPlanner;

pub const RATE: u32 = 22_050;
const HOP: usize = 512;
const HOP_MS: f32 = HOP as f32 * 1000.0 / RATE as f32;
/// Frames of [`Analysis::features`] per second.
const FEATURE_MS: f32 = 500.0;

#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub bpm: Option<f32>,
    pub beats_ms: Vec<u32>,
    /// e.g. "C#m"
    pub key: Option<String>,
    /// Start of the passage that returns most often, if there is one.
    pub highlight_ms: Option<u32>,
    /// For finding the chorus.
    pub curve: Curve,
}

/// CPU-bound, a second or two for a whole song. `x` is mono at [`RATE`].
pub fn analyze(x: &[f32]) -> Analysis {
    const N: usize = 2048;
    if x.len() < RATE as usize * 5 {
        return Analysis::default();
    }
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let window: Vec<f32> =
        (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
    // Bin → pitch class, for 65 Hz to 2 kHz where harmony lives.
    let classes: Vec<Option<usize>> = (0..=N / 2)
        .map(|k| {
            let f = k as f32 * RATE as f32 / N as f32;
            (130.0..2000.0)
                .contains(&f)
                .then(|| (69.0 + 12.0 * (f / 440.0).log2()).round().rem_euclid(12.0) as usize)
        })
        .collect();
    let (mut buf, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
    let mut prev = vec![0.0f32; N / 2 + 1];
    let (mut onset, mut chroma, mut level) = (vec![], vec![], vec![]);
    for frame in x.windows(N).step_by(HOP) {
        for ((b, s), w) in buf.iter_mut().zip(frame).zip(&window) {
            *b = s * w
        }
        if fft.process(&mut buf, &mut spec).is_err() {
            return Analysis::default();
        }
        let (mut flux, mut c, mut e) = (0.0, [0.0f32; 12], 0.0);
        for (k, v) in spec.iter().enumerate() {
            let m = (1.0 + 100.0 * v.norm()).ln();
            flux += (m - prev[k]).max(0.0);
            prev[k] = m;
            if let Some(p) = classes[k] {
                c[p] += v.norm_sqr()
            }
            e += v.norm_sqr();
        }
        onset.push(flux);
        chroma.push(c);
        level.push(e);
    }
    let bpm = tempo(&onset);
    let beats_ms = bpm.map(|b| beats(&onset, b)).unwrap_or_default();
    Analysis {
        bpm,
        beats_ms,
        key: key(&chroma),
        highlight_ms: highlight(&chroma, &level),
        curve: curve(&chroma, &level),
    }
}

/// Onset strength relative to its surroundings.
fn whiten(onset: &[f32]) -> Vec<f32> {
    let w = (400.0 / HOP_MS) as usize;
    let mut sum = 0.0;
    let mut acc = Vec::with_capacity(onset.len() + 1);
    acc.push(0.0f64);
    for v in onset {
        sum += *v as f64;
        acc.push(sum)
    }
    let out: Vec<f32> = onset
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let (a, b) = (i.saturating_sub(w), (i + w + 1).min(onset.len()));
            (v - ((acc[b] - acc[a]) / (b - a) as f64) as f32).max(0.0)
        })
        .collect();
    let rms = (out.iter().map(|v| v * v).sum::<f32>() / out.len().max(1) as f32).sqrt().max(1e-9);
    out.into_iter().map(|v| v / rms).collect()
}

fn tempo(onset: &[f32]) -> Option<f32> {
    let o = whiten(onset);
    let ac = |lag: usize| {
        if lag == 0 || lag >= o.len() {
            0.0
        } else {
            o.iter().zip(&o[lag..]).map(|(a, b)| a * b).sum::<f32>() / (o.len() - lag) as f32
        }
    };
    let max_lag = (60_000.0 / 50.0 / HOP_MS) as usize;
    let r: Vec<f32> = (0..=max_lag * 2 + 2).map(ac).collect();
    let at = |lag: f32| {
        let i = lag as usize;
        if i + 1 >= r.len() {
            return 0.0;
        }
        let f = lag - i as f32;
        r[i] * (1.0 - f) + r[i + 1] * f
    };
    let mut best = (0.0f32, 0.0f32);
    let mut bpm = 55.0f32;
    while bpm <= 200.0 {
        let lag = 60_000.0 / bpm / HOP_MS;
        // People tap between about 80 and 160; this settles most half/double questions.
        let prior = (-0.5 * ((bpm / 115.0).log2() / 0.7).powi(2)).exp();
        let s = (at(lag) + 0.5 * at(lag * 2.0)) * prior;
        if s > best.0 {
            best = (s, bpm)
        }
        bpm += 0.25;
    }
    // Uncorrelated onsets stay near their mean product.
    let mean = o.iter().sum::<f32>() / o.len().max(1) as f32;
    (best.0 > mean * mean * 1.6).then_some(best.1)
}

/// Dynamic programming beat tracking (Ellis 2007).
fn beats(onset: &[f32], bpm: f32) -> Vec<u32> {
    let o = whiten(onset);
    let period = 60_000.0 / bpm / HOP_MS;
    let (lo, hi) = ((period * 0.5) as usize, (period * 2.0) as usize);
    let mut score = o.clone();
    let mut from = vec![usize::MAX; o.len()];
    for i in lo.max(1)..o.len() {
        let mut best = (0.0f32, usize::MAX);
        let (first, last) = (i.saturating_sub(hi), i.saturating_sub(lo.max(1)));
        for (j, before) in score[..=last].iter().enumerate().skip(first) {
            let d = ((i - j) as f32 / period).ln();
            let s = before - 100.0 * d * d;
            if best.1 == usize::MAX || s > best.0 {
                best = (s, j)
            }
        }
        if best.1 != usize::MAX && best.0 > 0.0 {
            score[i] += best.0;
            from[i] = best.1
        }
    }
    let tail = o.len().saturating_sub(hi);
    let Some(mut i) = (tail..o.len()).max_by(|a, b| score[*a].total_cmp(&score[*b])) else {
        return vec![];
    };
    let mut out = vec![];
    loop {
        // Frame `i` is centred N/2 samples after its start.
        out.push((i as f32 * HOP_MS + 1024.0 * 1000.0 / RATE as f32) as u32);
        if from[i] == usize::MAX {
            break;
        }
        i = from[i];
    }
    out.reverse();
    out
}

/// Krumhansl–Kessler key profiles.
fn key(chroma: &[[f32; 12]]) -> Option<String> {
    const MAJOR: [f32; 12] =
        [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f32; 12] =
        [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
    let mut sum = [0.0f32; 12];
    for c in chroma {
        let n: f32 = c.iter().sum();
        if n > 1e-6 {
            for (s, v) in sum.iter_mut().zip(c) {
                *s += (v / n).sqrt()
            }
        }
    }
    if sum.iter().all(|v| *v == 0.0) {
        return None;
    }
    let corr = |profile: &[f32; 12], shift: usize| {
        let (ma, mb) = (sum.iter().sum::<f32>() / 12.0, profile.iter().sum::<f32>() / 12.0);
        let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let (a, b) = (sum[(i + shift) % 12] - ma, profile[i] - mb);
            ab += a * b;
            aa += a * a;
            bb += b * b
        }
        ab / (aa * bb).sqrt().max(1e-9)
    };
    let all = (0..12).flat_map(|s| [(corr(&MAJOR, s), s, ""), (corr(&MINOR, s), s, "m")]);
    all.max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|b| b.0 > 0.4)
        .map(|(_, s, m)| format!("{}{m}", NAMES[s]))
}

/// Harmony and loudness in steps of [`STEP_MS`]. The harmony is averaged over about a second.
fn curve(chroma: &[[f32; 12]], level: &[f32]) -> Curve {
    // Frame `i` is centred N/2 samples after its start.
    let step =
        |i: usize| ((i as f32 * HOP_MS + 1024.0 * 1000.0 / RATE as f32) / STEP_MS as f32) as usize;
    let n = if chroma.is_empty() { 0 } else { step(chroma.len() - 1) + 1 };
    let (mut sum, mut energy, mut count) = (vec![[0.0f32; 12]; n], vec![0.0f32; n], vec![0u32; n]);
    for (i, (c, e)) in chroma.iter().zip(level).enumerate() {
        let s = step(i);
        for (a, b) in sum[s].iter_mut().zip(c) {
            *a += b.sqrt()
        }
        energy[s] += e;
        count[s] += 1;
    }
    let chroma = (0..n)
        .map(|i| {
            let mut m = [0.0f32; 12];
            for c in &sum[i.saturating_sub(2)..(i + 3).min(n)] {
                for (a, b) in m.iter_mut().zip(c) {
                    *a += b
                }
            }
            let mean = m.iter().sum::<f32>() / 12.0;
            for v in &mut m {
                *v -= mean
            }
            let len = m.iter().map(|v| v * v).sum::<f32>().sqrt();
            if len > 1e-6 { m.map(|v| v / len) } else { [0.0; 12] }
        })
        .collect();
    Curve {
        chroma,
        level_db: energy
            .iter()
            .zip(&count)
            .map(|(e, n)| 10.0 * (e / (*n).max(1) as f32).max(1e-9).log10())
            .collect(),
    }
}

/// The 15 s passage that returns most often and loudest.
fn highlight(chroma: &[[f32; 12]], level: &[f32]) -> Option<u32> {
    let per = (FEATURE_MS / HOP_MS).round() as usize;
    let feats: Vec<[f32; 12]> = chroma
        .chunks(per)
        .map(|c| {
            let mut m = [0.0f32; 12];
            for f in c {
                for (a, b) in m.iter_mut().zip(f) {
                    *a += b.sqrt()
                }
            }
            let mean = m.iter().sum::<f32>() / 12.0;
            for v in &mut m {
                *v -= mean
            }
            let n = m.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
            m.map(|v| v / n)
        })
        .collect();
    let loud: Vec<f32> = level
        .chunks(per)
        .map(|c| (c.iter().sum::<f32>() / c.len() as f32).max(1e-9).ln())
        .collect();
    const LEN: usize = 30;
    let n = feats.len();
    if n < LEN * 3 {
        return None;
    }
    let starts = n - LEN;
    let mut fit = vec![0.0f32; starts];
    // Walk each diagonal with a running sum instead of comparing passages from scratch.
    for lag in LEN..starts {
        let sim: Vec<f32> = (0..n - lag)
            .map(|i| feats[i].iter().zip(&feats[i + lag]).map(|(a, b)| a * b).sum())
            .collect();
        let mut run: f32 = sim[..LEN].iter().sum();
        for i in 0..n - lag - LEN {
            let s = (run / LEN as f32 - 0.6).max(0.0);
            fit[i] += s;
            if i + lag < starts {
                fit[i + lag] += s
            }
            run += sim[i + LEN] - sim[i];
        }
    }
    let (min, max) = loud.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let energy = |i: usize| {
        let m = loud[i..i + LEN].iter().sum::<f32>() / LEN as f32;
        ((m - min) / (max - min).max(1e-6)).powi(2)
    };
    let best =
        (0..starts).max_by(|a, b| (fit[*a] * energy(*a)).total_cmp(&(fit[*b] * energy(*b))))?;
    (fit[best] > 0.1).then_some((best as f32 * per as f32 * HOP_MS) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Chords as sums of sines with a click on each beat.
    fn synth(bpm: f32, chords: &[&[f32]], gains: &[f32]) -> Vec<f32> {
        let sr = RATE as f32;
        let beat = (60.0 / bpm * sr) as usize;
        let mut out = vec![];
        let mut seed = 1u32;
        for (c, g) in chords.iter().zip(gains) {
            for _ in 0..4 {
                for i in 0..beat {
                    let t = out.len() as f32 / sr;
                    let tone: f32 = c
                        .iter()
                        .map(|m| {
                            (std::f32::consts::TAU * 440.0 * 2f32.powf((m - 69.0) / 12.0) * t).sin()
                        })
                        .sum::<f32>()
                        * 0.1;
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let click = if i < 400 {
                        ((seed >> 16) as f32 / 32768.0 - 1.0) * 0.6 * (1.0 - i as f32 / 400.0)
                    } else {
                        0.0
                    };
                    out.push((tone + click) * g);
                }
            }
        }
        out
    }
    const C: &[f32] = &[60.0, 64.0, 67.0];
    const F: &[f32] = &[65.0, 69.0, 72.0];
    const G: &[f32] = &[67.0, 71.0, 74.0];

    #[test]
    fn finds_tempo_beats_and_key() {
        let a = analyze(&synth(100.0, &[C, F, G, C, C, F, G, C, C, F, G, C], &[1.0; 12]));
        assert!((a.bpm.unwrap() - 100.0).abs() < 1.5, "{:?}", a.bpm);
        assert_eq!(a.key.as_deref(), Some("C"));
        assert!((a.beats_ms.len() as i32 - 48).abs() <= 3, "{}", a.beats_ms.len());
        let off = a
            .beats_ms
            .iter()
            .map(|b| {
                let r = *b as f32 % 600.0;
                r.min(600.0 - r)
            })
            .fold(0.0, f32::max);
        assert!(off < 80.0, "{off}");
        // 28.8 s in steps of 250 ms; the first and the fourth chord are the same, the second is
        // another.
        let c = &a.curve;
        let alike = |i: usize, j: usize| {
            c.chroma[i].iter().zip(&c.chroma[j]).map(|(a, b)| a * b).sum::<f32>()
        };
        assert!(c.chroma.len().abs_diff(115) <= 1 && c.level_db.len() == c.chroma.len());
        assert!(alike(4, 33) > 0.95 && alike(4, 14) < 0.5, "{} {}", alike(4, 33), alike(4, 14));
    }
    #[test]
    fn highlight_is_the_loud_repeated_part() {
        // Different, quiet passages around two equal loud ones of 19 s each.
        let v1: Vec<&[f32]> = vec![
            &[61.0, 66.0],
            &[63.0, 70.0],
            &[58.0, 61.0],
            &[66.0, 68.0],
            &[63.0, 65.0],
            &[60.0, 66.0],
            &[59.0, 64.0],
            &[62.0, 69.0],
        ];
        let v2: Vec<&[f32]> = vec![
            &[70.0, 74.0],
            &[62.0, 63.0],
            &[69.0, 70.0],
            &[64.0, 65.0],
            &[61.0, 62.0],
            &[67.0, 68.0],
            &[71.0, 75.0],
            &[58.0, 65.0],
        ];
        let ch: Vec<&[f32]> = vec![C, G, F, C, G, F, C, G];
        let all: Vec<&[f32]> = [&v1[..], &ch, &v2, &ch].concat();
        let gains: Vec<f32> = [0.3, 1.0, 0.3, 1.0].iter().flat_map(|g| [*g; 8]).collect();
        let a = analyze(&synth(100.0, &all, &gains));
        let h = a.highlight_ms.unwrap() as i32;
        let near = [19_200, 57_600].iter().any(|s| (h - s).abs() < 4500);
        assert!(near, "{h}");
    }
    #[test]
    fn silence_and_short_input() {
        assert!(analyze(&[]).bpm.is_none());
        let a = analyze(&vec![0.0; RATE as usize * 60]);
        assert!(a.bpm.is_none() && a.key.is_none() && a.highlight_ms.is_none());
    }
}
