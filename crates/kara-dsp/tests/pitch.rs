mod common;
use common::*;
use kara_dsp::*;
use std::f32::consts::PI;

fn cents(a: f32, b: f32) -> f32 {
    (a - b) * 100.0
}

#[test]
fn sub_cent_on_clean_tones_at_any_rate() {
    for sr in [8000.0, 16000.0, 22050.0, 32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192_000.0] {
        let mut worst = 0.0f32;
        for hz in [66.0f32, 82.41, 110.0, 147.3, 220.0, 333.3, 440.0, 587.0, 880.0, 1080.0] {
            let x: Vec<f32> = (0..(sr * 0.4) as usize)
                .map(|i| {
                    0.3 * (2.0 * std::f64::consts::PI * hz as f64 * i as f64 / sr as f64).sin()
                        as f32
                })
                .collect();
            let out = detect(sr, &x);
            assert!((35..=40).contains(&out.len()), "{} frames", out.len());
            for f in &out[8..] {
                let m = f.midi.unwrap_or_else(|| panic!("unvoiced {hz} at {sr}"));
                worst = worst.max(cents(m, hz_to_midi(hz)).abs());
                assert!(f.confidence > 0.9);
            }
        }
        println!("{sr} Hz: worst error {worst:.3} cents");
        // 8 kHz leaves barely 7 samples per period at the top of the range.
        assert!(worst < if sr < 16000.0 { 1.5 } else { 1.0 });
    }
}

#[test]
fn harmonic_voice_without_octave_errors() {
    for (seed, snr) in [(1u64, 0.0f32), (2, 0.05), (3, 0.15)] {
        let (mut bad, mut total, mut err) = (0, 0, vec![]);
        for midi in (38..=82).step_by(2) {
            let mut x = voice(48000.0, 0.6, |_| (midi as f32, 0.6));
            let level = rms(&x) * snr;
            add_noise(&mut x, level, seed);
            for f in &detect(48000.0, &x)[8..] {
                total += 1;
                match f.midi {
                    Some(m) if cents(m, midi as f32).abs() < 50.0 => {
                        err.push(cents(m, midi as f32).abs())
                    }
                    _ => bad += 1,
                }
            }
        }
        err.sort_by(f32::total_cmp);
        println!(
            "noise {snr}: gross errors {bad}/{total}, median {:.2}, p95 {:.2} cents",
            err[err.len() / 2],
            err[err.len() * 95 / 100]
        );
        assert!(bad as f32 <= total as f32 * 0.002);
        assert!(err[err.len() / 2] < 2.0);
    }
}

#[test]
fn weak_fundamental_and_strong_second_harmonic() {
    // Fundamental 25 dB below the second harmonic, as in low chest voice on /a/.
    let hz = 98.0;
    let amps = [0.056, 1.0, 0.25, 0.4, 0.2, 0.1];
    let x: Vec<f32> = (0..24000)
        .map(|i| {
            (0..6)
                .map(|h| {
                    0.2 * amps[h] * (2.0 * PI * hz * (h + 1) as f32 * i as f32 / 48000.0).sin()
                })
                .sum()
        })
        .collect();
    for f in &detect(48000.0, &x)[8..] {
        assert!(cents(f.midi.unwrap(), hz_to_midi(hz)).abs() < 5.0, "{f:?}");
    }
}

#[test]
fn follows_vibrato_and_glides_with_correct_timestamps() {
    let curve = |t: f32| {
        if t < 1.0 {
            62.0 + 0.6 * (2.0 * PI * 6.0 * t).sin()
        } else {
            62.0 + 12.0 * ((t - 1.0) / 0.8).min(1.0)
        }
    };
    let x = voice(44100.0, 2.0, |t| (curve(t), 0.6));
    let out = detect(44100.0, &x);
    let e: Vec<f32> = out[5..]
        .iter()
        .map(|f| cents(f.midi.expect("voiced"), curve((f.t_ms / 1000.0) as f32)).abs())
        .collect();
    let mean = e.iter().sum::<f32>() / e.len() as f32;
    println!(
        "vibrato and glide: mean error {mean:.1} cents, max {:.1}",
        e.iter().fold(0.0f32, |a, b| a.max(*b))
    );
    assert!(mean < 6.0);
}

