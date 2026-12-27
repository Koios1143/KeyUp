//! What the effects need to know about the song: melody, scale and tempo.

use kara_core::Chart;

/// Immutable; build it on a normal thread and share it between voices with `Arc`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoiceGuide {
    /// (start, end, midi), by start.
    notes: Vec<(f64, f64, f32)>,
    longest: f64,
    /// Pitch classes of the scale, bit 0 is C. `None` if the key is unknown.
    scale: Option<u16>,
    /// How far the song is from A = 440 Hz, in semitones.
    tuning: f32,
    beat_ms: Option<f32>,
}

const MAJOR: u16 = 0b1010_1011_0101;
const MINOR: u16 = 0b0101_1010_1101;

fn rotate(mask: u16, by: i32) -> u16 {
    let k = by.rem_euclid(12) as u32;
    ((mask as u32) << k | (mask as u32) >> (12 - k)) as u16 & 0xFFF
}
/// "C#m" → (1, true)
fn parse_key(key: &str) -> Option<(i32, bool)> {
    let mut c = key.trim().chars();
    let base = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = c.as_str();
    let (sharp, rest) = if let Some(r) = rest.strip_prefix(['#', '♯']) {
        (1, r)
    } else if let Some(r) = rest.strip_prefix(['b', '♭']) {
        (-1, r)
    } else {
        (0, rest)
    };
    let mode = rest.trim().to_lowercase();
    Some((
        base + sharp,
        mode.starts_with("min") || (mode.starts_with('m') && !mode.starts_with("maj")),
    ))
}

impl VoiceGuide {
    /// `key` is the original key such as "C#m"; without it, it is estimated from the melody.
    /// Without `bpm`, the tempo comes from the beats in the chart.
    pub fn new(chart: Option<&Chart>, key: Option<&str>, bpm: Option<f32>) -> Self {
        let off = chart.map_or(0.0, |c| c.offset_ms as f64);
        let mut notes: Vec<_> = chart
            .iter()
            .flat_map(|c| c.sung_notes())
            .filter(|n| n.end_ms > n.start_ms && n.midi.is_finite())
            .map(|n| (n.start_ms as f64 + off, n.end_ms as f64 + off, n.midi))
            .collect();
        notes.sort_by(|a, b| a.0.total_cmp(&b.0));

        // Mean deviation from the tempered scale, on a circle of one semitone.
        let (mut s, mut c, mut sum) = (0.0f64, 0.0f64, 0.0f64);
        for n in &notes {
            let (a, b) = (std::f64::consts::TAU * n.2 as f64).sin_cos();
            s += a * (n.1 - n.0);
            c += b * (n.1 - n.0);
            sum += n.1 - n.0;
        }
        let tuning = if sum > 0.0 && s.hypot(c) > 0.5 * sum {
            (s.atan2(c) / std::f64::consts::TAU) as f32
        } else {
            0.0
        };
        for n in &mut notes {
            let even = (n.2 - tuning).round() + tuning;
            if (n.2 - even).abs() < 0.4 {
                n.2 = even;
            }
        }
        let mut time = [0.0f64; 12];
        for n in &notes {
            time[((n.2 - tuning).round() as i32).rem_euclid(12) as usize] += n.1 - n.0;
        }
        let scale =
            key.and_then(parse_key).or_else(|| Self::estimate(&time)).map(|(root, minor)| {
                let raised = time[(root + 11).rem_euclid(12) as usize]
                    > time[(root + 10).rem_euclid(12) as usize];
                // Harmonic minor if the melody uses the leading tone.
                let mask = if !minor {
                    MAJOR
                } else if raised {
                    MINOR & !(1 << 10) | 1 << 11
                } else {
                    MINOR
                };
                rotate(mask, root)
            });

        let beats = chart.map_or(&[][..], |c| &c.beats_ms[..]);
        let mut gaps: Vec<u32> = beats
            .windows(2)
            .filter_map(|w| w[1].checked_sub(w[0]))
            .filter(|g| (200..3000).contains(g))
            .collect();
        gaps.sort_unstable();
        let beat_ms = bpm
            .filter(|b| (20.0..400.0).contains(b))
            .map(|b| 60_000.0 / b)
            .or_else(|| gaps.get(gaps.len() / 2).map(|g| *g as f32));
        Self {
            longest: notes.iter().map(|n| n.1 - n.0).fold(0.0, f64::max),
            notes,
            scale,
            tuning,
            beat_ms,
        }
    }
    /// Krumhansl's key profiles.
    fn estimate(time: &[f64; 12]) -> Option<(i32, bool)> {
        const P: [[f64; 12]; 2] = [
            [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88],
            [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17],
        ];
        if time.iter().filter(|t| **t > 0.0).count() < 4 {
            return None;
        }
        let mean = time.iter().sum::<f64>() / 12.0;
        let score = |root: usize, m: usize| {
            let pm = P[m].iter().sum::<f64>() / 12.0;
            let (mut a, mut b) = (0.0, 0.0);
            for i in 0..12 {
                a += (time[(i + root) % 12] - mean) * (P[m][i] - pm);
                b += (P[m][i] - pm).powi(2);
            }
            a / b.sqrt()
        };
        (0..24)
            .max_by(|a, b| score(a % 12, a / 12).total_cmp(&score(b % 12, b / 12)))
            .map(|i| ((i % 12) as i32, i >= 12))
    }

