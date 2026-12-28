//! Downloaded media kept by platform and id, so nothing is fetched twice.
//!
//! `<root>/media/<platform>/<id>/entry.json` plus the files. Entries are built in `<root>/tmp`
//! and moved into place in one step, so a half-finished download is never visible.

use crate::error::{MediaError, Result};
use crate::fsx::{TempDir, rename_retry, safe_name};
use crate::sources::{FetchedMedia, MediaInfo};
use kara_core::Platform;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;
use tokio::sync::OwnedMutexGuard;

const ENTRY_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredFile {
    name: String,
    bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    version: u32,
    info: MediaInfo,
    audio: StoredFile,
    video: Option<StoredFile>,
    cover: Option<StoredFile>,
    /// Height limit used for the download.
    max_height: u32,
}

type Locks = Mutex<HashMap<(Platform, String), Weak<tokio::sync::Mutex<()>>>>;

#[derive(Clone)]
pub struct MediaCache {
    root: PathBuf,
    locks: Arc<Locks>,
}

/// Files to store, all inside the temporary folder.
pub(crate) struct NewEntry<'a> {
    pub info: &'a MediaInfo,
    pub audio: &'a Path,
    pub video: Option<&'a Path>,
    pub cover: Option<&'a Path>,
    pub max_height: u32,
}

pub fn platform_dir(p: Platform) -> &'static str {
    match p {
        Platform::Youtube => "youtube",
        Platform::Bilibili => "bilibili",
        Platform::Jellyfin => "jellyfin",
        Platform::Subsonic => "subsonic",
        Platform::Plex => "plex",
        Platform::Local => "local",
        Platform::Other => "other",
    }
}

