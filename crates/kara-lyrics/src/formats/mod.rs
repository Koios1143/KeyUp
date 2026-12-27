//! Readers and writers for lyric files. Everything goes through [`RawLyrics`];
//! charts are exported with [`export_chart`].

pub mod ass;
pub mod elrc;
pub mod krc;
pub mod limits;
pub mod lrc;
pub mod qrc;
pub mod srt;
pub mod ttml;
pub mod ultrastar;
pub mod yrc;

use crate::{
    error::{LyricsError, Result},
    text::{Class, class, detect_language},
    types::{RawLine, RawLyrics, RawWord},
};
use kara_core::{Chart, Lang, Song};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LyricFormat {
    /// Plain text, one line per row.
    Plain,
    Lrc,
    /// LRC with `<mm:ss.xx>` word tags.
    Elrc,
    /// NetEase word-synced lyrics.
    Yrc,
    /// QQ Music word-synced lyrics (decrypted).
    Qrc,
    /// Kugou word-synced lyrics (decrypted).
    Krc,
    /// Apple Music / AMLL TTML.
    Ttml,
    /// Advanced SubStation Alpha with karaoke tags.
    Ass,
    Srt,
    UltraStar,
}

impl LyricFormat {
    /// Accepts the `format=` values of the export API and file extensions.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "txt" | "plain" | "text" => Self::Plain,
            "lrc" => Self::Lrc,
            "elrc" => Self::Elrc,
            "yrc" => Self::Yrc,
            "qrc" => Self::Qrc,
            "krc" => Self::Krc,
            "ttml" | "xml" => Self::Ttml,
            "ass" | "ssa" => Self::Ass,
            "srt" => Self::Srt,
            "ultrastar" => Self::UltraStar,
            _ => return None,
        })
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Plain | Self::UltraStar => "txt",
            Self::Lrc | Self::Elrc => "lrc",
            Self::Yrc => "yrc",
            Self::Qrc => "qrc",
            Self::Krc => "krc",
            Self::Ttml => "ttml",
            Self::Ass => "ass",
            Self::Srt => "srt",
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Self::Ttml => "application/ttml+xml",
            Self::Srt => "application/x-subrip",
            Self::Ass => "text/x-ssa",
            _ => "text/plain; charset=utf-8",
        }
    }
}

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect(stringify!($name)));
    };
}
re!(D_YRC, r"(?m)^\[\d+,\d+\]\(\d+,\d+,\d+\)");
re!(D_KRC, r"(?m)^\[\d+,\d+\]<\d+,\d+,\d+>");
re!(D_QRC, r"(?m)^\[\d+,\d+\].*\(\d+,\d+\)");
re!(D_LRC, r"(?m)^\s*\[\d{1,3}:\d{1,2}([.:]\d{1,3})?\]");
re!(D_WORD, r"<\d{1,3}:\d{1,2}[.:]\d{1,3}>");
re!(D_SRT, r"\d+:\d{2}:\d{2}[,.]\d{1,3}\s*-->\s*\d+:\d{2}:\d{2}");
re!(D_US, r"(?m)^[:*FRG] ?-?\d+ \d+ -?\d+ ");

/// Recognises the format from the content.
pub fn detect(text: &str) -> LyricFormat {
    let head = text.trim_start_matches('\u{FEFF}').trim_start();
    if head.starts_with("[Script Info]") || head.contains("\nDialogue:") {
        LyricFormat::Ass
    } else if head.contains("<tt") && head.contains("ttml") {
        LyricFormat::Ttml
    } else if D_KRC.is_match(head) {
        LyricFormat::Krc
    } else if D_YRC.is_match(head) {
        LyricFormat::Yrc
    } else if D_QRC.is_match(head) || head.contains("LyricContent=") {
        LyricFormat::Qrc
    } else if D_SRT.is_match(head) {
        LyricFormat::Srt
    } else if D_US.is_match(head) && head.contains("#BPM") {
        LyricFormat::UltraStar
    } else if D_LRC.is_match(head) {
        if D_WORD.is_match(head) { LyricFormat::Elrc } else { LyricFormat::Lrc }
    } else {
        LyricFormat::Plain
    }
}

