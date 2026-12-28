//! Scores a pitch stream against a chart. Deterministic: the result depends only on the frames.
//!
//! Frames land in a 10 ms grid over song time. Singing a passage again overwrites that part of the
//! grid, so loops and seeks need no special bookkeeping. A line is judged once its last note is
//! over; `finish` judges everything again with full knowledge of the singer's level.
//!
//! With `Part::All` one voice sings everything. Where two parts sing something different at the
//! same time, their lines are rivals (`SLine::rivals`): the one sung better counts, the others are
//! treated as if they were not in the chart.

use crate::technique;
use crate::util::{falloff, mean, median, smooth_box, std_dev};
use kara_core::{
    Chart, Difficulty, F0Track, Id, Judge, LineScore, LiveScore, Part, PitchFrame, Rank,
    ScoreBreakdown, ScoreResult, Technique, TechniqueHit, Tip,
};

const SLOT_MS: f64 = 10.0;
/// Longest accepted song position (4 h); protects against corrupt timestamps.
const MAX_SLOTS: usize = 1_440_000;
/// Pushes further apart than this are a jump, not dropped frames.
const JUMP_MS: f64 = 500.0;
/// A line is judged this long after its last note, leaving room for late notes and falls.
const SETTLE_MS: f64 = 200.0;
const LIVE_EVERY_MS: f64 = 200.0;
/// Notes may be sung this many slots early or late.
const SHIFT: i32 = 10;
/// Constant offsets of the whole performance that are searched for, in slots (early, late). Beyond
/// that somebody is singing something else.
const LAGS: std::ops::RangeInclusive<i64> = -15..=20;
/// Offsets up to this size need no special treatment: every note finds its place by itself.
const LAG_IGNORED: i64 = 6;
/// Pitch movement within a note, in cents, that counts as steady. Half of the notes in recordings
/// of ordinary singers stay below it.
const STEADY: f32 = 18.0;
/// Charts are made by a model. Where the pitch line of the original singer does not support a note,
/// the note is in doubt: it counts less, and singing the line is as right as singing the note.
/// Share of the note, and distance in semitones, that still counts as support.
const SUPPORT: f32 = 0.8;
const SUPPORT_RANGE: f32 = 1.0;
/// Weight that a note keeps when nothing supports it. Not 0, so that no average is ever empty.
const DOUBT_WEIGHT: f32 = 0.3;
/// Notes below this confidence are guesses of the chart maker.
const GUESS: f32 = 0.3;
const GUESS_WEIGHT: f32 = 0.1;
/// Frames this far below the singer's usual level are treated as leakage.
const LEVEL_RANGE_DB: f32 = 28.0;
const TRACE_HOP_MS: f64 = 20.0;
/// Words that are said or rapped are cut into parts of about this length, and at pauses.
const SAID_MS: f64 = 900.0;
const SAID_PAUSE_MS: f64 = 150.0;
/// Consonants interrupt the voice for up to this many slots.
const CONSONANT: usize = 12;
/// For spoken lines: being there with the words, and starting them on time.
const SAID_THERE: f32 = 0.6;
/// Notes of different parts that overlap for less than this (ms) just follow each other.
const TOUCH_MS: f64 = 60.0;
/// Lines of different parts are rivals from this overlap on (share of the shorter one), if they
/// differ for this share of what the shorter one sings meanwhile.
const RIVAL_OVERLAP: f64 = 0.35;
const RIVAL_CLASH: f64 = 0.25;
/// A missed note is excused when the singer was on a note of another part for this share of it.
const ELSEWHERE: f32 = 0.4;
/// Share of a line that was hit from which it is clear that somebody sings it, or does not.
const ON_IT: f32 = 0.6;
const OFF_IT: f32 = 0.4;
/// Any voice makes a said line look good, so it has to be this much better than a sung rival.
const SAID_TRUST: f32 = 0.8;

#[derive(Clone, Copy)]
struct Slot {
    /// As sung; NaN when unvoiced.
    midi: f32,
    rms: f32,
    fed: bool,
    key: i8,
}
const EMPTY: Slot = Slot { midi: f32::NAN, rms: -120.0, fed: false, key: 0 };

struct SNote {
    start: f64,
    end: f64,
    midi: f32,
    /// Duration times chart confidence.
    weight: f32,
    /// The original singer's pitch line does not support this note, see `SUPPORT`.
    doubtful: bool,
    /// Part of a line that is said, not sung: `midi` is NaN, and only the time counts.
    spoken: bool,
    /// Silence before this note, or how the previous one leads into it.
    gap_before: f64,
    prev: Option<(f32, f64)>,
    gap_after: f64,
    next_midi: Option<f32>,
    /// Different notes of other parts at the same time, as (line, note). Only with `Part::All`.
    clash: Vec<(usize, usize)>,
}
impl SNote {
    fn new(start: f64, end: f64, midi: f32, weight: f32) -> Self {
        Self {
            start,
            end,
            midi,
            weight,
            doubtful: false,
            spoken: midi.is_nan(),
            gap_before: 1000.0,
            prev: None,
            gap_after: 1000.0,
            next_midi: None,
            clash: vec![],
        }
    }
    fn ms(&self) -> f32 {
        (self.end - self.start) as f32
    }
}

struct SLine {
    id: Id,
    part: Part,
    start: f64,
    end: f64,
    notes: Vec<SNote>,
    eval: Option<LineEval>,
    /// Lines of other parts that one voice cannot sing as well. Empty for nearly all lines.
    rivals: Vec<usize>,
    /// For lines with rivals: whether this is the one that counts. `None` while that is open.
    counts: Option<bool>,
}
impl SLine {
    fn out(&self) -> bool {
        self.counts == Some(false)
    }
}

#[derive(Clone)]
struct NoteEval {
    index: usize,
    /// Fraction of the note the singer was present for (microphone running).
    fed: f32,
    /// 0–1 per aspect.
    pitch: f32,
    cents: f32,
    voiced: f32,
    /// Pitch credit of the first and second part, for the tips.
    head: f32,
    tail_lost: bool,
    /// Offset in ms when the note has an onset that can be measured; `None` inside also when
    /// unsung.
    onset: Option<Option<f32>>,
    steady: Option<f32>,
    held: Option<f32>,
}

struct Chunk {
    ms: f32,
    /// Singer and reference level in dB; `None` when not sung.
    sung: Option<f32>,
    reference: Option<f32>,
}

struct LineEval {
    notes: Vec<NoteEval>,
    chunks: Vec<Chunk>,
    techniques: Vec<TechniqueHit>,
    octave: i32,
    score: Option<LineScore>,
}

/// Errors in cents. Full credit up to `full_cents`, none from `zero_cents`; a semitone is 100.
struct Limits {
    full_cents: f32,
    zero_cents: f32,
    wobble: f32,
}

pub struct Scorer {
    part: Part,
    key: i8,
    difficulty: Difficulty,
    rate: f32,
    lines: Vec<SLine>,
    /// Lines with rivals, by start time.
    duels: Vec<usize>,
    /// Lines with rivals whose result was decided but not reported yet.
    ready: Vec<usize>,
    reference: Option<(f32, Vec<f32>)>,
    /// Pitch line of the original singer, one value per slot; NaN where nobody sings.
    melody: Vec<f32>,
    slots: Vec<Slot>,
    /// End of the last written slot, or `None` right after a jump.
    cursor: Option<usize>,
    last_ms: f64,
    /// First line (by end time) not judged on this pass.
    next: usize,
    last_live: f64,
    levels: [u32; 121],
    reported: Vec<TechniqueHit>,
    /// Slots by which everything is sung late (or early, if negative), e.g. because the delay of a
    /// wireless microphone or speaker is not known. Costs rhythm, not pitch.
    lag: i64,
}

impl Scorer {
    /// `key` is the transposition being played, in semitones. `Part::All` scores every part, and
    /// only the better one where parts sing different notes at the same time.
    pub fn new(chart: &Chart, part: Part, key: i8, difficulty: Difficulty) -> Self {
        let lines = prepare(chart, part);
        let end = lines.iter().map(|l| l.end).fold(0.0, f64::max);
        let mut duels: Vec<usize> =
            (0..lines.len()).filter(|i| !lines[*i].rivals.is_empty()).collect();
        duels.sort_by(|a, b| lines[*a].start.total_cmp(&lines[*b].start));
        Self {
            part,
            key,
            difficulty,
            rate: 1.0,
            slots: vec![EMPTY; (((end + 30_000.0) / SLOT_MS) as usize).min(MAX_SLOTS)],
            lines,
            duels,
            ready: vec![],
            reference: None,
            melody: vec![],
            cursor: None,
            last_ms: f64::NEG_INFINITY,
            next: 0,
            last_live: f64::NEG_INFINITY,
            levels: [0; 121],
            reported: vec![],
            lag: 0,
        }
    }

