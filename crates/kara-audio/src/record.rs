//! Records what each microphone picked up from a background thread: no music, no effects, every sample
//! at its place in the song.

use crate::flac::{Flac, failed, pcm};
use crate::render::Tap;
use crate::{Error, QUANTUM, Result, SAMPLE_RATE};
use crossbeam_channel::{Receiver, Sender, unbounded};
use kara_core::{KeyMark, VoiceFx};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, PartialEq)]
pub struct RecordOptions {
    /// Directory; created if missing.
    pub dir: PathBuf,
    /// Voices are written to `{name}-1.flac`, `{name}-2.flac`…
    pub name: String,
}

/// Second `t` of every file is `t * 1000 * rate` ms of the song, see `VoiceMeta`.
#[derive(Debug, Clone, PartialEq)]
pub struct Recorded {
    /// In the order in which the microphones appeared. Empty if nothing was played.
    pub voices: Vec<RecordedVoice>,
    pub rate: f32,
    pub keys: Vec<KeyMark>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedVoice {
    pub mic_id: String,
    /// Mono FLAC, 48 kHz, 16 bits. The gain of the microphone is applied, effects are not.
    pub path: PathBuf,
    /// Length of everything louder than -45 dBFS. Next to 0 when nobody used the microphone.
    pub heard_ms: f64,
}

#[derive(Clone)]
pub(crate) struct Voice {
    /// Stands for the id in the callback.
    pub key: u32,
    pub id: String,
    pub fx: VoiceFx,
}

/// Present microphones, shared between the controls and a running recording.
#[derive(Default)]
pub(crate) struct Voices {
    pub list: Vec<Voice>,
    /// Only these are recorded. `None` stands for all of them.
    recorded: Option<HashSet<u32>>,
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
    pub fn record_only(&mut self, ids: Option<&[String]>) {
        self.recorded = ids.map(|l| l.iter().map(|id| self.key(id)).collect());
    }
    fn wanted(&self, key: u32) -> bool {
        self.recorded.as_ref().is_none_or(|r| r.contains(&key))
    }
}
pub(crate) type SharedVoices = Arc<Mutex<Voices>>;

pub(crate) struct Recorder {
    /// Dropping it ends the recording.
    stop: Sender<()>,
    thread: JoinHandle<Result<Recorded>>,
}

/// Length of the correction where two performances meet.
const SEAM: usize = 240;
/// What is left of it after each sample.
const SEAM_FALL: f32 = 0.98;
/// Loudest noise of a room, in 20 ms.
const HEARD: f32 = 0.0056;

/// The voice so far, as plain samples in a file next to the result: FLAC cannot be overwritten in the
/// middle.
struct Track {
    path: PathBuf,
    file: File,
    /// Samples in the file.
    len: u64,
    /// Not written yet, and where it belongs.
    buf: Vec<i16>,
    at: u64,
    /// Fades out the difference between the previous performance and the present one.
    seam: f32,
    open: bool,
}
impl Track {
    fn create(path: PathBuf) -> Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .map_err(|e| failed(&path, e))?;
        Ok(Self { path, file, len: 0, buf: vec![], at: 0, seam: 0.0, open: false })
    }
    fn end(&self) -> u64 {
        self.at + self.buf.len() as u64
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let end = self.end();
        if self.at > self.len {
            // The part that was skipped is silent.
            self.file.set_len(self.at * 2)?;
        }
        self.file.seek(SeekFrom::Start(self.at * 2))?;
        self.file.write_all(&self.buf.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>())?;
        (self.len, self.at) = (self.len.max(end), end);
        self.buf.clear();
        Ok(())
    }
    /// Silent outside. Call `flush` before.
    fn read(&mut self, at: u64, n: usize) -> std::io::Result<Vec<f32>> {
        let mut b = vec![0u8; n * 2];
        let there = (self.len.saturating_sub(at) as usize).min(n);
        self.file.seek(SeekFrom::Start(at * 2))?;
        self.file.read_exact(&mut b[..there * 2])?;
        Ok(b.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect())
    }
    /// `fresh`: this does not continue what was written last, even if it follows it in the song.
    fn write(&mut self, at: u64, x: &[f32], fresh: bool) -> std::io::Result<()> {
        if fresh || !self.open || at != self.end() {
            self.close()?;
            let before = if at > 0 { self.read(at - 1, 1)?[0] } else { 0.0 };
            (self.at, self.seam, self.open) = (at, before - x[0], true);
        }
        for s in x {
            self.buf.push(pcm(s + self.seam));
            self.seam = if self.seam.abs() > 1e-5 { self.seam * SEAM_FALL } else { 0.0 };
        }
        if self.buf.len() >= 1 << 15 { self.flush() } else { Ok(()) }
    }
    /// Leads over to whatever follows from an earlier performance, or to silence.
    fn close(&mut self) -> std::io::Result<()> {
        if !std::mem::take(&mut self.open) {
            return Ok(());
        }
        self.flush()?;
        let end = self.at;
        let mut next = self.read(end - 1, SEAM + 1)?;
        let mut d = next[0] - next[1];
        if d.abs() > 1e-4 {
            for s in &mut next[1..] {
                *s += d;
                d *= SEAM_FALL;
            }
            self.buf.extend(next[1..].iter().map(|s| pcm(*s)));
            self.flush()?;
        }
        Ok(())
    }
    fn clear(&mut self) -> std::io::Result<()> {
        self.buf.clear();
        (self.len, self.at, self.open) = (0, 0, false);
        self.file.set_len(0)
    }
    /// Returns the length of what can be heard.
    fn encode(&mut self, path: &Path) -> Result<f64> {
        const STEP: usize = SAMPLE_RATE as usize / 50;
        let mut out = Flac::create(path, 1)?;
        let mut heard = 0;
        for at in (0..self.len).step_by(STEP * 64) {
            let n = (self.len - at).min(STEP as u64 * 64) as usize;
            let x = self.read(at, n).map_err(|e| failed(&self.path, e))?;
            heard += x
                .chunks(STEP)
                .filter(|c| c.iter().map(|s| s * s).sum::<f32>() > HEARD * HEARD * STEP as f32)
                .count();
            out.write(x.into_iter().map(pcm))?;
        }
        out.finish()?;
        Ok(heard as f64 * 20.0)
    }
}
impl Drop for Track {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Which key each part of the song was last sung in: (from this sample on, key).
#[derive(Default)]
struct Keys(Vec<(u64, Option<i8>)>);
impl Keys {
    fn sung(&mut self, from: u64, to: u64, key: i8) {
        let after = self.0.iter().rev().find(|m| m.0 <= to).and_then(|m| m.1);
        self.0.retain(|m| m.0 < from || m.0 > to);
        let i = self.0.partition_point(|m| m.0 < from);
        self.0.splice(i..i, [(from, Some(key)), (to, after)]);
        self.0.dedup_by_key(|m| m.1);
    }
    /// What was skipped has no key, so it does not cause a change.
    fn marks(&self, ms: impl Fn(u64) -> f64, otherwise: i8) -> Vec<KeyMark> {
        let mut v: Vec<KeyMark> =
            self.0.iter().filter_map(|m| Some(KeyMark { at_ms: ms(m.0), key: m.1? })).collect();
        v.dedup_by_key(|m| m.key);
        match v.first_mut() {
            Some(first) => first.at_ms = 0.0,
            None => v.push(KeyMark { at_ms: 0.0, key: otherwise }),
        }
        v
    }
}

const LINE: usize = 1 << 17;
/// One microphone.
struct Strip {
    key: u32,
    wanted: bool,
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
    /// From the first moment on in which something was sung to the song.
    track: Option<Track>,
}
impl Strip {
    fn new(key: u32) -> Self {
        Self {
            key,
            wanted: true,
            line: vec![0.0; LINE].into(),
            at: LINE,
            info: vec![(0.0, 0.0); LINE / QUANTUM].into(),
            delay: f64::NAN,
            moving: false,
            last: 0.0,
            track: None,
        }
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
        let near = |n: usize| {
            (place - n..=place + n)
                .filter(|q| q * QUANTUM <= self.at)
                .map(|q| self.info[q % places])
        };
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
            b + 0.5
                * f
                * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
        });
        self.at += QUANTUM;
        out
    }
}

