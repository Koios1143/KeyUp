//! Round-trip measurement: a few chirps out of the speaker, matched-filtered in the microphone.

use crate::render::Tap;
use crate::shared::Shared;
use crate::{Error, QUANTUM, Result, SAMPLE_RATE};
use realfft::RealFftPlanner;
use realfft::num_complex::Complex32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Calibration {
    /// Speaker to microphone through the engine, including air and all buffers.
    pub round_trip_ms: f32,
    /// 0–1. Below 0.5 the value should not be used.
    pub confidence: f32,
}

const CHIRP_S: f32 = 0.12;
const REPEATS: usize = 5;
/// Uneven spacing, so an echo or hum cannot line up with every chirp.
const STARTS_S: [f32; REPEATS] = [0.10, 0.62, 1.21, 1.73, 2.31];
const MAX_LAG_S: f32 = 0.5;

fn chirp() -> Vec<f32> {
    let n = (CHIRP_S * SAMPLE_RATE as f32) as usize;
    // 400 Hz to 7 kHz: small speakers and voice microphones both cover it.
    let (f0, k) = (400.0f64, (7000.0f64 / 400.0).ln());
    let t = CHIRP_S as f64;
    (0..n)
        .map(|i| {
            let x = i as f64 / n as f64;
            let phase = std::f64::consts::TAU * f0 * t / k * ((k * x).exp() - 1.0);
            let edge = (x.min(1.0 - x) / 0.1).min(1.0);
            (phase.sin() * (0.5 - 0.5 * (std::f64::consts::PI * edge).cos())) as f32
        })
        .collect()
}

/// The signal to play. Ends with enough silence for the slowest supported device.
pub fn test_signal(level_db: f32) -> Vec<f32> {
    let c = chirp();
    let g = 10f32.powf(level_db.clamp(-80.0, -3.0) / 20.0);
    let mut out =
        vec![0.0; ((STARTS_S[REPEATS - 1] + CHIRP_S + MAX_LAG_S) * SAMPLE_RATE as f32) as usize];
    for s in STARTS_S {
        let at = (s * SAMPLE_RATE as f32) as usize;
        out[at..at + c.len()].iter_mut().zip(&c).for_each(|(o, x)| *o = x * g);
    }
    out
}

/// Finds the delay between `test_signal` and a recording that started at the same instant.
pub fn measure(recorded: &[f32]) -> Result<Calibration> {
    let c = chirp();
    let max_lag = (MAX_LAG_S * SAMPLE_RATE as f32) as usize;
    let size = (c.len() * 2 + max_lag).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let err = |e: realfft::FftError| Error::Calibration(e.to_string());
    let mut buf = c.clone();
    buf.resize(size, 0.0);
    let mut reference = fwd.make_output_vec();
    fwd.process(&mut buf, &mut reference).map_err(err)?;

    // Envelope of the normalised correlation, per repeat.
    let mut runs: Vec<Vec<f32>> = vec![];
    for s in STARTS_S {
        let at = (s * SAMPLE_RATE as f32) as usize;
        let Some(x) = recorded
            .get(at..(at + max_lag + c.len()).min(recorded.len()))
            .filter(|x| x.len() > c.len())
        else {
            return Err(Error::Calibration("recording too short".into()));
        };
        let mut buf = x.to_vec();
        buf.resize(size, 0.0);
        let mut spec = fwd.make_output_vec();
        fwd.process(&mut buf, &mut spec).map_err(err)?;
        for (a, b) in spec.iter_mut().zip(&reference) {
            // Partial whitening sharpens the peak in a room that colours the sound.
            let p = *a * b.conj();
            *a = p / (a.norm() + 1e-9).sqrt();
        }
        let hilbert: Vec<Complex32> = spec.iter().map(|z| Complex32::new(z.im, -z.re)).collect();
        let run = |mut z: Vec<Complex32>| {
            let last = z.len() - 1;
            (z[0].im, z[last].im) = (0.0, 0.0);
            let mut t = inv.make_output_vec();
            inv.process(&mut z, &mut t).map(|_| t).map_err(err)
        };
        let (re, im) = (run(spec)?, run(hilbert)?);
        let mut e: Vec<f32> = re.iter().zip(&im).take(max_lag).map(|(a, b)| a.hypot(*b)).collect();
        let norm = (e.iter().map(|v| v * v).sum::<f32>() / e.len() as f32).sqrt().max(1e-12);
        e.iter_mut().for_each(|v| *v /= norm);
        runs.push(e);
    }
    let sum: Vec<f32> = (0..max_lag).map(|i| runs.iter().map(|r| r[i]).sum()).collect();
    let (best, peak) =
        sum.iter().enumerate().fold((0, 0.0), |m, (i, v)| if *v > m.1 { (i, *v) } else { m });
    // The direct sound comes first; a wall may be louder but never earlier.
    let window = SAMPLE_RATE as usize / 100;
    let first = (best.saturating_sub(window)..best)
        .find(|&i| sum[i] > peak * 0.6 && (i == 0 || sum[i] >= sum[i - 1]) && sum[i] >= sum[i + 1])
        .unwrap_or(best);
    let guard = SAMPLE_RATE as usize / 50;
    let rival = sum
        .iter()
        .enumerate()
        .filter(|(i, _)| i.abs_diff(best) > guard)
        .map(|(_, v)| *v)
        .fold(0.0, f32::max);
    // Every chirp has to agree, which rejects a slamming door or a dropout.
    let agree = runs
        .iter()
        .filter(|r| {
            let (i, _) =
                r.iter().enumerate().fold((0, 0.0), |m, (i, v)| if *v > m.1 { (i, *v) } else { m });
            i.abs_diff(best) <= SAMPLE_RATE as usize / 500
        })
        .count() as f32
        / REPEATS as f32;
    let clear = ((peak / rival.max(1e-6) - 1.15) / 1.35).clamp(0.0, 1.0);
    // Parabolic interpolation between samples.
    let frac = if first > 0 && first + 1 < max_lag {
        let (a, b, c) = (sum[first - 1], sum[first], sum[first + 1]);
        let d = a - 2.0 * b + c;
        if d.abs() > 1e-9 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 }
    } else {
        0.0
    };
    Ok(Calibration {
        round_trip_ms: (first as f32 + frac) * 1000.0 / SAMPLE_RATE as f32,
        confidence: clear * agree,
    })
}

