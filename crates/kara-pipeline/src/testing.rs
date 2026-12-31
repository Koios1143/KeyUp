//! Fakes for media, lyrics and models. Behaviour is scripted per call.

use crate::{Library, Pipeline, PipelineConfig, PipelineError, PipelineEvent, Result, ports::*};
use async_trait::async_trait;
use kara_core::*;
use kara_ml::{
    AlignRequest, AlignedLine, AlignedToken, Alignment, Capabilities, HeardSegment, Melody,
    MelodyRequest, MlEngine, MlError, Needs, Pair, PairRequest, Quality, ReadingScores,
    ReadingsRequest, SeparateOutput, SeparateRequest, TaskCtx, TaskEvent, TitleAnswer,
    TitleQuestion, TranscribeRequest, Transcript, Voices, VoicesRequest, Work,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, broadcast};
use tokio_util::sync::CancellationToken;

pub const DURATION: u32 = 30_000;
pub const LYRICS: &str = "2000|hello my world\n8000|sing with me now\n14000|hello my world";

pub fn song(id: &str) -> Song {
    Song {
        mode: Default::default(),
        temporary: false,
        duet: None,
        duet_model: None,
        confirmed: true,
        away: false,
        hide_lyrics: false,
        id: id.into(),
        title: "Title".into(),
        title_reading: None,
        artist: "Artist".into(),
        artist_reading: None,
        album: None,
        year: None,
        lang: Lang::En,
        duration_ms: DURATION,
        bpm: None,
        musical_key: None,
        tags: vec![],
        source: SourceRef {
            platform: Platform::Youtube,
            url: None,
            external_id: Some(format!("ext-{id}")),
            uploader: None,
        },
        stems: BTreeMap::new(),
        video: None,
        cover: None,
        color: None,
        preview_ms: 0,
        sections: vec![],
        range: None,
        difficulty: None,
        difficulty_parts: None,
        contour: None,
        parts: 1,
        readiness: Readiness::default(),
        quality: ChartQuality::default(),
        added_at: 1.0,
        added_by: None,
        play_count: 0,
        last_played_at: None,
    }
}

#[derive(Clone)]
pub enum Act {
    Fail(fn() -> PipelineError),
    Ml(fn() -> MlError),
    Panic,
    /// Reports that it waits for a GPU until `Script::release` is called.
    WaitGpu,
    /// Waits for the GPU for good, with these amounts of free memory one after another. Smaller
    /// models would help.
    FullGpu(&'static [u32]),
    /// Reports a half-finished model download until `Script::release` is called.
    Download,
    /// Runs until `Script::release` is called or the task is cancelled.
    Block,
}
/// What the next calls do, per task name. Calls without an entry succeed.
#[derive(Default)]
pub struct Script {
    acts: Mutex<HashMap<&'static str, VecDeque<Act>>>,
    calls: Mutex<Vec<&'static str>>,
    go: Notify,
    /** Description of all videos. */
    pub about: Mutex<String>,
    /** Where there is sound in a file, by name. Engines with a backing split are scripted by `lead.flac`. */
    pub voices: Mutex<HashMap<String, Vec<(u32, u32)>>>,
    /** Where the melody model hears talking. */
    pub talk: Mutex<Option<Vec<(u32, u32)>>>,
    /** Stretches moved from backing to lead. */
    pub moved: Mutex<Vec<(u32, u32)>>,
}
impl Script {
    pub fn on(&self, task: &'static str, a: Act) {
        self.acts.lock().unwrap().entry(task).or_default().push_back(a)
    }
    pub fn count(&self, task: &str) -> usize {
        self.calls.lock().unwrap().iter().filter(|c| **c == task).count()
    }
    pub fn release(&self) {
        self.go.notify_one()
    }
    fn next(&self, task: &'static str) -> Option<Act> {
        self.calls.lock().unwrap().push(task);
        self.acts.lock().unwrap().get_mut(task).and_then(VecDeque::pop_front)
    }
    async fn media(&self, task: &'static str, cancel: &CancellationToken) -> Result<()> {
        match self.next(task) {
            None => Ok(()),
            Some(Act::Fail(e)) => Err(e()),
            Some(Act::Ml(e)) => Err(e().into()),
            Some(Act::Panic) => panic!("scripted panic"),
            Some(Act::WaitGpu | Act::FullGpu(_) | Act::Download | Act::Block) => {
                tokio::select! { _ = cancel.cancelled() => Err(PipelineError::cancelled()), _ = self.go.notified() => Ok(()) }
            }
        }
    }
    async fn ml(&self, task: &'static str, ctx: &TaskCtx) -> Result<(), MlError> {
        match self.next(task) {
            None => {
                ctx.progress(0.5);
                Ok(())
            }
            Some(Act::Ml(e)) => Err(e()),
            Some(Act::Fail(_)) => unreachable!("use Act::Ml for models"),
            Some(Act::Panic) => panic!("scripted panic"),
            Some(Act::FullGpu(free)) => {
                for mb in free.iter().chain(std::iter::repeat(free.last().unwrap())) {
                    ctx.emit(TaskEvent::WaitingForGpu {
                        needed_mb: 5068,
                        free_mb: *mb,
                        smaller: true,
                    });
                    tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep(std::time::Duration::from_millis(5)) => {} }
                }
                unreachable!()
            }
            Some(a) => {
                let gpu = matches!(a, Act::WaitGpu);
                let load = matches!(a, Act::Download);
                let step =
                    |value| ctx.emit(TaskEvent::Preparing { step: "download:x".into(), value });
                if load {
                    step(0.5)
                }
                if gpu {
                    ctx.emit(TaskEvent::WaitingForGpu {
                        needed_mb: 6500,
                        free_mb: 600,
                        smaller: false,
                    })
                }
                tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = self.go.notified() => {} }
                if gpu {
                    ctx.emit(TaskEvent::GpuAcquired)
                }
                if load {
                    step(1.0)
                }
                Ok(())
            }
        }
    }
}

