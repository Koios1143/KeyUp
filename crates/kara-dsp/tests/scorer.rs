mod common;
use common::*;
use kara_core::*;
use kara_dsp::Scorer;

const N: Difficulty = Difficulty::Normal;

fn show(name: &str, r: &ScoreResult) {
    let b = &r.breakdown;
    println!(
        "{name:<28} {:5.1} {:?} bonus {:.1} | pitch {:3.0} stab {:3.0} expr {:3.0} rhy {:3.0} long {:3.0} tech {:3.0} | combo {} cov {:.2}",
        r.total,
        r.rank,
        r.bonus,
        b.pitch,
        b.stability,
        b.expression,
        b.rhythm,
        b.long_tone,
        b.technique,
        r.max_combo,
        r.coverage
    );
}
fn constant(chart: &Chart, midi: impl Fn(usize) -> Option<f32>) -> Vec<PitchFrame> {
    let n = chart.notes.last().unwrap().end_ms as usize / 10 + 60;
    (0..n)
        .map(|i| {
            let m = midi(i);
            PitchFrame {
                t_ms: i as f64 * 10.0,
                midi: m,
                confidence: if m.is_some() { 0.95 } else { 0.0 },
                rms_db: if m.is_some() { -20.0 } else { -75.0 },
            }
        })
        .collect()
}

#[test]
fn perfect_singer() {
    for seed in 1..=8 {
        let (c, f0) = song(seed, 24);
        let frames = sing(&c, &f0, &PERFECT, seed);
        for d in [Difficulty::Easy, N, Difficulty::Hard] {
            let r = score(&c, Some(&f0), 0, d, &frames);
            show("perfect", &r);
            assert!(r.total >= 97.0 && r.total <= 100.0 && r.coverage > 0.99);
            assert!(
                r.lines.len() == 24
                    && r.lines.iter().all(|l| matches!(l.judge, Judge::Perfect | Judge::Great))
            );
        }
        let r = score(&c, None, 0, N, &frames);
        show("perfect, no reference", &r);
        assert!(r.total >= 97.0);
    }
}

/// Real audio through the detector, not simulated frames.
#[test]
fn sung_audio() {
    let (c, _) = song(4, 6);
    let sr = 44100.0;
    let at = |t: f32| {
        c.notes
            .iter()
            .find(|n| (n.start_ms..n.end_ms).contains(&((t * 1000.0) as u32)))
            .map_or(f32::NAN, |n| n.midi)
    };
    let wander = |t: f32| {
        0.1 * (5.0 * t).sin()
            + if t % 3.0 > 2.0 { 0.35 * (2.0 * std::f32::consts::PI * 5.8 * t).sin() } else { 0.0 }
    };
    let mut x = voice(sr, c.lines[5].end_ms as f32 / 1000.0 + 0.5, |t| (at(t) + wander(t), 0.5));
    add_noise(&mut x, 0.002, 1);
    let run = |shift: f64| {
        let mut s = Scorer::new(&c, Part::A, 0, N);
        detect(sr, &x).into_iter().for_each(|f| drop(s.push(f.to_frame(shift, 1.0))));
        s.finish()
    };
    let r = run(0.0);
    show("audio", &r);
    assert!(
        r.breakdown.pitch > 98.0
            && r.breakdown.rhythm > 97.0
            && r.breakdown.stability > 90.0
            && r.total > 90.0
    );
    let median: f32 = r.lines.iter().map(|l| l.timing_ms).sum::<f32>() / 6.0;
    assert!(median.abs() <= 10.0, "timestamps are off by {median} ms");
}

#[test]
fn good_amateur_and_poor_singer() {
    let mut all = 0.0;
    for seed in 1..=12 {
        let (c, f0) = song(seed, 24);
        let r = score(&c, Some(&f0), 0, N, &sing(&c, &f0, &AMATEUR, seed));
        show("amateur", &r);
        // A lucky or unlucky take may leave the 80-92 band slightly; the average may not.
        let easy = score(&c, Some(&f0), 0, Difficulty::Easy, &sing(&c, &f0, &AMATEUR, seed));
        let hard = score(&c, Some(&f0), 0, Difficulty::Hard, &sing(&c, &f0, &AMATEUR, seed));
        assert!((78.0..=94.0).contains(&hard.total));
        all += hard.total / 12.0;
        assert!(easy.total >= r.total && r.total > hard.total && r.total > 85.0);
        let p = score(&c, Some(&f0), 0, N, &sing(&c, &f0, &POOR, seed));
        show("poor", &p);
        assert!(p.total < 60.0 && p.total > 15.0);
    }
    println!("amateur average {all:.1}");
    assert!((82.0..=90.0).contains(&all));
}

#[test]
fn cheats_do_not_score() {
    for seed in 1..=8 {
        let (c, f0) = song(seed, 24);
        let s = |f: Vec<PitchFrame>| score(&c, Some(&f0), 0, N, &f);
        let r = s(constant(&c, |_| None));
        show("silence", &r);
        assert_eq!((r.total, r.bonus, r.max_combo), (0.0, 0.0, 0));
        assert!(
            r.coverage > 0.99
                && r.lines.iter().all(|l| l.tip == Tip::NotSung && l.judge == Judge::Miss)
        );

        // The most favourable constant pitch for this song.
        let r = (50..75)
            .map(|m| s(constant(&c, |_| Some(m as f32))))
            .max_by(|a, b| a.total.total_cmp(&b.total))
            .unwrap();
        show("best constant hum", &r);
        assert!(r.total < 40.0);

        // Reads the words on one pitch, with the right rhythm.
        let sung: Vec<bool> =
            sing(&c, &f0, &PERFECT, seed).iter().map(|f| f.midi.is_some()).collect();
        let r = s(constant(&c, |i| sung.get(i).copied().unwrap_or(false).then_some(62.0)));
        show("monotone", &r);
        assert!(r.total < 55.0);

        // Right notes, but switching octave every 80–300 ms.
        for period in [8, 15, 30] {
            let mut f = sing(&c, &f0, &PERFECT, seed);
            for (i, x) in f.iter_mut().enumerate() {
                x.midi = x.midi.map(|m| m + if (i / period) % 2 == 0 { 0.0 } else { 12.0 });
            }
            let r = s(f);
            show("octave jumping", &r);
            assert!(r.total < 55.0);
        }

        // Fast sweeping across the whole range.
        let r = s(constant(&c, |i| Some(57.0 + 8.0 + 8.0 * (i as f32 * 0.35).sin())));
        show("siren", &r);
        assert!(r.total < 25.0);

        // Leaked guide vocal, far quieter than a few lines actually sung badly.
        let mut f = sing(&c, &f0, &PERFECT, seed);
        for x in &mut f {
            let on = ((x.t_ms / 8000.0) as u32).is_multiple_of(3);
            if on {
                x.midi = x.midi.map(|_| 50.3);
                x.rms_db = -18.0
            } else {
                x.rms_db -= 26.0
            }
        }
        let r = s(f);
        show("quiet leak between shouting", &r);
        assert!(r.total < 35.0);
    }
}

