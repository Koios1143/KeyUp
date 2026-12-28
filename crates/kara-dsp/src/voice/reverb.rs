//! Plate, room and hall: feedback delay network. Spring: dispersive delay loops.

use super::prim::*;
use kara_core::ReverbKind;

struct Shape {
    /// RT60 below the damping frequency.
    seconds: f32,
    pre_ms: f32,
    /// Size of the delay lines relative to the plate.
    size: f32,
    damp_hz: f32,
    low_cut: f32,
    diffusion: [f32; 2],
    level: f32,
}
fn shape(k: ReverbKind) -> Shape {
    match k {
        ReverbKind::Plate => Shape {
            seconds: 1.9,
            pre_ms: 22.0,
            size: 1.0,
            damp_hz: 6100.0,
            low_cut: 220.0,
            diffusion: [0.72, 0.6],
            level: 1.0,
        },
        ReverbKind::Room => Shape {
            seconds: 0.5,
            pre_ms: 5.0,
            size: 0.37,
            damp_hz: 5200.0,
            low_cut: 160.0,
            diffusion: [0.6, 0.5],
            level: 1.25,
        },
        ReverbKind::Hall => Shape {
            seconds: 2.8,
            pre_ms: 38.0,
            size: 1.55,
            damp_hz: 4000.0,
            low_cut: 180.0,
            diffusion: [0.75, 0.65],
            level: 1.3,
        },
        ReverbKind::Spring => Shape {
            seconds: 1.7,
            pre_ms: 0.0,
            size: 1.0,
            damp_hz: 4300.0,
            low_cut: 170.0,
            diffusion: [0.0; 2],
            level: 0.5,
        },
    }
}

const LINES: usize = 8;
const LENGTHS: [f32; LINES] = [1399.0, 1657.0, 1931.0, 2203.0, 2477.0, 2741.0, 3079.0, 3391.0];
const DIFFUSERS: [f32; 4] = [241.0, 337.0, 523.0, 719.0];
const LARGEST: f32 = 1.55;
const STAGES: usize = 22;

struct Spring {
    line: Delay,
    /// Stretched all-passes: low tones arrive before high ones, which makes the "boing".
    chirp: Box<[[f32; 8]; STAGES]>,
    at: usize,
    step: usize,
    gain: f32,
}
impl Spring {
    fn new(ms: f32, sr: f32) -> Self {
        Self {
            line: Delay::new((ms * sr / 1000.0) as usize),
            chirp: Box::new([[0.0; 8]; STAGES]),
            at: 0,
            step: ((sr / 9000.0).round() as usize).clamp(1, 8),
            gain: 0.0,
        }
    }
    fn clear(&mut self, seconds: f32, sr: f32) {
        self.line.set_len(usize::MAX);
        self.chirp.iter_mut().for_each(|c| *c = [0.0; 8]);
        let stages = STAGES as f32 * self.step as f32 * (1.0 - Self::A) / (1.0 + Self::A);
        self.gain = 10f32.powf(-3.0 * (self.line.len() as f32 + stages) / sr / seconds);
    }
    const A: f32 = 0.6;
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let mut s = self.line.read();
        for c in self.chirp.iter_mut() {
            let d = c[self.at];
            let v = s - Self::A * d;
            c[self.at] = v;
            s = d + Self::A * v;
        }
        self.at = if self.at + 1 == self.step { 0 } else { self.at + 1 };
        self.line.write(x + s * self.gain + 1e-20);
        s
    }
}

