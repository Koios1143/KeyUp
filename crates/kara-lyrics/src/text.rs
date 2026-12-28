//! Character classes, script folding, language detection and string similarity.

use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use kara_core::Lang;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Han,
    Kana,
    Hangul,
    /// Any other alphabet: Latin, Cyrillic, Greek, Thai…
    Letter,
    Digit,
    Space,
    Punct,
}

pub fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}' | '々' | '〇' | '〆' | 'ヶ')
}
pub fn is_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー' | 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ') && c != 'ヶ'
}
pub fn is_small_kana(c: char) -> bool {
    matches!(
        c,
        'ゃ' | 'ゅ'
            | 'ょ'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'ゎ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ヮ'
    )
}
pub fn is_hangul(c: char) -> bool {
    matches!(c, '가'..='힣' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}')
}

pub fn class(c: char) -> Class {
    if is_han(c) {
        Class::Han
    } else if is_kana(c) {
        Class::Kana
    } else if is_hangul(c) {
        Class::Hangul
    } else if c.is_whitespace() {
        Class::Space
    } else if c.is_numeric() {
        Class::Digit
    } else if c.is_alphabetic() || matches!(c, '\u{0300}'..='\u{036F}' | '\u{0E31}'..='\u{0E4E}') {
        Class::Letter
    } else {
        Class::Punct
    }
}

/// Joins letters into one word: apostrophes and hyphens inside a word.
pub(crate) fn is_word_joiner(c: char) -> bool {
    matches!(c, '\'' | '’' | '-' | '\u{2010}' | '\u{2011}' | '·')
}
/// Punctuation that belongs to the following token.
pub(crate) fn is_opening(c: char) -> bool {
    matches!(
        c,
        '(' | '（'
            | '「'
            | '『'
            | '【'
            | '['
            | '［'
            | '《'
            | '〈'
            | '“'
            | '‘'
            | '«'
            | '¿'
            | '¡'
            | '♪'
            | '〝'
            | '<'
            | '＜'
            | '{'
            | '"'
    )
}

