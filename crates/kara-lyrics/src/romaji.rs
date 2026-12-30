//! Many sources deliver a line of romaji with every Japanese line. Whoever wrote it knows better than
//! a dictionary how a word is sung: 静寂 is しじま there, not せいじゃく. The kana of the line are the
//! landmarks between which each word finds its part.
//!
//! Kugou and QQ Music fill in most of theirs by machine, which reads 宴 as えん and 頬染め as きょうぞめ, and
//! correct only a word here and there. What they say is a suggestion for [`crate::sung`], unless no
//! machine could have come up with it.

use crate::{
    readings::ja::{self, Word},
    text::{Class, class, is_han, is_kana, line_language, to_hiragana},
    types::{RawLine, RawLyrics},
};
use kara_core::{Lang, Line, LyricOrigin};
use std::collections::{HashMap, HashSet};

/// Spellings besides Hepburn that sources use, and letters some of them mix up.
const OTHER: &[(&str, &str)] = &[
    ("si", "し"),
    ("hu", "ふ"),
    ("zi", "じ"),
    ("sya", "しゃ"),
    ("syu", "しゅ"),
    ("syo", "しょ"),
    ("tya", "ちゃ"),
    ("tyu", "ちゅ"),
    ("tyo", "ちょ"),
    ("cya", "ちゃ"),
    ("cyu", "ちゅ"),
    ("cyo", "ちょ"),
    ("zya", "じゃ"),
    ("zyu", "じゅ"),
    ("zyo", "じょ"),
    ("jya", "じゃ"),
    ("jyu", "じゅ"),
    ("jyo", "じょ"),
    ("la", "ら"),
    ("li", "り"),
    ("lu", "る"),
    ("le", "れ"),
    ("lo", "ろ"),
    ("lya", "りゃ"),
    ("lyu", "りゅ"),
    ("lyo", "りょ"),
    ("wu", "う"),
    ("yi", "い"),
    ("ye", "え"),
    ("dzu", "づ"),
    ("dji", "ぢ"),
    ("wo", "を"),
    ("ti", "ち"),
    ("du", "づ"),
    ("tu", "つ"),
];

/// Hiragana, one by one. `None` stands for a word that is no romaji.
fn sounds(roman: &str) -> Vec<Option<char>> {
    let mut out = Vec::new();
    for word in roman
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '\'' | '’' | '·'))
    {
        let mut found: Vec<Option<char>> = Vec::new();
        let mut rest: String = word
            .chars()
            .filter(|c| !matches!(class(*c), Class::Punct))
            .map(|c| match c {
                'ā' => 'a',
                'ī' => 'i',
                'ū' => 'u',
                'ē' => 'e',
                'ō' => 'o',
                c => c,
            })
            .collect();
        while let Some(c) = rest.chars().next() {
            if is_kana(c) {
                found.extend(to_hiragana(&c.to_string()).chars().map(Some));
                rest.drain(..c.len_utf8());
                continue;
            }
            let hit = (1..=3).rev().filter(|n| rest.is_char_boundary(*n)).find_map(|n| {
                let s = rest.get(..n)?;
                OTHER
                    .iter()
                    .find(|o| o.0 == s)
                    .map(|o| o.1)
                    .or_else(|| ja::kana_of(s))
                    .map(|k| (n, k))
            });
            if let Some((n, k)) = hit {
                found.extend(k.chars().map(Some));
                rest.drain(..n);
            } else if rest.starts_with('m') && rest[1..].starts_with(['b', 'p', 'm']) {
                found.push(Some('ん'));
                rest.drain(..1);
            } else if c.is_ascii_alphabetic()
                && !"aiueonlmrwyh".contains(c)
                && (rest[1..].starts_with(c) || rest.starts_with("tch") || rest.len() == 1)
            {
                // A lone consonant is the first half of the next syllable: "ki t to".
                found.push(Some('っ'));
                rest.drain(..1);
            } else {
                found = vec![None];
                break;
            }
        }
        out.extend(found);
    }
    out
}

/// Kana that sound alike, or that sources do not tell apart.
fn same(written: char, read: char) -> bool {
    let plain = |c| match c {
        'を' => 'お',
        'づ' => 'ず',
        'ぢ' => 'じ',
        'ゐ' => 'い',
        'ゑ' => 'え',
        'ゔ' => 'ぶ',
        'ぁ' => 'あ',
        'ぃ' => 'い',
        'ぅ' => 'う',
        'ぇ' => 'え',
        'ぉ' => 'お',
        'ゃ' => 'や',
        'ゅ' => 'ゆ',
        'ょ' => 'よ',
        'ゎ' => 'わ',
        c => c,
    };
    plain(written) == plain(read) || written == 'ー' && "あいうえお".contains(read)
}
/// Without the second half of long vowels, which many leave out: しょうじょ as syo jyo.
fn short(s: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for c in s.chars() {
        let long = out.last().is_some_and(|p| {
            c == 'う' && "おこそとのほもよろごぞどぼぽょゅうくすつぬふむゆるぐずぶぷ".contains(*p)
                || c == 'ー'
        });
        if !long {
            out.push(c)
        }
    }
    out
}
fn alike(a: &str, b: &str) -> bool {
    let eq = |a: &[char], b: &[char]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(*a, *b) || same(*b, *a))
    };
    eq(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>())
        || b.chars().count() < a.chars().count() && eq(&short(a), &b.chars().collect::<Vec<_>>())
}