/// Collects what one microphone hears from the first frame of the test signal on.
pub(crate) struct Listening {
    key: u32,
    total: usize,
    heard: Vec<f32>,
    started: bool,
    trips: (f64, u32),
}
impl Listening {
    pub fn new(key: u32, total: usize) -> Self {
        Self { key, total, heard: Vec::with_capacity(total), started: false, trips: (0.0, 0) }
    }
    /// True when complete.
    pub fn push(&mut self, tap: &Tap) -> bool {
        self.started |= tap.test_frames > 0;
        if self.started && self.heard.len() < self.total {
            let place = tap.keys.iter().position(|k| *k == self.key);
            self.heard.extend_from_slice(place.map_or(&[0.0; QUANTUM], |p| &tap.mics[p]));
            if let Some(p) = place {
                self.trips = (self.trips.0 + tap.trips[p] as f64, self.trips.1 + 1);
            }
        }
        self.heard.len() >= self.total
    }
    /// A phone's own delay is known and changes, so only the playback side of the measurement is
    /// kept, together with what the microphones on this machine add.
    pub fn result(&self, shared: &Shared, external: bool) -> Result<Calibration> {
        let mut c = measure(&self.heard)?;
        if external {
            if self.trips.1 == 0 {
                return Err(Error::Calibration("the phone sent no sound".into()));
            }
            let own = (self.trips.0 / self.trips.1 as f64) as f32 - shared.playback_ms();
            c.round_trip_ms = (c.round_trip_ms - own).max(0.0) + shared.mic_latency_ms.get();
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(n: usize, a: f32) -> impl Iterator<Item = f32> {
        let mut x = 88172645463325252u64;
        (0..n).map(move |_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 40) as f32 / 8388608.0 - 1.0) * a
        })
    }
    fn room(delay: usize, gain: f32, noise_level: f32) -> Vec<f32> {
        let x = test_signal(-12.0);
        let mut y = vec![0.0; x.len()];
        // Direct sound, a stronger early reflection and a decaying tail.
        for (d, g) in [(0, 1.0), (190, -1.2), (610, 0.6), (1900, 0.4), (4100, 0.25)] {
            for i in delay + d..x.len() {
                y[i] += x[i - delay - d] * g * gain;
            }
        }
        y.iter_mut().zip(noise(x.len(), noise_level)).for_each(|(a, n)| *a += n);
        y
    }
    #[test]
    fn finds_known_delays() {
        for d in [0usize, 137, 1234, 4800, 20011] {
            let c = measure(&room(d, 0.1, 0.0005)).unwrap();
            assert!((c.round_trip_ms - d as f32 / 48.0).abs() < 0.1, "{d}: {c:?}");
            assert!(c.confidence > 0.7, "{c:?}");
        }
    }
    #[test]
    fn survives_noise_and_reports_failure() {
        // Chirps 10 dB below the noise.
        let c = measure(&room(2400, 0.02, 0.02)).unwrap();
        assert!((c.round_trip_ms - 50.0).abs() < 0.3, "{c:?}");
        assert!(c.confidence > 0.5, "{c:?}");
        let c = measure(&room(2400, 0.0, 0.05)).unwrap();
        assert!(c.confidence < 0.2, "only noise: {c:?}");
        assert!(measure(&[0.0; 100]).is_err());
        assert!(measure(&vec![0.0; test_signal(-12.0).len()]).unwrap().confidence < 0.2);
    }
}
