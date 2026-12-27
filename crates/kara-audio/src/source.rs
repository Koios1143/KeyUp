//! Stems in memory. Files are decoded once, in the background, into 16-bit 48 kHz stereo chunks;
//! playback may start as soon as the first chunk is there. Seeking is then exact by construction,
//! whatever the container. A five-minute song with three stems takes about 170 MB.

use crate::{Error, Result, SAMPLE_RATE};
use kara_core::{F0Track, GuideVoice, Song, StemKind};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::sync::{Arc, OnceLock};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;

const CHUNK: usize = 1 << 15;
/// Longest supported song. Only the chunk table is allocated up front.
const MAX_FRAMES: u64 = 2 * 3600 * SAMPLE_RATE as u64;
const UNKNOWN: u64 = u64::MAX;

#[derive(Debug, Clone, PartialEq)]
pub struct StemFile {
    pub path: PathBuf,
    /// Loudness correction, normally `Asset::gain_db`.
    pub gain_db: f32,
}
impl StemFile {
    pub(crate) fn gain(&self) -> f32 {
        let db = if self.gain_db.is_finite() { self.gain_db.clamp(-40.0, 24.0) } else { 0.0 };
        10f32.powf(db / 20.0)
    }
}

/// Everything the engine needs from a song package.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongPaths {
    pub original: Option<StemFile>,
    pub instrumental: Option<StemFile>,
    pub vocals: Option<StemFile>,
    pub lead: Option<StemFile>,
    pub backing: Option<StemFile>,
    /// The two singers of a duet. Together they are the vocals.
    pub male: Option<StemFile>,
    pub female: Option<StemFile>,
    /// The original singer's melody and loudness, for the expression score.
    pub f0: Option<F0Track>,
    /// Original key such as "C#m", for tune and harmony. Estimated from the melody if missing.
    pub musical_key: Option<String>,
    /// For echo in time with the song. Taken from the beats in the chart if missing.
    pub bpm: Option<f32>,
}
impl SongPaths {
    pub fn from_song(package_dir: &Path, song: &Song) -> Self {
        let get = |k: StemKind| {
            song.stems
                .get(k.key())
                .map(|a| StemFile { path: package_dir.join(&a.path), gain_db: a.gain_db })
        };
        Self {
            original: get(StemKind::Original),
            instrumental: get(StemKind::Instrumental),
            vocals: get(StemKind::Vocals),
            lead: get(StemKind::Lead),
            backing: get(StemKind::Backing),
            male: get(StemKind::Male),
            female: get(StemKind::Female),
            f0: None,
            musical_key: song.musical_key.clone(),
            bpm: song.bpm,
        }
    }
    /// Looks for `original`, `instrumental`, `vocals`, `lead`, `backing`, `male` and `female` files
    /// by name.
    pub fn from_dir(dir: &Path) -> Self {
        let find = |stem: &str| {
            ["flac", "wav", "m4a", "ogg", "mp3"]
                .iter()
                .map(|e| dir.join(format!("{stem}.{e}")))
                .find(|p| p.is_file())
                .map(|path| StemFile { path, gain_db: 0.0 })
        };
        Self {
            original: find("original"),
            instrumental: find("instrumental"),
            vocals: find("vocals"),
            lead: find("lead"),
            backing: find("backing"),
            male: find("male"),
            female: find("female"),
            ..Default::default()
        }
    }
    /// What is played: instrumental (or the untouched original), lead, backing.
    pub(crate) fn slots(&self) -> Option<[Option<&StemFile>; 3]> {
        Some(match (&self.instrumental, &self.lead, &self.vocals, &self.original) {
            (Some(i), Some(l), _, _) => [Some(i), Some(l), self.backing.as_ref()],
            (Some(i), None, Some(v), _) => [Some(i), Some(v), None],
            (Some(i), None, None, _) => [Some(i), None, self.backing.as_ref()],
            (None, _, _, Some(o)) => [Some(o), None, None],
            _ => return None,
        })
    }
}