#[test]
fn octave_and_key() {
    let (c, f0) = song(3, 16);
    let base = score(&c, Some(&f0), 0, N, &sing(&c, &f0, &PERFECT, 3)).total;
    for (key, sung) in [(0i8, -12.0f32), (0, 12.0), (-3, -3.0), (4, -8.0)] {
        let r =
            score(&c, Some(&f0), key, N, &sing(&c, &f0, &Style { transpose: sung, ..PERFECT }, 3));
        assert!((r.total - base).abs() < 1.0, "key {key} sung {sung}: {}", r.total);
    }
    let r = score(&c, Some(&f0), 0, N, &sing(&c, &f0, &Style { transpose: 1.5, ..PERFECT }, 3));
    assert!(r.total < 30.0);
    // The key can change in the middle of a song.
    let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
    let frames = sing(&c, &f0, &PERFECT, 3);
    let half = c.lines[8].start_ms as f64 - 300.0;
    for f in &frames {
        let mut f = f.clone();
        if f.t_ms > half {
            s.set_key(2);
            f.midi = f.midi.map(|m| m + 2.0);
        }
        s.push(f);
    }
    assert!((s.finish().total - base).abs() < 1.0);
}

#[test]
fn live_updates_match_the_result() {
    let (c, f0) = song(5, 12);
    let frames = sing(&c, &f0, &AMATEUR, 5);
    let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
    let mut live = vec![];
    for f in &frames {
        live.extend(s.push(f.clone()).map(|l| (f.t_ms, l)));
    }
    let r = s.finish();
    let seconds = frames.len() as f32 / 100.0;
    let rate = live.len() as f32 / seconds;
    assert!((4.0..=8.0).contains(&rate), "{rate} updates per second");
    let ids: Vec<&Id> =
        live.iter().filter_map(|l| l.1.last_line.as_ref().map(|x| &x.line_id)).collect();
    assert_eq!(ids, c.lines.iter().map(|l| &l.id).collect::<Vec<_>>());
    for (t, l) in &live {
        if let Some(x) = &l.last_line {
            let end = c.lines.iter().find(|y| y.id == x.line_id).unwrap().end_ms as f64;
            assert!(t - end < 230.0, "line result {} ms late", t - end);
        }
    }
    let last = &live.last().unwrap().1;
    assert!((last.total - r.total).abs() < 0.5, "{} vs {}", last.total, r.total);
    let hits: usize = live.iter().map(|l| l.1.techniques.len()).sum();
    assert_eq!(hits, r.techniques.len());
    assert_eq!(live.iter().map(|l| l.1.combo).max().unwrap(), r.max_combo);
}

#[test]
fn deterministic_and_frame_rate_independent() {
    let (c, f0) = song(6, 16);
    let frames = sing(&c, &f0, &AMATEUR, 6);
    let a = score(&c, Some(&f0), 0, N, &frames);
    assert_eq!(a, score(&c, Some(&f0), 0, N, &frames));
    let half: Vec<PitchFrame> = frames.iter().step_by(2).cloned().collect();
    let b = score(&c, Some(&f0), 0, N, &half);
    assert!((a.total - b.total).abs() < 2.5, "{} vs {}", a.total, b.total);
}

#[test]
fn seeking_replaces_old_singing() {
    let (c, f0) = song(7, 12);
    let good = sing(&c, &f0, &PERFECT, 7);
    let bad = sing(&c, &f0, &Style { transpose: 1.4, ..PERFECT }, 7);
    let (a, b) = (c.lines[4].start_ms as f64 - 400.0, c.lines[6].start_ms as f64 - 400.0);
    let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
    let mut relive = 0;
    for f in &bad[..(b / 10.0) as usize] {
        let m = if f.t_ms < a { good[(f.t_ms / 10.0) as usize].midi } else { f.midi };
        s.push(PitchFrame { midi: m, ..f.clone() });
    }
    s.seek(a);
    for f in good.iter().filter(|f| f.t_ms >= a) {
        relive += s.push(f.clone()).is_some_and(|l| l.last_line.is_some()) as u32;
    }
    let r = s.finish();
    let clean = score(&c, Some(&f0), 0, N, &good);
    assert_eq!(relive, 8);
    assert!((r.total - clean.total).abs() < 1.0, "{} vs {}", r.total, clean.total);

    // Going back without calling seek works too, and the reverse: a bad retake counts.
    let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
    good.iter().for_each(|f| drop(s.push(f.clone())));
    bad.iter().filter(|f| f.t_ms >= a && f.t_ms < b).for_each(|f| drop(s.push(f.clone())));
    let r = s.finish();
    assert!(r.total < clean.total - 6.0);
    assert!(r.lines[4].score < 40.0 && r.lines[7].score > 90.0 && r.coverage > 0.99);
}