enum Item {
    Kana(char),
    /// Letters and digits, read or not.
    Other,
    Word(usize),
}

const WRONG: u32 = 3;
/// A reading that nothing but the source knows.
const UNKNOWN: u32 = 5;
const MISSING: u32 = 9;

/// What the romaji of a line say.
#[derive(Default)]
struct Told {
    /// Kanji words with what they say about them: first character, length, and hiragana.
    said: Said,
    words: usize,
    /// Those with a reading that no dictionary has.
    odd: usize,
}

fn readings(words: &[Word], roman: &str) -> Told {
    let read = sounds(roman);
    let mut items: Vec<Item> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if w.surface.chars().any(is_han) {
            items.push(Item::Word(i));
            continue;
        }
        for c in w.surface.chars() {
            match class(c) {
                Class::Kana => items.extend(to_hiragana(&c.to_string()).chars().map(Item::Kana)),
                Class::Letter | Class::Digit | Class::Hangul
                    if !matches!(items.last(), Some(Item::Other)) =>
                {
                    items.push(Item::Other)
                }
                _ => {}
            }
        }
    }
    let (n, m) = (items.len(), read.len());
    if n == 0 || m == 0 || m > 200 || n > 200 {
        return Told::default();
    }
    let mut seen: HashMap<(usize, String), Option<(u32, String)>> = HashMap::new();
    let known: Vec<Vec<String>> = words
        .iter()
        .map(|w| {
            if w.surface.chars().any(is_han) {
                ja::dictionary(&w.surface)
                    .into_iter()
                    .chain(ja::special(&w.surface).iter().map(|s| (*s).to_string()))
                    .collect()
            } else {
                vec![]
            }
        })
        .collect();
    let mut value = |i: usize, r: String| -> Option<(u32, String)> {
        seen.entry((i, r))
            .or_insert_with_key(|(i, r)| {
                let w = &words[*i];
                if alike(&w.reading, r) {
                    return Some((0, w.reading.clone()));
                }
                if let Some(k) = known[*i].iter().find(|k| alike(k, r)) {
                    return Some((1, k.clone()));
                }
                if ja::plausible(&w.surface, r) {
                    return Some((2, r.clone()));
                }
                // The kana inside the word still have to be there.
                let kana: Vec<char> =
                    to_hiragana(&w.surface).chars().filter(|c| is_kana(*c)).collect();
                let tail: Vec<char> =
                    to_hiragana(&w.surface).chars().rev().take_while(|c| is_kana(*c)).collect();
                let fits = r.chars().count() > kana.len()
                    && tail.iter().zip(r.chars().rev()).all(|(a, b)| same(*a, b))
                    && !r.starts_with(['っ', 'ん', 'ー']);
                // A sound too many, or one that is missing next to it.
                fits.then(|| (UNKNOWN, r.clone()))
                    .filter(|_| !r.contains(&w.reading) && w.surface != "々")
            })
            .clone()
    };
    // Least cost to have used `j` sounds for the first `i` items, and how many the last of them
    // took.
    let mut cost = vec![vec![u32::MAX; m + 1]; n + 1];
    let mut took = vec![vec![0usize; m + 1]; n + 1];
    let mut skipped = vec![vec![false; m + 1]; n + 1];
    cost[0][0] = 0;
    for i in 0..=n {
        for j in 0..=m {
            let c = cost[i][j];
            if c == u32::MAX {
                continue;
            }
            let mut go = |ni: usize, nj: usize, add: u32, skip: bool| {
                if c + add < cost[ni][nj] {
                    (cost[ni][nj], took[ni][nj], skipped[ni][nj]) = (c + add, nj - j, skip)
                }
            };
            if j < m {
                go(i, j + 1, WRONG, true)
            }
            let Some(item) = items.get(i) else { continue };
            match item {
                Item::Kana(k) => {
                    if let Some(x) = read.get(j) {
                        let hit = x.is_some_and(|x| {
                            same(*k, x) || matches!((*k, x), ('は', 'わ') | ('へ', 'え'))
                        });
                        go(i + 1, j + 1, if hit { 0 } else { WRONG }, false);
                    }
                    go(
                        i + 1,
                        j,
                        if matches!(k, 'ー' | 'っ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ') {
                            1
                        } else {
                            WRONG
                        },
                        false,
                    );
                }
                Item::Other => {
                    let mut add = 0;
                    go(i + 1, j, 1, false);
                    for k in 1..=(m - j).min(16) {
                        add += u32::from(read[j + k - 1].is_some());
                        go(i + 1, j + k, add, false);
                    }
                }
                Item::Word(w) => {
                    go(i + 1, j, MISSING, false);
                    let han = words[*w].surface.chars().filter(|c| is_han(*c)).count();
                    let most = words[*w].surface.chars().count() - han + (han * 4).clamp(5, 12);
                    let mut r = String::new();
                    for k in 1..=(m - j).min(most) {
                        let Some(c) = read[j + k - 1] else { break };
                        r.push(c);
                        if let Some((v, _)) = value(*w, r.clone()) {
                            go(i + 1, j + k, v, false)
                        }
                    }
                }
            }
        }
    }
    // What each item got: from, to, cost.
    let mut got = vec![(0usize, 0usize, 0u32); n];
    // Sounds that belong to nothing, right before the item.
    let mut stray = vec![false; n + 1];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        let k = took[i][j];
        if skipped[i][j] {
            stray[i] = true;
            j -= 1;
            continue;
        }
        if i == 0 {
            break;
        }
        got[i - 1] = (j - k, j, cost[i][j] - cost[i - 1][j - k]);
        i -= 1;
        j -= k;
    }
    // Two words read as one across a space, 今 上 as きんじょう: a machine did not see the space.
    let mut joined = vec![false; n + 1];
    for k in 1..n {
        let (Item::Word(x), Item::Word(y)) = (&items[k - 1], &items[k]) else { continue };
        let (x, y, a, b) = (&words[*x], &words[*y], got[k - 1], got[k]);
        if y.start > x.start + x.len && a.2.max(b.2) > 0 {
            let r: String = read[a.0..b.1].iter().flatten().collect();
            if ja::dictionary(&format!("{}{}", x.surface, y.surface)).iter().any(|k| alike(k, &r)) {
                (joined[k - 1], joined[k]) = (true, true)
            }
        }
    }
    // Another line, or another version of it.
    let off =
        items.iter().zip(&got).filter(|(i, g)| matches!(i, Item::Kana(_)) && g.2 >= WRONG).count()
            + stray.iter().filter(|s| **s).count();
    if off * 4 > n {
        return Told::default();
    }
    let mut told = Told::default();
    for (item, g) in items.iter().zip(&got) {
        let Item::Word(w) = item else { continue };
        told.words += 1;
        // 今日 as いまひ: put together kanji by kanji, though everybody knows the word.
        told.odd += usize::from(
            g.2 >= UNKNOWN
                || g.2 == 2
                    && words[*w].surface.chars().filter(|c| is_han(*c)).count() > 1
                    && !known[*w].is_empty(),
        );
    }
    let firm = |i: Option<usize>| {
        i.is_none_or(|i| {
            got.get(i).is_none_or(|g| match items[i] {
                Item::Kana(_) => g.2 == 0,
                Item::Word(_) => g.2 <= 2,
                Item::Other => true,
            })
        })
    };
    let mut i = 0;
    while i < n {
        let Item::Word(w) = items[i] else {
            i += 1;
            continue;
        };
        let g = got[i];
        // Neighbours that both have unknown readings: only the whole is certain.
        let mut end = i + 1;
        while g.2 == UNKNOWN
            && end < n
            && got[end].2 == UNKNOWN
            && let (Item::Word(x), Item::Word(y)) = (&items[end], &items[end - 1])
            && words[*x].start == words[*y].start + words[*y].len
        {
            end += 1
        }
        // 能力 as ちから: it looks as if 力 were read and 能 left out.
        if end == i + 1
            && end < n
            && let Item::Word(x) = items[end]
            && let (a, b) = (&words[w], &words[x])
            && b.start == a.start + a.len
            && (g.2 == MISSING) != (got[end].2 == MISSING)
            && g.2.min(got[end].2) <= 2
            && [a, b].iter().all(|w| w.surface.chars().all(is_han))
            && !joined[i]
            && !joined[end]
            && firm(i.checked_sub(1))
            && firm((end + 1 < n).then_some(end + 1))
            && !stray[i..=end + 1].iter().any(|s| *s)
        {
            let kana: String = read[g.0..got[end].1].iter().flatten().collect();
            if kana != a.reading && kana != b.reading {
                told.said.push((a.start, a.len + b.len, kana));
                i = end + 1;
                continue;
            }
        }
        let sure = !joined[i]
            && g.2 < MISSING
            && got[i..end].iter().all(|g| g.2 < MISSING)
            && firm(i.checked_sub(1))
            && firm((end < n).then_some(end))
            && !stray[i..=end].iter().any(|s| *s);
        if sure {
            let last = match items[end - 1] {
                Item::Word(x) => &words[x],
                _ => &words[w],
            };
            let text = || read[g.0..got[end - 1].1].iter().flatten().collect::<String>();
            let kana = if g.2 == 0 {
                words[w].reading.clone()
            } else if end == i + 1 {
                value(w, text()).map_or_else(text, |v| v.1)
            } else {
                text()
            };
            told.said.push((words[w].start, last.start + last.len - words[w].start, kana));
        }
        i = end;
    }
    told
}

