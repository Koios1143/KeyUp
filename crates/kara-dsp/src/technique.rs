//! Ornament detection on a cleaned pitch track. Pitches are semitones, NaN means unvoiced.
//! `step_ms` is the real (wall clock) time between samples, so slowed songs are judged correctly.

use crate::util::{mean, median, smooth_box};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Vibrato {
    pub from: usize,
    pub to: usize,
    pub rate_hz: f32,
    /// Peak to peak, in cents.
    pub extent: f32,
}

/// Longest regular 4.5–8 Hz run of at least three cycles and 30 cents peak to peak.
/// `p` must be fully voiced.
pub(crate) fn vibrato(p: &[f32], step_ms: f32) -> Option<Vibrato> {
    if (p.len() as f32) * step_ms < 380.0 {
        return None;
    }
    let width = (200.0 / step_ms).round() as usize;
    let trend = smooth_box(p, width);
    let r: Vec<f32> = p.iter().zip(&trend).map(|(a, b)| (a - b) * 100.0).collect();

    // Half cycles: (start, end, peak). A sign change only counts once the other side passes 4
    // cents.
    let mut halves: Vec<(f32, f32, f32)> = vec![];
    let (mut sign, mut cross, mut peak) = (0.0f32, None::<f32>, 0.0f32);
    let mut last_flip = 0.0f32;
    for i in 0..r.len() {
        if i > 0 && (r[i] > 0.0) != (r[i - 1] > 0.0) {
            last_flip = i as f32 - r[i] / (r[i] - r[i - 1]);
        }
        if r[i].abs() > 4.0 && r[i].signum() != sign {
            if sign != 0.0 {
                if let Some(c) = cross {
                    halves.push((c, last_flip, peak));
                }
                cross = Some(last_flip);
            }
            sign = r[i].signum();
            peak = 0.0;
        }
        peak = peak.max(r[i].abs());
    }

    let ok = |h: &(f32, f32, f32)| (48.0..=135.0).contains(&((h.1 - h.0) * step_ms)) && h.2 >= 11.0;
    let mut best: Option<Vibrato> = None;
    let mut i = 0;
    while i < halves.len() {
        if !ok(&halves[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < halves.len() && ok(&halves[i]) {
            i += 1;
        }
        let run = &halves[start..i];
        if run.len() < 6 {
            continue;
        }
        let len: Vec<f32> = run.iter().map(|h| (h.1 - h.0) * step_ms).collect();
        let half = mean(&len);
        let rate = 500.0 / half;
        // Undo the ripple the moving average leaves behind.
        let x = std::f32::consts::PI * rate * 0.2;
        let extent = 2.0 * mean(&run.iter().map(|h| h.2).collect::<Vec<_>>()) / (1.0 - x.sin() / x);
        // Compare full cycles: asymmetric vibrato has uneven halves but even periods.
        let cycles: Vec<f32> = len.windows(2).map(|w| w[0] + w[1]).collect();
        let spread = crate::util::std_dev(&cycles) / mean(&cycles);
        if (4.4..=8.1).contains(&rate) && extent >= 30.0 && spread < 0.25 {
            let v = Vibrato {
                from: run[0].0 as usize,
                to: run[run.len() - 1].1 as usize,
                rate_hz: rate,
                extent,
            };
            if best.is_none_or(|b| v.to - v.from > b.to - b.from) {
                best = Some(v);
            }
        }
    }
    best
}

/// Starts at least 80 cents low and slides up into the note within 50–300 ms.
/// `track` begins at the first voiced sample.
pub(crate) fn scoop(track: &[f32], target: f32, step_ms: f32) -> Option<usize> {
    if track.len() < 8 || track[..3].iter().any(|v| v.is_nan()) {
        return None;
    }
    let low = target - mean(&track[..3]);
    if !(0.7..=5.0).contains(&low) {
        return None;
    }
    let limit = (300.0 / step_ms) as usize;
    let mut prev = track[0];
    for (i, &v) in track.iter().enumerate().take(limit) {
        if v.is_nan() || v < prev - 0.35 {
            return None;
        }
        prev = v;
        if v >= target - 0.4 {
            let settled = track.get(i..i + 4)?.iter().all(|x| (x - target).abs() < 0.8);
            return (settled && i as f32 * step_ms >= 40.0).then_some(i);
        }
    }
    None
}

/// Slides down at least 150 cents within 50–400 ms and then stops.
/// `track` ends at the last voiced sample. Returns the index where the slide begins.
pub(crate) fn fall(track: &[f32], target: f32, step_ms: f32) -> Option<usize> {
    if track.len() < 8 {
        return None;
    }
    let end = mean(&track[track.len() - 2..]);
    if end.is_nan() || !(1.3..=14.0).contains(&(target - end)) {
        return None;
    }
    let from = track.iter().rposition(|v| (v - target).abs() < 0.45)?;
    let slide = &track[from..];
    let ms = slide.len() as f32 * step_ms;
    let downward = slide.windows(2).all(|w| w[1] < w[0] + 0.3);
    (downward && (50.0..=400.0).contains(&ms)).then_some(from)
}

/// One or two quick turns (80–350 cents, 50–260 ms) that return to the note. `p` is fully voiced.
pub(crate) fn kobushi(p: &[f32], step_ms: f32) -> Option<(usize, usize)> {
    let centre = median(p);
    let (mut hit, mut count) = (None, 0);
    let mut i = 0;
    while i < p.len() {
        if (p[i] - centre).abs() < 0.35 {
            i += 1;
            continue;
        }
        let from = i;
        while i < p.len() && (p[i] - centre).abs() >= 0.35 {
            i += 1;
        }
        let peak = p[from..i].iter().map(|v| (v - centre).abs()).fold(0.0, f32::max);
        let ms = (i - from) as f32 * step_ms;
        let inside = from >= 3 && i + 3 <= p.len();
        if inside && (0.8..=3.5).contains(&peak) && (50.0..=260.0).contains(&ms) {
            count += 1;
            hit = hit.or(Some((from, i)));
        } else if inside && peak > 0.8 {
            return None;
        }
    }
    if (1..=2).contains(&count) { hit } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn vib(rate: f32, cents: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                60.0 + cents / 200.0 * (2.0 * std::f32::consts::PI * rate * i as f32 * 0.01).sin()
            })
            .collect()
    }
    #[test]
    fn vibrato_limits() {
        for rate in [4.8, 5.5, 6.5, 7.8] {
            let v =
                vibrato(&vib(rate, 80.0, 120), 10.0).unwrap_or_else(|| panic!("missed {rate} Hz"));
            assert!((v.rate_hz - rate).abs() < 0.25 && (v.extent - 80.0).abs() < 20.0, "{v:?}");
        }
        assert!(vibrato(&vib(3.0, 80.0, 150), 10.0).is_none());
        assert!(vibrato(&vib(11.0, 80.0, 150), 10.0).is_none());
        assert!(vibrato(&vib(6.0, 16.0, 150), 10.0).is_none(), "too shallow");
        assert!(vibrato(&vib(6.0, 80.0, 40), 10.0).is_none(), "too short");
    }
    #[test]
    fn ornaments() {
        let mut s: Vec<f32> = (0..12).map(|i| 58.0 + i as f32 / 6.0).collect();
        s.extend([60.0; 20]);
        assert!(scoop(&s, 60.0, 10.0).is_some());
        assert!(scoop(&[60.0; 30], 60.0, 10.0).is_none());
        let mut f = vec![60.0; 20];
        f.extend((0..12).map(|i| 60.0 - i as f32 * 0.25));
        assert!(fall(&f, 60.0, 10.0).is_some());
        assert!(fall(&[60.0; 30], 60.0, 10.0).is_none());
        let mut k = vec![60.0; 40];
        for (i, v) in k[15..27].iter_mut().enumerate() {
            *v += 1.8 * (std::f32::consts::PI * i as f32 / 12.0).sin();
        }
        assert!(kobushi(&k, 10.0).is_some());
        assert!(kobushi(&[60.0; 40], 10.0).is_none());
    }
}
