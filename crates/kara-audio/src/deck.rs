//! Produces stretched stems ahead of time on a normal thread. The callback only copies and mixes.

use crate::shared::Shared;
use crate::source::{SongAudio, frames_to_ms, ms_to_frames};
use crate::stretch::Stretch;
use crate::timeline::{Loop, MIN_LOOP, Timeline};
use crate::{QUANTUM, SAMPLE_RATE};
use rtrb::Producer;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;

pub const BLOCK: usize = QUANTUM * 2;
/// How far ahead of the callback the deck works, in blocks (about 85 ms). Rate and key changes
/// take this long to be heard; mixing, pausing and seeking do not.
pub const AHEAD: usize = 32;
const MAX_IN: usize = BLOCK * 2;
pub const FADE: usize = 1024;

pub struct Block {
    pub generation: u32,
    /// Which `load` this belongs to.
    pub song: u32,
    /// The song is over from this block on.
    pub end: bool,
    /// Virtual position, for the deck's own bookkeeping.
    pub v: f64,
    pub pos_ms: f64,
    pub rate: f32,
    /// Transposition in semitones.
    pub key: f32,
    /// Stereo interleaved, per slot: instrumental, lead, backing.
    pub stems: [[f32; BLOCK * 2]; 3],
}

/// Position from which output sample `at` onwards is centred.
struct Center {
    at: i64,
    v: f64,
    step: f64,
}

struct Stretched {
    inst: Stretch,
    vocal: Stretch,
    has_vocal: bool,
    /// Next virtual frame to feed.
    fed: i64,
    frac: f64,
    made: i64,
    centers: VecDeque<Center>,
    key: f32,
}

enum Voice {
    /// Untouched samples from this virtual frame.
    Direct(i64),
    Stretched(Box<Stretched>),
}

/// Result of asking a voice for one block.
struct Made {
    v: f64,
}

fn split(six: &[f32], inst: &mut [f32], vocal: &mut [f32]) {
    for ((f, i), v) in
        six.chunks_exact(6).zip(inst.chunks_exact_mut(2)).zip(vocal.chunks_exact_mut(4))
    {
        i.copy_from_slice(&f[..2]);
        v.copy_from_slice(&f[2..]);
    }
}