/// More words than this with odd readings, and the romaji were made by a machine that knows less
/// than the dictionary.
const ODD: f32 = 0.08;

fn key(text: &str) -> String {
    text.chars().filter(|c| !matches!(class(*c), Class::Space | Class::Punct)).collect()
}

/// Takes the readings that the sources give for these lines, best source first. Those written over
/// single words stay. Returns how many words changed.
pub fn read_from(lines: &mut [Line], lang: Lang, sources: &[RawLyrics]) -> usize {
    let by_hand = written(lines, lang, sources);
    let mut found: Vec<_> = told(lines, lang, sources)
        .into_iter()
        .flat_map(|l| l.words.into_iter().map(move |t| (l.line, t)))
        .filter(|(l, t)| {
            let (from, to) = (t.start, t.start + t.len);
            t.sure && !by_hand.iter().any(|h| h.0 == *l && h.1 < to && from < h.1 + h.2)
        })
        .map(|(l, t)| (l, t.start, t.len, t.kana))
        .collect();
    let now: Vec<_> = lines.iter().map(sounds_at).collect();
    found.extend(by_hand.into_iter().filter(|(l, a, n, k)| now[*l](*a, *n).as_ref() != Some(k)));
    crate::annotate::set_readings(lines, lang, &found);
    found.len()
}

