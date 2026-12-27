use crate::formats::limits::{MAX_META, MAX_NOTE_CHARS, cut};
use kara_core::{Chart, Lang, Line, LyricOrigin, Note, Part, SectionKind, Token};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What we know about the song when looking for lyrics.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongQuery {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u32>,
    pub lang: Option<Lang>,
    /// Other names of the song: translated title, reading, romanised title.
    pub title_aliases: Vec<String>,
    pub artist_aliases: Vec<String>,
    /// `title` is what somebody typed as a keyword: it goes to the sources as it is, and nothing
    /// else does.
    pub exact: bool,
}

impl SongQuery {
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        let artist = artist.into();
        Self {
            title: title.into(),
            artist: (!artist.trim().is_empty()).then_some(artist),
            ..Self::default()
        }
    }
    pub fn duration(mut self, ms: u32) -> Self {
        self.duration_ms = Some(ms);
        self
    }
    /// Builds a query from an online video title such as `【MV】歌手 - 歌名 (Official Video)`; `uploader`
    /// is only a fallback for the artist.
    pub fn from_video_title(title: &str, uploader: Option<&str>) -> Self {
        crate::rank::query_from_video_title(title, uploader)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncLevel {
    #[default]
    None,
    Line,
    Word,
}

/// A piece of text with its own timing. Concatenating `text` over a line gives the
/// line's text; spaces belong to the end of the preceding word.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RawWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruby: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roman: Option<String>,
}

/// A reading written in the source next to the text, e.g. `運命(さだめ)`. Offsets count chars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RubySpan {
    pub start: usize,
    pub len: usize,
    pub reading: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RawLine {
    pub text: String,
    pub start_ms: Option<u32>,
    pub end_ms: Option<u32>,
    /// Empty unless the source has word or syllable timing.
    pub words: Vec<RawWord>,
    /// Language tag → translation, e.g. `zh-Hant`. `und` when the source does not say.
    pub translations: BTreeMap<String, String>,
    pub roman: Option<String>,
    pub rubies: Vec<RubySpan>,
    /// Singer label exactly as written in the source.
    pub singer: Option<String>,
    pub part: Option<Part>,
    pub background: bool,
}

impl RawLine {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }
    pub fn timed(text: impl Into<String>, start_ms: u32, end_ms: Option<u32>) -> Self {
        Self { text: text.into(), start_ms: Some(start_ms), end_ms, ..Self::default() }
    }
    pub(crate) fn from_words(words: Vec<RawWord>) -> Self {
        Self {
            text: words.iter().map(|w| w.text.as_str()).collect(),
            start_ms: words.first().map(|w| w.start_ms),
            end_ms: words.iter().map(|w| w.end_ms).max(),
            words,
            ..Self::default()
        }
    }
    /// Removes leading/trailing whitespace from the text and the words together.
    pub(crate) fn trim(&mut self) {
        while self.words.first().is_some_and(|w| w.text.trim().is_empty()) {
            self.words.remove(0);
        }
        while self.words.last().is_some_and(|w| w.text.trim().is_empty()) {
            self.words.pop();
        }
        if let Some(w) = self.words.first_mut() {
            w.text = w.text.trim_start().to_string();
        }
        if let Some(w) = self.words.last_mut() {
            w.text = w.text.trim_end().to_string();
        }
        if self.words.is_empty() {
            let lead = self.text.chars().take_while(|c| c.is_whitespace()).count();
            for r in &mut self.rubies {
                r.start = r.start.saturating_sub(lead);
            }
            self.text = self.text.trim().to_string();
        } else {
            self.text = self.words.iter().map(|w| w.text.as_str()).collect();
        }
    }
}

/// A section marker found in the lyrics; it starts at `lines[line]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawSection {
    pub kind: SectionKind,
    pub label: String,
    pub line: usize,
}

