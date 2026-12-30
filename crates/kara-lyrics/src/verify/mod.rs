//! Decides whether fetched lyrics belong to a recording by comparing them with what a
//! speech model heard, and merges both into lines ready for forced alignment.

mod align;
mod heard;
mod timing;
mod units;

pub use heard::{filter_heard, from_heard};
pub use timing::TimingPiece;

use crate::{
    annotate::basic_tokens,
    clean::is_name,
    formats::limits::MAX_CHARS,
    text::{detect_language, unit_count},
    types::{HeardSegment, RawLyrics},
};
use align::{Block, Scoring, chain, entry_cost, vote_offsets};
use kara_core::{Lang, Line, LyricConflict, LyricOrigin, Token};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use timing::Sample;
use units::{HeardUnit, Lexicon, RawUnit, prepare};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Same song, same structure. At most a constant shift.
    Accept,
    /// Same song, but lines were dropped, repeated, added or re-timed.
    Patch,
    /// Another song, or nothing to go by. `lines` then comes from recognition alone.
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Matched,
    /// Sections missing, added or in another order.
    DifferentStructure,
    /// The recording is another edit: offsets change part-way.
    DifferentEdit,
    /// Too little of the lyrics was heard.
    LowCoverage,
    /// Recognition found no usable singing.
    NothingHeard,
    NoLyrics,
    /// The language is one speech models handle badly; the lyrics were kept unverified.
    WeakRecognition,
    /// More text than any song has; not compared.
    TooLarge,
    /// Stopped by [`VerifyOptions::cancel`]. Nothing in the result is meaningful.
    Cancelled,
}

/// Asked now and then during a comparison; `true` stops it.
#[derive(Clone, Default)]
pub struct Cancel(Option<Arc<dyn Fn() -> bool + Send + Sync>>);

impl Cancel {
    /// `Cancel::when(move || token.is_cancelled())`
    pub fn when(stop: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(stop)))
    }
    pub(crate) fn hit(&self) -> bool {
        self.0.as_ref().is_some_and(|f| f())
    }
}

impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Cancel(set)" } else { "Cancel(none)" })
    }
}

/// Lyrics units × heard units compared at most: one byte each while aligning. A dense
/// five-minute song needs 10 million.
const MAX_CELLS: usize = 150_000_000;

/// Thresholds. The defaults come from tests/calibration.rs.
#[derive(Debug, Clone)]
pub struct VerifyOptions {
    /// Score needed to keep the lyrics.
    pub accept: f32,
    /// Lower score that is still enough when some passage matches well, e.g. the page has one
    /// verse of a long song or recognition only caught the chorus.
    pub rescue: f32,
    /// `Verification::density` needed for that.
    pub rescue_density: f32,
    /// [`Match::evidence`] that is enough whatever the score: a TV size holds a fifth of a long
    /// song.
    pub part: f32,
    /// Matched units needed whatever the score.
    pub min_matched: usize,
    /// Length of the recording, if known. Lets lines past the end be dropped.
    pub duration_ms: Option<u32>,
    pub max_conflicts: usize,
    /// Stops the comparison early.
    pub cancel: Cancel,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            accept: 0.42,
            rescue: 0.18,
            rescue_density: 0.60,
            part: 0.30,
            min_matched: 10,
            duration_ms: None,
            max_conflicts: 40,
            cancel: Cancel::default(),
        }
    }
}

/// How one source line fared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineMatch {
    /// Index into `RawLyrics::lines`.
    pub line: usize,
    /// Share of the line's units that were heard, 0–1.
    pub confidence: f32,
    pub heard_start_ms: Option<u32>,
    pub heard_end_ms: Option<u32>,
    pub heard_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verification {
    /// 0–1: overlap between the lyrics and what was heard.
    pub score: f32,
    /// The same without the lines that are not in this recording: how well the lines in
    /// [`Self::lines`] fit. `score` decides whether it is this song, `fit` how good the result is.
    /// Equal to `score` on `Reject`.
    pub fit: f32,
    /// Share of the lyrics, 0–1, that is not in this recording.
    pub cut: f32,
    pub verdict: Verdict,
    pub reason: Reason,
    /// heard = source × tempo + offset. With several pieces, the longest one's offset.
    pub offset_ms: i32,
    pub tempo: f32,
    pub pieces: Vec<TimingPiece>,
    /// Share of the lyrics that was heard, and share of what was heard that the lyrics explain.
    pub lyrics_coverage: f32,
    pub heard_coverage: f32,
    /// How well the best eight lines in a row match, 0–1. Unrelated songs share phrases,
    /// not passages.
    pub density: f32,
    pub matches: Vec<LineMatch>,
    /// `line_id` refers to `lines`.
    pub conflicts: Vec<LyricConflict>,
    /// Source lines cut from this recording (indices into `RawLyrics::lines`).
    pub dropped: Vec<usize>,
    /// Lines to align, in sung order, with rough times. On `Reject`, from recognition only.
    pub lines: Vec<Line>,
    /// For each of `lines`, what was heard there. Pass to [`crate::annotate::annotate`] so
    /// special readings are recognised.
    pub heard: Vec<Option<String>>,
}

/// Compares lyrics with recognition using the default thresholds.
/// `lang` may be `Unknown`; it is then guessed from the lyrics.
pub fn verify(raw: &RawLyrics, heard: &[HeardSegment], lang: Lang) -> Verification {
    verify_with(raw, heard, lang, &VerifyOptions::default())
}

