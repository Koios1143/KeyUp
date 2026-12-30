//! Before a new song joins the library, the person who added it roughly checks title, artist and
//! lyrics.
//!
//! Nothing waits for the answer. The question is built from what the stages have written so far,
//! once the lyrics are chosen and again after listening, and an answer can come at any time: it
//! changes the files that the stages read and puts the stages that depend on them back in line.
//! What the user confirmed is `Name::Sure` and `by_user`, which no stage overwrites. One-off songs
//! and songs that are in the library already are never asked about; the single exception is a song
//! whose confirmed lyrics turn out not to be what is sung.
//!
//! The first lines of lyrics are for the user only: never log a review, a candidate or an answer.

use super::*;
use crate::jobs::JobRecord;
use kara_core::{
    ConfirmMode, ConfirmRequest, Doubt, ImportJob, LyricSearch, LyricSearchResult, ReviewLyrics,
    SongReview, SourceFailure,
};
use tokio_util::sync::CancellationToken;

/// The same for songs that are in the library.
#[path = "fix.rs"]
mod fix;
pub(super) use fix::take_words;

const REVIEW: &str = "review.json";
/// Results of searches by hand. They stay apart from the others, so that nothing uses them unless
/// the user says so.
const FOUND: &str = "found.json";
const PREVIEW_LINES: usize = 6;
const OTHERS: usize = 12;
/// Results of a search by hand that are downloaded to show their first lines.
const SHOWN: usize = 8;
/// Somebody who types and presses several times causes one request.
const PAUSE: Duration =
    if cfg!(test) { Duration::from_millis(20) } else { Duration::from_millis(400) };
/// Lyrics below this are clearly not what is sung. Usable ones start at about 0.2, see
/// `kara_lyrics::VerifyOptions`.
const CLEARLY_OTHER: f32 = 0.15;

/// Which lyrics: source and id there.
type Ref = (LyricOrigin, String);
type Hit = (LyricCandidate, Option<Sheet>);

/// See [`Pipeline::weigh`].
struct Answer {
    title: String,
    artist: String,
    lang: Option<Lang>,
    info: SourceInfo,
    redo: Vec<Stage>,
    watch: Option<Ref>,
}

/// What is asked about a song and what was answered.
#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    /// The open question.
    open: Option<SongReview>,
    /// Name of the song when the question was written. If it differs now, someone has edited it.
    base: (String, String),
    answered: bool,
    /// Asked a second time because of what was heard. That happens once at most.
    again: bool,
    /// Confirmed lyrics that nothing has been compared with yet.
    watch: Option<Ref>,
    query: Option<String>,
}
impl State {
    fn read(lib: &Library, id: &str) -> Result<Self> {
        Ok(lib.work(id, REVIEW)?.unwrap_or_default())
    }
    fn save(&self, lib: &Library, id: &str) -> Result<()> {
        lib.save_work(id, REVIEW, self)
    }
}

/// Somebody has confirmed the name, so only a person may change it.
pub(crate) fn answered(lib: &Library, id: &str) -> bool {
    SourceInfo::read(lib, id).is_ok_and(|i| i.by_user)
}
/// The user asks for another search, so an earlier choice of lyrics does not count any more.
pub(crate) fn forget_choice(lib: &Library, id: &str) -> Result<()> {
    let info = SourceInfo::read(lib, id)?;
    if info.choice.is_none() {
        return Ok(());
    }
    lib.save_work(id, SOURCE, &SourceInfo { choice: None, ..info })
}
/// A result of a search by hand, with its lyrics if they were downloaded then.
pub(super) fn found_by_hand(
    lib: &Library,
    id: &str,
    origin: LyricOrigin,
    external_id: &str,
) -> Result<Option<Hit>> {
    Ok(lib
        .work::<Vec<Hit>>(id, FOUND)?
        .unwrap_or_default()
        .into_iter()
        .find(|(c, _)| c.origin == origin && c.external_id == external_id))
}

/// Title and artist as the user sees them: nothing if the file said nothing.
fn shown_name(info: &SourceInfo, song: &Song) -> (String, String) {
    let read = info.as_read(song);
    (if info.name(song) == Name::Unknown { String::new() } else { read.title }, read.artist)
}

fn preview(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(PREVIEW_LINES)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Remarks in a title that mean another recording or another singer.
fn versions(title: &str) -> Vec<&'static str> {
    const MARKS: [(&str, &[&str]); 5] = [
        ("live", &["live", "ライブ", "現場", "现场", "演唱會", "演唱会", "라이브"]),
        ("cover", &["cover", "翻唱", "歌ってみた", "커버"]),
        ("remix", &["remix", "リミックス", "리믹스"]),
        ("acoustic", &["acoustic", "unplugged", "不插電", "不插电", "アコースティック"]),
        ("instrumental", &["instrumental", "off vocal", "karaoke", "伴奏", "カラオケ"]),
    ];
    // Only remarks: "Live and Let Go" is a name.
    let remarks = title
        .to_lowercase()
        .split_inclusive(['(', '（', '[', '【', '-', '～', '~'])
        .skip(1)
        .collect::<String>();
    let words: Vec<&str> = remarks.split(|c: char| !c.is_alphanumeric()).collect();
    MARKS
        .iter()
        .filter(|(_, m)| {
            m.iter().any(|m| {
                if m.is_ascii() && !m.contains(' ') {
                    words.contains(m)
                } else {
                    remarks.contains(m)
                }
            })
        })
        .map(|m| m.0)
        .collect()
}

