//! Small allocation-free power-of-two real FFT. Kept in-house so the wasm build stays small.

use std::ops::{Add, AddAssign, Mul, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct C32 {
    pub re: f32,
    pub im: f32,
}
impl C32 {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    pub fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }
    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }
    pub fn norm_sqr(self) -> f32 {
        self.re * self.re + self.im * self.im
    }
    pub fn scale(self, k: f32) -> Self {
        Self::new(self.re * k, self.im * k)
    }
}
impl Add for C32 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
}
impl AddAssign for C32 {
    fn add_assign(&mut self, o: Self) {
        self.re += o.re;
        self.im += o.im;
    }
}
impl Sub for C32 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
}
impl Mul for C32 {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}

pub(crate) struct RealFft {
    half: usize,
    bitrev: Vec<u32>,
    /// exp(-2πi k / half), k < half/2
    tw: Vec<C32>,
    /// exp(-2πi k / n), k <= half/2
    split: Vec<C32>,
}

impl RealFft {
    /// `n` must be a power of two, at least 4.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 4, "FFT size must be a power of two");
        let half = n / 2;
        let bits = half.trailing_zeros();
        let unit = |k: usize, m: usize| {
            let a = -2.0 * std::f64::consts::PI * k as f64 / m as f64;
            C32::new(a.cos() as f32, a.sin() as f32)
        };
        Self {
            half,
            bitrev: (0..half as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
            tw: (0..half / 2).map(|k| unit(k, half)).collect(),
            split: (0..=half / 2).map(|k| unit(k, n)).collect(),
        }
    }
    pub fn len(&self) -> usize {
        self.half * 2
    }
    pub fn bins(&self) -> usize {
        self.half + 1
    }

    fn complex(&self, z: &mut [C32]) {
        let h = self.half;
        for i in 0..h {
            let j = self.bitrev[i] as usize;
            if i < j {
                z.swap(i, j);
            }
        }
        for pair in z.chunks_exact_mut(2) {
            let (a, b) = (pair[0], pair[1]);
            pair[0] = a + b;
            pair[1] = a - b;
        }
        let mut size = 4;
        while size <= h {
            let step = h / size;
            for chunk in z.chunks_exact_mut(size) {
                let (lo, hi) = chunk.split_at_mut(size / 2);
                for ((a, b), w) in
                    lo.iter_mut().zip(hi.iter_mut()).zip(self.tw.iter().step_by(step))
                {
                    let t = *b * *w;
                    *b = *a - t;
                    *a += t;
                }
            }
            size *= 2;
        }
    }

    /// Unnormalised forward transform. `input.len() == n`, `out.len() == n/2 + 1`.
    pub fn forward(&self, input: &[f32], out: &mut [C32]) {
        let h = self.half;
        debug_assert!(input.len() == 2 * h && out.len() == h + 1);
        for (z, x) in out.iter_mut().zip(input.chunks_exact(2)) {
            *z = C32::new(x[0], x[1]);
        }
        self.complex(&mut out[..h]);
        let dc = out[0];
        out[0] = C32::new(dc.re + dc.im, 0.0);
        out[h] = C32::new(dc.re - dc.im, 0.0);
        for k in 1..=h / 2 {
            let (a, b) = (out[k], out[h - k].conj());
            let even = (a + b).scale(0.5);
            let d = (a - b).scale(0.5);
            let odd = C32::new(d.im, -d.re) * self.split[k];
            out[k] = even + odd;
            out[h - k] = (even - odd).conj();
        }
    }

    /// Normalised inverse; destroys `spec`.
    pub fn inverse(&self, spec: &mut [C32], out: &mut [f32]) {
        let h = self.half;
        debug_assert!(out.len() == 2 * h && spec.len() == h + 1);
        let (first, last) = (spec[0].re, spec[h].re);
        // Everything is conjugated so the forward kernel can be reused.
        spec[0] = C32::new(0.5 * (first + last), -0.5 * (first - last));
        for k in 1..=h / 2 {
            let (a, b) = (spec[k], spec[h - k].conj());
            let even = (a + b).scale(0.5);
            let odd = (a - b).scale(0.5) * self.split[k].conj();
            let i_odd = C32::new(-odd.im, odd.re);
            spec[k] = (even + i_odd).conj();
            spec[h - k] = even - i_odd;
        }
        self.complex(&mut spec[..h]);
        let k = 1.0 / h as f32;
        for (o, z) in out.chunks_exact_mut(2).zip(spec.iter()) {
            o[0] = z.re * k;
            o[1] = -z.im * k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_naive_dft_and_inverts() {
        for n in [4usize, 8, 64, 256] {
            let x: Vec<f32> =
                (0..n).map(|i| ((i * i * 7 + 3 * i) % 17) as f32 / 8.0 - 1.0).collect();
            let fft = RealFft::new(n);
            assert_eq!(fft.len(), n);
            let mut s = vec![C32::ZERO; fft.bins()];
            fft.forward(&x, &mut s);
            for (k, bin) in s.iter().enumerate() {
                let (mut re, mut im) = (0.0f64, 0.0f64);
                for (i, v) in x.iter().enumerate() {
                    let a = -2.0 * std::f64::consts::PI * (i * k) as f64 / n as f64;
                    re += *v as f64 * a.cos();
                    im += *v as f64 * a.sin();
                }
                assert!(
                    (bin.re as f64 - re).abs() < 1e-3 && (bin.im as f64 - im).abs() < 1e-3,
                    "n={n} k={k}"
                );
            }
            let mut y = vec![0.0; n];
            fft.inverse(&mut s, &mut y);
            assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-5));
        }
    }
}
