//! Where the models are. Together with the Python environment that runs them they take many
//! gigabytes, so they can be on another disk than the songs and settings.
use crate::{config::ServerConfig, util::write_atomic};
use kara_core::{ApiError, ErrorCode, held};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

/// In the data folder. Not part of the settings: a backup from another computer must not change it.
const POINTER: &str = "models-folder.json";
/// In a folder chosen by the user: everything in it is ours.
const MARKER: &str = ".keyup-models";
const FOLDER: &str = "KeyUp";
/// Being copied.
const TEMP: &str = ".moving";
/// Must stay free on the new disk.
const SPARE: u64 = 512 << 20;

#[derive(serde::Serialize, serde::Deserialize)]
struct Pointer {
    folder: PathBuf,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Places {
    data: PathBuf,
    /** What the user is shown. */
    pub folder: PathBuf,
    pub models: PathBuf,
    /** The Python environment and the cache of its installer. */
    pub runtime: PathBuf,
    /** Set by an argument or an environment variable. */
    pub fixed: bool,
}
impl Places {
    pub fn of(cfg: &ServerConfig) -> Self {
        let data = cfg.data_dir.clone();
        if cfg.models_dir != data.join("models") {
            let models = cfg.models_dir.clone();
            return Self {
                folder: models.clone(),
                models,
                runtime: data.clone(),
                data,
                fixed: true,
            };
        }
        let chosen = fs::read(data.join(POINTER))
            .ok()
            .and_then(|b| serde_json::from_slice::<Pointer>(&b).ok())
            .map(|p| p.folder)
            .filter(|p| p.is_absolute());
        Self::at(&data, chosen)
    }
    /// `None`: the data folder.
    pub fn at(data: &Path, chosen: Option<PathBuf>) -> Self {
        let folder = chosen.unwrap_or_else(|| data.into());
        // Outside Windows an environment consists of links, which exFAT cannot hold.
        let runtime = if cfg!(windows) || kara_ml::supports_links(&folder) {
            folder.clone()
        } else {
            data.into()
        };
        Self { data: data.into(), models: folder.join("models"), folder, runtime, fixed: false }
    }
    pub fn data(&self) -> &Path {
        &self.data
    }
    pub fn standard(&self) -> bool {
        self.folder == self.data
    }
    /// The disk is not connected, or the folder was deleted.
    pub fn missing(&self) -> bool {
        !self.fixed && !self.standard() && !self.models.is_dir()
    }
    pub fn save(&self) -> io::Result<()> {
        let file = self.data.join(POINTER);
        if self.standard() {
            return match fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let p = Pointer { folder: self.folder.clone() };
        write_atomic(&file, &serde_json::to_vec_pretty(&p)?)
    }
    /// What moves along, with its new place.
    fn parts(&self, to: &Self) -> Vec<(PathBuf, PathBuf)> {
        let mut v = vec![(self.models.clone(), to.models.clone())];
        if self.runtime != to.runtime {
            v.push((self.runtime.join("worker-env"), to.runtime.join("worker-env")));
        }
        v
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FolderInfo {
    pub path: PathBuf,
    /** Where it is unless the user chooses something else. */
    pub default_path: PathBuf,
    /** Set by an argument or an environment variable, so it cannot be changed here. */
    pub fixed: bool,
    pub missing: bool,
    pub free_bytes: Option<f64>,
    pub moving: Option<Moving>,
    /** Why the last move did not work. Everything is still in the old folder then. */
    pub error: Option<ApiError>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct Moving {
    pub path: PathBuf,
    pub progress: f32,
    /** Everything is in the new folder; the old files are being deleted. */
    pub cleaning: bool,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct FolderCheck {
    /** The folder that will be used, e.g. `D:\KeyUp` for `D:\`. */
    pub path: PathBuf,
    /** What has to be moved. */
    pub bytes: f64,
    pub free_bytes: Option<f64>,
    pub fits: bool,
}

fn invalid(why: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, why)
}
/// Only a folder that is empty or already ours is used as it is. In any other one we make our own:
/// moving later takes everything along, which must not include files of other programs.
fn own(p: &Path, data: &Path) -> Result<PathBuf, ApiError> {
    let ours = |p: &Path| {
        p == data
            || p.join(MARKER).is_file()
            || p.parent().is_some() && fs::read_dir(p).map_or(true, |mut d| d.next().is_none())
    };
    let mut p = p.to_path_buf();
    for _ in 0..3 {
        if ours(&p) {
            return Ok(p);
        }
        p.push(FOLDER);
    }
    Err(invalid("choose an empty folder"))
}
/// Links resolved, even if the last parts do not exist yet.
fn real(p: &Path) -> PathBuf {
    match (p.canonicalize(), p.parent(), p.file_name()) {
        (Ok(p), ..) => p,
        (_, Some(up), Some(name)) => real(up).join(name),
        _ => p.into(),
    }
}
/// Makes nothing yet. `None`: the standard folder.
pub fn choose(now: &Places, to: Option<&str>) -> Result<Places, ApiError> {
    let to = match to.map(str::trim).filter(|t| !t.is_empty()) {
        None => None,
        Some(t) => {
            let p = Path::new(t);
            if !p.is_absolute() {
                return Err(invalid("the path must be absolute"));
            }
            let p = std::path::absolute(p).map_err(|e| invalid(e.to_string()))?;
            if !p.ancestors().any(Path::is_dir) {
                return Err(invalid("there is no such disk"));
            }
            Some(own(&p, &now.data)?).filter(|p| real(p) != real(&now.data))
        }
    };
    let to = Places::at(&now.data, to);
    if real(&to.folder) != real(&now.folder) {
        for (from, new) in now.parts(&to) {
            let (from, new) = (real(&from), real(&new));
            if new.starts_with(&from) || from.starts_with(&new) {
                return Err(invalid("the new folder is inside the old one"));
            }
        }
    }
    Ok(to)
}
/// Whether it can be written to.
pub fn prepare(to: &Places) -> Result<(), ApiError> {
    let probe = to.folder.join(".write-test");
    fs::create_dir_all(&to.models)
        .and_then(|_| fs::write(&probe, b""))
        .and_then(|_| fs::remove_file(&probe))
        .and_then(|_| if to.standard() { Ok(()) } else { fs::write(to.folder.join(MARKER), b"") })
        .map_err(|e| invalid(format!("the folder is not writable: {}", e.kind())))
}
pub fn check(now: &Places, to: &Places) -> FolderCheck {
    let same = real(&to.folder) == real(&now.folder);
    let bytes = if same { 0 } else { list(now, to).map_or(0, |l| need(&l)) };
    let free = kara_ml::disk_free_bytes(&to.folder);
    FolderCheck {
        path: to.folder.clone(),
        bytes: bytes as f64,
        free_bytes: free.map(|f| f as f64),
        fits: bytes == 0 || free.is_none_or(|f| f >= bytes + SPARE) || links(now, to),
    }
}

struct Item {
    from: PathBuf,
    to: PathBuf,
    meta: fs::Metadata,
}
impl Item {
    /// Copies keep the time of the original, which FAT rounds to two seconds.
    fn done(&self) -> bool {
        let Ok(m) = fs::symlink_metadata(&self.to) else { return false };
        if self.meta.is_symlink() {
            return m.is_symlink() || self.to.exists();
        }
        let near = |a: io::Result<std::time::SystemTime>, b: io::Result<_>| match (a, b) {
            (Ok(a), Ok(b)) => {
                a.duration_since(b).unwrap_or_else(|e| e.duration()).le(&Duration::from_secs(2))
            }
            _ => false,
        };
        m.is_file() && m.len() == self.meta.len() && near(m.modified(), self.meta.modified())
    }
}
fn list(now: &Places, to: &Places) -> io::Result<Vec<Item>> {
    let mut all = vec![];
    for (from, to) in now.parts(to) {
        walk(&from, &to, &mut all)?
    }
    Ok(all)
}
fn walk(from: &Path, to: &Path, out: &mut Vec<Item>) -> io::Result<()> {
    let dir = match fs::read_dir(from) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        d => d?,
    };
    for e in dir {
        let e = e?;
        let (from, to) = (e.path(), to.join(e.file_name()));
        if e.file_name().to_string_lossy().ends_with(TEMP) {
            continue;
        }
        let meta = match fs::symlink_metadata(&from) {
            // A download has just finished or was given up.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            m => m?,
        };
        if meta.is_dir() { walk(&from, &to, out)? } else { out.push(Item { from, to, meta }) }
    }
    Ok(())
}
fn need(l: &[Item]) -> u64 {
    l.iter().filter(|i| !i.meta.is_symlink() && !i.done()).map(|i| i.meta.len()).sum()
}
/// On the same volume nothing has to be copied: the files just get another name.
fn links(now: &Places, to: &Places) -> bool {
    let mut near = to.folder.clone();
    while !near.is_dir() {
        if !near.pop() {
            return false;
        }
    }
    let (a, b) = (now.models.join(".link-test"), near.join(".link-test"));
    let r = fs::write(&a, b"").and_then(|_| fs::hard_link(&a, &b));
    let _ = (fs::remove_file(&a), r.is_ok() && fs::remove_file(&b).is_ok());
    r.is_ok()
}

#[derive(Debug)]
pub enum Stop {
    Cancelled,
    Failed(ApiError),
}
impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        let code = if kara_ml::is_disk_full(&e) {
            ErrorCode::DiskFull
        } else if held::is_held(&e) {
            ErrorCode::FileHeld
        } else {
            ErrorCode::Internal
        };
        Self::Failed(ApiError::new(code, e.to_string()))
    }
}
/// Virus scanners hold new programs for a while.
fn patient<T>(cancel: &CancellationToken, mut f: impl FnMut() -> io::Result<T>) -> Result<T, Stop> {
    let start = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        match f() {
            Err(e) if held::is_held(&e) && start.elapsed() < held::SCAN => {
                std::thread::sleep(Duration::from_millis(200))
            }
            r => return Ok(r?),
        }
    }
}

/// Copies while the models stay in use. Running it again copies only what has changed since.
/// `made` collects the new files for [`undo`]. Blocking.
pub fn copy(
    now: &Places,
    to: &Places,
    made: &mut Vec<PathBuf>,
    cancel: &CancellationToken,
    progress: &dyn Fn(f32),
) -> Result<(), Stop> {
    let all = list(now, to)?;
    let total = need(&all);
    if total > 0
        && let Some(free) = kara_ml::disk_free_bytes(&to.folder)
        && free < total + SPARE
        && !links(now, to)
    {
        return Err(Stop::Failed(ApiError::new(
            ErrorCode::DiskFull,
            format!("{} MB needed, {} MB free", (total + SPARE) >> 20, free >> 20),
        )));
    }
    let done = AtomicU64::new(0);
    for i in all.iter().filter(|i| !i.done()) {
        if cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        if let Some(d) = i.to.parent() {
            fs::create_dir_all(d)?
        }
        let mut name = i.to.clone().into_os_string();
        name.push(TEMP);
        let tmp = PathBuf::from(name);
        let _ = fs::remove_file(&tmp);
        let r = one(i, &tmp, cancel, &|n| {
            let n = done.fetch_add(n, Relaxed) + n;
            progress(n as f32 / total.max(1) as f32)
        })
        .and_then(|()| patient(cancel, || fs::rename(&tmp, &i.to)));
        if let Err(e) = r {
            let _ = fs::remove_file(&tmp);
            // Deleted since the list was made, such as the first part of a finished download.
            if fs::symlink_metadata(&i.from).is_err() && now.models.is_dir() {
                continue;
            }
            return Err(e);
        }
        made.push(i.to.clone());
    }
    Ok(())
}
fn one(
    i: &Item,
    tmp: &Path,
    cancel: &CancellationToken,
    progress: &dyn Fn(u64),
) -> Result<(), Stop> {
    if i.meta.is_symlink() && link(&fs::read_link(&i.from)?, tmp).is_ok() {
        return Ok(());
    }
    if fs::hard_link(&i.from, tmp).is_ok() {
        progress(i.meta.len());
        return Ok(());
    }
    transfer(i, tmp, cancel, progress)
}
fn transfer(
    i: &Item,
    tmp: &Path,
    cancel: &CancellationToken,
    progress: &dyn Fn(u64),
) -> Result<(), Stop> {
    let mut from = patient(cancel, || fs::File::open(&i.from))?;
    let mut to = fs::File::create(tmp)?;
    let mut buf = vec![0; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        let n = io::Read::read(&mut from, &mut buf)?;
        if n == 0 {
            break;
        }
        io::Write::write_all(&mut to, &buf[..n])?;
        progress(n as u64);
    }
    let meta = from.metadata()?;
    // The original is deleted afterwards, so the big files have to be on the disk by then. For
    // tens of thousands of small ones this would take very long, and they can be installed again.
    if meta.len() > 8 << 20 {
        to.sync_all()?;
    }
    if let Ok(t) = meta.modified() {
        to.set_modified(t)?;
    }
    drop(to);
    #[cfg(unix)]
    fs::set_permissions(tmp, meta.permissions())?;
    Ok(())
}
#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}
/// Needs a permission that most users do not have; then the content is copied.
#[cfg(windows)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    if at.parent().is_some_and(|d| d.join(target).is_dir()) {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    }
}

