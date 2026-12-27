//! Building blocks shared by the effects. Nothing here allocates after construction.

use std::f32::consts::TAU;

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}
pub fn gain_to_db(g: f32) -> f32 {
    20.0 * g.max(1e-6).log10()
}
pub(crate) fn coef(ms: f32, sr: f32) -> f32 {
    1.0 - (-1000.0 / (ms * sr)).exp()
}
/// Recursive filters slow down a lot on denormal numbers, and wasm cannot turn them off.
#[inline]
pub(crate) fn flush(v: &mut f32) {
    if v.abs() < 1e-18 {
        *v = 0.0;
    }
}

/// One-pole smoothing towards a target.
#[derive(Clone, Copy)]
pub struct Smooth {
    pub v: f32,
    a: f32,
}
impl Smooth {
    pub fn new(v: f32, ms: f32, sample_rate: f32) -> Self {
        Self { v, a: coef(ms, sample_rate) }
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.v += (target - self.v) * self.a;
        if (target - self.v).abs() < 1e-6 {
            self.v = target;
        }
        self.v
    }
}

/// Moves linearly, so that it really arrives. Advanced once per chunk, read per sample.
#[derive(Clone, Copy)]
pub(crate) struct Ramp {
    pub v: f32,
    from: f32,
    /// Largest change per sample.
    rate: f32,
}
impl Ramp {
    /// `ms` is the time for a change of 1.
    pub fn new(v: f32, ms: f32, sr: f32) -> Self {
        Self { v, from: v, rate: 1000.0 / (ms * sr) }
    }
    pub fn step(&mut self, target: f32, n: usize) {
        self.from = self.v;
        let most = self.rate * n as f32;
        self.v += (target - self.v).clamp(-most, most);
    }
    #[inline]
    pub fn at(&self, i: usize, n: usize) -> f32 {
        self.from + (self.v - self.from) * (i + 1) as f32 / n as f32
    }
    /// Zero now and throughout this chunk.
    pub fn off(&self) -> bool {
        self.v == 0.0 && self.from == 0.0
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Coef {
    b: [f32; 3],
    a: [f32; 2],
}
impl Coef {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self { b: b.map(|v| v / a[0]), a: [a[1] / a[0], a[2] / a[0]] }
    }
    fn angle(hz: f32, q: f32, sr: f32) -> (f32, f32) {
        let (s, c) = (TAU * hz.min(sr * 0.45) / sr).sin_cos();
        (c, s / (2.0 * q))
    }
    pub fn high_pass(hz: f32, q: f32, sr: f32) -> Self {
        let (c, al) = Self::angle(hz, q, sr);
        Self::new([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al])
    }
    pub fn low_pass(hz: f32, q: f32, sr: f32) -> Self {
        let (c, al) = Self::angle(hz, q, sr);
        Self::new([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al])
    }
    pub fn peak(hz: f32, q: f32, db: f32, sr: f32) -> Self {
        let (c, al) = Self::angle(hz, q, sr);
        let g = db_to_gain(db / 2.0);
        Self::new([1.0 + al * g, -2.0 * c, 1.0 - al * g], [1.0 + al / g, -2.0 * c, 1.0 - al / g])
    }
    pub fn shelf(high: bool, hz: f32, db: f32, sr: f32) -> Self {
        let (c, al) = Self::angle(hz, std::f32::consts::FRAC_1_SQRT_2, sr);
        let g = db_to_gain(db / 2.0);
        let (s, c) = (2.0 * g.sqrt() * al, if high { -c } else { c });
        // The high shelf is the low shelf mirrored in frequency.
        let m = if high { -1.0 } else { 1.0 };
        Self::new(
            [
                g * ((g + 1.0) - (g - 1.0) * c + s),
                m * 2.0 * g * ((g - 1.0) - (g + 1.0) * c),
                g * ((g + 1.0) - (g - 1.0) * c - s),
            ],
            [
                (g + 1.0) + (g - 1.0) * c + s,
                m * -2.0 * ((g - 1.0) + (g + 1.0) * c),
                (g + 1.0) + (g - 1.0) * c - s,
            ],
        )
    }
}

#[derive(Clone)]
pub(crate) struct Biquad {
    pub c: Coef,
    z: [f32; 2],
}
impl Biquad {
    pub fn new(c: Coef) -> Self {
        Self { c, z: [0.0; 2] }
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.c.b[0] * x + self.z[0];
        self.z[0] = self.c.b[1] * x - self.c.a[0] * y + self.z[1];
        self.z[1] = self.c.b[2] * x - self.c.a[1] * y;
        y
    }
    /// Once per chunk.
    pub fn flush(&mut self) {
        self.z.iter_mut().for_each(flush);
    }
    pub fn reset(&mut self) {
        self.z = [0.0; 2];
    }
}

/// Circular buffer whose length can shrink and grow within its capacity.
pub(crate) struct Delay {
    buf: Box<[f32]>,
    len: usize,
    pos: usize,
}
impl Delay {
    pub fn new(capacity: usize) -> Self {
        let n = capacity.max(2);
        Self { buf: vec![0.0; n].into(), len: n, pos: 0 }
    }
    /// Also clears it.
    pub fn set_len(&mut self, len: usize) {
        self.len = len.clamp(1, self.buf.len());
        self.pos = 0;
        self.buf[..self.len].fill(0.0);
    }
    pub fn len(&self) -> usize {
        self.len
    }
    /// The oldest sample, `len` back.
    #[inline]
    pub fn read(&self) -> f32 {
        self.buf[self.pos]
    }
    /// `ahead` samples newer than the oldest, interpolated.
    #[inline]
    pub fn tap(&self, ahead: f32) -> f32 {
        let i = ahead as usize;
        let f = ahead - i as f32;
        let mut p = self.pos + i;
        if p >= self.len {
            p -= self.len;
        }
        let q = if p + 1 == self.len { 0 } else { p + 1 };
        self.buf[p] + (self.buf[q] - self.buf[p]) * f
    }
    #[inline]
    pub fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos += 1;
        if self.pos == self.len {
            self.pos = 0;
        }
    }
    #[inline]
    pub fn allpass(&mut self, x: f32, g: f32) -> f32 {
        let d = self.read();
        let v = x - g * d;
        self.write(v);
        d + g * v
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::f32::consts::TAU;
    pub const SR: f32 = 48_000.0;
    pub fn sine(n: usize, hz: f32, a: f32) -> Vec<f32> {
        (0..n)
            .map(|i| a * (std::f64::consts::TAU * hz as f64 * i as f64 / SR as f64).sin() as f32)
            .collect()
    }
    pub fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }
    pub fn noise(n: usize, a: f32) -> Vec<f32> {
        let mut s = 0x2545_F491u32;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                a * (s as f32 / u32::MAX as f32 * 2.0 - 1.0)
            })
            .collect()
    }
    /// Amplitude of one frequency.
    pub fn level(x: &[f32], hz: f32) -> f32 {
        let (mut s, mut c, mut w) = (0.0f64, 0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate() {
            let h = 0.5 - 0.5 * (TAU as f64 * (i as f64 + 0.5) / x.len() as f64).cos();
            let p = std::f64::consts::TAU * hz as f64 * i as f64 / SR as f64;
            s += h * *v as f64 * p.sin();
            c += h * *v as f64 * p.cos();
            w += h;
        }
        (2.0 * s.hypot(c) / w) as f32
    }
}
