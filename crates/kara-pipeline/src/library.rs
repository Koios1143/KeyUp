//! Song packages on disk: `<root>/<song id>/…`. The files are the truth; any database is an index.

use crate::{PipelineError, Result};
use kara_core::{
    Asset, Chart, ErrorCode, F0Track, LyricCandidate, LyricConflict, PACKAGE_VERSION, Platform,
    Song, StemKind,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, RwLock},
};

pub(crate) const SONG: &str = "song.json";
pub(crate) const CHART: &str = "chart.json";
pub(crate) const F0: &str = "f0.json";
pub(crate) const CONFLICTS: &str = "conflicts.json";
pub(crate) const CANDIDATES: &str = "candidates.json";
/// Intermediate results that make reprocessing cheap: what the model heard and the raw lyrics.
pub(crate) const WORK: &str = "work";
/// Folders with this prefix hold songs that are still being copied in.
pub(crate) const STAGING: &str = ".import-";
/// A song that is being replaced; needed again only if that fails half-way.
const OLD: &str = ".old-";
/// New lyrics for a song in the library are prepared in `<root>/.drafts/<id>`, a copy without the
/// media files, so that the song can be sung as it was until they are finished. The copy is a song
/// with the id `<id>~fix`.
const DRAFTS: &str = ".drafts";
pub(crate) const DRAFT: &str = "~fix";
pub(crate) fn draft_of(id: &str) -> String {
    format!("{id}{DRAFT}")
}
pub(crate) fn is_draft(id: &str) -> bool {
    id.ends_with(DRAFT)
}

/// song.json on disk: the song plus the package version.
#[derive(Serialize)]
struct SongFile<'a> {
    version: u32,
    #[serde(flatten)]
    song: &'a Song,
}

/// Changes a package's JSON from version `n` to `n + 1`; index `n - 1` in the table.
type Migration = fn(file: &str, value: &mut Value);
/// Version 1 is the first format, so there is nothing to migrate yet. When the format changes,
/// raise `PACKAGE_VERSION` and append a function here.
const MIGRATIONS: &[Migration] = &[];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub song_id: String,
    pub kind: ProblemKind,
    pub detail: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// song.json is missing or unreadable; the song is not listed.
    Unreadable,
    /// Written by a newer version of the program.
    TooNew,
    MissingFile,
    /// The file size differs from song.json.
    SizeMismatch,
    /// Left over from an import that never finished.
    Incomplete,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StorageStats {
    pub songs: u32,
    pub bytes: u64,
    /// "stems", "video", "original", "work", "other"
    pub by_kind: BTreeMap<String, u64>,
    pub free_bytes: Option<u64>,
}

pub struct Library {
    root: PathBuf,
    songs: RwLock<HashMap<String, Arc<Song>>>,
    drafts: RwLock<HashMap<String, Arc<Song>>>,
    /// Serialises changes to one package; stages run in parallel and the API edits as well.
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    problems: Mutex<Vec<Problem>>,
    adopting: Mutex<()>,
    /// Held while an archive is read.
    pub(crate) archives: Arc<tokio::sync::Semaphore>,
}

