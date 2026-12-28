//! Text normalization for search: Traditional/Simplified Chinese and Japanese shinjitai, full/half
//! width, letter case, hiragana/katakana, pinyin and initials, Zhuyin, romaji, Korean initial
//! consonants.
use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use kara_core::Song;
use pinyin::{ToPinyin, ToPinyinMulti};
use std::{collections::HashMap, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

/// Character-by-character conversion table. Phrase conversion is deliberately not used: a character
/// must fold to the same result in any context for substring search to be consistent.
static FOLD: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    let one = |cc: &Option<OpenCC>, c: char| -> char {
        let Some(cc) = cc else { return c };
        let s = cc.convert(&c.to_string());
        let mut it = s.chars();
        match (it.next(), it.next()) {
            (Some(x), None) => x,
            _ => c,
        }
    };
    let jp = OpenCC::from_config(BuiltinConfig::Jp2t).ok();
    let t2s = OpenCC::from_config(BuiltinConfig::T2s).ok();
    for c in ('\u{4e00}'..='\u{9fff}').chain('\u{3400}'..='\u{4dbf}') {
        let s = one(&t2s, one(&jp, c));
        if s != c {
            map.insert(c, s);
        }
    }
    map
});

/// Build it at startup so the first search does not have to wait.
pub fn warm_up() {
    LazyLock::force(&FOLD);
    LazyLock::force(&ZHUYIN);
}

pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.nfkc().flat_map(char::to_lowercase) {
        let c = match c {
            // Katakana → hiragana
            '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            // NFKC turns a leading consonant typed on its own, such as "ㄱ", into a conjoining jamo;
            // convert it back to the compatibility letter
            '\u{1100}'..='\u{1112}' => CHOSEONG[c as usize - 0x1100],
            _ => *FOLD.get(&c).unwrap_or(&c),
        };
        if c.is_alphanumeric() || c == 'ー' {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        } else if !matches!(c, '\'' | '’' | '・' | '·') {
            space = true;
        }
    }
    strip_accents(&out)
}
fn strip_accents(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string();
    }
    // Only Latin letters are processed; kana voicing marks and Korean jamo must not be split.
    s.chars()
        .map(|c| {
            if ('\u{c0}'..='\u{24f}').contains(&c) {
                std::iter::once(c).nfd().next().unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}
fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{30ff}')
}

fn pinyin_of(s: &str) -> (String, String) {
    let (mut full, mut initials) = (String::new(), String::new());
    for c in s.chars() {
        match c.to_pinyin() {
            Some(p) => {
                let p = p.plain().replace('ü', "v");
                initials.extend(p.chars().next());
                full += &p;
            }
            None if c.is_ascii_alphanumeric() => {
                full.push(c);
                initials.push(c);
            }
            None => {}
        }
    }
    (full, initials)
}
const CHOSEONG: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];
fn choseong(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '가'..='힣' => Some(CHOSEONG[(c as usize - 0xac00) / 588]),
            'ㄱ'..='ㅎ' => Some(c),
            _ => None,
        })
        .collect()
}

/// The Zhuyin of each Chinese character, without tones. Characters with multiple readings have
/// several.
static ZHUYIN: LazyLock<HashMap<char, Vec<Vec<char>>>> = LazyLock::new(|| {
    ('\u{4e00}'..='\u{9fff}')
        .chain('\u{3400}'..='\u{4dbf}')
        .filter_map(|c| {
            let mut all: Vec<Vec<char>> = vec![];
            for p in c.to_pinyin_multi()? {
                let z: Vec<char> = kara_lyrics::readings::zh::bopomofo(p.plain())?
                    .chars()
                    .filter(|c| is_zhuyin(*c))
                    .collect();
                if !z.is_empty() && !all.contains(&z) {
                    all.push(z);
                }
            }
            Some((c, all))
        })
        .collect()
});
fn is_zhuyin(c: char) -> bool {
    matches!(c, '\u{3105}'..='\u{312f}')
}
pub fn has_zhuyin(s: &str) -> bool {
    s.chars().any(is_zhuyin)
}
/// For each character you can type its first symbol, its full Zhuyin, or the character itself,
/// mixed freely: "末ㄅㄢㄔ" matches "末班車".
/// Matched directly against the title, so no separate index is needed. `text` and `term` must both
/// go through `fold` first.
pub fn zhuyin(text: &str, term: &str) -> bool {
    /// `strong`: some character has already been typed fully enough. With first symbols only, match
    /// only at the start, or two symbols would hit a huge number of songs.
    fn from(text: &[char], term: &[char], strong: bool) -> bool {
        let Some(t) = term.first() else { return strong };
        let Some((c, rest)) = text.split_first() else { return false };
        if c == t && from(rest, &term[1..], true) {
            return true;
        }
        ZHUYIN.get(c).into_iter().flatten().any(|r| {
            let same = r.iter().zip(term).take_while(|(a, b)| a == b).count();
            (1..=same).rev().any(|n| from(rest, &term[n..], strong || (n > 1 && n == r.len())))
        })
    }
    let chars = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let (text, term) = (chars(text), chars(term));
    (0..text.len()).any(|i| from(&text[i..], &term, i == 0))
}

