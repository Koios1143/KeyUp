//! Level-based helpers: where the voice is, and line timing when no acoustic model is available.

use crate::{AlignLine, AlignedLine, AlignedToken};

/// RMS in dBFS per hop of a mono signal; each value covers the hop centred on it.
pub fn rms_db(x: &[f32], hop: usize) -> Vec<f32> {
    x.chunks(hop.max(1))
        .map(|c| {
            let p = c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32;
            (10.0 * p.max(1e-12).log10()).max(-120.0)
        })
        .collect()
}

/// Stretches with voice as `(start_ms, end_ms)`. Shorter pauses than `join_ms` are bridged.
pub fn phrases(db: &[f32], hop_ms: f32, join_ms: f32) -> Vec<(f32, f32)> {
    let mut sorted: Vec<f32> = db.iter().copied().filter(|d| *d > -75.0).collect();
    if sorted.len() < 5 {
        return vec![];
    }
    sorted.sort_by(f32::total_cmp);
    // Relative to the loud parts of this singer; separation leaves residue around −50 dB.
    let threshold = (sorted[sorted.len() * 9 / 10] - 26.0).clamp(-55.0, -20.0);
    let mut out: Vec<(f32, f32)> = vec![];
    let mut start = None;
    for (i, d) in db.iter().chain([&-120.0]).enumerate() {
        let t = i as f32 * hop_ms;
        match (start, *d >= threshold) {
            (None, true) => start = Some(t),
            (Some(s), false) => {
                match out.last_mut() {
                    Some(l) if s - l.1 < join_ms => l.1 = t,
                    _ => out.push((s, t)),
                }
                start = None;
            }
            _ => {}
        }
    }
    out.retain(|(a, b)| b - a >= 80.0);
    out
}

/// Rough number of syllables in a token.
fn weight(token: &str) -> f32 {
    let mut n = 0.0;
    let mut vowel = false;
    for c in token.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphabetic() {
            let v = "aeiouy".contains(c);
            if v && !vowel {
                n += 1.0
            }
            vowel = v;
        } else {
            vowel = false;
            if c.is_alphanumeric() {
                n += 1.0
            }
        }
    }
    f32::max(n, if token.chars().any(char::is_alphanumeric) { 1.0 } else { 0.0 })
}

/// Line-level timing only: lines keep their given times or are laid over the voiced phrases in
/// proportion to their length, and tokens share a line evenly. Confidence says how little this is
/// worth.
pub fn align(lines: &[AlignLine], phrases: &[(f32, f32)]) -> Option<Vec<AlignedLine>> {
    if lines.is_empty() || (phrases.is_empty() && lines.iter().any(|l| l.start_ms.is_none())) {
        return None;
    }
    let sum = |l: &AlignLine| l.tokens.iter().map(|t| weight(t)).sum::<f32>().max(0.5);
    let total: f32 = lines.iter().map(sum).sum();
    let voiced: f32 = phrases.iter().map(|(a, b)| b - a).sum();
    // Song time after `v` ms of voice. At a phrase border, `late` picks the start of the next
    // phrase.
    let at = |v: f32, late: bool| {
        let mut left = v;
        for (i, (a, b)) in phrases.iter().enumerate() {
            let len = b - a;
            if left < len - 1.0 || (!late && left <= len + 1.0) || i + 1 == phrases.len() {
                return (a + left).min(*b);
            }
            left = (left - len).max(0.0);
        }
        0.0
    };
    let mut done = 0.0;
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        let w = sum(l);
        let (mut a, mut b) =
            (at(voiced * done / total, true), at(voiced * (done + w) / total, false));
        // Snap to a phrase start within 700 ms.
        if let Some(p) =
            phrases.iter().map(|p| p.0).min_by(|x, y| (x - a).abs().total_cmp(&(y - a).abs()))
            && (p - a).abs() < 700.0
        {
            a = p
        }
        done += w;
        let mut confidence = 0.2;
        if let Some(s) = l.start_ms {
            a = s as f32;
            confidence = 0.45;
            let next = lines.get(i + 1).and_then(|n| n.start_ms).map_or(f32::MAX, |n| n as f32);
            b = l.end_ms.map_or(f32::MAX, |e| e as f32).min(next);
            // Sources often let a line run until the next one, so stop where the voice stops.
            let heard = phrases
                .iter()
                .filter(|p| p.0 < b && p.1 > a)
                .map(|p| p.1.min(b))
                .fold(f32::NAN, f32::max);
            if heard.is_finite() && heard > a + 300.0 {
                b = heard
            }
            if b == f32::MAX {
                b = a + w * 350.0
            }
        }
        b = b.max(a + 60.0 * l.tokens.len().max(1) as f32);
        let mut pos = a;
        let tokens = l
            .tokens
            .iter()
            .map(|t| {
                let end = pos + (b - a) * weight(t) / w;
                let r = AlignedToken {
                    start_ms: pos.round() as u32,
                    end_ms: end.round() as u32,
                    confidence,
                };
                pos = end;
                r
            })
            .collect();
        out.push(AlignedLine { id: l.id.clone(), tokens, fits: None });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(id: &str, tokens: &[&str], start: Option<u32>) -> AlignLine {
        AlignLine {
            id: id.into(),
            text: tokens.concat(),
            tokens: tokens.iter().map(|s| s.to_string()).collect(),
            start_ms: start,
            end_ms: None,
            kana: None,
            voice: None,
        }
    }
    #[test]
    fn finds_phrases() {
        let mut db = vec![-90.0; 100];
        db[10..30].fill(-20.0);
        db[32..40].fill(-22.0);
        db[70..90].fill(-25.0);
        assert_eq!(phrases(&db, 10.0, 100.0), [(100.0, 400.0), (700.0, 900.0)]);
        assert!(phrases(&[-100.0; 50], 10.0, 100.0).is_empty());
    }
    #[test]
    fn untimed_lines_follow_the_voice() {
        let r = align(
            &[line("a", &["我", "爱", "你"], None), line("b", &["再", "见"], None)],
            &[(1000.0, 2500.0), (5000.0, 6000.0)],
        )
        .unwrap();
        assert_eq!(r[0].tokens[0].start_ms, 1000);
        assert_eq!(r[1].tokens[0].start_ms, 5000);
        assert_eq!(r[1].tokens[1].end_ms, 6000);
    }
    #[test]
    fn timed_lines_stop_where_the_voice_stops() {
        let r = align(
            &[line("a", &["we ", "are"], Some(1000)), line("b", &["x"], Some(9000))],
            &[(1000.0, 3000.0), (9000.0, 9500.0)],
        )
        .unwrap();
        assert_eq!((r[0].tokens[1].end_ms, r[1].tokens[0].start_ms), (3000, 9000));
        assert!(align(&[line("a", &["x"], None)], &[]).is_none());
    }
}