impl Library {
    /// Creates the folder if necessary and reads all packages. Blocking.
    pub fn open(root: impl Into<PathBuf>) -> Result<Arc<Self>> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        let lib = Arc::new(Self {
            root,
            songs: Default::default(),
            drafts: Default::default(),
            locks: Default::default(),
            problems: Default::default(),
            adopting: Default::default(),
            archives: Arc::new(tokio::sync::Semaphore::new(1)),
        });
        lib.recover();
        lib.rescan()?;
        for e in fs::read_dir(lib.root.join(DRAFTS)).into_iter().flatten().flatten() {
            let id = draft_of(&e.file_name().to_string_lossy());
            match lib.read_song(&id) {
                Ok(s) => {
                    write(&lib.drafts).insert(id, Arc::new(s));
                }
                // Never finished, so nothing depends on it.
                Err(_) => {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
        Ok(lib)
    }
    fn shelf(&self, id: &str) -> &RwLock<HashMap<String, Arc<Song>>> {
        if is_draft(id) { &self.drafts } else { &self.songs }
    }
    pub(crate) fn drafts(&self) -> Vec<String> {
        read(&self.drafts).keys().cloned().collect()
    }
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Finishes what a crash interrupted.
    fn recover(&self) {
        for e in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_prefix(OLD).filter(|i| valid_id(i)) {
                let r = if self.root.join(id).exists() {
                    fs::remove_dir_all(e.path())
                } else {
                    fs::rename(e.path(), self.root.join(id))
                };
                if let Err(e) = r {
                    tracing::warn!(song = id, error = %e, "cannot restore a song that was being replaced")
                }
            } else if name.strip_prefix(STAGING).is_some_and(valid_id) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    /// Reads all packages again. Returns what could not be read; [`Self::check`] looks deeper.
    pub fn rescan(&self) -> Result<Vec<Problem>> {
        let mut found = HashMap::new();
        let mut problems = vec![];
        for e in fs::read_dir(&self.root)?.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if !e.path().is_dir() || !valid_id(&id) {
                continue;
            }
            match self.read_song(&id) {
                Ok(s) => {
                    found.insert(id, Arc::new(s));
                }
                Err(p) => problems.push(p),
            }
        }
        *write(&self.songs) = found;
        *lock(&self.problems) = problems.clone();
        Ok(problems)
    }

    fn read_song(&self, id: &str) -> Result<Song, Problem> {
        let p = |kind, detail: String| Problem { song_id: id.into(), kind, detail };
        let path = self.dir(id).map_err(|e| p(ProblemKind::Unreadable, e.to_string()))?.join(SONG);
        let bytes = fs::read(&path).map_err(|e| {
            p(
                if e.kind() == std::io::ErrorKind::NotFound {
                    ProblemKind::Incomplete
                } else {
                    ProblemKind::Unreadable
                },
                e.to_string(),
            )
        })?;
        let mut v: Value = serde_json::from_slice(&bytes)
            .map_err(|e| p(ProblemKind::Unreadable, e.to_string()))?;
        let version = v.get("version").and_then(Value::as_u64).unwrap_or(1) as u32;
        if version > PACKAGE_VERSION {
            return Err(p(ProblemKind::TooNew, format!("version {version}")));
        }
        if version < PACKAGE_VERSION {
            self.migrate(id, version).map_err(|e| p(ProblemKind::Unreadable, e.to_string()))?;
            return self.read_song(id);
        }
        if let Some(o) = v.as_object_mut() {
            o.remove("version");
        }
        let song: Song =
            serde_json::from_value(v).map_err(|e| p(ProblemKind::Unreadable, e.to_string()))?;
        // A copied folder must not take over another song.
        if song.id != id {
            return Err(p(ProblemKind::Unreadable, format!("folder holds song {}", song.id)));
        }
        Ok(song)
    }

    /// Upgrades every JSON file of a package. song.json goes last, so an interrupted run starts
    /// again.
    fn migrate(&self, id: &str, from: u32) -> Result<()> {
        upgrade(&self.root.join(id), from)
    }

    // ---- queries ----
    /// All songs except one-off ones and those that nobody has confirmed yet, newest first.
    pub fn list(&self) -> Vec<Arc<Song>> {
        self.sorted(|s| !s.temporary && s.confirmed)
    }
    /// New songs that their user has not checked yet, see [`crate::Pipeline::confirm`].
    pub fn unconfirmed(&self) -> Vec<Arc<Song>> {
        self.sorted(|s| !s.temporary && !s.confirmed)
    }
    /// Songs that were requested for one time only; see [`crate::Pipeline::remove_temporary`].
    pub fn temporary(&self) -> Vec<Arc<Song>> {
        self.sorted(|s| s.temporary)
    }
    fn sorted(&self, f: impl Fn(&Song) -> bool) -> Vec<Arc<Song>> {
        let mut v: Vec<_> = read(&self.songs).values().filter(|s| f(s)).cloned().collect();
        v.sort_by(|a, b| b.added_at.total_cmp(&a.added_at).then_with(|| a.id.cmp(&b.id)));
        v
    }
    pub fn get(&self, id: &str) -> Option<Arc<Song>> {
        read(self.shelf(id)).get(id).cloned()
    }
    pub fn require(&self, id: &str) -> Result<Arc<Song>> {
        self.get(id).ok_or_else(|| PipelineError::not_found(format_args!("song {id}")))
    }
    pub fn find_by_source(&self, platform: Platform, external_id: &str) -> Option<Arc<Song>> {
        read(&self.songs)
            .values()
            .find(|s| {
                s.source.platform == platform
                    && s.source.external_id.as_deref() == Some(external_id)
            })
            .cloned()
    }
    pub fn problems(&self) -> Vec<Problem> {
        lock(&self.problems).clone()
    }

    /// Folder of a song. Fails for ids that are not a plain folder name.
    pub fn dir(&self, id: &str) -> Result<PathBuf> {
        match id.strip_suffix(DRAFT) {
            Some(song) if valid_id(song) => Ok(self.root.join(DRAFTS).join(song)),
            None if valid_id(id) => Ok(self.root.join(id)),
            _ => Err(PipelineError::invalid("invalid song id")),
        }
    }
    /// A file in the package, for serving. `name` must be a plain file name that belongs to the
    /// package.
    pub fn file(&self, id: &str, name: &str) -> Result<PathBuf> {
        if !valid_file(name) {
            return Err(PipelineError::not_found("file"));
        }
        self.require(id)?;
        let p = self.dir(id)?.join(name);
        if p.is_file() { Ok(p) } else { Err(PipelineError::not_found("file")) }
    }
    /// The best available file for a stem; `lead` may be an alias of `vocals`.
    pub fn stem(&self, song: &Song, kind: StemKind) -> Option<PathBuf> {
        let a = song.stems.get(kind.key())?;
        // A draft uses the recordings of its song.
        let p = self.dir(song.id.strip_suffix(DRAFT).unwrap_or(&song.id)).ok()?.join(&a.path);
        (valid_file(&a.path) && p.is_file()).then_some(p)
    }

    // ---- JSON parts ----
    pub fn chart(&self, id: &str) -> Result<Chart> {
        self.read_part(id, CHART)?.ok_or_else(|| PipelineError::not_found("chart"))
    }
    pub fn f0(&self, id: &str) -> Result<F0Track> {
        self.read_part(id, F0)?.ok_or_else(|| PipelineError::not_found("f0"))
    }
    pub fn conflicts(&self, id: &str) -> Result<Vec<LyricConflict>> {
        Ok(self.read_part(id, CONFLICTS)?.unwrap_or_default())
    }
    pub fn candidates(&self, id: &str) -> Result<Vec<LyricCandidate>> {
        Ok(self.read_part(id, CANDIDATES)?.unwrap_or_default())
    }

    /// Validates and stores a chart, e.g. from the editor. Use [`crate::Pipeline::save_chart`] to
    /// update everything derived from it as well.
    pub fn save_chart(&self, chart: &Chart) -> Result<()> {
        self.save_chart_if(chart, None).map(drop)
    }
    /// Stores a chart only if the stored one is still `expected`, a revision from
    /// [`Self::chart_revision`]. Returns the new revision.
    pub fn save_chart_if(&self, chart: &Chart, expected: Option<&str>) -> Result<String> {
        validate_chart(chart)?;
        // Every writer comes through here, so nothing changes between the comparison and the write.
        let l = self.lock_for(&chart.song_id);
        let _l = lock(&l);
        self.check_revision(&chart.song_id, expected)?;
        self.write_part(&chart.song_id, CHART, chart)?;
        Ok(self.chart_revision(&chart.song_id)?.1)
    }
    /// Fails with `conflict` if the stored chart is not `expected`. A song without a chart has the
    /// revision "".
    pub fn check_revision(&self, id: &str, expected: Option<&str>) -> Result<()> {
        let Some(e) = expected else { return Ok(()) };
        let now = match self.chart_revision(id) {
            Ok((_, r)) => r,
            Err(e) if e.code == ErrorCode::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        if now == e {
            Ok(())
        } else {
            Err(PipelineError::new(ErrorCode::Conflict, "someone else has changed this chart"))
        }
    }
    /// The chart together with its revision, which changes whenever the content does.
    pub fn chart_revision(&self, id: &str) -> Result<(Chart, String)> {
        let p = self.dir(id)?.join(CHART);
        let b = match fs::read(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(PipelineError::not_found("chart"));
            }
            r => r?,
        };
        let chart = serde_json::from_slice(&b)
            .map_err(|e| PipelineError::internal(format!("{}: {e}", p.display())))?;
        Ok((
            chart,
            <sha2::Sha256 as sha2::Digest>::digest(&b)[..8]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        ))
    }
    pub(crate) fn save_f0(&self, id: &str, f: &F0Track) -> Result<()> {
        self.write_part(id, F0, f)
    }
    pub(crate) fn save_conflicts(&self, id: &str, c: &[LyricConflict]) -> Result<()> {
        self.write_part(id, CONFLICTS, &c)
    }
    pub(crate) fn save_candidates(&self, id: &str, c: &[LyricCandidate]) -> Result<()> {
        self.write_part(id, CANDIDATES, &c)
    }
    pub(crate) fn work<T: DeserializeOwned>(&self, id: &str, name: &str) -> Result<Option<T>> {
        read_json(&self.dir(id)?.join(WORK).join(name))
    }
    pub(crate) fn save_work<T: Serialize>(&self, id: &str, name: &str, v: &T) -> Result<()> {
        write_json(&self.dir(id)?.join(WORK).join(name), v)
    }

    fn read_part<T: DeserializeOwned>(&self, id: &str, name: &str) -> Result<Option<T>> {
        read_json(&self.dir(id)?.join(name))
    }
    fn write_part<T: Serialize>(&self, id: &str, name: &str, v: &T) -> Result<()> {
        self.require(id)?;
        write_json(&self.dir(id)?.join(name), v)
    }

    // ---- changes ----
    /// Adds a package or replaces its song.json.
    pub fn insert(&self, song: Song) -> Result<Arc<Song>> {
        let l = self.lock_for(&song.id);
        let _l = lock(&l);
        self.store(song)
    }
    fn store(&self, song: Song) -> Result<Arc<Song>> {
        write_json(
            &self.dir(&song.id)?.join(SONG),
            &SongFile { version: PACKAGE_VERSION, song: &song },
        )?;
        let song = Arc::new(song);
        write(self.shelf(&song.id)).insert(song.id.clone(), song.clone());
        Ok(song)
    }
    /// Atomic read-modify-write of song.json.
    pub fn update(&self, id: &str, f: impl FnOnce(&mut Song)) -> Result<Arc<Song>> {
        let l = self.lock_for(id);
        let _l = lock(&l);
        let known = self.require(id)?;
        // The file is the truth: the server and the user may have changed titles in it.
        let mut s = self.read_song(id).unwrap_or_else(|_| (*known).clone());
        f(&mut s);
        s.id = id.into();
        self.store(s)
    }
    fn lock_for(&self, id: &str) -> Arc<Mutex<()>> {
        lock(&self.locks).entry(id.into()).or_default().clone()
    }

    /// Deletes a package, or the leftovers of an unfinished one.
    pub fn delete(&self, id: &str) -> Result<()> {
        let dir = self.dir(id)?;
        if !is_draft(id) && self.get(&draft_of(id)).is_some() {
            self.delete(&draft_of(id))?
        }
        let l = self.lock_for(id);
        let _l = lock(&l);
        let known = write(self.shelf(id)).remove(id);
        if !dir.exists() {
            return if known.is_some() {
                Ok(())
            } else {
                Err(PipelineError::not_found(format_args!("song {id}")))
            };
        }
        // song.json first: if a player still holds an audio file open, the song is gone from the
        // list anyway.
        match fs::remove_file(dir.join(SONG)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if let Some(s) = known {
                    write(self.shelf(id)).insert(id.into(), s);
                }
                return Err(e.into());
            }
            _ => {}
        }
        if let Err(e) = remove_dir_retry(&dir) {
            tracing::warn!(song = id, error = %e, "some files are in use and remain until the next clean-up")
        }
        lock(&self.locks).remove(id);
        // Only if this was the last one.
        if is_draft(id) {
            let _ = fs::remove_dir(self.root.join(DRAFTS));
        }
        Ok(())
    }

    pub(crate) fn adopting(&self) -> MutexGuard<'_, ()> {
        lock(&self.adopting)
    }
    pub(crate) fn is_free(&self, id: &str) -> bool {
        valid_id(id) && self.get(id).is_none() && !self.root.join(id).exists()
    }
    /// Moves a complete, checked folder in as `song.id`. `replace` allows that id to be taken
    /// already.
    pub(crate) fn adopt(&self, from: &Path, song: Song, replace: bool) -> Result<Arc<Song>> {
        let (dir, old) = (self.dir(&song.id)?, self.root.join(format!("{OLD}{}", song.id)));
        write_json(&from.join(SONG), &SongFile { version: PACKAGE_VERSION, song: &song })?;
        let l = self.lock_for(&song.id);
        let _l = lock(&l);
        let busy = |e: std::io::Error| {
            PipelineError::new(kara_core::ErrorCode::Conflict, format!("the song is in use: {e}"))
        };
        if dir.exists() {
            if !replace {
                return Err(PipelineError::new(
                    kara_core::ErrorCode::Conflict,
                    "the song exists already",
                ));
            }
            if old.exists() {
                remove_dir_retry(&old)?
            }
            // Fails on Windows while somebody plays the song.
            rename_retry(&dir, &old).map_err(busy)?;
        }
        if let Err(e) = rename_retry(from, &dir) {
            if old.exists() {
                rename_retry(&old, &dir)?
            }
            return Err(e.into());
        }
        let song = Arc::new(song);
        write(&self.songs).insert(song.id.clone(), song.clone());
        if old.exists()
            && let Err(e) = remove_dir_retry(&old)
        {
            tracing::warn!(song = %song.id, error = %e, "the replaced files remain until the next start")
        }
        Ok(song)
    }

