//! Song range, difficulty and key suggestions.

use crate::util::weighted_percentile;
use kara_core::{Chart, DifficultyParts, Note, VocalRange};

fn usable(n: &&Note) -> bool {
    n.end_ms > n.start_ms && n.midi.is_finite() && n.midi > 0.0 && n.confidence >= 0.3
}
fn dur(n: &Note) -> f32 {
    n.end_ms.saturating_sub(n.start_ms) as f32
}

/// Duration-weighted range. Very short and low-confidence notes (usually tracking errors) are
/// ignored.
pub fn analyze_range(notes: &[Note]) -> Option<VocalRange> {
    let mut v: Vec<(f32, f32)> =
        notes.iter().filter(usable).filter(|n| dur(n) >= 80.0).map(|n| (n.midi, dur(n))).collect();
    if v.is_empty() {
        v = notes.iter().filter(usable).map(|n| (n.midi, dur(n))).collect();
    }
    if v.is_empty() {
        return None;
    }
    let (p10, p90) = (weighted_percentile(&mut v, 0.1), weighted_percentile(&mut v, 0.9));
    Some(VocalRange { low: v[0].0, high: v[v.len() - 1].0, p10, p90 })
}

/// Below this mean confidence the melody is too uncertain for a precise number.
const SURE_MELODY: f32 = 0.8;

/// 1–10 from range, extremes, leaps, note density and long notes. Background and spoken lines are
/// ignored. A chart without notes returns 1.
pub fn estimate_difficulty(chart: &Chart) -> f32 {
    let Some(p) = difficulty_parts(chart) else { return 1.0 };
    let x = 0.42 * p.range + 0.22 * p.leaps + 0.16 * p.speed + 0.12 * p.runs + 0.08 * p.long_notes;
    (1.0 + 9.0 * (x * 1.25).min(1.0)).clamp(1.0, 10.0)
}

/// What makes the song hard, each 0–1: the terms of `estimate_difficulty`. `None` without usable
/// notes.
pub fn difficulty_parts(chart: &Chart) -> Option<DifficultyParts> {
    let mut notes: Vec<&Note> = chart.sung_notes().filter(usable).collect();
    notes.sort_by_key(|n| n.start_ms);
    let owned: Vec<Note> = notes.iter().map(|n| (*n).clone()).collect();
    let range = analyze_range(&owned)?;
    let sung: f32 = notes.iter().map(|n| dur(n)).sum::<f32>().max(1.0);

    // Tessitura: 7 semitones is a nursery rhyme, 22 needs a trained voice.
    let span = ((range.p90 - range.p10 - 5.0) / 15.0).clamp(0.0, 1.0);
    let extent = ((range.high - range.low - 9.0) / 18.0).clamp(0.0, 1.0);
    let (mut leap, mut leap_w, mut quick) = (0.0f32, 0.0f32, 0.0f32);
    for p in notes.windows(2) {
        let gap = p[1].start_ms as f32 - p[0].end_ms as f32;
        if gap < 400.0 {
            let jump = (p[1].midi - p[0].midi).abs();
            leap += ((jump - 2.0) / 8.0).clamp(0.0, 1.0);
            leap_w += 1.0;
            if p[1].start_ms.saturating_sub(p[0].start_ms) < 220 && jump > 0.7 {
                quick += 1.0;
            }
        }
    }
    let leaps = (leap / leap_w.max(1.0) * 3.0).min(1.0);
    let speed = ((notes.len() as f32 / (sung / 1000.0) - 1.5) / 4.5).clamp(0.0, 1.0);
    let runs = (quick / notes.len() as f32 * 2.5).min(1.0);
    let long =
        (notes.iter().map(|n| dur(n)).filter(|d| *d > 1200.0).fold(0.0, |a, d| a + d) / sung * 1.6)
            .min(1.0);
    // Over all notes: those that are too uncertain to use say the most about the melody.
    let (sum, weight) = chart
        .notes
        .iter()
        .filter(|n| n.confidence.is_finite())
        .fold((0.0, 0.0), |(s, w), n| (s + n.confidence * dur(n), w + dur(n)));
    Some(DifficultyParts {
        range: (2.0 * span + extent) / 3.0,
        leaps,
        speed,
        runs,
        long_notes: long,
        estimated: sum < SURE_MELODY * weight,
    })
}

