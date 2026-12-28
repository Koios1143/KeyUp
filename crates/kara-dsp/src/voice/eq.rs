use super::prim::*;

/// Bass shelf 200 Hz, mid bell 1.8 kHz, treble shelf 6 kHz.
pub(crate) struct Eq {
    sr: f32,
    db: [f32; 3],
    bands: [Biquad; 3],
}
impl Eq {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            db: [0.0; 3],
            bands: std::array::from_fn(|i| Biquad::new(Self::design(i, 0.0, sr))),
        }
    }
    fn design(i: usize, db: f32, sr: f32) -> Coef {
        match i {
            0 => Coef::shelf(false, 200.0, db, sr),
            1 => Coef::peak(1800.0, 0.7, db, sr),
            _ => Coef::shelf(true, 6000.0, db, sr),
        }
    }
    /// Moves at most 200 dB per second towards the targets.
    pub fn process(&mut self, buf: &mut [f32], target: [f32; 3]) {
        let most = 200.0 * buf.len() as f32 / self.sr;
        for (i, b) in self.bands.iter_mut().enumerate() {
            if self.db[i] != target[i] {
                self.db[i] += (target[i] - self.db[i]).clamp(-most, most);
                b.c = Self::design(i, self.db[i], self.sr);
            }
            if self.db[i] == 0.0 {
                b.reset();
                continue;
            }
            buf.iter_mut().for_each(|x| *x = b.tick(*x));
            b.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::prim::testing::*;
    use super::*;
    #[test]
    fn bands_do_what_they_say() {
        let response = |target: [f32; 3], hz: f32| {
            let mut e = Eq::new(SR);
            let mut b = sine(48000, hz, 0.1);
            b.chunks_mut(32).for_each(|c| e.process(c, target));
            gain_to_db(level(&b[24000..], hz) / 0.1)
        };
        for db in [-12.0, -4.0, 6.0, 12.0] {
            for (t, at, away) in [
                ([db, 0.0, 0.0], 50.0, 3000.0),
                ([0.0, db, 0.0], 1800.0, 80.0),
                ([0.0, 0.0, db], 15000.0, 600.0),
            ] {
                assert!((response(t, at) - db).abs() < 0.6, "{t:?} at {at}: {}", response(t, at));
                assert!(response(t, away).abs() < 0.6, "{t:?} at {away}: {}", response(t, away));
            }
        }
        assert!(response([0.0; 3], 1000.0).abs() < 1e-3);
    }
}