    /// Copies a package folder from elsewhere, e.g. a backup. Keeps its id if free, otherwise
    /// assigns a new one.
    pub fn import_folder(&self, from: &Path) -> Result<Arc<Song>> {
        let text = fs::read(from.join(SONG))
            .map_err(|_| PipelineError::invalid("the folder has no song.json"))?;
        let v: Value = serde_json::from_slice(&text)
            .map_err(|e| PipelineError::invalid(format!("song.json: {e}")))?;
        let old = v.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        let id = if valid_id(&old) && !self.root.join(&old).exists() { old } else { new_id() };
        // The copy gets its final name only when complete.
        let tmp = self.root.join(format!("{STAGING}{id}"));
        let done = (|| -> Result<Arc<Song>> {
            copy_dir(from, &tmp)?;
            for f in [SONG, CHART] {
                let Some(mut v) = read_json::<Value>(&tmp.join(f))? else { continue };
                v[if f == SONG { "id" } else { "song_id" }] = id.clone().into();
                write_json(&tmp.join(f), &v)?;
            }
            fs::rename(&tmp, self.root.join(&id))?;
            let song = self.read_song(&id).map_err(|p| PipelineError::invalid(p.detail))?;
            let song = Arc::new(song);
            write(&self.songs).insert(id.clone(), song.clone());
            Ok(song)
        })();
        if done.is_err() {
            let _ = fs::remove_dir_all(&tmp);
            let _ = fs::remove_dir_all(self.root.join(&id));
        }
        done
    }

