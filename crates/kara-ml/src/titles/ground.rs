use kara_lyrics::text::fold;

/// Letters and digits as they compare (compatibility forms, case, simplified and traditional,
/// kana), with their place.
fn letters(s: &str) -> Vec<(char, usize, usize)> {
    let mut v = vec![];
    for (i, c) in s.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
        for f in fold(c.encode_utf8(&mut [0; 4])).chars().filter(|c| c.is_alphanumeric()) {
            v.push((f, i, i + c.len_utf8()))
        }
    }
    v
}
/// Databases write marks in other forms: `～` for `〜`, `）` for `)`.
fn mark(c: char) -> char {
    match c {
        '〜' | '～' | '∼' => '~',
        '￥' => '¥',
        '・' | '･' => '·',
        '\u{FF01}'..='\u{FF5D}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}
/// Scripts that put spaces between words.
fn spaced(c: char) -> bool {
    c.is_alphanumeric()
        && !matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF66..=0xFF9D | 0x20000..=0x3FFFF)
}

/// Finds `name` in one of the texts and returns it as written there, or `None` if it is not in any.
/// "Ado" is not in "Shadow", but "倔强" is in "五月天 [ 倔強 ]" and gives "倔強".
pub fn ground(texts: &[&str], name: &str) -> Option<String> {
    let name = name.trim();
    let want: Vec<char> = letters(name).into_iter().map(|l| l.0).collect();
    if want.is_empty() {
        return None;
    }
    // Marks after the last letter belong to names such as "Bad Apple!!" and "(Reprise)".
    let marks: Vec<char> = name
        .chars()
        .rev()
        .take_while(|c| !c.is_alphanumeric())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    // And so do marks before the first one: "$・¥・€ 〜Remix〜". A quote or bracket around the whole
    // name does not.
    let lead: Vec<char> = name
        .chars()
        .take_while(|c| !c.is_alphanumeric())
        .filter(|c| !c.is_whitespace() && !"「『【《〈\"“”'‘’([（［<-–—:：/|".contains(*c))
        .collect();
    texts.iter().find_map(|text| {
        let have = letters(text);
        have.windows(want.len()).find_map(|w| {
            if w.iter().zip(&want).any(|(a, b)| a.0 != *b) {
                return None;
            }
            let (start, mut end) = (w[0].1, w[w.len() - 1].2);
            let cut = |outer: Option<char>, inner: Option<char>| {
                outer.is_some_and(spaced) && inner.is_some_and(spaced)
            };
            if cut(text[..start].chars().next_back(), text[start..].chars().next())
                || cut(text[end..].chars().next(), text[..end].chars().next_back())
            {
                return None;
            }
            for m in &marks {
                match text[end..].chars().next() {
                    Some(c) if mark(c) == mark(*m) => end += c.len_utf8(),
                    _ => break,
                }
            }
            let mut start = start;
            for m in lead.iter().rev() {
                let before = text[..start].trim_end();
                match before.chars().next_back() {
                    Some(c) if mark(c) == mark(*m) => start = before.len() - c.len_utf8(),
                    _ => break,
                }
            }
            Some(text[start..end].split_whitespace().collect::<Vec<_>>().join(" "))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_from_the_text() {
        let t = [
            "五月天 [ 倔強 Stubborn ] Official",
            "Shadow Bad Apple!! feat. ＡＤＯ",
            "IU(아이유) ｻｸﾗ",
            "鄧紫棋 G.E.M.【光年】",
            "ED「$・¥・€ 〜Death Remix〜」",
        ];
        for (n, want) in [
            ("倔强", Some("倔強")),
            ("倔強 stubborn", Some("倔強 Stubborn")),
            ("ado", Some("ＡＤＯ")),
            ("bad apple!!", Some("Bad Apple!!")),
            ("Bad Apple", Some("Bad Apple")),
            ("IU (아이유)", Some("IU(아이유)")),
            ("サクラ", Some("ｻｸﾗ")),
            ("G.E.M.", Some("G.E.M.")),
            ("鄧紫棋 光年", None),
            ("Shad", None),
            ("月", Some("月")),
            ("周杰倫", None),
            ("!!", None),
            ("$・¥・€ 〜Death Remix〜", Some("$・¥・€ 〜Death Remix〜")),
            ("★Death Remix", Some("Death Remix")),
            ("＄・￥・€ ～Death Remix～", Some("$・¥・€ 〜Death Remix〜")),
            ("IU（아이유）", Some("IU(아이유)")),
            ("「光年", Some("光年")),
            ("", None),
        ] {
            assert_eq!(ground(&t, n).as_deref(), want, "{n}")
        }
    }
}
