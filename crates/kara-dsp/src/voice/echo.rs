use super::prim::*;

/// Stereo echo. Repeats alternate towards left and right and get darker, like a tape machine.
pub(crate) struct Echo {
    sr: f32,
    l: Box<[f32]>,
    r: Box<[f32]>,
    pos: usize,
    delay: usize,
    /// Delay being faded out, and how much of it is left.
    old: Option<(usize, f32)>,
    low: [f32; 4],
    cut: [f32; 2],
    coef: (f32, f32),
    feedback: f32,
    /// Samples since anything audible was written.
    quiet: usize,
}
impl Echo {
    const MAX_MS: f32 = 800.0;
    pub fn new(sr: f32) -> Self {
        let n = (Self::MAX_MS * sr / 1000.0) as usize + 64;
        Self {
            sr,
            l: vec![0.0; n].into(),
            r: vec![0.0; n].into(),
            pos: 0,
            delay: 0,
            old: None,
            low: [0.0; 4],
            cut: [0.0; 2],
            coef: (
                coef(1000.0 / (std::f32::consts::TAU * 5000.0), sr),
                coef(1000.0 / (std::f32::consts::TAU * 150.0), sr),
            ),
            feedback: 0.0,
            quiet: usize::MAX,
        }
    }
    pub fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        (self.low, self.cut, self.old, self.delay, self.quiet) =
            ([0.0; 4], [0.0; 2], None, 0, usize::MAX);
    }
    pub fn idle(&self) -> bool {
        self.quiet > self.l.len()
    }
    /// Adds `gain` × repeats to the outputs.
    pub fn process(
        &mut self,
        x: &[f32],
        ms: f32,
        feedback: f32,
        gain: &Ramp,
        out: (&mut [f32], &mut [f32]),
    ) {
        let cap = self.l.len();
        let want = ((ms.clamp(1.0, Self::MAX_MS) * self.sr / 1000.0).round() as usize).max(x.len());
        if self.delay == 0 {
            self.delay = want;
        } else if want != self.delay && self.old.is_none() {
            self.old = Some((self.delay, 1.0));
            self.delay = want;
        }
        let fade = 1000.0 / (60.0 * self.sr);
        let back = |pos: usize, d: usize| if pos >= d { pos - d } else { pos + cap - d };
        let mut loudest = 0.0f32;
        for (i, x) in x.iter().enumerate() {
            let p = back(self.pos, self.delay);
            let mut t = [self.l[p], self.r[p]];
            if let Some((d, left)) = &mut self.old {
                let p = back(self.pos, *d);
                t[0] += (self.l[p] - t[0]) * *left;
                t[1] += (self.r[p] - t[1]) * *left;
                *left -= fade;
                if *left <= 0.0 {
                    self.old = None;
                }
            }
            for (c, t) in t.iter_mut().enumerate() {
                let (a, b) =
                    (self.low[c * 2] + (*t - self.low[c * 2]) * self.coef.0, self.low[c * 2 + 1]);
                self.low[c * 2] = a;
                self.low[c * 2 + 1] = b + (a - b) * self.coef.0;
                self.cut[c] += (self.low[c * 2 + 1] - self.cut[c]) * self.coef.1;
                *t = self.low[c * 2 + 1] - self.cut[c];
            }
            self.feedback += (feedback - self.feedback) * 0.001;
            self.l[self.pos] = x + t[1] * self.feedback;
            self.r[self.pos] = t[0] * self.feedback;
            loudest = loudest.max(x.abs()).max(t[0].abs()).max(t[1].abs());
            self.pos = if self.pos + 1 == cap { 0 } else { self.pos + 1 };
            let g = gain.at(i, out.0.len());
            out.0[i] += g * (0.9 * t[0] + 0.45 * t[1]);
            out.1[i] += g * (0.45 * t[0] + 0.9 * t[1]);
        }
        self.low.iter_mut().chain(&mut self.cut).for_each(flush);
        self.quiet = if loudest > 1e-6 { 0 } else { self.quiet.saturating_add(x.len()) };
    }
}

#[cfg(test)]
mod tests {
    use super::super::prim::testing::*;
    use super::*;
    fn run(e: &mut Echo, x: &[f32], ms: f32, fb: f32) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        for (i, c) in x.chunks(32).enumerate() {
            let a = i * 32;
            e.process(
                c,
                ms,
                fb,
                &Ramp::new(1.0, 1.0, SR),
                (&mut l[a..a + c.len()], &mut r[a..a + c.len()]),
            );
        }
        (l, r)
    }
    #[test]
    fn repeats_arrive_on_time_and_decay() {
        for ms in [40.0, 230.0, 800.0] {
            let mut x = vec![0.0; (ms * 48.0) as usize * 5 + 2000];
            // A click of 1 kHz, which passes the repeat filters.
            x[..240].copy_from_slice(&sine(240, 1000.0, 0.5));
            let mut e = Echo::new(SR);
            e.feedback = 0.5;
            let (l, r) = run(&mut e, &x, ms, 0.5);
            let d = (ms * 48.0) as usize;
            let mut peaks = vec![];
            for k in 1..4 {
                let w = &(if k % 2 == 1 { &l } else { &r })[k * d - 200..k * d + 600];
                let total: f32 = w.iter().map(|v| v * v).sum();
                let centre = w.iter().enumerate().map(|(i, v)| i as f32 * v * v).sum::<f32>()
                    / total
                    - 200.0;
                assert!(
                    (centre - 120.0).abs() < 12.0 * k as f32 + 20.0,
                    "{ms} ms, repeat {k} off by {} samples",
                    centre - 120.0
                );
                peaks.push(total.sqrt());
            }
            assert!(l[..d - 10].iter().all(|v| *v == 0.0), "nothing before the first repeat");
            for p in peaks.windows(2) {
                assert!((0.35..0.52).contains(&(p[1] / p[0])), "feedback {}", p[1] / p[0]);
            }
        }
    }
    #[test]
    fn changing_the_time_is_smooth_and_the_highest_feedback_stable() {
        let mut e = Echo::new(SR);
        let x = sine(48000, 300.0, 0.3);
        let (a, _) = run(&mut e, &x, 200.0, 0.85);
        let (b, _) = run(&mut e, &x, 330.0, 0.85);
        let step = a[24000..]
            .iter()
            .chain(&b)
            .copied()
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        // The steepest slope of a sine at the level feedback can build up to.
        assert!(step < 0.3 / (1.0 - 0.85) * 0.0393, "{step}");
        run(&mut e, &noise(48000 * 10, 0.5), 60.0, 0.85);
        let (l, _) = run(&mut e, &noise(4800, 0.5), 60.0, 0.85);
        assert!(l.iter().all(|v| v.abs() < 5.0));
        run(&mut e, &vec![0.0; 48000 * 12], 60.0, 0.85);
        assert!(e.idle());
    }
}
