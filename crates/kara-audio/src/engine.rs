//! The engine with real devices.
//!
//! Playback commands go straight from the caller to the deck and analysis threads. Everything that
//! touches a device happens on one supervisor thread, which also notices lost devices, falls back to
//! the default one and returns to the configured one when it is plugged in again.

use crate::analysis::{Analysis, Msg, Slot, real_judge};
use crate::calibrate::{Calibration, Listening, test_signal};
use crate::control::{Commands, Control, DeckCmd};
use crate::deck::{AHEAD, Deck, Pump};
use crate::device::{Backend, Fault, Hardware, Lost, Open, OutputRequest, StreamInfo};
use crate::events::{AudioEvent, Bus, MicLevel};
use crate::external::{EXTERNAL_DEVICE, ExternalMic, ExternalStatus, Net, NetRx, external_link};
use crate::mic::mic_link;
use crate::record::{RecordOptions, Recorded, Recorder, Session, SharedVoices, Voice};
use crate::render::{MicChannel, MicSet, MicSource, RenderCore, ToRender, Trash, mic_gain};
use crate::shared::{MONITOR_FULL, MONITOR_OFF, Shared, now_ns};
use crate::source::{SongAudio, SongPaths};
use crate::{Error, MAX_MICS, Result, SAMPLE_RATE};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use kara_core::{AudioSettings, Chart, Difficulty, MicConfig, Part, Transport, UnixMs, VoiceFx};
use kara_dsp::voice::{VoiceGuide, replaces_voice};
use rtrb::RingBuffer;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The native stage. All methods may be called from any thread and return without waiting for audio,
/// except those that open files or devices.
pub trait StageAudio: Send + Sync {
    /// Opens the stems and stops at the start of the song. Decoding continues in the background.
    fn load(&self, song: SongPaths, chart: &Chart) -> Result<()>;
    fn unload(&self);
    fn play(&self);
    fn pause(&self);
    /// Exact, unlike `set_transport`, which ignores small differences.
    fn seek(&self, position_ms: f64);
    /// Applies everything in the transport. The position only causes a seek when it was moved on
    /// purpose, i.e. by more than 120 ms compared to what the previous transport predicted.
    fn set_transport(&self, t: &Transport);
    /// Reopens devices only if a device, channel or microphone changed; anything else is live.
    fn set_mics(&self, mics: &[MicConfig]) -> Result<()>;
    /// Takes effect within milliseconds, without clicks. Fine to call for every move of a slider.
    fn set_mic_fx(&self, mic_id: &str, fx: &VoiceFx) -> Result<()>;
    fn set_mic_gain(&self, mic_id: &str, gain_db: f32) -> Result<()>;
    /// Microphone id → parts. Several people may share a microphone: each part is judged on its own
    /// lines. Unlisted microphones are assigned automatically. Parts that stay keep their score.
    fn set_singers(&self, parts: HashMap<String, Vec<Part>>, difficulty: Difficulty);
    /// Stops now and sends `Ended` with the results so far.
    fn finish(&self);
    /// What is audible at this moment.
    fn position_ms(&self) -> f64;
    /// Every call returns an independent receiver of all events from now on.
    fn events(&self) -> Receiver<AudioEvent>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct EngineStatus {
    /// `None` when no playback device could be opened. The engine keeps trying.
    pub output: Option<StreamInfo>,
    pub inputs: Vec<StreamInfo>,
    /// Configured devices that are not available right now.
    pub missing: Vec<String>,
    /// Attached with `add_external_mic`.
    pub external: Vec<ExternalStatus>,
    pub output_latency_ms: f32,
    pub mic_latency_ms: f32,
    /// Used for scoring: the calibrated value if there is one, otherwise the sum of the two above.
    pub round_trip_ms: f32,
    pub calibrated: bool,
    /// Tune and voice change replace the singer's own voice, so they are only heard with
    /// `MonitorMode::Software`. Recordings have no effects at all, see `take`.
    pub voice_change_audible: bool,
    /// Extra delay of the monitored voice while tune or voice change is on, 0 otherwise.
    pub voice_change_latency_ms: f32,
    /// Share of the available time the callback needs, recent maximum.
    pub callback_load: f32,
    pub underruns: u64,
    pub mic_resyncs: u64,
    pub dropped_taps: u64,
}

#[derive(Default, Clone)]
struct Streams {
    output: Option<StreamInfo>,
    inputs: Vec<StreamInfo>,
    missing: Vec<String>,
    external: Vec<(String, String, bool, Arc<Net>)>,
}

/// A microphone that arrives through [`ExternalMic`].
struct External {
    token: u64,
    id: String,
    label: String,
    part: Option<Part>,
    level: Level,
    net: Arc<Net>,
}
#[derive(Clone)]
struct Level {
    gain: f32,
    enabled: bool,
    fx: VoiceFx,
    /// Level in the speakers, or 0.
    speaker: f32,
}
impl Level {
    fn gain(&self) -> f32 {
        if self.enabled { self.gain } else { 0.0 }
    }
}
type NewMic = Box<(String, String, Option<Part>, u64, NetRx, Arc<Net>)>;

enum DeviceCmd {
    Configure(Box<AudioSettings>, Sender<Result<()>>),
    Mics(Vec<MicConfig>, Sender<Result<()>>),
    Fx(String, VoiceFx),
    Gain(String, f32),
    Speaker(String, f32),
    Attach(NewMic, Sender<Result<()>>),
    Detach(u64),
    Guide(Arc<VoiceGuide>),
    /// Plays the signal; the reply arrives once it is queued.
    Test(Vec<f32>, Sender<Result<()>>),
}

struct Inner {
    shared: Arc<Shared>,
    control: Mutex<Control>,
    deck: Sender<DeckCmd>,
    analysis: Sender<Msg>,
    device: Sender<DeviceCmd>,
    bus: Bus,
    levels: Arc<Mutex<Vec<MicLevel>>>,
    streams: Arc<Mutex<Streams>>,
    options: Mutex<Options>,
    voices: SharedVoices,
    recorder: Mutex<Option<Recorder>>,
    song: Arc<Mutex<Option<Arc<SongAudio>>>>,
    calibrating: Mutex<()>,
    next_token: AtomicU64,
}
#[derive(Clone, Copy)]
struct Options {
    fill_in: bool,
    cancel_bleed: bool,
    scoring: bool,
}
impl Options {
    fn msg(self) -> Msg {
        Msg::Options {
            fill_in: self.fill_in,
            cancel_bleed: self.cancel_bleed,
            scoring: self.scoring,
        }
    }
}

pub struct Engine {
    inner: Arc<Inner>,
    threads: Vec<JoinHandle<()>>,
    /// Dropping it stops the worker threads.
    alive: Option<Sender<()>>,
}

fn unix() -> UnixMs {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}
/// A panic elsewhere must not take the controls away.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    /// Starts all threads and tries to open the devices. Without a usable playback device the engine
    /// still starts, reports it through `status` and keeps looking for one.
    pub fn new(settings: &AudioSettings) -> Result<Self> {
        Self::with_backend(settings, Box::new(Hardware))
    }
    fn with_backend(settings: &AudioSettings, backend: Box<dyn Backend>) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let (block_tx, block_rx) = RingBuffer::new(AHEAD);
        let (inbox, inbox_rx) = RingBuffer::new(64);
        let (trash_tx, trash) = RingBuffer::new(128);
        let (test, test_rx) = RingBuffer::new(SAMPLE_RATE as usize * 6);
        // Half a second of slack for the analysis thread.
        let (tap_tx, tap_rx) = RingBuffer::new(384);
        let bus = Bus::default();
        let core = Box::new(RenderCore::new(
            shared.clone(),
            block_rx,
            inbox_rx,
            trash_tx,
            test_rx,
            tap_tx,
        ));
        let analysis = Analysis::new(shared.clone(), tap_rx, bus.clone(), real_judge());
        let levels = analysis.levels.clone();
        let (alive_tx, alive) = bounded::<()>(0);
        let (deck_tx, deck_rx) = unbounded();
        let (analysis_tx, analysis_rx) = unbounded();
        let (device_tx, device_rx) = unbounded();
        let streams = Arc::new(Mutex::new(Streams::default()));
        let voices = SharedVoices::default();
        let song = Arc::new(Mutex::new(None));
        let options =
            Options { fill_in: false, cancel_bleed: settings.cancel_bleed, scoring: true };
        let inner = Arc::new(Inner {
            control: Mutex::new(Control::new(shared.clone())),
            shared: shared.clone(),
            deck: deck_tx,
            analysis: analysis_tx.clone(),
            device: device_tx,
            bus: bus.clone(),
            levels,
            streams: streams.clone(),
            options: Mutex::new(options),
            voices: voices.clone(),
            recorder: Mutex::new(None),
            song: song.clone(),
            calibrating: Mutex::new(()),
            next_token: AtomicU64::new(1),
        });
        let supervisor = Supervisor {
            backend,
            shared: shared.clone(),
            bus,
            analysis: analysis_tx,
            streams,
            voices,
            song,
            settings: settings.clone(),
            core: Some(core),
            home: unbounded(),
            lost: unbounded(),
            token: 0,
            output: None,
            inputs: vec![],
            externals: vec![],
            placed: 0,
            memory: HashMap::new(),
            epoch: 0,
            inbox,
            pending: VecDeque::new(),
            trash,
            test,
            missing_output: false,
            missing_inputs: vec![],
            last_look: Instant::now(),
            last_position: Instant::now(),
            reported: false,
        };
        let engine = Self {
            threads: vec![
                spawn("kara-deck", {
                    let alive = alive.clone();
                    let shared = shared.clone();
                    move || deck_thread(shared, block_tx, deck_rx, alive)
                })?,
                spawn("kara-analysis", {
                    let alive = alive.clone();
                    move || analysis_thread(analysis, analysis_rx, alive)
                })?,
                spawn("kara-devices", move || supervisor.run(device_rx, alive))?,
            ],
            inner,
            alive: Some(alive_tx),
        };
        // A microphone left at home must not keep the machine from starting; `status` lists it.
        if let Err(e) = engine.configure(settings) {
            tracing::warn!("not all devices are available: {e}");
        }
        Ok(engine)
    }
    fn known(&self, mic_id: &str) -> Result<()> {
        lock(&self.inner.voices)
            .find(mic_id)
            .map(|_| ())
            .ok_or_else(|| Error::DeviceNotFound(mic_id.into()))
    }
    fn ask(&self, make: impl FnOnce(Sender<Result<()>>) -> DeviceCmd) -> Result<()> {
        let (tx, rx) = bounded(1);
        self.inner.device.send(make(tx)).map_err(|_| Error::Stopped)?;
        rx.recv().map_err(|_| Error::Stopped)?
    }
    /// Applies changed settings. Devices are reopened only if something about them changed. The error
    /// describes the first device that could not be opened; the rest is applied regardless.
    pub fn configure(&self, s: &AudioSettings) -> Result<()> {
        let i = &self.inner;
        i.shared.master.set(if s.master.is_finite() { s.master.clamp(0.0, 1.5) } else { 0.9 });
        i.shared
            .calibrated_ms
            .set(s.round_trip_ms.filter(|v| (0.0..1000.0).contains(v)).unwrap_or(f32::NAN));
        lock(&i.control).set_monitor(s.monitor);
        i.shared.set_guard(s.feedback_guard);
        {
            let mut o = lock(&i.options);
            o.cancel_bleed = s.cancel_bleed;
            let _ = i.analysis.send(o.msg());
            let _ = i.analysis.send(Msg::Shared(s.mic_wiring.is_some_and(|w| w.shared())));
        }
        match self.ask(|tx| DeviceCmd::Configure(Box::new(s.clone()), tx)) {
            // Having no playback device is a state, not a failure to configure.
            Err(Error::DeviceUnavailable(e) | Error::DeviceNotFound(e))
                if self.status().output.is_none() =>
            {
                tracing::error!("no playback device: {e}");
                Ok(())
            }
            r => r,
        }
    }
    /// Adds a microphone whose sound arrives through [`ExternalMic::push`], e.g. from a phone. It is
    /// scored, recorded and given effects like any other; the others are not interrupted. An entry
    /// with the same id in the settings provides gain and effects. Dropping the returned end removes
    /// it; adding the same id again replaces it and continues its score.
    ///
    /// It is not heard in the speakers until [`set_mic_speaker`](Self::set_mic_speaker). `part` is
    /// what it sings unless `set_singers` says otherwise.
    pub fn add_external_mic(
        &self,
        id: &str,
        label: &str,
        part: Option<Part>,
    ) -> Result<ExternalMic> {
        let token = self.inner.next_token.fetch_add(1, Relaxed);
        let device = self.inner.device.clone();
        let detach = Box::new(move || drop(device.send(DeviceCmd::Detach(token))));
        let (mic, rx, net) = external_link(id, Some(detach));
        self.ask(|tx| {
            DeviceCmd::Attach(Box::new((id.into(), label.into(), part, token, rx, net)), tx)
        })?;
        Ok(mic)
    }
    /// Lets an external microphone be heard at `level_db`, or only be scored and recorded. A phone near
    /// the speakers can howl; `AudioSettings::feedback_guard` leaves more room but cannot prevent it
    /// at any level, so start at [`SPEAKER_DB`](crate::SPEAKER_DB). `MonitorMode::Off` silences it
    /// as well.
    pub fn set_mic_speaker(&self, mic_id: &str, level_db: Option<f32>) -> Result<()> {
        self.known(mic_id)?;
        self.inner
            .device
            .send(DeviceCmd::Speaker(mic_id.into(), level_db.map_or(0.0, mic_gain)))
            .map_err(|_| Error::Stopped)
    }
    /// Gives the loaded song another chart without interrupting it. The score starts over, and only
    /// what is sung from now on counts.
    pub fn set_chart(&self, song: &SongPaths, chart: &Chart) {
        let i = &self.inner;
        if lock(&i.song).is_none() {
            return;
        }
        let guide = Arc::new(VoiceGuide::new(Some(chart), song.musical_key.as_deref(), song.bpm));
        i.run(lock(&i.control).chart(chart, song.f0.clone()));
        let _ = i.device.send(DeviceCmd::Guide(guide));
    }
    pub fn set_scoring(&self, on: bool) {
        let mut o = lock(&self.inner.options);
        o.scoring = on;
        let _ = self.inner.analysis.send(o.msg());
    }
    pub fn status(&self) -> EngineStatus {
        let s = &self.inner.shared;
        let Streams { output, inputs, missing, external } = lock(&self.inner.streams).clone();
        let software = s.monitor.load(Relaxed) == MONITOR_FULL;
        let heard =
            |v: &Voice| software && external.iter().find(|e| e.0 == v.id).is_none_or(|e| e.2);
        let shifting =
            lock(&self.inner.voices).list.iter().any(|v| heard(v) && replaces_voice(&v.fx));
        let now = now_ns();
        EngineStatus {
            voice_change_audible: software,
            voice_change_latency_ms: if shifting {
                kara_dsp::voice::REPLACE_LATENCY_MS
            } else {
                0.0
            },
            output,
            inputs,
            missing,
            external: external
                .into_iter()
                .map(|(id, label, speaker, net)| ExternalStatus {
                    speaker,
                    ..net.status(id, label, now)
                })
                .collect(),
            output_latency_ms: s.output_latency_ms.get(),
            mic_latency_ms: s.mic_latency_ms.get(),
            round_trip_ms: s.round_trip_ms(),
            calibrated: s.calibrated_ms.get().is_finite(),
            callback_load: s.callback_load.get(),
            underruns: s.underruns.load(Relaxed),
            mic_resyncs: s.mic_resyncs.load(Relaxed),
            dropped_taps: s.tap_drops.load(Relaxed),
        }
    }
    /// For level meters. Works whenever a playback device is open, also without a song.
    pub fn mic_levels(&self) -> Vec<MicLevel> {
        lock(&self.inner.levels).clone()
    }
    /// Measures the round trip through speaker, air and microphone: pauses playback and plays about
    /// three seconds of chirps. A result with a confidence of at least 0.5 is used from then on; the
    /// caller should also store it in `AudioSettings::round_trip_ms`. A phone can be used as well,
    /// and is when there is no other microphone; its own delay is taken out of the result.
    pub fn calibrate(&self, mic_id: Option<&str>, level_db: f32) -> Result<Calibration> {
        let i = &self.inner;
        let Ok(_only_one) = i.calibrating.try_lock() else {
            return Err(Error::Calibration("already running".into()));
        };
        let (key, external) = {
            let external: Vec<String> =
                lock(&i.streams).external.iter().map(|e| e.0.clone()).collect();
            let v = lock(&i.voices);
            let mic = match mic_id {
                Some(id) => v.find(id).ok_or_else(|| Error::DeviceNotFound(id.into()))?,
                None => v
                    .list
                    .iter()
                    .find(|m| !external.contains(&m.id))
                    .or(v.list.first())
                    .ok_or_else(|| Error::Calibration("no microphone is open".into()))?,
            };
            (mic.key, external.contains(&mic.id))
        };
        if self.status().output.is_none() {
            return Err(Error::DeviceUnavailable("no playback device".into()));
        }
        self.pause();
        // Monitoring would feed the chirps back.
        let monitor = i.shared.monitor.swap(MONITOR_OFF, Relaxed);
        let result = (|| {
            let (tx, rx) = unbounded();
            i.analysis.send(Msg::Listen(tx)).map_err(|_| Error::Stopped)?;
            let signal = test_signal(level_db);
            let total = signal.len();
            // Let the reverb and the last bars of music die away.
            std::thread::sleep(Duration::from_millis(400));
            self.ask(|tx| DeviceCmd::Test(signal, tx))?;
            let deadline =
                Instant::now() + Duration::from_secs_f64(total as f64 / SAMPLE_RATE as f64 + 2.0);
            let mut heard = Listening::new(key, total);
            while !heard.push(
                &*rx.recv_deadline(deadline)
                    .map_err(|_| Error::Calibration("audio stopped".into()))?,
            ) {}
            heard.result(&i.shared, external)
        })();
        i.shared.monitor.store(monitor, Relaxed);
        let c = result?;
        if c.confidence >= 0.5 {
            i.shared.calibrated_ms.set(c.round_trip_ms);
        }
        Ok(c)
    }
    /// Records every microphone until `stop_recording`, each into a file of its own and at the place
    /// in the song that the singer was hearing. What is sung again replaces what was there, pauses
    /// leave nothing behind. Changing the speed, or loading another song, starts over.
    pub fn start_recording(&self, o: &RecordOptions) -> Result<()> {
        let i = &self.inner;
        let mut slot = lock(&i.recorder);
        if slot.is_some() {
            return Err(Error::Recording("already recording".into()));
        }
        let (r, tx) =
            Recorder::start(Session::new(o, i.voices.clone(), i.shared.round_trip_ms())?)?;
        i.analysis.send(Msg::Listen(tx)).map_err(|_| Error::Stopped)?;
        *slot = Some(r);
        Ok(())
    }
    /// Records only these microphones, from now on and also in the next recording. `None` stands for
    /// all. Leaving one out in the middle drops what it recorded so far.
    pub fn set_recorded_mics(&self, ids: Option<&[String]>) {
        lock(&self.inner.voices).record_only(ids);
    }
    /// Writes the files, which takes about a second for a whole song.
    pub fn stop_recording(&self) -> Result<Recorded> {
        let r = lock(&self.inner.recorder)
            .take()
            .ok_or_else(|| Error::Recording("not recording".into()))?;
        r.stop()
    }
    /// False also when the writer had to give up, e.g. on a full disk; `stop_recording` says why.
    pub fn recording(&self) -> bool {
        lock(&self.inner.recorder).as_ref().is_some_and(|r| !r.failed())
    }
}
impl Inner {
    fn run(&self, c: Commands) {
        for m in c.analysis {
            let _ = self.analysis.send(m);
        }
        for d in c.deck {
            let _ = self.deck.send(d);
        }
    }
    fn report(&self, c: &Control) {
        self.bus.send(AudioEvent::Position {
            position_ms: c.position(now_ns()),
            playing: self.shared.playing.load(Relaxed),
        });
    }
}

