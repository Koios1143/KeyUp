//! Accept/reject behaviour over synthetic songs and recognition errors.
//! `cargo test -p kara-lyrics --test calibration -- --nocapture` prints the score spread.

mod common;
use common::*;
use kara_core::Lang;
use kara_lyrics::{RawLyrics, Reason, Verdict, verify};

/// `KARA_SEED=n` runs everything on other generated songs and other errors.
fn seed() -> u64 {
    std::env::var("KARA_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn songs(lang: Lang, generated: usize) -> Vec<RawLyrics> {
    texts(lang, generated, seed())
        .iter()
        .enumerate()
        .map(|(i, t)| timed(t, lang, i as u64 + 7))
        .collect()
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p) as usize]
}

#[test]
fn right_lyrics_survive_heavy_noise() {
    let run = |lang: Lang| {
        for noise in [0.0, 0.25, 0.40] {
            let mut scores = Vec::new();
            let mut patched = Vec::new();
            for (i, s) in songs(lang, 14).iter().enumerate() {
                for (k, asr) in [Asr::noisy(noise), Asr { no_tokens: true, ..Asr::noisy(noise) }]
                    .into_iter()
                    .enumerate()
                {
                    let heard = hear(s, lang, asr, (i * 3 + k) as u64 + 1);
                    for raw in [shift(s, 0, 2300), untimed(s)] {
                        let v = verify(&raw, &heard, lang);
                        scores.push(v.score);
                        assert_ne!(
                            v.verdict,
                            Verdict::Reject,
                            "{lang:?} song {i} noise {noise} tokens {k}: {} {:?}",
                            v.score,
                            v.reason
                        );
                        // Kept, but a line was judged cut or added: tolerated when rare.
                        if v.verdict == Verdict::Patch {
                            patched.push(format!("{lang:?} song {i} noise {noise} tokens {k}: dropped {:?}, {} of {} lines", v.dropped, v.lines.len(), s.lines.len()));
                        }
                        if raw.lines[0].start_ms.is_some() {
                            assert!(
                                (v.offset_ms + 2300).abs() < 250,
                                "{lang:?} {i} offset {}",
                                v.offset_ms
                            );
                        }
                        assert!(v.lines.len().abs_diff(s.lines.len()) <= 2);
                        if v.lines.len() != s.lines.len() {
                            continue;
                        }
                        // Rough times: the aligner searches about ±2 s around them.
                        let far = v
                            .lines
                            .iter()
                            .zip(&s.lines)
                            .filter(|(a, b)| a.start_ms.abs_diff(b.start_ms.unwrap()) > 2000)
                            .count();
                        // Without source timing, a line nobody heard next to a break can only be
                        // guessed.
                        let limit =
                            if raw.lines[0].start_ms.is_some() { 1 } else { s.lines.len() / 6 };
                        assert!(
                            far <= limit,
                            "{lang:?} song {i} noise {noise}: {far} lines far off"
                        );
                    }
                }
            }
            assert!(patched.len() <= 2 && (noise > 0.0 || patched.is_empty()), "{patched:#?}");
            println!(
                "{lang:?} noise {noise:.2}: {} patched, right  min {:.3} p10 {:.3} median {:.3}",
                patched.len(),
                percentile(&mut scores, 0.0),
                percentile(&mut scores, 0.1),
                percentile(&mut scores, 0.5)
            );
        }
    };
    std::thread::scope(|s| LANGS.into_iter().for_each(|l| drop(s.spawn(move || run(l)))));
}

