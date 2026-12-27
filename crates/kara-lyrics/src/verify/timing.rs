//! Turns matched lines into a time map from the source's clock to this recording's.

use serde::{Deserialize, Serialize};

/// Lines `from..to` (indices into `RawLyrics::lines`) are shifted by the same amount.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingPiece {
    pub from: usize,
    pub to: usize,
    /// heard = source × tempo + offset_ms
    pub offset_ms: i32,
}

/// One matched line: source start, observed offset, weight.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    pub line: usize,
    pub source: f32,
    pub delta: f32,
    pub weight: f32,
}

fn weighted_median(v: &mut [(f32, f32)]) -> f32 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = v.iter().map(|x| x.1).sum::<f32>() / 2.0;
    let mut acc = 0.0;
    for x in v.iter() {
        acc += x.1;
        if acc >= half {
            return x.0;
        }
    }
    0.0
}

/// Playback-speed ratio when the recording is a sped-up or slowed copy, otherwise 1.
pub(crate) fn tempo(samples: &[Sample]) -> f32 {
    if samples.len() < 8 {
        return 1.0;
    }
    let mut slopes = Vec::new();
    for (i, a) in samples.iter().enumerate() {
        for b in &samples[i + 1..] {
            let dt = b.source - a.source;
            if dt > 15_000.0 {
                slopes.push(((b.delta - a.delta) / dt, a.weight.min(b.weight)));
            }
        }
    }
    if slopes.len() < 10 {
        return 1.0;
    }
    let k = weighted_median(&mut slopes.clone());
    if !(-0.4..=0.6).contains(&k) || k.abs() < 0.008 {
        return 1.0;
    }
    // A cut also produces a slope; a real tempo change leaves small, even residuals.
    let mut r: Vec<(f32, f32)> =
        samples.iter().map(|s| (s.delta - k * s.source, s.weight)).collect();
    let mid = weighted_median(&mut r);
    let close = samples.iter().filter(|s| (s.delta - k * s.source - mid).abs() < 700.0).count();
    if close * 10 >= samples.len() * 7 { 1.0 + k } else { 1.0 }
}

/// Piecewise-constant fit that ignores outliers. A new piece must explain enough to be
/// worth it, so noise does not cut a song into ribbons.
pub(crate) fn pieces(samples: &[Sample], tempo: f32) -> Vec<TimingPiece> {
    let v: Vec<Sample> = samples
        .iter()
        .map(|s| Sample { delta: s.delta - (tempo - 1.0) * s.source, ..*s })
        .collect();
    let n = v.len();
    if n == 0 {
        return Vec::new();
    }
    const CAP: f32 = 1500.0;
    const PENALTY: f32 = 3400.0;
    let mut best = vec![(f32::MAX, 0usize, 0f32); n + 1];
    best[0].0 = 0.0;
    for e in 1..=n {
        for s in 0..e {
            if best[s].0 == f32::MAX || (e - s < 2 && n > 2) {
                continue;
            }
            let mut d: Vec<(f32, f32)> = v[s..e].iter().map(|x| (x.delta, x.weight)).collect();
            let m = weighted_median(&mut d);
            let fit: f32 = v[s..e].iter().map(|x| (x.delta - m).abs().min(CAP) * x.weight).sum();
            let c = best[s].0 + fit + PENALTY;
            if c < best[e].0 {
                best[e] = (c, s, m);
            }
        }
    }
    let mut out = Vec::new();
    let mut e = n;
    while e > 0 {
        let (_, s, m) = best[e];
        out.push((s, e, m));
        e = s;
    }
    out.reverse();
    let mut res: Vec<TimingPiece> = Vec::new();
    for (s, e, m) in out {
        let to = if e < n { v[e].line } else { usize::MAX };
        match res.last_mut() {
            Some(p) if (p.offset_ms as f32 - m).abs() < 700.0 => p.to = to,
            _ => res.push(TimingPiece {
                from: if s == 0 { 0 } else { v[s].line },
                to,
                offset_ms: m.round() as i32,
            }),
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(i: usize, source: f32, delta: f32) -> Sample {
        Sample { line: i, source, delta, weight: 1.0 }
    }
    #[test]
    fn constant_with_outliers() {
        let s: Vec<_> = (0..30)
            .map(|i| {
                line(
                    i,
                    i as f32 * 4000.0,
                    if i % 7 == 3 { 9000.0 } else { 1200.0 + (i % 3) as f32 * 80.0 },
                )
            })
            .collect();
        let p = pieces(&s, tempo(&s));
        assert_eq!(p.len(), 1, "{p:?}");
        assert!((p[0].offset_ms - 1280).abs() < 120);
    }
    #[test]
    fn cut_gives_two_pieces() {
        let s: Vec<_> = (0..24)
            .map(|i| line(i, i as f32 * 4000.0, if i < 12 { 0.0 } else { -20_000.0 }))
            .collect();
        let p = pieces(&s, tempo(&s));
        assert_eq!(
            p.iter().map(|p| (p.from, p.offset_ms)).collect::<Vec<_>>(),
            [(0, 0), (12, -20_000)]
        );
    }
    #[test]
    fn sped_up_copy() {
        let s: Vec<_> =
            (0..30).map(|i| line(i, i as f32 * 5000.0, i as f32 * 5000.0 * -0.2 + 300.0)).collect();
        let t = tempo(&s);
        assert!((t - 0.8).abs() < 0.005, "{t}");
        assert_eq!(pieces(&s, t).len(), 1);
    }
}