/// Shift in semitones (-6..=6) that puts the song's main range inside the singer's. Singing a whole
/// octave away is allowed (scoring accepts it) but costs as much as a semitone and a half of
/// overflow, so it only wins when the voices really differ. Ties go to the smallest shift.
pub fn suggest_key(song: &VocalRange, singer: &VocalRange) -> i8 {
    let cost = |shift: i8, octave: f32| {
        let s = shift as f32 + octave;
        let over = (song.p90 + s - singer.p90).max(0.0);
        let under = (singer.p10 - song.p10 - s).max(0.0);
        let over_max = (song.high + s - singer.high).max(0.0);
        let under_max = (singer.low - song.low - s).max(0.0);
        // Too high hurts more than too low.
        1.3 * over
            + under
            + 0.5 * over_max
            + 0.4 * under_max
            + 0.12 * (shift as f32).abs()
            + if octave == 0.0 { 0.0 } else { 1.5 }
    };
    let mut best = (f32::INFINITY, 0i8);
    for m in 0..=6i8 {
        for shift in [-m, m] {
            let c = [0.0, -12.0, 12.0]
                .into_iter()
                .map(|o| cost(shift, o))
                .fold(f32::INFINITY, f32::min);
            if c < best.0 - 1e-4 {
                best = (c, shift);
            }
        }
    }
    best.1
}

pub fn transpose_notes(notes: &mut [Note], semitones: i8) {
    for n in notes {
        n.midi += semitones as f32;
    }
}
/// Outline of the melody for song lists: 64 equal parts of the song, one character each. `0`–`z`
/// (base 36) is where the median pitch of that part lies between the lowest and the highest note,
/// `.` is a part without notes. `None` without usable notes. Background and spoken lines are
/// ignored.
pub fn contour(chart: &Chart, duration_ms: u32) -> Option<String> {
    const PARTS: usize = 64;
    let notes: Vec<&Note> =
        chart.sung_notes().filter(usable).filter(|n| n.start_ms < duration_ms).collect();
    let (low, high) =
        notes.iter().fold((f32::MAX, f32::MIN), |(a, b), n| (a.min(n.midi), b.max(n.midi)));
    if notes.is_empty() {
        return None;
    }
    let step = duration_ms as f32 / PARTS as f32;
    let mut parts: Vec<Vec<(f32, f32)>> = vec![vec![]; PARTS];
    for n in notes {
        let (a, b) = (n.start_ms as f32, n.end_ms.min(duration_ms) as f32);
        for (i, part) in
            parts.iter_mut().enumerate().take((b / step) as usize + 1).skip((a / step) as usize)
        {
            let inside = b.min((i + 1) as f32 * step) - a.max(i as f32 * step);
            if inside > 0.0 {
                part.push((n.midi, inside));
            }
        }
    }
    let mark = |v: &mut Vec<(f32, f32)>| {
        if v.is_empty() {
            return '.';
        }
        let at = if high > low { (weighted_percentile(v, 0.5) - low) / (high - low) } else { 0.5 };
        char::from_digit((at * 35.0).round().clamp(0.0, 35.0) as u32, 36).unwrap_or('.')
    };
    Some(parts.iter_mut().map(mark).collect())
}

