mod common;
use common::*;
use kara_core::*;
use kara_dsp::*;

const SR: f32 = 24000.0;

struct Scene {
    l: Vec<f32>,
    r: Vec<f32>,
    /// What reaches the microphone from the speakers.
    echo: Vec<f32>,
}
/// Slow wander and vibrato: a person is never phase-locked to the guide.
fn human(t: f32) -> f32 {
    0.1 * (5.1 * t).sin()
        + 0.08 * (13.3 * t + 1.0).sin()
        + 0.15 * (2.0 * std::f32::consts::PI * 5.6 * t).sin()
}
fn db(a: f32, b: f32) -> f32 {
    20.0 * (a / b.max(1e-9)).log10()
}
/// Backing plus an optional centred guide vocal through two different speaker paths.
fn scene(sr: f32, seconds: f32, guide: Option<&[f32]>, delay_ms: f32, seed: u64) -> Scene {
    let (mut l, mut r) = backing(sr, seconds, seed);
    if let Some(g) = guide {
        for (i, v) in g.iter().enumerate().take(l.len()) {
            l[i] += 0.5 * v;
            r[i] += 0.5 * v;
        }
    }
    let a = convolve(&l, &room(sr, delay_ms, 0.25, seed * 2));
    let b = convolve(&r, &room(sr, delay_ms + 1.3, 0.25, seed * 2 + 1));
    let echo = a.iter().zip(&b).map(|(x, y)| x + y).collect();
    Scene { l, r, echo }
}
fn cancel(c: &mut BleedCanceller, mic: &[f32], s: &Scene) -> Vec<f32> {
    let mut out = mic.to_vec();
    for (i, m) in out.chunks_mut(128).enumerate() {
        let a = i * 128;
        let n = m.len();
        c.process_stereo(m, &s.l[a..a + n], &s.r[a..a + n]);
    }
    out
}
fn accuracy(frames: &[RawPitch], truth: impl Fn(f32) -> f32, latency_ms: f64, from_ms: f64) -> f32 {
    let (mut ok, mut n) = (0, 0);
    for f in frames.iter().filter(|f| f.t_ms > from_ms) {
        let want = truth(((f.t_ms - latency_ms) / 1000.0) as f32);
        if want.is_nan() {
            continue;
        }
        n += 1;
        ok += f.midi.is_some_and(|m| (m - want).abs() < 0.5) as u32;
    }
    ok as f32 / n as f32
}

#[test]
fn erle_on_leakage_alone() {
    for (sr, delay, seed) in [(SR, 20.0, 1u64), (SR, 65.0, 2), (SR, 180.0, 3), (48000.0, 45.0, 4)] {
        let s = scene(sr, 9.0, None, delay, seed);
        let mut mic = s.echo.clone();
        add_noise(&mut mic, 1e-4, seed);
        let mut c = BleedCanceller::new(sr, 300.0);
        let out = cancel(&mut c, &mic, &s);
        let erle = |a: f32, b: f32| {
            db(
                rms(&mic[(a * sr) as usize..(b * sr) as usize]),
                rms(&out[(a * sr) as usize..(b * sr) as usize]),
            )
        };
        let found = c.state().delay_ms;
        println!(
            "{sr} Hz, delay {delay} ms: ERLE 1-2 s {:.1} dB, 3-5 s {:.1} dB, 6-9 s {:.1} dB, found delay {found:?} ms",
            erle(1.0, 2.0),
            erle(3.0, 5.0),
            erle(6.0, 9.0)
        );
        assert!(erle(6.0, 9.0) > 17.0);
        assert!((found.expect("delay found") - delay).abs() < 3.0);
        println!("near end at the end: {:.1} dB", c.state().near_end_db);
    }
}

