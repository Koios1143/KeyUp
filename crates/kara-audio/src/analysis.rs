//! Pitch, bleed removal, scoring and fill-in. Runs a few milliseconds behind the callback on a
//! normal thread; every frame carries its own song time, so this delay never costs points.

use crate::events::{AudioEvent, Bus, MicLevel, MicResult};
use crate::fillin::FillIn;
use crate::render::Tap;
use crate::shared::Shared;
use crate::{MAX_MICS, QUANTUM, SAMPLE_RATE};
use crossbeam_channel::Sender;
use kara_core::{Chart, Difficulty, F0Track, LiveScore, Part, PitchFrame, ScoreResult};
use kara_dsp::voice::gain_to_db;
use kara_dsp::{BleedCanceller, BleedGuard, PitchDetector, RawPitch, Scorer};
use rtrb::Consumer;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Mutex};

/// What the engine needs from a scorer. Lets tests observe exactly what would be judged.
pub(crate) trait Judge: Send {
    fn push(&mut self, f: PitchFrame) -> Option<LiveScore>;
    fn seek(&mut self, ms: f64);
    fn set_key(&mut self, key: i8);
    fn set_rate(&mut self, rate: f32);
    fn finish(self: Box<Self>) -> ScoreResult;
}
impl Judge for Scorer {
    fn push(&mut self, f: PitchFrame) -> Option<LiveScore> {
        Scorer::push(self, f)
    }
    fn seek(&mut self, ms: f64) {
        Scorer::seek(self, ms)
    }
    fn set_key(&mut self, key: i8) {
        Scorer::set_key(self, key)
    }
    fn set_rate(&mut self, rate: f32) {
        Scorer::set_rate(self, rate)
    }
    fn finish(self: Box<Self>) -> ScoreResult {
        Scorer::finish(*self)
    }
}

#[derive(Clone)]
pub(crate) struct JudgeSpec {
    pub chart: Arc<Chart>,
    pub f0: Option<Arc<F0Track>>,
    pub part: Part,
    pub key: i8,
    pub rate: f32,
    pub difficulty: Difficulty,
}
pub(crate) type JudgeFactory = Box<dyn Fn(&JudgeSpec) -> Box<dyn Judge> + Send>;

pub(crate) fn real_judge() -> JudgeFactory {
    Box::new(|s| {
        let mut j = Scorer::new(&s.chart, s.part, s.key, s.difficulty).with_rate(s.rate);
        if let Some(f0) = &s.f0 {
            j = j.with_reference(f0);
        }
        Box::new(j)
    })
}

pub(crate) enum Msg {
    Load {
        serial: u32,
        chart: Arc<Chart>,
        f0: Option<Arc<F0Track>>,
    },
    /// The melody or lyrics of the song on the deck became known, or changed. Scoring starts over.
    Chart {
        serial: u32,
        chart: Arc<Chart>,
        f0: Option<Arc<F0Track>>,
    },
    Unload,
    /// In tap order. Has to be sent before the callback can learn of the new epoch.
    Mics {
        epoch: u32,
        slots: Vec<Slot>,
    },
    /// Every part a microphone is used for. Unlisted ones are assigned automatically.
    Singers(HashMap<String, Vec<Part>>, Difficulty),
    Tune {
        key: i8,
        rate: f32,
    },
    Options {
        fill_in: bool,
        cancel_bleed: bool,
        scoring: bool,
    },
    /// Each microphone hears everybody, see `MicWiring::shared`.
    Shared(bool),
    /// Stop here and report.
    Finish,
    /// Forward taps, for calibration and recording.
    Listen(Sender<Box<Tap>>),
}

#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub id: String,
    /// Used unless the singers were assigned.
    pub part: Option<Part>,
    /// The signal does not continue the one this id had before.
    pub fresh: bool,
    pub external: bool,
}

/// A part sung into a microphone. Several people can share one and are judged separately.
struct Seat {
    part: Part,
    judge: Option<Box<dyn Judge>>,
}

