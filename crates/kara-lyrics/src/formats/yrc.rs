//! NetEase YRC: `[start,dur](start,dur,0)text…`, with JSON rows for credits.
use super::{header_line, line_tag, settle_spaces, words_of};
use crate::types::{RawLine, RawLyrics, RawWord};
use regex::Regex;
use std::sync::LazyLock;

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\((\d+),(\d+),-?\d+\)").expect("yrc word"));

pub(super) fn parse(text: &str) -> RawLyrics {
    let mut raw = RawLyrics::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.starts_with('{') {
            json_credit(&mut raw, line);
            continue;
        }
        let Some((start, dur, body)) = line_tag(line) else {
            header_line(&mut raw, line);
            continue;
        };
        let tags: Vec<_> = WORD.captures_iter(body).collect();
        let mut words = Vec::with_capacity(tags.len());
        for (i, c) in tags.iter().enumerate() {
            let from = c.get(0).map_or(0, |m| m.end());
            let to = tags.get(i + 1).and_then(|n| n.get(0)).map_or(body.len(), |m| m.start());
            let (Ok(s), Ok(d)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) else { continue };
            words.push(RawWord {
                text: body[from..to].into(),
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

/// `{"t":0,"c":[{"tx":"作词: "},{"tx":"某人"}]}` rows also appear at the top of NetEase LRC.
pub(crate) fn json_credit(raw: &mut RawLyrics, line: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return false };
    let Some(c) = v["c"].as_array() else { return false };
    let s: String = c.iter().filter_map(|x| x["tx"].as_str()).collect();
    match crate::clean::credit(&s) {
        Some((k, v)) => raw.meta(format!("credit:{k}"), v),
        None => raw.meta("credit", s),
    }
    true
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::new();
    for l in &raw.lines {
        let s = l.start_ms.unwrap_or(0);
        out.push_str(&format!("[{s},{}]", l.end_ms.unwrap_or(s).saturating_sub(s)));
        for w in words_of(l) {
            out.push_str(&format!(
                "({},{},0){}",
                w.start_ms,
                w.end_ms.saturating_sub(w.start_ms),
                w.text
            ));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn credits_and_words() {
        let r = super::parse(
            "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"甲\"}]}\n[1000,900](1000,300,0)hey(1300,600,0) you (now)\n",
        );
        assert_eq!(r.lines[0].text, "hey you (now)");
        assert_eq!(r.lines[0].words[0].text, "hey ");
        assert_eq!(r.metadata["credit:作词"], ["甲"]);
    }
}