/// The present reading of some characters of a line, if tokens begin and end there.
fn sounds_at(l: &Line) -> impl Fn(usize, usize) -> Option<String> + use<> {
    let kana = crate::sung::kana(l);
    let mut at = 0;
    let tokens: Vec<(usize, usize, Option<String>)> = l
        .tokens
        .iter()
        .zip(kana)
        .map(|(t, k)| {
            let from = at;
            at += t.text.chars().count();
            (from, from + t.text.trim_end().chars().count(), k)
        })
        .collect();
    move |start, len| {
        let from = tokens.iter().position(|t| t.0 == start)?;
        let to = tokens.iter().position(|t| t.1 == start + len)?;
        tokens.get(from..=to)?.iter().map(|t| t.2.as_deref()).collect()
    }
}

/// Readings that a source has written over the words: line, first character, length, hiragana. The
/// lyrics need not come from the same source. One that is there already goes before the others.
fn written(
    lines: &[Line],
    lang: Lang,
    sources: &[RawLyrics],
) -> Vec<(usize, usize, usize, String)> {
    let over = |l: &RawLine| {
        let mut out: Said =
            l.rubies.iter().map(|r| (r.start, r.len, to_hiragana(r.reading.trim()))).collect();
        let mut at = 0;
        for w in &l.words {
            let n = w.text.trim_end().chars().count();
            if let Some(r) = &w.ruby {
                out.push((at, n, to_hiragana(r.trim())))
            }
            at += w.text.chars().count();
        }
        out.retain(|r| r.1 > 0 && !r.2.is_empty() && r.2.chars().all(is_kana));
        out
    };
    let all: Vec<HashMap<String, (&str, Said)>> = sources
        .iter()
        .map(|s| {
            let lines = s.lines.iter().map(|l| (l, over(l))).filter(|l| !l.1.is_empty());
            lines.map(|(l, said)| (key(&l.text), (l.text.as_str(), said))).collect()
        })
        .collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
        if line_language(&text, lang) != Lang::Ja || !text.chars().any(is_han) {
            continue;
        }
        let (k, now) = (key(&text), sounds_at(l));
        let mut said: Vec<_> = all.iter().filter_map(|s| placed(s, &k, &text)).flatten().collect();
        said.sort_by_key(|(a, n, r)| now(*a, *n).as_ref() != Some(r));
        let mut taken: Said = Vec::new();
        for r in said {
            if !taken.iter().any(|t| t.0 < r.0 + r.1 && r.0 < t.0 + t.1) {
                taken.push(r)
            }
        }
        out.extend(taken.into_iter().map(|(a, n, r)| (i, a, n, r)))
    }
    out
}

/// What is known about the readings of these lines, as line, first character, length. If a person
/// wrote the romaji of a line, that covers its other words as well, except for those that the sources
/// do not agree on: where they leave something open, the dictionary is a better guess than one's
/// ears.
pub fn known(lines: &[Line], lang: Lang, sources: &[RawLyrics]) -> Vec<(usize, usize, usize)> {
    let mut out: Vec<_> =
        written(lines, lang, sources).into_iter().map(|(l, a, n, _)| (l, a, n)).collect();
    for l in told(lines, lang, sources) {
        if !l.by_hand {
            out.extend(l.words.iter().filter(|t| t.sure).map(|t| (l.line, t.start, t.len)));
            continue;
        }
        let mut open: Vec<_> =
            l.words.iter().filter(|t| !t.sure).map(|t| (t.start, t.start + t.len)).collect();
        open.sort_unstable();
        let mut at = 0;
        for (a, b) in open {
            if a > at {
                out.push((l.line, at, a - at))
            }
            at = at.max(b)
        }
        out.push((l.line, at, usize::MAX / 2))
    }
    out
}