/// Text beyond [`limits`] is refused, whatever the source.
pub fn parse(text: &str, format: LyricFormat) -> Result<RawLyrics> {
    limits::check_size(text)?;
    let text = text.trim_start_matches('\u{FEFF}').replace("\r\n", "\n").replace('\r', "\n");
    let mut raw = match format {
        LyricFormat::Plain => plain(&text),
        LyricFormat::Lrc | LyricFormat::Elrc => lrc::parse(&text)?,
        LyricFormat::Yrc => yrc::parse(&text),
        LyricFormat::Qrc => qrc::parse(&text),
        LyricFormat::Krc => krc::parse(&text),
        LyricFormat::Ttml => ttml::parse(&text)?,
        LyricFormat::Ass => ass::parse(&text),
        LyricFormat::Srt => srt::parse(&text),
        LyricFormat::UltraStar => ultrastar::parse(&text)?,
    };
    if raw.lines.is_empty() && raw.metadata.is_empty() {
        return Err(LyricsError::Parse(format!("no lyric lines found ({format:?})")));
    }
    limits::bound(&mut raw)?;
    raw.update_sync();
    raw.fill_ends();
    Ok(raw)
}

/// [`detect`] + [`parse`].
pub fn parse_auto(text: &str) -> Result<RawLyrics> {
    limits::check_size(text)?;
    parse(text, detect(text))
}

pub fn write(raw: &RawLyrics, format: LyricFormat) -> Result<String> {
    if !matches!(format, LyricFormat::Plain) && raw.lines.iter().any(|l| l.start_ms.is_none()) {
        return Err(LyricsError::Unsupported(
            "these lyrics have no timing; only plain text can be written".into(),
        ));
    }
    Ok(match format {
        LyricFormat::Plain => raw.plain_text(),
        LyricFormat::Lrc => lrc::write(raw),
        LyricFormat::Elrc => elrc::write(raw),
        LyricFormat::Yrc => yrc::write(raw),
        LyricFormat::Qrc => qrc::write(raw),
        LyricFormat::Krc => krc::write(raw),
        LyricFormat::Ttml => ttml::write(raw),
        LyricFormat::Ass => ass::write(raw),
        LyricFormat::Srt => srt::write(raw),
        LyricFormat::UltraStar => ultrastar::write(raw),
    })
}

/// `GET /songs/{id}/export?format=…`
pub fn export_chart(chart: &Chart, song: Option<&Song>, format: LyricFormat) -> Result<String> {
    let mut raw = RawLyrics::from_chart(chart);
    if let Some(s) = song {
        raw.title = Some(s.title.clone());
        raw.artist = Some(s.artist.clone());
        raw.album.clone_from(&s.album);
        raw.duration_ms = Some(s.duration_ms);
        raw.lang = Some(s.lang);
        raw.bpm = s.bpm;
    }
    write(&raw, format)
}

/// Rows that start together, in the order of the file: in another language than the first ones they
/// are translations, in the same one somebody sings against them. Judged over the whole file, as
/// one short row says little.
fn join_rows(rows: Vec<RawLine>) -> Vec<RawLine> {
    let plain = |l: &RawLine| !l.background && !l.text.trim().is_empty();
    let mut place: Vec<usize> = Vec::with_capacity(rows.len());
    for (i, l) in rows.iter().enumerate() {
        let below = i > 0
            && plain(l)
            && plain(&rows[i - 1])
            && l.start_ms.is_some()
            && l.start_ms == rows[i - 1].start_ms;
        // The voice of a duet has a name; its translations do not.
        let own_voice = below && l.part.is_some() && l.part != rows[i - 1 - (place[i - 1])].part;
        place.push(if below && !own_voice { place[i - 1] + 1 } else { 0 });
    }
    let most = place.iter().copied().max().unwrap_or(0);
    let voice: Vec<bool> = (0..=most)
        .map(|n| {
            if n == 0 {
                return false;
            }
            let (mut first, mut other) = (String::new(), String::new());
            for (i, l) in rows
                .iter()
                .enumerate()
                .filter(|(i, l)| place[*i] == n && l.text != rows[i - n].text)
            {
                for (s, t) in [(&mut first, &rows[i - n].text), (&mut other, &l.text)] {
                    s.push_str(t);
                    s.push('\n');
                }
            }
            let (a, b) = (detect_language(&first).lang, detect_language(&other).lang);
            a == b && a != Lang::Unknown
        })
        .collect();
    let mut out: Vec<RawLine> = Vec::with_capacity(rows.len());
    let mut first = 0;
    for (l, n) in rows.into_iter().zip(place) {
        if n == 0 {
            first = out.len();
            out.push(l);
        } else if l.text == out[first].text {
        } else if voice[n] {
            out.push(RawLine { background: true, ..l });
        } else {
            let of = &mut out[first].translations;
            if of.len() < limits::MAX_TRANSLATIONS {
                let key = match of.len() {
                    0 => "und".into(),
                    k => format!("und-{k}"),
                };
                of.insert(key, l.text);
            }
        }
    }
    out
}

