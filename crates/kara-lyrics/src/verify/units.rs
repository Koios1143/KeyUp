//! Text → comparable sound units, so that homophones and script variants count as equal.

use super::Cancel;
use crate::{
    formats::limits::cut,
    readings::{en, ja, ko, yue, zh},
    text::{
        ChineseScript, Class, class, convert_aligned, is_word_joiner, strip_diacritic, to_hiragana,
    },
    types::{HeardSegment, RawLyrics},
};
use kara_core::Lang;
use std::collections::HashMap;

/// One sung unit without its tone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    /// Chinese syllable: initial and final.
    Syllable(String, String),
    /// One kana.
    Mora(char),
    /// Hangul syllable: initial, vowel, final.
    Hangul(u8, u8, u8),
    /// A word in an alphabetic script and its sound key.
    Word(String, String),
}

impl Key {
    /// 0–1; anything under 0.5 counts as different.
    pub(crate) fn similarity(&self, other: &Self) -> f32 {
        if self == other {
            return 1.0;
        }
        match (self, other) {
            (Self::Syllable(a, x), Self::Syllable(b, y)) => {
                let near_i = near(
                    a,
                    b,
                    &[
                        ("zh", "z"),
                        ("ch", "c"),
                        ("sh", "s"),
                        ("n", "l"),
                        ("f", "h"),
                        ("r", "l"),
                        ("ng", ""),
                        ("gw", "g"),
                        ("kw", "k"),
                        ("j", "zh"),
                        ("q", "ch"),
                        ("x", "sh"),
                    ],
                );
                let near_f = near(
                    x,
                    y,
                    &[
                        ("in", "ing"),
                        ("en", "eng"),
                        ("an", "ang"),
                        ("ian", "iang"),
                        ("uan", "uang"),
                        ("un", "ong"),
                        ("o", "uo"),
                        ("e", "uo"),
                        ("ie", "ve"),
                        ("ou", "uo"),
                        ("aa", "a"),
                        ("oi", "oei"),
                        ("m", "ng"),
                        ("aan", "aang"),
                        ("ik", "it"),
                        ("ak", "at"),
                        ("ok", "ot"),
                    ],
                );
                match (a == b, near_i, x == y, near_f) {
                    (true, _, _, true) => 0.8,
                    (_, true, true, _) => 0.75,
                    (_, true, _, true) => 0.55,
                    _ => 0.0,
                }
            }
            (Self::Mora(a), Self::Mora(b)) => {
                const VOICED: &str = "かがきぎくぐけげこごさざしじすずせぜそぞただちぢつづてでとどはばひびふぶへべほぼ";
                let i = |c: &char| VOICED.chars().position(|x| x == *c);
                match (i(a), i(b)) {
                    (Some(x), Some(y)) if x / 2 == y / 2 => 0.6,
                    _ => 0.0,
                }
            }
            (Self::Hangul(a, b, c), Self::Hangul(x, y, z)) => {
                // ㅐ/ㅔ, ㅙ/ㅚ/ㅞ sound the same today.
                let v = |m: u8| match m {
                    5 => 1,
                    7 => 3,
                    11 | 15 => 10,
                    m => m,
                };
                let s = if a == x { 0.35 } else { 0.0 }
                    + if v(*b) == v(*y) { 0.45 } else { 0.0 }
                    + if c == z { 0.2 } else { 0.0 };
                if s >= 0.6 { s } else { 0.0 }
            }
            (Self::Word(a, x), Self::Word(b, y)) => {
                if x == y && x.len() > 1 {
                    return 0.85;
                }
                // Too different in length to reach 0.7.
                if a.is_ascii()
                    && b.is_ascii()
                    && a.len().abs_diff(b.len()) * 10 > a.len().max(b.len()) * 3
                {
                    return 0.0;
                }
                let s = crate::text::similarity(a, b);
                if s >= 0.7 { s * 0.85 } else { 0.0 }
            }
            _ => 0.0,
        }
    }
}

