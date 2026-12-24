//! Turns raw model output into a chart: which note belongs to which word, how long words are held,
//! sections, preview and quality.

use kara_core::{Chart, ChartQuality, F0Track, Line, LyricOrigin, Note, Part, Section, SectionKind};
use std::collections::HashMap;

/// Sets `line`, `token` and `part` of each note. A note that spans several words is cut at the word
/// borders, so that every word shows its own bar. Where a word and its note start slightly apart, the cut
/// would leave a sliver of the note on the word next to it; such a sliver stays with its note.
pub fn map_notes(lines: &[Line], notes: Vec<Note>) -> Vec<Note> {
    const MIN_MS: u32 = 60;
    // Notes slightly outside a line belong to it; alignment and melody models disagree by that much.
    const REACH: u32 = 250;
    // Each piece with the note it comes from.
    let mut out: Vec<(usize, Note)> = Vec::with_capacity(notes.len());
    for (from, n) in notes.into_iter().enumerate() {
        let overlap = |a: u32, b: u32| n.end_ms.min(b).saturating_sub(n.start_ms.max(a));
        let best = lines.iter().enumerate().filter(|(_, l)| !l.background && !l.tokens.is_empty())
            .map(|(i, l)| (i, overlap(l.start_ms.saturating_sub(REACH), l.end_ms + REACH))).filter(|x| x.1 > 0).max_by_key(|x| x.1);
        let Some((li, _)) = best else { out.push((from, Note { line: None, token: None, ..n })); continue };
        let l = &lines[li];
        // Cut points: word starts that lie well inside the note.
        let mut cuts: Vec<u32> = vec![n.start_ms];
        for t in l.tokens.iter().skip(1) { if t.start_ms >= cuts[cuts.len() - 1] + MIN_MS && t.start_ms + MIN_MS <= n.end_ms { cuts.push(t.start_ms) } }
        cuts.push(n.end_ms);
        for w in cuts.windows(2) {
            let mid = w[0] + (w[1] - w[0]) / 2;
            // The last word that has started, or the first word for an early note.
            let ti = l.tokens.iter().rposition(|t| t.start_ms <= mid).unwrap_or(0);
            out.push((from, Note { start_ms: w[0], end_ms: w[1], part: l.part, line: Some(li as u32), token: Some(ti as u32), ..n.clone() }));
        }
    }
    join_slivers(&mut out);
    let mut out: Vec<Note> = out.into_iter().map(|p| p.1).collect();
    out.sort_by_key(|n| (n.start_ms, n.end_ms));
    out
}

