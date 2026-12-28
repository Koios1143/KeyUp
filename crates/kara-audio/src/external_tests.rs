use super::*;
use std::f64::consts::TAU;

struct Rng(u64);
impl Rng {
    /// 0 to 1
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A network. Times in milliseconds.
#[derive(Clone)]
struct Way {
    seconds: f64,
    rate: u32,
    ppm: f64,
    packet: usize,
    block: usize,
    /// Constant delay plus exponentially distributed jitter.
    delay: f64,
    jitter: f64,
    loss: f64,
    /// Like TCP: nothing overtakes. Otherwise packets may arrive out of order.
    ordered: bool,
    /// (from, to) in seconds: everything sent in between arrives at the end.
    stalls: Vec<(f64, f64)>,
    /// Fill in `Heard::error`, which takes long.
    compare: bool,
}
impl Default for Way {
    fn default() -> Self {
        Self {
            seconds: 30.0,
            rate: 48_000,
            ppm: 0.0,
            packet: 384,
            block: 480,
            delay: 4.0,
            jitter: 0.0,
            loss: 0.0,
            ordered: true,
            stalls: vec![],
            compare: false,
        }
    }
}
struct Heard {
    out: Vec<f32>,
    /// Reported latency per callback, in milliseconds.
    latency: Vec<f64>,
    status: ExternalStatus,
    resyncs: u32,
    /// How far the sound is from where the reported latency says, in milliseconds, per callback.
    error: Vec<f64>,
}

/// Sings `voice(t)` at the sender and records what the mixer gets.
fn send(w: &Way, voice: impl Fn(f64) -> f64) -> Heard {
    let (mut mic, mut rx, net) = external_link("x", None);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let real = w.rate as f64 * (1.0 + w.ppm * 1e-6);
    let mut packets = vec![];
    let mut last = 0.0f64;
    for k in 0..(w.seconds * real / w.packet as f64) as u64 {
        let first = k * w.packet as u64;
        let sung = first as f64 / real;
        let mut at = (first + w.packet as u64) as f64 / real * 1000.0;
        if let Some(s) = w.stalls.iter().find(|s| at >= s.0 * 1000.0 && at < s.1 * 1000.0) {
            at = s.1 * 1000.0;
        }
        at += w.delay - w.jitter * (1.0 - rng.next()).ln();
        if w.ordered {
            at = at.max(last + 0.01);
            last = at;
        }
        if rng.next() >= w.loss {
            packets.push((at, first, sung));
        }
    }
    packets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ns = |ms: f64| 1_000_000_000 + (ms * 1e6) as u64;
    let (mut out, mut latency, mut error) = (vec![], vec![], vec![]);
    let mut next = packets.into_iter().peekable();
    // Quanta do not divide every callback evenly; like `DeviceMix`, render ahead and keep the rest.
    let mut quanta = 0;
    for c in 0..(w.seconds * 48000.0 / w.block as f64) as u64 {
        let due = c as f64 * w.block as f64 / 48.0;
        // Callbacks wake up to half a millisecond late.
        let now = due + rng.next() * 0.5;
        while let Some((at, first, sung)) = next.next_if(|p| p.0 <= now) {
            let s: Vec<f32> =
                (0..w.packet).map(|i| voice((first + i as u64) as f64 / real) as f32).collect();
            mic.push_at(
                &s,
                w.rate,
                Capture { index: first, at_ns: Some(ns(sung * 1000.0)) },
                ns(at),
            )
            .unwrap();
        }
        rx.begin(ns(now), w.block);
        let l = rx.latency_ms() as f64;
        let mut q = [0.0; QUANTUM];
        let from = out.len();
        while quanta * QUANTUM < (c as usize + 1) * w.block {
            rx.pull(&mut q);
            out.extend(q);
            quanta += 1;
        }
        if rx.running {
            latency.push(l);
        }
        if rx.running && w.compare {
            // `begin` speaks about the sample that is pulled first, at `now`.
            let shift = |d: f64| {
                (0..QUANTUM * 4)
                    .step_by(3)
                    .filter(|i| from + i < out.len())
                    .map(|i| {
                        (out[from + i] as f64 - voice((now + i as f64 / 48.0 - l + d) / 1000.0))
                            .powi(2)
                    })
                    .sum::<f64>()
            };
            error.push(
                (-20..=20)
                    .map(|d| d as f64 * 0.1)
                    .min_by(|a, b| shift(*a).total_cmp(&shift(*b)))
                    .unwrap(),
            );
        }
    }
    Heard {
        out,
        latency,
        status: net.status("x".into(), String::new(), ns(w.seconds * 1000.0)),
        resyncs: rx.resyncs,
        error,
    }
}
/// A voice that glides, so that a wrong position cannot go unnoticed.
fn song(t: f64) -> f64 {
    let phase = TAU * (200.0 * t + 12.0 * (1.0 - (t * 0.9).cos()));
    (1..8).map(|h| (phase * h as f64).sin() / h as f64).sum::<f64>() * 0.2
}
fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}
fn clicks(x: &[f32], allowed: f32) -> usize {
    x.windows(3).filter(|w| (w[0] - 2.0 * w[1] + w[2]).abs() > allowed).count()
}