#[test]
fn wrong_songs_are_always_rejected() {
    let run = |lang: Lang| {
        let all = songs(lang, 30);
        let mut scores = Vec::new();
        let mut accepted = Vec::new();
        for noise in [0.0, 0.3] {
            for (i, sung) in all.iter().enumerate() {
                let heard = hear(sung, lang, Asr::noisy(noise), i as u64 + 91);
                for (j, raw) in all.iter().enumerate().filter(|(j, _)| *j != i) {
                    let v = verify(raw, &heard, lang);
                    if v.verdict != Verdict::Reject {
                        accepted.push(format!("{lang:?}: sung {i}, lyrics {j}, noise {noise}: score {} lyrics {} heard {}", v.score, v.lyrics_coverage, v.heard_coverage));
                    }
                    scores.push(v.score);
                }
            }
        }
        println!(
            "{lang:?}: {} wrong pairs, median {:.3} p99 {:.3} max {:.3}",
            scores.len(),
            percentile(&mut scores, 0.5),
            percentile(&mut scores, 0.99),
            percentile(&mut scores, 1.0)
        );
        (scores.len(), accepted)
    };
    let results: Vec<_> = std::thread::scope(|s| {
        LANGS.map(|l| s.spawn(move || run(l))).into_iter().map(|t| t.join().unwrap()).collect()
    });
    let accepted: Vec<String> = results.iter().flat_map(|r| r.1.clone()).collect();
    assert!(accepted.is_empty(), "{accepted:#?}");
    assert!(results.iter().map(|r| r.0).sum::<usize>() > 8000);
}

#[test]
fn wrong_songs_in_another_language_are_rejected() {
    for a in LANGS {
        for b in LANGS {
            // Cantonese songs are often written in standard Chinese and share words with Mandarin.
            if a == b {
                continue;
            }
            for (x, y) in songs(a, 3).iter().zip(songs(b, 4).iter().skip(1)) {
                assert_eq!(verify(x, &hear(y, b, Asr::noisy(0.1), 5), a).verdict, Verdict::Reject);
            }
        }
    }
}

#[test]
fn another_edit_becomes_piecewise() {
    for lang in LANGS {
        for (i, s) in songs(lang, 6).iter().enumerate() {
            // The lyrics are timed for a version with a 12 s shorter interlude in the middle.
            let mid = s.lines.len() / 2;
            let raw = shift(s, mid, -12_000);
            let v = verify(&raw, &hear(s, lang, Asr::noisy(0.25), i as u64 + 3), lang);
            assert_eq!(
                (v.verdict, v.reason),
                (Verdict::Patch, Reason::DifferentEdit),
                "{lang:?} {i} {:?} {:?}",
                v.score,
                v.pieces
            );
            assert_eq!(v.pieces.len(), 2, "{lang:?} {i} {:?}", v.pieces);
            assert!(
                v.pieces[1].from.abs_diff(mid) <= 1
                    && v.pieces[0].offset_ms.abs() < 250
                    && (v.pieces[1].offset_ms - 12_000).abs() < 250,
                "{lang:?} {i} {:?}",
                v.pieces
            );
            assert_eq!(v.lines.len(), s.lines.len());
        }
    }
}

#[test]
fn tv_edit_drops_what_was_cut() {
    for lang in LANGS {
        for (i, s) in songs(lang, 6).iter().enumerate().filter(|(_, s)| s.lines.len() >= 14) {
            // Recording: lines 5..11 removed and the rest moved up.
            let (a, b) = (5, 11);
            let gap =
                i64::from(s.lines[b].start_ms.unwrap()) - i64::from(s.lines[a].start_ms.unwrap());
            let mut sung = shift(s, b, -gap);
            sung.lines.drain(a..b);
            let v = verify(
                s,
                &hear(&sung, lang, Asr { lost_lines: 0.0, ..Asr::noisy(0.25) }, i as u64 + 3),
                lang,
            );
            assert_eq!(v.verdict, Verdict::Patch, "{lang:?} {i} {:?} {:?}", v.reason, v.score);
            // A garbled line right at the cut can go either way.
            assert!(
                v.dropped.iter().all(|d| (a - 1..=b).contains(d))
                    && (5..=7).contains(&v.dropped.len()),
                "{lang:?} {i} dropped {:?}",
                v.dropped
            );
        }
    }
}