/// Links lead to "Song" by "Singer", files are known by their names.
pub struct FakeMedia {
    pub script: Arc<Script>,
}
#[async_trait]
impl MediaPort for FakeMedia {
    async fn probe(
        &self,
        input: &MediaInput,
        _: &ImportSettings,
        _: &CancellationToken,
    ) -> Result<MediaMeta> {
        let (platform, external_id, url) = match input {
            MediaInput::Url(u) => {
                (Platform::Youtube, u.rsplit('/').next().map(String::from), Some(u.clone()))
            }
            MediaInput::File(_) => (Platform::Local, None, None),
        };
        let file = match input {
            MediaInput::File(p) => {
                Some(p.file_stem().unwrap().to_string_lossy().into_owned()).filter(|n| n != "Song")
            }
            _ => None,
        };
        Ok(MediaMeta {
            platform,
            external_id,
            url,
            from_file_name: file.is_some(),
            artist: if file.is_some()
                || matches!(input, MediaInput::Url(u) if u.ends_with("no-artist"))
            {
                String::new()
            } else {
                "Singer".into()
            },
            title: file.unwrap_or(
                if matches!(input, MediaInput::Url(u) if u.ends_with("no-artist")) {
                    "Blue Sky".into()
                } else {
                    "Song".into()
                },
            ),
            uploader: None,
            album: None,
            year: None,
            duration_ms: Some(DURATION),
            thumbnail: None,
            lyrics: vec![],
            aliases: vec![],
            about: Some(TitleQuestion {
                title: "text".into(),
                description: Some(self.script.about.lock().unwrap().clone()),
                ..Default::default()
            }),
        })
    }
    async fn fetch(
        &self,
        plan: &FetchPlan,
        meta: MediaMeta,
        progress: Progress,
        cancel: &CancellationToken,
    ) -> Result<Fetched> {
        std::fs::write(plan.dir.join("original.flac.part"), b"half")?;
        progress(0.4);
        self.script.media("fetch", cancel).await?;
        std::fs::rename(plan.dir.join("original.flac.part"), plan.dir.join("original.flac"))?;
        std::fs::write(plan.dir.join("video.mp4"), b"video")?;
        Ok(Fetched {
            meta,
            audio: "original.flac".into(),
            duration_ms: DURATION,
            gain_db: -3.0,
            video: Some("video.mp4".into()),
            cover: None,
            color: Some("#112233".into()),
        })
    }
    async fn check(&self, _: &Path, _: FileKind, cancel: &CancellationToken) -> Result<()> {
        self.script.media("check", cancel).await
    }
    async fn samples(&self, path: &Path, rate: u32, _: &CancellationToken) -> Result<Vec<f32>> {
        assert!(path.is_file(), "{} is missing", path.display());
        if let Some(x) = path
            .file_name()
            .and_then(|n| self.script.voices.lock().unwrap().get(n.to_str()?).cloned())
        {
            return Ok((0..DURATION as usize * rate as usize / 1000)
                .map(|i| {
                    let ms = i as u32 * 1000 / rate;
                    if x.iter().any(|s| (s.0..s.1).contains(&ms)) {
                        (i as f32 * 0.1).sin() * 0.3
                    } else {
                        0.0
                    }
                })
                .collect());
        }
        // Voice in the three places where the lyrics are.
        Ok((0..DURATION as usize * rate as usize / 1000)
            .map(|i| {
                let ms = i as u32 * 1000 / rate;
                let on = [2000, 8000, 14000].iter().any(|s| (*s..s + 3000).contains(&ms));
                if on { (i as f32 * 0.1).sin() * 0.3 } else { 0.0 }
            })
            .collect())
    }
    async fn move_to_lead(
        &self,
        _: &Path,
        _: &Path,
        spans: &[(u32, u32)],
        out: [&Path; 2],
        _: &CancellationToken,
    ) -> Result<()> {
        self.script.moved.lock().unwrap().extend_from_slice(spans);
        for f in out {
            std::fs::write(f, "restored")?;
        }
        Ok(())
    }
}

