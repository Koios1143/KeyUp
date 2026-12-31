//! "The lyrics are wrong", noticed later: the same answers as for a new song, for one that is in
//! the library.
//!
//! The song stays as it is until the new lyrics are finished. The job works on a draft, a copy of
//! the package without the media files (see `library::draft_of`), and puts the result in place at
//! the end, when nobody sings the song. What was there before stays in `work/former` for one step
//! back. A new title or artist counts at once.

use super::*;
use crate::library::{
    CANDIDATES, CHART, CONFLICTS, SONG, WORK, copy_part, draft_of, read_json, remove_dir_retry,
    rename_retry, write_json,
};
use kara_core::{FixResult, JobNote, SongFix};
use std::path::Path;

const FORMER: &str = "former";
/// The chart from which a draft was made.
const BASE: &str = "base.json";
const PARTS: [&str; 3] = [CHART, CONFLICTS, CANDIDATES];
const WORK_PARTS: [&str; 8] = [SOURCE, EVIDENCE, SHEETS, HEARD, TIMING, EDITED, READINGS, SINGERS];
/// How often to look whether the song is still being sung.
const LOOK: Duration = if cfg!(test) { Duration::from_millis(5) } else { Duration::from_secs(1) };

/// Everything that new lyrics replace, from one package folder to another.
fn copy_words(from: &Path, to: &Path) -> Result<()> {
    for f in PARTS {
        copy_part(&from.join(f), &to.join(f))?
    }
    for f in WORK_PARTS {
        copy_part(&from.join(WORK).join(f), &to.join(WORK).join(f))?
    }
    Ok(())
}
/// Same words, times and notes. The offset and the beats belong to the recording.
fn same_words(a: Option<&Chart>, b: Option<&Chart>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.lines == b.lines && a.notes == b.notes,
        (None, None) => true,
        (Some(c), None) | (None, Some(c)) => c.lines.is_empty() && c.notes.is_empty(),
    }
}
pub(crate) fn take_words(s: &mut Song, from: &Song) {
    let f = from.clone();
    (s.readiness.lyrics, s.readiness.timing, s.lang, s.parts, s.quality, s.range) =
        (f.readiness.lyrics, f.readiness.timing, f.lang, f.parts, f.quality, f.range);
    (s.duet_model, s.hide_lyrics) = (f.duet_model, f.hide_lyrics);
    (s.difficulty, s.difficulty_parts, s.contour, s.sections, s.preview_ms) =
        (f.difficulty, f.difficulty_parts, f.contour, f.sections, f.preview_ms);
}
fn conflict(m: &str) -> PipelineError {
    PipelineError::new(ErrorCode::Conflict, m)
}