    /// Use the original singer's loudness for the expression score, of which only the relative
    /// level matters, and their pitch line to find out which notes are in doubt.
    pub fn with_reference(mut self, f0: &F0Track) -> Self {
        if !(f0.hop_ms.is_finite() && f0.hop_ms > 0.0) {
            return self;
        }
        if !f0.rms_db.is_empty() {
            self.reference = Some((f0.hop_ms, f0.rms_db.iter().map(|v| *v as f32).collect()));
        }
        let slots = ((f0.cents.len() as f64 * f0.hop_ms as f64 / SLOT_MS) as usize).min(MAX_SLOTS);
        let melody: Vec<f32> = (0..slots)
            .map(|s| {
                f0.cents
                    .get((s as f64 * SLOT_MS / f0.hop_ms as f64) as usize)
                    .filter(|c| **c > 0)
                    .map_or(f32::NAN, |c| *c as f32 / 100.0)
            })
            .collect();
        let support = |n: &SNote| {
            let (a, b) = span(n.start, n.end);
            // While the line follows another part, it says nothing about this note.
            let other = |s: usize, m: f32| {
                n.clash.iter().map(|c| &self.lines[c.0].notes[c.1]).any(|o| {
                    (m - o.midi).abs() <= SUPPORT_RANGE
                        && (span(o.start, o.end).0..span(o.start, o.end).1).contains(&s)
                })
            };
            (a..b)
                .filter(|s| {
                    melody
                        .get(*s)
                        .is_some_and(|m| (m - n.midi).abs() <= SUPPORT_RANGE || other(*s, *m))
                })
                .count() as f32
                / (b - a) as f32
        };
        let notes = || self.lines.iter().flat_map(|l| &l.notes).filter(|n| !n.spoken);
        let all: f32 = notes().map(SNote::ms).sum();
        // A line that has nothing to do with the chart is no witness.
        if notes().map(|n| support(n) * n.ms()).sum::<f32>() < 0.4 * all {
            return self;
        }
        let found: Vec<f32> = notes().map(support).collect();
        for (n, x) in
            self.lines.iter_mut().flat_map(|l| &mut l.notes).filter(|n| !n.spoken).zip(found)
        {
            n.doubtful = x < SUPPORT;
            n.weight *= DOUBT_WEIGHT + (1.0 - DOUBT_WEIGHT) * (x / SUPPORT).min(1.0);
        }
        self.melody = melody;
        self
    }
    fn melody_at(&self, slot: i64) -> f32 {
        usize::try_from(slot).ok().and_then(|s| self.melody.get(s)).copied().unwrap_or(f32::NAN)
    }
    /// Playback speed (1 = original), so vibrato is measured in real time.
    pub fn with_rate(mut self, rate: f32) -> Self {
        self.set_rate(rate);
        self
    }
    pub fn set_rate(&mut self, rate: f32) {
        if rate.is_finite() {
            self.rate = rate.clamp(0.25, 4.0);
        }
    }
    /// Key change while singing. Applies to frames pushed from now on.
    pub fn set_key(&mut self, key: i8) {
        self.key = key;
    }

    /// Playback jumped. Already sung parts keep their data until they are sung again.
    pub fn seek(&mut self, ms: f64) {
        let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
        self.cursor = None;
        self.last_ms = ms;
        self.last_live = f64::NEG_INFINITY;
        self.next =
            self.lines.iter().position(|l| l.end + self.settle() > ms).unwrap_or(self.lines.len());
        self.reported.retain(|t| (t.end_ms as f64) < ms);
        // What is sung again is decided again.
        self.ready.clear();
        for i in 0..self.lines.len() {
            if i >= self.next || self.lines[i].rivals.iter().any(|r| *r >= self.next) {
                self.lines[i].counts = None;
            }
        }
        if !self.duels.is_empty() {
            neighbours(&mut self.lines);
        }
    }

