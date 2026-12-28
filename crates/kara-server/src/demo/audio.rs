//! Fake native audio engine: makes no sound and only simulates someone singing according to the
//! chart. Used to develop and test the stage bridge.
use super::synth::Rng;
use crate::{services::*, util::now_ms};
use async_trait::async_trait;
use kara_core::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast;

#[derive(Default)]
struct State {
    song: Option<StageLoad>,
    transport: Transport,
    generation: u64,
}
pub struct DemoAudio {
    on: bool,
    state: Arc<Mutex<State>>,
    tx: broadcast::Sender<AudioEvent>,
}
impl DemoAudio {
    pub fn new(on: bool) -> Self {
        Self { on, state: Arc::default(), tx: broadcast::channel(512).0 }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[async_trait]
impl NativeAudio for DemoAudio {
    fn available(&self) -> bool {
        self.on
    }
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>> {
        let d = |id: &str, name: &str, input, channels| AudioDevice {
            id: id.into(),
            name: name.into(),
            input,
            channels,
            sample_rates: vec![44_100, 48_000, 96_000],
            host: "示範".into(),
            is_default: true,
        };
        Ok(vec![
            d("demo-input", "示範錄音介面（4 輸入）", true, 4),
            d("demo-input-usb", "示範 USB 麥克風", true, 1),
            d("demo-output", "示範喇叭", false, 2),
        ])
    }
    async fn calibrate(&self, _: AudioSettings, _: Option<String>) -> SvcResult<Calibration> {
        tokio::time::sleep(Duration::from_millis(800)).await;
        Ok(Calibration { round_trip_ms: 41.5, confidence: 0.93 })
    }
    async fn configure(&self, _: &AudioSettings) -> SvcResult<()> {
        Ok(())
    }
    async fn load(&self, s: StageLoad) -> SvcResult<()> {
        let generation = {
            let mut g = self.lock();
            g.generation += 1;
            g.transport = Transport::default();
            g.song = Some(s.clone());
            g.generation
        };
        let (state, tx) = (self.state.clone(), self.tx.clone());
        tokio::spawn(async move { sing(state, tx, s, generation).await });
        Ok(())
    }
    fn set_transport(&self, t: &Transport) {
        self.lock().transport = t.clone();
    }
    fn set_mics(&self, _: &[MicConfig]) {}
    fn stop(&self) {
        let mut g = self.lock();
        g.generation += 1;
        g.song = None;
    }
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent> {
        self.tx.subscribe()
    }
}
async fn sing(
    state: Arc<Mutex<State>>,
    tx: broadcast::Sender<AudioEvent>,
    s: StageLoad,
    generation: u64,
) {
    let empty = Chart {
        version: 1,
        song_id: s.song.id.clone(),
        lines: vec![],
        notes: vec![],
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    };
    let mut ch = s.chart.unwrap_or(empty);
    // Actual time = stored time + offset_ms
    let at = |t: u32| (t as i64 + ch.offset_ms as i64).max(0) as u32;
    for n in &mut ch.notes {
        (n.start_ms, n.end_ms) = (at(n.start_ms), at(n.end_ms));
    }
    for l in &mut ch.lines {
        (l.start_ms, l.end_ms) = (at(l.start_ms), at(l.end_ms));
    }
    let part = s.singers.first().map_or(Part::A, |x| x.part);
    let mut rng = Rng(now_ms() as u64);
    let result = super::score(&ch, 86.0, 0.0, &mut rng);
    let (mut last, mut line, mut combo, mut ticks) = (0f64, 0usize, 0u32, 0u32);
    let mut every = tokio::time::interval(Duration::from_millis(50));
    loop {
        every.tick().await;
        let t = {
            let g = state.lock().unwrap_or_else(|e| e.into_inner());
            if g.generation != generation {
                return;
            }
            g.transport.clone()
        };
        let pos = t.position_at(now_ms());
        ticks += 1;
        if ticks.is_multiple_of(20) {
            let _ = tx.send(AudioEvent::Position { position_ms: pos, playing: t.playing });
        }
        if !t.playing {
            last = pos;
            continue;
        }
        if (pos - last).abs() > 500.0 {
            last = pos;
            line = ch.lines.iter().position(|l| l.end_ms as f64 > pos).unwrap_or(ch.lines.len());
        }
        let mut frames = vec![];
        while last + 20.0 <= pos {
            last += 20.0;
            let note =
                ch.notes.iter().find(|n| (n.start_ms as f64..n.end_ms as f64).contains(&last));
            let midi = note.map(|n| {
                let k = (last - n.start_ms as f64) as f32;
                n.midi + t.key as f32 - (1.0 - (k / 90.0).min(1.0)) * 1.2
                    + if k > 350.0 { (k / 1000.0 * 34.0).sin() * 0.22 } else { 0.0 }
                    + rng.normal() * 0.08
            });
            frames.push(PitchFrame {
                t_ms: last,
                midi,
                confidence: if midi.is_some() { 0.94 } else { 0.1 },
                rms_db: if midi.is_some() { -20.0 + rng.normal() } else { -58.0 },
            });
        }
        if !frames.is_empty() {
            let _ = tx.send(AudioEvent::Pitch { part, frames });
        }
        while ch.lines.get(line).is_some_and(|l| (l.end_ms as f64) < pos) {
            let l = result.lines[line].clone();
            combo = if l.judge == Judge::Miss { 0 } else { combo + 1 };
            line += 1;
            let total = result.lines[..line].iter().map(|l| l.score).sum::<f32>() / line as f32;
            let _ = tx.send(AudioEvent::Live(LiveScore {
                part,
                total,
                combo,
                techniques: result
                    .techniques
                    .iter()
                    .filter(|h| {
                        ch.lines[line - 1].start_ms <= h.start_ms
                            && h.start_ms < ch.lines[line - 1].end_ms
                    })
                    .cloned()
                    .collect(),
                last_line: Some(l),
            }));
        }
        if pos >= s.song.duration_ms as f64 {
            let _ = tx.send(AudioEvent::Ended {
                scores: s
                    .singers
                    .iter()
                    .enumerate()
                    .take(1)
                    .map(|(i, _)| SingerScore { singer: Some(i), part, score: result.clone() })
                    .collect(),
                recording: None,
            });
            return;
        }
    }
}
