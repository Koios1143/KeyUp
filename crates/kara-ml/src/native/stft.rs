//! `torch.stft(center=True, pad_mode="reflect")` and its inverse.

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::Arc;

pub struct Stft {
    n: usize,
    hop: usize,
    window: Vec<f32>,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
}

impl Stft {
    pub fn new(n: usize, hop: usize) -> Self {
        let mut p = RealFftPlanner::new();
        let window = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
            .collect();
        Self { n, hop, window, fwd: p.plan_fft_forward(n), inv: p.plan_fft_inverse(n) }
    }
    #[cfg(test)]
    fn bins(&self) -> usize {
        self.n / 2 + 1
    }
    pub fn frames(&self, len: usize) -> usize {
        len / self.hop + 1
    }

    /// Calls `put(bin, frame, value)`. `x` must be longer than half a window.
    pub fn forward(&self, x: &[f32], mut put: impl FnMut(usize, usize, Complex32)) {
        let half = self.n / 2;
        let at = |i: isize| {
            let l = x.len() as isize;
            let i = if i < 0 {
                -i
            } else if i >= l {
                2 * (l - 1) - i
            } else {
                i
            };
            x[i.clamp(0, l - 1) as usize]
        };
        let mut time = self.fwd.make_input_vec();
        let mut freq = self.fwd.make_output_vec();
        for t in 0..self.frames(x.len()) {
            let start = (t * self.hop) as isize - half as isize;
            for (i, v) in time.iter_mut().enumerate() {
                *v = at(start + i as isize) * self.window[i]
            }
            // Lengths come from the plan itself, so this cannot fail.
            let _ = self.fwd.process(&mut time, &mut freq);
            for (k, v) in freq.iter().enumerate() {
                put(k, t, *v)
            }
        }
    }

    pub fn inverse(&self, len: usize, get: impl Fn(usize, usize) -> Complex32) -> Vec<f32> {
        let half = self.n / 2;
        let frames = self.frames(len);
        let mut out = vec![0.0f32; (frames - 1) * self.hop + self.n];
        let mut norm = vec![0.0f32; out.len()];
        let mut freq = self.inv.make_input_vec();
        let mut time = self.inv.make_output_vec();
        let last = freq.len() - 1;
        for t in 0..frames {
            for (k, v) in freq.iter_mut().enumerate() {
                *v = get(k, t)
            }
            freq[0].im = 0.0;
            freq[last].im = 0.0;
            let _ = self.inv.process(&mut freq, &mut time);
            let s = t * self.hop;
            for i in 0..self.n {
                out[s + i] += time[i] * self.window[i] / self.n as f32;
                norm[s + i] += self.window[i] * self.window[i];
            }
        }
        (0..len)
            .map(|i| {
                let j = i + half;
                if j < out.len() && norm[j] > 1e-8 { out[j] / norm[j] } else { 0.0 }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_is_exact() {
        let x: Vec<f32> = (0..44_100)
            .map(|i| (i as f32 * 0.05).sin() * 0.5 + (i as f32 * 0.31).cos() * 0.2)
            .collect();
        let s = Stft::new(2048, 441);
        let mut spec = vec![Complex32::default(); s.bins() * s.frames(x.len())];
        let f = s.frames(x.len());
        assert_eq!(f, 101);
        s.forward(&x, |k, t, v| spec[k * f + t] = v);
        let y = s.inverse(x.len(), |k, t| spec[k * f + t]);
        let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(err < 1e-4, "{err}");
    }
    #[test]
    fn tone_lands_in_its_bin() {
        let x: Vec<f32> =
            (0..8192).map(|i| (std::f32::consts::TAU * 100.0 * i as f32 / 2048.0).sin()).collect();
        let s = Stft::new(2048, 441);
        let mut best = (0.0, 0);
        s.forward(&x, |k, t, v| {
            if t == 8 && v.norm() > best.0 {
                best = (v.norm(), k)
            }
        });
        assert_eq!(best.1, 100);
        assert!((best.0 - 512.0).abs() < 1.0, "{}", best.0);
    }
}