    /// Push every frame, voiced or not, in song time. Returns an update about five times per second
    /// and whenever a line ends. `last_line` is set only in the update that finishes a line, and
    /// `techniques` holds only hits that were not reported before.
    pub fn push(&mut self, f: PitchFrame) -> Option<LiveScore> {
        if !f.t_ms.is_finite() {
            return None;
        }
        if f.t_ms < self.last_ms - 30.0 || f.t_ms > self.last_ms + JUMP_MS && self.cursor.is_some()
        {
            self.seek(f.t_ms);
        }
        self.last_ms = self.last_ms.max(f.t_ms);
        if f.t_ms >= 0.0 && ((f.t_ms / SLOT_MS) as usize) < MAX_SLOTS {
            self.write(f);
        }
        let now = self.last_ms;

        // At most one line per call, so none is lost when several end together.
        let mut finished = None;
        if self.next < self.lines.len() && self.lines[self.next].end + self.settle() <= now {
            let i = self.next;
            self.next += 1;
            let mut recent: Vec<usize> =
                (0..=i).rev().filter(|i| !self.lines[*i].out()).take(8).collect();
            recent.reverse();
            self.lag = self.find_lag(&recent);
            let eval = self.judge(i, f64::INFINITY);
            finished = eval
                .as_ref()
                .filter(|_| self.lines[i].rivals.is_empty())
                .and_then(|e| e.score.clone());
            self.lines[i].eval = eval;
            self.decide();
        }
        if finished.is_none() && !self.ready.is_empty() {
            let i = self.ready.remove(0);
            finished = self.lines[i].eval.as_ref().and_then(|e| e.score.clone());
        }
        if finished.is_none() && now - self.last_live < LIVE_EVERY_MS {
            return None;
        }
        self.last_live = now;

        // The line in progress counts with the notes already over.
        let current = self.next;
        let partial = self
            .lines
            .get(current)
            .is_some_and(|l| l.start < now && l.rivals.is_empty())
            .then(|| self.judge(current, now))
            .flatten();
        // Rivals are compared while they are sung.
        for k in 0..self.duels.len() {
            let i = self.duels[k];
            if i >= current
                && !self.lines[i].out()
                && self.lines[i].start < now
                && let Some(e) = self.judge(i, now)
            {
                self.lines[i].eval = Some(e);
            }
        }
        self.decide();
        let chosen = self.choose();
        // Nothing counts as missed before the rival had its chance.
        let early = |i: usize| {
            self.share(i) < 0.5
                && self.lines[i]
                    .rivals
                    .iter()
                    .map(|r| &self.lines[*r])
                    .any(|r| r.counts.is_none() && r.eval.is_none() && r.start < now)
        };
        let left_out: Vec<bool> = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                !l.rivals.is_empty()
                    && !l.counts.unwrap_or_else(|| chosen.contains(&i) && !early(i))
            })
            .collect();
        let evals = || {
            self.lines.iter().enumerate().filter(|(i, _)| !left_out[*i]).filter_map(|(i, l)| {
                let e = if i == current && partial.is_some() {
                    partial.as_ref()
                } else {
                    l.eval.as_ref()
                };
                e.map(|e| (l, e))
            })
        };
        let total = self.total(evals()).0;
        let mut fresh = vec![];
        for (_, e) in evals() {
            for t in &e.techniques {
                let known =
                    |o: &TechniqueHit| o.kind == t.kind && o.start_ms.abs_diff(t.start_ms) < 120;
                if !self.reported.iter().any(known) && t.end_ms as f64 <= now + 1.0 {
                    fresh.push(t.clone());
                }
            }
        }
        let combo = combo(evals(), now).0;
        self.reported.extend(fresh.iter().cloned());
        Some(LiveScore { part: self.part, total, combo, last_line: finished, techniques: fresh })
    }

    /// Final result. Only passages that were actually played count towards the total; `coverage`
    /// tells how much of the chart that was.
    pub fn finish(mut self) -> ScoreResult {
        self.lines.iter_mut().for_each(|l| l.counts = None);
        if !self.duels.is_empty() {
            neighbours(&mut self.lines);
            self.judge_all();
            let chosen = self.choose();
            for i in self.duels.clone() {
                self.lines[i].counts = Some(chosen.contains(&i));
            }
            neighbours(&mut self.lines);
        }
        self.judge_all();
        let evals = || {
            self.lines.iter().filter(|l| !l.out()).filter_map(|l| l.eval.as_ref().map(|e| (l, e)))
        };
        let (total, bonus, breakdown) = self.total(evals());
        let (mut all, mut covered) = (0.0f64, 0.0f64);
        for l in self.lines.iter().filter(|l| !l.out()) {
            for n in &l.notes {
                let (a, b) = span(n.start, n.end);
                all += (b - a) as f64;
                covered += self
                    .slots
                    .get(a.min(self.slots.len())..b.min(self.slots.len()))
                    .map_or(0, |s| s.iter().filter(|s| s.fed).count())
                    as f64;
            }
        }
        let mut techniques: Vec<TechniqueHit> =
            evals().flat_map(|(_, e)| e.techniques.iter().cloned()).collect();
        techniques.sort_by_key(|t| (t.start_ms, t.end_ms));
        let used = self.slots.iter().rposition(|s| s.fed).map_or(0, |i| i + 1);
        let trace = self.slots[..used]
            .chunks((TRACE_HOP_MS / SLOT_MS) as usize)
            .map(|c| {
                let v: Vec<f32> = c.iter().map(|s| s.midi).filter(|m| !m.is_nan()).collect();
                if v.is_empty() { 0 } else { (mean(&v) * 100.0).round().clamp(1.0, 65535.0) as u16 }
            })
            .collect();
        ScoreResult {
            total,
            rank: Rank::from_total(total),
            bonus,
            breakdown,
            max_combo: combo(evals(), f64::INFINITY).1,
            lines: evals().filter_map(|(_, e)| e.score.clone()).collect(),
            techniques,
            coverage: if all > 0.0 { (covered / all) as f32 } else { 0.0 },
            difficulty: self.difficulty,
            trace_hop_ms: TRACE_HOP_MS as f32,
            trace,
        }
    }

    // ---- input ----

    fn write(&mut self, f: PitchFrame) {
        let at = (f.t_ms / SLOT_MS) as usize;
        let voiced = f.midi.filter(|m| m.is_finite() && *m > 0.0 && f.confidence >= 0.2);
        let slot = Slot {
            midi: voiced.unwrap_or(f32::NAN),
            rms: if f.rms_db.is_finite() { f.rms_db.clamp(-120.0, 0.0) } else { -120.0 },
            fed: true,
            key: self.key,
        };
        if self.slots.len() <= at {
            self.slots.resize((at + 6000).min(MAX_SLOTS), EMPTY);
        }
        // Frames may be 20 ms apart or arrive late: fill the slots in between.
        let from = self.cursor.unwrap_or(at).min(at);
        let before = if from > 0 && self.cursor.is_some() { self.slots[from - 1] } else { EMPTY };
        let gap = at - from + 1;
        for i in from..at {
            let k = (i + 1 - from) as f32 / gap as f32;
            let bridge = gap <= 3 && (before.midi - slot.midi).abs() < 1.5;
            let midi = if bridge {
                before.midi + k * (slot.midi - before.midi)
            } else if gap <= 3 {
                slot.midi
            } else {
                f32::NAN
            };
            self.set(i, Slot { midi, ..slot });
        }
        self.set(at, slot);
        self.cursor = Some(at + 1);
    }

    fn set(&mut self, i: usize, s: Slot) {
        let bin = |s: &Slot| (!s.midi.is_nan()).then_some((-s.rms) as usize);
        if let Some(b) = bin(&self.slots[i]) {
            self.levels[b] = self.levels[b].saturating_sub(1);
        }
        if let Some(b) = bin(&s) {
            self.levels[b] += 1;
        }
        self.slots[i] = s;
    }

    /// Level reached by the loudest fifth of the singing.
    fn usual_level(&self) -> f32 {
        let total: u32 = self.levels.iter().sum();
        let mut acc = 0;
        for (i, n) in self.levels.iter().enumerate() {
            acc += n;
            if acc * 5 >= total.max(1) {
                return -(i as f32);
            }
        }
        -120.0
    }

    // ---- rivals ----

    /// How much of a line was hit, in ms, and how much of it was judged so far.
    fn hit(&self, i: usize) -> (f32, f32) {
        let l = &self.lines[i];
        let notes = l.eval.iter().flat_map(|e| &e.notes);
        notes
            .map(|e| (e.pitch, l.notes[e.index].ms()))
            .fold((0.0, 0.0), |s, (p, ms)| (s.0 + p * ms, s.1 + ms))
    }
    fn share(&self, i: usize) -> f32 {
        let (hit, all) = self.hit(i);
        hit / all.max(1.0)
    }

    /// Of the open lines with rivals, those that together were sung best and do not get in each
    /// other's way. Of lines that nobody sings, the longer ones.
    fn choose(&self) -> Vec<usize> {
        let open: Vec<usize> =
            self.duels.iter().copied().filter(|i| self.lines[*i].counts.is_none()).collect();
        // (later lines that are excluded, value, lines chosen). Few lines overlap at a time, so
        // there are few states; the limit is for odd charts.
        let mut states: Vec<(Vec<usize>, f32, Vec<usize>)> = vec![(vec![], 0.0, vec![])];
        for (k, i) in open.iter().enumerate() {
            let l = &self.lines[*i];
            let trust = if l.notes[0].spoken { SAID_TRUST } else { 1.0 };
            let value = trust * self.hit(*i).0 + 0.001 * l.notes.iter().map(SNote::ms).sum::<f32>();
            let mut next: Vec<(Vec<usize>, f32, Vec<usize>)> = vec![];
            let mut add =
                |s: (Vec<usize>, f32, Vec<usize>)| match next.iter_mut().find(|o| o.0 == s.0) {
                    Some(o) if o.1 >= s.1 => {}
                    Some(o) => *o = s,
                    None => next.push(s),
                };
            for (mut barred, sum, picked) in states {
                let free = !barred.contains(i);
                barred.retain(|b| b != i);
                if free {
                    let both = open[k + 1..]
                        .iter()
                        .copied()
                        .filter(|j| barred.contains(j) || l.rivals.contains(j))
                        .collect();
                    let with = picked.iter().copied().chain([*i]).collect();
                    add((both, sum + value, with));
                }
                add((barred, sum, picked));
            }
            next.sort_by(|a, b| b.1.total_cmp(&a.1));
            next.truncate(64);
            states = next;
        }
        states.into_iter().next().map_or(vec![], |s| s.2)
    }

    /// Settles between rivals that are over, or as soon as it is clear which one is being sung.
    fn decide(&mut self) {
        let over = |s: &Self, i: usize| i < s.next || s.lines[i].out();
        if !self.duels.iter().any(|i| self.lines[*i].counts.is_none() && over(self, *i)) {
            return;
        }
        let chosen = self.choose();
        let mut changed = false;
        for i in 0..self.next {
            let l = &self.lines[i];
            if l.rivals.is_empty() || l.counts.is_some() {
                continue;
            }
            let rivals = l.rivals.clone();
            let clear = |s: &Self, r: usize| {
                s.share(i) >= ON_IT && s.lines[r].eval.is_some() && s.share(r) < OFF_IT
            };
            if chosen.contains(&i) && rivals.iter().all(|r| over(self, *r) || clear(self, *r)) {
                self.lines[i].counts = Some(true);
                rivals.iter().for_each(|r| self.lines[*r].counts = Some(false));
                self.ready.push(i);
                changed = true;
            }
        }
        if changed {
            neighbours(&mut self.lines);
        }
    }

    /// Whether the singer was on a note of another part instead of this one.
    fn elsewhere(&self, li: usize, index: usize) -> bool {
        let n = &self.lines[li].notes[index];
        let (a, b) = span(n.start, n.end);
        // A rival must really have been sung; matching it by chance is no excuse.
        let sung = |j: usize| {
            let o = &self.lines[j];
            if o.rivals.contains(&li) {
                !o.notes[0].spoken && self.share(j) >= ON_IT
            } else {
                !o.out()
            }
        };
        let there = n.clash.iter().filter(|c| sung(c.0)).map(|c| {
            let o = &self.lines[c.0].notes[c.1];
            let (c, d) = span(o.start, o.end);
            (a.max(c)..b.min(d))
                .filter_map(|s| {
                    usize::try_from(s as i64 + self.lag).ok().and_then(|s| self.slots.get(s))
                })
                .filter(|s| {
                    !s.midi.is_nan() && (o.spoken || apart(s.midi - s.key as f32, o.midi) <= 1.0)
                })
                .count()
        });
        there.sum::<usize>() as f32 >= ELSEWHERE * (b - a) as f32
    }

    // ---- judging ----

    /// Everything that counts, with one delay for the whole performance.
    fn judge_all(&mut self) {
        let lines: Vec<usize> = (0..self.lines.len()).filter(|i| !self.lines[*i].out()).collect();
        self.lag = self.find_lag(&lines);
        for i in lines {
            let eval = self.judge(i, f64::INFINITY);
            self.lines[i].eval = eval;
        }
    }

    /// Time to wait after a note before it is judged.
    fn settle(&self) -> f64 {
        SETTLE_MS + self.lag.max(0) as f64 * SLOT_MS
    }

    /// The constant offset that explains the singing in these lines best; 0 unless it is large,
    /// clear, and the singing fits the melody at all. Octaves do not matter here.
    fn find_lag(&self, lines: &[usize]) -> i64 {
        let notes = || lines.iter().flat_map(|l| &self.lines[*l].notes).filter(|n| !n.spoken);
        if notes().count() < 8 {
            return 0;
        }
        let fit = |lag: i64| {
            let (mut hit, mut all) = (0.0f32, 0.0f32);
            for n in notes() {
                let (a, b) = span(n.start, n.end);
                for s in a..b {
                    let slot = usize::try_from(s as i64 + lag)
                        .ok()
                        .and_then(|s| self.slots.get(s))
                        .unwrap_or(&EMPTY);
                    let d = slot.midi - slot.key as f32 - n.midi;
                    hit += near(d - 12.0 * (d / 12.0).round(), 0.0);
                    all += f32::from(slot.fed);
                }
            }
            hit / all.max(1.0)
        };
        let here = (-LAG_IGNORED..=LAG_IGNORED).map(fit).fold(0.0, f32::max);
        let (lag, best) =
            LAGS.map(|l| (l, fit(l))).fold((0, 0.0), |b, x| if x.1 > b.1 { x } else { b });
        if best >= 0.5 && best > here + 0.04 { lag } else { 0 }
    }

    fn limits(&self) -> Limits {
        match self.difficulty {
            Difficulty::Easy => Limits { full_cents: 70.0, zero_cents: 200.0, wobble: 115.0 },
            Difficulty::Normal => Limits { full_cents: 50.0, zero_cents: 150.0, wobble: 95.0 },
            Difficulty::Hard => Limits { full_cents: 35.0, zero_cents: 95.0, wobble: 72.0 },
        }
    }

    /// Judge the notes of a line that are over at `upto`. `None` when nothing was played.
    fn judge(&self, li: usize, upto: f64) -> Option<LineEval> {
        let line = &self.lines[li];
        let track = Track::new(self, line);
        let lim = self.limits();
        let present: Vec<(usize, f32)> = line
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.end + self.settle() - SETTLE_MS * 0.2 <= upto)
            .filter_map(|(i, n)| {
                let (a, b) = span(n.start, n.end);
                let fed = (a..b).filter(|s| self.slots.get(*s).is_some_and(|s| s.fed)).count()
                    as f32
                    / (b - a) as f32;
                (fed >= 0.6).then_some((i, fed))
            })
            .collect();
        if present.is_empty() {
            return None;
        }

        // One octave for the whole line. The previous line's choice wins near-ties.
        let sung = |l: &&SLine| l.counts.unwrap_or(l.rivals.is_empty() || l.part == line.part);
        let habit = self.lines[..li]
            .iter()
            .rev()
            .filter(sung)
            .find_map(|l| l.eval.as_ref().map(|e| e.octave))
            .unwrap_or(0);
        if line.notes[0].spoken {
            let mut notes: Vec<NoteEval> =
                present.iter().map(|&(i, fed)| self.judge_said(line, i, fed, &track)).collect();
            notes.retain(|e| e.pitch >= 0.5 || !self.elsewhere(li, e.index));
            let score = self.line_score(line, &notes, &track);
            return Some(LineEval {
                notes,
                chunks: vec![],
                techniques: vec![],
                octave: habit,
                score,
            });
        }
        let mut octave = (f32::NEG_INFINITY, 0);
        for o in [0, -12, 12, -24, 24] {
            let mut fit = 0.0;
            let mut all = 0.0;
            for &(i, _) in &present {
                let n = &line.notes[i];
                let (a, b) = span(n.start, n.end);
                fit += (a..b)
                    .map(|s| {
                        let v = track.at(s as i64 + self.lag);
                        let line = if n.doubtful {
                            near(v, self.melody_at(s as i64) + o as f32)
                        } else {
                            0.0
                        };
                        near(v, n.midi + o as f32).max(line)
                    })
                    .sum::<f32>();
                all += (b - a) as f32;
            }
            let score = fit / all + if o == habit { 0.03 } else { 0.0 } - 0.0005 * (o as f32).abs();
            if score > octave.0 {
                octave = (score, o);
            }
        }
        let octave = octave.1;

        let mut notes = Vec::with_capacity(present.len());
        let mut techniques = vec![];
        let mut carry = (self.lag as i32, self.lag as i32);
        for &(i, fed) in &present {
            let eval = self.judge_note(
                line,
                i,
                fed,
                octave as f32,
                &track,
                &lim,
                &mut carry,
                &mut techniques,
            );
            // Whoever is still, or already, on the other part has not missed this note.
            if eval.pitch >= 0.5 || !self.elsewhere(li, i) {
                notes.push(eval);
            }
        }
        let chunks = self.loudness(line, &present, &track);
        let score = self.line_score(line, &notes, &track);
        Some(LineEval { notes, chunks, techniques, octave, score })
    }

    /// Said words: is there a voice where the words are, and does it start with them after a pause?
    /// The pitch does not matter.
    fn judge_said(&self, line: &SLine, index: usize, fed: f32, track: &Track) -> NoteEval {
        let n = &line.notes[index];
        let (a, b) = (((n.start / SLOT_MS).round()) as i64, ((n.end / SLOT_MS).round()) as i64);
        let len = (b - a).max(1);
        let there = |s: i64| track.talks(s);
        let lag = self.lag;
        let mut onset = None;
        let mut shift = lag;
        if n.gap_before >= SAID_PAUSE_MS {
            let after = len.min(20);
            let before = ((n.gap_before / SLOT_MS) as i64).clamp(5, 15);
            let share = |from: i64, to: i64| {
                (from..to).filter(|s| there(*s)).count() as f32 / (to - from) as f32
            };
            // Early or late by up to 0.2 s: farther than that it is another word.
            let best = (-20..=20)
                .map(|d| lag + d)
                .map(|d| (d, share(a + d, a + d + after), share(a + d - before, a + d)))
                .map(|(d, post, pre)| (d, post, pre, post - pre - 0.002 * (d - lag).abs() as f32))
                .max_by(|x, y| x.3.total_cmp(&y.3));
            // Whoever hums on through the pause does not start at all.
            let start = best.filter(|x| x.1 >= 0.5 && x.2 <= 0.5).map(|x| x.0);
            shift = start.unwrap_or(lag);
            onset = Some(start.map(|d| d as f32 * SLOT_MS as f32));
        }
        // Where the original singer pauses within the words, nobody has to say anything.
        let hop = |s: i64| {
            self.melody_at(s).is_nan()
                && (1..=CONSONANT as i64)
                    .all(|k| self.melody_at(s - k).is_nan() || self.melody_at(s + k).is_nan())
        };
        let wanted: Vec<i64> = (a..b).filter(|s| self.melody.is_empty() || !hop(*s)).collect();
        let wanted = if wanted.len() as i64 * 3 >= len { wanted } else { (a..b).collect() };
        let voiced =
            wanted.iter().filter(|s| there(**s + shift)).count() as f32 / wanted.len() as f32;
        NoteEval {
            index,
            fed,
            pitch: ((voiced - 0.3) / 0.5).clamp(0.0, 1.0),
            cents: 0.0,
            voiced,
            head: 1.0,
            tail_lost: false,
            onset,
            steady: None,
            held: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn judge_note(
        &self,
        line: &SLine,
        index: usize,
        fed: f32,
        octave: f32,
        track: &Track,
        lim: &Limits,
        carry: &mut (i32, i32),
        hits: &mut Vec<TechniqueHit>,
    ) -> NoteEval {
        let n = &line.notes[index];
        let target = n.midi + octave;
        let (a, b) = (((n.start / SLOT_MS).round()) as i64, ((n.end / SLOT_MS).round()) as i64);
        let len = (b - a).max(1);
        let step = SLOT_MS as f32 / self.rate;

        // Timing: slide a before/after template over the onset.
        let from_silence = n.gap_before >= 120.0;
        let from_pitch = !from_silence && n.prev.is_some_and(|(m, _)| (m - n.midi).abs() >= 0.8);
        let mut onset = None;
        if from_silence || from_pitch {
            let after = len.min(20);
            let before = if from_silence {
                (n.gap_before / SLOT_MS) as i64
            } else {
                n.prev.map_or(0, |p| (p.1 / SLOT_MS) as i64)
            }
            .clamp(3, 15);
            let prev = n.prev.map_or(f32::NAN, |p| p.0);
            // Offset around `lag` and share of the note that is there.
            let place = |at: &dyn Fn(i64) -> f32, lag: i32| {
                let fit = |d: i32| {
                    let start = a + d as i64;
                    let post: f32 =
                        (start..start + after).map(|s| near(at(s), n.midi)).sum::<f32>()
                            / after as f32;
                    let pre: f32 = (start - before..start)
                        .map(|s| {
                            let v = at(s);
                            if from_silence { f32::from(v.is_nan()) } else { near(v, prev) }
                        })
                        .sum::<f32>()
                        / before as f32;
                    (post, 0.6 * post + 0.4 * pre - 0.002 * (d - lag).abs() as f32)
                };
                let mut best = (lag, fit(lag));
                for m in 1..=SHIFT {
                    for d in [lag - m, lag + m] {
                        let f = fit(d);
                        if f.1 > best.1.1 {
                            best = (d, f);
                        }
                    }
                }
                (best.1.0 >= 0.4).then_some(best.0)
            };
            let lag = self.lag as i32;
            let sung = place(&|s| track.at(s) - octave, lag);
            let shift = sung.unwrap_or(lag);
            if self.melody.is_empty() {
                *carry = (shift, shift);
                onset = Some(sung.map(|d| d as f32 * SLOT_MS as f32));
            } else if let Some(original) = place(&|s| self.melody_at(s), 0) {
                // On time is where the chart says, or where the original singer was.
                *carry = (shift, sung.map_or(lag, |d| d - original));
                onset = Some(sung.map(|d| if (d - original).abs() < d.abs() { d - original } else { d } as f32 * SLOT_MS as f32));
            } else {
                // The original has no such onset: nothing to judge.
                *carry = (shift, lag);
            }
        }
        let shift = carry.0 as i64;
        // What the original sang at this point.
        let original = |s: i64| {
            if n.doubtful { self.melody_at(s - carry.1 as i64) + octave } else { f32::NAN }
        };

        // Judged part: without the attack, and without the slide into the next note.
        let head = (8.0f32).min(len as f32 * 0.35) as i64;
        let tail = if n.gap_after < 60.0 {
            4.0f32.min(len as f32 * 0.15)
        } else {
            6.0f32.min(len as f32 * 0.15)
        } as i64;
        let (from, to) = (a + shift + head, (b + shift - tail).max(a + shift + head + 1));
        let sung: Vec<(f32, f32)> =
            (from..to).map(|s| (track.at(s), original(s))).filter(|v| !v.0.is_nan()).collect();
        let raw: Vec<f32> = sung.iter().map(|v| v.0).collect();
        let window = (200.0 / step).round() as usize;
        let smooth = smooth_box(&raw, window);
        // Distance from the original where there is one.
        let apart: Vec<f32> = sung.iter().map(|v| v.0 - v.1).filter(|v| !v.is_nan()).collect();
        let smooth_apart = smooth_box(&apart, window);
        let count = (to - from) as f32;
        let missing = count - raw.len() as f32;
        // Consonants interrupt the voice; a few unvoiced frames are normal.
        let mut excused = missing.min((count * 0.12).clamp(2.0, 6.0)).min(count * 0.4);
        if n.doubtful {
            let both_silent = (from..to)
                .filter(|s| track.at(*s).is_nan() && original(*s).is_nan())
                .count() as f32;
            excused = excused.max(both_silent.min(count * 0.6));
        }
        let written: Vec<f32> = smooth.iter().map(|v| (v - target) * 100.0).collect();
        // In doubt the better of the two counts.
        let cents: Vec<f32> = {
            let mut line = smooth_apart.iter();
            written
                .iter()
                .zip(&sung)
                .map(|(c, v)| match if v.1.is_nan() { None } else { line.next() } {
                    Some(d) if (d * 100.0).abs() < c.abs() => d * 100.0,
                    _ => *c,
                })
                .collect()
        };
        let credit = |c: &f32| falloff(c.abs(), lim.full_cents, lim.zero_cents);
        let pitch = if raw.is_empty() {
            0.0
        } else {
            cents.iter().map(credit).sum::<f32>() / (count - excused)
        };
        let as_written = if raw.is_empty() {
            0.0
        } else {
            written.iter().map(credit).sum::<f32>() / (count - excused)
        };
        let voiced = raw.len() as f32 / count;
        let clamped: Vec<f32> = cents.iter().map(|c| c.clamp(-600.0, 600.0)).collect();
        let quarter = (cents.len() / 3).max(1).min(cents.len());
        let head_credit = if quarter == 0 {
            0.0
        } else {
            cents[..quarter].iter().map(credit).sum::<f32>() / quarter as f32
        };

        // Fixed-length material for the aspects that need a sustained note.
        let sustained = n.ms() / self.rate >= 300.0;
        let vib_region: Vec<f32> = {
            let end = b + shift + if n.gap_after >= 150.0 { 12 } else { 0 };
            (a + shift + 5..end)
                .map(|s| track.at(s))
                .skip_while(|v| v.is_nan())
                .take_while(|v| !v.is_nan())
                .collect()
        };
        let vib = if pitch >= 0.4 { technique::vibrato(&vib_region, step) } else { None };

        let steady = sustained.then(|| {
            if raw.len() < 12 {
                return 0.0;
            }
            // Slow drift always counts; fast movement only when it is not vibrato.
            let wobble = |raw: &[f32], smooth: &[f32]| {
                let slow = std_dev(smooth) * 100.0;
                let fast = if vib.is_some() {
                    0.0
                } else {
                    raw.iter().zip(smooth).map(|(r, s)| (r - s) * (r - s)).sum::<f32>().sqrt()
                        / (raw.len() as f32).sqrt()
                        * 100.0
                };
                (slow * slow + fast * fast).sqrt()
            };
            let mut size = wobble(&raw, &smooth);
            // A note in doubt may hide a movement that belongs to the melody.
            if apart.len() >= 12 && apart.len() * 2 >= raw.len() {
                size = size.min(wobble(&apart, &smooth_apart));
            }
            falloff(size, STEADY, lim.wobble) * voiced.powf(0.5)
        });

        // Sustain: how much of the full written length stays on the note.
        let (mut tail_lost, mut held) = (false, None);
        if n.ms() >= 450.0 {
            let span: Vec<bool> = (a + shift..b + shift)
                .filter(|s| !(n.doubtful && track.at(*s).is_nan() && original(*s).is_nan()))
                .map(|s| {
                    (track.at(s) - target).abs() < 1.5 || (track.at(s) - original(s)).abs() < 1.5
                })
                .collect();
            let count = span.len().max(1) as f32;
            let ratio = span.iter().filter(|x| **x).count() as f32 / count;
            let last = &span[span.len() * 3 / 4..];
            tail_lost = ratio > 0.3
                && (last.iter().filter(|x| **x).count() as f32) < last.len() as f32 * 0.4;
            held = Some(((ratio - 0.35) / 0.59).clamp(0.0, 1.0));
        }

        if as_written >= 0.5 {
            self.ornaments(
                n,
                target,
                a + shift,
                b + shift,
                track,
                step,
                vib.map(|v| (v, a + shift + 5)),
                steady,
                held,
                hits,
            );
        }
        NoteEval {
            index,
            fed,
            pitch: pitch.min(1.0),
            cents: median(&clamped),
            voiced,
            head: head_credit,
            tail_lost,
            onset,
            steady,
            held,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ornaments(
        &self,
        n: &SNote,
        target: f32,
        a: i64,
        b: i64,
        track: &Track,
        step: f32,
        vib: Option<(technique::Vibrato, i64)>,
        steady: Option<f32>,
        held: Option<f32>,
        hits: &mut Vec<TechniqueHit>,
    ) {
        let ms = |s: i64| (s.max(0) as f64 * SLOT_MS) as u32;
        let mut hit = |kind, from: i64, to: i64| {
            hits.push(TechniqueHit { kind, start_ms: ms(from), end_ms: ms(to.max(from + 1)) })
        };
        if let Some((v, _)) = vib {
            // Position relative to the first voiced frame of the region.
            let lead = (a + 5..b).take_while(|s| track.at(*s).is_nan()).count() as i64;
            hit(Technique::Vibrato, a + 5 + lead + v.from as i64, a + 5 + lead + v.to as i64);
        }
        let slots = |ms: f32| (ms / step) as i64;

        // Scoop: only after silence, otherwise it is just the way up from the previous note.
        if n.gap_before >= 100.0
            && let Some(first) =
                (a - slots(120.0)..a + slots(100.0)).find(|s| !track.at(*s).is_nan())
            && track.at(first - 1).is_nan()
        {
            let t: Vec<f32> = (first..(first + slots(400.0)).min(b)).map(|s| track.at(s)).collect();
            if let Some(i) = technique::scoop(&t, target, step) {
                hit(Technique::Scoop, first, first + i as i64);
            }
        }
        if n.gap_after >= 150.0
            && let Some(last) = (a..b + slots(300.0).min((n.gap_after / SLOT_MS) as i64))
                .rev()
                .find(|s| !track.at(*s).is_nan())
        {
            let start =
                (a..=last).rev().take_while(|s| !track.at(*s).is_nan()).last().unwrap_or(last);
            let t: Vec<f32> =
                (start.max(last - slots(600.0))..=last).map(|s| track.at(s)).collect();
            if let Some(i) = technique::fall(&t, target, step) {
                hit(Technique::Fall, last + 1 - (t.len() - i) as i64, last);
            }
        }
        if vib.is_none() && b - a >= 22 {
            let (from, to) =
                (a + 9, b - if n.next_midi.is_some() && n.gap_after < 60.0 { 6 } else { 4 });
            let t: Vec<f32> = (from..to).map(|s| track.at(s)).collect();
            if t.len() >= 14
                && t.iter().all(|v| !v.is_nan())
                && let Some((x, y)) = technique::kobushi(&t, step)
            {
                hit(Technique::Kobushi, from + x as i64, from + y as i64);
            }
        }
        if n.ms() / self.rate >= 1200.0
            && held.is_some_and(|h| h >= 0.98)
            && steady.is_some_and(|s| s >= 0.65)
        {
            hit(Technique::Hold, a, b);
        }
    }

    /// Average level over stretches of up to two seconds, next to the original singer's.
    fn loudness(&self, line: &SLine, present: &[(usize, f32)], track: &Track) -> Vec<Chunk> {
        let mut out = vec![];
        let mut i = 0;
        while i < present.len() {
            let begin = line.notes[present[i].0].start;
            let (mut sung, mut original) = (vec![], vec![]);
            let mut ms = 0.0;
            while i < present.len() && (ms == 0.0 || line.notes[present[i].0].end - begin <= 2000.0)
            {
                let n = &line.notes[present[i].0];
                ms += n.ms();
                let (a, b) = span(n.start, n.end);
                for s in a..b {
                    let at = s as i64 + self.lag;
                    if !track.at(at).is_nan() {
                        sung.push(self.slots[at as usize].rms);
                    }
                    if let Some((hop, r)) = &self.reference
                        && let Some(v) = r.get((s as f64 * SLOT_MS / *hop as f64) as usize)
                        && *v > -60.0
                    {
                        original.push(*v);
                    }
                }
                i += 1;
            }
            let enough = |v: &[f32]| {
                (v.len() as f32 * SLOT_MS as f32 >= (ms * 0.3).min(300.0) && !v.is_empty())
                    .then(|| mean(v))
            };
            out.push(Chunk { ms, sung: enough(&sung), reference: enough(&original) });
        }
        out
    }

    fn line_score(&self, line: &SLine, notes: &[NoteEval], track: &Track) -> Option<LineScore> {
        let whole: f32 = line.notes.iter().map(SNote::ms).sum();
        let played: f32 = notes.iter().map(|e| line.notes[e.index].ms()).sum();
        if played < 0.5 * whole {
            return None;
        }
        let avg = |f: &dyn Fn(&NoteEval) -> Option<f32>| {
            let (mut s, mut w) = (0.0, 0.0);
            for e in notes {
                if let Some(v) = f(e) {
                    let k = line.notes[e.index].weight;
                    s += v * k;
                    w += k;
                }
            }
            (w > 0.0).then(|| s / w)
        };
        let pitch = avg(&|e| Some(e.pitch)).unwrap_or(0.0);
        let rhythm = avg(&|e| e.onset.map(|o| o.map_or(0.0, |d| on_time(d) * gate(e.pitch))))
            .unwrap_or(pitch);
        let steady = avg(&|e| e.steady.map(|s| s * gate(e.pitch))).unwrap_or(pitch);
        let said = line.notes[0].spoken;
        let score = if said {
            100.0 * (SAID_THERE * pitch + (1.0 - SAID_THERE) * rhythm)
        } else {
            100.0 * (0.74 * pitch + 0.13 * rhythm + 0.13 * steady)
        }
        .clamp(0.0, 100.0);
        let voiced = avg(&|e| Some(e.voiced)).unwrap_or(0.0);
        let cents = avg(&|e| (e.voiced > 0.3).then_some(e.cents)).unwrap_or(0.0);
        let mut late: Vec<f32> = notes.iter().filter_map(|e| e.onset.flatten()).collect();
        late.sort_by(f32::total_cmp);
        let timing = median(&late);

        let rms: Vec<f32> = line
            .notes
            .iter()
            .flat_map(|n| {
                let (a, b) = span(n.start, n.end);
                a..b
            })
            .filter_map(|s| self.slots.get(s))
            .filter(|s| s.fed)
            .map(|s| s.rms)
            .collect();
        let level = median(&rms);
        let quiet = level < -52.0 || track.gated > rms.len() / 4;

        let tip = if voiced < 0.25 {
            // Sound without a usable pitch at a low level: sing up. Otherwise nobody sang.
            if quiet && level > -65.0 { Tip::TooQuiet } else { Tip::NotSung }
        } else if score >= 90.0 && timing.abs() < 50.0 && cents.abs() < 40.0 {
            Tip::Accurate
        } else {
            // The aspect that cost the most.
            let share = |f: &dyn Fn(&NoteEval) -> bool| {
                let w: f32 = notes.iter().map(|e| line.notes[e.index].weight).sum();
                notes.iter().filter(|e| f(e)).map(|e| line.notes[e.index].weight).sum::<f32>()
                    / w.max(1e-6)
            };
            let slow = share(&|e| e.head < 0.35 && e.cents < 0.0 && e.pitch > 0.3 && e.pitch < 0.9);
            let mut causes = [
                (if cents <= -22.0 { (1.0 - pitch) * 1.2 } else { 0.0 }, Tip::Flat),
                (if cents >= 22.0 { (1.0 - pitch) * 1.2 } else { 0.0 }, Tip::Sharp),
                (if timing >= 45.0 { 0.25 + (1.0 - rhythm) * 0.5 } else { 0.0 }, Tip::LateStart),
                (if timing <= -45.0 { 0.25 + (1.0 - rhythm) * 0.5 } else { 0.0 }, Tip::EarlyStart),
                (slow * 0.7, Tip::SlowSlide),
                (share(&|e| e.tail_lost) * 0.8, Tip::DroppedTail),
                (if said { 0.0 } else { (1.0 - steady) * 0.45 }, Tip::Unstable),
                (share(&|e| e.voiced < 0.7 && !e.tail_lost) * 0.6, Tip::ShortNote),
                (if quiet { 0.5 } else { 0.0 }, Tip::TooQuiet),
            ];
            causes.sort_by(|a, b| b.0.total_cmp(&a.0));
            match causes[0] {
                (w, tip) if w > 0.08 => tip,
                _ if score >= 75.0 => Tip::Accurate,
                _ if said => Tip::ShortNote,
                _ if cents < 0.0 => Tip::Flat,
                _ => Tip::Sharp,
            }
        };
        Some(LineScore {
            line_id: line.id.clone(),
            score,
            judge: Judge::from_score(score),
            cents_offset: cents,
            timing_ms: timing,
            tip,
        })
    }

    /// (total, bonus, breakdown)
    fn total<'a>(
        &self,
        evals: impl Iterator<Item = (&'a SLine, &'a LineEval)> + Clone,
    ) -> (f32, f32, ScoreBreakdown) {
        let every =
            || evals.clone().flat_map(|(l, e)| e.notes.iter().map(move |n| (&l.notes[n.index], n)));
        let notes = || every().filter(|(n, _)| !n.spoken);
        let said = self.said(every());
        /// (value, weight) of a note, or `None` when it says nothing about the aspect.
        type Aspect<'a> = &'a dyn Fn(&SNote, &NoteEval) -> Option<(f32, f32)>;
        let avg = |f: Aspect| {
            let (mut s, mut w) = (0.0f64, 0.0f64);
            for (n, e) in notes() {
                if let Some((v, k)) = f(n, e) {
                    s += (v * k) as f64;
                    w += k as f64;
                }
            }
            (w > 0.0).then(|| (s / w) as f32)
        };
        let Some(pitch) = avg(&|n, e| Some((e.pitch, n.weight * e.fed))) else {
            // Nothing but rap: there is no pitch to judge, so everything follows the time.
            let v = said.map_or(0.0, |s| s.0) * 100.0;
            let b = ScoreBreakdown {
                pitch: v,
                stability: v,
                expression: v,
                rhythm: v,
                long_tone: v,
                technique: 0.0,
            };
            return (v, 0.0, if said.is_some() { b } else { ScoreBreakdown::default() });
        };
        // Everything below only counts for notes sung at the right pitch; a steady wrong note is
        // still a wrong note. Aspects a song offers no material for take the pitch score.
        let stability =
            avg(&|n, e| e.steady.map(|s| (s * gate(e.pitch), n.weight))).unwrap_or(pitch);
        let has_long = notes().any(|(n, _)| n.ms() >= 700.0);
        let long_tone = avg(&|n, e| {
            e.held.filter(|_| !has_long || n.ms() >= 700.0).map(|h| (h * gate(e.pitch), n.weight))
        })
        .unwrap_or(pitch);

        // A constant offset is more likely a calibration error than a singer's; forgive up to 40
        // ms.
        let offsets: Vec<f32> = notes().filter_map(|(_, e)| e.onset.flatten()).collect();
        let bias = if offsets.len() >= 8 { median(&offsets).clamp(-40.0, 40.0) } else { 0.0 };
        let rhythm = avg(&|n, e| {
            e.onset.map(|o| {
                (o.map_or(0.0, |d| on_time(d - bias) * gate(e.pitch)), n.weight.min(400.0))
            })
        })
        .unwrap_or(pitch);
        let expression = self.expression(evals.clone().flat_map(|(_, e)| e.chunks.iter()), pitch);

        let (mut points, mut vibratos) = (0.0f32, 0.0f32);
        for t in evals.clone().flat_map(|(_, e)| &e.techniques) {
            points += match t.kind {
                Technique::Vibrato => 1.0,
                Technique::Kobushi | Technique::Fall => 0.8,
                Technique::Hold => 0.7,
                Technique::Scoop => 0.5,
            };
            vibratos += f32::from(matches!(t.kind, Technique::Vibrato | Technique::Kobushi));
        }
        let sustained = notes().filter(|(n, _)| n.ms() >= 600.0).count() as f32;
        let line_count = evals.clone().count() as f32;
        let sung_lines = evals.clone().filter(|(l, _)| !l.notes[0].spoken).count() as f32;
        let expected = (0.45 * sustained + 0.15 * sung_lines).max(1.0);
        let technique = (points / expected).min(1.0);

        let b = ScoreBreakdown {
            pitch: pitch * 100.0,
            stability: stability * 100.0,
            expression: expression * 100.0,
            rhythm: rhythm * 100.0,
            long_tone: long_tone * 100.0,
            technique: technique * gate(pitch) * 100.0,
        };
        let perfect = evals
            .filter(|(_, e)| e.score.as_ref().is_some_and(|s| s.judge == Judge::Perfect))
            .count() as f32
            / line_count.max(1.0);
        let skill = ((pitch - 0.72) / 0.23).clamp(0.0, 1.0);
        let bonus = skill
            * (2.5 * (vibratos / expected).min(1.0)
                + 2.5 * ((perfect - 0.3) / 0.6).clamp(0.0, 1.0));
        let sung = (b.weighted() + bonus).clamp(0.0, 100.0);
        // Said lines count as much as they are long. They show in the rhythm.
        let Some((v, share)) = said else { return (sung, bonus, b) };
        let mix = |x: f32| (1.0 - share) * x + share * v * 100.0;
        (mix(sung), bonus * (1.0 - share), ScoreBreakdown { rhythm: mix(b.rhythm), ..b })
    }

    /// Credit for the said lines, and their share of everything that was played.
    fn said<'a>(
        &self,
        notes: impl Iterator<Item = (&'a SNote, &'a NoteEval)> + Clone,
    ) -> Option<(f32, f32)> {
        let time = |spoken: bool| {
            notes
                .clone()
                .filter(|(n, _)| n.spoken == spoken)
                .map(|(n, e)| n.ms() * e.fed)
                .sum::<f32>()
        };
        let (said, sung) = (time(true), time(false));
        if said <= 0.0 {
            return None;
        }
        let spoken = || notes.clone().filter(|(n, _)| n.spoken);
        let there = spoken().map(|(n, e)| e.pitch * n.ms() * e.fed).sum::<f32>() / said;
        let starts: Vec<f32> = spoken()
            .filter_map(|(_, e)| e.onset.map(|o| o.map_or(0.0, on_time) * gate(e.pitch)))
            .collect();
        let time = if starts.is_empty() { there } else { mean(&starts) };
        Some((SAID_THERE * there + (1.0 - SAID_THERE) * time, said / (said + sung)))
    }

    fn expression<'a>(&self, chunks: impl Iterator<Item = &'a Chunk> + Clone, pitch: f32) -> f32 {
        let all: f32 = chunks.clone().map(|c| c.ms).sum();
        let sung: Vec<&Chunk> = chunks.filter(|c| c.sung.is_some()).collect();
        // `+ 0.0` because an empty float sum is -0.
        let share = (sung.iter().map(|c| c.ms).sum::<f32>() + 0.0) / all.max(1.0);
        let trust = gate(pitch) * share;
        if sung.len() < 3 {
            return pitch.min(trust);
        }
        let paired: Vec<(f32, f32)> =
            sung.iter().filter_map(|c| Some((c.sung?, c.reference?))).collect();
        let quality = if paired.len() >= 3 && paired.len() * 2 >= sung.len() {
            // Medians remove microphone gain; what is left is the shape.
            let (ma, mb) = (
                median(&paired.iter().map(|p| p.0).collect::<Vec<_>>()),
                median(&paired.iter().map(|p| p.1).collect::<Vec<_>>()),
            );
            let diff: Vec<f32> = paired
                .iter()
                .map(|(a, b)| ((a - ma) - (b - mb).clamp(-14.0, 14.0)).abs().min(14.0))
                .collect();
            let shape: Vec<f32> = paired.iter().map(|(_, b)| (b - mb).abs().min(14.0)).collect();
            falloff(mean(&diff), 0.7, 0.7 + 1.9 * mean(&shape).max(2.0))
        } else {
            // No original to compare with: reward audible dynamics.
            let levels: Vec<f32> = sung.iter().filter_map(|c| c.sung).collect();
            0.55 + 0.45 * (std_dev(&levels) / 2.0).min(1.0)
        };
        quality * trust
    }
}