fn near(a: &str, b: &str, pairs: &[(&str, &str)]) -> bool {
    pairs.iter().any(|(x, y)| (a == *x && b == *y) || (a == *y && b == *x))
}

/// A unit found in a text, covering chars `start..end`.
pub(crate) struct Found {
    pub key: Key,
    pub start: usize,
    pub end: usize,
}

/// Sound units of one line of text.
pub(crate) fn units(text: &str, lang: Lang) -> Vec<Found> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let main = crate::text::line_language(text, lang);
    if main == Lang::Ja {
        kana_units(text, &chars, &mut out);
        return out;
    }
    let han: Vec<Option<(String, String)>> = if main == Lang::Yue {
        yue::jyutping(&digits(&chars))
            .into_iter()
            .map(|r| {
                r.map(|r| {
                    let (i, f) = yue::split_syllable(&r);
                    (i.to_string(), f.to_string())
                })
            })
            .collect()
    } else {
        zh::pinyin(&digits(&chars))
            .into_iter()
            .map(|r| {
                r.map(|r| {
                    let t = zh::toneless(&r);
                    let (i, f) = zh::split_syllable(&t);
                    (i.to_string(), f)
                })
            })
            .collect()
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some((a, b)) = &han[i] {
            out.push(Found { key: Key::Syllable(a.clone(), b.clone()), start: i, end: i + 1 });
        } else if let Some((a, b, z)) = ko::jamo(c) {
            out.push(Found { key: Key::Hangul(a, b, z), start: i, end: i + 1 });
        } else if class(c) == Class::Kana {
            if let Some(m) = mora(to_hiragana(&c.to_string()).chars().next().unwrap_or(c)) {
                out.push(Found { key: Key::Mora(m), start: i, end: i + 1 });
            }
        } else if matches!(class(c), Class::Letter | Class::Digit) {
            i = word(&chars, i, &mut out);
            continue;
        }
        i += 1;
    }
    out
}

/// Digits next to Han characters are read out: `3天` = 三天.
fn digits(chars: &[char]) -> Vec<char> {
    let mut simp = convert_aligned(chars, ChineseScript::Simplified);
    // 著 stays 著 in Simplified text only for 著作; as a particle it is written 着.
    for c in &mut simp {
        if *c == '著' {
            *c = '着';
        }
    }
    let has_han = chars.iter().any(|&c| class(c) == Class::Han);
    simp.into_iter()
        .map(|c| {
            c.to_digit(10)
                .filter(|_| has_han)
                .and_then(|d| "零一二三四五六七八九".chars().nth(d as usize))
                .unwrap_or(c)
        })
        .collect()
}

fn word(chars: &[char], start: usize, out: &mut Vec<Found>) -> usize {
    let mut end = start;
    let mut s = String::new();
    while end < chars.len() {
        let c = chars[end];
        if matches!(class(c), Class::Letter | Class::Digit) {
            s.extend(strip_diacritic(c).to_lowercase());
        } else if !(is_word_joiner(c)
            && c != '-'
            && end + 1 < chars.len()
            && class(chars[end + 1]) == Class::Letter)
        {
            break;
        }
        end += 1;
    }
    // Sung spellings of the same word
    let s = match s.as_str() {
        "gonna" => "goingto".into(),
        "wanna" => "wantto".into(),
        "cause" | "cuz" | "coz" => "because".into(),
        "yeah" | "yea" | "yah" => "yeah".into(),
        "ooh" | "oooh" | "ohh" | "ohhh" | "o" => "oh".into(),
        _ if s.ends_with("in") && chars.get(end).is_some_and(|c| is_word_joiner(*c)) => {
            format!("{s}g")
        }
        _ => s,
    };
    let s = cut(&s, MAX_WORD).to_string();
    let k = en::sound_key(&s);
    out.push(Found { key: Key::Word(s, k), start, end });
    end
}

