//! The engine with all its threads on simulated devices: whatever is played arrives in the
//! simulated microphone 30 ms later at half the level.

use super::*;
use crate::device::{Handle, StreamMode, Taps};
use crate::render::DeviceMix;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const PERIOD: usize = 480;
const AIR: usize = 1440;

#[derive(Default)]
struct World {
    plugged: HashSet<String>,
    air: VecDeque<f32>,
    played: Vec<f32>,
    /// Open microphones by stream token. The playback clock drives them too: two threads on a busy
    /// machine would drift apart far more than any real devices do.
    mics: Vec<(u64, Taps)>,
}
#[derive(Clone)]
struct Fake(Arc<Mutex<World>>);

struct Worker(Arc<AtomicBool>, Option<JoinHandle<()>>);
impl Drop for Worker {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
        let _ = self.1.take().unwrap().join();
    }
}
/// Calls `f` every 10 ms on average until it returns false or the stream is dropped.
fn clocked(mut f: impl FnMut() -> bool + Send + 'static) -> Handle {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let t = std::thread::spawn(move || {
        let start = Instant::now();
        let mut n = 0;
        while !s.load(Relaxed) && f() {
            n += 1;
            std::thread::sleep(
                (start + Duration::from_millis(10) * n).saturating_duration_since(Instant::now()),
            );
        }
    });
    Handle::Fake(Box::new(Worker(stop, Some(t))))
}
fn info(id: &str) -> StreamInfo {
    StreamInfo {
        device_id: id.into(),
        name: id.into(),
        sample_rate: SAMPLE_RATE,
        channels: 2,
        period_frames: Some(PERIOD as u32),
        mode: StreamMode::Shared,
    }
}

