//! A small network that says which note a voice sings, also with music or noise in the microphone,
//! where the period of the sound alone does not tell. SwiftF0 by Lars Nieradzik (MIT, see
//! NOTICE.md); `scripts/export_ear.py` writes the weights. Everything is allocated in `new`.

use crate::fft::{C32, RealFft};

static WEIGHTS: &[u8] = include_bytes!("../assets/ear.bin");
const RATE: f64 = 16000.0;
const HOP: usize = 256;
/// Sound before and after the instant in question. The network was trained on longer pieces, but
/// this is as good, and more after it would mean a later answer.
const BEFORE: usize = 1024;
const AFTER: usize = 256;
/// The end is played backwards for this long, so that the last frames do not fall into silence.
const MIRROR: usize = 512;
const SEGMENT: usize = BEFORE + AFTER + MIRROR;
const FRAMES: usize = SEGMENT / HOP;
/// The frame at the instant in question.
const ASKED: usize = BEFORE / HOP;

const MELS: usize = 128;
const CHANNELS: usize = 12;
/// Bands that make up the pitch, from 46.9 Hz up in equal steps of ln(Hz).
const NOTES: usize = 95;
/// Those between 60 and 1200 Hz.
const SUNG: std::ops::RangeInclusive<usize> = 7..=80;
const LOWEST: f32 = 3.847_484_5;
const STEP: f32 = 0.040_417_31;

/// Rows of a map carry zeros on both sides, so that no convolution has to look where they end.
const PAD: usize = 56;
const ROW: usize = PAD + MELS + PAD;
/// One empty frame on both sides, for the same reason.
const PLANE: usize = ROW * (FRAMES + 2);
/// Bands calculated together: enough to keep the adders busy, few enough to stay in registers.
const BLOCK: usize = 32;

/// Pitch and how sure the network is that somebody sings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Heard {
    pub midi: f32,
    pub confidence: f32,
}

#[inline(always)]
fn add(a: &mut [f32; 8], w: f32, x: &[f32; BLOCK], from: usize) {
    for k in 0..8 {
        a[k] += w * x[from + k];
    }
}

struct Conv {
    inputs: usize,
    outputs: usize,
    /// For each output, one weight per entry of `taps`.
    weights: Vec<f32>,
    bias: Vec<f32>,
    /// Where each weight reads, relative to the output cell in the first plane.
    taps: Vec<isize>,
}
impl Conv {
    fn new(
        w: &mut Reader,
        outputs: usize,
        inputs: usize,
        mels: usize,
        frames: usize,
        dilation: usize,
    ) -> Self {
        let taps = (0..inputs)
            .flat_map(|i| {
                (0..mels).flat_map(move |m| {
                    (0..frames).map(move |f| {
                        (i * PLANE) as isize
                            + (m as isize - (mels / 2) as isize) * dilation as isize
                            + (f as isize - (frames / 2) as isize) * ROW as isize
                    })
                })
            })
            .collect::<Vec<_>>();
        Self {
            inputs,
            outputs,
            weights: w.floats(outputs * taps.len()),
            bias: w.floats(outputs),
            taps,
        }
    }
    /// `out = max(0, conv(x) + skip)` for the given frames and the first `bands` bands (rounded up
    /// to a block).
    #[inline(always)]
    fn run(
        &self,
        x: &[f32],
        out: &mut [f32],
        skip: Option<&[f32]>,
        frames: std::ops::Range<usize>,
        bands: usize,
        relu: bool,
    ) {
        let low = if relu { 0.0 } else { f32::MIN };
        assert!(x.len() >= self.inputs * PLANE && out.len() >= self.outputs * PLANE);
        for (o, weights) in self.weights.chunks_exact(self.taps.len()).enumerate() {
            for f in frames.clone() {
                let row = (f + 1) * ROW + PAD;
                for m in (0..bands).step_by(BLOCK) {
                    // Four values of eight rather than an array of 32, which would stay in memory.
                    let [mut a, mut b, mut c, mut d] = [[self.bias[o]; 8]; 4];
                    for (w, t) in weights.iter().zip(&self.taps) {
                        let at = (row + m).wrapping_add_signed(*t);
                        let x: &[f32; BLOCK] = x[at..at + BLOCK].try_into().expect("a block");
                        add(&mut a, *w, x, 0);
                        add(&mut b, *w, x, 8);
                        add(&mut c, *w, x, 16);
                        add(&mut d, *w, x, 24);
                    }
                    let at = o * PLANE + row + m;
                    if let Some(s) = skip {
                        let s: &[f32; BLOCK] = s[at..at + BLOCK].try_into().expect("a block");
                        add(&mut a, 1.0, s, 0);
                        add(&mut b, 1.0, s, 8);
                        add(&mut c, 1.0, s, 16);
                        add(&mut d, 1.0, s, 24);
                    }
                    for (y, a) in out[at..at + BLOCK].chunks_exact_mut(8).zip([a, b, c, d]) {
                        y.iter_mut().zip(a).for_each(|(y, a)| *y = a.max(low));
                    }
                }
            }
        }
    }
}