/// Index fields. Each field holds several variants separated by spaces.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Indexed {
    pub title: String,
    pub artist: String,
    pub extra: String,
    pub reading: String,
    pub initials: String,
}

pub fn index(song: &Song) -> Indexed {
    let title = fold(&song.title);
    let artist = fold(&song.artist);
    let mut reading: Vec<String> = vec![compact(&title), compact(&artist)];
    let mut initials = vec![];
    for (t, original) in [(&title, &song.title), (&artist, &song.artist)] {
        let (f, i) = pinyin_of(t);
        if !t.is_ascii() && !f.is_empty() {
            reading.push(f);
            initials.push(i);
        }
        let ch = choseong(&original.nfc().collect::<String>());
        if !ch.is_empty() {
            initials.push(ch);
        }
    }
    for r in [&song.title_reading, &song.artist_reading].into_iter().flatten() {
        let r = compact(&fold(r));
        if r.chars().any(is_kana) {
            reading.push(wana_kana::ConvertJapanese::to_romaji(r.as_str()).to_lowercase());
        }
        reading.push(r);
    }
    if title.chars().any(is_kana) {
        reading
            .push(wana_kana::ConvertJapanese::to_romaji(compact(&title).as_str()).to_lowercase());
    }
    let extra = [
        song.album.as_deref().unwrap_or(""),
        &song.tags.join(" "),
        song.source.uploader.as_deref().unwrap_or(""),
    ]
    .map(fold)
    .join(" ");
    initials.sort();
    initials.dedup();
    reading.dedup();
    Indexed { title, artist, extra, reading: reading.join(" "), initials: initials.join(" ") }
}

/// Split the query into terms, each of which must match.
pub fn terms(q: &str) -> Vec<String> {
    // Zhuyin ignores tones. The neutral tone dot becomes a space during normalization, so remove it
    // first.
    let q: String = q.chars().filter(|c| !matches!(c, 'ˉ' | 'ˊ' | 'ˇ' | 'ˋ' | '˙')).collect();
    fold(&q).split_whitespace().take(8).map(str::to_string).collect()
}
pub fn like(term: &str) -> String {
    format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folds_variants_to_same_text() {
        assert_eq!(fold("戀愛"), fold("恋爱"));
        assert_eq!(fold("戀"), fold("恋"));
        assert_eq!(fold("櫻"), fold("桜"));
        assert_eq!(fold("樱"), fold("桜"));
        assert_eq!(fold("ＡＢＣ　１２"), "abc 12");
        assert_eq!(fold("カラオケ"), "からおけ");
        assert_eq!(fold("Café!"), "cafe");
        assert_eq!(fold("ガ"), "が");
    }
    #[test]
    fn readings_and_initials() {
        assert_eq!(pinyin_of("夜行"), ("yexing".into(), "yx".into()));
        assert_eq!(choseong("한국"), "ㅎㄱ");
        assert_eq!(fold("ㅎㄱ"), "ㅎㄱ");
    }
    #[test]
    fn zhuyin_initials_syllables_and_mixed_input() {
        let hit = |title: &str, q: &str| terms(q).iter().all(|t| zhuyin(&fold(title), t));
        for q in [
            "ㄇㄅㄔ",
            "ㄇㄛˋㄅㄢㄔㄜ",
            "ㄇㄛㄅㄔ",
            "末ㄅㄔ",
            "末ㄅㄢ車",
            "ㄅㄢㄔㄜ",
            "ㄇㄛ ㄔㄜ",
            "ㄇㄛㄅㄢㄐㄩ",
            "班ㄔ",
        ] {
            assert!(hit("末班車", q), "{q}");
        }
        for q in ["ㄇㄅㄗ", "ㄅㄔ", "ㄇㄅㄔㄅ", "車ㄅ"] {
            assert!(!hit("末班車", q), "{q}");
        }
        // Either reading of a multi-reading character works; neutral tone and standalone finals.
        for q in ["ㄧㄣㄩㄝ", "ㄧㄣㄌㄜ", "ㄧㄌ"] {
            assert!(hit("音樂", q), "{q}");
        }
        assert!(hit("我的歌", "ㄨㄛˇ˙ㄉㄜㄍㄜ"));
        assert!(hit("綠光", "ㄌㄩˋㄍㄨㄤ") && hit("綠光", "ㄌㄍ"));
        assert!(hit("Love 情歌", "loveㄑㄍ") && hit("Love 情歌", "love ㄑㄧㄥ"));
        assert!(!hit("カラオケ", "ㄎ") && !hit("", "ㄎ"));
    }
    #[test]
    fn like_escapes_wildcards() {
        assert_eq!(like("50%_"), "%50\\%\\_%");
    }
}