pub struct StemBuffer {
    chunks: Box<[OnceLock<Box<[i16]>>]>,
    /// Frames readable from the start.
    decoded: AtomicU64,
    /// Exact once decoding is finished, the container's claim before that.
    total: AtomicU64,
    finished: AtomicBool,
    cancel: AtomicBool,
    /// Why decoding stopped early, if it did.
    error: OnceLock<String>,
}
impl StemBuffer {
    fn new(expected: Option<u64>) -> Self {
        Self {
            chunks: (0..MAX_FRAMES.div_ceil(CHUNK as u64)).map(|_| OnceLock::new()).collect(),
            decoded: AtomicU64::new(0),
            total: AtomicU64::new(expected.unwrap_or(UNKNOWN)),
            finished: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            error: OnceLock::new(),
        }
    }
    pub fn from_samples(interleaved: &[f32]) -> Self {
        let b = Self::new(None);
        let mut w = Writer::new(&b);
        w.push(interleaved);
        w.finish();
        b
    }
    pub fn frames(&self) -> Option<u64> {
        Some(self.total.load(Acquire)).filter(|t| *t != UNKNOWN)
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Acquire)
    }
    /// Whether everything before `end` has been decoded (or will never exist).
    fn ready(&self, end: i64) -> bool {
        self.decoded.load(Acquire) as i64 >= end || self.finished()
    }
    /// Adds `gain`-scaled stereo frames to channels `ch` and `ch + 1` of `out`. Silent outside the
    /// file.
    fn mix_into(
        &self,
        start: i64,
        out: &mut [f32],
        stride: usize,
        ch: usize,
        gain: impl Fn(usize) -> f32,
    ) {
        let limit = self.decoded.load(Acquire) as i64;
        let n = out.len() / stride;
        let mut i = (-start).clamp(0, n as i64) as usize;
        while i < n {
            let pos = start + i as i64;
            if pos >= limit {
                return;
            }
            let (c, off) = (pos as usize / CHUNK, pos as usize % CHUNK);
            let Some(chunk) = self.chunks[c].get() else { return };
            let m = (n - i).min(CHUNK - off).min((limit - pos) as usize);
            for k in 0..m {
                let g = gain(i + k) / 32768.0;
                out[(i + k) * stride + ch] += chunk[(off + k) * 2] as f32 * g;
                out[(i + k) * stride + ch + 1] += chunk[(off + k) * 2 + 1] as f32 * g;
            }
            i += m;
        }
    }
}

struct Writer<'a> {
    buf: &'a StemBuffer,
    cur: Vec<i16>,
    index: usize,
}
impl<'a> Writer<'a> {
    fn new(buf: &'a StemBuffer) -> Self {
        Self { buf, cur: Vec::with_capacity(CHUNK * 2), index: 0 }
    }
    /// False when the table is full.
    fn push(&mut self, samples: &[f32]) -> bool {
        for s in samples {
            self.cur.push((s * 32768.0).round_ties_even() as i16); // `as` saturates
            if self.cur.len() == CHUNK * 2 && !self.flush() {
                return false;
            }
        }
        true
    }
    fn flush(&mut self) -> bool {
        let Some(slot) = self.buf.chunks.get(self.index) else { return false };
        let frames = self.cur.len() / 2;
        let _ = slot.set(
            std::mem::replace(&mut self.cur, Vec::with_capacity(CHUNK * 2)).into_boxed_slice(),
        );
        self.index += 1;
        self.buf.decoded.fetch_add(frames as u64, Release);
        true
    }
    fn finish(mut self) {
        if !self.cur.is_empty() {
            self.flush();
        }
        self.buf.total.store(self.buf.decoded.load(Relaxed), Release);
        self.buf.finished.store(true, Release);
    }
}

/// Decodes a file piece by piece to interleaved stereo at 48 kHz.
pub(crate) struct Decoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    src: Option<Src>,
    /// Length after conversion as the container claims it.
    pub frames: Option<u64>,
    raw: Vec<f32>,
    stereo: Vec<f32>,
    done: bool,
}