/// Slot range of a time span; never empty.
fn span(start: f64, end: f64) -> (usize, usize) {
    let a = (start.max(0.0) / SLOT_MS).round() as usize;
    (a, ((end.max(0.0) / SLOT_MS).round() as usize).max(a + 1))
}
/// Lenient match used to find octave and timing, not to judge.
fn near(v: f32, target: f32) -> f32 {
    if v.is_nan() { 0.0 } else { falloff((v - target).abs(), 0.5, 1.5) }
}
/// Distance of two pitches in semitones. Octaves do not matter; NaN if one of them has no pitch.
fn apart(a: f32, b: f32) -> f32 {
    let d = a - b;
    (d - 12.0 * (d / 12.0).round()).abs()
}
fn on_time(ms: f32) -> f32 {
    falloff(ms.abs(), 25.0, 115.0)
}
/// How much the other aspects of a note count, given its pitch credit.
fn gate(pitch: f32) -> f32 {
    let x = ((pitch - 0.1) / 0.5).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// (current run, longest run) of notes that were hit, in the order they end.
fn combo<'a>(evals: impl Iterator<Item = (&'a SLine, &'a LineEval)>, now: f64) -> (u32, u32) {
    let mut notes: Vec<(f64, bool)> = evals
        .flat_map(|(l, e)| e.notes.iter().map(|n| (l.notes[n.index].end, n.pitch >= 0.5)))
        .filter(|n| n.0 <= now)
        .collect();
    notes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut run, mut best) = (0, 0);
    for (_, ok) in notes {
        run = if ok { run + 1 } else { 0 };
        best = best.max(run);
    }
    (run, best)
}

