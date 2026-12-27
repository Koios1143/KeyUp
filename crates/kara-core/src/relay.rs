//! 接力：把一首歌的句子分給幾個人，以及由分配算出每個人的時間。
use crate::{Chart, Line, Part, QueueItem, RelayOrder, Section, SingerSlot};

/// 換人後至少唱這麼久才再換，太短的句子和下一句算在一起。
const TURN_MS: u32 = 1500;
/// 隨機分配時，唱得最少的人和其他人的差距在這個範圍內都可能輪到。
const EVEN_MS: u32 = 6000;
/// 沒有段落資料的歌：間奏這麼長，或唱滿四句就算一段。
const BREAK_MS: u32 = 6000;
const VERSE: usize = 4;
/// 段落的開頭可能比第一句晚這麼多。
const LATE_MS: u32 = 600;
/// 換人時前後各多留多少，讓氣音與尾音完整。相鄰兩句比較近時從中間分開。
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

/// 分配句子需要的資料，不含歌詞。
#[derive(Debug, Clone, Default)]
pub struct Outline {
    lines: Vec<Span>,
    /** 每段的開頭 */
    sections: Vec<u32>,
    /** 歌曲本身有兩個以上的聲部 */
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
    /// 讀不到譜面時，只知道有幾句。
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

    /// 一句一個字，見 `Relay::plan`。合唱曲裡所有人一起唱的句子維持一起唱；背景和聲跟著前一句的人。
    /// `random` 只在 `Random` 時使用，回傳 0 到 n-1。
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
                    // 同一個人最多連續兩次；只有一個人符合時就是他。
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
    /// 有歌詞的段落有幾個。比人數少時不能照段落換人，否則有人整首都沒得唱。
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
    /// 自己分配的內容：不認得或已經不在的人，改由每句輪流補上。長度不同時全部重新分配。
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
    /// 這次會錄音的人。沒有登入的人沒有成績可以掛錄音，所以不錄。
    pub fn recorded(&self) -> impl Iterator<Item = &SingerSlot> {
        let on = self.record;
        self.singers.iter().filter(move |s| {
            on && s.profile.as_ref().is_some_and(|p| !self.unrecorded.contains(&p.id))
        })
    }
    /// 可以採用的分配：兩個人以上，而且已經有歌詞。
    pub fn plan(&self) -> Option<&str> {
        self.relay
            .as_ref()
            .map(|r| r.plan.as_str())
            .filter(|p| !p.is_empty() && self.singers.len() > 1)
    }
}
/// 把接力的分配寫進譜面。長度不同時不改。
pub fn relay_chart(c: &mut Chart, plan: &str) {
    let who: Option<Vec<Part>> = plan.chars().map(Part::from_letter).collect();
    let Some(who) = who.filter(|w| !w.is_empty() && w.len() == c.lines.len()) else { return };
    // 兩個人各有旋律的句子改由一個人唱，或大家一起唱同一個旋律。
    c.one_voice();
    for (l, p) in c.lines.iter_mut().zip(&who) {
        l.part = *p;
    }
    for n in &mut c.notes {
        // 沒有對應到字的音符算在時間上最近的那一句。
        let i = n
            .line
            .map(|i| i as usize)
            .or_else(|| c.lines.iter().position(|l| !l.background && n.start_ms < l.end_ms));
        if let Some(p) = i.and_then(|i| who.get(i)) {
            n.part = *p;
        }
    }
}

/// `part` 的人出聲的時間，加上前後的餘裕。已經套用接力的譜面才有意義。
pub fn windows(c: &Chart, part: Part) -> Vec<(f64, f64)> {
    spans(c, |p| p == part || p == Part::All)
}
/// 沒有任何一個錄音的人在唱的時間。`parts` 是有錄音的人；不分聲部的歌每個人都唱全部，所以沒有這種時間。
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
        // 和別人的句子重疊時，從重疊的中間分開。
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
        // 整首都是齊唱的歌照樣分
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
        // 段落的開頭常比第一句早一點，或晚幾百毫秒
        assert_eq!(
            Outline::new(&l, &[sec(0), sec(11_000), sec(20_200)]).plan(
                RelayOrder::Section,
                &AB,
                |_| 0
            ),
            "aaabbaaa"
        );
        assert_eq!(Outline::new(&l, &[]).plan(RelayOrder::Section, &AB, |_| 0), "aaaabbbb");
        // 所有歌詞都在同一段時，照段落換人會有人整首沒得唱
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
        // 第二個人在這一句唱得比較多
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