impl Stretched {
    fn start(
        song: &SongAudio,
        tl: &mut Timeline,
        v0: f64,
        rate: f64,
        key: f32,
        pool: &mut Vec<(Stretch, Stretch)>,
    ) -> Option<Self> {
        // Avoid building a voice over and over while the decoder catches up.
        if !song.ready(tl.song_frame(v0) as i64 + SAMPLE_RATE as i64 / 2) {
            return None;
        }
        let sr = SAMPLE_RATE as f32;
        let (mut inst, mut vocal) =
            pool.pop().unwrap_or_else(|| (Stretch::new(2, sr), Stretch::new(4, sr)));
        inst.set_pitch(key, false, sr);
        vocal.set_pitch(key, true, sr);
        let has_vocal = song.slots[1].is_some() || song.slots[2].is_some();
        let (delay, lead) = (inst.output_latency(), inst.input_latency() as i64);
        // Output sample `k` after `seek` is centred on `c0 + (k - delay) * rate`. Dropping the
        // first `2 * delay` leaves only samples with complete overlap, the first of them centred on
        // `v0`.
        let c0 = (v0 - delay as f64 * rate).round();
        let history = inst.history();
        let fed = c0 as i64 + lead;
        let mut six = vec![0.0; history * 6];
        if !tl.read(song, fed - history as i64, &mut six) {
            pool.push((inst, vocal));
            return None;
        }
        let (mut a, mut b) = (vec![0.0; history * 2], vec![0.0; history * 4]);
        split(&six, &mut a, &mut b);
        inst.seek(&a, rate);
        if has_vocal {
            vocal.seek(&b, rate);
        }
        let centers = VecDeque::from([Center {
            at: -(delay as i64),
            v: c0 - delay as f64 * rate,
            step: rate,
        }]);
        let mut s = Self { inst, vocal, has_vocal, fed, frac: 0.0, made: 0, centers, key };
        let mut out = [0.0; BLOCK * 6];
        let mut left = 2 * delay;
        while left > 0 {
            let n = left.min(BLOCK);
            s.make(song, tl, rate, &mut out[..n * 6])?;
            left -= n;
        }
        Some(s)
    }
    fn make(
        &mut self,
        song: &SongAudio,
        tl: &mut Timeline,
        rate: f64,
        out: &mut [f32],
    ) -> Option<Made> {
        let n = out.len() / 6;
        let want = self.frac + n as f64 * rate;
        let take = (want.floor() as usize).min(MAX_IN);
        let mut six = [0.0; MAX_IN * 6];
        if !tl.read(song, self.fed, &mut six[..take * 6]) {
            return None;
        }
        let (mut a, mut b) = ([0.0; MAX_IN * 2], [0.0; MAX_IN * 4]);
        split(&six[..take * 6], &mut a, &mut b);
        let (mut x, mut y) = ([0.0; BLOCK * 2], [0.0; BLOCK * 4]);
        self.inst.process(&a[..take * 2], &mut x[..n * 2]);
        if self.has_vocal {
            self.vocal.process(&b[..take * 4], &mut y[..n * 4]);
        }
        for ((f, i), v) in out.chunks_exact_mut(6).zip(x.chunks_exact(2)).zip(y.chunks_exact(4)) {
            f[..2].copy_from_slice(i);
            f[2..].copy_from_slice(v);
        }
        let lead = self.inst.input_latency() as f64;
        self.centers.push_back(Center {
            at: self.made,
            v: self.fed as f64 + self.frac - lead,
            step: rate,
        });
        let k = self.made - self.inst.output_latency() as i64;
        while self.centers.len() > 1 && self.centers[1].at <= k {
            self.centers.pop_front();
        }
        let c = &self.centers[0];
        let v = c.v + (k - c.at) as f64 * c.step;
        self.fed += take as i64;
        self.frac = want - take as f64;
        self.made += n as i64;
        Some(Made { v })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tune {
    pub rate: f64,
    pub key: f32,
}
impl Tune {
    pub fn new(rate: f32, key: f32) -> Self {
        let rate = if rate.is_finite() { rate.clamp(0.5, 1.5) as f64 } else { 1.0 };
        Self { rate, key: if key.is_finite() { key.clamp(-12.0, 12.0) } else { 0.0 } }
    }
    pub fn plain(self) -> bool {
        (self.rate - 1.0).abs() < 1e-4 && self.key.abs() < 1e-3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pump {
    /// Nothing to do until the callback has consumed something.
    Full,
    /// The file is not decoded that far yet.
    Waiting,
    Idle,
}

pub struct Deck {
    shared: Arc<Shared>,
    out: Producer<Block>,
    song: Option<Arc<SongAudio>>,
    serial: u32,
    tl: Timeline,
    tune: Tune,
    /// What the current voice was built for; a mismatch triggers a crossfade or retune.
    voice: Option<Voice>,
    old: Option<(Voice, usize)>,
    pool: Vec<(Stretch, Stretch)>,
    loop_ms: Option<(f64, f64)>,
    generation: u32,
    /// Virtual position of the next block, once a voice exists.
    v: f64,
    ended: bool,
}

impl Deck {
    pub fn new(shared: Arc<Shared>, out: Producer<Block>) -> Self {
        let r = SAMPLE_RATE as f32;
        // Built up front: constructing a stretcher takes longer than one block.
        let pool = (0..2).map(|_| (Stretch::new(2, r), Stretch::new(4, r))).collect();
        Self {
            shared,
            out,
            song: None,
            serial: 0,
            tl: Timeline::new(0, None),
            tune: Tune::new(1.0, 0.0),
            voice: None,
            old: None,
            pool,
            loop_ms: None,
            generation: 0,
            v: 0.0,
            ended: true,
        }
    }
    fn repeat(&self) -> Loop {
        let end = self.song.as_ref().map_or(0, |s| s.frames());
        self.loop_ms.and_then(|(a, b)| {
            let (a, b) = (ms_to_frames(a.max(0.0)), ms_to_frames(b).min(end));
            (a.saturating_add(MIN_LOOP) <= b).then_some((a, b))
        })
    }
    pub fn load(&mut self, song: Arc<SongAudio>, serial: u32, start_ms: f64) {
        self.song = Some(song);
        self.serial = serial;
        self.loop_ms = None;
        self.restart(start_ms);
    }
    pub fn unload(&mut self) {
        self.song = None;
        self.restart(0.0);
        self.ended = true;
    }
    pub fn seek(&mut self, ms: f64) {
        self.restart(ms);
    }
    /// Everything already queued becomes stale.
    fn restart(&mut self, ms: f64) {
        let repeat = self.repeat();
        let end = self.song.as_ref().map_or(0, |s| s.frames());
        let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
        let s = Timeline::entry(repeat, ms_to_frames(ms.min(1e9)).min(end));
        self.tl = Timeline::new(s, repeat);
        for v in [self.voice.take(), self.old.take().map(|o| o.0)].into_iter().flatten() {
            self.recycle(v);
        }
        self.v = 0.0;
        self.ended = false;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.shared.generation.store(self.generation, Release);
    }
    fn recycle(&mut self, v: Voice) {
        if let Voice::Stretched(s) = v {
            self.pool.push((s.inst, s.vocal));
        }
        self.pool.truncate(3);
    }
    pub fn set_tune(&mut self, tune: Tune) {
        self.tune = tune;
    }
    pub fn set_loop(&mut self, loop_ms: Option<(f64, f64)>) {
        if loop_ms == self.loop_ms {
            return;
        }
        self.loop_ms = loop_ms;
        if self.song.is_none() {
            return;
        }
        let (v, ms) = self.head();
        if self.ended || !self.tl.set_loop(self.repeat(), v) {
            self.restart(ms);
        }
    }
    /// What the callback is reading now, or where it will start.
    fn head(&self) -> (f64, f64) {
        match self.shared.head.read() {
            Some([g, v, ms]) if g == self.generation as u64 => {
                (f64::from_bits(v), f64::from_bits(ms))
            }
            _ => (0.0, frames_to_ms(self.tl.song_frame(0.0))),
        }
    }
    /// Fills the ring. Call often; returns when full, starved or finished.
    pub fn pump(&mut self) -> Pump {
        let Some(song) = self.song.clone() else { return Pump::Idle };
        while !self.ended {
            if self.out.is_full() {
                return Pump::Full;
            }
            let Some(b) = self.next_block(&song) else { return Pump::Waiting };
            self.ended = b.end;
            let _ = self.out.push(b);
        }
        Pump::Idle
    }
    fn make(
        voice: &mut Voice,
        tune: Tune,
        song: &SongAudio,
        tl: &mut Timeline,
        out: &mut [f32],
    ) -> Option<Made> {
        match voice {
            Voice::Direct(v) => {
                let at = *v;
                tl.read(song, at, out).then(|| {
                    *v += (out.len() / 6) as i64;
                    Made { v: at as f64 }
                })
            }
            Voice::Stretched(s) => {
                if s.key != tune.key {
                    s.key = tune.key;
                    s.inst.set_pitch(tune.key, false, SAMPLE_RATE as f32);
                    s.vocal.set_pitch(tune.key, true, SAMPLE_RATE as f32);
                }
                s.make(song, tl, tune.rate, out)
            }
        }
    }
    fn next_block(&mut self, song: &SongAudio) -> Option<Block> {
        let matches = match &self.voice {
            None => false,
            Some(Voice::Direct(_)) => self.tune.plain(),
            // Going back to untouched audio is worth a crossfade.
            Some(Voice::Stretched(_)) => !self.tune.plain() || self.old.is_some(),
        };
        if !matches {
            let new = if self.tune.plain() {
                Voice::Direct(self.v.round() as i64)
            } else {
                Voice::Stretched(Box::new(Stretched::start(
                    song,
                    &mut self.tl,
                    self.v,
                    self.tune.rate,
                    self.tune.key,
                    &mut self.pool,
                )?))
            };
            let prev = self.old.take().map(|o| o.0);
            if let Some(p) = prev {
                self.recycle(p);
            }
            self.old = self.voice.replace(new).map(|v| (v, FADE));
        }
        let mut buf = [0.0f32; BLOCK * 6];
        let voice = self.voice.as_mut()?;
        let made = Self::make(voice, self.tune, song, &mut self.tl, &mut buf)?;
        if let Some((old, left)) = &mut self.old {
            let mut prev = [0.0f32; BLOCK * 6];
            // The outgoing voice keeps its speed so both stay on the same position.
            if Self::make(old, self.tune, song, &mut self.tl, &mut prev).is_some() {
                for (i, (n, p)) in buf.chunks_exact_mut(6).zip(prev.chunks_exact(6)).enumerate() {
                    let g = (*left - i) as f32 / FADE as f32;
                    n.iter_mut().zip(p).for_each(|(n, p)| *n += (p - *n) * g);
                }
            }
            *left -= BLOCK;
            if *left == 0
                && let Some((v, _)) = self.old.take()
            {
                self.recycle(v);
            }
        }
        let v = made.v;
        self.v = v + BLOCK as f64 * self.tune.rate;
        let mut stems = [[0.0; BLOCK * 2]; 3];
        for (i, f) in buf.chunks_exact(6).enumerate() {
            for (k, s) in stems.iter_mut().enumerate() {
                s[i * 2..i * 2 + 2].copy_from_slice(&f[k * 2..k * 2 + 2]);
            }
        }
        let head = self.head().0;
        self.tl.prune(head as i64 - 48_000);
        Some(Block {
            generation: self.generation,
            song: self.serial,
            end: self.tl.end(song).is_some_and(|e| v >= e as f64),
            v,
            pos_ms: frames_to_ms(self.tl.song_frame(v)),
            rate: self.tune.rate as f32,
            key: self.tune.key,
            stems,
        })
    }
}