struct Tank {
    sr: f32,
    kind: ReverbKind,
    pre: Delay,
    hp: Biquad,
    lp: Biquad,
    diffuse: [Delay; 4],
    amount: [f32; 2],
    lines: [Delay; LINES],
    gain: [f32; LINES],
    damp: [f32; LINES],
    damp_coef: f32,
    phase: f32,
    level: f32,
    springs: [Spring; 2],
    /// Samples since the last audible input, and when the tail is over.
    since: usize,
    tail: usize,
}
impl Tank {
    fn new(sr: f32) -> Self {
        let k = sr / 48_000.0;
        let mut t = Self {
            sr,
            kind: ReverbKind::Plate,
            pre: Delay::new((0.040 * sr) as usize),
            hp: Biquad::new(Coef::high_pass(200.0, 0.707, sr)),
            lp: Biquad::new(Coef::low_pass(4300.0, 0.9, sr)),
            diffuse: DIFFUSERS.map(|l| Delay::new((l * k * LARGEST) as usize + 2)),
            amount: [0.0; 2],
            lines: LENGTHS.map(|l| Delay::new((l * k * LARGEST) as usize + 2)),
            gain: [0.0; LINES],
            damp: [0.0; LINES],
            damp_coef: 1.0,
            phase: 0.0,
            level: 1.0,
            springs: [Spring::new(33.0, sr), Spring::new(41.0, sr)],
            since: usize::MAX,
            tail: 0,
        };
        t.configure(ReverbKind::Plate);
        t
    }
    /// Also silences it.
    fn configure(&mut self, kind: ReverbKind) {
        let s = shape(kind);
        let k = self.sr / 48_000.0;
        self.kind = kind;
        self.pre.set_len((s.pre_ms * self.sr / 1000.0) as usize);
        self.hp = Biquad::new(Coef::high_pass(s.low_cut, 0.707, self.sr));
        self.lp.reset();
        for (d, l) in self.diffuse.iter_mut().zip(DIFFUSERS) {
            d.set_len((l * k * s.size) as usize);
        }
        for ((l, len), g) in self.lines.iter_mut().zip(LENGTHS).zip(&mut self.gain) {
            l.set_len((len * k * s.size) as usize);
            *g = 10f32.powf(-3.0 * l.len() as f32 / self.sr / s.seconds);
        }
        self.springs.iter_mut().for_each(|x| x.clear(s.seconds, self.sr));
        self.damp = [0.0; LINES];
        self.damp_coef = 1.0 - (-std::f32::consts::TAU * s.damp_hz / self.sr).exp();
        self.amount = s.diffusion;
        self.level = s.level;
        self.since = usize::MAX;
        self.tail = (s.seconds * 2.0 * self.sr) as usize;
    }
    fn idle(&self) -> bool {
        self.since > self.tail
    }
    fn process(&mut self, x: &[f32], gain: impl Fn(usize) -> f32, l: &mut [f32], r: &mut [f32]) {
        if x.iter().any(|s| s.abs() > 1e-5) {
            self.since = 0;
        } else if self.idle() {
            return;
        }
        self.since = self.since.saturating_add(x.len());
        for (i, x) in x.iter().enumerate() {
            let y = if self.kind == ReverbKind::Spring {
                let s = self.lp.tick(self.hp.tick(*x));
                let [a, b] = &mut self.springs;
                let (a, b) = (a.tick(s), b.tick(s));
                (0.9 * a + 0.45 * b, 0.9 * b + 0.45 * a)
            } else {
                self.network(*x)
            };
            let g = gain(i) * self.level;
            l[i] += y.0 * g;
            r[i] += y.1 * g;
        }
        self.hp.flush();
        self.lp.flush();
    }
    #[inline]
    fn network(&mut self, x: f32) -> (f32, f32) {
        let d = self.pre.read();
        self.pre.write(x);
        let mut s = self.hp.tick(d) + 1e-20;
        for (k, a) in self.diffuse.iter_mut().enumerate() {
            s = a.allpass(s, self.amount[k / 2]);
        }
        self.phase += 0.7 / self.sr;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let mut y = [0.0f32; LINES];
        for (i, y) in y.iter_mut().enumerate() {
            // Slowly varying two of the lines breaks up metallic ringing.
            let t = if i < 2 {
                let p = (self.phase + i as f32 * 0.25) % 1.0;
                self.lines[i].tap(6.0 * (1.0 - (2.0 * p - 1.0).abs()))
            } else {
                self.lines[i].read()
            };
            self.damp[i] += (t - self.damp[i]) * self.damp_coef;
            *y = self.damp[i] * self.gain[i];
        }
        let m = y.iter().sum::<f32>() * (2.0 / LINES as f32);
        for (i, l) in self.lines.iter_mut().enumerate() {
            l.write(y[i] - m + s * if i % 2 == 0 { 0.35 } else { -0.35 } + 1e-20);
        }
        (y[0] - y[2] + y[4] - y[6], y[1] - y[3] + y[5] - y[7])
    }
}