pub(crate) fn open(path: &Path) -> Result<Decoder> {
    let fail = |reason: String| Error::Decode { path: path.display().to_string(), reason };
    let file = std::fs::File::open(path).map_err(|e| fail(e.to_string()))?;
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let format = symphonia::default::get_probe()
        .probe(&hint, mss, Default::default(), Default::default())
        .map_err(|e| fail(e.to_string()))?;
    let track =
        format.default_track(TrackType::Audio).ok_or_else(|| fail("no audio track".into()))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| fail("unknown codec".into()))?;
    let rate = params
        .sample_rate
        .filter(|r| (8000..=384_000).contains(r))
        .ok_or_else(|| fail("unsupported sample rate".into()))?;
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| fail(e.to_string()))?;
    let frames =
        track.num_frames.map(|n| (n as f64 * SAMPLE_RATE as f64 / rate as f64).round() as u64);
    if frames.is_some_and(|f| f > MAX_FRAMES) {
        return Err(fail("longer than two hours".into()));
    }
    let id = track.id;
    let src = if rate == SAMPLE_RATE { None } else { Some(Src::new(rate).map_err(fail)?) };
    Ok(Decoder {
        format,
        decoder,
        track: id,
        src,
        frames,
        raw: vec![],
        stereo: vec![],
        done: false,
    })
}
impl Decoder {
    /// Appends the next piece to `out`; false when that was the last one. After an error `out`
    /// still got everything before it.
    pub fn next(&mut self, out: &mut Vec<f32>) -> std::result::Result<bool, String> {
        if self.done {
            return Ok(false);
        }
        let result = self.packet(out);
        if !matches!(result, Ok(true)) {
            self.done = true;
            if let Some(s) = &mut self.src {
                s.finish(out)?;
            }
        }
        result
    }
    fn packet(&mut self, out: &mut Vec<f32>) -> std::result::Result<bool, String> {
        let Some(packet) = self.format.next_packet().map_err(|e| e.to_string())? else {
            return Ok(false);
        };
        if packet.track_id != self.track {
            return Ok(true);
        }
        let audio = match self.decoder.decode(&packet) {
            Ok(a) => a,
            Err(SymError::DecodeError(e)) => {
                tracing::warn!("skipping damaged audio packet: {e}");
                return Ok(true);
            }
            Err(e) => return Err(e.to_string()),
        };
        self.raw.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut self.raw);
        to_stereo(&self.raw, audio.spec().channels().count(), &mut self.stereo);
        match &mut self.src {
            Some(s) => s.push(&self.stereo, out)?,
            None => out.extend_from_slice(&self.stereo),
        }
        Ok(true)
    }
}

/// Streaming sample-rate conversion that keeps sample 0 at sample 0.
struct Src {
    rs: Fft<f32>,
    input: Vec<f32>,
    out: Vec<f32>,
    skip: usize,
    fed: u64,
    made: u64,
    ratio: f64,
}
impl Src {
    fn new(rate: u32) -> std::result::Result<Self, String> {
        let rs = Fft::<f32>::new(rate as usize, SAMPLE_RATE as usize, 1024, 2, FixedSync::Input)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            out: vec![0.0; rs.output_frames_max() * 2],
            skip: rs.output_delay(),
            rs,
            input: Vec::new(),
            fed: 0,
            made: 0,
            ratio: SAMPLE_RATE as f64 / rate as f64,
        })
    }
    /// Appends whatever is ready to `sink`.
    fn run(&mut self, sink: &mut Vec<f32>) -> std::result::Result<(), String> {
        let mut used = 0;
        loop {
            let need = self.rs.input_frames_next();
            if self.input.len() / 2 - used < need {
                break;
            }
            let frames = self.out.len() / 2;
            let src = InterleavedSlice::new(&self.input[used * 2..(used + need) * 2], 2, need)
                .map_err(|e| e.to_string())?;
            let mut dst =
                InterleavedSlice::new_mut(&mut self.out, 2, frames).map_err(|e| e.to_string())?;
            let (_, n) =
                self.rs.process_into_buffer(&src, &mut dst, None).map_err(|e| e.to_string())?;
            used += need;
            let skip = self.skip.min(n);
            self.skip -= skip;
            let total = (self.fed as f64 * self.ratio).round() as u64;
            let keep = ((n - skip) as u64).min(total.saturating_sub(self.made)) as usize;
            self.made += keep as u64;
            sink.extend_from_slice(&self.out[skip * 2..(skip + keep) * 2]);
        }
        self.input.drain(..used * 2);
        Ok(())
    }
    fn push(&mut self, s: &[f32], sink: &mut Vec<f32>) -> std::result::Result<(), String> {
        self.input.extend_from_slice(s);
        self.fed += s.len() as u64 / 2;
        self.run(sink)
    }
    fn finish(&mut self, sink: &mut Vec<f32>) -> std::result::Result<(), String> {
        let total = (self.fed as f64 * self.ratio).round() as u64;
        while self.made < total {
            let before = self.made;
            self.input.resize(self.input.len() + self.rs.input_frames_max() * 2, 0.0);
            self.run(sink)?;
            if self.made == before && self.skip == 0 {
                break;
            }
        }
        Ok(())
    }
}

