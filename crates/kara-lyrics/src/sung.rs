//! Which of several possible readings is sung. A dictionary only knows what is usual: to it 春風 is
//! しゅんぷう, while most songs have はるかぜ. [`choices`] lists how a word can be read, an acoustic model
//! tells how well each reading fits the recording, and [`decide`] takes another one only when there
//! is no doubt.

use crate::{
    annotate::{AnnotateOptions, annotate_with, set_readings},
    readings::ja,
    romaji::Suggestion,
    text::{Class, class, is_han, is_kana, line_language, to_hiragana},
    types::RawLyrics,
};
use kara_core::{Lang, Line, Token};

/// A way to read a word.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Hiragana.
    pub kana: String,
    /// How much better than the present reading it has to fit by each model, besides the usual
    /// margin. In nats, like the scores.
    pub doubt: f32,
}

/// A word that can be read in several ways.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadingChoice {
    pub line: usize,
    /// Characters of the line.
    pub start: usize,
    pub len: usize,
    pub surface: String,
    /// Tokens of the line, end exclusive.
    pub tokens: (usize, usize),
    /// The present reading first.
    pub readings: Vec<Reading>,
    /// The present reading does not even agree with the kana that are written: 願った as ねがい.
    pub broken: bool,
}

/// What one model says about the readings of one word, in their order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Judged {
    /// Log-likelihood in nats, corrected for length.
    pub scores: Vec<f32>,
    /// Distance per symbol from the best that the model could have written.
    pub fit: Vec<f32>,
    /// The model writes sounds, so that `fit` tells whether a reading is there at all. Others
    /// prefer kanji.
    pub exact: bool,
}

/// Another entry of the dictionary, or one known from songs.
const LISTED: f32 = 0.0;
/// Suggested by the romaji of a source, although by machine.
const TOLD: f32 = 0.0;
/// By most of them.
const TOLD_BY_MOST: f32 = -3.0;
/// From the table of single kanji, which is full of readings that nobody uses.
const RARE: f32 = 2.0;
/// Put together kanji by kanji, for words that no dictionary has.
const BUILT: f32 = 12.0;
/// A word written with more kanji than are read, such as 能力 for ちから.
const LOOSE: f32 = 12.0;
const VOICED: f32 = 3.0;
/// The words begin elsewhere than the dictionary says.
const CUT: f32 = 4.0;
const MAX_READINGS: usize = 400;

/// How much better another reading must fit, for each model and for both together. Of 292 words in
/// eight songs, all 15 readings that pass are right; the best wrong one gets half of `BOTH`.
const EACH: f32 = 2.0;
const BOTH: f32 = 10.0;
/// With a single model.
const ALONE: f32 = 14.0;
const ALONE_INEXACT: f32 = 28.0;
/// A word that the dictionary knows is hardly ever sung in a way it does not list: of eleven such
/// answers in thirty songs, eight were wrong. They take this many times as much.
const UNLISTED: f32 = 3.0;
/// Below this nothing fits, for example because two people sing or the words are not these.
const FLOOR: f32 = -1.5;
/// For readings that no dictionary has, and for a single model.
const FLOOR_STRICT: f32 = -1.0;
/// One syllable is easy to find in anything.
const SHORT: f32 = 10.0;

