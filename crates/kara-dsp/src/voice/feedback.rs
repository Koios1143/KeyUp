//! Protection against howling, the tone that builds up between a loudspeaker and a microphone.
//!
//! A howl is one partial that grows evenly and whose phase runs on like clockwork, because the
//! room and the delay fix its frequency. A voice never holds a frequency that exactly. Suspicious
//! tones get a shallow narrow notch at once. The detector listens in front of the notch: a howl
//! dies away because its loop is broken, whereas a singer's tone stays, and then the notch is
//! withdrawn. The signal is only filtered, never delayed.

use super::prim::*;
use crate::fft::{C32, RealFft};

const TRACKS: usize = 24;
const NOTCHES: usize = 12;
const HISTORY: usize = 64;
/// First and second try. Shallow is usually enough, and hardly audible on a voice.
const DEPTH: [f32; 2] = [-12.0, -24.0];
const MOST_CUT: f32 = -6.0;
/// (frames, least rise in dB, largest deviation from a straight line in dB, in cycles)
const WINDOWS: [(usize, f32, f32, f32); 5] = [
    (10, 3.0, 0.6, 0.010),
    (12, 5.0, 0.6, 0.010),
    (18, 4.0, 0.6, 0.012),
    (32, 3.0, 0.7, 0.015),
    (60, 2.0, 0.8, 0.02),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GuardState {
    /// Howling was found within the last five seconds.
    pub active: bool,
    /// Frequency of the last howl found, 0 if none.
    pub hz: f32,
    /// Notches in use.
    pub notches: usize,
    /// Reduction of the whole voice, 0 or negative.
    pub gain_db: f32,
    /// Since the start: tones that got a notch, those that proved to be howling, and gain cuts.
    pub tried: u32,
    pub confirmed: u32,
    pub cuts: u32,
}

impl GuardState {
    pub const NONE: Self =
        Self { active: false, hz: 0.0, notches: 0, gain_db: 0.0, tried: 0, confirmed: 0, cuts: 0 };
}

#[derive(Clone, Copy)]
struct Peak {
    hz: f32,
    db: f32,
}

#[derive(Clone, Copy)]
struct Track {
    len: usize,
    /// Frames without a match.
    lost: u8,
    head: usize,
    db: [f32; HISTORY],
    /// Phase in cycles, relative to a steady tone at the first frequency.
    phase: [f64; HISTORY],
    first_hz: f32,
    hz: f32,
    /// Found to be the singer's; left alone until it ends.
    cleared: bool,
}
/// A straight line through the last frames of a track.
#[derive(Clone, Copy, Debug)]
struct Trend {
    rise: f32,
    rough: f32,
    slip: f32,
    hz: f32,
}
impl Track {
    const NONE: Self = Self {
        len: 0,
        lost: 0,
        head: 0,
        db: [0.0; HISTORY],
        phase: [0.0; HISTORY],
        first_hz: 0.0,
        hz: 0.0,
        cleared: false,
    };
    fn start(&mut self, p: Peak) {
        (self.len, self.lost, self.head, self.cleared) = (1, 0, 0, false);
        (self.first_hz, self.hz) = (p.hz, p.hz);
        (self.db[0], self.phase[0]) = (p.db, 0.0);
    }
    fn push(&mut self, p: Peak, frame_s: f64) {
        let last = self.phase[self.head];
        self.head = (self.head + 1) % HISTORY;
        self.db[self.head] = p.db;
        self.phase[self.head] = last + (p.hz - self.first_hz) as f64 * frame_s;
        self.hz = p.hz;
        self.len = (self.len + 1).min(HISTORY);
        self.lost = 0;
    }
    fn trend(&self, w: usize, frame_s: f64) -> Option<Trend> {
        if self.len < w || self.lost > 0 {
            return None;
        }
        let at = |i: usize| (self.head + HISTORY + 1 + i - w) % HISTORY;
        let base = self.phase[at(0)];
        let mid = (w - 1) as f64 / 2.0;
        let (mut my, mut mp, mut cy, mut cp, mut xx) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for i in 0..w {
            let (x, y, p) = (i as f64 - mid, self.db[at(i)] as f64, self.phase[at(i)] - base);
            my += y;
            mp += p;
            cy += x * y;
            cp += x * p;
            xx += x * x;
        }
        let (my, mp, cy, cp) = (my / w as f64, mp / w as f64, cy / xx, cp / xx);
        let (mut ry, mut rp) = (0.0f64, 0.0f64);
        for i in 0..w {
            let x = i as f64 - mid;
            ry += (self.db[at(i)] as f64 - my - cy * x).powi(2);
            rp += (self.phase[at(i)] - base - mp - cp * x).powi(2);
        }
        Some(Trend {
            rise: (cy * (w - 1) as f64) as f32,
            rough: (ry / w as f64).sqrt() as f32,
            slip: (rp / w as f64).sqrt() as f32,
            hz: self.first_hz + (cp / frame_s) as f32,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Free,
    /// Waiting to see whether the tone dies.
    Trying,
    Holding,
    Leaving,
}
struct Notch {
    stage: Stage,
    hz: f32,
    depth: f32,
    want: f32,
    level: usize,
    /// Frames in this stage.
    age: u32,
    /// Loudest input at this frequency since it was set, and of everything else.
    peak: f32,
    rest: f32,
    /// Age at the peak.
    turned: u32,
    /// Growth in dB per second when it was set.
    slope: f32,
    /// How often howling was found here.
    strikes: u32,
    filter: Biquad,
}

pub struct FeedbackGuard {
    sr: f32,
    hop: usize,
    frame_s: f64,
    on: bool,
    fft: RealFft,
    window: Box<[f32]>,
    ring: Box<[f32]>,
    pos: usize,
    since: usize,
    work: Box<[f32]>,
    spec: Box<[C32]>,
    last: Box<[C32]>,
    power: Box<[f32]>,
    tracks: Box<[Track]>,
    notches: [Notch; NOTCHES],
    frame: u32,
    found: Option<u32>,
    hz: f32,
    /// When the last three were found.
    recent: [u32; 3],
    gain: f32,
    gain_want: f32,
    gain_from: u32,
    /// Tried, confirmed, cuts.
    count: [u32; 3],
}

impl FeedbackGuard {
    pub fn new(sr: f32) -> Self {
        // 85 ms at 48 kHz: narrow enough to separate a howl from the harmonics of a low voice.
        let n = ((sr * 0.0625) as usize).next_power_of_two();
        let fft = RealFft::new(n);
        let bins = fft.bins();
        Self {
            sr,
            hop: n / 8,
            frame_s: (n / 8) as f64 / sr as f64,
            on: false,
            window: (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / n as f32).cos())
                .collect(),
            ring: vec![0.0; n].into(),
            pos: 0,
            since: 0,
            work: vec![0.0; n].into(),
            spec: vec![C32::ZERO; bins].into(),
            last: vec![C32::ZERO; bins].into(),
            power: vec![0.0; bins].into(),
            fft,
            tracks: vec![Track::NONE; TRACKS].into(),
            notches: std::array::from_fn(|_| Notch {
                stage: Stage::Free,
                hz: 0.0,
                depth: 0.0,
                want: 0.0,
                level: 0,
                age: 0,
                peak: 0.0,
                rest: 0.0,
                turned: 0,
                slope: 0.0,
                strikes: 0,
                filter: Biquad::new(Coef::peak(1000.0, 1.0, 0.0, sr)),
            }),
            frame: 0,
            found: None,
            hz: 0.0,
            recent: [0; 3],
            gain: 0.0,
            gain_want: 0.0,
            gain_from: 0,
            count: [0; 3],
        }
    }
    /// Switching off removes the notches within 50 ms.
    pub fn set_on(&mut self, on: bool) {
        if on && !self.on {
            self.tracks.iter_mut().for_each(|t| t.len = 0);
            self.found = None;
        }
        self.on = on;
    }
    pub fn on(&self) -> bool {
        self.on
    }
    /// Spreads the work of several microphones over time: number `k` of `of`.
    pub fn stagger(&mut self, k: usize, of: usize) {
        self.since = (k % of.max(1)) * self.hop / of.max(1);
    }
    pub fn state(&self) -> GuardState {
        GuardState {
            active: self.on && self.found.is_some_and(|f| self.frame - f < self.frames(5.0)),
            hz: self.hz,
            notches: self.notches.iter().filter(|n| n.depth < -1.0).count(),
            gain_db: self.gain,
            tried: self.count[0],
            confirmed: self.count[1],
            cuts: self.count[2],
        }
    }
    fn frames(&self, seconds: f32) -> u32 {
        (seconds as f64 / self.frame_s) as u32
    }
    fn idle(&self) -> bool {
        !self.on && self.gain == 0.0 && self.notches.iter().all(|n| n.depth == 0.0)
    }

    /// Filters in place. `buf` must be shorter than an analysis hop (a 128th of a second).
    pub fn process(&mut self, buf: &mut [f32]) {
        if buf.is_empty() || self.idle() {
            return;
        }
        if self.on {
            for &x in buf.iter() {
                self.ring[self.pos] = x;
                self.pos = (self.pos + 1) % self.ring.len();
            }
            self.since += buf.len();
            if self.since >= self.hop {
                self.since -= self.hop;
                self.look();
            }
        }
        let ms = buf.len() as f32 * 1000.0 / self.sr;
        for k in &mut self.notches {
            let want = if self.on { k.want } else { 0.0 };
            if k.depth != want {
                let up = if k.stage == Stage::Leaving && self.on { 0.001 } else { 0.5 };
                k.depth += (want - k.depth).clamp(-2.0 * ms, up * ms);
                k.filter.c = Coef::peak(k.hz, k.hz / width(k.hz), k.depth, self.sr);
            }
            if k.depth == 0.0 {
                k.filter.reset();
                continue;
            }
            buf.iter_mut().for_each(|x| *x = k.filter.tick(*x));
            k.filter.flush();
        }
        let from = self.gain;
        let want = if self.on { self.gain_want } else { 0.0 };
        self.gain += (want - from).clamp(-0.06 * ms, if self.on { 0.0005 } else { 0.1 } * ms);
        if from != 0.0 || self.gain != 0.0 {
            let (a, b, n) = (db_to_gain(from), db_to_gain(self.gain), buf.len() as f32);
            buf.iter_mut().enumerate().for_each(|(i, x)| *x *= a + (b - a) * (i + 1) as f32 / n);
        }
    }

    fn look(&mut self) {
        self.frame += 1;
        let n = self.fft.len();
        for (i, w) in self.work.iter_mut().enumerate() {
            *w = self.ring[(self.pos + i) % n] * self.window[i];
        }
        std::mem::swap(&mut self.spec, &mut self.last);
        self.fft.forward(&self.work, &mut self.spec);
        // Three bins hold nearly all of a tone, wherever it lies between them. A full-scale sine is
        // 0 dB.
        let scale = 16.0 / (n as f32 * n as f32) / 1.5;
        let last = self.spec.len() - 1;
        for k in 1..last {
            self.power[k] = scale
                * (self.spec[k - 1].norm_sqr()
                    + self.spec[k].norm_sqr()
                    + self.spec[k + 1].norm_sqr());
        }
        (self.power[0], self.power[last]) = (0.0, 0.0);
        self.follow();
        self.judge();
        self.manage();
    }

    /// Finds the strongest peaks and continues the tracks with them.
    fn follow(&mut self) {
        let bin = self.sr / self.fft.len() as f32;
        let (from, to) = ((90.0 / bin) as usize, (16_000f32.min(self.sr * 0.42) / bin) as usize);
        let mut peaks = [Peak { hz: 0.0, db: 0.0 }; TRACKS];
        let mut rank = [f32::NEG_INFINITY; TRACKS];
        let mut count = 0;
        for k in from.max(9)..to.min(self.power.len() - 9) {
            let p = self.power[k];
            if p < 1e-7 || p < self.power[k - 1] || p <= self.power[k + 1] {
                continue;
            }
            let around = (4..8).map(|d| self.power[k - d] + self.power[k + d]).sum::<f32>() / 8.0;
            if p < 10.0 * around {
                continue;
            }
            // High tones start far below the voice but howl just as easily.
            let score = db(p) + 4.0 * (k as f32 * bin / 500.0).max(1.0).log2();
            if count == TRACKS && score <= rank[TRACKS - 1] {
                continue;
            }
            let mut i = count.min(TRACKS - 1);
            while i > 0 && rank[i - 1] < score {
                (rank[i], peaks[i]) = (rank[i - 1], peaks[i - 1]);
                i -= 1;
            }
            // Frequency from how far the phase moved since the last frame.
            let c = (k - 1..=k + 1)
                .max_by(|a, b| self.spec[*a].norm_sqr().total_cmp(&self.spec[*b].norm_sqr()))
                .unwrap_or(k);
            let turn = self.spec[c] * self.last[c].conj();
            let mut d = turn.im.atan2(turn.re) / std::f32::consts::TAU - (c % 8) as f32 / 8.0;
            d -= d.round();
            (rank[i], peaks[i]) = (score, Peak { hz: (c as f32 + 8.0 * d) * bin, db: db(p) });
            count = (count + 1).min(TRACKS);
        }
        let mut used = [false; TRACKS];
        for t in self.tracks.iter_mut().filter(|t| t.len > 0) {
            let far = |i: &usize| (peaks[*i].hz - t.hz).abs();
            let near = (0..count).filter(|i| !used[*i]).min_by(|a, b| far(a).total_cmp(&far(b)));
            match near.filter(|i| far(i) < (0.006 * t.hz).max(5.0)) {
                Some(i) => {
                    used[i] = true;
                    t.push(peaks[i], self.frame_s);
                }
                None if t.lost < 2 => t.lost += 1,
                None => t.len = 0,
            }
        }
        for i in (0..count).filter(|i| !used[*i]) {
            if let Some(t) = self.tracks.iter_mut().find(|t| t.len == 0) {
                t.start(peaks[i]);
            }
        }
    }

    /// Whether other partials make this one look like part of a voice.
    fn harmonic(&self, hz: f32, level: f32) -> bool {
        let bin = self.sr / self.fft.len() as f32;
        let there = |f: f32| {
            let reach = (0.012 * f / bin).max(1.0) as usize;
            let k = (f / bin).round() as usize;
            if k < 9 + reach || k + 9 + reach >= self.power.len() {
                return false;
            }
            let (at, p) = (k - reach..=k + reach)
                .map(|i| (i, self.power[i]))
                .fold((k, 0.0f32), |a, b| if b.1 > a.1 { b } else { a });
            db(p) > level - 40.0 && p > 10.0 * self.power[at - 4].min(self.power[at + 4])
        };
        (there(2.0 * hz) && there(3.0 * hz))
            || (2..=12).any(|h| {
                let f0 = hz / h as f32;
                (75.0..1100.0).contains(&f0) && there(hz - f0) && there(hz + f0)
            })
    }

    /// Part of a voice rather than a howl with distortion. The higher the overtone, the more it
    /// shows how the pitch wanders; those of a howl are as steady as the howl itself.
    fn sung(&self, hz: f32, level: f32) -> bool {
        if !self.harmonic(hz, level) {
            return false;
        }
        let multiple = |t: &&Track| {
            let k = t.hz / hz;
            t.len > 0 && k > 1.5 && (k - k.round()).abs() < 0.004 * k
        };
        let top = self.tracks.iter().filter(multiple).max_by(|a, b| a.hz.total_cmp(&b.hz));
        !top.and_then(|t| t.trend(32, self.frame_s)).is_some_and(|r| r.slip < 0.008)
    }

    fn judge(&mut self) {
        for i in 0..TRACKS {
            let t = &self.tracks[i];
            if t.len < WINDOWS[0].0 || t.cleared {
                continue;
            }
            // Howled here before: less evidence is needed.
            let known = self
                .notches
                .iter()
                .any(|n| n.strikes > 0 && (n.hz - t.hz).abs() < 0.7 * width(n.hz));
            let level = t.db[t.head];
            let growing =
                WINDOWS.iter().skip(!known as usize).find_map(|&(w, rise, rough, slip)| {
                    // Something that rises steeply need not be quite as straight.
                    t.trend(w, self.frame_s)
                        .filter(|r| {
                            r.rise >= rise
                                && r.rough <= rough * (r.rise / 12.0).max(1.0)
                                && r.slip <= slip
                        })
                        .map(|r| (r, w))
                });
            // A pure tone that hardly fades: as loud as it can get already, or on the brink.
            // Without a loop no room rings that long.
            let steady = || {
                t.trend(32, self.frame_s)
                    .filter(|r| level > -50.0 && r.rise > -4.0 && r.rough < 0.6 && r.slip < 0.008)
                    .map(|r| (r, 32))
            };
            let Some((r, w)) = growing.or_else(steady) else { continue };
            if !known && self.sung(r.hz, level) {
                continue;
            }
            self.catch(r.hz, level, r.rise / ((w - 1) as f64 * self.frame_s) as f32);
        }
    }

    /// Everything except the neighbourhood of `hz`, in dB.
    fn rest(&self, hz: f32) -> f32 {
        let c = (hz / self.sr * self.fft.len() as f32) as usize;
        db(self.power.iter().enumerate().filter(|(k, _)| k.abs_diff(c) > 6).map(|(_, p)| *p).sum())
    }
    fn catch(&mut self, hz: f32, level: f32, slope: f32) {
        let rest = self.rest(hz);
        if let Some(n) = self
            .notches
            .iter_mut()
            .find(|n| n.stage != Stage::Free && (n.hz - hz).abs() < 0.7 * width(n.hz))
        {
            if n.stage == Stage::Trying {
                return;
            }
            // It came back in spite of the notch.
            if n.want < 0.0 && n.depth <= n.want + 1.0 {
                n.level = DEPTH.len() - 1;
            }
            (n.stage, n.age, n.peak, n.rest, n.hz, n.want) =
                (Stage::Trying, 0, level, rest, hz, DEPTH[n.level]);
            (n.turned, n.slope) = (0, slope);
            return;
        }
        self.count[0] += 1;
        let free = self.notches.iter().position(|n| n.stage == Stage::Free && n.depth == 0.0);
        // Otherwise the shallowest.
        let k = free.or_else(|| {
            (0..NOTCHES)
                .filter(|k| self.notches[*k].stage != Stage::Trying)
                .max_by(|a, b| self.notches[*a].depth.total_cmp(&self.notches[*b].depth))
        });
        if let Some(k) = k {
            let filter = Biquad::new(Coef::peak(hz, hz / width(hz), 0.0, self.sr));
            self.notches[k] = Notch {
                stage: Stage::Trying,
                hz,
                depth: 0.0,
                want: DEPTH[0],
                level: 0,
                age: 0,
                peak: level,
                rest,
                turned: 0,
                slope,
                strikes: 0,
                filter,
            };
        }
        if free.is_none() {
            self.cut();
        }
    }
    fn cut(&mut self) {
        self.found = Some(self.frame);
        if self.gain_want > MOST_CUT && self.frame - self.gain_from >= self.frames(0.3) {
            self.gain_want -= 3.0;
            self.count[2] += 1;
            self.gain_from = self.frame;
        }
    }

    fn manage(&mut self) {
        let (prompt, quick, slow, hold) =
            (self.frames(0.2), self.frames(0.25), self.frames(0.5), self.frames(5.0));
        let several = self.frames(1.5);
        for k in 0..NOTCHES {
            let hz = self.notches[k].hz;
            if self.notches[k].stage == Stage::Free {
                continue;
            }
            let trying = self.notches[k].stage == Stage::Trying;
            let rest = if trying { self.rest(hz) } else { 0.0 };
            let sung = trying && self.sung(hz, self.notches[k].peak);
            let same = |t: &&Track| t.len > 0 && (t.hz - hz).abs() < 0.7 * width(hz);
            let growth = self
                .tracks
                .iter()
                .find(same)
                .and_then(|t| t.trend(12, self.frame_s))
                .filter(|r| r.rise > 0.5)
                .map(|r| r.rise / (11.0 * self.frame_s) as f32);
            let mut clear = false;
            let bin = ((hz / self.sr * self.fft.len() as f32).round() as usize)
                .clamp(1, self.power.len() - 1);
            let now = db(self.power[bin]);
            let n = &mut self.notches[k];
            n.age += 1;
            match n.stage {
                Stage::Trying => {
                    if now > n.peak {
                        (n.peak, n.turned) = (now, n.age);
                    }
                    n.rest = n.rest.max(rest);
                    let fell = n.peak - now;
                    if fell > 8.0 {
                        if n.strikes == 0 && (n.rest - rest > fell - 3.0 || n.turned > prompt) {
                            // Everything else fell as well, or it took longer than any loop: the
                            // singer has just stopped.
                            (n.stage, n.want) = (Stage::Free, 0.0);
                        } else {
                            (n.stage, n.age) = (Stage::Holding, 0);
                            n.strikes += 1;
                            self.count[1] += 1;
                            (self.found, self.hz) = (Some(self.frame), hz);
                            // Several within a short time: the level is simply too high.
                            let first = self.recent[0];
                            self.recent = [self.recent[1], self.recent[2], self.frame];
                            if first > 0 && self.frame - first < several {
                                self.cut();
                            }
                        }
                    } else if n.age > quick
                        && fell < 1.0
                        && let Some(grows) = growth
                    {
                        // A notch slows every loop down by far more than this.
                        if sung || grows > n.slope - 30.0 {
                            clear = true;
                        } else if n.level + 1 < DEPTH.len() {
                            (n.level, n.age, n.turned, n.slope) = (n.level + 1, 0, 0, grows);
                            n.want = DEPTH[n.level];
                        } else {
                            n.age = 0;
                            self.cut();
                        }
                    } else if n.age >= slow {
                        clear = true;
                    }
                    if clear {
                        // It does not depend on the loudspeaker, so it is the singer.
                        let n = &mut self.notches[k];
                        (n.stage, n.want, n.strikes) = (Stage::Free, 0.0, 0);
                        self.tracks
                            .iter_mut()
                            .filter(|t| (t.hz - hz).abs() < width(hz))
                            .for_each(|t| t.cleared = true);
                    }
                }
                // 5 s at first, in case it was a note that ended at the wrong moment, then 20, 80
                // and 160 s.
                Stage::Holding if n.age > hold << (2 * n.strikes.max(1) - 2).min(5) => {
                    (n.stage, n.want, n.age) = (Stage::Leaving, 0.0, 0)
                }
                // Remembered for a while after it has gone.
                Stage::Leaving if n.depth == 0.0 && n.age > 24 * hold => n.stage = Stage::Free,
                _ => {}
            }
        }
        if self.gain_want < 0.0
            && self.frame - self.gain_from > self.frames(5.0) << self.count[2].min(4)
        {
            self.gain_want = 0.0;
        }
    }
}

fn db(p: f32) -> f32 {
    10.0 * (p + 1e-20).log10()
}
/// Bandwidth of a notch: a twelfth of an octave, but at least as wide as the resonances of a room.
fn width(hz: f32) -> f32 {
    (hz / 17.0).max(30.0)
}
