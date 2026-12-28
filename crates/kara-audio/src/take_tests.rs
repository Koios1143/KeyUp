use super::*;
use kara_core::{Chart, FxPreset, HarmonyKind, KeyMark, Note, Part};
use std::f64::consts::TAU;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        Self(crate::testing::temp_dir(name))
    }
    /// Interleaved, or mono with one channel.
    fn flac(&self, name: &str, x: &[f32], channels: u8) -> PathBuf {
        let p = self.0.join(name);
        let mut f = Flac::create(&p, channels).unwrap();
        f.write(x.iter().map(|s| pcm(*s))).unwrap();
        f.finish().unwrap();
        p
    }
    fn stem(&self, name: &str, n: usize, f: impl Fn(usize) -> f32) -> Option<StemFile> {
        let x: Vec<f32> = (0..n).flat_map(|i| [f(i), -f(i)]).collect();
        Some(StemFile { path: self.flac(name, &x, 2), gain_db: 0.0 })
    }
    fn count(&self) -> usize {
        std::fs::read_dir(&self.0).unwrap().count()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Left channel.
fn read(p: &Path) -> Vec<f32> {
    let (mut d, mut x) = (open(p).unwrap(), vec![]);
    while d.next(&mut x).unwrap() {}
    x.into_iter().step_by(2).collect()
}
fn meta(rate: f32, keys: &[(f64, i8)]) -> VoiceMeta {
    VoiceMeta {
        rate,
        keys: keys.iter().map(|k| KeyMark { at_ms: k.0, key: k.1 }).collect(),
        fx: None,
    }
}
fn sine(hz: f64, a: f32) -> impl Fn(usize) -> f32 {
    move |i| (TAU * hz * i as f64 / SR).sin() as f32 * a
}
fn noise(i: usize) -> f32 {
    let x = (i as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15);
    let x = (x ^ x >> 31).wrapping_mul(0xBF58476D1CE4E5B9);
    ((x >> 40) as f32 / 8388608.0 - 1.0) * 0.3
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn ms(x: &[f32], a: f64, b: f64) -> &[f32] {
    &x[(a * 48.0) as usize..(b * 48.0) as usize]
}
fn tone(x: &[f32], hz: f64, a: f64, b: f64) -> f64 {
    let x = ms(x, a, b);
    let (s, c) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| {
        let p = TAU * hz * i as f64 / SR;
        (s + *v as f64 * p.sin(), c + *v as f64 * p.cos())
    });
    2.0 * s.hypot(c) / x.len() as f64
}
/// A soft 1 kHz burst of 10 ms every half second.
fn burst(i: usize) -> f32 {
    let k = i % 24000;
    if k < 480 {
        sine(1000.0, 0.5)(k) * (std::f64::consts::PI * k as f64 / 480.0).sin() as f32
    } else {
        0.0
    }
}
/// How many ms the burst of this beat is late, if there is one. `rate` as in the take.
fn late(x: &[f32], beat: f64, rate: f64) -> Option<f64> {
    let centre = (beat + 5.0) / rate;
    let from = (centre - 60.0).max(0.0);
    let w = ms(x, from, centre + 60.0);
    let e: f64 = w.iter().map(|s| (s * s) as f64).sum();
    (e > 1.0).then(|| {
        from + w.iter().enumerate().map(|(i, s)| i as f64 * (s * s) as f64).sum::<f64>() / e / 48.0
            - centre
    })
}
fn go() -> impl FnMut(f32) -> bool {
    |_| true
}
fn off() -> VoiceFx {
    FxPreset::Off.fx()
}
fn job(paths: SongPaths, duration_ms: f64) -> Mix {
    Mix {
        paths,
        meta: meta(1.0, &[(0.0, 0)]),
        guide: None,
        instrumental: 1.0,
        backing: 0.0,
        lead: 0.0,
        fill: vec![],
        voices: vec![],
        duration_ms,
        cut: None,
    }
}
fn sung(path: &Path) -> Voice {
    Voice { path: path.into(), fx: off(), gain: 1.0, delay_ms: 0.0, windows: vec![], keys: vec![] }
}

#[test]
fn an_unchanged_stem_is_bit_exact() {
    let d = Dir::new("take-plain");
    let n = 100_001;
    // The lead is a little shorter, but the files must fit together.
    let paths = SongPaths {
        instrumental: d.stem("i.flac", n, noise),
        lead: d.stem("l.flac", n - 5000, |i| noise(i + 99)),
        ..Default::default()
    };
    let out = d.0.join("out.flac");
    assert!(stem(&paths, Stem::Instrumental, &meta(1.0, &[(0.0, 0)]), &out, &mut go()).unwrap());
    let want: Vec<f32> = (0..n).map(|i| pcm(noise(i)) as f32 / 32768.0).collect();
    assert!(read(&out) == want, "bit exact");
    assert!(stem(&paths, Stem::Lead, &meta(1.0, &[]), &out, &mut go()).unwrap());
    let lead = read(&out);
    assert!(lead.len() == n && lead[n - 5000..].iter().all(|s| *s == 0.0));
    assert!(
        !stem(&paths, Stem::Backing, &meta(1.0, &[]), &d.0.join("none.flac"), &mut go()).unwrap()
    );
    assert_eq!(d.count(), 3);

    let gain = SongPaths {
        original: paths.instrumental.clone().map(|f| StemFile { gain_db: -6.0, ..f }),
        ..Default::default()
    };
    assert!(stem(&gain, Stem::Instrumental, &meta(1.0, &[]), &out, &mut go()).unwrap());
    assert!(read(&out).iter().zip(&want).all(|(a, b)| (a - b * 0.501_187_2).abs() < 2e-5));
    assert!(!stem(&gain, Stem::Lead, &meta(1.0, &[]), &out, &mut go()).unwrap());
    assert!(matches!(
        stem(&SongPaths::default(), Stem::Instrumental, &meta(1.0, &[]), &out, &mut go()),
        Err(Error::NoStems)
    ));
}

#[test]
fn stems_follow_key_and_speed_on_time() {
    let d = Dir::new("take-keys");
    let n = 48000 * 12;
    let paths = SongPaths {
        instrumental: d.stem("i.flac", n, burst),
        lead: d.stem("l.flac", n, burst),
        ..Default::default()
    };
    let band = SongPaths { original: d.stem("o.flac", n, sine(440.0, 0.3)), ..Default::default() };
    let out = d.0.join("out.flac");
    let marks = [(0.0, 0), (3250.0, 2), (6250.0, -3), (9250.0, 0)];
    for rate in [1.0f32, 0.8, 1.25] {
        let r = rate as f64;
        let m = meta(rate, &marks);
        for which in [Stem::Instrumental, Stem::Lead] {
            stem(&paths, which, &m, &out, &mut go()).unwrap();
            let x = read(&out);
            assert_eq!(x.len(), (n as f64 / r).round() as usize);
            let worst = (0..24)
                .map(|b| late(&x, b as f64 * 500.0, r).expect("burst").abs())
                .fold(0.0, f64::max);
            println!("{which:?} at {rate}: at most {worst:.2} ms off");
            assert!(worst < 1.0, "{which:?} at {rate}: {worst}");
        }
        stem(&band, Stem::Instrumental, &m, &out, &mut go()).unwrap();
        let x = read(&out);
        for (from, key) in marks {
            let hz = 440.0 * 2f64.powf(key as f64 / 12.0);
            let level = tone(&x, hz, (from + 150.0) / r, (from + 400.0) / r).max(tone(
                &x,
                hz,
                (from + 1000.0) / r,
                (from + 1250.0) / r,
            ));
            assert!((level - 0.3).abs() < 0.04, "key {key} at {from} ms, rate {rate}: {level}");
        }
        // The change itself takes a few dozen milliseconds.
        let before = tone(&x, 440.0, 3000.0 / r, 3250.0 / r - 60.0);
        assert!(before > 0.25, "old key until the mark: {before}");
        let step = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.05, "no clicks: {step}");
    }
}

