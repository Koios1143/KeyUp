//! Duets: who sings which line, and the notes of each. For a man and a woman the voices model has a
//! stem for both, and how loud they are in a line tells who sings it. Two of the same sex can be
//! separated as well, but nothing says who is who, so only lines with different words at the same
//! time get a part each.

use crate::post;
use kara_core::{Line, Note, Part};
use kara_ml::{AlignedLine, native::energy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// See [`Split`].
pub(crate) const VOICES: &str = "voices.json";
/// Notes of the man and of the woman, as [`Sung`].
pub(crate) const VOICE_NOTES: &str = "voice_notes.json";
pub(crate) const SINGERS: &str = "singers.json";
/// See [`Duo`].
pub(crate) const PAIR: &str = "pair.json";
/// Two voices without names. Work files, because nobody could choose one of them as a guide.
pub(crate) const PAIR_FILES: [&str; 2] = ["voice-1.flac", "voice-2.flac"];

const HOP_MS: u32 = 50;
/// A voice this far below the other is what the model could not take out.
const REST_DB: f32 = 10.0;

pub(crate) type Sung = [Vec<Note>; 2];

/// About the recording.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Split {
    /// Nothing if nobody has listened yet, for example without the model.
    pub done: Option<bool>,
    /// What the user had said about it, see `Song::duet`.
    pub said: Option<bool>,
}

/// The same for two singers of whom nobody knows who is who.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Duo {
    pub done: Option<bool>,
    pub said: Option<bool>,
    /// The lyrics had two lines at once, which proves more than a second name does.
    pub told: bool,
    /// From these times on the two voices may have changed places.
    pub breaks: Vec<u32>,
}

/// Something says that two people sing, though not who. Too weak to decide anything, enough to
/// offer the model.
pub(crate) fn hinted(artist: &str, lines: &[Line]) -> bool {
    let a = artist.to_lowercase();
    // "CHAGE and ASKA" and "Earth, Wind & Fire" cost no more than an offer.
    let names =
        [" feat", " ft.", " with ", " × ", " x ", "&", "＆", "、", ",", "，", "/", "／", ";"]
            .iter()
            .any(|s| {
                a.split_once(s).is_some_and(|(x, y)| !x.trim().is_empty() && !y.trim().is_empty())
            });
    names || post::count_parts(lines) > 1 || !post::overlapping(lines).is_empty()
}

/// About the lyrics, not the recording.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Singers {
    /// The part of the man. The woman has the other one of `A` and `B`.
    pub man: Option<Part>,
    /// Parts by line id that were given here, because the lyrics had none.
    pub given: BTreeMap<String, Part>,
    /// For the voices of a [`Duo`].
    pub own: Option<Owners>,
    /// Lines at once in the lyrics as they came, by id. As long as one singer is assumed, a line
    /// ends where the next begins.
    pub at_once: Option<Vec<(String, String)>>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Owners {
    /// Which of the two voices sings a line, by id. Without the lines for which that is not
    /// certain.
    pub lines: BTreeMap<String, usize>,
    /// The part of the first voice from a time on.
    pub turns: Vec<(u32, Part)>,
    /// Lines in which both are about equally loud. A quieter second voice is a harmony, and
    /// nobody's melody.
    pub equal: BTreeSet<String>,
}
impl Owners {
    fn first(&self, ms: u32) -> Part {
        self.turns.iter().rev().find(|t| t.0 <= ms).or(self.turns.first()).map_or(Part::A, |t| t.1)
    }
}
impl Singers {
    /// Nobody else has said who sings what: neither the source of the lyrics nor a person.
    pub fn open(&self, lines: &[Line]) -> bool {
        if self.given.is_empty() {
            return lines.iter().all(|l| l.part == lines[0].part);
        }
        lines.iter().all(|l| self.given.get(&l.id).is_none_or(|p| *p == l.part))
    }
    pub fn other(p: Part) -> Part {
        if p == Part::A { Part::B } else { Part::A }
    }
}

