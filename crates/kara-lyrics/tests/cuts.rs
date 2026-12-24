//! Recordings that contain a part of the song: TV size, short versions, medleys of its sections.
//! Databases have the full lyrics only, so what is really sung has to decide.
//! `cargo test -p kara-lyrics --test cuts -- --nocapture` prints the scores.

mod common;
use common::*;
use kara_core::Lang;
use kara_lyrics::{RawLyrics, Verdict, Verification, VerifyOptions, verify_with};

/// Four to five minutes: three verses with choruses, then two more of both with other words.
fn long_songs(lang: Lang, n: usize) -> Vec<RawLyrics> {
    let t = texts(lang, n * 2, 0);
    let generated = &t[t.len() - n * 2..];
    (0..n)
        .map(|i| {
            let (a, b) = (&generated[i * 2], &generated[i * 2 + 1]);
            let chorus = &a[6..10];
            let lines: Vec<String> = [&a[..10], &a[10..17], chorus, &b[..6], chorus, &b[10..17], chorus, chorus].concat();
            timed(&lines, lang, i as u64 + 40)
        })
        .collect()
}

/// The recording with only these lines, closed up, starting 5 s in.
fn cut(s: &RawLyrics, parts: &[std::ops::Range<usize>]) -> (RawLyrics, u32) {
    let mut out = RawLyrics { lines: vec![], ..s.clone() };
    let mut at = 5000;
    for r in parts {
        let from = s.lines[r.start].start_ms.unwrap();
        for l in &s.lines[r.clone()] {
            let mut l = l.clone();
            (l.start_ms, l.end_ms) = (l.start_ms.map(|t| t - from + at), l.end_ms.map(|t| t - from + at));
            out.lines.push(l);
        }
        at = out.lines.last().unwrap().end_ms.unwrap() + 700;
    }
    (out, at + 4000)
}

fn text(l: &kara_core::Line) -> String {
    l.tokens.iter().map(|t| t.text.as_str()).collect()
}
fn check(s: &RawLyrics, sung: &RawLyrics, len: u32, lang: Lang, noise: f32, seed: u64) -> Verification {
    let heard = hear(sung, lang, Asr { lost_lines: 0.0, ..Asr::noisy(noise) }, seed);
    verify_with(s, &heard, lang, &VerifyOptions { duration_ms: Some(len), ..Default::default() })
}

const CUTS: [(&str, &[std::ops::Range<usize>]); 4] = [
    ("first verse and chorus", &[0..10]),
    ("first verse, last chorus", &[0..6, 42..46]),
    ("first verse and chorus, last chorus", &[0..10, 42..46]),
    ("chorus only", &[17..21]),
];

#[test]
fn only_the_sung_lines_remain() {
    let mut bad = vec![];
    let mut low: f32 = 1.0;
    for lang in LANGS {
        for (i, full) in long_songs(lang, 5).iter().enumerate() {
            for (name, parts) in &CUTS[..3] {
                let (sung, len) = cut(full, parts);
                for noise in [0.0, 0.25, 0.4] {
                    for raw in [full.clone(), untimed(full)] {
                        let v = check(&raw, &sung, len, lang, noise, i as u64 + 3);
                        let (want, got): (Vec<String>, Vec<String>) = (sung.lines.iter().map(|l| l.text.clone()).collect(), v.lines.iter().map(text).collect());
                        // A chorus is the same text wherever it is taken from.
                        let extra = got.iter().filter(|g| !want.contains(g)).count();
                        let lost = want.iter().filter(|w| !got.contains(w)).count();
                        low = low.min(v.score);
                        let tolerated = if noise == 0.0 { 0 } else { 1 };
                        if v.verdict == Verdict::Reject || extra > tolerated || lost > tolerated || got.len().abs_diff(want.len()) > tolerated {
                            bad.push(format!("{lang:?} {i} {name}, noise {noise}, timed {}: {:?} score {:.2} density {:.2} heard {:.2}, {} lines of {}, {lost} lost, {extra} extra, order {:?}", raw.lines[0].start_ms.is_some(), v.verdict, v.score, v.density, v.heard_coverage, got.len(), want.len(), got.iter().map(|g| full.lines.iter().position(|l| l.text == *g)).collect::<Vec<_>>()));
                        }
                    }
                }
            }
        }
    }
    println!("lowest score of a right cut: {low:.2}; {} of {} bad", bad.len(), 5 * 5 * 3 * 3 * 2);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn a_part_of_another_song_is_rejected() {
    let mut bad = vec![];
    let (mut n, mut top, mut dense, mut ears) = (0, 0f32, 0f32, 0f32);
    for lang in LANGS {
        let all = long_songs(lang, 14);
        for (i, s) in all.iter().enumerate() {
            for (name, parts) in &CUTS {
                let (sung, len) = cut(s, parts);
                for noise in [0.0, 0.3] {
                    let heard = hear(&sung, lang, Asr::noisy(noise), i as u64 + 5);
                    for (j, raw) in all.iter().enumerate().filter(|(j, _)| *j != i) {
                        let v = verify_with(raw, &heard, lang, &VerifyOptions { duration_ms: Some(len), ..Default::default() });
                        n += 1;
                        (top, dense, ears) = (top.max(v.score), dense.max(v.density), ears.max(v.heard_coverage));
                        if v.verdict != Verdict::Reject { bad.push(format!("{lang:?}: {name} of {i}, lyrics {j}, noise {noise}: score {:.2} density {:.2} heard {:.2}", v.score, v.density, v.heard_coverage)) }
                    }
                }
            }
        }
    }
    println!("{n} wrong pairs: highest score {top:.2}, density {dense:.2}, heard {ears:.2}");
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn zz_dbg() {
    for (lang, i, c, noise, timed) in [(Lang::En, 3, 2, 0.25, true), (Lang::Yue, 1, 2, 0.0, true), (Lang::Ja, 1, 1, 0.0, true), (Lang::Yue, 2, 2, 0.4, true)] {
        let full = &long_songs(lang, 5)[i];
        let (sung, len) = cut(full, CUTS[c].1);
        let raw = if timed { full.clone() } else { untimed(full) };
        let v = check(&raw, &sung, len, lang, noise, i as u64 + 3);
        println!("{lang:?} {i} pieces {:?}", v.pieces);
        for m in v.matches.iter().filter(|m| m.heard_start_ms.is_some()) { println!("  raw {} conf {:.2} {:?}-{:?}", m.line, m.confidence, m.heard_start_ms, m.heard_end_ms) }
        println!("  dropped {:?}", v.dropped);
        for l in &v.lines { println!("  line {}-{} {:.2} raw {:?}", l.start_ms, l.end_ms, l.confidence, full.lines.iter().position(|x| x.text == text(l))) }
        for l in &sung.lines { print!("{:?} ", l.start_ms) }
        println!();
    }
}
