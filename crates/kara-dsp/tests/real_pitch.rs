//! Pitch detection on recorded singing. Needs the recordings listed in ASSETS.md.
mod common;
#[path = "common/real.rs"]
mod real;
use common::*;
use kara_dsp::*;
use real::*;

/// Usual melody-extraction measures (as in mir_eval), in percent.
#[derive(Default, Clone, Copy)]
struct Tally {
    sung: u32,
    silent: u32,
    /// Voiced where the annotation is voiced / unvoiced.
    recall: u32,
    alarm: u32,
    /// Within 50 cents, and the same ignoring octaves; relative to all sung frames.
    right: u32,
    chroma: u32,
    octave: u32,
    other: u32,
    abs_cents: f64,
    /// Leaps of more than five semitones between neighbouring frames, where the annotation has
    /// none.
    leaps: u32,
}
impl Tally {
    fn add(&mut self, truth: Option<f32>, got: Option<f32>) {
        let Some(t) = truth else {
            self.silent += 1;
            self.alarm += got.is_some() as u32;
            return;
        };
        self.sung += 1;
        let Some(g) = got else { return };
        self.recall += 1;
        let d = g - t;
        let folded = d - 12.0 * (d / 12.0).round();
        if d.abs() <= 0.5 {
            self.right += 1;
            self.abs_cents += d.abs() as f64 * 100.0;
        }
        if folded.abs() <= 0.5 {
            self.chroma += 1;
            self.octave += (d.abs() > 6.0) as u32;
        } else {
            self.other += 1;
        }
    }
    fn plus(mut self, o: Tally) -> Tally {
        self.sung += o.sung;
        self.silent += o.silent;
        self.recall += o.recall;
        self.alarm += o.alarm;
        self.right += o.right;
        self.chroma += o.chroma;
        self.octave += o.octave;
        self.other += o.other;
        self.abs_cents += o.abs_cents;
        self.leaps += o.leaps;
        self
    }
    fn show(&self, name: &str) {
        let p = |a: u32, b: u32| 100.0 * a as f64 / b.max(1) as f64;
        println!(
            "{name:<34} voiced found {:5.1}  false alarm {:5.1} | within 50 c {:5.1} | of detected: octave {:4.2} other {:4.2} | mean {:4.1} c | leaps/min {:5.1}",
            p(self.recall, self.sung),
            p(self.alarm, self.silent),
            p(self.right, self.sung),
            p(self.octave, self.recall),
            p(self.other, self.recall),
            self.abs_cents / self.right.max(1) as f64,
            self.leaps as f64 / (self.sung.max(1) as f64 / 6000.0)
        );
    }
}
/// `shift_ms` moves the annotation, `up` transposes it, `stretch` is annotation time per audio
/// time.
fn compare(c: &Clip, out: &[RawPitch], shift_ms: f64, up: f32, stretch: f64) -> Tally {
    let mut t = Tally::default();
    out.iter().for_each(|f| t.add(c.truth(f.t_ms * stretch + shift_ms).map(|m| m + up), f.midi));
    for w in out.windows(2) {
        let at = |f: &RawPitch| c.truth(f.t_ms * stretch + shift_ms);
        if let (Some(a), Some(b), Some(x), Some(y)) = (w[0].midi, w[1].midi, at(&w[0]), at(&w[1])) {
            t.leaps += ((a - b).abs() > 5.0 && (x - y).abs() < 3.0) as u32;
        }
    }
    t
}
fn total(v: impl Iterator<Item = Tally>) -> Tally {
    v.fold(Tally::default(), Tally::plus)
}
fn both(f: impl Fn(Split)) {
    f(Split::Tune);
    f(Split::Report);
}

#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn clean_singing() {
    both(|s| {
        println!("\n== {s:?}");
        let runs: Vec<(Clip, Vec<RawPitch>)> = clips(s)
            .into_iter()
            .map(|c| {
                let o = detect(SR, &c.audio);
                (c, o)
            })
            .collect();
        for (c, o) in &runs {
            compare(c, o, 0.0, 0.0, 1.0)
                .show(&format!("clip {} S{} avg {}", c.id, c.singer, c.average));
        }
        for (name, lo, hi) in [
            ("low voices (average <= 52)", 0.0, 52.5),
            ("middle", 52.5, 60.5),
            ("high voices (average >= 61)", 60.5, 99.0),
            ("all", 0.0, 99.0),
        ] {
            total(
                runs.iter()
                    .filter(|(c, _)| c.average > lo && c.average <= hi)
                    .map(|(c, o)| compare(c, o, 0.0, 0.0, 1.0)),
            )
            .show(name);
        }
        // Where the annotation agrees best tells how far our timestamps are from it.
        for shift in [-20.0, -15.0, -10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0] {
            let t = total(runs.iter().map(|(c, o)| compare(c, o, shift, 0.0, 1.0)));
            println!(
                "annotation at {shift:+} ms: within 50 c {:.2} %, mean {:.2} c",
                100.0 * t.right as f64 / t.sung as f64,
                t.abs_cents / t.right as f64
            );
        }
        // Frames whose annotated pitch swings by at least a quarter tone within 200 ms and turns.
        let moving = total(runs.iter().map(|(c, o)| {
            let mut t = Tally::default();
            for f in o {
                let w: Vec<f32> =
                    (-5..=5).filter_map(|k| c.truth(f.t_ms + 20.0 * k as f64)).collect();
                let turns = w.windows(3).filter(|x| (x[1] - x[0]) * (x[2] - x[1]) < 0.0).count();
                let span = w.iter().fold(f32::MIN, |a, b| a.max(*b))
                    - w.iter().fold(f32::MAX, |a, b| a.min(*b));
                if w.len() == 11 && turns >= 1 && (0.5..2.0).contains(&span) {
                    t.add(c.truth(f.t_ms), f.midi);
                }
            }
            t
        }));
        moving.show("vibrato and ornaments");
        let all = total(runs.iter().map(|(c, o)| compare(c, o, 0.0, 0.0, 1.0)));
        assert!(
            all.right as f32 > 0.96 * all.sung as f32
                && moving.right as f32 > 0.97 * moving.sung as f32
                && (all.octave as f32) < 0.015 * all.recall as f32
        );
    });
    println!(
        "detector latency {:.1} ms after the reported instant",
        PitchDetector::new(SR).latency_ms()
    );
}

