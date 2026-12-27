//! Relay: splits the lines of a song among several people, and computes each person's times from
//! the assignment.
use crate::{Chart, Line, Part, QueueItem, RelayOrder, Section, SingerSlot};

/// After a change of singer, sing at least this long before changing again; lines that are too
/// short are counted together with the next one.
const TURN_MS: u32 = 1500;
/// In random assignment, anyone within this range of the person who has sung the least may get the
/// turn.
const EVEN_MS: u32 = 6000;
/// For songs without section data: a break this long, or four lines sung, counts as one section.
const BREAK_MS: u32 = 6000;
const VERSE: usize = 4;
/// The start of a section may be this much later than the first line.
const LATE_MS: u32 = 600;
/// How much margin to keep before and after a change of singer, so that breaths and tails are
/// complete. When two adjacent lines are close, split in the middle.
const LEAD_MS: u32 = 1500;

impl Part {
    pub fn letter(self) -> char {
        match self {
            Self::All => '*',
            p => (b'a' + p as u8) as char,
        }
    }
    pub fn from_letter(c: char) -> Option<Self> {
        if c == '*' { Some(Self::All) } else { Self::EACH.into_iter().find(|p| p.letter() == c) }
    }
}

/// The data needed to assign lines, without the lyrics.
#[derive(Debug, Clone, Default)]
pub struct Outline {
    lines: Vec<Span>,
    /** The start of each section. */
    sections: Vec<u32>,
    /** The song itself has two or more parts. */
    duet: bool,
}
#[derive(Debug, Clone, Copy, Default)]
struct Span {
    start: u32,
    end: u32,
    background: bool,
    all: bool,
}

