//! A karaoke box: singers on microphones that belong to an amplifier, KeyUp only plays the music.
//! Every way to get the voices back to the computer, simulated with real or synthetic singing.
//!
//! The `#[ignore]`d tests print the tables of the README from the Vocadito recordings, see
//! `kara-dsp/tests/ASSETS.md`.

#[path = "../../kara-dsp/tests/common/mod.rs"]
mod common;
#[path = "../../kara-dsp/tests/common/real.rs"]
mod real;

use kara_audio::*;
use kara_core::*;
use realfft::RealFftPlanner;
use std::collections::HashMap;
use std::sync::Arc;

const SR: f32 = 48_000.0;
/// Music before the first note.
const LEAD_MS: u32 = 5000;

fn at(ms: f64) -> usize {
    (ms * 48.0) as usize
}
fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}
fn resample(x: &[f32]) -> Vec<f32> {
    let step = real::SR as f64 / SR as f64;
    let n = (x.len() as f64 / step) as usize;
    (0..n.saturating_sub(1))
        .map(|i| {
            let p = i as f64 * step;
            let (k, f) = (p as usize, p.fract() as f32);
            x[k] * (1.0 - f) + x[(k + 1).min(x.len() - 1)] * f
        })
        .collect()
}
fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    let size = (x.len() + h.len()).next_power_of_two();
    let mut p = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (p.plan_fft_forward(size), p.plan_fft_inverse(size));
    let spec = |v: &[f32]| {
        let mut b = v.to_vec();
        b.resize(size, 0.0);
        let mut s = fwd.make_output_vec();
        fwd.process(&mut b, &mut s).unwrap();
        s
    };
    let (mut a, b) = (spec(x), spec(h));
    a.iter_mut().zip(&b).for_each(|(a, b)| *a = *a * *b / size as f32);
    let mut y = inv.make_output_vec();
    let last = a.len() - 1;
    (a[0].im, a[last].im) = (0.0, 0.0);
    inv.process(&mut a, &mut y).unwrap();
    y.truncate(x.len());
    y
}
fn delayed(x: &[f32], ms: f64) -> Vec<f32> {
    let mut y = vec![0.0; at(ms)];
    y.extend_from_slice(x);
    y.truncate(x.len());
    y
}
fn add(y: &mut [f32], x: &[f32], g: f32) {
    y.iter_mut().zip(x).for_each(|(a, b)| *a += g * b);
}

