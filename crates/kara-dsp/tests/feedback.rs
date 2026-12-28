//! Howling in simulated rooms, and singing that must be left alone. The recordings are listed in
//! ASSETS.md.
mod common;
#[path = "common/real.rs"]
mod real;
use common::*;
use kara_core::*;
use kara_dsp::midi_to_hz;
use kara_dsp::voice::*;
use real::*;

/// Loudspeaker to microphone: direct sound, a decaying tail and an uneven response.
struct Room {
    delay: usize,
    taps: Vec<(usize, f32)>,
    past: Vec<f32>,
    pos: usize,
    shape: Vec<([f32; 3], [f32; 2], [f32; 2])>,
}
impl Room {
    fn new(seed: u64, delay_ms: f32) -> Self {
        let mut r = Rng::new(seed);
        let decay = r.range(0.25, 0.6);
        let mut taps = vec![(0usize, 0.35f32)];
        let mut t = 0.002f32;
        while t < decay {
            taps.push((
                (t * SR) as usize,
                0.05 * 10f32.powf(-3.0 * t / decay) * if r.uniform() < 0.5 { 1.0 } else { -1.0 },
            ));
            t += r.range(0.0001, 0.0009);
        }
        let peq = |hz: f32, q: f32, db: f32| {
            let w = 2.0 * std::f32::consts::PI * hz / SR;
            let (c, al, g) = (w.cos(), w.sin() / (2.0 * q), 10f32.powf(db / 40.0));
            let k = 1.0 / (1.0 + al / g);
            (
                [(1.0 + al * g) * k, -2.0 * c * k, (1.0 - al * g) * k],
                [-2.0 * c * k, (1.0 - al / g) * k],
                [0.0f32; 2],
            )
        };
        let edge = |hz: f32, high: bool| {
            let w = 2.0 * std::f32::consts::PI * hz / SR;
            let (c, al) = (w.cos(), w.sin() / std::f32::consts::SQRT_2);
            let k = 1.0 / (1.0 + al);
            let m = if high { (1.0 + c) / 2.0 } else { (1.0 - c) / 2.0 };
            (
                [m * k, if high { -2.0 } else { 2.0 } * m * k, m * k],
                [-2.0 * c * k, (1.0 - al) * k],
                [0.0f32; 2],
            )
        };
        let mut shape = vec![edge(110.0, true), edge(11_000.0, false)];
        for _ in 0..4 {
            shape.push(peq(150.0 * 60f32.powf(r.uniform()), r.range(1.0, 5.0), r.range(-6.0, 6.0)));
        }
        Self {
            delay: (delay_ms / 1000.0 * SR) as usize,
            taps,
            past: vec![0.0; 1 << 16],
            pos: 0,
            shape,
        }
    }
    /// What the microphone picks up now, after `x` was played.
    fn tick(&mut self, x: f32) -> f32 {
        let m = self.past.len() - 1;
        let mut y: f32 = self
            .taps
            .iter()
            .map(|(t, g)| g * self.past[(self.pos + m + 1 - self.delay - t) & m])
            .sum();
        for (b, a, z) in &mut self.shape {
            let o = b[0] * y + z[0];
            z[0] = b[1] * y - a[0] * o + z[1];
            z[1] = b[2] * y - a[1] * o;
            y = o;
        }
        self.past[self.pos] = x;
        self.pos = (self.pos + 1) & m;
        y
    }
}

struct Run {
    /// Last second, long after the singing: anything still there is howling.
    tail_db: f32,
    /// Seconds in which the loudspeaker was far louder than the voice alone would make it, for at
    /// least 0.3 s on end. Shorter is the ordinary decay of the room after each word.
    bad_s: f32,
    /// The same in the second half only.
    later_s: f32,
    state: GuardState,
    /// When `active` was first set.
    found_s: Option<f32>,
    /// Loudest 50 ms of the loudspeaker signal, in dB.
    peak_db: f32,
}