impl MediaCache {
    /// `root` is `<data>/cache`. Removes temporary folders left by a crash.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = std::path::absolute(root.into())?;
        std::fs::create_dir_all(root.join("media"))?;
        std::fs::create_dir_all(root.join("tmp"))?;
        for d in std::fs::read_dir(root.join("tmp"))?.flatten() {
            // Another process may share this folder, so only old leftovers go.
            let old = d
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a.as_secs() > 24 * 3600);
            if old {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
        Ok(Self { root, locks: Arc::default() })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn temp(&self) -> Result<TempDir> {
        TempDir::new_in(&self.root.join("tmp"))
    }

    fn dir(&self, platform: Platform, id: &str) -> PathBuf {
        self.root.join("media").join(platform_dir(platform)).join(safe_name(id))
    }

    /// Two imports of the same video wait for each other instead of downloading twice.
    pub async fn lock(&self, platform: Platform, id: &str) -> OwnedMutexGuard<()> {
        let m = {
            let mut map = self.locks.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, w| w.strong_count() > 0);
            let slot = map.entry((platform, id.to_owned())).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let m = Arc::new(tokio::sync::Mutex::new(()));
                *slot = Arc::downgrade(&m);
                m
            })
        };
        m.lock_owned().await
    }

    /// Returns the stored media when it is complete and good enough for the request.
    pub fn get(
        &self,
        platform: Platform,
        id: &str,
        want_video: bool,
        max_height: u32,
    ) -> Option<FetchedMedia> {
        let dir = self.dir(platform, id);
        let e: Entry = serde_json::from_slice(&std::fs::read(dir.join("entry.json")).ok()?).ok()?;
        if e.version != ENTRY_VERSION || e.info.external_id != id {
            return None;
        }
        let file = |f: &StoredFile| {
            let p = dir.join(safe_file(&f.name)?);
            (std::fs::metadata(&p).ok()?.len() == f.bytes).then_some(p)
        };
        let audio = file(&e.audio)?;
        let video = match &e.video {
            Some(v) => Some(file(v)?),
            None => None,
        };
        if want_video {
            let offered = e.info.videos.iter().map(|v| v.quality()).max().unwrap_or(0);
            if offered > 0 && video.is_none() {
                return None;
            }
            // A sharper version exists and is now allowed.
            if max_height > e.max_height && offered > e.max_height {
                return None;
            }
        }
        let cover = e.cover.as_ref().and_then(file);
        // Marks the entry as recently used for `prune`.
        let _ = std::fs::File::options()
            .append(true)
            .open(dir.join("entry.json"))
            .and_then(|f| f.set_modified(SystemTime::now()));
        Some(FetchedMedia {
            info: e.info,
            audio,
            video: video.filter(|_| want_video),
            cover,
            from_cache: true,
            video_error: None,
        })
    }

    /// Moves a finished download into the cache and returns the final paths.
    pub(crate) async fn store(&self, tmp: TempDir, new: NewEntry<'_>) -> Result<FetchedMedia> {
        let stored = |p: &Path| -> Result<StoredFile> {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| MediaError::internal("bad file name"))?;
            debug_assert_eq!(p.parent(), Some(tmp.path()));
            Ok(StoredFile { name: name.to_owned(), bytes: std::fs::metadata(p)?.len() })
        };
        let entry = Entry {
            version: ENTRY_VERSION,
            info: new.info.clone(),
            audio: stored(new.audio)?,
            video: new.video.map(stored).transpose()?,
            cover: new.cover.map(stored).transpose()?,
            max_height: new.max_height,
        };
        // Anything else in the folder is scrap.
        let keep = [Some(&entry.audio), entry.video.as_ref(), entry.cover.as_ref()];
        for f in std::fs::read_dir(tmp.path())?.flatten() {
            if !keep.iter().flatten().any(|k| f.file_name() == k.name.as_str()) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        tokio::fs::write(tmp.path().join("entry.json"), serde_json::to_vec_pretty(&entry)?).await?;

        let dir = self.dir(new.info.platform, &new.info.external_id);
        if let Some(p) = dir.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let old = self.temp()?;
        if dir.exists() {
            rename_retry(&dir, &old.path().join("old")).await?;
        }
        rename_retry(tmp.path(), &dir).await?;
        let at = |f: &StoredFile| dir.join(&f.name);
        Ok(FetchedMedia {
            audio: at(&entry.audio),
            video: entry.video.as_ref().map(at),
            cover: entry.cover.as_ref().map(at),
            info: entry.info,
            from_cache: false,
            video_error: None,
        })
    }

    pub async fn remove(&self, platform: Platform, id: &str) -> Result<()> {
        let _guard = self.lock(platform, id).await;
        match tokio::fs::remove_dir_all(self.dir(platform, id)).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn entries(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let list = |p: &Path| {
            std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|d| d.path())
                .collect::<Vec<_>>()
        };
        list(&self.root.join("media"))
            .iter()
            .flat_map(|p| list(p))
            .map(|dir| {
                let bytes = list(&dir)
                    .iter()
                    .filter_map(|f| std::fs::metadata(f).ok())
                    .map(|m| m.len())
                    .sum();
                let used = std::fs::metadata(dir.join("entry.json"))
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                (dir, bytes, used)
            })
            .collect()
    }

    pub fn size(&self) -> u64 {
        self.entries().iter().map(|e| e.1).sum()
    }

    /// Deletes the least recently used entries until at most `max_bytes` remain. Returns the bytes
    /// freed. Call it while no import is running.
    pub fn prune(&self, max_bytes: u64) -> u64 {
        let mut all = self.entries();
        all.sort_by_key(|e| e.2);
        let mut left: u64 = all.iter().map(|e| e.1).sum();
        let before = left;
        for (dir, bytes, _) in all {
            if left <= max_bytes {
                break;
            }
            match std::fs::remove_dir_all(&dir) {
                Ok(()) => left -= bytes,
                Err(e) => tracing::warn!("cannot delete {}: {e}", dir.display()),
            }
        }
        before - left
    }
}

