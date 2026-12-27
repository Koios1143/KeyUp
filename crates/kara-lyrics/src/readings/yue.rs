//! Cantonese: jyutping from rime-cantonese (CC-BY-4.0).
use super::PhraseTable;
use crate::text::{ChineseScript, convert_aligned, is_han};
use std::sync::LazyLock;

static TABLE: LazyLock<PhraseTable> =
    LazyLock::new(|| PhraseTable::load(include_bytes!("../../data/yue.bin")));

/// Jyutping with tone digits per character.
pub fn jyutping(text: &[char]) -> Vec<Option<String>> {
    if !text.iter().any(|&c| is_han(c)) {
        return vec![None; text.len()];
    }
    let trad = convert_aligned(text, ChineseScript::Traditional);
    let read = TABLE.read(&trad);
    (0..text.len())
        .map(|i| {
            if is_han(text[i]) {
                read[i]
                    .map(|(r, _)| r)
                    .or_else(|| TABLE.char_readings(text[i]).next())
                    .map(str::to_string)
            } else {
                None
            }
        })
        .collect()
}

/// (initial, final) of a jyutping syllable, tone removed.
pub(crate) fn split_syllable(jp: &str) -> (&str, &str) {
    let s = jp.trim_end_matches(|c: char| c.is_ascii_digit());
    for i in [
        "gw", "kw", "ng", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "w", "z", "c",
        "s", "j",
    ] {
        if let Some(r) = s.strip_prefix(i)
            && !r.is_empty()
        {
            return (i, r);
        }
    }
    ("", s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readings() {
        let jp = |s: &str| {
            jyutping(&s.chars().collect::<Vec<_>>())
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(jp("我哋"), "ngo5 dei6");
        assert_eq!(jp("音樂"), "jam1 ngok6");
        assert_eq!(jp("快樂"), "faai3 lok6");
        assert_eq!(jp("爱你"), "oi3 nei5");
        assert_eq!(split_syllable("ngo5"), ("ng", "o"));
        assert_eq!(split_syllable("m4"), ("", "m"));
    }
}
