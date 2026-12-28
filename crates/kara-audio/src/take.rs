//! Finished files from a recorded take: the song in the key and at the speed that was sung, voices
//! with their effects, and the mix of both. Needs no devices and only seconds of audio in memory.
//!
//! Everything written here is FLAC with 48 kHz and 16 bits, starts at song time 0 and runs at the
//! speed of the take: second `t` is `t * 1000 * meta.rate` ms of the song, as in the recording. A
//! file gets its name only once it is complete.

use crate::deck::{BLOCK, FADE, Tune};
use crate::flac::{Flac, failed, pcm};
use crate::source::{Decoder, SongPaths, StemFile, open};
use crate::stretch::Stretch;
use crate::{Error, Result, SAMPLE_RATE};
use crossbeam_channel::bounded;
use kara_core::{KeyMark, VoiceFx, VoiceMeta};
pub use kara_dsp::voice::VoiceGuide;
use kara_dsp::voice::{Limiter, VoiceChain};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod delay;
pub use delay::delay;

/// Called several times per second with the share that is done, 0–1. Returning false cancels.
pub type Progress<'a> = dyn FnMut(f32) -> bool + 'a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    Instrumental,
    Backing,
    Lead,
}

/// What [`mix`] puts together. Gains are factors.
#[derive(Debug, Clone, PartialEq)]
pub struct Mix {
    /// Without any files there are only the voices.
    pub paths: SongPaths,
    pub meta: VoiceMeta,
    /// For tune, harmony and echo in time with the song.
    pub guide: Option<Arc<VoiceGuide>>,
    pub instrumental: f32,
    pub backing: f32,
    pub lead: f32,
    /// Parts of the song (ms) in which the lead vocal is at least as loud as the instrumental.
    pub fill: Vec<(f64, f64)>,
    pub voices: Vec<Voice>,
    /// Length of the song at its own speed.
    pub duration_ms: f64,
    /// Only a part of it.
    pub cut: Option<Cut>,
}
/// A part of the song (ms). It sounds exactly as within the whole mix, apart from the fades.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub start_ms: f64,
    pub end_ms: f64,
    /// In the time of the finished file. Only where something was cut off, and then never less than
    /// 10 ms, so that it does not click.
    pub fade_in_ms: f32,
    pub fade_out_ms: f32,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    /// As `stop_recording` writes them, or a WAV file of any usual rate.
    pub path: PathBuf,
    pub fx: VoiceFx,
    pub gain: f32,
    /// Positive makes the voice later. Up to 500 ms either way.
    pub delay_ms: f32,
    /// Sings only in these parts of the song (ms), which apply after the delay; empty stands for
    /// all of it. Echo and reverb ring on.
    pub windows: Vec<(f64, f64)>,
    /// The keys it was sung in, where everybody had their own; empty if they are those of the song.
    /// The voice is then moved to the key of the song, by half an octave at most.
    pub keys: Vec<KeyMark>,
}

const SR: f64 = SAMPLE_RATE as f64;
/// Fade at both ends of a window, inside of it.
const EDGE: i64 = SAMPLE_RATE as i64 / 100;
/// A tail is over after this long below -80 dB, longer than the slowest echo.
const QUIET: i64 = SAMPLE_RATE as i64;
const LONGEST_TAIL: i64 = 12 * SAMPLE_RATE as i64;

/// One stem as the singers heard it, with the gain of the file. Untouched where key and speed are
/// the original ones. False if the song has no such stem; without separated stems the original
/// counts as the instrumental.
pub fn stem(
    paths: &SongPaths,
    which: Stem,
    meta: &VoiceMeta,
    out: &Path,
    progress: &mut Progress,
) -> Result<bool> {
    let slots = paths.slots().ok_or(Error::NoStems)?;
    let Some(file) = pick(&slots, which) else { return Ok(false) };
    let mut longest = 0;
    for f in slots.iter().flatten() {
        longest = longest.max(frames(&f.path)?);
    }
    let mut source = StemSource::new(file, which, meta)?;
    let total = (longest as f64 / speed(meta)).round() as i64;
    render(
        vec![Box::new(move |b| source.fill(b))],
        &Output {
            path: out,
            mono: false,
            limit: false,
            from: 0,
            total,
            fades: [0; 2],
            tail: false,
        },
        progress,
    )?;
    Ok(true)
}

