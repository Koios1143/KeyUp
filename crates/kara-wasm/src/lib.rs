//! Browser bindings for kara-dsp. Works on the main thread, in a Worker and in an AudioWorklet.
//!
//! Structured data crosses the boundary as JSON strings (the kara-core types); audio and pitch
//! frames cross as numbers and typed arrays so the audio thread creates no garbage.

use kara_core::{Chart, F0Track, FxPreset, Note, PitchFrame, VocalRange, VoiceFx};
use kara_dsp as dsp;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

fn parse<T: DeserializeOwned>(what: &str, json: &str) -> Result<T, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&format!("invalid {what}: {e}")))
}
/// snake_case enum names such as "a", "all" or "normal".
fn parse_name<T: DeserializeOwned>(what: &str, name: &str) -> Result<T, JsError> {
    serde_json::from_value(serde_json::Value::from(name))
        .map_err(|_| JsError::new(&format!("unknown {what}: {name}")))
}
fn to_json<T: serde::Serialize>(v: &T) -> Result<String, JsError> {
    serde_json::to_string(v).map_err(|e| JsError::new(&e.to_string()))
}

/// Streaming pitch detection, one frame per 10 ms.
#[wasm_bindgen]
pub struct PitchDetector {
    inner: dsp::PitchDetector,
    frames: Vec<dsp::RawPitch>,
}

#[wasm_bindgen]
impl PitchDetector {
    #[wasm_bindgen(constructor)]
    pub fn new(sample_rate: f32) -> Self {
        Self { inner: dsp::PitchDetector::new(sample_rate), frames: Vec::with_capacity(64) }
    }
    /// For microphones: also uses a small network, which finds the singer below music and noise.
    pub fn listening(sample_rate: f32) -> Self {
        Self { inner: dsp::PitchDetector::listening(sample_rate), frames: Vec::with_capacity(64) }
    }
    /// Feed mono samples (any length). Returns how many frames are now readable; frames of the
    /// previous call are discarded.
    pub fn push(&mut self, mono: &[f32]) -> usize {
        self.frames.clear();
        self.inner.push(mono, &mut self.frames);
        self.frames.len()
    }
    /// Milliseconds of audio since the start, at the centre of the analysed window.
    #[wasm_bindgen(js_name = tMs)]
    pub fn t_ms(&self, i: usize) -> f64 {
        self.frames.get(i).map_or(f64::NAN, |f| f.t_ms)
    }
    /// NaN when unvoiced.
    pub fn midi(&self, i: usize) -> f32 {
        self.frames.get(i).and_then(|f| f.midi).unwrap_or(f32::NAN)
    }
    pub fn confidence(&self, i: usize) -> f32 {
        self.frames.get(i).map_or(0.0, |f| f.confidence)
    }
    #[wasm_bindgen(js_name = rmsDb)]
    pub fn rms_db(&self, i: usize) -> f32 {
        self.frames.get(i).map_or(-120.0, |f| f.rms_db)
    }
    /// All frames as [t_ms, midi, confidence, rms_db, …]; allocates a new array.
    pub fn frames(&self) -> Vec<f64> {
        self.frames
            .iter()
            .flat_map(|f| {
                [f.t_ms, f.midi.map_or(f64::NAN, f64::from), f.confidence as f64, f.rms_db as f64]
            })
            .collect()
    }
    #[wasm_bindgen(js_name = latencyMs)]
    pub fn latency_ms(&self) -> f64 {
        self.inner.latency_ms()
    }
    /// For a microphone that hears several voices: up to four pitches to look for from now on.
    /// An empty list goes back to the clearest sound.
    #[wasm_bindgen(js_name = setExpected)]
    pub fn set_expected(&mut self, midi: &[f32]) {
        self.inner.set_expected(midi);
    }
    #[wasm_bindgen(js_name = setGateDb)]
    pub fn set_gate_db(&mut self, db: f32) {
        self.inner.set_gate_db(db);
    }
    pub fn reset(&mut self) {
        self.frames.clear();
        self.inner.reset();
    }
}

#[wasm_bindgen]
pub struct Scorer {
    inner: dsp::Scorer,
}