/// Frames of a passage in which only the man, only the woman, and both sing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Count {
    man: u32,
    woman: u32,
    both: u32,
}
impl Count {
    /// `None` is both, or one after the other. Nothing if nobody sings.
    fn who(self) -> Option<Option<bool>> {
        let all = self.man + self.woman + self.both;
        // Two fifths of a line is more than an echo or a held note of the other.
        (all > 0).then(|| {
            if (self.man.min(self.woman) + self.both) * 5 >= all * 2 {
                None
            } else {
                Some(self.man > self.woman)
            }
        })
    }
}

pub(crate) struct Levels {
    man: Vec<f32>,
    woman: Vec<f32>,
    floor: f32,
}
impl Levels {
    /// From samples at `rate`.
    pub fn new(man: &[f32], woman: &[f32], rate: u32) -> Self {
        let level = |x: &[f32]| energy::rms_db(x, (rate / 1000 * HOP_MS) as usize);
        let (man, woman) = (level(man), level(woman));
        let mut loud: Vec<f32> = man.iter().zip(&woman).map(|(a, b)| a.max(*b)).collect();
        loud.sort_by(f32::total_cmp);
        let floor = loud.get(loud.len() * 95 / 100).map_or(-55.0, |p| (p - 25.0).max(-55.0));
        Self { man, woman, floor }
    }
    fn count(&self, l: &Line) -> Count {
        let mut n = Count::default();
        // Words, because a line may contain a long rest.
        let words =
            l.tokens.iter().filter(|t| t.end_ms > t.start_ms).map(|t| (t.start_ms, t.end_ms));
        for i in words.flat_map(|(a, b)| a / HOP_MS..b.div_ceil(HOP_MS)) {
            let (Some(m), Some(w)) = (self.man.get(i as usize), self.woman.get(i as usize)) else {
                continue;
            };
            if m.max(*w) <= self.floor {
                continue;
            }
            if m - w > REST_DB {
                n.man += 1
            } else if w - m > REST_DB {
                n.woman += 1
            } else {
                n.both += 1
            }
        }
        n
    }
    /// Lines in which one is less than 5 dB louder than the other.
    pub fn equal(&self, lines: &[Line]) -> BTreeSet<String> {
        let loud = |x: &[f32], l: &Line| {
            x.iter()
                .take(l.end_ms.div_ceil(HOP_MS) as usize)
                .skip((l.start_ms / HOP_MS) as usize)
                .filter(|d| **d > self.floor)
                .map(|d| 10f32.powf(d / 10.0))
                .sum::<f32>()
        };
        lines
            .iter()
            .filter(|l| {
                let (a, b) = (loud(&self.man, l), loud(&self.woman, l));
                a.min(b) > 0.0 && a.max(b) < a.min(b) * 3.2
            })
            .map(|l| l.id.clone())
            .collect()
    }
    /// Gives every line a part: `A` is whoever sings first. Returns the part of the man, or nothing
    /// and no changes if no line belongs to one of them.
    pub fn assign(&self, lines: &mut [Line]) -> Option<Part> {
        let who: Vec<_> = lines.iter().map(|l| self.count(l).who()).collect();
        let first = lines
            .iter()
            .zip(&who)
            .filter(|(l, _)| !l.background)
            .min_by_key(|(l, w)| (!matches!(w, Some(Some(_))), l.start_ms))
            .and_then(|(_, w)| (*w)?)?;
        let man = if first { Part::A } else { Part::B };
        let mut last = Part::A;
        for (l, w) in lines.iter_mut().zip(who) {
            l.part = match w {
                Some(Some(true)) => man,
                Some(Some(false)) => Singers::other(man),
                Some(None) => Part::All,
                None => last,
            };
            last = l.part;
        }
        Some(man)
    }
    /// Which of the parts that the lines have is the man's. Nothing if the recording does not tell.
    pub fn man(&self, lines: &[Line]) -> Option<Part> {
        if lines.iter().any(|l| !matches!(l.part, Part::A | Part::B | Part::All)) {
            return None;
        }
        let (mut a, mut all) = (0i64, 0i64);
        for l in lines {
            let n = self.count(l);
            let d = i64::from(n.man) - i64::from(n.woman);
            match l.part {
                Part::A => a += d,
                Part::B => a -= d,
                _ => continue,
            }
            all += i64::from(n.man + n.woman + n.both);
        }
        (all > 0 && lines.iter().any(|l| l.part != lines[0].part) && a.abs() * 3 >= all)
            .then_some(if a > 0 { Part::A } else { Part::B })
    }
}