fn to_stereo(src: &[f32], ch: usize, out: &mut Vec<f32>) {
    out.clear();
    match ch {
        0 => {}
        1 => out.extend(src.iter().flat_map(|s| [*s, *s])),
        2 => out.extend_from_slice(src),
        // L R C LFE …: fold the centre in, ignore the rest.
        _ => out
            .extend(src.chunks_exact(ch).flat_map(|f| [f[0] + f[2] * 0.707, f[1] + f[2] * 0.707])),
    }
}

fn decode(mut d: Decoder, buf: &StemBuffer) -> std::result::Result<(), String> {
    let mut sink = Writer::new(buf);
    let mut piece = vec![];
    let mut result = Ok(true);
    while matches!(result, Ok(true)) && !buf.cancel.load(Relaxed) {
        piece.clear();
        result = d.next(&mut piece);
        if !sink.push(&piece) {
            result = Err("longer than two hours, truncated".into());
        }
    }
    sink.finish();
    result.map(|_| ())
}

pub struct Stem {
    pub buf: Arc<StemBuffer>,
    pub gain: f32,
}

/// A loaded song. Slots: instrumental (or the untouched original), lead, backing.
pub struct SongAudio {
    pub slots: [Option<Stem>; 3],
    /// Man and woman of a duet, to be heard in place of lead and backing.
    voices: Option<[Stem; 2]>,
    /// 0 for everybody, 1 for the man, 2 for the woman: what is wanted, and what the last block
    /// had.
    guide: AtomicU8,
    heard: AtomicU8,
}
impl Drop for SongAudio {
    fn drop(&mut self) {
        self.stems().for_each(|b| b.cancel.store(true, Relaxed));
    }
}

pub fn ms_to_frames(ms: f64) -> i64 {
    (ms * SAMPLE_RATE as f64 / 1000.0).round() as i64
}
pub fn frames_to_ms(f: f64) -> f64 {
    f * 1000.0 / SAMPLE_RATE as f64
}

