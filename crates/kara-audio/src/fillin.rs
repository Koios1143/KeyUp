//! Decides when the original vocal should step in: while a line is due and nobody sings it.

use kara_core::{Chart, Part};

/// Silence tolerated inside a line before the original takes over.
const PATIENCE_MS: f64 = 480.0;
/// Singing needed to take the line back. Long enough to ignore a cough.
const CONFIRM_MS: f64 = 60.0;
const ATTACK_MS: f64 = 90.0;
const RELEASE_MS: f64 = 170.0;
/// Notes closer than this belong to one phrase.
const JOIN_MS: f64 = 350.0;

/// Everybody together comes last.
const ALL: usize = Part::EACH.len();
fn part(i: usize) -> Part {
    Part::EACH.get(i).copied().unwrap_or(Part::All)
}

#[derive(Clone, Copy, Default)]
struct Watch {
    absent: bool,
    sang: f64,
    silent: f64,
}

#[derive(Default)]
pub struct FillIn {
    /// Sorted by start: (start, end, part index).
    phrases: Vec<(f64, f64, usize)>,
    watch: [Watch; ALL + 1],
    level: f64,
}

fn index(p: Part) -> usize {
    Part::EACH.iter().position(|q| *q == p).unwrap_or(ALL)
}

impl FillIn {
    pub fn new(chart: &Chart) -> Self {
        let off = chart.offset_ms as f64;
        let mut spans: Vec<(f64, f64, usize)> = chart
            .notes
            .iter()
            .map(|n| (n.start_ms as f64 + off, n.end_ms as f64 + off, index(n.part)))
            .collect();
        if spans.is_empty() {
            for l in chart.lines.iter().filter(|l| !l.background) {
                spans.extend(
                    l.tokens
                        .iter()
                        .map(|t| (t.start_ms as f64 + off, t.end_ms as f64 + off, index(l.part))),
                );
            }
        }
        spans.retain(|s| s.1 > s.0);
        spans.sort_by(|a, b| {
            (a.2, a.0).partial_cmp(&(b.2, b.0)).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut phrases: Vec<(f64, f64, usize)> = vec![];
        for s in spans {
            match phrases.last_mut() {
                Some(l) if l.2 == s.2 && s.0 <= l.1 + JOIN_MS => l.1 = l.1.max(s.1),
                _ => phrases.push(s),
            }
        }
        phrases.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { phrases, ..Default::default() }
    }
    /// `voiced(part)` is `None` when no microphone is assigned to the part: then it is always filled
    /// in, which also turns any duet into a playable solo. Returns the level, 0–1.
    pub fn update(
        &mut self,
        pos_ms: f64,
        dt_ms: f64,
        voiced: impl Fn(Part) -> Option<bool>,
    ) -> f32 {
        let now = |p: &&(f64, f64, usize)| p.0 <= pos_ms && pos_ms < p.1;
        for (i, w) in self.watch.iter_mut().enumerate() {
            match voiced(part(i)) {
                None => *w = Watch { absent: true, ..Default::default() },
                Some(true) => {
                    w.sang += dt_ms;
                    if w.sang >= CONFIRM_MS {
                        (w.absent, w.silent) = (false, 0.0);
                    }
                }
                Some(false) => {
                    w.sang = 0.0;
                    if self.phrases.iter().any(|p| p.2 == i && now(&p)) {
                        w.silent += dt_ms;
                    }
                    if w.silent >= PATIENCE_MS {
                        w.absent = true;
                    }
                }
            }
        }
        // Between phrases the vocal stem is silent, so get ready for whoever is next.
        let mut active = self.phrases.iter().filter(now).peekable();
        let want = if active.peek().is_some() {
            active.any(|p| self.watch[p.2].absent)
        } else {
            self.phrases.iter().find(|p| p.0 > pos_ms).is_some_and(|p| self.watch[p.2].absent)
        };
        let (target, tau) = if want { (1.0, ATTACK_MS) } else { (0.0, RELEASE_MS) };
        self.level += (target - self.level) * (1.0 - (-dt_ms / tau).exp());
        self.level as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::Note;
    fn chart(notes: &[(u32, u32, Part)]) -> Chart {
        Chart {
            version: 1,
            song_id: String::new(),
            lines: vec![],
            notes: notes
                .iter()
                .map(|n| Note {
                    start_ms: n.0,
                    end_ms: n.1,
                    midi: 60.0,
                    part: n.2,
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
    fn run(f: &mut FillIn, from: f64, to: f64, v: Option<bool>) -> f32 {
        let (mut t, mut l) = (from, 0.0);
        while t < to {
            l = f.update(t, 5.0, |_| v);
            t += 5.0;
        }
        l
    }
    #[test]
    fn steps_in_and_out() {
        let mut f = FillIn::new(&chart(&[
            (1000, 1500, Part::A),
            (1600, 5000, Part::A),
            (8000, 9000, Part::A),
        ]));
        assert_eq!(f.phrases.len(), 2);
        assert!(run(&mut f, 0.0, 1000.0, Some(false)) < 0.01, "silence before the line is fine");
        assert!(run(&mut f, 1000.0, 2000.0, Some(true)) < 0.01);
        assert!(run(&mut f, 2000.0, 2400.0, Some(false)) < 0.01, "a breath");
        assert!(run(&mut f, 2400.0, 3000.0, Some(false)) > 0.95);
        assert!(run(&mut f, 3000.0, 3040.0, Some(true)) > 0.95, "a cough does not count");
        assert!(run(&mut f, 3100.0, 3900.0, Some(true)) < 0.05);
        assert!(run(&mut f, 3900.0, 4900.0, Some(false)) > 0.95);
        assert!(run(&mut f, 5000.0, 8100.0, Some(false)) > 0.95, "stays for the next line");
    }
    #[test]
    fn unassigned_part_is_always_sung() {
        let mut f = FillIn::new(&chart(&[(1000, 2000, Part::A), (3000, 4000, Part::B)]));
        let v = |p| (p == Part::A).then_some(true);
        let mut at =
            |a: i32, b: i32| (a..b).step_by(5).fold(0.0, |_, t| f.update(t as f64, 5.0, v));
        assert!(at(0, 1900) < 0.01);
        assert!(at(1900, 3500) > 0.95);
    }
    #[test]
    fn eight_people_take_turns() {
        let notes: Vec<_> =
            (0..8).map(|i| (1000 + i * 2000, 2900 + i * 2000, Part::EACH[i as usize])).collect();
        let mut f = FillIn::new(&chart(&notes));
        // Nobody has the microphone for the seventh.
        let v = |p| (p != Part::G).then_some(true);
        let mut at =
            |a: i32, b: i32| (a..b).step_by(5).fold(0.0, |_, t| f.update(t as f64, 5.0, v));
        assert!(at(0, 12_800) < 0.01);
        assert!(at(12_800, 14_000) > 0.95);
        assert!(at(14_000, 16_800) < 0.01);
    }
}