#[test]
fn stopping_or_skipping_lowers_coverage_only() {
    let (c, f0) = song(8, 20);
    let good = sing(&c, &f0, &PERFECT, 8);
    let r = score(&c, Some(&f0), 0, N, &good[..good.len() * 2 / 5]);
    show("stopped early", &r);
    assert!((0.3..0.5).contains(&r.coverage) && r.total > 90.0 && r.lines.len() < 10);
    let skipped: Vec<PitchFrame> =
        good.iter().filter(|f| f.t_ms < 20_000.0 || f.t_ms > 50_000.0).cloned().collect();
    let r = score(&c, Some(&f0), 0, N, &skipped);
    assert!((0.4..0.9).contains(&r.coverage) && r.total > 90.0);
    let none = score(&c, Some(&f0), 0, N, &[]);
    assert_eq!((none.total, none.coverage, none.trace.len()), (0.0, 0.0, 0));
}

#[test]
fn only_the_right_notes_count() {
    let (mut c, f0) = song(9, 12);
    let good = sing(&c, &f0, &PERFECT, 9);
    // Singer A is silent in B's lines and in background lines; neither may cost points.
    for (i, l) in c.lines.iter_mut().enumerate() {
        match i % 4 {
            1 => l.part = Part::B,
            2 => l.background = true,
            3 => l.part = Part::All,
            _ => {}
        }
    }
    for n in &mut c.notes {
        n.part = c.lines[n.line.unwrap() as usize].part
    }
    let mine = |t: f64| {
        c.lines.iter().enumerate().any(|(i, l)| {
            matches!(i % 4, 0 | 3) && t > l.start_ms as f64 - 200.0 && t < l.end_ms as f64 + 200.0
        })
    };
    let frames: Vec<PitchFrame> = good
        .iter()
        .map(|f| {
            if mine(f.t_ms) {
                f.clone()
            } else {
                PitchFrame { midi: None, confidence: 0.0, ..f.clone() }
            }
        })
        .collect();
    let r = score(&c, Some(&f0), 0, N, &frames);
    show("part A of a duet", &r);
    assert!(r.total > 94.0 && r.lines.len() == 6 && r.coverage > 0.99);

    // Badly transcribed notes with low confidence cost little.
    let (mut c, f0) = song(9, 12);
    for n in c.notes.iter_mut().step_by(5) {
        n.midi += 3.0;
        n.confidence = 0.12
    }
    let unsure = score(&c, Some(&f0), 0, N, &good).total;
    for n in c.notes.iter_mut().step_by(5) {
        n.confidence = 0.9
    }
    // Without the original to show that they are wrong.
    let sure = score(&c, None, 0, N, &good).total;
    println!("wrong notes at low confidence {unsure:.1}, at high confidence {sure:.1}");
    assert!(unsure > 93.0 && sure < unsure - 6.0);

    // Offset, and a melody without lyrics.
    let (mut c, f0) = song(9, 12);
    c.offset_ms = 300;
    let late: Vec<PitchFrame> =
        good.iter().map(|f| PitchFrame { t_ms: f.t_ms + 300.0, ..f.clone() }).collect();
    assert!(score(&c, None, 0, N, &late).total > 96.0);
    c.offset_ms = 0;
    c.lines.clear();
    c.notes.iter_mut().for_each(|n| n.line = None);
    let r = score(&c, Some(&f0), 0, N, &good);
    assert!(r.total > 96.0 && r.lines.len() == 12 && r.lines[0].line_id == "segment-1");
    c.notes.clear();
    let r = score(&c, None, 0, N, &good);
    assert_eq!((r.total, r.coverage, r.lines.len()), (0.0, 0.0, 0));
}

#[test]
fn tips_and_measurements() {
    let (c, f0) = song(10, 12);
    let clean = Style { vibrato: (0.0, 0.0), scoops: 0.0, note_sd: 3.0, timing_sd: 0.0, ..PERFECT };
    let common = |r: &ScoreResult, tip: Tip| r.lines.iter().filter(|l| l.tip == tip).count();
    let run = |f: &[PitchFrame]| score(&c, Some(&f0), 0, N, f);
    let shifted = |st: f32| sing(&c, &f0, &Style { transpose: st, ..clean.clone() }, 10);
    let r = run(&shifted(-0.6));
    assert!(
        common(&r, Tip::Flat) >= 10 && r.lines.iter().all(|l| (l.cents_offset + 60.0).abs() < 8.0),
        "{:?}",
        r.lines
    );
    assert!(common(&run(&shifted(0.6)), Tip::Sharp) >= 10);
    assert!(common(&run(&shifted(0.0)), Tip::Accurate) >= 11);

    for (ms, tip) in [(90.0, Tip::LateStart), (-90.0, Tip::EarlyStart)] {
        let f: Vec<PitchFrame> =
            shifted(0.0).iter().map(|f| PitchFrame { t_ms: f.t_ms + ms, ..f.clone() }).collect();
        let r = run(&f);
        println!("{ms} ms: {:?}", r.lines.iter().map(|l| (l.timing_ms, l.tip)).collect::<Vec<_>>());
        assert!(r.lines.iter().all(|l| (l.timing_ms - ms as f32).abs() <= 25.0));
        assert!(common(&r, tip) >= 6);
    }
    let cut: Vec<PitchFrame> = shifted(0.0)
        .into_iter()
        .map(|mut f| {
            let n =
                c.notes.iter().find(|n| f.t_ms >= n.start_ms as f64 && f.t_ms < n.end_ms as f64);
            if n.is_none_or(|n| {
                n.end_ms - n.start_ms > 400
                    && f.t_ms > n.start_ms as f64 + 0.5 * (n.end_ms - n.start_ms) as f64
            }) {
                f.midi = None
            }
            f
        })
        .collect();
    let r = run(&cut);
    assert!(
        common(&r, Tip::DroppedTail) >= 8,
        "{:?}",
        r.lines.iter().map(|l| l.tip).collect::<Vec<_>>()
    );
    let quiet: Vec<PitchFrame> = shifted(0.0)
        .into_iter()
        .map(|mut f| {
            f.midi = None;
            f.confidence = 0.0;
            f.rms_db = -58.0;
            f
        })
        .collect();
    assert_eq!(common(&run(&quiet), Tip::TooQuiet), 12);
}