/// One window length: its transform and how its bins add up to bands.
struct Scale {
    fft: RealFft,
    window: Vec<f32>,
    /// First bin and number of bins of each band.
    spans: Vec<(usize, usize)>,
    mel: Vec<f32>,
}
impl Scale {
    fn new(w: &mut Reader, size: usize) -> Self {
        let spans: Vec<_> = (0..MELS).map(|_| (w.short(), w.short())).collect();
        let window = (0..size)
            .map(|i| {
                (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / size as f64).cos()) as f32
            })
            .collect();
        Self {
            fft: RealFft::new(size),
            window,
            mel: w.floats(spans.iter().map(|s| s.1).sum()),
            spans,
        }
    }
    fn run(&self, x: &[f32], time: &mut [f32], spec: &mut [C32], plane: &mut [f32]) {
        let n = self.window.len();
        let (time, spec) = (&mut time[..n], &mut spec[..n / 2 + 1]);
        for f in 0..FRAMES {
            // The frame is centred, and outside of the segment there is silence.
            let (skip, first) = ((n / 2).saturating_sub(f * HOP), (f * HOP).saturating_sub(n / 2));
            let used = (n - skip).min(x.len() - first);
            time.fill(0.0);
            for ((t, w), x) in
                time[skip..skip + used].iter_mut().zip(&self.window[skip..]).zip(&x[first..])
            {
                *t = w * x;
            }
            self.fft.forward(time, spec);
            let mut mel = &self.mel[..];
            for ((first, bins), out) in self.spans.iter().zip(&mut plane[(f + 1) * ROW + PAD..]) {
                let (own, rest) = mel.split_at(*bins);
                mel = rest;
                *out = (own
                    .iter()
                    .zip(&spec[*first..])
                    .map(|(w, s)| w * s.norm_sqr().sqrt())
                    .sum::<f32>()
                    + 1e-8)
                    .ln();
            }
        }
    }
}

struct Reader(&'static [u8]);
impl Reader {
    fn take(&mut self, n: usize) -> &'static [u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn short(&mut self) -> usize {
        let b = self.take(2);
        u16::from_le_bytes([b[0], b[1]]) as usize
    }
    fn floats(&mut self, n: usize) -> Vec<f32> {
        self.take(n * 4)
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }
}

struct Net {
    scales: [Scale; 3],
    first: Conv,
    /// Pairs whose input is added to their output.
    pairs: Vec<(Conv, Conv)>,
    narrow: Conv,
    loudest: Conv,
    note: Conv,
    /// The confidence, over time only: 5 to 16 in 3 frames, then 16 to 1.
    sure: (Vec<f32>, Vec<f32>),
    last: (Vec<f32>, f32),
}
impl Net {
    fn new() -> Self {
        let mut r = Reader(WEIGHTS);
        let w = &mut r;
        let c = CHANNELS;
        let scales = [512, 1024, 2048].map(|n| Scale::new(w, n));
        let first = Conv::new(w, c, 3, 3, 3, 1);
        let pairs = [(7, 3, 1), (7, 1, 17), (5, 1, 27), (3, 1, 40), (3, 1, 48), (7, 3, 2)]
            .map(|(m, f, d)| (Conv::new(w, c, c, m, f, d), Conv::new(w, c, c, m, f, d)))
            .into();
        let narrow = Conv::new(w, 4, c, 3, 3, 1);
        let loudest = Conv::new(w, 4, 4, 5, 1, 1);
        let note = Conv::new(w, 1, 4, 1, 1, 1);
        let sure = (w.floats(16 * 5 * 3), w.floats(16));
        let last = (w.floats(16), w.floats(1)[0]);
        assert!(r.0.is_empty(), "ear.bin has another layout");
        Self { scales, first, pairs, narrow, loudest, note, sure, last }
    }
}