#[wasm_bindgen]
impl Scorer {
    /// `chart`: Chart JSON. `part`: "a"…"d" or "all". `difficulty`: "easy", "normal" or "hard".
    /// `reference`: optional F0Track JSON, used for the expression score.
    #[wasm_bindgen(constructor)]
    pub fn new(
        chart: &str,
        part: &str,
        key: i8,
        difficulty: &str,
        reference: Option<String>,
    ) -> Result<Scorer, JsError> {
        let chart: Chart = parse("chart", chart)?;
        let mut inner = dsp::Scorer::new(
            &chart,
            parse_name("part", part)?,
            key,
            parse_name("difficulty", difficulty)?,
        );
        if let Some(r) = reference {
            inner = inner.with_reference(&parse::<F0Track>("reference", &r)?);
        }
        Ok(Self { inner })
    }
    /// `t_ms` is song time with latency removed; `midi` is NaN when unvoiced. Push unvoiced frames
    /// too. Returns LiveScore JSON about five times per second, otherwise undefined.
    pub fn push(
        &mut self,
        t_ms: f64,
        midi: f32,
        confidence: f32,
        rms_db: f32,
    ) -> Result<Option<String>, JsError> {
        let midi = (!midi.is_nan()).then_some(midi);
        self.inner
            .push(PitchFrame { t_ms, midi, confidence, rms_db })
            .map(|l| to_json(&l))
            .transpose()
    }
    pub fn seek(&mut self, ms: f64) {
        self.inner.seek(ms);
    }
    #[wasm_bindgen(js_name = setKey)]
    pub fn set_key(&mut self, key: i8) {
        self.inner.set_key(key);
    }
    #[wasm_bindgen(js_name = setRate)]
    pub fn set_rate(&mut self, rate: f32) {
        self.inner.set_rate(rate);
    }
    /// ScoreResult JSON. Frees the scorer; do not use it afterwards.
    pub fn finish(self) -> Result<String, JsError> {
        to_json(&self.inner.finish())
    }
}

/// Vocal effects for one microphone. Create one per microphone; feed the pitch detector from the
/// input, never from the output.
#[wasm_bindgen]
pub struct VoiceChain {
    inner: dsp::voice::VoiceChain,
}

#[wasm_bindgen]
impl VoiceChain {
    #[wasm_bindgen(constructor)]
    pub fn new(sample_rate: f32) -> Self {
        Self { inner: dsp::voice::VoiceChain::new(sample_rate) }
    }
    /// VoiceFx JSON; missing fields take their defaults. Changes glide, so this can follow a
    /// slider.
    #[wasm_bindgen(js_name = setFx)]
    pub fn set_fx(&mut self, fx: &str) -> Result<(), JsError> {
        self.inner.set_fx(&parse("fx", fx)?);
        Ok(())
    }
    /// Only echo, reverb and harmony come out. For singers who hear themselves through the audio
    /// interface; tune and voice change are ignored.
    #[wasm_bindgen(js_name = setWetOnly)]
    pub fn set_wet_only(&mut self, on: bool) {
        self.inner.set_wet_only(on);
    }
    /// Protection against howling, for voices that come out of loudspeakers.
    #[wasm_bindgen(js_name = setFeedbackGuard)]
    pub fn set_feedback_guard(&mut self, on: bool) {
        self.inner.set_feedback_guard(on);
    }
    /// Howling was found within the last five seconds.
    #[wasm_bindgen(getter, js_name = feedbackActive)]
    pub fn feedback_active(&self) -> bool {
        self.inner.feedback().active
    }
    /// Frequency of the last howl found, 0 if none.
    #[wasm_bindgen(getter, js_name = feedbackHz)]
    pub fn feedback_hz(&self) -> f32 {
        self.inner.feedback().hz
    }
    /// Melody, key and tempo for tune, harmony and echo in time. `chart`: Chart JSON. `key`: such
    /// as "C#m". Call it when a song is loaded, not on every block.
    #[wasm_bindgen(js_name = setSong)]
    pub fn set_song(
        &mut self,
        chart: Option<String>,
        key: Option<String>,
        bpm: Option<f32>,
    ) -> Result<(), JsError> {
        let chart = chart.map(|c| parse::<Chart>("chart", &c)).transpose()?;
        self.inner.set_guide(Some(std::sync::Arc::new(dsp::voice::VoiceGuide::new(
            chart.as_ref(),
            key.as_deref(),
            bpm,
        ))));
        Ok(())
    }
    /// Semitones by which the playback is transposed.
    #[wasm_bindgen(js_name = setKey)]
    pub fn set_key(&mut self, key: f32) {
        self.inner.set_key(key);
    }
    /// Song time the singer was hearing when the next input sample was sung, and playback speed.
    /// NaN while paused. Runs on by itself; call it after start, pause, jump and speed change.
    #[wasm_bindgen(js_name = setPosition)]
    pub fn set_position(&mut self, song_ms: f64, rate: f32) {
        self.inner.set_position((!song_ms.is_nan()).then_some(song_ms), rate);
    }
    /// Mono in, stereo out. All arrays must have the same length.
    pub fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        self.inner.process(input, left, right);
    }
    /// Delay of the voice itself: 0, or 20 ms while tune or voice change is on.
    #[wasm_bindgen(js_name = latencyMs)]
    pub fn latency_ms(&self) -> f32 {
        if self.inner.latency_samples() == 0 { 0.0 } else { dsp::voice::REPLACE_LATENCY_MS }
    }
}

