//! Removes known playback (backing track, guide vocal) that leaks from the speakers into a
//! microphone.
//!
//! Linear two-channel partitioned-block frequency-domain Kalman filter. The Kalman gain shrinks
//! when the residual contains something the reference cannot explain, which is what protects the
//! filter while somebody sings (double talk).

use crate::fft::{C32, RealFft};
use crate::pitch::RawPitch;
use crate::util::power_db;

const CHANNELS: usize = 2;
/// Echo path modelled after bulk-delay alignment.
const FILTER_S: f32 = 0.24;
/// Per-block state retention. 1 - A² is the assumed rate of change of the room.
const RETAIN: f32 = 0.9995;
/// Expected decay of the room response after the first 40 ms, in dB per second.
const PRIOR_DECAY: f32 = 150.0;
/// Blocks kept for replay (about 3 s). Music repeats its notes in bursts, so one pass per block
/// converges slowly; replaying older blocks keeps every note's part of the response trained.
const HISTORY: usize = 300;
/// Extra weight of the residual during replay: blocks with singing in them are nearly ignored.
const REPLAY_CAUTION: f32 = 50.0;
const DELAY_RATE: f32 = 8000.0;
/// Resonances of the room lift single notes this far above the usual leakage, in dB.
const REACH_MARGIN: f32 = 6.0;

/// Levels of the last few blocks (about 30 ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BleedState {
    pub mic_db: f32,
    /// Modelled leakage.
    pub echo_db: f32,
    pub residual_db: f32,
    /// Reduction currently achieved. Only meaningful while nobody sings.
    pub erle_db: f32,
    /// How far the residual sits above what imperfect cancellation alone would leave.
    /// Near zero: only leakage. Above about 10 dB: somebody is singing.
    pub near_end_db: f32,
    /// Bulk speaker-to-microphone delay, once found.
    pub delay_ms: Option<f32>,
}

/// How loud the playback arrives in the microphone at most. The canceller explains part of any
/// voice with the reference, most of it when guide and singer sing in unison. Its estimate alone
/// cannot tell headphones from speakers; the level the microphone falls back to while music plays
/// can.
struct Reach {
    /// Loudest and quietest playback, in dB, in steps of 50 ms. Covers any playback delay.
    recent: [(f32, f32); 8],
    step: usize,
    seconds: f32,
    /// Leakage relative to playback in dB; unknown at first.
    ratio: Option<f32>,
}
impl Reach {
    const NEW: Self = Self { recent: [(-120.0, -120.0); 8], step: 0, seconds: 0.0, ratio: None };
    fn push(&mut self, mic_db: f32, music_db: f32, seconds: f32) {
        let r = &mut self.recent[self.step];
        *r = if self.seconds == 0.0 {
            (music_db, music_db)
        } else {
            (r.0.max(music_db), r.1.min(music_db))
        };
        self.seconds += seconds;
        if self.seconds >= 0.05 {
            (self.seconds, self.step) = (0.0, (self.step + 1) % self.recent.len());
        }
        let quietest = self.recent.iter().fold(0.0, |a: f32, r| a.min(r.1));
        if quietest > -50.0 {
            let now = mic_db - quietest;
            // Rises by 0.5 dB per second, in case somebody turns up the speakers.
            self.ratio = Some(self.ratio.map_or(now, |r| (r + 0.5 * seconds).min(now)));
        }
    }
    fn limit_db(&self) -> f32 {
        let loudest = self.recent.iter().fold(-120.0, |a: f32, r| a.max(r.0));
        self.ratio.map_or(0.0, |r| loudest + r + REACH_MARGIN)
    }
}

