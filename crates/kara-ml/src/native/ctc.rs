//! CTC forced alignment and greedy decoding on frame-wise log probabilities.

use crate::{AlignLine, AlignedLine, AlignedToken};
use std::collections::HashMap;

/// Log probabilities, reduced to the symbols that matter for one song.
#[derive(Debug, Default, Clone)]
pub struct Emissions {
    /// Time of the centre of frame 0, and the distance between frames.
    pub start_ms: f32,
    pub hop_ms: f32,
    /// Blank or word separator.
    pub blank: Vec<f32>,
    /// Best non-blank symbol; stands in for words that are not in the lyrics.
    pub other: Vec<f32>,
    /// Symbol → column.
    pub columns: HashMap<char, usize>,
    /// `frames × columns`.
    pub data: Vec<f32>,
    /// Greedy result per frame: the symbol, or `None` for blank.
    pub greedy: Vec<Option<char>>,
}
impl Emissions {
    pub fn frames(&self) -> usize {
        self.blank.len()
    }
    fn ms(&self, frame: f32) -> f32 {
        (self.start_ms + frame * self.hop_ms).max(0.0)
    }
}

/// Brings text to the symbols of the acoustic model: lower case, half width, no punctuation.
pub fn normalize(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .map(|c| {
            if ('\u{ff01}'..='\u{ff5e}').contains(&c) {
                char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
            } else {
                c
            }
        })
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric() || *c == '\'')
}

struct Label {
    col: usize,
    line: usize,
    token: usize,
}

/// Aligns all lines in order. Lines and tokens keep their positions; tokens that the model cannot
/// spell are placed between their neighbours with low confidence.
/// `None` when nothing can be aligned: no known symbol, or more symbols than frames.
pub fn align(em: &Emissions, lines: &[AlignLine]) -> Option<Vec<AlignedLine>> {
    let mut labels = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        for (ti, t) in l.tokens.iter().enumerate() {
            labels.extend(normalize(t).filter_map(|c| em.columns.get(&c)).map(|&col| Label {
                col,
                line: li,
                token: ti,
            }));
        }
    }
    if labels.is_empty() || em.columns.is_empty() {
        return None;
    }
    let hinted = lines.iter().any(|l| l.start_ms.is_some());
    let spans = hinted
        .then(|| viterbi(em, &labels, lines, true))
        .flatten()
        .or_else(|| viterbi(em, &labels, lines, false))?;

    // First and last frame plus mean probability per token.
    type Span = (usize, usize, f32, u32);
    let mut found: Vec<Vec<Option<Span>>> =
        lines.iter().map(|l| vec![None; l.tokens.len()]).collect();
    for (lab, (a, b, lp)) in labels.iter().zip(spans) {
        let e = found[lab.line][lab.token].get_or_insert((a, b, 0.0, 0));
        e.1 = b;
        e.2 += lp.exp();
        e.3 += 1;
    }
    Some(
        lines
            .iter()
            .zip(found)
            .map(|(l, f)| {
                let timed: Vec<Option<(f32, f32, f32)>> = f
                    .iter()
                    .map(|x| {
                        x.map(|(a, b, p, n)| {
                            (em.ms(a as f32 - 0.5), em.ms(b as f32 + 0.5), p / n as f32)
                        })
                    })
                    .collect();
                AlignedLine { id: l.id.clone(), tokens: finish_line(em, l, &timed), fits: None }
            })
            .collect(),
    )
}

