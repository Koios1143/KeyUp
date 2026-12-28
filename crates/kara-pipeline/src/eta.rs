//! How long each stage takes on this machine, learned from finished stages.

use crate::library::{read_json, write_json};
use kara_core::{Stage, StageState, StageStatus};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

/// Time per stage as a share of the song's length, plus fixed time, before anything was measured.
fn guess(s: Stage) -> f32 {
    match s {
        Stage::Fetch => 0.12,
        Stage::Separate => 0.35,
        Stage::Lyrics => 0.02,
        Stage::Transcribe => 0.12,
        Stage::Verify => 0.01,
        Stage::Align => 0.05,
        Stage::Melody => 0.06,
        Stage::Package => 0.02,
    }
}

pub struct Eta {
    file: PathBuf,
    rates: Mutex<HashMap<String, f32>>,
}

impl Eta {
    pub fn load(file: PathBuf) -> Self {
        let rates = read_json(&file)
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "stage timings are unreadable, starting over");
                None
            })
            .unwrap_or_default();
        Self { file, rates: Mutex::new(rates) }
    }
    fn key(s: Stage) -> String {
        format!("{s:?}").to_lowercase()
    }
    fn rate(&self, s: Stage) -> f32 {
        self.rates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&Self::key(s))
            .copied()
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or_else(|| guess(s))
    }

    /// Waiting for a GPU must not be part of `ms`.
    pub fn learn(&self, s: Stage, ms: f32, song_ms: u32) {
        if song_ms < 20_000 || !ms.is_finite() || ms <= 0.0 {
            return;
        }
        let r = ms / song_ms as f32;
        let mut m = self.rates.lock().unwrap_or_else(|e| e.into_inner());
        m.entry(Self::key(s)).and_modify(|v| *v = *v * 0.7 + r * 0.3).or_insert(r);
        if let Err(e) = write_json(&self.file, &*m) {
            tracing::warn!(error = %e, "cannot save stage timings")
        }
    }

    /// Overall progress 0–1 and remaining milliseconds. Fetch and lyrics search overlap with
    /// others, which is ignored.
    pub fn overall(&self, stages: &[StageStatus], song_ms: Option<u32>) -> (f32, Option<f64>) {
        let (mut all, mut done) = (0.0f32, 0.0f32);
        for s in stages.iter().filter(|s| s.state != StageState::Skipped) {
            let w = self.rate(s.stage);
            all += w;
            done += w * match s.state {
                StageState::Done | StageState::Failed => 1.0,
                StageState::Running => s.progress.clamp(0.0, 1.0),
                _ => 0.0,
            };
        }
        if all <= 0.0 {
            return (1.0, None);
        }
        ((done / all).min(1.0), song_ms.map(|ms| ((all - done).max(0.0) * ms as f32) as f64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn st(stage: Stage, state: StageState, progress: f32) -> StageStatus {
        StageStatus { stage, state, progress, done: None, total: None }
    }
    #[test]
    fn learns_and_persists() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("t.json");
        let e = Eta::load(f.clone());
        for _ in 0..40 {
            e.learn(Stage::Separate, 100_000.0, 200_000)
        }
        let e = Eta::load(f);
        assert!((e.rate(Stage::Separate) - 0.5).abs() < 1e-3);
        assert_eq!(e.rate(Stage::Align), guess(Stage::Align));
        let (p, left) = e.overall(
            &[
                st(Stage::Separate, StageState::Running, 0.5),
                st(Stage::Align, StageState::Skipped, 0.0),
            ],
            Some(200_000),
        );
        assert!((p - 0.5).abs() < 1e-3 && (left.unwrap() - 50_000.0).abs() < 100.0);
    }
}