/// Removes what [`copy`] made.
pub fn undo(to: &Places, made: &[PathBuf]) {
    for f in made {
        let _ = fs::remove_file(f);
    }
    tidy(to)
}
fn tidy(p: &Places) {
    empty(&p.models);
    if p.standard() {
        let _ = fs::create_dir_all(&p.models);
    } else {
        empty(&p.runtime.join("worker-env"));
        let left = fs::read_dir(&p.folder)
            .map_or(0, |d| d.flatten().filter(|e| e.file_name() != MARKER).count());
        if left == 0 {
            let _ = fs::remove_file(p.folder.join(MARKER));
            let _ = fs::remove_dir(&p.folder);
        }
    }
}
/// Deletes the old files, but only those that are at the new place. Returns how many are left.
/// Blocking.
pub fn clean(old: &Places, new: &Places, cancel: &CancellationToken) -> usize {
    let mut left = 0;
    for i in list(old, new).unwrap_or_default() {
        if !i.done() || patient(cancel, || remove(&i)).is_err() {
            left += 1;
        }
    }
    if old.runtime != new.runtime {
        // Only saves downloads when the environment is installed again.
        let _ = fs::remove_dir_all(old.runtime.join("cache/uv"));
        let _ = fs::remove_dir_all(old.runtime.join("worker-env-old"));
        let _ = fs::remove_dir(old.runtime.join("cache"));
        empty(&old.runtime.join("worker-env"));
    }
    tidy(old);
    left
}
fn remove(i: &Item) -> io::Result<()> {
    match fs::remove_file(&i.from) {
        // Windows treats links to folders as folders.
        Err(_) if i.meta.is_symlink() => fs::remove_dir(&i.from),
        r => r,
    }
}
fn empty(dir: &Path) {
    if fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            empty(&e.path())
        }
        // Fails when something is in it, as intended.
        let _ = fs::remove_dir(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn put(p: PathBuf, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap()
    }
    fn set_up() -> (tempfile::TempDir, Places) {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        put(data.join("models/a/weights.bin"), "weights");
        put(data.join("models/permitted.json"), "[]");
        put(data.join("worker-env/Lib/x.py"), "x");
        put(data.join("cache/uv/x"), "x");
        put(data.join("cache/media/x"), "x");
        put(data.join("karaoke.db"), "db");
        (t, Places::at(&data, None))
    }
    fn go(now: &Places, to: &Places) {
        let c = CancellationToken::new();
        prepare(to).unwrap();
        copy(now, to, &mut vec![], &c, &|_| {}).map_err(|_| "copy").unwrap();
        to.save().unwrap();
        assert_eq!(clean(now, to, &c), 0);
    }

    #[test]
    fn moves_models_and_python_there_and_back() {
        let (t, now) = set_up();
        let to = choose(&now, t.path().join("big").to_str()).unwrap();
        assert_eq!(to.folder, t.path().join("big"));
        assert_eq!(check(&now, &to).bytes, 10.0);
        go(&now, &to);
        assert_eq!(fs::read_to_string(to.models.join("a/weights.bin")).unwrap(), "weights");
        assert!(to.runtime.join("worker-env/Lib/x.py").is_file());
        assert!(!now.models.join("a").exists() && !now.data.join("worker-env").exists());
        assert!(!now.data.join("cache/uv").exists());
        assert!(now.data.join("cache/media/x").is_file() && now.data.join("karaoke.db").is_file());
        let cfg = ServerConfig::new(&now.data);
        assert_eq!(Places::of(&cfg), to);
        assert!(!to.missing());

        let back = choose(&to, None).unwrap();
        go(&to, &back);
        assert_eq!(Places::of(&cfg), now);
        assert!(now.models.join("a/weights.bin").is_file());
        assert!(!to.folder.exists(), "nothing is left of the folder");
    }
    #[test]
    fn makes_its_own_folder_next_to_other_files() {
        let (t, now) = set_up();
        let other = t.path().join("ai");
        put(other.join("models/theirs.bin"), "theirs");
        let to = choose(&now, other.to_str()).unwrap();
        assert_eq!(to.folder, other.join("KeyUp"));
        go(&now, &to);
        // Chosen again it is the same one, although it is no longer empty.
        assert_eq!(choose(&to, other.to_str()).unwrap(), to);
        go(&to, &choose(&to, None).unwrap());
        assert!(other.join("models/theirs.bin").is_file() && !other.join("KeyUp").exists());
        // The top of a disk is never used directly, even when it is empty.
        let top = if cfg!(windows) { r"C:\" } else { "/" };
        assert_eq!(choose(&now, Some(top)).unwrap().folder, Path::new(top).join("KeyUp"));
    }
    #[test]
    fn refuses_folders_that_cannot_work() {
        let (_t, now) = set_up();
        for bad in ["models", "D:x", "../x"] {
            assert!(choose(&now, Some(bad)).is_err(), "{bad}");
        }
        assert!(choose(&now, now.models.join("a/b").to_str()).is_err());
        assert!(choose(&now, now.data.to_str()).unwrap().standard());
        let file = now.data.join("karaoke.db");
        assert!(choose(&now, file.join("x").to_str()).is_ok_and(|p| prepare(&p).is_err()));
    }
    #[test]
    fn a_stopped_move_leaves_everything_where_it_was() {
        let (t, now) = set_up();
        let to = choose(&now, t.path().join("big").to_str()).unwrap();
        prepare(&to).unwrap();
        let (c, mut made) = (CancellationToken::new(), vec![]);
        let seen = Mutex::new(0);
        let r = copy(&now, &to, &mut made, &c, &|_| {
            *seen.lock().unwrap() += 1;
            c.cancel()
        });
        assert!(matches!(r, Err(Stop::Cancelled)) && *seen.lock().unwrap() == 1);
        undo(&to, &made);
        assert!(!to.folder.exists());
        assert!(now.models.join("a/weights.bin").is_file());
        assert!(now.data.join("worker-env/Lib/x.py").is_file());
    }
    /// The tests run on one volume, where files are linked instead.
    #[test]
    fn a_copy_on_another_disk_counts_as_done() {
        let (t, now) = set_up();
        let from = now.models.join("a/weights.bin");
        let old = std::time::SystemTime::now() - Duration::from_secs(86_400);
        fs::File::options().write(true).open(&from).unwrap().set_modified(old).unwrap();
        let (to, meta) = (t.path().join("copy"), fs::symlink_metadata(&from).unwrap());
        let i = Item { from, to: to.clone(), meta };
        let n = AtomicU64::new(0);
        let count = |x| {
            n.fetch_add(x, Relaxed);
        };
        assert!(!i.done());
        transfer(&i, &to, &CancellationToken::new(), &count).map_err(|_| "copy").unwrap();
        assert!(i.done() && n.load(Relaxed) == 7);
        assert_eq!(fs::read_to_string(&to).unwrap(), "weights");
        fs::write(&to, "changed").unwrap();
        assert!(!i.done(), "same length, but not the same file");
    }
    #[test]
    fn copies_again_what_changed_and_keeps_what_was_not_copied() {
        let (t, now) = set_up();
        let to = choose(&now, t.path().join("big").to_str()).unwrap();
        prepare(&to).unwrap();
        let c = CancellationToken::new();
        copy(&now, &to, &mut vec![], &c, &|_| {}).map_err(|_| "copy").unwrap();
        // Replaced as a download does it, so that it is not the same file under two names.
        fs::remove_file(now.models.join("permitted.json")).unwrap();
        put(now.models.join("permitted.json"), "[\"a\"]");
        let mut made = vec![];
        copy(&now, &to, &mut made, &c, &|_| {}).map_err(|_| "copy").unwrap();
        assert_eq!(made, [to.models.join("permitted.json")]);
        put(now.models.join("late.bin"), "late");
        assert_eq!(clean(&now, &to, &c), 1);
        assert!(now.models.join("late.bin").is_file());
    }
    #[test]
    fn says_when_the_disk_is_gone_and_keeps_to_a_given_folder() {
        let (t, now) = set_up();
        let to = choose(&now, t.path().join("big").to_str()).unwrap();
        go(&now, &to);
        fs::remove_dir_all(&to.folder).unwrap();
        let mut cfg = ServerConfig::new(&now.data);
        assert!(Places::of(&cfg).missing());
        cfg.models_dir = t.path().join("given");
        let p = Places::of(&cfg);
        assert!(p.fixed && !p.missing() && p.runtime == now.data && p.models == cfg.models_dir);
    }
}