/// A recorded voice with effects, and with the end of its echo and reverb. `raw` is mono, or is
/// mixed to mono. `sung` as in [`Voice::keys`].
#[allow(clippy::too_many_arguments)]
pub fn voice(
    raw: &Path,
    fx: &VoiceFx,
    sung: &[KeyMark],
    guide: Option<Arc<VoiceGuide>>,
    meta: &VoiceMeta,
    mono: bool,
    out: &Path,
    progress: &mut Progress,
) -> Result<()> {
    let total = frames(raw)?;
    let v = Voice {
        path: raw.into(),
        fx: fx.clone(),
        gain: 1.0,
        delay_ms: 0.0,
        windows: vec![],
        keys: sung.to_vec(),
    };
    let mut source = VoiceSource::new(&v, guide, meta)?;
    render(
        vec![Box::new(move |b| source.fill(b))],
        &Output { path: out, mono, limit: true, from: 0, total, fades: [0; 2], tail: true },
        progress,
    )
}

/// Stems and voices together, limited to -0.3 dB, exactly `duration_ms / rate` long, or as long as
/// the cut. What comes before a cut is made too and thrown away: effects, limiter and stretching
/// depend on it.
pub fn mix(job: &Mix, out: &Path, progress: &mut Progress) -> Result<()> {
    if !(job.duration_ms.is_finite() && job.duration_ms > 0.0) {
        return Err(Error::Invalid("duration".into()));
    }
    let rate = speed(&job.meta);
    let mut sources: Vec<Source> = vec![];
    let slots = job.paths.slots().unwrap_or_default();
    for (which, gain) in [
        (Stem::Instrumental, job.instrumental),
        (Stem::Backing, job.backing),
        (Stem::Lead, job.lead),
    ] {
        let gain = factor(gain);
        let mut fill = Windows::new(if which == Stem::Lead { &job.fill } else { &[] }, rate);
        let Some(file) = pick(&slots, which).filter(|_| gain > 0.0 || !fill.spans.is_empty())
        else {
            continue;
        };
        // As loud as in the original song, like the live engine.
        let loud = factor(job.instrumental);
        let mut source = StemSource::new(file, which, &job.meta)?;
        let mut at = 0;
        sources.push(Box::new(move |b| {
            source.fill(b)?;
            for f in b.chunks_exact_mut(2) {
                let g = gain.max(fill.level(at) * loud);
                (f[0], f[1], at) = (f[0] * g, f[1] * g, at + 1);
            }
            Ok(())
        }));
    }
    for v in &job.voices {
        let mut source = VoiceSource::new(v, job.guide.clone(), &job.meta)?;
        sources.push(Box::new(move |b| source.fill(b)));
    }
    let frame = |ms: f64| (ms.clamp(0.0, job.duration_ms) * SR / 1000.0 / rate).round() as i64;
    let whole = frame(job.duration_ms);
    let (from, to, fades) = job.cut.map_or((0, whole, [0; 2]), |c| {
        let (from, to) = (frame(c.start_ms), frame(c.end_ms));
        let fade = |ms: f32, cut: bool| {
            if cut {
                ((ms.clamp(0.0, 60_000.0) as f64 * SR / 1000.0) as i64)
                    .max(EDGE)
                    .min((to - from) / 2)
            } else {
                0
            }
        };
        (from, to, [fade(c.fade_in_ms, from > 0), fade(c.fade_out_ms, to < whole)])
    });
    if from >= to {
        return Err(Error::Invalid("cut".into()));
    }
    render(
        sources,
        &Output { path: out, mono: false, limit: true, from, total: to - from, fades, tail: false },
        progress,
    )
}

// ---- levels