/// `process` is allocation-free. Output is delayed by [`BleedCanceller::latency_samples`].
pub struct BleedCanceller {
    sr: f32,
    block: usize,
    parts: usize,
    fft: RealFft,
    // Block FIFOs
    pos: usize,
    mic: Vec<f32>,
    refs: [Vec<f32>; CHANNELS],
    out: Vec<f32>,
    // Bulk delay line
    line: [Vec<f32>; CHANNELS],
    line_pos: usize,
    align: usize,
    prev: [Vec<f32>; CHANNELS],
    // Filter state, flattened [channel][partition][bin]
    x: Vec<C32>,
    h: Vec<C32>,
    p: Vec<f32>,
    /// Spectra and microphone blocks are kept for `ring` blocks so they can be replayed.
    ring: usize,
    past: Vec<f32>,
    known: usize,
    pick: u32,
    head: usize,
    tidy: usize,
    psd: Vec<f32>,
    x_pow: Vec<f32>,
    time: Vec<f32>,
    spec: Vec<C32>,
    err: Vec<C32>,
    echo: Vec<f32>,
    // Levels
    pow_mic: f32,
    pow_echo: f32,
    pow_res: f32,
    slow_mic: f32,
    slow_res: f32,
    leak_db: f32,
    bypass: f32,
    /// Smoothed (residual · echo, echo², residual²) and blocks since the last reset.
    fit: (f32, f32, f32),
    settled: usize,
    delay: DelayFinder,
    pow_music: f32,
    reach: Reach,
}

impl BleedCanceller {
    /// `max_delay_ms`: longest playback-to-microphone delay to search for (clamped to 1000 ms).
    pub fn new(sr: f32, max_delay_ms: f32) -> Self {
        let sr = if sr.is_finite() { sr.clamp(8000.0, 384_000.0) } else { 48000.0 };
        let max_delay_ms =
            if max_delay_ms.is_finite() { max_delay_ms.clamp(0.0, 1000.0) } else { 300.0 };
        let target = sr * 0.0107;
        let block = [128usize, 256, 512, 1024, 2048, 4096]
            .into_iter()
            .min_by(|a, b| (*a as f32 - target).abs().total_cmp(&(*b as f32 - target).abs()))
            .unwrap_or(512);
        let parts = (sr * FILTER_S / block as f32).ceil() as usize;
        let fft = RealFft::new(2 * block);
        let bins = fft.bins();
        let cells = CHANNELS * parts * bins;
        let ring = parts + HISTORY;
        let line = (sr * max_delay_ms / 1000.0) as usize + 2 * block;
        let mut s = Self {
            sr,
            block,
            parts,
            pos: 0,
            mic: vec![0.0; block],
            refs: std::array::from_fn(|_| vec![0.0; block]),
            out: vec![0.0; block],
            line: std::array::from_fn(|_| vec![0.0; line]),
            line_pos: 0,
            align: 0,
            prev: std::array::from_fn(|_| vec![0.0; block]),
            x: vec![C32::ZERO; CHANNELS * ring * bins],
            h: vec![C32::ZERO; cells],
            p: vec![1.0; cells],
            past: vec![0.0; ring * block],
            known: 0,
            pick: 1,
            ring,
            head: 0,
            tidy: 0,
            psd: vec![0.0; bins],
            x_pow: vec![0.0; bins],
            time: vec![0.0; 2 * block],
            spec: vec![C32::ZERO; bins],
            err: vec![C32::ZERO; bins],
            echo: vec![0.0; block],
            pow_mic: 0.0,
            pow_echo: 0.0,
            pow_res: 0.0,
            slow_mic: 0.0,
            slow_res: 0.0,
            leak_db: 0.0,
            bypass: 0.0,
            fit: (0.0, 0.0, 0.0),
            settled: 0,
            delay: DelayFinder::new(sr, max_delay_ms),
            pow_music: 0.0,
            reach: Reach::NEW,
            fft,
        };
        s.prior();
        s
    }

    pub fn latency_samples(&self) -> usize {
        self.block
    }
    pub fn latency_ms(&self) -> f64 {
        self.block as f64 / self.sr as f64 * 1000.0
    }

    /// Cancels in place. `reference` is what was sent to the speakers over the same period: mono
    /// (`mic.len()` samples) or interleaved stereo (twice that). Any other length is treated as
    /// silence for the missing samples.
    pub fn process(&mut self, mic: &mut [f32], reference: &[f32]) {
        let stereo = reference.len() >= mic.len() * 2 && !mic.is_empty();
        for (i, m) in mic.iter_mut().enumerate() {
            let (l, r) = if stereo {
                (reference[2 * i], reference[2 * i + 1])
            } else {
                let v = reference.get(i).copied().unwrap_or(0.0);
                (v, 0.0)
            };
            *m = self.tick(*m, l, r);
        }
    }

