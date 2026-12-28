//! How much lyrics can be. The text comes from strangers: tags inside uploaded files, public
//! lyric sites, guests.
//!
//! Measured on the AMLL database (3,539 songs, word timed): the largest file has 213 KB, half
//! have under 27 KB, and only two are over 200 KB. In the largest 14 and 16 others, songs have
//! up to 196 lines, 59 characters and 23 words a line, and translations up to 135 characters.
//! Rows of the file itself say nothing: TTML is a single row and KRC keeps every translation
//! in one, so the limits apply to the lines read, not to the rows.

use crate::{
    error::{LyricsError, Result},
    types::RawLyrics,
};

/// Size of the text before parsing.
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_LINES: usize = 2000;
pub const MAX_LINE_CHARS: usize = 500;
/// All lines together.
pub const MAX_CHARS: usize = 100_000;
/// `[00:10.00][01:10.00]chorus`: times one LRC row may be sung at.
pub const MAX_ROW_TAGS: usize = 50;
/// Names, credits and translations are cut here instead of refused.
pub(crate) const MAX_NOTE_CHARS: usize = 500;
pub(crate) const MAX_TRANSLATIONS: usize = 8;
/// Values kept per metadata key.
pub(crate) const MAX_META: usize = 200;

pub(crate) fn too_large(what: &str) -> LyricsError {
    LyricsError::Parse(format!("lyrics are too large: {what}"))
}

pub(crate) fn check_size(text: &str) -> Result<()> {
    if text.len() > MAX_BYTES {
        return Err(too_large(&format!(
            "{} KB, at most {} KB",
            text.len() / 1024,
            MAX_BYTES / 1024
        )));
    }
    Ok(())
}

/// The start of `s`, at most `max` characters, without copying the rest.
pub(crate) fn cut(s: &str, max: usize) -> &str {
    s.char_indices().nth(max).map_or(s, |(i, _)| &s[..i])
}

fn shorten(s: &mut String, max: usize) {
    let n = cut(s, max).len();
    s.truncate(n);
}

/// Refuses lyrics with too many or too long lines and shortens everything around them.
pub(crate) fn bound(raw: &mut RawLyrics) -> Result<()> {
    if raw.lines.len() > MAX_LINES {
        return Err(too_large(&format!("{} lines, at most {MAX_LINES}", raw.lines.len())));
    }
    let mut total = 0;
    for l in &mut raw.lines {
        let n = l.text.chars().count();
        if n > MAX_LINE_CHARS {
            return Err(too_large(&format!("a line of {n} characters, at most {MAX_LINE_CHARS}")));
        }
        total += n;
        while l.translations.len() > MAX_TRANSLATIONS {
            l.translations.pop_last();
        }
        l.translations.values_mut().for_each(|t| shorten(t, MAX_NOTE_CHARS));
        l.singer.iter_mut().for_each(|s| shorten(s, MAX_NOTE_CHARS));
        // Latin spelling is longer than the text it spells.
        l.roman.iter_mut().for_each(|s| shorten(s, MAX_LINE_CHARS * 4));
        for w in &mut l.words {
            w.ruby.iter_mut().chain(&mut w.roman).for_each(|s| shorten(s, MAX_NOTE_CHARS));
        }
    }
    if total > MAX_CHARS {
        return Err(too_large(&format!("{total} characters, at most {MAX_CHARS}")));
    }
    raw.sections.truncate(MAX_LINES);
    raw.sections.iter_mut().for_each(|s| shorten(&mut s.label, MAX_NOTE_CHARS));
    [&mut raw.title, &mut raw.artist, &mut raw.album]
        .into_iter()
        .flatten()
        .for_each(|s| shorten(s, MAX_NOTE_CHARS));
    Ok(())
}
