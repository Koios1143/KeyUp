//! A song of this library that another computer processes again. It gets the recording and, where a
//! person has a say in them, the lyrics; what comes back replaces everything that models made here.

use super::*;
use crate::{
    archive::Redone,
    library::{CANDIDATES, CONFLICTS, F0, WORK, asset_in, copy_part, read_json, write_json},
};
use kara_lyrics::{LyricFormat, export_chart};
use std::path::Path;

/// The lyrics to send along, or `None` if the other computer should look for them. Those of a
/// simple song were never compared with the recording, so they only count if a person chose them.
pub(crate) fn lyrics_to_send(lib: &Library, song: &Song) -> Result<Option<String>> {
    let mut chart = match lib.chart(&song.id) {
        Ok(c) if !c.lines.is_empty() => c,
        Ok(_) => return Ok(None),
        Err(e) if e.code == kara_core::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if song.mode == ImportMode::Simple && !by_user(lib, song)? {
        return Ok(None);
    }
    // They stay here, see `keep_words`, and in the text they could pass for lyrics.
    chart.lines.iter_mut().for_each(|l| l.translations.clear());
    let format = if crate::post::is_timed(&chart) { LyricFormat::Lrc } else { LyricFormat::Plain };
    export_chart(&chart, None, format)
        .map(|t| Some(t).filter(|t| !t.trim().is_empty()))
        .map_err(|e| PipelineError::internal(e.to_string()))
}
/// Whether a person wrote, chose or corrected the lyrics.
fn by_user(lib: &Library, song: &Song) -> Result<bool> {
    let info = SourceInfo::read(lib, &song.id)?;
    Ok(info.own.is_some()
        || info.keep
        || info.choice.is_some_and(|c| c != LyricsChoice::Heard)
        || song.quality.origin == LyricOrigin::User
        || lib.work::<bool>(&song.id, EDITED)?.unwrap_or(false))
}

/// Adds to the new song in `dir` what belongs to the old one: its place in the library, everything
/// that people have entered, and its pictures.
pub(crate) fn merge(
    lib: &Library,
    old: &Song,
    new: Song,
    dir: &Path,
    how: &Redone,
) -> Result<Song> {
    let from = lib.dir(&old.id)?;
    let mut s = Song {
        id: old.id.clone(),
        title: old.title.clone(),
        artist: old.artist.clone(),
        title_reading: old.title_reading.clone().or(new.title_reading),
        artist_reading: old.artist_reading.clone().or(new.artist_reading),
        album: old.album.clone().or(new.album),
        year: old.year.or(new.year),
        tags: old.tags.clone(),
        source: old.source.clone(),
        added_at: old.added_at,
        added_by: old.added_by.clone(),
        play_count: old.play_count,
        last_played_at: old.last_played_at,
        temporary: old.temporary,
        confirmed: old.confirmed,
        away: false,
        duet: old.duet,
        hide_lyrics: old.hide_lyrics,
        ..new
    };
    // Only the sound was sent.
    for (was, now) in [(&old.video, &mut s.video), (&old.cover, &mut s.cover)] {
        let Some(a) = was.as_ref().filter(|a| from.join(&a.path).is_file()) else { continue };
        if let Some(n) = now.take() {
            std::fs::remove_file(dir.join(n.path))?
        }
        if std::fs::hard_link(from.join(&a.path), dir.join(&a.path)).is_err() {
            std::fs::copy(from.join(&a.path), dir.join(&a.path))?;
        }
        *now = Some(asset_in(dir, &a.path, a.gain_db)?);
    }
    if old.cover.is_some() {
        s.color = old.color.clone()
    }
    s.readiness.video = s.video.is_some();

    let work = |f: &str| (from.join(WORK).join(f), dir.join(WORK).join(f));
    if how.keep_chart {
        for f in [crate::library::CHART, F0, CONFLICTS, CANDIDATES] {
            let to = dir.join(f);
            if to.exists() {
                std::fs::remove_file(&to)?
            }
            copy_part(&from.join(f), &to)?
        }
        for f in [SOURCE, EVIDENCE, SHEETS, HEARD, TIMING, EDITED, READINGS, NOTES, TALK] {
            let (a, b) = work(f);
            copy_part(&a, &b)?
        }
        review::take_words(&mut s, old);
        s.readiness.melody = old.readiness.melody;
        (s.bpm, s.musical_key) = (old.bpm, old.musical_key.clone());
        return Ok(s);
    }

    let sent = if how.new_lyrics { None } else { lyrics_to_send(lib, old)? };
    let info = SourceInfo::read(lib, &old.id)?;
    let was = lib.chart(&old.id).ok();
    // Nothing of what was found here belongs to the new lyrics, except the user's own words.
    let own = if by_user(lib, old)? { sent.clone() } else { None };
    write_json(&work(SOURCE).1, &SourceInfo { own, choice: None, keep: false, ..info })?;
    let path = dir.join(crate::library::CHART);
    if let Some(mut c) = read_json::<Chart>(&path)? {
        c.song_id = old.id.clone();
        if let Some(w) = &was {
            c.offset_ms = w.offset_ms;
            if sent.is_some() {
                if c.lines.iter().all(|l| l.origin == LyricOrigin::User) {
                    s.quality.origin = old.quality.origin
                }
                let by_hand = lib.work::<Vec<ByHand>>(&old.id, READINGS)?.unwrap_or_default();
                let kept = keep_words(&w.lines, &mut c.lines, &by_hand);
                if !kept.is_empty() {
                    write_json(&work(READINGS).1, &kept)?
                }
            }
        }
        write_json(&path, &c)?
    }
    Ok(s)
}
/// Lines that say the same keep their translations and the readings typed by hand. Returns those
/// readings for the new lines.
fn keep_words(old: &[Line], new: &mut [Line], by_hand: &[ByHand]) -> Vec<ByHand> {
    let (mut at, mut kept) = (0, vec![]);
    for l in new {
        let text = text_of(l);
        let Some(n) = old[at..].iter().position(|o| text_of(o).trim() == text.trim()) else {
            continue;
        };
        let o = &old[at + n];
        at += n + 1;
        l.origin = o.origin;
        for (k, v) in &o.translations {
            l.translations.entry(k.clone()).or_insert_with(|| v.clone());
        }
        if !o.tokens.iter().map(|t| &t.text).eq(l.tokens.iter().map(|t| &t.text)) {
            continue;
        }
        for b in by_hand.iter().filter(|b| b.line == o.id && b.text == text) {
            let mut start = 0;
            for (t, was) in l.tokens.iter_mut().zip(&o.tokens) {
                let end = start + t.text.chars().count();
                if start < b.start + b.len && b.start < end {
                    (t.ruby, t.roman) = (was.ruby.clone(), was.roman.clone())
                }
                start = end
            }
            kept.push(ByHand { line: l.id.clone(), ..b.clone() })
        }
    }
    kept
}
