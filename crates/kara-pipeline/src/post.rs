//! Turns raw model output into a chart: which note belongs to which word, how long words are held,
//! and quality.

use kara_core::{Chart, ChartQuality, F0Track, Line, LyricOrigin, Note, Part};
use std::collections::HashMap;

/// Sets `line`, `token` and `part` of each note. A note that spans several words is cut at the word
/// borders, so that every word shows its own bar. Where a word and its note start slightly apart,
/// the cut would leave a sliver of the note on the word next to it; such a sliver stays with its
/// note.
pub fn map_notes(lines: &[Line], notes: Vec<Note>) -> Vec<Note> {
    place(lines, notes, false)
}
/// The same for notes that already have the right part: they go to a line of that part or one that
/// everybody sings, if there is any.
pub fn map_voices(lines: &[Line], notes: Vec<Note>) -> Vec<Note> {
    let (mut out, mut parts) = (vec![], vec![]);
    for n in &notes {
        if !parts.contains(&n.part) {
            parts.push(n.part)
        }
    }
    for p in parts {
        out.extend(place(lines, notes.iter().filter(|n| n.part == p).cloned().collect(), true))
    }
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}
fn place(lines: &[Line], notes: Vec<Note>, voiced: bool) -> Vec<Note> {
    const MIN_MS: u32 = 60;
    // Notes slightly outside a line belong to it; alignment and melody models disagree by that
    // much.
    const REACH: u32 = 250;
    // Each piece with the note it comes from.
    let mut out: Vec<(usize, Note)> = Vec::with_capacity(notes.len());
    for (from, n) in notes.into_iter().enumerate() {
        let overlap = |a: u32, b: u32| n.end_ms.min(b).saturating_sub(n.start_ms.max(a));
        let near = || {
            lines
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.background && !l.tokens.is_empty())
                .map(|(i, l)| (i, overlap(l.start_ms.saturating_sub(REACH), l.end_ms + REACH)))
                .filter(|x| x.1 > 0)
        };
        let own = |p: Part| p == n.part || p == Part::All || n.part == Part::All;
        let best = near()
            .filter(|x| voiced && own(lines[x.0].part))
            .max_by_key(|x| x.1)
            .or_else(|| near().max_by_key(|x| x.1));
        let Some((li, _)) = best else {
            out.push((from, Note { line: None, token: None, ..n }));
            continue;
        };
        let l = &lines[li];
        // Two singers at once in one recording: nobody knows whose note it is, so it is shown but
        // not scored.
        let ms = |l: &Line| overlap(l.start_ms, l.end_ms);
        let unsure = !voiced
            && l.part != Part::All
            && lines.iter().any(|o| {
                !o.background
                    && o.part != l.part
                    && o.part != Part::All
                    && ms(o) * 5 >= ms(l) * 4
                    && ms(o) * 2 > n.end_ms - n.start_ms
            });
        let part = if voiced && l.part == Part::All { n.part } else { l.part };
        let confidence = if unsure { n.confidence.min(NOT_SCORED) } else { n.confidence };
        // Cut points: word starts that lie well inside the note.
        let mut cuts: Vec<u32> = vec![n.start_ms];
        for t in l.tokens.iter().skip(1) {
            if t.start_ms >= cuts[cuts.len() - 1] + MIN_MS && t.start_ms + MIN_MS <= n.end_ms {
                cuts.push(t.start_ms)
            }
        }
        cuts.push(n.end_ms);
        for w in cuts.windows(2) {
            let mid = w[0] + (w[1] - w[0]) / 2;
            // The last word that has started, or the first word for an early note.
            let ti = l.tokens.iter().rposition(|t| t.start_ms <= mid).unwrap_or(0);
            out.push((
                from,
                Note {
                    start_ms: w[0],
                    end_ms: w[1],
                    part,
                    line: Some(li as u32),
                    token: Some(ti as u32),
                    confidence,
                    ..n.clone()
                },
            ));
        }
    }
    join_slivers(&mut out);
    let mut out: Vec<Note> = out.into_iter().map(|p| p.1).collect();
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}

/// The scorer ignores notes below 0.1.
const NOT_SCORED: f32 = 0.05;

/// Marks the lines that are said or rapped instead of sung, and takes away notes on talking without
/// words. `talk` is where the voice model hears speech. That alone is not enough: a rap on a tune
/// has a pitch that can be sung, so the pitch has to move all the time as well. What is not clear
/// counts as sung.
pub fn mark_talk(chart: &mut Chart, f0: &F0Track, talk: &[(u32, u32)], again: bool, lone: bool) {
    if !(f0.hop_ms.is_finite() && f0.hop_ms > 0.0) {
        return;
    }
    let frames = |a: u32, b: u32| {
        ((a as f32 / f0.hop_ms) as usize..((b as f32 / f0.hop_ms) as usize).min(f0.cents.len()))
            .map(|i| ((i as f32 * f0.hop_ms) as u32, f0.cents[i]))
    };
    let said = |t: u32| {
        let i = talk.partition_point(|x| x.0 <= t);
        i > 0 && t < talk[i - 1].1
    };
    // Share of the voiced part, or of everything where the voice has no pitch.
    let share = |a: u32, b: u32| {
        let (mut all, mut hit, mut voiced, mut both) = (0u32, 0u32, 0u32, 0u32);
        for (t, c) in frames(a, b) {
            let s = u32::from(said(t));
            all += 1;
            hit += s;
            if c > 0 {
                voiced += 1;
                both += s
            }
        }
        if all == 0 {
            0.0
        } else if voiced as f32 * f0.hop_ms >= 100.0 {
            both as f32 / voiced as f32
        } else {
            hit as f32 / all as f32
        }
    };
    // Share of the notes that stay on a pitch for a tenth of a second at a time.
    let steady = |notes: &mut dyn Iterator<Item = &Note>| {
        let w = (100.0 / f0.hop_ms).round().max(2.0) as usize;
        let (mut flat, mut all) = (0.0f32, 0.0f32);
        for n in notes {
            let ms = (n.end_ms - n.start_ms) as f32;
            all += ms;
            let c: Vec<u16> =
                frames(n.start_ms, n.end_ms).map(|x| x.1).filter(|c| *c > 0).collect();
            if c.len() < w + 2 {
                continue;
            }
            let still = c
                .windows(w)
                .filter(|x| x.iter().max().unwrap() - x.iter().min().unwrap() < 60)
                .count();
            flat += ms * still as f32 / (c.len() + 1 - w) as f32;
        }
        if all > 0.0 { flat / all } else { 0.0 }
    };
    const SAID: f32 = 0.9;
    const STEADY: f32 = 0.3;
    let spoken: Vec<bool> = chart
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            !l.background
                && l.end_ms > l.start_ms
                && share(l.start_ms, l.end_ms) >= SAID
                && steady(&mut chart.notes.iter().filter(|n| n.line == Some(i as u32))) < STEADY
        })
        .collect();
    if lone {
        chart.notes.retain(|n| {
            n.line.is_some()
                || share(n.start_ms, n.end_ms) < SAID
                || steady(&mut std::iter::once(n)) >= STEADY
        })
    }
    // What a person chose in the editor stays.
    for (l, s) in chart.lines.iter_mut().zip(spoken) {
        if again || l.spoken.is_none() {
            l.spoken = Some(s)
        }
    }
}