/// Loudness of the sung parts in LUFS, optionally only within `windows` (song ms). Pauses do not
/// count. `None` if the file cannot be read or has nothing above -55 LUFS.
pub fn level_db(raw: &Path, meta: &VoiceMeta, windows: &[(f64, f64)]) -> Option<f32> {
    loudness(raw, -55.0, (!windows.is_empty()).then(|| Windows::new(windows, speed(meta))))
}
/// Loudness of the instrumental, or of the original if there is none, with the gain of the file.
pub fn song_level_db(paths: &SongPaths) -> Option<f32> {
    let file = paths.slots()?[0]?;
    Some(loudness(&file.path, -70.0, None)? + 20.0 * file.gain().log10())
}
/// How far a voice sits above the instrumental while it sings. A little in front, so that it can be
/// followed without covering the band; much more sounds like singing over a radio.
const LEAD_OVER_SONG_DB: f32 = 1.5;
/// Gain that puts a voice in front of an instrumental played at its own level. Both levels in LUFS.
pub fn suggest_gain_db(voice: f32, song: f32) -> f32 {
    let g = song + LEAD_OVER_SONG_DB - voice;
    if g.is_finite() { g.clamp(-12.0, 18.0) } else { 0.0 }
}

/// Integrated loudness after ITU-R BS.1770: weighted like the ear, in blocks of 400 ms, without
/// those 10 dB below the rest or below `silence`.
fn loudness(path: &Path, silence: f64, mut only: Option<Windows>) -> Option<f32> {
    const HOP: usize = SAMPLE_RATE as usize / 10;
    let mut dec = open(path).inspect_err(|e| tracing::warn!("level: {e}")).ok()?;
    let (mut piece, mut hops, mut sum, mut n, mut at) = (vec![], vec![], 0.0f64, 0, 0);
    let mut weight = [Weight::default(), Weight::default()];
    loop {
        piece.clear();
        let more = dec
            .next(&mut piece)
            .inspect_err(|e| tracing::warn!("level of {}: {e}", path.display()))
            .ok()?;
        for f in piece.chunks_exact(2) {
            for (w, x) in weight.iter_mut().zip(f) {
                let y = w.tick(*x as f64);
                sum += y * y;
            }
            (n, at) = (n + 1, at + 1);
            if n == HOP {
                if only.as_mut().is_none_or(|w| w.level(at - HOP as i64 / 2) > 0.0) {
                    hops.push(sum / HOP as f64);
                }
                (sum, n) = (0.0, 0);
            }
        }
        if !more {
            break;
        }
    }
    let db = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
    let blocks: Vec<f64> = hops
        .windows(4.min(hops.len().max(1)))
        .map(|w| w.iter().sum::<f64>() / w.len() as f64)
        .collect();
    let mean = |gate: f64| {
        let loud: Vec<f64> = blocks.iter().copied().filter(|b| db(*b) > gate).collect();
        (!loud.is_empty()).then(|| db(loud.iter().sum::<f64>() / loud.len() as f64))
    };
    mean((mean(silence)? - 10.0).max(silence)).map(|l| l as f32)
}
/// The two filters of BS.1770 at 48 kHz: a head, and the ear's indifference to bass.
#[derive(Default)]
struct Weight([[f64; 2]; 2]);
impl Weight {
    fn tick(&mut self, x: f64) -> f64 {
        const C: [([f64; 3], [f64; 2]); 2] = [
            (
                [1.53512485958697, -2.69169618940638, 1.19839281085285],
                [-1.69065929318241, 0.73248077421585],
            ),
            ([1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]),
        ];
        self.0.iter_mut().zip(C).fold(x, |x, (z, (b, a))| {
            let y = b[0] * x + z[0];
            *z = [b[1] * x - a[0] * y + z[1], b[2] * x - a[1] * y];
            y
        })
    }
}

// ---- output

/// Fills the next piece of interleaved stereo.
type Source = Box<dyn FnMut(&mut [f32]) -> Result<()> + Send>;

struct Output<'a> {
    path: &'a Path,
    mono: bool,
    limit: bool,
    /// Frames thrown away at the beginning.
    from: i64,
    total: i64,
    /// Frames that fade in and out.
    fades: [i64; 2],
    /// Go on until it is quiet.
    tail: bool,
}

