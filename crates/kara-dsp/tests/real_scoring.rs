//! Scores of recorded singing. Needs the recordings listed in ASSETS.md.
mod common;
#[path = "common/real.rs"]
mod real;
use common::*;
use kara_core::*;
use kara_dsp::*;
use real::*;

const LEVELS: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

/// Frames in song time: `rate` as played, `late` ms of delay nobody accounted for.
fn frames(raw: &[RawPitch], rate: f64, late: f64, up: f32) -> Vec<PitchFrame> {
    raw.iter()
        .map(|r| {
            let mut f = r.to_frame(late * rate, rate);
            f.midi = f.midi.map(|m| m + up);
            f
        })
        .collect()
}
struct Setup<'a> {
    chart: &'a Chart,
    f0: &'a F0Track,
    part: Part,
    key: i8,
    rate: f32,
}
fn judge(s: &Setup, d: Difficulty, f: &[PitchFrame]) -> ScoreResult {
    let mut j = Scorer::new(s.chart, s.part, s.key, d).with_reference(s.f0).with_rate(s.rate);
    f.iter().for_each(|f| drop(j.push(f.clone())));
    j.finish()
}

#[derive(Default)]
struct Row {
    totals: [Vec<f32>; 3],
    parts: [f32; 7],
}
impl Row {
    fn add(&mut self, s: &Setup, f: &[PitchFrame]) {
        for (i, d) in LEVELS.into_iter().enumerate() {
            let r = judge(s, d, f);
            self.totals[i].push(r.total);
            if d == Difficulty::Normal {
                let b = &r.breakdown;
                for (a, v) in self.parts.iter_mut().zip([
                    b.pitch,
                    b.stability,
                    b.expression,
                    b.rhythm,
                    b.long_tone,
                    b.technique,
                    r.bonus,
                ]) {
                    *a += v;
                }
            }
        }
    }
    fn mean(&self, i: usize) -> f32 {
        self.totals[i].iter().sum::<f32>() / self.totals[i].len() as f32
    }
    fn show(&self, name: &str) {
        let n = self.totals[1].len() as f32;
        let mut v = self.totals[1].clone();
        v.sort_by(f32::total_cmp);
        let p = self.parts.map(|x| x / n);
        println!(
            "{name:<32} easy {:5.1} normal {:5.1} hard {:5.1} | normal {:4.1} to {:5.1} | pitch {:3.0} stab {:3.0} expr {:3.0} rhy {:3.0} long {:3.0} tech {:3.0} bonus {:3.1}",
            self.mean(0),
            self.mean(1),
            self.mean(2),
            v[0],
            v[v.len() - 1],
            p[0],
            p[1],
            p[2],
            p[3],
            p[4],
            p[5],
            p[6]
        );
    }
}

struct Take {
    clip: Clip,
    chart: Chart,
    f0: F0Track,
    raw: Vec<RawPitch>,
}
fn takes(s: Split) -> Vec<Take> {
    parallel(&clips(s), |c| Take {
        chart: chart(c, 0.0, 1.0),
        f0: reference(c, 1.0),
        raw: detect(SR, &c.audio),
        clip: c.clone(),
    })
}
fn row(takes: &[Take], f: impl Fn(&Take, &mut Row)) -> Row {
    let mut r = Row::default();
    takes.iter().for_each(|t| f(t, &mut r));
    r
}
fn setup<'a>(t: &'a Take, chart: &'a Chart) -> Setup<'a> {
    Setup { chart, f0: &t.f0, part: Part::A, key: 0, rate: 1.0 }
}
fn both(f: impl Fn(Split)) {
    f(Split::Tune);
    f(Split::Report);
}