/// Undoes cuts that left a piece too short to sing, unless it is the only note of its word.
fn join_slivers(pieces: &mut Vec<(usize, Note)>) {
    // As far as word and note starts usually lie apart.
    const SLIVER_MS: u32 = 100;
    let len = |n: &Note| n.end_ms - n.start_ms;
    let mut per_word: HashMap<_, u32> = HashMap::new();
    for (_, n) in pieces.iter() {
        *per_word.entry((n.line, n.token)).or_default() += 1
    }
    let mut i = 0;
    while i < pieces.len() {
        let (from, n) = pieces[i].clone();
        let word = (n.line, n.token);
        let host = [i.checked_sub(1), Some(i + 1)]
            .into_iter()
            .flatten()
            .filter(|j| pieces.get(*j).is_some_and(|p| p.0 == from))
            .max_by_key(|j| len(&pieces[*j].1));
        match host {
            Some(j) if len(&n) < SLIVER_MS && per_word[&word] > 1 => {
                let h = &mut pieces[j].1;
                h.start_ms = h.start_ms.min(n.start_ms);
                h.end_ms = h.end_ms.max(n.end_ms);
                per_word.entry(word).and_modify(|c| *c -= 1);
                pieces.remove(i);
                i = i.saturating_sub(1);
            }
            _ => i += 1,
        }
    }
}

/// Until when a word is held that is said to last from `start` to `end`: as long as the voice stays
/// about as loud as in the word itself. What gets softer than that is an echo or somebody else.
fn goes_on(f0: &F0Track, start: u32, end: u32, max: u32) -> u32 {
    const SOFTER_DB: i32 = 15;
    let at = |ms: u32| (ms as f32 / f0.hop_ms) as usize;
    let mut own: Vec<i8> = f0
        .rms_db
        .get(at(start)..at(end).min(f0.rms_db.len()))
        .map(<[i8]>::to_vec)
        .unwrap_or_default();
    own.sort_unstable();
    let Some(own) = own.get(own.len() / 2).map(|x| i32::from(*x)) else { return end };
    let step = f0.hop_ms.max(1.0).round() as u32;
    let (mut ms, mut last) = (end, end);
    while ms < max && ms < last.saturating_add(120) {
        let loud = f0.rms_db.get(at(ms)).is_some_and(|x| i32::from(*x) >= own - SOFTER_DB);
        if loud && f0.cents.get(at(ms)).is_some_and(|c| *c > 0) {
            last = ms + step
        }
        ms += step
    }
    last.min(max).max(end)
}

/// Aligners mark where a word begins; the voice decides how long it lasts. Extends or shortens the
/// last word of each line, and words before a pause, to the end of the voiced stretch. Lines in
/// `keep` were timed by a person, so their words are never shortened; but many sources give the
/// last word of a line some fixed length, however long it is held. Under a line of another singer
/// the voice tells nothing.
pub fn hold_words(lines: &mut [Line], f0: &F0Track, keep: &[String]) {
    if f0.hop_ms <= 0.0 {
        return;
    }
    let voiced = |ms: u32| f0.cents.get((ms as f32 / f0.hop_ms) as usize).is_some_and(|c| *c > 0);
    let step = f0.hop_ms.max(1.0).round() as u32;
    let spans: Vec<(u32, u32, Part)> =
        lines.iter().map(|l| (l.start_ms, l.end_ms, l.part)).collect();
    for (i, l) in lines.iter_mut().enumerate() {
        let kept = keep.contains(&l.id);
        if spans.iter().any(|s| s.2 != l.part && s.0.max(l.start_ms) + 200 < s.1.min(l.end_ms)) {
            continue;
        }
        let next_line =
            spans[i + 1..].iter().map(|s| s.0).find(|s| *s > l.start_ms).unwrap_or(u32::MAX);
        let n = l.tokens.len();
        for t in 0..n {
            let limit = if t + 1 < n { l.tokens[t + 1].start_ms } else { next_line };
            let tok = &mut l.tokens[t];
            let max = limit.min(tok.start_ms.saturating_add(8000));
            if kept {
                let end = goes_on(f0, tok.start_ms, tok.end_ms, max);
                if end > tok.end_ms + 300 {
                    tok.end_ms = if t + 1 < n && limit - end < 150 { limit } else { end }
                }
                continue;
            }
            let min = tok.start_ms + 80.min(max.saturating_sub(tok.start_ms));
            // Follow the voice across gaps of up to 120 ms (consonants).
            let (mut at, mut last, mut heard) = (tok.start_ms, tok.start_ms, false);
            while at < max && at < last.saturating_add(if heard { 120 } else { 400 }) {
                if voiced(at) {
                    last = at + step;
                    heard = true
                }
                at += step;
            }
            if heard {
                tok.end_ms = last.clamp(min, max.max(min))
            } else {
                tok.end_ms = tok.end_ms.min(max).max(min)
            }
            // Tiny gaps between words of a phrase would make the colouring flicker.
            if t + 1 < n && limit - tok.end_ms < 150 {
                tok.end_ms = limit
            }
        }
        l.end_ms = l.tokens.iter().map(|t| t.end_ms).max().unwrap_or(l.end_ms).max(l.start_ms);
    }
}