/// What the lyrics sources answered for the titles in `examples/titles.json`: names and lengths, no
/// lyrics.
#[derive(serde::Deserialize)]
pub struct Recorded {
    pub title: String,
    pub uploader: String,
    /** Title and artist as the model read them. */
    pub read: (String, String),
    /** Accepted artists; none if the text names nobody. */
    pub artists: Vec<String>,
    found: Vec<(LyricOrigin, String, String, Option<u32>)>,
}
impl Recorded {
    pub fn all() -> Vec<Self> {
        serde_json::from_str(include_str!("../examples/recorded.json")).unwrap()
    }
    pub fn found(&self) -> Vec<LyricCandidate> {
        self.found
            .iter()
            .enumerate()
            .map(|(i, (o, t, a, d))| LyricCandidate {
                origin: *o,
                external_id: i.to_string(),
                title: t.clone(),
                artist: a.clone(),
                duration_ms: *d,
                has_line_sync: true,
                has_word_sync: false,
                match_score: None,
                preview: String::new(),
            })
            .collect()
    }
    pub fn right(&self, artist: &str) -> bool {
        self.artists.iter().any(|a| crate::adapters::same_artist(a, artist))
    }
}

/// Lyrics are lines of `start|text` or just `text`. Sources are named `<origin>:<id>`.
#[derive(Default)]
pub struct FakeLyrics {
    pub script: Arc<Script>,
    pub sheets: Mutex<Vec<Sheet>>,
    /** Titles that were searched for. */
    pub asked: Mutex<Vec<String>>,
    /** Title of all search results. */
    pub title: Mutex<Option<String>>,
    /** Artist of all search results. */
    pub artist: Mutex<Option<String>>,
    /** Real search results to answer with instead, compared as in real life. */
    pub recorded: Mutex<Vec<LyricCandidate>>,
    /** Result of a search by words: title, artist, lyrics. */
    pub known: Mutex<Vec<(&'static str, &'static str, Option<Sheet>)>>,
    /** What the sources have for a keyword that somebody typed. */
    pub by_hand: Mutex<Vec<Sheet>>,
    /** Sources that fail. */
    pub failing: Mutex<Vec<(LyricOrigin, ErrorCode)>>,
    /** Another reading for the first word of every line. */
    pub reading: Mutex<Option<&'static str>>,
}
pub fn sheet(origin: LyricOrigin, id: &str, text: &str) -> Sheet {
    Sheet {
        origin,
        external_id: id.into(),
        lang: Lang::En,
        duration_ms: Some(DURATION),
        has_line_sync: text.contains('|'),
        has_word_sync: false,
        text: text.into(),
        same_artist: false,
        raw: serde_json::Value::Null,
    }
}
fn words(text: &str) -> Vec<String> {
    text.split_inclusive(' ').map(String::from).collect()
}
fn make_line(id: String, start: u32, text: &str, origin: LyricOrigin) -> Line {
    let w = words(text);
    let end = if start > 0 { start + 3000 } else { 0 };
    let tokens = w
        .into_iter()
        .map(|t| Token {
            text: t,
            start_ms: start,
            end_ms: end,
            ruby: None,
            roman: None,
            confidence: 0.0,
        })
        .collect();
    Line {
        id,
        start_ms: start,
        end_ms: end,
        part: Part::A,
        background: false,
        spoken: None,
        tokens,
        translations: BTreeMap::new(),
        origin,
        confidence: 0.3,
    }
}
fn bag(t: &str) -> Vec<String> {
    t.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}
