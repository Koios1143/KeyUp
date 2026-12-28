//! LRC: `[mm:ss.xx]text`, plus the word-tag variants found in the wild.
use super::{
    apply_offset, header,
    limits::{MAX_LINE_CHARS, MAX_LINES, MAX_ROW_TAGS, cut, too_large},
    lrc_clock, settle_spaces, tag_ms, write_header,
};
use crate::{
    error::Result,
    types::{RawLine, RawLyrics, RawWord},
};
use kara_core::Part;
use regex::Regex;
use std::sync::LazyLock;

static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]").expect("lrc tag")
});
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[<\[](\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?[>\]]").expect("lrc word")
});
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\[([a-zA-Z_#]+)\s*:\s*(.*?)\]\s*$").expect("lrc id"));
static VOICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(v1000|v[1-4])\s*:\s*").expect("lrc voice"));

pub(super) fn voice_part(v: &str) -> Part {
    match v {
        "v1" => Part::A,
        "v2" => Part::B,
        "v3" => Part::C,
        "v4" => Part::D,
        _ => Part::All,
    }
}

/// Splits `<t>word<t>word<t>`; text before the first tag starts at `start`.
fn words(body: &str, start: u32) -> Vec<RawWord> {
    let mut out: Vec<RawWord> = Vec::new();
    let mut at = start;
    let mut from = 0;
    let push = |out: &mut Vec<RawWord>, text: &str, s: u32, e: Option<u32>| {
        if !text.is_empty() {
            out.push(RawWord {
                text: text.into(),
                start_ms: s,
                end_ms: e.unwrap_or(u32::MAX),
                ..Default::default()
            });
        }
    };
    for c in WORD.captures_iter(body) {
        let (Some(m), Some(t)) = (c.get(0), tag_ms(&c[1], &c[2], c.get(3).map(|x| x.as_str())))
        else {
            continue;
        };
        push(&mut out, &body[from..m.start()], at, Some(t));
        at = t;
        from = m.end();
    }
    push(&mut out, &body[from..], at, None);
    settle_spaces(&mut out);
    out
}

/// Time tags of the whole file, before rows with the same time become translations.
const MAX_STAMPS: usize = MAX_LINES * 3;

pub(super) fn parse(text: &str) -> Result<RawLyrics> {
    let mut raw = RawLyrics::default();
    let mut offset = 0i64;
    let mut stamped: Vec<(u32, usize, RawLine)> = Vec::new();
    let mut untimed = Vec::new();
    let mut seq = 0;
    for line in text.lines() {
        if let Some(c) = ID.captures(line) {
            match &c[1] {
                "offset" => offset = c[2].trim().trim_start_matches('+').parse().unwrap_or(0),
                "bg" => {
                    let w = words(&c[2], 0);
                    if WORD.is_match(&c[2]) && !w.is_empty() {
                        let mut l = RawLine::from_words(w);
                        l.background = true;
                        l.part = stamped.last().and_then(|p| p.2.part);
                        // Sorted by its own start but never before the line it belongs to.
                        let key = stamped.last().map_or(l.start_ms.unwrap_or(0), |p| p.0);
                        seq += 1;
                        stamped.push((key, seq, l));
                    }
                }
                k => header(&mut raw, k, &c[2]),
            }
            continue;
        }
        let mut rest = line;
        let mut times = Vec::new();
        while let Some(c) = TAG.captures(rest) {
            if let Some(t) = tag_ms(&c[1], &c[2], c.get(3).map(|x| x.as_str())) {
                times.push(t);
            }
            if times.len() > MAX_ROW_TAGS || stamped.len() + times.len() > MAX_STAMPS {
                return Err(too_large("too many time tags"));
            }
            rest = &rest[c.get(0).map_or(0, |m| m.end())..];
            // `[t]你[t]好[t]`: brackets used as word tags. Only a run at the start is a line tag.
            if !rest.trim_start().starts_with('[') {
                break;
            }
        }
        if times.is_empty() {
            if !line.trim().is_empty() {
                untimed.push(RawLine::text(line.trim()));
            }
            continue;
        }
        let mut part = None;
        if let Some(c) = VOICE.captures(rest) {
            part = Some(voice_part(&c[1]));
            rest = &rest[c.get(0).map_or(0, |m| m.end())..];
        }
        // From here on the text is copied once per time.
        let repeated = times.len() > 1 || !WORD.is_match(rest);
        if repeated && cut(rest.trim(), MAX_LINE_CHARS).len() < rest.trim().len() {
            return Err(too_large(&format!("a line of more than {MAX_LINE_CHARS} characters")));
        }
        for &t in &times {
            let mut l = if !repeated {
                let mut l = RawLine::from_words(words(rest, t));
                l.start_ms = Some(t);
                if l.end_ms == Some(u32::MAX) {
                    l.end_ms = None;
                }
                l
            } else {
                RawLine::timed(rest.trim(), t, None)
            };
            l.part = part;
            seq += 1;
            stamped.push((t, seq, l));
        }
    }
    if stamped.is_empty() {
        raw.lines = untimed;
        return Ok(raw);
    }
    stamped.sort_by_key(|x| (x.0, x.1));
    raw.lines = super::join_rows(stamped.into_iter().map(|x| x.2).collect());
    // An open last word lasts until the next line.
    let starts: Vec<u32> = raw.lines.iter().map(|l| l.start_ms.unwrap_or(0)).collect();
    for (i, l) in raw.lines.iter_mut().enumerate() {
        if let Some(w) = l.words.last_mut()
            && w.end_ms == u32::MAX
        {
            let cap = w.start_ms.saturating_add(3000);
            w.end_ms = starts[i + 1..]
                .iter()
                .copied()
                .find(|&s| s > w.start_ms)
                .map_or(cap, |s| s.min(cap));
            l.end_ms = Some(w.end_ms);
        }
    }
    // Blank rows only mark an end.
    for i in 1..raw.lines.len() {
        if raw.lines[i].text.trim().is_empty() {
            let t = raw.lines[i].start_ms;
            let p = &mut raw.lines[i - 1];
            if p.end_ms.is_none() && !p.text.is_empty() {
                p.end_ms = t;
            }
        }
    }
    raw.lines.retain(|l| !l.text.trim().is_empty());
    apply_offset(&mut raw, offset);
    Ok(raw)
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::new();
    write_header(raw, &mut out);
    for (i, l) in raw.lines.iter().enumerate() {
        let s = l.start_ms.unwrap_or(0);
        out.push_str(&format!("[{}]{}\n", lrc_clock(s), l.text.trim()));
        for t in l.translations.values() {
            out.push_str(&format!("[{}]{}\n", lrc_clock(s), t.replace('\n', " ")));
        }
        end_marker(raw, i, &mut out);
    }
    out
}

/// A blank row where a line ends, when nothing else follows soon.
pub(super) fn end_marker(raw: &RawLyrics, i: usize, out: &mut String) {
    if let Some(e) = raw.lines[i].end_ms {
        let next = raw.lines.get(i + 1).and_then(|n| n.start_ms);
        if next.is_none_or(|n| n > e.saturating_add(1000)) {
            out.push_str(&format!("[{}]\n", lrc_clock(e)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variants() {
        let r = parse("[ti:歌]\n[offset:500]\n[00:02.00][00:10.5]一起走\n[00:05.00]再見\n[00:05.00]goodbye\n[00:07.00]\n").unwrap();
        assert_eq!(r.title.as_deref(), Some("歌"));
        assert_eq!(
            r.lines.iter().map(|l| l.start_ms.unwrap()).collect::<Vec<_>>(),
            [1500, 4500, 10_000]
        );
        assert_eq!(r.lines[1].translations["und"], "goodbye");
        assert_eq!(r.lines[1].end_ms, Some(6500));
    }
    #[test]
    fn bracket_word_tags() {
        let r =
            parse("[00:01.00]你[00:01.50]好[00:02.00]\n[00:03.00]v2: <00:03.00>hey <00:03.40>you")
                .unwrap();
        assert_eq!(r.lines[0].text, "你好");
        assert_eq!((r.lines[0].words[1].start_ms, r.lines[0].words[1].end_ms), (1500, 2000));
        assert_eq!(r.lines[1].part, Some(Part::B));
        assert_eq!(r.lines[1].words.len(), 2);
    }
}
