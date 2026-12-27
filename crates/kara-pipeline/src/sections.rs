//! Where the chorus is, from everything that is known: returning melody and harmony, returning
//! words, loudness of the mix and height of the voice. Words alone mislead: later choruses often
//! have new words, and a quiet opening may repeat its own.

use kara_core::{F0Track, Line, Section, SectionKind};
use std::{cell::RefCell, collections::HashMap};

/// Time step of [`Curve`] and of all comparisons here.
pub const STEP_MS: u32 = 250;
const STEP: f32 = STEP_MS as f32;

/// Harmony and loudness of the mix, one value per [`STEP_MS`].
#[derive(Debug, Clone, Default)]
pub struct Curve {
    /// Energy per pitch class, centred and of length 1, so that a product is a similarity.
    pub chroma: Vec<[f32; 12]>,
    pub level_db: Vec<f32>,
}

/// Length of a chorus. Outside the usual range it counts less.
const LEN_MS: std::ops::RangeInclusive<u32> = 11_000..=46_000;
const USUAL_MS: std::ops::RangeInclusive<u32> = 15_000..=40_000;
/// A line this much more prominent than the average of the song begins to look like a chorus.
const PROMINENT: f32 = 0.2;
/// Similarity from which a passage is a repetition of another.
const SAME: f32 = 0.6;
/// Seconds of evidence each part has to outweigh, so that whole passages win over fragments.
const PER_PART: f32 = 3.0;

struct Sung {
    start: u32,
    end: u32,
    text: String,
    /// How much it stands out by pitch, loudness and repeated words.
    weight: f32,
}
impl Sung {
    fn secs(&self) -> f32 {
        (self.end - self.start) as f32 / 1000.0
    }
}

/// Lines `from..=to`.
type Span = (usize, usize);

struct Choice {
    score: f32,
    /// Mean prominence above [`PROMINENT`].
    stands_out: f32,
    /// Some repetition has nearly all the words too.
    same_words: bool,
    /// In order of time.
    parts: Vec<Span>,
}
impl Choice {
    /// A single passage has to stand out on its own, one that returns only a little. One that
    /// returns with its words may be as loud and as high as the rest of the song, but not a quiet
    /// opening.
    fn is_chorus(&self) -> bool {
        self.stands_out
            >= if self.parts.len() < 2 {
                0.3
            } else if self.same_words {
                -0.2
            } else {
                0.05
            }
    }
}

struct Song<'a> {
    lines: Vec<Sung>,
    curve: &'a Curve,
    /// MIDI per step, 0 without voice.
    voice: Vec<f32>,
    /// Running sums of the similarity to what comes a number of steps later, for a transposition.
    sums: RefCell<HashMap<(usize, usize), Vec<f32>>>,
}