/// A song and somebody who sings it. Audio starts at song time 0.
struct Take {
    chart: Chart,
    f0: F0Track,
    voice: Vec<f32>,
    /// The original singer: same melody, different voice.
    guide: Vec<f32>,
    /// A second person in the same song, by interval in semitones.
    second: Box<dyn Fn(f32) -> Vec<f32> + Sync + Send>,
    /// -16 LUFS or so, like an imported song.
    music: Vec<f32>,
    ms: f64,
}
impl Take {
    fn new(
        mut chart: Chart,
        f0: F0Track,
        voice: Vec<f32>,
        music: Vec<f32>,
        truth: Arc<dyn Fn(f32) -> f32 + Sync + Send>,
    ) -> Self {
        let lead = LEAD_MS as f32 / 1000.0;
        chart
            .notes
            .iter_mut()
            .for_each(|n| (n.start_ms, n.end_ms) = (n.start_ms + LEAD_MS, n.end_ms + LEAD_MS));
        chart
            .lines
            .iter_mut()
            .for_each(|n| (n.start_ms, n.end_ms) = (n.start_ms + LEAD_MS, n.end_ms + LEAD_MS));
        let hops = (LEAD_MS as f32 / f0.hop_ms) as usize;
        let f0 = F0Track {
            hop_ms: f0.hop_ms,
            cents: [vec![0; hops], f0.cents].concat(),
            rms_db: [vec![-120; hops], f0.rms_db].concat(),
        };
        let voice = [vec![0.0; at(LEAD_MS as f64)], voice].concat();
        let seconds = voice.len() as f32 / SR + 1.0;
        let t = truth.clone();
        let guide = common::voice(SR, seconds, move |s| (t(s - lead), 1.1));
        let second = Box::new(move |up: f32| {
            let t = truth.clone();
            common::voice(SR, seconds, move |s| {
                // Not in lockstep with the first: later, with a slower and wider wobble.
                (
                    t(s - lead - 0.035)
                        + up
                        + 0.12 * (4.1 * s).sin()
                        + 0.2 * (std::f32::consts::TAU * 5.2 * s).sin(),
                    0.95,
                )
            })
        });
        let n = (seconds * SR) as usize * 2;
        let mut music: Vec<f32> = music.iter().cycle().take(n).copied().collect();
        let g = 0.13 / common::rms(&music);
        music.iter_mut().for_each(|v| *v *= g);
        Take { chart, f0, voice, guide, second, music, ms: seconds as f64 * 1000.0 }
    }
    /// Root mean square while singing.
    fn level(&self, x: &[f32]) -> f32 {
        let hop = at(self.f0.hop_ms as f64);
        let sung: Vec<f32> = self
            .f0
            .cents
            .iter()
            .enumerate()
            .filter(|c| *c.1 > 0)
            .flat_map(|(i, _)| x.get(i * hop..(i + 1) * hop).unwrap_or(&[]).iter().copied())
            .collect();
        common::rms(&sung).max(1e-9)
    }
}
fn synthetic(seed: u64) -> Take {
    let (chart, f0) = common::song(seed, 5);
    let (cents, hop) = (f0.cents.clone(), f0.hop_ms);
    let truth = move |s: f32| {
        cents
            .get((s.max(0.0) * 1000.0 / hop) as usize)
            .filter(|c| **c > 0 && s >= 0.0)
            .map_or(f32::NAN, |c| *c as f32 / 100.0)
    };
    let t = truth.clone();
    let seconds = f0.cents.len() as f32 * hop / 1000.0 + 0.5;
    let voice = common::voice(SR, seconds, |s| {
        (t(s) + 0.1 * (5.1 * s).sin() + 0.15 * (std::f32::consts::TAU * 5.6 * s).sin(), 1.0)
    });
    let (l, r) = common::backing(SR, 12.0, seed);
    Take::new(
        chart,
        f0,
        voice,
        l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect(),
        Arc::new(truth),
    )
}
fn recorded(split: real::Split, count: usize) -> Vec<Take> {
    let songs: Vec<Vec<f32>> = real::backings()
        .iter()
        .map(|(_, l, r)| {
            resample(l).into_iter().zip(resample(r)).flat_map(|(a, b)| [a, b]).collect()
        })
        .collect();
    real::clips(split)
        .into_iter()
        .take(count)
        .enumerate()
        .map(|(i, c)| {
            let (f0, hop) = (c.f0.clone(), c.hop);
            let truth = move |s: f32| {
                if s < 0.0 {
                    f32::NAN
                } else {
                    f0.get((s as f64 / hop).round() as usize).copied().flatten().unwrap_or(f32::NAN)
                }
            };
            Take::new(
                real::chart(&c, 0.0, 1.0),
                real::reference(&c, 1.0),
                resample(&c.audio),
                songs[i % songs.len()].clone(),
                Arc::new(truth),
            )
        })
        .collect()
}

/// What an amplifier with its own echo sends to its speakers and its REC OUT.
fn amp(x: &[f32], echo_db: f32) -> Vec<f32> {
    let (d, mut wet, g) = (at(210.0), vec![0.0; x.len()], db(echo_db));
    for i in d..x.len() {
        wet[i] = x[i - d] + 0.4 * wet[i - d];
    }
    x.iter().zip(&wet).map(|(a, w)| a + g * w).collect()
}
/// From the loudspeakers to a device on the table.
fn in_room(x: &[f32], seed: u64) -> Vec<f32> {
    convolve(x, &common::room(SR, 9.0, 0.35, seed))
}

