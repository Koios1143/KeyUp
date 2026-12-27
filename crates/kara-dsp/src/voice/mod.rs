//! Vocal effects for one microphone, the same code natively and in the browser.
//!
//! ```text
//! in → feedback protection → high-pass, gate, de-esser, compressor → EQ ─┬─ tune / voice change ─┬─ dry ──────────→ out
//!                                                  └─ harmony ─────────────┼─ echo ─┐
//!                                                                          └────────┴ reverb →
//! ```
//! [`VoiceChain::new`] and [`VoiceGuide::new`] allocate; everything else is safe to call from an
//! audio callback. The dry path has no delay unless tune or voice change is on.

mod dynamics;
mod echo;
mod eq;
mod feedback;
mod guide;
mod prim;
mod reverb;
mod shift;

pub use dynamics::Limiter;
pub use feedback::{FeedbackGuard, GuardState};
pub use guide::VoiceGuide;
pub use prim::{Smooth, db_to_gain, gain_to_db};

use dynamics::Strip;
use echo::Echo;
use eq::Eq;
use kara_core::{HarmonyKind, VoiceFx};
use prim::Ramp;
use reverb::Reverb;
use shift::{LATENCY_MS, Pitch, Resynth, Tracker, Tune};
use std::sync::Arc;

/// Delay of the dry voice while tune or voice change is on.
pub const REPLACE_LATENCY_MS: f32 = LATENCY_MS;
/// Parameters move once per chunk.
const CHUNK: usize = 32;

/// Tune and voice change replace the singer's own sound. They cannot work when the singer is heard
/// directly through the interface; echo, reverb and harmony can.
pub fn replaces_voice(fx: &VoiceFx) -> bool {
    fx.tune > 0.0 || fx.voice_shift != 0.0 || fx.voice_formant != 0.0
}
fn has_harmony(fx: &VoiceFx) -> bool {
    fx.harmony != HarmonyKind::Off && fx.harmony_level > 0.0
}
fn neutral(fx: &VoiceFx) -> bool {
    !replaces_voice(fx)
        && !has_harmony(fx)
        && [fx.reverb, fx.echo, fx.bass_db, fx.mid_db, fx.treble_db, fx.compressor, fx.deesser]
            .iter()
            .all(|v| *v == 0.0)
}

struct Harmony {
    voice: Resynth,
    interval: f32,
    lfo: f32,
}

pub struct VoiceChain {
    sr: f32,
    fx: VoiceFx,
    wet_only: bool,
    aligned: bool,
    guide: Option<Arc<VoiceGuide>>,
    key: f32,
    /// Song time of the next input sample, if the song is running.
    song_ms: Option<f64>,
    rate: f32,

    guard: FeedbackGuard,
    strip: Strip,
    eq: Eq,
    tracker: Tracker,
    /// Samples since tracking started; the first results are not usable yet.
    warm: usize,
    main: Resynth,
    tune: Tune,
    harmonies: [Harmony; 2],
    harmony_tune: Tune,
    kind: HarmonyKind,
    breath: f32,
    semitones: Smooth,
    formant: Smooth,
    echo: Echo,
    reverb: Reverb,

    strip_mix: Ramp,
    dry: Ramp,
    shifted: Ramp,
    harmony_gain: Ramp,
    echo_gain: Ramp,
    reverb_gain: Ramp,
}

