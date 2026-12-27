//! Native audio engine. The device is opened only while this host is responsible for playback, and
//! released immediately when switching back to browser playback.
use crate::services::*;
use async_trait::async_trait;
use kara_audio::{AudioEvent as Ev, Engine, RecordOptions, SongPaths, StageAudio};
use kara_core::*;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use tokio::sync::broadcast;

struct State {
    engine: Option<Arc<Engine>>,
    settings: AudioSettings,
    recording: bool,
    /** Phones played through the speakers. Recorded here because the engine gets reopened. */
    speakers: HashSet<String>,
    cast: Cast,
}
/// Who uses which microphone.
#[derive(Default, Clone)]
struct Cast {
    /** The song itself has parts. */
    duet: bool,
    /** Relay. */
    relay: bool,
    singers: Vec<(Option<String>, Part)>,
}
impl Cast {
    fn new(singers: &[SingerSlot], duet: bool, relay: bool) -> Self {
        Self { duet, relay, singers: singers.iter().map(|s| (s.mic_id.clone(), s.part)).collect() }
    }
    /// Which lines each microphone sings. In a solo song everyone sings everything, and parts only
    /// tell who is who; a shared microphone also counts everything. In a relay the lines tell who
    /// is who, so each person is counted separately.
    fn parts(&self) -> HashMap<String, Vec<Part>> {
        let mut out: HashMap<String, Vec<Part>> = HashMap::new();
        for (mic, part) in &self.singers {
            if self.relay {
                if let Some(m) = mic {
                    out.entry(m.clone()).or_default().push(*part);
                }
                continue;
            }
            let part = if self.duet && self.singers.len() > 1 { *part } else { Part::All };
            if let Some(m) = mic {
                out.entry(m.clone())
                    .and_modify(|p| {
                        if p[0] != part {
                            p[0] = Part::All
                        }
                    })
                    .or_insert(vec![part]);
            }
        }
        out
    }
    fn of<'a>(&'a self, mic: &'a str) -> impl Iterator<Item = (usize, Part)> + 'a {
        self.singers
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.0.as_deref() == Some(mic))
            .map(|(i, s)| (i, s.1))
    }
    /// The engine's own assignment is used only when nobody has specified a microphone.
    fn known(&self) -> bool {
        self.singers.iter().any(|s| s.0.is_some())
    }
    /// The part used on screen: that of the first singer using this microphone. Microphones nobody
    /// is using are not shown.
    fn shown(&self, mic: &str, part: Part) -> Option<Part> {
        if self.relay && self.of(mic).any(|x| x.1 == part) {
            Some(part)
        } else if self.known() {
            self.of(mic).next().map(|x| x.1)
        } else {
            Some(part)
        }
    }
    fn scores(&self, results: Vec<kara_audio::MicResult>) -> Vec<SingerScore> {
        if !self.known() {
            return results
                .into_iter()
                .map(|r| SingerScore { singer: None, part: r.part, score: r.result })
                .collect();
        }
        let mut v: Vec<_> = results
            .iter()
            .flat_map(|r| {
                self.of(&r.mic_id)
                    .filter(|(_, p)| !self.relay || *p == r.part)
                    .map(|(i, part)| SingerScore { singer: Some(i), part, score: r.result.clone() })
            })
            .collect();
        v.sort_by_key(|s| s.singer);
        v
    }
}
#[derive(Clone)]
pub struct Native {
    has_output: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    tx: broadcast::Sender<AudioEvent>,
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> SvcResult<T> + Send + 'static,
) -> SvcResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(ApiError::new(ErrorCode::Internal, e.to_string())))
}
impl Native {
    pub async fn open(settings: &AudioSettings) -> Arc<Self> {
        let me = Self {
            has_output: Default::default(),
            state: Arc::new(Mutex::new(State {
                engine: None,
                settings: settings.clone(),
                recording: false,
                speakers: HashSet::new(),
                cast: Cast::default(),
            })),
            tx: broadcast::channel(1024).0,
        };
        let _ = me.devices().await;
        Arc::new(me)
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn engine(&self) -> Option<Arc<Engine>> {
        self.lock().engine.clone()
    }
    /// Creates the engine on first use and forwards its events on one thread.
    fn ensure(&self) -> SvcResult<Arc<Engine>> {
        let mut g = self.lock();
        if let Some(e) = &g.engine {
            return Ok(e.clone());
        }
        let e = Arc::new(Engine::new(&g.settings)?);
        let (rx, me) = (e.events(), self.clone());
        std::thread::Builder::new()
            .name("audio-events".into())
            .spawn(move || {
                for ev in rx {
                    me.forward(ev);
                }
            })
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        g.engine = Some(e.clone());
        Ok(e)
    }
    /// Remembers the current values, to be reused when the device is reopened.
    fn edit_mic(&self, id: &str, f: impl FnOnce(&mut MicConfig)) {
        if let Some(m) = self.lock().settings.mics.iter_mut().find(|m| m.id == id) {
            f(m);
        }
    }
    fn stop_recording(&self) -> Option<NativeRecording> {
        let e = {
            let mut g = self.lock();
            if !std::mem::take(&mut g.recording) {
                return None;
            }
            g.engine.clone()?
        };
        e.stop_recording().inspect_err(|e| tracing::warn!("recording: {e}")).ok().map(|r| {
            NativeRecording {
                rate: r.rate,
                keys: r.keys,
                voices: r
                    .voices
                    .into_iter()
                    .map(|v| NativeVoice { mic_id: v.mic_id, path: v.path, heard_ms: v.heard_ms })
                    .collect(),
            }
        })
    }
    fn discard_recording(&self) {
        for v in self.stop_recording().into_iter().flat_map(|r| r.voices) {
            let _ = std::fs::remove_file(v.path);
        }
    }
    fn forward(&self, e: Ev) {
        let cast = self.lock().cast.clone();
        let out = match e {
            Ev::Pitch { mic_id, part, frames } => {
                let Some(part) = cast.shown(&mic_id, part) else { return };
                AudioEvent::Pitch { part, frames }
            }
            Ev::Live { mic_id, mut score } => {
                let Some(part) = cast.shown(&mic_id, score.part) else { return };
                score.part = part;
                AudioEvent::Live(score)
            }
            Ev::Position { position_ms, playing } => AudioEvent::Position { position_ms, playing },
            Ev::Ended { results } => {
                AudioEvent::Ended { scores: cast.scores(results), recording: self.stop_recording() }
            }
            Ev::Feedback { mic_id, active, hz, reduced_db } => {
                AudioEvent::Feedback { mic_id, active, hz, reduced_db }
            }
            Ev::DeviceLost { device_id, input, fallback } => {
                let kind = if input { "input" } else { "output" };
                // The backing track continues when a microphone disconnects, and also when there
                // are replacement speakers.
                AudioEvent::DeviceLost {
                    message: format!(
                        "{kind} device {device_id} lost{}",
                        fallback.as_deref().map(|f| format!(", using {f}")).unwrap_or_default()
                    ),
                    pause: !input && fallback.is_none(),
                }
            }
            Ev::DeviceRestored { device_id, input } => {
                if !input {
                    self.has_output.store(true, Relaxed);
                }
                AudioEvent::DeviceRestored {
                    message: format!(
                        "{} device {device_id} restored",
                        if input { "input" } else { "output" }
                    ),
                }
            }
            Ev::Error { message } => AudioEvent::Warning { message },
        };
        let _ = self.tx.send(out);
    }
}
#[async_trait]
impl NativeAudio for Native {
    fn available(&self) -> bool {
        self.has_output.load(Relaxed)
    }
    async fn devices(&self) -> SvcResult<Vec<AudioDevice>> {
        let v = blocking(|| Ok(kara_audio::list_devices())).await?;
        self.has_output.store(v.iter().any(|d| !d.input), Relaxed);
        Ok(v)
    }
    async fn calibrate(
        &self,
        settings: AudioSettings,
        mic: Option<String>,
    ) -> SvcResult<Calibration> {
        let me = self.clone();
        blocking(move || {
            // In exclusive mode a device can only be opened once, so borrow it while the engine is
            // open and restore it after measuring.
            let c = match me.engine() {
                Some(e) => {
                    let old = me.lock().settings.clone();
                    let r = e
                        .configure(&settings)
                        .and_then(|_| e.calibrate(mic.as_deref(), CALIBRATION_DB));
                    if let Err(x) = e.configure(&old) {
                        tracing::error!("restore audio settings: {x}");
                    }
                    r
                }
                None => kara_audio::calibrate(&settings, mic.as_deref(), CALIBRATION_DB),
            }?;
            Ok(Calibration { round_trip_ms: c.round_trip_ms, confidence: c.confidence })
        })
        .await
    }
    async fn configure(&self, a: &AudioSettings) -> SvcResult<()> {
        let (me, a) = (self.clone(), a.clone());
        blocking(move || {
            me.lock().settings = a.clone();
            match me.engine() {
                Some(e) => Ok(e.configure(&a)?),
                None => me.ensure().map(|_| ()),
            }
        })
        .await
    }
    async fn load(&self, s: StageLoad) -> SvcResult<()> {
        let me = self.clone();
        blocking(move || {
            let e = me.ensure()?;
            me.discard_recording();
            let paths = SongPaths { f0: s.f0, ..SongPaths::from_song(&s.dir, &s.song) };
            let empty = Chart {
                version: PACKAGE_VERSION,
                song_id: s.song.id.clone(),
                lines: vec![],
                notes: vec![],
                offset_ms: 0,
                beats_ms: vec![],
                downbeats_ms: vec![],
            };
            let cast = Cast::new(&s.singers, s.song.parts > 1, s.relay);
            e.set_singers(cast.parts(), s.difficulty);
            me.lock().cast = cast;
            e.set_scoring(s.scoring);
            e.load(paths, s.chart.as_ref().unwrap_or(&empty))?;
            Ok(())
        })
        .await
    }
    fn set_chart(&self, s: StageLoad) {
        let (Some(e), Some(chart)) = (self.engine(), &s.chart) else { return };
        e.set_chart(&SongPaths { f0: s.f0, ..SongPaths::from_song(&s.dir, &s.song) }, chart);
    }
    fn set_transport(&self, t: &Transport) {
        if let Some(e) = self.engine() {
            e.set_transport(t);
        }
    }
    fn set_mics(&self, mics: &[MicConfig]) {
        self.lock().settings.mics = mics.to_vec();
        if let Some(e) = self.engine()
            && let Err(x) = e.set_mics(mics)
        {
            tracing::warn!("microphones: {x}");
        }
    }
    fn set_mic_fx(&self, mic: &str, fx: &VoiceFx) {
        self.edit_mic(mic, |m| m.fx = fx.clone());
        if let Some(e) = self.engine()
            && let Err(x) = e.set_mic_fx(mic, fx)
        {
            tracing::warn!("microphone effect: {x}");
        }
    }
    fn set_mic_gain(&self, mic: &str, gain_db: f32) {
        self.edit_mic(mic, |m| m.gain_db = gain_db);
        if let Some(e) = self.engine()
            && let Err(x) = e.set_mic_gain(mic, gain_db)
        {
            tracing::warn!("microphone gain: {x}");
        }
    }
    fn add_phone_mic(&self, mic: &str, label: &str) -> SvcResult<Box<dyn PhoneMicFeed>> {
        let e = self.ensure()?;
        let feed = e.add_external_mic(mic, label, None)?;
        let on = self.lock().speakers.contains(mic);
        e.set_mic_speaker(mic, on.then_some(kara_audio::SPEAKER_DB))?;
        Ok(Box::new(Feed(feed)))
    }
    fn set_mic_speaker(&self, mic: &str, on: bool) -> SvcResult<()> {
        {
            let mut g = self.lock();
            if on {
                g.speakers.insert(mic.into());
            } else {
                g.speakers.remove(mic);
            }
        }
        match self.engine().map(|e| e.set_mic_speaker(mic, on.then_some(kara_audio::SPEAKER_DB))) {
            // A phone that has not connected yet; the setting is applied when it connects.
            None | Some(Ok(()) | Err(kara_audio::Error::DeviceNotFound(_))) => Ok(()),
            Some(Err(e)) => Err(e.into()),
        }
    }
    fn set_singers(&self, singers: &[SingerSlot], difficulty: Difficulty) {
        let parts = {
            let mut g = self.lock();
            g.cast = Cast::new(singers, g.cast.duet, g.cast.relay);
            g.cast.parts()
        };
        if let Some(e) = self.engine() {
            e.set_singers(parts, difficulty);
        }
    }
    fn status(&self) -> Option<AudioStatus> {
        let e = self.engine()?;
        let s = e.status();
        let levels = e
            .mic_levels()
            .into_iter()
            .map(|l| MicLevel {
                mic_id: l.mic_id,
                rms_db: l.rms_db,
                peak_db: l.peak_db,
                midi: l.midi,
            })
            .collect();
        Some(AudioStatus {
            monitor: self.lock().settings.monitor,
            output: s.output.map(|o| o.name),
            inputs: s.inputs.into_iter().map(|i| i.name).collect(),
            missing: s.missing,
            output_latency_ms: s.output_latency_ms,
            mic_latency_ms: s.mic_latency_ms,
            round_trip_ms: s.round_trip_ms,
            calibrated: s.calibrated,
            voice_change_audible: s.voice_change_audible,
            voice_change_latency_ms: s.voice_change_latency_ms,
            underruns: s.underruns as f64,
            levels,
        })
    }
    fn set_recording(&self, plan: Option<RecordPlan>) {
        let (Some(p), Some(e)) = (plan, self.engine()) else { return self.discard_recording() };
        e.set_recorded_mics(p.mics.as_deref());
        if self.lock().recording {
            return;
        }
        match e.start_recording(&RecordOptions { dir: p.dir, name: p.name }) {
            Ok(()) => self.lock().recording = true,
            Err(x) => tracing::warn!("recording: {x}"),
        }
    }
    fn stop(&self) {
        if let Some(e) = self.engine() {
            e.unload();
        }
        self.discard_recording();
    }
    fn close(&self) {
        self.stop();
        // The engine waits for the event thread when it ends, so the lock must not be held.
        let e = self.lock().engine.take();
        drop(e);
    }
    fn subscribe(&self) -> broadcast::Receiver<AudioEvent> {
        self.tx.subscribe()
    }
}
struct Feed(kara_audio::ExternalMic);
impl PhoneMicFeed for Feed {
    fn clock_ms(&self) -> f64 {
        kara_audio::clock_ns() as f64 / 1e6
    }
    fn push(&mut self, samples: &[f32], rate: u32, index: u64, at_ms: Option<f64>) {
        let at_ns = at_ms.filter(|t| *t >= 0.0).map(|t| (t * 1e6) as u64);
        if let Err(e) = self.0.push(samples, rate, kara_audio::Capture { index, at_ns }) {
            tracing::debug!("phone microphone: {e}");
        }
    }
    fn quality(&self) -> PhoneMicQuality {
        let s = self.0.status();
        PhoneMicQuality {
            latency_ms: s.latency_ms,
            jitter_ms: s.jitter_ms,
            concealed_ms: s.concealed_ms,
        }
    }
    fn attached(&self) -> bool {
        self.0.attached()
    }
}
/// Calibration volume: clearly audible without startling anyone.
const CALIBRATION_DB: f32 = -18.0;

#[cfg(test)]
mod tests {
    use super::*;
    fn cast(duet: bool, v: &[(&str, Part)]) -> Cast {
        Cast {
            duet,
            relay: false,
            singers: v.iter().map(|(m, p)| ((!m.is_empty()).then(|| m.to_string()), *p)).collect(),
        }
    }
    fn result(mic: &str, total: f32) -> kara_audio::MicResult {
        let chart = Chart {
            version: 1,
            song_id: "s".into(),
            lines: vec![],
            notes: vec![],
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        };
        kara_audio::MicResult {
            mic_id: mic.into(),
            part: Part::All,
            result: ScoreResult {
                total,
                ..kara_dsp::Scorer::new(&chart, Part::All, 0, Difficulty::Normal).finish()
            },
        }
    }
    fn totals(c: &Cast, r: Vec<kara_audio::MicResult>) -> Vec<(Option<usize>, Part, f32)> {
        c.scores(r).into_iter().map(|s| (s.singer, s.part, s.score.total)).collect()
    }