/// VoiceFx JSON of a preset such as "karaoke" or "robot".
#[wasm_bindgen(js_name = fxPreset)]
pub fn fx_preset(name: &str) -> Result<String, JsError> {
    to_json::<VoiceFx>(&parse_name::<FxPreset>("preset", name)?.fx())
}

/// Removes leaked playback from the microphone, and marks pitch frames that are only leakage.
#[wasm_bindgen]
pub struct BleedCanceller {
    inner: dsp::BleedCanceller,
    guard: dsp::BleedGuard,
}

#[wasm_bindgen]
impl BleedCanceller {
    #[wasm_bindgen(constructor)]
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let inner = dsp::BleedCanceller::new(sample_rate, max_delay_ms);
        let mut guard = dsp::BleedGuard::new();
        guard.set_latency_ms(inner.latency_ms());
        Self { inner, guard }
    }
    /// In place. `left` and `right` are the samples sent to the speakers in the same period.
    pub fn process(&mut self, mic: &mut [f32], left: &[f32], right: &[f32]) {
        self.inner.process_stereo(mic, left, right);
    }
    /// Delay added to the microphone signal; subtract it from the pitch timestamps.
    #[wasm_bindgen(js_name = latencyMs)]
    pub fn latency_ms(&self) -> f64 {
        self.inner.latency_ms()
    }
    /// How far the signal is above expected leakage; above about 10 dB somebody is singing.
    #[wasm_bindgen(js_name = nearEndDb)]
    pub fn near_end_db(&self) -> f32 {
        self.inner.state().near_end_db
    }
    #[wasm_bindgen(js_name = erleDb)]
    pub fn erle_db(&self) -> f32 {
        self.inner.state().erle_db
    }
    /// Tell the guard which pitch the guide vocal is playing (frames of the last `push`).
    #[wasm_bindgen(js_name = addGuide)]
    pub fn add_guide(&mut self, guide: &PitchDetector) {
        guide.frames.iter().for_each(|f| self.guard.push_guide(f));
    }
    /// Make leaked frames of the microphone's detector unvoiced. Call after its `push`.
    pub fn filter(&self, mic: &mut PitchDetector) {
        let state = self.inner.state();
        for f in &mut mic.frames {
            *f = self.guard.apply(*f, &state);
        }
    }
    pub fn reset(&mut self) {
        self.inner.reset();
    }
}

/// VocalRange JSON from Note[] JSON, or undefined without usable notes.
#[wasm_bindgen(js_name = analyzeRange)]
pub fn analyze_range(notes: &str) -> Result<Option<String>, JsError> {
    dsp::analyze_range(&parse::<Vec<Note>>("notes", notes)?).map(|r| to_json(&r)).transpose()
}
/// 1–10 from Chart JSON.
#[wasm_bindgen(js_name = estimateDifficulty)]
pub fn estimate_difficulty(chart: &str) -> Result<f32, JsError> {
    Ok(dsp::estimate_difficulty(&parse::<Chart>("chart", chart)?))
}
/// Semitones (-6…6) from two VocalRange JSON strings.
#[wasm_bindgen(js_name = suggestKey)]
pub fn suggest_key(song: &str, singer: &str) -> Result<i8, JsError> {
    Ok(dsp::suggest_key(
        &parse::<VocalRange>("song range", song)?,
        &parse::<VocalRange>("singer range", singer)?,
    ))
}
/// "C#m", 2 → "D#m"; undefined when the key is not recognised.
#[wasm_bindgen(js_name = transposeKeyName)]
pub fn transpose_key_name(key: &str, semitones: i8) -> Option<String> {
    dsp::transpose_key_name(key, semitones)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_chain_takes_presets_and_songs() {
        let mut c = VoiceChain::new(48000.0);
        let x: Vec<f32> = (0..48000)
            .map(|i| {
                (1..16).map(|h| (i as f32 * 0.0349 * h as f32).sin() / h as f32).sum::<f32>() * 0.15
            })
            .collect();
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        for (name, latency) in [("off", 0.0), ("karaoke", 0.0), ("tune", 20.0), ("robot", 20.0)] {
            assert!(c.set_fx(&fx_preset(name).ok().unwrap()).is_ok());
            assert!(c.set_song(None, Some("C#m".into()), Some(120.0)).is_ok());
            c.set_position(f64::NAN, 1.0);
            assert_eq!(c.latency_ms(), latency, "{name}");
            for b in x.chunks_exact(128) {
                c.process(b, &mut l, &mut r);
                assert!(l.iter().chain(&r).all(|s| s.is_finite()));
            }
            assert!(l.iter().any(|s| s.abs() > 0.01), "{name}");
        }
        // Partial settings are completed with defaults.
        assert!(c.set_fx(r#"{"echo":0.5}"#).is_ok());
    }
}