#[test]
fn techniques_are_found() {
    let (c, f0) = song(11, 24);
    let count = |r: &ScoreResult, k: Technique| r.techniques.iter().filter(|t| t.kind == k).count();
    let plain = Style { vibrato: (0.0, 0.0), scoops: 0.0, ..PERFECT };
    let r = score(&c, Some(&f0), 0, N, &sing(&c, &f0, &plain, 1));
    assert_eq!(
        [Technique::Vibrato, Technique::Scoop, Technique::Fall, Technique::Kobushi]
            .map(|k| count(&r, k)),
        [0; 4],
        "{:?}",
        r.techniques
    );
    assert!(count(&r, Technique::Hold) >= 5);
    let r = score(
        &c,
        Some(&f0),
        0,
        N,
        &sing(&c, &f0, &Style { vibrato: (1.0, 80.0), scoops: 1.0, ..PERFECT }, 1),
    );
    println!(
        "vibrato {} of 24, scoops {} of 24",
        count(&r, Technique::Vibrato),
        count(&r, Technique::Scoop)
    );
    assert!(count(&r, Technique::Vibrato) >= 22 && count(&r, Technique::Scoop) >= 20);
    // Vibrato must not cost pitch or stability.
    assert!(r.breakdown.pitch > 96.0 && r.breakdown.stability > 94.0);

    // A fall after the last note of each line, and a turn inside it.
    let mut f = sing(&c, &f0, &plain, 1);
    for l in 0..24u32 {
        let n = c.notes.iter().rfind(|n| n.line == Some(l)).unwrap();
        let end = n.end_ms as usize / 10;
        if l % 2 == 0 {
            for i in 0..18 {
                f[end - 2 + i].midi = Some(n.midi - 0.2 * i as f32);
                f[end - 2 + i].confidence = 0.8;
                f[end - 2 + i].rms_db = -30.0
            }
        } else {
            let a = n.start_ms as usize / 10 + 40;
            for i in 0..14 {
                f[a + i].midi = Some(n.midi + 2.0 * (std::f32::consts::PI * i as f32 / 14.0).sin())
            }
        }
    }
    let r = score(&c, Some(&f0), 0, N, &f);
    println!("falls {}, turns {}", count(&r, Technique::Fall), count(&r, Technique::Kobushi));
    assert!(count(&r, Technique::Fall) >= 10 && count(&r, Technique::Kobushi) >= 10);
}

#[test]
fn trace_and_odd_input() {
    let (c, _) = song(12, 4);
    let mut s = Scorer::new(&c, Part::A, 0, N);
    for i in 0..500 {
        s.push(PitchFrame {
            t_ms: i as f64 * 10.0,
            midi: Some(60.5),
            confidence: 1.0,
            rms_db: -20.0,
        });
    }
    for t in [f64::NAN, f64::INFINITY, -50.0, 1e18] {
        s.push(PitchFrame {
            t_ms: t,
            midi: Some(f32::NAN),
            confidence: f32::NAN,
            rms_db: f32::NAN,
        });
    }
    s.seek(f64::NAN);
    let r = s.finish();
    assert_eq!((r.trace_hop_ms, r.trace.len(), r.trace[100]), (20.0, 250, 6050));
}

/// A delay nobody measured (wireless microphone, Bluetooth speaker) or a singer who drags all the
/// time: the notes are still right, only the rhythm is not.
#[test]
fn constant_delay_costs_rhythm_only() {
    for seed in 1..=4 {
        let (c, f0) = song(seed, 12);
        let good = sing(&c, &f0, &PERFECT, seed);
        let late = |ms: f64| {
            let f: Vec<PitchFrame> =
                good.iter().map(|f| PitchFrame { t_ms: f.t_ms + ms, ..f.clone() }).collect();
            let r = score(&c, Some(&f0), 0, N, &f);
            show(&format!("{ms:+} ms"), &r);
            r
        };
        let base = late(0.0);
        for ms in [30.0, 50.0] {
            assert!(base.total - late(ms).total < 3.0);
        }
        for ms in [100.0, 150.0, 200.0] {
            let r = late(ms);
            assert!(
                r.breakdown.pitch > 96.0
                    && r.breakdown.long_tone > 96.0
                    && r.breakdown.expression > 90.0,
                "{ms} ms"
            );
            assert!(
                r.breakdown.rhythm < 70.0
                    && r.total > 80.0
                    && r.breakdown.weighted() < base.breakdown.weighted() - 1.0,
                "{ms} ms: {}",
                r.total
            );
        }
        assert!(late(200.0).lines.iter().all(|l| (l.timing_ms - 200.0).abs() <= 30.0));
        assert!(late(700.0).total < 50.0);
        // Looking for a delay must not find one in other singing.
        let (other, g) = song(seed + 20, 12);
        assert!(score(&c, Some(&f0), 0, N, &sing(&other, &g, &PERFECT, 1)).total < 30.0);
    }
    // While singing, everything after the first lines is judged with the delay known.
    let (c, f0) = song(5, 12);
    let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
    let lines: Vec<LineScore> = sing(&c, &f0, &PERFECT, 5)
        .into_iter()
        .filter_map(|f| s.push(PitchFrame { t_ms: f.t_ms + 200.0, ..f }).and_then(|l| l.last_line))
        .collect();
    assert!(
        lines.len() >= 11 && lines[3..].iter().all(|l| l.score > 75.0),
        "{:?}",
        lines.iter().map(|l| l.score).collect::<Vec<_>>()
    );
}