/// Lyrics as they come from a provider or file, before verification.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RawLyrics {
    pub origin: LyricOrigin,
    pub external_id: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u32>,
    pub lang: Option<Lang>,
    pub sync: SyncLevel,
    /// The source says this recording has no vocals.
    pub instrumental: bool,
    pub lines: Vec<RawLine>,
    pub sections: Vec<RawSection>,
    /// UltraStar only: `Note::line` / `Note::token` index `lines` / `words`.
    pub notes: Vec<Note>,
    pub bpm: Option<f32>,
    /// Everything that is not sung: credits, ids, translators, remarks.
    pub metadata: BTreeMap<String, Vec<String>>,
}

impl RawLyrics {
    /// Text of the sung lines, one per row.
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&l.text);
            s.push('\n');
        }
        s
    }
    pub fn meta(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let mut v = value.into();
        v.truncate(cut(&v, MAX_NOTE_CHARS).len());
        if !v.trim().is_empty() {
            let e = self.metadata.entry(key.into()).or_default();
            if e.len() < MAX_META && !e.contains(&v) {
                e.push(v);
            }
        }
    }
    pub(crate) fn update_sync(&mut self) {
        let timed = self.lines.iter().filter(|l| l.start_ms.is_some()).count();
        let words = self.lines.iter().filter(|l| l.words.len() > 1).count();
        self.sync = if self.lines.is_empty() || timed * 2 < self.lines.len() {
            SyncLevel::None
        } else if words * 3 >= self.lines.len() {
            SyncLevel::Word
        } else {
            SyncLevel::Line
        };
    }
    /// Fills missing line ends from the following line.
    pub(crate) fn fill_ends(&mut self) {
        let starts: Vec<Option<u32>> = self.lines.iter().map(|l| l.start_ms).collect();
        for i in 0..self.lines.len() {
            let Some(s) = starts[i] else { continue };
            if self.lines[i].end_ms.is_none() {
                let units = crate::text::unit_count(&self.lines[i].text).max(1) as u32;
                let natural = s.saturating_add((units * 450).clamp(1500, 12_000));
                let next = starts[i + 1..].iter().flatten().copied().find(|&n| n > s);
                self.lines[i].end_ms =
                    Some(next.map_or(natural, |n| n.min(natural.max(s.saturating_add(1)))));
            }
        }
    }

    /// Chart → document for the writers in [`crate::formats`].
    pub fn from_chart(chart: &Chart) -> Self {
        let shift = |ms: u32| (i64::from(ms) + i64::from(chart.offset_ms)).max(0) as u32;
        let lines = chart
            .lines
            .iter()
            .map(|l| RawLine {
                text: l.tokens.iter().map(|t| t.text.as_str()).collect(),
                start_ms: Some(shift(l.start_ms)),
                end_ms: Some(shift(l.end_ms)),
                words: l
                    .tokens
                    .iter()
                    .map(|t| RawWord {
                        text: t.text.clone(),
                        start_ms: shift(t.start_ms),
                        end_ms: shift(t.end_ms),
                        ruby: t.ruby.clone(),
                        roman: t.roman.clone(),
                    })
                    .collect(),
                translations: l.translations.clone(),
                part: Some(l.part),
                background: l.background,
                ..RawLine::default()
            })
            .collect();
        let notes = chart
            .notes
            .iter()
            .map(|n| Note { start_ms: shift(n.start_ms), end_ms: shift(n.end_ms), ..n.clone() })
            .collect();
        Self { lines, notes, sync: SyncLevel::Word, ..Self::default() }
    }

    /// Document → chart lines without verification, keeping source timing. For files the
    /// user trusts (UltraStar, hand-made TTML) and for tests.
    pub fn to_lines(&self) -> Vec<Line> {
        self.lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let start = l.start_ms.unwrap_or(0);
                let end = l.end_ms.unwrap_or(start).max(start);
                let words = if l.words.is_empty() {
                    vec![RawWord {
                        text: l.text.clone(),
                        start_ms: start,
                        end_ms: end,
                        ..RawWord::default()
                    }]
                } else {
                    l.words.clone()
                };
                Line {
                    id: format!("l{i}"),
                    start_ms: start,
                    end_ms: end,
                    part: l.part.unwrap_or_default(),
                    background: l.background,
                    spoken: None,
                    tokens: words
                        .into_iter()
                        .map(|w| Token {
                            text: w.text,
                            start_ms: w.start_ms,
                            end_ms: w.end_ms,
                            ruby: w.ruby,
                            roman: w.roman,
                            confidence: 1.0,
                        })
                        .collect(),
                    translations: l.translations.clone(),
                    origin: self.origin,
                    confidence: 1.0,
                }
            })
            .collect()
    }
}