/// Sings into a microphone whose loudspeaker is `gain_db` loud and 3 s of silence afterwards.
fn live(voice: &[f32], room: Option<(u64, f32)>, gain_db: f32, fx: &VoiceFx, guard: bool) -> Run {
    const B: usize = 32;
    let g = db_to_gain(gain_db);
    let mut room = room.map(|(s, d)| Room::new(s, d));
    let (mut chain, mut clean) = (VoiceChain::new(SR), VoiceChain::new(SR));
    for c in [&mut chain, &mut clean] {
        c.set_fx(fx);
    }
    chain.set_feedback_guard(guard);
    let mut limiter = Limiter::new(SR);
    let n = voice.len() + 3 * SR as usize;
    let mut speaker = [0.0f32; B * 2];
    let (mut run, block) = (
        Run {
            tail_db: 0.0,
            bad_s: 0.0,
            later_s: 0.0,
            state: GuardState::default(),
            found_s: None,
            peak_db: -120.0,
        },
        SR as usize / 20,
    );
    let (mut sum, mut want, mut tail, mut count, mut over) = (0.0f64, 0.0f64, 0.0f64, 0, 0);
    for a in (0..n).step_by(B) {
        let own: [f32; B] = std::array::from_fn(|i| voice.get(a + i).copied().unwrap_or(0.0));
        let mut mic = own;
        if let Some(r) = &mut room {
            // The delay is far longer than a block, so the last one is all that is needed.
            for i in 0..B {
                mic[i] += r.tick(speaker[i * 2]);
            }
        }
        let (mut l, mut r) = ([0.0f32; B], [0.0f32; B]);
        chain.process(&mic, &mut l, &mut r);
        for i in 0..B {
            (speaker[i * 2], speaker[i * 2 + 1]) = (l[i] * g, r[i] * g);
        }
        limiter.process(&mut speaker);
        clean.process(&own, &mut l, &mut r);
        for i in 0..B {
            sum += (speaker[i * 2] as f64).powi(2);
            want += (l[i] as f64 * g as f64).powi(2);
            if a + i + SR as usize > n {
                tail += (speaker[i * 2] as f64).powi(2);
            }
        }
        count += B;
        if count >= block {
            let level = |v: f64| 10.0 * (v / count as f64 + 1e-12).log10() as f32;
            let (s, w) = (level(sum), level(want));
            run.peak_db = run.peak_db.max(s);
            over = if s > w.max(-45.0) + 6.0 { over + 1 } else { 0 };
            if over >= 6 {
                let more = if over == 6 { 0.3 } else { 0.05 };
                run.bad_s += more;
                run.later_s += if a > voice.len() / 2 { more } else { 0.0 };
            }
            (sum, want, count) = (0.0, 0.0, 0);
        }
        run.state = chain.feedback();
        if run.state.active && run.found_s.is_none() {
            run.found_s = Some(a as f32 / SR);
        }
    }
    run.tail_db = 10.0 * (tail / SR as f64 + 1e-12).log10() as f32;
    run
}
fn fine(r: &Run) -> bool {
    r.tail_db < -45.0 && r.bad_s < 0.6
}
/// Highest gain without howling, in dB. Goes up from `from` and stops at the second failure.
fn limit(voice: &[f32], room: (u64, f32), from: f32, fx: &VoiceFx, guard: bool) -> f32 {
    let (mut best, mut fails, mut g) = (from, 0, from);
    while fails < 2 {
        if fine(&live(voice, Some(room), g, fx, guard)) {
            best = g;
        } else {
            fails += 1;
        }
        g += 1.0;
    }
    best
}
fn sung(c: &Clip, seconds: f32) -> Vec<f32> {
    let mut x = c.audio.clone();
    x.truncate((seconds * SR) as usize);
    gain(&mut x, -20.0 - sung_db(c, &c.audio));
    x
}

const ROOMS: [(u64, f32); 8] =
    [(1, 20.0), (2, 20.0), (3, 35.0), (4, 35.0), (5, 50.0), (6, 50.0), (7, 80.0), (8, 80.0)];