/// Notes of ordinary singers move by 10 to 25 cents; that is not wobbling.
#[test]
fn natural_movement_is_steady() {
    let (c, _) = song(13, 12);
    let bend = |cents: f32| {
        let f = constant(&c, |i| {
            c.notes.iter().find(|n| (n.start_ms / 10..n.end_ms / 10).contains(&(i as u32))).map(
                |n| {
                    // `cents` is the standard deviation of a straight glide through the note.
                    n.midi
                        + cents / 100.0
                            * 12f32.sqrt()
                            * ((i as f32 * 10.0 - n.start_ms as f32)
                                / (n.end_ms - n.start_ms) as f32
                                - 0.5)
                },
            )
        });
        score(&c, None, 0, N, &f).breakdown.stability
    };
    let (still, usual, loose) = (bend(0.0), bend(20.0), bend(55.0));
    println!("stability: still {still:.0}, usual {usual:.0}, loose {loose:.0}");
    assert!(still > 99.0 && usual > 97.0 && loose < 75.0);
}

/// `chart` with every `n`-th note moved by three semitones, as a transcription error would.
fn with_errors(chart: &Chart, n: usize) -> Chart {
    let mut c = chart.clone();
    c.notes.iter_mut().step_by(n).for_each(|x| x.midi += if x.midi > 62.0 { -3.0 } else { 3.0 });
    c
}
#[test]
fn wrong_notes_in_the_chart_do_not_cost_a_correct_singer() {
    for seed in 0..4 {
        let (right, f0) = song(seed, 16);
        let wrong = with_errors(&right, 4);
        let take = sing(&right, &f0, &PERFECT, seed);
        let clean = score(&right, Some(&f0), 0, N, &take).total;
        let known = score(&wrong, Some(&f0), 0, N, &take).total;
        let blind = score(&wrong, None, 0, N, &take).total;
        assert!(
            known > clean - 6.0 && known > blind + 10.0,
            "{seed}: right chart {clean}, wrong {known}, without the line {blind}"
        );
        // Following the bars on the screen is right as well.
        let bars = score(&wrong, Some(&f0), 0, N, &sing(&wrong, &f0, &PERFECT, seed)).total;
        assert!(bars > 90.0, "{seed}: {bars}");
        // It is no gift to singers who are off everywhere.
        for up in [-3.0, -1.0, 1.0, 3.0] {
            let off = Style { transpose: up, ..PERFECT };
            let [a, b] = [&right, &wrong]
                .map(|c| score(c, Some(&f0), 0, N, &sing(&right, &f0, &off, seed)).total);
            assert!(b < a + 5.0, "{seed}, {up:+}: {a} on the right chart, {b} on the wrong one");
        }
    }
}
#[test]
fn a_line_of_another_song_is_no_excuse() {
    let (c, f0) = song(1, 12);
    let (other, foreign) = song(9, 12);
    let mut foreign = F0Track { rms_db: f0.rms_db.clone(), ..foreign };
    foreign.cents.resize(f0.cents.len(), 0);
    let good = sing(&c, &f0, &PERFECT, 3);
    let [own, else_] = [&f0, &foreign].map(|f| score(&c, Some(f), 0, N, &good).total);
    assert!((own - else_).abs() < 2.0, "{own} {else_}");
    assert!(score(&c, Some(&foreign), 0, N, &sing(&other, &foreign, &PERFECT, 3)).total < 25.0);
}
#[test]
fn guessed_notes_hardly_count() {
    let (c, f0) = song(2, 12);
    // Only guesses: still an ordinary score.
    let mut all = c.clone();
    all.notes.iter_mut().for_each(|n| n.confidence = 0.25);
    let take = sing(&c, &f0, &PERFECT, 5);
    assert!(score(&all, Some(&f0), 0, N, &take).total > 90.0);
    // A few wrong guesses do no harm, even without the original to compare with.
    let mut few = with_errors(&c, 6);
    few.notes.iter_mut().step_by(6).for_each(|n| n.confidence = 0.25);
    let [a, b] = [&c, &few].map(|x| score(x, None, 0, N, &take).total);
    assert!(b > a - 4.0, "{a} {b}");
}
/// Notes of 70 to 120 ms, sung with ordinary glides.
#[test]
fn quick_notes_are_judged_fairly() {
    let (mut c, _) = song(0, 1);
    let line = c.notes[0].clone();
    let steps = [0.0, 2.0, 4.0, 2.0, 5.0, 4.0, 2.0, 0.0, -1.0, 0.0];
    let mut t = 1000;
    c.notes = (0..80)
        .map(|i| {
            let ms = [70, 90, 110, 120][i % 4];
            t += ms;
            Note {
                start_ms: t - ms,
                end_ms: t,
                midi: 60.0 + steps[i % 10],
                token: None,
                ..line.clone()
            }
        })
        .collect();
    c.lines[0].end_ms = t;
    let f0 = F0Track {
        hop_ms: 10.0,
        cents: (0..t / 10 + 100)
            .map(|s| {
                c.notes
                    .iter()
                    .find(|n| (n.start_ms..n.end_ms).contains(&(s * 10)))
                    .map_or(0, |n| (n.midi * 100.0) as u16)
            })
            .collect(),
        rms_db: vec![-15; t as usize / 10 + 100],
    };
    let run = |up: f32, d| {
        score(&c, Some(&f0), 0, d, &sing(&c, &f0, &Style { transpose: up, ..PERFECT }, 1))
            .breakdown
            .pitch
    };
    let (right, semitone, three) =
        (run(0.0, Difficulty::Hard), run(1.0, Difficulty::Hard), run(3.0, N));
    println!("quick notes: right {right:.0}, a semitone off {semitone:.0}, three off {three:.0}");
    assert!(right > 95.0 && semitone < 60.0 && three < 20.0);
}
/// Detectors take a voice with a weak fundamental for its octave for a while.
#[test]
fn octave_slips_of_the_detector_are_folded() {
    let (c, f0) = song(6, 12);
    let good = sing(&c, &f0, &PERFECT, 2);
    let mut slips = good.clone();
    for n in c.notes.iter().filter(|n| n.end_ms - n.start_ms >= 400).step_by(3) {
        for f in slips
            .iter_mut()
            .filter(|f| f.t_ms > n.start_ms as f64 + 100.0 && f.t_ms < n.start_ms as f64 + 260.0)
        {
            f.midi = f.midi.map(|m| m + 12.0);
        }
    }
    let [a, b] = [&good, &slips].map(|f| score(&c, Some(&f0), 0, N, f).total);
    assert!(b > a - 3.0, "{a} {b}");
}