/// CTC marks onsets, not durations: a symbol lasts until the next one starts, or until the voice
/// stops.
fn finish_line(
    em: &Emissions,
    line: &AlignLine,
    timed: &[Option<(f32, f32, f32)>],
) -> Vec<AlignedToken> {
    let n = timed.len();
    let mut starts: Vec<Option<f32>> = timed.iter().map(|t| t.map(|t| t.0)).collect();
    let first = starts.iter().flatten().next().copied().or(line.start_ms.map(|m| m as f32));
    let Some(first) = first else { return vec![AlignedToken::default(); n] };
    let last_end = timed.iter().flatten().last().map(|t| t.1).unwrap_or(first).max(first);
    // Gaps: spread unknown tokens between their neighbours.
    let mut i = 0;
    while i < n {
        if starts[i].is_some() {
            i += 1;
            continue;
        }
        let j = (i..n).find(|&j| starts[j].is_some()).unwrap_or(n);
        let from = if i == 0 {
            (first - 150.0 * (j - i) as f32).max(0.0)
        } else {
            starts[i - 1].unwrap_or(first)
        };
        let to = if j < n {
            starts[j].unwrap_or(first)
        } else {
            last_end.max(from + 200.0 * (j - i + 1) as f32)
        };
        let slots = (j - i) as f32 + if i == 0 { 0.0 } else { 1.0 };
        for (k, s) in starts[i..j].iter_mut().enumerate() {
            let pos = k as f32 + if i == 0 { 0.0 } else { 1.0 };
            *s = Some(from + (to - from) * pos / slots.max(1.0))
        }
        i = j;
    }
    let starts: Vec<f32> = starts.into_iter().map(|s| s.unwrap_or(first)).collect();
    (0..n)
        .map(|i| {
            let spoken_end = timed[i].map_or(starts[i] + 60.0, |t| t.1);
            let limit = if i + 1 < n { starts[i + 1] } else { spoken_end + 2500.0 };
            // Pure blank for 300 ms after the symbol means a held vowel or silence; without energy
            // at hand assume a hold up to 1.2 s inside a line and 400 ms at its end.
            let hold = if i + 1 < n { 1200.0 } else { 400.0 };
            let end = limit.min(spoken_end.max(starts[i]) + hold).max(starts[i] + em.hop_ms);
            AlignedToken {
                start_ms: starts[i].round() as u32,
                end_ms: end.round() as u32,
                confidence: timed[i].map_or(0.15, |t| t.2.clamp(0.0, 1.0)),
            }
        })
        .collect()
}

const NEG: f32 = -1e30;
/// Lines may start this much earlier or later than the hint.
const SLACK_MS: f32 = 2500.0;
/// Extra cost of frames that sound like words outside the lyrics.
const OTHER_PENALTY: f32 = 1.5;

/// Per label: first frame, last frame, mean log probability.
fn viterbi(
    em: &Emissions,
    labels: &[Label],
    lines: &[AlignLine],
    hints: bool,
) -> Option<Vec<(usize, usize, f32)>> {
    let (t_max, s_max) = (em.frames(), labels.len() * 2 + 1);
    let k = em.columns.len();
    if t_max < labels.len() || t_max.checked_mul(s_max)? > 1_200_000_000 {
        return None;
    }
    let windows: Vec<(f32, f32)> = lines
        .iter()
        .map(|l| match (hints, l.start_ms) {
            (true, Some(s)) => {
                (s as f32 - SLACK_MS, l.end_ms.map_or(f32::MAX, |e| e.max(s) as f32 + SLACK_MS))
            }
            _ => (f32::MIN, f32::MAX),
        })
        .collect();
    // Even states are blanks, odd states are labels.
    let emit = |t: usize, s: usize| -> f32 {
        if s % 2 == 1 {
            let l = &labels[s / 2];
            let w = windows[l.line];
            let now = em.ms(t as f32);
            if now < w.0 || now > w.1 { NEG } else { em.data[t * k + l.col] }
        } else {
            let i = s / 2;
            let boundary = i == 0 || i == labels.len() || labels[i - 1].line != labels[i].line;
            if boundary { em.blank[t].max(em.other[t] - OTHER_PENALTY) } else { em.blank[t] }
        }
    };
    let mut score = vec![NEG; s_max];
    score[0] = emit(0, 0);
    score[1] = emit(0, 1);
    let mut back = vec![0u8; t_max * s_max];
    let mut next = vec![NEG; s_max];
    for t in 1..t_max {
        // States outside this cone cannot be reached from the start or cannot reach the end.
        let hi = (2 * t + 2).min(s_max);
        let lo = s_max.saturating_sub(2 * (t_max - t) + 1);
        next[..].fill(NEG);
        for s in lo..hi {
            let mut best = (score[s], 0u8);
            if s >= 1 && score[s - 1] > best.0 {
                best = (score[s - 1], 1)
            }
            if s % 2 == 1
                && s >= 3
                && labels[s / 2].col != labels[s / 2 - 1].col
                && score[s - 2] > best.0
            {
                best = (score[s - 2], 2)
            }
            back[t * s_max + s] = best.1;
            if best.0 > NEG {
                next[s] = (best.0 + emit(t, s)).max(NEG)
            }
        }
        std::mem::swap(&mut score, &mut next);
    }
    let mut s = if score[s_max - 1] >= score[s_max - 2] { s_max - 1 } else { s_max - 2 };
    if score[s] <= NEG / 2.0 {
        return None;
    }
    let mut spans = vec![(usize::MAX, 0usize, 0.0f32); labels.len()];
    for t in (0..t_max).rev() {
        if s % 2 == 1 {
            let e = &mut spans[s / 2];
            if e.0 == usize::MAX {
                e.1 = t
            }
            e.0 = t;
            e.2 += em.data[t * k + labels[s / 2].col];
        }
        s -= back[t * s_max + s] as usize;
    }
    if spans.iter().any(|s| s.0 == usize::MAX) {
        return None;
    }
    Some(spans.into_iter().map(|(a, b, p)| (a, b, p / (b - a + 1) as f32)).collect())
}