/// Runs in bounded memory and time whatever it is given; see [`Reason::TooLarge`].
pub fn verify_with(
    raw: &RawLyrics,
    heard: &[HeardSegment],
    lang: Lang,
    opt: &VerifyOptions,
) -> Verification {
    let cancel = &opt.cancel;
    // Marked repeats may be written out, so somewhat more than a file may have.
    if raw.lines.iter().map(|l| l.text.chars().count()).sum::<usize>() > MAX_CHARS * 2 {
        return Verification::refused(raw, Reason::TooLarge, from_heard(heard, lang));
    }
    let lang = if lang == Lang::Unknown {
        raw.lang
            .filter(|&l| l != Lang::Unknown)
            .unwrap_or_else(|| detect_language(&raw.plain_text()).lang)
    } else {
        lang
    };
    let clean = filter_heard(heard);
    let (r, h, lex) = prepare(raw, &clean, lang, cancel);
    if r.len().saturating_mul(h.len()) > MAX_CELLS {
        return Verification::refused(raw, Reason::TooLarge, from_heard(&clean, lang));
    }
    let scoring = Scoring::new(&lex);
    let prior = vote_offsets(&r, &h, &lex, &scoring, cancel);
    let blocks =
        chain(&r, &h, &lex, &scoring, (!prior.offsets.is_empty()).then_some(&prior), cancel);
    let mut m = Match::new(raw, &r, &h, &lex, &blocks);
    let main = r.iter().filter(|u| u.main).count();

    // Repeats the source writes once ("repeat chorus") and sections in another order.
    let extra = find_repeats(&r, &h, &lex, &scoring, &blocks, &mut m, cancel);
    if cancel.hit() {
        return Verification::refused(raw, Reason::Cancelled, vec![]);
    }

    let matched = m.sim.iter().zip(&r).filter(|(s, u)| **s >= 0.5 && u.main).count();
    let heard_hits = m.heard_used.iter().filter(|x| **x).count();
    let lyrics_coverage = matched as f32 / main.max(1) as f32;
    let heard_coverage = heard_hits as f32 / h.len().max(1) as f32;
    let score = overlap(lyrics_coverage, heard_coverage);
    let density = m.peak();
    let kept = matched >= opt.min_matched.min(main * 2 / 3).max(4)
        && (score >= opt.accept
            || matched >= opt.min_matched * 2
                && (score >= opt.rescue && density >= opt.rescue_density
                    || m.evidence(h.len()) >= opt.part));

    let samples = m.samples(&r, &h);
    let tempo = timing::tempo(&samples);
    let pieces = timing::pieces(&samples, tempo);
    let offset_ms = pieces
        .iter()
        .max_by_key(|p| samples.iter().filter(|s| (p.from..p.to).contains(&s.line)).count())
        .map_or(0, |p| p.offset_ms);
    let mut v = Verification {
        score,
        fit: score,
        cut: 0.0,
        verdict: Verdict::Reject,
        reason: Reason::LowCoverage,
        offset_ms,
        tempo,
        pieces,
        lyrics_coverage,
        heard_coverage,
        density,
        matches: m.line_matches(&r, &h),
        conflicts: vec![],
        dropped: vec![],
        lines: vec![],
        heard: vec![],
    };

    let weak = lang == Lang::Nan && !raw.lines.is_empty();
    if !kept && !weak {
        v.reason = if raw.lines.is_empty() {
            Reason::NoLyrics
        } else if h.len() < 8 {
            Reason::NothingHeard
        } else {
            Reason::LowCoverage
        };
        v.lines = from_heard(&clean, lang);
        v.heard = vec![None; v.lines.len()];
        return v;
    }
    let mut plan =
        Planner { lex: &lex, raw, r: &r, h: &h, m: &m, v: &v, opt, segments: &clean, lang }
            .build(&extra, kept);
    if cancel.hit() {
        return Verification::refused(raw, Reason::Cancelled, vec![]);
    }
    v.dropped = std::mem::take(&mut plan.dropped);
    v.lines = plan.lines;
    v.heard = plan.heard;
    if !v.dropped.is_empty() {
        let (mut left, mut hit) = (0usize, 0usize);
        for (u, s) in r
            .iter()
            .zip(&m.sim)
            .filter(|(u, _)| u.main && v.dropped.binary_search(&u.line).is_err())
        {
            left += 1;
            hit += usize::from(*s >= 0.5 && u.main);
        }
        v.fit = overlap(hit as f32 / left.max(1) as f32, heard_coverage);
        v.cut = 1.0 - left as f32 / main.max(1) as f32;
    }
    let changed = v.dropped.len() > usize::from(plan.heading) || plan.inserted > 0;
    (v.verdict, v.reason) = if !kept {
        (Verdict::Patch, Reason::WeakRecognition)
    } else if v.pieces.len() > 1 {
        (Verdict::Patch, Reason::DifferentEdit)
    } else if changed || score < opt.accept {
        (Verdict::Patch, Reason::DifferentStructure)
    } else {
        (Verdict::Accept, Reason::Matched)
    };
    if kept && lang != Lang::Nan {
        v.conflicts = conflicts(raw, &r, &h, &m, &plan.line_ids, &v, opt.max_conflicts);
    }
    v
}

/// Harmonic mean: both sides must explain each other.
fn overlap(a: f32, b: f32) -> f32 {
    if a + b == 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
}

impl Verification {
    /// A short version, such as a TV size: a good part of the lyrics is missing.
    pub fn is_cut(&self) -> bool {
        self.cut >= 0.25
    }
    /// Not compared: like a rejection, with `lines` from recognition.
    fn refused(raw: &RawLyrics, reason: Reason, lines: Vec<Line>) -> Self {
        let matches = (0..raw.lines.len())
            .map(|line| LineMatch {
                line,
                confidence: 0.0,
                heard_start_ms: None,
                heard_end_ms: None,
                heard_text: None,
            })
            .collect();
        let heard = vec![None; lines.len()];
        Self {
            score: 0.0,
            fit: 0.0,
            cut: 0.0,
            verdict: Verdict::Reject,
            reason,
            offset_ms: 0,
            tempo: 1.0,
            pieces: vec![],
            lyrics_coverage: 0.0,
            heard_coverage: 0.0,
            density: 0.0,
            matches,
            conflicts: vec![],
            dropped: vec![],
            lines,
            heard,
        }
    }
}

/// Units of one line. They are stored line by line.
fn line_units(r: &[RawUnit], line: usize) -> std::ops::Range<usize> {
    r.partition_point(|u| u.line < line)..r.partition_point(|u| u.line <= line)
}

/// Unit-level result of the alignment.
struct Match {
    /// Per raw unit: similarity of the heard unit it was paired with.
    sim: Vec<f32>,
    pair: Vec<Option<usize>>,
    heard_used: Vec<bool>,
    /// Per raw line: (matched, total) units.
    lines: Vec<(f32, usize)>,
}