/// The recorded singer against the melody written down from this very recording, and what
/// changes when one thing is wrong.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn order_of_performances() {
    both(|s| {
        println!("\n== {s:?}");
        let t = takes(s);
        let best = row(&t, |t, r| r.add(&setup(t, &t.chart), &frames(&t.raw, 1.0, 0.0, 0.0)));
        best.show("the reference singer");
        assert!(best.mean(1) > 95.0);
        for cents in [-20.0f32, 20.0, -50.0, 50.0, -100.0, 100.0] {
            row(&t, |t, r| r.add(&setup(t, &t.chart), &frames(&t.raw, 1.0, 0.0, cents / 100.0)))
                .show(&format!("constant error {cents:+} cents"));
        }
        // The same singer against the piano version of the melody: their real intonation.
        row(&t, |t, r| {
            let mut c = t.chart.clone();
            let (a, b) = c
                .notes
                .iter()
                .map(|n| (n.midi as f64 * std::f64::consts::TAU).sin_cos())
                .fold((0.0, 0.0), |x, y| (x.0 + y.0, x.1 + y.1));
            let tuning = (a.atan2(b) / std::f64::consts::TAU) as f32;
            c.notes.iter_mut().for_each(|n| n.midi = (n.midi - tuning).round() + tuning);
            r.add(&setup(t, &c), &frames(&t.raw, 1.0, 0.0, 0.0));
        })
        .show("against tempered notes");
        for up in [-12.0, 12.0] {
            row(&t, |t, r| r.add(&setup(t, &t.chart), &frames(&t.raw, 1.0, 0.0, up)))
                .show(&format!("{up:+} semitones"));
        }
        for late in [-100.0, -50.0, 30.0, 50.0, 80.0, 100.0, 150.0, 200.0, 300.0] {
            row(&t, |t, r| r.add(&setup(t, &t.chart), &frames(&t.raw, 1.0, late, 0.0)))
                .show(&format!("everything {late:+} ms late"));
        }
        for key in [-4i8, 3] {
            row(&t, |t, r| {
                r.add(&Setup { key, ..setup(t, &t.chart) }, &frames(&t.raw, 1.0, 0.0, key as f32))
            })
            .show(&format!("key {key:+}, sung in that key"));
        }
        row(&t, |t, r| {
            r.add(&Setup { key: 3, ..setup(t, &t.chart) }, &frames(&t.raw, 1.0, 0.0, 0.0))
        })
        .show("key +3, sung in the old key");
        row(&t, |t, r| {
            let (c, f0) = (chart(&t.clip, 0.0, 0.8), reference(&t.clip, 0.8));
            r.add(
                &Setup { chart: &c, f0: &f0, part: Part::A, key: 0, rate: 0.8 },
                &frames(&t.raw, 0.8, 0.0, 0.0),
            );
        })
        .show("80 % speed");
    });
}