impl SongAudio {
    /// Opens the stems (errors surface here) and decodes them on background threads.
    pub fn open(paths: &SongPaths) -> Result<Arc<Self>> {
        let (song, jobs) = Self::prepare(paths)?;
        for (o, buf, path) in jobs {
            let run = move || {
                let t = std::time::Instant::now();
                match decode(o, &buf) {
                    Ok(()) => {
                        tracing::debug!(path, ms = t.elapsed().as_millis() as u64, "stem decoded")
                    }
                    Err(e) => {
                        tracing::error!(path, "stem decoding stopped: {e}");
                        let _ = buf.error.set(format!("{path}: {e}"));
                        buf.total.store(buf.decoded.load(Acquire), Release);
                        buf.finished.store(true, Release);
                    }
                }
            };
            std::thread::Builder::new()
                .name("kara-decode".into())
                .spawn(run)
                .map_err(|e| Error::Decode { path: String::new(), reason: e.to_string() })?;
        }
        Ok(song)
    }
    /// Same, but returns only when everything is decoded.
    pub fn open_blocking(paths: &SongPaths) -> Result<Arc<Self>> {
        let (song, jobs) = Self::prepare(paths)?;
        for (o, buf, path) in jobs {
            decode(o, &buf).map_err(|reason| Error::Decode { path, reason })?;
        }
        Ok(song)
    }
    #[allow(clippy::type_complexity)]
    fn prepare(p: &SongPaths) -> Result<(Arc<Self>, Vec<(Decoder, Arc<StemBuffer>, String)>)> {
        let slots = p.slots().ok_or(Error::NoStems)?;
        let mut jobs = vec![];
        let mut out = [None, None, None];
        for (slot, file) in out.iter_mut().zip(slots) {
            let Some(f) = file else { continue };
            let o = open(&f.path)?;
            let buf = Arc::new(StemBuffer::new(o.frames));
            jobs.push((o, buf.clone(), f.path.display().to_string()));
            *slot = Some(Stem { buf, gain: f.gain() });
        }
        // Nice to have, so a damaged file is no reason not to sing.
        let voice = |f: &StemFile| {
            open(&f.path).inspect_err(|e| tracing::warn!("no single guide voice: {e}")).ok().map(
                |o| {
                    (
                        Stem { buf: Arc::new(StemBuffer::new(o.frames)), gain: f.gain() },
                        o,
                        f.path.display().to_string(),
                    )
                },
            )
        };
        let voices = p
            .male
            .as_ref()
            .zip(p.female.as_ref())
            .filter(|_| out[1].is_some())
            .and_then(|(m, f)| voice(m).zip(voice(f)))
            .map(|(m, f)| {
                [m, f].map(|(stem, o, path)| {
                    jobs.push((o, stem.buf.clone(), path));
                    stem
                })
            });
        Ok((
            Arc::new(Self { slots: out, voices, guide: AtomicU8::new(0), heard: AtomicU8::new(0) }),
            jobs,
        ))
    }
    /// Whose original voice is heard. No effect on songs without separate voices.
    pub fn set_guide(&self, v: Option<GuideVoice>) {
        let v = if self.voices.is_some() {
            match v {
                None => 0,
                Some(GuideVoice::Male) => 1,
                Some(GuideVoice::Female) => 2,
            }
        } else {
            0
        };
        self.guide.store(v, Relaxed);
    }
    /// From interleaved stereo samples at 48 kHz: instrumental, lead, backing.
    pub fn from_samples(stems: [Option<&[f32]>; 3]) -> Arc<Self> {
        Self::from_voices(stems, None)
    }
    /// The same with the two singers of a duet.
    pub fn from_voices(stems: [Option<&[f32]>; 3], voices: Option<[&[f32]; 2]>) -> Arc<Self> {
        let stem = |s: &[f32]| Stem { buf: Arc::new(StemBuffer::from_samples(s)), gain: 1.0 };
        Arc::new(Self {
            slots: stems.map(|s| s.map(stem)),
            voices: voices.map(|v| v.map(stem)),
            guide: AtomicU8::new(0),
            heard: AtomicU8::new(0),
        })
    }
    fn stems(&self) -> impl Iterator<Item = &StemBuffer> {
        self.slots.iter().flatten().chain(self.voices.iter().flatten()).map(|s| &*s.buf)
    }
    /// Length in frames; `i64::MAX` while a container without a length is still being decoded.
    pub fn frames(&self) -> i64 {
        self.stems().map(|b| b.frames().map_or(i64::MAX, |f| f as i64)).max().unwrap_or(0)
    }
    /// The first stem that could not be decoded completely.
    pub fn error(&self) -> Option<&str> {
        self.stems().find_map(|b| b.error.get().map(String::as_str))
    }
    pub fn ready(&self, end: i64) -> bool {
        self.stems().all(|b| b.ready(end))
    }
    #[cfg(test)]
    pub fn finished(&self) -> bool {
        self.stems().all(|b| b.finished())
    }
    /// Adds six interleaved channels (three stereo slots) starting at song frame `start`.
    pub fn mix_into(&self, start: i64, out: &mut [f32], env: impl Fn(usize) -> f32) {
        let to = self.guide.load(Relaxed);
        let from = self.heard.swap(to, Relaxed);
        // Fades from one voice to the other within the block.
        let n = (out.len() / 6).max(1) as f32;
        let share = move |g: u8, i: usize| match (from == g, to == g) {
            (true, true) => 1.0,
            (false, false) => 0.0,
            (true, false) => 1.0 - i as f32 / n,
            (false, true) => i as f32 / n,
        };
        for (k, stem) in self.slots.iter().enumerate() {
            if let Some(s) = stem
                && (k == 0 || from == 0 || to == 0)
            {
                s.buf.mix_into(start, out, 6, k * 2, |i| {
                    s.gain * env(i) * if k == 0 { 1.0 } else { share(0, i) }
                });
            }
        }
        for (g, s) in (1u8..).zip(self.voices.iter().flatten()) {
            if from == g || to == g {
                s.buf.mix_into(start, out, 6, 2, |i| s.gain * env(i) * share(g, i))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(n: usize, rate: f64, hz: f64) -> Vec<f32> {
        (0..n)
            .map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / rate).sin()) as f32)
            .collect()
    }
    fn write_wav(path: &Path, mono: &[f32], rate: u32) {
        let mut w = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        mono.iter().for_each(|s| w.write_sample(*s).unwrap());
        w.finalize().unwrap();
    }
    #[test]
    fn resampled_file_stays_aligned() {
        let dir = crate::testing::temp_dir("src");
        let path = dir.join("original.wav");
        write_wav(&path, &tone(44100 * 3, 44100.0, 441.0), 44100);
        let song = SongAudio::open_blocking(&SongPaths::from_dir(&dir)).unwrap();
        assert_eq!(song.frames(), 48000 * 3);
        let mut out = vec![0.0; 6 * 48000];
        song.mix_into(48000, &mut out, |_| 1.0);
        let want = tone(96000, 48000.0, 441.0);
        let err =
            out.chunks(6).zip(&want[48000..]).map(|(a, b)| (a[0] - b).abs()).fold(0.0, f32::max);
        assert!(err < 2e-3, "{err}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn one_voice_of_a_duet() {
        let level = |v: f32| vec![v; 2 * 48_000];
        let (inst, lead, back, man, woman) =
            (level(0.1), level(0.5), level(0.05), level(0.3), level(0.25));
        let song =
            SongAudio::from_voices([Some(&inst), Some(&lead), Some(&back)], Some([&man, &woman]));
        let block = || {
            let mut out = vec![0.0; 6 * 480];
            song.mix_into(0, &mut out, |_| 1.0);
            out
        };
        let near =
            |f: &[f32], want: [f32; 3]| f.chunks(2).zip(want).all(|(a, b)| (a[0] - b).abs() < 1e-3);
        assert!(block().chunks(6).all(|f| near(f, [0.1, 0.5, 0.05])));
        song.set_guide(Some(GuideVoice::Female));
        let fade = block();
        assert!(
            near(&fade[..6], [0.1, 0.5, 0.05])
                && fade
                    .chunks(6)
                    .zip(fade.chunks(6).skip(1))
                    .all(|(a, b)| (a[2] - b[2]).abs() < 2e-3)
        );
        assert!(block().chunks(6).all(|f| near(f, [0.1, 0.25, 0.0])));
        song.set_guide(Some(GuideVoice::Male));
        block();
        assert!(block().chunks(6).all(|f| near(f, [0.1, 0.3, 0.0])));
        // Other songs do not care.
        let solo = SongAudio::from_samples([Some(&inst), Some(&lead), None]);
        solo.set_guide(Some(GuideVoice::Male));
        let mut out = vec![0.0; 6];
        solo.mix_into(0, &mut out, |_| 1.0);
        assert!(near(&out, [0.1, 0.5, 0.0]));
    }
    #[test]
    fn flac_roundtrip_and_seek_are_exact() {
        let dir = crate::testing::temp_dir("flac");
        let pcm: Vec<i32> = (0..200_000).map(|i| ((i * 7919) % 60000) - 30000).collect();
        let mut w = flac_codec::encode::FlacSampleWriter::create(
            dir.join("original.flac"),
            Default::default(),
            48000,
            16,
            1,
            None,
        )
        .unwrap();
        w.write(&pcm).unwrap();
        w.finalize().unwrap();
        let song = SongAudio::open(&SongPaths::from_dir(&dir)).unwrap();
        while !song.finished() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(song.frames(), 200_000);
        let mut out = vec![0.0; 6 * 100];
        song.mix_into(123_456, &mut out, |_| 1.0);
        for (i, f) in out.chunks(6).enumerate() {
            assert_eq!((f[1] * 32768.0).round() as i32, pcm[123_456 + i]);
        }
        drop(song);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn missing_and_broken_files_are_errors() {
        assert!(matches!(SongAudio::open(&SongPaths::default()), Err(Error::NoStems)));
        let dir = crate::testing::temp_dir("broken");
        std::fs::write(dir.join("original.flac"), b"not audio at all").unwrap();
        assert!(matches!(SongAudio::open(&SongPaths::from_dir(&dir)), Err(Error::Decode { .. })));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