struct Stage<'a> {
    take: &'a Take,
    /// Between the computer's output and the amplifier's speakers, e.g. a television.
    delay_ms: f64,
    guide: f32,
    /// Everybody in one microphone. The program is told.
    shared: bool,
    /// What leaves the speakers of the amplifier, mono, by output frame.
    heard: Vec<f32>,
}
impl<'a> Stage<'a> {
    fn new(take: &'a Take, delay_ms: f64, guide: f32) -> Self {
        let mut s = Stage { take, delay_ms, guide, shared: true, heard: vec![] };
        let out = s.engine(false).render(at(take.ms), |_, _| 0.0).unwrap();
        let mono: Vec<f32> = out.chunks_exact(2).map(|c| 0.5 * (c[0] + c[1])).collect();
        s.heard = delayed(&mono, delay_ms);
        s
    }
    fn engine(&self, scoring: bool) -> OfflineEngine {
        let mut e = OfflineEngine::new(OfflineConfig {
            output_latency_ms: self.delay_ms as f32,
            monitor: MonitorMode::Off,
            cancel_bleed: true,
            scoring,
            shared_mics: self.shared,
        });
        let guide: Vec<f32> = self.take.guide.iter().flat_map(|v| [*v; 2]).collect();
        e.load_samples_with(
            [Some(&self.take.music), Some(&guide), None],
            &self.take.chart,
            Some(self.take.f0.clone()),
        );
        e.set_transport(&Transport {
            playing: true,
            mix: Mix { instrumental: 1.0, lead: self.guide, backing: 0.0, mic: 1.0 },
            ..Default::default()
        });
        e
    }
    /// A voice as the singer's microphone gets it: in time with what comes out of the speakers.
    fn sung(&self, voice: &[f32]) -> Vec<f32> {
        let g = 0.1 / self.take.level(voice);
        let mut v: Vec<f32> = voice.iter().map(|v| v * g).collect();
        v.resize(self.heard.len(), 0.0);
        delayed(&v, self.delay_ms + 5.0)
    }
    fn play(&self, mics: &[Vec<f32>], parts: &[Part]) -> Vec<ScoreResult> {
        let mut e = self.engine(true);
        let ids: Vec<String> = (0..mics.len()).map(|i| format!("m{i}")).collect();
        let config = |id: &String| MicConfig {
            id: id.clone(),
            device_id: String::new(),
            channel: 0,
            label: id.clone(),
            gain_db: 0.0,
            fx: FxPreset::Off.fx(),
            enabled: true,
            profile_id: None,
        };
        e.set_mics(&ids.iter().map(config).collect::<Vec<_>>());
        e.set_singers(
            ids.iter().cloned().zip(parts.iter().map(|p| vec![*p])).collect::<HashMap<_, _>>(),
            Difficulty::Normal,
        );
        let ev = e.events();
        let (mut out, mut results) = (vec![], None);
        for _ in 0..(self.take.ms / 1000.0) as usize + 2 {
            out.extend(
                e.render(at(1000.0), |k, f| mics[k].get(f as usize).copied().unwrap_or(0.0))
                    .unwrap(),
            );
            results = results.or(ev.try_iter().find_map(|e| {
                if let AudioEvent::Ended { results } = e { Some(results) } else { None }
            }));
        }
        // Nothing of the microphones may come back: the amplifier plays them already.
        let own = out.chunks_exact(2).map(|c| 0.5 * (c[0] + c[1]));
        assert!(
            own.zip(&self.heard[at(self.delay_ms)..]).all(|(a, b)| (a - b).abs() < 1e-6),
            "output depends on the microphones"
        );
        let mut r = results.expect("ended");
        r.sort_by(|a, b| a.mic_id.cmp(&b.mic_id));
        r.into_iter().map(|r| r.result).collect()
    }
    fn one(&self, mic: Vec<f32>) -> f32 {
        self.play(&[mic], &[Part::All])[0].total
    }
    /// Two microphones in two hands, each with a little of the other singer and the speakers.
    fn held(&self, one: &[f32], two: &[f32]) -> [Vec<f32>; 2] {
        let (one, two, music) = (self.sung(one), self.sung(two), in_room(&self.heard, 3));
        let hear = |own: &[f32], other: &[f32]| {
            let mut m = own.to_vec();
            add(&mut m, other, db(-24.0));
            add(&mut m, &music, 0.1 * db(-15.0) / common::rms(&music));
            m
        };
        [hear(&one, &two), hear(&two, &one)]
    }
    /// The device on the table: everything through speakers and air, voice `ratio` dB over the
    /// music.
    fn table(&self, voice: Option<&[f32]>, ratio: f32, seed: u64) -> Vec<f32> {
        let mut mix = in_room(&self.heard, seed);
        if let Some(v) = voice {
            add(
                &mut mix,
                &in_room(&amp(v, -9.0), seed + 7),
                self.take.level(&self.heard) * db(ratio) / 0.1,
            );
        }
        let g = 0.05 / common::rms(&mix);
        mix.iter_mut().for_each(|v| *v *= g);
        common::add_noise(&mut mix, 3e-4, seed);
        mix
    }
    /// One cable with everything in it. `music` in dB relative to the voices.
    fn rec_out(&self, voices: &[Vec<f32>], echo_db: f32, music: Option<f32>) -> Vec<f32> {
        let mut dry = vec![0.0; self.heard.len()];
        voices.iter().for_each(|v| add(&mut dry, v, 1.0));
        let mut out = amp(&dry, echo_db);
        if let Some(m) = music {
            add(&mut out, &self.heard, 0.1 * db(m) / self.take.level(&self.heard));
        }
        common::add_noise(&mut out, 1e-4, 5);
        out
    }
}