/// Readings that the recording has to confirm: a machine wrote them, or the sources do not agree.
pub fn suggested(lines: &[Line], lang: Lang, sources: &[RawLyrics]) -> Vec<Suggestion> {
    told(lines, lang, sources)
        .into_iter()
        .flat_map(|l| l.words.into_iter().map(move |t| (l.line, t)))
        .filter(|(_, t)| !t.sure)
        .map(|(line, t)| Suggestion {
            line,
            start: t.start,
            len: t.len,
            kana: t.kana,
            most: t.most,
        })
        .collect()
}
/// See [`suggested`].
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub line: usize,
    /// Characters of the line.
    pub start: usize,
    pub len: usize,
    /// Hiragana.
    pub kana: String,
    /// Most sources say so.
    pub most: bool,
}

fn by_machine(o: LyricOrigin) -> bool {
    matches!(o, LyricOrigin::Kugou | LyricOrigin::Qq)
}
/// A reading of a whole word that does not come from the readings of its kanji, 静寂 as しじま: somebody
/// knew that.
fn nobodys_guess(surface: &str, kana: &str) -> bool {
    surface.chars().count() > 1
        && surface.chars().all(is_han)
        && !surface.contains('々')
        && !ja::plausible(surface, kana)
        && !ja::dictionary(surface).iter().any(|r| alike(r, kana))
}

type Said = Vec<(usize, usize, String)>;
/// The lines of a source without spaces, with what it says about them.
struct Source<'a> {
    origin: LyricOrigin,
    /// Reads many words in ways that no dictionary knows, so it only counts where it agrees with one.
    poor: bool,
    lines: HashMap<String, (&'a str, Said)>,
}
/// The same for one line.
struct Opinion {
    origin: LyricOrigin,
    poor: bool,
    said: Said,
}
impl Opinion {
    fn by_hand(&self) -> bool {
        !self.poor && !by_machine(self.origin)
    }
}
/// What the sources say about a line.
struct LineTold {
    line: usize,
    /// A person may have written the romaji of one of them.
    by_hand: bool,
    words: Vec<Tell>,
}
/// Another reading than the present one.
struct Tell {
    start: usize,
    len: usize,
    /// Hiragana.
    kana: String,
    /// To be believed without the recording.
    sure: bool,
    /// Most sources say so.
    most: bool,
}
fn told(lines: &[Line], lang: Lang, sources: &[RawLyrics]) -> Vec<LineTold> {
    let ours: Vec<(usize, String, String)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
            (line_language(&text, lang) == Lang::Ja && text.chars().any(is_han))
                .then(|| (i, key(&text), text))
        })
        .collect();
    if ours.is_empty() {
        return vec![];
    }
    let mut good = Vec::new();
    for s in sources {
        let mut seen = HashSet::new();
        let told: Vec<(&str, Told)> = s
            .lines
            .iter()
            .filter_map(|l| {
                let r = l.roman.as_deref().filter(|r| {
                    !r.trim().is_empty()
                        && l.text.chars().any(is_han)
                        && line_language(&l.text, lang) == Lang::Ja
                })?;
                seen.insert(key(&l.text))
                    .then(|| (l.text.as_str(), readings(&ja::analyze(&l.text), r)))
            })
            .collect();
        let (odd, words) = told.iter().fold((0, 0), |n, t| (n.0 + t.1.odd, n.1 + t.1.words));
        let poor = odd as f32 > (words as f32 * ODD).max(1.0);
        if poor {
            tracing::debug!(origin = ?s.origin, odd, words, "the romaji of this source are not to be trusted");
        }
        if words > 0 {
            let said = told.into_iter().filter(|t| !t.1.said.is_empty());
            let lines = said.map(|(text, t)| (key(text), (text, t.said))).collect();
            good.push((odd as f32 / words as f32, Source { origin: s.origin, poor, lines }))
        }
    }
    // People first, and the most careful one first.
    good.sort_by(|(a, x), (b, y)| {
        (x.poor, by_machine(x.origin)).cmp(&(y.poor, by_machine(y.origin))).then(a.total_cmp(b))
    });
    ours.iter()
        .filter_map(|(line, k, text)| {
            let all: Vec<Opinion> = good
                .iter()
                .filter_map(|(_, s)| {
                    let said = placed(&s.lines, k, text)?;
                    Some(Opinion { origin: s.origin, poor: s.poor, said })
                })
                .collect();
            if all.is_empty() {
                return None;
            }
            let by_hand = all.iter().any(Opinion::by_hand);
            Some(LineTold { line: *line, by_hand, words: agreed(text, all) })
        })
        .collect()
}