/// Cleaned pitch around one line, in chart key.
struct Track {
    from: i64,
    v: Vec<f32>,
    /// Voiced frames dropped for being far below the singer's level.
    gated: usize,
    /// Slots with a voice, short consonants included. Only for lines that are said.
    talk: Vec<bool>,
}
impl Track {
    fn new(s: &Scorer, line: &SLine) -> Self {
        let from = ((line.start - 500.0) / SLOT_MS).floor() as i64;
        let to = ((line.end + 700.0) / SLOT_MS).ceil() as i64;
        let floor = s.usual_level() - LEVEL_RANGE_DB;
        let mut gated = 0;
        let raw: Vec<f32> = (from..to)
            .map(|i| {
                let Some(slot) = usize::try_from(i)
                    .ok()
                    .and_then(|i| s.slots.get(i))
                    .filter(|x| x.fed && !x.midi.is_nan())
                else {
                    return f32::NAN;
                };
                if slot.rms < floor {
                    gated += 1;
                    return f32::NAN;
                }
                slot.midi - slot.key as f32
            })
            .collect();
        let mut v = raw.clone();
        for i in 1..raw.len().saturating_sub(1) {
            let (a, b, c) = (raw[i - 1], raw[i], raw[i + 1]);
            if !(a.is_nan() || b.is_nan() || c.is_nan()) {
                v[i] = a.max(b).min(a.min(b).max(c));
            }
        }
        clean_runs(&mut v, &|a, b| {
            // Most of every note touched has to be free of it: whoever sings a whole note in
            // another octave means it. Nor may the melody itself leap here.
            let (start, end) =
                ((from + a as i64) as f64 * SLOT_MS, (from + b as i64) as f64 * SLOT_MS);
            let (mut low, mut high) = (f32::MAX, f32::MIN);
            for n in line.notes.iter().filter(|n| n.end > start - 100.0 && n.start < end + 100.0) {
                (low, high) = (low.min(n.midi), high.max(n.midi));
                if n.end.min(end) - n.start.max(start) > (0.6 * (n.end - n.start)).max(50.0) {
                    return false;
                }
            }
            high - low < 8.0
        });
        let mut talk = vec![];
        if line.notes[0].spoken {
            talk = v.iter().map(|x| !x.is_nan()).collect();
            let mut last: Option<usize> = None;
            for i in 0..v.len() {
                if v[i].is_nan() {
                    continue;
                }
                if let Some(l) = last.filter(|l| i - l <= CONSONANT) {
                    talk[l..i].fill(true);
                }
                last = Some(i);
            }
        }
        Self { from, v, gated, talk }
    }
    fn talks(&self, slot: i64) -> bool {
        usize::try_from(slot - self.from)
            .ok()
            .and_then(|i| self.talk.get(i))
            .copied()
            .unwrap_or(false)
    }
    fn at(&self, slot: i64) -> f32 {
        usize::try_from(slot - self.from)
            .ok()
            .and_then(|i| self.v.get(i))
            .copied()
            .unwrap_or(f32::NAN)
    }
}