/// Runs every source on a thread of its own and writes their sum.
fn render(sources: Vec<Source>, o: &Output, progress: &mut Progress) -> Result<()> {
    let mut part = o.path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = write(sources, o, &part, progress)
        .and_then(|()| std::fs::rename(&part, o.path).map_err(|e| failed(o.path, e)));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}
fn write(sources: Vec<Source>, o: &Output, path: &Path, progress: &mut Progress) -> Result<()> {
    const PIECE: usize = BLOCK * 64;
    let mut file = Flac::create(path, if o.mono { 1 } else { 2 })?;
    std::thread::scope(|scope| {
        let feeds: Vec<_> = sources
            .into_iter()
            .map(|mut source| {
                let (tx, rx) = bounded(2);
                scope.spawn(move || {
                    loop {
                        let mut b = vec![0.0f32; PIECE * 2];
                        let r = source(&mut b).map(|()| b);
                        let last = r.is_err();
                        // Nobody listens any more once everything is written, or after an error
                        // elsewhere.
                        if tx.send(r).is_err() || last {
                            return;
                        }
                    }
                });
                rx
            })
            .collect();
        let mut limiter = o.limit.then(|| Limiter::new(SAMPLE_RATE as f32));
        let lead = o.from + if o.limit { Limiter::LATENCY as i64 } else { 0 };
        let mut skip = lead;
        let mut sum = vec![0.0f32; PIECE * 2];
        // Quiet pieces of the tail, written only if something follows.
        let mut held: Vec<i16> = vec![];
        let (mut at, mut quiet) = (0, 0);
        while at < o.total || (o.tail && quiet < QUIET && at < o.total + LONGEST_TAIL) {
            sum.fill(0.0);
            for f in &feeds {
                let b = f.recv().map_err(|_| Error::Stopped)??;
                sum.iter_mut().zip(b).for_each(|(s, b)| *s += b);
            }
            if let Some(l) = &mut limiter {
                l.process(&mut sum);
            }
            let drop = skip.min(PIECE as i64);
            skip -= drop;
            let x = &mut sum[drop as usize * 2..];
            let n = (x.len() / 2) as i64;
            let rest = (o.total - at).clamp(0, n);
            let (song, tail) = x.split_at_mut(rest as usize * 2);
            if o.fades != [0; 2] {
                for (i, f) in song.chunks_exact_mut(2).enumerate() {
                    let t = at + i as i64;
                    let g = ramp(t, o.fades[0]) * ramp(o.total - t, o.fades[1]);
                    (f[0], f[1]) = (f[0] * g, f[1] * g);
                }
            }
            let samples = |x: &[f32]| -> Vec<i16> {
                if o.mono {
                    x.chunks_exact(2).map(|f| pcm((f[0] + f[1]) * 0.5)).collect()
                } else {
                    x.iter().map(|s| pcm(*s)).collect()
                }
            };
            file.write(samples(song))?;
            if o.tail && !tail.is_empty() {
                held.extend(samples(tail));
                if tail.iter().any(|s| s.abs() > 1e-4) {
                    file.write(held.drain(..))?;
                    quiet = 0;
                } else {
                    quiet += n - rest;
                }
            }
            at += n;
            if !progress(((lead - skip + at) as f32 / (lead + o.total).max(1) as f32).min(1.0)) {
                return Err(Error::Cancelled);
            }
        }
        Ok(())
    })?;
    file.finish()
}

/// Straight from 0 to 1 within `len` frames.
fn ramp(at: i64, len: i64) -> f32 {
    if at >= len { 1.0 } else { at as f32 / len as f32 }
}

// ---- input

