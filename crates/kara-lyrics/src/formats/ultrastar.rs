//! UltraStar `.txt`: syllables with beats and pitches, line breaks, duets (`P1`/`P2`).
use super::limits::{MAX_LINES, too_large};
use crate::{
    error::{LyricsError, Result},
    types::{RawLine, RawLyrics, RawWord},
};
use kara_core::{Note, Part};

/// UltraStar pitch 0 is C4.
const BASE_MIDI: f32 = 60.0;

pub(super) fn parse(text: &str) -> Result<RawLyrics> {
    let bad = |s: &str| LyricsError::Parse(format!("ultrastar: {s}"));
    let mut raw = RawLyrics::default();
    let (mut bpm, mut gap, mut relative) = (0f64, 0f64, false);
    // (line, notes with token index)
    let mut lines: Vec<(RawLine, Vec<Note>)> = Vec::new();
    let mut words: Vec<RawWord> = Vec::new();
    let mut notes: Vec<Note> = Vec::new();
    let mut voice = Part::A;
    let mut duet = false;
    let mut base = 0i64;
    fn flush(
        lines: &mut Vec<(RawLine, Vec<Note>)>,
        words: &mut Vec<RawWord>,
        notes: &mut Vec<Note>,
        voice: Part,
    ) {
        if words.is_empty() {
            notes.clear();
            return;
        }
        let mut l = RawLine::from_words(std::mem::take(words));
        l.part = Some(voice);
        l.trim();
        lines.push((l, std::mem::take(notes)));
    }
    for line in text.lines() {
        // Both voices of a duet, before lines sung together are merged.
        if lines.len() > MAX_LINES * 2 {
            return Err(too_large("too many lines"));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = line.strip_prefix('#').and_then(|l| l.split_once(':')) {
            let v = v.trim();
            let num = || v.replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite());
            match k.trim().to_ascii_uppercase().as_str() {
                "TITLE" => raw.title = Some(v.into()),
                "ARTIST" => raw.artist = Some(v.into()),
                "ALBUM" => raw.album = Some(v.into()),
                "BPM" => bpm = num().unwrap_or(0.0),
                "GAP" => gap = num().unwrap_or(0.0),
                "RELATIVE" => relative = v.eq_ignore_ascii_case("yes"),
                k => raw.meta(k.to_ascii_lowercase(), v),
            }
            continue;
        }
        let Some(kind) = line.trim_start().chars().next() else { continue };
        if kind == 'P' {
            flush(&mut lines, &mut words, &mut notes, voice);
            duet = true;
            base = 0;
            voice = match line.trim().trim_start_matches('P').trim() {
                "1" => Part::A,
                "2" => Part::B,
                _ => Part::All,
            };
            continue;
        }
        if kind == 'E' {
            flush(&mut lines, &mut words, &mut notes, voice);
            if !duet {
                break;
            }
            continue;
        }
        if !matches!(kind, ':' | '*' | 'F' | 'R' | 'G' | '-') {
            continue;
        }
        if bpm.is_nan() || bpm <= 0.0 {
            return Err(bad("missing or invalid #BPM"));
        }
        let ms = |beat: i64| {
            (gap + beat as f64 * 15_000.0 / bpm).clamp(0.0, 36_000_000.0).round() as u32
        };
        let rest = &line.trim_start()[1..];
        if kind == '-' {
            flush(&mut lines, &mut words, &mut notes, voice);
            if relative {
                let n: Vec<i64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                base = base.saturating_add(n.get(1).or(n.first()).copied().unwrap_or(0));
            }
            continue;
        }
        // `: beat length pitch text` – exactly one space before the text; more belong to it.
        let mut it = rest.trim_start().splitn(4, ' ');
        let (Some(Ok(b)), Some(Ok(len)), Some(Ok(pitch))) = (
            it.next().map(str::parse::<i64>),
            it.next().map(str::parse::<i64>),
            it.next().map(str::parse::<i64>),
        ) else {
            continue;
        };
        let syl = it.next().unwrap_or("");
        let (s, e) =
            (ms(base.saturating_add(b)), ms(base.saturating_add(b).saturating_add(len.max(0))));
        let held = syl.trim() == "~" || (syl.trim().is_empty() && !words.is_empty());
        if held && let Some(w) = words.last_mut() {
            w.end_ms = e;
            if syl.ends_with(' ') && !w.text.ends_with(' ') {
                w.text.push(' ');
            }
        } else {
            if syl.starts_with(' ')
                && let Some(w) = words.last_mut()
                && !w.text.ends_with(' ')
            {
                w.text.push(' ');
            }
            let t = syl.trim_start().trim_start_matches('~');
            if t.is_empty() {
                continue;
            }
            words.push(RawWord { text: t.into(), start_ms: s, end_ms: e, ..Default::default() });
        }
        if matches!(kind, ':' | '*') {
            notes.push(Note {
                start_ms: s,
                end_ms: e,
                midi: BASE_MIDI + pitch.clamp(-60, 67) as f32,
                part: voice,
                line: None,
                token: Some(words.len() as u32 - 1),
                confidence: 1.0,
            });
        }
    }
    flush(&mut lines, &mut words, &mut notes, voice);
    // A line both singers have at the same time is sung together.
    let mut merged: Vec<(RawLine, Vec<Note>)> = Vec::with_capacity(lines.len());
    for (l, mut n) in lines {
        if let Some(m) = merged
            .iter_mut()
            .find(|m| m.0.text == l.text && m.0.start_ms == l.start_ms && m.0.part != l.part)
        {
            m.0.part = Some(Part::All);
            m.1.iter_mut().for_each(|x| x.part = Part::All);
            // The second voice may sing a harmony: keep its notes when they differ.
            n.retain(|x| !m.1.iter().any(|y| y.start_ms == x.start_ms && y.midi == x.midi));
            m.1.extend(n);
        } else {
            merged.push((l, n));
        }
    }
    merged.sort_by_key(|m| m.0.start_ms);
    for (i, (l, n)) in merged.into_iter().enumerate() {
        raw.notes.extend(n.into_iter().map(|x| Note { line: Some(i as u32), ..x }));
        raw.lines.push(l);
    }
    raw.bpm = Some(bpm as f32);
    Ok(raw)
}