/// Longest octave slip in slots. Voices with a weak fundamental make the detector jump up by
/// exactly an octave and back within a frame each, which no singer does.
const SLIP: usize = 30;
/// Detectors slip now and then. More than this share of the singing is somebody trying their luck.
const SLIPS: f32 = 0.12;
/// Folds octave slips back into place and drops isolated blips. Slips of more than 50 ms only where
/// `slip` believes them.
fn clean_runs(v: &mut [f32], slip: &dyn Fn(usize, usize) -> bool) {
    // Runs without a jump of more than 6 semitones.
    let mut runs: Vec<(usize, usize)> = vec![];
    for i in 0..v.len() {
        if v[i].is_nan() {
            continue;
        }
        match runs.last_mut() {
            Some(r) if r.1 == i && (v[i] - v[i - 1]).abs() < 6.0 => r.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    let mut slips: Vec<(usize, usize, f32)> = vec![];
    for k in 0..runs.len() {
        let (a, b) = runs[k];
        if b - a > SLIP {
            continue;
        }
        let left = (k > 0 && runs[k - 1].1 == a).then(|| v[a - 1]);
        let right = (k + 1 < runs.len() && runs[k + 1].0 == b).then(|| v[b]);
        if b - a > 5 {
            if let (Some(l), Some(r)) = (left, right) {
                let oct = ((v[a] - l) / 12.0).round() * 12.0;
                if oct.abs() == 12.0
                    && (v[a] - oct - l).abs() < 1.5
                    && (v[b - 1] - oct - r).abs() < 1.5
                    && slip(a, b)
                {
                    slips.push((a, b, oct));
                }
            }
            continue;
        }
        if let (Some(l), Some(r)) = (left, right)
            && (l - r).abs() < 1.5
        {
            let around = 0.5 * (l + r);
            let oct = ((v[a] - around) / 12.0).round() * 12.0;
            let folds = oct != 0.0 && v[a..b].iter().all(|x| (x - oct - around).abs() < 1.2);
            for x in &mut v[a..b] {
                *x = if folds { *x - oct } else { *x };
            }
        } else if left.is_none() && right.is_none() && b - a <= 2 {
            v[a..b].fill(f32::NAN);
        }
    }
    let voiced = v.iter().filter(|x| !x.is_nan()).count() as f32;
    if slips.iter().map(|s| s.1 - s.0).sum::<usize>() as f32 <= SLIPS * voiced {
        for (a, b, oct) in slips {
            v[a..b].iter_mut().for_each(|x| *x -= oct);
        }
    }
}

/// Collects the notes to score, grouped by line and ordered by end time.
fn prepare(chart: &Chart, part: Part) -> Vec<SLine> {
    let offset = chart.offset_ms as f64;
    let mine = |p: Part| part == Part::All || p == Part::All || p == part;
    let words = chart.has_words();
    let mut notes: Vec<(f64, f64, f32, f32, Option<usize>, Part)> = chart
        .notes
        .iter()
        .filter(|n| words(n))
        .filter(|n| mine(n.part) && n.end_ms > n.start_ms && n.midi.is_finite() && n.midi > 0.0)
        .filter_map(|n| {
            let line = match n.line.map(|l| l as usize).filter(|l| *l < chart.lines.len()) {
                Some(l) => Some(l),
                // No link: use the line that overlaps most.
                None => chart
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| mine(l.part) || l.background)
                    .map(|(i, l)| {
                        (i, n.end_ms.min(l.end_ms) as i64 - n.start_ms.max(l.start_ms) as i64)
                    })
                    .filter(|x| x.1 > 0)
                    // Where parts sing together, the line of the same part.
                    .max_by_key(|x| {
                        (
                            x.1,
                            part == Part::All && chart.lines[x.0].part == n.part,
                            std::cmp::Reverse(x.0),
                        )
                    })
                    .map(|x| x.0),
            };
            if line.is_some_and(|l| chart.lines[l].background || chart.lines[l].is_spoken()) {
                return None;
            }
            let confidence =
                if n.confidence.is_finite() { n.confidence.clamp(0.0, 1.0) } else { 0.0 };
            // Below 0.1 the chart itself is guessing.
            (confidence >= 0.1).then_some((
                n.start_ms as f64 + offset,
                n.end_ms as f64 + offset,
                n.midi,
                confidence,
                line,
                n.part,
            ))
        })
        .filter(|n| n.1 > 0.0)
        .collect();
    notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));

    // In a song without lyrics, the notes are grouped by pauses.
    type Key = (Option<usize>, usize, Option<Part>);
    let mut keys: Vec<Key> = Vec::with_capacity(notes.len());
    let mut group = 0;
    let mut last_end = f64::NEG_INFINITY;
    for n in &notes {
        if n.0 - last_end > 600.0 {
            group += 1;
        }
        last_end = n.1;
        keys.push((n.4, if n.4.is_some() { 0 } else { group }, None));
    }
    // By part as well where the parts sing something different at the same time.
    if part == Part::All {
        // Within a line as well: in one that everybody sings each part may have its own notes.
        let mut split: Vec<Key> = vec![];
        for (i, n) in notes.iter().enumerate() {
            let differs = |o: &&(f64, f64, f32, f32, Option<usize>, Part)| {
                o.4 == n.4 && o.5 != n.5 && o.1.min(n.1) - n.0 >= TOUCH_MS && apart(o.2, n.2) > 0.5
            };
            if !split.contains(&keys[i]) && notes[..i].iter().rev().take(16).any(|o| differs(&o)) {
                split.push(keys[i]);
            }
        }
        for (k, n) in keys.iter_mut().zip(&notes).filter(|(k, _)| split.contains(k)) {
            k.2 = Some(n.5);
        }
    }
    let mut lines: Vec<(Key, SLine)> = vec![];
    for (i, n) in notes.iter().enumerate() {
        let at = lines.iter().rposition(|l| l.0 == keys[i]).unwrap_or_else(|| {
            let id = n.4.map_or_else(
                || {
                    format!(
                        "segment-{}{}",
                        keys[i].1,
                        keys[i].2.map_or(String::new(), |p| format!("-{p:?}").to_lowercase())
                    )
                },
                |l| chart.lines[l].id.clone(),
            );
            lines.push((
                keys[i],
                SLine {
                    id,
                    part: n.5,
                    start: n.0,
                    end: n.1,
                    notes: vec![],
                    eval: None,
                    rivals: vec![],
                    counts: None,
                },
            ));
            lines.len() - 1
        });
        let line = &mut lines[at].1;
        // A melody has one note at a time.
        if let Some(p) = line.notes.last_mut() {
            p.end = p.end.min(n.0);
        }
        line.notes.push(SNote::new(n.0, n.1, n.2, if n.3 < GUESS { GUESS_WEIGHT } else { n.3 }));
        line.end = line.end.max(n.1);
    }
    let mut lines: Vec<SLine> = lines.into_iter().map(|l| l.1).collect();
    for l in &mut lines {
        l.notes.retain(|n| n.end - n.start >= 30.0);
        for n in &mut l.notes {
            n.weight *= n.ms();
        }
        l.end = l.notes.iter().map(|n| n.end).fold(0.0, f64::max);
    }
    for l in chart
        .lines
        .iter()
        .filter(|l| l.is_spoken() && !l.background && mine(l.part) && l.end_ms > l.start_ms)
    {
        let mut parts: Vec<(f64, f64)> = vec![];
        for t in l.tokens.iter().filter(|t| t.end_ms > t.start_ms && !t.text.trim().is_empty()) {
            let (a, b) = (t.start_ms as f64 + offset, t.end_ms as f64 + offset);
            match parts.last_mut() {
                Some(p) if a - p.1 < SAID_PAUSE_MS && b - p.0 <= SAID_MS => p.1 = p.1.max(b),
                _ => parts.push((a, b)),
            }
        }
        if parts.is_empty() {
            parts.push((l.start_ms as f64 + offset, l.end_ms as f64 + offset));
        }
        parts.retain(|p| p.1 > 0.0 && p.1 - p.0 >= 30.0);
        let notes: Vec<SNote> = parts
            .into_iter()
            .map(|(start, end)| SNote::new(start, end, f32::NAN, (end - start) as f32))
            .collect();
        let end = notes.iter().map(|n| n.end).fold(0.0, f64::max);
        lines.push(SLine {
            id: l.id.clone(),
            part: l.part,
            start: notes.first().map_or(0.0, |n| n.start),
            end,
            notes,
            eval: None,
            rivals: vec![],
            counts: None,
        });
    }
    lines.retain(|l| !l.notes.is_empty());
    lines.sort_by(|a, b| a.end.total_cmp(&b.end).then(a.start.total_cmp(&b.start)));

    if part == Part::All {
        find_rivals(&mut lines);
    }
    neighbours(&mut lines);
    lines
}

