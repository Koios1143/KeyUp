//! SubRip. Rows after the first in a cue are translations.
use super::parse_clock;
use crate::{
    text::detect_language,
    types::{RawLine, RawLyrics},
};
use kara_core::Lang;
use regex::Regex;
use std::sync::LazyLock;

static TAGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]*>|\{\\[^}]*\}").expect("srt tags"));

pub(super) fn parse(text: &str) -> RawLyrics {
    let mut raw = RawLyrics::default();
    // The first and the other rows of each cue.
    let mut cues: Vec<(u32, u32, String, Vec<String>)> = Vec::new();
    let text = text.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    for cue in text.split("\n\n") {
        let mut rows = cue.lines().skip_while(|l| !l.contains("-->"));
        let Some((a, b)) = rows.next().and_then(|t| t.split_once("-->")) else { continue };
        let (Some(s), Some(e)) =
            (parse_clock(a), parse_clock(b.split_whitespace().next().unwrap_or("")))
        else {
            continue;
        };
        let mut rows =
            rows.map(|r| TAGS.replace_all(r, "").trim().to_string()).filter(|r| !r.is_empty());
        let Some(first) = rows.next() else { continue };
        cues.push((s, e, first, rows.collect()));
    }
    // Rows in one language are one long line.
    let (above, below): (Vec<&str>, Vec<&str>) =
        cues.iter().filter_map(|c| Some((c.2.as_str(), c.3.first()?.as_str()))).unzip();
    let (a, b) = (detect_language(&above.join("\n")).lang, detect_language(&below.join("\n")).lang);
    let wrapped = a == b && a != Lang::Unknown;
    for (s, e, first, rows) in cues {
        if wrapped {
            let space =
                if matches!(a, Lang::Zh | Lang::Yue | Lang::Nan | Lang::Ja) { "　" } else { " " };
            raw.lines.push(RawLine::timed(
                std::iter::once(first).chain(rows).collect::<Vec<_>>().join(space),
                s,
                Some(e),
            ));
            continue;
        }
        let mut l = RawLine::timed(first, s, Some(e));
        for (i, t) in rows.into_iter().enumerate() {
            l.translations.insert(if i == 0 { "und".into() } else { format!("und-{i}") }, t);
        }
        raw.lines.push(l);
    }
    raw
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let clock = |ms: u32| {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let mut out = String::new();
    for (i, l) in raw.lines.iter().enumerate() {
        let s = l.start_ms.unwrap_or(0);
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n",
            i + 1,
            clock(s),
            clock(l.end_ms.unwrap_or(s)),
            l.text.trim()
        ));
        for t in l.translations.values() {
            out.push_str(t.trim());
            out.push('\n');
        }
        out.push('\n');
    }
    out
}