#[async_trait]
impl LyricsPort for FakeLyrics {
    async fn search_each(&self, q: &LyricQuery, cancel: &CancellationToken) -> Result<Found> {
        assert_eq!(q.duration_ms, DURATION);
        self.asked.lock().unwrap().push(if q.exact {
            format!("={}", q.title)
        } else {
            q.title.clone()
        });
        self.script.media("search", cancel).await?;
        let real = self.recorded.lock().unwrap().clone();
        if !real.is_empty() {
            return Ok(Found { promising: real.len(), candidates: real, ..Default::default() });
        }
        let errors = self.failing.lock().unwrap().clone();
        let candidates: Vec<_> = if q.exact { &self.by_hand } else { &self.sheets }
            .lock()
            .unwrap()
            .iter()
            .map(|s| LyricCandidate {
                origin: s.origin,
                external_id: s.external_id.clone(),
                title: self.title.lock().unwrap().clone().unwrap_or("Song".into()),
                artist: if s.external_id == "other" {
                    "Composer".into()
                } else {
                    self.artist.lock().unwrap().clone().unwrap_or("Singer".into())
                },
                duration_ms: s.duration_ms,
                has_line_sync: s.has_line_sync,
                has_word_sync: false,
                match_score: None,
                preview: String::new(),
            })
            .collect();
        Ok(Found {
            promising: candidates.len(),
            all_failed: candidates.is_empty() && !errors.is_empty(),
            candidates,
            errors,
        })
    }
    async fn fetch(&self, c: &LyricCandidate, cancel: &CancellationToken) -> Result<Sheet> {
        self.script.media("fetch_lyrics", cancel).await?;
        [&self.sheets, &self.by_hand]
            .iter()
            .find_map(|v| {
                v.lock().unwrap().iter().find(|s| s.external_id == c.external_id).cloned()
            })
            .ok_or_else(|| PipelineError::not_found("sheet"))
    }
    async fn identify(
        &self,
        heard: &[HeardSegment],
        _: Lang,
        _: u32,
        _: &[String],
        cancel: &CancellationToken,
    ) -> Result<Vec<Named>> {
        assert!(!heard.is_empty());
        self.script.media("identify", cancel).await?;
        Ok(self
            .known
            .lock()
            .unwrap()
            .iter()
            .map(|(t, a, s)| Named {
                guess: SongGuess {
                    title: (*t).into(),
                    artist: (*a).into(),
                    source: GuessSource::Heard,
                    confidence: 0.5,
                    origin: Some(LyricOrigin::Netease),
                },
                sheet: s.clone(),
                only_singer: true,
            })
            .collect())
    }
    fn same_artist(&self, a: &str, b: &str) -> bool {
        if self.recorded.lock().unwrap().is_empty() {
            !a.is_empty() && a == b
        } else {
            crate::adapters::same_artist(a, b)
        }
    }
    fn title_fit(&self, a: &str, b: &str) -> f32 {
        if !self.recorded.lock().unwrap().is_empty() {
            return crate::adapters::title_fit(a, b);
        }
        let name = |s: &str| s.split(" (").next().unwrap_or_default().to_string();
        f32::from(u8::from(crate::names::same(&name(a), &name(b))))
    }
    fn parse(&self, text: &str, origin: LyricOrigin) -> Result<Sheet> {
        Ok(sheet(origin, "", text))
    }
    fn verify(
        &self,
        s: &Sheet,
        heard: &[HeardSegment],
        lang: Lang,
        _: u32,
        _: &CancellationToken,
    ) -> Result<Verified> {
        let h: Vec<String> = heard.iter().flat_map(|h| bag(&h.text)).collect();
        let b = bag(&s.text);
        let score = b.iter().filter(|w| h.contains(w)).count() as f32 / b.len().max(1) as f32;
        let verdict = if score > 0.9 {
            Verdict::Accept
        } else if score > 0.5 {
            Verdict::Patch
        } else {
            Verdict::Reject
        };
        let lines = self.lines(s, lang)?;
        let conflicts = if verdict == Verdict::Patch {
            lines
                .iter()
                .zip(heard)
                .filter(|(l, h)| line_text(l).trim() != h.text)
                .map(|(l, h)| LyricConflict {
                    id: format!("c-{}", l.id),
                    line_id: l.id.clone(),
                    source_text: line_text(l).trim().into(),
                    heard_text: h.text.clone(),
                    start_ms: l.start_ms,
                    end_ms: l.end_ms,
                    use_heard: false,
                    confidence: 0.5,
                    resolved: false,
                })
                .collect()
        } else {
            vec![]
        };
        Ok(Verified { verdict, score, fit: score, cut: false, unsure: false, lines, conflicts })
    }
    fn lines(&self, s: &Sheet, _: Lang) -> Result<Vec<Line>> {
        Ok(s.text
            .lines()
            .enumerate()
            .map(|(i, l)| {
                let (a, t) = l.split_once('|').unwrap_or(("0", l));
                make_line(format!("l{i}"), a.parse().unwrap_or(0), t, s.origin)
            })
            .collect())
    }
    fn heard_lines(&self, heard: &[HeardSegment], _: Lang) -> Result<Vec<Line>> {
        Ok(heard
            .iter()
            .enumerate()
            .map(|(i, h)| make_line(format!("h{i}"), h.start_ms, &h.text, LyricOrigin::Model))
            .collect())
    }
    fn retext(&self, line: &mut Line, text: &str, _: Lang) {
        let w = words(text);
        let each = (line.end_ms - line.start_ms) / w.len().max(1) as u32;
        line.tokens = w
            .into_iter()
            .enumerate()
            .map(|(i, t)| Token {
                text: t,
                start_ms: line.start_ms + each * i as u32,
                end_ms: line.start_ms + each * (i as u32 + 1),
                ruby: None,
                roman: None,
                confidence: 1.0,
            })
            .collect();
    }
    fn detect_lang(&self, _: &str) -> Lang {
        Lang::En
    }
    fn choices(
        &self,
        lines: &[Line],
        _: Lang,
        kept: &[(usize, usize, usize)],
        _: &[Sheet],
    ) -> Vec<ReadingChoice> {
        let Some(r) = *self.reading.lock().unwrap() else { return vec![] };
        let one = |kana: &str| kara_lyrics::sung::Reading { kana: kana.into(), doubt: 0.0 };
        lines
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                l.tokens[0].ruby.as_deref() != Some(r)
                    && !kept.iter().any(|k| k.0 == *i && k.1 == 0)
            })
            .map(|(line, l)| ReadingChoice {
                line,
                start: 0,
                len: l.tokens[0].text.chars().count(),
                surface: l.tokens[0].text.clone(),
                tokens: (0, 1),
                readings: vec![one("?"), one(r)],
                broken: false,
            })
            .collect()
    }
    fn choose(
        &self,
        lines: &mut [Line],
        _: Lang,
        c: &[ReadingChoice],
        by: &[Vec<Judged>],
    ) -> usize {
        for (c, by) in c.iter().zip(by) {
            assert!(by[0].scores[1] > by[0].scores[0]);
            lines[c.line].tokens[0].ruby = Some(c.readings[1].kana.clone())
        }
        c.len()
    }
}
pub fn line_text(l: &Line) -> String {
    l.tokens.iter().map(|t| t.text.as_str()).collect()
}