#[test]
fn effects_do_not_move_the_voice() {
    let d = Dir::new("take-fx");
    let raw: Vec<f32> = (0..48000 * 4).map(burst).collect();
    let file = d.flac("raw.flac", &raw, 1);
    let out = d.0.join("out.flac");
    let m = meta(1.0, &[(0.0, 0)]);
    voice(&file, &off(), &[], None, &m, true, &out, &mut go()).unwrap();
    let x = read(&out);
    assert_eq!(x.len(), raw.len(), "nothing rings");
    assert!(x.iter().zip(&raw).all(|(a, b)| (a - b).abs() < 1e-4), "untouched");
    // A held vowel instead of a click, or there is nothing to tune.
    let vowel = |i: usize| {
        (1..12)
            .map(|h| sine(220.0 * 2f64.powf(0.4 / 12.0) * h as f64, 0.1 / h as f32)(i))
            .sum::<f32>()
    };
    let words = |sound: &dyn Fn(usize) -> f32| -> Vec<f32> {
        (0..48000 * 4)
            .map(|i| {
                if i % 48000 < 24000 {
                    sound(i) * (std::f64::consts::PI * (i % 48000) as f64 / 24000.0).sin() as f32
                } else {
                    0.0
                }
            })
            .collect()
    };
    let chart = Chart {
        version: 1,
        song_id: String::new(),
        lines: vec![],
        notes: vec![Note {
            start_ms: 0,
            end_ms: 4000,
            midi: 57.0,
            part: Part::A,
            line: None,
            token: None,
            confidence: 1.0,
        }],
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    };
    let guide = Arc::new(VoiceGuide::new(Some(&chart), Some("A"), Some(120.0)));
    for fx in [
        VoiceFx { tune: 1.0, ..off() },
        VoiceFx { harmony: HarmonyKind::Upper, ..off() },
        VoiceFx { compressor: 0.5, treble_db: 4.0, ..off() },
        FxPreset::Concert.fx(),
    ] {
        let sings = fx.tune > 0.0 || fx.harmony != HarmonyKind::Off;
        let words = if sings { words(&vowel) } else { words(&noise) };
        let file = d.flac("words.flac", &words, 1);
        for mono in [false, true] {
            voice(&file, &fx, &[], Some(guide.clone()), &m, mono, &out, &mut go()).unwrap();
            let x = read(&out);
            for k in 1..4 {
                let word = k * 48000 - 4800..k * 48000 + 30000;
                let (off, limit) = if sings {
                    // Another pitch, so compare the middles. Whole cycles, here 4.5 ms long, are
                    // moved to where they fit best.
                    let middle = |x: &[f32]| {
                        let (sum, e) = x.iter().enumerate().fold((0.0, 0.0), |(s, e), (i, v)| {
                            (s + i as f64 * v.abs() as f64, e + v.abs() as f64)
                        });
                        sum / e / 48.0
                    };
                    (middle(&x[word.clone()]) - middle(&words[word]), 2.0)
                } else {
                    // The shift that fits best. A compressor changes where the middle is.
                    let fit = |by: i64| {
                        word.clone()
                            .step_by(7)
                            .map(|i| (words[i] * x[(i as i64 + by) as usize]) as f64)
                            .sum::<f64>()
                    };
                    (
                        (-1500..1500).max_by(|a, b| fit(*a).total_cmp(&fit(*b))).unwrap() as f64
                            / 48.0,
                        0.2,
                    )
                };
                assert!(off.abs() < limit, "{off} ms with {fx:?}");
            }
            if fx.tune == 1.0 {
                let (right, wrong) = (
                    tone(&x, 220.0, 1200.0, 1450.0),
                    tone(&x, 220.0 * 2f64.powf(0.4 / 12.0), 1200.0, 1450.0),
                );
                assert!(right > 3.0 * wrong, "tuned to the song: {right} {wrong}");
            }
            if fx.reverb > 0.0 {
                assert!(x.len() > words.len() + 24000, "the end of the reverb is there");
                assert!(rms(&x[x.len() - 4800..]) < 1e-3);
            }
        }
    }
}

