//! Safe wrapper around the vendored signalsmith-stretch (MIT).

use std::ffi::{c_float, c_int};

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}
unsafe extern "C" {
    fn kara_stretch_new(channels: c_int, block: c_int, interval: c_int) -> *mut Raw;
    fn kara_stretch_free(s: *mut Raw);
    fn kara_stretch_reset(s: *mut Raw);
    fn kara_stretch_input_latency(s: *const Raw) -> c_int;
    fn kara_stretch_output_latency(s: *const Raw) -> c_int;
    fn kara_stretch_set_pitch(
        s: *mut Raw,
        factor: c_float,
        tonality_limit: c_float,
        keep_formants: c_int,
    );
    fn kara_stretch_seek(s: *mut Raw, input: *const c_float, frames: c_int, rate: f64);
    fn kara_stretch_process(
        s: *mut Raw,
        input: *const c_float,
        in_frames: c_int,
        out: *mut c_float,
        out_frames: c_int,
    );
}

pub struct Stretch {
    raw: *mut Raw,
    channels: usize,
    history: usize,
}
// SAFETY: the C++ object has no thread affinity and is only reachable through `&mut self`.
unsafe impl Send for Stretch {}

impl Stretch {
    pub fn new(channels: usize, sample_rate: f32) -> Self {
        let (block, interval) = ((sample_rate * 0.12) as usize, (sample_rate * 0.03) as usize);
        // SAFETY: plain constructor; a null result (out of memory) is checked.
        let raw = unsafe { kara_stretch_new(channels as c_int, block as c_int, interval as c_int) };
        assert!(!raw.is_null(), "out of memory");
        Self { raw, channels, history: block + interval }
    }
    pub fn input_latency(&self) -> usize {
        // SAFETY: `raw` is valid until drop; same for all calls below.
        unsafe { kara_stretch_input_latency(self.raw) as usize }
    }
    pub fn output_latency(&self) -> usize {
        unsafe { kara_stretch_output_latency(self.raw) as usize }
    }
    /// Frames of past input `seek` wants.
    pub fn history(&self) -> usize {
        self.history
    }
    /// Transpose without changing duration. `keep_formants` stops voices from sounding like a
    /// different-sized singer. Above ~8 kHz content is shifted linearly, which keeps cymbals clean.
    pub fn set_pitch(&mut self, semitones: f32, keep_formants: bool, sample_rate: f32) {
        let f = 2f32.powf(semitones / 12.0);
        unsafe { kara_stretch_set_pitch(self.raw, f, 8000.0 / sample_rate, keep_formants as c_int) }
    }
    pub fn seek(&mut self, history: &[f32], rate: f64) {
        assert_eq!(history.len() % self.channels, 0);
        // SAFETY: the slice holds exactly `len / channels` interleaved frames.
        unsafe {
            kara_stretch_reset(self.raw);
            kara_stretch_seek(
                self.raw,
                history.as_ptr(),
                (history.len() / self.channels) as c_int,
                rate,
            )
        }
    }
    /// Consumes all of `input` and fills all of `out` (interleaved); their ratio is the speed.
    pub fn process(&mut self, input: &[f32], out: &mut [f32]) {
        assert!(
            input.len().is_multiple_of(self.channels) && out.len().is_multiple_of(self.channels)
        );
        // SAFETY: lengths are passed in whole frames of `channels` samples.
        unsafe {
            kara_stretch_process(
                self.raw,
                input.as_ptr(),
                (input.len() / self.channels) as c_int,
                out.as_mut_ptr(),
                (out.len() / self.channels) as c_int,
            )
        }
    }
}
impl Drop for Stretch {
    fn drop(&mut self) {
        unsafe { kara_stretch_free(self.raw) }
    }
}
