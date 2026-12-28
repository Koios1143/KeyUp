//! Kugou KRC (after decryption): `[start,dur]<offset,dur,0>text…`; translations and
//! romanisation sit in a base64 JSON `[language:]` tag.
use super::{
    header_line,
    limits::{MAX_NOTE_CHARS, cut},
    line_tag, settle_spaces, words_of, write_header,
};
use crate::types::{RawLine, RawLyrics, RawWord};
use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(\d+),(\d+),-?\d+>").expect("krc word"));

pub(super) fn parse(text: &str) -> RawLyrics {
    let mut raw = RawLyrics::default();
    let mut extra = None;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(b) = line.strip_prefix("[language:").and_then(|l| l.strip_suffix(']')) {
            extra = STANDARD
                .decode(b.trim())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            continue;
        }
        let Some((start, dur, body)) = line_tag(line) else {
            header_line(&mut raw, line);
            continue;
        };
        let mut words = Vec::new();
        let tags: Vec<_> = WORD.captures_iter(body).collect();
        for (i, c) in tags.iter().enumerate() {
            let from = c.get(0).map_or(0, |m| m.end());
            let to = tags.get(i + 1).and_then(|n| n.get(0)).map_or(body.len(), |m| m.start());
            let (Ok(o), Ok(d)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) else { continue };
            let s = start.saturating_add(o);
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
        // Keep empty rows for now: `language` rows are matched by index.
        raw.lines.push(l);
    }
    for c in extra.iter().filter_map(|v| v["content"].as_array()).flatten() {
        let rows = c["lyricContent"].as_array().map(Vec::as_slice).unwrap_or_default();
        for (l, row) in raw.lines.iter_mut().zip(rows) {
            let s: String = row
                .as_array()
                .map(|r| r.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let s = cut(s.trim(), MAX_NOTE_CHARS).to_string();
            if s.is_empty() {
                continue;
            }
            match c["type"].as_i64() {
                Some(1) => {
                    if s != l.text {
                        l.translations.insert("zh-Hans".into(), s);
                    }
                }
                Some(0) => l.roman = Some(s),
                _ => {}
            }
        }
    }
    raw.lines.retain(|l| !l.text.is_empty());
    raw
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::new();
    write_header(raw, &mut out);
    if raw.lines.iter().any(|l| !l.translations.is_empty()) {
        let rows: Vec<Value> = raw
            .lines
            .iter()
            .map(|l| json!([l.translations.values().next().cloned().unwrap_or_default()]))
            .collect();
        let v =
            json!({"version": 1, "content": [{"type": 1, "language": 0, "lyricContent": rows}]});
        out.push_str(&format!("[language:{}]\n", STANDARD.encode(v.to_string())));
    }
    for l in &raw.lines {
        let s = l.start_ms.unwrap_or(0);
        out.push_str(&format!("[{s},{}]", l.end_ms.unwrap_or(s).saturating_sub(s)));
        for w in words_of(l) {
            out.push_str(&format!(
                "<{},{},0>{}",
                w.start_ms.saturating_sub(s),
                w.end_ms.saturating_sub(w.start_ms),
                w.text
            ));
        }
        out.push('\n');
    }
    out
}