/// `lines` with the times that were found.
pub(crate) fn placed(lines: &[Line], found: &[AlignedLine]) -> Vec<Line> {
    let mut out = lines.to_vec();
    for l in &mut out {
        let Some(a) = found.iter().find(|a| a.id == l.id && a.tokens.len() == l.tokens.len())
        else {
            continue;
        };
        for (t, n) in l.tokens.iter_mut().zip(&a.tokens) {
            (t.start_ms, t.end_ms) = (n.start_ms, n.end_ms)
        }
        (l.start_ms, l.end_ms) = (
            a.tokens.first().map_or(0, |t| t.start_ms),
            a.tokens.iter().map(|t| t.end_ms).max().unwrap_or(0),
        );
    }
    out
}

/// Notes of both singers on the lines they sing. In a line for everybody each has their own. `lead`
/// is the melody of the whole voice and fills lines in which neither was heard.
pub(crate) fn notes(lines: &[Line], man: Part, sung: Sung, lead: Vec<Note>) -> Vec<Note> {
    let main = |l: &Line| !l.background && !l.tokens.is_empty();
    let len = |n: &Note| n.end_ms.saturating_sub(n.start_ms);
    let mut out = vec![];
    for (v, part) in sung.into_iter().zip([man, Singers::other(man)]) {
        let mut v = post::map_voices(
            lines,
            v.into_iter().map(|n| Note { part, line: None, token: None, ..n }).collect(),
        );
        // What is left over in a line of the other one is a remainder of their voice.
        v.retain(|n| {
            n.line
                .is_some_and(|i| matches!(lines[i as usize].part, p if p == part || p == Part::All))
                || n.line.is_none()
                    && !lines.iter().any(|l| {
                        main(l)
                            && l.part != part
                            && n.end_ms.min(l.end_ms).saturating_sub(n.start_ms.max(l.start_ms)) * 2
                                > len(n)
                    })
        });
        out.extend(v);
    }
    let mut ms: BTreeMap<(u32, Part), u32> = BTreeMap::new();
    for n in &out {
        if let Some(l) = n.line {
            *ms.entry((l, n.part)).or_default() += len(n)
        }
    }
    let of = |l: u32, p: Part| ms.get(&(l, p)).copied().unwrap_or(0);
    // A shared line of which only one has a melody: the other one sings it as well.
    let shared = |l: u32| {
        let (a, b) = (of(l, Part::A), of(l, Part::B));
        let few = a.min(b) * 5 < a.max(b);
        (lines[l as usize].part == Part::All && few).then_some(if a > b {
            Part::A
        } else {
            Part::B
        })
    };
    out.retain(|n| n.line.and_then(shared).is_none_or(|p| n.part == p));
    for n in &mut out {
        if n.line.and_then(shared).is_some() {
            n.part = Part::All
        }
    }
    // The lead holds the louder one, so where two lines overlap it is of no use.
    let alone = |i: usize| {
        lines.iter().enumerate().all(|(k, l)| {
            k == i || !main(l) || l.start_ms.max(lines[i].start_ms) >= l.end_ms.min(lines[i].end_ms)
        })
    };
    let empty: Vec<bool> = (0..lines.len())
        .map(|i| main(&lines[i]) && Part::EACH.iter().all(|p| of(i as u32, *p) == 0) && alone(i))
        .collect();
    out.extend(
        post::map_notes(lines, lead)
            .into_iter()
            .filter(|n| n.line.is_some_and(|l| empty[l as usize])),
    );
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}