/// Things that are not the song.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn not_singing_the_song() {
    let speech: Vec<Vec<RawPitch>> = (0..9)
        .map(|i| assets().join(format!("speech/speech_{i}.wav")))
        .filter(|p| p.exists())
        .map(|p| detect(SR, &wav(&p)[0]))
        .collect();
    both(|s| {
        println!("\n== {s:?}");
        let t = takes(s);
        let still = |t: &Take, midi: Option<f32>, db: f32| -> Vec<PitchFrame> {
            t.raw
                .iter()
                .map(|f| PitchFrame {
                    t_ms: f.t_ms,
                    midi,
                    confidence: if midi.is_some() { 0.95 } else { 0.0 },
                    rms_db: db,
                })
                .collect()
        };
        row(&t, |t, r| r.add(&setup(t, &t.chart), &still(t, None, -70.0))).show("silence");
        row(&t, |t, r| {
            let mut x = vec![0.0; t.clip.audio.len()];
            add_noise(&mut x, 0.05, t.clip.id as u64);
            r.add(&setup(t, &t.chart), &frames(&detect(SR, &x), 1.0, 0.0, 0.0));
        })
        .show("noise");
        row(&t, |t, r| {
            // The note that pays best.
            let best = (36..72)
                .map(|m| still(t, Some(m as f32), -20.0))
                .max_by(|a, b| {
                    judge(&setup(t, &t.chart), Difficulty::Normal, a)
                        .total
                        .total_cmp(&judge(&setup(t, &t.chart), Difficulty::Normal, b).total)
                })
                .unwrap();
            r.add(&setup(t, &t.chart), &best);
        })
        .show("one held note, the best choice");
        row(&t, |t, r| {
            // Right words and rhythm on the median pitch.
            let mut v: Vec<f32> = t.raw.iter().filter_map(|f| f.midi).collect();
            v.sort_by(f32::total_cmp);
            let m = v[v.len() / 2];
            let f: Vec<PitchFrame> = frames(&t.raw, 1.0, 0.0, 0.0)
                .into_iter()
                .map(|f| PitchFrame { midi: f.midi.map(|_| m), ..f })
                .collect();
            r.add(&setup(t, &t.chart), &f);
        })
        .show("words on one note");
        for (i, x) in speech.iter().enumerate() {
            row(&t, |t, r| {
                let end = x.last().map_or(1.0, |f| f.t_ms);
                let f: Vec<PitchFrame> = t
                    .raw
                    .iter()
                    .map(|q| {
                        let k = ((q.t_ms % end) / 10.0) as usize;
                        PitchFrame { t_ms: q.t_ms, ..x[k.min(x.len() - 1)].to_frame(0.0, 1.0) }
                    })
                    .collect();
                r.add(&setup(t, &t.chart), &f);
            })
            .show(&format!("speech, voice {i}"));
        }
        let mut other = Row::default();
        for (i, a) in t.iter().enumerate() {
            let b = &t[(i + 5) % t.len()];
            let k = a.raw.len().min(b.raw.len());
            let f: Vec<PitchFrame> = a.raw[..k]
                .iter()
                .zip(&b.raw)
                .map(|(x, y)| PitchFrame { t_ms: x.t_ms, ..y.to_frame(0.0, 1.0) })
                .collect();
            other.add(&setup(a, &a.chart), &f);
        }
        other.show("a different song");
    });
}

/// Nobody sings; the microphone hears only the speakers.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn speakers_only() {
    let backings = backings();
    both(|s| {
        println!("\n== {s:?}, speakers only, leak at -30 dBFS");
        let t: Vec<Take> = takes(s).into_iter().step_by(4).collect();
        for guided in [false, true] {
            let rooms = parallel(&t, |t| {
                playback(
                    &backings[t.clip.id % 2],
                    guided.then_some(&t.clip),
                    t.clip.ms() as f32 / 1000.0,
                    0.0,
                    t.clip.id as u64,
                )
            });
            for how in [Cleaning::Off, Cleaning::Cancel, Cleaning::CancelAndGuard] {
                let jobs: Vec<usize> = (0..t.len()).collect();
                let heard = parallel(&jobs, |&i| {
                    let mut mic = rooms[i].leak.clone();
                    let g = -30.0 - 20.0 * rms(&mic).log10();
                    gain(&mut mic, g);
                    add_noise(&mut mic, 10f32.powf(-66.0 / 20.0), i as u64);
                    live(&mic, &rooms[i], guided.then_some(&t[i].clip), how)
                });
                let mut r = Row::default();
                t.iter()
                    .zip(&heard)
                    .for_each(|(t, h)| r.add(&setup(t, &t.chart), &frames(h, 1.0, 0.0, 0.0)));
                assert!(how != Cleaning::CancelAndGuard || r.mean(0) < 5.0);
                r.show(&format!(
                    "{} {how:?}",
                    if guided { "with guide vocal" } else { "music only" }
                ));
            }
        }
    });
}

