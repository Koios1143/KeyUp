//! QQ Music QRC (after decryption): `[start,dur]text(start,dur)…`, optionally inside XML.
use super::{header_line, line_tag, settle_spaces, words_of, write_header};
use crate::types::{RawLine, RawLyrics, RawWord};
use regex::Regex;
use std::sync::LazyLock;

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)(.*?)\((\d+),(\d+)\)").expect("qrc word"));
static CONTENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)LyricContent="(.*?)"\s*/?>"#).expect("qrc xml"));

/// Lyric text inside the XML envelope, or the input itself.
pub(crate) fn unwrap_xml(text: &str) -> String {
    match CONTENT.captures(text) {
        Some(c) => {
            quick_xml::escape::unescape(&c[1]).map(|s| s.into_owned()).unwrap_or_else(|_| {
                c[1].replace("&quot;", "\"")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&apos;", "'")
                    .replace("&amp;", "&")
            })
        }
        None => text.to_string(),
    }
}

pub(super) fn parse(text: &str) -> RawLyrics {
    let mut raw = RawLyrics::default();
    for line in unwrap_xml(text).lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some((start, dur, body)) = line_tag(line) else {
            header_line(&mut raw, line);
            continue;
        };
        let mut words = Vec::new();
        for c in WORD.captures_iter(body) {
            let (Ok(s), Ok(d)) = (c[2].parse::<u32>(), c[3].parse::<u32>()) else { continue };
            words.push(RawWord {
                text: c[1].into(),
                start_ms: s,
                end_ms: s.saturating_add(d),
                ..Default::default()
            });
        }
        settle_spaces(&mut words);
        let mut l =
            if words.is_empty() { RawLine::text(body.trim()) } else { RawLine::from_words(words) };
        l.start_ms = Some(start);
        l.end_ms = Some(start.saturating_add(dur));
        l.trim();
        if !l.text.is_empty() {
            raw.lines.push(l);
        }
    }
    raw
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::new();
    write_header(raw, &mut out);
    for l in &raw.lines {
        let s = l.start_ms.unwrap_or(0);
        out.push_str(&format!("[{s},{}]", l.end_ms.unwrap_or(s).saturating_sub(s)));
        for w in words_of(l) {
            out.push_str(&format!(
                "{}({},{})",
                w.text,
                w.start_ms,
                w.end_ms.saturating_sub(w.start_ms)
            ));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn xml_and_parentheses() {
        let r = super::parse(
            "<?xml version=\"1.0\"?><QrcInfos><LyricInfo LyricCount=\"1\"><Lyric_1 LyricType=\"1\" LyricContent=\"[ti:A &amp; B]\n[100,900](o(100,300)oh)(400,300) (700,0)go(700,300)\"/></LyricInfo></QrcInfos>",
        );
        assert_eq!(r.title.as_deref(), Some("A & B"));
        assert_eq!(r.lines[0].text, "(ooh) go");
    }
}