#[test]
fn a_wav_from_a_browser_is_on_time() {
    let d = Dir::new("take-wav");
    for rate in [44_100u32, 48_000, 16_000] {
        let p = d.0.join("raw.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&p, spec).unwrap();
        for i in 0..rate * 60 {
            let t = i as f64 / rate as f64;
            let k = t % 0.5;
            w.write_sample(if k < 0.01 {
                ((TAU * 1000.0 * k).sin() * (TAU * 50.0 * k).sin() * 16000.0) as i16
            } else {
                0
            })
            .unwrap();
        }
        w.finalize().unwrap();
        let out = d.0.join("out.flac");
        mix(
            &Mix { voices: vec![sung(&p)], ..job(SongPaths::default(), 60_000.0) },
            &out,
            &mut go(),
        )
        .unwrap();
        let x = read(&out);
        assert_eq!(x.len(), 48000 * 60);
        for beat in [0.0, 500.0, 30_000.0, 59_500.0] {
            let off = late(&x, beat, 1.0).unwrap();
            assert!(off.abs() < 0.1, "{rate} Hz at {beat}: {off}");
        }
    }
}

#[test]
fn a_mix_is_in_time_and_only_where_it_should_be() {
    let d = Dir::new("take-mix");
    let n = 48000 * 10;
    let paths = SongPaths {
        instrumental: d.stem("i.flac", n, sine(200.0, 0.1)),
        lead: d.stem("l.flac", n, sine(700.0, 0.2)),
        backing: d.stem("b.flac", n, sine(500.0, 0.1)),
        ..Default::default()
    };
    let raw = |hz: f64| (0..n).map(sine(hz, 0.2)).collect::<Vec<_>>();
    let (a, b) = (d.flac("a.flac", &raw(1100.0), 1), d.flac("b1.flac", &raw(1500.0), 1));
    let out = d.0.join("out.flac");
    let j = Mix {
        backing: 0.5,
        fill: vec![(3000.0, 4000.0), (4000.0, 5000.0)],
        voices: vec![
            Voice {
                windows: vec![(1000.0, 2000.0), (2000.0, 3000.0), (6000.0, 7000.0)],
                ..sung(&a)
            },
            Voice { windows: vec![(5000.0, 6000.0)], gain: 2.0, ..sung(&b) },
        ],
        ..job(paths, 9000.0)
    };
    let mut seen = vec![];
    mix(&j, &out, &mut |p| {
        seen.push(p);
        true
    })
    .unwrap();
    assert!(
        seen.windows(2).all(|w| w[0] <= w[1]) && seen.len() > 20 && *seen.last().unwrap() == 1.0
    );
    let x = read(&out);
    assert_eq!(x.len(), 48000 * 9);
    let check = |hz: f64, level: f64, windows: &[(f64, f64)]| {
        for t in (0..90).map(|t| t as f64 * 100.0) {
            let on = windows.iter().any(|w| w.0 <= t && t < w.1);
            let edge = windows.iter().any(|w| w.0 == t || w.1 == t + 100.0);
            let got = tone(&x, hz, t, t + 100.0);
            assert!(
                (got - if on { level } else { 0.0 }).abs()
                    < if edge && on { 0.12 * level } else { 0.004 },
                "{hz} Hz at {t} ms: {got}"
            );
        }
    };
    check(200.0, 0.1, &[(0.0, 9000.0)]);
    check(500.0, 0.05, &[(0.0, 9000.0)]);
    check(700.0, 0.2, &[(3000.0, 5000.0)]);
    check(1100.0, 0.2, &[(1000.0, 3000.0), (6000.0, 7000.0)]);
    check(1500.0, 0.4, &[(5000.0, 6000.0)]);

    // Effects ring past the window.
    let echo = VoiceFx { echo: 0.8, echo_ms: 300.0, echo_feedback: 0.0, ..off() };
    let j = Mix {
        instrumental: 0.0,
        voices: vec![Voice { fx: echo, windows: vec![(1000.0, 1200.0)], ..sung(&a) }],
        ..job(SongPaths::default(), 3000.0)
    };
    mix(&j, &out, &mut go()).unwrap();
    let x = read(&out);
    assert!(
        rms(ms(&x, 0.0, 999.0)) == 0.0
            && rms(ms(&x, 1220.0, 1290.0)) < 0.005
            && rms(ms(&x, 1320.0, 1480.0)) > 0.02
    );
}

/// The same samples as in the whole mix, with effects, limiter, key and speed.
#[test]
fn a_cut_is_the_same_part_of_the_whole_mix() {
    let d = Dir::new("take-cut");
    let n = 48000 * 12;
    let paths = SongPaths {
        instrumental: d.stem("i.flac", n, |i| noise(i) * 2.0 + burst(i)),
        lead: d.stem("l.flac", n, sine(700.0, 0.4)),
        ..Default::default()
    };
    let raw =
        d.flac("a.flac", &(0..n).map(|i| burst(i) + sine(330.0, 0.5)(i)).collect::<Vec<_>>(), 1);
    let (whole, part) = (d.0.join("whole.flac"), d.0.join("part.flac"));
    let cut = |start_ms, end_ms, fade_in_ms, fade_out_ms| Cut {
        start_ms,
        end_ms,
        fade_in_ms,
        fade_out_ms,
    };
    for (rate, key) in [(1.0, 0), (1.25, 2)] {
        let hall = VoiceFx { echo: 0.6, echo_ms: 280.0, ..FxPreset::Concert.fx() };
        let j = Mix {
            meta: meta(rate, &[(0.0, 0), (2500.0, key)]),
            fill: vec![(3000.0, 5000.0)],
            voices: vec![Voice {
                fx: hall,
                gain: 1.5,
                windows: vec![(1000.0, 7000.0)],
                ..sung(&raw)
            }],
            ..job(paths.clone(), 12_000.0)
        };
        mix(&j, &whole, &mut go()).unwrap();
        let all = read(&whole);
        for c in [
            cut(3210.0, 8456.7, 400.0, 1200.0),
            cut(0.0, 5000.0, 400.0, 0.0),
            cut(6000.0, 12_000.0, 0.0, 900.0),
        ] {
            let mut seen = vec![];
            mix(&Mix { cut: Some(c), ..j.clone() }, &part, &mut |p| {
                seen.push(p);
                true
            })
            .unwrap();
            assert!(seen.windows(2).all(|w| w[0] <= w[1]) && *seen.last().unwrap() == 1.0);
            let x = read(&part);
            let frame = |ms: f64| (ms * 48.0 / rate as f64).round() as usize;
            let (from, to) = (frame(c.start_ms), frame(c.end_ms));
            assert_eq!(x.len(), to - from);
            let ends = |ms: f32, on: bool| if on { (ms as usize * 48).max(480) } else { 0 };
            let (a, b) = (ends(c.fade_in_ms, from > 0), ends(c.fade_out_ms, to < all.len()));
            assert_eq!(x[a..x.len() - b], all[from + a..to - b], "{rate} {c:?}");
            for (i, (got, was)) in x.iter().zip(&all[from..to]).enumerate() {
                let g = (i as f32 / a.max(1) as f32)
                    .min(if a > 0 { 1.0 } else { f32::MAX })
                    .min((x.len() - i) as f32 / b.max(1) as f32)
                    .min(1.0);
                let g = if a == 0 && i < x.len() - b { 1.0 } else { g };
                assert!((got - was * g).abs() < 1e-4, "{i}: {got}, {was} * {g}");
            }
        }
    }
    let r = mix(
        &Mix { cut: Some(cut(5000.0, 5000.0, 0.0, 0.0)), ..job(paths, 12_000.0) },
        &part,
        &mut go(),
    );
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
}

#[test]
fn voices_stay_on_the_song_at_any_key_and_speed() {
    let d = Dir::new("take-sync");
    let n = 48000 * 8;
    let paths = SongPaths { instrumental: d.stem("i.flac", n, burst), ..Default::default() };
    let out = d.0.join("out.flac");
    for rate in [1.0f32, 0.8, 1.25] {
        let r = rate as f64;
        // Sung exactly to what was heard, 0.25 s of song after it.
        let raw: Vec<f32> = (0..(n as f64 / r) as usize)
            .map(|i| {
                let song = i as f64 * r / 48.0;
                let k = (song - 250.0).rem_euclid(500.0) / r;
                if song > 250.0 && k < 10.0 {
                    ((TAU * k).sin() * (TAU * k / 20.0).sin() * 0.5) as f32
                } else {
                    0.0
                }
            })
            .collect();
        let raw = d.flac("raw.flac", &raw, 1);
        for delay in [0.0f32, 40.0, -40.0] {
            // The window covers the delayed voice exactly.
            let windows = vec![(700.0 + delay as f64 * r, 7900.0)];
            let j = Mix {
                meta: meta(rate, &[(0.0, 0), (3100.0, 4)]),
                voices: vec![Voice { delay_ms: delay, windows, ..sung(&raw) }],
                ..job(paths.clone(), 8000.0)
            };
            mix(&j, &out, &mut go()).unwrap();
            let x = read(&out);
            assert_eq!(x.len(), (n as f64 / r).round() as usize);
            for k in 0..16 {
                let beat = k as f64 * 500.0;
                let song = late(&x, beat, r).unwrap();
                assert!(song.abs() < 1.0, "music {song} ms off at {beat}, rate {rate}");
                // `late` expects the middle 5 ms of song after the beat; here it is 5 ms of real
                // time.
                let shifted = beat + 250.0 + delay as f64 * r;
                let voice = late(&x, shifted + 5.0 * r - 5.0, r);
                assert_eq!(voice.is_some(), k > 0, "{beat} {delay} {rate} {voice:?}");
                assert!(
                    voice.is_none_or(|v| v.abs() < 0.2),
                    "voice {voice:?} ms off at {beat}, rate {rate}, delay {delay}"
                );
            }
        }
    }
}

#[test]
fn eight_loud_voices_do_not_clip() {
    let d = Dir::new("take-loud");
    let n = 48000 * 5;
    let paths =
        SongPaths { instrumental: d.stem("i.flac", n, sine(90.0, 0.9)), ..Default::default() };
    let voices = (0..8)
        .map(|k| Voice {
            gain: 2.0,
            fx: if k % 2 == 0 { FxPreset::Studio.fx() } else { off() },
            ..sung(&d.flac(
                &format!("{k}.flac"),
                &(0..n).map(sine(200.0 + 70.0 * k as f64, 0.8)).collect::<Vec<_>>(),
                1,
            ))
        })
        .collect();
    let out = d.0.join("out.flac");
    mix(&Mix { voices, ..job(paths, 5000.0) }, &out, &mut go()).unwrap();
    let x = read(&out);
    let peak = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(peak <= 0.967 && peak > 0.9, "{peak}");
}

#[test]
fn cancelling_and_failing_leave_nothing() {
    let d = Dir::new("take-cancel");
    let paths =
        SongPaths { instrumental: d.stem("i.flac", 48000 * 60, noise), ..Default::default() };
    let out = d.0.join("out.flac");
    let mut n = 0;
    let r = mix(&job(paths.clone(), 60_000.0), &out, &mut |_| {
        n += 1;
        n < 5
    });
    assert!(matches!(r, Err(Error::Cancelled)) && n == 5);
    assert_eq!(d.count(), 1);
    std::fs::write(d.0.join("bad.flac"), b"nothing").unwrap();
    let r = mix(
        &Mix { voices: vec![sung(&d.0.join("bad.flac"))], ..job(paths, 60_000.0) },
        &out,
        &mut go(),
    );
    assert!(matches!(r, Err(Error::Decode { .. })));
    assert_eq!(d.count(), 2);
}

#[test]
fn loudness_ignores_pauses_and_suggests_a_balance() {
    let d = Dir::new("take-level");
    // A 1 kHz sine at -23 dBFS (peak) in both channels is -23 LUFS.
    let a = 10f32.powf(-23.0 / 20.0);
    let n = 48000 * 20;
    let paths =
        SongPaths { instrumental: d.stem("i.flac", n, sine(1000.0, a)), ..Default::default() };
    let song = song_level_db(&paths).unwrap();
    assert!((song + 23.0).abs() < 0.1, "{song}");
    let louder = SongPaths {
        instrumental: paths.instrumental.map(|f| StemFile { gain_db: 6.0, ..f }),
        ..Default::default()
    };
    assert!((song_level_db(&louder).unwrap() - song - 6.0).abs() < 0.1);
    // Sings a quarter of the time, and somebody else much louder in the last five seconds.
    let raw = d.flac(
        "raw.flac",
        &(0..n)
            .map(|i| {
                if i >= n * 3 / 4 {
                    sine(1000.0, 0.9)(i)
                } else if i / 96000 % 4 == 0 {
                    sine(1000.0, a * 0.5)(i)
                } else {
                    noise(i) * 1e-3
                }
            })
            .collect::<Vec<_>>(),
        1,
    );
    let m = meta(1.0, &[]);
    let own = level_db(&raw, &m, &[(0.0, 15_000.0)]).unwrap();
    // Blocks at the edges of a phrase count with less, as the standard has it.
    assert!((own + 29.0).abs() < 1.5, "{own}");
    assert!(level_db(&raw, &m, &[]).unwrap() > -10.0);
    assert_eq!(level_db(&raw, &m, &[(2500.0, 7500.0)]), None);
    assert_eq!(level_db(&d.0.join("missing.flac"), &m, &[]), None);
    assert!((suggest_gain_db(-29.0, -23.0) - 7.5).abs() < 1e-3);
    assert_eq!(
        (
            suggest_gain_db(-60.0, -14.0),
            suggest_gain_db(0.0, -30.0),
            suggest_gain_db(f32::NAN, 0.0)
        ),
        (18.0, -12.0, 0.0)
    );
}

#[test]
#[ignore = "prints how long everything takes; run it with --release"]
fn how_fast() {
    let d = Dir::new("take-fast");
    let n = 48000 * 240;
    let music = |s: usize| {
        move |i: usize| {
            (0..6)
                .map(|h| {
                    sine(110.0 * (h + s) as f64, 0.05)(i) * (1.0 - (i % 24000) as f32 / 24000.0)
                })
                .sum::<f32>()
                + noise(i) * 0.05
        }
    };
    let paths = SongPaths {
        instrumental: d.stem("i.flac", n, music(1)),
        lead: d.stem("l.flac", n, music(3)),
        backing: d.stem("b.flac", n, music(4)),
        ..Default::default()
    };
    let raw = d.flac(
        "v.flac",
        &(0..n).map(|i| if i % 200_000 < 150_000 { music(2)(i) } else { 0.0 }).collect::<Vec<_>>(),
        1,
    );
    let out = d.0.join("out.flac");
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{what}: {:.2} s", t.elapsed().as_secs_f64());
    };
    for (count, rate, key) in [(2, 1.0, 0), (2, 1.0, 2), (2, 0.9, 0), (8, 1.0, 2)] {
        let voices = vec![Voice { fx: FxPreset::Karaoke.fx(), ..sung(&raw) }; count];
        let j = Mix {
            backing: 0.5,
            lead: 0.2,
            meta: meta(rate, &[(0.0, key)]),
            voices,
            ..job(paths.clone(), 240_000.0)
        };
        time(&format!("mix, {count} voices, rate {rate}, key {key}"), &mut || {
            mix(&j, &out, &mut go()).unwrap()
        });
    }
    time("two tuned voices", &mut || {
        mix(
            &Mix {
                voices: vec![Voice { fx: FxPreset::Robot.fx(), ..sung(&raw) }; 2],
                ..job(paths.clone(), 240_000.0)
            },
            &out,
            &mut go(),
        )
        .unwrap()
    });
    time("stem, key 2", &mut || {
        _ = stem(&paths, Stem::Instrumental, &meta(1.0, &[(0.0, 2)]), &out, &mut go()).unwrap()
    });
    time("voice", &mut || {
        voice(&raw, &FxPreset::Karaoke.fx(), &[], None, &meta(1.0, &[]), true, &out, &mut go())
            .unwrap()
    });
    time("recording of one microphone", &mut || _ = d.flac("w.flac", &read(&raw), 1));
    time("song level", &mut || _ = song_level_db(&paths));
    time("voice level", &mut || _ = level_db(&raw, &meta(1.0, &[]), &[]));
}

