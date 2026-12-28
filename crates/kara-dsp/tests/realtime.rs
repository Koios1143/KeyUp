//! Allocation and timing checks. One test, so nothing else runs while it measures.
mod common;
use common::*;
use kara_dsp::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
fn detector_and_canceller_do_not_allocate_and_are_fast() {
    let sr = 48000.0;
    let x = voice(sr, 4.0, |t| (57.0 + (t * 3.0).floor(), 0.5));
    let (l, r) = backing(sr, 4.0, 1);

    let detector = |name: &str, mut d: PitchDetector| {
        let mut out = Vec::with_capacity(d.max_frames(x.len()));
        let before = ALLOCS.load(Relaxed);
        let t = Instant::now();
        for c in x.chunks(128) {
            d.push(c, &mut out);
        }
        let took = t.elapsed();
        assert_eq!(ALLOCS.load(Relaxed), before, "{name} allocated");
        let per_hop = took.as_secs_f64() * 1e6 / out.len() as f64;
        println!("{name}: {per_hop:.1} µs per 10 ms hop, answers {:.1} ms late", d.latency_ms());
        per_hop
    };
    let per_hop = detector("PitchDetector::new", PitchDetector::new(sr));
    let per_hop_ear = detector("PitchDetector::listening", PitchDetector::listening(sr));

    let mut c = BleedCanceller::new(sr, 300.0);
    let mut mic = x.clone();
    let before = ALLOCS.load(Relaxed);
    let mut worst = 0.0f64;
    let t = Instant::now();
    for (i, m) in mic.chunks_mut(512).enumerate() {
        let a = i * 512;
        let t = Instant::now();
        let n = m.len();
        c.process_stereo(m, &l[a..a + n], &r[a..a + n]);
        worst = worst.max(t.elapsed().as_secs_f64() * 1e6);
    }
    let per_block = t.elapsed().as_secs_f64() * 1e6 / (x.len() as f64 / 512.0);
    assert_eq!(ALLOCS.load(Relaxed), before, "BleedCanceller allocated");
    println!("BleedCanceller: {per_block:.0} µs per 10.7 ms block, worst {worst:.0} µs");

    let (chart, f0) = song(1, 40);
    let frames = sing(&chart, &f0, &AMATEUR, 1);
    let mut s = Scorer::new(&chart, kara_core::Part::A, 0, kara_core::Difficulty::Normal)
        .with_reference(&f0);
    let t = Instant::now();
    let mut worst = 0.0f64;
    for f in &frames {
        let t = Instant::now();
        s.push(f.clone());
        worst = worst.max(t.elapsed().as_secs_f64() * 1e6);
    }
    println!(
        "Scorer: {:.1} µs per frame, worst {worst:.0} µs, {} frames",
        t.elapsed().as_secs_f64() * 1e6 / frames.len() as f64,
        frames.len()
    );

    // Generous in debug builds and on busy machines; the printed numbers are the real result.
    if !cfg!(debug_assertions) {
        assert!(per_hop < 300.0 && per_hop_ear < 2000.0 && per_block < 4000.0);
    }

    voice_chain(&x);
    feedback_guard(&x);
}

fn voice_chain(x: &[f32]) {
    use kara_core::{FxPreset, HarmonyKind, ReverbKind};
    use kara_dsp::voice::*;
    let guide = std::sync::Arc::new(VoiceGuide::new(None, Some("C"), Some(96.0)));
    let mut worst_case = FxPreset::Robot.fx();
    (
        worst_case.harmony,
        worst_case.echo,
        worst_case.echo_sync,
        worst_case.treble_db,
        worst_case.mid_db,
        worst_case.bass_db,
        worst_case.reverb_kind,
    ) = (HarmonyKind::Both, 0.5, true, 3.0, 2.0, 1.0, ReverbKind::Spring);
    let cases = FxPreset::ALL
        .iter()
        .map(|p| (format!("{p:?}"), p.fx()))
        .chain([("everything".into(), worst_case)]);
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let silence = [0.0f32; 128];
    for (name, fx) in cases {
        let mut c = VoiceChain::new(48000.0);
        let before = ALLOCS.load(Relaxed);
        c.set_guide(Some(guide.clone()));
        c.set_fx(&fx);
        let (mut busy, mut worst) = (0.0f64, 0.0f64);
        for (i, b) in x.chunks_exact(128).enumerate() {
            if i % 50 == 0 {
                c.set_position(Some(i as f64 * 128.0 / 48.0), 1.0);
            }
            let t = Instant::now();
            c.process(b, &mut l, &mut r);
            let us = t.elapsed().as_secs_f64() * 1e6;
            busy += us;
            worst = worst.max(us);
        }
        // Ten seconds of silence, long enough for every state to decay towards denormals.
        let mut quiet = 0.0f64;
        for i in 0..3750 {
            let t = Instant::now();
            c.process(&silence, &mut l, &mut r);
            if i >= 3000 {
                quiet += t.elapsed().as_secs_f64() * 1e6;
            }
        }
        assert_eq!(ALLOCS.load(Relaxed), before, "VoiceChain allocated with {name}");
        let share = |us: f64, n: f64| us / (n * 128.0 / 0.048) * 100.0;
        let (busy, quiet) = (share(busy, (x.len() / 128) as f64), share(quiet, 750.0));
        println!(
            "VoiceChain {name}: {busy:.2} % of one core, worst block {worst:.0} µs of 2667, silence {quiet:.2} %"
        );
        assert!(quiet < busy * 1.5 + 0.3, "slow on silence: {quiet} against {busy}");
    }
}

/// The analysis happens in one block out of eight or so; what counts is the longest one.
fn feedback_guard(x: &[f32]) {
    use kara_dsp::voice::*;
    let mut g = FeedbackGuard::new(48000.0);
    g.set_on(true);
    // A howl next to the voice, so that notches are at work.
    let x: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(i, v)| v + 1e-3 * 1.00002f32.powi((i as i32).min(300_000)) * (i as f32 * 0.31).sin())
        .collect();
    let before = ALLOCS.load(Relaxed);
    let (mut busy, mut times) = (0.0f64, [0.0f64; 8192]);
    let mut b = [0.0f32; 32];
    for (i, c) in x.chunks_exact(32).enumerate() {
        b.copy_from_slice(c);
        let t = Instant::now();
        g.process(&mut b);
        let us = t.elapsed().as_secs_f64() * 1e6;
        busy += us;
        times[i % 8192] = us;
    }
    assert_eq!(ALLOCS.load(Relaxed), before, "FeedbackGuard allocated");
    times.sort_by(f64::total_cmp);
    println!(
        "FeedbackGuard: {:.2} % of one core, analysis {:.0} µs (99.5th percentile)",
        busy / (x.len() as f64 / 0.048) * 100.0,
        times[8192 - 41]
    );
}
