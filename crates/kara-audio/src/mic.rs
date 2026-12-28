//! Carries microphone samples from the capture callback into the playback callback.
//!
//! The two devices run on different crystals (typically 10–200 ppm apart). The receiver measures
//! how long samples wait between the callbacks and steers a resampler so that this time stays
//! constant. Otherwise the microphone would drift by a tenth of a second over an evening, or click.

use crate::shared::{SeqCell, now_ns};
use crate::{QUANTUM, SAMPLE_RATE};
use rtrb::{Consumer, Producer, RingBuffer};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::*};

#[derive(Default)]
struct LinkState {
    /// (frames pushed so far, when)
    pushed: SeqCell<2>,
    /// Largest capture buffer seen.
    period: AtomicU32,
    /// Age of the newest sample when it was pushed, in microseconds.
    age_us: AtomicU32,
}

pub struct MicTx {
    ring: Producer<f32>,
    state: Arc<LinkState>,
    count: u64,
}
impl MicTx {
    /// Called by the capture callback. `frames` yields this microphone's channel.
    pub fn push(&mut self, frames: impl ExactSizeIterator<Item = f32>, age_ms: f32, now: u64) {
        let n = frames.len();
        self.state.period.fetch_max(n as u32, Relaxed);
        self.state.age_us.store((age_ms.clamp(0.0, 500.0) * 1000.0) as u32, Relaxed);
        if let Ok(chunk) = self.ring.write_chunk_uninit(n) {
            chunk.fill_from_iter(frames);
            self.count += n as u64;
            self.state.pushed.write([self.count, now]);
        }
        // A full ring means playback has stopped. The receiver starts over when it is back.
    }
    pub fn push_now(&mut self, frames: impl ExactSizeIterator<Item = f32>, age_ms: f32) {
        self.push(frames, age_ms, now_ns());
    }
}

/// Largest correction. 0.3 % is far above any real clock error and still inaudible on a voice.
const MAX_TRIM: f64 = 0.003;

pub struct MicRx {
    ring: Consumer<f32>,
    state: Arc<LinkState>,
    rate: f64,
    rs: Async<f32>,
    scratch: Vec<f32>,
    popped: u64,
    running: bool,
    /// Smoothed error and its integral.
    err: f64,
    trim: f64,
    since_start: f64,
    /// The start-up surplus has been measured (sum, count) and dropped.
    settled: bool,
    first: (f64, f64),
    far_off: u32,
    /// Safety margin on top of both periods; grows after an underrun.
    margin_ms: f64,
    target: f64,
    last: f32,
    fade_in: bool,
    pub resyncs: u32,
}

/// `rate` is the capture device's nominal rate.
pub fn mic_link(rate: u32) -> (MicTx, MicRx) {
    let (tx, rx) = RingBuffer::new(rate as usize / 2);
    let state = Arc::new(LinkState::default());
    let params = SincInterpolationParameters::new(48, WindowFunction::Blackman2)
        .oversampling_factor(256)
        .interpolation(SincInterpolationType::Quadratic);
    let rs = Async::new_sinc(
        SAMPLE_RATE as f64 / rate as f64,
        1.02,
        &params,
        QUANTUM,
        1,
        FixedAsync::Output,
    )
    .expect("parameters are constant");
    let scratch = vec![0.0; rs.input_frames_max() + 8];
    (
        MicTx { ring: tx, state: state.clone(), count: 0 },
        MicRx {
            ring: rx,
            state,
            rate: rate as f64,
            rs,
            scratch,
            popped: 0,
            running: false,
            err: 0.0,
            trim: 0.0,
            since_start: 0.0,
            settled: false,
            first: (0.0, 0.0),
            far_off: 0,
            margin_ms: 1.5,
            target: 0.0,
            last: 0.0,
            fade_in: true,
            resyncs: 0,
        },
    )
}