fn plain(text: &str) -> RawLyrics {
    RawLyrics {
        lines: text.lines().map(str::trim).filter(|l| !l.is_empty()).map(RawLine::text).collect(),
        ..Default::default()
    }
}

/// Copies `other`'s text onto `raw` as a translation, matching lines by start time.
pub fn attach_translation(raw: &mut RawLyrics, other: &RawLyrics, lang: &str) {
    for (i, t) in match_by_time(raw, other) {
        let t = other.lines[t].text.trim();
        if !t.is_empty() && t != "//" && t != raw.lines[i].text {
            raw.lines[i].translations.insert(lang.to_string(), t.to_string());
        }
    }
}

/// Copies `other`'s text onto `raw` as a line-level romanisation.
pub fn attach_roman(raw: &mut RawLyrics, other: &RawLyrics) {
    for (i, t) in match_by_time(raw, other) {
        raw.lines[i].roman = Some(other.lines[t].text.trim().to_string());
    }
}

fn match_by_time(raw: &RawLyrics, other: &RawLyrics) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, l) in raw.lines.iter().enumerate() {
        let Some(s) = l.start_ms else { continue };
        let near = other
            .lines
            .iter()
            .enumerate()
            .filter_map(|(j, o)| o.start_ms.map(|t| (t.abs_diff(s), j)))
            .min();
        if let Some((d, j)) = near
            && d <= 400
        {
            out.push((i, j));
        }
    }
    out
}