/// Collapsed greedy output with times: `(symbol, start_ms, end_ms)`.
pub fn greedy(em: &Emissions) -> Vec<(char, u32, u32)> {
    let mut out: Vec<(char, u32, u32)> = Vec::new();
    let mut prev = None;
    for (t, g) in em.greedy.iter().enumerate() {
        let (a, b) = (em.ms(t as f32 - 0.5).round() as u32, em.ms(t as f32 + 0.5).round() as u32);
        match g {
            Some(c) if prev == Some(*c) => {
                if let Some(l) = out.last_mut() {
                    l.2 = b
                }
            }
            Some(c) => out.push((*c, a, b)),
            None => {}
        }
        prev = *g;
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// One symbol per given frame, blank elsewhere.
    pub(crate) fn fake(frames: usize, at: &[(usize, char)]) -> Emissions {
        let mut columns = HashMap::new();
        for (_, c) in at {
            let n = columns.len();
            columns.entry(*c).or_insert(n);
        }
        let k = columns.len();
        let mut e = Emissions {
            hop_ms: 20.0,
            blank: vec![(0.96f32).ln(); frames],
            other: vec![(0.02f32).ln(); frames],
            data: vec![(0.001f32).ln(); frames * k],
            greedy: vec![None; frames],
            columns,
            start_ms: 0.0,
        };
        for (t, c) in at {
            e.blank[*t] = (0.05f32).ln();
            e.other[*t] = (0.9f32).ln();
            e.data[t * k + e.columns[c]] = (0.9f32).ln();
            e.greedy[*t] = Some(*c)
        }
        e
    }
    fn line(id: &str, tokens: &[&str]) -> AlignLine {
        AlignLine {
            id: id.into(),
            text: tokens.concat(),
            tokens: tokens.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn finds_symbols_including_repeats() {
        let e = fake(200, &[(20, '我'), (40, '爱'), (60, '爱'), (120, '你')]);
        let r = align(&e, &[line("a", &["我", "爱", "爱"]), line("b", &["你"])]).unwrap();
        let s: Vec<u32> = r.iter().flat_map(|l| l.tokens.iter().map(|t| t.start_ms)).collect();
        assert_eq!(s, [390, 790, 1190, 2390]);
        assert_eq!(r[0].tokens[0].end_ms, 790, "a syllable lasts until the next one");
        assert!(r[0].tokens[2].end_ms < 2390 && r[0].tokens[0].confidence > 0.8);
    }
    #[test]
    fn unknown_tokens_go_between_neighbours() {
        let e = fake(100, &[(10, 'a'), (50, 'b')]);
        let r = align(&e, &[line("a", &["A ", "ー", "b!", "?"])]).unwrap();
        let t = &r[0].tokens;
        assert!(
            t[0].start_ms < t[1].start_ms
                && t[1].start_ms < t[2].start_ms
                && t[3].start_ms >= t[2].start_ms,
            "{t:?}"
        );
        assert!(t[1].confidence < 0.2 && t[2].confidence > 0.8);
    }
    #[test]
    fn hints_pick_the_right_repetition() {
        let e = fake(600, &[(20, 'a'), (30, 'b'), (500, 'a'), (510, 'b')]);
        let mut l = line("x", &["a", "b"]);
        l.start_ms = Some(9800);
        l.end_ms = Some(10400);
        assert_eq!(align(&e, &[l.clone()]).unwrap()[0].tokens[0].start_ms, 9990);
        // A hint that cannot be met is dropped.
        l.start_ms = Some(900_000);
        l.end_ms = Some(900_100);
        assert!(align(&e, &[l]).is_some());
    }
    #[test]
    fn impossible_input_gives_none() {
        let e = fake(3, &[(0, 'a')]);
        assert!(align(&e, &[line("x", &["a", "a", "a", "a"])]).is_none());
        assert!(align(&e, &[line("x", &["?"])]).is_none());
        assert!(align(&fake(0, &[]), &[line("x", &["a"])]).is_none());
    }
    #[test]
    fn greedy_collapses_repeats() {
        let mut e = fake(10, &[(1, 'a'), (2, 'a'), (4, 'a')]);
        e.greedy[3] = None;
        assert_eq!(greedy(&e).len(), 2);
    }
}