    /// Compares every package with its files. Reads no audio. `running` lists songs being imported.
    pub fn check(&self, running: &[String]) -> Vec<Problem> {
        let mut out: Vec<Problem> = self
            .problems()
            .into_iter()
            .filter(|p| {
                !running.contains(&p.song_id)
                    && self.get(&p.song_id).is_none()
                    && self.root.join(&p.song_id).is_dir()
            })
            .collect();
        for s in self.sorted(|_| true) {
            let Ok(dir) = self.dir(&s.id) else { continue };
            for a in s.stems.values().chain(&s.video).chain(&s.cover) {
                let kind = match fs::metadata(dir.join(&a.path)) {
                    Err(_) => ProblemKind::MissingFile,
                    Ok(m) if m.len() as f64 != a.bytes => ProblemKind::SizeMismatch,
                    _ => continue,
                };
                out.push(Problem { song_id: s.id.clone(), kind, detail: a.path.clone() });
            }
            for (need, f) in [(s.readiness.lyrics, CHART), (s.readiness.melody, F0)] {
                if need && !dir.join(f).is_file() {
                    out.push(Problem {
                        song_id: s.id.clone(),
                        kind: ProblemKind::MissingFile,
                        detail: f.into(),
                    })
                }
            }
        }
        out.dedup();
        out
    }
    /// Drops references to files that no longer exist, so that the interface shows the truth.
    pub fn repair(&self, id: &str) -> Result<Arc<Song>> {
        let dir = self.dir(id)?;
        let ok = |a: &Asset| dir.join(&a.path).is_file();
        let (chart, f0) = (dir.join(CHART).is_file(), dir.join(F0).is_file());
        self.update(id, |s| {
            s.stems.retain(|_, a| ok(a));
            s.video = s.video.take().filter(ok);
            s.cover = s.cover.take().filter(ok);
            let r = &mut s.readiness;
            r.video &= s.video.is_some();
            r.stems &= s.stems.contains_key("instrumental");
            r.lyrics &= chart;
            r.timing &= chart;
            r.melody &= f0 && chart;
            r.playable = r.stems || s.stems.contains_key("original");
        })
    }