#[test]
fn latency_is_low_and_reported_correctly() {
    for (name, w, most) in [
        ("cable", Way::default(), 27.0),
        ("cable, short buffer", Way { block: 128, ..Way::default() }, 19.0),
        ("good Wi-Fi", Way { jitter: 1.5, ..Way::default() }, 42.0),
        ("44.1 kHz", Way { rate: 44_100, jitter: 1.0, ..Way::default() }, 40.0),
        ("Bluetooth headset", Way { rate: 16_000, packet: 160, ..Way::default() }, 34.0),
    ] {
        let h = send(&Way { compare: true, seconds: 15.0, ..w }, song);
        let l = &h.latency[h.latency.len() / 2..];
        let e = &h.error[h.error.len() / 2..];
        let worst = e.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        println!(
            "{name}: {:.1} ms from mouth to mixer, reported within {worst:.1} ms, jitter {:.1} ms, made up {:.0} ms",
            mean(l),
            h.status.jitter_ms,
            h.status.concealed_ms
        );
        assert!(mean(l) < most, "{name}: {}", mean(l));
        assert!(worst < 0.75, "{name}: reported latency is off by {worst} ms");
        assert_eq!(h.resyncs, 0);
    }
}

#[test]
fn clocks_drift_for_ten_minutes() {
    for ppm in [150.0, -200.0] {
        let h = send(&Way { seconds: 600.0, ppm, jitter: 1.0, ..Way::default() }, song);
        let n = h.latency.len();
        let (early, late) = (mean(&h.latency[n / 10..n / 5]), mean(&h.latency[n * 9 / 10..]));
        println!(
            "{ppm:+} ppm: {early:.1} ms after 1.5 min, {late:.1} ms after 10 min (uncorrected: {:+.0} ms), measured {:+.0} ppm, made up {:.0} ms",
            ppm * 0.6,
            h.status.drift_ppm,
            h.status.concealed_ms
        );
        assert!((late - early).abs() < 4.0);
        assert!((h.status.drift_ppm as f64 - ppm).abs() < 60.0, "{}", h.status.drift_ppm);
        assert!(h.status.concealed_ms < 600.0, "{}", h.status.concealed_ms);
        assert_eq!(h.resyncs, 0);
    }
}

#[test]
fn lost_packets_are_covered() {
    let plain =
        |t: f64| (1..6).map(|h| (TAU * 220.0 * h as f64 * t).sin() / h as f64).sum::<f64>() * 0.2;
    for loss in [0.01, 0.05] {
        let h = send(&Way { loss, ordered: false, jitter: 1.0, ..Way::default() }, plain);
        let tail = &h.out[96_000..];
        let level = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let whole = level(&tail[..4800]);
        let hole = tail.chunks(384).map(level).fold(f32::MAX, f32::min);
        println!(
            "{:.0} % lost: made up {:.0} ms of 30 s, quietest 8 ms at {:.0} % of the level, late {}",
            loss * 100.0,
            h.status.concealed_ms,
            hole / whole * 100.0,
            h.status.late_packets
        );
        assert!(h.status.concealed_ms > loss * 30_000.0 * 0.6, "loss is noticed");
        assert!(hole > 0.4 * whole, "holes: {hole} of {whole}");
        assert_eq!(clicks(tail, 0.12), 0);
    }
}

#[test]
fn a_stall_is_short_and_does_not_leave_delay() {
    let h = send(
        &Way { seconds: 40.0, jitter: 1.0, stalls: vec![(15.0, 15.3)], ..Way::default() },
        song,
    );
    let at = |s: f64| mean(&h.latency[(s * 100.0) as usize - 50..(s * 100.0) as usize + 50]);
    let quiet = h.out[(14.9 * 48000.0) as usize..(16.0 * 48000.0) as usize]
        .chunks(480)
        .filter(|c| c.iter().all(|v| v.abs() < 0.01))
        .count()
        * 10;
    println!(
        "300 ms stall: silent for {quiet} ms, latency {:.1} ms before, {:.1} ms 2 s after, {:.1} ms 15 s after; late {}",
        at(12.0),
        at(17.5),
        at(32.0),
        h.status.late_packets
    );
    assert!(quiet < 330);
    assert!(at(17.5) < at(12.0) + 25.0 && at(32.0) < at(12.0) + 5.0);
    assert_eq!(clicks(&h.out[48_000..], 0.12), 0, "covered without clicks");
}