struct Work {
    segment: Vec<f32>,
    time: Vec<f32>,
    spec: Vec<C32>,
    maps: [Vec<f32>; 3],
    small: [Vec<f32>; 2],
}

pub(crate) struct Ear {
    net: Net,
    work: Work,
    resampler: Resampler,
    /// The latest sound at 16 kHz, oldest first from `pos`.
    ring: Vec<f32>,
    pos: usize,
    written: u64,
    wide: bool,
}

impl Ear {
    pub fn new(in_rate: f64) -> Self {
        let map = |planes: usize| vec![0.0f32; planes * PLANE];
        Self {
            net: Net::new(),
            work: Work {
                segment: vec![0.0; SEGMENT],
                time: vec![0.0; 2048],
                spec: vec![C32::ZERO; 1025],
                maps: [map(CHANNELS), map(CHANNELS), map(CHANNELS)],
                small: [map(4), map(4)],
            },
            resampler: Resampler::new(in_rate),
            ring: vec![0.0; 2 * (BEFORE + AFTER)],
            pos: 0,
            written: 0,
            wide: wide(),
        }
    }
    pub fn reset(&mut self) {
        self.resampler.reset();
        self.ring.fill(0.0);
        (self.pos, self.written) = (0, 0);
    }
    /// Sound needed after an instant to judge it.
    pub fn latency_ms(&self) -> f64 {
        AFTER as f64 / RATE * 1000.0 + self.resampler.delay_ms()
    }
    pub fn push(&mut self, s: f32) {
        let Self { resampler, ring, pos, written, .. } = self;
        resampler.push(s, |y| {
            ring[*pos] = y;
            *pos = (*pos + 1) % ring.len();
            *written += 1;
        });
    }
    /// The note at `t_ms` since the start. What was not there or is gone already counts as silence.
    pub fn listen(&mut self, t_ms: f64) -> Heard {
        let first = (t_ms / 1000.0 * RATE).round() as i64 - BEFORE as i64;
        let n = self.ring.len() as i64;
        let oldest = (self.written as i64 - n).max(0);
        for (k, s) in self.work.segment[..BEFORE + AFTER].iter_mut().enumerate() {
            let i = first + k as i64;
            *s = if (oldest..self.written as i64).contains(&i) {
                self.ring[((self.pos as i64 + i - self.written as i64).rem_euclid(n)) as usize]
            } else {
                0.0
            };
        }
        self.think()
    }
    fn think(&mut self) -> Heard {
        #[cfg(target_arch = "x86_64")]
        if self.wide {
            // SAFETY: `wide` has asked the processor.
            return unsafe { run_wide(&self.net, &mut self.work) };
        }
        let _ = self.wide;
        run(&self.net, &mut self.work)
    }
}

#[cfg(target_arch = "x86_64")]
fn wide() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}
#[cfg(not(target_arch = "x86_64"))]
fn wide() -> bool {
    false
}
/// The same code, twice as fast on processors that have wider registers.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn run_wide(net: &Net, work: &mut Work) -> Heard {
    run(net, work)
}

