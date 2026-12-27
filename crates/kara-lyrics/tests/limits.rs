//! Crafted lyrics must not exhaust memory or time, and real ones must not be refused.
//! Sizes are scaled so that the unfixed code fails an assertion instead of the machine.

use kara_core::Lang;
use kara_lyrics::{
    HeardSegment, HeardToken, LyricFormat, RawLine, RawLyrics, RawWord, SyncLevel,
    formats::{parse, parse_auto, write},
    verify,
    verify::{Cancel, Reason, Verdict, VerifyOptions, verify_with},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Instant,
};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
// SAFETY: every call is passed on to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(LIVE.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

/// One test at a time, so that a peak belongs to it.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Result and extra megabytes needed at the worst moment.
fn cost<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let r = f();
    (r, PEAK.load(Relaxed).saturating_sub(before) >> 20)
}

fn heard(words: &[String]) -> Vec<HeardSegment> {
    words
        .chunks(8)
        .enumerate()
        .map(|(i, w)| {
            let s = i as u32 * 4000;
            let tokens = w
                .iter()
                .enumerate()
                .map(|(k, t)| HeardToken {
                    text: t.clone(),
                    start_ms: s + k as u32 * 400,
                    end_ms: s + k as u32 * 400 + 380,
                    confidence: 0.9,
                })
                .collect();
            HeardSegment {
                start_ms: s,
                end_ms: s + 3500,
                text: w.join(" "),
                tokens,
                lang: Lang::En,
            }
        })
        .collect()
}

/// Different made-up words.
fn words(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            let (mut i, mut s) = (i, String::new());
            for _ in 0..4 {
                s.push(b"bdfgklmnprstvz"[i % 14] as char);
                i /= 14;
                s.push(b"aeiou"[i % 5] as char);
                i /= 5;
            }
            s
        })
        .collect()
}

#[test]
fn many_time_tags_on_one_row() {
    let _one = alone();
    // 14 KB of tags and 10 KB of text: 20 MB of copies.
    let row = format!("{}{}", "[1:1]".repeat(2000), "x".repeat(10_000));
    let (r, mb) = cost(|| parse_auto(&row));
    assert!(mb < 5, "{mb} MB for {} bytes", row.len());
    assert!(r.is_err());
    // Many rows that are each harmless.
    let rows = format!("{}{}\n", "[1:1]".repeat(40), "x".repeat(400)).repeat(800);
    let (r, mb) = cost(|| parse_auto(&rows));
    assert!(mb < 10, "{mb} MB for {} bytes", rows.len());
    assert!(r.is_err());
    // A chorus written once for all its times is ordinary.
    assert_eq!(
        parse_auto(&format!(
            "{}副歌的一行\n[9:00]另一行",
            (1..9).map(|m| format!("[0{m}:00.00]")).collect::<String>()
        ))
        .unwrap()
        .lines
        .len(),
        9
    );
}

#[test]
fn every_format_refuses_oversized_text() {
    let _one = alone();
    use LyricFormat::*;
    for (f, unit) in [
        (Plain, "lalala\n"),
        (Lrc, "[00:01.00]lalala\n"),
        (Elrc, "[00:01.00]<00:01.00>la<00:02.00>\n"),
        (Yrc, "[0,100](0,100,0)la\n"),
        (Qrc, "[0,100]la(0,100)\n"),
        (Krc, "[0,100]<0,100,0>la\n"),
        (Ttml, "<p begin=\"1s\" end=\"2s\">la</p>\n"),
        (Ass, "Dialogue: 0,0:00:01.00,0:00:02.00,A,,0,0,0,,la\n"),
        (Srt, "1\n00:00:01,000 --> 00:00:02,000\nla\n\n"),
        (UltraStar, ": 0 1 0 la\n- 1\n"),
    ] {
        let head = match f {
            Ttml => "<tt xmlns=\"http://www.w3.org/ns/ttml\"><body><div>",
            UltraStar => "#TITLE:t\n#BPM:300\n",
            _ => "",
        };
        // About 4 MB, as a tag in an audio file could hold.
        let text = format!("{head}{}", unit.repeat(4_000_000 / unit.len()));
        let (r, mb) = cost(|| parse(&text, f));
        assert!(r.is_err(), "{f:?}");
        assert!(mb < 2, "{f:?}: {mb} MB");
        // Small enough as a file, far too many lines for a song.
        // LRC and ASS rows at the same time are translations of one line, so each needs its own.
        let rows: String = (0..5000)
            .map(|i| {
                unit.replacen("[00:01.00]", &format!("[{:02}:{:02}.00]", i / 60, i % 60), 1)
                    .replacen("0,0:00:01.00", &format!("0,0:{:02}:{:02}.00", i / 60, i % 60), 1)
            })
            .collect();
        let text = format!("{head}{rows}");
        assert!(parse(&text, f).is_err(), "{f:?}: 5000 lines");
        // One endless line.
        let long = unit.replacen("la", &"la".repeat(2000), 1);
        assert!(parse(&format!("{head}{long}"), f).is_err(), "{f:?}: long line");
    }
}