impl Fake {
    fn new(ids: &[&str]) -> Self {
        Self(Arc::new(Mutex::new(World {
            plugged: ids.iter().map(|s| s.to_string()).collect(),
            air: VecDeque::from(vec![0.0; AIR]),
            played: vec![],
            mics: vec![],
        })))
    }
    fn plug(&self, id: &str, on: bool) {
        let mut w = lock(&self.0);
        if on {
            w.plugged.insert(id.into())
        } else {
            w.plugged.remove(id)
        };
    }
}
impl Backend for Fake {
    fn default_id(&self, input: bool) -> Option<String> {
        let id = if input { "mic" } else { "speaker" };
        self.exists(id, input).then(|| id.into())
    }
    fn exists(&self, id: &str, _: bool) -> bool {
        lock(&self.0).plugged.contains(id)
    }
    fn headphones(&self, id: &str) -> bool {
        id == "headphones"
    }
    fn input_rate(&self, id: &str) -> Result<u32> {
        if self.exists(id, true) { Ok(SAMPLE_RATE) } else { Err(Error::DeviceNotFound(id.into())) }
    }
    fn open_output(
        &self,
        req: &OutputRequest,
        core: Box<RenderCore>,
        home: Sender<Box<RenderCore>>,
        _: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open> {
        let mut mix = Some(DeviceMix::new(core, home, SAMPLE_RATE));
        if !self.exists(req.id, false) {
            return Err(Error::DeviceNotFound(req.id.into()));
        }
        let (me, id, token) = (self.clone(), req.id.to_owned(), fault.token);
        let _handle = clocked(move || {
            if !me.exists(&id, false) {
                mix = None;
                fault.report("unplugged");
                return false;
            }
            let mut out = [0.0; PERIOD];
            if let Some(m) = &mut mix {
                m.render(PERIOD, 0.0, |i, l, r| out[i] = (l + r) * 0.5);
            }
            let mut w = lock(&me.0);
            w.air.extend(out.iter().map(|v| v * 0.5));
            w.played.extend(out);
            let heard: Vec<f32> = w.air.drain(..PERIOD).collect();
            for (_, tx) in w.mics.iter_mut().flat_map(|m| &mut m.1) {
                tx.push_now(heard.iter().copied(), 0.0);
            }
            true
        });
        Ok(Open { info: info(req.id), token, _handle })
    }
    fn open_input(
        &self,
        id: &str,
        _: Option<u32>,
        _: u32,
        taps: Taps,
        _: &Arc<Shared>,
        fault: Fault,
    ) -> Result<Open> {
        let (me, name, token) = (self.clone(), id.to_owned(), fault.token);
        lock(&self.0).mics.push((token, taps));
        let watch = clocked(move || {
            let here = me.exists(&name, true);
            if !here {
                lock(&me.0).mics.retain(|m| m.0 != token);
                fault.report("unplugged");
            }
            here
        });
        Ok(Open { info: info(id), token, _handle: watch })
    }
}

/// Position once `f` accepts it.
fn position(e: &Engine, f: impl Fn(f64) -> bool) -> f64 {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        let p = e.position_ms();
        if f(p) {
            return p;
        }
        assert!(Instant::now() < until, "stuck at {p}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn mic(id: &str, device: &str) -> MicConfig {
    MicConfig {
        id: id.into(),
        device_id: device.into(),
        channel: 0,
        label: String::new(),
        gain_db: 0.0,
        fx: kara_core::FxPreset::Off.fx(),
        enabled: true,
        profile_id: None,
    }
}
fn chart() -> Chart {
    Chart {
        version: 1,
        song_id: String::new(),
        lines: vec![],
        notes: vec![],
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    }
}
/// Declare before the engine, so that the files are closed when it is removed.
struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Puts a ten-second tone into the folder as `original.wav`.
fn song(dir: &TempDir) -> SongPaths {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(dir.0.join("original.wav"), spec).unwrap();
    for i in 0..SAMPLE_RATE * 10 {
        let v = ((i as f32 * 0.05).sin() * 8000.0) as i16;
        w.write_sample(v).unwrap();
        w.write_sample(v).unwrap();
    }
    w.finalize().unwrap();
    SongPaths::from_dir(&dir.0)
}
fn settings(output: Option<&str>, mics: Vec<MicConfig>) -> AudioSettings {
    AudioSettings {
        engine: kara_core::AudioEngine::Auto,
        output_device: output.map(Into::into),
        mics,
        exclusive: false,
        buffer_frames: None,
        monitor: kara_core::MonitorMode::Hardware,
        round_trip_ms: None,
        video_offset_ms: 0.0,
        screen_delay_ms: 0.0,
        cancel_bleed: false,
        master: 0.9,
        feedback_guard: None,
        mic_wiring: None,
    }
}
fn wait(rx: &Receiver<AudioEvent>, what: &str, f: impl Fn(&AudioEvent) -> bool) -> AudioEvent {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        match rx.recv_deadline(until) {
            Ok(e) if f(&e) => return e,
            Ok(_) => {}
            Err(_) => panic!("no {what}"),
        }
    }
}

#[test]
fn plays_seeks_and_pauses() {
    let dir = TempDir(crate::testing::temp_dir("engine-play"));
    let world = Fake::new(&["speaker"]);
    let e = Engine::with_backend(&settings(None, vec![]), Box::new(world.clone())).unwrap();
    let ev = e.events();
    e.load(song(&dir), &chart()).unwrap();
    assert_eq!(e.position_ms(), 0.0);
    let start = Instant::now();
    e.play();
    let p = position(&e, |p| p > 500.0);
    assert!(p < start.elapsed().as_secs_f64() * 1000.0 + 20.0, "not faster than real time: {p}");
    e.seek(5000.0);
    let p = position(&e, |p| p > 5200.0);
    assert!(p < 5400.0, "{p}");
    e.pause();
    std::thread::sleep(Duration::from_millis(300));
    let p = e.position_ms();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(e.position_ms(), p);
    wait(&ev, "position", |e| matches!(e, AudioEvent::Position { playing: true, .. }));
    assert!(lock(&world.0).played.iter().any(|v| v.abs() > 0.1));
}

#[test]
fn lost_output_falls_back_and_returns_without_losing_the_song() {
    let dir = TempDir(crate::testing::temp_dir("engine-lost"));
    let world = Fake::new(&["speaker", "hdmi"]);
    let e = Engine::with_backend(&settings(Some("hdmi"), vec![]), Box::new(world.clone())).unwrap();
    let ev = e.events();
    e.load(song(&dir), &chart()).unwrap();
    e.play();
    position(&e, |p| p > 200.0);
    world.plug("hdmi", false);
    let lost = wait(&ev, "loss", |e| matches!(e, AudioEvent::DeviceLost { .. }));
    assert_eq!(
        lost,
        AudioEvent::DeviceLost {
            device_id: "hdmi".into(),
            input: false,
            fallback: Some("speaker".into())
        }
    );
    assert_eq!(e.status().missing, ["hdmi"]);
    let p = e.position_ms();
    assert!(p < 3000.0, "did not start over or jump: {p}");
    position(&e, |now| now > p + 200.0);
    world.plug("hdmi", true);
    wait(&ev, "return", |e| matches!(e, AudioEvent::DeviceRestored { .. }));
    assert_eq!(e.status().output.unwrap().device_id, "hdmi");
    assert!(e.status().missing.is_empty());
}

#[test]
fn microphones_come_and_go() {
    let world = Fake::new(&["speaker", "a"]);
    // "b" is not there yet, and there is no default microphone either.
    let e = Engine::with_backend(
        &settings(None, vec![mic("1", "a"), mic("2", "b")]),
        Box::new(world.clone()),
    )
    .unwrap();
    let ev = e.events();
    assert_eq!(e.status().inputs.len(), 1);
    assert_eq!(e.status().missing, ["b"]);
    world.plug("b", true);
    wait(
        &ev,
        "b",
        |e| matches!(e, AudioEvent::DeviceRestored { device_id, input: true } if device_id == "b"),
    );
    assert_eq!(e.status().inputs.len(), 2);
    world.plug("a", false);
    wait(
        &ev,
        "loss of a",
        |e| matches!(e, AudioEvent::DeviceLost { device_id, input: true, .. } if device_id == "a"),
    );
    assert_eq!(e.status().inputs.len(), 1);
    assert_eq!(e.mic_levels().len(), 2, "the other microphone keeps its place");
    assert!(e.set_mics(&[mic("3", "nowhere")]).is_err());
}

#[test]
fn starts_without_any_device() {
    let world = Fake::new(&[]);
    let e = Engine::with_backend(&settings(None, vec![]), Box::new(world.clone())).unwrap();
    assert!(e.status().output.is_none());
    assert!(matches!(e.calibrate(None, -20.0), Err(Error::Calibration(_))));
    let ev = e.events();
    world.plug("speaker", true);
    wait(&ev, "speaker", |e| matches!(e, AudioEvent::DeviceRestored { input: false, .. }));
    assert!(e.status().output.is_some());
}

#[test]
fn calibration_runs_through_all_threads() {
    let world = Fake::new(&["speaker", "mic"]);
    let e = Engine::with_backend(&settings(None, vec![mic("1", "")]), Box::new(world)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let c = e.calibrate(Some("1"), -20.0).unwrap();
    // 30 ms of air plus up to three buffers of 10 ms and their safety margin.
    assert!(c.confidence > 0.5 && (30.0..95.0).contains(&c.round_trip_ms), "{c:?}");
    assert!(e.status().calibrated);
    assert_eq!(e.status().round_trip_ms, c.round_trip_ms);
}

#[test]
fn effects_and_gain_change_without_reopening_devices() {
    let world = Fake::new(&["speaker", "mic"]);
    let mut s = settings(None, vec![mic("1", "")]);
    let e = Engine::with_backend(&s, Box::new(world.clone())).unwrap();
    let token = || lock(&world.0).mics.iter().map(|m| m.0).collect::<Vec<_>>();
    let before = token();
    assert_eq!(before.len(), 1);
    e.set_mic_fx("1", &kara_core::FxPreset::Tune.fx()).unwrap();
    e.set_mic_gain("1", 6.0).unwrap();
    assert!(e.set_mic_fx("2", &kara_core::FxPreset::Off.fx()).is_err());
    s.mics[0].fx = kara_core::FxPreset::Concert.fx();
    s.mics[0].label = "renamed".into();
    e.set_mics(&s.mics).unwrap();
    e.configure(&s).unwrap();
    assert_eq!(token(), before, "same stream");
    assert_eq!(lock(&e.inner.voices).list[0].fx, s.mics[0].fx);
    let st = e.status();
    assert!(!st.voice_change_audible && st.voice_change_latency_ms == 0.0, "hardware monitoring");
    s.monitor = kara_core::MonitorMode::Software;
    s.mics[0].fx = kara_core::FxPreset::Robot.fx();
    e.configure(&s).unwrap();
    let st = e.status();
    assert!(st.voice_change_audible && st.voice_change_latency_ms == 20.0);
    let headphones = || e.inner.shared.headphones.load(std::sync::atomic::Ordering::Relaxed);
    let guard = || e.inner.shared.guard.load(std::sync::atomic::Ordering::Relaxed);
    let auto = guard();
    for on in [Some(true), Some(false), None] {
        s.feedback_guard = on;
        e.configure(&s).unwrap();
        assert_eq!(guard() == auto, on.is_none());
    }
    assert_eq!(token(), before, "switching the feedback guard does not reopen devices");
    assert!(!headphones());
    world.plug("headphones", true);
    s.output_device = Some("headphones".into());
    e.configure(&s).unwrap();
    assert!(headphones());
    s.mics[0].channel = 1;
    e.set_mics(&s.mics).unwrap();
    assert_ne!(token(), before, "another channel needs a new stream");
}

#[test]
fn records_through_all_threads() {
    let dir = TempDir(crate::testing::temp_dir("engine-record"));
    let world = Fake::new(&["speaker", "mic"]);
    let mut s = settings(None, vec![mic("1", ""), MicConfig { channel: 1, ..mic("2", "") }]);
    s.monitor = kara_core::MonitorMode::Off;
    let e = Engine::with_backend(&s, Box::new(world)).unwrap();
    assert!(matches!(e.stop_recording(), Err(Error::Recording(_))));
    e.load(song(&dir), &chart()).unwrap();
    e.set_recorded_mics(Some(&["2".into()]));
    let out = dir.0.join("out");
    e.start_recording(&RecordOptions { dir: out.clone(), name: "take".into() }).unwrap();
    assert!(
        e.recording() && e.start_recording(&RecordOptions { dir: out, name: "x".into() }).is_err()
    );
    e.play();
    position(&e, |p| p > 1000.0);
    let r = e.stop_recording().unwrap();
    assert!(!e.recording());
    assert_eq!(
        (r.voices.len(), r.voices[0].mic_id.as_str(), r.rate, r.keys.len()),
        (1, "2", 1.0, 1)
    );
    assert!(r.voices[0].path.is_file() && (600.0..1300.0).contains(&r.voices[0].heard_ms), "{r:?}");
}

/// The room jumps to the end when a song is skipped: what was sung until then is kept.
#[test]
fn a_jump_to_the_end_delivers_what_was_sung() {
    let dir = TempDir(crate::testing::temp_dir("engine-cut"));
    let e = Engine::with_backend(
        &settings(None, vec![mic("1", "")]),
        Box::new(Fake::new(&["speaker", "mic"])),
    )
    .unwrap();
    e.load(song(&dir), &chart()).unwrap();
    let events = e.events();
    e.start_recording(&RecordOptions { dir: dir.0.join("out"), name: "take".into() }).unwrap();
    e.play();
    position(&e, |p| p > 1000.0);
    e.seek(10_000.0);
    let until = Instant::now() + Duration::from_secs(5);
    let results = loop {
        if let AudioEvent::Ended { results } = events.recv_deadline(until).expect("the end") {
            break results;
        }
    };
    assert!(!results.is_empty());
    let r = e.stop_recording().unwrap();
    assert!((600.0..1300.0).contains(&r.voices[0].heard_ms), "{r:?}");
}

/// Sends a tone in real time until told otherwise.
fn phone(mut m: ExternalMic) -> (Sender<()>, JoinHandle<ExternalMic>) {
    let (tx, rx) = bounded(0);
    let t = std::thread::spawn(move || {
        let start = now_ns();
        let mut n = 0u64;
        while rx.try_recv() == Err(crossbeam_channel::TryRecvError::Empty) {
            while n * 1_000_000_000 / 48_000 < now_ns() - start {
                let s: Vec<f32> = (0..480).map(|i| ((n + i) as f32 * 0.05).sin() * 0.3).collect();
                m.push(
                    &s,
                    48_000,
                    crate::Capture { index: n, at_ns: Some(start + n * 1_000_000_000 / 48_000) },
                )
                .unwrap();
                n += 480;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        m
    });
    (tx, t)
}

#[test]
fn phones_attach_next_to_devices() {
    let world = Fake::new(&["speaker", "mic"]);
    let mut s = settings(None, vec![mic("1", "")]);
    let e = Engine::with_backend(&s, Box::new(world.clone())).unwrap();
    let token = || lock(&world.0).mics.iter().map(|m| m.0).collect::<Vec<_>>();
    let before = token();
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        while !f() {
            assert!(Instant::now() < end, "{what}: {:?} {:?}", e.status(), e.mic_levels());
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let level = |id: &str| e.mic_levels().iter().find(|m| m.mic_id == id).map(|m| m.peak_db);
    let (stop, thread) = phone(e.add_external_mic("p", "Phone", None).unwrap());
    until("sound", &|| level("p").is_some_and(|l| l > -15.0));
    let st = e.status();
    assert_eq!(
        (
            st.external.len(),
            st.external[0].label.as_str(),
            st.external[0].connected,
            st.external[0].speaker
        ),
        (1, "Phone", true, false)
    );
    assert!(st.external[0].latency_ms > 5.0 && st.external[0].latency_ms < 150.0, "{st:?}");
    // The room lists the phone among its microphones; that must not open anything.
    s.mics.push(MicConfig { enabled: false, ..mic("p", EXTERNAL_DEVICE) });
    e.set_mics(&s.mics).unwrap();
    until("muted", &|| level("p").is_some_and(|l| l < -40.0));
    s.mics[1].enabled = true;
    e.set_mics(&s.mics).unwrap();
    e.set_mic_gain("p", -6.0).unwrap();
    e.set_mic_fx("p", &kara_core::FxPreset::Concert.fx()).unwrap();
    e.set_mic_speaker("p", Some(crate::SPEAKER_DB)).unwrap();
    until("audible again", &|| level("p").is_some_and(|l| l > -20.0));
    until("speaker", &|| e.status().external[0].speaker);
    assert_eq!(token(), before, "the other microphone was not touched");
    // A phone can be measured too. This one hears a steady tone instead of the test signal.
    let c = e.calibrate(Some("p"), -20.0).unwrap();
    assert!(c.confidence < 0.5 && e.status().external[0].connected, "{c:?}");
    assert!(e.add_external_mic("1", "", None).is_err(), "id of a device");

    // The same phone connects again before the old connection is noticed to be dead.
    let (stop2, thread2) = phone(e.add_external_mic("p", "Phone", None).unwrap());
    drop(stop);
    drop(thread.join().unwrap());
    std::thread::sleep(Duration::from_millis(300));
    let st = e.status();
    assert!(st.external.len() == 1 && st.external[0].connected && st.external[0].speaker, "{st:?}");
    drop(stop2);
    drop(thread2.join().unwrap());
    until("gone", &|| e.status().external.is_empty() && e.mic_levels().len() == 1);

    let more: Vec<_> = (0..MAX_MICS - 1)
        .map(|i| e.add_external_mic(&format!("x{i}"), "", None).unwrap())
        .collect();
    assert!(e.add_external_mic("one too many", "", None).is_err());
    // A second microphone of this machine finds no room until a phone leaves.
    s.mics.push(mic("2", ""));
    e.set_mics(&s.mics).unwrap();
    until("eight", &|| e.mic_levels().len() == MAX_MICS && level("2").is_none());
    drop(more);
    until("room for the second", &|| e.mic_levels().len() == 2 && level("2").is_some());
}

#[test]
fn phones_without_a_playback_device_do_not_pile_up() {
    let world = Fake::new(&[]);
    let e = Engine::with_backend(&settings(None, vec![]), Box::new(world.clone())).unwrap();
    for _ in 0..200 {
        drop(e.add_external_mic("p", "", None).unwrap());
    }
    let (stop, thread) = phone(e.add_external_mic("p", "", None).unwrap());
    world.plug("speaker", true);
    let end = Instant::now() + Duration::from_secs(6);
    while !e.mic_levels().iter().any(|m| m.mic_id == "p" && m.peak_db > -20.0) {
        assert!(Instant::now() < end, "{:?}", e.status());
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(stop);
    drop(thread.join().unwrap());
}