fn speed(meta: &VoiceMeta) -> f64 {
    Tune::new(meta.rate, 0.0).rate
}
fn factor(gain: f32) -> f32 {
    if gain.is_finite() { gain.clamp(0.0, 16.0) } else { 0.0 }
}
fn pick<'a>(slots: &[Option<&'a StemFile>; 3], which: Stem) -> Option<&'a StemFile> {
    slots[match which {
        Stem::Instrumental => 0,
        Stem::Lead => 1,
        Stem::Backing => 2,
    }]
}
/// Length at 48 kHz. Read to the end if the file does not say.
fn frames(path: &Path) -> Result<i64> {
    let mut dec = open(path)?;
    if let Some(n) = dec.frames {
        return Ok(n as i64);
    }
    let (mut piece, mut n) = (vec![], 0);
    loop {
        piece.clear();
        let more = dec
            .next(&mut piece)
            .map_err(|reason| Error::Decode { path: path.display().to_string(), reason })?;
        n += piece.len() as i64 / 2;
        if !more {
            return Ok(n);
        }
    }
}

/// Parts of the song in output frames, asked from front to back.
struct Windows {
    spans: Vec<(i64, i64)>,
    i: usize,
}
impl Windows {
    fn new(ms: &[(f64, f64)], rate: f64) -> Self {
        let frame = |ms: f64| (ms.clamp(-1e9, 1e9) * SR / 1000.0 / rate).round() as i64;
        let mut all: Vec<_> =
            ms.iter().filter(|w| w.1 > w.0).map(|w| (frame(w.0), frame(w.1))).collect();
        all.sort_unstable();
        let mut spans: Vec<(i64, i64)> = vec![];
        for w in all {
            match spans.last_mut() {
                // No dip where one line follows the other.
                Some(l) if w.0 <= l.1 + 2 * EDGE => l.1 = l.1.max(w.1),
                _ => spans.push(w),
            }
        }
        Self { spans, i: 0 }
    }
    fn level(&mut self, at: i64) -> f32 {
        while self.spans.get(self.i).is_some_and(|s| s.1 <= at) {
            self.i += 1;
        }
        self.spans
            .get(self.i)
            .map_or(0.0, |s| ((at - s.0).min(s.1 - at) as f32 / EDGE as f32).clamp(0.0, 1.0))
    }
}

/// Transposition by output frame.
struct Keys(Vec<(i64, f32)>);
impl Keys {
    fn new(meta: &VoiceMeta) -> Self {
        Self::of(&meta.keys, speed(meta))
    }
    fn of(keys: &[KeyMark], rate: f64) -> Self {
        Self(
            keys.iter()
                .map(|k| {
                    (
                        (k.at_ms * SR / 1000.0 / rate).round() as i64,
                        Tune::new(1.0, k.key as f32).key,
                    )
                })
                .collect(),
        )
    }
    fn at(&self, frame: i64) -> f32 {
        self.0.iter().rev().find(|k| k.0 <= frame).or(self.0.first()).map_or(0.0, |k| k.1)
    }
}

/// A file by position, read from front to back and a little way back. Silent outside.
struct Tape {
    dec: Decoder,
    path: String,
    buf: Vec<f32>,
    /// First frame in `buf`.
    at: i64,
    ended: bool,
}
impl Tape {
    /// Frames it can go back.
    const KEEP: usize = 1 << 15;
    fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            dec: open(path)?,
            path: path.display().to_string(),
            buf: vec![],
            at: 0,
            ended: false,
        })
    }
    fn read(&mut self, from: i64, out: &mut [f32]) -> Result<()> {
        out.fill(0.0);
        let to = from + out.len() as i64 / 2;
        while !self.ended && self.at + (self.buf.len() as i64 / 2) < to {
            let extra = (self.buf.len() / 2).saturating_sub(Self::KEEP);
            if extra > Self::KEEP {
                self.buf.drain(..extra * 2);
                self.at += extra as i64;
            }
            self.ended = !self
                .dec
                .next(&mut self.buf)
                .map_err(|reason| Error::Decode { path: self.path.clone(), reason })?;
        }
        debug_assert!(from >= self.at || self.at == 0, "read too far back");
        let (a, b) = (from.max(self.at), to.min(self.at + self.buf.len() as i64 / 2));
        if a < b {
            let start = (a - self.at) as usize * 2;
            let n = (b - a) as usize * 2;
            out[(a - from) as usize * 2..][..n].copy_from_slice(&self.buf[start..start + n]);
        }
        Ok(())
    }
}