    pub fn storage(&self) -> StorageStats {
        let mut st = StorageStats {
            songs: self.list().len() as u32,
            free_bytes: kara_ml::disk_free_bytes(&self.root),
            ..Default::default()
        };
        walk(&self.root, &mut |p, n| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let kind = if p.parent().and_then(|d| d.file_name()).is_some_and(|d| d == WORK) {
                "work"
            } else if name == "original.flac" {
                "original"
            } else if name.ends_with(".flac") {
                "stems"
            } else if name.starts_with("video.") {
                "video"
            } else {
                "other"
            };
            st.bytes += n;
            *st.by_kind.entry(kind.into()).or_default() += n;
        });
        st
    }

    /// Describes a file in the package.
    pub fn asset(&self, id: &str, name: &str, gain_db: f32) -> Result<Asset> {
        asset_in(&self.dir(id)?, name, gain_db)
    }
}
pub(crate) fn asset_in(dir: &Path, name: &str, gain_db: f32) -> Result<Asset> {
    let m = fs::metadata(dir.join(name))?;
    let ext = name.rsplit('.').next().unwrap_or("");
    let mime = match ext {
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    Ok(Asset { path: name.into(), mime: mime.into(), bytes: m.len() as f64, gain_db })
}

/// Rejects charts that would break players or scoring.
pub fn validate_chart(c: &Chart) -> Result<()> {
    let bad = |m: String| Err(PipelineError::invalid(m));
    if c.version != PACKAGE_VERSION {
        return bad(format!("chart version {}", c.version));
    }
    let mut ids = std::collections::HashSet::new();
    for (i, l) in c.lines.iter().enumerate() {
        if l.id.is_empty() || !ids.insert(&l.id) {
            return bad(format!("line {i}: id is empty or used twice"));
        }
        if l.end_ms < l.start_ms || l.tokens.iter().any(|t| t.end_ms < t.start_ms) {
            return bad(format!("line {i}: ends before it starts"));
        }
        if l.tokens.windows(2).any(|w| w[1].start_ms < w[0].start_ms) {
            return bad(format!("line {i}: words are out of order"));
        }
    }
    // Lines without a time yet may stand anywhere: someone is still tapping them. Such a chart does
    // not count as timed.
    let timed: Vec<u32> = c.lines.iter().filter(|l| l.end_ms > 0).map(|l| l.start_ms).collect();
    if timed.windows(2).any(|w| w[1] < w[0]) {
        return bad("lines are out of order".into());
    }
    for (i, n) in c.notes.iter().enumerate() {
        if n.end_ms <= n.start_ms || !n.midi.is_finite() || !(0.0..=127.0).contains(&n.midi) {
            return bad(format!("note {i} is invalid"));
        }
        let line_ok = n.line.is_none_or(|l| {
            c.lines
                .get(l as usize)
                .is_some_and(|l| n.token.is_none_or(|t| (t as usize) < l.tokens.len()))
        });
        if !line_ok || (n.line.is_none() && n.token.is_some()) {
            return bad(format!("note {i} points to a missing word"));
        }
    }
    if c.offset_ms.abs() > 60_000 {
        return bad("offset is out of range".into());
    }
    Ok(())
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
fn valid_file(n: &str) -> bool {
    !n.is_empty()
        && !n.starts_with('.')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

pub(crate) fn upgrade(dir: &Path, from: u32) -> Result<()> {
    migrate_dir(dir, from, PACKAGE_VERSION, MIGRATIONS)
}
fn migrate_dir(dir: &Path, from: u32, to: u32, steps: &[Migration]) -> Result<()> {
    for f in [CHART, F0, CONFLICTS, CANDIDATES, SONG] {
        let Some(mut v) = read_json::<Value>(&dir.join(f))? else { continue };
        for step in
            steps.iter().take(to.saturating_sub(1) as usize).skip(from.saturating_sub(1) as usize)
        {
            step(f, &mut v)
        }
        if (f == SONG || f == CHART)
            && let Some(o) = v.as_object_mut()
        {
            o.insert("version".into(), to.into());
        }
        write_json(&dir.join(f), &v)?;
    }
    Ok(())
}

pub(crate) fn read_json<T: DeserializeOwned>(p: &Path) -> Result<Option<T>> {
    match fs::read(p) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| PipelineError::internal(format!("{}: {e}", p.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// Writes to a temporary file, syncs, then renames. A crash leaves either the old or the new file.
pub(crate) fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    write_bytes(p, &serde_json::to_vec(v)?)
}
/// Copies a file in the same way. Without a source, the target goes too.
pub(crate) fn copy_part(from: &Path, to: &Path) -> Result<()> {
    match fs::read(from) {
        Ok(b) => write_bytes(to, &b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match fs::remove_file(to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
        Err(e) => Err(e.into()),
    }
}
fn write_bytes(p: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?
    }
    // Unique, because two tasks may write the same file at once.
    let tmp = p.with_extension(format!("{}.tmp", uuid::Uuid::now_v7().simple()));
    let r = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        rename_retry(&tmp, p)
    })();
    if let Err(e) = r {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}
/// Virus scanners and players hold files open for moments on Windows.
pub(crate) fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut wait = 5;
    loop {
        match fs::rename(from, to) {
            Err(e) if wait < 400 && cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2
            }
            r => return r,
        }
    }
}
pub(crate) fn remove_dir_retry(d: &Path) -> std::io::Result<()> {
    let mut wait = 10;
    loop {
        match fs::remove_dir_all(d) {
            Err(_) if d.exists() && wait < 200 => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2
            }
            r => return r,
        }
    }
}
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let t = e.file_type()?;
        // Links could point anywhere, so only real files and folders are taken.
        if t.is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()))?
        } else if t.is_file() {
            fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}