/// Pairs of lines with different words that are sung at the same time.
pub(crate) fn at_once(lines: &[Line]) -> Vec<(String, String)> {
    let main = |l: &Line| !l.background && !l.tokens.is_empty() && l.end_ms > l.start_ms;
    let words = |l: &Line| {
        l.tokens
            .iter()
            .flat_map(|t| t.text.chars())
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let mut out = vec![];
    for (i, a) in lines.iter().enumerate().filter(|x| main(x.1)) {
        for b in lines[i + 1..].iter().filter(|l| main(l)) {
            if meet(a, b) && words(a) != words(b) {
                out.push((a.id.clone(), b.id.clone()))
            }
        }
    }
    out
}
/// For half of the shorter one, not just the end of a held note.
fn meet(a: &Line, b: &Line) -> bool {
    common(a, b) * 2 > (a.end_ms - a.start_ms).min(b.end_ms - b.start_ms)
}
fn common(a: &Line, b: &Line) -> u32 {
    a.end_ms.min(b.end_ms).saturating_sub(a.start_ms.max(b.start_ms))
}

/// Of two lines at once the first one is `A` and the other `B`. Everything else is for everybody.
pub(crate) fn part_overlaps(lines: &mut [Line], pairs: &[(String, String)]) {
    let at = |id: &String| lines.iter().position(|l| l.id == *id);
    let pairs: Vec<_> = pairs.iter().filter_map(|(a, b)| Some((at(a)?, at(b)?))).collect();
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|i| (lines[*i].start_ms, *i));
    lines.iter_mut().for_each(|l| l.part = Part::All);
    for i in order {
        let others = || {
            pairs.iter().filter_map(|p| {
                if p.0 == i {
                    Some(p.1)
                } else if p.1 == i {
                    Some(p.0)
                } else {
                    None
                }
            })
        };
        if others().next().is_some() {
            lines[i].part =
                if others().any(|k| lines[k].part == Part::A) { Part::B } else { Part::A }
        }
    }
}