    /// Planar stereo variant of [`BleedCanceller::process`].
    pub fn process_stereo(&mut self, mic: &mut [f32], left: &[f32], right: &[f32]) {
        for (i, m) in mic.iter_mut().enumerate() {
            *m = self.tick(
                *m,
                left.get(i).copied().unwrap_or(0.0),
                right.get(i).copied().unwrap_or(0.0),
            );
        }
    }

    /// Forget the room. Call when the output or input device changes.
    pub fn reset(&mut self) {
        self.reset_filter();
        for c in 0..CHANNELS {
            self.line[c].fill(0.0);
            self.refs[c].fill(0.0);
        }
        self.mic.fill(0.0);
        self.out.fill(0.0);
        (self.pos, self.line_pos, self.align) = (0, 0, 0);
        (self.pow_mic, self.pow_echo, self.pow_res, self.slow_mic, self.slow_res) =
            (0.0, 0.0, 0.0, 0.0, 0.0);
        self.delay.reset();
        (self.pow_music, self.reach) = (0.0, Reach::NEW);
    }

    pub fn state(&self) -> BleedState {
        let (mic_db, echo_db, residual_db) = (
            power_db(self.pow_mic),
            power_db(self.pow_echo).min(self.reach.limit_db()),
            power_db(self.pow_res),
        );
        BleedState {
            mic_db,
            echo_db,
            residual_db,
            erle_db: mic_db - residual_db,
            near_end_db: if residual_db < -90.0 {
                0.0
            } else {
                (residual_db - echo_db - self.leak_db).max(0.0)
            },
            delay_ms: self.delay.found.map(|d| d as f32 / self.sr * 1000.0),
        }
    }

    fn tick(&mut self, mic: f32, l: f32, r: f32) -> f32 {
        let clean = |v: f32| if v.is_finite() { v.clamp(-8.0, 8.0) } else { 0.0 };
        let (mic, l, r) = (clean(mic), clean(l), clean(r));
        let y = self.out[self.pos];
        self.mic[self.pos] = mic;
        self.refs[0][self.pos] = l;
        self.refs[1][self.pos] = r;
        self.delay.feed(mic, l + r);
        self.pos += 1;
        if self.pos == self.block {
            self.pos = 0;
            self.run_block();
        }
        y
    }

    fn reset_filter(&mut self) {
        self.h.fill(C32::ZERO);
        self.x.fill(C32::ZERO);
        self.known = 0;
        self.prior();
        self.fit = (0.0, 0.0, 0.0);
        self.settled = 0;
        self.psd.fill(0.0);
        for c in 0..CHANNELS {
            self.prev[c].fill(0.0);
        }
        self.leak_db = 0.0;
    }

    /// Uncertainty before anything was heard.
    fn prior(&mut self) {
        let (bins, ms) = (self.fft.bins(), self.block as f32 / self.sr * 1000.0);
        for (i, c) in self.p.chunks_mut(bins).enumerate() {
            let q = (i % self.parts) as f32;
            c.fill(10f32.powf(-PRIOR_DECAY / 10.0 * (q * ms - 40.0).max(0.0) / 1000.0));
        }
    }

    fn realign(&mut self) {
        let Some(found) = self.delay.found else { return };
        let ms = self.sr / 1000.0;
        let rel = found as f32 - self.align as f32;
        // The filter already covers this delay with room for the reverb tail.
        if rel > ms && rel < 40.0 * ms || (self.align == 0 && rel <= ms) {
            return;
        }
        let limit = self.line[0].len() - self.block;
        self.align = (found as f32 - 8.0 * ms).max(0.0) as usize;
        self.align = self.align.min(limit);
        self.reset_filter();
    }