impl Match {
    fn new(
        raw: &RawLyrics,
        r: &[RawUnit],
        h: &[HeardUnit],
        lex: &Lexicon,
        blocks: &[Block],
    ) -> Self {
        let mut m = Self {
            sim: vec![0.0; r.len()],
            pair: vec![None; r.len()],
            heard_used: vec![false; h.len()],
            lines: vec![(0.0, 0); raw.lines.len()],
        };
        for &(i, j) in blocks.iter().flat_map(|b| &b.pairs) {
            let s = lex.sim(r[i].id, h[j].id);
            m.sim[i] = s;
            m.pair[i] = Some(j);
            m.heard_used[j] |= s >= 0.5;
        }
        for (u, s) in r.iter().zip(&m.sim) {
            m.lines[u.line].1 += 1;
            m.lines[u.line].0 += s;
        }
        m
    }
    fn peak(&self) -> f32 {
        let c: Vec<f32> = (0..self.lines.len())
            .filter(|&l| self.lines[l].1 > 0)
            .map(|l| self.confidence(l))
            .collect();
        let w = c.len().clamp(1, 8);
        c.windows(w).map(|x| x.iter().sum::<f32>() / w as f32).fold(0.0, f32::max)
    }
    /// 0–1 that what was heard is a part of this song, however small. Most of it has to belong to
    /// whole lines, and there have to be eight of them: other songs share words and a phrase, but
    /// not that. In tests/cuts.rs the right songs have at least 0.39 and the wrong ones at most
    /// 0.20.
    fn evidence(&self, heard: usize) -> f32 {
        let mut c: Vec<(f32, f32)> = (0..self.lines.len())
            .filter(|&l| self.lines[l].1 > 0)
            .map(|l| (self.confidence(l), self.lines[l].0))
            .collect();
        c.sort_by(|a, b| b.0.total_cmp(&a.0));
        let explained =
            c.iter().filter(|x| x.0 >= 0.4).map(|x| x.1).sum::<f32>() / heard.max(1) as f32;
        explained.min(1.0) * c.iter().take(8).map(|x| x.0).sum::<f32>() / 8.0
    }
    fn confidence(&self, line: usize) -> f32 {
        let (s, n) = self.lines[line];
        if n == 0 { 0.0 } else { s / n as f32 }
    }
    /// Heard index range of a line, from its matched units.
    fn heard_range(&self, r: &[RawUnit], line: usize) -> Option<(usize, usize)> {
        let mut it =
            line_units(r, line).filter(|&i| self.sim[i] >= 0.5).filter_map(|i| self.pair[i]);
        let a = it.next()?;
        Some((a, it.next_back().unwrap_or(a)))
    }
    fn samples(&self, r: &[RawUnit], h: &[HeardUnit]) -> Vec<Sample> {
        let mut out: Vec<Sample> = Vec::new();
        let mut i = 0;
        while i < r.len() {
            let line = r[i].line;
            let e = i + r[i..].iter().take_while(|u| u.line == line).count();
            let mut d: Vec<f32> = (i..e)
                .filter(|&k| self.sim[k] >= 0.7)
                .filter_map(|k| Some(h[self.pair[k]?].start_ms as f32 - r[k].time?))
                .collect();
            if d.len() >= 2 && r[i].main {
                d.sort_by(f32::total_cmp);
                if let Some(t) = r[i].time {
                    out.push(Sample {
                        line,
                        source: t,
                        delta: d[d.len() / 2],
                        weight: (d.len() as f32 / 4.0).clamp(0.5, 1.5),
                    });
                }
            }
            i = e;
        }
        out
    }
    fn line_matches(&self, r: &[RawUnit], h: &[HeardUnit]) -> Vec<LineMatch> {
        (0..self.lines.len())
            .map(|line| {
                let range = self.heard_range(r, line);
                LineMatch {
                    line,
                    confidence: self.confidence(line),
                    heard_start_ms: range.map(|x| h[x.0].start_ms),
                    heard_end_ms: range.map(|x| h[x.1].end_ms),
                    heard_text: range.map(|x| join(&h[x.0..=x.1])),
                }
            })
            .collect()
    }
}

fn join(h: &[HeardUnit]) -> String {
    let mut s = String::new();
    let mut prev: Option<&HeardUnit> = None;
    for u in h {
        // One kanji can carry several kana units with the same text.
        if let Some(p) = prev {
            if p.seg == u.seg && p.text == u.text && u.start_ms < p.end_ms.max(p.start_ms + 1) {
                continue;
            }
            let latin =
                |t: &str| t.chars().any(|c| crate::text::class(c) == crate::text::Class::Letter);
            if latin(&p.text) || latin(&u.text) {
                s.push(' ');
            }
        }
        s.push_str(&u.text);
        prev = Some(u);
    }
    s
}

/// A section sung again (or elsewhere) than where the source has it.
struct Extra {
    /// (raw line, first heard unit, last heard unit, share matched)
    lines: Vec<(usize, usize, usize, f32)>,
}

/// Heard stretches no block explains: `(first, last+1)`.
fn uncovered(h: usize, blocks: &[Block]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    for b in blocks {
        if let (Some(f), Some(l)) = (b.pairs.first(), b.pairs.last()) {
            if f.1 > at {
                out.push((at, f.1));
            }
            at = l.1 + 1;
        }
    }
    if at < h {
        out.push((at, h));
    }
    out
}

