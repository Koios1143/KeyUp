//! Japanese: word readings (lindera + IPADIC), furigana per kanji, Hepburn romaji, and recognising
//! the special readings singers use (`運命` sung さだめ).

use super::PhraseTable;
use crate::{
    error::{LyricsError, Result},
    text::{Class, class, is_han, is_kana, is_small_kana, to_hiragana},
};
use lindera::{dictionary::load_dictionary, mode::Mode, segmenter::Segmenter};
use std::{borrow::Cow, sync::LazyLock};

static KANJI: LazyLock<PhraseTable> =
    LazyLock::new(|| PhraseTable::load(include_bytes!("../../data/ja.bin")));

static SEGMENTER: LazyLock<std::result::Result<Segmenter, String>> = LazyLock::new(|| {
    let uri = match std::env::var("KARAOKE_JA_DICT") {
        Ok(p) if !p.is_empty() => p,
        _ if cfg!(feature = "embed-ja") => "embedded://ipadic".to_string(),
        _ => return Err("built without `embed-ja` and KARAOKE_JA_DICT is not set".into()),
    };
    load_dictionary(&uri).map(|d| Segmenter::new(Mode::Normal, d, None)).map_err(|e| e.to_string())
});

/// Whether Japanese readings are available in this build.
pub fn available() -> Result<()> {
    SEGMENTER.as_ref().map(|_| ()).map_err(|e| LyricsError::Dictionary(e.clone()))
}

/// Readings songs often write one way and sing another. Used to trust a heard reading sooner.
const SPECIAL: &[(&str, &[&str])] = &[
    ("運命", &["さだめ"]),
    ("宇宙", &["そら"]),
    ("永遠", &["とわ"]),
    ("瞬間", &["とき"]),
    ("時代", &["とき"]),
    ("季節", &["とき"]),
    ("理由", &["わけ"]),
    ("本気", &["まじ"]),
    ("女", &["ひと"]),
    ("男", &["ひと"]),
    ("女性", &["ひと"]),
    ("他人", &["ひと"]),
    ("未来", &["あす", "あした", "さき"]),
    ("明日", &["あす", "あした"]),
    ("故郷", &["ふるさと"]),
    ("生命", &["いのち"]),
    ("身体", &["からだ"]),
    ("地球", &["ほし"]),
    ("惑星", &["ほし"]),
    ("真実", &["ほんとう", "まこと"]),
    ("現実", &["いま", "ここ"]),
    ("現在", &["いま"]),
    ("過去", &["きのう", "むかし"]),
    ("心臓", &["こころ", "はーと"]),
    ("精神", &["こころ"]),
    ("感情", &["こころ"]),
    ("空", &["そら", "から"]),
    ("天空", &["そら"]),
    ("夜", &["よ", "よる"]),
    ("私", &["わたし", "わたくし", "あたし"]),
    ("娘", &["こ"]),
    ("女の子", &["おんなのこ", "こ"]),
    ("人生", &["みち", "いのち"]),
    ("旅路", &["みち"]),
    ("人間", &["ひと"]),
    ("人類", &["ひと"]),
    ("聖夜", &["いぶ"]),
    ("楽園", &["ぱらだいす"]),
    ("秘密", &["ひみつ", "しーくれっと"]),
    ("場所", &["とこ", "ばしょ"]),
    ("自分", &["じぶん", "おのれ"]),
    ("昨日", &["きのう", "さくじつ"]),
    ("今日", &["きょう", "こんにち"]),
    ("一人", &["ひとり"]),
    ("独り", &["ひとり"]),
    ("二人", &["ふたり"]),
    ("大地", &["だいち", "つち"]),
    ("太陽", &["たいよう", "ひ"]),
    ("世界", &["せかい", "ほし"]),
    ("涙", &["なみだ"]),
    ("貴方", &["あなた"]),
    ("貴女", &["あなた"]),
    ("微笑み", &["ほほえみ", "えみ"]),
    ("良い", &["いい", "よい"]),
    ("行く", &["いく", "ゆく"]),
];

/// Words IPADIC reads in a way lyrics do not.
const FIX: &[(&str, &str)] = &[
    ("明日", "あした"),
    ("昨日", "きのう"),
    ("私", "わたし"),
    ("貴方", "あなた"),
    ("貴女", "あなた"),
    ("何処", "どこ"),
    ("何時", "いつ"),
    ("何故", "なぜ"),
    ("一人", "ひとり"),
    ("二人", "ふたり"),
    ("永久", "とわ"),
    ("今日", "きょう"),
    ("一手", "いって"),
    ("奴", "やつ"),
    ("君", "きみ"),
    ("数多", "あまた"),
    ("紅魔", "こうま"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Char range in the analysed text.
    pub start: usize,
    pub len: usize,
    /// In modern spelling, see [`modern`].
    pub surface: String,
    /// Hiragana. Equal to the surface when nothing better is known.
    pub reading: String,
    /// は/へ used as a particle.
    pub particle: bool,
    /// The dictionary knew this word.
    pub known: bool,
}

/// Morphological analysis with readings. Falls back to one word per run when the dictionary is
/// missing; check [`available`] to tell. A space ends a word: `今 上を` is not 今上.
pub fn analyze(text: &str) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut at = 0;
    for part in text.split_inclusive(char::is_whitespace) {
        let body = part.trim_end_matches(char::is_whitespace);
        if !body.is_empty() {
            words.extend(analyze_part(body).into_iter().map(|w| Word { start: w.start + at, ..w }));
        }
        at += part.chars().count();
    }
    words
}