impl VoiceChain {
    /// Any rate from 16 kHz to 192 kHz.
    pub fn new(sample_rate: f32) -> Self {
        let sr =
            if sample_rate.is_finite() { sample_rate.clamp(16_000.0, 192_000.0) } else { 48_000.0 };
        let per_chunk = sr / CHUNK as f32;
        Self {
            sr,
            fx: kara_core::FxPreset::Off.fx(),
            wet_only: false,
            aligned: false,
            guide: None,
            key: 0.0,
            song_ms: None,
            rate: 1.0,
            guard: FeedbackGuard::new(sr),
            strip: Strip::new(sr),
            eq: Eq::new(sr),
            tracker: Tracker::new(sr),
            warm: 0,
            main: Resynth::new(),
            tune: Tune { correction: 0.0, target: None },
            harmonies: [0.0, 0.5].map(|lfo| Harmony { voice: Resynth::new(), interval: 0.0, lfo }),
            harmony_tune: Tune { correction: 0.0, target: None },
            kind: HarmonyKind::Off,
            breath: 0.0,
            semitones: Smooth::new(0.0, 25.0, per_chunk),
            formant: Smooth::new(0.0, 25.0, per_chunk),
            echo: Echo::new(sr),
            reverb: Reverb::new(sr),
            strip_mix: Ramp::new(0.0, 20.0, sr),
            dry: Ramp::new(1.0, 20.0, sr),
            shifted: Ramp::new(0.0, 30.0, sr),
            harmony_gain: Ramp::new(0.0, 40.0, sr),
            echo_gain: Ramp::new(0.0, 60.0, sr),
            reverb_gain: Ramp::new(0.0, 60.0, sr),
        }
    }
    /// Takes effect at once and without clicks. Values out of range are limited.
    pub fn set_fx(&mut self, fx: &VoiceFx) {
        self.fx = fx.clone().clamped();
    }
    pub fn fx(&self) -> &VoiceFx {
        &self.fx
    }
    /// For singers who hear themselves directly: only echo, reverb and harmony come out, and tune
    /// and voice change are ignored.
    pub fn set_wet_only(&mut self, on: bool) {
        self.wet_only = on;
    }
    /// For recording: always delays by [`Self::max_latency_samples`], so that nothing moves in time
    /// when tune is switched on. Call before the first `process`.
    pub fn set_aligned(&mut self, on: bool) {
        self.aligned = on;
    }
    /// Protection against howling, for voices that come out of loudspeakers. Off at first.
    pub fn set_feedback_guard(&mut self, on: bool) {
        self.guard.set_on(on);
    }
    pub fn feedback(&self) -> GuardState {
        self.guard.state()
    }
    /// With several microphones on one audio thread, number them so that their analyses do not
    /// fall into the same block.
    pub fn stagger(&mut self, k: usize, of: usize) {
        self.guard.stagger(k, of);
    }
    /// Returns the previous one so that it can be freed outside the audio callback.
    pub fn set_guide(&mut self, guide: Option<Arc<VoiceGuide>>) -> Option<Arc<VoiceGuide>> {
        std::mem::replace(&mut self.guide, guide)
    }
    /// Semitones by which the playback is transposed.
    pub fn set_key(&mut self, key: f32) {
        self.key = if key.is_finite() { key.clamp(-24.0, 24.0) } else { 0.0 };
    }
    /// Song time the singer was hearing when the next input sample was sung, and playback speed.
    /// `None` while paused. Runs on by itself; call it at least after every jump.
    pub fn set_position(&mut self, song_ms: Option<f64>, rate: f32) {
        self.song_ms = song_ms.filter(|p| p.is_finite());
        self.rate = if rate.is_finite() { rate.clamp(0.25, 4.0) } else { 1.0 };
    }
    /// Delay of the dry voice with the present settings.
    pub fn latency_samples(&self) -> usize {
        if self.aligned || (!self.wet_only && replaces_voice(&self.fx)) {
            self.tracker.latency
        } else {
            0
        }
    }
    pub fn max_latency_samples(&self) -> usize {
        self.tracker.latency
    }

