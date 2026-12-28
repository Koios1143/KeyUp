//! The complete engine without devices, driven sample by sample.

use crate::analysis::{Analysis, JudgeFactory, Msg, Slot, real_judge};
use crate::control::{Commands, Control};
use crate::deck::{AHEAD, Deck, Pump};
use crate::events::{AudioEvent, Bus};
use crate::external::{EXTERNAL_DEVICE, ExternalMic, external_link};
use crate::mic::{MicTx, mic_link};
use crate::record::{Session, SharedVoices, Voice};
use crate::render::{MicChannel, MicSet, MicSource, RenderCore, ToRender, Trash, mic_gain};
use crate::shared::Shared;
use crate::source::{SongAudio, SongPaths};
use crate::{Error, QUANTUM, RecordOptions, Recorded, Result, SAMPLE_RATE};
use crossbeam_channel::Receiver;
use kara_core::{Chart, Difficulty, F0Track, MicConfig, MonitorMode, Part, Transport, VoiceFx};
use kara_dsp::voice::VoiceGuide;
use rtrb::RingBuffer;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct OfflineConfig {
    /// Pretend the listener hears the output this much later.
    pub output_latency_ms: f32,
    pub monitor: MonitorMode,
    pub cancel_bleed: bool,
    pub scoring: bool,
    /// See `MicWiring::shared`.
    pub shared_mics: bool,
}
impl Default for OfflineConfig {
    fn default() -> Self {
        Self {
            output_latency_ms: 0.0,
            monitor: MonitorMode::Off,
            cancel_bleed: false,
            scoring: true,
            shared_mics: false,
        }
    }
}

pub struct OfflineEngine {
    pub(crate) shared: Arc<Shared>,
    control: Control,
    deck: Deck,
    core: RenderCore,
    inbox: rtrb::Producer<ToRender>,
    trash: rtrb::Consumer<Trash>,
    test: rtrb::Producer<f32>,
    analysis: Analysis,
    bus: Bus,
    tx: Vec<MicTx>,
    slots: Vec<Slot>,
    epoch: u32,
    config: OfflineConfig,
    frames: u64,
    recording: Option<(Session, Receiver<Box<crate::render::Tap>>)>,
    voices: SharedVoices,
}