/// How the word times of a source compare with those of the aligner.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceTiming {
    /// Aligner minus source.
    pub offset_ms: i32,
    /// Median distance of a word once the offset is applied.
    pub spread_ms: u32,
    /// Lines that keep the source's times.
    pub lines: Vec<String>,
    /// Lines where the two disagree.
    pub differ: Vec<String>,
}
/// People time words better than an aligner does, as long as they listened to the same recording.
/// `source` are lines with the source's word times, `aligned` the same lines from the aligner. If
/// the two agree overall, lines take the source's times, moved by the offset between them; lines
/// that disagree stay as aligned. Some sources time a line as if it had no pause in the middle, so
/// that everything behind the pause comes too early, however well the start fits.
pub fn prefer_source(source: &[Line], aligned: &mut [Line]) -> Option<SourceTiming> {
    const CLOSE: f32 = 250.0;
    // One or two words in a row are as likely a slip of the aligner.
    const FAR: f32 = 400.0;
    const IN_A_ROW: usize = 3;
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied()
    };
    let by_id: std::collections::HashMap<&str, &Line> =
        source.iter().map(|l| (l.id.as_str(), l)).collect();
    let pair = |l: &Line| {
        by_id
            .get(l.id.as_str())
            .copied()
            .filter(|s| s.tokens.len() == l.tokens.len() && s.end_ms > s.start_ms)
    };
    // Words that the aligner is unsure of say nothing about the source.
    let diffs = |s: &Line, l: &Line| -> Vec<f32> {
        s.tokens
            .iter()
            .zip(&l.tokens)
            .filter(|(a, b)| b.confidence >= 0.3 && a.text.chars().any(char::is_alphanumeric))
            .map(|(a, b)| b.start_ms as f32 - a.start_ms as f32)
            .collect()
    };
    let all: Vec<f32> = aligned.iter().filter_map(|l| Some(diffs(pair(l)?, l))).flatten().collect();
    if all.len() < 20 {
        return None;
    }
    let offset = median(all.clone())?;
    let spread = median(all.iter().map(|d| (d - offset).abs()).collect())?;
    let near =
        all.iter().filter(|d| (*d - offset).abs() <= CLOSE).count() as f32 / all.len() as f32;
    if spread > 120.0 || near < 0.6 {
        return None;
    }
    let mut out = SourceTiming {
        offset_ms: offset.round() as i32,
        spread_ms: spread.round() as u32,
        ..Default::default()
    };
    for l in aligned.iter_mut() {
        let Some(s) = pair(l) else { continue };
        let d = diffs(s, l);
        let part = d
            .windows(IN_A_ROW)
            .any(|w| w.iter().all(|d| d - offset > FAR) || w.iter().all(|d| d - offset < -FAR));
        let differs =
            median(d.iter().map(|d| (d - offset).abs()).collect()).map(|m| part || m > CLOSE);
        // Two independent sources agree, or only one has an opinion.
        let sure = match differs {
            Some(true) => {
                out.differ.push(l.id.clone());
                continue;
            }
            Some(false) => 0.8,
            None => 0.4,
        };
        let at = |ms: u32| (ms as f32 + offset).max(0.0).round() as u32;
        for (t, s) in l.tokens.iter_mut().zip(&s.tokens) {
            (t.start_ms, t.end_ms, t.confidence) =
                (at(s.start_ms), at(s.end_ms), t.confidence.max(sure))
        }
        (l.start_ms, l.end_ms, l.confidence) =
            (at(s.start_ms), at(s.end_ms), l.confidence.max(sure));
        out.lines.push(l.id.clone());
    }
    Some(out)
}

/// Moves lines that the aligner lost, mostly choirs over the lead, to where the source has them.
/// The source is right about a line if it is right about the lines on both sides of it, whatever it
/// says about single words. At either end there is only one side, so there most of the nearest
/// lines have to agree, and the line has to follow soon. Returns the lines that were moved.
pub fn rescue(source: &[Line], aligned: &mut [Line]) -> Vec<String> {
    const CLOSE: f32 = 300.0;
    const SOON_MS: u32 = 15_000;
    let by_id: std::collections::HashMap<&str, &Line> =
        source.iter().filter(|l| l.end_ms > l.start_ms).map(|l| (l.id.as_str(), l)).collect();
    let sure = |l: &Line| {
        l.tokens.iter().map(|t| t.confidence).sum::<f32>() / l.tokens.len().max(1) as f32
    };
    let diffs: Vec<Option<f32>> = aligned
        .iter()
        .map(|l| by_id.get(l.id.as_str()).map(|s| l.start_ms as f32 - s.start_ms as f32))
        .collect();
    let mut known: Vec<f32> = diffs.iter().flatten().copied().collect();
    if known.len() < 8 {
        return vec![];
    }
    known.sort_by(f32::total_cmp);
    let offset = known[known.len() / 2];
    let good: Vec<bool> =
        diffs.iter().map(|d| d.is_some_and(|d| (d - offset).abs() <= CLOSE)).collect();
    if (good.iter().filter(|g| **g).count() as f32) < 0.6 * known.len() as f32 {
        return vec![];
    }
    let (Some(mut first), Some(mut last)) =
        (good.iter().position(|g| *g), good.iter().rposition(|g| *g))
    else {
        return vec![];
    };
    let start = |l: &Line| by_id.get(l.id.as_str()).map(|s| s.start_ms);
    let soon = |a: usize, b: usize| {
        start(&aligned[a]).zip(start(&aligned[b])).is_some_and(|(a, b)| b >= a && b - a <= SOON_MS)
    };
    let vouched = |near: &[bool]| near.len() == 4 && near.iter().filter(|g| **g).count() >= 3;
    if vouched(&good[last.saturating_sub(3)..=last]) {
        while last + 1 < aligned.len() && soon(last, last + 1) {
            last += 1
        }
    }
    if vouched(&good[first..(first + 4).min(good.len())]) {
        while first > 0 && soon(first - 1, first) {
            first -= 1
        }
    }
    let mut moved = vec![];
    for i in first..=last {
        let l = &mut aligned[i];
        let (Some(d), Some(s)) = (diffs[i], by_id.get(l.id.as_str())) else { continue };
        let n = l.tokens.len() as u32;
        // Sources give lines that they have no time for a few milliseconds.
        let long = s.end_ms - s.start_ms;
        if (d - offset).abs() <= 500.0 || sure(l) >= 0.6 || n == 0 || long < n * 60 {
            continue;
        }
        let at = |ms: u32| (ms as f32 + offset).max(0.0).round() as u32;
        let words = s.tokens.len() == l.tokens.len()
            && s.tokens.windows(2).all(|w| w[1].start_ms >= w[0].start_ms)
            && s.tokens.last().is_some_and(|t| t.start_ms > s.start_ms);
        // A line often "ends" where the next one starts, long after the last word.
        let each = (long / n).min(350);
        for (k, t) in l.tokens.iter_mut().enumerate() {
            let (a, b) = if words {
                (s.tokens[k].start_ms, s.tokens[k].end_ms.max(s.tokens[k].start_ms))
            } else {
                (s.start_ms + each * k as u32, s.start_ms + each * (k as u32 + 1))
            };
            (t.start_ms, t.end_ms, t.confidence) = (at(a), at(b), t.confidence.max(0.4));
        }
        (l.start_ms, l.end_ms, l.confidence) = (
            at(s.start_ms),
            l.tokens.iter().map(|t| t.end_ms).max().unwrap_or(0),
            l.confidence.max(0.4),
        );
        moved.push(l.id.clone());
    }
    moved
}