/// What one source says about this line, in its characters.
fn placed(said: &HashMap<String, (&str, Said)>, k: &str, text: &str) -> Option<Said> {
    // Long lines may have been cut in two.
    let (whole, words) = said.get(k).or_else(|| {
        said.iter()
            .filter(|(s, _)| k.chars().count() >= 4 && s.contains(k))
            .min_by_key(|x| x.0)
            .map(|x| x.1)
    })?;
    let sound = |s: &str| {
        s.chars()
            .enumerate()
            .filter(|(_, c)| !matches!(class(*c), Class::Space | Class::Punct))
            .map(|x| x.0)
            .collect::<Vec<_>>()
    };
    let all = key(whole);
    let from = all.find(k).map(|b| all[..b].chars().count())?;
    // Characters of the source's line and where they are in ours.
    let place: HashMap<usize, usize> =
        sound(whole).into_iter().skip(from).zip(sound(text)).collect();
    let words = words.iter().filter_map(|(at, n, r)| {
        let (a, b) = (*place.get(at)?, *place.get(&(at + n - 1))?);
        (b + 1 - a == *n).then(|| (a, *n, r.clone()))
    });
    Some(words.collect())
}

/// Puts the sources together, best first. Romaji of the same song differ, as a machine wrote many of
/// them for people too: a reading is certain if nobody contradicts it, or if no machine knows it.
fn agreed(text: &str, mut all: Vec<Opinion>) -> Vec<Tell> {
    let words = ja::analyze(text);
    let part = |a: usize, n: usize| text.chars().skip(a).take(n).collect::<String>();
    // What the dictionary has for these characters. Sources may have written the line otherwise.
    let usual = |a: usize, n: usize, kana: &str| {
        let own: Vec<_> = words.iter().filter(|w| w.start < a + n && a < w.start + w.len).collect();
        own.first().is_some_and(|w| w.start == a)
            && own.last().is_some_and(|w| w.start + w.len == a + n)
            && alike(&own.iter().map(|w| w.reading.as_str()).collect::<String>(), kana)
    };
    let same = |a: &str, b: &str| alike(a, b) || alike(b, a);
    // 能力 as ちから has been taken apart like the words of the dictionary.
    for o in &mut all {
        let mut out: Said = Vec::new();
        for (a, n, k) in o.said.drain(..) {
            if let Some(l) = out.last_mut()
                && l.0 + l.1 == a
                && !usual(l.0, l.1, &l.2)
                && !usual(a, n, &k)
                && nobodys_guess(&part(l.0, l.1 + n), &format!("{}{k}", l.2))
            {
                l.1 += n;
                l.2.push_str(&k)
            } else {
                out.push((a, n, k))
            }
        }
        if o.poor {
            out.retain(|(a, n, k)| usual(*a, *n, k))
        }
        o.said = out
    }
    let mut out: Vec<Tell> = Vec::new();
    for (start, len, kana) in all.iter().flat_map(|o| &o.said) {
        if usual(*start, *len, kana)
            || out.iter().any(|t| (t.start, t.len) == (*start, *len) && same(&t.kana, kana))
        {
            continue;
        }
        // Who says this, who something else.
        let (mut yes, mut no) = (HashSet::new(), HashSet::new());
        let (mut person, mut denied, mut misheard) = (false, false, false);
        for o in &all {
            for (a, n, k) in o.said.iter().filter(|s| s.0 < start + len && *start < s.0 + s.1) {
                if (a, n) == (start, len) && same(k, kana) {
                    yes.insert(o.origin);
                    person |= o.by_hand();
                    continue;
                }
                no.insert(o.origin);
                denied |= o.by_hand() && usual(*a, *n, k);
                misheard |= (a, n) == (start, len) && ja::rough(k) == ja::rough(kana);
            }
        }
        // 桜 as ざくら: nobody makes that up, not even a machine.
        let own: String = words
            .iter()
            .filter(|w| w.start >= *start && w.start + w.len <= start + len)
            .map(|w| w.reading.as_str())
            .collect();
        let voiced = own != *kana
            && own.chars().count() == kana.chars().count()
            && ja::rough(&own) == ja::rough(kana)
            // Not after a word that is read wrongly: 頬染め as きょうぞめ.
            && !all.iter().flat_map(|o| &o.said).any(|(a, n, k)| a + n == *start && !usual(*a, *n, k));
        let sure = !misheard && nobodys_guess(&part(*start, *len), kana)
            || (person || voiced) && no.is_empty();
        // A machine against a person and the dictionary.
        if !sure && !person && denied {
            continue;
        }
        let most = yes.len() > 1 && yes.len() > no.len();
        out.push(Tell { start: *start, len: *len, kana: kana.clone(), sure, most })
    }
    // The first of several certain ones, and nothing else beside it.
    let mut certain: Vec<(usize, usize)> = Vec::new();
    let free = |c: &[(usize, usize)], t: &Tell| {
        !c.iter().any(|c| c.0 < t.start + t.len && t.start < c.0 + c.1)
    };
    let (sure, open): (Vec<_>, Vec<_>) = out.into_iter().partition(|t| t.sure);
    let mut out = Vec::new();
    for t in sure {
        if free(&certain, &t) {
            certain.push((t.start, t.len));
            out.push(t)
        }
    }
    out.extend(open.into_iter().filter(|t| free(&certain, t)));
    out
}