#[test]
fn silence_noise_and_rumble_are_unvoiced() {
    let check = |name: &str, x: &[f32], limit: f32| {
        let out = detect(48000.0, x);
        let v = out.iter().filter(|f| f.midi.is_some()).count() as f32 / out.len() as f32;
        println!("{name}: {:.1}% voiced", v * 100.0);
        assert!(v <= limit, "{name}");
    };
    check("silence", &[0.0; 48000], 0.0);
    let mut n = vec![0.0; 96000];
    add_noise(&mut n, 0.1, 5);
    check("white noise", &n, 0.0);
    let mut lp = 0.0;
    let pink: Vec<f32> = n
        .iter()
        .map(|v| {
            lp += 0.05 * (v - lp);
            lp * 3.0
        })
        .collect();
    check("low-passed noise", &pink, 0.02);
    let quiet = voice(48000.0, 1.0, |_| (60.0, 0.0008));
    check("far below the gate", &quiet, 0.0);
    let bad = vec![f32::NAN; 4800];
    check("not a number", &bad, 0.0);
}

#[test]
fn chunk_size_does_not_matter_and_nothing_is_lost() {
    let x = voice(44100.0, 0.5, |t| (55.0 + 4.0 * t, 0.5));
    let mut a = vec![];
    PitchDetector::new(44100.0).push(&x, &mut a);
    assert_eq!(a, detect(44100.0, &x));
    let mut d = PitchDetector::new(44100.0);
    let mut c = vec![];
    d.push(&x, &mut c);
    d.reset();
    c.clear();
    d.push(&x, &mut c);
    assert_eq!(a, c);
    let step: Vec<f64> = a.windows(2).map(|w| w[1].t_ms - w[0].t_ms).collect();
    assert!(step.iter().all(|s| (s - 10.0).abs() < 0.1));
}

/// Microphones with little gain: sung at -60 dBFS over a floor of -85 dBFS.
#[test]
fn quiet_microphone() {
    let mut x = voice(48000.0, 2.0, |t| (57.0 + 2.0 * t, 0.5));
    let g = 0.001 / rms(&x);
    x.iter_mut().for_each(|v| *v *= g);
    add_noise(&mut x, 10f32.powf(-85.0 / 20.0), 9);
    let out = detect(48000.0, &x);
    let found = out[4..]
        .iter()
        .filter(|f| {
            f.midi.is_some_and(|m| cents(m, 57.0 + 2.0 * (f.t_ms / 1000.0) as f32).abs() < 30.0)
        })
        .count();
    assert!(found as f32 > 0.97 * (out.len() - 4) as f32, "{found} of {}", out.len());
}

#[test]
fn expected_pitch_is_found_among_other_voices() {
    // Two singers a sixth apart. Alone, neither is clear enough to be reported.
    let right = voice(48000.0, 1.0, |_| (60.0, 0.95));
    let other = voice(48000.0, 1.0, |_| (69.0, 0.6));
    let mix: Vec<f32> = right.iter().zip(&other).map(|(a, b)| a + b).collect();
    let hits = |audio: &[f32], expected: &[f32], midi: f32| {
        let mut d = PitchDetector::new(48000.0);
        d.set_expected(expected);
        let mut out = vec![];
        d.push(audio, &mut out);
        let out = &out[10..];
        out.iter().filter(|f| f.midi.is_some_and(|m| (m - midi).abs() < 0.5)).count() as f32
            / out.len() as f32
    };
    let (with, without) = (hits(&mix, &[60.0], 60.0), hits(&mix, &[], 60.0));
    println!("found {with:.2} with, {without:.2} without");
    assert!(with > 0.9 && without < 0.3);
    // The right note is never invented: neither from another voice nor from its undertones.
    for wrong in [60.0, 62.0, 57.0, 53.0, 50.0] {
        assert!(hits(&other, &[wrong], 69.0) > 0.95, "{wrong}");
    }
    // Another octave of the melody stays where it was sung.
    assert!(hits(&right, &[72.0], 60.0) > 0.95 && hits(&right, &[48.0], 60.0) > 0.95);
}