#[test]
fn missing_repeats_and_reordered_sections() {
    for lang in LANGS {
        // Generated songs have the same four-line chorus three times.
        for (i, s) in songs(lang, 6).iter().enumerate().skip(3) {
            let n = s.lines.len();
            let mut raw = untimed(s);
            raw.lines.truncate(n - 4);
            let v = verify(
                &raw,
                &hear(s, lang, Asr { lost_lines: 0.0, ..Asr::noisy(0.25) }, i as u64),
                lang,
            );
            assert_eq!(v.verdict, Verdict::Patch, "{lang:?} {i} {:?}", v.reason);
            // The one-phrase cliché line may be too short to place on its own.
            assert!(
                v.lines.len() >= n - 2 && v.lines.len() <= n + 1,
                "{lang:?} {i}: {} of {n}",
                v.lines.len()
            );

            // Verse 2 and verse 1 swapped in the source.
            let mut raw = untimed(s);
            raw.lines[..17].rotate_left(10);
            let v = verify(
                &raw,
                &hear(s, lang, Asr { lost_lines: 0.0, ..Asr::noisy(0.15) }, i as u64),
                lang,
            );
            assert_eq!(v.verdict, Verdict::Patch, "{lang:?} {i} {:?}", v.reason);
            let text =
                |l: &kara_core::Line| l.tokens.iter().map(|t| t.text.as_str()).collect::<String>();
            let order: Vec<String> = v.lines.iter().map(text).collect();
            let hits = s.lines.iter().filter(|l| order.contains(&l.text)).count();
            assert!(hits * 10 >= n * 9, "{lang:?} {i}: {hits} of {n}");
            assert!(v.lines.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
        }
    }
}

#[test]
fn half_the_lyrics_are_still_useful() {
    for lang in LANGS {
        for (i, s) in songs(lang, 4).iter().enumerate() {
            let mut raw = s.clone();
            raw.lines.truncate(s.lines.len() / 2);
            let v = verify(
                &raw,
                &hear(s, lang, Asr { lost_lines: 0.0, ..Asr::noisy(0.25) }, i as u64),
                lang,
            );
            assert_eq!(v.verdict, Verdict::Patch, "{lang:?} {i} {} {:?}", v.score, v.reason);
            assert!(
                v.lines.len() * 4 >= s.lines.len() * 3,
                "{lang:?} {i}: {} of {}",
                v.lines.len(),
                s.lines.len()
            );
        }
    }
}

#[test]
fn only_real_differences_become_conflicts() {
    // Two real changes; simplified characters are not.
    let song = timed(&texts(Lang::Zh, 0, 0)[0], Lang::Zh, 1);
    let mut sung = song.clone();
    sung.lines[2].text = "书包里藏着半个橡皮".into();
    sung.lines[5].text = "我们笑着错过那班飞机".into();
    let v = verify(
        &song,
        &hear(
            &sung,
            Lang::Zh,
            Asr { noise: 0.0, lost_lines: 0.0, phantoms: false, no_tokens: false },
            3,
        ),
        Lang::Zh,
    );
    assert_eq!(v.verdict, Verdict::Accept);
    let c: Vec<_> =
        v.conflicts.iter().map(|c| (c.source_text.as_str(), c.heard_text.as_str())).collect();
    assert_eq!(c, [("塊", "个"), ("車", "飞机")]);
    assert_eq!(v.conflicts[0].line_id, v.lines[2].id);

    // Ordinary recognition noise must not flood the review screen.
    for lang in LANGS {
        for s in songs(lang, 5) {
            let v = verify(&s, &hear(&s, lang, Asr::noisy(0.3), 11), lang);
            assert!(
                v.conflicts.len() * 5 <= s.lines.len(),
                "{lang:?}: {} conflicts on {} lines",
                v.conflicts.len(),
                s.lines.len()
            );
        }
    }
}

#[test]
fn nothing_heard() {
    let s = &songs(Lang::Zh, 0)[0];
    let v = verify(s, &[], Lang::Zh);
    assert_eq!((v.verdict, v.reason), (Verdict::Reject, Reason::NothingHeard));
    let v = verify(&RawLyrics::default(), &hear(s, Lang::Zh, Asr::noisy(0.0), 1), Lang::Zh);
    assert_eq!((v.verdict, v.reason), (Verdict::Reject, Reason::NoLyrics));
    assert!(v.lines.len() >= s.lines.len() - 3);
}