pub struct FakeEngine {
    pub script: Arc<Script>,
    pub caps: Mutex<Capabilities>,
    pub heard: Mutex<String>,
    /** What the title model answers; `None` if there is none. */
    pub read: Mutex<Option<TitleAnswer>>,
    /** Languages that recognition was asked for. */
    pub langs: Mutex<Vec<Lang>>,
    /** What language detection hears. */
    pub lid: Mutex<(Lang, f32)>,
    /** Work whose models are not installed, and whether others can do it. */
    pub missing: Mutex<Vec<(Work, bool)>>,
    pub permits: Mutex<Vec<String>>,
    /** Tasks that ran with other models. */
    pub instead: Mutex<Vec<&'static str>>,
    /** Titles that are expected now. */
    pub expected: Arc<()>,
}
fn item(w: Work) -> NeededItem {
    NeededItem { id: format!("{w:?}"), name: "M".into(), bytes: 1e6 }
}
impl FakeEngine {
    fn note(&self, task: &'static str, ctx: &TaskCtx) {
        if ctx.installed_only {
            self.instead.lock().unwrap().push(task)
        }
    }
}
#[async_trait]
impl MlEngine for FakeEngine {
    fn name(&self) -> &'static str {
        "fake"
    }
    async fn capabilities(&self) -> Capabilities {
        let _ = self.script.next("models");
        self.caps.lock().unwrap().clone()
    }
    async fn separate(&self, r: SeparateRequest, ctx: &TaskCtx) -> Result<SeparateOutput, MlError> {
        assert!(r.input.is_file());
        self.note("separate", ctx);
        self.script.ml("separate", ctx).await?;
        let mut files = BTreeMap::new();
        for k in [StemKind::Instrumental, StemKind::Vocals] {
            let f = r.out_dir.join(format!("{}.flac", k.key()));
            std::fs::write(&f, k.key()).map_err(|e| MlError::Internal(e.to_string()))?;
            files.insert(k.key(), f);
        }
        // Engines without a backing split point `lead` to the vocals.
        files.insert(StemKind::Lead.key(), files[StemKind::Vocals.key()].clone());
        if self.script.voices.lock().unwrap().contains_key("lead.flac") {
            for k in [StemKind::Lead, StemKind::Backing] {
                let f = r.out_dir.join(format!("{}.flac", k.key()));
                std::fs::write(&f, k.key()).map_err(|e| MlError::Internal(e.to_string()))?;
                files.insert(k.key(), f);
            }
        }
        Ok(SeparateOutput { files, quality: Quality::High })
    }
    fn duet_model(&self) -> Option<String> {
        (!self.script.voices.lock().unwrap().contains_key("male.flac")).then(|| "duo".into())
    }
    /// A duet if the script knows what the man sings.
    async fn split_voices(&self, r: VoicesRequest, _: &TaskCtx) -> Result<Option<Voices>, MlError> {
        assert!(r.input.ends_with("vocals.flac"));
        if !self.script.voices.lock().unwrap().contains_key("male.flac") {
            return Err(MlError::Unsupported("off".into()));
        }
        self.script.next("voices");
        let [male, female] = ["male", "female"].map(|n| {
            let f = r.out_dir.join(n);
            std::fs::write(&f, n).unwrap();
            f
        });
        Ok(Some(Voices { male, female }))
    }
    fn pair_model(&self) -> Option<String> {
        (!self.script.voices.lock().unwrap().contains_key("voice-1.flac")).then(|| "two".into())
    }
    async fn split_pair(&self, r: PairRequest, _: &TaskCtx) -> Result<Option<Pair>, MlError> {
        assert!(r.input.ends_with("vocals.flac") && r.lead.is_file());
        if !self.script.voices.lock().unwrap().contains_key("voice-1.flac") {
            return Err(MlError::Unsupported("off".into()));
        }
        self.script.next("pair");
        if self.script.voices.lock().unwrap()["voice-1.flac"].is_empty() {
            return Ok(None);
        }
        let voices = ["one", "two"].map(|n| {
            let f = r.out_dir.join(n);
            std::fs::write(&f, n).unwrap();
            f
        });
        Ok(Some(Pair { voices, breaks: vec![] }))
    }
    async fn transcribe(&self, r: TranscribeRequest, ctx: &TaskCtx) -> Result<Transcript, MlError> {
        assert!(r.input.ends_with("vocals.flac") || r.input.ends_with("lead.flac"));
        self.langs.lock().unwrap().push(r.lang);
        self.note("transcribe", ctx);
        self.script.ml("transcribe", ctx).await?;
        let segments = self
            .heard
            .lock()
            .unwrap()
            .lines()
            .map(|l| {
                let (a, t) = l.split_once('|').unwrap();
                let s = a.parse().unwrap();
                HeardSegment {
                    start_ms: s,
                    end_ms: s + 3000,
                    text: t.into(),
                    tokens: vec![],
                    lang: Lang::En,
                }
            })
            .collect();
        Ok(Transcript { lang: Lang::En, segments, quality: self.caps.lock().unwrap().transcribe })
    }
    async fn align(&self, r: AlignRequest, ctx: &TaskCtx) -> Result<Alignment, MlError> {
        self.note("align", ctx);
        self.script.ml("align", ctx).await?;
        assert!(
            r.voices
                .iter()
                .all(|(v, f)| f.is_file() && r.lines.iter().any(|l| l.voice.as_ref() == Some(v)))
        );
        if !r.voices.is_empty() {
            self.script.next("align voices");
        }
        let lines = r
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let s = l.start_ms.unwrap_or(2000 + i as u32 * 6000);
                AlignedLine {
                    id: l.id.clone(),
                    tokens: (0..l.tokens.len() as u32)
                        .map(|k| AlignedToken {
                            start_ms: s + k * 700,
                            end_ms: s + k * 700 + 600,
                            confidence: 0.9,
                        })
                        .collect(),
                    fits: r
                        .pair
                        .as_ref()
                        .and(l.voice.as_ref())
                        .map(|v| if v == "a" { [0.8, 0.3] } else { [0.3, 0.8] }),
                }
            })
            .collect();
        Ok(Alignment { lines, quality: Quality::High })
    }
    async fn score_readings(
        &self,
        r: ReadingsRequest,
        ctx: &TaskCtx,
    ) -> Result<Vec<ReadingScores>, MlError> {
        self.script.ml("readings", ctx).await?;
        for c in &r.choices {
            let t = &r.lines[c.line].tokens[c.tokens.0];
            assert!(t.end_ms > t.start_ms)
        }
        Ok(vec![ReadingScores {
            model: "m".into(),
            exact: true,
            scores: vec![vec![-9.0, -1.0]; r.choices.len()],
            fit: vec![vec![-1.0, 0.0]; r.choices.len()],
        }])
    }
    async fn melody(&self, r: MelodyRequest, ctx: &TaskCtx) -> Result<Melody, MlError> {
        assert_eq!(
            r.notes_only,
            !(r.input.ends_with("vocals.flac") || r.input.ends_with("lead.flac"))
        );
        self.script.ml("melody", ctx).await?;
        if r.notes_only {
            let (name, midi) = [
                ("male.flac", 48.0),
                ("female.flac", 72.0),
                ("voice-1.flac", 65.0),
                ("voice-2.flac", 69.0),
            ]
            .into_iter()
            .find(|n| r.input.ends_with(n.0))
            .unwrap();
            let notes = self.script.voices.lock().unwrap()[name]
                .iter()
                .map(|s| Note {
                    start_ms: s.0,
                    end_ms: s.1,
                    midi,
                    part: Part::A,
                    line: None,
                    token: None,
                    confidence: 0.9,
                })
                .collect();
            return Ok(Melody {
                f0: F0Track { hop_ms: 10.0, cents: vec![], rms_db: vec![] },
                notes,
                bpm: None,
                beats_ms: vec![],
                downbeats_ms: vec![],
                talk: None,
                quality: Quality::High,
            });
        }
        let note = |a: u32, m: f32| Note {
            start_ms: a,
            end_ms: a + 500,
            midi: m,
            part: Part::A,
            line: None,
            token: None,
            confidence: 0.9,
        };
        let notes = [2000, 8000, 14000]
            .iter()
            .flat_map(|s| [note(*s, 60.0), note(s + 700, 62.0), note(s + 1400, 64.0)])
            .collect();
        let mut f0 = F0Track { hop_ms: 10.0, cents: vec![0; 100], rms_db: vec![-60; 100] };
        f0.cents.resize(3100, 0);
        for s in [200, 800, 1400] {
            f0.cents[s..s + 260].fill(6000)
        }
        Ok(Melody {
            f0,
            notes,
            bpm: Some(120.0),
            beats_ms: vec![0, 500, 1000],
            downbeats_ms: vec![0],
            talk: self.script.talk.lock().unwrap().clone(),
            quality: Quality::High,
        })
    }
    async fn detect_language(&self, f: PathBuf, ctx: &TaskCtx) -> Result<(Lang, f32), MlError> {
        assert!(f.ends_with("vocals.flac"));
        self.script.ml("lid", ctx).await?;
        Ok(*self.lid.lock().unwrap())
    }
    async fn read_title(&self, q: &TitleQuestion, ctx: &TaskCtx) -> Result<TitleAnswer, MlError> {
        let Some(a) = self.read.lock().unwrap().clone() else {
            return Err(MlError::Unsupported("off".into()));
        };
        assert_eq!(q.title, "text");
        self.script.ml("title", ctx).await?;
        Ok(a)
    }
    async fn unload(&self) -> Result<(), MlError> {
        Ok(())
    }
    fn expect_title(&self) -> Option<Box<dyn std::any::Any + Send + Sync>> {
        self.script.next("expect");
        Some(Box::new(self.expected.clone()))
    }
    async fn needs(&self, w: Work) -> Needs {
        let m = self.missing.lock().unwrap().iter().find(|m| m.0 == w).copied();
        Needs {
            missing: m.iter().map(|m| item(m.0)).collect(),
            substitute: m.is_none_or(|m| m.1),
            extra: vec![],
        }
    }
    fn permit(&self, ids: &[String]) {
        self.permits.lock().unwrap().extend(ids.iter().cloned())
    }
    fn permitted(&self, ids: &[String]) -> bool {
        let p = self.permits.lock().unwrap();
        ids.iter().all(|i| p.contains(i))
    }
    async fn install(&self, ids: &[String], ctx: &TaskCtx) -> Result<(), MlError> {
        self.script.ml("install", ctx).await?;
        self.missing.lock().unwrap().retain(|m| !ids.contains(&item(m.0).id));
        Ok(())
    }
}