/// Where in time lyrics belong if the pattern of singing and rests alone has to tell: what to add
/// to their times. `db` is the level of the voice every 10 ms. Many songs share a pattern
/// somewhere, so this proves nothing about which song it is. For the right one, the best of all
/// places being the beginning can hardly be chance.
pub fn same_start(db: &[f32], lines: &[Line]) -> Option<i32> {
    const COARSE: usize = 10;
    let lines: Vec<&Line> = lines
        .iter()
        .filter(|l| l.end_ms > l.start_ms && l.tokens.iter().any(|t| !t.text.trim().is_empty()))
        .collect();
    if lines.len() < 8 || db.len() < 3000 {
        return None;
    }
    let mut sorted = db.to_vec();
    sorted.sort_by(f32::total_cmp);
    let loud = sorted[sorted.len() * 95 / 100];
    let voice: Vec<f32> = db.iter().map(|d| ((d - loud + 30.0) / 20.0).clamp(0.0, 1.0)).collect();
    let mut sung = vec![
        0.0f32;
        lines
            .iter()
            .map(|l| l.end_ms as usize / 10 + 1)
            .max()?
            .max(lines.last()?.start_ms as usize / 10 + 800)
    ];
    for (i, l) in lines.iter().enumerate() {
        // A line often "ends" where the next one starts, long after the last word.
        let chars = l.tokens.iter().map(|t| t.text.chars().count()).sum::<usize>() as u32;
        let next = lines.get(i + 1).map_or(u32::MAX, |n| n.start_ms.max(l.start_ms));
        let end = l.end_ms.max(l.start_ms + 500).min(l.start_ms + (chars * 300).max(1500)).min(next)
            as usize
            / 10;
        let last = sung.len();
        sung[(l.start_ms as usize / 10).min(last)..end.min(last)].fill(1.0);
    }
    let thin = |v: &[f32]| {
        v.chunks(COARSE).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect::<Vec<_>>()
    };
    // Correlation of the two where they overlap with `sung` moved by `by`.
    let fit = |voice: &[f32], sung: &[f32], by: i64| -> Option<f32> {
        let (a, b) = (by.max(0), (voice.len() as i64).min(by + sung.len() as i64));
        if (b - a) * 10 < voice.len().min(sung.len()) as i64 * 6 {
            return None;
        }
        let (v, s) = (&voice[a as usize..b as usize], &sung[(a - by) as usize..(b - by) as usize]);
        let n = v.len() as f32;
        let (mv, ms) = (v.iter().sum::<f32>() / n, s.iter().sum::<f32>() / n);
        let (mut vs, mut vv, mut ss) = (0.0, 0.0, 0.0);
        for (x, y) in v.iter().zip(s) {
            let (x, y) = (x - mv, y - ms);
            vs += x * y;
            vv += x * x;
            ss += y * y
        }
        // Without rests, or without sound, everything fits.
        (ss / n > 0.0225 && vv / n > 0.0025).then(|| vs / (vv * ss).sqrt())
    };
    let (v, s) = (thin(&voice), thin(&sung));
    let all: Vec<(i64, f32)> =
        (-(s.len() as i64)..v.len() as i64).filter_map(|by| Some((by, fit(&v, &s, by)?))).collect();
    let best = all.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let other = all.iter().filter(|x| (x.0 - best.0).abs() > 30).map(|x| x.1).fold(0.0, f32::max);
    if best.1 < 0.5 || best.1 - other < 0.08 || best.0.abs() > 15 {
        return None;
    }
    let fine = |by: &i64| fit(&voice, &sung, *by).unwrap_or(-1.0);
    (best.0 * 10 - 25..=best.0 * 10 + 25)
        .max_by(|a, b| fine(a).total_cmp(&fine(b)))
        .map(|by| by as i32 * 10)
}

/// One source leaves out lines that another one has. Takes those of `other` that fall where `lines`
/// has nothing and the recording has a voice. Both are in the time of the recording; `db` is as in
/// [`same_start`]. Returns how many were added.
pub fn fill_holes(db: &[f32], lines: &mut Vec<Line>, other: Vec<Line>) -> usize {
    /// In steps of 10 ms.
    const REST: usize = 150;
    let mut sorted = db.to_vec();
    sorted.sort_by(f32::total_cmp);
    let Some(loud) = sorted.get(sorted.len() * 95 / 100).copied() else { return 0 };
    let taken: Vec<(u32, u32)> = lines.iter().map(|l| (l.start_ms, l.end_ms)).collect();
    let had = lines.len();
    for mut l in other {
        if l.end_ms <= l.start_ms
            || !l.tokens.iter().any(|t| t.text.chars().any(char::is_alphanumeric))
        {
            continue;
        }
        let (from, long) = (l.start_ms, l.end_ms - l.start_ms);
        let voice: Vec<bool> = db
            .get(from as usize / 10..(l.end_ms as usize / 10).min(db.len()))
            .unwrap_or_default()
            .iter()
            .map(|d| *d > loud - 20.0)
            .collect();
        // A line often "ends" where the next one starts, long after the last word: it is over once
        // the voice rests.
        let (mut last, mut heard) = (0, 0);
        for (i, on) in voice.iter().enumerate() {
            if *on {
                if i - last > REST {
                    break;
                }
                (last, heard) = (i + 1, heard + 1)
            }
        }
        if heard < 30 || heard * 5 < last * 2 {
            continue;
        }
        let sung = (last as u32 * 10).min(long);
        l.end_ms = from + sung;
        if taken.iter().any(|t| l.start_ms + 200 < t.1 && t.0 + 200 < l.end_ms) {
            continue;
        }
        let at = |ms: u32| {
            from + (u64::from(ms.saturating_sub(from)) * u64::from(sung) / u64::from(long)) as u32
        };
        for t in &mut l.tokens {
            (t.start_ms, t.end_ms) = (at(t.start_ms), at(t.end_ms).min(l.end_ms))
        }
        l.id = format!("{}-{}", l.id, lines.len());
        lines.push(l);
    }
    lines.sort_by_key(|l| l.start_ms);
    lines.len() - had
}

