//! Many sources deliver a line of romaji with every Japanese line. Whoever wrote it, or the site's
//! own table for the song, knows better than a dictionary how a word is sung: 静寂 is しじま there, not
//! せいじゃく. The kana of the line are the landmarks between which each word finds its part.

use crate::{
    readings::ja::{self, Word},
    sung::given,
    text::{Class, class, is_han, is_kana, line_language, to_hiragana},
    types::RawLyrics,
};
use kara_core::{Lang, Line};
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
    /// Kanji words with what they say about them: first character, length, and hiragana if it is
    /// not the reading here.
    said: Vec<(usize, usize, Option<String>)>,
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
            let kana = (g.2 > 0).then(|| {
                if end == i + 1 { value(w, text()).map_or_else(text, |v| v.1) } else { text() }
            });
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
    let own: HashSet<(usize, usize)> = sources
        .iter()
        .flat_map(|s| given(s, lines))
        .flat_map(|(l, a, n)| (a..a + n).map(move |c| (l, c)))
        .collect();
    let found: Vec<_> = told(lines, lang, sources)
        .into_iter()
        .filter(|(l, a, n, _)| !(*a..a + n).any(|c| own.contains(&(*l, c))))
        .filter_map(|(l, a, n, r)| Some((l, a, n, r?)))
        .collect();
    crate::annotate::set_readings(lines, lang, &found);
    found.len()
}

/// Lines whose readings a source tells, as line, first character, length. That covers its other
/// words as well: where the romaji leave something open, the dictionary is a better guess than
/// one's ears.
pub fn known(lines: &[Line], lang: Lang, sources: &[RawLyrics]) -> Vec<(usize, usize, usize)> {
    let mut l: Vec<usize> = told(lines, lang, sources).into_iter().map(|t| t.0).collect();
    l.dedup();
    l.into_iter().map(|l| (l, 0, usize::MAX / 2)).collect()
}

type Said = Vec<(usize, usize, Option<String>)>;
fn told(
    lines: &[Line],
    lang: Lang,
    sources: &[RawLyrics],
) -> Vec<(usize, usize, usize, Option<String>)> {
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
        if odd as f32 > (words as f32 * ODD).max(1.0) {
            tracing::debug!(origin = ?s.origin, odd, words, "the romaji of this source are not to be trusted");
            continue;
        }
        if words > 0 {
            good.push((odd as f32 / words as f32, told))
        }
    }
    // The most careful one first.
    good.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut said: HashMap<String, (&str, Said)> = HashMap::new();
    for (text, t) in good.into_iter().flat_map(|g| g.1) {
        if !t.said.is_empty() {
            said.entry(key(text)).or_insert((text, t.said));
        }
    }
    let mut out = Vec::new();
    for (i, k, text) in &ours {
        // Long lines may have been cut in two.
        let Some((whole, words)) = said.get(k).or_else(|| {
            said.iter()
                .filter(|(s, _)| k.chars().count() >= 4 && s.contains(k))
                .min_by_key(|x| x.0)
                .map(|x| x.1)
        }) else {
            continue;
        };
        let sound = |s: &str| {
            s.chars()
                .enumerate()
                .filter(|(_, c)| !matches!(class(*c), Class::Space | Class::Punct))
                .map(|x| x.0)
                .collect::<Vec<_>>()
        };
        let all = key(whole);
        let Some(from) = all.find(k).map(|b| all[..b].chars().count()) else { continue };
        // Characters of the source's line and where they are in ours.
        let place: HashMap<usize, usize> =
            sound(whole).into_iter().skip(from).zip(sound(text)).collect();
        for (at, n, r) in words {
            let (Some(a), Some(b)) = (place.get(at), place.get(&(at + n - 1))) else { continue };
            if b + 1 - a == *n {
                out.push((*i, *a, *n, r.clone()))
            }
        }
    }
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
    use crate::{annotate::annotate, types::RawLine};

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