/// How much better a line must fit one of the voices.
const SURE: f32 = 0.1;
/// Finds out which voice sings which line from how well each line fits both. Parts that were
/// `given` here follow the voice, so that it keeps its part for as long as it is certainly the same
/// one.
pub(crate) fn follow(
    lines: &mut [Line],
    fits: &BTreeMap<String, [f32; 2]>,
    breaks: &[u32],
    given: bool,
) -> Owners {
    let mut out = Owners::default();
    let mut order: Vec<usize> = (0..lines.len())
        .filter(|i| matches!(lines[*i].part, Part::A | Part::B) && fits.contains_key(&lines[*i].id))
        .collect();
    order.sort_by_key(|i| lines[*i].start_ms);
    let better = |i: usize| {
        let f = fits[&lines[i].id];
        f[0] - f[1]
    };
    // Whoever sings at the same time has the other voice, so that line counts as well. The voices
    // may change places in the middle of a passage, hence no more than the lines next to each
    // other.
    let voice: BTreeMap<usize, usize> = order
        .iter()
        .filter_map(|&i| {
            let len = (lines[i].end_ms - lines[i].start_ms).max(1) as f32;
            let (mut d, mut all) = (better(i), 1.0);
            for &k in order.iter().filter(|k| lines[**k].part != lines[i].part) {
                let w = common(&lines[i], &lines[k]) as f32 / len;
                d -= w * better(k);
                all += w
            }
            ((d / all).abs() >= SURE).then_some((i, usize::from(d < 0.0)))
        })
        .collect();
    let mut groups: Vec<Vec<usize>> = vec![];
    for i in order {
        match groups.last_mut() {
            Some(g) if g.iter().any(|k| meet(&lines[*k], &lines[i])) => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    let first = |lines: &[Line], i: usize, v: usize| {
        if v == 0 { lines[i].part } else { Singers::other(lines[i].part) }
    };
    let (mut held, mut since) = (None, 0);
    for g in groups {
        if breaks.iter().any(|b| (since..=lines[g[0]].start_ms).contains(b)) {
            held = None
        }
        let sure: Vec<_> = g.iter().filter_map(|i| Some((*i, *voice.get(i)?))).collect();
        let (Some(a), Some(z)) = (sure.first(), sure.last()) else { continue };
        if given && held.is_some_and(|h| h != first(lines, a.0, a.1)) {
            for i in &g {
                lines[*i].part = Singers::other(lines[*i].part)
            }
        }
        for &(i, v) in &sure {
            // Not both of two people at once.
            if sure.iter().any(|&(k, w)| {
                w == v && lines[k].part != lines[i].part && common(&lines[i], &lines[k]) > 300
            }) {
                continue;
            }
            out.turns.push((lines[i].start_ms, first(lines, i, v)));
            out.lines.insert(lines[i].id.clone(), v);
        }
        (held, since) = (Some(first(lines, z.0, z.1)), lines[z.0].start_ms);
    }
    out
}

/// Notes with the two voices of a [`Duo`] where they are needed: in a line of which it is known who
/// sings it, and in lines for everybody that have two melodies. Everything else is as in any other
/// song.
pub(crate) fn pair_notes(lines: &[Line], own: &Owners, sung: &Sung, lead: Vec<Note>) -> Vec<Note> {
    let within =
        |n: &Note, l: &Line| n.end_ms.min(l.end_ms).saturating_sub(n.start_ms.max(l.start_ms));
    let voices = |i: usize| own.lines.get(&lines[i].id).copied();
    let split: Vec<bool> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if l.background || l.tokens.is_empty() {
                false
            } else if l.part == Part::All {
                own.equal.contains(&l.id) && two_melodies(l, sung)
            } else {
                voices(i).is_some()
            }
        })
        .collect();
    let mut notes = vec![];
    for (v, list) in sung.iter().enumerate() {
        for n in list {
            let Some((i, _)) = lines
                .iter()
                .enumerate()
                .filter(|(i, l)| split[*i] && within(n, l) > 0)
                .max_by_key(|(i, l)| (voices(*i) == Some(v), within(n, l)))
            else {
                continue;
            };
            let part = match voices(i) {
                Some(w) if w == v => lines[i].part,
                // What the other one does in a line of one singer is a harmony, or a remainder.
                Some(_) => continue,
                None => {
                    let first = own.first(lines[i].start_ms);
                    if v == 0 { first } else { Singers::other(first) }
                }
            };
            notes.push(Note { part, line: None, token: None, ..n.clone() });
        }
    }
    let mut out = post::map_voices(lines, notes);
    out.retain(|n| {
        n.line.is_some_and(|i| {
            split[i as usize]
                && (lines[i as usize].part == Part::All || lines[i as usize].part == n.part)
        })
    });
    let has: Vec<bool> =
        (0..lines.len()).map(|i| out.iter().any(|n| n.line == Some(i as u32))).collect();
    // The lead of two lines at once belongs to the louder singer, whoever that is.
    let alone = |i: usize| {
        lines.iter().enumerate().all(|(k, l)| {
            k == i || l.background || l.part == lines[i].part || common(l, &lines[i]) == 0
        })
    };
    out.extend(post::map_notes(lines, lead).into_iter().filter(|n| {
        n.line.is_none_or(|i| !split[i as usize] || !has[i as usize] && alone(i as usize))
    }));
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}
/// Whether the two sing different notes for a good part of a line. An octave is the same melody.
fn two_melodies(l: &Line, sung: &Sung) -> bool {
    let cut = |n: &Note| (n.start_ms.max(l.start_ms), n.end_ms.min(l.end_ms), n.midi);
    let [a, b] =
        [0, 1].map(|v: usize| sung[v].iter().map(cut).filter(|n| n.1 > n.0).collect::<Vec<_>>());
    let [x, y] = [&a, &b].map(|v| v.iter().map(|n| n.1 - n.0).sum::<u32>());
    let apart: u32 = a
        .iter()
        .flat_map(|m| {
            b.iter().map(move |n| {
                let d = (m.2 - n.2).abs();
                if d > 1.0 && (d - (d / 12.0).round() * 12.0).abs() > 0.5 {
                    m.1.min(n.1).saturating_sub(m.0.max(n.0))
                } else {
                    0
                }
            })
        })
        .sum();
    apart >= 400 && apart * 3 >= x.min(y) && x.min(y) * 4 >= x.max(y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post::tests::line;
    /// 1 kHz, loud where somebody sings.
    fn voice(spans: &[(usize, usize)]) -> Vec<f32> {
        (0..30_000)
            .map(|i| if spans.iter().any(|s| (s.0..s.1).contains(&i)) { 0.3 } else { 0.0005 })
            .collect()
    }
    fn note(a: u32, b: u32, midi: f32) -> Note {
        Note {
            start_ms: a,
            end_ms: b,
            midi,
            part: Part::A,
            line: None,
            token: None,
            confidence: 0.9,
        }
    }
    fn song() -> (Vec<Line>, Levels) {
        // The woman, the man, both, the woman again with a word of the man, nobody that was heard.
        let lines = [2000, 6000, 10_000, 14_000, 20_000]
            .iter()
            .enumerate()
            .map(|(i, s)| line(&format!("l{i}"), *s, &["a ", "b ", "c "], 1000))
            .collect();
        (
            lines,
            Levels::new(
                &voice(&[(6000, 9000), (10_000, 13_000), (16_200, 17_000)]),
                &voice(&[(2000, 5000), (10_000, 13_000), (14_000, 17_000)]),
                1000,
            ),
        )
    }

    #[test]
    fn lines_belong_to_whoever_is_heard() {
        let (mut lines, l) = song();
        assert_eq!(l.assign(&mut lines), Some(Part::B));
        assert_eq!(
            lines.iter().map(|l| l.part).collect::<Vec<_>>(),
            [Part::A, Part::B, Part::All, Part::A, Part::A]
        );
        assert_eq!(l.man(&lines), Some(Part::B));
        // Named the other way round by the source.
        for l in &mut lines {
            l.part = match l.part {
                Part::A => Part::B,
                Part::B => Part::A,
                p => p,
            }
        }
        assert_eq!(l.man(&lines), Some(Part::A));
        lines.iter_mut().for_each(|l| l.part = Part::A);
        assert_eq!(l.man(&lines), None);
        let both = Levels::new(&voice(&[(0, 30_000)]), &voice(&[(0, 30_000)]), 1000);
        assert_eq!((both.assign(&mut lines), lines[0].part), (None, Part::A));
    }
    #[test]
    fn hints_of_two_singers() {
        let (mut lines, _) = song();
        assert!(
            ["A & B", "A feat. B", "甲、乙", "A × B"].iter().all(|a| hinted(a, &lines))
                && !["", "ABBA", "&", "Max"].iter().any(|a| hinted(a, &lines))
        );
        lines[1].start_ms = 2500;
        assert!(hinted("", &lines));
    }
    #[test]
    fn only_open_lines_are_given_parts() {
        let (mut lines, l) = song();
        let mut s = Singers::default();
        assert!(s.open(&lines));
        s.man = l.assign(&mut lines);
        assert!(!s.open(&lines), "from the source");
        s.given = lines.iter().map(|l| (l.id.clone(), l.part)).collect();
        assert!(s.open(&lines));
        lines[1].part = Part::A;
        assert!(!s.open(&lines), "changed by a person");
    }
    /// Two singers who overlap twice, a line between them for everybody, and a third overlap.
    fn round() -> Vec<Line> {
        let mut l: Vec<_> = [
            (0, "a "),
            (500, "x "),
            (4000, "o "),
            (8000, "y "),
            (8400, "b "),
            (14_000, "c "),
            (14_300, "z "),
        ]
        .iter()
        .enumerate()
        .map(|(i, (s, w))| line(&format!("l{i}"), *s, &[w, w, w], 1000))
        .collect();
        let pairs = at_once(&l);
        part_overlaps(&mut l, &pairs);
        l
    }
    fn heard(f: [f32; 7]) -> BTreeMap<String, [f32; 2]> {
        f.iter()
            .enumerate()
            .filter(|(i, _)| *i != 2)
            .map(|(i, d)| (format!("l{i}"), [0.4 + d / 2.0, 0.4 - d / 2.0]))
            .collect()
    }

    #[test]
    fn only_lines_at_once_get_a_part_each() {
        let (a, b, all) = (Part::A, Part::B, Part::All);
        let mut l = round();
        let parts = |l: &[Line]| l.iter().map(|l| l.part).collect::<Vec<_>>();
        assert_eq!(parts(&l), [a, b, all, a, b, a, b], "whoever comes first is A");
        // The second overlap was begun by the other one.
        let fits = heard([0.3, -0.3, 0.0, -0.3, 0.3, 0.01, -0.02]);
        let own = follow(&mut l, &fits, &[], true);
        assert_eq!(parts(&l), [a, b, all, b, a, a, b]);
        assert_eq!(
            own.lines,
            [("l0", 0), ("l1", 1), ("l3", 1), ("l4", 0)].map(|x| (x.0.to_string(), x.1)).into(),
            "nothing certain about the last two"
        );
        // They may have changed places in between, so nothing is carried over.
        let mut l = round();
        assert_eq!(
            (follow(&mut l, &fits, &[6000], true).lines["l3"], parts(&l)),
            (1, vec![a, b, all, a, b, a, b])
        );
        // Names from the source stay as they are.
        let mut l = round();
        assert_eq!(
            (follow(&mut l, &fits, &[], false).turns, parts(&l)[3]),
            (vec![(0, a), (500, a), (8000, b), (8400, b)], a)
        );
        // The same words are one line for two.
        let mut l = round();
        l[1].tokens = l[0].tokens.clone();
        assert_eq!(
            at_once(&l),
            [("l3", "l4"), ("l5", "l6")].map(|x| (x.0.to_string(), x.1.to_string()))
        );
    }
    #[test]
    fn a_second_melody_needs_a_second_singer() {
        let mut l = round();
        let mut own = follow(&mut l, &heard([0.3, -0.3, 0.0, 0.0, 0.0, 0.3, -0.3]), &[], true);
        let one = vec![
            note(0, 3000, 60.0),
            note(4000, 7000, 62.0),
            note(8000, 11_000, 63.0),
            note(14_000, 17_000, 64.0),
        ];
        let two = vec![note(500, 3500, 70.0), note(4000, 7000, 66.0), note(14_300, 17_300, 71.0)];
        let lead = vec![
            note(0, 3000, 60.0),
            note(4000, 7000, 62.0),
            note(8000, 11_000, 63.0),
            note(14_000, 17_000, 64.0),
        ];
        let sung = [one, two];
        let of = |own: &Owners, i: u32| {
            let mut v: Vec<_> = pair_notes(&l, own, &sung, lead.clone())
                .into_iter()
                .filter(|n| n.line == Some(i))
                .map(|n| (n.part, n.midi as u32, n.confidence > 0.1))
                .collect();
            v.sort();
            v.dedup();
            v
        };
        let (a, b, all) = (Part::A, Part::B, Part::All);
        assert_eq!((of(&own, 0), of(&own, 1)), (vec![(a, 60, true)], vec![(b, 70, true)]));
        assert_eq!(of(&own, 2), [(all, 62, true)], "a harmony");
        // The same in a line of one singer.
        {
            let (mut l, mut own) = (l.clone(), own.clone());
            l[2].part = b;
            own.lines.insert("l2".into(), 1);
            assert!(
                pair_notes(&l, &own, &sung, lead.clone())
                    .iter()
                    .filter(|n| n.line == Some(2))
                    .all(|n| (n.part, n.midi) == (b, 66.0))
            );
        }
        assert!(of(&own, 4).iter().chain(&of(&own, 3)).all(|n| !n.2), "nobody knows whose it is");
        own.equal = ["l2".to_string()].into();
        assert_eq!(of(&own, 2), [(a, 62, true), (b, 66, true)]);
        // The same melody, one of them an octave higher.
        let sung = [sung[0].clone(), vec![note(4000, 7000, 74.0), sung[1][2].clone()]];
        assert_eq!(
            pair_notes(&l, &own, &sung, lead.clone())
                .iter()
                .filter(|n| n.line == Some(2))
                .map(|n| n.part)
                .collect::<BTreeSet<_>>(),
            [all].into()
        );
    }
    #[test]
    fn a_voice_as_loud_as_the_other() {
        let quiet: Vec<f32> = voice(&[(0, 30_000)]).iter().map(|x| x * 0.4).collect();
        let l = round();
        assert!(Levels::new(&voice(&[(0, 30_000)]), &quiet, 1000).equal(&l).is_empty());
        assert_eq!(
            Levels::new(&voice(&[(0, 6500)]), &voice(&[(4000, 12_000)]), 1000).equal(&l),
            ["l2".to_string()].into()
        );
    }
    #[test]
    fn each_has_their_own_notes() {
        let (mut lines, l) = song();
        let man = l.assign(&mut lines).unwrap();
        let man_notes = vec![
            note(2100, 2900, 45.0),
            note(6000, 7000, 50.0),
            note(10_000, 11_000, 52.0),
            note(11_000, 13_000, 53.0),
            note(18_000, 18_500, 50.0),
        ];
        let woman = vec![
            note(2000, 3000, 65.0),
            note(10_000, 11_500, 69.0),
            note(12_000, 13_000, 70.0),
            note(14_000, 15_000, 67.0),
        ];
        let lead =
            vec![note(2000, 3000, 65.0), note(10_000, 13_000, 69.0), note(20_000, 21_000, 60.0)];
        let got: Vec<_> = notes(&lines, man, [man_notes.clone(), woman.clone()], lead.clone())
            .into_iter()
            .map(|n| (n.line, n.part, n.midi))
            .collect();
        let (a, b) = (Part::A, Part::B);
        assert_eq!(
            got.iter().filter(|n| n.1 == b).map(|n| (n.0, n.2)).collect::<Vec<_>>(),
            [(Some(1), 50.0), (Some(2), 52.0), (Some(2), 53.0), (Some(2), 53.0), (None, 50.0)],
            "cut at words; the rest in line 0 is gone"
        );
        assert_eq!(
            got.iter().filter(|n| n.1 == a).map(|n| n.0).collect::<std::collections::BTreeSet<_>>(),
            [Some(0), Some(2), Some(3), Some(4)].into()
        );
        assert!(got.contains(&(Some(4), a, 60.0)), "from the lead");
        // Only one melody in the shared line.
        let got = notes(&lines, man, [vec![man_notes[1].clone()], woman], lead);
        assert!(
            got.iter().filter(|n| n.line == Some(2)).all(|n| n.part == Part::All && n.midi > 60.0)
        );
    }
}