struct Mic {
    id: String,
    /// At least one.
    seats: Vec<Seat>,
    hint: Option<Part>,
    external: bool,
    /// Sample count at which the detector heard its first sample.
    origin: Option<u64>,
    /// Round trip at each of the latest quanta. The detector looks back a little, and a phone's
    /// delay may have changed in the meantime.
    trips: [f32; TRIPS],
    /// Quanta with a voice in this song.
    sang: u32,
    detector: PitchDetector,
    canceller: BleedCanceller,
    guard: BleedGuard,
    /// Song time expected next, and the pass it belongs to.
    last: Option<(f64, u32)>,
    voiced_until: u64,
    howling: bool,
    level: MicLevel,
    /// With the part whose turn it was.
    out: Vec<(Part, PitchFrame)>,
}
impl Mic {
    fn sings(&self, p: Part) -> bool {
        p == Part::All || self.seats.iter().any(|s| s.part == p || s.part == Part::All)
    }
    fn judged(&self) -> bool {
        self.seats.iter().any(|s| s.judge.is_some())
    }
    fn dismiss(&mut self) {
        self.seats.iter_mut().for_each(|s| s.judge = None);
    }
    /// Whoever shares this microphone and has a line at `t`, or else the nearest one.
    fn turn(&self, t: f64, lines: &[(f64, f64, Part)]) -> Part {
        let first = self.seats[0].part;
        if self.seats.len() == 1 {
            return first;
        }
        let mine = lines.iter().filter(|l| self.seats.iter().any(|s| s.part == l.2));
        mine.map(|l| (l.2, (l.0 - t).max(t - l.1).max(0.0)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(first, |l| l.0)
    }
}

/// (start, end, part) of all lines and notes in song time, by start.
fn turns(chart: &Chart) -> Vec<(f64, f64, Part)> {
    let off = chart.offset_ms as f64;
    let lines =
        chart.lines.iter().filter(|l| !l.background).map(|l| (l.start_ms, l.end_ms, l.part));
    let mut v: Vec<_> = lines
        .chain(chart.sung_notes().map(|n| (n.start_ms, n.end_ms, n.part)))
        .map(|(a, b, p)| (a as f64 + off, b as f64 + off, p))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

const HISTORY: usize = 4096; // 5.4 s of quanta
const TRIPS: usize = 256;
/// Someone who left counts if they sang for five seconds.
const SANG: u32 = (5 * SAMPLE_RATE as usize / QUANTUM) as u32;

#[derive(Clone, Copy, Default)]
struct Past {
    playing: bool,
    song: u32,
    generation: u32,
    pos_ms: f64,
    rate: f32,
}

pub(crate) struct Analysis {
    shared: Arc<Shared>,
    taps: Consumer<Tap>,
    bus: Bus,
    pub levels: Arc<Mutex<Vec<MicLevel>>>,
    make_judge: JudgeFactory,
    mics: Vec<Mic>,
    epoch: u32,
    /// Sets the callback has not switched to yet.
    coming: VecDeque<(u32, Vec<Slot>)>,
    /// Phones that left during the song. They may come back.
    gone: Vec<Mic>,
    /// Longest round trip of all microphones.
    trip: f32,
    singers: HashMap<String, Vec<Part>>,
    difficulty: Difficulty,
    serial: u32,
    song: Option<(Arc<Chart>, Option<Arc<F0Track>>)>,
    turns: Vec<(f64, f64, Part)>,
    key: i8,
    rate: f32,
    fill_in: bool,
    cancel_bleed: bool,
    scoring: bool,
    shared_mics: bool,
    fill: FillIn,
    /// Quanta received; index into `past`.
    count: u64,
    past: Vec<Past>,
    /// Sample count at which the guide's detector heard its first sample.
    guide_origin: Option<u64>,
    guide: PitchDetector,
    raw: Vec<RawPitch>,
    ended: u32,
    listeners: Vec<Sender<Box<Tap>>>,
}

const VOICE_HOLD: u64 = SAMPLE_RATE as u64 * 60 / 1000;

impl Analysis {
    pub fn new(
        shared: Arc<Shared>,
        taps: Consumer<Tap>,
        bus: Bus,
        make_judge: JudgeFactory,
    ) -> Self {
        Self {
            shared,
            taps,
            bus,
            levels: Arc::default(),
            make_judge,
            mics: vec![],
            epoch: 0,
            coming: VecDeque::new(),
            gone: vec![],
            trip: 0.0,
            singers: HashMap::new(),
            difficulty: Difficulty::Normal,
            serial: 0,
            song: None,
            turns: vec![],
            key: 0,
            rate: 1.0,
            fill_in: false,
            cancel_bleed: false,
            scoring: true,
            shared_mics: false,
            fill: FillIn::default(),
            count: 0,
            past: vec![Past::default(); HISTORY],
            guide_origin: None,
            guide: PitchDetector::new(SAMPLE_RATE as f32),
            raw: Vec::with_capacity(16),
            ended: 0,
            listeners: vec![],
        }
    }
    fn assigned(&self, id: &str) -> Option<&Vec<Part>> {
        self.singers.get(id).filter(|p| !p.is_empty())
    }
    fn part_for(&self, index: usize) -> Part {
        if let Some(p) = self.mics[index].hint {
            return p;
        }
        let Some((chart, _)) = &self.song else { return Part::All };
        let mut parts: Vec<Part> = vec![];
        for p in chart.notes.iter().map(|n| n.part).filter(|p| *p != Part::All) {
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        match (parts.len(), self.mics.len()) {
            (0, _) => Part::All,
            (1, _) => parts[0],
            // One person singing a duet is judged on all of it.
            (_, 1) => Part::All,
            _ => parts.get(index).copied().unwrap_or(Part::All),
        }
    }
    fn assign(&mut self) {
        for i in 0..self.mics.len() {
            let explicit = self.assigned(&self.mics[i].id).cloned();
            let m = &self.mics[i];
            // Somebody joining in the middle must not cost the others their score.
            if explicit.is_none() && m.judged() {
                continue;
            }
            let parts = explicit.unwrap_or_else(|| vec![self.part_for(i)]);
            let mut old = std::mem::take(&mut self.mics[i].seats);
            let mut seats: Vec<Seat> = vec![];
            for part in parts {
                if seats.iter().all(|s| s.part != part) {
                    // Whoever stays keeps the score.
                    let judge =
                        old.iter_mut().find(|s| s.part == part).and_then(|s| s.judge.take());
                    seats.push(Seat { part, judge });
                }
            }
            self.mics[i].seats = seats;
        }
    }
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Chart { serial, .. } if serial != self.serial || self.song.is_none() => {}
            Msg::Load { serial, chart, f0 } | Msg::Chart { serial, chart, f0 } => {
                self.fill = FillIn::new(&chart);
                self.turns = turns(&chart);
                self.serial = serial;
                self.song = Some((chart, f0));
                self.gone.clear();
                for m in &mut self.mics {
                    m.dismiss();
                    (m.last, m.sang) = (None, 0);
                }
                self.assign();
            }
            Msg::Unload => {
                self.song = None;
                self.fill = FillIn::default();
                self.gone.clear();
                self.mics.iter_mut().for_each(Mic::dismiss);
            }
            Msg::Mics { epoch, slots } => self.coming.push_back((epoch, slots)),
            Msg::Singers(map, difficulty) => {
                if difficulty != self.difficulty {
                    self.mics.iter_mut().chain(&mut self.gone).for_each(Mic::dismiss);
                }
                (self.singers, self.difficulty) = (map, difficulty);
                self.assign();
            }
            Msg::Tune { key, rate } => {
                (self.key, self.rate) = (key, rate);
                for j in self
                    .mics
                    .iter_mut()
                    .chain(&mut self.gone)
                    .flat_map(|m| &mut m.seats)
                    .filter_map(|s| s.judge.as_mut())
                {
                    j.set_key(key);
                    j.set_rate(rate);
                }
            }
            Msg::Options { fill_in, cancel_bleed, scoring } => {
                (self.fill_in, self.cancel_bleed, self.scoring) = (fill_in, cancel_bleed, scoring);
                if !fill_in {
                    self.shared.fill.set(0.0);
                }
            }
            Msg::Shared(on) => {
                self.shared_mics = on;
                if !on {
                    self.mics.iter_mut().for_each(|m| m.detector.set_expected(&[]));
                }
            }
            Msg::Finish => self.finish(),
            Msg::Listen(tx) => self.listeners.push(tx),
        }
    }
    fn switch(&mut self, slots: Vec<Slot>) {
        let mut old = std::mem::take(&mut self.mics);
        old.append(&mut self.gone);
        self.mics = slots
            .into_iter()
            .take(MAX_MICS)
            .map(|s| {
                let before = old.iter().position(|m| m.id == s.id).map(|i| old.remove(i));
                let mut m = match before {
                    Some(m) if !s.fresh => m,
                    before => {
                        let mut m = Mic {
                            level: MicLevel {
                                mic_id: s.id.clone(),
                                rms_db: -120.0,
                                peak_db: -120.0,
                                midi: None,
                            },
                            id: s.id,
                            seats: vec![Seat { part: Part::All, judge: None }],
                            hint: None,
                            external: false,
                            origin: None,
                            trips: [0.0; TRIPS],
                            sang: 0,
                            detector: PitchDetector::listening(SAMPLE_RATE as f32),
                            canceller: BleedCanceller::new(SAMPLE_RATE as f32, 350.0),
                            guard: BleedGuard::new(),
                            last: None,
                            voiced_until: 0,
                            howling: false,
                            out: vec![],
                        };
                        m.guard.set_latency_ms(m.canceller.latency_ms());
                        // Neither a change of device nor a lost connection may cost the score so
                        // far.
                        if let Some(b) = before {
                            (m.seats, m.sang, m.howling) = (b.seats, b.sang, b.howling);
                        }
                        m
                    }
                };
                (m.hint, m.external) = (s.part, s.external);
                m
            })
            .collect();
        for m in &mut old {
            if std::mem::take(&mut m.howling) {
                self.bus.send(AudioEvent::Feedback {
                    mic_id: m.id.clone(),
                    active: false,
                    hz: 0.0,
                    reduced_db: 0.0,
                });
            }
        }
        self.gone = old.into_iter().filter(|m| m.external && m.judged()).collect();
        self.assign();
    }
    fn finish(&mut self) {
        self.gone.retain(|m| m.sang >= SANG);
        let results = self
            .mics
            .iter_mut()
            .chain(&mut self.gone)
            .flat_map(|m| {
                let id = &m.id;
                m.seats.iter_mut().filter_map(move |s| {
                    Some(MicResult {
                        mic_id: id.clone(),
                        part: s.part,
                        result: s.judge.take()?.finish(),
                    })
                })
            })
            .collect();
        self.gone.clear();
        self.ended = self.shared.generation.load(Acquire);
        self.bus.send(AudioEvent::Ended { results });
    }
    /// Processes everything the callback has produced. `now` is only used to time `Ended`.
    pub fn step(&mut self, now: u64) {
        let mut any = false;
        while let Ok(epoch) = self.taps.peek().map(|t| t.mic_epoch) {
            if epoch > self.epoch && self.coming.back().is_none_or(|c| c.0 < epoch) {
                // The message about this set is on its way.
                break;
            }
            let Ok(tap) = self.taps.pop() else { break };
            any = true;
            while self.coming.front().is_some_and(|c| c.0 <= epoch) {
                if let Some((e, slots)) = self.coming.pop_front() {
                    self.epoch = e;
                    self.switch(slots);
                }
            }
            self.tap(&tap);
            if !self.listeners.is_empty() {
                let b = Box::new(tap);
                self.listeners.retain(|l| l.send(b.clone()).is_ok());
            }
        }
        if any {
            for m in &mut self.mics {
                for turn in m.out.chunk_by(|a, b| a.0 == b.0) {
                    self.bus.send(AudioEvent::Pitch {
                        mic_id: m.id.clone(),
                        part: turn[0].0,
                        frames: turn.iter().map(|f| f.1.clone()).collect(),
                    });
                }
                m.out.clear();
            }
            if let Ok(mut l) = self.levels.lock() {
                l.clear();
                l.extend(self.mics.iter().map(|m| m.level.clone()));
            }
        }
        let g = self.shared.ended.load(Acquire);
        if g != 0
            && g != self.ended
            && g == self.shared.generation.load(Acquire)
            && self.song.is_some()
        {
            // The last note still has to travel to the singer and back.
            let wait = (self.trip.clamp(0.0, 1000.0) as f64 + 200.0) * 1e6;
            if now >= self.shared.ended_at_ns.load(Relaxed) + wait as u64 {
                self.finish();
            }
        }
    }
    fn tap(&mut self, tap: &Tap) {
        let here = Past {
            playing: tap.playing,
            song: tap.song,
            generation: tap.generation,
            pos_ms: tap.pos_ms,
            rate: tap.rate,
        };
        self.past[self.count as usize % HISTORY] = here;
        let start = self.count * QUANTUM as u64;
        self.count += 1;
        let clean = self.cancel_bleed || self.fill_in;
        self.trip = if self.mics.is_empty() {
            self.shared.round_trip_ms()
        } else {
            tap.trips.iter().fold(0.0, |a, t| a.max(*t))
        };
        if tap.mic_epoch == self.epoch {
            for (m, h) in self.mics.iter_mut().zip(&tap.howl) {
                if m.howling != h.active {
                    m.howling = h.active;
                    self.bus.send(AudioEvent::Feedback {
                        mic_id: m.id.clone(),
                        active: h.active,
                        hz: h.hz,
                        reduced_db: h.gain_db,
                    });
                }
            }
            for (m, t) in self.mics.iter_mut().zip(tap.trips) {
                m.origin.get_or_insert(start);
                m.trips[(self.count - 1) as usize % TRIPS] = t;
            }
            if clean {
                let from = *self.guide_origin.get_or_insert_with(|| {
                    self.guide.reset();
                    start
                });
                self.raw.clear();
                self.guide.push(&tap.guide, &mut self.raw);
                for m in &mut self.mics {
                    let shift = (from as f64 - m.origin.unwrap_or(start) as f64) * 1000.0
                        / SAMPLE_RATE as f64;
                    for g in &self.raw {
                        m.guard.push_guide(&RawPitch { t_ms: g.t_ms + shift, ..*g });
                    }
                }
            } else {
                self.guide_origin = None;
            }
            for i in 0..self.mics.len() {
                self.mic(i, tap, clean);
            }
        }
        if self.fill_in && here.playing && here.song == self.serial {
            let t = self.count * QUANTUM as u64;
            let mics = &self.mics;
            let voiced = |p: Part| {
                let mut some = mics.iter().filter(|m| m.sings(p)).peekable();
                some.peek()?;
                Some(some.any(|m| m.voiced_until > t))
            };
            // Judge by what the singer was hearing when the newest analysed sound was made.
            let pos = here.pos_ms - self.trip as f64 * here.rate as f64;
            let level = self.fill.update(pos, QUANTUM as f64 * 1000.0 / SAMPLE_RATE as f64, voiced);
            self.shared.fill.set(level);
        }
    }
    /// What was playing when microphone sample `sample` was sung.
    fn heard(&self, sample: f64, trip_ms: f32) -> Option<Past> {
        let at = sample - trip_ms as f64 * SAMPLE_RATE as f64 / 1000.0;
        if at < 0.0 {
            return None;
        }
        let q = (at / QUANTUM as f64) as u64;
        if q >= self.count || q + HISTORY as u64 <= self.count {
            return None;
        }
        let mut p = self.past[q as usize % HISTORY];
        p.pos_ms +=
            (at - (q * QUANTUM as u64) as f64) * p.rate as f64 * 1000.0 / SAMPLE_RATE as f64;
        Some(p)
    }
    /// Notes that may be sounding in microphone `i` right now.
    fn expected(&self, i: usize) -> ([f32; 4], usize) {
        const EARLY_MS: f64 = 60.0;
        const LATE_MS: f64 = 180.0;
        let (mut notes, mut n) = ([f32::NAN; 4], 0);
        let m = &self.mics[i];
        let newest = (self.count * QUANTUM as u64) as f64
            - m.detector.latency_ms() * SAMPLE_RATE as f64 / 1000.0;
        let trip = m.trips[(self.count - 1) as usize % TRIPS];
        if let (Some(h), Some((chart, _))) =
            (self.heard(newest, trip).filter(|h| h.playing && h.song == self.serial), &self.song)
        {
            let t = h.pos_ms - chart.offset_ms as f64;
            for x in &chart.notes {
                if x.start_ms as f64 <= t + EARLY_MS
                    && x.end_ms as f64 + LATE_MS >= t
                    && m.sings(x.part)
                {
                    if n == notes.len() {
                        notes.rotate_left(1);
                        n -= 1;
                    }
                    notes[n] = x.midi + self.key as f32;
                    n += 1;
                }
            }
        }
        (notes, n)
    }
    fn mic(&mut self, i: usize, tap: &Tap, clean: bool) {
        if self.shared_mics {
            let (notes, n) = self.expected(i);
            self.mics[i].detector.set_expected(&notes[..n]);
        }
        let mut buf = tap.mics[i];
        let m = &mut self.mics[i];
        m.sang += (tap.playing && m.voiced_until > self.count * QUANTUM as u64) as u32;
        let peak = gain_to_db(buf.iter().fold(0.0, |a: f32, s| a.max(s.abs())));
        m.level.peak_db = peak.max(m.level.peak_db - 0.03);
        let mut delay = 0;
        if clean {
            m.canceller.process(&mut buf, &tap.music);
            delay = m.canceller.latency_samples();
        }
        self.raw.clear();
        m.detector.push(&buf, &mut self.raw);
        for k in 0..self.raw.len() {
            let m = &mut self.mics[i];
            let mut r = self.raw[k];
            if clean {
                r = m.guard.apply(r, &m.canceller.state());
            }
            (m.level.rms_db, m.level.midi) = (r.rms_db, r.midi);
            if r.midi.is_some() {
                m.voiced_until = self.count * QUANTUM as u64 + VOICE_HOLD;
            }
            let sample =
                m.origin.unwrap_or(0) as f64 + r.t_ms * SAMPLE_RATE as f64 / 1000.0 - delay as f64;
            let trip = m.trips[(sample.max(0.0) / QUANTUM as f64) as usize % TRIPS];
            let Some(h) = self.heard(sample, trip) else { continue };
            if !h.playing || h.song != self.serial {
                continue;
            }
            let Some((chart, f0)) = &self.song else { continue };
            let f = PitchFrame {
                t_ms: h.pos_ms,
                midi: r.midi,
                confidence: r.confidence,
                rms_db: r.rms_db,
            };
            let m = &mut self.mics[i];
            if self.scoring {
                let jumped =
                    m.last.is_none_or(|(t, g)| g != h.generation || (h.pos_ms - t).abs() > 60.0);
                for s in &mut m.seats {
                    let judge = s.judge.get_or_insert_with(|| {
                        (self.make_judge)(&JudgeSpec {
                            chart: chart.clone(),
                            f0: f0.clone(),
                            part: s.part,
                            key: self.key,
                            rate: self.rate,
                            difficulty: self.difficulty,
                        })
                    });
                    if jumped {
                        judge.seek(h.pos_ms);
                    }
                    if let Some(score) = judge.push(f.clone()) {
                        self.bus.send(AudioEvent::Live { mic_id: m.id.clone(), score });
                    }
                }
            }
            m.last = Some((h.pos_ms, h.generation));
            m.out.push((m.turn(h.pos_ms, &self.turns), f));
        }
    }
}