    /// Echo interval in real milliseconds at playback speed `rate`: the beat or a simple fraction or
    /// multiple of it, whichever is a usable length.
    pub fn echo_ms(&self, rate: f32) -> Option<f32> {
        let mut ms = self.beat_ms? / rate.clamp(0.25, 4.0);
        while ms > 450.0 {
            ms /= 2.0;
        }
        while ms <= 225.0 {
            ms *= 2.0;
        }
        Some(ms)
    }
    /// Pitch the singer most likely means: the written note in the octave they are singing, or if
    /// they are doing something else, the nearest tone of the scale. `key` transposes the song.
    pub fn target(&self, song_ms: Option<f64>, sung: f32, key: f32, last: Option<f32>) -> f32 {
        song_ms
            .and_then(|t| self.note(t, sung, key))
            .unwrap_or_else(|| self.nearest(sung, key, last))
    }
    fn note(&self, t: f64, sung: f32, key: f32) -> Option<f32> {
        const EARLY: f64 = 90.0;
        const LATE: f64 = 90.0;
        let end = self.notes.partition_point(|n| n.0 <= t + EARLY);
        let mut best: Option<f32> = None;
        for n in self.notes[..end].iter().rev() {
            if n.0 < t - LATE - self.longest {
                break;
            }
            if n.1 + LATE < t {
                continue;
            }
            let m = n.2 + key;
            let m = m + 12.0 * ((sung - m) / 12.0).round();
            if (sung - m).abs() < 2.5 && best.is_none_or(|b| (sung - m).abs() < (sung - b).abs()) {
                best = Some(m);
            }
        }
        best
    }
    fn contains(&self, step: i32, key: i32) -> bool {
        self.scale.is_none_or(|m| m >> (step - key).rem_euclid(12) & 1 == 1)
    }
    fn nearest(&self, sung: f32, key: f32, last: Option<f32>) -> f32 {
        let tune = self.tuning + key - key.round();
        let x = sung - tune;
        let base = x.round() as i32;
        let best = (base - 2..=base + 2)
            .filter(|s| self.contains(*s, key.round() as i32))
            .map(|s| s as f32)
            .min_by(|a, b| (x - a).abs().total_cmp(&(x - b).abs()))
            .unwrap_or(base as f32)
            + tune;
        match last {
            // Between two tones, stay with the present one.
            Some(l) if (sung - l).abs() < (sung - best).abs() + 0.2 && (sung - l).abs() < 1.2 => l,
            _ => best,
        }
    }
    /// Semitones from `pitch` to its harmony: a third within the scale. Without a known key a fifth
    /// above or a fourth below, which are neither major nor minor.
    pub fn harmony(&self, pitch: f32, key: f32, upper: bool) -> f32 {
        if self.scale.is_none() {
            return if upper { 7.0 } else { -5.0 };
        }
        let k = key.round() as i32;
        let p = (pitch - self.tuning - (key - key.round())).round() as i32;
        let dir = if upper { 1 } else { -1 };
        [3, 4, 5].into_iter().find(|d| self.contains(p + dir * d, k)).unwrap_or(4) as f32
            * dir as f32
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kara_core::{Note, Part};
    pub fn chart(notes: &[(u32, u32, f32)]) -> Chart {
        Chart {
            version: 1,
            song_id: String::new(),
            lines: vec![],
            notes: notes
                .iter()
                .map(|n| Note {
                    start_ms: n.0,
                    end_ms: n.1,
                    midi: n.2,
                    part: Part::A,
                    line: None,
                    token: None,
                    confidence: 1.0,
                })
                .collect(),
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        }
    }
    fn key(k: &str) -> VoiceGuide {
        VoiceGuide::new(None, Some(k), None)
    }
    #[test]
    fn keys() {
        assert_eq!(parse_key("C#m"), Some((1, true)));
        assert_eq!(parse_key("Bb major"), Some((10, false)));
        assert_eq!(parse_key("A minor"), Some((9, true)));
        assert_eq!(parse_key("Ebmaj"), Some((3, false)));
        assert_eq!(parse_key("?"), None);
        assert_eq!(key("C").scale, key("Am").scale);
        let scale: Vec<_> = [60.0, 62.0, 64.0, 65.0, 67.0, 69.0, 71.0, 72.0, 67.0, 60.0]
            .iter()
            .enumerate()
            .map(|(i, m)| (i as u32 * 500, i as u32 * 500 + 480, *m))
            .collect();
        assert_eq!(VoiceGuide::new(Some(&chart(&scale)), None, None).scale, key("C").scale);
    }
    #[test]
    fn thirds_follow_the_scale() {
        let up = |g: &VoiceGuide, k: f32| {
            [60.0, 62.0, 64.0, 65.0, 67.0, 69.0, 71.0].map(|p| g.harmony(p + k, k, true))
        };
        assert_eq!(up(&key("C"), 0.0), [4.0, 3.0, 3.0, 4.0, 4.0, 3.0, 3.0]);
        assert_eq!(
            up(&key("C"), 3.0),
            [4.0, 3.0, 3.0, 4.0, 4.0, 3.0, 3.0],
            "moves with the playback key"
        );
        let down =
            [60.0, 62.0, 64.0, 65.0, 67.0, 69.0, 71.0].map(|p| key("C").harmony(p, 0.0, false));
        assert_eq!(down, [-3.0, -3.0, -4.0, -3.0, -3.0, -4.0, -4.0]);
        // In A minor with a G sharp in the melody, E gets G sharp.
        let g = VoiceGuide::new(
            Some(&chart(&[(0, 500, 69.0), (500, 1000, 68.0), (1000, 2000, 69.0)])),
            Some("Am"),
            None,
        );
        assert_eq!(g.harmony(64.0, 0.0, true), 4.0);
        assert_eq!(key("Am").harmony(64.0, 0.0, true), 3.0);
        assert_eq!(VoiceGuide::default().harmony(64.0, 0.0, true), 7.0);
    }
    #[test]
    fn targets() {
        let mut c = chart(&[(1000, 2000, 60.0), (2000, 3000, 63.0)]);
        c.offset_ms = 100;
        let g = VoiceGuide::new(Some(&c), Some("C"), None);
        assert_eq!(g.target(Some(1500.0), 61.2, 0.0, None), 60.0);
        assert_eq!(g.target(Some(1500.0), 47.4, 0.0, None), 48.0, "an octave lower");
        assert_eq!(g.target(Some(1500.0), 62.8, 2.0, None), 62.0, "transposed");
        assert_eq!(g.target(Some(2500.0), 62.7, 0.0, None), 63.0, "chart wins over the scale");
        assert_eq!(g.target(Some(1500.0), 66.8, 0.0, None), 67.0, "singing something else");
        assert_eq!(g.target(None, 61.2, 0.0, None), 62.0);
        assert_eq!(g.target(None, 61.05, 0.0, Some(60.0)), 60.0, "no flutter between two tones");
        assert_eq!(g.target(Some(2090.0), 60.2, 0.0, None), 60.0, "late singers keep their note");
        assert_eq!(g.target(Some(2090.0), 62.9, 0.0, None), 63.0);
        let g = VoiceGuide::new(
            Some(&chart(&[(0, 500, 60.3), (500, 1000, 62.28), (1000, 1500, 64.33)])),
            Some("C"),
            None,
        );
        assert!((g.target(None, 67.1, 0.0, None) - 67.3).abs() < 0.03, "follows the song's tuning");
    }
    #[test]
    fn echo_follows_the_beat() {
        let g = |b| VoiceGuide::new(None, None, Some(b));
        assert_eq!(g(120.0).echo_ms(1.0), Some(250.0));
        assert_eq!(g(75.0).echo_ms(1.0), Some(400.0));
        assert_eq!(g(120.0).echo_ms(0.625), Some(400.0));
        let mut c = chart(&[]);
        c.beats_ms = vec![0, 600, 1200, 1800, 5000];
        assert_eq!(VoiceGuide::new(Some(&c), None, None).echo_ms(1.0), Some(300.0));
        assert_eq!(VoiceGuide::default().echo_ms(1.0), None);
    }
}
