use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use kara_core::{LiveScore, Part, PitchFrame, ScoreResult};
use std::sync::{Arc, Mutex};

/// Of one part. Somebody who sings alone has one; people who share a microphone have one each.
#[derive(Debug, Clone, PartialEq)]
pub struct MicResult {
    pub mic_id: String,
    pub part: Part,
    pub result: ScoreResult,
}

/// For level meters, also while nothing is playing.
#[derive(Debug, Clone, PartialEq)]
pub struct MicLevel {
    pub mic_id: String,
    pub rms_db: f32,
    pub peak_db: f32,
    pub midi: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioEvent {
    /// Frames are in song time with all latency removed. When several parts share the microphone,
    /// `part` is the one whose turn it was.
    Pitch { mic_id: String, part: Part, frames: Vec<PitchFrame> },
    /// `score.part` tells whose it is.
    Live { mic_id: String, score: LiveScore },
    /// The song finished or was finished early. One result per microphone and part that
    /// was scored.
    Ended { results: Vec<MicResult> },
    /// The feedback protection found howling on this microphone, or has had nothing to do for five
    /// seconds. Sent only on changes. `reduced_db` is the gain change of the whole voice, 0 or
    /// less.
    Feedback { mic_id: String, active: bool, hz: f32, reduced_db: f32 },
    /// A device disappeared or failed. `fallback` is the device used instead, if any; the engine
    /// goes back to the configured one as soon as it returns.
    DeviceLost { device_id: String, input: bool, fallback: Option<String> },
    /// The configured device is in use again.
    DeviceRestored { device_id: String, input: bool },
    /// Four times per second, and right after anything that changes it.
    Position { position_ms: f64, playing: bool },
    /// Something non-fatal the user should know about, e.g. a damaged stem.
    Error { message: String },
}

/// Fan-out to any number of receivers. Slow receivers lose events instead of blocking audio.
#[derive(Clone, Default)]
pub(crate) struct Bus(Arc<Mutex<Vec<Sender<AudioEvent>>>>);
impl Bus {
    pub fn subscribe(&self) -> Receiver<AudioEvent> {
        let (tx, rx) = bounded(4096);
        if let Ok(mut v) = self.0.lock() {
            v.push(tx);
        }
        rx
    }
    pub fn send(&self, e: AudioEvent) {
        if let Ok(mut v) = self.0.lock() {
            v.retain(|tx| !matches!(tx.try_send(e.clone()), Err(TrySendError::Disconnected(_))));
        }
    }
}
