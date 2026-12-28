//! The complete vocal chain, measured from the outside.
mod common;
use common::*;
use kara_core::*;
use kara_dsp::voice::*;
use kara_dsp::*;
use std::sync::Arc;

const SR: f32 = 48_000.0;

fn off() -> VoiceFx {
    FxPreset::Off.fx()
}
fn run(c: &mut VoiceChain, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
    for (i, b) in x.chunks(128).enumerate() {
        let a = i * 128;
        c.process(b, &mut l[a..a + b.len()], &mut r[a..a + b.len()]);
    }
    (l, r)
}
fn chain(sr: f32, fx: VoiceFx) -> VoiceChain {
    let mut c = VoiceChain::new(sr);
    c.set_fx(&fx);
    c
}
fn notes(midi: &[f32], ms: u32) -> Chart {
    let notes = midi
        .iter()
        .enumerate()
        .map(|(i, m)| Note {
            start_ms: i as u32 * ms,
            end_ms: (i as u32 + 1) * ms - 60,
            midi: *m,
            part: Part::A,
            line: None,
            token: None,
            confidence: 1.0,
        })
        .collect();
    Chart {
        version: 1,
        song_id: String::new(),
        lines: vec![],
        notes,
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    }
}
/// Pitch in the settled middle of each note, `latency_ms` later than sung.
fn medians(sr: f32, y: &[f32], count: usize, ms: f64, latency_ms: f64) -> Vec<f32> {
    let frames = detect(sr, y);
    (0..count)
        .map(|k| {
            let (a, b) =
                (k as f64 * ms + latency_ms + ms * 0.4, (k + 1) as f64 * ms + latency_ms - 100.0);
            let mut m: Vec<f32> =
                frames.iter().filter(|f| f.t_ms > a && f.t_ms < b).filter_map(|f| f.midi).collect();
            m.sort_by(f32::total_cmp);
            m.get(m.len() / 2).copied().unwrap_or(f32::NAN)
        })
        .collect()
}
/// Magnitude of one frequency, Hann-weighted.
fn level(x: &[f32], sr: f32, hz: f32) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let p = std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64;
        s += w * *v as f64 * p.sin();
        c += w * *v as f64 * p.cos();
    }
    (4.0 * s.hypot(c) / x.len() as f64) as f32
}
/// Frequency of the strongest resonance between `lo` and `hi`, from the harmonics of `f0`.
fn resonance(x: &[f32], f0: f32, lo: f32, hi: f32) -> f32 {
    let (mut num, mut den) = (0.0, 0.0);
    let mut h = (lo / f0).ceil();
    while h * f0 < hi {
        // Undo the falling source spectrum of the synthetic voice.
        let p = (level(x, SR, h * f0) * h).powi(4);
        num += p * h * f0;
        den += p;
        h += 1.0;
    }
    num / den
}

#[test]
fn off_is_bit_exact_and_bad_input_is_harmless() {
    let x = voice(SR, 1.0, |_| (60.0, 0.5));
    let mut c = chain(SR, off());
    let (l, r) = run(&mut c, &x);
    assert!(l == x && r == x);
    assert_eq!(c.latency_samples(), 0);
    let mut everything = FxPreset::Robot.fx();
    (everything.echo, everything.harmony, everything.voice_shift, everything.reverb) =
        (1.0, HarmonyKind::Both, 5.0, 1.0);
    let mut c = chain(SR, everything);
    let mut bad = x.clone();
    for (i, v) in [f32::NAN, f32::INFINITY, -1e30, 1e-42].into_iter().enumerate() {
        bad[5000 + i * 3000] = v;
    }
    let (l, r) = run(&mut c, &bad);
    assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 8.0));
    c.set_position(Some(f64::NAN), f32::NAN);
    c.set_key(f32::INFINITY);
    assert!(run(&mut c, &x).0.iter().all(|v| v.is_finite()));
}