impl Library {
    /// Whether someone has corrected the lyrics or notes by hand since they were made.
    fn edited(&self, id: &str) -> Result<bool> {
        // Before this was written down, the server kept the chart from before an edit.
        Ok(match self.work(id, EDITED)? {
            Some(e) => e,
            None => self.dir(id)?.join("chart.prev.json").is_file(),
        })
    }
    fn former(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join(WORK).join(FORMER))
    }
    /// Remembers the song as it is, instead of what was remembered before.
    fn remember(&self, id: &str) -> Result<()> {
        let (dir, to) = (self.dir(id)?, self.former(id)?);
        let tmp = to.with_extension("new");
        if tmp.exists() {
            remove_dir_retry(&tmp)?
        }
        copy_words(&dir, &tmp)?;
        copy_part(&dir.join(SONG), &tmp.join(SONG))?;
        if to.exists() {
            remove_dir_retry(&to)?
        }
        Ok(rename_retry(&tmp, &to)?)
    }
    fn make_draft(&self, song: &Song) -> Result<Song> {
        let id = draft_of(&song.id);
        if self.dir(&id)?.exists() {
            self.delete(&id)?
        }
        let (from, to) = (self.dir(&song.id)?, self.dir(&id)?);
        copy_words(&from, &to)?;
        copy_part(&from.join(crate::library::F0), &to.join(crate::library::F0))?;
        for f in [NOTES, TALK, VOICES, VOICE_NOTES, PAIR, FOUND] {
            copy_part(&from.join(WORK).join(f), &to.join(WORK).join(f))?
        }
        if let Some(c) = read_json::<Chart>(&from.join(CHART))? {
            write_json(&to.join(CHART), &Chart { song_id: id.clone(), ..c.clone() })?;
            write_json(&to.join(WORK).join(BASE), &c)?
        }
        // Nobody is asked about a draft.
        State { answered: true, ..Default::default() }.save(self, &id)?;
        Ok((*self.insert(Song { id, ..song.clone() })?).clone())
    }
    /// Puts the finished draft in place. Can be repeated if it was interrupted.
    fn take_draft(&self, id: &str) -> Result<Arc<Song>> {
        let d = draft_of(id);
        let (from, to) = (self.dir(&d)?, self.dir(id)?);
        let new = Chart { song_id: id.into(), ..self.chart(&d)? };
        let (now, seen) = match self.chart_revision(id) {
            Ok((c, r)) => (Some(c), r),
            Err(e) if e.code == ErrorCode::NotFound => (None, String::new()),
            Err(e) => return Err(e),
        };
        let base: Option<Chart> = self.work(&d, BASE)?;
        if !same_words(now.as_ref(), base.as_ref()) && !same_words(now.as_ref(), Some(&new)) {
            return Err(conflict("someone has changed the lyrics in the meantime"));
        }
        let (offset_ms, beats_ms, downbeats_ms) = now
            .map_or((new.offset_ms, new.beats_ms.clone(), new.downbeats_ms.clone()), |c| {
                (c.offset_ms, c.beats_ms, c.downbeats_ms)
            });
        // First, because this is where an edit at the same moment shows.
        self.save_chart_if(&Chart { offset_ms, beats_ms, downbeats_ms, ..new }, Some(&seen))?;
        for f in WORK_PARTS {
            copy_part(&from.join(WORK).join(f), &to.join(WORK).join(f))?
        }
        for f in [CONFLICTS, CANDIDATES] {
            copy_part(&from.join(f), &to.join(f))?
        }
        let words = self.require(&d)?;
        let song = self.update(id, |s| {
            take_words(s, &words);
            s.quality.needs_review = false;
            s.hide_lyrics = false
        })?;
        self.delete(&d)?;
        Ok(song)
    }
}