fn find_repeats(
    r: &[RawUnit],
    h: &[HeardUnit],
    lex: &Lexicon,
    sc: &Scoring,
    blocks: &[Block],
    m: &mut Match,
    cancel: &Cancel,
) -> Vec<Extra> {
    if blocks.is_empty() {
        return Vec::new();
    }
    let need = entry_cost(r.len(), h.len());
    let mut todo = uncovered(h.len(), blocks);
    let mut out = Vec::new();
    let mut rounds = 0;
    let mut cells = 0usize;
    while let Some((a, b)) = todo.pop() {
        rounds += 1;
        cells = cells.saturating_add((b - a) * r.len());
        if cancel.hit() || cells > MAX_CELLS * 3 {
            break;
        }
        if b - a < 6 || rounds > 40 {
            continue;
        }
        let Some(best) = chain(r, &h[a..b], lex, sc, None, cancel)
            .into_iter()
            .max_by(|x, y| x.score.total_cmp(&y.score))
        else {
            continue;
        };
        if best.score < need + 2.0 {
            continue;
        }
        let (Some(&f), Some(&l)) = (best.pairs.first(), best.pairs.last()) else { continue };
        let mut lines: Vec<(usize, usize, usize, f32)> = Vec::new();
        let mut hits: BTreeMap<usize, (usize, usize, f32)> = BTreeMap::new();
        for &(i, j) in &best.pairs {
            let s = lex.sim(r[i].id, h[a + j].id);
            if s >= 0.5 {
                m.heard_used[a + j] = true;
                let e = hits.entry(r[i].line).or_insert((a + j, a + j, 0.0));
                e.1 = a + j;
                e.2 += s;
            }
        }
        for (line, (x, y, s)) in hits {
            let share = s / m.lines[line].1.max(1) as f32;
            if share >= 0.4 {
                lines.push((line, x, y, share));
            }
        }
        if !lines.is_empty() {
            out.push(Extra { lines });
        }
        todo.push((a, a + f.1));
        todo.push((a + l.1 + 1, b));
    }
    out
}

struct Planner<'a> {
    lex: &'a Lexicon,
    raw: &'a RawLyrics,
    r: &'a [RawUnit],
    h: &'a [HeardUnit],
    m: &'a Match,
    v: &'a Verification,
    opt: &'a VerifyOptions,
    segments: &'a [HeardSegment],
    lang: Lang,
}

#[derive(Default)]
struct Plan {
    lines: Vec<Line>,
    heard: Vec<Option<String>>,
    /// Raw line → id of its (first) merged line.
    line_ids: HashMap<usize, String>,
    dropped: Vec<usize>,
    /// The first of `dropped` was only the name of the song.
    heading: bool,
    inserted: usize,
}

struct Placed {
    raw: Option<usize>,
    start: f32,
    end: f32,
    confidence: f32,
    heard: Option<String>,
    line: Option<Line>,
    repeat: bool,
}