#[test]
#[ignore = "needs recordings and optimised code"]
fn gain_before_howling() {
    let split = if std::env::var_os("REPORT").is_some() { Split::Report } else { Split::Tune };
    let clips = clips(split);
    for (name, fx) in [("off", FxPreset::Off.fx()), ("karaoke", FxPreset::Karaoke.fx())] {
        let rows: Vec<_> = std::thread::scope(|s| {
            // Other rooms as well as other singers for the report.
            let new = if split == Split::Report { 100 } else { 0 };
            let jobs: Vec<_> = ROOMS
                .map(|(seed, ms)| (seed + new, ms))
                .into_iter()
                .enumerate()
                .map(|(i, room)| {
                    let (v, fx) = (sung(&clips[i * 2 % clips.len()], 12.0), &fx);
                    s.spawn(move || {
                        let without = limit(&v, room, -12.0, fx, false);
                        let with = limit(&v, room, without - 1.0, fx, true);
                        let at = |over: f32| live(&v, Some(room), without + over, fx, true);
                        let given = at(with - without).state.gain_db;
                        (room, without, with, given, [1.0, 3.0, 6.0].map(at))
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        let (mut sum, mut back) = (0.0, 0.0);
        for (room, without, with, given, r) in &rows {
            (sum, back) = (sum + with - without, back + given);
            println!(
                "{name} room {} {} ms: {without:+.0} dB, protected {with:+.0} dB, of which {given:.1} dB taken back",
                room.0, room.1
            );
            for (over, r) in [1, 3, 6].iter().zip(r) {
                println!(
                    "   {over} dB over: tail {:.0} dB, bad {:.2} s, first found {:?} s, {} tried {} confirmed {} cuts, {} notches, gain {:.0}",
                    r.tail_db,
                    r.bad_s,
                    r.found_s,
                    r.state.tried,
                    r.state.confirmed,
                    r.state.cuts,
                    r.state.notches,
                    r.state.gain_db
                );
            }
        }
        println!(
            "{name}: {:.1} dB more on average, {:.1} dB of it taken back by the gain reduction",
            sum / rows.len() as f32,
            -back / rows.len() as f32
        );
    }
}

/// How long a howl lasts that starts by itself, without anybody singing.
#[test]
#[ignore = "needs optimised code"]
fn detection_time() {
    for over in [0.5, 1.0, 3.0, 6.0, 10.0] {
        let mut out = vec![];
        for room in ROOMS {
            let mut v = vec![0.0; SR as usize * 8];
            add_noise(&mut v, 0.0005, room.0);
            let fx = FxPreset::Off.fx();
            let base = limit(&v, room, -12.0, &fx, false);
            let r = live(&v, Some(room), base + over, &fx, true);
            let raw = live(&v, Some(room), base + over, &fx, false);
            out.push(format!(
                "{:.2}s {:.0}/{:.0}dB",
                r.found_s.unwrap_or(f32::NAN),
                r.peak_db,
                raw.peak_db
            ));
        }
        println!("{over} dB over: {}", out.join("  "));
    }
}

#[test]
#[ignore = "needs recordings and optimised code"]
fn singing_is_left_alone() {
    let split = if std::env::var_os("REPORT").is_some() { Split::Report } else { Split::Tune };
    let (mut tried, mut confirmed, mut cuts, mut seconds) = (0, 0, 0, 0.0);
    for c in clips(split) {
        let r = live(&sung(&c, 1e3), None, 0.0, &FxPreset::Off.fx(), true);
        seconds += c.audio.len() as f32 / SR;
        if r.state.tried > 0 {
            println!(
                "clip {} ({:.0} s): {} tried, {} confirmed {:?}",
                c.id,
                c.audio.len() as f32 / SR,
                r.state.tried,
                r.state.confirmed,
                r.state.hz
            );
        }
        tried += r.state.tried;
        confirmed += r.state.confirmed;
        cuts += r.state.cuts;
    }
    println!(
        "{seconds:.0} s of singing: {tried} tones tried, {confirmed} taken for howling, {cuts} cuts"
    );
}

/// Notes of `seconds` each, held as a singer would: the pitch wanders by a few cents.
fn held(
    seed: u64,
    midi: &[f32],
    seconds: f32,
    vibrato: f32,
    swell_db: f32,
    pure: bool,
) -> Vec<f32> {
    let mut r = Rng::new(seed);
    let mut out = vec![];
    for &m in midi {
        // Slow drift and quick jitter, about 6 cents together. Straight tones of trained singers.
        let (mut slow, mut quick) = (0.0f32, 0.0f32);
        let wander: Vec<f32> = (0..(seconds * 200.0) as usize + 2)
            .map(|_| {
                slow += 0.02 * (r.normal() * 0.35 - slow);
                quick += 0.3 * (r.normal() * 0.05 - quick);
                slow + quick
            })
            .collect();
        let pitch = |t: f32| {
            let i = (t * 200.0) as usize;
            let w = wander[i] + (wander[i + 1] - wander[i]) * (t * 200.0).fract();
            m + w + vibrato * (2.0 * std::f32::consts::PI * 5.6 * t).sin() * (t / 0.5).min(1.0)
        };
        let level = |t: f32| 0.2 * db_to_gain(swell_db * (t / seconds - 1.0));
        if pure {
            let mut phase = 0.0f64;
            out.extend((0..(seconds * SR) as usize).map(|i| {
                let t = i as f32 / SR;
                phase += midi_to_hz(pitch(t)) as f64 / SR as f64;
                level(t)
                    * (t / 0.05).min(1.0)
                    * (phase.fract() as f32 * 2.0 * std::f32::consts::PI).sin()
            }));
        } else {
            out.extend(voice(SR, seconds, |t| (pitch(t), level(t))));
        }
        out.extend(vec![0.0; SR as usize / 3]);
    }
    out
}

#[test]
fn held_notes_are_left_alone() {
    hold(2.5);
}
#[test]
#[ignore = "needs optimised code"]
fn long_notes_are_left_alone() {
    hold(8.0);
}
fn hold(seconds: f32) {
    let notes = [45.0, 52.0, 57.0, 62.0, 67.0, 72.0, 79.0];
    let mut all = 0.0;
    for (name, vibrato, swell, pure) in [
        ("straight", 0.0, 0.0, false),
        ("vibrato", 0.6, 0.0, false),
        ("slight vibrato", 0.15, 0.0, false),
        ("crescendo", 0.0, 24.0, false),
        ("falsetto", 0.0, 0.0, true),
        ("falsetto crescendo", 0.0, 24.0, true),
    ] {
        let v = held(5, &notes, seconds, vibrato, swell, pure);
        let r = live(&v, None, 0.0, &FxPreset::Off.fx(), true);
        all += v.len() as f32 / SR;
        println!(
            "{name}: {} tried, {} confirmed, {} cuts",
            r.state.tried, r.state.confirmed, r.state.cuts
        );
        // A tone without any overtones that happens to end just after it got a notch cannot be told
        // from a howl that dies. No voice is that pure; it costs one narrow notch for a few
        // seconds.
        assert!(r.state.confirmed <= pure as u32 && r.state.cuts == 0, "{name}");
    }
    println!("{all:.0} s of held notes");
}

/// As `gain_before_howling`, but the song is sung twice and only the second time counts: the
/// protection knows the room by then.
#[test]
#[ignore = "needs recordings and optimised code"]
fn gain_once_the_room_is_known() {
    let split = if std::env::var_os("REPORT").is_some() { Split::Report } else { Split::Tune };
    let (clips, new) = (clips(split), if split == Split::Report { 100 } else { 0 });
    for (name, fx) in [("off", FxPreset::Off.fx()), ("karaoke", FxPreset::Karaoke.fx())] {
        let rows: Vec<(f32, f32)> = std::thread::scope(|s| {
            let jobs: Vec<_> = ROOMS
                .iter()
                .enumerate()
                .map(|(i, &(seed, ms))| {
                    let (v, fx) = (sung(&clips[i * 2 % clips.len()], 12.0).repeat(2), &fx);
                    s.spawn(move || {
                        let highest = |guard: bool, from: f32| {
                            let (mut best, mut back, mut fails, mut g) = (from, 0.0, 0, from);
                            while fails < 2 {
                                let r = live(&v, Some((seed + new, ms)), g, fx, guard);
                                if r.tail_db < -45.0 && r.later_s < 0.6 {
                                    (best, back) = (g, r.state.gain_db)
                                } else {
                                    fails += 1
                                }
                                g += 1.0;
                            }
                            (best, back)
                        };
                        let (without, _) = highest(false, -14.0);
                        let (with, back) = highest(true, without - 1.0);
                        (with - without, back)
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        let n = rows.len() as f32;
        println!(
            "{name}: {:.1} dB more on average {:?}, {:.1} dB of it taken back",
            rows.iter().map(|r| r.0).sum::<f32>() / n,
            rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            -rows.iter().map(|r| r.1).sum::<f32>() / n
        );
    }
}

/// One small room that howls without protection; the full measurements above need more time.
#[test]
fn a_howl_is_removed() {
    let v = held(3, &[57.0, 60.0], 1.0, 0.3, 0.0, false);
    let fx = FxPreset::Off.fx();
    let [raw, safe] = [false, true].map(|on| live(&v, Some(ROOMS[0]), 0.0, &fx, on));
    println!(
        "left over {:.0} dB, protected {:.0} dB, found after {:?} s, {} notches",
        raw.tail_db, safe.tail_db, safe.found_s, safe.state.notches
    );
    assert!(raw.tail_db > -25.0, "the room must howl");
    assert!(safe.tail_db < -45.0 && safe.found_s.is_some_and(|t| t < 2.5));
    assert!(raw.state.confirmed == 0 && safe.state.confirmed > 0);
}