#[test]
fn singer_is_preserved_and_pitch_recovers() {
    let truth = |t: f32| {
        if t % 2.0 > 1.7 {
            f32::NAN
        } else {
            human(t) + 55.0 + [0.0, 4.0, 7.0, 5.0, 2.0][(t / 0.5) as usize % 5]
        }
    };
    let guide_pitch = |t: f32| 64.0 + [0.0, 3.0, 5.0, 7.0][(t / 0.4) as usize % 4];
    let guide = voice(SR, 14.0, |t| (guide_pitch(t), 1.2));
    let s = scene(SR, 14.0, Some(&guide), 40.0, 5);
    let sung = voice(SR, 14.0, |t| (truth(t), 1.0));
    for ratio in [6.0f32, 0.0, -6.0] {
        let gain = rms(&s.echo) / rms(&sung) * 10f32.powf(ratio / 20.0);
        let mic: Vec<f32> = s.echo.iter().zip(&sung).map(|(e, v)| e + gain * v).collect();
        let mut c = BleedCanceller::new(SR, 300.0);
        let out = cancel(&mut c, &mic, &s);
        let lat = c.latency_samples();
        // Error against the clean voice shows leakage and damage together.
        let from = 5 * SR as usize;
        let left: Vec<f32> = (from..out.len()).map(|i| out[i] - gain * sung[i - lat]).collect();
        let reduction = db(rms(&s.echo[from..]), rms(&left));
        let before = accuracy(&detect(SR, &mic), truth, 0.0, 5000.0);
        let after = accuracy(&detect(SR, &out), truth, c.latency_ms(), 5000.0);
        println!(
            "voice {ratio:+} dB vs leakage: leakage down {reduction:.1} dB while singing, pitch accuracy {:.1}% -> {:.1}%",
            before * 100.0,
            after * 100.0
        );
        let (least, right) = if ratio > 3.0 {
            (8.0, 0.95)
        } else if ratio > -3.0 {
            (11.0, 0.94)
        } else {
            (14.0, 0.8)
        };
        assert!(reduction > least && after > right && 1.0 - after < 0.35 * (1.0 - before));
    }
}

#[test]
fn guard_passes_singers_and_blocks_the_leaked_guide() {
    let guide_pitch = |t: f32| 60.0 + [0.0, 3.0, 5.0, 7.0][(t / 0.4) as usize % 4];
    let guide = voice(SR, 12.0, |t| (guide_pitch(t), 1.2));
    let s = scene(SR, 12.0, Some(&guide), 50.0, 6);
    // The singer doubles the guide an octave down, but only in the second half.
    let sung = voice(SR, 12.0, |t| {
        (if t < 7.0 { f32::NAN } else { guide_pitch(t) - 12.0 + human(t) }, 1.0)
    });
    let gain = rms(&s.echo) / rms(&sung) * 1.4;
    let mic: Vec<f32> = s.echo.iter().zip(&sung).map(|(e, v)| e + gain * v).collect();

    let mut c = BleedCanceller::new(SR, 300.0);
    let (mut dm, mut dg) = (PitchDetector::new(SR), PitchDetector::new(SR));
    let mut guard = BleedGuard::new();
    guard.set_latency_ms(c.latency_ms());
    let (mut leaks, mut voices, mut a, mut b) = ((0, 0), (0, 0), vec![], vec![]);
    for i in 0..mic.len() / 128 {
        let at = i * 128..(i + 1) * 128;
        let mut m = mic[at.clone()].to_vec();
        c.process_stereo(&mut m, &s.l[at.clone()], &s.r[at.clone()]);
        a.clear();
        b.clear();
        dg.push(&guide[at], &mut b);
        b.iter().for_each(|g| guard.push_guide(g));
        dm.push(&m, &mut a);
        for f in &a {
            let kept = guard.apply(*f, &c.state()).midi.is_some();
            match f.t_ms {
                t if (3000.0..6900.0).contains(&t) => {
                    leaks.0 += kept as u32;
                    leaks.1 += 1
                }
                t if t > 7200.0 => {
                    voices.0 += kept as u32;
                    voices.1 += 1
                }
                _ => {}
            }
        }
    }
    println!("frames kept: leakage {}/{}, singer {}/{}", leaks.0, leaks.1, voices.0, voices.1);
    assert!((leaks.0 as f32) < 0.1 * leaks.1 as f32);
    assert!(voices.0 as f32 > 0.9 * voices.1 as f32);
}

