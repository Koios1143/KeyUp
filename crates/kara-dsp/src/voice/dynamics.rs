//! Clean-up and levelling of a single voice, and the limiter for the final mix.

use super::prim::*;

/// High-pass and gate, de-esser, compressor. No delay.
pub(crate) struct Strip {
    sr: f32,
    hp: [Biquad; 2],
    env: f32,
    rise: f32,
    fall: f32,
    gate: Smooth,
    open: bool,
    hold: u32,
    comp_db: f32,
    comp: (f32, f32),
    amount: Ramp,
    /// Listens to sibilants; `ess_shelf` turns them down.
    ess: Biquad,
    ess_shelf: Biquad,
    ess_env: (f32, f32),
    ess_cut: f32,
    ess_coef: (f32, f32, f32),
}
impl Strip {
    const OPEN: f32 = 0.0045; // -47 dBFS
    const CLOSE: f32 = 0.0022; // -53 dBFS
    const KNEE: f32 = 8.0;
    const SHELF: f32 = 4200.0;
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            // Fourth-order Butterworth at 85 Hz: stage rumble and handling noise.
            hp: [0.541, 1.307].map(|q| Biquad::new(Coef::high_pass(85.0, q, sr))),
            env: 0.0,
            rise: coef(0.09, sr),
            fall: coef(20.0, sr),
            gate: Smooth::new(0.0, 8.0, sr),
            open: false,
            hold: 0,
            comp_db: 0.0,
            comp: (coef(4.0, sr), coef(140.0, sr)),
            amount: Ramp::new(0.0, 60.0, sr),
            ess: Biquad::new(Coef::high_pass(5500.0, 0.707, sr)),
            ess_shelf: Biquad::new(Coef::shelf(true, Self::SHELF, 0.0, sr)),
            ess_env: (0.0, 0.0),
            ess_cut: 0.0,
            ess_coef: (coef(3.0, sr), coef(0.7, sr), coef(35.0, sr)),
        }
    }
    /// `compressor` and `deesser` are 0–1.
    pub fn process(&mut self, buf: &mut [f32], compressor: f32, deesser: f32) {
        let n = buf.len();
        self.amount.step(compressor, n);
        let compress = !self.amount.off();
        let hiss = deesser > 0.0 || self.ess_cut > 0.0;
        if hiss {
            self.ess_shelf.c = Coef::shelf(true, Self::SHELF, -self.ess_cut, self.sr);
        }
        for (i, x) in buf.iter_mut().enumerate() {
            let mut s = *x;
            for h in &mut self.hp {
                s = h.tick(s);
            }
            let a = s.abs();
            self.env += (a - self.env) * if a > self.env { self.rise } else { self.fall };
            if self.env > Self::OPEN {
                (self.open, self.hold) = (true, (self.sr / 4.0) as u32);
            } else if self.env < Self::CLOSE {
                self.hold = self.hold.saturating_sub(1);
                self.open &= self.hold > 0;
            }
            // Closes to -18 dB, not to silence: a hard gate chews word endings.
            let mut y = s * self.gate.next(if self.open { 1.0 } else { 0.125 });

            if hiss {
                let high = self.ess.tick(y);
                let (k, attack, release) = self.ess_coef;
                self.ess_env.0 += (high * high - self.ess_env.0) * k;
                self.ess_env.1 += (y * y - self.ess_env.1) * k;
                // Vowels keep this band 25 dB below the rest; in an "s" it is nearly everything.
                let want = if self.ess_env.0 > 1e-6 {
                    let ratio = 10.0 * (self.ess_env.0 / self.ess_env.1.max(1e-12)).log10();
                    deesser * (1.4 * (ratio + 10.0)).clamp(0.0, 14.0)
                } else {
                    0.0
                };
                self.ess_cut +=
                    (want - self.ess_cut) * if want > self.ess_cut { attack } else { release };
                y = self.ess_shelf.tick(y);
            }

            if compress {
                // At 0.5: -20 dB, about 3:1, +4 dB.
                let amount = self.amount.at(i, n);
                let threshold = -14.0 - 12.0 * amount;
                let slope = (amount * 4.0 / 3.0).min(0.85);
                let makeup = 8.0 * amount;
                let over = gain_to_db(self.env) - threshold;
                let want = if over <= -Self::KNEE / 2.0 {
                    0.0
                } else if over < Self::KNEE / 2.0 {
                    slope * (over + Self::KNEE / 2.0).powi(2) / (2.0 * Self::KNEE)
                } else {
                    slope * over
                };
                self.comp_db += (want - self.comp_db)
                    * if want > self.comp_db { self.comp.0 } else { self.comp.1 };
                y *= db_to_gain(makeup - self.comp_db);
            }
            *x = y;
        }
        self.hp.iter_mut().for_each(Biquad::flush);
        self.ess.flush();
        self.ess_shelf.flush();
        if self.ess_cut < 1e-3 {
            self.ess_cut = 0.0;
        }
        for v in [&mut self.env, &mut self.ess_env.0, &mut self.ess_env.1, &mut self.comp_db] {
            flush(v);
        }
    }
}