impl Outline {
    pub fn new(lines: &[Line], sections: &[Section]) -> Self {
        let duet = lines.iter().any(|l| l.part != lines[0].part);
        Self {
            lines: lines
                .iter()
                .map(|l| Span {
                    start: l.start_ms,
                    end: l.end_ms,
                    background: l.background,
                    all: l.part == Part::All,
                })
                .collect(),
            sections: sections.iter().map(|s| s.start_ms).collect(),
            duet,
        }
    }
    /// When the chart cannot be read, only the number of lines is known.
    pub fn blank(lines: usize) -> Self {
        Self {
            lines: (0..lines as u32)
                .map(|i| Span { start: i * 4000, end: i * 4000 + 3000, ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        self.lines.len()
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// One character per line, see `Relay::plan`. In duet songs, lines everyone sings together stay
    /// together; backing vocals follow the person of the previous line. `random` is only used in
    /// `Random` and returns 0 to n-1.
    pub fn plan(
        &self,
        order: RelayOrder,
        parts: &[Part],
        mut random: impl FnMut(usize) -> usize,
    ) -> String {
        let n = parts.len();
        if n == 0 {
            return "*".repeat(self.lines.len());
        }
        let (mut out, mut who, mut turn, mut since, mut count) =
            (String::with_capacity(self.lines.len()), None::<usize>, 0u32, 0usize, 0usize);
        let mut sung = vec![0u32; n];
        let mut last: Option<Span> = None;
        let sections = self.sung_sections() >= n;
        for l in &self.lines {
            if l.background {
                out.push(who.map_or(parts[0], |w| parts[w]).letter());
                continue;
            }
            if self.duet && l.all {
                out.push('*');
                last = Some(*l);
                continue;
            }
            let next = match (who, order) {
                (None, RelayOrder::Random) => random(n),
                (None, _) => 0,
                (Some(w), RelayOrder::Section) => {
                    if self.new_section(sections, last, l, count) {
                        count = 0;
                        (w + 1) % n
                    } else {
                        w
                    }
                }
                (Some(w), _) if turn < TURN_MS => w,
                (Some(w), RelayOrder::Random) => {
                    let least = sung.iter().min().copied().unwrap_or(0);
                    // The same person at most twice in a row; when only one person qualifies, it is
                    // that person.
                    let can: Vec<usize> = (0..n)
                        .filter(|i| sung[*i] <= least + EVEN_MS && (*i != w || since < 2))
                        .collect();
                    if can.is_empty() { (w + 1) % n } else { can[random(can.len()) % can.len()] }
                }
                (Some(w), _) => (w + 1) % n,
            };
            since = if Some(next) == who { since + usize::from(turn >= TURN_MS) } else { 1 };
            if Some(next) != who || turn >= TURN_MS {
                turn = 0;
            }
            let ms = l.end.saturating_sub(l.start);
            turn += ms;
            sung[next] += ms;
            count += 1;
            who = Some(next);
            last = Some(*l);
            out.push(parts[next].letter());
        }
        out
    }
    fn section(&self, l: &Span) -> usize {
        self.sections.iter().filter(|s| **s <= l.start + LATE_MS).count()
    }
    /// How many sections have lyrics. When there are fewer than the number of people, turns cannot
    /// change by section, or someone would not get to sing at all.
    fn sung_sections(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| !(l.background || self.duet && l.all))
            .map(|l| self.section(l))
            .collect::<std::collections::HashSet<_>>()
            .len()
    }
    fn new_section(&self, sections: bool, last: Option<Span>, l: &Span, count: usize) -> bool {
        let Some(p) = last else { return false };
        if sections && self.sections.len() > 1 {
            return self.section(&p) != self.section(l);
        }
        count >= VERSE || l.start.saturating_sub(p.end) >= BREAK_MS
    }
    /// Custom assignment: people who are unrecognized or no longer present are replaced line by
    /// line in turn. Everything is reassigned when the length differs.
    pub fn mend(&self, plan: &str, parts: &[Part]) -> String {
        let auto = self.plan(RelayOrder::Line, parts, |_| 0);
        if plan.chars().count() != self.lines.len() {
            return auto;
        }
        plan.chars()
            .zip(auto.chars())
            .map(|(c, a)| {
                if Part::from_letter(c).is_some_and(|p| p == Part::All || parts.contains(&p)) {
                    c
                } else {
                    a
                }
            })
            .collect()
    }
}

impl QueueItem {
    /// The people who will be recorded this time. People who are not signed in have no score to
    /// attach a recording to, so they are not recorded.
    pub fn recorded(&self) -> impl Iterator<Item = &SingerSlot> {
        let on = self.record;
        self.singers.iter().filter(move |s| {
            on && s.profile.as_ref().is_some_and(|p| !self.unrecorded.contains(&p.id))
        })
    }
    /// The assignment that can be used: two or more people, and the lyrics already exist.
    pub fn plan(&self) -> Option<&str> {
        self.relay
            .as_ref()
            .map(|r| r.plan.as_str())
            .filter(|p| !p.is_empty() && self.singers.len() > 1)
    }
}
/// Writes the relay assignment into the chart. Nothing changes when the length differs.
pub fn relay_chart(c: &mut Chart, plan: &str) {
    let who: Option<Vec<Part>> = plan.chars().map(Part::from_letter).collect();
    let Some(who) = who.filter(|w| !w.is_empty() && w.len() == c.lines.len()) else { return };
    // A line where two people each have their own melody is sung by one person instead, or everyone
    // sings the same melody.
    c.one_voice();
    for (l, p) in c.lines.iter_mut().zip(&who) {
        l.part = *p;
    }
    for n in &mut c.notes {
        // A note that matches no word counts toward the line nearest in time.
        let i = n
            .line
            .map(|i| i as usize)
            .or_else(|| c.lines.iter().position(|l| !l.background && n.start_ms < l.end_ms));
        if let Some(p) = i.and_then(|i| who.get(i)) {
            n.part = *p;
        }
    }
}

/// The times when the person with `part` is heard, plus margins before and after. Only meaningful
/// for a chart with the relay applied.
pub fn windows(c: &Chart, part: Part) -> Vec<(f64, f64)> {
    spans(c, |p| p == part || p == Part::All)
}
/// The times when nobody being recorded is singing. `parts` are the people being recorded; in songs
/// without parts everyone sings everything, so there are no such times.
pub fn unsung(c: &Chart, parts: &[Part]) -> Vec<(f64, f64)> {
    let one = c.lines.iter().all(|l| l.part == c.lines[0].part);
    if parts.is_empty() || one {
        return vec![];
    }
    spans(c, |p| p != Part::All && !parts.contains(&p))
}
fn spans(c: &Chart, mine: impl Fn(Part) -> bool) -> Vec<(f64, f64)> {
    let off = c.offset_ms as f64;
    let l: Vec<&Line> = c.lines.iter().filter(|l| !l.background).collect();
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, x) in l.iter().enumerate().filter(|(_, x)| mine(x.part)) {
        // When it overlaps another person's line, split at the middle of the overlap.
        let side = |a: u32, b: u32| (a as f64 + b as f64) / 2.0;
        let mut from = (x.start_ms as f64 - LEAD_MS as f64).max(0.0);
        let mut to = x.end_ms as f64 + LEAD_MS as f64;
        if let Some(p) = i.checked_sub(1).map(|i| l[i])
            && !mine(p.part)
        {
            from = from.max(side(p.end_ms, x.start_ms));
        }
        if let Some(n) = l.get(i + 1)
            && !mine(n.part)
        {
            to = to.min(side(x.end_ms, n.start_ms));
        }
        if to <= from {
            continue;
        }
        match out.last_mut() {
            Some(o) if from + off <= o.1 => o.1 = o.1.max(to + off),
            _ => out.push((from + off, to + off)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LyricOrigin, Note, SectionKind};
    fn line(i: u32, ms: u32) -> Line {
        Line {
            id: i.to_string(),
            start_ms: i * 4000,
            end_ms: i * 4000 + ms,
            part: Part::A,
            background: false,
            spoken: None,
            tokens: vec![],
            translations: Default::default(),
            origin: LyricOrigin::default(),
            confidence: 1.0,
        }
    }
    fn lines(n: u32) -> Vec<Line> {
        (0..n).map(|i| line(i, 3000)).collect()
    }
    fn chart(lines: Vec<Line>) -> Chart {
        let notes = (0..lines.len() as u32)
            .map(|i| Note {
                start_ms: i * 4000,
                end_ms: i * 4000 + 500,
                midi: 60.0,
                part: Part::A,
                line: (i % 2 == 0).then_some(i),
                token: None,
                confidence: 1.0,
            })
            .collect();
        Chart {
            version: 1,
            song_id: "s".into(),
            lines,
            notes,
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        }
    }
    fn sec(at: u32) -> Section {
        Section { kind: SectionKind::Verse, start_ms: at, end_ms: at + 1 }
    }
    const AB: [Part; 2] = [Part::A, Part::B];

    #[test]
    fn everybody_takes_a_line_in_turn() {
        let o = Outline::new(&lines(5), &[]);
        assert_eq!(o.plan(RelayOrder::Line, &Part::EACH[..3], |_| 0), "abcab");
        assert_eq!(o.plan(RelayOrder::Line, &[Part::C, Part::A], |_| 0), "cacac");
        assert_eq!(Part::EACH.map(Part::letter).iter().collect::<String>(), "abcdefgh");
        assert_eq!(Part::from_letter('i'), None);
    }
    #[test]
    fn very_short_lines_stay_with_the_same_person() {
        let mut l = lines(5);
        l[1] = line(1, 700);
        l[2] = line(2, 900);
        assert_eq!(Outline::new(&l, &[]).plan(RelayOrder::Line, &AB, |_| 0), "abbab");
    }
    #[test]
    fn backing_and_shared_lines() {
        let mut l = lines(5);
        l[1].background = true;
        l[3].part = Part::All;
        assert_eq!(Outline::new(&l, &[]).plan(RelayOrder::Line, &AB, |_| 0), "aab*a");
        // A song sung entirely in unison is still divided
        let l: Vec<_> = lines(3)
            .into_iter()
            .map(|mut l| {
                l.part = Part::All;
                l
            })
            .collect();
        assert_eq!(Outline::new(&l, &[]).plan(RelayOrder::Line, &AB, |_| 0), "aba");
    }
    #[test]
    fn sections_or_groups_of_four() {
        let l = lines(8);
        // The start of a section is often slightly before the first line, or a few hundred
        // milliseconds after it
        assert_eq!(
            Outline::new(&l, &[sec(0), sec(11_000), sec(20_200)]).plan(
                RelayOrder::Section,
                &AB,
                |_| 0
            ),
            "aaabbaaa"
        );
        assert_eq!(Outline::new(&l, &[]).plan(RelayOrder::Section, &AB, |_| 0), "aaaabbbb");
        // When all lyrics are in one section, changing by section would leave someone with nothing
        // to sing
        assert_eq!(
            Outline::new(&l, &[sec(0), sec(90_000)]).plan(RelayOrder::Section, &AB, |_| 0),
            "aaaabbbb"
        );
    }
    #[test]
    fn random_is_fair() {
        let o = Outline::new(&lines(60), &[]);
        let mut x = 7usize;
        let p = o.plan(RelayOrder::Random, &Part::EACH[..3], |n| {
            x = (x * 1103515245 + 12345) % 2147483648;
            (x >> 8) % n
        });
        for c in "abc".chars() {
            let n = p.matches(c).count();
            assert!((16..=24).contains(&n), "{p}");
        }
        assert!(!p.contains("aaa") && !p.contains("bbb") && !p.contains("ccc"), "{p}");
        assert!(
            p.contains("aa") || p.contains("bb") || p.contains("cc"),
            "not simply in turn: {p}"
        );
    }
    #[test]
    fn own_choice_survives_when_people_leave() {
        let o = Outline::new(&lines(5), &[]);
        assert_eq!(o.mend("cc*ab", &AB), "ab*ab");
        assert_eq!(o.mend("ab", &AB), "ababa");
        assert_eq!(o.mend("ab??a", &AB), "ababa");
    }
    #[test]
    fn the_chart_follows_the_plan() {
        let mut c = chart(lines(3));
        relay_chart(&mut c, "ba*");
        assert_eq!(
            c.lines.iter().map(|l| l.part).collect::<Vec<_>>(),
            [Part::B, Part::A, Part::All]
        );
        assert_eq!(
            c.notes.iter().map(|l| l.part).collect::<Vec<_>>(),
            [Part::B, Part::A, Part::All]
        );
        let before = c.clone();
        relay_chart(&mut c, "ab");
        assert_eq!(c, before);
    }
    #[test]
    fn a_relay_on_a_duet_has_one_melody() {
        let mut c = chart(lines(3));
        c.lines[2].part = Part::All;
        let note = |part, end_ms, midi| Note { part, end_ms, midi, ..c.notes[2].clone() };
        // The second person sings more of this line
        let low = note(Part::B, 9500, 48.0);
        c.notes.push(low);
        relay_chart(&mut c, "aba");
        assert_eq!(
            c.notes.iter().map(|n| (n.part, n.midi)).collect::<Vec<_>>(),
            [(Part::A, 60.0), (Part::B, 60.0), (Part::A, 48.0)]
        );
    }
    #[test]
    fn times_of_each_person() {
        let mut c = chart(lines(4));
        relay_chart(&mut c, "abb*");
        assert_eq!(windows(&c, Part::A), [(0.0, 3500.0), (11_500.0, 16_500.0)]);
        assert_eq!(windows(&c, Part::B), [(3500.0, 16_500.0)]);
        assert_eq!(unsung(&c, &[Part::A]), [(3500.0, 11_500.0)]);
        assert!(unsung(&c, &AB).is_empty() && unsung(&c, &[]).is_empty());
        c.offset_ms = 200;
        assert_eq!(windows(&c, Part::A)[0], (200.0, 3700.0));
        assert!(unsung(&chart(lines(3)), &[Part::B]).is_empty());
    }
}