/// Whole chain: speakers play the guide vocal, nobody sings.
#[test]
fn leaked_guide_does_not_score() {
    let (chart, f0) = song(21, 6);
    let seconds = chart.lines.last().unwrap().end_ms as f32 / 1000.0 + 1.0;
    let sing_it = |t: f32, up: f32| {
        let ms = (t * 1000.0) as u32;
        let i = chart.notes.partition_point(|n| n.end_ms <= ms);
        chart.notes.get(i).filter(|n| n.start_ms <= ms).map_or(f32::NAN, |n| n.midi + up)
    };
    let guide = voice(SR, seconds, |t| (sing_it(t, 0.0), 1.2));
    let s = scene(SR, seconds, Some(&guide), 35.0, 7);
    let person = voice(SR, seconds, |t| (sing_it(t, human(t)), 1.0));
    let gain = rms(&s.echo) / rms(&person) * 1.5;

    let run = |mic: &[f32], protect: bool| {
        let mut c = BleedCanceller::new(SR, 300.0);
        let (mut dm, mut dg) = (PitchDetector::new(SR), PitchDetector::new(SR));
        let mut guard = BleedGuard::new();
        guard.set_latency_ms(c.latency_ms());
        let mut scorer = Scorer::new(&chart, Part::A, 0, Difficulty::Normal).with_reference(&f0);
        for i in 0..mic.len() / 128 {
            let at = i * 128..(i + 1) * 128;
            let mut m = mic[at.clone()].to_vec();
            let (mut a, mut b) = (vec![], vec![]);
            if protect {
                c.process_stereo(&mut m, &s.l[at.clone()], &s.r[at.clone()]);
                dg.push(&guide[at], &mut b);
                b.iter().for_each(|g| guard.push_guide(g));
            }
            dm.push(&m, &mut a);
            for f in a {
                let f = if protect { guard.apply(f, &c.state()) } else { f };
                scorer.push(f.to_frame(if protect { -c.latency_ms() } else { 0.0 }, 1.0));
            }
        }
        scorer.finish().total
    };
    let both: Vec<f32> = s.echo.iter().zip(&person).map(|(e, v)| e + gain * v).collect();
    let (raw, guarded, singer) = (run(&s.echo, false), run(&s.echo, true), run(&both, true));
    println!(
        "leaked guide alone: {raw:.1} unprotected, {guarded:.1} protected; real singer over it {singer:.1}"
    );
    assert!(guarded < 10.0 && singer > 85.0);
}

#[test]
fn passes_audio_through_without_a_reference_and_survives_changes() {
    let x = voice(SR, 1.0, |_| (60.0, 0.5));
    let mut c = BleedCanceller::new(SR, 200.0);
    let mut y = x.clone();
    c.process(&mut y, &[]);
    let lat = c.latency_samples();
    assert!(y[lat..].iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6));

    // The speaker moves in the middle: it must adapt again and never amplify.
    let a = scene(SR, 8.0, None, 25.0, 8);
    let b = Scene {
        echo: {
            let h = room(SR, 32.0, 0.2, 99);
            let m: Vec<f32> = a.l.iter().zip(&a.r).map(|(x, y)| x + y).collect();
            convolve(&m, &h)
        },
        l: a.l.clone(),
        r: a.r.clone(),
    };
    let mic: Vec<f32> = a.echo.iter().chain(&b.echo).copied().collect();
    let s = Scene {
        l: a.l.iter().chain(&b.l).copied().collect(),
        r: a.r.iter().chain(&b.r).copied().collect(),
        echo: mic.clone(),
    };
    let mut c = BleedCanceller::new(SR, 200.0);
    let out = cancel(&mut c, &mic, &s);
    let cut = |v: &[f32], a: f32, b: f32| rms(&v[(a * SR) as usize..(b * SR) as usize]);
    let (jump, late) = (
        db(cut(&mic, 8.0, 8.5), cut(&out, 8.0, 8.5)),
        db(cut(&mic, 13.0, 16.0), cut(&out, 13.0, 16.0)),
    );
    println!("path change: {jump:.1} dB in the first half second, {late:.1} dB after 5 s");
    assert!(jump > -2.0 && late > 14.0);
}

/// Soft notes between loud ones, over speakers that distort: the guard must not take the soft ones
/// for leakage.
#[test]
fn guard_keeps_soft_notes() {
    let level = |t: f32| if ((t / 1.2) as usize).is_multiple_of(2) { 1.0 } else { 0.1 };
    let truth = |t: f32| {
        if t < 3.0 || t % 1.2 > 1.05 {
            f32::NAN
        } else {
            human(t) + 57.0 + [0.0, 4.0, 7.0, 5.0, 2.0][(t / 0.6) as usize % 5]
        }
    };
    let mut s = scene(SR, 16.0, None, 40.0, 11);
    let drive = 3.6 / s.echo.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    s.echo.iter_mut().for_each(|v| *v = (*v * drive).tanh() / drive);
    let sung = voice(SR, 16.0, |t| (truth(t), level(t)));
    let gain = rms(&s.echo) / rms(&sung[3 * SR as usize..]) * 1.8;
    let mic: Vec<f32> = s.echo.iter().zip(&sung).map(|(e, v)| e + gain * v).collect();
    let (mut c, mut d, guard) =
        (BleedCanceller::new(SR, 300.0), PitchDetector::new(SR), BleedGuard::new());
    let (mut found, mut kept, mut raw) = (0, 0, vec![]);
    for (i, m) in mic.chunks(128).enumerate() {
        let (at, mut m) = (i * 128..i * 128 + m.len(), m.to_vec());
        c.process_stereo(&mut m, &s.l[at.clone()], &s.r[at]);
        raw.clear();
        d.push(&m, &mut raw);
        for f in raw.iter().filter(|f| f.t_ms > 5000.0) {
            let want = truth(((f.t_ms - c.latency_ms()) / 1000.0) as f32);
            if f.midi.is_some_and(|m| (m - want).abs() < 0.5) {
                found += 1;
                kept += guard.apply(*f, &c.state()).midi.is_some() as u32;
            }
        }
    }
    println!("right pitches kept by the guard: {kept}/{found}");
    assert!(found > 700 && kept as f32 > 0.98 * found as f32);
}

