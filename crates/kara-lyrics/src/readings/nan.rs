//! Taiwanese Hokkien: best-effort Tâi-lô from the iTaigi word list (CC0-1.0).
//! Colloquial and literary readings are not told apart, so expect wrong choices.
use super::PhraseTable;
use crate::text::{ChineseScript, convert_aligned, is_han};
use std::sync::LazyLock;

static TABLE: LazyLock<PhraseTable> =
    LazyLock::new(|| PhraseTable::load(include_bytes!("../../data/nan.bin")));

pub fn tailo(text: &[char]) -> Vec<Option<String>> {
    if !text.iter().any(|&c| is_han(c)) {
        return vec![None; text.len()];
    }
    let trad = convert_aligned(text, ChineseScript::Traditional);
    let read = TABLE.read(&trad);
    (0..text.len())
        .map(|i| if is_han(text[i]) { read[i].map(|(r, _)| r.to_string()) } else { None })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn readings() {
        let r = super::tailo(&"阮的心".chars().collect::<Vec<_>>());
        assert_eq!(r[1].as_deref(), Some("ê"));
        assert_eq!(r[2].as_deref(), Some("sim"));
    }
}