pub fn to_hiragana(s: &str) -> String {
    s.chars()
        .map(|c| {
            if ('ァ'..='ヶ').contains(&c) {
                char::from_u32(c as u32 - 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}
pub fn to_katakana(s: &str) -> String {
    s.chars()
        .map(|c| {
            if ('ぁ'..='ゖ').contains(&c) {
                char::from_u32(c as u32 + 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// Number of sung units: one per CJK character, one per Latin word.
pub fn unit_count(s: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        match class(c) {
            Class::Han | Class::Kana | Class::Hangul => {
                n += 1;
                in_word = false;
            }
            Class::Letter | Class::Digit => {
                if !in_word {
                    n += 1;
                }
                in_word = true;
            }
            _ if is_word_joiner(c) => {}
            _ => in_word = false,
        }
    }
    n
}

static T2S: LazyLock<Option<OpenCC>> = LazyLock::new(|| load(BuiltinConfig::T2s));
static S2T: LazyLock<Option<OpenCC>> = LazyLock::new(|| load(BuiltinConfig::S2t));
static S2TWP: LazyLock<Option<OpenCC>> = LazyLock::new(|| load(BuiltinConfig::S2twp));
static S2HK: LazyLock<Option<OpenCC>> = LazyLock::new(|| load(BuiltinConfig::S2hk));

fn load(c: BuiltinConfig) -> Option<OpenCC> {
    OpenCC::from_config(c)
        .inspect_err(|e| tracing::error!("embedded OpenCC table failed to load: {e}"))
        .ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChineseScript {
    Simplified,
    Traditional,
    /// Traditional with Taiwanese vocabulary (`軟件` → `軟體`). Changes words, not only glyphs.
    Taiwan,
    HongKong,
}

/// Simplified/Traditional conversion (OpenCC tables).
pub fn convert_chinese(s: &str, to: ChineseScript) -> String {
    let cc = match to {
        ChineseScript::Simplified => &T2S,
        ChineseScript::Traditional => &S2T,
        ChineseScript::Taiwan => &S2TWP,
        ChineseScript::HongKong => &S2HK,
    };
    if !s.chars().any(is_han) {
        return s.to_string();
    }
    cc.as_ref().map_or_else(|| s.to_string(), |c| c.convert(s))
}

/// Conversion guaranteed to keep one output char per input char, so indices stay valid.
pub(crate) fn convert_aligned(chars: &[char], to: ChineseScript) -> Vec<char> {
    let s: String = chars.iter().collect();
    let out: Vec<char> = convert_chinese(&s, to).chars().collect();
    if out.len() == chars.len() {
        return out;
    }
    chars.iter().map(|&c| convert_chinese(&c.to_string(), to).chars().next().unwrap_or(c)).collect()
}

/// Form used for comparing titles and names: NFKC, lower case, simplified, no
/// punctuation, no diacritics, katakana → hiragana.
pub fn fold(s: &str) -> String {
    let compat: String = s.nfkc().collect::<String>().to_lowercase();
    let simp = convert_chinese(&compat, ChineseScript::Simplified);
    let mut out = String::with_capacity(simp.len());
    for c in to_hiragana(&simp).chars() {
        match class(c) {
            Class::Punct => {
                if !is_word_joiner(c) && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            Class::Space => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            Class::Letter => out.push(strip_diacritic(c)),
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

pub(crate) fn strip_diacritic(c: char) -> char {
    if c.is_ascii() {
        return c;
    }
    let mut it = std::iter::once(c).nfd();
    match it.next() {
        Some(b) if b.is_alphabetic() => b,
        _ => c,
    }
}

/// Levenshtein similarity 0–1.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    similarity_slice(&a, &b)
}

pub(crate) fn similarity_slice<T: PartialEq>(a: &[T], b: &[T]) -> f32 {
    let m = a.len().max(b.len());
    if m == 0 {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = diag + usize::from(x != y);
            diag = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(diag + 1);
        }
    }
    1.0 - row[b.len()] as f32 / m as f32
}

/// Characters that appear in written Cantonese but practically never in standard written Chinese.
const YUE_CHARS: &str = "嘅咗哋係唔冇喺嚟嘢佢啲嗰咁噉俾畀睇瞓諗攞嗌噃啱乜揾搵掟嚿嘥冧惗";
const YUE_WORDS: &[&str] =
    &["點解", "邊個", "邊度", "幾時", "而家", "依家", "鍾意", "好耐", "唔該", "返嚟", "傾偈"];
/// Written Taiwanese Hokkien.
const NAN_CHARS: &str = "袂毋佇佮阮恁攏欲啥𪜶咧咱擱嘛遮遐囝佗";
const NAN_WORDS: &[&str] = &[
    "無法度",
    "代誌",
    "按怎",
    "按呢",
    "遮爾",
    "遐爾",
    "這爾",
    "囡仔",
    "查某",
    "查埔",
    "目屎",
    "歹勢",
    "予人",
    "心酸酸",
    "啥物",
    "敢會",
    "暗暝",
    "一世人",
    "甲意",
    "搬厝",
    "今仔日",
    "明仔載",
    "思念你",
    "乎人",
    "呷",
    "歸暝",
    "天光",
    "青春夢",
    "阿母",
    "細漢",
    "鬧熱",
    "無人知",
    "思慕",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LangGuess {
    pub lang: Lang,
    /// 0–1. Written Chinese sung in Cantonese looks like `Zh`: text alone cannot tell.
    pub confidence: f32,
}

/// Language of a lyric from its text alone.
pub fn detect_language(text: &str) -> LangGuess {
    let (mut han, mut kana, mut hangul, mut letters) = (0f32, 0f32, 0f32, 0f32);
    let mut kana_lines = 0;
    let mut lines = 0;
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        lines += 1;
        let mut k = 0;
        for c in l.chars() {
            match class(c) {
                Class::Han => han += 1.0,
                // A lone の is common decoration in Chinese text.
                Class::Kana if c != 'の' && c != 'ー' => k += 1,
                Class::Hangul => hangul += 1.0,
                Class::Letter => letters += 1.0,
                _ => {}
            }
        }
        kana += k as f32;
        kana_lines += usize::from(k > 0);
    }
    let words = letters / 4.5;
    let total = han + kana + hangul + words;
    if total < 1.0 {
        return LangGuess { lang: Lang::Unknown, confidence: 0.0 };
    }
    let guess = |lang, share: f32, floor: f32| LangGuess {
        lang,
        confidence: (floor + (1.0 - floor) * share).clamp(0.0, 1.0),
    };
    if hangul / total > 0.2 && hangul >= kana {
        return guess(Lang::Ko, hangul / total, 0.5);
    }
    if kana / total > 0.12 || (kana >= 4.0 && kana_lines * 4 >= lines) {
        return guess(Lang::Ja, (kana + han) / total, 0.6);
    }
    if han / total > 0.3 {
        let trad: String = convert_chinese(text, ChineseScript::Traditional);
        let count = |chars: &str, words: &[&str]| {
            trad.chars().filter(|c| chars.contains(*c)).count() as f32
                + words.iter().map(|w| trad.matches(w).count() as f32 * 2.0).sum::<f32>()
        };
        let (yue, nan) = (count(YUE_CHARS, YUE_WORDS), count(NAN_CHARS, NAN_WORDS));
        let need = (han * 0.02).max(2.0);
        if yue >= need && yue > nan {
            return guess(Lang::Yue, (yue / han * 12.0).min(1.0), 0.6);
        }
        if nan >= need && nan > yue {
            return guess(Lang::Nan, (nan / han * 12.0).min(1.0), 0.55);
        }
        return guess(Lang::Zh, han / total, 0.4);
    }
    let lower = text.to_lowercase();
    let toks: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && !is_word_joiner(c))
        .filter(|w| !w.is_empty())
        .collect();
    const EN: &[&str] = &[
        "the", "you", "i", "and", "a", "to", "me", "my", "in", "of", "it", "is", "we", "i'm",
        "your", "on", "that", "for", "be", "with", "all", "so", "don't", "it's", "are", "this",
        "but", "was", "just", "know", "love", "when", "what", "not", "if", "can", "oh", "yeah",
        "will", "never",
    ];
    let hits = toks.iter().filter(|w| EN.contains(w)).count() as f32 / toks.len().max(1) as f32;
    if hits > 0.18 {
        guess(Lang::En, (hits * 2.5).min(1.0), 0.6)
    } else {
        LangGuess { lang: Lang::Other, confidence: 0.4 }
    }
}

/// Language of one line in a song whose main language is `main`: a line written wholly in
/// another script follows its own rules.
pub fn line_language(text: &str, main: Lang) -> Lang {
    let (mut han, mut kana, mut hangul, mut letter) = (0, 0, 0, 0);
    for c in text.chars() {
        match class(c) {
            Class::Han => han += 1,
            Class::Kana => kana += 1,
            Class::Hangul => hangul += 1,
            Class::Letter => letter += 1,
            _ => {}
        }
    }
    if hangul > 0 && hangul >= kana {
        Lang::Ko
    } else if kana > han || (kana > 0 && !matches!(main, Lang::Zh | Lang::Yue | Lang::Nan)) {
        Lang::Ja
    } else if han > 0 {
        match main {
            Lang::Zh | Lang::Yue | Lang::Nan | Lang::Ja => main,
            _ => Lang::Zh,
        }
    } else if letter > 0 {
        if main == Lang::Other { Lang::Other } else { Lang::En }
    } else {
        main
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folding() {
        assert_eq!(fold("愛してる（Ｌｉｖｅ）"), fold("愛シテル live"));
        assert_eq!(fold("Café Olé!"), "cafe ole");
        assert_eq!(fold("愛情轉移"), fold("爱情转移"));
        assert_eq!(fold("한국어"), "한국어");
    }
    #[test]
    fn languages() {
        assert_eq!(detect_language("我們在風裡慢慢走\n沒有人說話").lang, Lang::Zh);
        assert_eq!(detect_language("我哋喺度行緊\n佢話唔使等我").lang, Lang::Yue);
        assert_eq!(detect_language("阮的心內話\n無人會當了解\n袂記得彼一工").lang, Lang::Nan);
        assert_eq!(detect_language("夜の街を歩く\n君の声が聞こえる").lang, Lang::Ja);
        assert_eq!(detect_language("바람이 불어오는 길").lang, Lang::Ko);
        assert_eq!(detect_language("I will walk with you when the rain is over").lang, Lang::En);
        assert_eq!(detect_language("caminando por la playa bajo el cielo").lang, Lang::Other);
        assert_eq!(detect_language("♪ ~").lang, Lang::Unknown);
    }
    #[test]
    fn counts_units() {
        assert_eq!(unit_count("don't stop 愛してる"), 6);
    }
    #[test]
    fn distance() {
        assert!((similarity("kitten", "sitting") - (1.0 - 3.0 / 7.0)).abs() < 1e-6);
        assert_eq!(similarity("", ""), 1.0);
    }
}
