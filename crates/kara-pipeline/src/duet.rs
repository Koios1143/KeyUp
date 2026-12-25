//! Duets of a man and a woman: who sings which line, and the notes of each. The voices model has a stem for both, and
//! how loud they are in a line tells who sings it.

use crate::post;
use kara_core::{Line, Note, Part};
use kara_ml::{AlignedLine, native::energy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// See [`Split`].
pub(crate) const VOICES: &str = "voices.json";
/// Notes of the man and of the woman, as [`Sung`].
pub(crate) const VOICE_NOTES: &str = "voice_notes.json";
pub(crate) const SINGERS: &str = "singers.json";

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

/// Something says that two people sing, though not who. Too weak to decide anything, enough to offer the model.
pub(crate) fn hinted(artist: &str, lines: &[Line]) -> bool {
    let a = artist.to_lowercase();
    // "CHAGE and ASKA" and "Earth, Wind & Fire" cost no more than an offer.
    let names = [" feat", " ft.", " with ", " × ", " x ", "&", "＆", "、", ",", "，", "/", "／", ";"].iter().any(|s| a.split_once(s).is_some_and(|(x, y)| !x.trim().is_empty() && !y.trim().is_empty()));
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
}
impl Singers {
    /// Nobody else has said who sings what: neither the source of the lyrics nor a person.
    pub fn open(&self, lines: &[Line]) -> bool {
        if self.given.is_empty() { return lines.iter().all(|l| l.part == lines[0].part) }
        lines.iter().all(|l| self.given.get(&l.id).is_none_or(|p| *p == l.part))
    }
    pub fn other(p: Part) -> Part { if p == Part::A { Part::B } else { Part::A } }
}

/// Frames of a passage in which only the man, only the woman, and both sing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Count { man: u32, woman: u32, both: u32 }
impl Count {
    /// `None` is both, or one after the other. Nothing if nobody sings.
    fn who(self) -> Option<Option<bool>> {
        let all = self.man + self.woman + self.both;
        // Two fifths of a line is more than an echo or a held note of the other.
        (all > 0).then(|| if (self.man.min(self.woman) + self.both) * 5 >= all * 2 { None } else { Some(self.man > self.woman) })
    }
}

pub(crate) struct Levels { man: Vec<f32>, woman: Vec<f32>, floor: f32 }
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
        let words = l.tokens.iter().filter(|t| t.end_ms > t.start_ms).map(|t| (t.start_ms, t.end_ms));
        for i in words.flat_map(|(a, b)| a / HOP_MS..b.div_ceil(HOP_MS)) {
            let (Some(m), Some(w)) = (self.man.get(i as usize), self.woman.get(i as usize)) else { continue };
            if m.max(*w) <= self.floor { continue }
            if m - w > REST_DB { n.man += 1 } else if w - m > REST_DB { n.woman += 1 } else { n.both += 1 }
        }
        n
    }
    /// Gives every line a part: `A` is whoever sings first. Returns the part of the man, or nothing and no changes if
    /// no line belongs to one of them.
    pub fn assign(&self, lines: &mut [Line]) -> Option<Part> {
        let who: Vec<_> = lines.iter().map(|l| self.count(l).who()).collect();
        let first = lines.iter().zip(&who).filter(|(l, _)| !l.background).min_by_key(|(l, w)| (!matches!(w, Some(Some(_))), l.start_ms)).and_then(|(_, w)| (*w)?)?;
        let man = if first { Part::A } else { Part::B };
        let mut last = Part::A;
        for (l, w) in lines.iter_mut().zip(who) {
            l.part = match w { Some(Some(true)) => man, Some(Some(false)) => Singers::other(man), Some(None) => Part::All, None => last };
            last = l.part;
        }
        Some(man)
    }
    /// Which of the parts that the lines have is the man's. Nothing if the recording does not tell.
    pub fn man(&self, lines: &[Line]) -> Option<Part> {
        if lines.iter().any(|l| !matches!(l.part, Part::A | Part::B | Part::All)) { return None }
        let (mut a, mut all) = (0i64, 0i64);
        for l in lines {
            let n = self.count(l);
            let d = i64::from(n.man) - i64::from(n.woman);
            match l.part { Part::A => a += d, Part::B => a -= d, _ => continue }
            all += i64::from(n.man + n.woman + n.both);
        }
        (all > 0 && lines.iter().any(|l| l.part != lines[0].part) && a.abs() * 3 >= all).then_some(if a > 0 { Part::A } else { Part::B })
    }
}