/// Japanese lyrics that somebody typed with Chinese characters: 时间 for 時間. No dictionary can read
/// them.
pub fn mistyped(text: &str) -> bool {
    let (mut han, mut odd) = (0, 0);
    for c in text.chars().filter(|c| is_han(*c) && *c != '々') {
        han += 1;
        odd += usize::from(ja::kanji(c).is_empty());
    }
    odd >= 3 && odd * 50 >= han
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::annotate;

    fn read(text: &str, roman: &str) -> Vec<String> {
        let raw = RawLyrics {
            lines: vec![RawLine { roman: Some(roman.into()), ..RawLine::text(text) }],
            ..Default::default()
        };
        let mut l = raw.to_lines();
        annotate(&mut l, Lang::Ja, None);
        read_from(&mut l, Lang::Ja, &[raw]);
        l[0].tokens
            .iter()
            .filter(|t| t.ruby.is_some())
            .map(|t| format!("{}={}", t.text, t.ruby.clone().unwrap_or_default()))
            .collect()
    }

    #[test]
    fn sounds_of_every_spelling() {
        let s = |r: &str| sounds(r).into_iter().map(|c| c.unwrap_or('?')).collect::<String>();
        assert_eq!(s("ki t to a no ne"), "きっとあのね");
        assert_eq!(s("kitto matcha zasshi"), "きっとまっちゃざっし");
        assert_eq!(s("toli no wuta"), "とりのうた");
        assert_eq!(s("shi n ji te ru Hello o"), "しんじてる?お");
        assert_eq!(s("sampo jya nai"), "さんぽじゃない");
    }

    #[test]
    fn the_source_knows_how_it_is_sung() {
        // Invented lines.
        assert_eq!(read("静寂の中で", "shi ji ma no na ka de"), ["静寂=しじま", "中=なか"]);
        assert_eq!(read("その人は笑う", "so no hi to wa wa ra u"), ["人=ひと", "笑=わら"]);
        assert_eq!(
            read("星を失い歩く", "ho shi o u shi na i a ru ku"),
            ["星=ほし", "失=うしな", "歩=ある"]
        );
        assert_eq!(read("明日を待つ", "a su o ma tsu"), ["明日=あす", "待=ま"]);
        assert_eq!(read("Blue 空へ", "Blue so ra e"), ["空=そら"]);
        assert_eq!(
            read("この能力が光る", "ko no chi ka ra ga hi ka ru"),
            ["能力=ちから", "光=ひか"]
        );
        assert_eq!(read("我を呼ぶ", "wa re wo yo bu"), ["我=われ", "呼=よ"]);
        // Long vowels that are left out are no other reading.
        assert_eq!(
            read("少女の状況", "syo jyo no jyo kyo"),
            ["少=しょう", "女=じょ", "状=じょう", "況=きょう"]
        );
    }

    #[test]
    fn romaji_by_a_machine_are_not_used() {
        let l = |t: &str, r: &str| RawLine { roman: Some(r.into()), ..RawLine::text(t) };
        let raw = RawLyrics {
            lines: vec![
                l("今日の空", "i ma hi no so ra"),
                l("明日の人", "me i hi no ni n"),
                l("大人の声", "da i hi to no ko e"),
            ],
            ..Default::default()
        };
        let mut now = raw.to_lines();
        annotate(&mut now, Lang::Ja, None);
        assert_eq!(
            (
                read_from(&mut now, Lang::Ja, std::slice::from_ref(&raw)),
                known(&now, Lang::Ja, &[raw]).len()
            ),
            (0, 0)
        );
    }

    #[test]
    fn a_site_that_reads_by_machine_only_suggests() {
        let of = |origin, text: &str, roman: &str| RawLyrics {
            origin,
            lines: vec![RawLine { roman: Some(roman.into()), ..RawLine::text(text) }],
            ..Default::default()
        };
        let kana = |raws: &[RawLyrics]| {
            let mut l = raws[0].to_lines();
            annotate(&mut l, Lang::Ja, None);
            let told: Vec<_> = suggested(&l, Lang::Ja, raws)
                .into_iter()
                .map(|s| (s.start, s.len, s.kana))
                .collect();
            read_from(&mut l, Lang::Ja, raws);
            let read: Vec<_> = l[0].tokens.iter().filter_map(|t| t.ruby.clone()).collect();
            (read.join(" "), told)
        };
        let (text, roman) = ("静かな宴の水", "shi zu ka na e n no mi zu");
        let machine = of(LyricOrigin::Kugou, text, roman);
        assert_eq!(
            kana(std::slice::from_ref(&machine)),
            ("しず うたげ みず".into(), vec![(3, 1, "えん".into())])
        );
        // Nobody takes さだめ from a table.
        let known = of(LyricOrigin::Kugou, "運命の水", "sa da me no mi zu");
        assert_eq!(kana(&[known]), ("さだめ みず".into(), vec![]));
        let voiced = of(LyricOrigin::Kugou, "白い桜の水", "shi ro i za ku ra no mi zu");
        assert_eq!(kana(&[voiced]), ("しろ ざくら みず".into(), vec![]));
        // A person overrules it.
        let person = of(LyricOrigin::Netease, text, "shi zu ka na u ta ge no mi zu");
        assert_eq!(kana(&[machine, person]), ("しず うたげ みず".into(), vec![]));
    }

    #[test]
    fn readings_over_the_words_of_any_source_count() {
        let mut other =
            RawLyrics { lines: vec![RawLine::text("古い宴の夢")], ..Default::default() };
        other.lines[0].rubies =
            vec![crate::types::RubySpan { start: 2, len: 1, reading: "えん".into() }];
        let ours =
            RawLyrics { lines: vec![RawLine::text("古い宴の夢")], ..Default::default() };
        let mut l = ours.to_lines();
        annotate(&mut l, Lang::Ja, None);
        assert_eq!(read_from(&mut l, Lang::Ja, &[ours.clone(), other.clone()]), 1);
        assert_eq!(l[0].tokens[2].ruby.as_deref(), Some("えん"));
        assert_eq!(known(&l, Lang::Ja, &[ours, other]), [(0, 2, 1)]);
    }

    #[test]
    fn sources_that_do_not_agree_leave_it_to_the_recording() {
        let of = |origin, roman: &str| RawLyrics {
            origin,
            lines: vec![RawLine { roman: Some(roman.into()), ..RawLine::text("宴の水を") }],
            ..Default::default()
        };
        let (a, b, c) = (
            of(LyricOrigin::Netease, "e n no mi zu wo"),
            of(LyricOrigin::Amll, "u ta ge no mi zu wo"),
            of(LyricOrigin::Qq, "e n no mi zu wo"),
        );
        let ask = |raws: &[RawLyrics]| {
            let mut l = raws[0].to_lines();
            annotate(&mut l, Lang::Ja, None);
            let s: Vec<_> =
                suggested(&l, Lang::Ja, raws).into_iter().map(|s| (s.kana, s.most)).collect();
            let open = !known(&l, Lang::Ja, raws).iter().any(|k| k.1 == 0);
            (read_from(&mut l, Lang::Ja, raws), s, open)
        };
        assert_eq!(ask(std::slice::from_ref(&a)), (1, vec![], false));
        assert_eq!(ask(&[a.clone(), b.clone()]), (0, vec![("えん".into(), false)], true));
        assert_eq!(ask(&[a, b, c]), (0, vec![("えん".into(), true)], true));
    }

    #[test]
    fn chinese_characters_in_japanese() {
        assert!(mistyped("时间が过ぎて梦を见る 远い门"));
        assert!(!mistyped("時間が過ぎて夢を見る 遠い門 櫻ノ詩 代々 頬"));
    }

    #[test]
    fn romaji_of_something_else_changes_nothing() {
        let alone = read("星を見上げて", "");
        assert_eq!(read("星を見上げて", "ka ta ka na ba ka ri no u ta de su"), alone);
        assert_eq!(read("星を見上げて", "hoshi o miagete"), alone);
    }

    #[test]
    fn romaji_that_overlook_a_space_change_nothing() {
        assert_eq!(
            read("今 上を向くの", "ki n jo u wo mu ku no"),
            ["今 =いま", "上=うえ", "向=む"]
        );
        assert_eq!(read("今 上を向くの", "i ma u e wo mu ku no"), ["今 =いま", "上=うえ", "向=む"]);
    }

    #[test]
    fn a_line_that_was_cut_keeps_its_readings() {
        let raw = RawLyrics {
            lines: vec![RawLine {
                roman: Some("shi zu ka na yo ru ni hi to ri".into()),
                ..RawLine::text("静かな夜に 一人")
            }],
            ..Default::default()
        };
        let half = RawLyrics {
            lines: vec![RawLine::text("静かな夜に"), RawLine::text("一人")],
            ..Default::default()
        };
        let mut l = half.to_lines();
        annotate(&mut l, Lang::Ja, None);
        read_from(&mut l, Lang::Ja, &[half, raw]);
        assert_eq!(
            l[0].tokens.iter().filter_map(|t| t.ruby.as_deref()).collect::<Vec<_>>(),
            ["しず", "よる"]
        );
    }
}