struct Column(Vec<f32>);
impl Column {
    /// One value per take, on four threads.
    fn of(takes: &[Take], f: impl Fn(&Take, u64) -> f32 + Sync) -> Self {
        Column(real::parallel(&(0..takes.len()).collect::<Vec<_>>(), |i| {
            f(&takes[*i], *i as u64 + 1)
        }))
    }
    fn mean(&self) -> f32 {
        self.0.iter().sum::<f32>() / self.0.len().max(1) as f32
    }
    fn show(self, name: &str) -> Self {
        let (lo, hi) = self.0.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!("{name:<60} mean {:5.1}   {lo:5.1} to {hi:5.1}", self.mean());
        self
    }
    /// Take by take against the reference.
    fn versus(self, name: &str, clean: &Column) -> Self {
        let d: Vec<f32> = self.0.iter().zip(&clean.0).map(|(a, b)| a - b).collect();
        let worst = d.iter().fold(0.0, |m: f32, v| if v.abs() > m.abs() { *v } else { m });
        println!(
            "{name:<60} mean {:5.1}   change {:+5.1}, worst {worst:+5.1}",
            self.mean(),
            d.iter().sum::<f32>() / d.len() as f32
        );
        self
    }
}
/// Somebody else's song.
fn stranger<'a>(takes: &'a [Take], t: &Take) -> &'a Take {
    &takes[(takes.iter().position(|x| std::ptr::eq(x, t)).unwrap() + 1) % takes.len()]
}

fn tables(takes: &[Take]) {
    let tv = 120.0;
    println!("\n{} takes. Total score, difficulty normal", takes.len());
    let clean = Column::of(takes, |t, _| {
        let s = Stage::new(t, 20.0, 0.0);
        s.one(s.sung(&t.voice))
    })
    .show("one microphone, nothing else in it");
    let lost = Column::of(takes, |t, _| {
        let s = Stage::new(t, 20.0, 0.0);
        s.one(s.sung(&stranger(takes, t).voice))
    })
    .show("  the same, singing a different song");
    println!("\nA. one input per microphone, two singers");
    let two = |t: &Take, k: usize, wrong: bool| {
        let mut s = Stage::new(t, tv, 0.3);
        s.shared = false;
        let other = if wrong { stranger(takes, t).voice.clone() } else { (t.second)(0.0) };
        s.play(&s.held(&t.voice, &other), &[Part::All; 2])[k].total
    };
    Column::of(takes, |t, _| two(t, 0, false)).versus("first singer", &clean);
    Column::of(takes, |t, _| two(t, 0, true))
        .versus("first singer, the second sings something else", &clean);
    Column::of(takes, |t, _| two(t, 1, true)).versus("  the second, singing something else", &lost);
    println!("\nB. REC OUT, everything on one cable");
    for (name, echo, music) in [
        ("voice and light echo", -12.0, None),
        ("voice and strong echo", -5.0, None),
        ("light echo, music 6 dB below", -12.0, Some(-6.0)),
        ("strong echo, music as loud", -5.0, Some(0.0)),
        ("strong echo, music 6 dB louder", -5.0, Some(6.0)),
    ] {
        Column::of(takes, |t, _| {
            let s = Stage::new(t, tv, 0.3);
            s.one(s.rec_out(&[s.sung(&t.voice)], echo, music))
        })
        .versus(name, &clean);
    }
    Column::of(takes, |t, _| {
        let s = Stage::new(t, tv, 0.3);
        s.one(s.rec_out(&[s.sung(&stranger(takes, t).voice)], -5.0, Some(0.0)))
    })
    .versus("  strong echo, music as loud, different song", &lost);
    Column::of(takes, |t, _| {
        let s = Stage::new(t, tv, 0.3);
        s.one(s.rec_out(&[], -5.0, Some(0.0)))
    })
    .show("  nobody sings, guide vocal in the music");
    println!("   two singers, one score");
    for (name, up) in [("in unison", 0.0), ("an octave apart", 12.0), ("in thirds", 4.0)] {
        Column::of(takes, |t, _| {
            let s = Stage::new(t, tv, 0.3);
            s.one(s.rec_out(&[s.sung(&t.voice), s.sung(&(t.second)(up))], -9.0, Some(-3.0)))
        })
        .versus(name, &clean);
    }
    Column::of(takes, |t, _| {
        let s = Stage::new(t, tv, 0.3);
        s.one(s.rec_out(&[s.sung(&t.voice), s.sung(&stranger(takes, t).voice)], -9.0, Some(-3.0)))
    })
    .versus("one sings right, one something else", &clean);
    println!("\nC. only a device on the table");
    for ratio in [6.0, 3.0, 0.0, -3.0, -6.0] {
        Column::of(takes, |t, i| {
            let s = Stage::new(t, tv, 0.0);
            s.one(s.table(Some(&s.sung(&t.voice)), ratio, i))
        })
        .versus(&format!("voice {ratio:+} dB against the music"), &clean);
    }
    Column::of(takes, |t, i| {
        let s = Stage::new(t, tv, 0.3);
        s.one(s.table(Some(&s.sung(&t.voice)), 3.0, i))
    })
    .versus("voice +3 dB, guide vocal on", &clean);
    for ratio in [3.0, -3.0] {
        Column::of(takes, |t, i| {
            let s = Stage::new(t, tv, 0.0);
            s.one(s.table(Some(&s.sung(&stranger(takes, t).voice)), ratio, i))
        })
        .versus(&format!("  different song, voice {ratio:+} dB"), &lost);
    }
    for guide in [0.0, 0.3, 1.0] {
        Column::of(takes, |t, i| {
            let s = Stage::new(t, tv, guide);
            s.one(s.table(None, 0.0, i))
        })
        .show(&format!("  nobody sings, guide vocal at {guide}"));
    }
}