/// Two takes of one performance through different microphones and gains.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn same_take_other_microphone() {
    type Mic<'a> = (&'a str, &'a (dyn Fn(&mut Vec<f32>) + Sync));
    let mics: [Mic; 7] = [
        ("gain -20 dB", &|x| gain(x, -20.0)),
        ("gain +12 dB, clipped", &|x| {
            gain(x, 12.0);
            x.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0))
        }),
        ("laptop: 200 Hz low cut, 3 kHz +8", &|x| {
            high_pass(x, 200.0);
            peak(x, 3000.0, 1.0, 8.0)
        }),
        ("phone: 350-3400 Hz", &|x| {
            high_pass(x, 350.0);
            low_pass(x, 3400.0)
        }),
        ("dynamic, close: 150 Hz +9", &|x| peak(x, 150.0, 0.7, 9.0)),
        ("room noise -50 dBFS", &|x| add_noise(x, 0.00316, 3)),
        ("reverberant room", &|x| {
            let mut h = room(SR, 0.0, 0.4, 5);
            h.truncate(9000);
            *x = convolve(x, &h)
        }),
    ];
    both(|s| {
        println!("\n== {s:?}");
        let t = takes(s);
        for (name, f) in mics {
            // Changes per clip against the plain recording: reference chart, and chart 40 cents
            // off.
            let d = parallel(&t, |t| {
                let mut x = t.clip.audio.clone();
                f(&mut x);
                let raw = detect(SR, &x);
                [0.0, 0.4].map(|up| {
                    [&t.raw, &raw].map(|r| {
                        judge(&setup(t, &t.chart), Difficulty::Normal, &frames(r, 1.0, 0.0, up))
                            .total
                    })
                })
            });
            let of = |k: usize| {
                let v: Vec<f32> = d.iter().map(|d| d[k][1] - d[k][0]).collect();
                (
                    v.iter().sum::<f32>() / v.len() as f32,
                    v.iter().fold(0.0f32, |a, b| if b.abs() > a.abs() { *b } else { a }),
                )
            };
            println!(
                "{name:<34} in tune {:+.1} (worst {:+.1})   40 cents off {:+.1} (worst {:+.1})",
                of(0).0,
                of(0).1,
                of(1).0,
                of(1).1
            );
        }
    });
}

/// Two microphones; each also hears the other singer.
#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn duet() {
    both(|s| {
        println!("\n== {s:?}");
        let t = takes(s);
        let pairs: Vec<(usize, usize)> = (0..t.len() / 2).map(|i| (2 * i, 2 * i + 1)).collect();
        for spill in [-90.0f32, -20.0, -12.0, -6.0] {
            let mut rows = [Row::default(), Row::default()];
            let heard = parallel(&pairs, |&(i, j)| {
                // B enters after A has finished.
                let (a, b) = (&t[i].clip, &t[j].clip);
                let mut level = [a.audio.clone(), b.audio.clone()];
                let g = [-22.0 - sung_db(a, &a.audio), -22.0 - sung_db(b, &b.audio)];
                gain(&mut level[0], g[0]);
                gain(&mut level[1], g[1]);
                let n = a.audio.len();
                let k = 10f32.powf(spill / 20.0);
                let one: Vec<f32> =
                    level[0].iter().copied().chain(level[1].iter().map(|v| v * k)).collect();
                let two: Vec<f32> =
                    level[0].iter().map(|v| v * k).chain(level[1].iter().copied()).collect();
                let at = n as f64 / SR as f64 * 1000.0;
                let mut c = t[i].chart.clone();
                for x in &mut c.notes {
                    x.part = Part::A
                }
                let mut d = t[j].chart.clone();
                let lines = c.lines.len() as u32;
                for l in &mut d.lines {
                    l.part = Part::B;
                    l.id = format!("B{}", l.id);
                    l.start_ms += at as u32;
                    l.end_ms += at as u32
                }
                for x in &mut d.notes {
                    x.part = Part::B;
                    x.line = x.line.map(|l| l + lines);
                    x.start_ms += at as u32;
                    x.end_ms += at as u32
                }
                c.lines.append(&mut d.lines);
                c.notes.append(&mut d.notes);
                let mut f0 = t[i].f0.clone();
                let hops = (at / 10.0) as usize;
                f0.cents.resize(hops, 0);
                f0.rms_db.resize(hops, -90);
                f0.cents.extend(&t[j].f0.cents);
                f0.rms_db.extend(&t[j].f0.rms_db);
                (c, f0, detect(SR, &one), detect(SR, &two))
            });
            for (c, f0, one, two) in &heard {
                for (row, part, raw) in [(0, Part::A, one), (1, Part::B, two)] {
                    rows[row].add(
                        &Setup { chart: c, f0, part, key: 0, rate: 1.0 },
                        &frames(raw, 1.0, 0.0, 0.0),
                    );
                }
            }
            println!("spill {spill} dB");
            rows[0].show("part A");
            rows[1].show("part B");
        }
    });
}

