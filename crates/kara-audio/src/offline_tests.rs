use super::*;
use crate::analysis::{Judge, JudgeSpec};
use kara_core::{LiveScore, Mix, Note, PitchFrame, ScoreResult, SectionKind};
use std::f64::consts::TAU;
use std::sync::Mutex;

const SR: f64 = SAMPLE_RATE as f64;
/// The master limiter's look-ahead.
const DELAY: usize = 48;

fn stereo(n: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
    (0..n).flat_map(|i| [f(i); 2]).collect()
}
fn sine(hz: f64, a: f32) -> impl Fn(usize) -> f32 {
    move |i| (TAU * hz * i as f64 / SR).sin() as f32 * a
}
/// Deterministic white noise addressed by index.
fn noise(i: usize) -> f32 {
    let mut x = (i as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 29;
    ((x >> 40) as f32 / 8388608.0 - 1.0) * 0.3
}
fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
/// Strongest frequency near `guess`, by correlating with sines.
fn pitch_of(x: &[f32], guess: f64) -> f64 {
    let power = |hz: f64| {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, s) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / x.len() as f64).cos();
            let (sn, cs) = (TAU * hz * i as f64 / SR).sin_cos();
            a += *s as f64 * sn * w;
            b += *s as f64 * cs * w;
        }
        a * a + b * b
    };
    let cents = |c: f64| guess * 2f64.powf(c / 1200.0);
    let best = |from: f64, step: f64, n: i32| (-n..=n).map(|c| from + c as f64 * step).max_by(|a, b| power(cents(*a)).total_cmp(&power(cents(*b)))).unwrap();
    cents(best(best(0.0, 10.0, 15), 0.5, 20))
}
fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}
fn chart(notes: &[(f64, f64, f32)]) -> Chart {
    Chart {
        version: 1,
        song_id: "t".into(),
        lines: vec![],
        notes: notes.iter().map(|n| Note { start_ms: n.0 as u32, end_ms: n.1 as u32, midi: n.2, part: Part::A, line: None, token: None, confidence: 1.0 }).collect(),
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    }
}
fn mic(id: &str) -> MicConfig {
    MicConfig { id: id.into(), device_id: String::new(), channel: 0, label: id.into(), gain_db: 0.0, fx: kara_core::FxPreset::Off.fx(), enabled: true, profile_id: None }
}
fn unity() -> Mix {
    Mix { instrumental: 1.0, lead: 1.0, backing: 1.0, mic: 1.0 }
}
fn transport() -> Transport {
    Transport { playing: true, mix: unity(), ..Default::default() }
}
fn engine(stems: [Option<&[f32]>; 3]) -> OfflineEngine {
    let mut e = OfflineEngine::new(OfflineConfig { scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    e.load_samples(stems, &[], &chart(&[]));
    e
}
fn quiet(e: &mut OfflineEngine, ms: f64) -> Vec<f32> {
    e.render((ms * SR / 1000.0) as usize, |_, _| 0.0).unwrap()
}

#[test]
fn untouched_playback_is_sample_exact_and_stems_are_in_sync() {
    let n = 96000;
    let (a, b, c) = (stereo(n, noise), stereo(n, |i| noise(i + 7_000_000)), stereo(n, |i| noise(i + 9_000_000)));
    let mut e = engine([Some(&a), Some(&b), Some(&c)]);
    e.set_transport(&transport());
    let out = left(&quiet(&mut e, 1500.0));
    let worst = (9600..70000).map(|i| (out[i + DELAY] - (a[2 * i] + b[2 * i] + c[2 * i])).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-3, "{worst}");
    assert_eq!(e.shared.underruns.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert!((e.position_ms() - 1500.0).abs() < 1.4);
}

#[test]
fn seek_is_sample_exact() {
    let a = stereo(480_000, noise);
    let mut e = engine([Some(&a), None, None]);
    e.set_transport(&transport());
    quiet(&mut e, 300.0);
    for target in [7123.0, 250.0, 4000.0] {
        e.seek(target);
        let out = left(&quiet(&mut e, 200.0));
        // Find the switch-over from the position report, then compare samples.
        let end_ms = e.position_ms();
        let end = (end_ms * SR / 1000.0).round() as usize;
        let k = 2000;
        let best = (end - k - 100..end - k + 100)
            .min_by(|x, y| {
                let d = |s: usize| (0..500).map(|i| (out[out.len() - k + i] - a[2 * (s + i)]).abs()).sum::<f32>();
                d(*x).total_cmp(&d(*y))
            })
            .unwrap();
        assert_eq!(best, end - k - DELAY, "position report and audio agree");
        let lost = 200.0 - (end_ms - target);
        assert!((0.0..12.0).contains(&lost), "resumed after {lost} ms");
    }
    e.pause();
    quiet(&mut e, 50.0);
    let p = e.position_ms();
    assert_eq!(rms(&quiet(&mut e, 100.0)), 0.0);
    assert_eq!(e.position_ms(), p);
    e.seek(1000.0);
    quiet(&mut e, 20.0);
    assert_eq!(e.position_ms(), 1000.0);
    e.play();
    quiet(&mut e, 100.0);
    assert!((e.position_ms() - 1100.0).abs() < 2.0);
}

#[test]
fn key_and_speed_are_independent() {
    let a = stereo(48000 * 12, sine(440.0, 0.3));
    for (rate, key) in [(1.0, 3), (1.0, -5), (0.75, 0), (1.4, 0), (0.5, 7), (1.25, -12), (0.8, 12)] {
        let mut e = engine([Some(&a), None, None]);
        e.set_transport(&Transport { rate, key, ..transport() });
        let t0 = e.position_ms();
        let out = left(&quiet(&mut e, 3000.0));
        let moved = e.position_ms() - t0;
        assert!((moved - 3000.0 * rate as f64).abs() < 3.0, "rate {rate}: moved {moved}");
        let want = 440.0 * 2f64.powf(key as f64 / 12.0);
        let got = pitch_of(&out[48000..48000 * 5 / 2], want);
        assert!(cents(got, want).abs() < 3.0, "rate {rate} key {key}: {got} Hz, wanted {want}");
        let level = rms(&out[48000..]) / (0.3 / 2f32.sqrt());
        assert!((0.8..1.2).contains(&level), "level {level}");
    }
}

#[test]
fn transposed_vocals_keep_their_formants() {
    // 150 Hz harmonics under a resonance at 1200 Hz.
    let a = stereo(48000 * 4, |i| {
        let t = TAU * 150.0 * i as f64 / SR;
        (1..30).map(|h| (t * h as f64).sin() * (-((h as f64 * 150.0 - 1200.0) / 300.0).powi(2)).exp() * 0.1).sum::<f64>() as f32
    });
    let centre = |lead: bool| {
        let mut e = engine(if lead { [None, Some(&a), None] } else { [Some(&a), None, None] });
        e.set_transport(&Transport { key: 7, ..transport() });
        let out = left(&quiet(&mut e, 2000.0));
        let x = &out[48000..52800];
        let (mut num, mut den) = (0.0, 0.0);
        for k in 1..300 {
            let hz = k as f64 * 10.0;
            let (mut s, mut c) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let (sn, cs) = (TAU * hz * i as f64 / SR).sin_cos();
                s += *v as f64 * sn;
                c += *v as f64 * cs;
            }
            num += hz * (s * s + c * c);
            den += s * s + c * c;
        }
        num / den
    };
    let (voice, band) = (centre(true), centre(false));
    assert!((1050.0..1350.0).contains(&voice), "vocal resonance at {voice} Hz");
    assert!((1650.0..1950.0).contains(&band), "instruments move as a whole, {band} Hz");
}

/// Short bursts every half second in every stem.
fn bursts(n: usize) -> Vec<f32> {
    stereo(n, |i| {
        let k = i % 24000;
        if k < 480 { (TAU * 1000.0 * k as f64 / SR).sin() as f32 * 0.5 * (std::f64::consts::PI * k as f64 / 480.0).sin() as f32 } else { 0.0 }
    })
}
/// Centre of energy of each burst.
fn centres(x: &[f32], spacing: f64) -> Vec<f64> {
    let mut v = vec![];
    let mut at = spacing / 2.0;
    while ((at + spacing) as usize) < x.len() {
        let w = &x[at as usize..(at + spacing) as usize];
        let e: f64 = w.iter().map(|s| (s * s) as f64).sum();
        v.push(at.floor() + w.iter().enumerate().map(|(i, s)| i as f64 * (s * s) as f64).sum::<f64>() / e);
        at += spacing;
    }
    v
}

#[test]
fn stretched_stems_stay_in_sync_with_each_other_and_the_clock() {
    let a = bursts(48000 * 12);
    for (rate, key) in [(0.7f32, 0), (1.3, 0), (1.0, 4), (0.9, -3)] {
        let mut found = vec![];
        for solo in 0..3 {
            let mut e = engine([Some(&a), Some(&a), Some(&a)]);
            let on = |k| (k == solo) as u8 as f32;
            e.set_transport(&Transport { rate, key, mix: Mix { instrumental: on(0), lead: on(1), backing: on(2), mic: 0.0 }, ..transport() });
            let out = left(&quiet(&mut e, 5000.0));
            found.push(centres(&out, 24000.0 / rate as f64));
        }
        for (i, t) in found[0].iter().enumerate().skip(1) {
            for other in &found[1..] {
                assert!((t - other[i]).abs() < 0.0015 * SR, "stems drift apart at rate {rate} key {key}: {t} {}", other[i]);
            }
            // Bursts sit at k * 500 ms + 5 ms of song time.
            let song_ms = (t - DELAY as f64) / SR * 1000.0 * rate as f64;
            let off = (song_ms - 5.0 + 250.0).rem_euclid(500.0) - 250.0;
            assert!(off.abs() < 3.0, "rate {rate} key {key}: burst is {off} ms off the clock");
        }
    }
}

#[test]
#[ignore = "prints the pitch error of the stretcher"]
fn pitch_error() {
    for hz in [55.0, 110.0, 220.0, 440.0, 1000.0] {
        let a = stereo(48000 * 6, sine(hz, 0.3));
        for key in [-12, -5, 2, 3, 7, 12] {
            let mut row = vec![];
            for solo in 0..2 {
                let mut e = engine([Some(&a), Some(&a), None]);
                e.set_transport(&Transport { key, mix: Mix { instrumental: (solo == 0) as u8 as f32, lead: solo as f32, backing: 0.0, mic: 0.0 }, ..transport() });
                let out = left(&quiet(&mut e, 3000.0));
                let want = hz * 2f64.powf(key as f64 / 12.0);
                row.push(cents(pitch_of(&out[48000..48000 * 5 / 2], want), want));
            }
            println!("{hz} {key}: {row:?}");
        }
    }
}

#[test]
fn changing_key_and_speed_live_does_not_click_or_jump() {
    let a = stereo(48000 * 20, sine(300.0, 0.4));
    let mut e = engine([Some(&a), None, None]);
    e.set_transport(&transport());
    let mut out = quiet(&mut e, 1000.0);
    let mut expect = 1000.0;
    for (rate, key) in [(1.0, 2), (0.8, 2), (0.8, -4), (1.0, 0), (1.2, 0), (1.0, 0)] {
        e.set_transport(&Transport { rate, key, position_ms: e.position_ms(), ..transport() });
        out.extend(quiet(&mut e, 1000.0));
        expect += 1000.0 * rate as f64;
        // A change is heard after the read-ahead, so up to 90 ms still run at the old speed.
        assert!((e.position_ms() - expect).abs() < 45.0, "{} vs {expect}", e.position_ms());
        expect = e.position_ms();
    }
    let out = left(&out);
    // The steepest slope of the highest tone in use is 0.4 * 2π * 337 / 48000 = 0.018.
    let step = out[1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.05, "{step}");
    let gap = out[4800..].chunks(960).map(rms).fold(1.0, f32::min);
    assert!(gap > 0.1, "{gap}");
    assert_eq!(e.shared.underruns.load(std::sync::atomic::Ordering::Relaxed), 0);
}

#[test]
fn loop_repeats_exactly() {
    let a = stereo(48000 * 10, noise);
    let mut e = engine([Some(&a), None, None]);
    e.set_transport(&Transport { loop_ms: Some((2000.0, 3000.0)), position_ms: 2500.0, ..transport() });
    let out = left(&quiet(&mut e, 5000.0));
    let start = 48000;
    let same = (0..48000).filter(|i| (out[start + i] - out[start + 48000 + i]).abs() < 1e-3).count();
    assert!(same > 47900, "{same}");
    let p = e.position_ms();
    assert!((2000.0..3001.0).contains(&p), "{p}");
    // Clear the loop: playback continues past its end.
    e.set_transport(&Transport { position_ms: p, ..transport() });
    quiet(&mut e, 1500.0);
    assert!((e.position_ms() - (p + 1500.0)).abs() < 100.0, "{} from {p}", e.position_ms());
    // Looping slowly keeps the loop length in song time: the burst at 1000 ms comes back every 800 ms.
    let a = bursts(48000 * 10);
    let mut e = engine([Some(&a), None, None]);
    e.set_transport(&Transport { rate: 0.5, loop_ms: Some((900.0, 1300.0)), position_ms: 900.0, ..transport() });
    let c = centres(&left(&quiet(&mut e, 5000.0)), 38400.0);
    assert!(c.len() >= 4 && c.windows(2).skip(1).all(|w| (w[1] - w[0] - 38400.0).abs() < 100.0), "{c:?}");
}

#[test]
fn chorus_only_then_ends() {
    let a = stereo(48000 * 10, sine(200.0, 0.3));
    let mut e = engine([None, None, None]);
    let s = |a, b| Section { kind: SectionKind::Chorus, start_ms: a, end_ms: b };
    e.load_samples([Some(&a), None, None], &[s(2000, 3000), s(6000, 7500)], &chart(&[]));
    let ev = e.events();
    e.set_transport(&Transport { chorus_only: true, ..transport() });
    quiet(&mut e, 500.0);
    assert!((e.position_ms() - 2500.0).abs() < 3.0, "{}", e.position_ms());
    quiet(&mut e, 1000.0);
    assert!((e.position_ms() - 6500.0).abs() < 3.0, "{}", e.position_ms());
    quiet(&mut e, 900.0);
    assert!(!ev.try_iter().any(|e| matches!(e, AudioEvent::Ended { .. })));
    quiet(&mut e, 400.0);
    assert_eq!(ev.try_iter().filter(|e| matches!(e, AudioEvent::Ended { .. })).count(), 1);
    assert_eq!(rms(&quiet(&mut e, 100.0)), 0.0);
    // Starting again after the end works and can end again.
    e.seek(7000.0);
    quiet(&mut e, 900.0);
    assert_eq!(ev.try_iter().filter(|e| matches!(e, AudioEvent::Ended { .. })).count(), 1);
}

/// Records what a scorer would see.
#[derive(Clone, Default)]
struct Spy(Arc<Mutex<Vec<PitchFrame>>>);
impl Judge for Spy {
    fn push(&mut self, f: PitchFrame) -> Option<LiveScore> {
        self.0.lock().unwrap().push(f);
        None
    }
    fn seek(&mut self, _: f64) {}
    fn set_key(&mut self, _: i8) {}
    fn set_rate(&mut self, _: f32) {}
    fn finish(self: Box<Self>) -> ScoreResult {
        kara_dsp::Scorer::new(&chart(&[]), Part::A, 0, Difficulty::Normal).finish()
    }
}

/// A singer who changes note at exact song times and hears the output `heard_ms` late.
struct Singer {
    notes: Vec<(f64, f64, f32)>,
    phase: f64,
}
impl Singer {
    fn sample(&mut self, song_ms: f64, key: f64) -> f32 {
        let Some(n) = self.notes.iter().find(|n| n.0 <= song_ms && song_ms < n.1) else { return 0.0 };
        self.phase += 440.0 * 2f64.powf((n.2 as f64 + key - 69.0) / 12.0) / SR;
        let p = self.phase * TAU;
        ((p.sin() + 0.5 * (2.0 * p).sin() + 0.25 * (3.0 * p).sin()) * 0.15) as f32
    }
}

#[test]
fn pitch_frames_carry_the_song_time_at_which_they_were_sung() {
    for (rate, latency) in [(1.0f32, 35.0f32), (0.8, 120.0), (1.3, 10.0)] {
        let spy = Spy::default();
        let s2 = spy.clone();
        let mut e = OfflineEngine::with_judge(OfflineConfig { output_latency_ms: latency, ..Default::default() }, Box::new(move |_: &JudgeSpec| Box::new(s2.clone())));
        let a = stereo(48000 * 12, sine(100.0, 0.1));
        let notes = [(1000.0, 1600.0, 60.0), (1600.0, 2400.0, 67.0), (2400.0, 3000.0, 57.0)];
        e.load_samples([Some(&a), None, None], &[], &chart(&notes));
        e.set_mics(&[mic("m1")]);
        e.set_transport(&Transport { rate, ..transport() });
        let mut singer = Singer { notes: notes.to_vec(), phase: 0.0 };
        // Output starts at song time 0; the singer hears frame `f` after `latency`.
        e.render((4000.0 / rate as f64 * 48.0) as usize, |_, f| singer.sample((f as f64 / 48.0 - latency as f64) * rate as f64, 0.0)).unwrap();
        let frames = spy.0.lock().unwrap().clone();
        assert!(frames.windows(2).all(|w| w[1].t_ms > w[0].t_ms));
        // The change from 60 to 67 must be seen at 1600 ms.
        let before = frames.iter().filter(|f| f.midi.is_some_and(|m| (m - 60.0).abs() < 0.3)).map(|f| f.t_ms).fold(0.0, f64::max);
        let after = frames.iter().filter(|f| f.midi.is_some_and(|m| (m - 67.0).abs() < 0.3)).map(|f| f.t_ms).fold(1e9, f64::min);
        let seen = (before + after) / 2.0;
        assert!((seen - 1600.0).abs() < 9.0, "rate {rate} latency {latency}: seen at {seen} ({before}..{after})");
    }
}

#[test]
fn real_scorer_likes_good_singing_with_key_change() {
    let notes: Vec<(f64, f64, f32)> = (0..16).map(|i| (1000.0 + i as f64 * 500.0, 1450.0 + i as f64 * 500.0, 57.0 + [0.0, 4.0, 7.0, 5.0][i % 4])).collect();
    let score = |off: f64| {
        let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 40.0, ..Default::default() });
        let a = stereo(48000 * 10, sine(100.0, 0.1));
        e.load_samples([Some(&a), None, None], &[], &chart(&notes));
        e.set_mics(&[mic("m1")]);
        let ev = e.events();
        e.set_transport(&Transport { key: 2, ..transport() });
        let mut singer = Singer { notes: notes.clone(), phase: 0.0 };
        e.render(48000 * 11, |_, f| singer.sample(f as f64 / 48.0 - 40.0, off)).unwrap();
        let ev: Vec<_> = ev.try_iter().collect();
        assert!(ev.iter().any(|e| matches!(e, AudioEvent::Live { .. })));
        ev.into_iter().find_map(|e| if let AudioEvent::Ended { mut results } = e { results.pop() } else { None }).expect("result").result
    };
    let (good, bad) = (score(2.0), score(3.0));
    assert!(good.breakdown.pitch > 90.0, "{good:?}");
    assert!(bad.breakdown.pitch < 40.0, "{:?}", bad.breakdown);
}