#[test]
fn dry_voice_is_not_delayed() {
    let x = voice(SR, 1.0, |t| (57.0 + 5.0 * t, 0.5));
    for p in [FxPreset::Karaoke, FxPreset::Studio, FxPreset::Concert] {
        let (l, _) = run(&mut chain(SR, p.fx()), &x);
        let like =
            |d: usize| x[20000..24000].iter().zip(&l[20000 + d..]).map(|(a, b)| a * b).sum::<f32>();
        let best = (0..100).max_by(|a, b| like(*a).total_cmp(&like(*b))).unwrap();
        assert!(best <= 2, "{p:?}: {best}");
    }
}

#[test]
fn tune_pulls_every_note_to_the_chart() {
    let melody = [60.0, 62.0, 64.0, 65.0, 67.0, 63.0, 60.0, 55.0];
    let wrong = [0.4, -0.35, 0.3, -0.45, 0.5, 0.2, -0.3, 0.45];
    let ms = 700.0;
    let guide = Arc::new(VoiceGuide::new(Some(&notes(&melody, 700)), Some("C"), None));
    for (sr, key, octave) in
        [(48_000.0, 0.0, 0.0), (48_000.0, 3.0, -12.0), (44_100.0, -2.0, 0.0), (96_000.0, 0.0, 12.0)]
    {
        let x = voice(sr, 5.6, |t| {
            let k = ((t * 1000.0 / ms) as usize).min(7);
            (melody[k] + wrong[k] + key + octave, 0.5)
        });
        let mut c = chain(sr, VoiceFx { tune: 1.0, ..off() });
        c.set_guide(Some(guide.clone()));
        c.set_key(key);
        c.set_position(Some(0.0), 1.0);
        let latency = c.latency_samples() as f64 * 1000.0 / sr as f64;
        assert!((19.0..=25.0).contains(&latency), "{latency} ms");
        let (l, _) = run(&mut c, &x);
        let got = medians(sr, &l, 8, ms as f64, latency);
        let errors: Vec<f32> =
            got.iter().zip(melody).map(|(g, m)| (g - m - key - octave) * 100.0).collect();
        println!("{sr} Hz, key {key}, octave {octave}: errors {errors:.1?} cents");
        assert!(errors.iter().all(|e| e.abs() < 4.0), "{errors:?}");
        // Same loudness as before.
        let change = gain_to_db(rms(&l[9600..]) / rms(&x[9600..]));
        assert!(change.abs() < 1.5, "{change} dB");
    }
}