const LOOK: usize = 48; // 1 ms at 48 kHz
/// Look-ahead peak limiter for interleaved stereo. Output never exceeds the ceiling; adds
/// [`Limiter::LATENCY`] samples.
pub struct Limiter {
    ceiling: f32,
    release: f32,
    delay: [[f32; 2]; LOOK],
    want: [f32; LOOK],
    held: [f32; LOOK],
    sum: f64,
    pos: usize,
    gain: f32,
}
impl Limiter {
    pub const LATENCY: usize = LOOK;
    pub fn new(sample_rate: f32) -> Self {
        Self {
            ceiling: db_to_gain(-0.3),
            release: coef(80.0, sample_rate),
            delay: [[0.0; 2]; LOOK],
            want: [1.0; LOOK],
            held: [1.0; LOOK],
            sum: LOOK as f64,
            pos: 0,
            gain: 1.0,
        }
    }
    pub fn process(&mut self, buf: &mut [f32]) {
        for f in buf.chunks_exact_mut(2) {
            let mut x = [f[0], f[1]];
            // A single NaN would otherwise stay in the recursion forever.
            for v in &mut x {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
            let peak = x[0].abs().max(x[1].abs());
            self.want[self.pos] = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
            let least = if self.gain >= 1.0 && self.want[self.pos] >= 1.0 {
                1.0
            } else {
                self.want.iter().fold(1.0f32, |a, b| a.min(*b))
            };
            self.gain = least.min(self.gain + (1.0 - self.gain) * self.release);
            if self.gain > 0.99999 && least >= 1.0 {
                self.gain = 1.0;
            }
            self.sum += (self.gain - self.held[self.pos]) as f64;
            self.held[self.pos] = self.gain;
            let g = (self.sum / LOOK as f64) as f32;
            let old = std::mem::replace(&mut self.delay[self.pos], x);
            self.pos = (self.pos + 1) % LOOK;
            f[0] = (old[0] * g).clamp(-self.ceiling, self.ceiling);
            f[1] = (old[1] * g).clamp(-self.ceiling, self.ceiling);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::prim::testing::*;
    use super::*;
    #[test]
    fn limiter_holds_the_ceiling_without_distorting() {
        let mut l = Limiter::new(SR);
        let mut b: Vec<f32> = sine(48000, 220.0, 2.5).iter().flat_map(|s| [*s, -*s]).collect();
        b[40000] = f32::NAN;
        let mut quiet: Vec<f32> = sine(4800, 220.0, 0.5).iter().flat_map(|s| [*s, *s]).collect();
        let orig = quiet.clone();
        l.process(&mut quiet);
        assert!(
            quiet[2 * LOOK..].iter().zip(&orig).all(|(a, b)| (a - b).abs() < 1e-6),
            "transparent below the ceiling"
        );
        l.process(&mut b);
        assert!(b.iter().all(|s| s.abs() <= l.ceiling));
        // A limited sine stays close to a sine: compare RMS with peak.
        let tail: Vec<f32> = b[60000..90000].iter().step_by(2).copied().collect();
        let peak = tail.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!((rms(&tail) / peak - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
    }
    fn change(x: &[f32], comp: f32, ess: f32) -> f32 {
        let mut b = x.to_vec();
        let mut s = Strip::new(SR);
        b.chunks_mut(32).for_each(|c| s.process(c, comp, ess));
        gain_to_db(rms(&b[b.len() / 2..])) - gain_to_db(rms(&x[x.len() / 2..]))
    }
    #[test]
    fn strip_gates_noise_and_levels_voice() {
        let run = |a: f32, hz: f32, c| change(&sine(48000, hz, a), c, 0.0);
        assert!(run(0.0008, 300.0, 0.5) < -10.0, "noise floor");
        assert!(run(0.3, 40.0, 0.0) < -15.0, "rumble");
        assert!(run(0.3, 300.0, 0.0).abs() < 0.1, "no compression at 0");
        let spread = |c| run(0.03, 300.0, c) - run(0.7, 300.0, c);
        assert!(
            spread(0.5) > 8.0 && spread(1.0) > spread(0.5) + 4.0 && spread(0.2) < spread(0.5),
            "{} {} {}",
            spread(0.2),
            spread(0.5),
            spread(1.0)
        );
    }
    #[test]
    fn deesser_reduces_s_and_leaves_vowels() {
        let mut hp = Biquad::new(Coef::high_pass(5500.0, 1.0, SR));
        let s: Vec<f32> = noise(48000, 0.3).iter().map(|v| hp.tick(*v)).collect();
        let cut = change(&s, 0.0, 1.0);
        assert!((-14.0..-7.0).contains(&cut), "{cut} dB");
        assert!(change(&s, 0.0, 0.3) > cut + 4.0, "amount matters");
        let vowel: Vec<f32> = (1..30)
            .map(|h| sine(48000, 200.0 * h as f32, 0.3 / (h * h) as f32))
            .reduce(|a, b| a.iter().zip(b).map(|(x, y)| x + y).collect())
            .unwrap();
        assert!(change(&vowel, 0.0, 1.0).abs() < 0.2);
    }
}