fn analyze_part(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let text = &*plain_kana(text);
    let text = &*modern(text);
    let offsets: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
    let char_at = |byte: usize| offsets.partition_point(|&o| o < byte);
    let tokens = match SEGMENTER.as_ref() {
        Ok(s) => s.segment(Cow::Borrowed(text)).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    if tokens.is_empty() {
        return fallback(text);
    }
    for mut t in tokens {
        let surface = t.surface.to_string();
        let start = char_at(t.byte_start);
        // IPADIC reads 二人 as 二 + 人; put such pairs back together, but leave 十二人 alone.
        if !words.len().checked_sub(2).is_some_and(|i| a_numeral(words.get(i)))
            && let Some(p) = words.last_mut()
            && p.start + p.len == start
            && let Some((s, r)) = FIX
                .iter()
                .find(|(s, _)| s.strip_prefix(p.surface.as_str()) == Some(surface.as_str()))
        {
            p.surface = (*s).to_string();
            p.reading = (*r).to_string();
            p.len = s.chars().count();
            continue;
        }
        let d: Vec<String> = t.details().iter().map(|s| s.to_string()).collect();
        // はぁと is a word, whatever the dictionary makes of its first letter.
        let drawn =
            text[t.byte_end..].chars().next().is_some_and(|c| is_small_kana(c) || c == 'ー');
        let particle = !drawn
            && d.first().is_some_and(|p| p == "助詞")
            && matches!(surface.as_str(), "は" | "へ" | "には" | "とは" | "では" | "へは");
        let dict = d.get(7).filter(|r| r.as_str() != "*" && !r.is_empty()).map(|r| to_hiragana(r));
        let known = dict.is_some();
        let dict = match dict {
            Some(r) if is_suffix(&d) => {
                let before = words.last().filter(|p| p.start + p.len == start);
                Some(standing_alone(&surface, d.get(2), &r, before).unwrap_or(r))
            }
            r => r,
        };
        let fixed = FIX.iter().find(|(s, _)| *s == surface).map(|(_, r)| (*r).to_string());
        let all_kana = surface.chars().all(is_kana);
        let reading = if all_kana {
            to_hiragana(&surface)
        } else {
            fixed.or(dict).unwrap_or_else(|| guess_reading(&surface))
        };
        words.push(Word { start, len: surface.chars().count(), surface, reading, particle, known });
    }
    // 奔る: a kanji that the dictionary lacks, with its ending behind it.
    for i in 1..words.len() {
        let (a, b) = words.split_at_mut(i);
        let (Some(w), Some(next)) = (a.last_mut(), b[0].surface.chars().next()) else { continue };
        let mut cs = w.surface.chars();
        if !w.known
            && w.start + w.len == b[0].start
            && let (Some(c), None) = (cs.next(), cs.next())
            && is_han(c)
            && let Some(stem) = kanji(c).into_iter().find_map(|r| stem_before(r, next))
        {
            w.reading = stem
        }
    }
    for i in 1..words.len() {
        let (a, b) = words.split_at_mut(i);
        let (Some(w), Some(next)) = (a.last_mut(), b.first_mut()) else { continue };
        if w.start + w.len != next.start {
            continue;
        }
        if next.surface == "々" && w.len == 1 && w.surface.chars().all(is_han) {
            next.reading = again(&w.reading);
        }
        let more = a_numeral(a.len().checked_sub(2).map(|k| &a[k]));
        let w = &mut a[i - 1];
        if let Some((n, c)) = counted(w, next, more) {
            (w.reading, next.reading) = (n, c)
        }
        // 萌ゆ, 消ゆ: the old form of 萌える.
        if w.len == 1
            && next.surface.starts_with('ゆ')
            && let Some(stem) = entries(&format!("{}える", w.surface))
                .iter()
                .find_map(|e| e.0.strip_suffix("える").map(String::from))
        {
            w.reading = stem
        }
        // 世の随に: only ever sung like this.
        if w.surface == "随" && next.surface == "に" && i > 1 && words[i - 2].surface == "の" {
            words[i - 1].reading = "まにま".into()
        }
    }
    // 我 is わが only before a noun.
    for i in 1..words.len() {
        if words[i - 1].surface == "我"
            && words[i - 1].reading == "わが"
            && matches!(
                words[i].surface.as_str(),
                "を" | "は" | "に" | "も" | "と" | "へ" | "や" | "こそ"
            )
        {
            words[i - 1].reading = "われ".into();
        }
    }
    words
}

fn a_numeral(w: Option<&Word>) -> bool {
    w.is_some_and(|w| {
        w.surface.chars().all(|c| "一二三四五六七八九十百千万".contains(c) || c.is_numeric())
    })
}
/// The sound of 々 after a kanji that is read like this: 花々 はなばな, but 磊々 らいらい.
fn again(reading: &str) -> String {
    let mut cs = reading.chars();
    match cs.next().and_then(voiced) {
        Some((v, _)) if !chinese(reading) || reading == "ひ" => v.to_string() + cs.as_str(),
        _ => reading.to_string(),
    }
}
/// How a number and what it counts are read together: 一回 いっかい, 三本 さんぼん, 三日 みっか. `more`: digits
/// before it.
fn counted(number: &Word, what: &Word, more: bool) -> Option<(String, String)> {
    let one = |w: &Word| {
        let mut cs = w.surface.chars();
        cs.next().filter(|_| cs.next().is_none())
    };
    let (n, c) = (one(number)?, one(what)?);
    let usual = match n {
        '一' => "いち",
        '三' => "さん",
        '四' => "よん",
        '六' => "ろく",
        '八' => "はち",
        '十' => "じゅう",
        '百' => "ひゃく",
        '千' => "せん",
        '万' => "まん",
        '何' => "なん",
        '二' | '五' | '七' | '九' => number.reading.as_str(),
        _ => return None,
    };
    if number.reading != usual && !(n == '何' && number.reading == "なに") {
        return None;
    }
    let out = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    if c == '日' && !more {
        let (a, b) = match n {
            '二' => ("ふつ", "か"),
            '三' => ("みっ", "か"),
            '四' => ("よっ", "か"),
            '五' => ("いつ", "か"),
            '六' => ("むい", "か"),
            '七' => ("なの", "か"),
            '八' => ("よう", "か"),
            '九' => ("ここの", "か"),
            '十' => ("とお", "か"),
            _ => return None,
        };
        return out(a, b);
    }
    if n == '四' && "人年時".contains(c) {
        return out("よ", &what.reading);
    }
    let mut cs = what.reading.chars();
    let (first, rest) = (cs.next()?, cs.as_str());
    let short: String = usual.chars().take(usual.chars().count() - 1).chain(['っ']).collect();
    let (voice, half) = voiced(first)?;
    if let Some(half) = half {
        if !"本匹杯泊発票分歩拍遍編筆百".contains(c) {
            return None;
        }
        return match n {
            '一' | '六' | '八' | '十' | '百' => out(&short, &format!("{half}{rest}")),
            '三' | '千' | '万' | '何' if "本匹杯票百".contains(c) => {
                out(usual, &format!("{voice}{rest}"))
            }
            '三' | '千' | '万' | '何' => out(usual, &format!("{half}{rest}")),
            _ => None,
        };
    }
    let (k, s) = ("回階個曲巻軒機件句".contains(c), "歳才冊着通点頭体足週章周千".contains(c));
    match (n, c) {
        ('三' | '何', '階' | '千' | '軒') => out(usual, &format!("{voice}{rest}")),
        ('一' | '八' | '十', _) if k || s => out(&short, &what.reading),
        ('六' | '百', _) if k => out(&short, &what.reading),
        _ => None,
    }
}
fn is_suffix(details: &[String]) -> bool {
    details.first().is_some_and(|d| d == "名詞") && details.get(1).is_some_and(|d| d == "接尾")
}
/// The dictionary likes to take a single kanji for the end of a compound: 水 as すい in 炭酸水, 心 as
/// しん. Without a compound before it, or behind one kanji that is read in the Japanese way (夢水),
/// it is a word of its own.
fn standing_alone(
    surface: &str,
    kind: Option<&String>,
    reading: &str,
    before: Option<&Word>,
) -> Option<String> {
    let mut cs = surface.chars();
    let (Some(c), None) = (cs.next(), cs.next()) else { return None };
    let general = match kind.map(String::as_str) {
        Some("一般") => true,
        Some("人名") => false,
        _ => return None,
    };
    if !is_han(c) {
        return None;
    }
    let mut t = SEGMENTER.as_ref().ok()?.segment(Cow::Borrowed(surface)).ok()?;
    let d = t.first_mut()?.details();
    if d.first() != Some(&"名詞") || matches!(d.get(1), Some(&"接尾" | &"固有名詞")) {
        return None;
    }
    let own = to_hiragana(d.get(7).filter(|r| **r != "*")?);
    let free = match before {
        Some(p) if p.surface.chars().next_back().is_some_and(is_han) => {
            general
                && p.len == 1
                && !chinese(&p.reading)
                && chinese(reading)
                && !chinese(&own)
                && !"人的性化式用者家".contains(c)
        }
        _ => true,
    };
    (free && own != reading).then_some(own)
}
/// Whether this can be the Chinese reading of one kanji: かん, すい, しゅう, り, but not みず or ゆめ.
fn chinese(reading: &str) -> bool {
    let cs: Vec<char> = reading.chars().filter(|c| !is_small_kana(*c) || *c == 'っ').collect();
    match cs[..] {
        [_] => true,
        [_, b] => "いうくきつちんっ".contains(b),
        _ => false,
    }
}
/// The part of a verb or adjective before `next`, the first letter of its ending: はしる before れ is
/// はし.
fn stem_before(reading: &str, next: char) -> Option<String> {
    let mut cs: Vec<char> = reading.chars().collect();
    let row = match cs.pop()? {
        'う' => "わいうえおっ",
        'く' => "かきくけこいっ",
        'ぐ' => "がぎぐげごい",
        'す' => "さしすせそ",
        'つ' => "たちつてとっ",
        'ぬ' => "なにぬねのん",
        'ぶ' => "ばびぶべぼん",
        'む' => "まみむめもん",
        'る' => "らりるれろっ",
        'い' => "いかくけ",
        _ => return None,
    };
    (!cs.is_empty() && row.contains(next)).then(|| cs.into_iter().collect())
}

/// Every reading that the dictionary has for exactly this word, and whether it is a verb in う.
fn entries(surface: &str) -> Vec<(String, bool)> {
    let Ok(s) = SEGMENTER.as_ref() else { return Vec::new() };
    let mut out: Vec<(String, bool)> = Vec::new();
    for e in s.dictionary.prefix_dictionary.find_surface(surface) {
        let d = s.dictionary.word_details(e.word_id().id() as usize);
        let Some(r) = d.get(7).filter(|r| !r.is_empty() && **r != "*") else { continue };
        let e = (
            to_hiragana(r),
            d.first() == Some(&"動詞") && d.get(6).is_some_and(|b| b.ends_with('う')),
        );
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Readings of a word, the usual one not necessarily first.
pub(crate) fn dictionary(surface: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (r, _) in entries(surface) {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// Makes one word of these characters, with this reading.
pub(crate) fn read_as(words: &mut Vec<Word>, start: usize, len: usize, reading: &str) {
    let Some(i) = words.iter().position(|w| w.start == start) else { return };
    let Some(n) = words[i..].iter().position(|w| w.start + w.len == start + len) else { return };
    let surface = words[i..=i + n].iter().map(|w| w.surface.as_str()).collect();
    words.splice(
        i..=i + n,
        [Word { start, len, surface, reading: reading.to_string(), particle: false, known: true }],
    );
}

/// What singers make of a word against the dictionary, as far as that is known.
pub(crate) fn special(surface: &str) -> &'static [&'static str] {
    SPECIAL.iter().find(|(s, _)| *s == surface).map_or(&[], |x| x.1)
}

/// Some lyrics write everything but the kanji in katakana, 夜ニ紛レ, which no dictionary can cut into
/// words. Letter for letter.
fn plain_kana(text: &str) -> Cow<'_, str> {
    let cs: Vec<char> = text.chars().collect();
    let katakana = |c: char| ('ァ'..='ヶ').contains(&c);
    let ending = cs.windows(2).any(|w| is_han(w[0]) && katakana(w[1]));
    if !ending || cs.iter().any(|c| ('ぁ'..='ゖ').contains(c)) {
        return Cow::Borrowed(text);
    }
    let out = to_hiragana(text);
    if out.chars().count() == cs.len() { Cow::Owned(out) } else { Cow::Borrowed(text) }
}

/// Historical spelling as it is spoken: 舞ひ → 舞い, 恋ふ → 恋う, 思はず → 思わず. Only verbs, letter for letter.
pub(crate) fn modern(text: &str) -> Cow<'_, str> {
    let mut cs: Vec<char> = text.chars().collect();
    let old = |cs: &[char], i: usize| {
        i > 0 && is_han(cs[i - 1]) && matches!(cs[i], 'は' | 'ひ' | 'ふ' | 'へ')
    };
    if !(0..cs.len()).any(|i| old(&cs, i)) {
        return Cow::Borrowed(text);
    }
    // 花ひとひら, 舞ふたり: the letter belongs to the next word.
    let mut alone = vec![false; cs.len()];
    if let Ok(s) = SEGMENTER.as_ref() {
        let mut at = 0;
        for t in s.segment(Cow::Borrowed(text)).unwrap_or_default() {
            let n = t.surface.chars().count();
            // Spaces are no tokens.
            at = text[..t.byte_start].chars().count().max(at);
            if n == 1 && at < alone.len() {
                alone[at] = true;
            }
            at += n;
        }
    }
    let mut changed = false;
    for i in 1..cs.len() {
        if !old(&cs, i) {
            continue;
        }
        let next = cs.get(i + 1).copied().unwrap_or(' ');
        let to = match cs[i] {
            'ひ' if alone[i] => 'い',
            'ふ' if alone[i] => 'う',
            // Mostly particles.
            'は' if "ずぬれせむん".contains(next) => 'わ',
            'へ' if "るてたばどずぬら".contains(next) => 'え',
            _ => continue,
        };
        let run = (0..i).rev().take_while(|&k| is_han(cs[k])).count();
        let verb = |k: usize| {
            entries(&cs[i - k..i].iter().copied().chain([to]).collect::<String>())
                .iter()
                .any(|e| e.1)
        };
        if (1..=run).any(verb) {
            cs[i] = to;
            changed = true;
        }
    }
    if changed { Cow::Owned(cs.into_iter().collect()) } else { Cow::Borrowed(text) }
}

fn fallback(text: &str) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut last = None;
    for (i, c) in text.chars().enumerate() {
        let k = class(c);
        if last == Some(k) && k != Class::Punct {
            if let Some(w) = words.last_mut() {
                w.surface.push(c);
                w.len += 1;
            }
        } else {
            words.push(Word {
                start: i,
                len: 1,
                surface: c.to_string(),
                reading: String::new(),
                particle: false,
                known: false,
            });
        }
        last = Some(k);
    }
    for w in &mut words {
        w.reading = guess_reading(&w.surface);
    }
    words
}

/// Per-kanji guess for words the dictionary lacks (names, rare compounds): on'yomi for
/// compounds, kun'yomi for a kanji standing alone.
fn guess_reading(surface: &str) -> String {
    let chars: Vec<char> = surface.chars().collect();
    let run = chars.iter().filter(|c| is_han(**c)).count();
    let mut out = String::new();
    for &c in &chars {
        if is_han(c) {
            let r: Vec<_> = KANJI.char_readings(c).collect();
            let pick = if run > 1 {
                r.first()
            } else {
                r.iter().find(|x| x.chars().count() >= 2).or(r.first())
            };
            out.push_str(pick.copied().unwrap_or(""));
        } else {
            out.push_str(&to_hiragana(&c.to_string()));
        }
    }
    out
}

/// All readings of one kanji in the character table.
pub(crate) fn kanji(c: char) -> Vec<&'static str> {
    KANJI.char_readings(c).collect()
}