#[derive(Clone, Copy, Default)]
struct Late {
    playing: bool,
    song: u32,
    pos_ms: f64,
    rate: f32,
    key: f32,
}

/// Finds out for every voice what the singer was hearing, and stores it at that place.
pub(crate) struct Session {
    options: RecordOptions,
    strips: Vec<Strip>,
    voices: SharedVoices,
    /// Positions waiting for their voice, one per quantum. Reaches back further than any round trip,
    /// as phones with a worse connection may still join.
    late: VecDeque<Late>,
    /// Longest round trip in samples.
    trip: f64,
    /// Song and speed of everything recorded.
    base: Option<(u32, f32)>,
    keys: Keys,
    /// Sample after the last one, while the song goes on without a jump.
    next: Option<u64>,
    /// Latest key and speed, for when nothing was sung.
    last: (f32, f32),
}
impl Session {
    pub fn new(o: &RecordOptions, voices: SharedVoices, round_trip_ms: f32) -> Result<Self> {
        if o.name.is_empty() || o.name.contains(['/', '\\', ':']) {
            return Err(Error::Invalid("recording name".into()));
        }
        std::fs::create_dir_all(&o.dir).map_err(|e| Error::Recording(e.to_string()))?;
        let ms = SAMPLE_RATE as f64 / 1000.0;
        let trip = round_trip_ms.clamp(0.0, 1000.0) as f64 * ms;
        let hold = (600.0 * ms).max(trip + 200.0 * ms) as usize / QUANTUM;
        Ok(Self {
            options: o.clone(),
            strips: vec![],
            voices,
            late: vec![Late::default(); hold].into(),
            trip,
            base: None,
            keys: Keys::default(),
            next: None,
            last: (0.0, 1.0),
        })
    }
    /// Whoever does not want to be recorded any more is forgotten at once.
    fn choose(&mut self) {
        let v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        for s in &mut self.strips {
            let before = std::mem::replace(&mut s.wanted, v.wanted(s.key));
            if before && !s.wanted {
                s.line.fill(0.0);
                s.track = None;
            }
        }
    }
    pub fn push(&mut self, tap: &Tap) -> Result<()> {
        for key in tap.keys.into_iter().filter(|k| *k != 0) {
            if self.strips.iter().all(|s| s.key != key) {
                self.strips.push(Strip::new(key));
            }
        }
        self.choose();
        self.last = (tap.key, tap.rate);
        let hold = (self.late.len() * QUANTUM) as f64;
        self.late.push_back(Late {
            playing: tap.playing,
            song: tap.song,
            pos_ms: tap.pos_ms,
            rate: tap.rate,
            key: tap.key,
        });
        let now = self.late.pop_front().unwrap_or_default();
        let place = self.place(&now)?;
        for s in &mut self.strips {
            let x = match tap.keys.iter().position(|k| *k == s.key) {
                Some(k) => {
                    let trip =
                        (tap.trips[k] as f64 * SAMPLE_RATE as f64 / 1000.0).clamp(0.0, hold - 8.0);
                    self.trip = self.trip.max(trip);
                    s.delayed(if s.wanted { &tap.mics[k] } else { &[0.0; QUANTUM] }, hold - trip)
                }
                None if s.delay.is_nan() => continue,
                None => s.delayed(&[0.0; QUANTUM], s.last),
            };
            let Some((at, fresh)) = place.filter(|_| s.wanted) else { continue };
            let track = match &mut s.track {
                Some(t) => t,
                None => s.track.insert(Track::create(
                    self.options.dir.join(format!("{}-{}.pcm.part", self.options.name, s.key)),
                )?),
            };
            track.write(at, &x, fresh).map_err(|e| failed(&track.path, e))?;
        }
        Ok(())
    }
    /// The sample at which this quantum belongs, and whether it follows a jump.
    fn place(&mut self, now: &Late) -> Result<Option<(u64, bool)>> {
        if !now.playing {
            // Pauses leave nothing behind.
            self.next = None;
            return Ok(None);
        }
        if self.base != Some((now.song, now.rate)) {
            self.base = Some((now.song, now.rate));
            (self.keys, self.next) = (Keys::default(), None);
            for t in self.strips.iter_mut().filter_map(|s| s.track.as_mut()) {
                t.clear().map_err(|e| failed(&t.path, e))?;
            }
        }
        let at = now.pos_ms.max(0.0) * SAMPLE_RATE as f64 / (1000.0 * now.rate as f64);
        // Rounding must neither repeat nor skip a sample.
        let follows = self.next.filter(|n| (at - *n as f64).abs() < 2.0);
        let from = follows.unwrap_or(at.round() as u64);
        let to = from + QUANTUM as u64;
        self.keys.sung(from, to, now.key.round() as i8);
        self.next = Some(to);
        Ok(Some((from, follows.is_none())))
    }
    pub fn finish(mut self) -> Result<Recorded> {
        // The end of the voice is still in here. No voice will come for the very last music.
        let left = self.late.len().saturating_sub(self.trip as usize / QUANTUM);
        let (key, rate) = self.last;
        for _ in 0..left {
            self.push(&Tap { rate, key, ..Tap::SILENT })?;
        }
        self.choose();
        let rate = self.base.map_or(rate, |b| b.1);
        let keys = self
            .keys
            .marks(|s| s as f64 * 1000.0 * rate as f64 / SAMPLE_RATE as f64, key.round() as i8);
        let ids: HashMap<u32, String> = self
            .voices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys
            .iter()
            .map(|(id, k)| (*k, id.clone()))
            .collect();
        let mut jobs = vec![];
        for s in self.strips {
            let Some(mut t) = s.track else { continue };
            t.close().map_err(|e| failed(&t.path, e))?;
            if t.len > 0 {
                let path =
                    self.options.dir.join(format!("{}-{}.flac", self.options.name, jobs.len() + 1));
                jobs.push((t, path, ids.get(&s.key).cloned().unwrap_or_default()));
            }
        }
        let voices = std::thread::scope(|scope| {
            let jobs: Vec<_> = jobs
                .into_iter()
                .map(|(mut t, path, mic_id)| {
                    scope.spawn(move || {
                        Ok(RecordedVoice { heard_ms: t.encode(&path)?, mic_id, path })
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| {
                    j.join()
                        .unwrap_or_else(|_| Err(Error::Recording("encoder thread panicked".into())))
                })
                .collect::<Result<Vec<_>>>()
        })?;
        Ok(Recorded { voices, rate, keys })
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
        let thread = std::thread::Builder::new()
            .name("kara-record".into())
            .spawn(run)
            .map_err(|e| Error::Recording(e.to_string()))?;
        Ok((Self { stop, thread }, tx))
    }
    pub fn stop(self) -> Result<Recorded> {
        drop(self.stop);
        self.thread.join().map_err(|_| Error::Recording("writer thread panicked".into()))?
    }
    pub fn failed(&self) -> bool {
        self.thread.is_finished()
    }
}
