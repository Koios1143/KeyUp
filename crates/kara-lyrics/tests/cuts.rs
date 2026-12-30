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
            let lines: Vec<String> =
                [&a[..10], &a[10..17], chorus, &b[..6], chorus, &b[10..17], chorus, chorus]
                    .concat();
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
            (l.start_ms, l.end_ms) =
                (l.start_ms.map(|t| t - from + at), l.end_ms.map(|t| t - from + at));
            out.lines.push(l);
        }
        at = out.lines.last().unwrap().end_ms.unwrap() + 700;
    }
    (out, at + 4000)
}

fn text(l: &kara_core::Line) -> String {
    l.tokens.iter().map(|t| t.text.as_str()).collect()
}
fn check(
    s: &RawLyrics,
    sung: &RawLyrics,
    len: u32,
    lang: Lang,
    noise: f32,
    seed: u64,
) -> Verification {
    let heard = hear(sung, lang, Asr { lost_lines: 0.0, ..Asr::noisy(noise) }, seed);
    verify_with(s, &heard, lang, &VerifyOptions { duration_ms: Some(len), ..Default::default() })
}

// One range is one piece.
#[allow(clippy::single_range_in_vec_init)]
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
                        let (want, got): (Vec<String>, Vec<String>) = (
                            sung.lines.iter().map(|l| l.text.clone()).collect(),
                            v.lines.iter().map(text).collect(),
                        );
                        // A chorus is the same text wherever it is taken from.
                        let extra = got.iter().filter(|g| !want.contains(g)).count();
                        let lost = want.iter().filter(|w| !got.contains(w)).count();
                        low = low.min(v.score);
                        let tolerated = if noise == 0.0 { 0 } else { 1 };
                        if v.verdict == Verdict::Reject
                            || extra > tolerated
                            || lost > tolerated
                            || got.len().abs_diff(want.len()) > tolerated
                        {
                            bad.push(format!("{lang:?} {i} {name}, noise {noise}, timed {}: {:?} score {:.2} density {:.2} heard {:.2}, {} lines of {}, {lost} lost, {extra} extra, order {:?}", raw.lines[0].start_ms.is_some(), v.verdict, v.score, v.density, v.heard_coverage, got.len(), want.len(), got.iter().map(|g| full.lines.iter().position(|l| l.text == *g)).collect::<Vec<_>>()));
                        }
                    }
                }
            }
        }
    }
    println!("lowest score of a right cut: {low:.2}; {} of {} bad", bad.len(), 5 * 5 * 3 * 3 * 2);
    // With four of ten words misheard, two lines of a chorus can be too garbled to tell that they
    // were sung.
    assert!(bad.len() <= 3 && bad.iter().all(|b| b.contains("noise 0.4")), "{bad:#?}");
}

#[test]
fn a_part_of_another_song_is_rejected() {
    let mut bad = vec![];
    let (mut n, mut top, mut dense, mut ears) = (0, 0f32, 0f32, 0f32);
    for lang in LANGS {
        let all = long_songs(lang, 8);
        for (i, s) in all.iter().enumerate() {
            for (name, parts) in &CUTS {
                let (sung, len) = cut(s, parts);
                for noise in [0.0, 0.3, 0.4] {
                    let heard = hear(&sung, lang, Asr::noisy(noise), i as u64 + 5);
                    for (j, raw) in all.iter().enumerate().filter(|(j, _)| *j != i) {
                        let v = verify_with(
                            raw,
                            &heard,
                            lang,
                            &VerifyOptions { duration_ms: Some(len), ..Default::default() },
                        );
                        n += 1;
                        (top, dense, ears) =
                            (top.max(v.score), dense.max(v.density), ears.max(v.heard_coverage));
                        if v.verdict != Verdict::Reject {
                            bad.push(format!("{lang:?}: {name} of {i}, lyrics {j}, noise {noise}: score {:.2} density {:.2} heard {:.2}", v.score, v.density, v.heard_coverage))
                        }
                    }
                }
            }
        }
    }
    println!("{n} wrong pairs: highest score {top:.2}, density {dense:.2}, heard {ears:.2}");
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A choir over the lead: a few lines are not understood, and the words of the first turn up much
/// later, all at once.
#[test]
fn a_line_heard_in_the_wrong_place_stays_where_the_source_has_it() {
    for lang in [Lang::Ja, Lang::En, Lang::Zh] {
        for s in long_songs(lang, 4) {
            let mut wrong = s.clone();
            let at = s.lines[25].start_ms.unwrap() - 1400;
            (wrong.lines[20].start_ms, wrong.lines[20].end_ms) = (Some(at), Some(at + 1200));
            for w in &mut wrong.lines[20].words {
                (w.start_ms, w.end_ms) = (at, at + 1200)
            }
            let mut sung = RawLyrics { lines: vec![], ..s.clone() };
            sung.lines.extend(wrong.lines[..20].iter().cloned());
            sung.lines.push(wrong.lines[20].clone());
            sung.lines.extend(wrong.lines[25..].iter().cloned());
            let v = verify_with(
                &s,
                &hear(&sung, lang, Asr::noisy(0.1), 5),
                lang,
                &VerifyOptions::default(),
            );
            assert_eq!(v.verdict, Verdict::Accept, "{lang:?}");
            let offset = v.pieces[0].offset_ms as i64;
            for l in &s.lines[19..27] {
                let want = l.start_ms.unwrap() as i64 + offset;
                assert!(
                    v.lines.iter().any(|x| (x.start_ms as i64 - want).abs() < 900),
                    "{lang:?} {want} {:?}",
                    v.lines.iter().map(|x| x.start_ms).collect::<Vec<_>>()
                );
            }
        }
    }
}

#[test]
fn the_name_above_the_lyrics_is_not_sung() {
    for lang in LANGS {
        let sung = &long_songs(lang, 1)[0];
        let mut raw = sung.clone();
        raw.title = Some("Rainy Harbour (TV size)".into());
        let mut first = raw.lines[0].clone();
        (first.text, first.start_ms, first.end_ms) =
            ("Rainy Harbour".into(), Some(0), raw.lines[0].start_ms);
        first.words.clear();
        raw.lines.insert(0, first);
        let len = sung.lines.last().unwrap().end_ms.unwrap() + 4000;
        let v = check(&raw, sung, len, lang, 0.0, 3);
        assert_eq!((v.verdict, text(&v.lines[0])), (Verdict::Accept, sung.lines[0].text.clone()));
        // Another line that was not recognised stays.
        raw.lines[0].text = "Lanterns".into();
        assert_eq!(text(&check(&raw, sung, len, lang, 0.0, 3).lines[0]), "Lanterns");
    }
}