impl StageAudio for Engine {
    fn load(&self, song: SongPaths, chart: &Chart) -> Result<()> {
        let audio = SongAudio::open(&song)?;
        let guide = Arc::new(VoiceGuide::new(Some(chart), song.musical_key.as_deref(), song.bpm));
        let i = &self.inner;
        *lock(&i.song) = Some(audio.clone());
        let mut c = lock(&i.control);
        let cmds = c.load(audio, chart, song.f0, now_ns());
        i.run(cmds);
        i.report(&c);
        let _ = i.device.send(DeviceCmd::Guide(guide));
        Ok(())
    }
    fn unload(&self) {
        *lock(&self.inner.song) = None;
        let cmds = lock(&self.inner.control).unload();
        self.inner.run(cmds);
    }
    fn play(&self) {
        let mut c = lock(&self.inner.control);
        c.set_playing(true, now_ns(), unix());
        self.inner.report(&c);
    }
    fn pause(&self) {
        let mut c = lock(&self.inner.control);
        c.set_playing(false, now_ns(), unix());
        self.inner.report(&c);
    }
    fn seek(&self, position_ms: f64) {
        let mut c = lock(&self.inner.control);
        let cmds = c.seek(position_ms, now_ns(), unix());
        self.inner.run(cmds);
        self.inner.report(&c);
    }
    fn set_transport(&self, t: &Transport) {
        let i = &self.inner;
        {
            let mut o = lock(&i.options);
            if o.fill_in != t.fill_in {
                o.fill_in = t.fill_in;
                let _ = i.analysis.send(o.msg());
            }
        }
        let mut c = lock(&i.control);
        let cmds = c.apply(t, now_ns(), unix());
        i.run(cmds);
        i.report(&c);
    }
    fn set_mics(&self, mics: &[MicConfig]) -> Result<()> {
        self.ask(|tx| DeviceCmd::Mics(mics.to_vec(), tx))
    }
    fn set_mic_fx(&self, mic_id: &str, fx: &VoiceFx) -> Result<()> {
        self.known(mic_id)?;
        self.inner.device.send(DeviceCmd::Fx(mic_id.into(), fx.clone())).map_err(|_| Error::Stopped)
    }
    fn set_mic_gain(&self, mic_id: &str, gain_db: f32) -> Result<()> {
        self.known(mic_id)?;
        self.inner.device.send(DeviceCmd::Gain(mic_id.into(), gain_db)).map_err(|_| Error::Stopped)
    }
    fn set_singers(&self, parts: HashMap<String, Vec<Part>>, difficulty: Difficulty) {
        let _ = self.inner.analysis.send(Msg::Singers(parts, difficulty));
    }
    fn finish(&self) {
        self.pause();
        let _ = self.inner.analysis.send(Msg::Finish);
    }
    fn position_ms(&self) -> f64 {
        lock(&self.inner.control).position(now_ns())
    }
    fn events(&self) -> Receiver<AudioEvent> {
        self.inner.bus.subscribe()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.alive = None;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// Opens the devices from `settings` just for this measurement. Prefer [`Engine::calibrate`] when an
/// engine is already running.
pub fn calibrate(
    settings: &AudioSettings,
    mic_id: Option<&str>,
    level_db: f32,
) -> Result<Calibration> {
    let e = Engine::new(settings)?;
    // Streams need a moment before their timing is steady.
    std::thread::sleep(Duration::from_millis(500));
    e.calibrate(mic_id, level_db)
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .map_err(|e| Error::DeviceUnavailable(e.to_string()))
}

fn deck_thread(
    shared: Arc<Shared>,
    blocks: rtrb::Producer<crate::deck::Block>,
    rx: Receiver<DeckCmd>,
    alive: Receiver<()>,
) {
    #[cfg(windows)]
    crate::win::raise_priority();
    let mut deck = Deck::new(shared, blocks);
    loop {
        for c in rx.try_iter() {
            deck.command(c);
        }
        let wait = match deck.pump() {
            Pump::Idle => 200,
            Pump::Full | Pump::Waiting => 5,
        };
        crossbeam_channel::select! {
            recv(rx) -> c => match c {
                Ok(c) => deck.command(c),
                Err(_) => return,
            },
            recv(alive) -> _ => return,
            default(Duration::from_millis(wait)) => {}
        }
    }
}

fn analysis_thread(mut a: Analysis, rx: Receiver<Msg>, alive: Receiver<()>) {
    loop {
        for m in rx.try_iter() {
            a.handle(m);
        }
        a.step(now_ns());
        if alive.try_recv() == Err(crossbeam_channel::TryRecvError::Disconnected) {
            return;
        }
        // `sleep` uses a high-resolution timer on Windows; channel timeouts do not.
        std::thread::sleep(Duration::from_millis(4));
    }
}

struct Supervisor {
    backend: Box<dyn Backend>,
    shared: Arc<Shared>,
    bus: Bus,
    analysis: Sender<Msg>,
    streams: Arc<Mutex<Streams>>,
    voices: SharedVoices,
    song: Arc<Mutex<Option<Arc<SongAudio>>>>,
    settings: AudioSettings,
    /// The mixer while no stream owns it.
    core: Option<Box<RenderCore>>,
    home: (Sender<Box<RenderCore>>, Receiver<Box<RenderCore>>),
    lost: (Sender<Lost>, Receiver<Lost>),
    token: u64,
    output: Option<Open>,
    inputs: Vec<Open>,
    externals: Vec<External>,
    /// How many of the microphones in the settings found room next to them.
    placed: usize,
    /// How the microphones were set when they left, for when they come back.
    memory: HashMap<String, Level>,
    epoch: u32,
    inbox: rtrb::Producer<ToRender>,
    /// Waiting for room in the inbox, which stays full while there is no playback device.
    pending: VecDeque<ToRender>,
    trash: rtrb::Consumer<Trash>,
    test: rtrb::Producer<f32>,
    /// The configured device is not the one in use.
    missing_output: bool,
    missing_inputs: Vec<String>,
    last_look: Instant,
    last_position: Instant,
    reported: bool,
}

impl Supervisor {
    fn run(mut self, rx: Receiver<DeviceCmd>, alive: Receiver<()>) {
        loop {
            crossbeam_channel::select! {
                recv(rx) -> c => match c {
                    Ok(DeviceCmd::Configure(s, reply)) => { let _ = reply.send(self.configure(*s)); }
                    Ok(DeviceCmd::Mics(m, reply)) => {
                        let old = std::mem::replace(&mut self.settings.mics, m);
                        let r = self.apply_mics(&old, false);
                        self.publish();
                        let _ = reply.send(r);
                    }
                    Ok(DeviceCmd::Attach(new, reply)) => { let _ = reply.send(self.attach(*new)); }
                    Ok(DeviceCmd::Detach(token)) => {
                        if let Some(i) = self.externals.iter().position(|e| e.token == token) {
                            self.detach(i);
                            if self.wanted().count() > self.placed {
                                let _ = self.open_inputs();
                            }
                            self.publish();
                        }
                    }
                    Ok(DeviceCmd::Speaker(id, gain)) => {
                        self.externals.iter_mut().filter(|e| e.id == id).for_each(|e| e.level.speaker = gain);
                        self.update_mics();
                        self.publish();
                    }
                    Ok(DeviceCmd::Fx(id, fx)) => {
                        self.externals.iter_mut().filter(|e| e.id == id).for_each(|e| e.level.fx = fx.clone());
                        self.settings.mics.iter_mut().filter(|m| m.id == id).for_each(|m| m.fx = fx.clone());
                        self.update_mics();
                    }
                    Ok(DeviceCmd::Gain(id, db)) => {
                        self.externals.iter_mut().filter(|e| e.id == id).for_each(|e| e.level.gain = mic_gain(db));
                        self.settings.mics.iter_mut().filter(|m| m.id == id).for_each(|m| m.gain_db = db);
                        self.update_mics();
                    }
                    Ok(DeviceCmd::Guide(g)) => {
                        self.pending.retain(|p| !matches!(p, ToRender::Guide(_)));
                        self.pending.push_back(ToRender::Guide(Some(g)));
                        self.hand_over();
                    }
                    Ok(DeviceCmd::Test(s, reply)) => {
                        let ok = self.test.write_chunk_uninit(s.len()).map(|c| { c.fill_from_iter(s); });
                        let _ = reply.send(ok.map_err(|_| Error::Calibration("test signal already playing".into())));
                    }
                    Err(_) => return,
                },
                recv(alive) -> _ => return,
                default(Duration::from_millis(20)) => {}
            }
            self.tick();
        }
    }
    fn fault(&mut self) -> Fault {
        self.token += 1;
        Fault { tx: self.lost.0.clone(), token: self.token }
    }
    fn configure(&mut self, s: AudioSettings) -> Result<()> {
        let old = std::mem::replace(&mut self.settings, s);
        let s = &self.settings;
        let out_changed = self.output.is_none()
            || (&old.output_device, old.exclusive, old.buffer_frames)
                != (&s.output_device, s.exclusive, s.buffer_frames);
        let force = self.epoch == 0 || old.buffer_frames != s.buffer_frames;
        let a = if out_changed { self.open_output() } else { Ok(()) };
        let b = self.apply_mics(&old.mics, force);
        self.publish();
        a.and(b)
    }
    /// Opens devices if necessary, otherwise only passes on gain and effects.
    fn apply_mics(&mut self, old: &[MicConfig], force: bool) -> Result<()> {
        let devices = |m: &[MicConfig]| {
            m.iter()
                .filter(|m| m.enabled && m.device_id != EXTERNAL_DEVICE)
                .map(|m| (m.id.clone(), m.device_id.clone(), m.channel))
                .collect::<Vec<_>>()
        };
        // Only what was changed: an old copy must not undo a live adjustment.
        for e in &mut self.externals {
            let entry = |m: &[MicConfig]| m.iter().find(|m| m.id == e.id).cloned();
            if let Some(new) = entry(&self.settings.mics).filter(|n| entry(old).as_ref() != Some(n))
            {
                e.level = Level {
                    gain: mic_gain(new.gain_db),
                    enabled: new.enabled,
                    fx: new.fx,
                    speaker: e.level.speaker,
                };
            }
        }
        if force || devices(old) != devices(&self.settings.mics) || !self.missing_inputs.is_empty()
        {
            return self.open_inputs();
        }
        self.update_mics();
        Ok(())
    }
    /// Microphones of this machine that have a place.
    fn devices(&self) -> Vec<MicConfig> {
        self.wanted().take(self.placed).cloned().collect()
    }
    fn wanted(&self) -> impl Iterator<Item = &MicConfig> {
        self.settings.mics.iter().filter(|m| m.enabled && m.device_id != EXTERNAL_DEVICE)
    }
    fn update_mics(&mut self) {
        // (id, gain, speaker, effects)
        let devices = self.devices().into_iter().map(|m| (m.id, mic_gain(m.gain_db), 1.0, m.fx));
        let all: Vec<_> = devices
            .chain(
                self.externals
                    .iter()
                    .map(|e| (e.id.clone(), e.level.gain(), e.level.speaker, e.level.fx.clone())),
            )
            .collect();
        // Only the latest values matter.
        self.pending.retain(|p| {
            !matches!(p, ToRender::Fx { .. } | ToRender::Gain { .. } | ToRender::Speaker { .. })
        });
        for (id, gain, speaker, fx) in all {
            let mut v = lock(&self.voices);
            let key = v.key(&id);
            v.list.iter_mut().filter(|v| v.key == key).for_each(|v| v.fx = fx.clone());
            self.pending.extend([
                ToRender::Gain { key, gain },
                ToRender::Speaker { key, gain: speaker },
                ToRender::Fx { key, fx },
            ]);
        }
        self.hand_over();
    }
    /// Tells everyone else about a change before the callback hears of it. Returns the new epoch.
    fn announce(&mut self, fresh: impl Fn(&str, bool) -> bool) -> u32 {
        self.epoch += 1;
        let devices = self.devices();
        {
            let mut v = lock(&self.voices);
            let all = devices
                .iter()
                .map(|m| (&m.id, &m.fx))
                .chain(self.externals.iter().map(|e| (&e.id, &e.level.fx)));
            v.list = all
                .map(|(id, fx)| Voice { key: v.key(id), id: id.clone(), fx: fx.clone() })
                .collect();
        }
        let slot = |id: &str, part, external| Slot {
            id: id.into(),
            part,
            fresh: fresh(id, external),
            external,
        };
        let slots = devices
            .iter()
            .map(|m| slot(&m.id, None, false))
            .chain(self.externals.iter().map(|e| slot(&e.id, e.part, true)))
            .collect();
        let _ = self.analysis.send(Msg::Mics { epoch: self.epoch, slots });
        self.epoch
    }
    fn attach(
        &mut self,
        (id, label, part, token, rx, net): (String, String, Option<Part>, u64, NetRx, Arc<Net>),
    ) -> Result<()> {
        let config = self.settings.mics.iter().find(|m| m.id == id).cloned();
        if config.as_ref().is_some_and(|m| m.device_id != EXTERNAL_DEVICE) {
            return Err(Error::Invalid(format!("{id} is a microphone of this machine")));
        }
        if let Some(i) = self.externals.iter().position(|e| e.id == id) {
            self.detach(i);
        } else if self.placed + self.externals.len() >= MAX_MICS {
            return Err(Error::TooManyMics(MAX_MICS));
        }
        let before = self.memory.remove(&id);
        let speaker = before.as_ref().map_or(0.0, |b| b.speaker);
        let level = config
            .map(|m| Level { gain: mic_gain(m.gain_db), enabled: m.enabled, fx: m.fx, speaker })
            .or(before);
        let level = level.unwrap_or_else(|| Level {
            gain: 1.0,
            enabled: true,
            fx: VoiceFx::default(),
            speaker,
        });
        let key = lock(&self.voices).key(&id);
        let mut channel = Box::new(MicChannel::new(
            key,
            MicSource::External(Box::new(rx)),
            level.gain(),
            &level.fx,
        ));
        channel.speaker = level.speaker;
        tracing::info!(id, "external microphone attached");
        self.externals.push(External { token, id: id.clone(), label, part, level, net });
        let epoch = self.announce(|m, external| external && m == id);
        self.pending.push_back(ToRender::Attach { epoch, channel });
        self.hand_over();
        self.publish();
        Ok(())
    }
    fn detach(&mut self, i: usize) {
        let e = self.externals.remove(i);
        tracing::info!(id = e.id, "external microphone detached");
        let key = lock(&self.voices).key(&e.id);
        // Nobody has more regular guests than this.
        if self.memory.len() >= 256 {
            self.memory.clear();
        }
        self.memory.insert(e.id, e.level);
        let epoch = self.announce(|_, _| false);
        // Without a playback device nobody empties the queue.
        self.pending
            .retain(|p| !matches!(p, ToRender::Attach { channel, .. } if channel.key == key));
        self.pending.retain(|p| !matches!(p, ToRender::Detach { key: k, .. } if *k == key));
        self.pending.push_back(ToRender::Detach { epoch, key });
        self.hand_over();
    }
    fn publish(&self) {
        let lost_output = self.settings.output_device.iter().filter(|_| self.missing_output);
        *lock(&self.streams) = Streams {
            output: self.output.as_ref().map(|o| o.info.clone()),
            inputs: self.inputs.iter().map(|i| i.info.clone()).collect(),
            missing: lost_output.chain(&self.missing_inputs).cloned().collect(),
            external: self
                .externals
                .iter()
                .map(|e| (e.id.clone(), e.label.clone(), e.level.speaker > 0.0, e.net.clone()))
                .collect(),
        };
    }
    /// Gets the mixer back from a stream that was just dropped.
    fn take_core(&mut self) -> Option<Box<RenderCore>> {
        self.output = None;
        self.core.take().or_else(|| self.home.1.recv_timeout(Duration::from_secs(2)).ok())
    }
    fn try_output(&mut self, id: &str) -> Result<()> {
        let core = self.take_core().ok_or(Error::Stopped)?;
        let fault = self.fault();
        let req = OutputRequest {
            id,
            exclusive: self.settings.exclusive,
            buffer_frames: self.settings.buffer_frames,
        };
        match self.backend.open_output(&req, core, self.home.0.clone(), &self.shared, fault) {
            Ok(o) => {
                tracing::info!(device = o.info.name, rate = o.info.sample_rate, period = o.info.period_frames, mode = ?o.info.mode, "playback open");
                self.shared.headphones.store(self.backend.headphones(&o.info.device_id), Relaxed);
                self.output = Some(o);
                Ok(())
            }
            Err(e) => {
                self.core = self.home.1.recv_timeout(Duration::from_secs(2)).ok();
                Err(e)
            }
        }
    }
    /// The configured device, else the system default.
    fn open_output(&mut self) -> Result<()> {
        self.missing_output = false;
        let wanted = self.settings.output_device.clone();
        let mut result = Ok(());
        if let Some(id) = &wanted {
            match self.try_output(id) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    tracing::warn!("playback device {id}: {e}");
                    self.missing_output = true;
                    result = Err(e);
                }
            }
        }
        match self.backend.default_id(false) {
            Some(id) if Some(&id) != wanted.as_ref() => match self.try_output(&id) {
                Ok(()) => result,
                Err(e) => result.and(Err(e)),
            },
            _ => result.and(Err(Error::DeviceUnavailable("no playback device".into()))),
        }
    }
    fn open_inputs(&mut self) -> Result<()> {
        self.inputs.clear();
        self.missing_inputs.clear();
        self.placed = self.wanted().count().min(MAX_MICS - self.externals.len());
        let mics = self.devices();
        let keys: Vec<u32> = mics.iter().map(|m| lock(&self.voices).key(&m.id)).collect();
        let new = |i: usize, rx| {
            MicChannel::new(keys[i], MicSource::Device(rx), mic_gain(mics[i].gain_db), &mics[i].fx)
        };
        let mut result = Ok(());
        // An empty device id means the system default.
        let resolve = |m: &MicConfig| {
            if m.device_id.is_empty() {
                self.backend.default_id(true)
            } else {
                Some(m.device_id.clone())
            }
        };
        let mut groups: Vec<(String, Vec<usize>)> = vec![];
        for (i, m) in mics.iter().enumerate() {
            match resolve(m) {
                Some(id) => match groups.iter_mut().find(|g| g.0 == id) {
                    Some(g) => g.1.push(i),
                    None => groups.push((id, vec![i])),
                },
                None => result = Err(Error::DeviceNotFound("default microphone".into())),
            }
        }
        let mut channels: Vec<Option<MicChannel>> = mics.iter().map(|_| None).collect();
        for (id, members) in groups {
            let opened = self.backend.input_rate(&id).and_then(|rate| {
                let mut taps = vec![];
                for &i in &members {
                    let (tx, rx) = mic_link(rate);
                    taps.push((mics[i].channel, tx));
                    channels[i] = Some(new(i, rx));
                }
                let fault = self.fault();
                self.backend.open_input(
                    &id,
                    self.settings.buffer_frames,
                    rate,
                    taps,
                    &self.shared,
                    fault,
                )
            });
            match opened {
                Ok(o) => {
                    tracing::info!(device = o.info.name, rate = o.info.sample_rate, period = o.info.period_frames, mode = ?o.info.mode, "capture open");
                    self.inputs.push(o);
                }
                Err(e) => {
                    tracing::warn!("microphone {id}: {e}");
                    // A wrong channel number will not fix itself by waiting for the device.
                    if !matches!(e, Error::Invalid(_)) {
                        self.missing_inputs.push(id);
                    }
                    if result.is_ok() {
                        result = Err(e);
                    }
                }
            }
        }
        // A microphone that failed to open stays in place and is simply silent.
        let channels: Vec<_> = channels
            .into_iter()
            .enumerate()
            .map(|(i, c)| c.unwrap_or_else(|| new(i, mic_link(SAMPLE_RATE).1)))
            .collect();
        let epoch = self.announce(|_, external| !external);
        // An older set still waiting is obsolete.
        self.pending.retain(|p| !matches!(p, ToRender::Mics(_)));
        self.pending.push_back(ToRender::Mics(Box::new(MicSet::new(epoch, channels))));
        self.hand_over();
        result
    }
    fn hand_over(&mut self) {
        // What the callback is done with is freed here.
        while self.trash.pop().is_ok() {}
        while let Some(m) = self.pending.pop_front() {
            if let Err(rtrb::PushError::Full(m)) = self.inbox.push(m) {
                self.pending.push_front(m);
                break;
            }
        }
    }
    fn tick(&mut self) {
        self.hand_over();
        for l in self.lost.1.clone().try_iter() {
            self.on_lost(l);
        }
        if self.last_look.elapsed() > Duration::from_millis(1500) {
            self.look_around();
            self.last_look = Instant::now();
        }
        if self.shared.playing.load(Relaxed)
            && self.last_position.elapsed() >= Duration::from_millis(250)
        {
            self.last_position = Instant::now();
            if let Some(p) = self.shared.clock.at(now_ns()) {
                self.bus.send(AudioEvent::Position { position_ms: p, playing: true });
            }
        }
        let error = lock(&self.song).as_ref().map(|s| s.error().map(str::to_owned));
        match error {
            Some(Some(message)) if !self.reported => {
                self.reported = true;
                self.bus.send(AudioEvent::Error { message });
            }
            Some(None) => self.reported = false,
            _ => {}
        }
    }
    fn on_lost(&mut self, l: Lost) {
        if self.output.as_ref().is_some_and(|o| o.token == l.token) {
            let id = self.output.as_ref().map(|o| o.info.device_id.clone()).unwrap_or_default();
            tracing::warn!("playback device {id} lost: {}", l.reason);
            let _ = self.open_output();
            let now = self.output.as_ref().map(|o| o.info.device_id.clone());
            self.publish();
            // Same device again: only its format was changed in the system settings.
            if now.as_ref() != Some(&id) {
                self.bus.send(AudioEvent::DeviceLost {
                    device_id: id,
                    input: false,
                    fallback: now,
                });
            }
        } else if let Some(i) = self.inputs.iter().position(|o| o.token == l.token) {
            let id = self.inputs[i].info.device_id.clone();
            tracing::warn!("microphone {id} lost: {}", l.reason);
            // Other microphones keep running. This one is silent until it is back.
            self.inputs.remove(i);
            self.missing_inputs.push(id.clone());
            self.publish();
            self.last_look = Instant::now() - Duration::from_secs(1);
            if !self.backend.exists(&id, true) {
                self.bus.send(AudioEvent::DeviceLost {
                    device_id: id,
                    input: true,
                    fallback: None,
                });
            }
        }
    }
    /// Devices that came back, and changes of the system default.
    fn look_around(&mut self) {
        if let Some(id) = self.settings.output_device.clone().filter(|_| self.missing_output) {
            if self.backend.exists(&id, false) && self.open_output().is_ok() {
                self.publish();
                self.bus.send(AudioEvent::DeviceRestored { device_id: id, input: false });
            }
        } else if self.output.is_none() || self.settings.output_device.is_none() {
            let now = self.backend.default_id(false);
            let used = self.output.as_ref().map(|o| o.info.device_id.clone());
            if now.is_some() && now != used && self.open_output().is_ok() {
                self.publish();
                if let Some(device_id) = now {
                    self.bus.send(AudioEvent::DeviceRestored { device_id, input: false });
                }
            }
        }
        if self.missing_inputs.iter().any(|id| self.backend.exists(id, true)) {
            let before = std::mem::take(&mut self.missing_inputs);
            let _ = self.open_inputs();
            self.publish();
            for device_id in before.into_iter().filter(|b| !self.missing_inputs.contains(b)) {
                self.bus.send(AudioEvent::DeviceRestored { device_id, input: true });
            }
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