/// Per-note mistakes put on top of recorded singing. Pitch in cents, time in ms, the rest are
/// shares.
struct Skill {
    name: &'static str,
    pitch: f32,
    timing: f32,
    wrong: f32,
    missing: f32,
    /// Long notes let go early.
    cut: f32,
}
fn with_mistakes(t: &Take, k: &Skill, seed: u64) -> Vec<PitchFrame> {
    let mut r = Rng::new(seed);
    let mut out: Vec<PitchFrame> = t
        .raw
        .iter()
        .map(|f| PitchFrame { midi: None, confidence: 0.0, ..f.to_frame(0.0, 1.0) })
        .collect();
    let notes = &t.chart.notes;
    for (i, n) in notes.iter().enumerate() {
        let (mut off, late) =
            (k.pitch / 100.0 * r.normal(), (k.timing * r.normal() / 10.0).round() as i64);
        if r.uniform() < k.wrong {
            off += if r.uniform() < 0.5 { -2.0 } else { 2.0 };
        }
        let (gone, cut) =
            (r.uniform() < k.missing, r.uniform() < k.cut && n.end_ms - n.start_ms > 450);
        // Everything up to the middle of the pause belongs to the note.
        let from = if i == 0 { 0 } else { (notes[i - 1].end_ms + n.start_ms) / 20 };
        let mut to = notes.get(i + 1).map_or(n.end_ms / 10 + 30, |m| (n.end_ms + m.start_ms) / 20);
        if cut {
            to = (n.start_ms + (n.end_ms - n.start_ms) * 3 / 5) / 10;
        }
        for s in from..to {
            let at = usize::try_from(s as i64 + late).unwrap_or(usize::MAX);
            if let (Some(f), false) = (t.raw.get(s as usize), gone)
                && at < out.len()
            {
                out[at] = PitchFrame {
                    t_ms: out[at].t_ms,
                    midi: f.midi.map(|m| m + off),
                    confidence: f.confidence,
                    rms_db: f.rms_db,
                };
            }
        }
    }
    out
}

#[test]
#[ignore = "needs recordings, see ASSETS.md"]
fn kinds_of_singers() {
    let skills = [
        Skill { name: "strong", pitch: 15.0, timing: 15.0, wrong: 0.0, missing: 0.0, cut: 0.0 },
        Skill { name: "good", pitch: 30.0, timing: 25.0, wrong: 0.02, missing: 0.01, cut: 0.1 },
        Skill { name: "average", pitch: 50.0, timing: 40.0, wrong: 0.05, missing: 0.03, cut: 0.2 },
        Skill { name: "beginner", pitch: 90.0, timing: 70.0, wrong: 0.12, missing: 0.08, cut: 0.4 },
        Skill {
            name: "cannot hold the tune",
            pitch: 200.0,
            timing: 120.0,
            wrong: 0.2,
            missing: 0.15,
            cut: 0.5,
        },
    ];
    both(|s| {
        println!("\n== {s:?}");
        let t = takes(s);
        let mut last = f32::MAX;
        for k in &skills {
            let r = row(&t, |t, r| {
                (0..3).for_each(|seed| {
                    r.add(&setup(t, &t.chart), &with_mistakes(t, k, seed * 100 + t.clip.id as u64))
                })
            });
            r.show(k.name);
            assert!(r.mean(1) < last - 8.0 || last == f32::MAX);
            last = r.mean(1);
        }
    });
}
