//! Notes from a pitch curve, without a model.
//!
//! A Viterbi path over semitones (plus "silent") absorbs vibrato and slides; each stretch of one
//! state becomes a note whose pitch is the median of its middle part.

use kara_core::{F0Track, Note, Part};

const LOW: usize = 33; // A1
const HIGH: usize = 90; // F#6
const STATES: usize = HIGH - LOW + 2; // the last one is "silent"
const SILENT: usize = STATES - 1;

/// `confidence` may be empty; otherwise it has one value per frame.
pub fn segment(f0: &F0Track, confidence: &[f32]) -> Vec<Note> {
    let n = f0.cents.len();
    if n == 0 || f0.hop_ms <= 0.0 {
        return vec![];
    }
    let midi: Vec<Option<f32>> =
        f0.cents.iter().map(|c| (*c > 0).then_some(*c as f32 / 100.0)).collect();
    let conf = |i: usize| confidence.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0);
    let tuning = tuning(&midi);

    // Changing notes costs about as much as 90 ms of being one semitone off.
    let jump = 90.0 / f0.hop_ms;
    let emit = |i: usize, s: usize| match (midi[i], s) {
        (None, SILENT) => 0.0,
        (None, _) => 0.9,
        (Some(_), SILENT) => 0.4 + 0.8 * conf(i),
        (Some(m), s) => {
            ((m - tuning - (LOW + s) as f32).abs() - 0.3).clamp(0.0, 3.0) * (0.4 + 0.6 * conf(i))
        }
    };
    let mut cost: Vec<f32> = (0..STATES).map(|s| emit(0, s)).collect();
    let mut back = vec![0u8; n * STATES];
    for i in 1..n {
        let (best, bc) = cost
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .map(|(s, c)| (s, *c))
            .unwrap_or((SILENT, 0.0));
        let mut next = vec![0.0; STATES];
        for s in 0..STATES {
            let stay = cost[s];
            let (from, c) = if bc + jump < stay { (best, bc + jump) } else { (s, stay) };
            back[i * STATES + s] = from as u8;
            next[s] = c + emit(i, s);
        }
        cost = next;
    }
    let mut path = vec![SILENT; n];
    path[n - 1] =
        cost.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).map_or(SILENT, |(s, _)| s);
    for i in (1..n).rev() {
        path[i - 1] = back[i * STATES + path[i]] as usize
    }

    let mut spans: Vec<(usize, usize)> = vec![];
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && path[j] == path[i] {
            j += 1
        }
        if path[i] != SILENT {
            split_on_dips(f0, i, j, &mut spans)
        }
        i = j;
    }
    let min_frames = (70.0 / f0.hop_ms).ceil() as usize;
    let ms = |i: usize| (i as f32 * f0.hop_ms).round() as u32;
    spans
        .into_iter()
        .filter(|(a, b)| b - a >= min_frames)
        .filter_map(|(a, b)| {
            // The first and last fifth are often slides.
            let trim = (b - a) / 5;
            let mut v: Vec<f32> = midi[a + trim..b - trim].iter().flatten().copied().collect();
            if v.is_empty() {
                return None;
            }
            v.sort_by(f32::total_cmp);
            let med = v[v.len() / 2];
            let spread = v.iter().map(|x| (x - med).abs()).sum::<f32>() / v.len() as f32;
            let voiced = midi[a..b].iter().flatten().count() as f32 / (b - a) as f32;
            let mean = (a..b).map(conf).sum::<f32>() / (b - a) as f32;
            let confidence = (mean * voiced * (1.0 - spread.min(1.0) * 0.5)).clamp(0.0, 1.0);
            Some(Note {
                start_ms: ms(a),
                end_ms: ms(b),
                midi: (med * 100.0).round() / 100.0,
                part: Part::A,
                line: None,
                token: None,
                confidence,
            })
        })
        .collect()
}

/// Splits a repeated note where the level dips by 6 dB and recovers.
fn split_on_dips(f0: &F0Track, a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
    let db = |i: usize| f0.rms_db.get(i).copied().unwrap_or(0) as f32;
    let w = (120.0 / f0.hop_ms).round().max(1.0) as usize;
    let mut from = a;
    let mut i = a + w;
    while i + w < b {
        let before = (i.saturating_sub(w).max(from)..i).map(db).fold(-120.0, f32::max);
        let after = (i + 1..=i + w).map(db).fold(-120.0, f32::max);
        let lowest =
            (i.saturating_sub(2).max(from)..=(i + 2).min(b - 1)).map(db).fold(0.0, f32::min);
        if db(i) <= lowest && before - db(i) >= 6.0 && after - db(i) >= 6.0 {
            out.push((from, i));
            from = i;
            i += w
        } else {
            i += 1
        }
    }
    out.push((from, b));
}

/// How far the singer is from equal temperament at A440, −0.5..0.5 semitones.
fn tuning(midi: &[Option<f32>]) -> f32 {
    let (s, c) = midi.iter().flatten().fold((0.0f64, 0.0f64), |(s, c), m| {
        let a = (*m as f64) * std::f64::consts::TAU;
        (s + a.sin(), c + a.cos())
    });
    if s == 0.0 && c == 0.0 { 0.0 } else { (s.atan2(c) / std::f64::consts::TAU) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(parts: &[(f32, usize)]) -> F0Track {
        let (mut cents, mut rms_db) = (vec![], vec![]);
        for (m, n) in parts {
            for i in 0..*n {
                // 5.5 Hz vibrato, ±40 cents
                let v = if *m > 0.0 {
                    m * 100.0 + 40.0 * (i as f32 * 0.01 * 5.5 * std::f32::consts::TAU).sin()
                } else {
                    0.0
                };
                cents.push(v as u16);
                rms_db.push(if *m > 0.0 { -20 } else { -90 });
            }
        }
        F0Track { hop_ms: 10.0, cents, rms_db }
    }
    #[test]
    fn vibrato_stays_one_note() {
        let n = segment(&track(&[(0.0, 20), (60.0, 80), (64.0, 40), (0.0, 30), (67.2, 50)]), &[]);
        assert_eq!(n.len(), 3, "{n:?}");
        assert!(
            (n[0].midi - 60.0).abs() < 0.4
                && (n[1].midi - 64.0).abs() < 0.4
                && (n[2].midi - 67.2).abs() < 0.4
        );
        assert!(n[0].start_ms.abs_diff(200) <= 20 && n[0].end_ms.abs_diff(1000) <= 30);
    }
    #[test]
    fn repeated_note_splits_on_a_dip() {
        let mut t = track(&[(60.0, 100)]);
        for i in 48..52 {
            t.rms_db[i] = -34
        }
        assert_eq!(segment(&t, &[]).len(), 2);
    }
    #[test]
    fn silence_and_blips_give_nothing() {
        assert!(segment(&track(&[(0.0, 200)]), &[]).is_empty());
        assert!(segment(&track(&[(0.0, 50), (72.0, 3), (0.0, 50)]), &[]).is_empty());
        assert!(segment(&F0Track { hop_ms: 10.0, cents: vec![], rms_db: vec![] }, &[]).is_empty());
    }
}