impl Planner<'_> {
    /// Source time → recording time for a raw line.
    fn map(&self, line: usize, ms: u32) -> Option<f32> {
        let p = self
            .v
            .pieces
            .iter()
            .find(|p| (p.from..p.to).contains(&line))
            .or(self.v.pieces.last())?;
        Some(ms as f32 * self.v.tempo + p.offset_ms as f32)
    }

    fn units(&self, line: usize) -> f32 {
        self.m.lines[line].1.max(1) as f32
    }

    /// Start and end of a matched line, extended over units that were not heard.
    fn heard_time(&self, line: usize) -> Option<(f32, f32)> {
        let us: Vec<usize> = line_units(self.r, line).collect();
        let hit: Vec<(usize, usize)> = us
            .iter()
            .enumerate()
            .filter(|(_, i)| self.m.sim[**i] >= 0.5)
            .filter_map(|(k, i)| Some((k, self.m.pair[*i]?)))
            .collect();
        let mut hit = &hit[..];
        // A common word matched in the neighbouring line would stretch this one: drop edge
        // hits that sit apart from the rest.
        let apart = |a: &(usize, usize), b: &(usize, usize)| {
            self.h[b.1].start_ms.saturating_sub(self.h[a.1].end_ms) as f32
                > 700.0 + 450.0 * (b.0 - a.0 - 1) as f32
        };
        while hit.len() >= 3 && apart(&hit[0], &hit[1]) {
            hit = &hit[1..];
        }
        while hit.len() >= 3 && apart(&hit[hit.len() - 2], &hit[hit.len() - 1]) {
            hit = &hit[..hit.len() - 1];
        }
        let (f, l) = (hit.first()?, hit.last()?);
        // Unheard units at the start cannot reach back over the line before.
        let before =
            f.1.checked_sub(1)
                .filter(|&j| self.m.heard_used[j])
                .map_or(0.0, |j| self.h[j].end_ms as f32);
        let (s, e) = (self.h[f.1].start_ms as f32, self.h[l.1].end_ms as f32);
        let per =
            if l.0 > f.0 { ((e - s) / (l.0 - f.0 + 1) as f32).clamp(80.0, 700.0) } else { 280.0 };
        Some(((s - per * f.0 as f32).max(before.min(s)), e + per * (us.len() - 1 - l.0) as f32))
    }

    fn build(&self, extra: &[Extra], kept: bool) -> Plan {
        let mut plan = Plan::default();
        let n = self.raw.lines.len();
        let timed = !self.v.pieces.is_empty();
        let sure = |i: usize| {
            self.m.confidence(i) >= 0.34 || (self.m.confidence(i) >= 0.2 && self.units(i) >= 10.0)
        };
        let end_of_song = self.opt.duration_ms.map(|d| d as f32);
        let source = |i: usize| {
            self.raw.lines[i].start_ms.filter(|_| timed).and_then(|s| {
                Some((self.map(i, s)?, self.map(i, self.raw.lines[i].end_ms.unwrap_or(s + 2500))?))
            })
        };
        let ear: Vec<Option<(f32, f32)>> =
            (0..n).map(|i| if sure(i) { self.heard_time(i) } else { None }).collect();
        // Shouts are repeated, and recognition that loses a choir squeezes its words into the next
        // moment it understands. Between lines that are heard where the source has them, a section
        // that really moved does so as a whole. A single line, or lines that disagree with each
        // other, are mistakes.
        let mut astray = vec![false; n];
        let off: Vec<(usize, f32)> =
            (0..n).filter_map(|i| Some((i, ear[i]?.0 - source(i)?.0))).collect();
        let agree: Vec<usize> = (0..off.len()).filter(|&k| off[k].1.abs() < 1200.0).collect();
        for w in agree.windows(2) {
            let run = &off[w[0] + 1..w[1]];
            let (lo, hi) =
                run.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(x.1), a.1.max(x.1)));
            if run.len() == 1 || hi - lo > 1800.0 {
                for x in run {
                    astray[x.0] = true
                }
            }
        }
        // 1. Lines we can place.
        let mut spot: Vec<Option<(f32, f32)>> = (0..n)
            .map(|i| {
                let l = &self.raw.lines[i];
                let src = source(i)
                    // The recording ends earlier, so this line is somewhere else or not in it.
                    .filter(|s| !kept || end_of_song.is_none_or(|e| s.0 < e));
                let ear = ear[i].filter(|_| !astray[i]);
                match (src, ear) {
                    // Line-synced sources are usually better than recognition times, unless a
                    // clearly recognised line is far off.
                    (Some(s), Some(e))
                        if (s.0 - e.0).abs() < 1800.0 || self.m.confidence(i) < 0.6 =>
                    {
                        Some(s)
                    }
                    (_, Some(e)) => Some(e),
                    (s, None) if !kept => {
                        s.or(l.start_ms.map(|s| (s as f32, l.end_ms.unwrap_or(s + 2500) as f32)))
                    }
                    _ => None,
                }
            })
            .collect();
        let mut ears: Vec<Option<(String, f32)>> = vec![None; n];
        self.join_halves(&mut spot, &mut ears);
        self.pair_mangled(&mut spot, &mut ears);
        // 2. Runs of lines that were not heard: keep them if there is room for them.
        let last_heard = self.h.last().map_or(0.0, |u| u.end_ms as f32);
        let mut i = 0;
        // The name of the song above the lyrics, and nobody sings it.
        if kept
            && n > 1
            && spot[0].is_none()
            && self.raw.title.as_deref().is_some_and(|t| is_name(t, &self.raw.lines[0].text))
        {
            plan.heading = true;
            plan.dropped.push(0);
            i = 1
        }
        while i < n {
            if spot[i].is_some() {
                i += 1;
                continue;
            }
            let e = (i..n).find(|&k| spot[k].is_some()).unwrap_or(n);
            let prev = i.checked_sub(1).and_then(|p| spot[p]).map_or(0.0, |x| x.1);
            let next = spot.get(e).copied().flatten().map(|x| x.0).or(end_of_song);
            let units: f32 =
                (i..e).filter(|&k| !self.raw.lines[k].background).map(|k| self.units(k)).sum();
            // How long the run should take: by the source's clock, else ~3.5 units a second.
            let by_source = self.raw.lines[i]
                .start_ms
                .zip(
                    self.raw.lines.get(e).and_then(|l| l.start_ms).or(self.raw.lines[e - 1].end_ms),
                )
                .map(|(a, b)| b.saturating_sub(a) as f32 * self.v.tempo);
            let need = by_source.unwrap_or(units * 290.0).max(1.0);
            let room = next.map(|x| (x - prev).max(0.0));
            let heard_there = self
                .h
                .iter()
                .filter(|u| {
                    u.start_ms as f32 >= prev && next.is_none_or(|x| (u.start_ms as f32) < x)
                })
                .count() as f32;
            let sung = units >= 4.0;
            // Same offset before and after: nothing was cut here, whatever else went wrong.
            let piece = |l: usize| self.v.pieces.iter().position(|p| (p.from..p.to).contains(&l));
            // A last chorus of a few lines is too short for a piece of its own, but it is heard
            // where it is.
            let as_expected = || {
                let at = |k: usize| {
                    Some((self.heard_time(k)?.0, self.map(k, self.raw.lines[k].start_ms?)?))
                };
                (e..n.min(e + 4))
                    .filter(|&k| self.m.confidence(k) >= 0.5)
                    .find_map(at)
                    .is_none_or(|(heard, source)| (heard - source).abs() < 3000.0)
            };
            let continuous = timed
                && i > 0
                && e < n
                && self.raw.lines[i].start_ms.is_some()
                && piece(i - 1) == piece(e)
                && as_expected();
            // Unidentified sounds between the neighbours' own words: something was sung here,
            // even if the neighbours' estimated edges leave no room.
            let hits = |l: usize| {
                line_units(self.r, l)
                    .filter(|&k| self.m.sim[k] >= 0.5)
                    .filter_map(|k| self.m.pair[k])
            };
            let gap = i.checked_sub(1).and_then(|p| hits(p).max()).zip(if e < n {
                hits(e).min()
            } else {
                None
            });
            let garbled = gap.is_some_and(|(a, b)| {
                (a + 1..b).filter(|&j| !self.m.heard_used[j]).count() as f32 >= units * 0.4
            });
            // Nothing was heard before the first line or after the last one, and the lines do not
            // really fit there: the recording starts later or stops earlier than the song.
            let outside =
                (i == 0 || e == n) && i < e && e - i < n && heard_there < units * 0.2 && {
                    let early = i == 0
                        && timed
                        && self.raw.lines[0]
                            .start_ms
                            .and_then(|s| self.map(0, s))
                            .is_some_and(|s| s < -1500.0);
                    early || room.is_some_and(|r| r < need * 0.8)
                };
            let cut = kept
                && sung
                && !continuous
                && !garbled
                && (outside
                    || match room {
                        Some(room) => room < need * 0.4 && room < need - 2500.0,
                        // Unknown length: gone if the run would lie entirely after the last sound.
                        None => {
                            by_source.is_some()
                                && timed
                                && self.raw.lines[i]
                                    .start_ms
                                    .and_then(|s| self.map(i, s))
                                    .is_some_and(|s| s > last_heard + 8000.0)
                                && heard_there < units * 0.2
                        }
                    });
            if cut {
                plan.dropped.extend(i..e);
                i = e;
                continue;
            }
            let from_source = (i..e)
                .map(|k| {
                    let l = &self.raw.lines[k];
                    l.start_ms.filter(|_| timed).and_then(|s| {
                        Some((self.map(k, s)?, self.map(k, l.end_ms.unwrap_or(s + 2500))?))
                    })
                })
                .collect::<Vec<_>>();
            let fits = from_source.iter().all(|x| {
                x.is_some_and(|(a, _)| a >= prev - 1500.0 && next.is_none_or(|x| a <= x + 1500.0))
            });
            if fits {
                spot[i..e].copy_from_slice(&from_source);
            } else {
                // Spread over the free time in proportion to length.
                let room = room.unwrap_or(need).max(units * 80.0).min(need * 1.5);
                let start = next.map_or(prev, |x| (x - room).max(prev));
                let total: f32 = (i..e).map(|k| self.units(k)).sum();
                let mut at = start;
                for (k, s) in spot.iter_mut().enumerate().take(e).skip(i) {
                    let d = room * self.units(k) / total;
                    *s = Some((at, at + d * 0.95));
                    at += d;
                }
            }
            i = e;
        }
        let matches = &self.v.matches;
        let mut placed: Vec<Placed> = spot
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.map(|(a, b)| Placed {
                    raw: Some(i),
                    start: a,
                    end: b,
                    confidence: ears[i].as_ref().map_or(self.m.confidence(i), |e| e.1),
                    heard: ears[i].take().map(|e| e.0).or_else(|| matches[i].heard_text.clone()),
                    line: None,
                    repeat: false,
                })
            })
            .collect();
        // 3. Repeated sections.
        for x in extra.iter().flat_map(|e| &e.lines) {
            let (line, a, b, share) = *x;
            plan.inserted += 1;
            placed.push(Placed {
                raw: Some(line),
                start: self.h[a].start_ms as f32,
                end: self.h[b].end_ms as f32,
                confidence: share,
                heard: Some(join(&self.h[a..=b])),
                line: None,
                repeat: true,
            });
        }
        // 4. Singing the source does not have at all.
        if kept {
            for l in self.unexplained(&placed) {
                plan.inserted += 1;
                placed.push(Placed {
                    raw: None,
                    start: l.start_ms as f32,
                    end: l.end_ms as f32,
                    confidence: l.confidence * 0.6,
                    heard: None,
                    line: Some(l),
                    repeat: false,
                });
            }
        }
        // Source order for lines at the same moment (backing vocals follow their line).
        placed.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.raw.cmp(&b.raw)));
        for i in 1..placed.len() {
            let next = placed[i].start;
            let p = &mut placed[i - 1];
            let bg = |x: &Placed| x.raw.is_some_and(|r| self.raw.lines[r].background);
            if p.end > next && !bg(p) && next > p.start && !bg(&placed[i]) {
                placed[i - 1].end = next;
            }
        }
        for (k, p) in placed.into_iter().enumerate() {
            let id = format!("l{k}");
            let (s, e) = (p.start.max(0.0) as u32, p.end.max(p.start + 200.0).max(0.0) as u32);
            let line = match (p.raw, p.line) {
                (Some(r), _) => {
                    if !p.repeat {
                        plan.line_ids.insert(r, id.clone());
                    } else {
                        plan.line_ids.entry(r).or_insert_with(|| id.clone());
                    }
                    source_line(self.raw, r, id, s, e, self.v.tempo, p.confidence, p.repeat)
                }
                (None, Some(l)) => Line { id, confidence: p.confidence, ..l },
                (None, None) => continue,
            };
            plan.lines.push(line);
            plan.heard.push(p.heard);
        }
        plan
    }

    /// A line that is sung once but written twice, say at the end of two choruses, can be matched
    /// half here and half there. It belongs to the first of them.
    fn join_halves(&self, spot: &mut [Option<(f32, f32)>], ears: &mut [Option<(String, f32)>]) {
        let hits = |l: usize| {
            let u = line_units(self.r, l);
            u.clone()
                .filter(|&i| self.m.sim[i] >= 0.5)
                .filter_map(|i| Some((i - u.start, self.m.pair[i]?)))
                .collect::<Vec<_>>()
        };
        let mut last: Option<usize> = None;
        for b in 0..spot.len() {
            let Some(there) = spot[b] else { continue };
            if let Some(a) = last
                && let Some(here) = spot[a]
                && self.raw.lines[a].text == self.raw.lines[b].text
                && let (Some(x), Some(y)) = (hits(a).last(), hits(b).first())
                && x.0 <= y.0
                && x.1 < y.1
                && y.1 - x.1 <= y.0 - x.0 + 2
                && self.h[y.1].start_ms.saturating_sub(self.h[x.1].end_ms) < 1500
            {
                let (from, to) = (hits(a)[0].1, hits(b).last().map_or(y.1, |z| z.1));
                // The times that were heard; the source has the halves in two places.
                let ear = |l: usize| self.heard_time(l);
                spot[a] = Some((ear(a).map_or(here.0, |e| e.0), ear(b).map_or(there.1, |e| e.1)));
                ears[a] = Some((
                    join(&self.h[from..=to]),
                    (self.m.confidence(a) + self.m.confidence(b)).min(1.0),
                ));
                spot[b] = None;
                continue;
            }
            last = Some(b);
        }
    }

    /// Lines too garbled for the main alignment: between two placed lines, pair what is left
    /// on both sides, in order, if it resembles at all.
    fn pair_mangled(&self, spot: &mut [Option<(f32, f32)>], ears: &mut [Option<(String, f32)>]) {
        let segs: Vec<Vec<usize>> = (0..self.segments.len())
            .map(|s| (0..self.h.len()).filter(|&j| self.h[j].seg == s).collect::<Vec<_>>())
            .filter(|u| {
                !u.is_empty() && u.iter().filter(|&&j| self.m.heard_used[j]).count() * 4 <= u.len()
            })
            .collect();
        let mut i = 0;
        while i < spot.len() && !self.opt.cancel.hit() {
            if spot[i].is_some() {
                i += 1;
                continue;
            }
            let e = (i..spot.len()).find(|&k| spot[k].is_some()).unwrap_or(spot.len());
            let from = i.checked_sub(1).and_then(|p| spot[p]).map_or(0.0, |x| (x.0 + x.1) / 2.0);
            let to = spot.get(e).copied().flatten().map_or(f32::MAX, |x| x.0 + 300.0);
            let here: Vec<&Vec<usize>> = segs
                .iter()
                .filter(|u| {
                    self.h[u[0]].start_ms as f32 >= from
                        && (self.h[u[u.len() - 1]].end_ms as f32) <= to
                })
                .collect();
            let (rows, cols) = (e - i, here.len());
            if cols > 0 && rows * cols <= 2500 {
                // As many lines as sounds, between two sure neighbours: order says enough.
                let square = rows == cols && rows <= 2 && i > 0 && e < spot.len();
                let like: Vec<Vec<f32>> = (i..e)
                    .map(|l| {
                        here.iter()
                            .map(|u| {
                                if self.on_time(l, self.h[u[0]].start_ms) {
                                    self.resemblance(l, u).max(
                                        if square
                                            && u[0] == here[l - i][0]
                                            && self.lengths_fit(l, u)
                                        {
                                            0.24
                                        } else {
                                            0.0
                                        },
                                    )
                                } else {
                                    0.0
                                }
                            })
                            .collect()
                    })
                    .collect();
                let mut d = vec![vec![0f32; cols + 1]; rows + 1];
                for a in 1..=rows {
                    for b in 1..=cols {
                        d[a][b] =
                            d[a - 1][b].max(d[a][b - 1]).max(d[a - 1][b - 1] + like[a - 1][b - 1]);
                    }
                }
                let (mut a, mut b) = (rows, cols);
                while a > 0 && b > 0 {
                    let x = like[a - 1][b - 1];
                    if x > 0.0 && d[a][b] == d[a - 1][b - 1] + x {
                        let u = here[b - 1];
                        let (f, l) = (u[0], u[u.len() - 1]);
                        spot[i + a - 1] =
                            Some((self.h[f].start_ms as f32, self.h[l].end_ms as f32));
                        ears[i + a - 1] = Some((join(&self.h[f..=l]), x));
                        a -= 1;
                        b -= 1;
                    } else if d[a][b] == d[a - 1][b] {
                        a -= 1;
                    } else {
                        b -= 1;
                    }
                }
            }
            i = e;
        }
    }

    /// Whether the source's own clock allows the line to start there. Untimed: always.
    fn on_time(&self, line: usize, ms: u32) -> bool {
        self.raw.lines[line]
            .start_ms
            .and_then(|s| self.map(line, s))
            .is_none_or(|s| (s - ms as f32).abs() < 2000.0)
    }

    fn lengths_fit(&self, line: usize, heard: &[usize]) -> bool {
        let n = self.m.lines[line].1;
        n > 0 && heard.len() * 2 >= n && heard.len() <= n * 2
    }

    /// Share of units in common, in order; 0 when too small to mean anything.
    fn resemblance(&self, line: usize, heard: &[usize]) -> f32 {
        let us: Vec<usize> = self.r[line_units(self.r, line)].iter().map(|u| u.id).collect();
        let (n, m) = (us.len(), heard.len());
        if n < 3 || !self.lengths_fit(line, heard) {
            return 0.0;
        }
        let mut prev = vec![0f32; m + 1];
        for &u in &us {
            let mut row = vec![0f32; m + 1];
            for j in 1..=m {
                row[j] = prev[j]
                    .max(row[j - 1])
                    .max(prev[j - 1] + self.lex.sim(u, self.h[heard[j - 1]].id));
            }
            prev = row;
        }
        let s = prev[m] / n.max(m) as f32;
        if s >= 0.25 { s } else { 0.0 }
    }

    /// Lines for heard stretches that neither the lyrics nor their repeats explain.
    fn unexplained(&self, placed: &[Placed]) -> Vec<Line> {
        let used = &self.m.heard_used;
        let mut out = Vec::new();
        for (si, seg) in self.segments.iter().enumerate() {
            if self.opt.cancel.hit() {
                break;
            }
            let us: Vec<usize> = (0..self.h.len()).filter(|&j| self.h[j].seg == si).collect();
            // Longest runs without a single match.
            let mut run: Vec<usize> = Vec::new();
            let mut runs = Vec::new();
            for &j in &us {
                if used[j] {
                    runs.push(std::mem::take(&mut run));
                } else {
                    run.push(j);
                }
            }
            runs.push(run);
            for run in runs {
                let (Some(&a), Some(&b)) = (run.first(), run.last()) else { continue };
                let (s, e) = (self.h[a].start_ms, self.h[b].end_ms);
                let conf =
                    run.iter().map(|&j| self.h[j].confidence).sum::<f32>() / run.len() as f32;
                let mut ids: Vec<usize> = run.iter().map(|&j| self.h[j].id).collect();
                ids.sort_unstable();
                ids.dedup();
                // Any source line placed here explains the sound, however badly it was heard.
                let busy: f32 = placed
                    .iter()
                    .filter(|p| p.raw.is_some())
                    .map(|p| (p.end.min(e as f32) - p.start.max(s as f32)).max(0.0))
                    .sum();
                // A word is worth more than a syllable.
                let latin = run
                    .iter()
                    .filter(|&&j| {
                        self.h[j]
                            .text
                            .chars()
                            .any(|c| crate::text::class(c) == crate::text::Class::Letter)
                    })
                    .count();
                let worth = if latin * 2 > run.len() { 1.6 } else { 1.0 };
                if (run.len() as f32) * worth < 7.0
                    || (ids.len() as f32) * worth < 5.0
                    || e.saturating_sub(s) < 1500
                    || conf < 0.55
                    || busy > 0.35 * (e - s) as f32
                {
                    continue;
                }
                let text = join(&self.h[a..=b]);
                let part = HeardSegment {
                    start_ms: s,
                    end_ms: e,
                    tokens: run
                        .iter()
                        .map(|&j| crate::types::HeardToken {
                            text: self.h[j].text.clone(),
                            start_ms: self.h[j].start_ms,
                            end_ms: self.h[j].end_ms,
                            confidence: self.h[j].confidence,
                        })
                        .collect(),
                    text,
                    lang: seg.lang,
                };
                out.extend(from_heard(&[part], self.lang));
            }
        }
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn source_line(
    raw: &RawLyrics,
    i: usize,
    id: String,
    start: u32,
    end: u32,
    tempo: f32,
    confidence: f32,
    repeat: bool,
) -> Line {
    let l = &raw.lines[i];
    let chars: Vec<char> = l.text.chars().collect();
    let n = chars.len().max(1) as f32;
    // Char → time: source word timing when it has any (moved with the line), else spread evenly.
    let base = l.start_ms.unwrap_or(0) as f32;
    let spread = |c: usize| start as f32 + (end - start) as f32 * c as f32 / n;
    let mut times: Vec<(f32, f32)> = (0..chars.len()).map(|c| (spread(c), spread(c + 1))).collect();
    if !l.words.is_empty() {
        let src_len = l.end_ms.unwrap_or(0).saturating_sub(l.start_ms.unwrap_or(0)).max(1) as f32;
        let rate = if repeat { (end - start) as f32 / src_len } else { tempo };
        let mut c = 0;
        for w in &l.words {
            let k = w.text.chars().count();
            let (a, b) = ((w.start_ms as f32 - base) * rate, (w.end_ms as f32 - base) * rate);
            for x in 0..k {
                if let Some(t) = times.get_mut(c + x) {
                    *t = (
                        start as f32 + a + (b - a) * x as f32 / k as f32,
                        start as f32 + a + (b - a) * (x + 1) as f32 / k as f32,
                    );
                }
            }
            c += k;
        }
    }
    let mut spans = basic_tokens(&l.text);
    for r in &l.rubies {
        // A reading given by the source binds its characters into one token.
        spans.retain(|s| s.1 <= r.start || s.0 >= r.start + r.len);
        spans.push((r.start, (r.start + r.len).min(chars.len())));
    }
    spans.sort_unstable();
    let mut pos = 0;
    let mut word_ruby: HashMap<(usize, usize), &str> = HashMap::new();
    for w in &l.words {
        let k = w.text.trim_end().chars().count();
        if let Some(r) = &w.ruby {
            word_ruby.insert((pos, pos + k), r);
        }
        pos += w.text.chars().count();
    }
    let tokens: Vec<Token> = spans
        .iter()
        .map(|&(a, b)| {
            let body = (a..b).rev().find(|&k| !chars[k].is_whitespace()).unwrap_or(a);
            let ruby = l
                .rubies
                .iter()
                .find(|r| r.start == a && r.start + r.len == b)
                .map(|r| r.reading.clone())
                .or_else(|| word_ruby.get(&(a, body + 1)).map(|s| (*s).to_string()));
            Token {
                text: chars[a..b].iter().collect(),
                start_ms: times[a].0.max(0.0) as u32,
                end_ms: times[body].1.max(times[a].0).max(0.0) as u32,
                ruby,
                roman: None,
                confidence,
            }
        })
        .collect();
    let mut line_end = end;
    if !l.words.is_empty()
        && let Some(t) = tokens.last()
    {
        line_end = t.end_ms.max(start + 1);
    }
    Line {
        id,
        start_ms: start,
        end_ms: line_end,
        part: l.part.unwrap_or_default(),
        background: l.background,
        spoken: None,
        tokens,
        translations: l.translations.clone(),
        origin: if raw.origin == LyricOrigin::None { LyricOrigin::User } else { raw.origin },
        confidence,
    }
}

const FILLER: &[&str] = &[
    "啊", "呀", "哦", "喔", "噢", "嗯", "呢", "吧", "嗎", "吗", "的", "得", "了", "oh", "ah", "uh",
    "yeah", "hey", "the", "a", "and", "mm", "ooh", "la", "あ", "ね", "よ", "아", "오", "야",
];

/// Places where the singer clearly sings something else than the source says. Homophones
/// and script variants never get here because they compare as equal.
fn conflicts(
    raw: &RawLyrics,
    r: &[RawUnit],
    h: &[HeardUnit],
    m: &Match,
    ids: &HashMap<usize, String>,
    v: &Verification,
    max: usize,
) -> Vec<LyricConflict> {
    // How reliable recognition was where it could be checked.
    let (hit, seen) = m
        .pair
        .iter()
        .zip(&m.sim)
        .filter(|(p, _)| p.is_some())
        .fold((0f32, 0f32), |(a, b), (_, s)| (a + if *s >= 0.5 { 1.0 } else { 0.0 }, b + 1.0));
    let trust = hit / seen.max(1.0);
    let ok = |i: usize| m.sim[i] >= 0.7;
    // The same words heard correctly in another repeat settle the question.
    let mut confirmed: std::collections::HashSet<(&str, usize)> = std::collections::HashSet::new();
    for (i, u) in r.iter().enumerate() {
        if ok(i) {
            confirmed.insert((raw.lines[u.line].text.as_str(), u.start));
        }
    }
    let mut out: Vec<LyricConflict> = Vec::new();
    let mut i = 0;
    while i < r.len() {
        if m.sim[i] >= 0.5 {
            i += 1;
            continue;
        }
        let line = r[i].line;
        let e = (i..r.len()).find(|&k| m.sim[k] >= 0.5 || r[k].line != line).unwrap_or(r.len());
        let (s, t) = (i, e);
        i = e;
        if s == 0 || t >= r.len() || !ok(s - 1) || !ok(t) || m.confidence(line) < 0.6 {
            continue;
        }
        // Two clean neighbours on at least one side, one on the other.
        let wide = (s >= 2 && ok(s - 2)) as u8 + (t + 1 < r.len() && ok(t + 1)) as u8;
        let (Some(a), Some(b)) = (m.pair[s - 1], m.pair[t]) else { continue };
        if wide == 0 || b <= a + 1 || b - a - 1 > (t - s) * 2 + 3 {
            continue;
        }
        let hu = &h[a + 1..b];
        let l = &raw.lines[line];
        let source: String =
            l.text.chars().skip(r[s].start).take(r[t - 1].end - r[s].start).collect();
        let heard = join(hu);
        let filler = |x: &str| {
            let f = x.trim().to_lowercase();
            FILLER.contains(&f.as_str())
        };
        if filler(&source)
            || filler(&heard)
            || (s..t).any(|k| confirmed.contains(&(l.text.as_str(), r[k].start)))
        {
            continue;
        }
        let conf = hu.iter().map(|u| u.confidence).sum::<f32>() / hu.len() as f32;
        let size = ((t - s).min(hu.len()) as f32 / 2.0).min(1.0);
        let confidence = conf * m.confidence(line).max(0.6) * trust * (0.6 + 0.4 * size);
        let Some(id) = ids.get(&line) else { continue };
        if confidence < 0.45 || unit_count(&heard) == 0 {
            continue;
        }
        out.push(LyricConflict {
            id: format!("c{}", out.len()),
            line_id: id.clone(),
            start_ms: hu[0].start_ms,
            end_ms: hu[hu.len() - 1].end_ms,
            source_text: source,
            heard_text: heard,
            use_heard: false,
            confidence,
            resolved: false,
        });
    }
    let _ = v;
    out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    out.truncate(max);
    out.sort_by_key(|c| c.start_ms);
    for (i, c) in out.iter_mut().enumerate() {
        c.id = format!("c{i}");
    }
    out
}
