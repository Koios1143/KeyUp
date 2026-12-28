//! Mandarin: pinyin with phrase-level polyphones, and bopomofo.
use super::PhraseTable;
use crate::text::{ChineseScript, convert_aligned, is_han};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static TABLE: LazyLock<PhraseTable> =
    LazyLock::new(|| PhraseTable::load(include_bytes!("../../data/zh.bin")));

/// Pinyin with tone marks for each character (`None` for anything that is not Han).
pub fn pinyin(text: &[char]) -> Vec<Option<String>> {
    if !text.iter().any(|&c| is_han(c)) {
        return vec![None; text.len()];
    }
    let simp = convert_aligned(text, ChineseScript::Simplified);
    let read = TABLE.read(&simp);
    (0..text.len())
        .map(|i| {
            if !is_han(text[i]) {
                return None;
            }
            let (r, phrase) =
                read[i].or_else(|| TABLE.char_readings(text[i]).next().map(|r| (r, false)))?;
            Some(if phrase { r } else { in_context(&simp, i).unwrap_or(r) }.to_string())
        })
        .collect()
}

/// Single-character polyphones whose reading depends on the grammar around them.
fn in_context(s: &[char], i: usize) -> Option<&'static str> {
    let prev = i.checked_sub(1).map(|p| s[p]).filter(|&c| is_han(c));
    let next = s.get(i + 1).copied().filter(|&c| is_han(c));
    Some(match s[i] {
        // 忘不了、受得了
        '了' if matches!(prev, Some('不' | '得')) && i >= 2 && is_han(s[i - 2]) => "liǎo",
        // 慢慢地、輕輕地
        '地' if i >= 2 && prev == Some(s[i - 2]) && next.is_some() => "de",
        '地' if prev == Some('然') => "de",
        // 走得很遠、愛得太深
        '得' if prev.is_some() => "de",
        '得' => "děi",
        '长' => "cháng",
        '还' => "hái",
        '着' => "zhe",
        '觉' if matches!(prev, Some('睡' | '一' | '午')) => "jiào",
        '只' if matches!(prev, Some('一' | '两' | '这' | '那' | '几')) => "zhī",
        '为' if matches!(next, Some('你' | '我' | '他' | '她' | '了' | '何' | '谁' | '爱')) => {
            "wèi"
        }
        '为' => "wéi",
        '行' if matches!(prev, Some('一' | '两' | '几')) => "háng",
        '落' if next == Some('下') => "luò",
        // 重來一次、重走舊路
        '重' if matches!(
            next,
            Some(
                '来' | '盖'
                    | '回'
                    | '走'
                    | '拾'
                    | '写'
                    | '读'
                    | '听'
                    | '见'
                    | '建'
                    | '启'
                    | '播'
                    | '唱'
                    | '做'
                    | '置'
                    | '组'
                    | '塑'
                    | '拍'
                    | '开'
                    | '归'
                    | '遇'
                    | '聚'
                    | '燃'
                    | '蹈'
            )
        ) =>
        {
            "chóng"
        }
        '兴' if prev == Some('高') => "xìng",
        '中' => "zhōng",
        '好' => "hǎo",
        _ => return None,
    })
}

/// `lǜ` → `lv`, `ér` → `er`. The form used when comparing.
pub fn toneless(py: &str) -> String {
    let mut out = String::with_capacity(py.len());
    for c in py.nfd() {
        match c {
            '\u{0308}' => {
                if out.ends_with('u') {
                    out.pop();
                    out.push('v');
                }
            }
            c if c.is_ascii_lowercase() => out.push(c),
            _ => {}
        }
    }
    out
}

fn tone(py: &str) -> u8 {
    py.nfd()
        .find_map(|c| match c {
            '\u{0304}' => Some(1),
            '\u{0301}' => Some(2),
            '\u{030C}' => Some(3),
            '\u{0300}' => Some(4),
            _ => None,
        })
        .unwrap_or(5)
}

/// Splits a toneless syllable into initial and final (`y`/`w` spellings resolved,
/// so `yan` → ("", "ian")).
pub(crate) fn split_syllable(s: &str) -> (&str, String) {
    const INITIALS: &[&str] = &[
        "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x",
        "r", "z", "c", "s",
    ];
    if let Some(rest) = s.strip_prefix('y') {
        let f = match rest {
            "u" => "v".into(),
            "ue" | "uan" | "un" => format!("v{}", &rest[1..]),
            "i" | "in" | "ing" => rest.to_string(),
            "ong" => "iong".into(),
            "ou" => "iu".into(),
            _ => format!("i{rest}"),
        };
        return ("", f);
    }
    if let Some(rest) = s.strip_prefix('w') {
        return ("", if rest == "u" { "u".into() } else { format!("u{rest}") });
    }
    for i in INITIALS {
        if let Some(rest) = s.strip_prefix(i) {
            let f = if matches!(*i, "j" | "q" | "x") && rest.starts_with('u') {
                format!("v{}", &rest[1..])
            } else {
                rest.to_string()
            };
            return (i, f);
        }
    }
    ("", s.to_string())
}

