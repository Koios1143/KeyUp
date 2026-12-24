//! Writes a performance to disk from a background thread.

use crate::render::Tap;
use crate::{Error, MAX_MICS, QUANTUM, Result, SAMPLE_RATE};
use crossbeam_channel::{Receiver, Sender, unbounded};
use flac_codec::encode::{FlacSampleWriter, Options};
use kara_core::{FxPreset, VoiceFx};
use kara_dsp::voice::{Limiter, VoiceChain, VoiceGuide};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordFormat {
    #[default]
    Flac,
    Wav,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecordOptions {
    /// Directory; created if missing.
    pub dir: PathBuf,
    /// File name without extension. The mix gets this name, voices get `-mic1`, `-mic2`…
    pub name: String,
    pub format: RecordFormat,
    /// Also write each microphone without effects. The mix always has them, including tune and
    /// voice change, whatever could be heard while singing.
    pub separate_mics: bool,
}

#[derive(Clone)]
pub(crate) struct Voice {
    /// Stands for the id in the callback.
    pub key: u32,
    pub id: String,
    pub fx: VoiceFx,
}

/// Present microphones and song, shared between the controls and a running recording.
#[derive(Default)]
pub(crate) struct Voices {
    /// Counts changes.
    pub version: u64,
    pub list: Vec<Voice>,
    pub guide: Option<Arc<VoiceGuide>>,
    /// Only these are recorded, the others are silent in the file. `None` stands for all of them.
    pub recorded: Option<HashSet<u32>>,
    keys: HashMap<String, u32>,
}
impl Voices {
    /// The same number whenever the id appears.
    pub fn key(&mut self, id: &str) -> u32 {
        let next = self.keys.len() as u32 + 1;
        *self.keys.entry(id.into()).or_insert(next)
    }
    pub fn find(&self, id: &str) -> Option<&Voice> {
        self.list.iter().find(|v| v.id == id)
    }
}
pub(crate) type SharedVoices = Arc<Mutex<Voices>>;

enum Writer {
    Flac(Box<FlacSampleWriter<BufWriter<File>>>),
    Wav(Box<hound::WavWriter<BufWriter<File>>>),
}
impl Writer {
    fn create(path: &PathBuf, format: RecordFormat, channels: u8) -> Result<Self> {
        let e = |e: String| Error::Recording(format!("{}: {e}", path.display()));
        Ok(match format {
            RecordFormat::Flac => Self::Flac(Box::new(FlacSampleWriter::create(path, Options::default().overwrite(), SAMPLE_RATE, 16, channels, None).map_err(|x| e(x.to_string()))?)),
            RecordFormat::Wav => {
                let spec = hound::WavSpec { channels: channels as u16, sample_rate: SAMPLE_RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
                Self::Wav(Box::new(hound::WavWriter::create(path, spec).map_err(|x| e(x.to_string()))?))
            }
        })
    }
    fn write(&mut self, s: &[f32], scratch: &mut Vec<i32>) -> std::result::Result<(), String> {
        scratch.clear();
        scratch.extend(s.iter().map(|v| (v * 32767.0).round().clamp(-32768.0, 32767.0) as i32));
        match self {
            Self::Flac(w) => w.write(scratch).map_err(|e| e.to_string()),
            Self::Wav(w) => scratch.iter().try_for_each(|v| w.write_sample(*v as i16)).map_err(|e| e.to_string()),
        }
    }
    fn finish(self) -> std::result::Result<(), String> {
        match self {
            Self::Flac(w) => w.finalize().map_err(|e| e.to_string()),
            Self::Wav(w) => w.finalize().map_err(|e| e.to_string()),
        }
    }
}

pub(crate) struct Recorder {
    /// Dropping it ends the recording.
    stop: Sender<()>,
    thread: JoinHandle<Result<Vec<PathBuf>>>,
}

#[derive(Clone, Copy, Default)]
struct Late {
    left: f32,
    right: f32,
    playing: bool,
    pos_ms: f64,
}

const LINE: usize = 1 << 17;
/// One microphone.
struct Strip {
    key: u32,
    chain: VoiceChain,
    line: Box<[f32]>,
    /// Samples written to `line`.
    at: usize,
    /// The delay each quantum in `line` should get, and its peak level. It is read much later, when
    /// the delay of a phone may have become another.
    info: Box<[(f64, f32)]>,
    /// How far behind to read. Moves by less than 0.5 %, or 9 cents, unless nobody is singing.
    delay: f64,
    moving: bool,
    last: f64,
    /// Waits as long as the chain does.
    dry: VecDeque<f32>,
    file: Option<usize>,
}
impl Strip {
    fn new(key: u32, file: Option<usize>) -> Self {
        let mut chain = VoiceChain::new(SAMPLE_RATE as f32);
        // So that switching tune on in the middle does not move the voice.
        chain.set_aligned(true);
        let dry = std::iter::repeat_n(0.0, chain.max_latency_samples()).collect();
        Self { key, chain, line: vec![0.0; LINE].into(), at: LINE, info: vec![(0.0, 0.0); LINE / QUANTUM].into(), delay: f64::NAN, moving: false, last: 0.0, dry, file }
    }
    fn delayed(&mut self, x: &[f32; QUANTUM], delay: f64) -> [f32; QUANTUM] {
        let mut peak = 0.0f32;
        for (i, s) in x.iter().enumerate() {
            self.line[(self.at + i) % LINE] = *s;
            peak = peak.max(s.abs());
        }
        if self.delay.is_nan() {
            self.delay = delay.round();
            self.info.fill((delay, 0.0));
        }
        let places = self.info.len();
        self.info[self.at / QUANTUM % places] = (delay, peak);
        self.last = delay;
        let place = (self.at as f64 - self.delay) as usize / QUANTUM;
        let near = |n: usize| (place - n..=place + n).filter(|q| q * QUANTUM <= self.at).map(|q| self.info[q % places]);
        // Reported delays wobble a little without anything having changed.
        let want = near(8).map(|i| i.0).sum::<f64>() / near(8).count() as f64;
        let here = self.info[place % places].0;
        if (here - self.delay).abs() > 48.0 && near(1).all(|i| i.1 < 0.002) {
            (self.delay, self.moving) = (here.round(), false);
        }
        self.moving |= (want - self.delay).abs() > 48.0;
        let goal = want.round();
        let out = std::array::from_fn(|i| {
            if self.moving {
                let d = goal - self.delay;
                if d.abs() <= 0.005 {
                    (self.delay, self.moving) = (goal, false);
                } else {
                    self.delay += d.clamp(-0.005, 0.005);
                }
            }
            let p = (self.at + i) as f64 - self.delay;
            let (k, f) = (p as usize, p.fract() as f32);
            let s = |o: usize| self.line[(k + o - 1) % LINE];
            if f == 0.0 {
                return s(1);
            }
            let (a, b, c, d) = (s(0), s(1), s(2), s(3));
            b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
        });
        self.at += QUANTUM;
        out
    }
}

/// Lines the voice up with the music the singer was hearing, then mixes and writes.
pub(crate) struct Session {
    files: Vec<(PathBuf, Writer)>,
    strips: Vec<Strip>,
    voices: SharedVoices,
    version: Option<u64>,
    recorded: Option<HashSet<u32>>,
    mic_gain: f32,
    /// Music waiting for its voice.
    late: VecDeque<Late>,
    /// How long, without the delay of the chains. Longer than any round trip, as phones with a
    /// worse connection may still join.
    hold: f64,
    /// Longest round trip, all in samples.
    trip: f64,
    limiter: Limiter,
    /// Key and speed.
    last: (f32, f32),
    scratch: Vec<i32>,
}
impl Session {
    pub fn new(o: &RecordOptions, voices: SharedVoices, mic_gain: f32, round_trip_ms: f32) -> Result<Self> {
        if o.name.is_empty() || o.name.contains(['/', '\\', ':']) {
            return Err(Error::Invalid("recording name".into()));
        }
        std::fs::create_dir_all(&o.dir).map_err(|e| Error::Recording(e.to_string()))?;
        let keys: Vec<u32> = voices.lock().unwrap_or_else(|e| e.into_inner()).list.iter().map(|v| v.key).collect();
        let ext = if o.format == RecordFormat::Flac { "flac" } else { "wav" };
        let mut files = vec![];
        let mix = o.dir.join(format!("{}.{ext}", o.name));
        files.push((mix.clone(), Writer::create(&mix, o.format, 2)?));
        if o.separate_mics {
            for i in 1..=keys.len() {
                let p = o.dir.join(format!("{}-mic{i}.{ext}", o.name));
                files.push((p.clone(), Writer::create(&p, o.format, 1)?));
            }
        }
        let ms = SAMPLE_RATE as f64 / 1000.0;
        let trip = round_trip_ms.clamp(0.0, 1000.0) as f64 * ms;
        let hold = (600.0 * ms).max(trip + 200.0 * ms).round();
        let wait = hold as usize + VoiceChain::new(SAMPLE_RATE as f32).max_latency_samples();
        Ok(Self {
            strips: keys.iter().enumerate().map(|(i, k)| Strip::new(*k, o.separate_mics.then_some(i + 1))).collect(),
            files,
            voices,
            version: None,
            recorded: None,
            mic_gain,
            late: std::iter::repeat_n(Late::default(), wait).collect(),
            hold,
            trip,
            limiter: Limiter::new(SAMPLE_RATE as f32),
            last: (0.0, 1.0),
            scratch: vec![],
        })
    }
    pub fn push(&mut self, tap: &Tap) -> Result<()> {
        {
            let v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
            let known = self.strips.len();
            for key in tap.keys.into_iter().filter(|k| *k != 0) {
                if self.strips.iter().all(|s| s.key != key) {
                    self.strips.push(Strip::new(key, None));
                }
            }
            if self.version != Some(v.version) || known != self.strips.len() {
                self.version = Some(v.version);
                self.recorded = v.recorded.clone();
                for s in &mut self.strips {
                    if let Some(voice) = v.list.iter().find(|l| l.key == s.key) {
                        s.chain.set_fx(&voice.fx);
                    } else if s.delay.is_nan() {
                        s.chain.set_fx(&FxPreset::Off.fx());
                    }
                    s.chain.set_guide(v.guide.clone());
                }
            }
        }
        self.last = (tap.key, tap.rate);
        let step = tap.rate as f64 * 1000.0 / SAMPLE_RATE as f64;
        self.late.extend(tap.music.chunks_exact(2).enumerate().map(|(i, f)| Late { left: f[0], right: f[1], playing: tap.playing, pos_ms: tap.pos_ms + i as f64 * step }));
        let mut out = [0.0f32; QUANTUM * 2];
        let mut keep = [false; QUANTUM];
        let mut at = None;
        for i in 0..QUANTUM {
            let Some(m) = self.late.pop_front() else { break };
            (out[i * 2], out[i * 2 + 1], keep[i]) = (m.left, m.right, m.playing);
            if i == 0 && m.playing {
                at = Some(m.pos_ms);
            }
        }
        let mut dry = [[0.0f32; QUANTUM]; MAX_MICS + 1];
        for s in &mut self.strips {
            let place = tap.keys.iter().position(|k| *k == s.key);
            let x = match place {
                Some(k) => {
                    let trip = (tap.trips[k] as f64 * SAMPLE_RATE as f64 / 1000.0).clamp(0.0, self.hold - 8.0);
                    self.trip = self.trip.max(trip);
                    let wanted = self.recorded.as_ref().is_none_or(|r| r.contains(&s.key));
                    s.delayed(if wanted { &tap.mics[k] } else { &[0.0; QUANTUM] }, self.hold - trip)
                }
                None if s.delay.is_nan() => continue,
                None => s.delayed(&[0.0; QUANTUM], s.last),
            };
            let c = &mut s.chain;
            c.set_key(tap.key);
            // `late` lags by the chain's own delay as well, but the chain wants the time of its input.
            c.set_position(at.map(|p| p + c.max_latency_samples() as f64 * step), tap.rate);
            let (mut l, mut r) = ([0.0; QUANTUM], [0.0; QUANTUM]);
            c.process(&x, &mut l, &mut r);
            for i in 0..QUANTUM {
                out[i * 2] += l[i] * self.mic_gain;
                out[i * 2 + 1] += r[i] * self.mic_gain;
            }
            if let Some(d) = s.file.and_then(|f| dry.get_mut(f)) {
                s.dry.extend(x);
                d.iter_mut().for_each(|o| *o = s.dry.pop_front().unwrap_or(0.0));
            }
        }
        self.limiter.process(&mut out);
        // Pauses are left out of the file.
        let n = keep.iter().filter(|k| **k).count();
        if n == 0 {
            return Ok(());
        }
        let pick = |b: &[f32], ch: usize| -> Vec<f32> { b.chunks_exact(ch).zip(&keep).filter(|(_, k)| **k).flat_map(|(f, _)| f.iter().copied()).collect() };
        for (i, (path, w)) in self.files.iter_mut().enumerate() {
            let data = if i == 0 { pick(&out, 2) } else { pick(&dry[i], 1) };
            w.write(&data, &mut self.scratch).map_err(|e| Error::Recording(format!("{}: {e}", path.display())))?;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Vec<PathBuf>> {
        // The end of the voice is still in here. No voice will come for the very last music.
        let left = (self.late.len().saturating_sub(self.trip as usize)).div_ceil(QUANTUM);
        let (key, rate) = self.last;
        let end = Tap { rate, key, ..Tap::SILENT };
        for _ in 0..left {
            self.push(&end)?;
        }
        let mut out = vec![];
        for (p, w) in self.files {
            w.finish().map_err(|e| Error::Recording(format!("{}: {e}", p.display())))?;
            out.push(p);
        }
        Ok(out)
    }
}

impl Recorder {
    /// The returned sender goes to the analysis thread.
    pub fn start(session: Session) -> Result<(Self, Sender<Box<Tap>>)> {
        // Unbounded: a slow disk costs memory (2 MB/s), never audio.
        let (tx, rx): (_, Receiver<Box<Tap>>) = unbounded();
        let (stop, stopped) = unbounded::<()>();
        let run = move || {
            let mut s = session;
            loop {
                crossbeam_channel::select! {
                    recv(rx) -> t => match t {
                        Ok(t) => s.push(&t)?,
                        Err(_) => break,
                    },
                    recv(stopped) -> _ => {
                        for t in rx.try_iter() {
                            s.push(&t)?;
                        }
                        break;
                    }
                }
            }
            s.finish()
        };
        let thread = std::thread::Builder::new().name("kara-record".into()).spawn(run).map_err(|e| Error::Recording(e.to_string()))?;
        Ok((Self { stop, thread }, tx))
    }
    pub fn stop(self) -> Result<Vec<PathBuf>> {
        drop(self.stop);
        self.thread.join().map_err(|_| Error::Recording("writer thread panicked".into()))?
    }
    pub fn failed(&self) -> bool {
        self.thread.is_finished()
    }
}