/// Said lines: only the time counts, whatever the pitch.
#[test]
fn said_lines_count_the_time() {
    let (mut c, _) = song(5, 12);
    // Every third line is rapped: words of 180 ms with a pause in the middle.
    for l in (0..12).step_by(3) {
        let line = &mut c.lines[l];
        line.spoken = Some(true);
        let mut t = line.start_ms;
        while t + 180 <= line.end_ms {
            let k = line.tokens.len();
            line.tokens.push(Token {
                text: "x".into(),
                start_ms: t,
                end_ms: t + 180,
                ruby: None,
                roman: None,
                confidence: 1.0,
            });
            t += if k % 7 == 6 { 480 } else { 180 };
        }
    }
    let f0 = {
        let (_, mut f0) = song(5, 12);
        for l in c.lines.iter().filter(|l| l.is_spoken()) {
            for i in l.start_ms / 10..l.end_ms / 10 {
                let said = l.tokens.iter().any(|t| (t.start_ms..t.end_ms - 30).contains(&(i * 10)));
                f0.cents[i as usize] = if said { 5000 + (i * 37 % 700) as u16 } else { 0 };
            }
        }
        f0
    };
    let said = |ms: u32, shift: i64| {
        let at = ms as i64 - shift;
        c.lines
            .iter()
            .filter(|l| l.is_spoken())
            .flat_map(|l| &l.tokens)
            .any(|t| (t.start_ms as i64..t.end_ms as i64 - 40).contains(&at))
    };
    // Sings the sung lines right, and does `talk` in the others.
    let run = |talk: &dyn Fn(u32) -> Option<f32>| {
        let mut s = Scorer::new(&c, Part::A, 0, N).with_reference(&f0);
        let end = c.lines.last().unwrap().end_ms + 600;
        for t in (0..end).step_by(10) {
            let in_rap = c
                .lines
                .iter()
                .any(|l| l.is_spoken() && t + 350 >= l.start_ms && t < l.end_ms + 350);
            let midi = if in_rap {
                talk(t)
            } else {
                c.sung_notes().find(|n| (n.start_ms..n.end_ms).contains(&t)).map(|n| n.midi)
            };
            s.push(PitchFrame {
                t_ms: t as f64,
                midi,
                confidence: if midi.is_some() { 0.9 } else { 0.0 },
                rms_db: if midi.is_some() { -20.0 } else { -70.0 },
            });
        }
        s.finish()
    };
    let lines = |r: &ScoreResult| {
        let v: Vec<f32> = r
            .lines
            .iter()
            .filter(|x| c.lines.iter().any(|l| l.id == x.line_id && l.is_spoken()))
            .map(|x| x.score)
            .collect();
        v.iter().sum::<f32>() / v.len() as f32
    };
    let wild = |t: u32| 45.0 + (t / 10 * 7 % 130) as f32 / 10.0;
    let good = run(&|t| said(t, 0).then(|| wild(t)));
    let late = run(&|t| said(t, 300).then(|| wild(t)));
    let hum = run(&|_| Some(55.0));
    let none = run(&|_| None);
    for (n, r) in [
        ("rap, any pitch", &good),
        ("rap, 0.3 s late", &late),
        ("humming through", &hum),
        ("silent in the rap", &none),
    ] {
        show(n, r);
        println!("    said lines {:.1}", lines(r));
    }
    assert!(good.total >= 95.0 && lines(&good) >= 95.0 && good.breakdown.pitch > 97.0);
    assert!(lines(&late) < 65.0 && lines(&hum) < 75.0 && lines(&none) == 0.0);
    assert!(none.total < good.total - 15.0 && none.breakdown.pitch > 97.0);
    assert!(good.lines.len() == 12 && good.coverage > 0.99);
    // Nothing but rap.
    let mut all = c.clone();
    all.lines.retain(|l| l.is_spoken());
    all.notes.clear();
    let mut s = Scorer::new(&all, Part::A, 0, N).with_reference(&f0);
    let mut live = 0.0;
    for t in (0..all.lines.last().unwrap().end_ms + 600).step_by(10) {
        let midi = said(t, 0).then(|| wild(t));
        if let Some(l) = s.push(PitchFrame {
            t_ms: t as f64,
            midi,
            confidence: 0.9,
            rms_db: if midi.is_some() { -20.0 } else { -70.0 },
        }) {
            live = l.total
        }
    }
    let r = s.finish();
    show("nothing but rap", &r);
    assert!(r.total >= 95.0 && live >= 95.0 && r.lines.iter().all(|l| l.judge == Judge::Perfect));
}

// ---- one voice for a song with parts ----