impl MicRx {
    /// Capture delay of the samples delivered by the current callback.
    pub fn latency_ms(&self) -> f32 {
        ((self.target + self.rs.output_delay() as f64 * self.rate / SAMPLE_RATE as f64) / self.rate
            * 1000.0) as f32
            + self.state.age_us.load(Relaxed) as f32 / 1000.0
    }
    /// Current clock correction in parts per million.
    #[cfg(test)]
    pub fn drift_ppm(&self) -> f64 {
        self.trim * 1e6
    }
    fn stop(&mut self) {
        self.running = false;
        self.resyncs += 1;
    }
    /// Once per playback callback, before the first `pull`. `frames` is its length at 48 kHz.
    pub fn begin(&mut self, now: u64, frames: usize) {
        let Some([count, at]) = self.state.pushed.read() else { return };
        if count == 0 {
            return;
        }
        let since = now.saturating_sub(at) as f64 / 1e9;
        if since > 0.25 {
            // Capture stalled or the device is gone.
            if self.running {
                self.stop();
            }
            // Or playback stood still and the ring is full, so nothing new gets in until it is
            // emptied.
            if let Ok(c) = self.ring.read_chunk(self.ring.slots()) {
                self.popped += c.len() as u64;
                c.commit_all();
            }
            return;
        }
        let queued = count as f64 + since * self.rate - self.popped as f64;
        let block = frames as f64 * self.rate / SAMPLE_RATE as f64;
        let want = self.state.period.load(Relaxed) as f64
            + block
            + self.margin_ms * self.rate / 1000.0
            + 4.0;
        self.target = want;
        if !self.running {
            let extra = queued - want;
            if extra < 0.0 {
                return;
            }
            let skip = (extra as usize).min(self.ring.slots());
            if let Ok(c) = self.ring.read_chunk(skip) {
                c.commit_all();
                self.popped += skip as u64;
            }
            self.rs.reset();
            self.running = true;
            self.fade_in = true;
            (self.err, self.since_start, self.far_off) = (0.0, 0.0, 0);
            (self.settled, self.first) = (false, (0.0, 0.0));
            // `trim` is kept: the crystals have not changed.
        }
        let queued = count as f64 + since * self.rate - self.popped as f64;
        let e = queued - want;
        self.far_off = if e.abs() > 0.02 * self.rate { self.far_off + 1 } else { 0 };
        if self.far_off > 20 {
            self.stop();
            return;
        }
        let dt = frames as f64 / SAMPLE_RATE as f64;
        self.since_start += dt;
        // Devices deliver their first buffers in a burst. Drop the surplus once instead of
        // resampling audibly (5 cents) for seconds until it is used up.
        if !self.settled {
            self.first.0 += e;
            self.first.1 += 1.0;
            if self.since_start < 0.3 {
                return;
            }
            self.settled = true;
            let surplus = self.first.0 / self.first.1;
            if surplus > self.rate * 0.0005
                && let Ok(c) = self.ring.read_chunk((surplus as usize).min(self.ring.slots()))
            {
                let n = c.len();
                c.commit_all();
                self.popped += n as u64;
                self.fade_in = true;
            }
            return;
        }
        // PI loop on the waiting time in seconds. Fast for the first seconds, then slow enough
        // that callback jitter does not modulate the pitch.
        let bw = if self.since_start < 4.0 { 0.8 } else { 0.15 };
        self.err += (e / self.rate - self.err) * (dt * bw * 8.0).min(1.0);
        self.trim = (self.trim + bw * bw * self.err * dt).clamp(-MAX_TRIM, MAX_TRIM);
        let speed = (1.0 + self.trim + 2.0 * bw * self.err).clamp(1.0 - MAX_TRIM, 1.0 + MAX_TRIM);
        if let Some(a) = self.rs.as_adjustable() {
            let _ = a.set_resample_ratio_relative(1.0 / speed, true);
        }
    }
    pub fn pull(&mut self, out: &mut [f32; QUANTUM]) {
        if self.running {
            let need = self.rs.input_frames_next();
            if let Ok(chunk) = self.ring.read_chunk(need) {
                let (a, b) = chunk.as_slices();
                self.scratch[..a.len()].copy_from_slice(a);
                self.scratch[a.len()..need].copy_from_slice(b);
                chunk.commit_all();
                self.popped += need as u64;
                let ok = match (
                    InterleavedSlice::new(&self.scratch[..need], 1, need),
                    InterleavedSlice::new_mut(&mut out[..], 1, QUANTUM),
                ) {
                    (Ok(i), Ok(mut o)) => self.rs.process_into_buffer(&i, &mut o, None).is_ok(),
                    _ => false,
                };
                if ok {
                    if self.fade_in {
                        self.fade_in = false;
                        out.iter_mut()
                            .enumerate()
                            .for_each(|(i, s)| *s *= i as f32 / QUANTUM as f32);
                    }
                    self.last = out[QUANTUM - 1];
                    return;
                }
            }
            self.margin_ms = (self.margin_ms + 1.0).min(20.0);
            self.stop();
        }
        // Glide to silence instead of clicking.
        for (i, s) in out.iter_mut().enumerate() {
            *s = self.last * (1.0 - (i + 1) as f32 / QUANTUM as f32);
        }
        self.last = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_burst_at_the_start_does_not_detune() {
        let (mut tx, mut rx) = mic_link(48_000);
        let ms = 1_000_000u64;
        let (mut n, mut out) = (0u64, vec![]);
        for k in 0..300u64 {
            // Ten milliseconds per callback; three buffers arrive at once just after the start.
            for _ in 0..if k == 3 { 3 } else { 1 } {
                tx.push(
                    (0..480u32).map(|i| ((n + i as u64) as f32 * 0.05).sin()),
                    0.0,
                    1000 * ms + k * 10 * ms,
                );
                n += 480;
            }
            rx.begin(1000 * ms + k * 10 * ms + ms, 480);
            // 7.5 quanta per callback on average.
            for _ in 0..7 + k % 2 {
                let mut q = [0.0; QUANTUM];
                rx.pull(&mut q);
                out.extend(q);
            }
        }
        assert_eq!(rx.resyncs, 0);
        let crossings = |x: &[f32]| {
            x.windows(2)
                .enumerate()
                .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
                .map(|(i, w)| i as f64 + (w[0] / (w[0] - w[1])) as f64)
                .collect::<Vec<_>>()
        };
        let c = crossings(&out[48000 / 2..48000 * 5 / 2]);
        let period = (c[c.len() - 1] - c[0]) / (c.len() - 1) as f64;
        let cents = 1200.0 * (std::f64::consts::TAU / 0.05 / period).log2();
        assert!(cents.abs() < 1.0, "{cents} cents");
    }
    /// Two free-running clocks: capture is `ppm` faster and both callbacks jitter.
    fn run(
        in_rate: u32,
        ppm: f64,
        in_block: usize,
        out_block: usize,
        seconds: f64,
    ) -> (Vec<f32>, MicRx, Vec<f64>) {
        let (mut tx, mut rx) = mic_link(in_rate);
        let real_rate = in_rate as f64 * (1.0 + ppm * 1e-6);
        let hz = 440.0;
        let (mut n_in, mut n_out) = (0u64, 0u64);
        let mut out = vec![];
        let mut errs = vec![];
        let mut rng = 1u32;
        let mut jitter = move || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 16) as f64 / 65536.0 * 0.0004
        };
        let (mut ti, mut to) = (in_block as f64 / real_rate, 0.0033);
        while to < seconds {
            if ti < to {
                let s: Vec<f32> = (0..in_block)
                    .map(|i| {
                        (std::f64::consts::TAU * hz * (n_in + i as u64) as f64 / real_rate).sin()
                            as f32
                    })
                    .collect();
                tx.push(s.into_iter(), 3.0, ((1.0 + ti) * 1e9) as u64);
                n_in += in_block as u64;
                ti = (n_in + in_block as u64) as f64 / real_rate + jitter();
            } else {
                rx.begin(((1.0 + to) * 1e9) as u64, out_block);
                errs.push(rx.err);
                for _ in 0..out_block / QUANTUM {
                    let mut q = [0.0; QUANTUM];
                    rx.pull(&mut q);
                    out.extend_from_slice(&q);
                }
                n_out += out_block as u64;
                to = 0.0033 + n_out as f64 / SAMPLE_RATE as f64 + jitter();
            }
        }
        (out, rx, errs)
    }
    fn phase(x: &[f32], start: usize, hz: f64) -> f64 {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, s) in x.iter().enumerate() {
            let (sn, cs) =
                (std::f64::consts::TAU * hz * (start + i) as f64 / SAMPLE_RATE as f64).sin_cos();
            a += *s as f64 * sn;
            b += *s as f64 * cs;
        }
        b.atan2(a)
    }
    #[test]
    fn drift_is_compensated() {
        for (rate, ppm, ib, ob) in
            [(48000, 180.0, 480, 512), (44100, -150.0, 441, 448), (48000, 60.0, 128, 128)]
        {
            let (out, rx, errs) = run(rate, ppm, ib, ob, 60.0);
            assert_eq!(rx.resyncs, 0, "{rate} {ppm}");
            assert!((rx.drift_ppm() - ppm).abs() < 25.0, "{ppm} vs {}", rx.drift_ppm());
            let late = &errs[errs.len() / 2..];
            let worst = late.iter().fold(0.0f64, |a, e| a.max(e.abs()));
            assert!(worst < 0.0005, "waiting time moved by {} ms", worst * 1000.0);
            // Without compensation the phase would turn by ppm * 1e-6 * 440 * 30 s = 2 cycles.
            let w = 4800;
            let (a, b) = (out.len() / 2, out.len() - 2 * w);
            let turn = (phase(&out[a..a + w], a, 440.0) - phase(&out[b..b + w], b, 440.0)).abs();
            let turn = turn.min(std::f64::consts::TAU - turn);
            assert!(turn < 1.4, "{rate} {ppm}: {turn} rad (0.5 ms)");
            // No clicks: a 440 Hz sine never moves faster than this between samples.
            let step = out[SAMPLE_RATE as usize..]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            assert!(step < 0.062, "{step}");
        }
    }
    #[test]
    fn stall_recovers() {
        let (mut tx, mut rx) = mic_link(48000);
        let mut q = [0.0; QUANTUM];
        let ms = 1_000_000u64;
        let mut t = 1000 * ms;
        let mut step = |rx: &mut MicRx, live: bool| {
            if live {
                tx.push(std::iter::repeat_n(0.5, 480), 3.0, t);
            }
            rx.begin(t + ms, 480);
            for _ in 0..7 {
                rx.pull(&mut q);
            }
            t += 10 * ms;
            q[63]
        };
        for _ in 0..20 {
            step(&mut rx, true);
        }
        assert!((step(&mut rx, true) - 0.5).abs() < 0.01);
        for _ in 0..50 {
            step(&mut rx, false);
        }
        assert_eq!(step(&mut rx, false), 0.0);
        for _ in 0..20 {
            step(&mut rx, true);
        }
        assert!((step(&mut rx, true) - 0.5).abs() < 0.01);
    }
    #[test]
    fn recovers_after_playback_stood_still() {
        let (mut tx, mut rx) = mic_link(48000);
        let mut q = [0.0; QUANTUM];
        let ms = 1_000_000u64;
        let mut t = 1000 * ms;
        let mut step = |rx: &mut MicRx, playing: bool| {
            tx.push(std::iter::repeat_n(0.5, 480), 3.0, t);
            if playing {
                rx.begin(t + ms, 480);
                for _ in 0..7 {
                    rx.pull(&mut q);
                }
            }
            t += 10 * ms;
            q[63]
        };
        for _ in 0..20 {
            step(&mut rx, true);
        }
        assert!((step(&mut rx, true) - 0.5).abs() < 0.01);
        // Longer than the ring holds, so that capture finds it full.
        for _ in 0..100 {
            step(&mut rx, false);
        }
        for _ in 0..40 {
            step(&mut rx, true);
        }
        assert!((step(&mut rx, true) - 0.5).abs() < 0.01);
    }
}