/// The question as things stand. `listened`: the lyrics were compared with the recording.
fn build(
    p: &Pipeline,
    song: &Song,
    st: &State,
    asked: Option<InfoRequest>,
    listened: bool,
    can_transcribe: bool,
) -> Result<SongReview> {
    let lib = &p.library;
    let info = SourceInfo::read(lib, &song.id)?;
    let ev: Evidence = lib.work(&song.id, EVIDENCE)?.unwrap_or_default();
    let sheets: Vec<Sheet> = lib.work(&song.id, SHEETS)?.unwrap_or_default();
    let found = lib.candidates(&song.id)?;
    let sung = lib.work::<Heard>(&song.id, HEARD)?.filter(|h| h.chars() >= 8);
    let heard = listened && sung.is_some();
    let read = info.as_read(song);
    let (title, artist) = shown_name(&info, song);
    let entry =
        |s: &Sheet| found.iter().find(|c| c.origin == s.origin && c.external_id == s.external_id);
    let chart = lib.chart(&song.id).ok().filter(|c| !c.lines.is_empty());

    let used = sheets.iter().find(|s| {
        s.origin == ev.origin && s.external_id == ev.external_id.as_deref().unwrap_or_default()
    });
    // Before listening: the ones that will be used if nothing speaks against them.
    let likely = || {
        let off = |s: &Sheet| s.duration_ms.map_or(5000, |d| d.abs_diff(song.duration_ms));
        let own = |s: &Sheet| matches!(s.origin, LyricOrigin::User | LyricOrigin::Embedded);
        sheets.iter().filter(|s| !s.text.trim().is_empty()).min_by_key(|s| {
            (
                !own(s),
                !s.same_artist && off(s) > SAME_LENGTH_MS,
                off(s) / 3000,
                !s.has_word_sync,
                !s.has_line_sync,
            )
        })
    };
    let sheet =
        if listened || song.mode == ImportMode::Simple { used } else { used.or_else(likely) };
    let first = |l: &[Line]| {
        l.iter().filter(|l| l.end_ms > l.start_ms && !l.background).map(|l| l.start_ms).min()
    };
    let lyrics = match sheet {
        Some(s) => {
            let made = p.lyrics.lines(s, pick_lang(song.lang, s)).unwrap_or_default();
            // Times in the chart are those of this recording.
            let start = chart
                .as_ref()
                .filter(|_| used.is_some())
                .and_then(|c| first(&c.lines))
                .or_else(|| first(&made).filter(|_| s.has_line_sync || s.has_word_sync))
                .filter(|t| *t < song.duration_ms);
            let c = entry(s);
            Some(ReviewLyrics {
                origin: s.origin,
                external_id: s.external_id.clone(),
                title: c.map_or_else(|| read.title.clone(), |c| c.title.clone()),
                artist: c.map_or_else(|| read.artist.clone(), |c| c.artist.clone()),
                duration_ms: s.duration_ms.or(c.and_then(|c| c.duration_ms)),
                lines: s.text.lines().filter(|l| !l.trim().is_empty()).count() as u32,
                first_line_ms: start,
                preview: preview(&s.text),
                has_line_sync: s.has_line_sync,
                has_word_sync: s.has_word_sync,
                has_translation: made.iter().any(|l| !l.translations.is_empty()),
                match_score: c.and_then(|c| c.match_score),
            })
        }
        None => chart.as_ref().filter(|_| listened && ev.origin == LyricOrigin::Model).map(|c| {
            ReviewLyrics {
                origin: LyricOrigin::Model,
                external_id: String::new(),
                title: read.title.clone(),
                artist: read.artist.clone(),
                duration_ms: None,
                lines: c.lines.len() as u32,
                first_line_ms: first(&c.lines),
                preview: preview(
                    &c.lines
                        .iter()
                        .map(|l| l.tokens.iter().map(|t| t.text.as_str()).collect::<String>())
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                has_line_sync: true,
                has_word_sync: true,
                has_translation: false,
                match_score: None,
            }
        }),
    };

    let mut others: Vec<LyricCandidate> = found
        .iter()
        .filter(|c| {
            lyrics.as_ref().is_none_or(|l| l.origin != c.origin || l.external_id != c.external_id)
        })
        .cloned()
        .collect();
    others.sort_by(|a, b| b.match_score.unwrap_or(0.0).total_cmp(&a.match_score.unwrap_or(0.0)));
    others.truncate(OTHERS);
    for c in &mut others {
        if let Some(s) =
            sheets.iter().find(|s| s.origin == c.origin && s.external_id == c.external_id)
        {
            c.preview = preview(&s.text)
        }
    }

    let name = info.name(song);
    // Title, artist and length agree with a database: only listening could tell more.
    let agreed = name == Name::Guessed
        && info.about.as_ref().is_some_and(|q| name_found(p, &info, q, &read, &found).is_some());
    let guesses = match asked {
        Some(a) if name != Name::Sure || song.artist.trim().is_empty() => a.guesses,
        _ if name != Name::Sure => choices(p, song, &info, &found).guesses,
        _ => vec![],
    };
    let fits =
        heard && matches!(ev.verdict, Some(Verdict::Accept | Verdict::Patch)) && !ev.doubtful;
    let mut doubts = vec![];
    let mut doubt = |d: Doubt, is: bool| {
        if is {
            doubts.push(d)
        }
    };
    doubt(Doubt::TitleUnsure, name != Name::Sure && !agreed);
    doubt(
        Doubt::ArtistUnsure,
        !info.by_user && (read.artist.trim().is_empty() || name != Name::Sure && !agreed),
    );
    // Until something has listened, it is only not known yet.
    let last_word = listened || song.mode == ImportMode::Simple || !can_transcribe;
    let wordless = ev.wordless && lyrics.is_none();
    doubt(Doubt::NoVoice, wordless);
    doubt(
        Doubt::LangUnsure,
        !wordless
            && info.lang.is_none()
            && if let Some(d) = &ev.lang {
                !d.certain
            } else {
                last_word && song.lang == Lang::Unknown
            },
    );
    doubt(
        Doubt::NoLyrics,
        !wordless && lyrics.as_ref().is_none_or(|l| l.origin == LyricOrigin::Model),
    );
    if let Some(l) = lyrics
        .as_ref()
        .filter(|l| !fits && !matches!(l.origin, LyricOrigin::Model | LyricOrigin::User))
    {
        // A song that is much shorter than its lyrics was cut, such as a TV size. That is normal.
        let differs = l.duration_ms.is_some_and(|d| {
            song.duration_ms > d + 10_000
                || song.duration_ms + 5000 < d
                    && u64::from(song.duration_ms) * 10 >= u64::from(d) * 7
        });
        doubt(Doubt::LengthDiffers, differs);
        doubt(Doubt::LowMatch, heard && (ev.doubtful || ev.verdict == Some(Verdict::Reject)));
        let mut known = versions(&read.title);
        known.extend(info.about.iter().flat_map(|q| versions(&q.title)));
        let someone_else = !read.artist.trim().is_empty()
            && !l.artist.trim().is_empty()
            && l.origin != LyricOrigin::Embedded
            && !p.lyrics.same_artist(&read.artist, &l.artist);
        doubt(
            Doubt::OtherVersion,
            someone_else || versions(&l.title).iter().any(|v| !known.contains(v)),
        );
    }
    Ok(SongReview {
        query: st.query.clone().unwrap_or_else(|| format!("{title} {artist}").trim().to_string()),
        file_name: info.file_name.clone(),
        first_voice_ms: sung.and_then(|h| h.segments.iter().map(|s| s.start_ms).min()),
        duet_model: duet_model(p, song, chart.as_ref().map_or(&[], |c| &c.lines))?,
        title,
        artist,
        lang: song.lang,
        duration_ms: song.duration_ms,
        lyrics,
        others,
        guesses,
        heard,
        doubts,
        can_transcribe,
        original: song
            .stems
            .get(StemKind::Original.key())
            .or_else(|| song.stems.get(StemKind::Instrumental.key()))
            .map(|a| a.path.clone()),
    })
}

/// Whether what was heard clearly speaks against the lyrics that the user has confirmed. `None` if
/// it cannot be told.
fn contradicted(lib: &Library, id: &str, confirmed: &Ref) -> Result<Option<bool>> {
    // A weak recogniser proves nothing.
    if !lib.work::<Heard>(id, HEARD)?.is_some_and(|h| h.chars() >= 8 && h.quality == Quality::High)
    {
        return Ok(None);
    }
    let ev: Evidence = lib.work(id, EVIDENCE)?.unwrap_or_default();
    if ev.origin == confirmed.0 && ev.external_id.as_deref().unwrap_or_default() == confirmed.1 {
        return Ok(Some(ev.verdict == Some(Verdict::Reject)));
    }
    let score = lib
        .candidates(id)?
        .into_iter()
        .find(|c| c.origin == confirmed.0 && c.external_id == confirmed.1)
        .and_then(|c| c.match_score);
    // Another copy of the same words is no reason to ask.
    Ok(Some(score.is_some_and(|s| s < CLEARLY_OTHER || ev.origin == LyricOrigin::Model)))
}

/// The lyrics that were found under the old name also belong to the new one, so they need no new
/// search.
fn still_fits(p: &Pipeline, open: &SongReview, title: &str, artist: &str) -> bool {
    let Some(l) = &open.lyrics else { return false };
    match l.origin {
        LyricOrigin::User | LyricOrigin::Embedded => true,
        LyricOrigin::Model | LyricOrigin::None => false,
        _ => {
            open.heard
                && !open
                    .doubts
                    .iter()
                    .any(|d| matches!(d, Doubt::LowMatch | Doubt::ChangedAfterConfirm))
                || p.lyrics.title_fit(title, &l.title) >= 0.75
                    && (artist.is_empty() || p.lyrics.same_artist(artist, &l.artist))
        }
    }
}

impl Pipeline {
    // ---- asking ----
    /// Writes the question about a new song, or writes it again. Leaves the song alone if there is
    /// nothing to ask. `last`: nothing more will be found out for now.
    pub(crate) async fn ask(self: &Arc<Self>, j: &Arc<Job>, id: &str, listened: bool, last: bool) {
        if let Err(e) = self.try_ask(j, id, listened, last).await {
            tracing::warn!(song = id, error = %e, "cannot ask for confirmation")
        }
    }
    async fn try_ask(
        self: &Arc<Self>,
        j: &Arc<Job>,
        id: &str,
        listened: bool,
        last: bool,
    ) -> Result<()> {
        let Some(song) = self.library.get(id) else { return Ok(()) };
        let passive = lock(&j.rec).passive;
        let st = State::read(&self.library, id)?;
        let settled = |s: &Song, st: &State| if passive { st.answered } else { s.confirmed };
        let again = settled(&song, &st);
        if again {
            // The recording may say otherwise, but nobody is asked a third time.
            let (true, false, Some(w)) = (listened, st.again, &st.watch) else { return Ok(()) };
            match contradicted(&self.library, id, w)? {
                None => return Ok(()),
                Some(false) => {
                    let _one = lock(&self.naming);
                    return State { watch: None, ..State::read(&self.library, id)? }
                        .save(&self.library, id);
                }
                Some(true) => {}
            }
        }
        let mode = if passive { ConfirmMode::Always } else { self.settings().confirm };
        if mode == ConfirmMode::Never && !again {
            return self.settle(id);
        }
        let can = song.mode == ImportMode::Full
            && self.engine.capabilities().await.transcribe != Quality::None;
        let asked = {
            let r = lock(&j.rec);
            r.job.needs_info.clone()
        }
        .or_else(|| {
            st.open
                .as_ref()
                .filter(|r| !r.guesses.is_empty())
                .map(|r| InfoRequest { guesses: r.guesses.clone() })
        });
        let watch = st.watch.clone();
        let (p, s) = (self.clone(), song.clone());
        let mut review = blocking(move || build(&p, &s, &st, asked, listened, can)).await?;
        if again {
            review.doubts.push(Doubt::ChangedAfterConfirm)
        }

        let _one = lock(&self.naming);
        // The answer may have come while the question was being written.
        let Some(now) = self.library.get(id) else { return Ok(()) };
        let st = State::read(&self.library, id)?;
        if settled(&now, &st) != again || again && st.watch != watch {
            return Ok(());
        }
        if now.title != song.title || now.artist != song.artist {
            (review.title, review.artist) = shown_name(&SourceInfo::read(&self.library, id)?, &now)
        }
        if let Some(q) = &st.query {
            review.query = q.clone()
        }
        // Whoever has named the song already is only asked about the rest.
        let named = {
            let r = lock(&j.rec);
            r.named && !again
        };
        let quiet = review.doubts.is_empty() && (mode == ConfirmMode::Unsure || named);
        if quiet && last {
            return self.settle(id);
        }
        let st = State {
            open: (!quiet).then_some(review),
            base: (now.title.clone(), now.artist.clone()),
            again,
            watch: if again { None } else { st.watch.clone() },
            ..st
        };
        st.save(&self.library, id)?;
        self.show_review(id, st.open.as_ref());
        Ok(())
    }
    /// At the end of a job, whatever became of it: a song that is there has to be asked about, or
    /// it would stay hidden.
    pub(crate) async fn ask_at_end(self: &Arc<Self>, j: &Arc<Job>) {
        let Some(id) = lock(&j.rec).job.song_id.clone() else { return };
        let Some(song) = self.library.get(&id).filter(|s| s.readiness.playable) else { return };
        let passive = lock(&j.rec).passive;
        if song.confirmed && !passive {
            return;
        }
        match State::read(&self.library, &id) {
            Ok(s) if passive && s.answered => return,
            Ok(s) if s.open.is_some() => return self.show_review(&id, s.open.as_ref()),
            _ => {}
        }
        let listened = self.library.work::<Evidence>(&id, EVIDENCE).is_ok_and(|e| {
            e.is_some_and(|e| e.verdict.is_some() || e.origin == LyricOrigin::Model)
        });
        self.ask(j, &id, listened, true).await
    }
    /// The song joins the library without a question.
    fn settle(&self, id: &str) -> Result<()> {
        let st = State::read(&self.library, id)?;
        if st.open.is_some() {
            State { open: None, ..st }.save(&self.library, id)?
        }
        self.show_review(id, None);
        if self.library.require(id)?.confirmed {
            return Ok(());
        }
        let s = self.library.update(id, |s| s.confirmed = true)?;
        publish(self, s);
        Ok(())
    }
    /// Puts the question on the jobs of the people who asked for the song, one each. Work for
    /// another computer only sends an event; that computer reads it with [`Pipeline::review`].
    pub(crate) fn show_review(&self, id: &str, open: Option<&SongReview>) {
        let again = |r: &&SongReview| r.doubts.contains(&Doubt::ChangedAfterConfirm);
        // Nobody here is asked about a song that is in the library, whatever another computer wants
        // to know.
        let here = open.filter(|r| again(r) || self.library.get(id).is_some_and(|s| !s.confirmed));
        let import = |r: &JobRecord| matches!(r.what, JobKind::Import { .. });
        let mut mine: Vec<(f64, Arc<Job>)> = self
            .all()
            .into_iter()
            .filter_map(|j| {
                let r = lock(&j.rec);
                let at = (r.job.song_id.as_deref() == Some(id)).then_some(r.job.created_at);
                drop(r);
                Some((at?, j))
            })
            .collect();
        mine.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.seq.cmp(&a.1.seq)));
        let any = mine.iter().any(|(_, j)| import(&lock(&j.rec)));
        let mut asked: Vec<Option<String>> = vec![];
        for (_, j) in mine {
            let (want, passive, differs) = {
                let r = lock(&j.rec);
                let carries = !r.passive
                    && (import(&r) || !any && asked.is_empty())
                    && !asked.contains(&r.job.requested_by);
                if carries {
                    asked.push(r.job.requested_by.clone())
                }
                let want = here.filter(|_| carries);
                (want, r.passive, r.job.review.as_ref() != want)
            };
            if passive || differs {
                self.change(&j, true, |r| r.job.review = want.cloned())
            }
        }
    }
    /// The open question about the song of a job, also of a job for another computer.
    pub fn review(&self, job: &str) -> Option<SongReview> {
        let song = lock(&self.job(job).ok()?.rec).job.song_id.clone()?;
        State::read(&self.library, &song).ok()?.open
    }
    /// Another name was found or typed in: the question shows it too.
    pub(crate) fn rename_review(&self, song: &Song, ask: Option<&InfoRequest>) {
        if !self.all().iter().any(|j| {
            let r = lock(&j.rec);
            r.job.song_id.as_deref() == Some(&song.id) && (r.job.review.is_some() || r.passive)
        }) {
            return;
        }
        let (Ok(st), Ok(info)) =
            (State::read(&self.library, &song.id), SourceInfo::read(&self.library, &song.id))
        else {
            return;
        };
        let Some(mut open) = st.open.clone() else { return };
        (open.title, open.artist) = shown_name(&info, song);
        if let Some(a) = ask {
            open.guesses = a.guesses.clone()
        }
        let st = State { open: Some(open), base: (song.title.clone(), song.artist.clone()), ..st };
        if let Err(e) = st.save(&self.library, &song.id) {
            tracing::warn!(song = %song.id, error = %e, "cannot update the question")
        }
        self.show_review(&song.id, st.open.as_ref());
    }
    /// Unconfirmed songs from before a restart can still be answered, even if their job is gone.
    pub(crate) fn recover_reviews(self: &Arc<Self>) {
        for s in self.library.unconfirmed() {
            let mine: Vec<Arc<Job>> = self
                .all()
                .into_iter()
                .filter(|j| lock(&j.rec).job.song_id.as_deref() == Some(&s.id))
                .collect();
            if mine.iter().any(|j| !lock(&j.rec).finished()) {
                continue;
            }
            let j = match mine.into_iter().next() {
                Some(j) => j,
                None => {
                    let mut r = JobRecord::new(JobKind::Reprocess, s.mode, &[], now());
                    (r.job.song_id, r.job.title, r.job.artist, r.job.requested_by) =
                        (Some(s.id.clone()), s.title.clone(), s.artist.clone(), s.added_by.clone());
                    (r.job.state, r.job.progress, r.job.finished_at, r.song_ms, r.job.created_at) =
                        (JobState::Done, 1.0, Some(now()), Some(s.duration_ms), s.added_at);
                    match self.keep_record(r) {
                        Ok(j) => j,
                        Err(e) => {
                            tracing::warn!(song = %s.id, error = %e, "cannot ask for confirmation");
                            continue;
                        }
                    }
                }
            };
            let p = self.clone();
            tokio::spawn(async move { p.ask_at_end(&j).await });
        }
    }
    /// A song that was only for one time is now meant to stay, so it is new to the library.
    pub(crate) fn joins_library(&self, id: &str) -> Result<()> {
        if self.settings().confirm != ConfirmMode::Never && !answered(&self.library, id) {
            publish(self, self.library.update(id, |s| s.confirmed = false)?)
        }
        Ok(())
    }

    // ---- answering ----
    /// Something could listen to a song with the present settings, even if its models have to be
    /// downloaded first.
    fn can_listen(&self) -> bool {
        // Never waits in fact, and a wrong guess only leads to a question later.
        futures_util::FutureExt::now_or_never(self.engine.capabilities())
            .is_none_or(|c| c.transcribe != Quality::None)
    }
    /// What an answer means for a song. `shown`: the question as the user saw it. `fits`: the
    /// lyrics in use also belong to this title and artist, so that another name needs no new
    /// search.
    fn weigh(
        &self,
        song: &Song,
        st: &State,
        shown: Option<&SongReview>,
        c: ConfirmRequest,
        fits: impl Fn(&str, &str) -> bool,
    ) -> Result<Answer> {
        let trim = |v: Option<String>| v.map(|v| v.trim().to_string());
        let (title, artist, text) =
            (trim(c.title), trim(c.artist), c.lyrics.filter(|t| !t.trim().is_empty()));
        if title.as_deref() == Some("") {
            return Err(PipelineError::invalid("no title"));
        }
        if [&title, &artist].into_iter().flatten().any(|v| v.chars().count() > 300) {
            return Err(PipelineError::invalid("the name is too long"));
        }
        if text.is_some() && c.candidate.is_some() {
            return Err(PipelineError::invalid("either lyrics or a candidate"));
        }
        if let Some(t) = &text {
            self.check_lyrics(t)?
        }
        let lib = &self.library;
        let sid = &song.id;
        let old = SourceInfo::read(lib, sid)?;
        // Someone may have edited the name after the question was written.
        let title = title.unwrap_or_else(|| match shown {
            Some(r) if song.title == st.base.0 => r.title.clone(),
            _ => song.title.clone(),
        });
        if title.trim().is_empty() {
            return Err(PipelineError::invalid("the title is not known, so it has to be given"));
        }
        let artist = match (artist, shown) {
            (Some(a), _) => a,
            (None, Some(r)) if song.artist == st.base.1 => {
                if r.artist.trim().is_empty() && !song.confirmed {
                    return Err(PipelineError::invalid(
                        "the artist is not known: give one, or an empty text for none",
                    ));
                }
                r.artist.clone()
            }
            _ => song.artist.clone(),
        };
        let lang = c.lang.filter(|l| *l != Lang::Unknown && *l != song.lang);

        let current: Option<Ref> = match shown {
            Some(r) => r.lyrics.as_ref().map(|l| (l.origin, l.external_id.clone())),
            None => lib
                .work::<Evidence>(sid, EVIDENCE)?
                .filter(|e| e.origin != LyricOrigin::None)
                .map(|e| (e.origin, e.external_id.unwrap_or_default())),
        };
        let choice = match (text, c.candidate) {
            (Some(text), _) => Some(LyricsChoice::Text { text }),
            (_, Some(c))
                if current.as_ref().is_some_and(|x| x.0 == c.origin && x.1 == c.external_id) =>
            {
                None
            }
            (_, Some(c)) if c.origin == LyricOrigin::Model => {
                if song.mode == ImportMode::Simple || !self.can_listen() {
                    return Err(PipelineError::new(
                        ErrorCode::FeatureDisabled,
                        "nothing can listen to this song",
                    ));
                }
                Some(LyricsChoice::Heard)
            }
            (_, Some(c)) => {
                let mut all = lib.candidates(sid)?;
                if !all.iter().any(|x| x.origin == c.origin && x.external_id == c.external_id) {
                    all.insert(
                        0,
                        found_by_hand(lib, sid, c.origin, &c.external_id)?
                            .ok_or_else(|| PipelineError::not_found("lyrics"))?
                            .0,
                    );
                    lib.save_candidates(sid, &all)?;
                }
                Some(LyricsChoice::Candidate { origin: c.origin, external_id: c.external_id })
            }
            _ => None,
        };
        let read = old.as_read(song);
        let renamed = title != read.title || artist != read.artist;
        let search = choice.is_none() && renamed && old.choice.is_none() && !fits(&title, &artist);

        let mut redo = vec![];
        if choice.is_some() || search || lang.is_some() && song.mode == ImportMode::Simple {
            redo.extend(BY_NAME)
        }
        if lang.is_some() {
            redo.extend([Stage::Verify, Stage::Align, Stage::Package]);
            if heard_in(lib, sid)?.is_some_and(|h| Some(h) != lang) {
                redo.push(Stage::Transcribe)
            }
        }
        // Without models at first, or told to leave it.
        if choice == Some(LyricsChoice::Heard) && lib.work::<Heard>(sid, HEARD)?.is_none() {
            redo.push(Stage::Transcribe)
        }
        let watch = match &choice {
            Some(LyricsChoice::Candidate { origin, external_id }) => {
                Some((*origin, external_id.clone()))
            }
            Some(LyricsChoice::Text { .. }) => Some((LyricOrigin::User, String::new())),
            Some(LyricsChoice::Heard) => None,
            None if search => None,
            None => current
                .filter(|c| c.0 != LyricOrigin::Model && shown.is_some_and(|r| !r.heard))
                .or(st.watch.clone()),
        }
        .filter(|_| song.mode == ImportMode::Full && !st.again);

        let aliases = if names::same(&old.title, &title) { old.aliases.clone() } else { vec![] };
        let (own, keep) =
            if choice.is_some() { (None, false) } else { (old.own.clone(), old.keep) };
        let info = SourceInfo {
            name: Name::Sure,
            by_user: true,
            title: title.clone(),
            artist: String::new(),
            aliases,
            own,
            keep,
            choice: choice.or(old.choice.clone()),
            lang: lang.or(old.lang),
            ..old
        };
        Ok(Answer { title, artist, lang, info, redo, watch })
    }
    /// The user has checked the song. Fields that are missing are right as they were shown. `id` is
    /// a job or a song. Changes only repeat the stages that depend on them, in the running job or
    /// in a new one, which is returned. Saying it twice does no harm.
    pub fn confirm(self: &Arc<Self>, id: &str, c: ConfirmRequest) -> Result<ImportJob> {
        self.answer(id, c, false)
    }
    /// `any`: also for one-off songs, about which nobody is asked.
    fn answer(self: &Arc<Self>, id: &str, c: ConfirmRequest, any: bool) -> Result<ImportJob> {
        let (sid, by) = self.song_of(id)?;
        let lib = &self.library;
        let for_other = self.all().iter().any(|j| {
            let r = lock(&j.rec);
            r.passive && r.job.song_id.as_deref() == Some(&sid)
        });

        let one = lock(&self.naming);
        let song = lib.require(&sid)?;
        if song.temporary && !for_other && !any {
            return Err(PipelineError::new(
                ErrorCode::Conflict,
                "one-off songs need no confirmation",
            ));
        }
        let st = State::read(lib, &sid)?;
        let open = st.open.as_ref();
        let Answer { title, artist, lang, info, redo, watch } =
            self.weigh(&song, &st, open, c, |t, a| {
                open.is_some_and(|r| still_fits(self, r, t, a))
            })?;
        let listen = info.choice == Some(LyricsChoice::Heard);
        // Listening needs the voice on its own.
        if listen {
            without_models_no_more(lib, &sid)?
        }
        let separate = listen && vocals(lib, &song).is_none();
        let mut redo = redo;
        if separate {
            redo.extend([Stage::Separate, Stage::Transcribe])
        }
        lib.save_work(&sid, SOURCE, &info)?;
        // First the work, then the name: if the program ends in between, the question is still
        // there.
        let mut working = None;
        for j in self.all() {
            let mut mine = false;
            self.change(&j, true, |r| {
                if !r.finished() && !r.draft && r.job.song_id.as_deref() == Some(&sid) {
                    mine = true;
                    // Going without was the answer to another question.
                    if listen {
                        r.do_with_models()
                    }
                    if lang.is_some() && r.stage(Stage::Transcribe).state == StageState::Running {
                        r.redo.push(Stage::Transcribe)
                    }
                    // Stages that have not started yet read the answer anyway.
                    let due = |r: &JobRecord, s| match r.stage(s).state {
                        StageState::Pending => false,
                        StageState::Running => s != Stage::Separate,
                        _ => true,
                    };
                    for s in &redo {
                        if !r.redo.contains(s) && due(r, *s) {
                            r.redo.push(*s)
                        }
                    }
                }
            });
            if mine {
                working = Some(j)
            }
        }
        let new = lib.update(&sid, |s| {
            if s.title != title {
                s.title_reading = None
            }
            if s.artist != artist {
                s.artist_reading = None
            }
            (s.title, s.artist, s.confirmed) = (title, artist, true);
            if let Some(l) = lang {
                s.lang = l
            }
        })?;
        State { open: None, answered: true, watch, ..st }.save(lib, &sid)?;
        self.show_review(&sid, None);
        self.name_jobs(&new, None);
        drop(one);
        publish(self, new.clone());

        if let Some(j) = working {
            return Ok(lock(&j.rec).job.clone());
        }
        if !redo.is_empty() {
            let passive = self.job(id).is_ok_and(|j| lock(&j.rec).passive);
            return self.song_job_for(&sid, JobKind::Reprocess, new.mode, &redo, by, None, passive);
        }
        self.get(id).or_else(|_| {
            self.list()
                .into_iter()
                .find(|j| j.song_id.as_deref() == Some(&sid))
                .ok_or_else(|| PipelineError::not_found("import"))
        })
    }
    /// The song was checked elsewhere, together with everything that depends on it: only takes the
    /// name.
    pub fn accept(&self, song_id: &str, title: &str, artist: &str) -> Result<()> {
        let _one = lock(&self.naming);
        let lib = &self.library;
        let (st, old) = (State::read(lib, song_id)?, SourceInfo::read(lib, song_id)?);
        lib.save_work(
            song_id,
            SOURCE,
            &SourceInfo {
                name: Name::Sure,
                by_user: true,
                title: title.into(),
                artist: String::new(),
                ..old
            },
        )?;
        let song = lib.update(song_id, |s| {
            if s.title != title {
                s.title_reading = None
            }
            if s.artist != artist {
                s.artist_reading = None
            }
            (s.title, s.artist, s.confirmed) = (title.into(), artist.into(), true);
        })?;
        State { open: None, answered: true, ..st }.save(lib, song_id)?;
        self.show_review(song_id, None);
        self.name_jobs(&song, None);
        publish(self, song);
        Ok(())
    }
    /// Whether an answer only repeats what was read. Then the name is certain now, and nothing has
    /// to be done again.
    pub(crate) fn same_name(&self, id: &str, title: &str, artist: &str) -> Result<bool> {
        let _one = lock(&self.naming);
        let (info, song) = (SourceInfo::read(&self.library, id)?, self.library.require(id)?);
        let read = info.as_read(&song);
        if read.title != title || read.artist != artist {
            return Ok(false);
        }
        self.library.save_work(
            id,
            SOURCE,
            &SourceInfo { name: Name::Sure, title: title.into(), artist: String::new(), ..info },
        )?;
        let s = self.library.update(id, |s| s.artist = artist.into())?;
        self.name_jobs(&s, None);
        publish(self, s);
        Ok(true)
    }
    /// The person who asked for the song has named it. What remains of an open question is about
    /// the lyrics.
    pub(crate) fn name_settled(&self, id: &str) -> Result<()> {
        let _one = lock(&self.naming);
        self.library.save_work(
            id,
            SOURCE,
            &SourceInfo { by_user: true, ..SourceInfo::read(&self.library, id)? },
        )?;
        let st = State::read(&self.library, id)?;
        let Some(mut open) = st.open.clone() else { return Ok(()) };
        open.doubts.retain(|d| !matches!(d, Doubt::TitleUnsure | Doubt::ArtistUnsure));
        open.guesses.clear();
        let st = State { open: Some(open).filter(|o| !o.doubts.is_empty()), ..st };
        st.save(&self.library, id)?;
        self.show_review(id, st.open.as_ref());
        Ok(())
    }
    /// The answer in its earlier form, see [`Pipeline::set_info`]: always looks for the lyrics
    /// again.
    pub fn answer_info(
        self: &Arc<Self>,
        id: &str,
        title: &str,
        artist: &str,
        lang: Option<Lang>,
        lyrics: Option<String>,
    ) -> Result<ImportJob> {
        if let Some(j) = self.answer_name(id, title, artist, lang, lyrics.as_deref())? {
            return Ok(j);
        }
        let (sid, _) = self.song_of(id)?;
        let j = self.set_info(id, title, artist, lang, lyrics)?;
        let _one = lock(&self.naming);
        let song = self.library.require(&sid)?;
        if song.confirmed && !lock(&self.job(&j.id)?.rec).passive {
            return Ok(j);
        }
        self.library.save_work(
            &sid,
            SOURCE,
            &SourceInfo { by_user: true, ..SourceInfo::read(&self.library, &sid)? },
        )?;
        State { open: None, answered: true, watch: None, ..State::read(&self.library, &sid)? }
            .save(&self.library, &sid)?;
        self.settle(&sid)?;
        self.get(&j.id)
    }

    // ---- searching ----
    /// Lyrics for a song from all sources, for choosing by hand: with `query` exactly as it was
    /// typed, otherwise by title and artist. Changes nothing but the keyword that is shown;
    /// [`Pipeline::confirm`] uses a result. A new search ends an earlier one for the same song.
    pub async fn search_lyrics(
        self: &Arc<Self>,
        id: &str,
        s: LyricSearch,
    ) -> Result<LyricSearchResult> {
        let clean = |v: Option<String>| v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let (query, title, artist) = (clean(s.query), clean(s.title), clean(s.artist));
        if [&query, &title, &artist].into_iter().flatten().any(|v| v.chars().count() > 200) {
            return Err(PipelineError::invalid("the keyword is too long"));
        }
        let (sid, _) = self.song_of(id)?;
        let mine = Search::begin(self, &sid);
        let cancel = mine.cancel.clone();
        let song = self.library.require(&sid)?;
        let read = SourceInfo::read(&self.library, &sid)?.as_read(&song);
        let base = LyricQuery {
            duration_ms: song.duration_ms,
            lang: song.lang,
            providers: self.settings().lyric_providers,
            only: vec![],
            ..Default::default()
        };
        let q = match query {
            Some(q) => LyricQuery { title: q, exact: true, ..base },
            None => LyricQuery {
                title: title.unwrap_or(read.title),
                artist: artist.unwrap_or(read.artist),
                album: song.album.clone(),
                ..base
            },
        };
        let words = format!("{} {}", q.title, q.artist).trim().to_string();
        tokio::select! { _ = cancel.cancelled() => return Err(PipelineError::cancelled()), _ = tokio::time::sleep(PAUSE) => {} }
        self.show_query(&sid, words)?;
        // With no sources in the settings nothing is searched by itself. Somebody who types a
        // keyword wants results, so an empty list means the usual sources here.
        let found = self.lyrics.search_each(&q, &cancel).await?;
        let failed = found
            .errors
            .iter()
            .map(|(origin, code)| SourceFailure { origin: *origin, code: *code })
            .collect();
        let mut hits: Vec<Hit> = found.candidates.into_iter().map(|c| (c, None)).collect();
        let rest = hits.split_off(hits.len().min(SHOWN));
        let mut hits: Vec<Hit> = stream::iter(hits).map(|(mut c, _)| {
            let cancel = &cancel;
            async move {
                let got = tokio::time::timeout(Duration::from_secs(8), self.lyrics.fetch(&c, cancel)).await;
                let s = got.ok().and_then(|r| r.inspect_err(|e| tracing::debug!(error = %e, origin = ?c.origin, "lyrics not fetched")).ok());
                if let Some(s) = &s { (c.preview, c.has_line_sync, c.has_word_sync, c.duration_ms) = (preview(&s.text), s.has_line_sync, s.has_word_sync, c.duration_ms.or(s.duration_ms)) }
                (c, s)
            }
        }).buffered(3).collect().await;
        if cancel.is_cancelled() {
            return Err(PipelineError::cancelled());
        }
        hits.extend(rest);
        let candidates = hits.iter().map(|x| x.0.clone()).collect();
        // Someone may go back to the results of the search before.
        let _one = lock(&self.naming);
        for x in self.library.work::<Vec<Hit>>(&sid, FOUND)?.unwrap_or_default() {
            if hits.len() < 60
                && !hits
                    .iter()
                    .any(|a| a.0.origin == x.0.origin && a.0.external_id == x.0.external_id)
            {
                hits.push(x)
            }
        }
        self.library.save_work(&sid, FOUND, &hits)?;
        Ok(LyricSearchResult { candidates, failed })
    }
    fn show_query(&self, id: &str, words: String) -> Result<()> {
        let _one = lock(&self.naming);
        let mut st = State::read(&self.library, id)?;
        if let Some(o) = &mut st.open {
            o.query = words.clone()
        }
        st.query = Some(words);
        st.save(&self.library, id)?;
        if st.open.is_some() {
            self.show_review(id, st.open.as_ref())
        }
        Ok(())
    }

    // ---- giving up ----
    /// The user does not want the song of this import: stops the job and deletes the song, unless
    /// it is in the library already or somebody else has asked for it too. Then it is the same as
    /// [`Pipeline::cancel`].
    pub async fn discard(&self, id: &str) -> Result<()> {
        let j = self.job(id)?;
        let (song, by) = {
            let r = lock(&j.rec);
            (r.job.song_id.clone(), r.job.requested_by.clone())
        };
        let Some(song) = song.and_then(|s| self.library.get(&s)).filter(|s| !s.confirmed) else {
            return self.cancel(id);
        };
        let jobs: Vec<Arc<Job>> = self
            .all()
            .into_iter()
            .filter(|j| lock(&j.rec).job.song_id.as_deref() == Some(&song.id))
            .collect();
        if jobs.iter().any(|o| {
            let r = lock(&o.rec);
            matches!(r.what, JobKind::Import { .. }) && r.job.requested_by != by
        }) {
            return self.cancel(id);
        }
        let running: Vec<bool> = jobs.iter().map(|j| !lock(&j.rec).finished()).collect();
        self.delete_song(&song.id).await?;
        for (j, running) in jobs.into_iter().zip(running) {
            if !running {
                self.cancel(&j.id)?;
                continue;
            }
            // Tried again, it starts from the beginning.
            self.change(&j, true, |r| {
                (r.job.song_id, r.job.review, r.ready_sent) = (None, None, false);
                for s in &mut r.job.stages {
                    (s.state, s.progress) = (StageState::Pending, 0.0)
                }
            });
        }
        Ok(())
    }
}