    fn run_block(&mut self) {
        let (n, bins, parts) = (self.block, self.fft.bins(), self.parts);
        if self.delay.step() {
            self.realign();
        }
        self.head = (self.head + self.ring - 1) % self.ring;
        self.known = (self.known + 1).min(self.ring);
        self.past[self.head * n..(self.head + 1) * n].copy_from_slice(&self.mic);
        let cap = self.line[0].len();
        for c in 0..CHANNELS {
            for i in 0..n {
                self.line[c][(self.line_pos + i) % cap] = self.refs[c][i];
            }
            self.time[..n].copy_from_slice(&self.prev[c]);
            for i in 0..n {
                let v = self.line[c][(self.line_pos + i + cap - self.align) % cap];
                self.time[n + i] = v;
                self.prev[c][i] = v;
            }
            let at = (c * self.ring + self.head) * bins;
            self.fft.forward(&self.time, &mut self.x[at..at + bins]);
        }
        self.line_pos = (self.line_pos + n) % cap;

        // Echo estimate, and the power each bin's uncertainty contributes.
        self.spec.fill(C32::ZERO);
        self.x_pow.fill(0.0);
        for c in 0..CHANNELS {
            for q in 0..parts {
                let xi = (c * self.ring + (self.head + q) % self.ring) * bins;
                let hi = (c * parts + q) * bins;
                let (x, h, p) =
                    (&self.x[xi..xi + bins], &self.h[hi..hi + bins], &self.p[hi..hi + bins]);
                for k in 0..bins {
                    self.spec[k] += x[k] * h[k];
                    self.x_pow[k] += p[k] * x[k].norm_sqr();
                }
            }
        }
        self.fft.inverse(&mut self.spec, &mut self.time);
        self.echo.copy_from_slice(&self.time[n..]);

        let (mut pm, mut pe, mut pr, mut cross) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        self.time[..n].fill(0.0);
        for i in 0..n {
            let e = self.mic[i] - self.echo[i];
            self.time[n + i] = e;
            pm += self.mic[i] * self.mic[i];
            pe += self.echo[i] * self.echo[i];
            pr += e * e;
            cross += e * self.echo[i];
        }
        let k = 1.0 / n as f32;
        (pm, pe, pr) = (pm * k, pe * k, pr * k);

        // Never output more than came in; fade between the two to avoid clicks.
        // An estimate louder than the playback can be in this microphone is the singer's own voice:
        // take out only as much as could be leakage.
        let spare =
            1.0 - 10f32.powf((self.reach.limit_db() - power_db(self.pow_echo)) / 20.0).min(1.0);
        let target = if pr > pm * 1.1 { 1.0 } else { spare };
        for i in 0..n {
            let b = self.bypass + (target - self.bypass) * (i + 1) as f32 * k;
            self.out[i] = self.time[n + i] + b * self.echo[i];
        }
        self.bypass = target;
        let pr = if spare > 0.0 { self.out.iter().map(|v| v * v).sum::<f32>() * k } else { pr };
        let music = self.refs.iter().flatten().map(|v| v * v).sum::<f32>() * 0.5 * k;
        self.update_levels(pm, pe, pr);
        self.pow_music += 0.25 * (music - self.pow_music);
        self.reach.push(power_db(self.pow_mic), power_db(self.pow_music), n as f32 / self.sr);
        if self.slow_res > 2.0 * self.slow_mic && self.slow_mic > 1e-9 {
            self.reset_filter();
            self.slow_res = self.slow_mic;
            return;
        }

        // A well adapted filter leaves nothing that resembles its own output. If the residual does,
        // the speaker, microphone or volume changed: rescale, forget the past and learn again.
        self.fit.0 += 0.03 * (cross * k - self.fit.0);
        self.fit.1 += 0.03 * (pe - self.fit.1);
        self.fit.2 += 0.03 * (pr - self.fit.2);
        let alike = self.fit.0.abs() > 0.5 * (self.fit.1 * self.fit.2).sqrt();
        self.settled += 1;
        if self.settled as f32 * n as f32 > self.sr
            && self.fit.1 > 1e-8
            && alike
            && self.fit.0.abs() > 0.4 * self.fit.1
        {
            let gain = (1.0 + self.fit.0 / self.fit.1).clamp(0.0, 2.0);
            self.h.iter_mut().for_each(|h| *h = h.scale(gain));
            self.prior();
            self.known = 0;
            self.settled = 0;
            self.fit = (0.0, 0.0, 0.0);
            self.leak_db = 0.0;
        }

        self.fft.forward(&self.time, &mut self.err);
        for k in 0..bins {
            // Jumps up at once when somebody starts singing, decays over about 200 ms.
            let e = self.err[k].norm_sqr();
            self.psd[k] = e.max(0.95 * self.psd[k] + 0.05 * e);
        }
        let a2 = RETAIN * RETAIN;
        for c in 0..CHANNELS {
            for q in 0..parts {
                let xi = (c * self.ring + (self.head + q) % self.ring) * bins;
                let hi = (c * parts + q) * bins;
                let (x, h, p) = (
                    &self.x[xi..xi + bins],
                    &mut self.h[hi..hi + bins],
                    &mut self.p[hi..hi + bins],
                );
                for k in 0..bins {
                    let mu = p[k] / (0.5 * self.x_pow[k] + 2.0 * self.psd[k] + 1e-6);
                    h[k] += (x[k].conj() * self.err[k]).scale(mu);
                    p[k] = (a2 * (1.0 - 0.5 * mu * x[k].norm_sqr()).max(0.0) * p[k]
                        + (1.0 - a2) * h[k].norm_sqr())
                    .clamp(1e-9, 1.0);
                }
            }
        }
        self.replay();
        // Remove circular wrap-around, a few partitions per block.
        let cells = CHANNELS * parts;
        for _ in 0..cells.div_ceil(5) {
            let hi = self.tidy * bins;
            self.tidy = (self.tidy + 1) % cells;
            self.spec.copy_from_slice(&self.h[hi..hi + bins]);
            self.fft.inverse(&mut self.spec, &mut self.time);
            self.time[n..].fill(0.0);
            self.fft.forward(&self.time, &mut self.h[hi..hi + bins]);
        }
    }

