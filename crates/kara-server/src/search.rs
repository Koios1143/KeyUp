//! 搜尋用的文字正規化：繁簡與日文新字體、全形半形、大小寫、平假片假、
//! 拼音與首字母、注音、羅馬字、韓文初聲。
use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use kara_core::Song;
use pinyin::{ToPinyin, ToPinyinMulti};
use std::{collections::HashMap, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

/// 逐字轉換表。刻意不用詞組轉換：同一個字在任何上下文都要折成同一個結果，子字串搜尋才會一致。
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

/// 啟動時先建好，第一次搜尋不必等。
pub fn warm_up() {
    LazyLock::force(&FOLD);
    LazyLock::force(&ZHUYIN);
}

pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.nfkc().flat_map(char::to_lowercase) {
        let c = match c {
            // 片假名 → 平假名
            '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            // NFKC 會把單獨輸入的初聲「ㄱ」拆成連接用字母，轉回相容字母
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
    // 只處理拉丁字母；假名濁點與韓文字母不能拆。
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

/// 每個漢字的注音，不含聲調。多音字有好幾個。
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
/// 每個字可以打首字、完整注音，或直接打那個字，三種能混用：「末ㄅㄢㄔ」符合「末班車」。
/// 直接從歌名比對，不需要另外的索引。`text` 與 `term` 都要先經過 `fold`。
pub fn zhuyin(text: &str, term: &str) -> bool {
    /// `strong`：已經有一個字打得夠完整。只有首字時只比對開頭，否則兩個首字就命中一大堆歌。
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

/// 索引欄位。各欄以空白分隔多個變體。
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

/// 查詢拆成多個詞，每個詞都要符合。
pub fn terms(q: &str) -> Vec<String> {
    // 注音不看聲調。輕聲的點在正規化時會變成空白，要先拿掉。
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
        // 多音字兩種讀法都可以；輕聲與單獨的韻母。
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