/// The reading that is sung, if it is certainly not the present one.
pub fn decide(c: &ReadingChoice, by: &[Judged]) -> Option<usize> {
    let by: Vec<&Judged> = by
        .iter()
        .filter(|j| j.scores.len() == c.readings.len() && j.fit.len() == c.readings.len())
        .collect();
    let now = c.readings.first()?;
    (1..c.readings.len())
        .filter_map(|i| {
            let r = &c.readings[i];
            let doubt =
                r.doubt + if mora(&r.kana) < 2 && mora(&now.kana) >= 2 { SHORT } else { 0.0 };
            let gain = |j: &Judged| j.scores[i] - j.scores[0] - doubt;
            let total: f32 = by.iter().map(|j| gain(j)).sum();
            let (each, both, floor) = match by[..] {
                [] => return None,
                [j] if j.exact => (ALONE, ALONE, FLOOR_STRICT),
                [_] if doubt > 0.0 => return None,
                [_] => (ALONE_INEXACT, ALONE_INEXACT, FLOOR),
                _ if c.broken => (0.0, EACH, FLOOR),
                _ => (EACH, BOTH, FLOOR),
            };
            let more = if r.doubt > 0.0 && !c.broken { UNLISTED } else { 1.0 };
            let (each, both) = (each * more, both * more);
            let floor = if r.doubt >= BUILT { FLOOR_STRICT } else { floor };
            let fits = by.iter().all(|j| gain(j) >= each && (!j.exact || j.fit[i] >= floor));
            (fits && total >= both).then_some((i, total))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

/// [`decide`] for a whole song. A word that is certainly read in some way in one line is read that way
/// in the others as well, if every model likes that at least a little better there too.
pub fn decide_all(choices: &[ReadingChoice], by: &[Vec<Judged>]) -> Vec<Option<usize>> {
    let sure: Vec<_> = choices.iter().zip(by).map(|(c, by)| decide(c, by)).collect();
    let gains = |n: usize, i: usize| -> Option<Vec<f32>> {
        by[n].iter().map(|j| Some(j.scores.get(i)? - j.scores.first()?)).collect()
    };
    // The reading that a line leaves no doubt about, which may be the present one.
    let certain = |n: usize| -> Option<&str> {
        let r = &choices[n].readings;
        let stays = || {
            !by[n].is_empty()
                && r.len() > 1
                && (1..r.len()).all(|i| {
                    gains(n, i).is_some_and(|g| {
                        g.iter().all(|g| *g <= 0.0) && g.iter().sum::<f32>() <= -BOTH
                    })
                })
        };
        Some(r[sure[n].or_else(|| stays().then_some(0))?].kana.as_str())
    };
    let certain: Vec<Option<&str>> = (0..sure.len()).map(certain).collect();
    let as_elsewhere = |n: usize| {
        let c = &choices[n];
        let mut said =
            (0..sure.len()).filter(|m| choices[*m].surface == c.surface).filter_map(|m| certain[m]);
        let kana = said.next()?;
        let i = c.readings.iter().position(|r| r.kana == kana).filter(|i| *i > 0)?;
        let fits = |j: &Judged| !j.exact || j.fit.get(i).is_some_and(|f| *f >= FLOOR - 1.0);
        (said.all(|k| k == kana)
            && !by[n].is_empty()
            && gains(n, i)?.iter().all(|g| *g > 0.0)
            && by[n].iter().all(fits))
        .then_some(i)
    };
    (0..sure.len()).map(|n| sure[n].or_else(|| as_elsewhere(n))).collect()
}

/// Writes the readings that were decided on into the lines. The tokens may change with them.
pub fn apply(lines: &mut [Line], lang: Lang, picks: &[(&ReadingChoice, usize)]) {
    let picks: Vec<_> = picks
        .iter()
        .filter_map(|(c, i)| Some((c.line, c.start, c.len, c.readings.get(*i)?.kana.clone())))
        .collect();
    set_readings(lines, lang, &picks);
}

/// Readings that came with the lyrics, in the form that [`choices`] wants.
pub fn given(raw: &RawLyrics, lines: &[Line]) -> Vec<(usize, usize, usize)> {
    let mut by_text: std::collections::HashMap<&str, Vec<(usize, usize)>> =
        std::collections::HashMap::new();
    for l in &raw.lines {
        let mut at = 0;
        let mut own: Vec<(usize, usize)> = l.rubies.iter().map(|r| (r.start, r.len)).collect();
        for w in &l.words {
            let n = w.text.chars().count();
            if w.ruby.is_some() {
                own.push((at, n));
            }
            at += n;
        }
        if !own.is_empty() {
            by_text.entry(l.text.trim()).or_default().extend(own);
        }
    }
    let text = |l: &Line| l.tokens.iter().map(|t| t.text.as_str()).collect::<String>();
    lines
        .iter()
        .enumerate()
        .flat_map(|(i, l)| {
            by_text.get(text(l).trim()).into_iter().flatten().map(move |r| (i, r.0, r.1))
        })
        .collect()
}

/// The kana of a line if something in it is not read as the dictionary says. An aligner has to be
/// told then.
pub fn unusual(l: &Line, lang: Lang) -> Option<Vec<Option<String>>> {
    let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
    if line_language(&text, lang) != Lang::Ja || !text.chars().any(is_han) {
        return None;
    }
    let mut plain = l.clone();
    annotate_with(
        std::slice::from_mut(&mut plain),
        &AnnotateOptions { lang, overwrite: true, ..Default::default() },
    );
    let all =
        |k: &[Option<String>]| k.iter().map(|k| k.as_deref().unwrap_or("?")).collect::<String>();
    let own = kana(l);
    (all(&own) != all(&kana(&plain))).then_some(own)
}

/// Kana of every token as it is sung now: "" for punctuation, `None` where the text does not tell.
pub fn kana(line: &Line) -> Vec<Option<String>> {
    line.tokens.iter().map(token_kana).collect()
}
fn token_kana(t: &Token) -> Option<String> {
    if let Some(r) = t.ruby.as_ref().filter(|r| r.chars().all(is_kana)) {
        return Some(to_hiragana(r));
    }
    let sound: Vec<char> =
        t.text.chars().filter(|c| !matches!(class(*c), Class::Space | Class::Punct)).collect();
    if !sound.iter().all(|c| is_kana(*c)) {
        return None;
    }
    let s = to_hiragana(&sound.into_iter().collect::<String>());
    // Particles, and historical spelling.
    Some(match (s.as_str(), t.roman.as_deref()) {
        ("は", Some("wa")) => "わ".into(),
        ("ひ", Some("i")) => "い".into(),
        ("ふ", Some("u")) => "う".into(),
        ("へ", Some("e")) => "え".into(),
        _ => s,
    })
}

fn mora(s: &str) -> usize {
    s.chars().filter(|c| !crate::text::is_small_kana(*c)).count()
}

/// Every combination of the readings of single kanji.
fn built(run: &[char]) -> Vec<String> {
    let mut out = vec![String::new()];
    for (i, &c) in run.iter().enumerate() {
        let c = if c == '々' && i > 0 { run[i - 1] } else { c };
        let v = ja::variants(c, i == 0, i + 1 == run.len());
        if v.is_empty() || out.len() * v.len() > 4 * MAX_READINGS {
            return vec![];
        }
        out = out.iter().flat_map(|a| v.iter().map(move |b| format!("{a}{b}"))).collect();
    }
    out
}

/// Readings of `cs`, characters `at` and after of a run whose words begin at `starts`.
fn of_piece(cs: &[char], at: usize, words: &[ja::Word], starts: &[usize]) -> Vec<Reading> {
    let s: String = cs.iter().collect();
    let own = starts
        .iter()
        .position(|&x| x == at)
        .and_then(|i| words.get(i))
        .filter(|w| w.len == cs.len());
    let listed = |kana: String| Reading { kana, doubt: LISTED };
    let entries = ja::dictionary(&s);
    let known = !entries.is_empty();
    let mut out: Vec<Reading> = own.map(|w| listed(w.reading.clone())).into_iter().collect();
    out.extend(entries.into_iter().map(listed));
    out.extend(ja::special(&s).iter().map(|r| listed((*r).to_string())));
    if !cs.iter().all(|c| is_han(*c)) {
        return out;
    }
    if let [c] = cs {
        out.extend(
            ja::kanji(*c)
                .into_iter()
                .filter(|r| mora(r) >= 2)
                .map(|r| Reading { kana: r.into(), doubt: RARE }),
        );
        return out;
    }
    if let Some(w) = own {
        // Part of the usual reading is not another one: singers swallow sounds.
        let more = |r: &&str| mora(r) >= 2 && !w.reading.contains(*r);
        out.extend(
            cs.iter()
                .flat_map(|c| ja::kanji(*c))
                .filter(more)
                .map(|r| Reading { kana: r.into(), doubt: LOOSE }),
        );
    }
    if !known && (own.is_some() || cs.len() == words.len() && starts.len() == cs.len()) {
        out.extend(built(cs).into_iter().map(|kana| Reading { kana, doubt: BUILT }));
    }
    out
}

/// Readings of neighbouring words. The dictionary may have cut them in the wrong place.
fn of_run(words: &[ja::Word]) -> Vec<Reading> {
    let cs: Vec<char> = words.iter().flat_map(|w| w.surface.chars()).collect();
    let starts: Vec<usize> = words.iter().map(|w| w.start - words[0].start).collect();
    let n = cs.len();
    let mut all: Vec<Vec<Reading>> = vec![vec![]; n + 1];
    all[0].push(Reading { kana: String::new(), doubt: 0.0 });
    for end in 1..=n {
        if end < n && !is_han(cs[end]) {
            continue;
        }
        let mut here: Vec<Reading> = vec![];
        for from in 0..end {
            if all[from].is_empty() || !is_han(cs[from]) {
                continue;
            }
            let mut part = of_piece(&cs[from..end], from, words, &starts);
            if from > 0 {
                let soft: Vec<Reading> = part
                    .iter()
                    .filter_map(|r| {
                        let mut cs: Vec<char> = r.kana.chars().collect();
                        cs[..].first_mut().and_then(|c| ja::voiced(*c).map(|v| *c = v.0))?;
                        let kana: String = cs.into_iter().collect();
                        // 世界中
                        Some(if r.kana == "ちゅう" {
                            Reading { kana: "じゅう".into(), doubt: r.doubt }
                        } else {
                            Reading { kana, doubt: r.doubt + VOICED }
                        })
                    })
                    .collect();
                part.extend(soft);
                if !starts.contains(&from) {
                    part.iter_mut().for_each(|r| r.doubt += CUT)
                }
            }
            here.extend(all[from].iter().flat_map(|a| {
                part.iter().map(move |b| Reading {
                    kana: format!("{}{}", a.kana, b.kana),
                    doubt: a.doubt + b.doubt,
                })
            }));
        }
        tidy(&mut here);
        all[end] = here;
    }
    let mut out = all.pop().unwrap_or_default();
    if cs.last().is_some_and(|c| is_han(*c)) {
        // 熱 as in 熱った is no reading of its own.
        out.retain(|r| !r.kana.ends_with('っ'));
    }
    out
}
/// Each reading once, the likely ones first.
fn tidy(r: &mut Vec<Reading>) {
    r.retain(|r| r.kana.chars().all(is_kana));
    r.sort_by(|a, b| a.doubt.total_cmp(&b.doubt));
    let mut seen = std::collections::HashSet::new();
    r.retain(|r| seen.insert(r.kana.clone()));
    r.truncate(MAX_READINGS);
}

/// Words with more than one possible reading. `kept` are the readings that came with the lyrics or
/// that a person typed, as line, first character and length; they stay out of it.
/// `told` are readings that somebody suggests; they are compared like those of a dictionary.
pub fn choices(
    lines: &[Line],
    lang: Lang,
    kept: &[(usize, usize, usize)],
    told: &[Suggestion],
) -> Vec<ReadingChoice> {
    let mut out = vec![];
    for (li, l) in lines.iter().enumerate() {
        let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
        if line_language(&text, lang) != Lang::Ja {
            continue;
        }
        let now = kana(l);
        // First character of each token.
        let mut at: Vec<usize> = vec![0];
        for t in &l.tokens {
            at.push(at[at.len() - 1] + t.text.chars().count());
        }
        let words = ja::analyze(&text);
        let kanji = |w: &ja::Word| w.surface.chars().all(is_han);
        let mut i = 0;
        while i < words.len() {
            if !words[i].surface.starts_with(is_han) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < words.len()
                && j < i + 3
                && kanji(&words[j - 1])
                && words[j].surface.starts_with(is_han)
                && words[j].start == words[j - 1].start + words[j - 1].len
            {
                j += 1;
            }
            let run = &words[i..j];
            i = j;
            let (start, end) = (run[0].start, run[run.len() - 1].start + run[run.len() - 1].len);
            if kept.iter().any(|k| k.0 == li && k.1 < end && k.1 + k.2 > start) {
                continue;
            }
            let tokens =
                (at.partition_point(|&a| a <= start) - 1, at.partition_point(|&a| a < end));
            let Some(present) =
                now[tokens.0..tokens.1].iter().map(|k| k.as_deref()).collect::<Option<String>>()
            else {
                continue;
            };
            // A reading that covers more than these words.
            if present.is_empty()
                || (tokens.0..tokens.1).any(|t| {
                    (at[t]..at[t + 1]).any(|c| {
                        (c < start || c >= end)
                            && text.chars().nth(c).is_some_and(|c| is_han(c) || is_kana(c))
                    })
                })
            {
                continue;
            }
            let mut readings = of_run(run);
            let own: Vec<&Suggestion> = told
                .iter()
                .filter(|t| t.line == li && t.start >= start && t.start + t.len <= end)
                .collect();
            for first in &own {
                let mut kana = String::new();
                for w in run {
                    let at = |t: &&&Suggestion| t.start <= w.start && w.start < t.start + t.len;
                    let other = |t: &&&Suggestion| {
                        t.start >= first.start + first.len || t.start + t.len <= first.start
                    };
                    let t = Some(first).filter(at).or_else(|| own.iter().filter(other).find(at));
                    match t {
                        Some(t) if t.start == w.start => kana.push_str(&t.kana),
                        Some(_) => {}
                        None => kana.push_str(&w.reading),
                    }
                }
                readings.retain(|r| r.kana != kana);
                let doubt = if first.most { TOLD_BY_MOST } else { TOLD };
                readings.insert(0, Reading { kana, doubt })
            }
            readings.retain(|r| r.kana != present);
            if readings.is_empty() {
                continue;
            }
            let last = run[run.len() - 1].surface.as_str();
            let tail = to_hiragana(last.trim_start_matches(|c| !is_kana(c)));
            let broken = last.chars().next_back().is_some_and(is_kana)
                && !tail.chars().any(is_han)
                && !present.ends_with(&tail);
            readings.insert(0, Reading { kana: present, doubt: 0.0 });
            let surface = run.iter().map(|w| w.surface.as_str()).collect();
            let len = end - start;
            out.push(ReadingChoice { line: li, start, len, surface, tokens, readings, broken });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::{LyricOrigin, Part};

    fn line(text: &str) -> Line {
        let t = Token {
            text: text.into(),
            start_ms: 0,
            end_ms: 1000,
            ruby: None,
            roman: None,
            confidence: 1.0,
        };
        let mut l = Line {
            id: "x".into(),
            start_ms: 0,
            end_ms: 1000,
            part: Part::A,
            background: false,
            spoken: None,
            tokens: vec![t],
            translations: Default::default(),
            origin: LyricOrigin::User,
            confidence: 1.0,
        };
        annotate_with(
            std::slice::from_mut(&mut l),
            &AnnotateOptions { lang: Lang::Ja, ..Default::default() },
        );
        l
    }
    fn show(l: &Line) -> String {
        l.tokens
            .iter()
            .map(|t| {
                format!(
                    "{}{}",
                    t.text,
                    t.ruby.as_ref().map(|r| format!("[{r}]")).unwrap_or_default()
                )
            })
            .collect()
    }
    fn of(c: &ReadingChoice, kana: &str) -> Option<usize> {
        c.readings.iter().position(|r| r.kana == kana)
    }
    /// Two models that like reading `i` by this much, before the doubt.
    fn like(c: &ReadingChoice, i: usize, by: [f32; 2], fit: f32) -> Vec<Judged> {
        let one = |g: f32, exact| {
            let mut scores = vec![-60.0; c.readings.len()];
            scores[0] = -40.0;
            scores[i] = -40.0 + g;
            Judged { scores, fit: vec![fit; c.readings.len()], exact }
        };
        vec![one(by[0], true), one(by[1], false)]
    }

    #[test]
    fn the_readings_of_a_word() {
        for (text, now, others) in [
            ("春風が", "しゅんぷう", &["はるかぜ"][..]),
            ("湯気", "ゆげ", &[]),
            ("衣を", "ころも", &["きぬ"]),
            ("誘う", "さそう", &["いざなう"]),
            ("能力で", "のうりょく", &["ちから"]),
        ] {
            let c = choices(&[line(text)], Lang::Ja, &[], &[]);
            if others.is_empty() && c.is_empty() {
                continue;
            }
            assert_eq!(c[0].readings[0].kana, now, "{text}");
            for o in others {
                assert!(of(&c[0], o).is_some(), "{text} {o}")
            }
            assert!(c[0].readings.iter().all(|r| r.kana.chars().all(is_kana)));
        }
        // Not a word of any dictionary, so it costs more.
        let c = &choices(&[line("能力")], Lang::Ja, &[], &[])[0];
        assert!(c.readings[of(c, "ちから").unwrap()].doubt > 0.0);
    }

    #[test]
    fn only_a_clear_answer_counts() {
        let c = &choices(&[line("春風が")], Lang::Ja, &[], &[])[0];
        let i = of(c, "はるかぜ").unwrap();
        assert_eq!(decide(c, &like(c, i, [40.0, 30.0], -0.5)), Some(i));
        // One of them is not convinced, both are not sure, or nothing fits.
        assert_eq!(decide(c, &like(c, i, [40.0, 0.0], -0.5)), None);
        assert_eq!(decide(c, &like(c, i, [4.0, 4.0], -0.5)), None);
        assert_eq!(decide(c, &like(c, i, [40.0, 30.0], -3.0)), None);
        // Alone, a model has to be surer.
        let two = like(c, i, [10.0, 20.0], -0.5);
        assert_eq!(
            (decide(c, &two), decide(c, &two[..1]), decide(c, &two[1..])),
            (Some(i), None, None)
        );
        let two = like(c, i, [20.0, 30.0], -0.5);
        assert_eq!((decide(c, &two[..1]), decide(c, &two[1..])), (Some(i), Some(i)));
        assert_eq!(decide(c, &[]), None);
        assert_eq!(decide(c, &[Judged::default()]), None);
        // Built from single kanji.
        let c = &choices(&[line("能力で")], Lang::Ja, &[], &[])[0];
        let i = of(c, "ちから").unwrap();
        assert_eq!(decide(c, &like(c, i, [13.0, 13.0], -0.5)), None);
        assert_eq!(decide(c, &like(c, i, [40.0, 30.0], -1.4)), None);
        assert_eq!(decide(c, &like(c, i, [40.0, 30.0], -0.8)), Some(i));
    }

    #[test]
    fn a_word_is_read_the_same_way_all_through_the_song() {
        let lines = [line("春風が"), line("春風に"), line("春風と")];
        let c = choices(&lines, Lang::Ja, &[], &[]);
        let i = of(&c[0], "はるかぜ").unwrap();
        let by = |a, b, z| {
            [a, b, z].iter().zip(&c).map(|(g, c)| like(c, i, *g, -0.5)).collect::<Vec<_>>()
        };
        let (sure, maybe, not) = ([40.0, 30.0], [3.0, 1.0], [-3.0, 1.0]);
        assert_eq!(decide_all(&c, &by(sure, maybe, not)), [Some(i), Some(i), None]);
        assert_eq!(decide_all(&c, &by(maybe, maybe, not)), [None, None, None]);
    }

    #[test]
    fn writes_the_reading_and_keeps_the_rest() {
        let mut l = vec![line("夜風と春風が吹く")];
        let c = choices(&l, Lang::Ja, &[], &[]);
        let c = c.iter().find(|c| of(c, "はるかぜ").is_some()).unwrap();
        let before = show(&l[0]);
        apply(&mut l, Lang::Ja, &[(c, of(c, "はるかぜ").unwrap())]);
        assert_eq!(show(&l[0]), before.replace("春[しゅん]風[ぷう]", "春[はる]風[かぜ]"));
        assert_eq!(
            l[0].tokens.iter().find(|t| t.text == "春").unwrap().roman.as_deref(),
            Some("haru")
        );
        // The aligner reads on its own, so it is told about these.
        let k = unusual(&l[0], Lang::Ja).unwrap();
        assert_eq!(k.len(), l[0].tokens.len());
        assert!(k.contains(&Some("かぜ".into())));
        assert_eq!(unusual(&line("春風が吹く"), Lang::Ja), None);
        assert!(choices(&l, Lang::Ja, &[], &[]).iter().any(|c| c.readings[0].kana == "はるかぜ"));
    }

    #[test]
    fn given_readings_are_left_alone() {
        let mut raw = RawLyrics::default();
        raw.lines.push(crate::types::RawLine {
            text: "春風が吹く".into(),
            rubies: vec![crate::types::RubySpan {
                start: 0, len: 2, reading: "はるかぜ".into()
            }],
            ..Default::default()
        });
        let l = [line("夜空"), line("春風が吹く")];
        let kept = given(&raw, &l);
        assert_eq!(kept, [(1, 0, 2)]);
        assert!(choices(&l, Lang::Ja, &kept, &[]).iter().all(|c| !(c.line == 1 && c.start == 0)));
        assert!(choices(&[line("只是當時")], Lang::Zh, &[], &[]).is_empty());
    }

    #[test]
    fn a_reading_from_before_historical_spelling() {
        let mut l = line("舞ひ");
        assert_eq!(kana(&l).concat_all(), "まい");
        l.tokens[0].ruby = Some("まい".into());
        l.tokens[1].roman = Some("hi".into());
        annotate_with(
            std::slice::from_mut(&mut l),
            &AnnotateOptions { lang: Lang::Ja, ..Default::default() },
        );
        assert_eq!((show(&l).as_str(), kana(&l).concat_all().as_str()), ("舞[ま]ひ", "まい"));
    }
    trait ConcatAll {
        fn concat_all(&self) -> String;
    }
    impl ConcatAll for Vec<Option<String>> {
        fn concat_all(&self) -> String {
            self.iter().flatten().map(String::as_str).collect()
        }
    }
}