/// Everybody chose a key of their own: together they are heard in one, the notes an octave apart at
/// most.
#[test]
fn a_voice_sung_in_another_key_is_moved_to_the_song() {
    let d = Dir::new("take-own-key");
    let n = 48000 * 6;
    // Harmonics, so that there is a voice to find cycles in.
    let raw = d.flac(
        "a.flac",
        &(0..n)
            .map(|i| (1..6).map(|h| sine(220.0 * h as f64, 0.12 / h as f32)(i)).sum())
            .collect::<Vec<f32>>(),
        1,
    );
    let out = d.0.join("out.flac");
    let keys = |k: i8| vec![KeyMark { at_ms: 0.0, key: k }];
    for (own, song, want) in [(-2, 0, 2.0), (3, 0, -3.0), (-4, 5, -3.0), (0, 0, 0.0)] {
        let j = Mix {
            meta: meta(1.0, &[(0.0, song)]),
            instrumental: 0.0,
            voices: vec![Voice { keys: keys(own), ..sung(&raw) }],
            ..job(SongPaths::default(), 6000.0)
        };
        mix(&j, &out, &mut go()).unwrap();
        let x = read(&out);
        let at = |semis: f64| tone(&x, 220.0 * 2f64.powf(semis / 12.0), 2000.0, 4000.0);
        assert!(
            at(want) > 0.05
                && [-3.0, 0.0, 2.0].iter().filter(|s| **s != want).all(|s| at(*s) * 4.0 < at(want)),
            "{own} to {song}: {} of {want}",
            at(want)
        );
    }
}