/// Switching the kind starts the new one while the old tail fades.
pub(crate) struct Reverb {
    tanks: [Tank; 2],
    now: usize,
    fade: f32,
}
impl Reverb {
    pub fn new(sr: f32) -> Self {
        Self { tanks: [Tank::new(sr), Tank::new(sr)], now: 0, fade: 0.0 }
    }
    pub fn clear(&mut self) {
        let k = self.tanks[self.now].kind;
        self.tanks[self.now].configure(k);
        self.fade = 0.0;
    }
    pub fn idle(&self) -> bool {
        self.fade == 0.0 && self.tanks[self.now].idle()
    }
    /// Adds `gain` × the wet signal of `x` to the outputs.
    pub fn process(
        &mut self,
        x: &[f32],
        kind: ReverbKind,
        gain: &Ramp,
        l: &mut [f32],
        r: &mut [f32],
    ) {
        let n = x.len();
        if self.tanks[self.now].kind != kind && self.fade == 0.0 {
            if !self.tanks[self.now].idle() {
                self.fade = 1.0;
                self.now ^= 1;
            }
            self.tanks[self.now].configure(kind);
        }
        self.tanks[self.now].process(x, |i| gain.at(i, n), l, r);
        if self.fade > 0.0 {
            let old = &mut self.tanks[self.now ^ 1];
            let (from, step) = (self.fade, 1.0 / (0.25 * old.sr));
            old.process(
                &[0.0; 64][..n.min(64)],
                |i| gain.at(i, n) * (from - step * i as f32).max(0.0),
                l,
                r,
            );
            self.fade = (from - step * n as f32).max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::prim::testing::*;
    use super::*;
    const KINDS: [ReverbKind; 4] =
        [ReverbKind::Plate, ReverbKind::Room, ReverbKind::Hall, ReverbKind::Spring];
    fn wet(kind: ReverbKind, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut v = Reverb::new(SR);
        let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        let g = Ramp::new(1.0, 1.0, SR);
        for (i, c) in x.chunks(32).enumerate() {
            let a = i * 32;
            v.process(c, kind, &g, &mut l[a..a + c.len()], &mut r[a..a + c.len()]);
        }
        (l, r)
    }
    #[test]
    fn decay_times() {
        for k in KINDS {
            let seconds = shape(k).seconds;
            // Burst of noise around 700 Hz, where damping does not matter yet.
            let mut bp = [
                Biquad::new(Coef::high_pass(500.0, 1.0, SR)),
                Biquad::new(Coef::low_pass(1000.0, 1.0, SR)),
            ];
            let mut x = vec![0.0; (SR * (0.4 + seconds)) as usize];
            for (x, n) in x.iter_mut().zip(noise(9600, 0.5)) {
                let low = bp[0].tick(n);
                *x = bp[1].tick(low);
            }
            let (l, r) = wet(k, &x);
            let db = |t: f32| {
                let a = ((0.3 + t) * SR) as usize;
                let w = (0.08 * SR) as usize;
                gain_to_db((rms(&l[a..a + w]).powi(2) + rms(&r[a..a + w]).powi(2)).sqrt())
            };
            // T30, scaled to 60 dB.
            let points: Vec<(f32, f32)> =
                (0..20).map(|i| i as f32 / 20.0 * seconds * 0.6).map(|t| (t, db(t))).collect();
            let (mt, md) = (
                points.iter().map(|p| p.0).sum::<f32>() / 20.0,
                points.iter().map(|p| p.1).sum::<f32>() / 20.0,
            );
            let slope = points.iter().map(|p| (p.0 - mt) * (p.1 - md)).sum::<f32>()
                / points.iter().map(|p| (p.0 - mt).powi(2)).sum::<f32>();
            let rt = -60.0 / slope;
            println!("{k:?}: RT60 {rt:.2} s, designed {seconds}");
            assert!((rt / seconds - 1.0).abs() < 0.2, "{k:?}: {rt} s instead of {seconds}");
        }
    }
    #[test]
    fn loudness_and_width() {
        for k in KINDS {
            let x = noise(96000, 0.2);
            let (l, r) = wet(k, &x);
            let level = gain_to_db(
                ((rms(&l[48000..]).powi(2) + rms(&r[48000..]).powi(2)) / 2.0).sqrt() / rms(&x),
            );
            println!("{k:?}: {level:.1} dB");
            assert!(
                (-8.0..-2.0).contains(&level),
                "{k:?}: full send should be a little below the dry voice, {level} dB"
            );
            let corr = l.iter().zip(&r).map(|(a, b)| a * b).sum::<f32>()
                / (rms(&l) * rms(&r) * l.len() as f32);
            assert!(
                corr.abs() < if k == ReverbKind::Spring { 0.85 } else { 0.3 },
                "{k:?}: correlation {corr}"
            );
        }
        let mut click = vec![0.0; 48000];
        click[0] = 1.0;
        assert!(
            wet(ReverbKind::Hall, &click).0[..1800].iter().all(|s| s.abs() < 1e-9),
            "pre-delay"
        );
    }
    #[test]
    fn switching_kinds_does_not_click() {
        let mut v = Reverb::new(SR);
        let g = Ramp::new(1.0, 1.0, SR);
        let x = sine(48000 * 3, 300.0, 0.3);
        let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        for (i, c) in x.chunks(32).enumerate() {
            let a = i * 32;
            v.process(c, KINDS[(a / 20000) % 4], &g, &mut l[a..a + 32], &mut r[a..a + 32]);
        }
        let step = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(step < 0.06, "{step}");
    }
}