#[inline(always)]
fn run(
    net: &Net,
    Work { segment, time, spec, maps: [a, b, c], small: [d, e] }: &mut Work,
) -> Heard {
    let (heard, mirrored) = segment.split_at_mut(BEFORE + AFTER);
    mirrored.iter_mut().zip(heard.iter().rev()).for_each(|(m, x)| *m = *x);
    for (scale, plane) in net.scales.iter().zip([2, 0, 1]) {
        scale.run(segment, time, spec, &mut a[plane * PLANE..(plane + 1) * PLANE]);
    }
    let all = 0..FRAMES;
    let near = ASKED - 2..FRAMES;
    // How loud it is, for the confidence.
    let level: [f32; FRAMES] = std::array::from_fn(|f| {
        (0..3)
            .map(|p| a[p * PLANE + (f + 1) * ROW + PAD..][..MELS].iter().sum::<f32>())
            .sum::<f32>()
            / (3 * MELS) as f32
    });
    net.first.run(a, b, None, all.clone(), MELS, true);
    // The three inputs used the first planes of a map that from here on belongs to the network.
    for (one, two) in &net.pairs {
        one.run(b, c, None, all.clone(), MELS, true);
        two.run(c, a, Some(b), all.clone(), MELS, true);
        std::mem::swap(a, b);
    }
    net.narrow.run(b, d, None, near.clone(), NOTES, true);
    // The blocks reached past the last note.
    for p in 0..4 {
        for f in near.clone() {
            d[p * PLANE + (f + 1) * ROW + PAD..][NOTES..MELS].fill(0.0);
        }
    }
    net.loudest.run(d, e, None, near.clone(), NOTES, false);
    let mut hidden = [0.0f32; 16];
    let (weights, bias) = &net.sure;
    for ((h, w), b) in hidden.iter_mut().zip(weights.chunks_exact(15)).zip(bias) {
        *h = *b;
        for k in 0..3 {
            let f = ASKED - 1 + k;
            for p in 0..4 {
                *h += w[p * 3 + k]
                    * e[p * PLANE + (f + 1) * ROW + PAD..][..NOTES]
                        .iter()
                        .fold(f32::MIN, |x, y| x.max(*y));
            }
            *h += w[12 + k] * level[f];
        }
    }
    let sure =
        net.last.1 + hidden.iter().zip(&net.last.0).map(|(h, w)| h.max(0.0) * w).sum::<f32>();

    net.note.run(d, e, None, ASKED..ASKED + 1, NOTES, false);
    let notes = &e[(ASKED + 1) * ROW + PAD..][..NOTES];
    let top = |r: std::ops::RangeInclusive<usize>| {
        r.max_by(|a, b| notes[*a].total_cmp(&notes[*b])).unwrap_or(38)
    };
    let best = top(SUNG);
    // Something else is clearer than any voice.
    let other = !SUNG.contains(&top(0..=NOTES - 1));
    let (mut sum, mut centre) = (0.0, 0.0);
    for i in best - 1..=best + 1 {
        let p = (notes[i] - notes[best]).exp();
        sum += p;
        centre += p * i as f32;
    }
    let ln_hz = LOWEST + STEP * centre / sum;
    Heard {
        midi: 69.0 + 12.0 * (ln_hz * std::f32::consts::LOG2_E - 440f32.log2()),
        confidence: if other { 0.0 } else { 1.0 / (1.0 + (-sure).exp()) },
    }
}