    /// One more filter update on a randomly chosen older block.
    fn replay(&mut self) {
        let (n, bins, parts) = (self.block, self.fft.bins(), self.parts);
        if self.known < parts + 4 {
            return;
        }
        self.pick = self.pick.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let back = 1 + (self.pick >> 12) as usize % (self.known - parts);
        let at = (self.head + back) % self.ring;
        self.spec.fill(C32::ZERO);
        self.x_pow.fill(0.0);
        for c in 0..CHANNELS {
            for q in 0..parts {
                let xi = (c * self.ring + (at + q) % self.ring) * bins;
                let hi = (c * parts + q) * bins;
                let (x, h, p) =
                    (&self.x[xi..xi + bins], &self.h[hi..hi + bins], &self.p[hi..hi + bins]);
                for k in 0..bins {
                    self.spec[k] += x[k] * h[k];
                    self.x_pow[k] += p[k] * x[k].norm_sqr();
                }
            }
        }
        self.fft.inverse(&mut self.spec, &mut self.time);
        self.time[..n].fill(0.0);
        for i in 0..n {
            self.time[n + i] = self.past[at * n + i] - self.time[n + i];
        }
        self.fft.forward(&self.time, &mut self.err);
        for c in 0..CHANNELS {
            for q in 0..parts {
                let xi = (c * self.ring + (at + q) % self.ring) * bins;
                let hi = (c * parts + q) * bins;
                let (x, h, p) =
                    (&self.x[xi..xi + bins], &mut self.h[hi..hi + bins], &self.p[hi..hi + bins]);
                for k in 0..bins {
                    let mu = p[k]
                        / (0.5 * self.x_pow[k] + REPLAY_CAUTION * self.err[k].norm_sqr() + 1e-6);
                    h[k] += (x[k].conj() * self.err[k]).scale(mu);
                }
            }
        }
    }

    fn update_levels(&mut self, pm: f32, pe: f32, pr: f32) {
        let mix = |a: &mut f32, b: f32, k: f32| *a += k * (b - *a);
        mix(&mut self.pow_mic, pm, 0.4);
        mix(&mut self.pow_echo, pe, 0.4);
        mix(&mut self.pow_res, pr, 0.4);
        mix(&mut self.slow_mic, pm, 0.05);
        mix(&mut self.slow_res, pr, 0.05);
        let (echo, res) = (power_db(self.pow_echo), power_db(self.pow_res));
        if echo > -65.0 {
            // Follows the usual imperfection of the filter. Anything far above it is a singer and
            // only moves it by half a dB per second, in case the room changed after all.
            let gap = res - echo - self.leak_db;
            self.leak_db += if gap < 0.0 {
                0.25 * gap
            } else if gap < 8.0 {
                // Slowly: soft notes also lie only a little above the leakage.
                0.005 * gap
            } else {
                0.5 * self.block as f32 / self.sr
            };
            self.leak_db = self.leak_db.clamp(-40.0, 0.0);
        }
    }
}