/// Lines that overlap one of another singer, or of nobody knows whom, for most of their length.
pub fn overlapping(lines: &[Line]) -> Vec<String> {
    let main = |l: &&Line| !l.background && l.end_ms > l.start_ms;
    lines
        .iter()
        .filter(main)
        .filter(|l| {
            lines.iter().filter(main).any(|o| {
                o.id != l.id && {
                    let short = (l.end_ms - l.start_ms).min(o.end_ms - o.start_ms);
                    l.end_ms.min(o.end_ms).saturating_sub(l.start_ms.max(o.start_ms)) * 2 > short
                }
            })
        })
        .map(|l| l.id.clone())
        .collect()
}

/// Number of parts in use, 1 for a solo song. One singer and lines for everybody make a duet as
/// well.
pub fn count_parts(lines: &[Line]) -> u8 {
    let has = |p| lines.iter().any(|l| l.part == p && !l.background);
    let n = [Part::A, Part::B, Part::C, Part::D].into_iter().filter(|p| has(*p)).count() as u8;
    if n == 1 && has(Part::All) { 2 } else { n.max(1) }
}

/// What is known about how each part of the chart was made.
#[derive(Debug, Clone, Copy, Default)]
pub struct Evidence {
    /// Match with the recognised words, `None` when nothing was compared.
    pub match_score: Option<f32>,
    /// The user supplied the words.
    pub trusted: bool,
    /// Lyrics had to be taken from the model or contradict it.
    pub doubtful: bool,
    /// Nobody sings, so there is nothing to look after.
    pub wordless: bool,
    pub conflicts: u32,
}