#[test]
fn scoring_with_chart_offset_and_leakage() {
    // The chart is 500 ms early and says so; the canceller adds delay of its own.
    let sung: Vec<_> = (0..14).map(|i| (1500.0 + i as f64 * 600.0, 2050.0 + i as f64 * 600.0, 57.0 + (i * 5 % 8) as f32)).collect();
    let early: Vec<_> = sung.iter().map(|n| (n.0 - 500.0, n.1 - 500.0, n.2)).collect();
    let score = |sing: bool| {
        let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 30.0, cancel_bleed: true, ..Default::default() });
        let a = stereo(48000 * 11, |i| noise(i / 4) * 0.2);
        let mut c = chart(&early);
        c.offset_ms = 500;
        e.load_samples([Some(&a), None, None], &[], &c);
        e.set_mics(&[mic("m1")]);
        let ev = e.events();
        e.set_transport(&transport());
        let mut singer = Singer { notes: sung.clone(), phase: 0.0 };
        e.render(48000 * 12, |_, f| {
            let t = f as f64 / 48.0 - 30.0;
            let leak = if t >= 0.0 { noise((t * 48.0) as usize / 4) * 0.05 } else { 0.0 };
            leak + if sing { singer.sample(t, 0.0) } else { 0.0 }
        })
        .unwrap();
        ev.try_iter().find_map(|e| if let AudioEvent::Ended { mut results } = e { results.pop() } else { None }).expect("result").result
    };
    let r = score(true);
    assert!(r.breakdown.pitch > 85.0 && r.breakdown.rhythm > 80.0, "{r:?}");
    assert!(r.coverage > 0.9, "unvoiced frames count as heard: {}", r.coverage);
    let r = score(false);
    assert!(r.breakdown.pitch < 10.0, "leakage scores nothing: {:?}", r.breakdown);
}