fn walk(d: &Path, f: &mut impl FnMut(&Path, u64)) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            walk(&e.path(), f)
        } else if t.is_file()
            && let Ok(m) = e.metadata()
        {
            f(&e.path(), m.len())
        }
    }
}
fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn read<T>(m: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    m.read().unwrap_or_else(|e| e.into_inner())
}
fn write<T>(m: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    m.write().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::song;
    use kara_core::{Line, LyricOrigin, Note, Part, Token};

    pub(crate) fn chart(id: &str) -> Chart {
        let t = |s: &str, a, b| Token {
            text: s.into(),
            start_ms: a,
            end_ms: b,
            ruby: None,
            roman: None,
            confidence: 1.0,
        };
        Chart {
            version: 1,
            song_id: id.into(),
            lines: vec![Line {
                id: "l0".into(),
                start_ms: 0,
                end_ms: 900,
                part: Part::A,
                background: false,
                spoken: None,
                tokens: vec![t("你", 0, 400), t("好", 400, 900)],
                translations: Default::default(),
                origin: LyricOrigin::User,
                confidence: 1.0,
            }],
            notes: vec![Note {
                start_ms: 0,
                end_ms: 400,
                midi: 60.0,
                part: Part::A,
                line: Some(0),
                token: Some(0),
                confidence: 1.0,
            }],
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        }
    }

    #[test]
    fn survives_reopen_and_reports_damage() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        lib.insert(song("a")).unwrap();
        lib.insert(song("b")).unwrap();
        lib.save_chart(&chart("a")).unwrap();
        lib.update("a", |s| s.title = "新".into()).unwrap();
        fs::write(d.path().join("b/song.json"), "{ half").unwrap();
        fs::create_dir(d.path().join("c")).unwrap();
        let lib = Library::open(d.path()).unwrap();
        assert_eq!(lib.list().len(), 1);
        assert_eq!(lib.get("a").unwrap().title, "新");
        assert_eq!(lib.chart("a").unwrap(), chart("a"));
        let mut kinds: Vec<_> = lib.problems().into_iter().map(|p| (p.song_id, p.kind)).collect();
        kinds.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            kinds,
            [
                ("b".to_string(), ProblemKind::Unreadable),
                ("c".to_string(), ProblemKind::Incomplete)
            ]
        );
        assert!(
            !fs::read_dir(d.path().join("a"))
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|e| e == "tmp"))
        );
    }
    #[test]
    fn newer_packages_are_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        lib.insert(song("a")).unwrap();
        let p = d.path().join("a/song.json");
        let text = fs::read_to_string(&p).unwrap().replace("\"version\":1", "\"version\":99");
        fs::write(&p, &text).unwrap();
        assert_eq!(lib.rescan().unwrap()[0].kind, ProblemKind::TooNew);
        assert_eq!(fs::read_to_string(&p).unwrap(), text);
    }
    #[test]
    fn migration_runs_the_missing_steps_in_order() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("song.json"), r#"{"version":1,"log":[]}"#).unwrap();
        fn a(f: &str, v: &mut Value) {
            if f == "song.json" {
                v["log"].as_array_mut().unwrap().push(2.into())
            }
        }
        fn b(f: &str, v: &mut Value) {
            if f == "song.json" {
                v["log"].as_array_mut().unwrap().push(3.into())
            }
        }
        migrate_dir(d.path(), 1, 3, &[a, b]).unwrap();
        assert_eq!(
            read_json::<Value>(&d.path().join("song.json")).unwrap().unwrap(),
            serde_json::json!({"version": 3, "log": [2, 3]})
        );
        assert_eq!(
            MIGRATIONS.len() as u32,
            PACKAGE_VERSION - 1,
            "every version needs its migration"
        );
    }
    #[test]
    fn ids_and_names_cannot_escape() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        lib.insert(song("a")).unwrap();
        for id in ["..", "a/b", "a\\b", "", "C:"] {
            assert!(lib.dir(id).is_err(), "{id}");
            assert!(lib.delete(id).is_err())
        }
        for f in ["../a/song.json", "work/heard.json", "..", ".x", "a:b"] {
            assert!(lib.file("a", f).is_err(), "{f}")
        }
        assert!(lib.file("a", "song.json").is_ok());
    }
    #[test]
    fn check_and_repair_missing_files() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        lib.insert(song("a")).unwrap();
        fs::write(d.path().join("a/original.flac"), "12345").unwrap();
        let ok = lib.asset("a", "original.flac", 0.0).unwrap();
        lib.update("a", |s| {
            s.stems.insert("original".into(), ok.clone());
            s.stems.insert("instrumental".into(), Asset { path: "instrumental.flac".into(), ..ok });
            s.readiness.stems = true;
            s.readiness.playable = true
        })
        .unwrap();
        assert_eq!(
            lib.check(&[]).iter().map(|p| p.kind).collect::<Vec<_>>(),
            [ProblemKind::MissingFile]
        );
        let s = lib.repair("a").unwrap();
        assert!(!s.readiness.stems && s.readiness.playable && lib.check(&[]).is_empty());
        assert_eq!(lib.storage().by_kind["original"], 5);
    }
    #[test]
    fn imports_a_folder_and_avoids_id_clashes() {
        let d = tempfile::tempdir().unwrap();
        let a = Library::open(d.path().join("a")).unwrap();
        a.insert(song("x")).unwrap();
        a.save_chart(&chart("x")).unwrap();
        let b = Library::open(d.path().join("b")).unwrap();
        assert_eq!(b.import_folder(&d.path().join("a/x")).unwrap().id, "x");
        let second = b.import_folder(&d.path().join("a/x")).unwrap();
        assert_ne!(second.id, "x");
        assert_eq!(b.chart(&second.id).unwrap().song_id, second.id);
        assert!(b.import_folder(d.path()).is_err());
        b.delete("x").unwrap();
        assert!(b.get("x").is_none() && !d.path().join("b/x").exists());
    }
    #[test]
    fn invalid_charts_are_rejected() {
        assert!(validate_chart(&chart("a")).is_ok());
        let edit = |f: &dyn Fn(&mut Chart)| {
            let mut c = chart("a");
            f(&mut c);
            validate_chart(&c).is_err()
        };
        assert!(edit(&|c| c.notes[0].token = Some(9)));
        assert!(edit(&|c| c.notes[0].midi = f32::NAN));
        assert!(edit(&|c| c.lines[0].tokens[1].end_ms = 1));
        assert!(edit(&|c| {
            let l = c.lines[0].clone();
            c.lines.push(l)
        }));
    }
    #[test]
    fn parallel_updates_do_not_lose_changes() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        lib.insert(song("a")).unwrap();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..10 {
                        lib.update("a", |s| s.play_count += 1).unwrap();
                    }
                });
            }
        });
        assert_eq!(lib.rescan().unwrap().len(), 0);
        assert_eq!(lib.get("a").unwrap().play_count, 40);
    }
}