#[test]
fn waiting_time_follows_the_network() {
    // Bad for ten seconds, then good again.
    let w = Way {
        seconds: 40.0,
        jitter: 0.5,
        stalls: (0..20).map(|k| (10.0 + k as f64 * 0.5, 10.035 + k as f64 * 0.5)).collect(),
        ..Way::default()
    };
    let h = send(&w, song);
    let at = |s: f64| mean(&h.latency[(s * 100.0) as usize - 50..(s * 100.0) as usize + 50]);
    println!(
        "hiccups of 35 ms: {:.1} ms before, {:.1} ms during, {:.1} ms after; made up {:.0} ms",
        at(8.0),
        at(19.0),
        at(38.0),
        h.status.concealed_ms
    );
    assert!(at(19.0) > at(8.0) + 15.0 && at(38.0) < at(8.0) + 6.0);
    // Only until it has adapted, not at each of the twenty hiccups.
    assert!(h.status.concealed_ms < 20.0 * 35.0 * 0.4, "{}", h.status.concealed_ms);
}

#[test]
fn a_new_sender_and_nonsense_are_handled() {
    let (mut mic, mut rx, _) = external_link("x", None);
    let ms = 1_000_000u64;
    let mut q = [0.0; QUANTUM];
    let mut play =
        |rx: &mut NetRx, mic: &mut ExternalMic, from: u64, t0: u64, rate: u32, send: bool| {
            let mut loudest = 0.0f32;
            for k in 0..60u64 {
                let t = (t0 + k * 10) * ms;
                if send {
                    let n = rate as u64 / 100;
                    let s: Vec<f32> =
                        (0..n).map(|i| ((k * n + i) as f32 * 0.05).sin() * 0.5).collect();
                    mic.push_at(&s, rate, Capture { index: from + k * n, at_ns: None }, t).unwrap();
                }
                rx.begin(t + 1, 480);
                for _ in 0..7 + k % 2 {
                    rx.pull(&mut q);
                }
                loudest = q.iter().fold(0.0, |a, v| a.max(v.abs()));
            }
            loudest
        };
    assert!(play(&mut rx, &mut mic, 0, 1000, 48_000, true) > 0.4);
    assert_eq!(play(&mut rx, &mut mic, 0, 1600, 48_000, false), 0.0, "silent without a sender");
    assert!(play(&mut rx, &mut mic, 0, 2200, 48_000, true) > 0.4, "numbers start over");
    assert!(play(&mut rx, &mut mic, 1 << 40, 2800, 44_100, true) > 0.4, "another rate");
    let c = Capture { index: 0, at_ns: None };
    assert!(mic.push(&[], 48_000, c).is_err());
    assert!(mic.push(&[0.0; 10], 1000, c).is_err());
    assert!(mic.push(&[0.0; 10], 48_000, Capture { index: u64::MAX, at_ns: None }).is_err());
    mic.push(&[f32::NAN, f32::INFINITY, 1e30], 48_000, c).unwrap();
}
#[test]
fn a_phone_that_paused_is_heard_again() {
    // The numbers of the samples stand still while the phone does not record.
    for pause in [0.02, 0.03, 0.05, 0.07, 0.09, 0.1, 0.15, 0.2, 0.3, 0.45, 0.8, 3.0] {
        let (mut mic, mut rx, _) = external_link("x", None);
        let ns = |s: f64| 1_000_000_000 + (s * 1e9) as u64;
        let (mut k, mut loud) = (0u64, vec![]);
        for c in 0..2500 {
            let now = c as f64 * 0.01;
            while (k + 1) as f64 * 0.008 + if k >= 250 { pause } else { 0.0 } + 0.004 <= now {
                let sung = k as f64 * 0.008 + if k >= 250 { pause } else { 0.0 };
                let x: Vec<f32> =
                    (0..384).map(|i| song((k * 384 + i) as f64 / 48000.0) as f32).collect();
                mic.push_at(
                    &x,
                    48_000,
                    Capture { index: k * 384, at_ns: Some(ns(sung)) },
                    ns(sung + 0.012),
                )
                .unwrap();
                k += 1;
            }
            rx.begin(ns(now), 480);
            let mut q = [0.0; QUANTUM];
            let mut peak = 0.0f32;
            for _ in 0..7 + c % 2 {
                rx.pull(&mut q);
                peak = q.iter().fold(peak, |a, v| a.max(v.abs()));
            }
            loud.push(peak);
        }
        let back = 2.0 + pause + 2.0;
        let heard = loud[(back * 100.0) as usize..].iter().filter(|p| **p > 0.01).count() as f64
            / (2500.0 - back * 100.0);
        assert!(heard > 0.95, "pause of {pause} s: heard {heard:.2}");
    }
}
