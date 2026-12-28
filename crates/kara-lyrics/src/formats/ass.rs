//! ASS subtitles with karaoke tags (`\k`, `\kf`, `\ko`, `\K`).
use super::{settle_spaces, words_of};
use crate::types::{RawLine, RawLyrics, RawWord};
use kara_core::Part;
use regex::Regex;
use std::sync::LazyLock;

static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{[^}]*\}").expect("ass block"));
static K: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:kf|ko|K|k)\s*(\d+(?:\.\d+)?)").expect("ass k"));

fn time(s: &str) -> Option<u32> {
    super::parse_clock(s)
}

struct Event {
    line: RawLine,
    style: String,
    effect: String,
}

fn event(rest: &str) -> Option<Event> {
    let f: Vec<&str> = rest.splitn(10, ',').collect();
    if f.len() < 10 {
        return None;
    }
    let (s, e) = (time(f[1])?, time(f[2])?);
    let mut words: Vec<RawWord> = Vec::new();
    let mut at = f64::from(s);
    let mut len = 0f64;
    let mut timed = false;
    let mut from = 0;
    let body = f[9].replace("\\N", " ").replace("\\n", " ").replace("\\h", " ");
    let mut push = |text: &str, at: f64, len: f64, timed: bool| {
        if !text.is_empty() {
            words.push(RawWord {
                text: text.into(),
                start_ms: at.round() as u32,
                end_ms: if timed { (at + len).round() as u32 } else { e },
                ..Default::default()
            });
        }
    };
    for b in BLOCK.find_iter(&body) {
        let ks: Vec<f64> =
            K.captures_iter(b.as_str()).filter_map(|c| c[1].parse::<f64>().ok()).collect();
        if ks.is_empty() {
            // Styling inside a syllable: keep the text, drop the tag.
            if from < b.start() {
                push(&body[from..b.start()], at, len, timed);
                at += len;
                len = 0.0;
            }
            from = b.end();
            continue;
        }
        push(&body[from..b.start()], at, len, timed);
        at += len;
        timed = true;
        for k in &ks[..ks.len() - 1] {
            at += k * 10.0;
        }
        len = ks[ks.len() - 1] * 10.0;
        from = b.end();
    }
    push(&body[from..], at, len, timed);
    settle_spaces(&mut words);
    let mut line = if timed {
        RawLine::from_words(words)
    } else {
        RawLine::text(words.iter().map(|w| w.text.as_str()).collect::<String>())
    };
    line.start_ms = if timed { line.start_ms } else { Some(s) };
    line.end_ms = if timed { line.end_ms } else { Some(e) };
    line.trim();
    let tag = |x: &str| x.split(['-', '_', ' ']).map(str::to_string).collect::<Vec<_>>();
    for t in tag(f[3]).into_iter().chain(tag(f[4])) {
        match t.as_str() {
            "A" => line.part = Some(Part::A),
            "B" => line.part = Some(Part::B),
            "C" => line.part = Some(Part::C),
            "D" => line.part = Some(Part::D),
            "All" => line.part = Some(Part::All),
            "BG" => line.background = true,
            _ => {}
        }
    }
    if !f[4].trim().is_empty() && line.part.is_none() {
        line.singer = Some(f[4].trim().into());
    }
    Some(Event { line, style: f[3].trim().to_lowercase(), effect: f[8].trim().to_lowercase() })
}

pub(super) fn parse(text: &str) -> RawLyrics {
    let mut raw = RawLyrics::default();
    let mut events = Vec::new();
    let mut comments = Vec::new();
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("Dialogue:") {
            events.extend(event(r));
        } else if let Some(r) = l.strip_prefix("Comment:") {
            comments.extend(event(r));
        } else if let Some(t) = l.strip_prefix("Title:") {
            raw.title = Some(t.trim().into()).filter(|t: &String| !t.is_empty());
        } else if let Some(t) = l.strip_prefix("Original Script:") {
            raw.artist = Some(t.trim().into()).filter(|t: &String| !t.is_empty());
        }
    }
    // Aegisub templates leave the source as comments and generate thousands of fx rows.
    if events.iter().any(|e| e.effect == "fx") {
        events.retain(|e| e.effect != "fx");
        events.extend(comments.into_iter().filter(|c| c.effect == "karaoke"));
    }
    events.sort_by_key(|e| {
        (
            e.line.start_ms,
            e.style.contains("trans") || e.style.contains("译") || e.style.contains("譯"),
        )
    });
    for e in events {
        if e.line.text.is_empty() {
            continue;
        }
        let trans = e.style.contains("trans") || e.style.contains("译") || e.style.contains("譯");
        if trans
            && let Some(p) =
                raw.lines.iter_mut().rev().find(|p| {
                    p.start_ms.zip(e.line.start_ms).is_some_and(|(a, b)| a.abs_diff(b) <= 50)
                })
        {
            p.translations.insert("und".into(), e.line.text);
            continue;
        }
        raw.lines.push(e.line);
    }
    raw.lines = super::join_rows(std::mem::take(&mut raw.lines));
    raw
}

fn clock(cs: u32) -> String {
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = format!(
        "[Script Info]\nTitle: {}\nOriginal Script: {}\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        raw.title.as_deref().unwrap_or(""),
        raw.artist.as_deref().unwrap_or("")
    );
    for (name, color, size, align) in [
        ("K-A", "&H00FFB45A", 84, 2),
        ("K-B", "&H00A078FF", 84, 2),
        ("K-C", "&H0078DC8C", 84, 2),
        ("K-D", "&H0050C8FF", 84, 2),
        ("K-All", "&H0050E6FF", 84, 2),
        ("K-BG", "&H00D0D0D0", 60, 8),
        ("Translation", "&H00E0E0E0", 48, 2),
    ] {
        out.push_str(&format!("Style: {name},Noto Sans CJK TC,{size},{color},&H00FFFFFF,&H00202020,&H80000000,-1,0,0,0,100,100,0,0,1,4,0,{align},60,60,{},1\n", if name == "Translation" { 40 } else { 100 }));
    }
    out.push_str("\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    let cs = |ms: u32| (ms + 5) / 10;
    let safe = |s: &str| s.replace('{', "｛").replace('}', "｝").replace('\n', " ");
    for l in &raw.lines {
        let part = match l.part.unwrap_or_default() {
            Part::A => "A",
            Part::B => "B",
            Part::C => "C",
            // Files have four voices at most.
            Part::D | Part::E | Part::F | Part::G | Part::H => "D",
            Part::All => "All",
        };
        let style = if l.background { "K-BG".to_string() } else { format!("K-{part}") };
        let words = words_of(l);
        let s = cs(words.first().map_or(0, |w| w.start_ms));
        let e = cs(l.end_ms.unwrap_or(0)).max(cs(words.last().map_or(0, |w| w.end_ms)));
        let mut text = String::new();
        let mut at = s;
        for w in &words {
            let (a, b) = (cs(w.start_ms).max(at), cs(w.end_ms).max(at));
            if a > at {
                text.push_str(&format!("{{\\k{}}}", a - at));
            }
            text.push_str(&format!("{{\\kf{}}}{}", b.saturating_sub(a), safe(&w.text)));
            at = b.max(a);
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},{style},{part},0,0,0,,{text}\n",
            clock(s),
            clock(e)
        ));
        for t in l.translations.values() {
            out.push_str(&format!(
                "Dialogue: 0,{},{},Translation,,0,0,0,,{}\n",
                clock(s),
                clock(e),
                safe(t)
            ));
        }
    }
    out
}