/// 600 "UltraStar BPM" = 25 ms per beat.
const BEAT_MS: f64 = 25.0;

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = format!(
        "#TITLE:{}\n#ARTIST:{}\n#CREATOR:karaoke\n",
        raw.title.as_deref().unwrap_or("Untitled"),
        raw.artist.as_deref().unwrap_or("Unknown")
    );
    let gap = raw.lines.iter().filter_map(|l| l.start_ms).min().unwrap_or(0);
    let duet = raw.lines.iter().any(|l| l.part == Some(Part::B));
    if duet {
        out.push_str("#P1:A\n#P2:B\n");
    }
    out.push_str(&format!("#BPM:600\n#GAP:{gap}\n"));
    if duet {
        // The format has two voices; C sings with A and D with B.
        out.push_str("P1\n");
        voice(raw, gap, |p| matches!(p, Part::A | Part::C | Part::All), Some(Part::A), &mut out);
        out.push_str("P2\n");
        voice(raw, gap, |p| matches!(p, Part::B | Part::D | Part::All), Some(Part::B), &mut out);
    } else {
        voice(raw, gap, |_| true, None, &mut out);
    }
    out.push_str("E\n");
    out
}

fn voice(
    raw: &RawLyrics,
    gap: u32,
    keep: impl Fn(Part) -> bool,
    me: Option<Part>,
    out: &mut String,
) {
    let beat = |ms: u32| ((f64::from(ms) - f64::from(gap)) / BEAT_MS).round().max(0.0) as i64;
    let mut free = 0;
    let mut first = true;
    for (li, l) in raw
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.background && keep(l.part.unwrap_or_default()))
    {
        if !first {
            out.push_str(&format!("- {}\n", free.max(beat(l.start_ms.unwrap_or(0)) - 8)));
        }
        first = false;
        let mut space = false;
        for (ti, w) in super::words_of(l).iter().enumerate() {
            let mut notes: Vec<&Note> = raw
                .notes
                .iter()
                .filter(|n| {
                    n.line == Some(li as u32)
                        && n.token == Some(ti as u32)
                        && (l.part != Some(Part::All)
                            || n.part == Part::All
                            || me.is_none_or(|p| n.part == p))
                })
                .collect();
            notes.sort_by_key(|n| n.start_ms);
            let body = w.text.trim_end();
            let head = format!("{}{body}", if space { " " } else { "" });
            space = body.len() < w.text.len();
            if notes.is_empty() {
                let b = beat(w.start_ms).max(free);
                free = beat(w.end_ms).max(b + 1);
                out.push_str(&format!("F {b} {} 0 {head}\n", free - b));
            }
            for (k, n) in notes.iter().enumerate() {
                let b = beat(n.start_ms).max(free);
                free = beat(n.end_ms).max(b + 1);
                out.push_str(&format!(
                    ": {b} {} {} {}\n",
                    free - b,
                    (n.midi - BASE_MIDI).round() as i32,
                    if k == 0 { &head } else { "~" }
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{LyricFormat, detect, testkit::with_notes};

    #[test]
    fn round_trip_with_notes_and_duet() {
        let src = with_notes();
        let text = write(&src);
        assert_eq!(detect(&text), LyricFormat::UltraStar);
        let back = parse(&text).unwrap();
        assert_eq!(
            back.lines.iter().map(|l| (l.text.clone(), l.part)).collect::<Vec<_>>(),
            src.lines.iter().map(|l| (l.text.clone(), l.part)).collect::<Vec<_>>(),
            "{text}"
        );
        assert_eq!(back.notes.len(), src.notes.len(), "{text}");
        for (a, b) in src.notes.iter().zip(&back.notes) {
            assert!(
                a.midi == b.midi
                    && a.part == b.part
                    && a.line == b.line
                    && a.token == b.token
                    && a.start_ms.abs_diff(b.start_ms) <= 13
                    && a.end_ms.abs_diff(b.end_ms) <= 13,
                "{a:?} {b:?}"
            );
        }
    }
    #[test]
    fn held_notes_and_spacing() {
        let r = parse("#TITLE:t\n#ARTIST:a\n#BPM:300,0\n#GAP:1000\n: 0 4 0 Hel\n: 4 4 2 lo\n: 8 4 4 ~\n* 14 2 5  world\n- 18\nF 20 4 0 hey\nE\n").unwrap();
        assert_eq!(r.lines[0].text, "Hello world");
        assert_eq!((r.lines[0].words[1].start_ms, r.lines[0].words[1].end_ms), (1200, 1600));
        assert_eq!(r.notes.iter().map(|n| n.token.unwrap()).collect::<Vec<_>>(), [0, 1, 1, 2]);
        assert_eq!(r.lines.len(), 2);
    }
}