/// Finds where parts sing different notes at the same time, see `SNote::clash` and `SLine::rivals`.
fn find_rivals(lines: &mut [SLine]) {
    for i in 0..lines.len() {
        for j in 0..i {
            let (a, b) = (&lines[i], &lines[j]);
            let (from, to) = (a.start.max(b.start), a.end.min(b.end));
            if a.part == b.part || to - from < TOUCH_MS {
                continue;
            }
            let mut pairs = vec![];
            let mut clash = 0.0;
            for (x, n) in a.notes.iter().enumerate() {
                for (y, o) in b.notes.iter().enumerate() {
                    let ms = n.end.min(o.end) - n.start.max(o.start);
                    // Said words have no pitch, and nobody sings while saying something else.
                    if ms >= TOUCH_MS && (n.spoken || o.spoken || apart(n.midi, o.midi) > 0.5) {
                        pairs.push((x, y));
                        clash += ms;
                    }
                }
            }
            let short = if a.end - a.start <= b.end - b.start { a } else { b };
            let sung: f64 =
                short.notes.iter().map(|n| (n.end.min(to) - n.start.max(from)).max(0.0)).sum();
            if clash > 0.0
                && to - from >= RIVAL_OVERLAP * (short.end - short.start)
                && clash >= RIVAL_CLASH * sung
            {
                lines[i].rivals.push(j);
                lines[j].rivals.push(i);
            }
            for (x, y) in pairs {
                lines[i].notes[x].clash.push((j, y));
                lines[j].notes[y].clash.push((i, x));
            }
        }
    }
}