#[test]
#[ignore = "needs recordings, see kara-dsp/tests/ASSETS.md"]
fn recorded_singers() {
    tables(&recorded(real::Split::Report, 12));
}
#[test]
#[ignore = "prints numbers"]
fn synthetic_singers() {
    tables(&(1..5).map(synthetic).collect::<Vec<_>>());
}

/// A: a mixer with one channel per microphone. Everybody gets the score of their own singing.
#[test]
fn one_input_per_microphone() {
    let (t, other) = (synthetic(1), synthetic(2));
    let mut s = Stage::new(&t, 120.0, 0.3);
    s.shared = false;
    let r = s.play(&s.held(&t.voice, &other.voice), &[Part::All; 2]);
    println!("right {:.1}, wrong {:.1}", r[0].total, r[1].total);
    assert!(r[0].total > 80.0 && r[1].total < 30.0);
}
/// B: one cable with the voices, the music and the echo of the amplifier.
#[test]
fn rec_out_of_an_amplifier() {
    let (t, other) = (synthetic(1), synthetic(2));
    let s = Stage::new(&t, 120.0, 0.3);
    let one = |voices: &[Vec<f32>]| s.one(s.rec_out(voices, -9.0, Some(-3.0)));
    let (right, wrong, nobody, both) = (
        one(&[s.sung(&t.voice)]),
        one(&[s.sung(&other.voice)]),
        one(&[]),
        one(&[s.sung(&t.voice), s.sung(&(t.second)(0.0))]),
    );
    println!("right {right:.1}, wrong {wrong:.1}, nobody {nobody:.1}, two in unison {both:.1}");
    assert!(right > 65.0 && both > 65.0);
    assert!(wrong < 30.0 && nobody < 15.0);
}
/// C: a device on the table hears the speakers, never plays anything and still tells right from
/// wrong.
#[test]
fn device_in_the_room() {
    let (t, other) = (synthetic(1), synthetic(2));
    let s = Stage::new(&t, 120.0, 0.0);
    let one = |voice: Option<&[f32]>| s.one(s.table(voice, 3.0, 1));
    let (right, wrong, nobody) =
        (one(Some(&s.sung(&t.voice))), one(Some(&s.sung(&other.voice))), one(None));
    println!("right {right:.1}, wrong {wrong:.1}, nobody {nobody:.1}");
    assert!(right > 55.0 && right > wrong + 30.0);
    assert!(nobody < 15.0);
}
/// D: only playback. The song plays to its end and nobody gets a score.
#[test]
fn playback_without_microphones() {
    let t = synthetic(1);
    let s = Stage::new(&t, 0.0, 0.0);
    assert!(common::rms(&s.heard) > 0.02);
    assert!(s.play(&[], &[]).is_empty());
}