/// `1:02.345`, `62.345`, `01:02:03.4`, `12s`, `120ms` → milliseconds.
pub(crate) fn parse_clock(s: &str) -> Option<u32> {
    let s = s.trim().replace(',', ".");
    if let Some(ms) = s.strip_suffix("ms") {
        return ms.trim().parse::<f64>().ok().map(|v| v.max(0.0) as u32);
    }
    let s = s.trim_end_matches('s');
    let mut total = 0f64;
    for part in s.split(':') {
        let v: f64 = part.trim().parse().ok()?;
        if !v.is_finite() || v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    let ms = (total * 1000.0).round();
    (ms < f64::from(u32::MAX)).then_some(ms as u32)
}

/// `(minutes, seconds, fraction digits)` → milliseconds.
pub(crate) fn tag_ms(m: &str, s: &str, frac: Option<&str>) -> Option<u32> {
    let base =
        m.parse::<u32>().ok()?.checked_mul(60)?.checked_add(s.parse().ok()?)?.checked_mul(1000)?;
    let f = match frac {
        Some(f) if !f.is_empty() => f.parse::<u32>().ok()? * 10u32.pow(3 - f.len().min(3) as u32),
        _ => 0,
    };
    base.checked_add(f)
}

/// Milliseconds → `mm:ss.xx`.
pub(crate) fn lrc_clock(ms: u32) -> String {
    let cs = (ms + 5) / 10;
    format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}

/// Words of a line for writers that need them: real word timing when there is any,
/// otherwise the whole line as one word.
pub(crate) fn words_of(l: &RawLine) -> Vec<RawWord> {
    if l.words.is_empty() {
        let s = l.start_ms.unwrap_or(0);
        vec![RawWord {
            text: l.text.clone(),
            start_ms: s,
            end_ms: l.end_ms.unwrap_or(s),
            ..Default::default()
        }]
    } else {
        l.words.clone()
    }
}

/// Moves leading spaces to the end of the previous word, so that spaces always trail.
pub(crate) fn settle_spaces(words: &mut Vec<RawWord>) {
    let mut out: Vec<RawWord> = Vec::with_capacity(words.len());
    for mut w in words.drain(..) {
        let body = w.text.trim_start();
        let lead = w.text.len() - body.len();
        if lead > 0 {
            if let Some(p) = out.last_mut()
                && !p.text.ends_with(' ')
            {
                p.text.push(' ');
            }
            w.text = body.to_string();
        }
        if !w.text.is_empty() {
            out.push(w);
        }
    }
    *words = out;
}

/// `[key:value]` header lines shared by the LRC family.
pub(crate) fn header(raw: &mut RawLyrics, key: &str, value: &str) {
    let v = value.trim();
    if v.is_empty() {
        return;
    }
    match key.to_ascii_lowercase().as_str() {
        "ti" => raw.title = Some(v.into()),
        "ar" => raw.artist = Some(v.into()),
        "al" => raw.album = Some(v.into()),
        "total" => raw.duration_ms = v.parse().ok().or(raw.duration_ms),
        "length" => raw.duration_ms = parse_clock(v).or(raw.duration_ms),
        "au" => raw.meta("credit:lyrics", v),
        k => raw.meta(k, v),
    }
}

pub(crate) fn write_header(raw: &RawLyrics, out: &mut String) {
    for (k, v) in [("ti", &raw.title), ("ar", &raw.artist), ("al", &raw.album)] {
        if let Some(v) = v {
            out.push_str(&format!("[{k}:{}]\n", v.replace(['[', ']', '\n'], " ")));
        }
    }
}

/// Shifts every time by `-offset`, the meaning of the LRC `[offset:]` tag.
pub(crate) fn apply_offset(raw: &mut RawLyrics, offset: i64) {
    let f = |ms: &mut u32| *ms = (i64::from(*ms) - offset).clamp(0, i64::from(u32::MAX)) as u32;
    for l in &mut raw.lines {
        l.start_ms.iter_mut().for_each(f);
        l.end_ms.iter_mut().for_each(f);
        for w in &mut l.words {
            f(&mut w.start_ms);
            f(&mut w.end_ms);
        }
    }
}

/// `[start,duration]body` used by YRC, QRC and KRC.
pub(crate) fn line_tag(line: &str) -> Option<(u32, u32, &str)> {
    let rest = line.strip_prefix('[')?;
    let (tag, body) = rest.split_once(']')?;
    let (s, d) = tag.split_once(',')?;
    Some((s.trim().parse().ok()?, d.trim().parse().ok()?, body))
}

/// Header lines `[key:value]`; returns false when the line is something else.
pub(crate) fn header_line(raw: &mut RawLyrics, line: &str) -> bool {
    let Some((k, v)) =
        line.strip_prefix('[').and_then(|l| l.strip_suffix(']')).and_then(|l| l.split_once(':'))
    else {
        return false;
    };
    if k.chars().any(|c| class(c) == Class::Digit) {
        return false;
    }
    if k != "offset" {
        header(raw, k, v);
    }
    true
}

#[cfg(test)]
pub(crate) mod testkit {
    use super::*;
    use kara_core::{Note, Part};

    fn w(text: &str, start_ms: u32, end_ms: u32) -> RawWord {
        RawWord { text: text.into(), start_ms, end_ms, ..Default::default() }
    }
    /// Original text written for these tests.
    pub fn sample() -> RawLyrics {
        let mut a = RawLine::from_words(vec![
            w("風", 1000, 1400),
            w("吹", 1400, 1800),
            w("過", 1900, 2600),
        ]);
        a.translations.insert("en".into(), "The wind passes by".into());
        a.part = Some(Part::A);
        let mut b = RawLine::from_words(vec![
            w("Hold ", 3000, 3300),
            w("on ", 3300, 3700),
            w("tight", 3700, 4500),
        ]);
        b.part = Some(Part::B);
        let mut c = RawLine::from_words(vec![w("ooh ", 4000, 4400), w("ooh", 4400, 5000)]);
        c.background = true;
        c.part = Some(Part::B);
        let mut d = RawLine::from_words(vec![w("一", 8000, 8500), w("起", 8500, 9500)]);
        d.part = Some(Part::All);
        RawLyrics {
            title: Some("測試".into()),
            artist: Some("甲 & 乙".into()),
            lines: vec![a, b, c, d],
            sync: crate::SyncLevel::Word,
            ..Default::default()
        }
    }
    pub fn with_notes() -> RawLyrics {
        let mut r = sample();
        r.lines.remove(2);
        let mut notes = Vec::new();
        for (li, l) in r.lines.iter().enumerate() {
            for (ti, x) in l.words.iter().enumerate() {
                notes.push(Note {
                    start_ms: x.start_ms,
                    end_ms: x.end_ms,
                    midi: 60.0 + ti as f32,
                    part: l.part.unwrap(),
                    line: Some(li as u32),
                    token: Some(ti as u32),
                    confidence: 1.0,
                });
            }
        }
        r.notes = notes;
        r
    }
    pub struct Keep {
        pub words: bool,
        pub part: bool,
        pub background: bool,
        pub translation: bool,
        pub tolerance: u32,
    }
    pub fn assert_round_trip(format: LyricFormat, keep: &Keep) {
        let src = sample();
        let text = write(&src, format).unwrap();
        assert_eq!(detect(&text), format, "{text}");
        let back = parse(&text, format).unwrap();
        assert_eq!(back.lines.len(), src.lines.len(), "{text}");
        let near = |a: u32, b: u32| a.abs_diff(b) <= keep.tolerance;
        for (a, b) in src.lines.iter().zip(&back.lines) {
            assert_eq!(a.text, b.text, "{text}");
            assert!(near(a.start_ms.unwrap(), b.start_ms.unwrap()), "{text}");
            if keep.words {
                assert_eq!(a.words.len(), b.words.len(), "{text}");
                for (x, y) in a.words.iter().zip(&b.words) {
                    assert!(
                        x.text == y.text
                            && near(x.start_ms, y.start_ms)
                            && near(x.end_ms, y.end_ms),
                        "{x:?} {y:?}\n{text}"
                    );
                }
            }
            if keep.part {
                assert_eq!(a.part, b.part, "{text}");
            }
            if keep.background {
                assert_eq!(a.background, b.background, "{text}");
            }
            if keep.translation {
                assert_eq!(
                    a.translations.values().collect::<Vec<_>>(),
                    b.translations.values().collect::<Vec<_>>(),
                    "{text}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{testkit::*, *};
    const ALL: Keep =
        Keep { words: true, part: true, background: true, translation: true, tolerance: 0 };

    #[test]
    fn round_trips() {
        assert_round_trip(
            LyricFormat::Lrc,
            &Keep { words: false, part: false, background: false, tolerance: 5, ..ALL },
        );
        assert_round_trip(LyricFormat::Elrc, &Keep { tolerance: 5, ..ALL });
        assert_round_trip(
            LyricFormat::Yrc,
            &Keep { part: false, background: false, translation: false, ..ALL },
        );
        assert_round_trip(
            LyricFormat::Qrc,
            &Keep { part: false, background: false, translation: false, ..ALL },
        );
        assert_round_trip(LyricFormat::Krc, &Keep { part: false, background: false, ..ALL });
        assert_round_trip(LyricFormat::Ttml, &ALL);
        assert_round_trip(LyricFormat::Ass, &Keep { tolerance: 5, ..ALL });
        assert_round_trip(
            LyricFormat::Srt,
            &Keep { words: false, part: false, background: false, ..ALL },
        );
    }
    /// Two rows at one time: another language translates, the same language is a second singer.
    #[test]
    fn rows_at_the_same_time() {
        let two = |r: &RawLyrics| {
            r.lines
                .iter()
                .map(|l| {
                    (
                        l.text.clone(),
                        l.background,
                        l.translations.values().cloned().collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let sung = |t: &str| (t.to_string(), false, vec![]);
        let r = parse_auto("[00:01.00]你往左邊走\n[00:04.00]我們在路口停下\n[00:04.00]我卻一直往右邊看\n[00:08.00]誰也沒有回頭\n[00:11.00]街燈亮了\n[00:11.00]天就要黑了").unwrap();
        assert_eq!(
            two(&r),
            [
                sung("你往左邊走"),
                sung("我們在路口停下"),
                ("我卻一直往右邊看".into(), true, vec![]),
                sung("誰也沒有回頭"),
                sung("街燈亮了"),
                ("天就要黑了".into(), true, vec![])
            ]
        );
        let r = parse_auto(
            "[00:01.00]風が窓を叩く\n[00:01.00]風敲著窗戶\n[00:04.00]遠い街\n[00:04.00]遙遠的城市",
        )
        .unwrap();
        assert_eq!(
            two(&r),
            [
                ("風が窓を叩く".into(), false, vec!["風敲著窗戶".into()]),
                ("遠い街".into(), false, vec!["遙遠的城市".into()])
            ]
        );
        // A subtitle that is too long for one row goes on in the next.
        let r = parse_auto("1\n00:00:01,000 --> 00:00:04,000\nWe walked along the river\nuntil the lamps went out\n \n2\n00:00:05,000 --> 00:00:08,000\nand nobody was there\n").unwrap();
        assert_eq!(
            two(&r),
            [
                sung("We walked along the river until the lamps went out"),
                sung("and nobody was there")
            ]
        );
        let r = parse_auto("1\n00:00:01,000 --> 00:00:04,000\nWe walked along the river\n我們沿著河走\n\n2\n00:00:05,000 --> 00:00:08,000\nand nobody was there\n沒有人在那裡\n").unwrap();
        assert_eq!(r.lines[0].translations["und"], "我們沿著河走");
        // Fan subtitles name their styles as they like.
        let ev = |style: &str, text: &str| {
            format!("Dialogue: 0,0:00:01.00,0:00:04.00,{style},,0,0,0,,{text}\n")
        };
        let r = parse_auto(&format!(
            "[Script Info]\n[Events]\n{}{}",
            ev("JP", "風が窓を叩く"),
            ev("CN", "風敲著窗戶")
        ))
        .unwrap();
        assert_eq!(two(&r), [("風が窓を叩く".into(), false, vec!["風敲著窗戶".into()])]);
        // A bracket is text unless it is a time.
        let r = parse_auto("[1000,900]<0,300,0>I <3 <300,600,0>you").unwrap();
        assert_eq!(r.lines[0].text, "I <3 you");
    }
    #[test]
    fn clocks() {
        assert_eq!(parse_clock("1:02.345"), Some(62_345));
        assert_eq!(parse_clock("00:01:02,5"), Some(62_500));
        assert_eq!(parse_clock("12.5s"), Some(12_500));
        assert_eq!(parse_clock("x"), None);
        assert_eq!(tag_ms("01", "02", Some("5")), Some(62_500));
        assert_eq!(lrc_clock(62_345), "01:02.35");
    }
    #[test]
    fn garbage_never_panics() {
        for f in [
            LyricFormat::Lrc,
            LyricFormat::Yrc,
            LyricFormat::Qrc,
            LyricFormat::Krc,
            LyricFormat::Ttml,
            LyricFormat::Ass,
            LyricFormat::Srt,
            LyricFormat::UltraStar,
            LyricFormat::Plain,
        ] {
            for t in [
                "",
                "[",
                "[99999999999:99.99]x",
                "[1,2](3",
                "[4294967295,4294967295](4294967295,4294967295,0)a",
                "[1,2]<99999999999,1,0>a",
                "<tt ttml><p begin='x'>",
                "Dialogue: 0",
                "1\n00:00 --> x",
                ": 0 1 2\n#BPM:0",
                "#BPM:abc\n: -5 999999999 99 x",
                "#BPM:0.0001\n: 999999999 999999999 5 a",
                "運命(さだめ",
            ] {
                let _ = parse(t, f);
            }
        }
    }
}