/// `lines` with the times that were found.
pub(crate) fn placed(lines: &[Line], found: &[AlignedLine]) -> Vec<Line> {
    let mut out = lines.to_vec();
    for l in &mut out {
        let Some(a) = found.iter().find(|a| a.id == l.id && a.tokens.len() == l.tokens.len()) else { continue };
        for (t, n) in l.tokens.iter_mut().zip(&a.tokens) { (t.start_ms, t.end_ms) = (n.start_ms, n.end_ms) }
        (l.start_ms, l.end_ms) = (a.tokens.first().map_or(0, |t| t.start_ms), a.tokens.iter().map(|t| t.end_ms).max().unwrap_or(0));
    }
    out
}

/// Notes of both singers on the lines they sing. In a line for everybody each has their own. `lead` is the melody of
/// the whole voice and fills lines in which neither was heard.
pub(crate) fn notes(lines: &[Line], man: Part, sung: Sung, lead: Vec<Note>) -> Vec<Note> {
    let main = |l: &Line| !l.background && !l.tokens.is_empty();
    let len = |n: &Note| n.end_ms.saturating_sub(n.start_ms);
    let mut out = vec![];
    for (v, part) in sung.into_iter().zip([man, Singers::other(man)]) {
        let mut v = post::map_voices(lines, v.into_iter().map(|n| Note { part, line: None, token: None, ..n }).collect());
        // What is left over in a line of the other one is a remainder of their voice.
        v.retain(|n| n.line.is_some_and(|i| matches!(lines[i as usize].part, p if p == part || p == Part::All))
            || n.line.is_none() && !lines.iter().any(|l| main(l) && l.part != part && n.end_ms.min(l.end_ms).saturating_sub(n.start_ms.max(l.start_ms)) * 2 > len(n)));
        out.extend(v);
    }
    let mut ms: BTreeMap<(u32, Part), u32> = BTreeMap::new();
    for n in &out { if let Some(l) = n.line { *ms.entry((l, n.part)).or_default() += len(n) } }
    let of = |l: u32, p: Part| ms.get(&(l, p)).copied().unwrap_or(0);
    // A shared line of which only one has a melody: the other one sings it as well.
    let shared = |l: u32| { let (a, b) = (of(l, Part::A), of(l, Part::B)); let few = a.min(b) * 5 < a.max(b); (lines[l as usize].part == Part::All && few).then_some(if a > b { Part::A } else { Part::B }) };
    out.retain(|n| n.line.and_then(shared).is_none_or(|p| n.part == p));
    for n in &mut out { if n.line.and_then(shared).is_some() { n.part = Part::All } }
    // The lead holds the louder one, so where two lines overlap it is of no use.
    let alone = |i: usize| lines.iter().enumerate().all(|(k, l)| k == i || !main(l) || l.start_ms.max(lines[i].start_ms) >= l.end_ms.min(lines[i].end_ms));
    let empty: Vec<bool> = (0..lines.len()).map(|i| main(&lines[i]) && Part::EACH.iter().all(|p| of(i as u32, *p) == 0) && alone(i)).collect();
    out.extend(post::map_notes(lines, lead).into_iter().filter(|n| n.line.is_some_and(|l| empty[l as usize])));
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post::tests::line;
    /// 1 kHz, loud where somebody sings.
    fn voice(spans: &[(usize, usize)]) -> Vec<f32> { (0..30_000).map(|i| if spans.iter().any(|s| (s.0..s.1).contains(&i)) { 0.3 } else { 0.0005 }).collect() }
    fn note(a: u32, b: u32, midi: f32) -> Note { Note { start_ms: a, end_ms: b, midi, part: Part::A, line: None, token: None, confidence: 0.9 } }
    fn song() -> (Vec<Line>, Levels) {
        // The woman, the man, both, the woman again with a word of the man, nobody that was heard.
        let lines = [2000, 6000, 10_000, 14_000, 20_000].iter().enumerate().map(|(i, s)| line(&format!("l{i}"), *s, &["a ", "b ", "c "], 1000)).collect();
        (lines, Levels::new(&voice(&[(6000, 9000), (10_000, 13_000), (16_200, 17_000)]), &voice(&[(2000, 5000), (10_000, 13_000), (14_000, 17_000)]), 1000))
    }

    #[test]
    fn lines_belong_to_whoever_is_heard() {
        let (mut lines, l) = song();
        assert_eq!(l.assign(&mut lines), Some(Part::B));
        assert_eq!(lines.iter().map(|l| l.part).collect::<Vec<_>>(), [Part::A, Part::B, Part::All, Part::A, Part::A]);
        assert_eq!(l.man(&lines), Some(Part::B));
        // Named the other way round by the source.
        for l in &mut lines { l.part = match l.part { Part::A => Part::B, Part::B => Part::A, p => p } }
        assert_eq!(l.man(&lines), Some(Part::A));
        lines.iter_mut().for_each(|l| l.part = Part::A);
        assert_eq!(l.man(&lines), None);
        let both = Levels::new(&voice(&[(0, 30_000)]), &voice(&[(0, 30_000)]), 1000);
        assert_eq!((both.assign(&mut lines), lines[0].part), (None, Part::A));
    }
    #[test]
    fn hints_of_two_singers() {
        let (mut lines, _) = song();
        assert!(["A & B", "A feat. B", "甲、乙", "A × B"].iter().all(|a| hinted(a, &lines)) && !["", "ABBA", "&", "Max"].iter().any(|a| hinted(a, &lines)));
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
    #[test]
    fn each_has_their_own_notes() {
        let (mut lines, l) = song();
        let man = l.assign(&mut lines).unwrap();
        let man_notes = vec![note(2100, 2900, 45.0), note(6000, 7000, 50.0), note(10_000, 11_000, 52.0), note(11_000, 13_000, 53.0), note(18_000, 18_500, 50.0)];
        let woman = vec![note(2000, 3000, 65.0), note(10_000, 11_500, 69.0), note(12_000, 13_000, 70.0), note(14_000, 15_000, 67.0)];
        let lead = vec![note(2000, 3000, 65.0), note(10_000, 13_000, 69.0), note(20_000, 21_000, 60.0)];
        let got: Vec<_> = notes(&lines, man, [man_notes.clone(), woman.clone()], lead.clone()).into_iter().map(|n| (n.line, n.part, n.midi)).collect();
        let (a, b) = (Part::A, Part::B);
        assert_eq!(got.iter().filter(|n| n.1 == b).map(|n| (n.0, n.2)).collect::<Vec<_>>(), [(Some(1), 50.0), (Some(2), 52.0), (Some(2), 53.0), (Some(2), 53.0), (None, 50.0)], "cut at words; the rest in line 0 is gone");
        assert_eq!(got.iter().filter(|n| n.1 == a).map(|n| n.0).collect::<std::collections::BTreeSet<_>>(), [Some(0), Some(2), Some(3), Some(4)].into());
        assert!(got.contains(&(Some(4), a, 60.0)), "from the lead");
        // Only one melody in the shared line.
        let got = notes(&lines, man, [vec![man_notes[1].clone()], woman], lead);
        assert!(got.iter().filter(|n| n.line == Some(2)).all(|n| n.part == Part::All && n.midi > 60.0));
    }
}