fn plain(l: &Line) -> String {
    l.tokens
        .iter()
        .flat_map(|t| t.text.chars())
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn voice(f0: &F0Track) -> Vec<f32> {
    if !(f0.hop_ms > 0.0 && f0.hop_ms <= STEP) {
        return vec![];
    }
    let per = (STEP / f0.hop_ms).round() as usize;
    f0.cents
        .chunks(per)
        .map(|c| {
            let mut v: Vec<u16> = c.iter().copied().filter(|c| *c > 0).collect();
            if v.len() * 3 < per {
                return 0.0;
            }
            v.sort_unstable();
            v[v.len() / 2] as f32 / 100.0
        })
        .collect()
}

/// Mean and deviation, weighted.
fn spread(v: impl Iterator<Item = (f32, f32)> + Clone) -> (f32, f32) {
    let w: f32 = v.clone().map(|x| x.1).sum::<f32>().max(1e-6);
    let mean = v.clone().map(|x| x.0 * x.1).sum::<f32>() / w;
    (mean, (v.map(|x| (x.0 - mean).powi(2) * x.1).sum::<f32>() / w).sqrt())
}

impl<'a> Song<'a> {
    fn new(lines: &[Line], curve: &'a Curve, f0: Option<&F0Track>) -> Self {
        let voice = f0.map(voice).unwrap_or_default();
        let mut sung: Vec<Sung> = lines
            .iter()
            .filter(|l| !l.background && !l.tokens.is_empty() && l.end_ms > l.start_ms)
            .map(|l| Sung { start: l.start_ms, end: l.end_ms, text: plain(l), weight: 0.0 })
            .collect();
        sung.sort_by_key(|l| l.start);
        let mean = |v: &[f32], l: &Sung, ok: &dyn Fn(f32) -> bool| {
            let (a, b) = ((l.start / STEP_MS) as usize, l.end.div_ceil(STEP_MS) as usize);
            let v: Vec<f32> = v
                .get(a.min(v.len())..b.min(v.len()))
                .unwrap_or_default()
                .iter()
                .copied()
                .filter(|x| ok(*x))
                .collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        let pitch: Vec<Option<f32>> = sung.iter().map(|l| mean(&voice, l, &|x| x > 0.0)).collect();
        let level: Vec<Option<f32>> =
            sung.iter().map(|l| mean(&curve.level_db, l, &f32::is_finite)).collect();
        let stands = |v: &[Option<f32>], least: f32| -> Vec<f32> {
            let known = v.iter().zip(&sung).filter_map(|(x, l)| Some(((*x)?, l.secs())));
            let (m, _) = spread(known.clone());
            // One silent line must not make all others look alike.
            let (_, d) = spread(known.map(|(x, w)| (x.max(m - 8.0), w)));
            v.iter().map(|x| x.map_or(0.0, |x| ((x - m) / d.max(least)).clamp(-1.5, 1.5))).collect()
        };
        let (high, loud) = (stands(&pitch, 1.5), stands(&level, 0.6));
        let again: Vec<bool> = sung
            .iter()
            .map(|l| {
                l.text.chars().count() >= 6 && sung.iter().filter(|o| o.text == l.text).count() > 1
            })
            .collect();
        for (i, l) in sung.iter_mut().enumerate() {
            l.weight = 0.45 * high[i] + 0.5 * loud[i] + if again[i] { 0.4 } else { 0.0 }
        }
        Self { lines: sung, curve, voice, sums: Default::default() }
    }

    /// How alike the `len` steps from `a` and from `b` are, 1 = the same. The later passage is
    /// `shift` semitones higher.
    fn alike(&self, a: usize, b: usize, len: usize, shift: usize) -> f32 {
        let c = &self.curve.chroma;
        let (a, lag) = (a.min(b), a.abs_diff(b));
        if len == 0 || lag == 0 || a + lag + len > c.len() {
            return 0.0;
        }
        let mut sums = self.sums.borrow_mut();
        let s = sums.entry((lag, shift)).or_insert_with(|| {
            let mut sum = 0.0;
            std::iter::once(0.0)
                .chain((0..c.len() - lag).map(|i| {
                    sum += self.alike_at(i, i + lag, shift);
                    sum
                }))
                .collect()
        });
        (s[a + len] - s[a]) / len as f32
    }
    fn alike_at(&self, a: usize, b: usize, shift: usize) -> f32 {
        let (x, y) = (&self.curve.chroma[a], &self.curve.chroma[b]);
        let harmony: f32 = (0..12).map(|k| x[k] * y[(k + shift) % 12]).sum();
        let at = |i: usize| self.voice.get(i).copied().unwrap_or(0.0);
        let (p, q) = (at(a), at(b));
        // Without a voice in both places the harmony decides alone.
        let melody = if p > 0.0 && q > 0.0 {
            let d = (q - p - shift as f32 + 6.0).rem_euclid(12.0) - 6.0;
            f32::from(d.abs() < 1.0)
        } else if p > 0.0 || q > 0.0 {
            0.0
        } else {
            harmony
        };
        0.5 * harmony + 0.5 * melody
    }

    /// The same for two times in the song; words and beats of a repetition are never exactly in
    /// step.
    fn returns(&self, a: u32, b: u32, len_ms: u32) -> f32 {
        let (a, b, len) =
            ((a / STEP_MS) as usize, (b / STEP_MS) as i64, (len_ms / STEP_MS) as usize);
        // Up to a third higher: the last chorus is often transposed. That needs a better match.
        (0..=3)
            .flat_map(|s| (-3..=3).filter_map(move |o| usize::try_from(b + o).ok().map(|b| (s, b))))
            .map(|(s, b)| self.alike(a, b, len, s) - if s > 0 { 0.1 } else { 0.0 })
            .fold(0.0, f32::max)
    }

    fn worth(&self, (a, b): Span) -> f32 {
        self.lines[a..=b].iter().map(|l| l.secs() * (l.weight - PROMINENT)).sum()
    }

    /// The passage, with its repetitions, that looks most like a chorus.
    fn best(&self) -> Option<Choice> {
        let l = &self.lines;
        let mut best: Option<Choice> = None;
        for i in 0..l.len() {
            for j in i..l.len() {
                if j > i && l[j].start.saturating_sub(l[j - 1].end) > 6000 {
                    break;
                }
                let len = l[j].end.saturating_sub(l[i].start);
                if len > *LEN_MS.end() {
                    break;
                }
                if len < *LEN_MS.start() {
                    continue;
                }
                let own = self.worth((i, j));
                let words: usize = l[i..=j].iter().map(|l| l.text.chars().count()).sum();
                let mut found: Vec<(f32, f32, bool, Span)> = vec![];
                for q in 0..l.len() {
                    if l[q].start.abs_diff(l[i].start) + 1000 < len {
                        continue;
                    }
                    let same: usize = l[i..=j]
                        .iter()
                        .zip(&l[q..])
                        .filter(|(a, b)| a.text == b.text)
                        .map(|(a, _)| a.text.chars().count())
                        .sum();
                    let same = same as f32 / words.max(1) as f32;
                    let sound = self.returns(l[i].start, l[q].start, len);
                    // How much of the passage counts as repeated: all of it by its sound, otherwise
                    // the lines with the same words.
                    let (alike, share) = if sound < SAME && same > 0.5 {
                        (0.5 + 0.5 * same, same)
                    } else {
                        (sound, 1.0)
                    };
                    let Some(z) = (q..l.len())
                        .take_while(|z| {
                            l[*z].end <= l[q].start + len + 1500
                                && (*z == q || l[*z].start.saturating_sub(l[z - 1].end) <= 6000)
                        })
                        .last()
                    else {
                        continue;
                    };
                    if alike >= SAME && (l[z].end - l[q].start) as f32 >= 0.6 * len as f32 {
                        found.push((alike, share, same > 0.8, (q, z)))
                    }
                }
                found.sort_by(|a, b| b.0.total_cmp(&a.0));
                let (mut parts, mut score, mut same_words) = (vec![(i, j)], own - PER_PART, false);
                for (alike, share, words, (q, z)) in found {
                    if parts
                        .iter()
                        .any(|(a, b)| l[z].end > l[*a].start + 500 && l[q].start + 500 < l[*b].end)
                    {
                        continue;
                    }
                    let gain = self.worth((q, z))
                        + 0.35 * share * (l[z].end - l[q].start) as f32 / 1000.0
                            * ((alike - 0.5) / 0.3).min(1.0)
                        - PER_PART;
                    if gain > 0.0 {
                        parts.push((q, z));
                        score += gain;
                        same_words |= words
                    }
                }
                if !USUAL_MS.contains(&len) {
                    score *= 0.8
                }
                if best.as_ref().is_none_or(|b| score > b.score) {
                    parts.sort_unstable();
                    best = Some(Choice {
                        score,
                        stands_out: own / (len as f32 / 1000.0),
                        same_words,
                        parts,
                    });
                }
            }
        }
        best
    }
}

/// The last bar line, or beat, before a line, unless the line before is still sung there.
fn bar_before(start: u32, before: u32, bars: &[u32]) -> u32 {
    let reach = start.saturating_sub(2500).max(before);
    bars.iter()
        .copied()
        .rev()
        .find(|b| *b <= start + 100)
        .filter(|b| *b >= reach)
        .unwrap_or(start)
        .min(start)
}

/// Parts of the song and where a preview should start. There is a chorus among the parts only if
/// there is good evidence for one; the preview then starts at the best guess. `bars` are bar lines
/// or beats.
pub fn sections(
    lines: &[Line],
    duration_ms: u32,
    curve: &Curve,
    f0: Option<&F0Track>,
    bars: &[u32],
    highlight: Option<u32>,
) -> (Vec<Section>, u32) {
    let song = Song::new(lines, curve, f0);
    let l = &song.lines;
    let late = duration_ms.saturating_sub(10_000);
    if l.is_empty() {
        return (
            vec![],
            highlight.map_or(duration_ms / 4, |h| h.saturating_sub(PREVIEW_LEAD_MS)).min(late),
        );
    }
    let best = song.best();
    let chorus: &[Span] = best.as_ref().filter(|b| b.is_chorus()).map_or(&[], |b| &b.parts);

    let start_of = |i: usize| bar_before(l[i].start, if i > 0 { l[i - 1].end } else { 0 }, bars);
    // The part that stands out most, not the first: an opening may anticipate the chorus quietly.
    let level =
        |s: &Span| song.worth(*s) / l[s.0..=s.1].iter().map(Sung::secs).sum::<f32>().max(1.0);
    let guess = best.as_ref().and_then(|b| {
        let top = b.parts.iter().map(level).fold(f32::MIN, f32::max);
        b.parts.iter().find(|s| level(s) >= top - 0.4).map(|s| s.0)
    });
    // Without a passage of that length: where the audio repeats, or the first line.
    let near = |h: u32| (0..l.len()).min_by_key(|i| l[*i].start.abs_diff(h));
    let at = guess.or_else(|| highlight.and_then(near)).unwrap_or(0);
    // Not into the end of the line before.
    let from = start_of(at);
    let preview = from
        .saturating_sub(PREVIEW_LEAD_MS)
        .max(if at > 0 { l[at - 1].end.min(from) } else { 0 })
        .min(late);

    // Blocks of lines: choruses, and what lies between them, divided at pauses.
    let inside = |i: usize| chorus.iter().position(|(a, b)| (*a..=*b).contains(&i));
    let mut blocks: Vec<(SectionKind, usize, usize)> = vec![];
    for i in 0..l.len() {
        let kind = if inside(i).is_some() { SectionKind::Chorus } else { SectionKind::Verse };
        match blocks.last_mut() {
            Some(b)
                if b.0 == kind
                    && inside(i) == inside(b.2)
                    && l[i].start.saturating_sub(l[b.2].end) <= 6000 =>
            {
                b.2 = i
            }
            _ => blocks.push((kind, i, i)),
        }
    }
    // Between the second and the last chorus, new words are a bridge.
    let at: Vec<usize> =
        (0..blocks.len()).filter(|b| blocks[*b].0 == SectionKind::Chorus).collect();
    if at.len() >= 3 {
        for b in &mut blocks[at[1] + 1..at[at.len() - 1]] {
            if b.0 == SectionKind::Verse {
                b.0 = SectionKind::Bridge
            }
        }
    }

    let (mut out, mut end): (Vec<Section>, u32) = (vec![], 0);
    for (kind, a, b) in blocks {
        let start = start_of(a).max(end);
        let gap = start - end;
        match out.last_mut() {
            None if gap >= 3000 => {
                out.push(Section { kind: SectionKind::Intro, start_ms: 0, end_ms: start })
            }
            Some(_) if gap >= 8000 => {
                out.push(Section { kind: SectionKind::Solo, start_ms: end, end_ms: start })
            }
            Some(p) => p.end_ms = start,
            None => {}
        }
        end = l[a..=b].iter().map(|l| l.end).max().unwrap_or(start).max(start);
        out.push(Section { kind, start_ms: start, end_ms: end });
    }
    if duration_ms > end + 3000 {
        out.push(Section { kind: SectionKind::Outro, start_ms: end, end_ms: duration_ms })
    }
    (out, preview)
}

/// A preview starts this long before the chorus.
const PREVIEW_LEAD_MS: u32 = 600;

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::{Part, Token};

    /// Passages of 20 s with four lines each, a pause of `rest` before each: (tune, level in dB,
    /// words). A tune is a chord progression and a melody around a certain height.
    struct Made {
        lines: Vec<Line>,
        curve: Curve,
        f0: F0Track,
        bars: Vec<u32>,
        len: u32,
    }
    fn made(parts: &[(usize, f32, &str)]) -> Made {
        let (mut lines, mut curve) = (vec![], Curve::default());
        let mut cents = vec![0u16; 1000];
        let quiet = |c: &mut Curve, n: usize| {
            for _ in 0..n {
                c.chroma.push([0.0; 12]);
                c.level_db.push(-30.0)
            }
        };
        quiet(&mut curve, 40);
        for (tune, db, words) in parts {
            let height = [60.0, 62.0, 67.0, 61.0][*tune];
            for k in 0..4 {
                let start = curve.level_db.len() as u32 * STEP_MS;
                let text: String = if words.is_empty() {
                    format!("words number {} {k}", lines.len())
                } else {
                    format!("{words} {k}")
                };
                lines.push(Line {
                    id: lines.len().to_string(),
                    start_ms: start + 200,
                    end_ms: start + 4600,
                    part: Part::A,
                    background: false,
                    spoken: None,
                    tokens: vec![Token {
                        text,
                        start_ms: start + 200,
                        end_ms: start + 4600,
                        ruby: None,
                        roman: None,
                        confidence: 0.9,
                    }],
                    translations: Default::default(),
                    origin: Default::default(),
                    confidence: 1.0,
                });
                for s in 0..20usize {
                    let root = [0, 5, 7, 9, 2, 4, 11, 1][(tune * 3 + k + s / 10) % 8];
                    let mut c = [-0.25f32; 12];
                    for n in [0, 4, 7] {
                        c[(root + n) % 12] = 0.75
                    }
                    let len = c.iter().map(|v| v * v).sum::<f32>().sqrt();
                    curve.chroma.push(c.map(|v| v / len));
                    curve.level_db.push(*db);
                    let note = height + ((s / 2 * (tune + 2) + k * 3) % 5) as f32;
                    cents.extend([if s == 19 { 0 } else { (note * 100.0) as u16 }; 25]);
                }
            }
        }
        let len = curve.level_db.len() as u32 * STEP_MS + 10_000;
        quiet(&mut curve, 40);
        cents.extend([0; 1000]);
        Made {
            lines,
            curve,
            f0: F0Track { hop_ms: 10.0, rms_db: vec![-20; cents.len()], cents },
            bars: (0..len / 2000).map(|b| b * 2000).collect(),
            len,
        }
    }
    impl Made {
        fn run(&self) -> (Vec<Section>, u32) {
            sections(&self.lines, self.len, &self.curve, Some(&self.f0), &self.bars, None)
        }
    }
    fn choruses(s: &[Section]) -> Vec<u32> {
        s.iter().filter(|s| s.kind == SectionKind::Chorus).map(|s| s.start_ms / 1000).collect()
    }

    #[test]
    fn choruses_with_new_words_are_found_by_their_melody() {
        // Verse, chorus, verse, chorus; every line has its own words. Passages start at 10, 30, 50,
        // 70 s.
        let (s, preview) =
            made(&[(0, -14.0, ""), (2, -10.0, ""), (0, -14.0, ""), (2, -10.0, "")]).run();
        assert_eq!(choruses(&s), [30, 70]);
        assert!((28_500..=30_200).contains(&preview), "{preview}");
        assert!(
            s.windows(2).all(|w| w[0].end_ms <= w[1].start_ms)
                && s.iter().all(|s| s.start_ms < s.end_ms)
        );
        assert_eq!((s[0].kind, s[s.len() - 1].kind), (SectionKind::Intro, SectionKind::Outro));
    }
    #[test]
    fn a_quiet_opening_that_repeats_its_words_is_no_chorus() {
        // As in a TV size: the opening twice, a verse, one chorus.
        let (s, preview) =
            made(&[(3, -20.0, "opening"), (3, -20.0, "opening"), (0, -14.0, ""), (2, -10.0, "")])
                .run();
        assert_eq!(choruses(&s), [70]);
        assert!((68_500..=70_200).contains(&preview), "{preview}");
    }
    #[test]
    fn new_words_before_the_last_chorus_are_a_bridge() {
        let m = made(&[
            (0, -14.0, ""),
            (2, -10.0, "again"),
            (0, -14.0, ""),
            (2, -10.0, "again"),
            (1, -13.0, ""),
            (2, -10.0, "again"),
        ]);
        use SectionKind::*;
        assert_eq!(
            m.run().0.iter().map(|s| s.kind).collect::<Vec<_>>(),
            [Intro, Verse, Chorus, Verse, Chorus, Bridge, Chorus, Outro]
        );
        // Repeated words are enough when nothing is known about the sound.
        let (s, preview) = sections(&m.lines, m.len, &Curve::default(), None, &[], None);
        assert_eq!(choruses(&s), [30, 70, 110]);
        assert_eq!(preview, 30_200 - 600);
    }
    #[test]
    fn a_refrain_as_loud_as_the_verses_is_found_by_its_words() {
        let mut m =
            made(&[(0, -12.0, ""), (2, -12.0, "refrain"), (1, -12.0, ""), (2, -12.0, "refrain")]);
        m.f0.cents.iter_mut().for_each(|c| {
            if *c > 0 {
                *c = 6000
            }
        });
        assert_eq!(choruses(&m.run().0), [30, 70]);
    }
    #[test]
    fn a_transposed_last_chorus_is_recognised() {
        let mut m = made(&[(0, -14.0, ""), (2, -10.0, ""), (0, -14.0, ""), (2, -10.0, "")]);
        for c in &mut m.curve.chroma[280..360] {
            c.rotate_right(2)
        }
        for c in &mut m.f0.cents[7000..9000] {
            if *c > 0 {
                *c += 200
            }
        }
        assert_eq!(choruses(&m.run().0), [30, 70]);
    }
    #[test]
    fn without_evidence_there_is_a_preview_but_no_chorus() {
        // Four different passages, equally loud; only their height differs a little.
        let mut m = made(&[(0, -12.0, ""), (1, -12.0, ""), (3, -12.0, ""), (0, -12.0, "")]);
        m.f0.cents.iter_mut().for_each(|c| {
            if *c > 0 {
                *c = 6000
            }
        });
        for (i, c) in m.curve.chroma.iter_mut().enumerate() {
            let mut v = [-0.09; 12];
            v[(i / 9 * 7 + i / 40) % 12] = 0.99;
            *c = v
        }
        let (s, preview) = m.run();
        assert!(choruses(&s).is_empty() && preview < m.len);
        // It starts where a line does.
        assert!(
            m.lines.iter().any(|l| (l.start_ms as i64 - preview as i64).abs() <= 1500),
            "{preview}"
        );
    }
    #[test]
    fn previews_do_not_start_inside_a_line() {
        let mut m = made(&[(0, -14.0, ""), (2, -10.0, ""), (0, -14.0, ""), (2, -10.0, "")]);
        // The line before the chorus lasts until 80 ms before it.
        m.lines[3].end_ms = 30_120;
        assert_eq!(m.run().1, 30_120);
    }
    #[test]
    fn nothing_to_go_by() {
        let none = Curve::default();
        assert_eq!(sections(&[], 100_000, &none, None, &[], None), (vec![], 25_000));
        assert_eq!(sections(&[], 100_000, &none, None, &[], Some(40_000)), (vec![], 39_400));
        let one = &made(&[(0, -14.0, "")]).lines[..1];
        let (s, preview) = sections(one, 60_000, &none, None, &[], None);
        assert_eq!(
            (s.iter().map(|s| s.kind).collect::<Vec<_>>(), preview),
            (vec![SectionKind::Intro, SectionKind::Verse, SectionKind::Outro], 9600)
        );
        // Broken input: lines beyond the end, a curve that is too short.
        let m = made(&[(0, -14.0, ""), (2, -10.0, "")]);
        let short = Curve {
            chroma: m.curve.chroma[..50].to_vec(),
            level_db: m.curve.level_db[..50].to_vec(),
        };
        assert!(sections(&m.lines, 20_000, &short, Some(&m.f0), &m.bars, Some(90_000)).1 <= 10_000);
    }
}