#[test]
fn gentle_tune_keeps_vibrato() {
    let x = voice(SR, 4.0, |t| (60.35 + 0.4 * (std::f32::consts::TAU * 5.5 * t).sin(), 0.5));
    let spread = |strength: f32| {
        let mut c = chain(SR, VoiceFx { tune: strength, ..off() });
        c.set_guide(Some(Arc::new(VoiceGuide::new(Some(&notes(&[60.0], 4000)), Some("C"), None))));
        c.set_position(Some(0.0), 1.0);
        let m: Vec<f32> = detect(SR, &run(&mut c, &x).0)
            .iter()
            .filter(|f| f.t_ms > 1500.0)
            .filter_map(|f| f.midi)
            .collect();
        let (lo, hi) = m.iter().fold((99.0f32, 0.0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
        (m.iter().sum::<f32>() / m.len() as f32, hi - lo)
    };
    let (mean, depth) = spread(0.3);
    assert!((mean - 60.0).abs() < 0.06 && depth > 0.6, "{mean} {depth}");
    let (mean, depth) = spread(1.0);
    assert!((mean - 60.0).abs() < 0.02 && depth < 0.1, "{mean} {depth}");
}

#[test]
fn harmonies_are_thirds_of_the_scale() {
    let melody = [60.0, 62.0, 64.0, 65.0, 67.0, 69.0, 71.0];
    let up = [4.0, 3.0, 3.0, 4.0, 4.0, 3.0, 3.0];
    let down = [-3.0, -3.0, -4.0, -3.0, -3.0, -4.0, -4.0];
    for (kind, want) in [(HarmonyKind::Upper, up), (HarmonyKind::Lower, down)] {
        for key in [0.0, 2.0] {
            let x = voice(SR, 4.9, |t| (melody[((t / 0.7) as usize).min(6)] + key + 0.1, 0.5));
            let mut c = chain(SR, VoiceFx { harmony: kind, harmony_level: 1.0, ..off() });
            // Also shows that harmony works with hardware monitoring.
            c.set_wet_only(true);
            c.set_guide(Some(Arc::new(VoiceGuide::new(
                Some(&notes(&melody, 700)),
                Some("C"),
                None,
            ))));
            c.set_key(key);
            c.set_position(Some(0.0), 1.0);
            assert_eq!(c.latency_samples(), 0);
            let (l, r) = run(&mut c, &x);
            let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a + b).collect();
            let got = medians(SR, &mono, 7, 700.0, 25.0);
            let errors: Vec<f32> =
                (0..7).map(|k| (got[k] - melody[k] - key - want[k]) * 100.0).collect();
            println!("{kind:?} key {key}: errors {errors:.1?} cents");
            assert!(errors.iter().all(|e| e.abs() < 12.0), "{kind:?}: {got:?}");
        }
    }
}

#[test]
fn pitch_and_formants_move_independently() {
    let hz = midi_to_hz(50.0);
    let x = voice(SR, 2.0, |_| (50.0, 0.5));
    let base = resonance(&x[48000..80000], hz, 1800.0, 4200.0);
    for (shift, formant) in
        [(5.0, 0.0), (-5.0, 0.0), (0.0, 3.0), (0.0, -3.0), (12.0, 4.0), (-7.0, -2.0)]
    {
        let (l, _) = run(
            &mut chain(SR, VoiceFx { voice_shift: shift, voice_formant: formant, ..off() }),
            &x,
        );
        let got = medians(SR, &l, 1, 2000.0, 20.0)[0];
        let f0 = hz * 2f32.powf(shift / 12.0);
        let k = 2f32.powf(formant / 12.0);
        let moved = 12.0 * (resonance(&l[48000..80000], f0, 1800.0 * k, 4200.0 * k) / base).log2();
        println!(
            "pitch {shift:+}, formant {formant:+}: pitch error {:.1} cents, resonances moved {moved:+.2}",
            (got - 50.0 - shift) * 100.0
        );
        assert!((got - 50.0 - shift).abs() < 0.04, "pitch {got}");
        assert!((moved - formant).abs() < 0.8, "formants moved by {moved} instead of {formant}");
    }
}

#[test]
fn consonants_survive() {
    // Noise bursts between vowels must come out as noise of similar level, not as a buzz.
    let mut x = voice(SR, 2.0, |t| (if (t * 2.0).fract() < 0.6 { 55.0 } else { f32::NAN }, 0.5));
    let mut r = Rng::new(4);
    for (i, v) in x.iter_mut().enumerate() {
        if (i as f32 / SR * 2.0).fract() > 0.7 {
            *v += 0.05 * r.normal();
        }
    }
    let (l, _) = run(&mut chain(SR, VoiceFx { voice_shift: 4.0, ..off() }), &x);
    for k in 1..4 {
        let a = (k as f32 * 0.5 * SR + 0.8 * 0.5 * SR) as usize;
        let (before, after) = (rms(&x[a..a + 3000]), rms(&l[a + 960..a + 3960]));
        assert!(gain_to_db(after / before).abs() < 2.5, "{}", gain_to_db(after / before));
    }
}

#[test]
fn echo_time_through_the_chain() {
    let mut x = vec![0.0; 48000 * 2];
    // Loud enough to open the gate, short enough to tell repeats apart.
    for (i, v) in x[..960].iter_mut().enumerate() {
        *v = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin();
    }
    let measure = |fx: VoiceFx, guide: Option<VoiceGuide>, rate: f32| {
        let mut c = chain(SR, fx);
        c.set_guide(guide.map(Arc::new));
        c.set_position(None, rate);
        let dry = run(&mut chain(SR, VoiceFx { bass_db: 0.01, ..off() }), &x).0;
        let (l, _) = run(&mut c, &x);
        let wet: Vec<f32> = l.iter().zip(&dry).map(|(a, b)| a - b).collect();
        // Envelope of the dry burst against the first repeat.
        let env = |s: &[f32]| s.chunks(24).map(rms).collect::<Vec<_>>();
        let (d, w) = (env(&dry[..2400]), env(&wet));
        let best = (20..w.len() - d.len())
            .max_by(|a, b| {
                let f = |k: usize| d.iter().zip(&w[k..]).map(|(a, b)| a * b).sum::<f32>();
                f(*a).total_cmp(&f(*b))
            })
            .unwrap();
        best as f32 * 0.5
    };
    let fx = VoiceFx { echo: 1.0, echo_ms: 317.0, echo_feedback: 0.3, bass_db: 0.01, ..off() };
    let got = measure(fx.clone(), None, 1.0);
    assert!((got - 317.0).abs() <= 1.0, "{got} ms");
    let synced = VoiceFx { echo_sync: true, ..fx };
    let got = measure(synced.clone(), Some(VoiceGuide::new(None, None, Some(100.0))), 1.0);
    assert!((got - 300.0).abs() <= 1.0, "eighth notes at 100 bpm, {got} ms");
    let got = measure(synced, Some(VoiceGuide::new(None, None, Some(100.0))), 1.5);
    assert!((got - 400.0).abs() <= 1.0, "a beat at 150 bpm, {got} ms");
}

#[test]
fn no_clicks_whatever_changes() {
    // A pure tone has nothing above 6 kHz, so whatever appears there is a click.
    let seconds = 12.0;
    let x: Vec<f32> = (0..(SR * seconds) as usize)
        .map(|i| 0.3 * (std::f64::consts::TAU * 220.0 * i as f64 / 48000.0).sin() as f32)
        .collect();
    let click = |y: &[f32]| {
        let mut z = y.to_vec();
        for _ in 0..4 {
            let (mut px, mut py) = (z[0], 0.0);
            for v in &mut z {
                let y = 0.4 * (py + *v - px);
                (px, py) = (*v, y);
                *v = y;
            }
        }
        z[4800..]
            .iter()
            .enumerate()
            .fold((0usize, 0.0f32), |a, (i, v)| if v.abs() > a.1 { (i + 4800, v.abs()) } else { a })
    };
    let states: Vec<VoiceFx> = FxPreset::ALL
        .iter()
        .map(|p| p.fx())
        .chain([
            VoiceFx {
                harmony: HarmonyKind::Both,
                harmony_level: 1.0,
                voice_shift: 7.0,
                voice_formant: 3.0,
                ..off()
            },
            VoiceFx {
                harmony: HarmonyKind::Upper,
                tune: 0.5,
                reverb: 1.0,
                reverb_kind: ReverbKind::Room,
                bass_db: 12.0,
                treble_db: -12.0,
                ..off()
            },
            VoiceFx {
                voice_shift: -12.0,
                voice_formant: -6.0,
                echo: 1.0,
                echo_ms: 90.0,
                echo_feedback: 0.8,
                ..off()
            },
        ])
        .collect();
    let mut c = VoiceChain::new(SR);
    c.set_guide(Some(Arc::new(VoiceGuide::new(None, Some("Am"), Some(110.0)))));
    let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
    let mut rng = Rng::new(9);
    let mut log = vec![];
    for (i, b) in x.chunks(64).enumerate() {
        let a = i * 64;
        if i % 300 == 299 {
            let k = (rng.uniform() * states.len() as f32) as usize;
            log.push((a, k));
            c.set_fx(&states[k]);
            c.set_wet_only(rng.uniform() < 0.2);
        }
        c.process(b, &mut l[a..a + b.len()], &mut r[a..a + b.len()]);
    }
    for y in [&l, &r] {
        let (at, size) = click(y);
        let near = log.iter().rev().find(|e| e.0 <= at);
        let peak = y.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        println!(
            "largest residue {:.1} dB below the peak at {at}, last change {near:?}",
            gain_to_db(peak / size)
        );
        assert!(size < 0.01 * peak, "{size} at {at}, last change {near:?}");
    }
}

#[test]
fn aligned_mode_keeps_time() {
    let x = voice(SR, 3.0, |_| (57.0, 0.5));
    let mut c = chain(SR, off());
    c.set_aligned(true);
    let d = c.max_latency_samples();
    assert_eq!(c.latency_samples(), d);
    let (l, _) = run(&mut c, &x);
    assert!(l[d..].iter().zip(&x).all(|(a, b)| a == b));
    c.set_fx(&VoiceFx { tune: 1.0, ..off() });
    assert_eq!(c.latency_samples(), d);
}