#[test]
fn delay_stays_while_somebody_sings_over_it() {
    // A device on the table: the voice comes out of the same speakers, as loud as the music.
    let s = scene(SR, 14.0, None, 140.0, 5);
    let v = voice(SR, 14.0, |t| (57.0 + 3.0 * (0.4 * t).sin() + human(t), 0.9));
    let g = rms(&s.echo) / rms(&v);
    let mut mic: Vec<f32> =
        s.echo.iter().zip(convolve(&v, &room(SR, 9.0, 0.3, 11))).map(|(e, v)| e + g * v).collect();
    add_noise(&mut mic, 1e-4, 5);
    let mut c = BleedCanceller::new(SR, 300.0);
    let mut seen = vec![];
    for (i, m) in mic.chunks_exact_mut(128).enumerate() {
        c.process_stereo(m, &s.l[i * 128..][..128], &s.r[i * 128..][..128]);
        if i as f32 * 128.0 / SR > 5.0 {
            seen.push(c.state().delay_ms.expect("delay found"));
        }
    }
    assert!(
        seen.iter().all(|d| (d - 140.0).abs() < 4.0),
        "{:?}",
        seen.iter().fold((f32::MAX, 0.0f32), |a, d| (a.0.min(*d), a.1.max(*d)))
    );
}

/// With headphones almost nothing leaks, but the canceller still finds a loose match between the
/// singer and the guide they follow. The guard must not take that for leakage: this once cut most
/// of the line.
#[test]
fn headphones_keep_a_singer_who_follows_the_guide() {
    let tune = |t: f32| 60.0 + [0.0, 3.0, 5.0, 7.0, 5.0, 2.0][(t / 0.45) as usize % 6];
    let guide = voice(SR, 16.0, |t| (tune(t), 1.2));
    let sung = voice(SR, 16.0, |t| {
        (if t % 4.0 > 3.4 { f32::NAN } else { tune(t - 0.03) + human(t) * 0.5 }, 1.0)
    });
    for below in [22.0f32, 38.0] {
        let s = scene(SR, 16.0, Some(&guide), 50.0, 8);
        let leak = rms(&sung) / rms(&s.echo) * 10f32.powf(-below / 20.0);
        let mut mic: Vec<f32> = s.echo.iter().zip(&sung).map(|(e, v)| leak * e + v).collect();
        add_noise(&mut mic, 1e-4, 8);
        let mut c = BleedCanceller::new(SR, 300.0);
        let (mut dm, mut dg, mut guard) =
            (PitchDetector::new(SR), PitchDetector::new(SR), BleedGuard::new());
        guard.set_latency_ms(c.latency_ms());
        let (mut kept, mut all, mut a, mut b) = (0, 0, vec![], vec![]);
        for i in 0..mic.len() / 128 {
            let at = i * 128..(i + 1) * 128;
            let mut m = mic[at.clone()].to_vec();
            c.process_stereo(&mut m, &s.l[at.clone()], &s.r[at.clone()]);
            a.clear();
            b.clear();
            dg.push(&guide[at], &mut b);
            b.iter().for_each(|g| guard.push_guide(g));
            dm.push(&m, &mut a);
            for f in &a {
                let t = ((f.t_ms - c.latency_ms()) / 1000.0) as f32;
                if t < 1.0 || !(0.15..3.25).contains(&(t % 4.0)) {
                    continue;
                }
                all += 1;
                kept += guard
                    .apply(*f, &c.state())
                    .midi
                    .is_some_and(|m| (m - tune(t - 0.03)).abs() < 1.0)
                    as u32;
            }
        }
        let share = kept as f32 / all as f32;
        println!("leakage {below} dB below the voice: kept {:.1}%", share * 100.0);
        assert!(share > 0.8);
    }
}