    #[test]
    fn everybody_sings_all_of_a_solo_song() {
        let c = cast(false, &[("m1", Part::A), ("m2", Part::B)]);
        assert_eq!(
            c.parts(),
            HashMap::from([("m1".into(), vec![Part::All]), ("m2".into(), vec![Part::All])])
        );
        assert_eq!((c.shown("m2", Part::All), c.shown("m3", Part::All)), (Some(Part::B), None));
        // Microphones nobody is using do not count toward scores
        assert_eq!(
            totals(&c, vec![result("m2", 50.0), result("m3", 0.0), result("m1", 90.0)]),
            [(Some(0), Part::A, 90.0), (Some(1), Part::B, 50.0)]
        );
    }
    #[test]
    fn parts_of_a_duet() {
        assert_eq!(
            cast(true, &[("m1", Part::A), ("m2", Part::B)]).parts(),
            HashMap::from([("m1".into(), vec![Part::A]), ("m2".into(), vec![Part::B])])
        );
        assert_eq!(
            cast(true, &[("m1", Part::B)]).parts(),
            HashMap::from([("m1".into(), vec![Part::All])]),
            "one singer sings all of it"
        );
    }
    #[test]
    fn one_microphone_for_two_gives_one_score() {
        let c = cast(true, &[("m1", Part::A), ("m1", Part::B)]);
        assert_eq!(c.parts(), HashMap::from([("m1".into(), vec![Part::All])]));
        assert_eq!(
            totals(&c, vec![result("m1", 70.0)]),
            [(Some(0), Part::A, 70.0), (Some(1), Part::B, 70.0)]
        );
    }
    #[test]
    fn a_relay_on_one_microphone_scores_everybody() {
        let c = Cast {
            relay: true,
            ..cast(false, &[("m1", Part::A), ("m1", Part::B), ("m2", Part::C)])
        };
        assert_eq!(
            c.parts(),
            HashMap::from([("m1".into(), vec![Part::A, Part::B]), ("m2".into(), vec![Part::C])])
        );
        let of = |mic, part, total| kara_audio::MicResult { part, ..result(mic, total) };
        assert_eq!(
            totals(
                &c,
                vec![of("m1", Part::B, 60.0), of("m2", Part::C, 70.0), of("m1", Part::A, 50.0)]
            ),
            [(Some(0), Part::A, 50.0), (Some(1), Part::B, 60.0), (Some(2), Part::C, 70.0)]
        );
        assert_eq!(
            (c.shown("m1", Part::B), c.shown("m1", Part::A)),
            (Some(Part::B), Some(Part::A))
        );
    }
    #[test]
    fn without_an_assignment_the_engine_decides() {
        assert_eq!(
            totals(&cast(false, &[("", Part::A)]), vec![result("m1", 60.0)]),
            [(None, Part::All, 60.0)]
        );
    }
}