/// The stretched voice of the deck for a single stem, see `deck::Stretched`.
struct Shift {
    stretch: Stretch,
    key: f32,
    formants: bool,
    fed: i64,
    frac: f64,
}
impl Shift {
    /// The first frame `make` returns is centred on song frame `v0`.
    fn start(tape: &mut Tape, v0: f64, rate: f64, key: f32, formants: bool) -> Result<Self> {
        let sr = SAMPLE_RATE as f32;
        let mut stretch = Stretch::new(2, sr);
        stretch.set_pitch(key, formants, sr);
        let delay = stretch.output_latency();
        let c0 = (v0 - delay as f64 * rate).round();
        let fed = c0 as i64 + stretch.input_latency() as i64;
        let mut history = vec![0.0; stretch.history() * 2];
        tape.read(fed - stretch.history() as i64, &mut history)?;
        stretch.seek(&history, rate);
        let mut s = Self { stretch, key, formants, fed, frac: 0.0 };
        let mut left = 2 * delay;
        while left > 0 {
            let n = left.min(BLOCK);
            s.make(tape, rate, key, &mut [0.0; BLOCK * 2][..n * 2])?;
            left -= n;
        }
        Ok(s)
    }
    fn make(&mut self, tape: &mut Tape, rate: f64, key: f32, out: &mut [f32]) -> Result<()> {
        if key != self.key {
            self.key = key;
            self.stretch.set_pitch(key, self.formants, SAMPLE_RATE as f32);
        }
        let want = self.frac + (out.len() / 2) as f64 * rate;
        let take = want.floor() as usize;
        let mut input = [0.0; BLOCK * 4];
        tape.read(self.fed, &mut input[..take * 2])?;
        self.stretch.process(&input[..take * 2], out);
        (self.fed, self.frac) = (self.fed + take as i64, want - take as f64);
        Ok(())
    }
}

struct StemSource {
    tape: Tape,
    gain: f32,
    rate: f64,
    keys: Keys,
    formants: bool,
    /// `None` passes the file on untouched.
    shift: Option<Shift>,
    /// Fading out after a change between the two, with the frames left.
    old: Option<(Option<Shift>, usize)>,
    at: i64,
}
impl StemSource {
    fn new(file: &StemFile, which: Stem, meta: &VoiceMeta) -> Result<Self> {
        Ok(Self {
            tape: Tape::open(&file.path)?,
            gain: file.gain(),
            rate: speed(meta),
            keys: Keys::new(meta),
            formants: which != Stem::Instrumental,
            shift: None,
            old: None,
            at: 0,
        })
    }
    fn fill(&mut self, out: &mut [f32]) -> Result<()> {
        out.chunks_mut(BLOCK * 2).try_for_each(|b| self.block(b))
    }
    fn block(&mut self, out: &mut [f32]) -> Result<()> {
        let key = self.keys.at(self.at);
        let plain = Tune { rate: self.rate, key }.plain();
        if plain != self.shift.is_none() {
            let new = if plain {
                None
            } else {
                Some(Shift::start(
                    &mut self.tape,
                    self.at as f64 * self.rate,
                    self.rate,
                    key,
                    self.formants,
                )?)
            };
            let old = std::mem::replace(&mut self.shift, new);
            self.old = (self.at > 0).then_some((old, FADE));
        }
        Self::make(&mut self.tape, &mut self.shift, self.at, self.rate, &self.keys, out)?;
        if let Some((old, left)) = &mut self.old {
            let mut prev = [0.0; BLOCK * 2];
            let prev = &mut prev[..out.len()];
            Self::make(&mut self.tape, old, self.at, self.rate, &self.keys, prev)?;
            for (o, p) in out.chunks_exact_mut(2).zip(prev.chunks_exact(2)) {
                let g = *left as f32 / FADE as f32;
                o[0] += (p[0] - o[0]) * g;
                o[1] += (p[1] - o[1]) * g;
                *left = left.saturating_sub(1);
            }
            if *left == 0 {
                self.old = None;
            }
        }
        out.iter_mut().for_each(|s| *s *= self.gain);
        self.at += out.len() as i64 / 2;
        Ok(())
    }
    fn make(
        tape: &mut Tape,
        shift: &mut Option<Shift>,
        at: i64,
        rate: f64,
        keys: &Keys,
        out: &mut [f32],
    ) -> Result<()> {
        match shift {
            None => tape.read(at, out),
            // What it makes now is heard half a window later.
            Some(s) => s.make(tape, rate, keys.at(at + s.stretch.output_latency() as i64), out),
        }
    }
}