/// A search by hand that is running, one per song.
struct Search<'a> {
    p: &'a Pipeline,
    song: String,
    number: u64,
    cancel: CancellationToken,
}
impl<'a> Search<'a> {
    fn begin(p: &'a Pipeline, song: &str) -> Self {
        let (number, cancel) = (p.next_number(), CancellationToken::new());
        if let Some((_, old)) = lock(&p.searches).insert(song.to_string(), (number, cancel.clone()))
        {
            old.cancel()
        }
        Self { p, song: song.to_string(), number, cancel }
    }
}
impl Drop for Search<'_> {
    fn drop(&mut self) {
        let mut all = lock(&self.p.searches);
        if all.get(&self.song).is_some_and(|s| s.0 == self.number) {
            all.remove(&self.song);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::versions;
    #[test]
    fn remarks_that_mean_another_version() {
        assert_eq!(versions("Paper Boats (Live)"), ["live"]);
        assert_eq!(versions("紙船【翻唱】"), ["cover"]);
        assert_eq!(versions("Paper Boats - Acoustic Remix"), ["remix", "acoustic"]);
        for t in ["Live and Let Go", "Paper Boats (TV Size)", "Paper Boats (Alive)"] {
            assert!(versions(t).is_empty(), "{t}")
        }
    }
}