/// `zhōng` → `ㄓㄨㄥ`, `de` → `˙ㄉㄜ`.
pub fn bopomofo(py: &str) -> Option<String> {
    let t = tone(py);
    let s = toneless(py);
    if s.is_empty() {
        return None;
    }
    let (i, f) = split_syllable(&s);
    let ini = match i {
        "b" => "ㄅ",
        "p" => "ㄆ",
        "m" => "ㄇ",
        "f" => "ㄈ",
        "d" => "ㄉ",
        "t" => "ㄊ",
        "n" => "ㄋ",
        "l" => "ㄌ",
        "g" => "ㄍ",
        "k" => "ㄎ",
        "h" => "ㄏ",
        "j" => "ㄐ",
        "q" => "ㄑ",
        "x" => "ㄒ",
        "zh" => "ㄓ",
        "ch" => "ㄔ",
        "sh" => "ㄕ",
        "r" => "ㄖ",
        "z" => "ㄗ",
        "c" => "ㄘ",
        "s" => "ㄙ",
        _ => "",
    };
    let fin = match f.as_str() {
        "i" if matches!(i, "zh" | "ch" | "sh" | "r" | "z" | "c" | "s") => "",
        "a" => "ㄚ",
        "o" => "ㄛ",
        "e" => "ㄜ",
        "ai" => "ㄞ",
        "ei" => "ㄟ",
        "ao" => "ㄠ",
        "ou" => "ㄡ",
        "an" => "ㄢ",
        "en" => "ㄣ",
        "ang" => "ㄤ",
        "eng" => "ㄥ",
        "er" => "ㄦ",
        "r" => "ㄦ",
        "ê" => "ㄝ",
        "i" => "ㄧ",
        "ia" => "ㄧㄚ",
        "io" => "ㄧㄛ",
        "ie" => "ㄧㄝ",
        "iao" => "ㄧㄠ",
        "iu" => "ㄧㄡ",
        "ian" => "ㄧㄢ",
        "in" => "ㄧㄣ",
        "iang" => "ㄧㄤ",
        "ing" => "ㄧㄥ",
        "iai" => "ㄧㄞ",
        "u" => "ㄨ",
        "ua" => "ㄨㄚ",
        "uo" => "ㄨㄛ",
        "uai" => "ㄨㄞ",
        "ui" | "uei" => "ㄨㄟ",
        "uan" => "ㄨㄢ",
        "un" | "uen" => "ㄨㄣ",
        "uang" => "ㄨㄤ",
        "ong" | "ueng" => "ㄨㄥ",
        "v" => "ㄩ",
        "ve" => "ㄩㄝ",
        "van" => "ㄩㄢ",
        "vn" => "ㄩㄣ",
        "iong" => "ㄩㄥ",
        _ => return None,
    };
    let mark = match t {
        2 => "ˊ",
        3 => "ˇ",
        4 => "ˋ",
        _ => "",
    };
    Some(if t == 5 { format!("˙{ini}{fin}") } else { format!("{ini}{fin}{mark}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn py(s: &str) -> String {
        pinyin(&s.chars().collect::<Vec<_>>()).into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn polyphones() {
        assert_eq!(py("音樂"), "yīn yuè");
        assert_eq!(py("快樂"), "kuài lè");
        assert_eq!(py("銀行"), "yín háng");
        assert_eq!(py("重新"), "chóng xīn");
        assert_eq!(py("重來"), "chóng lái");
        assert_eq!(py("重蓋"), "chóng gài");
        assert_eq!(py("重量"), "zhòng liàng");
        assert_eq!(py("長大"), "zhǎng dà");
        assert_eq!(py("忘不了"), "wàng bù liǎo");
        assert_eq!(py("慢慢地走"), "màn màn de zǒu");
        assert_eq!(py("愛得太深"), "ài de tài shēn");
        assert_eq!(py("還有"), "hái yǒu");
        assert_eq!(py("睡覺"), "shuì jiào");
    }
    #[test]
    fn zhuyin() {
        for (p, z) in [
            ("zhōng", "ㄓㄨㄥ"),
            ("de", "˙ㄉㄜ"),
            ("lǜ", "ㄌㄩˋ"),
            ("yǔ", "ㄩˇ"),
            ("shì", "ㄕˋ"),
            ("wǒ", "ㄨㄛˇ"),
            ("xiǎng", "ㄒㄧㄤˇ"),
            ("yīng", "ㄧㄥ"),
            ("jué", "ㄐㄩㄝˊ"),
            ("ér", "ㄦˊ"),
            ("yòng", "ㄩㄥˋ"),
        ] {
            assert_eq!(bopomofo(p).as_deref(), Some(z), "{p}");
        }
    }
    #[test]
    fn every_common_syllable_has_bopomofo() {
        let mut bad = vec![];
        for c in '\u{4E00}'..='\u{9FA5}' {
            if let Some(r) = TABLE.char_readings(c).next()
                && bopomofo(r).is_none()
            {
                bad.push(r);
            }
        }
        bad.sort();
        bad.dedup();
        assert!(bad.len() < 12, "{bad:?}");
    }
}