impl OfflineEngine {
    pub fn new(config: OfflineConfig) -> Self {
        Self::with_judge(config, real_judge())
    }
    pub(crate) fn with_judge(config: OfflineConfig, judge: JudgeFactory) -> Self {
        let shared = Arc::new(Shared::default());
        let (block_tx, block_rx) = RingBuffer::new(AHEAD);
        let (inbox, inbox_rx) = RingBuffer::new(64);
        let (trash_tx, trash) = RingBuffer::new(128);
        let (test, test_rx) = RingBuffer::new(SAMPLE_RATE as usize * 4);
        let (tap_tx, tap_rx) = RingBuffer::new(64);
        let bus = Bus::default();
        let mut analysis = Analysis::new(shared.clone(), tap_rx, bus.clone(), judge);
        analysis.handle(Msg::Options {
            fill_in: false,
            cancel_bleed: config.cancel_bleed,
            scoring: config.scoring,
        });
        analysis.handle(Msg::Shared(config.shared_mics));
        let control = Control::new(shared.clone());
        control.set_monitor(config.monitor);
        shared.output_latency_ms.set(config.output_latency_ms);
        Self {
            control,
            deck: Deck::new(shared.clone(), block_tx),
            core: RenderCore::new(shared.clone(), block_rx, inbox_rx, trash_tx, test_rx, tap_tx),
            shared,
            inbox,
            trash,
            test,
            analysis,
            bus,
            tx: vec![],
            slots: vec![],
            epoch: 0,
            config,
            frames: 0,
            recording: None,
            voices: SharedVoices::default(),
        }
    }
    fn now(&self) -> u64 {
        10_000_000_000 + self.frames * 1_000_000_000 / SAMPLE_RATE as u64
    }
    fn unix(&self) -> f64 {
        1.0 + self.now() as f64 / 1e6
    }
    fn run(&mut self, c: Commands) {
        c.analysis.into_iter().for_each(|m| self.analysis.handle(m));
        c.deck.into_iter().for_each(|d| self.deck.command(d));
    }
    pub fn load(&mut self, paths: &SongPaths, chart: &Chart) -> Result<()> {
        let song = SongAudio::open_blocking(paths)?;
        self.load_audio(song, chart, paths.f0.clone());
        self.set_guide(VoiceGuide::new(Some(chart), paths.musical_key.as_deref(), paths.bpm));
        Ok(())
    }
    /// Interleaved stereo at 48 kHz: instrumental, lead, backing.
    pub fn load_samples(&mut self, stems: [Option<&[f32]>; 3], chart: &Chart) {
        self.load_samples_with(stems, chart, None);
    }
    /// The same with the original singer's pitch, as `load` has it.
    pub fn load_samples_with(
        &mut self,
        stems: [Option<&[f32]>; 3],
        chart: &Chart,
        f0: Option<F0Track>,
    ) {
        self.load_audio(SongAudio::from_samples(stems), chart, f0);
        self.set_guide(VoiceGuide::new(Some(chart), None, None));
    }
    /// See [`Engine::set_chart`](crate::Engine::set_chart).
    pub fn set_chart(&mut self, chart: &Chart, f0: Option<F0Track>) {
        let c = self.control.chart(chart, f0);
        self.run(c);
        self.set_guide(VoiceGuide::new(Some(chart), None, None));
    }
    /// Key, melody and tempo for the effects. Normally done by `load`.
    pub fn set_guide(&mut self, guide: VoiceGuide) {
        let _ = self.inbox.push(ToRender::Guide(Some(Arc::new(guide))));
    }
    fn key(&self, mic_id: &str) -> Result<u32> {
        self.voices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .find(mic_id)
            .map(|v| v.key)
            .ok_or_else(|| Error::DeviceNotFound(mic_id.into()))
    }
    pub fn set_mic_fx(&mut self, mic_id: &str, fx: &VoiceFx) -> Result<()> {
        let key = self.key(mic_id)?;
        let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        v.list.iter_mut().filter(|v| v.key == key).for_each(|v| v.fx = fx.clone());
        drop(v);
        let _ = self.inbox.push(ToRender::Fx { key, fx: fx.clone() });
        Ok(())
    }
    pub fn set_mic_gain(&mut self, mic_id: &str, gain_db: f32) -> Result<()> {
        let key = self.key(mic_id)?;
        let _ = self.inbox.push(ToRender::Gain { key, gain: mic_gain(gain_db) });
        Ok(())
    }
    /// See [`Engine::add_external_mic`](crate::Engine::add_external_mic). Feed it with
    /// [`ExternalMic::push_at`] and times from [`clock_ns`](Self::clock_ns). Dropping it does not
    /// remove it here.
    pub fn add_external_mic(
        &mut self,
        id: &str,
        part: Option<Part>,
        fx: &VoiceFx,
    ) -> Result<ExternalMic> {
        self.remove_external_mic(id);
        if self.slots.len() >= crate::MAX_MICS {
            return Err(Error::TooManyMics(crate::MAX_MICS));
        }
        let (mic, rx, _) = external_link(id, None);
        self.epoch += 1;
        let key = {
            let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
            let key = v.key(id);
            v.list.push(Voice { key, id: id.into(), fx: fx.clone() });
            key
        };
        self.slots.push(Slot { id: id.into(), part, fresh: true, external: true });
        self.tell();
        let _ = self.inbox.push(ToRender::Attach {
            epoch: self.epoch,
            channel: Box::new(MicChannel::new(key, MicSource::External(Box::new(rx)), 1.0, fx)),
        });
        Ok(mic)
    }
    pub fn remove_external_mic(&mut self, id: &str) {
        let Some(i) = self.slots.iter().position(|s| s.external && s.id == id) else { return };
        let Ok(key) = self.key(id) else { return };
        self.epoch += 1;
        self.slots.remove(i);
        {
            let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
            v.list.retain(|v| v.key != key);
        }
        self.tell();
        let _ = self.inbox.push(ToRender::Detach { epoch: self.epoch, key });
    }
    /// See [`Engine::set_mic_speaker`](crate::Engine::set_mic_speaker).
    pub fn set_mic_speaker(&mut self, mic_id: &str, level_db: Option<f32>) -> Result<()> {
        let key = self.key(mic_id)?;
        let _ = self.inbox.push(ToRender::Speaker { key, gain: level_db.map_or(0.0, mic_gain) });
        Ok(())
    }
    /// See `AudioSettings::feedback_guard`.
    pub fn set_feedback_guard(&mut self, on: Option<bool>) {
        self.shared.set_guard(on);
    }
    /// Announces the present microphones. All of them continue unless they are marked as fresh.
    fn tell(&mut self) {
        self.analysis.handle(Msg::Mics { epoch: self.epoch, slots: self.slots.clone() });
        self.slots.iter_mut().for_each(|s| s.fresh = false);
    }
    /// The time at which `render` goes on.
    pub fn clock_ns(&self) -> u64 {
        self.now()
    }
    fn load_audio(&mut self, song: Arc<SongAudio>, chart: &Chart, f0: Option<F0Track>) {
        let c = self.control.load(song, chart, f0, self.now());
        self.run(c);
    }
    pub fn set_mics(&mut self, mics: &[MicConfig]) {
        self.epoch += 1;
        self.tx.clear();
        self.slots.retain(|s| s.external);
        let room = crate::MAX_MICS - self.slots.len();
        let mics: Vec<_> = mics
            .iter()
            .filter(|m| m.enabled && m.device_id != EXTERNAL_DEVICE)
            .take(room)
            .collect();
        let mut channels = vec![];
        {
            let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
            v.list.retain(|v| self.slots.iter().any(|s| s.id == v.id));
            for (i, m) in mics.iter().enumerate() {
                let (tx, rx) = mic_link(SAMPLE_RATE);
                self.tx.push(tx);
                let key = v.key(&m.id);
                channels.push(MicChannel::new(
                    key,
                    MicSource::Device(rx),
                    mic_gain(m.gain_db),
                    &m.fx,
                ));
                v.list.insert(i, Voice { key, id: m.id.clone(), fx: m.fx.clone() });
                self.slots
                    .insert(i, Slot { id: m.id.clone(), part: None, fresh: true, external: false });
            }
        }
        self.tell();
        let _ = self.inbox.push(ToRender::Mics(Box::new(MicSet::new(self.epoch, channels))));
    }
    pub fn set_singers(&mut self, parts: HashMap<String, Vec<Part>>, difficulty: Difficulty) {
        self.analysis.handle(Msg::Singers(parts, difficulty));
    }
    /// `at` in the transport is ignored: `position_ms` counts from this call. Pass the current
    /// position to leave it alone.
    pub fn set_transport(&mut self, t: &Transport) {
        let t = Transport { at: self.unix(), ..t.clone() };
        self.analysis.handle(Msg::Options {
            fill_in: t.fill_in,
            cancel_bleed: self.config.cancel_bleed,
            scoring: self.config.scoring,
        });
        let c = self.control.apply(&t, self.now(), t.at);
        self.run(c);
    }
    pub fn play(&mut self) {
        self.control.set_playing(true, self.now(), self.unix());
    }
    pub fn pause(&mut self) {
        self.control.set_playing(false, self.now(), self.unix());
    }
    pub fn seek(&mut self, ms: f64) {
        let c = self.control.seek(ms, self.now(), self.unix());
        self.run(c);
    }
    pub fn position_ms(&self) -> f64 {
        self.control.position(self.now())
    }
    pub fn events(&self) -> Receiver<AudioEvent> {
        self.bus.subscribe()
    }
    /// Plays the calibration signal over whatever else is going on.
    pub fn play_test_signal(&mut self, level_db: f32) {
        for s in crate::calibrate::test_signal(level_db) {
            let _ = self.test.push(s);
        }
    }
    /// See [`Engine::set_recorded_mics`](crate::Engine::set_recorded_mics).
    pub fn set_recorded_mics(&mut self, ids: Option<&[String]>) {
        self.voices.lock().unwrap_or_else(|e| e.into_inner()).record_only(ids);
    }
    pub fn start_recording(&mut self, o: &RecordOptions) -> Result<()> {
        let s = Session::new(o, self.voices.clone(), self.shared.round_trip_ms())?;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.analysis.handle(Msg::Listen(tx));
        self.recording = Some((s, rx));
        Ok(())
    }
    pub fn stop_recording(&mut self) -> Result<Recorded> {
        self.recording
            .take()
            .ok_or_else(|| crate::Error::Recording("not recording".into()))?
            .0
            .finish()
    }
    /// Renders stereo output. `mic(k, frame)` is what microphone `k` picks up at the instant output
    /// frame `frame` (counted from the start of the engine) leaves the callback.
    pub fn render(
        &mut self,
        frames: usize,
        mut mic: impl FnMut(usize, u64) -> f32,
    ) -> Result<Vec<f32>> {
        let mut out = vec![0.0; frames.div_ceil(QUANTUM) * QUANTUM * 2];
        let latency = (self.config.output_latency_ms as f64 * 1e6) as u64;
        for q in out.chunks_exact_mut(QUANTUM * 2) {
            while self.deck.pump() == Pump::Waiting {
                std::thread::yield_now();
            }
            let now = self.now();
            for (k, tx) in self.tx.iter_mut().enumerate() {
                let from = self.frames - QUANTUM as u64 * (self.frames > 0) as u64;
                tx.push((0..QUANTUM).map(|i| mic(k, from + i as u64)), 0.0, now);
            }
            crate::realtime(|| {
                self.core.begin(now, QUANTUM);
                self.core.quantum(now + latency, q);
            });
            while self.trash.pop().is_ok() {}
            self.frames += QUANTUM as u64;
            self.analysis.step(self.now());
            if let Some((s, rx)) = &mut self.recording {
                for t in rx.try_iter() {
                    s.push(&t)?;
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