fn mora(c: char) -> Option<char> {
    Some(match c {
        'っ' | 'ー' | 'ゝ' | 'ゞ' => return None,
        'を' => 'お',
        'ぢ' => 'じ',
        'づ' => 'ず',
        'ゐ' => 'い',
        'ゑ' => 'え',
        c if crate::text::is_kana(c) => c,
        _ => return None,
    })
}

fn vowel(c: char) -> char {
    let rows = [
        "あかさたなはまやらわがざだばぱぁゃゎ",
        "いきしちにひみりぎじぢびぴぃ",
        "うくすつぬふむゆるぐずづぶぷぅゅゔ",
        "えけせてねへめれげぜでべぺぇ",
        "おこそとのほもよろをごぞどぼぽぉょ",
    ];
    rows.iter().position(|r| r.contains(c)).map_or('-', |i| ['a', 'i', 'u', 'e', 'o'][i])
}

fn kana_units(text: &str, chars: &[char], out: &mut Vec<Found>) {
    let mut last = '-';
    for w in ja::analyze(text) {
        if w.surface
            .chars()
            .all(|c| matches!(class(c), Class::Letter | Class::Digit | Class::Space | Class::Punct))
        {
            let mut i = w.start;
            while i < w.start + w.len {
                if matches!(class(chars[i]), Class::Letter | Class::Digit) {
                    // Extend past the token: IPADIC cuts "don't" into pieces.
                    let before = out.last().map_or(0, |f| f.end);
                    if i < before {
                        i += 1;
                        continue;
                    }
                    i = word(chars, i, out);
                } else {
                    i += 1;
                }
            }
            last = '-';
            continue;
        }
        let reading = if w.particle {
            w.reading.replace('は', "わ").replace('へ', "え")
        } else {
            w.reading.clone()
        };
        let mut at = w.start;
        let mut push = |r: &str, at: usize, n: usize| {
            let rc: Vec<char> = r.chars().collect();
            for (k, &c) in rc.iter().enumerate() {
                let Some(m) = mora(c) else { continue };
                // こう = こお, せい = せえ
                let v = vowel(m);
                if (m == 'う' && last == 'o')
                    || (m == 'い' && last == 'e')
                    || (m == 'お' && last == 'o')
                {
                    continue;
                }
                last = v;
                let a = at + k * n / rc.len();
                out.push(Found {
                    key: Key::Mora(m),
                    start: a,
                    end: (at + ((k + 1) * n).div_ceil(rc.len())).max(a + 1),
                });
            }
        };
        if w.particle {
            push(&reading, at, w.len);
            continue;
        }
        for (n, r) in ja::furigana(&w.surface, &reading) {
            let own: String;
            let r = match &r {
                Some(r) => r.as_str(),
                None => {
                    own = to_hiragana(
                        &chars[at..(at + n).min(chars.len())].iter().collect::<String>(),
                    );
                    own.as_str()
                }
            };
            push(r, at, n);
            at += n;
        }
    }
}