/// Copy of the chart in another key. Do not also pass the key to `Scorer`.
pub fn transpose_chart(chart: &Chart, semitones: i8) -> Chart {
    let mut c = chart.clone();
    transpose_notes(&mut c.notes, semitones);
    c
}
pub fn transpose_range(r: &VocalRange, semitones: i8) -> VocalRange {
    let s = semitones as f32;
    VocalRange { low: r.low + s, high: r.high + s, p10: r.p10 + s, p90: r.p90 + s }
}
/// "C#m", 2 → "D#m". Accepts flats; returns `None` when the tonic is not recognised.
pub fn transpose_key_name(key: &str, semitones: i8) -> Option<String> {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let key = key.trim();
    let mut chars = key.chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (accidental, suffix) = match rest.chars().next() {
        Some(c @ ('#' | '♯')) => (1, &rest[c.len_utf8()..]),
        Some(c @ ('b' | '♭')) => (-1, &rest[c.len_utf8()..]),
        _ => (0, rest),
    };
    Some(format!(
        "{}{suffix}",
        NAMES[(base + accidental + semitones as i32).rem_euclid(12) as usize]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::Part;

    fn note(start: u32, len: u32, midi: f32) -> Note {
        Note {
            start_ms: start,
            end_ms: start + len,
            midi,
            part: Part::A,
            line: None,
            token: None,
            confidence: 1.0,
        }
    }
    fn chart(notes: Vec<Note>) -> Chart {
        Chart {
            version: 1,
            song_id: "s".into(),
            lines: vec![],
            notes,
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        }
    }
    fn range(low: f32, p10: f32, p90: f32, high: f32) -> VocalRange {
        VocalRange { low, high, p10, p90 }
    }

    #[test]
    fn range_is_duration_weighted_and_ignores_blips() {
        let mut n: Vec<Note> = (0..20).map(|i| note(i * 500, 400, 60.0 + (i % 5) as f32)).collect();
        n.push(note(20_000, 30, 95.0));
        let r = analyze_range(&n).unwrap();
        assert_eq!((r.low, r.high, r.p10, r.p90), (60.0, 64.0, 60.0, 64.0));
        assert!(analyze_range(&[]).is_none());
    }
    #[test]
    fn difficulty_orders_songs() {
        let easy = chart((0..60).map(|i| note(i * 600, 550, 60.0 + (i % 4) as f32)).collect());
        let mid =
            chart((0..120).map(|i| note(i * 350, 320, 58.0 + ((i * 5) % 13) as f32)).collect());
        let hard =
            chart((0..300).map(|i| note(i * 170, 160, 52.0 + ((i * 11) % 27) as f32)).collect());
        let d = [&easy, &mid, &hard].map(estimate_difficulty);
        assert!(d[0] < 3.0 && d[0] < d[1] && d[1] < d[2] && d[2] > 7.5 && d[2] <= 10.0, "{d:?}");
        assert_eq!(estimate_difficulty(&chart(vec![])), 1.0);
    }
    #[test]
    fn contour_follows_the_melody() {
        // 64 s: low for the first second, then nothing, then high in the last second.
        let c =
            contour(&chart(vec![note(0, 1000, 50.0), note(63_000, 1000, 74.0)]), 64_000).unwrap();
        assert_eq!((c.len(), &c[..2], &c[62..]), (64, "0.", ".z"));
        // One long note covers every part it passes; the longer note decides within a part.
        let c = contour(
            &chart(vec![
                note(0, 3000, 50.0),
                note(3000, 100, 50.0),
                note(3100, 900, 60.0),
                note(4000, 1000, 55.0),
            ]),
            64_000,
        )
        .unwrap();
        assert_eq!(&c[..6], "000zi.");
        // One pitch only: in the middle. No usable notes: nothing.
        assert!(
            contour(&chart(vec![note(0, 64_000, 60.0)]), 64_000).unwrap().chars().all(|c| c == 'i')
        );
        assert_eq!(contour(&chart(vec![]), 64_000), None);
        assert_eq!(contour(&chart(vec![note(0, 100, 60.0)]), 0), None);
    }
    #[test]
    fn difficulty_parts_name_the_reason() {
        let parts = |v| difficulty_parts(&chart(v)).unwrap();
        let top = |p: &DifficultyParts| {
            let all = [
                ("range", p.range),
                ("leaps", p.leaps),
                ("speed", p.speed),
                ("runs", p.runs),
                ("long", p.long_notes),
            ];
            assert!(all.iter().all(|x| (0.0..=1.0).contains(&x.1)), "{p:?}");
            all.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0
        };
        // A slow scale over two octaves, wide jumps, one note per 160 ms, quick steps, held notes.
        assert_eq!(
            top(&parts((0..48).map(|i| note(i * 600, 550, 50.0 + (i % 24) as f32)).collect())),
            "range"
        );
        assert_eq!(
            top(&parts((0..40).map(|i| note(i * 600, 550, 57.0 + (i % 2) as f32 * 8.0)).collect())),
            "leaps"
        );
        assert_eq!(top(&parts((0..80).map(|i| note(i * 160, 150, 60.0)).collect())), "speed");
        assert_eq!(
            top(&parts((0..60).map(|i| note(i * 210, 200, 60.0 + (i % 2) as f32)).collect())),
            "runs"
        );
        assert_eq!(top(&parts((0..10).map(|i| note(i * 2500, 2000, 60.0)).collect())), "long");
        assert!(difficulty_parts(&chart(vec![])).is_none());
    }
    /// The sum of nothing is -0.0, which goes out as "-0.0".
    #[test]
    fn no_long_notes_is_plain_zero() {
        let p =
            difficulty_parts(&chart((0..40).map(|i| note(i * 500, 450, 60.0)).collect())).unwrap();
        assert!(p.long_notes == 0.0 && p.long_notes.is_sign_positive());
    }
    #[test]
    fn unsure_melody_is_an_estimate() {
        let with = |c: f32| {
            difficulty_parts(&chart(
                (0..40).map(|i| Note { confidence: c, ..note(i * 500, 450, 60.0) }).collect(),
            ))
            .map(|p| p.estimated)
        };
        assert_eq!([0.5, 0.75, 0.9].map(with), [Some(true), Some(true), Some(false)]);
        // Notes that are too uncertain to be used count against the melody as well.
        let half = chart(
            (0..40)
                .map(|i| Note {
                    confidence: if i % 2 == 0 { 0.95 } else { 0.1 },
                    ..note(i * 500, 450, 60.0)
                })
                .collect(),
        );
        assert!(difficulty_parts(&half).unwrap().estimated);
    }
    #[test]
    fn key_suggestions() {
        let singer = range(45.0, 48.0, 62.0, 66.0);
        assert_eq!(suggest_key(&range(48.0, 50.0, 60.0, 64.0), &singer), 0);
        // Slightly too high: just enough down, no more.
        let s = suggest_key(&range(52.0, 53.0, 65.0, 69.0), &singer);
        assert_eq!(s, -3);
        // A song one octave up is best sung an octave down without touching the key.
        assert_eq!(suggest_key(&range(60.0, 62.0, 72.0, 76.0), &singer), 0);
        for lo in 30..80 {
            let k = suggest_key(
                &range(lo as f32, lo as f32 + 2.0, lo as f32 + 14.0, lo as f32 + 18.0),
                &singer,
            );
            assert!((-6..=6).contains(&k));
        }
    }
    #[test]
    fn transposes() {
        assert_eq!(transpose_key_name("C#m", -2).as_deref(), Some("Bm"));
        assert_eq!(transpose_key_name("Bb", 3).as_deref(), Some("C#"));
        assert_eq!(transpose_key_name("?", 1), None);
        let c = transpose_chart(&chart(vec![note(0, 100, 60.0)]), -3);
        assert_eq!(c.notes[0].midi, 57.0);
        assert_eq!(transpose_range(&range(1., 2., 3., 4.), 1).p90, 4.0);
    }
}