#[test]
fn ttml_does_not_copy_large_names_and_translations() {
    let _one = alone();
    let big = "x".repeat(20_000);
    let texts: String = (0..200)
        .map(|i| {
            format!(
                "<translation xml:lang=\"l{i}\"><text for=\"L1\">{}</text></translation>",
                "y".repeat(600)
            )
        })
        .collect();
    let rows = "<p begin=\"1s\" end=\"2s\" ttm:agent=\"v1\" itunes:key=\"L1\">la</p>".repeat(1500);
    let text = format!(
        "<tt xmlns=\"http://www.w3.org/ns/ttml\"><head><agent xml:id=\"v1\" type=\"person\"><name>{big}</name></agent>{texts}</head><body><div>{rows}</div></body></tt>"
    );
    let (r, mb) = cost(|| parse_auto(&text));
    assert!(mb < 30, "{mb} MB for {} bytes", text.len());
    if let Ok(r) = r {
        assert!(r.lines.iter().all(|l| l.singer.as_ref().is_none_or(|s| s.chars().count() <= 500)
            && l.translations.values().all(|t| t.chars().count() <= 500)));
    }
    // Sections inside sections list each line once.
    let nested = format!(
        "<tt xmlns=\"http://www.w3.org/ns/ttml\"><body>{}<p begin=\"1s\" end=\"2s\">la</p>{}</body></tt>",
        "<div>".repeat(20),
        "</div>".repeat(20)
    );
    assert_eq!(parse_auto(&nested).unwrap().lines.len(), 1);
}

#[test]
fn many_different_words_do_not_fill_a_table() {
    let _one = alone();
    let w = words(9000);
    let raw = RawLyrics {
        lines: w.chunks(8).map(|c| RawLine::text(c.join(" "))).collect(),
        ..Default::default()
    };
    let sung = heard(&w[..400]);
    let t = Instant::now();
    let (v, mb) = cost(|| verify(&raw, &sung, Lang::En));
    println!("9000 words: {mb} MB, {} ms, score {:.3}", t.elapsed().as_millis(), v.score);
    assert!(mb < 120, "{mb} MB");
}

#[test]
fn oversized_comparisons_are_refused() {
    let _one = alone();
    let w = words(20_000);
    let raw = RawLyrics {
        lines: w.chunks(8).map(|c| RawLine::text(c.join(" "))).collect(),
        ..Default::default()
    };
    let sung = heard(&w[..10_000]);
    let (v, mb) = cost(|| verify(&raw, &sung, Lang::En));
    assert_eq!((v.reason, v.verdict), (Reason::TooLarge, Verdict::Reject));
    assert!(mb < 120, "{mb} MB");
    assert_eq!((v.matches.len(), v.heard.len()), (raw.lines.len(), v.lines.len()));
}

/// Stops at whichever question it is told to, in every phase.
#[test]
fn comparisons_can_be_cancelled() {
    let _one = alone();
    let w = words(600);
    let raw = RawLyrics {
        lines: w.chunks(8).map(|c| RawLine::text(c.join(" "))).collect(),
        ..Default::default()
    };
    let sung = heard(&w);
    let asked = Arc::new(AtomicUsize::new(0));
    let run = |stop_at: usize| {
        asked.store(0, Relaxed);
        let n = asked.clone();
        let cancel = Cancel::when(move || n.fetch_add(1, Relaxed) >= stop_at);
        let v = verify_with(&raw, &sung, Lang::En, &VerifyOptions { cancel, ..Default::default() });
        (v, asked.load(Relaxed))
    };
    let (v, all) = run(usize::MAX);
    assert_ne!(v.reason, Reason::Cancelled);
    assert!(all > 1000, "asked {all} times");
    for i in 0..20 {
        let at = all * i / 20;
        let (v, n) = run(at);
        assert_eq!((v.reason, v.lines.len()), (Reason::Cancelled, 0), "at {at} of {all}");
        assert!(n < at + 20, "asked {n} times after stopping at {at}");
    }
}

/// As long and dense as a song gets: 300 lines of 22 timed syllables with a translation.
/// The largest file in the AMLL database is 213 KB with 196 lines, the longest line has 59
/// characters and 23 words.
#[test]
fn long_real_songs_fit() {
    let _one = alone();
    let w = words(1200);
    let lines = (0..300)
        .map(|i| {
            let ws: Vec<RawWord> = (0..22)
                .map(|k| RawWord {
                    text: format!("{} ", w[(i * 7 + k * 13) % 1200]),
                    start_ms: i as u32 * 4000 + k as u32 * 170,
                    end_ms: i as u32 * 4000 + k as u32 * 170 + 160,
                    ..Default::default()
                })
                .collect();
            let mut l = RawLine {
                text: ws.iter().map(|w| w.text.as_str()).collect(),
                start_ms: Some(i as u32 * 4000),
                end_ms: Some(i as u32 * 4000 + 3730),
                words: ws,
                ..Default::default()
            };
            l.translations.insert("zh-Hans".into(), "譯文".repeat(60));
            l
        })
        .collect();
    let raw = RawLyrics { lines, sync: SyncLevel::Word, ..Default::default() };
    use LyricFormat::*;
    for f in [Plain, Lrc, Elrc, Yrc, Qrc, Krc, Ttml, Ass, Srt, UltraStar] {
        let text = write(&raw, f).unwrap();
        let back = parse(&text, f).unwrap_or_else(|e| panic!("{f:?}, {} bytes: {e}", text.len()));
        println!("{f:?}: {} bytes, {} lines", text.len(), back.lines.len());
        assert_eq!(back.lines.len(), 300, "{f:?}");
    }
}