    /// Overwrites `left` and `right`. All three must have the same length; any length is fine.
    pub fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        let n = input.len().min(left.len()).min(right.len());
        for a in (0..n).step_by(CHUNK) {
            let b = (a + CHUNK).min(n);
            self.chunk(&input[a..b], &mut left[a..b], &mut right[a..b]);
        }
    }

    fn chunk(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        let n = input.len();
        let (mut x, mut v) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
        for (x, i) in x.iter_mut().zip(input) {
            *x = if i.is_finite() { i.clamp(-4.0, 4.0) } else { 0.0 };
        }
        self.guard.process(&mut x[..n]);
        let (x, v) = (&x[..n], &mut v[..n]);
        v.copy_from_slice(x);
        if let Some(p) = &mut self.song_ms {
            *p += n as f64 * self.rate as f64 * 1000.0 / self.sr as f64;
        }

        let off = neutral(&self.fx);
        self.strip_mix.step(if off { 0.0 } else { 1.0 }, n);
        self.dry.step(if self.wet_only { 0.0 } else { 1.0 }, n);
        self.echo_gain.step(self.fx.echo, n);
        self.reverb_gain.step(self.fx.reverb, n);
        if !self.strip_mix.off() {
            self.strip.process(v, self.fx.compressor, self.fx.deesser);
            self.eq.process(v, [self.fx.bass_db, self.fx.mid_db, self.fx.treble_db]);
            if self.strip_mix.v < 1.0 || self.strip_mix.at(0, n) < 1.0 {
                for (i, (v, x)) in v.iter_mut().zip(x).enumerate() {
                    *v = x + (*v - x) * self.strip_mix.at(i, n);
                }
            }
        }

        let mut voice = [0.0f32; CHUNK];
        let voice = &mut voice[..n];
        voice.copy_from_slice(v);
        let mut side = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
        let harmony = self.resynth(x, v, voice, &mut side);

        // From here on `voice` is what the singer sounds like and `side` the harmonies.
        for i in 0..n {
            let d = voice[i] * self.dry.at(i, n);
            (left[i], right[i]) = (d, d);
        }
        let mut send = [0.0f32; CHUNK];
        send[..n].copy_from_slice(voice);
        if harmony {
            for i in 0..n {
                left[i] += side.0[i];
                right[i] += side.1[i];
                send[i] += 0.5 * (side.0[i] + side.1[i]);
            }
        }
        let mut wet = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
        if !self.echo_gain.off() {
            let synced = if self.fx.echo_sync {
                self.guide.as_ref().and_then(|g| g.echo_ms(self.rate))
            } else {
                None
            };
            self.echo.process(
                &send[..n],
                synced.unwrap_or(self.fx.echo_ms),
                self.fx.echo_feedback,
                &self.echo_gain,
                (&mut wet.0[..n], &mut wet.1[..n]),
            );
            for i in 0..n {
                left[i] += wet.0[i];
                right[i] += wet.1[i];
                // Dry repeats in front of a wet voice sound detached.
                send[i] += 0.3 * (wet.0[i] + wet.1[i]);
            }
        } else if !self.echo.idle() {
            self.echo.clear();
        }
        if !self.reverb_gain.off() {
            self.reverb.process(&send[..n], self.fx.reverb_kind, &self.reverb_gain, left, right);
        } else if !self.reverb.idle() {
            self.reverb.clear();
        }
    }

    /// Replaces `voice` if tune or voice change is on and adds harmonies to `side`; true if any.
    fn resynth(
        &mut self,
        x: &[f32],
        v: &[f32],
        voice: &mut [f32],
        side: &mut ([f32; CHUNK], [f32; CHUNK]),
    ) -> bool {
        let n = x.len();
        let replace = !self.wet_only && replaces_voice(&self.fx);
        let sing = has_harmony(&self.fx);
        let track = replace || sing || !self.shifted.off() || !self.harmony_gain.off();
        if !track && !self.aligned {
            if self.warm > 0 {
                self.warm = 0;
                (self.tune.correction, self.harmony_tune.correction) = (0.0, 0.0);
            }
            return false;
        }
        if track && self.warm == 0 {
            self.tracker.restart();
            self.main.reset();
            self.harmonies.iter_mut().for_each(|h| h.voice.reset());
        }
        self.tracker.push(x, v, track);
        if self.aligned {
            voice.iter_mut().enumerate().for_each(|(i, o)| *o = self.tracker.delayed(i, n));
        }
        if !track {
            self.warm = 0;
            return false;
        }
        self.warm = self.warm.saturating_add(n);
        // One measurement window plus the delay.
        let ready = self.warm as f32 > 0.065 * self.sr;

        let dt = n as f32 * 1000.0 / self.sr;
        let sung = self.tracker.midi;
        if self.tracker.voiced {
            let now = self.song_ms.map(|p| p - LATENCY_MS as f64 * self.rate as f64);
            let target = match &self.guide {
                Some(g) => g.target(now, sung, self.key, self.tune.target),
                None => VoiceGuide::default().target(None, sung, 0.0, self.tune.target),
            };
            self.tune.target = Some(target);
            self.tune.step(if self.fx.tune > 0.0 { target - sung } else { 0.0 }, self.fx.tune, dt);
            self.harmony_tune.step(target - sung, self.fx.tune.max(0.6), dt);
        } else {
            self.tune.target = None;
        }
        let (shift, formant) =
            if self.wet_only { (0.0, 0.0) } else { (self.fx.voice_shift, self.fx.voice_formant) };
        let (shift, formant) = (self.semitones.next(shift), self.formant.next(formant));

        self.shifted.step(if replace && ready { 1.0 } else { 0.0 }, n);
        let mut buf = [0.0f32; CHUNK];
        let buf = &mut buf[..n];
        if !self.shifted.off() || replace {
            self.main.process(
                &self.tracker,
                Pitch { midi: sung + self.tune.correction + shift, formant, late: 0.0 },
                buf,
            );
            for (i, (o, s)) in voice.iter_mut().zip(buf.iter()).enumerate() {
                *o += (s - *o) * self.shifted.at(i, n);
            }
        }

        // A change of kind fades out first.
        let same = self.kind == self.fx.harmony;
        self.harmony_gain.step(if same && ready && sing { self.fx.harmony_level } else { 0.0 }, n);
        if !same && self.harmony_gain.off() {
            self.kind = self.fx.harmony;
            self.harmonies.iter_mut().for_each(|h| h.interval = f32::NAN);
        }
        if self.kind == HarmonyKind::Off || (self.harmony_gain.off() && !sing) {
            return false;
        }
        // Consonants of several voices never line up; keep only a hint of them.
        self.breath +=
            (if self.tracker.voiced { 1.0 } else { 0.35 } - self.breath) * (dt / 8.0).min(1.0);
        let ms = self.sr / 1000.0;
        let anchor = self.tune.target.unwrap_or(sung);
        for (k, h) in self.harmonies.iter_mut().enumerate() {
            h.lfo = (h.lfo + dt / [3700.0, 2900.0][k]) % 1.0;
            let drift = (h.lfo * std::f32::consts::TAU).sin();
            // (upper voice, pan from -1 to 1)
            let (third, pan) = match (self.kind, k) {
                (HarmonyKind::Double, _) => (None, [-0.7, 0.7][k]),
                (HarmonyKind::Upper, 0) => (Some(true), -0.25),
                (HarmonyKind::Lower, 0) => (Some(false), 0.25),
                (HarmonyKind::Both, _) => (Some(k == 0), [-0.5, 0.5][k]),
                _ => continue,
            };
            let pitch = match third {
                None => Pitch {
                    midi: sung + self.tune.correction + shift + [0.09, -0.09][k] + 0.04 * drift,
                    formant: formant + [0.15, -0.15][k],
                    late: [9.0, 17.0][k] * ms + 40.0 + 40.0 * drift,
                },
                Some(upper) => {
                    let want = match &self.guide {
                        Some(g) => g.harmony(anchor, self.key, upper),
                        None => VoiceGuide::default().harmony(anchor, 0.0, upper),
                    };
                    h.interval = if h.interval.is_nan() || !self.tracker.voiced {
                        want
                    } else {
                        h.interval + (want - h.interval) * (dt / 15.0).min(1.0)
                    };
                    Pitch {
                        midi: sung
                            + self.harmony_tune.correction
                            + h.interval
                            + shift
                            + 0.03 * drift,
                        formant: formant + if upper { 0.3 } else { -0.3 },
                        late: 5.0 * ms,
                    }
                }
            };
            h.voice.process(&self.tracker, pitch, buf);
            // Equal power.
            let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            let (r, l) = angle.sin_cos();
            for (i, s) in buf.iter().enumerate() {
                let s = s * self.breath * self.harmony_gain.at(i, n);
                side.0[i] += s * l;
                side.1[i] += s * r;
            }
        }
        true
    }
}