#[test]
fn fill_in_covers_missing_lines() {
    let n = 48000 * 12;
    let notes = [(1000.0, 4000.0, 60.0), (5000.0, 8000.0, 62.0)];
    let hz = |m: f32| 440.0 * 2f64.powf((m as f64 - 69.0) / 12.0);
    let inst = stereo(n, sine(100.0, 0.05));
    let lead = stereo(n, |i| {
        let t = i as f64 / 48.0;
        notes.iter().find(|x| x.0 <= t && t < x.1).map_or(0.0, |x| sine(hz(x.2), 0.3)(i))
    });
    let mut e = OfflineEngine::new(OfflineConfig { scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    e.load_samples([Some(&inst), Some(&lead), None], &[], &chart(&notes));
    e.set_mics(&[mic("m1")]);
    e.set_transport(&Transport { fill_in: true, mix: Mix { instrumental: 1.0, lead: 0.0, backing: 0.0, mic: 0.0 }, ..transport() });
    // Sings the first half of the first line, stops, comes back in the middle of the second.
    let mut singer = Singer { notes: vec![(1000.0, 2500.0, 60.0), (6500.0, 8000.0, 62.0)], phase: 0.0 };
    let out = left(&e.render(48000 * 9, |_, f| {
        let t = f as f64 / 48.0;
        // Vibrato: a perfectly steady tone at the guide's pitch would *be* an echo of it.
        singer.sample(t, 0.4 * (TAU * 5.5 * t / 1000.0).sin())
    }).unwrap());
    let vocal = |a: f64, b: f64, hz: f64| {
        let x = &out[(a * 48.0) as usize..(b * 48.0) as usize];
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let p = TAU * hz * i as f64 / SR;
            s += *v as f64 * p.sin();
            c += *v as f64 * p.cos();
        }
        2.0 * s.hypot(c) / x.len() as f64
    };
    assert!(vocal(1300.0, 2400.0, hz(60.0)) < 0.01, "singer is on");
    assert!(vocal(3300.0, 3900.0, hz(60.0)) > 0.27, "original took over");
    assert!(vocal(5000.0, 6400.0, hz(62.0)) > 0.27, "and starts the next line on time");
    assert!(vocal(7200.0, 7900.0, hz(62.0)) < 0.02, "singer is back");
    // The guide itself starts and stops abruptly at its notes (1 ms later here, by the limiter).
    let edge = |i: usize| notes.iter().flat_map(|n| [n.0, n.1]).any(|t| (-0.1..1.2).contains(&(i as f64 / 48.0 - t)));
    let (at, step) = out.windows(2).map(|w| (w[1] - w[0]).abs()).enumerate().filter(|(i, _)| !edge(*i)).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    assert!(step < 0.02, "click of {step} at {} ms", at as f64 / 48.0);
}

#[test]
fn fill_in_does_not_mistake_its_own_leakage_for_the_singer() {
    let n = 48000 * 14;
    let notes: Vec<_> = (0..20).map(|i| (1000.0 + i as f64 * 600.0, 1590.0 + i as f64 * 600.0, 58.0 + (i * 5 % 9) as f32)).collect();
    let inst = stereo(n, |i| noise(i / 3) * 0.3);
    let mut guide = Singer { notes: notes.clone(), phase: 0.0 };
    let lead: Vec<f32> = (0..n).flat_map(|i| [guide.sample(i as f64 / 48.0, 0.0) * 1.5; 2]).collect();
    let mut e = OfflineEngine::new(OfflineConfig { scoring: false, ..Default::default() });
    e.load_samples([Some(&inst), Some(&lead), None], &[], &chart(&notes));
    e.set_mics(&[mic("m1")]);
    e.set_transport(&Transport { fill_in: true, mix: Mix { instrumental: 0.9, lead: 0.0, backing: 0.0, mic: 0.0 }, ..transport() });
    // Nobody sings; the speakers leak into the microphone 12 ms later.
    let mut heard = std::collections::VecDeque::from(vec![0.0f32; 576 / QUANTUM * QUANTUM]);
    let mut filled = vec![];
    for _ in 0..n / QUANTUM - 100 {
        let chunk: Vec<f32> = heard.drain(..QUANTUM).collect();
        let base = e.frames - QUANTUM as u64 * (e.frames > 0) as u64;
        let out = e.render(QUANTUM, |_, f| chunk[(f - base) as usize] * 0.25).unwrap();
        heard.extend(out.chunks(2).map(|f| (f[0] + f[1]) * 0.5));
        filled.push(e.shared.fill.get());
    }
    let from = (4000.0 * 48.0) as usize / QUANTUM;
    // The last line ends at 12990 ms.
    let lines = &filled[from..(12900.0 * 48.0) as usize / QUANTUM];
    let on = lines.iter().filter(|f| **f > 0.8).count() as f32 / lines.len() as f32;
    assert!(on > 0.95, "original stays on {on}");
}

#[test]
fn calibration_through_the_engine_matches_the_applied_latency() {
    let mut e = engine([None, None, None]);
    e.set_mics(&[mic("m1")]);
    let (tx, rx) = crossbeam_channel::unbounded();
    e.analysis.handle(Msg::Listen(tx));
    quiet(&mut e, 200.0);
    let _ = rx.try_iter().count();
    e.play_test_signal(-20.0);
    let total = crate::calibrate::test_signal(-20.0).len();
    // Speaker to microphone takes 45 ms, plus noise.
    let mut line = std::collections::VecDeque::from(vec![0.0f32; 45 * 48]);
    let base = e.frames - QUANTUM as u64;
    let mut seen: Vec<f32> = vec![];
    while seen.len() < total {
        let q = seen.len() / QUANTUM;
        let _ = q;
        let chunk: Vec<f32> = line.drain(..QUANTUM).collect();
        let b = e.frames - QUANTUM as u64;
        let out = e.render(QUANTUM, |_, f| chunk[(f - b) as usize] * 0.3 + noise(f as usize) * 0.01).unwrap();
        line.extend(out.chunks(2).map(|f| f[0]));
        for t in rx.try_iter() {
            seen.extend_from_slice(&t.mics[0]);
        }
    }
    let _ = base;
    let c = crate::measure_round_trip(&seen).unwrap();
    // The offline loop itself adds one quantum (output of a step is recorded in the next) and the limiter.
    let expect = 45.0 + 1.0 + e.shared.mic_latency_ms.get();
    assert!((c.round_trip_ms - expect).abs() < 1.5, "{c:?}, expected {expect}");
    assert!(c.confidence > 0.8, "{c:?}");
}

#[test]
fn software_monitoring_and_recording() {
    let dir = crate::testing::temp_dir("rec");
    let a = stereo(48000 * 4, |i| if i % 24000 < 48 { 0.5 } else { 0.0 });
    let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 50.0, monitor: MonitorMode::Software, scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    e.load_samples([Some(&a), None, None], &[], &chart(&[]));
    e.set_mics(&[mic("m1")]);
    quiet(&mut e, 100.0);
    e.start_recording(&RecordOptions { dir: dir.clone(), name: "take".into(), format: crate::RecordFormat::Flac, separate_mics: true }).unwrap();
    e.set_transport(&transport());
    // Claps along perfectly with what is heard.
    let t0 = e.frames + 2400;
    let out = left(&e.render(48000 * 3, |_, f| if f >= t0 && (f - t0) % 24000 < 48 { 0.5 } else { 0.0 }).unwrap());
    // Monitoring: the clap at 50 ms comes out within a few milliseconds.
    let heard = (2400 + 48..).position(|i| out[i].abs() > 0.02).unwrap();
    assert!(heard < 48 * 8, "monitor delay {} ms", heard as f32 / 48.0);
    let files = e.stop_recording().unwrap();
    assert_eq!(files.len(), 2);
    let read = |p: &PathBuf| {
        let s = SongAudio::open_blocking(&SongPaths { original: Some(crate::StemFile { path: p.clone(), gain_db: 0.0 }), ..Default::default() }).unwrap();
        let mut o = vec![0.0; s.frames() as usize * 6];
        s.mix_into(0, &mut o, |_| 1.0);
        o.chunks(6).map(|f| f[0]).collect::<Vec<_>>()
    };
    let (mix, voice) = (read(&files[0]), read(&files[1]));
    assert!((mix.len() as f64 / 48.0 - 2945.0).abs() < 10.0, "{}", mix.len());
    // Second clap: in the voice track it sits on the beat of the song (24000).
    let first = |x: &[f32]| (20000..28000).find(|i| x[*i].abs() > 0.2).unwrap() as i32;
    assert!((first(&voice) - 24000).abs() < 150, "{}", first(&voice));
    assert!((first(&mix) - 24000).abs() < 150, "{}", first(&mix));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Somebody who does not want to be recorded is not in the file, also when that changes in the middle.
#[test]
fn only_chosen_microphones_are_recorded() {
    let dir = crate::testing::temp_dir("rec-some");
    let a = stereo(48000 * 4, |_| 0.0);
    let mut e = OfflineEngine::new(OfflineConfig { scoring: false, ..Default::default() });
    e.load_samples([Some(&a), None, None], &[], &chart(&[]));
    e.set_mics(&[mic("m1"), mic("m2")]);
    quiet(&mut e, 100.0);
    let choose = |e: &OfflineEngine, ids: &[&str]| {
        let mut v = e.voices.lock().unwrap();
        v.recorded = Some(ids.iter().map(|i| v.key(i)).collect());
        v.version += 1;
    };
    choose(&e, &["m1"]);
    e.start_recording(&RecordOptions { dir: dir.clone(), name: "take".into(), format: crate::RecordFormat::Wav, separate_mics: false }).unwrap();
    e.set_transport(&transport());
    let hum = |hz: f64, f: u64| (TAU * hz * f as f64 / SR).sin() as f32 * 0.2;
    let sing = |k: usize, f: u64| hum([440.0, 1000.0][k], f);
    e.render(48000 * 3 / 2, sing).unwrap();
    choose(&e, &[]);
    e.render(48000 * 3 / 2, sing).unwrap();
    let file = e.stop_recording().unwrap().remove(0);
    let x: Vec<f32> = hound::WavReader::open(file).unwrap().samples::<i32>().step_by(2).map(|s| s.unwrap() as f32).collect();
    let level = |hz: f64, r: std::ops::Range<usize>| {
        let n = r.len() as f64;
        let (s, c) = r.fold((0.0, 0.0), |(s, c), i| { let p = TAU * hz * i as f64 / SR; (s + x[i] as f64 * p.sin(), c + x[i] as f64 * p.cos()) });
        2.0 * s.hypot(c) / n
    };
    let own = level(440.0, 24000..48000);
    assert!(own > 1000.0, "{own}");
    assert!(level(1000.0, 24000..48000) < own * 0.01, "{} of {own}", level(1000.0, 24000..48000));
    assert!(level(440.0, 96000..120000) < own * 0.01, "{} of {own}", level(440.0, 96000..120000));
    std::fs::remove_dir_all(dir).unwrap();
}

// ---- effects

/// Something like a sung vowel.
fn sung(midi: f64) -> impl Fn(usize) -> f32 {
    let hz = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
    move |i| (1..16).map(|h| ((TAU * hz * h as f64 * i as f64 / SR).sin() / h as f64) as f32).sum::<f32>() * 0.15
}
fn everything() -> VoiceFx {
    VoiceFx { tune: 1.0, harmony: kara_core::HarmonyKind::Both, harmony_level: 0.6, voice_formant: 1.0, echo_sync: true, bass_db: 3.0, treble_db: 3.0, ..kara_core::FxPreset::Concert.fx() }
}
fn with_fx(monitor: MonitorMode, fx: VoiceFx, stem: Option<&[f32]>, notes: &[(f64, f64, f32)]) -> OfflineEngine {
    let mut e = OfflineEngine::new(OfflineConfig { monitor, scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    // Without any stem a song has no length and would not play.
    let silence = vec![0.0; 48000 * 2 * 6];
    e.load_samples([stem.or(Some(&silence)), None, None], &[], &chart(notes));
    e.set_guide(VoiceGuide::new(Some(&chart(notes)), Some("A"), Some(120.0)));
    e.set_mics(&[MicConfig { fx, ..mic("m1") }]);
    quiet(&mut e, 50.0);
    e
}

#[test]
fn effects_work_at_every_key_and_speed() {
    let song = stereo(48000 * 5, sine(1300.0, 0.35));
    let notes = [(0.0, 5000.0, 57.0)];
    for (key, rate) in [(0, 1.0), (12, 1.5), (12, 0.5), (-12, 1.5), (-12, 0.5), (5, 0.8)] {
        let t = Transport { key, rate, ..transport() };
        // The singer follows the transposed melody, 40 cents sharp.
        let voice = sung(57.4 + key as f64);
        let mut e = with_fx(MonitorMode::Software, VoiceFx { tune: 1.0, ..kara_core::FxPreset::Off.fx() }, None, &notes);
        e.set_transport(&t);
        let out = left(&e.render(48000 * 2, |_, f| voice(f as usize)).unwrap());
        let want = 440.0 * 2f64.powf((57.0 + key as f64 - 69.0) / 12.0);
        let off = cents(pitch_of(&out[48000..], want), want);
        assert!(off.abs() < 4.0, "key {key}, rate {rate}: tuned voice {off} cents off");

        let mut e = with_fx(MonitorMode::Software, everything(), Some(&song), &notes);
        e.set_transport(&t);
        let mut out = left(&e.render(48000, |_, f| voice(f as usize)).unwrap());
        let half = e.position_ms();
        out.extend(left(&e.render(48000, |_, f| voice(f as usize)).unwrap()));
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        let want = 1300.0 * 2f64.powf(key as f64 / 12.0);
        let off = cents(pitch_of(&out[48000..], want), want);
        assert!(off.abs() < 6.0, "key {key}, rate {rate}: music {off} cents off");
        // Over the second half only: the first blocks were prepared before the speed was set.
        assert!((e.position_ms() - half - 1000.0 * rate as f64).abs() < 0.1, "{half} {}", e.position_ms());
    }
}

#[test]
fn hardware_monitoring_only_adds_what_the_singer_cannot_hear() {
    let burst = |f: u64, at: u64| if (at..at + 960).contains(&f) { sung(60.0)(f as usize) * 2.0 } else { 0.0 };
    let run = |monitor, fx| {
        let mut e = with_fx(monitor, fx, None, &[]);
        let at = e.frames + 480;
        left(&e.render(48000, |_, f| burst(f, at)).unwrap())
    };
    let off = kara_core::FxPreset::Off.fx();
    // Up to 5 ms after the burst it could still be the voice itself; the echo comes at 300 ms.
    let parts = |x: &[f32]| (rms(&x[480..2400]), rms(&x[14400..18000]));
    let echo = VoiceFx { echo: 0.8, echo_ms: 300.0, echo_sync: false, ..off.clone() };
    let (dry, wet) = parts(&run(MonitorMode::Hardware, echo.clone()));
    assert!(dry == 0.0 && wet > 0.01, "{dry} {wet}");
    let (dry, wet) = parts(&run(MonitorMode::Software, echo));
    assert!(dry > 0.05 && wet > 0.01, "{dry} {wet}");
    assert!(run(MonitorMode::Hardware, VoiceFx { tune: 1.0, voice_shift: 5.0, ..off.clone() }).iter().all(|s| *s == 0.0), "replacing the voice needs software monitoring");
    assert!(run(MonitorMode::Off, everything()).iter().all(|s| *s == 0.0));
}

#[test]
fn effects_never_reach_the_score() {
    let frames = |fx| {
        let mut e = OfflineEngine::new(OfflineConfig { monitor: MonitorMode::Software, ..Default::default() });
        let ev = e.events();
        let silence = vec![0.0; 48000 * 2 * 4];
        e.load_samples([Some(&silence), None, None], &[], &chart(&[(0.0, 2000.0, 60.0)]));
        e.set_mics(&[MicConfig { fx, ..mic("m1") }]);
        e.set_transport(&transport());
        let v = sung(60.3);
        e.render(48000 * 2, |_, f| v(f as usize)).unwrap();
        ev.try_iter().filter_map(|e| if let AudioEvent::Pitch { frames, .. } = e { Some(frames) } else { None }).flatten().collect::<Vec<_>>()
    };
    let plain = frames(kara_core::FxPreset::Off.fx());
    assert!(plain.len() > 150);
    assert_eq!(plain, frames(kara_core::FxPreset::Robot.fx()));
}

#[test]
fn live_changes_and_recording_with_effects() {
    let dir = crate::testing::temp_dir("rec-fx");
    let off = kara_core::FxPreset::Off.fx();
    let mut e = with_fx(MonitorMode::Hardware, off.clone(), None, &[(0.0, 9000.0, 60.0)]);
    e.start_recording(&RecordOptions { dir: dir.clone(), name: "take".into(), format: crate::RecordFormat::Wav, separate_mics: true }).unwrap();
    e.set_transport(&transport());
    let v = sung(60.4);
    e.render(48000 * 2, |_, f| v(f as usize)).unwrap();
    e.set_mic_fx("m1", &VoiceFx { tune: 1.0, ..off }).unwrap();
    e.render(48000 * 2, |_, f| v(f as usize)).unwrap();
    assert!(e.set_mic_fx("other", &everything()).is_err());
    let files = e.stop_recording().unwrap();
    let read = |p: &PathBuf, ch: usize| hound::WavReader::open(p).unwrap().samples::<i16>().step_by(ch).map(|s| s.unwrap() as f32 / 32768.0).collect::<Vec<_>>();
    let (mix, dry) = (read(&files[0], 2), read(&files[1], 1));
    assert_eq!(mix.len(), dry.len());
    let at = |midi: f64| 440.0 * 2f64.powf((midi - 69.0) / 12.0);
    let off_by = |x: &[f32], midi: f64| cents(pitch_of(x, at(midi)), at(midi));
    assert!(off_by(&mix[24000..72000], 60.4).abs() < 3.0, "before the change");
    assert!(off_by(&mix[120000..180000], 60.0).abs() < 3.0, "tuned although it was not audible");
    assert!(off_by(&dry[120000..180000], 60.4).abs() < 3.0, "the separate file stays dry");
    std::fs::remove_dir_all(dir).unwrap();

    let mut e = with_fx(MonitorMode::Software, kara_core::FxPreset::Off.fx(), None, &[]);
    // This voice is as steady as a machine, so the feedback guard would try a notch on it for a moment.
    e.set_feedback_guard(Some(false));
    let a = rms(&e.render(24000, |_, f| v(f as usize)).unwrap()[24000..]);
    e.set_mic_gain("m1", -12.0).unwrap();
    let b = rms(&e.render(24000, |_, f| v(f as usize)).unwrap()[24000..]);
    assert!((b / a - 0.251).abs() < 0.01, "{}", b / a);
}

// ---- phones

/// Feeds an external microphone over a network that takes 6 ms plus up to 5 ms more.
struct Phone {
    mic: ExternalMic,
    next: u64,
    start: u64,
    waiting: std::collections::VecDeque<(u64, u64, Vec<f32>)>,
    rng: u64,
}
const PACKET: u64 = 384;
impl Phone {
    fn new(mic: ExternalMic, e: &OfflineEngine) -> Self {
        Self { mic, next: 0, start: e.clock_ns(), waiting: Default::default(), rng: 1 }
    }
    /// `sing(frame)` is what is sung when output frame `frame` leaves the callback.
    fn until(&mut self, e: &OfflineEngine, mut sing: impl FnMut(f64) -> f32) {
        let ns = |samples: u64| samples * 1_000_000_000 / 48_000;
        let first = (self.start - 10_000_000_000) as f64 * 48e-6;
        while self.start + ns(self.next + PACKET) <= e.clock_ns() {
            self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let data = (0..PACKET).map(|i| sing(first + (self.next + i) as f64)).collect();
            self.waiting.push_back((self.start + ns(self.next + PACKET) + 6_000_000 + (self.rng >> 33) % 5_000_000, self.next, data));
            self.next += PACKET;
        }
        while self.waiting.front().is_some_and(|w| w.0 <= e.clock_ns()) {
            let (at, index, data) = self.waiting.pop_front().unwrap();
            self.mic.push_at(&data, 48_000, crate::Capture { index, at_ns: Some(self.start + ns(index)) }, at).unwrap();
        }
    }
}

#[test]
fn a_phone_is_scored_at_the_time_it_was_sung() {
    let latency = 60.0;
    let spies = [Spy::default(), Spy::default()];
    let s2 = spies.clone();
    let mut e = OfflineEngine::with_judge(OfflineConfig { output_latency_ms: latency, ..Default::default() }, Box::new(move |s: &JudgeSpec| Box::new(s2[(s.part == Part::B) as usize].clone())));
    let a = stereo(48000 * 12, sine(100.0, 0.1));
    let notes = [(1000.0, 1600.0, 60.0), (1600.0, 2400.0, 67.0), (2400.0, 3000.0, 57.0)];
    e.load_samples([Some(&a), None, None], &[], &chart(&notes));
    e.set_mics(&[mic("m1")]);
    let mut phone = Phone::new(e.add_external_mic("phone", Some(Part::B), &kara_core::FxPreset::Off.fx()).unwrap(), &e);
    e.set_transport(&transport());
    let (mut one, mut two) = (Singer { notes: notes.to_vec(), phase: 0.0 }, Singer { notes: notes.to_vec(), phase: 0.0 });
    for _ in 0..400 {
        phone.until(&e, |f| two.sample(f / 48.0 - latency as f64, 0.0));
        e.render(480, |_, f| one.sample(f as f64 / 48.0 - latency as f64, 0.0)).unwrap();
    }
    for (spy, who) in spies.iter().zip(["device", "phone"]) {
        let frames = spy.0.lock().unwrap().clone();
        let last = |n: f32| frames.iter().filter(|f| f.midi.is_some_and(|m| (m - n).abs() < 0.3)).map(|f| f.t_ms).fold(0.0, f64::max);
        let first = |n: f32| frames.iter().filter(|f| f.midi.is_some_and(|m| (m - n).abs() < 0.3)).map(|f| f.t_ms).fold(1e9, f64::min);
        let seen = (last(60.0) + first(67.0)) / 2.0;
        println!("{who}: change of note at 1600 ms seen at {seen:.1} ms");
        assert!((seen - 1600.0).abs() < 9.0, "{who}: seen at {seen}");
    }
    println!("phone latency {:.1} ms", phone.mic.status().latency_ms);
}

#[test]
fn phones_come_and_go_without_costing_anyone_points() {
    let notes: Vec<(f64, f64, f32)> = (0..24).map(|i| (1000.0 + i as f64 * 500.0, 1450.0 + i as f64 * 500.0, 57.0 + [0.0, 4.0, 7.0, 5.0][i % 4])).collect();
    // The phone is there from and to these times in ms.
    let run = |present: &[(u64, u64)]| {
        let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 40.0, ..Default::default() });
        let a = stereo(48000 * 14, sine(100.0, 0.1));
        e.load_samples([Some(&a), None, None], &[], &chart(&notes));
        e.set_mics(&[mic("m1")]);
        let ev = e.events();
        e.set_transport(&transport());
        let (mut one, mut two) = (Singer { notes: notes.clone(), phase: 0.0 }, Singer { notes: notes.clone(), phase: 0.0 });
        let mut phone: Option<Phone> = None;
        for step in 0..1500u64 {
            let here = present.iter().any(|p| (p.0..p.1).contains(&(step * 10)));
            if here && phone.is_none() {
                phone = Some(Phone::new(e.add_external_mic("phone", None, &kara_core::FxPreset::Off.fx()).unwrap(), &e));
            } else if !here && phone.take().is_some() {
                e.remove_external_mic("phone");
            }
            if let Some(p) = &mut phone {
                p.until(&e, |f| two.sample(f / 48.0 - 40.0, 0.0));
            }
            e.render(480, |_, f| one.sample(f as f64 / 48.0 - 40.0, 0.0)).unwrap();
        }
        let results = ev.try_iter().find_map(|e| if let AudioEvent::Ended { results } = e { Some(results) } else { None }).expect("result");
        let points = |id: &str| results.iter().find(|r| r.mic_id == id).map(|r| r.result.breakdown.pitch);
        (points("m1").unwrap(), points("phone"))
    };
    let (alone, none) = run(&[]);
    assert!(none.is_none() && alone > 90.0);
    let (other, whole) = run(&[(0, 15_000)]);
    let (disturbed, back) = run(&[(3000, 6000), (6300, 9000), (9500, 15_000)]);
    let (_, left) = run(&[(500, 9000)]);
    let (_, glimpse) = run(&[(3000, 5000)]);
    println!("device {alone:.1}, next to a phone {other:.1}, next to a phone that keeps leaving {disturbed:.1}; phone {whole:?}, reconnected twice {back:?}, left early {left:?}, present for 2 s {glimpse:?}");
    assert!((alone - other).abs() < 0.5 && (alone - disturbed).abs() < 0.5);
    assert!(whole.unwrap() > 90.0);
    assert!(back.unwrap() > 60.0, "earlier parts still count");
    assert!(left.is_some() && glimpse.is_none());
}

#[test]
fn a_phone_is_only_heard_when_wanted() {
    let run = |monitor, level| {
        let mut e = OfflineEngine::new(OfflineConfig { monitor, scoring: false, ..Default::default() });
        e.shared.master.set(1.0);
        let mut phone = Phone::new(e.add_external_mic("phone", None, &kara_core::FxPreset::Off.fx()).unwrap(), &e);
        if let Some(level) = level {
            e.set_mic_speaker("phone", level).unwrap();
        }
        let mut out = vec![];
        for _ in 0..200 {
            phone.until(&e, |f| (f * 0.05).sin() as f32 * 0.4);
            out = left(&e.render(480, |_, _| 0.0).unwrap());
        }
        rms(&out)
    };
    use MonitorMode::*;
    assert_eq!(run(Software, None), 0.0, "silent unless switched on");
    let (full, soft) = (run(Software, Some(Some(0.0))), run(Hardware, Some(Some(crate::SPEAKER_DB))));
    println!("in the speakers at 0 dB: {full:.3}, at {} dB: {soft:.3}", crate::SPEAKER_DB);
    assert!((full - 0.283).abs() < 0.02 && (soft / full - 0.251).abs() < 0.03);
    assert_eq!(run(Off, Some(Some(0.0))), 0.0);
    assert_eq!(run(Software, Some(None)), 0.0);
}

#[test]
fn voices_with_different_delays_are_recorded_together() {
    let dir = crate::testing::temp_dir("rec-phone");
    let a = stereo(48000 * 6, |i| if i % 24000 < 48 { 0.5 } else { 0.0 });
    let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 50.0, scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    e.load_samples([Some(&a), None, None], &[], &chart(&[]));
    e.set_mics(&[mic("m1")]);
    let mut phone = Phone::new(e.add_external_mic("phone", None, &kara_core::FxPreset::Off.fx()).unwrap(), &e);
    quiet(&mut e, 100.0);
    e.start_recording(&RecordOptions { dir: dir.clone(), name: "take".into(), format: crate::RecordFormat::Wav, separate_mics: true }).unwrap();
    e.set_transport(&transport());
    let t0 = (e.frames + 2400) as f64;
    let clap = |f: f64| if f >= t0 && (f - t0) % 24000.0 < 48.0 { 0.5 } else { 0.0 };
    for _ in 0..500 {
        phone.until(&e, clap);
        e.render(480, |_, f| clap(f as f64)).unwrap();
    }
    let files = e.stop_recording().unwrap();
    assert_eq!(files.len(), 3);
    let read = |p: &PathBuf, step: usize| hound::WavReader::open(p).unwrap().samples::<i16>().step_by(step).map(|s| s.unwrap() as f32 / 32768.0).collect::<Vec<_>>();
    let centre = |x: &[f32], beat: usize| {
        let r = beat * 24000 - 2000..beat * 24000 + 4000;
        r.clone().map(|i| i as f64 * (x[i] * x[i]) as f64).sum::<f64>() / r.map(|i| (x[i] * x[i]) as f64).sum::<f64>() - 24.0 - beat as f64 * 24000.0
    };
    let (device, phone) = (read(&files[1], 1), read(&files[2], 1));
    let off = [1, 2, 3, 5, 6, 7, 8, 9].map(|b| (centre(&device, b) / 48.0, centre(&phone, b) / 48.0));
    println!("distance from the beat in ms (device, phone): {off:.2?}");
    assert!(off.iter().all(|o| o.0.abs() < 1.2 && o.1.abs() < 1.2));
    let length = read(&files[0], 2).len() as f64 / 48.0;
    println!("mix of 5000 ms: {length:.0} ms");
    assert!((length - (500.0 * 512.0 / 48.0 - 77.0)).abs() < 20.0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A room in which everything played comes back to both microphones.
fn howling_room(guard: Option<bool>, monitor: MonitorMode, headphones: bool, db: f32) -> (Vec<f32>, Vec<AudioEvent>) {
    let mut e = OfflineEngine::new(OfflineConfig { monitor, scoring: false, ..Default::default() });
    e.shared.master.set(1.0);
    e.shared.headphones.store(headphones, std::sync::atomic::Ordering::Relaxed);
    e.set_feedback_guard(guard);
    let off = kara_core::FxPreset::Off.fx();
    e.set_mics(&[MicConfig { fx: off.clone(), ..mic("a") }, MicConfig { fx: off, ..mic("b") }]);
    let ev = e.events();
    // Two reflections make some frequencies stronger than others, as any room does.
    let paths = [[(1920usize, 0.30f32), (2390, 0.24), (3701, 0.16)], [(1700, 0.22), (2611, 0.26), (3300, -0.14)]];
    let g = kara_dsp::voice::db_to_gain(db);
    let mut played = vec![0.0f32; 4096];
    let mut out = vec![];
    for step in 0..12_000 {
        let start = played.len();
        let x = e.render(QUANTUM, |k, f| {
            let now = start as i64 + (f as i64 - (step * QUANTUM) as i64);
            // Singing for the first four seconds.
            let voice = if f < 192_000 && (f / 24_000) % 2 == 0 { (0..5).map(|h| (f as f64 / 48_000.0 * TAU * 220.3 * (h + 1) as f64).sin() as f32 * 0.03).sum() } else { noise(f as usize) * 1e-4 };
            voice + g * paths[k].iter().map(|(d, a)| a * played[(now - *d as i64).max(0) as usize]).sum::<f32>()
        }).unwrap();
        let x = left(&x);
        played.extend(&x);
        out.extend(x);
    }
    (out, ev.try_iter().filter(|e| matches!(e, AudioEvent::Feedback { .. })).collect())
}

#[test]
fn howling_is_stopped_and_reported() {
    use MonitorMode::*;
    let tail = |x: &[f32]| 20.0 * rms(&x[x.len() - 48_000..]).max(1e-6).log10();
    let db = -1.0;
    let (raw, none) = howling_room(Some(false), Software, false, db);
    let (safe, events) = howling_room(None, Software, false, db);
    println!("unprotected {:.0} dB, protected {:.0} dB, {events:?}", tail(&raw), tail(&safe));
    assert!(tail(&raw) > -15.0 && none.is_empty(), "the room must howl");
    assert!(tail(&safe) < -45.0);
    for id in ["a", "b"] {
        let mine: Vec<bool> = events.iter().filter_map(|e| if let AudioEvent::Feedback { mic_id, active, .. } = e { (mic_id == id).then_some(*active) } else { None }).collect();
        assert!(mine.len() <= 6 && mine.iter().enumerate().all(|(i, a)| *a == (i % 2 == 0)), "only changes: {mine:?}");
    }
    assert!(!events.is_empty());
    // Automatic: neither with headphones nor when the mixing desk plays the voices.
    assert!(howling_room(None, Software, true, db).1.is_empty());
    assert!(howling_room(None, Hardware, false, db).1.is_empty());
    assert!(!howling_room(Some(true), Software, true, db).1.is_empty());
}

/// Over the simulated network the way round is long and jittery, and a phone needs the protection
/// even when the other microphones are monitored in hardware.
#[test]
fn a_phone_in_the_speakers_is_protected() {
    let run = |guard, db: f32| {
        let g = kara_dsp::voice::db_to_gain(db);
        let mut e = OfflineEngine::new(OfflineConfig { monitor: MonitorMode::Hardware, scoring: false, ..Default::default() });
        e.shared.master.set(1.0);
        e.set_feedback_guard(guard);
        let mut phone = Phone::new(e.add_external_mic("phone", None, &kara_core::FxPreset::Off.fx()).unwrap(), &e);
        e.set_mic_speaker("phone", Some(0.0)).unwrap();
        let ev = e.events();
        let mut out: Vec<f32> = vec![];
        for _ in 0..1500 {
            phone.until(&e, |f| {
                let back = |d: f64| if f >= d { out.get((f - d) as usize).copied().unwrap_or(0.0) } else { 0.0 };
                noise(f.max(0.0) as usize) * 1e-3 + g * (0.30 * back(960.0) - 0.24 * back(1430.0) + 0.16 * back(2741.0))
            });
            out.extend(left(&e.render(480, |_, _| 0.0).unwrap()));
        }
        (20.0 * rms(&out[out.len() - 96_000..]).max(1e-6).log10(), ev.try_iter().any(|e| matches!(e, AudioEvent::Feedback { active: true, .. })))
    };
    // It starts to howl at 4 dB; from 7 dB on the protection is not enough either.
    let (raw, safe) = (run(Some(false), 5.0), run(None, 5.0));
    println!("phone: unprotected {raw:?}, protected {safe:?}");
    assert!(raw.0 > -10.0 && !raw.1, "must howl");
    assert!(safe.0 < -35.0 && safe.1);
}

/// Television, amplifier and air between the computer and whoever hears it.
#[test]
fn any_microphone_measures_the_way_to_the_speakers() {
    for (tv, phone) in [(35.0, false), (180.0, false), (35.0, true), (180.0, true), (260.0, true)] {
        // The driver knows of 12 ms.
        let mut e = OfflineEngine::new(OfflineConfig { output_latency_ms: 12.0, ..Default::default() });
        let signal = crate::calibration_signal(-18.0);
        // Direct sound and a few walls.
        let room: Vec<f32> = (0..signal.len()).map(|i| [(0, 0.5), (190, -0.35), (610, 0.3), (1900, 0.2), (4100, 0.12)].iter().filter(|(d, _)| *d <= i).map(|(d, g)| signal[i - d] * g).sum()).collect();
        let from = 512 * 20;
        let hears = |f: f64| {
            let i = f - from as f64 - (tv + 1.0) * 48.0;
            room.get(i.max(0.0) as usize).copied().unwrap_or(0.0) + 0.02 * noise(f as usize)
        };
        let mut p = phone.then(|| Phone::new(e.add_external_mic("phone", None, &kara_core::FxPreset::Off.fx()).unwrap(), &e));
        if !phone {
            e.set_mics(&[mic("m1")]);
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        e.analysis.handle(Msg::Listen(tx));
        let key = e.key(if phone { "phone" } else { "m1" }).unwrap();
        let mut heard = crate::calibrate::Listening::new(key, signal.len());
        for k in 0..450 {
            if k == 20 {
                e.play_test_signal(-18.0);
            }
            if let Some(p) = &mut p {
                p.until(&e, hears);
            }
            e.render(512, |_, f| hears(f as f64)).unwrap();
        }
        let done = rx.try_iter().any(|t| heard.push(&t));
        let c = heard.result(&e.shared, phone).unwrap();
        println!("{tv} ms, phone {phone}: {c:?}");
        // Including the buffers of a local microphone, but not of a phone.
        let own = e.shared.mic_latency_ms.get();
        assert!(phone == (own == 0.0));
        assert!(done && c.confidence >= 0.5 && (c.round_trip_ms as f64 - tv - 1.0 - own as f64).abs() < 3.0, "{tv} {phone} {own} {c:?}");
        // From now on phones are judged with it too.
        e.shared.calibrated_ms.set(c.round_trip_ms);
        assert!((e.shared.playback_ms() + own - c.round_trip_ms).abs() < 0.1);
    }
}