/// To 16 kHz from any rate.
struct Resampler {
    /// Input samples per output sample.
    step: f64,
    in_rate: f64,
    /// `PHASES` filters after each other, each for a fraction of an input sample.
    fir: Vec<f32>,
    taps: usize,
    hist: Vec<f32>,
    pos: usize,
    /// Input samples until the next output.
    wait: f64,
}
const PHASES: usize = 128;
impl Resampler {
    fn new(in_rate: f64) -> Self {
        // Blackman, 2.4 kHz from full to nothing at 8 kHz, narrower for a telephone's sound.
        let width = (2400.0f64).min(in_rate * 0.1);
        let taps = (5.5 * in_rate / width).ceil() as usize & !1;
        let cutoff = ((RATE.min(in_rate) - width) / 2.0) / in_rate;
        let pi = std::f64::consts::PI;
        let mut fir = Vec::with_capacity(taps * PHASES);
        for p in 0..PHASES {
            let at = fir.len();
            for i in 0..taps {
                // The newest sample is the last. Phase p asks for the instant p/PHASES before the
                // usual one.
                let x = i as f64 - (taps / 2) as f64 + p as f64 / PHASES as f64;
                let sinc = if x.abs() < 1e-9 {
                    2.0 * cutoff
                } else {
                    (2.0 * pi * cutoff * x).sin() / (pi * x)
                };
                let w = (x / (taps / 2) as f64).clamp(-1.0, 1.0) * pi;
                fir.push((sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())) as f32);
            }
            let gain: f32 = fir[at..].iter().sum();
            fir[at..].iter_mut().for_each(|v| *v /= gain);
        }
        let mut r = Self {
            step: in_rate / RATE,
            in_rate,
            fir,
            taps,
            hist: vec![0.0; taps * 2],
            pos: 0,
            wait: 0.0,
        };
        r.reset();
        r
    }
    fn reset(&mut self) {
        self.hist.fill(0.0);
        self.pos = 0;
        // Output sample 0 is input sample 0, once the filter reaches as far past it as before it.
        self.wait = (self.taps - self.taps / 2) as f64;
    }
    fn delay_ms(&self) -> f64 {
        (self.taps / 2) as f64 / self.in_rate * 1000.0
    }
    fn push(&mut self, s: f32, mut out: impl FnMut(f32)) {
        self.hist[self.pos] = s;
        self.hist[self.pos + self.taps] = s;
        self.pos = (self.pos + 1) % self.taps;
        self.wait -= 1.0;
        while self.wait <= 0.0 {
            let phase = ((-self.wait * PHASES as f64).round() as usize).min(PHASES - 1);
            let recent = &self.hist[self.pos..self.pos + self.taps];
            out(crate::pitch::dot(recent, &self.fir[phase * self.taps..][..self.taps]));
            self.wait += self.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn near(got: f32, want: f32, by: f32) {
        assert!((got - want).abs() <= by, "{got} instead of {want}");
    }
    /// Values that the published model gives in onnxruntime for the same sound.
    #[test]
    fn agrees_with_the_published_model() {
        let mut e = Ear::new(16000.0);
        for (i, s) in e.work.segment[..BEFORE + AFTER].iter_mut().enumerate() {
            let t = i as f64 / RATE;
            *s = (0.2 * (TAU * 220.0 * t).sin()
                + 0.1 * (TAU * 440.0 * t + 1.0).sin()
                + 0.05 * (TAU * 3300.0 * t + 2.0).sin()) as f32;
        }
        let heard = e.think();
        let logits = &e.work.small[1][(ASKED + 1) * ROW + PAD..];
        for (at, want) in [(0, -12.726566), (20, -14.136911), (38, -7.68963), (60, -14.648466)] {
            near(logits[at], want, 0.02);
        }
        near(crate::midi_to_hz(heard.midi), 219.473, 0.05);
        assert!(heard.confidence < 0.01, "{}", heard.confidence);
        let narrow = run(&e.net, &mut e.work);
        near(narrow.midi, heard.midi, 0.001);
    }
    /// cargo test --release -p kara-dsp --lib one_look -- --ignored --nocapture
    #[test]
    #[ignore = "measures time"]
    fn time_of_one_look() {
        let mut e = Ear::new(48000.0);
        for wide in [e.wide, false] {
            e.wide = wide;
            let t = std::time::Instant::now();
            (0..500).for_each(|_| {
                std::hint::black_box(e.think());
            });
            println!("wide {wide}: {:.3} ms", t.elapsed().as_secs_f64() * 2.0);
        }
        let t = std::time::Instant::now();
        (0..500).for_each(|_| {
            for (s, p) in e.net.scales.iter().zip([2, 0, 1]) {
                s.run(
                    &e.work.segment,
                    &mut e.work.time,
                    &mut e.work.spec,
                    &mut e.work.maps[0][p * PLANE..(p + 1) * PLANE],
                )
            }
        });
        println!("spectra: {:.3} ms", t.elapsed().as_secs_f64() * 2.0);
    }
    #[test]
    fn resampling_keeps_time_level_and_band() {
        for rate in [8000.0, 16000.0, 44100.0, 48000.0, 96000.0] {
            for (hz, gain) in [(300.0, 1.0f64), (3000.0, 1.0), (9500.0, 0.0)] {
                if hz > rate * 0.4 {
                    continue;
                }
                let (mut r, mut y) = (Resampler::new(rate), vec![]);
                for i in 0..(rate * 0.2) as usize {
                    r.push((TAU * hz * i as f64 / rate).sin() as f32, |v| y.push(v));
                }
                let worst = y
                    .iter()
                    .enumerate()
                    .skip(200)
                    .map(|(i, v)| (*v as f64 - gain * (TAU * hz * i as f64 / RATE).sin()).abs())
                    .fold(0.0, f64::max);
                assert!(worst < 0.02, "{rate} {hz}: {worst}");
                assert!((y.len() as f64 - 0.2 * RATE).abs() < 0.02 * RATE);
            }
        }
    }
}