impl Pipeline {
    /// The present title, artist and lyrics of a song in the library, in the form of the question
    /// about a new one.
    pub fn review_song(self: &Arc<Self>, song_id: &str) -> Result<SongFix> {
        let lib = &self.library;
        let song = lib.require(song_id)?;
        let st = State { open: None, ..State::read(lib, song_id)? };
        let ev: Evidence = lib.work(song_id, EVIDENCE)?.unwrap_or_default();
        let listened = ev.verdict.is_some() || ev.origin == LyricOrigin::Model;
        let can =
            song.mode == ImportMode::Full && self.can_listen() && vocals(lib, &song).is_some();
        let mut review = build(self, &song, &st, None, listened, can)?;
        // What is shown on the stage, whatever it was made from.
        if let Some(c) = lib.chart(song_id).ok().filter(|c| !c.lines.is_empty()) {
            let text: Vec<String> = c
                .lines
                .iter()
                .map(|l| l.tokens.iter().map(|t| t.text.as_str()).collect())
                .collect();
            let origin =
                if ev.origin == LyricOrigin::None { song.quality.origin } else { ev.origin };
            let first = c
                .lines
                .iter()
                .filter(|l| l.end_ms > l.start_ms && !l.background)
                .map(|l| l.start_ms)
                .min();
            let heard = ev.match_score.filter(|_| {
                ev.verdict.is_some() && !matches!(origin, LyricOrigin::Model | LyricOrigin::User)
            });
            let (title, artist, duration_ms, match_score) = review
                .lyrics
                .take()
                .filter(|l| l.origin == origin)
                .map_or((song.title.clone(), song.artist.clone(), None, heard), |l| {
                    (l.title, l.artist, l.duration_ms, l.match_score.or(heard))
                });
            review.lyrics = Some(ReviewLyrics {
                origin,
                external_id: ev.external_id.unwrap_or_default(),
                title,
                artist,
                duration_ms,
                lines: c.lines.len() as u32,
                first_line_ms: first,
                preview: preview(&text.join("\n")),
                has_line_sync: song.readiness.timing,
                has_word_sync: song.readiness.timing
                    && c.lines.iter().any(|l| {
                        l.tokens.len() > 1
                            && l.tokens.windows(2).any(|w| w[1].start_ms > w[0].start_ms)
                    }),
                has_translation: c.lines.iter().any(|l| !l.translations.is_empty()),
                match_score,
            });
            if origin != LyricOrigin::Model {
                review.doubts.retain(|d| *d != Doubt::NoLyrics)
            }
        }
        let job_id = self.fixing(song_id).map(|j| j.id.clone());
        Ok(SongFix {
            review,
            edited: lib.edited(song_id)?,
            can_undo: lib.former(song_id)?.is_dir(),
            job_id,
        })
    }
    fn fixing(&self, song_id: &str) -> Option<Arc<Job>> {
        self.all().into_iter().find(|j| {
            let r = lock(&j.rec);
            r.draft && !r.finished() && r.job.song_id.as_deref() == Some(song_id)
        })
    }
    /// Stops a correction that has not been put in place yet.
    async fn stop_fixing(&self, song_id: &str) -> Result<()> {
        if let Some(j) = self.fixing(song_id) {
            j.cancel.cancel();
            let end = tokio::time::Instant::now() + Duration::from_secs(20);
            while !lock(&j.rec).finished() {
                if tokio::time::Instant::now() > end {
                    return Err(conflict("the last correction is still being stopped"));
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        Ok(())
    }

    /// Corrects a song in the library: name, language or lyrics, as in [`Pipeline::confirm`]. The
    /// song can be sung with the old lyrics until the new ones are finished; then, and when nobody
    /// sings it, they take their place. Lyrics that somebody has corrected by hand are only given
    /// up with `discard_edits`.
    pub async fn fix_song(
        self: &Arc<Self>,
        song_id: &str,
        c: ConfirmRequest,
        by: Option<String>,
    ) -> Result<FixResult> {
        self.stop_fixing(song_id).await?;
        let (p, id) = (self.clone(), song_id.to_string());
        blocking(move || p.fix_now(&id, c, by)).await
    }
    fn fix_now(
        self: &Arc<Self>,
        id: &str,
        c: ConfirmRequest,
        by: Option<String>,
    ) -> Result<FixResult> {
        let lib = &self.library;
        let song = lib.require(id)?;
        if let Some(hide) = c.hide_lyrics.filter(|h| *h != song.hide_lyrics) {
            publish(
                self,
                lib.update(id, |s| {
                    s.hide_lyrics = hide;
                    if hide {
                        s.quality.needs_review = false
                    }
                })?,
            )
        }
        // Not showing any is an answer of its own. The question about a new song stays.
        if c.hide_lyrics == Some(true) || c.hide_lyrics.is_some() && c.is_empty() {
            return Ok(FixResult { song: (*lib.require(id)?).clone(), job: None });
        }
        if !song.confirmed {
            return Ok(FixResult {
                job: Some(self.answer(id, c, true)?),
                song: (*lib.require(id)?).clone(),
            });
        }
        let at_once = c.now;
        let discard = c.discard_edits;
        let edits = || {
            if discard || !lib.edited(id)? {
                Ok(())
            } else {
                Err(conflict("the lyrics were corrected by hand; the corrections would be lost"))
            }
        };
        if self.active_songs().iter().any(|s| s == id) {
            // Still being made, so there is nothing yet that has to stay.
            if c.lyrics.is_some() || c.candidate.is_some() || c.lang.is_some_and(|l| l != song.lang)
            {
                edits()?
            }
            let job = self.answer(id, c, true)?;
            return Ok(FixResult { song: (*lib.require(id)?).clone(), job: Some(job) });
        }

        let one = lock(&self.naming);
        let st = State::read(lib, id)?;
        // Another name for lyrics that somebody uses is no reason to look for others.
        let has_words = song.readiness.lyrics && song.quality.origin != LyricOrigin::Model;
        let Answer { title, artist, lang, info, redo, .. } = self.weigh(
            &song,
            &State { open: None, watch: None, ..st.clone() },
            None,
            c,
            |_, _| has_words,
        )?;
        if redo.is_empty() && (&title, &artist) == (&song.title, &song.artist) {
            // Everything is right.
            lib.save_work(id, SOURCE, &info)?;
            State { open: None, answered: true, ..st }.save(lib, id)?;
            let song = lib.update(id, |s| s.quality.needs_review = false)?;
            publish(self, song.clone());
            return Ok(FixResult { song: (*song).clone(), job: None });
        }
        if !redo.is_empty() {
            edits()?
        }
        if info.choice == Some(LyricsChoice::Heard)
            && redo.contains(&Stage::Lyrics)
            && vocals(lib, &song).is_none()
        {
            return Err(PipelineError::new(
                ErrorCode::FeatureDisabled,
                "the voice has not been separated from the music",
            ));
        }
        lib.remember(id)?;
        let renamed = |s: &mut Song| {
            if s.title != title {
                s.title_reading = None
            }
            if s.artist != artist {
                s.artist_reading = None
            }
            (s.title, s.artist) = (title.clone(), artist.clone());
        };
        // The present lyrics keep what is known about them; the draft gets the answer.
        let old = SourceInfo::read(lib, id)?;
        let named = if redo.is_empty() {
            info.clone()
        } else {
            SourceInfo {
                name: Name::Sure,
                by_user: true,
                title: title.clone(),
                artist: String::new(),
                aliases: info.aliases.clone(),
                ..old
            }
        };
        lib.save_work(id, SOURCE, &named)?;
        let new = lib.update(id, |s| {
            renamed(s);
            if redo.is_empty() {
                s.quality.needs_review = false
            }
        })?;
        // A question that was still open about this song has its answer now.
        State { open: None, answered: true, watch: None, ..st }.save(lib, id)?;
        self.show_review(id, None);
        self.name_jobs(&new, None);
        publish(self, new.clone());
        if redo.is_empty() {
            return Ok(FixResult { song: (*new).clone(), job: None });
        }

        let draft = lib.make_draft(&new)?;
        lib.save_work(&draft.id, SOURCE, &info)?;
        if info.choice == Some(LyricsChoice::Heard) {
            without_models_no_more(lib, id)?
        }
        if let Some(l) = lang {
            lib.update(&draft.id, |s| s.lang = l)?;
        }
        drop(one);
        let mut r = JobRecord::new(JobKind::Reprocess, new.mode, &redo, now());
        (
            r.draft,
            r.at_once,
            r.job.temporary,
            r.job.song_id,
            r.job.title,
            r.job.artist,
            r.job.requested_by,
            r.song_ms,
        ) = (
            true,
            at_once,
            new.temporary,
            Some(id.into()),
            new.title.clone(),
            new.artist.clone(),
            by,
            Some(new.duration_ms),
        );
        r.answered = lib.work::<Option<crate::jobs::Answered>>(id, MODELS)?.flatten();
        Ok(FixResult { song: (*new).clone(), job: Some(self.enqueue(r)?) })
    }

    /// The last step of a correction. Without lyrics that can be used, the song keeps the ones it
    /// has.
    pub(crate) async fn put_in_place(self: &Arc<Self>, j: &Arc<Job>) -> Result<()> {
        if let Some(e) = lock(&j.rec).job.error.clone() {
            return Err(e.into());
        }
        let id = lock(&j.rec)
            .job
            .song_id
            .clone()
            .ok_or_else(|| PipelineError::internal("job without a song"))?;
        if !self.library.require(&draft_of(&id))?.readiness.lyrics {
            let e = if lock(&j.rec).stage(Stage::Transcribe).state == StageState::Skipped
                && !self.can_listen()
            {
                ErrorCode::FeatureDisabled
            } else {
                ErrorCode::LyricsNotFound
            };
            return Err(PipelineError::new(
                e,
                "there are no other lyrics for this song, so it keeps the ones it has",
            ));
        }
        while self.sung_now(&id) && !lock(&j.rec).at_once {
            if !lock(&j.rec).job.notes.contains(&JobNote::AfterSong) {
                self.change(j, true, |r| r.job.notes.push(JobNote::AfterSong))
            }
            tokio::select! { _ = j.cancel.cancelled() => return Err(PipelineError::cancelled()), _ = tokio::time::sleep(LOOK) => {} }
        }
        let p = self.clone();
        let song = blocking(move || {
            let _one = lock(&p.naming);
            p.library.take_draft(&id)
        })
        .await?;
        self.change(j, true, |r| r.job.notes.retain(|n| *n != JobNote::AfterSong));
        publish(self, song);
        Ok(())
    }

    /// Takes back the last correction: title, artist, language and lyrics are as before, with what
    /// had been changed by hand. A correction that is not finished is stopped.
    pub async fn undo_fix(
        self: &Arc<Self>,
        song_id: &str,
        discard_edits: bool,
    ) -> Result<FixResult> {
        self.stop_fixing(song_id).await?;
        let (p, id) = (self.clone(), song_id.to_string());
        blocking(move || p.undo_now(&id, discard_edits)).await
    }
    fn undo_now(self: &Arc<Self>, id: &str, discard: bool) -> Result<FixResult> {
        let lib = &self.library;
        lib.require(id)?;
        if self.active_songs().iter().any(|s| s == id) {
            return Err(conflict("this song is being processed"));
        }
        let _one = lock(&self.naming);
        let former = lib.former(id)?;
        let Some(before) = read_json::<Song>(&former.join(SONG))? else {
            return Err(conflict("there is nothing to undo"));
        };
        let (then, now) = (read_json::<Chart>(&former.join(CHART))?, lib.chart(id).ok());
        if !same_words(then.as_ref(), now.as_ref()) {
            if self.sung_now(id) {
                return Err(conflict("somebody is singing this song"));
            }
            if !discard && lib.edited(id)? {
                return Err(conflict(
                    "the lyrics were corrected by hand since then; the corrections would be lost",
                ));
            }
        }
        copy_words(&former, &lib.dir(id)?)?;
        // Moved by the user, or measured, since then.
        if let (Some(c), Some(now)) = (then, &now)
            && c.offset_ms != now.offset_ms
        {
            lib.save_chart(&Chart { offset_ms: now.offset_ms, ..c })?
        }
        let song = lib.update(id, |s| {
            take_words(s, &before);
            (s.title, s.title_reading, s.artist, s.artist_reading) = (
                before.title.clone(),
                before.title_reading.clone(),
                before.artist.clone(),
                before.artist_reading.clone(),
            );
        })?;
        remove_dir_retry(&former)?;
        if lib.get(&draft_of(id)).is_some() {
            lib.delete(&draft_of(id))?
        }
        self.name_jobs(&song, None);
        publish(self, song.clone());
        Ok(FixResult { song: (*song).clone(), job: None })
    }
    /// Drafts that no job will continue.
    pub(crate) fn sweep_drafts(&self) {
        let used: Vec<String> = self
            .all()
            .iter()
            .filter_map(|j| {
                let r = lock(&j.rec);
                (r.draft && r.job.state != JobState::Done).then(|| r.subject()).flatten()
            })
            .collect();
        for d in self.library.drafts() {
            if !used.contains(&d)
                && let Err(e) = self.library.delete(&d)
            {
                tracing::warn!(draft = %d, error = %e, "an old draft remains")
            }
        }
    }
    /// Someone who may not edit says that the lyrics are wrong.
    pub fn report_song(&self, song_id: &str) -> Result<()> {
        let s = self.library.update(song_id, |s| s.quality.needs_review = true)?;
        publish(self, s);
        Ok(())
    }
}