/// Adds a line of part B over each of these lines: other words in another rhythm, a fourth or so
/// apart.
fn with_b(c: &Chart, over: &[usize]) -> Chart {
    let mut c = c.clone();
    for &l in over {
        let (a, b) = (c.lines[l].start_ms, c.lines[l].end_ms);
        let at = c.lines.len() as u32;
        c.lines.push(Line {
            id: format!("B{l}"),
            part: Part::B,
            start_ms: a + 150,
            end_ms: b - 200,
            ..c.lines[l].clone()
        });
        for (k, t) in (a + 150..b - 550).step_by(420).enumerate() {
            let below = c
                .notes
                .iter()
                .filter(|n| n.line == Some(l as u32) && n.start_ms < t + 380 && n.end_ms > t)
                .map(|n| n.midi)
                .fold(f32::MAX, f32::min);
            let below = if below == f32::MAX { 60.0 } else { below };
            c.notes.push(Note {
                start_ms: t,
                end_ms: t + 380,
                midi: below - [5.0, 4.0, 3.0][k % 3],
                part: Part::B,
                line: Some(at),
                token: Some(k as u32),
                confidence: 0.9,
            });
        }
    }
    c.notes.sort_by_key(|n| (n.start_ms, n.end_ms));
    c
}
fn only(c: &Chart, keep: impl Fn(&str) -> bool) -> Chart {
    let mut c = c.clone();
    let lines = c.lines.clone();
    c.notes.retain(|n| keep(&lines[n.line.unwrap() as usize].id));
    c
}
fn run(
    c: &Chart,
    f0: Option<&F0Track>,
    part: Part,
    frames: &[PitchFrame],
) -> (Vec<(f64, LiveScore)>, ScoreResult) {
    let mut s = Scorer::new(c, part, 0, N);
    if let Some(f) = f0 {
        s = s.with_reference(f)
    }
    let live = frames.iter().filter_map(|f| s.push(f.clone()).map(|l| (f.t_ms, l))).collect();
    (live, s.finish())
}
fn steady_live(live: &[(f64, LiveScore)], after: f64, drop: f32) {
    for w in live.windows(2).filter(|w| w[0].0 > after) {
        assert!(
            w[1].1.total > w[0].1.total - drop,
            "{} -> {} at {}",
            w[0].1.total,
            w[1].1.total,
            w[1].0
        );
    }
}
fn ids(live: &[(f64, LiveScore)]) -> Vec<&str> {
    live.iter().filter_map(|l| l.1.last_line.as_ref()).map(|l| l.line_id.as_str()).collect()
}
const OVER: [usize; 5] = [1, 2, 5, 8, 9];

#[test]
fn a_solo_singer_may_keep_to_one_part() {
    for seed in 1..=6 {
        let (c, f0) = song(seed, 12);
        let duet = with_b(&c, &OVER);
        for style in [PERFECT, AMATEUR] {
            let frames = sing(&c, &f0, &style, seed);
            for f in [Some(&f0), None] {
                let (live, r) = run(&duet, f, Part::All, &frames);
                let (alone_live, alone) = run(&c, f, Part::All, &frames);
                show("A over B", &r);
                assert_eq!(r, alone);
                let mut order = ids(&live);
                order.sort_by_key(|i| i[1..].parse::<usize>().unwrap());
                assert_eq!(order, ids(&alone_live));
                assert!((live.last().unwrap().1.total - alone.total).abs() < 1.5);
            }
        }
        // While singing, the other line is neither held against the singer nor reported.
        let (live, _) = run(&duet, Some(&f0), Part::All, &sing(&c, &f0, &PERFECT, seed));
        steady_live(&live, 4000.0, 3.0);
        assert!(live.iter().filter_map(|l| l.1.last_line.as_ref()).all(|l| l.judge != Judge::Miss));
    }
}

#[test]
fn each_passage_is_decided_by_itself() {
    let (c, f0) = song(3, 12);
    let duet = with_b(&c, &OVER);
    // B in the second and the last passage.
    let mine = |id: &str| !matches!(id, "L2" | "L9" | "B1" | "B5" | "B8");
    let sung = only(&duet, mine);
    let frames = sing(&sung, &f0, &PERFECT, 3);
    let (live, r) = run(&duet, None, Part::All, &frames);
    show("A, B, A, A, B", &r);
    assert_eq!(r, run(&sung, None, Part::All, &frames).1);
    assert!(
        r.total > 95.0
            && r.coverage > 0.99
            && r.lines.len() == 12
            && r.lines.iter().all(|l| mine(&l.line_id))
    );
    assert!(ids(&live).len() == 12 && ids(&live).into_iter().all(mine));
    steady_live(&live, 4000.0, 3.0);
    // The original singer's line follows part A.
    assert!(run(&duet, Some(&f0), Part::All, &frames).1.total > 95.0);
}

#[test]
fn singing_neither_part_is_missed_once() {
    let (c, f0) = song(3, 12);
    let duet = with_b(&c, &OVER);
    let quiet = |t: f64| {
        OVER.iter().any(|l| {
            t > c.lines[*l].start_ms as f64 - 100.0 && t < c.lines[*l].end_ms as f64 + 100.0
        })
    };
    let frames: Vec<PitchFrame> = sing(&c, &f0, &PERFECT, 3)
        .into_iter()
        .map(|f| {
            if quiet(f.t_ms) {
                PitchFrame { midi: None, confidence: 0.0, rms_db: -72.0, ..f }
            } else {
                f
            }
        })
        .collect();
    let (live, r) = run(&duet, None, Part::All, &frames);
    let alone = run(&c, None, Part::All, &frames).1;
    show("silent in the passages", &r);
    let missed = |r: &ScoreResult| r.lines.iter().filter(|l| l.judge == Judge::Miss).count();
    assert_eq!((missed(&r), r.lines.len()), (OVER.len(), 12));
    assert!((r.total - alone.total).abs() < 4.0, "{} vs {}", r.total, alone.total);
    assert_eq!(ids(&live).len(), 12);
}