/// Tape-speed transposition by `up` semitones.
fn faster(x: &[f32], k: f64) -> Vec<f32> {
    let at = |p: f64| {
        let j = p as usize;
        let f = (p - j as f64) as f32;
        x[j] * (1.0 - f) + x.get(j + 1).copied().unwrap_or(0.0) * f
    };
    (0..(x.len() as f64 / k) as usize - 1).map(|i| at(i as f64 * k)).collect()
}

#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn difficult_singing() {
    both(|s| {
        println!("\n== {s:?}");
        let clips = clips(s);
        let run = |name: &str, up: f32, stretch: f64, f: &dyn Fn(&Clip, Vec<f32>) -> Vec<f32>| {
            total(
                clips
                    .iter()
                    .map(|c| compare(c, &detect(SR, &f(c, c.audio.clone())), 0.0, up, stretch)),
            )
            .show(name);
        };
        run("as recorded", 0.0, 1.0, &|_, x| x);
        // Same voice at a given level over a quiet room (-62 dBFS).
        for db in [-20.0, -30.0, -40.0, -46.0, -52.0] {
            run(&format!("level {db} dBFS, room -62"), 0.0, 1.0, &|c, mut x| {
                let g = db - sung_db(c, &x);
                gain(&mut x, g);
                add_noise(&mut x, 10f32.powf(-62.0 / 20.0), c.id as u64);
                x
            });
        }
        // Breath: noise above 1 kHz that follows the voice.
        for hnr in [15.0, 10.0, 5.0, 0.0] {
            run(&format!("breathy, voice/breath {hnr} dB"), 0.0, 1.0, &|c, mut x| {
                let mut n = vec![0.0; x.len()];
                add_noise(&mut n, 1.0, c.id as u64);
                high_pass(&mut n, 1000.0);
                let g = 10f32.powf(-hnr / 20.0);
                let mut e = 0.0f32;
                for (v, n) in x.iter_mut().zip(n) {
                    e += (*v * *v - e) / (0.02 * SR);
                    *v += g * e.sqrt() * n;
                }
                x
            });
        }
        // Reaches the pitches of a soprano and of a deep bass.
        for up in [-3.0f32, 5.0, 9.0, 12.0, 15.0] {
            let k = (up / 12.0).exp2() as f64;
            run(&format!("tape speed {up:+} semitones"), up, k, &|_, x| faster(&x, k));
        }
    });
}

/// Backing tracks leaking from the speakers into the singer's microphone.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn leaking_backing_track() {
    let backings = backings();
    let rooms: Vec<Playback> =
        parallel(&[(0, 0.0f32), (1, 0.0), (0, 6.0), (1, 6.0)], |&(b, drive)| {
            playback(&backings[b], None, 38.0, drive, 7 + b as u64)
        });
    both(|s| {
        println!("\n== {s:?}");
        // Every third clip keeps the run short; levels are of the sung parts.
        let clips: Vec<Clip> = clips(s).into_iter().step_by(3).collect();
        for (voice_over_leak, distorted) in [
            (20.0f32, false),
            (10.0, false),
            (5.0, false),
            (0.0, false),
            (-5.0, false),
            (5.0, true),
        ] {
            for how in [Cleaning::Off, Cleaning::Cancel, Cleaning::CancelAndGuard] {
                let jobs: Vec<(usize, &Clip)> = clips.iter().enumerate().collect();
                let runs = parallel(&jobs, |(i, c)| {
                    let p = &rooms[i % 2 + if distorted { 2 } else { 0 }];
                    let at = (LEAD * SR) as usize;
                    let n = at + c.audio.len().min((38.0 * SR) as usize);
                    let leak_db = 20.0 * rms(&p.leak[at..n]).log10();
                    let mut mic = p.leak[..n].to_vec();
                    gain(&mut mic, -22.0 - voice_over_leak - leak_db);
                    let g = 10f32.powf((-22.0 - sung_db(c, &c.audio)) / 20.0);
                    mic[at..].iter_mut().zip(&c.audio).for_each(|(m, v)| *m += g * v);
                    add_noise(&mut mic, 10f32.powf(-66.0 / 20.0), *i as u64);
                    let out = live(&mic, p, None, how);
                    compare(c, &out[..], 0.0, 0.0, 1.0)
                });
                let sum = total(runs.into_iter());
                assert!(
                    how == Cleaning::Off || distorted || sum.right as f32 > 0.88 * sum.sung as f32
                );
                sum.show(&format!(
                    "voice {voice_over_leak:+} dB {} {how:?}",
                    if distorted { "distorted" } else { "" }
                ));
            }
        }
    });
}