/// Undoes cuts that left a piece too short to sing, unless it is the only note of its word.
fn join_slivers(pieces: &mut Vec<(usize, Note)>) {
    // As far as word and note starts usually lie apart.
    const SLIVER_MS: u32 = 100;
    let len = |n: &Note| n.end_ms - n.start_ms;
    let mut per_word: HashMap<_, u32> = HashMap::new();
    for (_, n) in pieces.iter() { *per_word.entry((n.line, n.token)).or_default() += 1 }
    let mut i = 0;
    while i < pieces.len() {
        let (from, n) = pieces[i].clone();
        let word = (n.line, n.token);
        let host = [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter(|j| pieces.get(*j).is_some_and(|p| p.0 == from)).max_by_key(|j| len(&pieces[*j].1));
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

/// Aligners mark where a word begins; the voice decides how long it lasts. Extends or shortens the
/// last word of each line, and words before a pause, to the end of the voiced stretch. Lines in `keep`
/// were timed by a person, who heard where the words end.
pub fn hold_words(lines: &mut [Line], f0: &F0Track, keep: &[String]) {
    if f0.hop_ms <= 0.0 { return }
    let voiced = |ms: u32| f0.cents.get((ms as f32 / f0.hop_ms) as usize).is_some_and(|c| *c > 0);
    let step = f0.hop_ms.max(1.0).round() as u32;
    let starts: Vec<u32> = lines.iter().map(|l| l.start_ms).collect();
    for (i, l) in lines.iter_mut().enumerate().filter(|(_, l)| !keep.contains(&l.id)) {
        let next_line = starts[i + 1..].iter().copied().find(|s| *s > l.start_ms).unwrap_or(u32::MAX);
        let n = l.tokens.len();
        for t in 0..n {
            let limit = if t + 1 < n { l.tokens[t + 1].start_ms } else { next_line };
            let tok = &mut l.tokens[t];
            let max = limit.min(tok.start_ms.saturating_add(8000));
            let min = tok.start_ms + 80.min(max.saturating_sub(tok.start_ms));
            // Follow the voice across gaps of up to 120 ms (consonants).
            let (mut at, mut last, mut heard) = (tok.start_ms, tok.start_ms, false);
            while at < max && at < last.saturating_add(if heard { 120 } else { 400 }) {
                if voiced(at) { last = at + step; heard = true }
                at += step;
            }
            if heard { tok.end_ms = last.clamp(min, max.max(min)) } else { tok.end_ms = tok.end_ms.min(max).max(min) }
            // Tiny gaps between words of a phrase would make the colouring flicker.
            if t + 1 < n && limit - tok.end_ms < 150 { tok.end_ms = limit }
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
/// People time words better than an aligner does, as long as they listened to the same recording. `source`
/// are lines with the source's word times, `aligned` the same lines from the aligner. If the two agree overall,
/// lines take the source's times, moved by the offset between them; lines that disagree stay as aligned.
pub fn prefer_source(source: &[Line], aligned: &mut [Line]) -> Option<SourceTiming> {
    const CLOSE: f32 = 250.0;
    let median = |mut v: Vec<f32>| { v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied() };
    let by_id: std::collections::HashMap<&str, &Line> = source.iter().map(|l| (l.id.as_str(), l)).collect();
    let pair = |l: &Line| by_id.get(l.id.as_str()).copied().filter(|s| s.tokens.len() == l.tokens.len() && s.end_ms > s.start_ms);
    // Words that the aligner is unsure of say nothing about the source.
    let diffs = |s: &Line, l: &Line| -> Vec<f32> { s.tokens.iter().zip(&l.tokens).filter(|(a, b)| b.confidence >= 0.3 && a.text.chars().any(char::is_alphanumeric)).map(|(a, b)| b.start_ms as f32 - a.start_ms as f32).collect() };
    let all: Vec<f32> = aligned.iter().filter_map(|l| Some(diffs(pair(l)?, l))).flatten().collect();
    if all.len() < 20 { return None }
    let offset = median(all.clone())?;
    let spread = median(all.iter().map(|d| (d - offset).abs()).collect())?;
    let near = all.iter().filter(|d| (*d - offset).abs() <= CLOSE).count() as f32 / all.len() as f32;
    if spread > 120.0 || near < 0.6 { return None }
    let mut out = SourceTiming { offset_ms: offset.round() as i32, spread_ms: spread.round() as u32, ..Default::default() };
    for l in aligned.iter_mut() {
        let Some(s) = pair(l) else { continue };
        let d = diffs(s, l);
        let differs = median(d.iter().map(|d| (d - offset).abs()).collect()).map(|m| m > CLOSE);
        // Two independent sources agree, or only one has an opinion.
        let sure = match differs { Some(true) => { out.differ.push(l.id.clone()); continue } Some(false) => 0.8, None => 0.4 };
        let at = |ms: u32| (ms as f32 + offset).max(0.0).round() as u32;
        for (t, s) in l.tokens.iter_mut().zip(&s.tokens) { (t.start_ms, t.end_ms, t.confidence) = (at(s.start_ms), at(s.end_ms), t.confidence.max(sure)) }
        (l.start_ms, l.end_ms, l.confidence) = (at(s.start_ms), at(s.end_ms), l.confidence.max(sure));
        out.lines.push(l.id.clone());
    }
    Some(out)
}

/// Number of parts in use, 1 for a solo song.
pub fn count_parts(lines: &[Line]) -> u8 {
    let has = |p| lines.iter().any(|l| l.part == p && !l.background);
    ([Part::A, Part::B, Part::C, Part::D].into_iter().filter(|p| has(*p)).count() as u8).max(1)
}

fn plain(l: &Line) -> String { l.tokens.iter().flat_map(|t| t.text.chars()).filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }

/// The chorus is the block of lines that returns with the same words; everything else follows from it.
pub fn sections(lines: &[Line], duration_ms: u32, highlight: Option<u32>) -> Vec<Section> {
    let sung: Vec<&Line> = lines.iter().filter(|l| !l.background && !l.tokens.is_empty() && l.end_ms > l.start_ms).collect();
    if sung.is_empty() { return vec![] }
    let mut ids: HashMap<String, usize> = HashMap::new();
    let text: Vec<String> = sung.iter().map(|l| plain(l)).collect();
    let kind: Vec<usize> = text.iter().map(|t| { let n = ids.len(); *ids.entry(t.clone()).or_insert(n) }).collect();
    let n = kind.len();

    // Longest runs of lines that occur more than once without overlap; score = extra text covered.
    let mut best: (usize, Vec<usize>, usize) = (0, vec![], 0);
    for len in (1..=(n / 2).min(16)).rev() {
        for i in 0..=n - len * 2 {
            let units: usize = text[i..i + len].iter().map(|t| t.chars().count()).sum();
            // One short exclamation is no chorus.
            if units < 8 { continue }
            let mut at = vec![i];
            let mut j = i + len;
            while j + len <= n { if kind[j..j + len] == kind[i..i + len] { at.push(j); j += len } else { j += 1 } }
            let span: u32 = sung[i + len - 1].end_ms - sung[i].start_ms;
            let score = units * at.len();
            if at.len() >= 2 && (6_000..=70_000).contains(&span) && score > best.0 { best = (score, at, len) }
        }
    }
    let mut label = vec![SectionKind::Verse; n];
    let mut group: Vec<usize> = Vec::with_capacity(n); // changes where a new section starts
    let (_, at, len) = &best;
    if !at.is_empty() { for s in at { label[*s..s + len].fill(SectionKind::Chorus) } }
    else if let Some(h) = highlight {
        // No repeated words: trust the audio.
        for (l, k) in sung.iter().zip(&mut label) { if l.start_ms + 1500 >= h && l.start_ms < h + 15_000 { *k = SectionKind::Chorus } }
    }
    let mut g = 0;
    for i in 0..n {
        if i > 0 && (label[i] != label[i - 1] || at.contains(&i) || sung[i].start_ms.saturating_sub(sung[i - 1].end_ms) > 6000) { g += 1 }
        group.push(g);
    }
    // Between the second and the last chorus, new words are a bridge.
    let blocks: Vec<(usize, usize)> = { let mut v = vec![]; let mut s = 0; for i in 1..=n { if i == n || group[i] != group[s] { v.push((s, i)); s = i } } v };
    let chorus: Vec<usize> = blocks.iter().enumerate().filter(|(_, b)| label[b.0] == SectionKind::Chorus).map(|(i, _)| i).collect();
    if chorus.len() >= 3 && let (Some(second), Some(last)) = (chorus.get(1), chorus.last()) { for b in &blocks[second + 1..*last] { if label[b.0] == SectionKind::Verse { label[b.0..b.1].fill(SectionKind::Bridge) } } }

    let mut out = vec![];
    let mut end = 0;
    for (a, b) in blocks {
        let (start, stop) = (sung[a].start_ms, sung[b - 1].end_ms);
        let gap = start.saturating_sub(end);
        if out.is_empty() { if gap >= 3000 { out.push(Section { kind: SectionKind::Intro, start_ms: 0, end_ms: start }) } }
        else if gap >= 8000 { out.push(Section { kind: SectionKind::Solo, start_ms: end, end_ms: start }) }
        else if let Some(p) = out.last_mut() { p.end_ms = start }
        out.push(Section { kind: label[a], start_ms: start.max(end), end_ms: stop.max(start).max(end) });
        end = stop.max(end);
    }
    if duration_ms > end + 3000 { out.push(Section { kind: SectionKind::Outro, start_ms: end, end_ms: duration_ms }) }
    out
}

/// Where a preview should start: the first chorus, then what the audio suggests.
pub fn preview(sections: &[Section], lines: &[Line], highlight: Option<u32>, duration_ms: u32) -> u32 {
    let chorus = sections.iter().find(|s| s.kind == SectionKind::Chorus).map(|s| s.start_ms);
    let p = chorus.or(highlight).or_else(|| lines.first().filter(|l| l.end_ms > 0).map(|l| l.start_ms)).unwrap_or(duration_ms / 4);
    p.saturating_sub(600).min(duration_ms.saturating_sub(10_000))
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
    pub conflicts: u32,
}

pub fn quality(chart: &Chart, origin: LyricOrigin, e: Evidence) -> ChartQuality {
    let mean = |v: &mut dyn Iterator<Item = (f32, f32)>| { let (s, w) = v.fold((0.0, 0.0), |(s, w), (x, k)| (s + x * k, w + k)); if w > 0.0 { (s / w).clamp(0.0, 1.0) } else { 0.0 } };
    let sung = || chart.lines.iter().filter(|l| !l.background);
    let empty = sung().next().is_none();
    let lyrics = if empty { 0.0 } else if e.trusted { 1.0 } else { e.match_score.unwrap_or(0.5) * if e.doubtful { 0.7 } else { 1.0 } };
    // Aligner confidence is a per-symbol probability; 0.6 on singing is already a good alignment.
    let timing = (mean(&mut sung().flat_map(|l| l.tokens.iter().filter(|t| t.text.chars().any(char::is_alphanumeric)).map(|t| (t.confidence, 1.0)))) / 0.6).min(1.0);
    let melody = mean(&mut chart.notes.iter().map(|n| (n.confidence, (n.end_ms - n.start_ms) as f32)));
    // Single words that the recogniser hears differently are normal; many point to other lyrics.
    let needs_review = empty || e.doubtful || e.conflicts as usize * 8 > chart.lines.len() || lyrics < 0.6 || timing < 0.5;
    ChartQuality { lyrics: round(lyrics), timing: round(timing), melody: round(melody), origin, needs_review, conflicts: e.conflicts }
}
fn round(v: f32) -> f32 { (v * 1000.0).round() / 1000.0 }

/// Whether the lyrics can follow the music: every line with words has a time.
pub fn is_timed(chart: &Chart) -> bool {
    let mut sung = chart.lines.iter().filter(|l| l.tokens.iter().any(|t| !t.text.trim().is_empty())).peekable();
    sung.peek().is_some() && sung.all(|l| l.end_ms > 0)
}

/// Repairs what players rely on: ordered lines and words, no overlap within a line, unique ids.
pub fn tidy(chart: &mut Chart, duration_ms: u32) {
    let mut seen = std::collections::HashSet::new();
    for (i, l) in chart.lines.iter_mut().enumerate() {
        if l.id.is_empty() || !seen.insert(l.id.clone()) { l.id = format!("l{i}-{}", crate::library::new_id()); seen.insert(l.id.clone()); }
        let mut at = 0;
        for t in &mut l.tokens { t.start_ms = t.start_ms.max(at).min(duration_ms); t.end_ms = t.end_ms.clamp(t.start_ms, duration_ms.max(t.start_ms)); at = t.start_ms }
        for k in 1..l.tokens.len() { let s = l.tokens[k].start_ms; let p = &mut l.tokens[k - 1]; p.end_ms = p.end_ms.min(s) }
        if let (Some(a), Some(b)) = (l.tokens.first(), l.tokens.iter().map(|t| t.end_ms).max()) { l.start_ms = a.start_ms; l.end_ms = b }
        l.end_ms = l.end_ms.max(l.start_ms);
    }
    let order: Vec<usize> = { let mut v: Vec<usize> = (0..chart.lines.len()).collect(); v.sort_by_key(|i| chart.lines[*i].start_ms); v };
    if order.windows(2).any(|w| w[0] > w[1]) {
        let mut new_pos = vec![0u32; order.len()];
        for (new, old) in order.iter().enumerate() { new_pos[*old] = new as u32 }
        for n in &mut chart.notes { n.line = n.line.and_then(|l| new_pos.get(l as usize).copied()) }
        let mut old: Vec<Option<Line>> = std::mem::take(&mut chart.lines).into_iter().map(Some).collect();
        chart.lines = order.iter().filter_map(|i| old[*i].take()).collect();
    }
    chart.notes.retain(|n| n.end_ms > n.start_ms && n.midi.is_finite() && (0.0..=127.0).contains(&n.midi));
    chart.beats_ms.dedup();
    chart.downbeats_ms.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::Token;
    pub(crate) fn line(id: &str, start: u32, words: &[&str], each: u32) -> Line {
        let tokens: Vec<Token> = words.iter().enumerate().map(|(i, w)| Token { text: w.to_string(), start_ms: start + i as u32 * each, end_ms: start + (i as u32 + 1) * each, ruby: None, roman: None, confidence: 0.8 }).collect();
        Line { id: id.into(), start_ms: start, end_ms: start + words.len() as u32 * each, part: Part::A, background: false, tokens, translations: Default::default(), origin: LyricOrigin::Lrclib, confidence: 1.0 }
    }
    fn note(a: u32, b: u32) -> Note { Note { start_ms: a, end_ms: b, midi: 60.0, part: Part::A, line: None, token: None, confidence: 0.9 } }

    #[test]
    fn notes_attach_to_words_and_split_at_borders() {
        let mut ls = vec![line("a", 1000, &["我", "爱", "你"], 500), line("b", 5000, &["好"], 800)];
        ls[1].part = Part::B;
        let n = map_notes(&ls, vec![note(1000, 1900), note(2040, 2700), note(4900, 5700), note(9000, 9500)]);
        let v: Vec<_> = n.iter().map(|n| (n.start_ms, n.end_ms, n.line, n.token)).collect();
        assert_eq!(v, [(1000, 1500, Some(0), Some(0)), (1500, 1900, Some(0), Some(1)), (2040, 2700, Some(0), Some(2)), (4900, 5700, Some(1), Some(0)), (9000, 9500, None, None)]);
        assert_eq!(n[3].part, Part::B);
    }
    #[test]
    fn a_word_that_starts_just_after_its_note_leaves_no_sliver() {
        let ls = [line("a", 1000, &["我", "爱", "你"], 500)];
        let cut = |v: Vec<Note>| map_notes(&ls, v).iter().map(|n| (n.start_ms, n.end_ms, n.token)).collect::<Vec<_>>();
        // The second word starts 80 ms after its note, the third 70 ms before that note ends.
        assert_eq!(cut(vec![note(1000, 1420), note(1420, 2070), note(2070, 2400)]), [(1000, 1420, Some(0)), (1420, 2070, Some(1)), (2070, 2400, Some(2))]);
        // The first word has no other note, so it keeps the short piece.
        assert_eq!(cut(vec![note(1420, 1950)]), [(1420, 1500, Some(0)), (1500, 1950, Some(1))]);
        // A longer piece is still cut off.
        assert_eq!(cut(vec![note(1000, 1380), note(1380, 1900)]), [(1000, 1380, Some(0)), (1380, 1500, Some(0)), (1500, 1900, Some(1))]);
    }
    #[test]
    fn words_last_as_long_as_the_voice() {
        let mut f0 = F0Track { hop_ms: 10.0, cents: vec![0; 1000], rms_db: vec![-60; 1000] };
        f0.cents[100..350].fill(6000);
        let mut ls = vec![line("a", 1000, &["我", "你"], 300), line("b", 6000, &["x"], 200)];
        ls[0].tokens[0].end_ms = 1050;
        hold_words(&mut ls, &f0, &[]);
        assert_eq!((ls[0].tokens[0].end_ms, ls[0].tokens[1].end_ms, ls[0].end_ms), (1300, 3500, 3500));
        assert_eq!(ls[1].tokens[0].end_ms, 6200, "unvoiced words keep their length");
    }
    #[test]
    fn chorus_from_repeated_lines() {
        let v = |s: &str| vec![s.to_string()];
        let words = [v("第一段的歌词在这里"), v("第一段的第二句话"), v("副歌重复的第一句"), v("副歌重复的第二句"), v("第二段不一样的词"), v("第二段又是新的词"), v("副歌重复的第一句"), v("副歌重复的第二句"), v("桥段只出现一次哦"), v("副歌重复的第一句"), v("副歌重复的第二句")];
        let ls: Vec<Line> = words.iter().enumerate().map(|(i, w)| line(&i.to_string(), 10_000 + i as u32 * 5000, &[w[0].as_str()], 4500)).collect();
        let s = sections(&ls, 80_000, None);
        use SectionKind::*;
        assert_eq!(s.iter().map(|s| s.kind).collect::<Vec<_>>(), [Intro, Verse, Chorus, Verse, Chorus, Bridge, Chorus, Outro]);
        assert!(s.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        assert_eq!(preview(&s, &ls, None, 80_000), 19_400);
    }
    #[test]
    fn sections_of_nothing() {
        assert!(sections(&[], 1000, None).is_empty());
        assert_eq!(preview(&[], &[], None, 100_000), 24_400);
        assert_eq!(sections(&[line("a", 0, &["x"], 100)], 500, None).len(), 1);
    }
    #[test]
    fn tidy_restores_order_and_note_links() {
        let mut c = Chart { version: 1, song_id: "s".into(), lines: vec![line("a", 5000, &["x"], 100), line("a", 1000, &["y", "z"], 100)], notes: vec![Note { line: Some(1), token: Some(0), ..note(1000, 1100) }, Note { end_ms: 5, ..note(5, 6) }], offset_ms: 0, beats_ms: vec![], downbeats_ms: vec![] };
        c.lines[1].tokens[1].start_ms = 900;
        tidy(&mut c, 10_000);
        crate::library::validate_chart(&c).unwrap();
        assert_eq!((c.lines[0].start_ms, c.notes[0].line, c.notes.len()), (1000, Some(0), 1));
    }
    #[test]
    fn source_times_win_where_both_agree() {
        // Eight lines; the aligner is 300 ms later with some jitter, and wrong about one line.
        let words = ["a", "b", "c", "d"];
        let source: Vec<Line> = (0..8).map(|i| line(&format!("l{i}"), 1000 + i * 4000, &words, 500)).collect();
        let moved = |by: &dyn Fn(usize, usize) -> i32| -> Vec<Line> { source.iter().enumerate().map(|(i, l)| { let mut l = l.clone(); for (k, t) in l.tokens.iter_mut().enumerate() { t.start_ms = (t.start_ms as i32 + by(i, k)) as u32; t.end_ms = t.start_ms + 100; t.confidence = 0.6 } l.start_ms = l.tokens[0].start_ms; l }).collect() };
        let jitter = |i: usize, k: usize| 300 + [0, 60, -40, 20][k] + i as i32;
        let mut a = moved(&|i, k| if i == 5 { 1500 } else { jitter(i, k) });
        // One line that the aligner could not hear.
        for t in &mut a[2].tokens { t.confidence = 0.1; t.start_ms = 0 }
        let r = prefer_source(&source, &mut a).unwrap();
        assert!(r.offset_ms.abs_diff(300) < 30 && r.spread_ms < 60 && r.differ == ["l5"] && r.lines.len() == 7, "{r:?}");
        assert!(a[1].tokens.windows(2).all(|w| w[1].start_ms - w[0].start_ms == 500), "even as in the source");
        assert_eq!(a[5].start_ms, 22_500);
        assert!(a[1].tokens[0].confidence == 0.8 && a[2].tokens[0].confidence == 0.4 && a[2].start_ms.abs_diff(9300) < 30);
        // Another recording: nothing changes.
        let mut a = moved(&|i, k| (i as i32 * 700 + k as i32 * 300) - 900);
        let before = a.clone();
        assert!(prefer_source(&source, &mut a).is_none() && a == before);
        // The end that a person heard is not stretched.
        let f0 = F0Track { hop_ms: 10.0, cents: vec![6000; 4000], rms_db: vec![-20; 4000] };
        let mut l = vec![line("x", 1000, &["a"], 300), line("y", 5000, &["a"], 300)];
        hold_words(&mut l, &f0, &["x".into()]);
        assert!(l[0].end_ms == 1300 && l[1].end_ms > 6000);
    }
    #[test]
    fn quality_flags_doubt() {
        let c = Chart { version: 1, song_id: "s".into(), lines: vec![line("a", 0, &["x"], 100)], notes: vec![note(0, 100)], offset_ms: 0, beats_ms: vec![], downbeats_ms: vec![] };
        let q = quality(&c, LyricOrigin::Lrclib, Evidence { match_score: Some(0.95), ..Default::default() });
        assert!(!q.needs_review && q.timing == 1.0 && q.melody == 0.9);
        assert!(quality(&c, LyricOrigin::Model, Evidence { doubtful: true, match_score: Some(0.9), ..Default::default() }).needs_review);
        assert!(quality(&Chart { lines: vec![], ..c }, LyricOrigin::None, Evidence::default()).needs_review);
    }
}