pub fn quality(chart: &Chart, origin: LyricOrigin, e: Evidence) -> ChartQuality {
    let mean = |v: &mut dyn Iterator<Item = (f32, f32)>| {
        let (s, w) = v.fold((0.0, 0.0), |(s, w), (x, k)| (s + x * k, w + k));
        if w > 0.0 { (s / w).clamp(0.0, 1.0) } else { 0.0 }
    };
    let sung = || chart.lines.iter().filter(|l| !l.background);
    let empty = sung().next().is_none();
    let lyrics = if empty {
        0.0
    } else if e.trusted {
        1.0
    } else {
        e.match_score.unwrap_or(0.5) * if e.doubtful { 0.7 } else { 1.0 }
    };
    // Aligner confidence is a per-symbol probability; 0.6 on singing is already a good alignment.
    let timing = (mean(&mut sung().flat_map(|l| {
        l.tokens
            .iter()
            .filter(|t| t.text.chars().any(char::is_alphanumeric))
            .map(|t| (t.confidence, 1.0))
    })) / 0.6)
        .min(1.0);
    let melody =
        mean(&mut chart.notes.iter().map(|n| (n.confidence, (n.end_ms - n.start_ms) as f32)));
    // Single words that the recogniser hears differently are normal; many point to other lyrics.
    let needs_review = !(empty && e.wordless)
        && (empty
            || e.doubtful
            || e.conflicts as usize * 8 > chart.lines.len()
            || lyrics < 0.6
            || timing < 0.5);
    ChartQuality {
        lyrics: round(lyrics),
        timing: round(timing),
        melody: round(melody),
        origin,
        needs_review,
        conflicts: e.conflicts,
    }
}
fn round(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

/// Whether the lyrics can follow the music: every line with words has a time.
pub fn is_timed(chart: &Chart) -> bool {
    let mut sung = chart
        .lines
        .iter()
        .filter(|l| l.tokens.iter().any(|t| !t.text.trim().is_empty()))
        .peekable();
    sung.peek().is_some() && sung.all(|l| l.end_ms > 0)
}

/// Repairs what players rely on: ordered lines and words, no overlap within a line, unique ids.
pub fn tidy(chart: &mut Chart, duration_ms: u32) {
    let mut seen = std::collections::HashSet::new();
    for (i, l) in chart.lines.iter_mut().enumerate() {
        if l.id.is_empty() || !seen.insert(l.id.clone()) {
            l.id = format!("l{i}-{}", crate::library::new_id());
            seen.insert(l.id.clone());
        }
        let mut at = 0;
        for t in &mut l.tokens {
            t.start_ms = t.start_ms.max(at).min(duration_ms);
            t.end_ms = t.end_ms.clamp(t.start_ms, duration_ms.max(t.start_ms));
            at = t.start_ms
        }
        for k in 1..l.tokens.len() {
            let s = l.tokens[k].start_ms;
            let p = &mut l.tokens[k - 1];
            p.end_ms = p.end_ms.min(s)
        }
        if let (Some(a), Some(b)) = (l.tokens.first(), l.tokens.iter().map(|t| t.end_ms).max()) {
            l.start_ms = a.start_ms;
            l.end_ms = b
        }
        l.end_ms = l.end_ms.max(l.start_ms);
    }
    let order: Vec<usize> = {
        let mut v: Vec<usize> = (0..chart.lines.len()).collect();
        v.sort_by_key(|i| chart.lines[*i].start_ms);
        v
    };
    if order.windows(2).any(|w| w[0] > w[1]) {
        let mut new_pos = vec![0u32; order.len()];
        for (new, old) in order.iter().enumerate() {
            new_pos[*old] = new as u32
        }
        for n in &mut chart.notes {
            n.line = n.line.and_then(|l| new_pos.get(l as usize).copied())
        }
        let mut old: Vec<Option<Line>> =
            std::mem::take(&mut chart.lines).into_iter().map(Some).collect();
        chart.lines = order.iter().filter_map(|i| old[*i].take()).collect();
    }
    chart
        .notes
        .retain(|n| n.end_ms > n.start_ms && n.midi.is_finite() && (0.0..=127.0).contains(&n.midi));
    chart.beats_ms.dedup();
    chart.downbeats_ms.dedup();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kara_core::Token;
    pub(crate) fn line(id: &str, start: u32, words: &[&str], each: u32) -> Line {
        let tokens: Vec<Token> = words
            .iter()
            .enumerate()
            .map(|(i, w)| Token {
                text: w.to_string(),
                start_ms: start + i as u32 * each,
                end_ms: start + (i as u32 + 1) * each,
                ruby: None,
                roman: None,
                confidence: 0.8,
            })
            .collect();
        Line {
            id: id.into(),
            start_ms: start,
            end_ms: start + words.len() as u32 * each,
            part: Part::A,
            background: false,
            spoken: None,
            tokens,
            translations: Default::default(),
            origin: LyricOrigin::Lrclib,
            confidence: 1.0,
        }
    }
    fn note(a: u32, b: u32) -> Note {
        Note {
            start_ms: a,
            end_ms: b,
            midi: 60.0,
            part: Part::A,
            line: None,
            token: None,
            confidence: 0.9,
        }
    }

    #[test]
    fn talking_is_not_sung() {
        // Three lines of 2 s: talk, a rap on a tune, and singing. Then talk without words, and a
        // hummed tune.
        let lines = || {
            vec![
                line("said", 0, &["a", "b"], 1000),
                line("rap", 2000, &["c", "d"], 1000),
                line("sung", 4000, &["e", "f"], 1000),
            ]
        };
        let cents: Vec<u16> = (0..1000u32)
            .map(|i| {
                if i < 200 || (600..800).contains(&i) { 6000 + (i % 40) as u16 * 12 } else { 6000 }
            })
            .collect();
        let f0 = F0Track { hop_ms: 10.0, rms_db: vec![-20; cents.len()], cents };
        let talk = [(0, 4000), (6000, 8000)];
        let notes = || {
            vec![
                note(0, 900),
                note(1000, 1900),
                note(2000, 3000),
                note(3000, 3900),
                note(4000, 5900),
                note(6300, 7000),
                note(8300, 9500),
            ]
        };
        let mut c = Chart {
            version: 1,
            song_id: "s".into(),
            notes: map_notes(&lines(), notes()),
            lines: lines(),
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        };
        let kept = c.notes.len() - 1;
        mark_talk(&mut c, &f0, &talk, true, true);
        assert_eq!(
            c.lines.iter().map(|l| l.spoken).collect::<Vec<_>>(),
            [Some(true), Some(false), Some(false)]
        );
        assert_eq!(c.notes.len(), kept);
        assert!(
            c.notes.iter().all(|n| n.start_ms != 6300)
                && c.notes.iter().any(|n| n.start_ms == 8300)
        );
        // The notes of the line stay, so that it can be turned back into singing.
        assert!(
            c.notes.iter().any(|n| n.line == Some(0)) && c.sung_notes().all(|n| n.line != Some(0))
        );
        c.lines[0].spoken = Some(false);
        mark_talk(&mut c, &f0, &talk, false, true);
        assert_eq!(c.lines[0].spoken, Some(false));
        // Nobody talks here.
        mark_talk(&mut c, &f0, &[], true, true);
        assert!(c.lines.iter().all(|l| l.spoken == Some(false)));
    }

    #[test]
    fn notes_attach_to_words_and_split_at_borders() {
        let mut ls = vec![line("a", 1000, &["我", "爱", "你"], 500), line("b", 5000, &["好"], 800)];
        ls[1].part = Part::B;
        let n = map_notes(
            &ls,
            vec![note(1000, 1900), note(2040, 2700), note(4900, 5700), note(9000, 9500)],
        );
        let v: Vec<_> = n.iter().map(|n| (n.start_ms, n.end_ms, n.line, n.token)).collect();
        assert_eq!(
            v,
            [
                (1000, 1500, Some(0), Some(0)),
                (1500, 1900, Some(0), Some(1)),
                (2040, 2700, Some(0), Some(2)),
                (4900, 5700, Some(1), Some(0)),
                (9000, 9500, None, None)
            ]
        );
        assert_eq!(n[3].part, Part::B);
    }
    #[test]
    fn the_pattern_of_singing_tells_where_lyrics_start() {
        // Uneven rests, as in a song.
        let song = |seed: u32| {
            let (mut at, mut r) = (1200, seed);
            (0..30)
                .map(|i| {
                    r = r.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let l = line(&format!("l{i}"), at, &["a"; 6], 250 + r / 65_536 % 200);
                    at = l.end_ms
                        + if i % 4 == 3 {
                            2500 + r / 65_536 % 6000
                        } else {
                            150 + r / 65_536 % 500
                        };
                    l
                })
                .collect::<Vec<_>>()
        };
        // The voice of a recording that has the first 90 seconds, `by` later, with breaths and
        // holes in the words.
        let voice = |ls: &[Line], by: i32| {
            let mut db = vec![-70.0f32; 9000];
            for l in ls {
                for t in (l.start_ms..l.end_ms).step_by(10) {
                    let k = (t as i32 + by) / 10;
                    if (0..9000).contains(&k) && t / 90 % 5 != 0 {
                        db[k as usize] = -20.0
                    }
                }
            }
            db
        };
        for seed in 1..12 {
            let s = song(seed);
            for by in [0, -240, 610] {
                let got = same_start(&voice(&s, by), &s);
                assert!(got.is_some_and(|g| (g - by).abs() <= 60), "{seed} {by} {got:?}")
            }
            // From the middle of the song there is no telling whether it is that song at all.
            assert_eq!(same_start(&voice(&s, -40_000), &s), None);
        }
        let wrong =
            (1..40).filter(|n| same_start(&voice(&song(*n), 0), &song(n + 100)).is_some()).count();
        assert!(wrong <= 1, "{wrong} of 39 other songs");
        assert_eq!(same_start(&[-20.0; 9000], &song(1)), None);
    }
    #[test]
    fn lines_that_one_source_leaves_out_come_from_another() {
        let mut db = vec![-70.0f32; 3000];
        for (a, b) in [(100, 300), (1000, 1300), (2000, 2100)] {
            db[a..b].fill(-20.0)
        }
        let mut have = vec![line("a", 1000, &["x"; 4], 500)];
        // Sung again, sung where nothing is written, far too long, and written where nobody sings.
        let mut long = line("c", 20_000, &["x"; 2], 500);
        (long.end_ms, long.tokens[1].end_ms) = (29_000, 29_000);
        let more = vec![
            line("a", 1040, &["x"; 4], 500),
            line("b", 10_000, &["y"; 6], 500),
            long,
            line("d", 25_000, &["z"; 4], 500),
        ];
        assert_eq!(fill_holes(&db, &mut have, more), 2);
        assert_eq!(
            have.iter().map(|l| (l.start_ms, l.end_ms, l.tokens.len())).collect::<Vec<_>>(),
            [(1000, 3000, 4), (10_000, 13_000, 6), (20_000, 21_000, 2)]
        );
        assert!(
            have.iter()
                .all(|l| l.tokens.iter().all(|t| t.start_ms <= t.end_ms && t.end_ms <= l.end_ms))
        );
        assert_eq!(have.iter().map(|l| &l.id).collect::<std::collections::HashSet<_>>().len(), 3);
        assert_eq!(fill_holes(&[], &mut have, vec![line("e", 0, &["x"], 500)]), 0);
    }
    #[test]
    fn a_word_that_starts_just_after_its_note_leaves_no_sliver() {
        let ls = [line("a", 1000, &["我", "爱", "你"], 500)];
        let cut = |v: Vec<Note>| {
            map_notes(&ls, v).iter().map(|n| (n.start_ms, n.end_ms, n.token)).collect::<Vec<_>>()
        };
        // The second word starts 80 ms after its note, the third 70 ms before that note ends.
        assert_eq!(
            cut(vec![note(1000, 1420), note(1420, 2070), note(2070, 2400)]),
            [(1000, 1420, Some(0)), (1420, 2070, Some(1)), (2070, 2400, Some(2))]
        );
        // The first word has no other note, so it keeps the short piece.
        assert_eq!(cut(vec![note(1420, 1950)]), [(1420, 1500, Some(0)), (1500, 1950, Some(1))]);
        // A longer piece is still cut off.
        assert_eq!(
            cut(vec![note(1000, 1380), note(1380, 1900)]),
            [(1000, 1380, Some(0)), (1380, 1500, Some(0)), (1500, 1900, Some(1))]
        );
    }
    #[test]
    fn words_last_as_long_as_the_voice() {
        let mut f0 = F0Track { hop_ms: 10.0, cents: vec![0; 1000], rms_db: vec![-60; 1000] };
        f0.cents[100..350].fill(6000);
        let mut ls = vec![line("a", 1000, &["我", "你"], 300), line("b", 6000, &["x"], 200)];
        ls[0].tokens[0].end_ms = 1050;
        hold_words(&mut ls, &f0, &[]);
        assert_eq!(
            (ls[0].tokens[0].end_ms, ls[0].tokens[1].end_ms, ls[0].end_ms),
            (1300, 3500, 3500)
        );
        assert_eq!(ls[1].tokens[0].end_ms, 6200, "unvoiced words keep their length");
    }
    #[test]
    fn a_long_last_note_outlasts_the_time_of_the_source() {
        let mut f0 = F0Track { hop_ms: 10.0, cents: vec![0; 2000], rms_db: vec![-60; 2000] };
        let mut sing = |from: usize, to: usize, db: i8| {
            f0.cents[from..to].fill(6000);
            f0.rms_db[from..to].fill(db)
        };
        // Held for three seconds, then its echo; barely longer than the source says; and nothing
        // that is voiced.
        sing(100, 450, -20);
        sing(450, 550, -40);
        sing(800, 880, -20);
        let mut ls = vec![
            line("a", 1000, &["我", "你"], 250),
            line("b", 8000, &["我", "你"], 300),
            line("c", 12_000, &["x"], 300),
        ];
        let keep = ["a", "b", "c"].map(String::from);
        hold_words(&mut ls, &f0, &keep);
        let ends = |l: &Line| l.tokens.iter().map(|t| t.end_ms).collect::<Vec<_>>();
        assert_eq!(ends(&ls[0]), [1250, 4500]);
        assert_eq!(ls[0].end_ms, 4500);
        assert_eq!((ends(&ls[1]), ends(&ls[2])), (vec![8300, 8600], vec![12_300]));
        // Never into the next line.
        let mut ls = vec![line("a", 1000, &["我", "你"], 250), line("b", 3000, &["x"], 300)];
        hold_words(&mut ls, &f0, &keep);
        assert_eq!(ls[0].end_ms, 3000);
    }
    #[test]
    fn tidy_restores_order_and_note_links() {
        let mut c = Chart {
            version: 1,
            song_id: "s".into(),
            lines: vec![line("a", 5000, &["x"], 100), line("a", 1000, &["y", "z"], 100)],
            notes: vec![
                Note { line: Some(1), token: Some(0), ..note(1000, 1100) },
                Note { end_ms: 5, ..note(5, 6) },
            ],
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        };
        c.lines[1].tokens[1].start_ms = 900;
        tidy(&mut c, 10_000);
        crate::library::validate_chart(&c).unwrap();
        assert_eq!((c.lines[0].start_ms, c.notes[0].line, c.notes.len()), (1000, Some(0), 1));
    }
    #[test]
    fn lost_lines_go_where_the_source_has_them() {
        // The source times whole lines; the aligner is 200 ms early and lost lines 4, 5, 6 and 11.
        let source: Vec<Line> = (0..12)
            .map(|i| line(&format!("l{i}"), 1000 + i * 4000, &["a", "b", "c", "d"], 0))
            .map(|mut l| {
                l.end_ms = l.start_ms + 4000;
                for t in &mut l.tokens {
                    t.end_ms = t.start_ms
                }
                l
            })
            .collect();
        let make = |conf: f32| -> Vec<Line> {
            (0..12u32)
                .map(|i| {
                    let mut l = line(&format!("l{i}"), 800 + i * 4000, &["a", "b", "c", "d"], 500);
                    if [4, 5, 6, 11].contains(&i) {
                        l.start_ms += 3000;
                        for t in &mut l.tokens {
                            t.start_ms += 3000;
                            t.end_ms += 3000;
                            t.confidence = conf
                        }
                    }
                    l
                })
                .collect()
        };
        let mut a = make(0.3);
        let mut s = source.clone();
        s[5].end_ms = s[5].start_ms + 20;
        // The source has no real time for line 5.
        assert_eq!(rescue(&s, &mut a), ["l4", "l6", "l11"]);
        assert_eq!(
            (a[4].start_ms, a[4].tokens[1].start_ms, a[4].end_ms, a[5].start_ms, a[3].start_ms),
            (16_800, 17_150, 18_200, 23_800, 12_800)
        );
        assert_eq!(a[11].start_ms, 44_800);
        // Nothing vouches for a last line that comes much later, or after others that are wrong
        // too.
        let (mut a, mut s) = (make(0.3), source.clone());
        (s[11].start_ms, s[11].end_ms, a[11].start_ms) = (70_000, 74_000, 75_000);
        assert_eq!(rescue(&s, &mut a), ["l4", "l5", "l6"]);
        let mut a = make(0.3);
        for i in [8, 9] {
            a[i].start_ms += 2000
        }
        assert!(!rescue(&source, &mut a).contains(&"l11".to_string()));
        let mut a = make(0.8);
        assert!(rescue(&source, &mut a).is_empty(), "the aligner was sure");
        // Another recording.
        let mut a: Vec<Line> = make(0.3)
            .into_iter()
            .enumerate()
            .map(|(i, mut l)| {
                l.start_ms += i as u32 * 900;
                l
            })
            .collect();
        assert!(rescue(&source, &mut a).is_empty());
    }
    #[test]
    fn source_times_win_where_both_agree() {
        // Eight lines; the aligner is 300 ms later with some jitter, and wrong about one line.
        let words = ["a", "b", "c", "d"];
        let source: Vec<Line> =
            (0..8).map(|i| line(&format!("l{i}"), 1000 + i * 4000, &words, 500)).collect();
        let moved = |by: &dyn Fn(usize, usize) -> i32| -> Vec<Line> {
            source
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let mut l = l.clone();
                    for (k, t) in l.tokens.iter_mut().enumerate() {
                        t.start_ms = (t.start_ms as i32 + by(i, k)) as u32;
                        t.end_ms = t.start_ms + 100;
                        t.confidence = 0.6
                    }
                    l.start_ms = l.tokens[0].start_ms;
                    l
                })
                .collect()
        };
        let jitter = |i: usize, k: usize| 300 + [0, 60, -40, 20][k] + i as i32;
        let mut a = moved(&|i, k| if i == 5 { 1500 } else { jitter(i, k) });
        // One line that the aligner could not hear.
        for t in &mut a[2].tokens {
            t.confidence = 0.1;
            t.start_ms = 0
        }
        let r = prefer_source(&source, &mut a).unwrap();
        assert!(
            r.offset_ms.abs_diff(300) < 30
                && r.spread_ms < 60
                && r.differ == ["l5"]
                && r.lines.len() == 7,
            "{r:?}"
        );
        assert!(
            a[1].tokens.windows(2).all(|w| w[1].start_ms - w[0].start_ms == 500),
            "even as in the source"
        );
        assert_eq!(a[5].start_ms, 22_500);
        assert!(
            a[1].tokens[0].confidence == 0.8
                && a[2].tokens[0].confidence == 0.4
                && a[2].start_ms.abs_diff(9300) < 30
        );
        // Only the start of a longer line fits: the source left out a pause. A slip of two words is
        // no reason to doubt the source.
        let words = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let source: Vec<Line> =
            (0..8).map(|i| line(&format!("l{i}"), 1000 + i * 6000, &words, 500)).collect();
        let mut a = source.clone();
        for t in a.iter_mut().flat_map(|l| &mut l.tokens) {
            t.confidence = 0.9
        }
        for (i, from) in [(3, 5), (6, 6)] {
            for t in &mut a[i].tokens[from..] {
                (t.start_ms, t.end_ms) = (t.start_ms + 1100, t.end_ms + 1100)
            }
        }
        let r = prefer_source(&source, &mut a).unwrap();
        assert_eq!(r.differ, ["l3"]);
        let at = |l: &Line| l.tokens.iter().map(|t| t.start_ms - l.start_ms).collect::<Vec<_>>();
        assert_eq!(at(&a[3]), [0, 500, 1000, 1500, 2000, 3600, 4100, 4600]);
        assert_eq!(at(&a[6]), at(&source[6]));
    }
    #[test]
    fn source_times_of_another_recording_are_not_used() {
        let source: Vec<Line> = (0..8)
            .map(|i| line(&format!("l{i}"), 1000 + i * 4000, &["a", "b", "c", "d"], 500))
            .collect();
        let moved = |by: &dyn Fn(usize, usize) -> i32| -> Vec<Line> {
            let mut lines = source.clone();
            for (i, l) in lines.iter_mut().enumerate() {
                for (k, t) in l.tokens.iter_mut().enumerate() {
                    t.start_ms = (t.start_ms as i32 + by(i, k)) as u32;
                    t.confidence = 0.6
                }
            }
            lines
        };
        let mut a = moved(&|i, k| (i as i32 * 700 + k as i32 * 300) - 900);
        let before = a.clone();
        assert!(prefer_source(&source, &mut a).is_none() && a == before);
    }
    #[test]
    fn quality_flags_doubt() {
        let c = Chart {
            version: 1,
            song_id: "s".into(),
            lines: vec![line("a", 0, &["x"], 100)],
            notes: vec![note(0, 100)],
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        };
        let q = quality(
            &c,
            LyricOrigin::Lrclib,
            Evidence { match_score: Some(0.95), ..Default::default() },
        );
        assert!(!q.needs_review && q.timing == 1.0 && q.melody == 0.9);
        assert!(
            quality(
                &c,
                LyricOrigin::Model,
                Evidence { doubtful: true, match_score: Some(0.9), ..Default::default() }
            )
            .needs_review
        );
        let none = Chart { lines: vec![], ..c };
        assert!(quality(&none, LyricOrigin::None, Evidence::default()).needs_review);
        assert!(
            !quality(&none, LyricOrigin::None, Evidence { wordless: true, ..Default::default() })
                .needs_review
        );
    }
}