/// GCC-PHAT on an 8 kHz copy, spread over several blocks.
struct DelayFinder {
    ratio: usize,
    acc: (f32, f32),
    count: usize,
    ring: [Vec<f32>; 2],
    at: usize,
    since: usize,
    stage: u8,
    snap: [Vec<f32>; 2],
    fft: RealFft,
    spec: [Vec<C32>; 2],
    cross: Vec<C32>,
    max_lag: usize,
    last: Option<usize>,
    /// How often in a row it was found again.
    agreed: u32,
    /// In input samples.
    found: Option<usize>,
}

impl DelayFinder {
    fn new(sr: f32, max_delay_ms: f32) -> Self {
        let ratio = ((sr / DELAY_RATE).round() as usize).max(1);
        let rate = sr / ratio as f32;
        let max_lag = (rate * max_delay_ms / 1000.0) as usize;
        let n = (2 * (max_lag + 16)).next_power_of_two().max(8192);
        let fft = RealFft::new(n);
        let bins = fft.bins();
        Self {
            ratio,
            acc: (0.0, 0.0),
            count: 0,
            ring: std::array::from_fn(|_| vec![0.0; n]),
            at: 0,
            since: 0,
            stage: 0,
            snap: std::array::from_fn(|_| vec![0.0; n]),
            spec: std::array::from_fn(|_| vec![C32::ZERO; bins]),
            cross: vec![C32::ZERO; bins],
            fft,
            max_lag,
            last: None,
            agreed: 0,
            found: None,
        }
    }
    fn reset(&mut self) {
        self.ring.iter_mut().for_each(|r| r.fill(0.0));
        self.cross.fill(C32::ZERO);
        (self.since, self.stage, self.last, self.agreed, self.found) = (0, 0, None, 0, None);
    }
    fn feed(&mut self, mic: f32, reference: f32) {
        self.acc.0 += mic;
        self.acc.1 += reference;
        self.count += 1;
        if self.count == self.ratio {
            self.ring[0][self.at] = self.acc.0;
            self.ring[1][self.at] = self.acc.1;
            self.at = (self.at + 1) % self.ring[0].len();
            self.since += 1;
            self.count = 0;
            self.acc = (0.0, 0.0);
        }
    }
    /// One slice of work per audio block. True when a (possibly unchanged) delay was confirmed.
    fn step(&mut self) -> bool {
        let n = self.fft.len();
        match self.stage {
            0 => {
                if self.since < n / 2 {
                    return false;
                }
                self.since = 0;
                for (ring, snap) in self.ring.iter().zip(&mut self.snap) {
                    let (a, b) = ring.split_at(self.at);
                    snap[..b.len()].copy_from_slice(b);
                    snap[b.len()..].copy_from_slice(a);
                }
                // Only the newest half of the microphone, so lags up to n/2 never wrap.
                self.snap[0][..n / 2].fill(0.0);
                // Hard edges in both windows would look like a common event at lag zero.
                let edge = n / 16;
                for i in 0..edge {
                    let g =
                        0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / edge as f32).cos();
                    self.snap[0][n / 2 + i] *= g;
                    self.snap[0][n - 1 - i] *= g;
                    self.snap[1][i] *= g;
                    self.snap[1][n - 1 - i] *= g;
                }
                let quiet = |s: &[f32]| s.iter().map(|v| v * v).sum::<f32>() / (n as f32) < 1e-9;
                if quiet(&self.snap[0]) || quiet(&self.snap[1]) {
                    return false;
                }
                self.stage = 1;
            }
            1 => {
                self.fft.forward(&self.snap[0], &mut self.spec[0]);
                self.stage = 2;
            }
            2 => {
                self.fft.forward(&self.snap[1], &mut self.spec[1]);
                self.stage = 3;
            }
            3 => {
                let peak = self.spec[1].iter().map(|c| c.norm_sqr()).fold(0.0f32, f32::max);
                // Hum and rumble are in everything and have no direction in time.
                let low = (100.0 * n as f32 / DELAY_RATE) as usize;
                for (k, c) in self.cross.iter_mut().enumerate().skip(low) {
                    let (m, r) = (self.spec[0][k], self.spec[1][k]);
                    let v = m * r.conj();
                    let mag = v.norm_sqr().sqrt();
                    let v = if r.norm_sqr() > peak * 1e-7 && mag > 1e-12 {
                        v.scale(1.0 / mag)
                    } else {
                        C32::ZERO
                    };
                    *c = c.scale(0.7) + v;
                }
                self.spec[0].copy_from_slice(&self.cross);
                self.fft.inverse(&mut self.spec[0], &mut self.snap[0]);
                self.stage = 4;
            }
            _ => {
                self.stage = 0;
                let c = &self.snap[0][..self.max_lag.min(n / 2 - 1) + 1];
                let rms = (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt();
                let (lag, peak) = c
                    .iter()
                    .enumerate()
                    .fold((0, 0.0f32), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
                if peak < 7.0 * rms {
                    self.last = None;
                    return false;
                }
                self.agreed = if self.last.is_some_and(|l| l.abs_diff(lag) <= 8) {
                    self.agreed + 1
                } else {
                    0
                };
                self.last = Some(lag);
                // Starting over costs seconds, so a new place has to be clearly better than the one
                // in use, and for longer than the first one had to.
                let moved = self.found.map(|f| f / self.ratio).filter(|f| f.abs_diff(lag) > 8);
                let old = moved.map_or(0.0, |f| {
                    c[f.saturating_sub(8).min(c.len())..(f + 9).min(c.len())]
                        .iter()
                        .fold(0.0f32, |a, v| a.max(v.abs()))
                });
                let steady = self.agreed >= if moved.is_some() { 3 } else { 1 } && peak > 1.5 * old;
                if steady {
                    self.found = Some(lag * self.ratio);
                }
                return steady;
            }
        }
        false
    }
}

/// Decides whether a detected pitch is a singer or leaked playback. Feed it the guide vocal's own
/// pitch (a second `PitchDetector` on the signal sent to the speakers) when a guide is audible.
#[derive(Debug, Clone)]
pub struct BleedGuard {
    /// (time, midi) of the guide, newest last.
    guide: std::collections::VecDeque<(f64, f32)>,
    extra_ms: f64,
}

impl Default for BleedGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl BleedGuard {
    const HISTORY: usize = 160;
    pub fn new() -> Self {
        Self { guide: std::collections::VecDeque::with_capacity(Self::HISTORY + 1), extra_ms: 0.0 }
    }
    /// Delay the canceller adds to the microphone path relative to the guide's detector.
    pub fn set_latency_ms(&mut self, ms: f64) {
        self.extra_ms = ms;
    }
    pub fn push_guide(&mut self, guide: &RawPitch) {
        if let Some(m) = guide.midi {
            if self.guide.len() == Self::HISTORY {
                self.guide.pop_front();
            }
            self.guide.push_back((guide.t_ms, m));
        }
    }
    /// True when the frame should not count as singing. `mic.t_ms` and the guide share one clock.
    pub fn is_bleed(&self, mic: &RawPitch, state: &BleedState) -> bool {
        let Some(midi) = mic.midi else { return false };
        // No playback to speak of: whatever is heard is the singer.
        if state.echo_db < -65.0 || state.echo_db < state.residual_db - 25.0 {
            return false;
        }
        if state.near_end_db < 5.0 {
            return true;
        }
        let at = mic.t_ms - state.delay_ms.unwrap_or(0.0) as f64 - self.extra_ms;
        let matches = self.guide.iter().any(|(t, g)| {
            (t - at).abs() <= 35.0 && {
                let d = (midi - g).abs() % 12.0;
                d.min(12.0 - d) < 0.4
            }
        });
        matches && state.near_end_db < 10.0
    }
    /// The frame with its pitch removed if it is leakage.
    pub fn apply(&self, mut mic: RawPitch, state: &BleedState) -> RawPitch {
        if self.is_bleed(&mic, state) {
            mic.midi = None;
            mic.confidence = 0.0;
        }
        mic
    }
}