#[test]
fn the_end_of_a_line_may_be_given_up_for_the_next() {
    // Four notes of A, of which the last one goes on under the first note of B.
    let l = |id: &str, a: u32, b: u32, part| Line {
        id: id.into(),
        start_ms: a,
        end_ms: b,
        part,
        background: false,
        spoken: None,
        tokens: vec![],
        translations: Default::default(),
        origin: LyricOrigin::User,
        confidence: 1.0,
    };
    let n = |a: u32, b: u32, midi: f32, part, line| Note {
        start_ms: a,
        end_ms: b,
        midi,
        part,
        line: Some(line),
        token: None,
        confidence: 0.9,
    };
    let (a, b) = (Part::A, Part::B);
    let chart = Chart {
        version: 1,
        song_id: "x".into(),
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
        lines: vec![l("A", 1000, 4000, a), l("B", 3200, 6000, b)],
        notes: vec![
            n(1000, 1700, 60.0, a, 0),
            n(1700, 2400, 62.0, a, 0),
            n(2400, 3100, 64.0, a, 0),
            n(3200, 4000, 60.0, a, 0),
            n(3200, 3900, 67.0, b, 1),
            n(3900, 4800, 65.0, b, 1),
            n(4800, 6000, 64.0, b, 1),
        ],
    };
    let sing = |last_a: bool| {
        constant(&chart, |i| {
            let t = i as u32 * 10;
            chart
                .notes
                .iter()
                .filter(|n| (n.start_ms..n.end_ms).contains(&t))
                .find(|n| n.start_ms != 3200 || (n.part == a) == last_a || t >= 3900)
                .map(|n| n.midi)
        })
    };
    for last_a in [true, false] {
        let (live, r) = run(&chart, None, Part::All, &sing(last_a));
        show("handover", &r);
        assert!(
            r.lines.len() == 2
                && r.breakdown.pitch > 97.0
                && r.lines.iter().all(|l| l.score > 85.0),
            "{:?}",
            r.lines
        );
        assert_eq!(ids(&live), ["A", "B"]);
    }
    // Neither of the two: both were there to sing.
    let silent: Vec<PitchFrame> = sing(true)
        .into_iter()
        .map(|f| {
            if (3200.0..3900.0).contains(&f.t_ms) {
                PitchFrame { midi: None, confidence: 0.0, ..f }
            } else {
                f
            }
        })
        .collect();
    assert!(run(&chart, None, Part::All, &silent).1.breakdown.pitch < 85.0);
}

#[test]
fn unison_and_two_singers_are_unchanged() {
    let (c, f0) = song(4, 8);
    // B sings the same an octave higher: nothing to choose, both lines count.
    let mut both = c.clone();
    for i in 0..8 {
        both.lines.push(Line { id: format!("B{i}"), part: Part::B, ..c.lines[i].clone() })
    }
    both.notes.extend(c.notes.iter().map(|n| Note {
        part: Part::B,
        line: n.line.map(|l| l + 8),
        midi: n.midi + 12.0,
        ..n.clone()
    }));
    let r = run(&both, None, Part::All, &sing(&c, &f0, &PERFECT, 4)).1;
    show("unison", &r);
    assert!(r.lines.len() == 16 && r.total > 90.0);
    // With a singer for each part, everybody has their own lines, sung or not.
    let duet = with_b(&c, &[1, 2, 5]);
    let frames = sing(&c, &f0, &PERFECT, 4);
    assert_eq!(run(&duet, None, Part::A, &frames).1, run(&c, None, Part::A, &frames).1);
    let r = run(&duet, None, Part::B, &frames).1;
    assert!(r.lines.len() == 3 && r.total < 50.0);
}

#[test]
fn a_shared_line_may_have_two_melodies() {
    let (c, f0) = song(3, 12);
    let duet = with_b(&c, &OVER);
    // The same notes, but in one line that both sing.
    let mut shared = duet.clone();
    shared.lines.truncate(12);
    for l in OVER {
        shared.lines[l].part = Part::All
    }
    for n in &mut shared.notes {
        if n.line.is_some_and(|l| l >= 12) {
            n.line = Some(OVER[n.line.unwrap() as usize - 12] as u32)
        }
    }
    let mine = |id: &str| !id.starts_with('B');
    for sung in [only(&duet, mine), only(&duet, |id| !OVER.iter().any(|l| id == format!("L{l}")))] {
        let frames = sing(&sung, &f0, &PERFECT, 3);
        let (live, r) = run(&shared, None, Part::All, &frames);
        show("one of two melodies", &r);
        assert!(r.total > 95.0 && r.coverage > 0.99 && r.lines.len() == 12, "{}", r.total);
        assert_eq!(ids(&live).len(), 12);
    }
    let frames = sing(&only(&duet, mine), &f0, &PERFECT, 3);
    assert!(run(&shared, None, Part::A, &frames).1.total > 95.0);
}

#[test]
fn notes_without_lyrics_have_parts_too() {
    let (c, f0) = song(2, 12);
    let mut duet = with_b(&c, &OVER);
    duet.lines.clear();
    duet.notes.iter_mut().for_each(|n| (n.line, n.token) = (None, None));
    let mut alone = c.clone();
    alone.lines.clear();
    alone.notes.iter_mut().for_each(|n| (n.line, n.token) = (None, None));
    let frames = sing(&c, &f0, &PERFECT, 2);
    let (r, a) = (run(&duet, None, Part::All, &frames).1, run(&alone, None, Part::All, &frames).1);
    assert_eq!(
        (r.total, r.max_combo, r.coverage, r.lines.len()),
        (a.total, a.max_combo, a.coverage, a.lines.len())
    );
}

#[test]
fn chopped_vocals_between_the_lines_do_not_count() {
    let (c, f0) = song(2, 12);
    let mut cut = c.clone();
    let end = c.lines.iter().map(|l| l.end_ms).max().unwrap() + 2_000;
    for i in 0..100 {
        cut.notes.push(Note {
            start_ms: end + i * 180,
            end_ms: end + i * 180 + 150,
            midi: 70.0,
            line: None,
            token: None,
            ..c.notes[0].clone()
        });
    }
    let frames = sing(&c, &f0, &PERFECT, 2);
    let (r, plain) = (run(&cut, None, Part::All, &frames).1, run(&c, None, Part::All, &frames).1);
    assert_eq!(
        (r.total, r.coverage, r.lines.len()),
        (plain.total, plain.coverage, plain.lines.len())
    );
    assert_eq!(cut.sung_notes().count(), c.sung_notes().count());
    // Without lyrics nothing tells them apart.
    cut.lines.clear();
    cut.notes.iter_mut().for_each(|n| (n.line, n.token) = (None, None));
    assert_eq!(cut.sung_notes().count(), cut.notes.len());
}