pub(crate) fn voiced(c: char) -> Option<(char, Option<char>)> {
    let i = "かきくけこさしすせそたちつてと".chars().position(|x| x == c);
    if let Some(i) = i {
        return "がぎぐげござじずぜぞだぢづでど".chars().nth(i).map(|v| (v, None));
    }
    let i = "はひふへほ".chars().position(|x| x == c)?;
    Some(("ばびぶべぼ".chars().nth(i)?, "ぱぴぷぺぽ".chars().nth(i)))
}

/// Forms one kanji's reading can take inside a compound.
pub(crate) fn variants(c: char, first: bool, last: bool) -> Vec<String> {
    let mut base: Vec<String> = Vec::new();
    for r in KANJI.char_readings(c) {
        base.push(r.to_string());
        let cs: Vec<char> = r.chars().collect();
        if cs.len() >= 2 {
            let end = cs[cs.len() - 1];
            // Stems of verbs and adjectives: もつ → も, かたる → かたり, ながい → なが
            // のう and がく are no verbs.
            let verb = !matches!(end, 'う' | 'く' | 'つ')
                || entries(&format!("{c}{end}")).iter().any(|e| e.0 == *r);
            if let Some(i) = "うくぐすつぬぶむる".chars().position(|x| x == end)
                && verb
            {
                let stem: String = cs[..cs.len() - 1].iter().collect();
                if let Some(ren) = "いきぎしちにびみり".chars().nth(i) {
                    base.push(format!("{stem}{ren}"));
                }
                base.push(stem.clone());
                if cs.len() >= 3 && end == 'る' {
                    base.push(cs[..cs.len() - 2].iter().collect());
                }
            } else if cs.len() >= 3 && matches!(end, 'い' | 'つ') {
                base.push(cs[..cs.len() - 1].iter().collect());
            }
        }
    }
    let mut out = base.clone();
    if !first {
        for r in &base {
            let mut cs: Vec<char> = r.chars().collect();
            if let Some((v, h)) = cs.first().and_then(|&c| voiced(c)) {
                cs[0] = v;
                out.push(cs.iter().collect());
                if let Some(h) = h {
                    cs[0] = h;
                    out.push(cs.iter().collect());
                }
            }
        }
    }
    if !last {
        for r in out.clone() {
            let cs: Vec<char> = r.chars().collect();
            if cs.len() >= 2 && matches!(cs[cs.len() - 1], 'つ' | 'く' | 'ち' | 'き') {
                out.push(cs[..cs.len() - 1].iter().chain(['っ'].iter()).collect());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Splits a kanji run's reading per kanji, or `None` when it cannot be split (今日 → きょう).
fn split_run(run: &[char], reading: &str) -> Option<Vec<String>> {
    fn go(run: &[char], i: usize, rest: &str, out: &mut Vec<String>) -> bool {
        if i == run.len() {
            return rest.is_empty();
        }
        if rest.is_empty() {
            return false;
        }
        let src = if run[i] == '々' && i > 0 { run[i - 1] } else { run[i] };
        let mut vs = variants(src, i == 0, i + 1 == run.len());
        // 頬 as ほほ
        vs.extend(dictionary(&src.to_string()));
        // Longest first keeps こう+えん from becoming こ+うえん.
        vs.sort_by_key(|v| std::cmp::Reverse(v.len()));
        for v in vs {
            if let Some(r) = rest.strip_prefix(v.as_str()) {
                out.push(v);
                if go(run, i + 1, r, out) {
                    return true;
                }
                out.pop();
            }
        }
        false
    }
    if run.len() == 1 {
        return Some(vec![reading.to_string()]);
    }
    let mut out = Vec::new();
    go(run, 0, reading, &mut out).then_some(out)
}

/// A piece of a word with its own reading: `(chars in surface, reading)`. The reading is
/// `None` for kana and symbols, which need no furigana.
pub type Piece = (usize, Option<String>);

/// Distributes a word's reading over its characters. `食べる/たべる` → 食(た) べ る, `今日/きょう` → 今日(きょう),
/// `未来/みらい` → 未(み) 来(らい).
pub fn furigana(surface: &str, reading: &str) -> Vec<Piece> {
    let chars: Vec<char> = surface.chars().collect();
    // Runs of kanji/digits (need a reading) and of kana (match themselves).
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let k = is_han(c);
        match runs.last_mut() {
            Some(r) if r.2 == k => r.1 = i + 1,
            _ => runs.push((i, i + 1, k)),
        }
    }
    if !runs.iter().any(|r| r.2) || reading.is_empty() {
        return vec![(1, None); chars.len()];
    }
    let read: Vec<char> = to_hiragana(reading).chars().collect();
    let kana: Vec<char> =
        chars.iter().map(|&c| to_hiragana(&c.to_string()).chars().next().unwrap_or(c)).collect();
    // Backtracking over how much reading each kanji run takes; prefers splits that
    // also work per kanji.
    fn go(
        runs: &[(usize, usize, bool)],
        kana: &[char],
        read: &[char],
        pos: usize,
        taken: &mut Vec<(usize, usize)>,
        best: &mut Option<(usize, Vec<(usize, usize)>)>,
        cost: usize,
    ) {
        let Some(&(s, e, k)) = runs.first() else {
            if pos == read.len() && best.as_ref().is_none_or(|b| cost < b.0) {
                *best = Some((cost, taken.clone()));
            }
            return;
        };
        if !k {
            if read.len() >= pos + (e - s)
                && kana[s..e].iter().zip(&read[pos..]).all(|(a, b)| a == b)
            {
                go(&runs[1..], kana, read, pos + (e - s), taken, best, cost);
            }
            return;
        }
        for end in pos + 1..=read.len() {
            let r: String = read[pos..end].iter().collect();
            let run = &kana[s..e];
            let ok = if e - s == 1 {
                variants(run[0], s == 0, false).contains(&r)
            } else {
                split_run(run, &r).is_some()
            };
            taken.push((pos, end));
            go(&runs[1..], kana, read, end, taken, best, cost + if ok { 0 } else { 1 });
            taken.pop();
        }
    }
    let mut best = None;
    go(&runs, &kana, &read, 0, &mut Vec::new(), &mut best, 0);
    let Some((_, spans)) = best else {
        // Reading and spelling disagree; show the reading over the whole word.
        return vec![(chars.len(), Some(reading.to_string()))];
    };
    let mut spans = spans.into_iter();
    let mut out = Vec::new();
    for (s, e, k) in runs {
        if !k {
            out.extend(std::iter::repeat_n((1, None), e - s));
            continue;
        }
        let Some((a, b)) = spans.next() else { continue };
        let r: String = read[a..b].iter().collect();
        match split_run(&kana[s..e], &r) {
            Some(parts) => out.extend(parts.into_iter().map(|p| (1, Some(p)))),
            None => out.push((e - s, Some(r))),
        }
    }
    out
}

/// Whether `reading` is a dictionary-plausible reading of `surface`, kanji by kanji.
pub(crate) fn plausible(surface: &str, reading: &str) -> bool {
    let p = furigana(surface, reading);
    let kanji = surface.chars().filter(|c| is_han(*c)).count();
    // A reading over more than the kanji does not end like the word is written (始まり is not はじまる).
    p.iter().filter(|x| x.1.is_some()).count() == kanji
        && p.iter().filter(|x| x.1.is_some()).map(|x| x.0).sum::<usize>() == kanji
        && (kanji > 1 || {
            let c = surface.chars().find(|c| is_han(*c));
            c.is_some_and(|c| {
                p.iter()
                    .find_map(|x| x.1.as_ref())
                    .is_some_and(|r| variants(c, true, false).contains(r))
            })
        })
}

/// Whether these kanji can be read like this, for all that the dictionary knows.
pub(crate) fn fits(surface: &str, reading: &str) -> bool {
    dictionary(surface).iter().any(|r| r == reading)
        || analyze(surface).iter().map(|w| w.reading.as_str()).collect::<String>() == reading
        || plausible(surface, reading)
        // 身体 as からだ with something behind it.
        || {
            let cs: Vec<char> = surface.chars().collect();
            (2..cs.len()).any(|k| {
                let word: String = cs[..k].iter().collect();
                dictionary(&word)
                    .iter()
                    .map(String::as_str)
                    .chain(special(&word).iter().copied())
                    .any(|r| reading.strip_prefix(r).is_some_and(|rest| !rest.is_empty()))
            })
        }
}

/// Hiragana of a whole text; unknown symbols and Latin letters are dropped.
pub fn to_kana(text: &str) -> String {
    analyze(text).iter().flat_map(|w| w.reading.chars()).filter(|c| is_kana(*c)).collect()
}

/// Without everything that is easily misheard: long vowels, small っ, and whether it is voiced.
pub(crate) fn rough(kana: &str) -> String {
    let mut out = String::new();
    for c in kana.chars() {
        let long = out.chars().next_back().is_some_and(|p| match c {
            'う' => "おこそとのほもよろうくすつぬふむゆるょゅ".contains(p),
            'い' => "えけせてねへめれい".contains(p),
            _ => false,
        });
        if long || matches!(c, 'ー' | 'っ') {
            continue;
        }
        let plain = "がぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽ"
            .chars()
            .position(|x| x == c)
            .and_then(|i| "かきくけこさしすせそたちつてとはひふへほはひふへほ".chars().nth(i));
        out.push(plain.unwrap_or(c));
    }
    out
}

/// Replaces dictionary readings by the one actually sung. `heard` is what the speech model
/// wrote for this line. A reading is replaced only when the words around it line up.
pub fn apply_heard(words: &mut [Word], heard: &str) {
    let hk: Vec<char> = to_kana(heard).chars().collect();
    if hk.is_empty() {
        return;
    }
    // Flat reading with owner word per char.
    let flat: Vec<(char, usize)> = words
        .iter()
        .enumerate()
        .flat_map(|(i, w)| w.reading.chars().filter(|c| is_kana(*c)).map(move |c| (c, i)))
        .collect();
    let (n, m) = (flat.len(), hk.len());
    if n == 0 {
        return;
    }
    let mut d = vec![vec![0u32; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i as u32;
    }
    for (j, x) in d[0].iter_mut().enumerate() {
        *x = j as u32;
    }
    for i in 1..=n {
        for j in 1..=m {
            let s = d[i - 1][j - 1] + u32::from(flat[i - 1].0 != hk[j - 1]) * 2;
            d[i][j] = s.min(d[i - 1][j] + 1).min(d[i][j - 1] + 1);
        }
    }
    let mut pair: Vec<Option<usize>> = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if flat[i - 1].0 == hk[j - 1] && d[i][j] == d[i - 1][j - 1] {
            pair[i - 1] = Some(j - 1);
            i -= 1;
            j -= 1;
        } else if d[i][j] == d[i - 1][j] + 1 {
            i -= 1;
        } else if d[i][j] == d[i][j - 1] + 1 {
            j -= 1;
        } else {
            i -= 1;
            j -= 1;
        }
    }
    for (wi, w) in words.iter_mut().enumerate() {
        if !w.surface.chars().any(is_han) {
            continue;
        }
        let Some(a) = flat.iter().position(|f| f.1 == wi) else { continue };
        let b = a + flat[a..].iter().take_while(|f| f.1 == wi).count();
        // Contiguously matched kana on each side; a line edge counts when the heard text ends there
        // too.
        let before = (0..a)
            .rev()
            .take_while(|&k| {
                pair[k].is_some()
                    && (k + 1 == a
                        || pair[k + 1].is_some_and(|x| pair[k] == Some(x.wrapping_sub(1))))
            })
            .count();
        let after = (b..n)
            .take_while(|&k| {
                pair[k].is_some() && (k == b || pair[k - 1].is_some_and(|x| pair[k] == Some(x + 1)))
            })
            .count();
        let from = if a == 0 { Some(0) } else { pair[a - 1].map(|x| x + 1) };
        let to = if b == n { Some(m) } else { pair[b] };
        let (Some(from), Some(to)) = (from, to) else { continue };
        if from >= to || to - from > 10 {
            continue;
        }
        let span: String = hk[from..to].iter().collect();
        if span == w.reading {
            continue;
        }
        let edge = |free: bool, count: usize, need: usize| free || count >= need;
        let anchored = |need: usize| {
            edge(a == 0, before, need) && edge(b == n, after, need) && before + after >= need
        };
        let special = SPECIAL
            .iter()
            .find(|(s, _)| {
                *s == w.surface
                    || (w.surface.starts_with(s)
                        && s.chars().count() + 1 >= w.surface.chars().count())
            })
            .map(|x| x.1);
        let known = special.is_some_and(|rs| rs.contains(&span.as_str()));
        // 校 as こ, 台 as たい: heard badly, not read differently.
        if !known && (w.reading.starts_with(&span) || rough(&w.reading) == rough(&span)) {
            continue;
        }
        if (known && anchored(1)) || (anchored(2) && plausible(&w.surface, &span)) {
            w.reading = span;
        }
    }
}

const ROMAJI: &[(&str, &str)] = &[
    ("きゃ", "kya"),
    ("きゅ", "kyu"),
    ("きょ", "kyo"),
    ("しゃ", "sha"),
    ("しゅ", "shu"),
    ("しょ", "sho"),
    ("しぇ", "she"),
    ("ちゃ", "cha"),
    ("ちゅ", "chu"),
    ("ちょ", "cho"),
    ("ちぇ", "che"),
    ("にゃ", "nya"),
    ("にゅ", "nyu"),
    ("にょ", "nyo"),
    ("ひゃ", "hya"),
    ("ひゅ", "hyu"),
    ("ひょ", "hyo"),
    ("みゃ", "mya"),
    ("みゅ", "myu"),
    ("みょ", "myo"),
    ("りゃ", "rya"),
    ("りゅ", "ryu"),
    ("りょ", "ryo"),
    ("ぎゃ", "gya"),
    ("ぎゅ", "gyu"),
    ("ぎょ", "gyo"),
    ("じゃ", "ja"),
    ("じゅ", "ju"),
    ("じょ", "jo"),
    ("じぇ", "je"),
    ("ぢゃ", "ja"),
    ("ぢゅ", "ju"),
    ("ぢょ", "jo"),
    ("びゃ", "bya"),
    ("びゅ", "byu"),
    ("びょ", "byo"),
    ("ぴゃ", "pya"),
    ("ぴゅ", "pyu"),
    ("ぴょ", "pyo"),
    ("ふぁ", "fa"),
    ("ふぃ", "fi"),
    ("ふぇ", "fe"),
    ("ふぉ", "fo"),
    ("てぃ", "ti"),
    ("でぃ", "di"),
    ("とぅ", "tu"),
    ("どぅ", "du"),
    ("でゅ", "dyu"),
    ("うぃ", "wi"),
    ("うぇ", "we"),
    ("うぉ", "wo"),
    ("ゔぁ", "va"),
    ("ゔぃ", "vi"),
    ("ゔぇ", "ve"),
    ("ゔぉ", "vo"),
    ("つぁ", "tsa"),
    ("つぃ", "tsi"),
    ("つぇ", "tse"),
    ("つぉ", "tso"),
    ("あ", "a"),
    ("い", "i"),
    ("う", "u"),
    ("え", "e"),
    ("お", "o"),
    ("か", "ka"),
    ("き", "ki"),
    ("く", "ku"),
    ("け", "ke"),
    ("こ", "ko"),
    ("さ", "sa"),
    ("し", "shi"),
    ("す", "su"),
    ("せ", "se"),
    ("そ", "so"),
    ("た", "ta"),
    ("ち", "chi"),
    ("つ", "tsu"),
    ("て", "te"),
    ("と", "to"),
    ("な", "na"),
    ("に", "ni"),
    ("ぬ", "nu"),
    ("ね", "ne"),
    ("の", "no"),
    ("は", "ha"),
    ("ひ", "hi"),
    ("ふ", "fu"),
    ("へ", "he"),
    ("ほ", "ho"),
    ("ま", "ma"),
    ("み", "mi"),
    ("む", "mu"),
    ("め", "me"),
    ("も", "mo"),
    ("や", "ya"),
    ("ゆ", "yu"),
    ("よ", "yo"),
    ("ら", "ra"),
    ("り", "ri"),
    ("る", "ru"),
    ("れ", "re"),
    ("ろ", "ro"),
    ("わ", "wa"),
    ("ゐ", "i"),
    ("ゑ", "e"),
    ("を", "o"),
    ("ん", "n"),
    ("が", "ga"),
    ("ぎ", "gi"),
    ("ぐ", "gu"),
    ("げ", "ge"),
    ("ご", "go"),
    ("ざ", "za"),
    ("じ", "ji"),
    ("ず", "zu"),
    ("ぜ", "ze"),
    ("ぞ", "zo"),
    ("だ", "da"),
    ("ぢ", "ji"),
    ("づ", "zu"),
    ("で", "de"),
    ("ど", "do"),
    ("ば", "ba"),
    ("び", "bi"),
    ("ぶ", "bu"),
    ("べ", "be"),
    ("ぼ", "bo"),
    ("ぱ", "pa"),
    ("ぴ", "pi"),
    ("ぷ", "pu"),
    ("ぺ", "pe"),
    ("ぽ", "po"),
    ("ゔ", "vu"),
    ("ぁ", "a"),
    ("ぃ", "i"),
    ("ぅ", "u"),
    ("ぇ", "e"),
    ("ぉ", "o"),
    ("ゃ", "ya"),
    ("ゅ", "yu"),
    ("ょ", "yo"),
    ("ゎ", "wa"),
];

/// The kana that are written so, in Hepburn.
pub(crate) fn kana_of(roman: &str) -> Option<&'static str> {
    ROMAJI.iter().find(|(_, r)| *r == roman).map(|x| x.0)
}

/// Hepburn without macrons (とうきょう → toukyou), the spelling singers can follow kana by
/// kana. `parts` are consecutive kana pieces; each gets its own romaji, and っ takes the
/// consonant of the piece after it.
pub fn romaji(parts: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(parts.len());
    let mut double: Option<usize> = None;
    let mut last_vowel = ' ';
    for p in parts {
        out.push(String::new());
        let cur = out.len() - 1;
        let h = to_hiragana(p);
        let mut rest = h.as_str();
        while let Some(c) = rest.chars().next() {
            if c == 'っ' {
                double = Some(cur);
                rest = &rest[c.len_utf8()..];
                continue;
            }
            let hit = ROMAJI.iter().find(|(k, _)| rest.starts_with(k));
            let (r, used) = match hit {
                Some((k, r)) => ((*r).to_string(), k.len()),
                None if c == 'ー' && last_vowel != ' ' => (last_vowel.to_string(), c.len_utf8()),
                None if c == 'ー' => (String::new(), c.len_utf8()),
                None => (c.to_string(), c.len_utf8()),
            };
            if let Some(at) = double.take()
                && let Some(x) = r.chars().next().filter(char::is_ascii_alphabetic)
                && !"aiueon".contains(x)
            {
                out[at].push(if r.starts_with("ch") { 't' } else { x });
            }
            if let Some(v) = r.chars().last().filter(|v| "aiueo".contains(*v)) {
                last_vowel = v;
            }
            out[cur].push_str(&r);
            rest = &rest[used..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn show(s: &str, r: &str) -> String {
        let cs: Vec<char> = s.chars().collect();
        let mut i = 0;
        furigana(s, r)
            .iter()
            .map(|(n, r)| {
                let t: String = cs[i..i + n].iter().collect();
                i += n;
                r.as_ref().map_or(t.clone(), |r| format!("{t}({r})"))
            })
            .collect::<Vec<_>>()
            .join("|")
    }
    #[test]
    fn furigana_split() {
        assert_eq!(show("食べる", "たべる"), "食(た)|べ|る");
        assert_eq!(show("今日", "きょう"), "今日(きょう)");
        assert_eq!(show("未来", "みらい"), "未(み)|来(らい)");
        assert_eq!(show("恋人", "こいびと"), "恋(こい)|人(びと)");
        assert_eq!(show("思い出", "おもいで"), "思(おも)|い|出(で)");
        assert_eq!(show("学校", "がっこう"), "学(がっ)|校(こう)");
        assert_eq!(show("二人", "ふたり"), "二人(ふたり)");
        assert_eq!(show("大人", "おとな"), "大人(おとな)");
        assert_eq!(show("人々", "ひとびと"), "人(ひと)|々(びと)");
        assert_eq!(show("運命", "さだめ"), "運命(さだめ)");
        assert_eq!(show("物語", "ものがたり"), "物(もの)|語(がたり)");
        assert_eq!(show("気持ち", "きもち"), "気(き)|持(も)|ち");
    }
    #[test]
    fn romaji_pieces() {
        assert_eq!(romaji(&["い", "っ", "た"]), ["i", "t", "ta"]);
        assert_eq!(romaji(&["マッチ"]), ["matchi"]);
        assert_eq!(romaji(&["きょう", "と"]), ["kyou", "to"]);
        assert_eq!(romaji(&["ラ", "ー"]), ["ra", "a"]);
        assert_eq!(romaji(&["しん", "ぶん"]), ["shin", "bun"]);
    }
    #[test]
    fn readings() {
        assert!(available().is_ok());
        assert_eq!(to_kana("今日も空を見上げる"), "きょうもそらをみあげる");
        assert_eq!(to_kana("二人で歩いた道"), "ふたりであるいたみち");
    }
    #[test]
    fn historical_spelling() {
        assert_eq!(modern("舞ひ踊る"), "舞い踊る");
        assert_eq!(modern("君を恋ふ夜"), "君を恋う夜");
        assert_eq!(modern("思はず願へば"), "思わず願えば");
        for s in
            ["花ひとひら", "歌は続く", "君はぬくもり", "町へ帰る", "舞ふたり", "部屋へ", "日はまた"]
        {
            assert_eq!(modern(s), s);
        }
        assert_eq!(to_kana("舞ひ踊る"), "まいおどる");
    }
    #[test]
    fn all_dictionary_readings() {
        let has = |s: &str, r: &str| {
            assert!(dictionary(s).iter().any(|x| x == r), "{s}: {:?}", dictionary(s))
        };
        has("春風", "はるかぜ");
        has("春風", "しゅんぷう");
        has("夜", "よ");
    }
    #[test]
    fn heard_reading_wins_only_with_context() {
        let line = "この運命を信じて";
        let read = |heard: &str| {
            let mut w = analyze(line);
            apply_heard(&mut w, heard);
            w.iter().find(|w| w.surface == "運命").map(|w| w.reading.clone()).unwrap_or_default()
        };
        assert_eq!(read("この運命を信じて"), "うんめい");
        assert_eq!(read("このさだめを信じて"), "さだめ");
        assert_eq!(read("ほんにゃらさだめらら"), "うんめい");
        assert_eq!(read("このうんめえを信じて"), "うんめい");
        // Words fit on both sides, but no kanji of it sounds like that: the recogniser misheard.
        assert_eq!(read("このされを信じて"), "うんめい");
    }
    fn read(line: &str, word: &str, heard: Option<&str>) -> String {
        let mut w = analyze(line);
        if let Some(h) = heard {
            apply_heard(&mut w, h);
        }
        w.iter().find(|w| w.surface == word).map(|w| w.reading.clone()).unwrap_or_default()
    }
    #[test]
    fn a_space_ends_a_word() {
        assert_eq!(read("今 上を向くの", "上", None), "うえ");
        assert_eq!(read("今 上を向くの", "今", None), "いま");
        let w = analyze(" 今　上を");
        assert_eq!(
            w.iter().map(|w| (w.start, w.surface.as_str())).collect::<Vec<_>>(),
            [(1, "今"), (3, "上"), (4, "を")]
        );
    }
    #[test]
    fn a_heard_reading_must_end_like_the_word() {
        assert_eq!(read("始まりの合図だ", "始まり", Some("始まるのアイズが")), "はじまり");
        assert_eq!(
            read("たまに思うの なるべくなら", "思う", Some("たまにさいのなるべくなら")),
            "おもう"
        );
        assert_eq!(read("もう行くから", "行く", Some("もうゆくから")), "ゆく");
    }
    #[test]
    fn a_kanji_of_its_own_is_no_suffix() {
        let of = |text: &str, word: &str| {
            analyze(text).into_iter().find(|w| w.surface == word).map(|w| w.reading)
        };
        for (text, word, reading) in [
            ("揺れる夢水と", "水", "みず"),
            ("炭酸水を", "水", "すい"),
            ("奴に", "奴", "やつ"),
            ("夜ニ紛レ", "紛れ", "まぎれ"),
            ("声モ届カナイヨ", "届か", "とどか"),
            ("奔る", "奔", "はし"),
            ("憑き", "憑", "つ"),
        ] {
            assert_eq!(of(text, word).as_deref(), Some(reading), "{text}");
        }
    }
    #[test]
    fn numbers_and_repeated_kanji() {
        let of = |text: &str| analyze(text).into_iter().map(|w| w.reading).collect::<String>();
        for (text, reading) in [
            ("一回", "いっかい"),
            ("二回", "にかい"),
            ("三本の", "さんぼんの"),
            ("何本", "なんぼん"),
            ("六百", "ろっぴゃく"),
            ("三千", "さんぜん"),
            ("一歩", "いっぽ"),
            ("三日", "みっか"),
            ("十日", "とおか"),
            ("四人", "よにん"),
            ("八歳", "はっさい"),
            ("五分", "ごふん"),
            ("一人", "ひとり"),
            ("花々", "はなばな"),
            ("燃ゆる", "もゆる"),
            ("火々を", "ひびを"),
            ("浮世の随に", "うきよのまにまに"),
        ] {
            assert_eq!(of(text), reading, "{text}");
        }
    }
    #[test]
    fn a_reading_that_was_heard_badly_is_no_other_reading() {
        let of = |text: &str, heard: &str| {
            let mut w = analyze(text);
            apply_heard(&mut w, heard);
            w.into_iter().map(|w| w.reading).collect::<String>()
        };
        assert_eq!(of("夜の様に光る", "よるのよにひかる"), "よるのようにひかる");
        assert_eq!(of("私の夜明け", "あたしのよあけ"), "あたしのよあけ");
    }
}