/// The same note in the closest octave: men and women who sing together are an octave apart anyway,
/// and a voice sounds natural only when it is not moved far.
fn nearest(semitones: f32) -> f32 {
    (semitones + 6.0).rem_euclid(12.0) - 6.0
}

struct VoiceSource {
    tape: Tape,
    chain: Box<VoiceChain>,
    rate: f64,
    keys: Keys,
    /// Where it was sung in other keys than those of the song.
    sung: Option<Keys>,
    /// The effects as chosen, and by how much the voice is moved on top of that.
    fx: VoiceFx,
    moved: f32,
    /// Output frame of the first sample in the file.
    delay: i64,
    windows: Option<Windows>,
    gain: f32,
    /// Output frame that goes into the effects next.
    at: i64,
}
impl VoiceSource {
    fn new(v: &Voice, guide: Option<Arc<VoiceGuide>>, meta: &VoiceMeta) -> Result<Self> {
        let mut chain = Box::new(VoiceChain::new(SAMPLE_RATE as f32));
        // The dry voice waits for tune and harmony, so that they lie exactly on it.
        chain.set_aligned(true);
        chain.set_fx(&v.fx);
        chain.set_guide(guide);
        let delay =
            if v.delay_ms.is_finite() { v.delay_ms.clamp(-500.0, 500.0) as f64 } else { 0.0 };
        let mut left = chain.max_latency_samples();
        let rate = speed(meta);
        let windows = (!v.windows.is_empty()).then(|| Windows::new(&v.windows, rate));
        let mut s = Self {
            tape: Tape::open(&v.path)?,
            chain,
            rate,
            keys: Keys::new(meta),
            sung: (!v.keys.is_empty() && v.keys != meta.keys).then(|| Keys::of(&v.keys, rate)),
            fx: v.fx.clone(),
            moved: 0.0,
            delay: (delay * SR / 1000.0).round() as i64,
            windows,
            gain: factor(v.gain),
            at: 0,
        };
        while left > 0 {
            let n = left.min(BLOCK);
            s.block(&mut [0.0; BLOCK * 2][..n * 2])?;
            left -= n;
        }
        Ok(s)
    }
    fn fill(&mut self, out: &mut [f32]) -> Result<()> {
        out.chunks_mut(BLOCK * 2).try_for_each(|b| self.block(b))
    }
    fn block(&mut self, out: &mut [f32]) -> Result<()> {
        let n = out.len() / 2;
        self.tape.read(self.at - self.delay, out)?;
        let (mut x, mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
        for (i, (x, f)) in x.iter_mut().zip(out.chunks_exact(2)).enumerate() {
            *x = (f[0] + f[1])
                * 0.5
                * self.windows.as_mut().map_or(1.0, |w| w.level(self.at + i as i64));
        }
        let key = self.keys.at(self.at);
        let sung = self.sung.as_ref().map_or(key, |s| s.at(self.at));
        let by = nearest(key - sung);
        if by != self.moved {
            self.moved = by;
            self.chain.set_fx(&VoiceFx {
                voice_shift: (self.fx.voice_shift + by).clamp(-12.0, 12.0),
                ..self.fx.clone()
            });
        }
        self.chain.set_key(sung);
        self.chain.set_position(Some(self.at as f64 * 1000.0 * self.rate / SR), self.rate as f32);
        self.chain.process(&x[..n], &mut l[..n], &mut r[..n]);
        for (f, (l, r)) in out.chunks_exact_mut(2).zip(l.iter().zip(&r)) {
            (f[0], f[1]) = (l * self.gain, r * self.gain);
        }
        self.at += n as i64;
        Ok(())
    }
}

#[cfg(test)]
#[path = "take_tests.rs"]
mod tests;