/// Entry files are read back from disk, so their names are checked again.
fn safe_file(name: &str) -> Option<&str> {
    let mut c = Path::new(name).components();
    matches!((c.next(), c.next()), (Some(std::path::Component::Normal(_)), None)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::VideoFormat;

    fn info(id: &str) -> MediaInfo {
        let video = |height| VideoFormat {
            width: height * 16 / 9,
            height,
            fps: 30.0,
            codec: "h264".into(),
            bytes: None,
        };
        MediaInfo {
            external_id: id.into(),
            platform: Platform::Youtube,
            videos: vec![video(720), video(1440)],
            ..MediaInfo::empty(Platform::Youtube)
        }
    }

    async fn put(c: &MediaCache, id: &str, video: bool, max_height: u32) -> FetchedMedia {
        let t = c.temp().unwrap();
        let (a, v) = (t.path().join("audio.m4a"), t.path().join("video.mp4"));
        std::fs::write(&a, vec![1; 1000]).unwrap();
        std::fs::write(&v, vec![2; 1000]).unwrap();
        std::fs::write(t.path().join("scrap.part"), b"x").unwrap();
        c.store(
            t,
            NewEntry {
                info: &info(id),
                audio: &a,
                video: video.then_some(v.as_path()),
                cover: None,
                max_height,
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn stores_and_reuses() {
        let d = tempfile::tempdir().unwrap();
        let c = MediaCache::open(d.path()).unwrap();
        assert!(c.get(Platform::Youtube, "abc", true, 1080).is_none());
        let f = put(&c, "abc", true, 1080).await;
        assert!(f.audio.is_file() && f.video.as_ref().unwrap().is_file() && !f.from_cache);
        assert!(!f.audio.with_file_name("scrap.part").exists());
        assert_eq!(std::fs::read_dir(d.path().join("tmp")).unwrap().count(), 0);

        let again = c.get(Platform::Youtube, "abc", true, 1080).unwrap();
        assert!(again.from_cache && again.audio == f.audio);
        assert!(c.get(Platform::Youtube, "abc", true, 720).is_some());
        assert!(
            c.get(Platform::Youtube, "abc", true, 2160).is_none(),
            "1440p is offered and now wanted"
        );
        assert!(c.get(Platform::Youtube, "ABC", true, 1080).is_none());
        // A truncated file does not count.
        std::fs::write(&f.audio, b"short").unwrap();
        assert!(c.get(Platform::Youtube, "abc", true, 1080).is_none());
    }

    #[tokio::test]
    async fn audio_only_entry_is_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let c = MediaCache::open(d.path()).unwrap();
        put(&c, "x", false, 1080).await;
        assert!(c.get(Platform::Youtube, "x", false, 1080).is_some());
        assert!(c.get(Platform::Youtube, "x", true, 1080).is_none());
        put(&c, "x", true, 1080).await;
        assert!(c.get(Platform::Youtube, "x", true, 1080).is_some());
    }

    #[tokio::test]
    async fn hostile_ids_stay_inside() {
        let d = tempfile::tempdir().unwrap();
        let c = MediaCache::open(d.path().join("cache")).unwrap();
        let f = put(&c, "../../../evil", false, 0).await;
        assert!(f.audio.starts_with(d.path().join("cache/media/youtube")));
        c.remove(Platform::Youtube, "../../../evil").await.unwrap();
        assert!(d.path().join("cache/media").exists());
    }

    #[tokio::test]
    async fn prune_drops_the_oldest() {
        let d = tempfile::tempdir().unwrap();
        let c = MediaCache::open(d.path()).unwrap();
        for id in ["one", "two", "three"] {
            put(&c, id, true, 1080).await;
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        c.get(Platform::Youtube, "one", true, 1080).unwrap();
        let total = c.size();
        assert!(c.prune(total - 1) > 0);
        assert!(c.get(Platform::Youtube, "two", true, 1080).is_none());
        assert!(c.get(Platform::Youtube, "one", true, 1080).is_some());
    }

    #[tokio::test]
    async fn lock_is_per_item() {
        let d = tempfile::tempdir().unwrap();
        let c = MediaCache::open(d.path()).unwrap();
        let g = c.lock(Platform::Youtube, "a").await;
        let wait = |id: &'static str| {
            let c = c.clone();
            async move {
                tokio::time::timeout(
                    std::time::Duration::from_millis(50),
                    c.lock(Platform::Youtube, id),
                )
                .await
                .is_ok()
            }
        };
        assert!(!wait("a").await && wait("b").await);
        drop(g);
        assert!(wait("a").await);
    }
}