/// Raw lyric unit: which line, which chars, and where the source says it is sung.
#[derive(Debug, Clone)]
pub(crate) struct RawUnit {
    pub id: usize,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub time: Option<f32>,
    pub main: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct HeardUnit {
    pub id: usize,
    pub start_ms: u32,
    pub end_ms: u32,
    pub confidence: f32,
    pub text: String,
    pub seg: usize,
}

/// Different units the similarity table covers: 36 MB at most. A long song has under 1,500.
pub(crate) const MAX_TABLE: usize = 3000;
/// Letters of a word that are compared.
const MAX_WORD: usize = 32;

/// Interned keys with a precomputed similarity table. With too many different units there is
/// no table: only equal units and words that sound the same count as similar.
#[derive(Default)]
pub(crate) struct Lexicon {
    /// Per unit, a number shared by words that sound the same. Only filled without a table.
    sound: Vec<u32>,
    keys: Vec<Key>,
    index: HashMap<Key, usize>,
    pub count: Vec<u32>,
    sim: Vec<f32>,
}

impl Lexicon {
    fn id(&mut self, k: Key) -> usize {
        let next = self.keys.len();
        let id = *self.index.entry(k.clone()).or_insert(next);
        if id == next {
            self.keys.push(k);
            self.count.push(0);
        }
        self.count[id] += 1;
        id
    }
    fn finish(&mut self, cancel: &Cancel) {
        let n = self.keys.len();
        if n > MAX_TABLE {
            let mut ids: HashMap<&str, u32> = HashMap::new();
            self.sound = self
                .keys
                .iter()
                .map(|k| match k {
                    Key::Word(_, s) if s.len() > 1 => {
                        let next = ids.len() as u32 + 1;
                        *ids.entry(s).or_insert(next)
                    }
                    _ => 0,
                })
                .collect();
            return;
        }
        self.sim = vec![0.0; n * n];
        for i in 0..n {
            if cancel.hit() {
                return;
            }
            for j in i..n {
                let s = self.keys[i].similarity(&self.keys[j]);
                let s = if s >= 0.5 { s } else { 0.0 };
                self.sim[i * n + j] = s;
                self.sim[j * n + i] = s;
            }
        }
    }
    pub(crate) fn sim(&self, a: usize, b: usize) -> f32 {
        if self.sim.is_empty() {
            return match (a == b, self.sound[a] != 0 && self.sound[a] == self.sound[b]) {
                (true, _) => 1.0,
                (_, true) => 0.85,
                _ => 0.0,
            };
        }
        self.sim[a * self.keys.len() + b]
    }
    pub(crate) fn len(&self) -> usize {
        self.keys.len()
    }
}

/// Both sides as unit sequences over one lexicon.
pub(crate) fn prepare(
    raw: &RawLyrics,
    heard: &[HeardSegment],
    lang: Lang,
    cancel: &Cancel,
) -> (Vec<RawUnit>, Vec<HeardUnit>, Lexicon) {
    let mut lex = Lexicon::default();
    let mut r = Vec::new();
    for (li, l) in raw.lines.iter().enumerate() {
        let n = l.text.chars().count().max(1);
        let times: Option<Vec<f32>> = if l.words.is_empty() {
            l.start_ms.map(|s| {
                let e = l.end_ms.unwrap_or(s + 3000).max(s);
                (0..n).map(|c| s as f32 + (e - s) as f32 * c as f32 / n as f32).collect()
            })
        } else {
            let mut t = Vec::with_capacity(n);
            for w in &l.words {
                let k = w.text.chars().count();
                t.extend((0..k).map(|c| {
                    w.start_ms as f32
                        + w.end_ms.saturating_sub(w.start_ms) as f32 * c as f32 / k.max(1) as f32
                }));
            }
            Some(t)
        };
        for f in units(&l.text, lang) {
            r.push(RawUnit {
                id: lex.id(f.key),
                line: li,
                start: f.start,
                end: f.end,
                time: times.as_ref().and_then(|t| t.get(f.start).copied()),
                main: !l.background,
            });
        }
    }
    let mut h = Vec::new();
    for (si, s) in heard.iter().enumerate() {
        let (text, spans) = timeline(s);
        let chars: Vec<char> = text.chars().collect();
        for f in units(&text, lang) {
            let (a, b) = (&spans[f.start], &spans[(f.end - 1).min(spans.len() - 1)]);
            h.push(HeardUnit {
                id: lex.id(f.key),
                start_ms: a.0,
                end_ms: b.1.max(a.0),
                confidence: a.2.min(b.2),
                text: chars[f.start..f.end.min(chars.len())].iter().collect(),
                seg: si,
            });
        }
    }
    lex.finish(cancel);
    (r, h, lex)
}

/// Text of a segment with `(start, end, confidence)` for every char.
pub(crate) fn timeline(s: &HeardSegment) -> (String, Vec<(u32, u32, f32)>) {
    let mut chars: Vec<char> = s.text.chars().collect();
    let mut spans: Vec<Option<(u32, u32, f32)>> = vec![None; chars.len()];
    let mut at = 0;
    let mut placed = 0;
    for t in &s.tokens {
        let tc: Vec<char> = t.text.trim().trim_start_matches('▁').chars().collect();
        if tc.is_empty() {
            placed += 1;
            continue;
        }
        let Some(p) = (at..chars.len().saturating_sub(tc.len() - 1))
            .take(24)
            .find(|&p| chars[p..p + tc.len()] == tc[..])
        else {
            continue;
        };
        let d = t.end_ms.saturating_sub(t.start_ms);
        for (k, x) in spans[p..p + tc.len()].iter_mut().enumerate() {
            let n = tc.len() as u32;
            *x = Some((
                t.start_ms + d * k as u32 / n,
                t.start_ms + d * (k as u32 + 1) / n,
                t.confidence,
            ));
        }
        at = p + tc.len();
        placed += 1;
    }
    if !s.tokens.is_empty() && placed * 2 < s.tokens.len() {
        // Tokens do not spell the segment text: trust the tokens.
        chars.clear();
        spans.clear();
        for t in &s.tokens {
            let (a, b) = (chars.last().copied(), t.text.chars().next());
            if a.zip(b).is_some_and(|(a, b)| class(a) == Class::Letter && class(b) == Class::Letter)
            {
                chars.push(' ');
                spans.push(None);
            }
            let n = t.text.chars().count().max(1) as u32;
            let d = t.end_ms.saturating_sub(t.start_ms);
            for (k, c) in t.text.chars().enumerate() {
                chars.push(c);
                spans.push(Some((
                    t.start_ms + d * k as u32 / n,
                    t.start_ms + d * (k as u32 + 1) / n,
                    t.confidence,
                )));
            }
        }
    }
    // Interpolate chars no token covered.
    let n = chars.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    let mut prev = s.start_ms;
    let mean = if s.tokens.is_empty() {
        1.0
    } else {
        s.tokens.iter().map(|t| t.confidence).sum::<f32>() / s.tokens.len() as f32
    };
    while i < n {
        if let Some(x) = spans[i] {
            out.push(x);
            prev = x.1;
            i += 1;
            continue;
        }
        let e = (i..n).find(|&k| spans[k].is_some()).unwrap_or(n);
        let next =
            if e < n { spans[e].map_or(s.end_ms, |x| x.0) } else { s.end_ms.max(prev) }.max(prev);
        let k = (e - i) as u32;
        for x in 0..k {
            out.push((prev + (next - prev) * x / k, prev + (next - prev) * (x + 1) / k, mean));
        }
        prev = next;
        i = e;
    }
    (chars.into_iter().collect(), out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HeardToken;
    fn same(a: &str, b: &str, l: Lang) -> bool {
        let k = |s: &str| units(s, l).into_iter().map(|f| f.key).collect::<Vec<_>>();
        k(a) == k(b)
    }
    #[test]
    fn homophones_and_variants_are_equal() {
        assert!(same("後來的我們", "后来得我们", Lang::Zh));
        assert!(same("3天", "三天", Lang::Zh));
        assert!(same("夜空を見上げる", "ヨゾラをみあげる", Lang::Ja));
        assert!(same("僕は行こう", "ぼくわいこお", Lang::Ja));
        assert!(same("Don’t stop", "dont STOP", Lang::En));
        assert!(!same("天空", "大海", Lang::Zh));
    }
    #[test]
    fn token_times_reach_units() {
        let s = HeardSegment {
            start_ms: 0,
            end_ms: 2000,
            text: "hold on".into(),
            tokens: vec![
                HeardToken { text: "hold".into(), start_ms: 100, end_ms: 500, confidence: 0.9 },
                HeardToken { text: "on".into(), start_ms: 900, end_ms: 1500, confidence: 0.8 },
            ],
            lang: Lang::En,
        };
        let (_, h, _) = prepare(&RawLyrics::default(), &[s], Lang::En, &Cancel::default());
        assert_eq!(
            h.iter().map(|u| (u.start_ms, u.end_ms)).collect::<Vec<_>>(),
            [(100, 500), (900, 1500)]
        );
    }
}