/// Neighbours of every note, also across line breaks. Notes that the same voice does not sing are
/// passed over: rivals, and what sounds together with the note.
fn neighbours(lines: &mut [SLine]) {
    let mut order: Vec<(usize, usize, f64)> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.out())
        .flat_map(|(i, l)| l.notes.iter().enumerate().map(move |(j, n)| (i, j, n.start)))
        .collect();
    order.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (k, &(i, j, _)) in order.iter().enumerate() {
        let (l, n) = (&lines[i], &lines[i].notes[j]);
        let same_voice = |o: &&(usize, usize, f64)| {
            let other = &lines[o.0];
            let open = !l.rivals.is_empty()
                && !other.rivals.is_empty()
                && l.part != other.part
                && (l.counts.is_none() || other.counts.is_none());
            o.0 == i || !open && !n.clash.contains(&(o.0, o.1))
        };
        let before = order[..k].iter().rev().find(same_voice).map(|o| &lines[o.0].notes[o.1]);
        let after = order[k + 1..].iter().find(same_voice).map(|o| &lines[o.0].notes[o.1]);
        let (gap_before, prev) = before.map_or((1000.0, None), |p| {
            ((n.start - p.end).max(0.0), Some((p.midi, p.end - p.start)).filter(|p| !p.0.is_nan()))
        });
        let (gap_after, next_midi) = after.map_or((1000.0, None), |q| {
            ((q.start - n.end).max(0.0), Some(q.midi).filter(|m| !m.is_nan()))
        });
        let n = &mut lines[i].notes[j];
        (n.gap_before, n.prev, n.gap_after, n.next_midi) = (gap_before, prev, gap_after, next_midi);
    }
}