/// Mains hum or a bass from the speakers makes two, three and four periods look as good as one. The pitch must not leap
/// between them.
#[test]
fn hum_does_not_make_the_pitch_leap() {
    let mut leaps = 0;
    let (mut right, mut all) = (0, 0);
    for midi in [52.0f32, 57.0, 61.0, 66.0, 71.0] {
        let mut x = voice(48000.0, 2.0, |t| (midi + 0.3 * (2.0 * PI * 5.5 * t).sin(), 0.5));
        let level = rms(&x);
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f32 / 48000.0;
            *v += 0.5
                * level
                * ((2.0 * PI * 60.0 * t).sin()
                    + 0.7 * (2.0 * PI * 120.0 * t).sin()
                    + 0.4 * (2.0 * PI * 180.0 * t).sin());
        }
        add_noise(&mut x, 0.2 * level, midi as u64);
        let out: Vec<f32> = detect(48000.0, &x)[8..].iter().filter_map(|f| f.midi).collect();
        leaps += out.windows(2).filter(|w| (w[0] - w[1]).abs() > 5.0).count();
        right += out.iter().filter(|m| (*m - midi).abs() < 0.8).count();
        all += out.len();
    }
    println!("{leaps} leaps, {right} of {all} frames right");
    assert!(leaps <= 4 && right as f32 > 0.97 * all as f32 && all > 850);
}
/// A real leap of an octave is followed within a few frames.
#[test]
fn octave_leaps_are_followed() {
    for (a, b) in [(50.0f32, 62.0f32), (62.0, 50.0), (69.0, 57.0), (57.0, 69.0)] {
        let x = voice(48000.0, 1.0, |t| (if t < 0.5 { a } else { b }, 0.5));
        let out = detect(48000.0, &x);
        let late = out
            .iter()
            .filter(|f| f.t_ms > 500.0)
            .position(|f| f.midi.is_some_and(|m| (m - b).abs() < 0.5))
            .unwrap();
        println!("{a} to {b}: {late} frames");
        assert!(late <= 6);
        assert!(
            out.iter()
                .filter(|f| f.t_ms > 580.0 && f.t_ms < 960.0)
                .all(|f| (f.midi.unwrap() - b).abs() < 0.5)
        );
    }
}

/// The line that suppresses stray octaves must not hold a clean voice back when the melody jumps.
#[test]
fn a_clean_jump_is_seen_at_once() {
    let sr = 48000.0f64;
    for (a, b) in [(60.0, 67.0), (67.0, 60.0), (60.0, 64.0), (64.0, 55.0), (72.0, 65.0)] {
        let mut phase = 0.0f64;
        let x: Vec<f32> = (0..48000)
            .map(|i| {
                let m: f64 = if i < 24000 { a } else { b };
                phase += 440.0 * 2f64.powf((m - 69.0) / 12.0) / sr;
                let p = phase * std::f64::consts::TAU;
                ((p.sin() + 0.5 * (2.0 * p).sin() + 0.25 * (3.0 * p).sin()) * 0.15) as f32
            })
            .collect();
        let mut out = vec![];
        PitchDetector::new(sr as f32).push(&x, &mut out);
        let times = |m: f64| {
            out.iter()
                .filter(move |f| f.midi.is_some_and(|v| (v as f64 - m).abs() < 0.3))
                .map(|f| f.t_ms)
                .collect::<Vec<_>>()
        };
        let seen = (times(a).last().unwrap() + times(b)[0]) / 2.0 - 500.0;
        assert!(seen.abs() < 9.0, "{a} -> {b}: seen {seen:+.1} ms off");
    }
}