/// One recognised token from the speech model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HeardToken {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    #[serde(default = "one")]
    pub confidence: f32,
}

/// What the speech model heard. Shape fixed by docs/CONTRACTS.md §4; the Python worker's
/// `transcribe` returns a list of these.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HeardSegment {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    /// May be empty when the model gives no token timing.
    #[serde(default)]
    pub tokens: Vec<HeardToken>,
    #[serde(default)]
    pub lang: Lang,
}

fn one() -> f32 {
    1.0
}

impl RawLine {
    /// The part of the line covering chars `a..b`, with timing cut accordingly.
    /// `start_ms`/`end_ms` are narrowed only when there is word timing or `estimate` is set.
    pub(crate) fn slice(&self, a: usize, b: usize, estimate: bool) -> Self {
        let total = self.text.chars().count();
        let (a, b) = (a.min(total), b.min(total));
        let mut out = Self {
            text: self.text.chars().skip(a).take(b.saturating_sub(a)).collect(),
            words: Vec::new(),
            translations: self.translations.clone(),
            rubies: self
                .rubies
                .iter()
                .filter(|r| r.start >= a && r.start + r.len <= b)
                .map(|r| RubySpan { start: r.start - a, ..r.clone() })
                .collect(),
            ..self.clone()
        };
        if a > 0 || b < total {
            out.roman = None;
        }
        let mut pos = 0;
        for w in &self.words {
            let n = w.text.chars().count();
            let (s, e) = (pos.max(a), (pos + n).min(b));
            if s < e {
                let at = |c: usize| {
                    w.start_ms
                        + ((w.end_ms.saturating_sub(w.start_ms)) as usize * (c - pos) / n.max(1))
                            as u32
                };
                out.words.push(RawWord {
                    text: w.text.chars().skip(s - pos).take(e - s).collect(),
                    start_ms: at(s),
                    end_ms: at(e),
                    ruby: if e - s == n { w.ruby.clone() } else { None },
                    roman: if e - s == n { w.roman.clone() } else { None },
                });
            }
            pos += n;
        }
        if let (Some(f), Some(l)) = (out.words.first(), out.words.last()) {
            if a > 0 {
                out.start_ms = Some(f.start_ms);
            }
            if b < total {
                out.end_ms = Some(l.end_ms);
            }
        } else if estimate && let (Some(s), Some(e)) = (self.start_ms, self.end_ms) {
            let at = |c: usize| s + (e.saturating_sub(s) as usize * c / total.max(1)) as u32;
            out.start_ms = Some(at(a));
            out.end_ms = Some(at(b));
        }
        out
    }

    /// Deletes chars `a..b` from text and words.
    pub(crate) fn remove(&mut self, a: usize, b: usize) {
        let keep = |s: &str, off: usize| {
            s.chars()
                .enumerate()
                .filter(|(i, _)| !(a..b).contains(&(i + off)))
                .map(|x| x.1)
                .collect::<String>()
        };
        self.text = keep(&self.text, 0);
        let mut pos = 0;
        for w in &mut self.words {
            let n = w.text.chars().count();
            w.text = keep(&w.text, pos);
            pos += n;
        }
        self.words.retain(|w| !w.text.is_empty());
        for r in &mut self.rubies {
            if r.start >= b {
                r.start -= b - a;
            }
        }
    }
}