/// A pipeline on a temporary folder that can be restarted.
pub struct Rig {
    pub dir: tempfile::TempDir,
    pub script: Arc<Script>,
    pub lyrics: Arc<FakeLyrics>,
    pub engine: Arc<FakeEngine>,
    pub settings: ImportSettings,
    pub p: Arc<Pipeline>,
    pub rx: broadcast::Receiver<PipelineEvent>,
}
impl Rig {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = Arc::new(Script::default());
        let lyrics = Arc::new(FakeLyrics {
            script: script.clone(),
            sheets: Mutex::new(vec![sheet(LyricOrigin::Lrclib, "good", LYRICS)]),
            ..Default::default()
        });
        let hi = Quality::High;
        let caps = Capabilities {
            separate: hi,
            split_backing: false,
            transcribe: hi,
            align: hi,
            melody: hi,
            detect_language: hi,
            languages: vec![Lang::En, Lang::Ja],
            notes: vec![],
        };
        let engine = Arc::new(FakeEngine {
            script: script.clone(),
            caps: Mutex::new(caps),
            heard: Mutex::new(LYRICS.into()),
            read: Default::default(),
            langs: Default::default(),
            lid: Mutex::new((Lang::En, 0.9)),
            missing: Default::default(),
            permits: Default::default(),
            instead: Default::default(),
            expected: Default::default(),
        });
        let settings = ImportSettings {
            max_video_height: 720,
            keep_original_audio: true,
            lyric_providers: vec!["lrclib".into()],
            cookies_file: None,
            mode: Default::default(),
            proxy: None,
            storage_limit_gb: None,
            confirm: kara_core::ConfirmMode::Never,
        };
        let p = open(dir.path(), &script, &lyrics, &engine, &settings);
        let rx = p.subscribe();
        Self { dir, script, lyrics, engine, settings, p, rx }
    }
    /// Stops as if the program had been closed, then opens the same folder again.
    pub async fn restart(&mut self) {
        self.p.shutdown().await;
        self.p = open(self.dir.path(), &self.script, &self.lyrics, &self.engine, &self.settings);
        self.rx = self.p.subscribe();
    }
    /// The same, but the program crashed: what was on the disk at that moment is all that is left.
    pub async fn crash(&mut self) {
        let dir = std::fs::read_dir(self.dir.path().join("jobs"))
            .unwrap()
            .flatten()
            .map(|e| (e.path(), std::fs::read(e.path()).unwrap()))
            .collect::<Vec<_>>();
        self.p.shutdown().await;
        for (p, b) in dir {
            std::fs::write(p, b).unwrap()
        }
        self.p = open(self.dir.path(), &self.script, &self.lyrics, &self.engine, &self.settings);
        self.rx = self.p.subscribe();
    }
    pub fn import(&self) -> ImportJob {
        self.p.submit(request("https://example.com/abc"), Some("user1".into())).unwrap()
    }
    pub async fn until(&self, what: &str, f: impl Fn(&Pipeline) -> bool) {
        for _ in 0..4000 {
            if f(&self.p) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await
        }
        panic!("never happened: {what}; jobs: {:#?}", self.p.list());
    }
    pub async fn end(&self, job: &str) -> ImportJob {
        self.until("job ends", |p| p.get(job).is_ok_and(|j| j.finished_at.is_some())).await;
        self.p.get(job).unwrap()
    }
    pub async fn called(&self, task: &str, n: usize) {
        let s = self.script.clone();
        self.until(task, move |_| s.count(task) >= n).await
    }
    pub fn events(&mut self) -> Vec<PipelineEvent> {
        let mut v = vec![];
        while let Ok(e) = self.rx.try_recv() {
            v.push(e)
        }
        v
    }
}
pub fn open_with(
    dir: &Path,
    media: Arc<dyn MediaPort>,
    lyrics: &Arc<FakeLyrics>,
    engine: &Arc<FakeEngine>,
    settings: &ImportSettings,
) -> Arc<Pipeline> {
    let lib = Library::open(dir.join("library")).unwrap();
    let cfg = PipelineConfig {
        data_dir: dir.into(),
        import: settings.clone(),
        parallel: 1,
        uploads: crate::uploads_in(dir.join("uploads")),
    };
    Pipeline::open(cfg, lib, media, lyrics.clone(), engine.clone()).unwrap()
}
fn open(
    dir: &Path,
    script: &Arc<Script>,
    lyrics: &Arc<FakeLyrics>,
    engine: &Arc<FakeEngine>,
    settings: &ImportSettings,
) -> Arc<Pipeline> {
    open_with(dir, Arc::new(FakeMedia { script: script.clone() }), lyrics, engine, settings)
}
pub fn request(url: &str) -> ImportRequest {
    ImportRequest {
        source: ImportSource::Url { url: url.into() },
        title: None,
        artist: None,
        lang: None,
        keep_video: None,
        lyrics: None,
        enqueue_room: Some("ROOM".into()),
        playlist_id: None,
        mode: Default::default(),
        temporary: false,
        for_room: false,
        max_minutes: None,
        duration_ms: None,
        shown_title: None,
        keep: None,
        duet: None,
        again: false,
    }
}
