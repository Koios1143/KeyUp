//! Model manifest and store: what exists, what is installed, download, verify, delete.

pub mod download;
mod manifest;
pub mod options;
pub mod plan;

pub use manifest::{EngineKind, Extract, FileSpec, Manifest, ModelSpec, lang_task};

use crate::{MlError, Result, TaskCtx, TaskEvent};
use kara_core::{ErrorCode, ModelInfo, ModelState, ModelTier, NeededItem, held};
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio_util::sync::CancellationToken;

/// Next to the models: what the user agreed to download.
const PERMITS: &str = "permitted.json";

#[derive(Default)]
struct Activity {
    progress: Option<f32>,
    /** A virus scanner has the new files. */
    held: bool,
    failed: Option<MlError>,
    cancel: Option<CancellationToken>,
}

pub struct ModelStore {
    root: PathBuf,
    manifest: Manifest,
    client: reqwest::Client,
    mirror: Mutex<Option<String>>,
    activity: Mutex<HashMap<String, Activity>>,
    permits: Mutex<BTreeSet<String>>,
    /// One download per model. Later callers wait and then find the files.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl ModelStore {
    /// `root` is usually `KARAOKE_MODELS`. `<root>/models.json`, if present, adds to or replaces
    /// embedded entries.
    pub fn open(root: impl Into<PathBuf>) -> Result<Arc<Self>> {
        let root = root.into();
        let mut manifest = Manifest::embedded();
        let custom = root.join("models.json");
        match std::fs::read_to_string(&custom) {
            Ok(text) => match Manifest::parse(&text, EngineKind::Worker) {
                Ok(m) => manifest.merge(m),
                // A typo in an optional file must not take down imports.
                Err(e) => {
                    tracing::error!(file = %custom.display(), error = %e, "ignoring invalid models.json")
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            // The disk may just not be connected; songs can be sung without it.
            Err(e) => {
                tracing::error!(file = %custom.display(), error = %e, "cannot read models.json")
            }
        }
        Ok(Self::with_manifest(root, manifest))
    }
    pub fn with_manifest(root: impl Into<PathBuf>, manifest: Manifest) -> Arc<Self> {
        let root = root.into();
        let permits = std::fs::read(root.join(PERMITS))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Arc::new(Self {
            permits: Mutex::new(permits),
            root,
            manifest,
            client: download::client(),
            mirror: Default::default(),
            activity: Default::default(),
            locks: Default::default(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn spec(&self, id: &str) -> Result<&ModelSpec> {
        self.manifest.get(id).ok_or_else(|| MlError::ModelMissing(format!("unknown model {id}")))
    }
    /// Replaces `https://huggingface.co` in download URLs.
    pub fn set_mirror(&self, mirror: Option<String>) {
        *lock(&self.mirror) =
            mirror.map(|m| m.trim_end_matches('/').to_string()).filter(|m| !m.is_empty())
    }

    fn url(&self, url: &str) -> String {
        match (lock(&self.mirror).as_deref(), url.strip_prefix("https://huggingface.co")) {
            (Some(m), Some(rest)) => format!("{m}{rest}"),
            _ => url.to_string(),
        }
    }
    pub fn file(&self, id: &str, name: &str) -> Result<PathBuf> {
        let p = self.spec(id)?.dir(&self.root).join(name);
        if p.is_file() { Ok(p) } else { Err(MlError::ModelMissing(id.into())) }
    }

    /// Remembers that the user agreed to download these; also ids that are not models, such as
    /// "python-env".
    pub fn permit(&self, ids: &[String]) {
        let mut p = lock(&self.permits);
        let new = p.len();
        p.extend(ids.iter().cloned());
        if p.len() != new {
            self.save_permits(&p)
        }
    }
    pub fn permitted(&self, id: &str) -> bool {
        lock(&self.permits).contains(id)
    }
    fn forbid(&self, id: &str) {
        let mut p = lock(&self.permits);
        if p.remove(id) {
            self.save_permits(&p)
        }
    }
    fn save_permits(&self, p: &BTreeSet<String>) {
        let write = || {
            std::fs::create_dir_all(&self.root)?;
            std::fs::write(self.root.join(PERMITS), serde_json::to_vec(p)?)
        };
        if let Err(e) = write() {
            tracing::warn!(error = %e, "cannot save which downloads were permitted")
        }
    }
    /// The folder of a model that is there. Downloads nothing.
    pub fn installed(&self, id: &str) -> Result<PathBuf> {
        let s = self.spec(id)?;
        if self.is_ready(id) {
            Ok(s.dir(&self.root))
        } else {
            Err(MlError::ModelMissing(id.into()))
        }
    }
    pub fn needed(&self, m: &ModelSpec) -> NeededItem {
        NeededItem { id: m.id.clone(), name: m.name.clone(), bytes: m.bytes() as f64 }
    }

    /// Files are renamed into place only after verification, so presence with the right size is
    /// enough.
    pub fn is_ready(&self, id: &str) -> bool {
        let Some(spec) = self.manifest.get(id) else { return false };
        let dir = spec.dir(&self.root);
        !spec.files.is_empty() && spec.files.iter().all(|f| f.installed(&dir))
    }

    pub fn list(&self) -> Vec<ModelInfo> {
        self.manifest.models.iter().filter(|m| !m.files.is_empty()).map(|m| self.info(m)).collect()
    }
    pub fn get(&self, id: &str) -> Result<ModelInfo> {
        Ok(self.info(self.spec(id)?))
    }
    fn info(&self, m: &ModelSpec) -> ModelInfo {
        let ready = self.is_ready(&m.id);
        let act = lock(&self.activity);
        let a = act.get(&m.id);
        let (state, progress, error) = match a {
            Some(Activity { progress: Some(p), held, .. }) => {
                (ModelState::Downloading, *p, held.then_some(ErrorCode::FileHeld))
            }
            _ if ready => (ModelState::Ready, 1.0, None),
            Some(Activity { failed: Some(e), .. }) => (ModelState::Failed, 0.0, Some(e.code())),
            _ => (ModelState::Missing, 0.0, None),
        };
        ModelInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            tasks: m.tasks.clone(),
            tier: m.tier,
            bytes: m.bytes() as f64,
            vram_mb: m.vram_mb,
            license: m.license.clone(),
            commercial_use: m.commercial_use,
            homepage: m.homepage.clone(),
            state,
            progress,
            error,
        }
    }
    pub fn last_error(&self, id: &str) -> Option<MlError> {
        lock(&self.activity).get(id)?.failed.clone()
    }

    /// The user wants this model: starts a download in the background; progress shows in
    /// [`Self::list`]. A recogniser brings the models that time its words.
    pub fn start_download(self: &Arc<Self>, id: &str) -> Result<()> {
        self.spec(id)?;
        let ids = std::iter::once(id.to_string()).chain(self.manifest.companions(id));
        let s = self.clone();
        let ids: Vec<String> = ids.collect();
        self.permit(&ids);
        tokio::spawn(async move {
            for id in ids {
                match s.ensure(&id, &TaskCtx::detached()).await {
                    Ok(_) => {}
                    // Cancelling the first one means that the others are not wanted either.
                    Err(MlError::Cancelled) => break,
                    Err(e) => tracing::warn!(model = %id, error = %e, "download failed"),
                }
            }
        });
        Ok(())
    }
    pub fn cancel_download(&self, id: &str) {
        self.forbid(id);
        if let Some(c) = lock(&self.activity).get(id).and_then(|a| a.cancel.clone()) {
            c.cancel()
        }
    }

    /// Returns once the model is installed, downloading it first if necessary.
    pub async fn ensure(&self, id: &str, ctx: &TaskCtx) -> Result<PathBuf> {
        let spec = self.spec(id)?.clone();
        let dir = spec.dir(&self.root);
        if self.is_ready(id) {
            return Ok(dir);
        }
        if spec.files.is_empty() {
            return Err(MlError::ModelMissing(format!("{id} has no download for this platform")));
        }
        let one = lock(&self.locks).entry(id.to_string()).or_default().clone();
        let _one = tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), g = one.lock() => g };
        if self.is_ready(id) {
            return Ok(dir);
        }

        let cancel = ctx.cancel.child_token();
        lock(&self.activity).insert(
            id.into(),
            Activity { progress: Some(0.0), cancel: Some(cancel.clone()), ..Default::default() },
        );
        /// Clears the "downloading" state even if this future is dropped midway.
        struct Finish<'a>(&'a ModelStore, &'a str, Option<MlError>);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                lock(&self.0.activity).insert(
                    self.1.into(),
                    Activity { failed: self.2.take(), ..Default::default() },
                );
            }
        }
        let mut finish = Finish(self, id, None);
        let r = self.install(&spec, &dir, &cancel, ctx).await;
        if let Err(e) = &r
            && !matches!(e, MlError::Cancelled)
        {
            finish.2 = Some(e.clone())
        }
        r.map(|()| dir)
    }

    async fn install(
        &self,
        spec: &ModelSpec,
        dir: &Path,
        cancel: &CancellationToken,
        ctx: &TaskCtx,
    ) -> Result<()> {
        let missing: Vec<_> = spec.files.iter().filter(|f| !f.installed(dir)).collect();
        let total: u64 = spec.bytes().max(1);
        let need: u64 = missing
            .iter()
            .map(|f| f.bytes.unwrap_or(0) * if f.extract == Extract::No { 1 } else { 3 })
            .sum();
        if let Some(free) = crate::hardware::disk_free_bytes(&self.root)
            && free < need + (512 << 20)
        {
            return Err(MlError::DiskFull(format!(
                "{} needs {} MB, {} MB free",
                spec.id,
                need >> 20,
                free >> 20
            )));
        }
        let base = AtomicU64::new(
            total.saturating_sub(missing.iter().map(|f| f.bytes.unwrap_or(0)).sum()),
        );
        let last = Mutex::new(-1.0f32);
        for f in missing {
            let start = base.load(Ordering::Relaxed);
            let report = |n: u64| {
                let p = ((start + n) as f32 / total as f32).min(1.0);
                if let Some(a) = lock(&self.activity).get_mut(&spec.id) {
                    a.progress = Some(p)
                }
                // Chunks arrive thousands of times per second; report every half percent.
                let mut l = lock(&last);
                if p - *l >= 0.005 || p >= 1.0 && *l < 1.0 {
                    *l = p;
                    drop(l);
                    ctx.emit(TaskEvent::Preparing {
                        step: format!("download:{}", spec.id),
                        value: p,
                    })
                }
            };
            let on_held = |w: bool| {
                if let Some(a) = lock(&self.activity).get_mut(&spec.id) {
                    a.held = w
                }
            };
            let dest = dir.join(&f.path);
            // An archive that is still there was checked before, but could not be unpacked
            // completely.
            let kept = f.extract != Extract::No
                && f.bytes.is_some()
                && tokio::fs::metadata(&dest).await.ok().map(|m| m.len()) == f.bytes;
            if !kept {
                download::fetch(
                    &self.client,
                    &self.url(&f.url),
                    &dest,
                    f.sha256.as_deref(),
                    f.bytes,
                    cancel,
                    &report,
                    &on_held,
                )
                .await?;
            }
            if f.extract != Extract::No {
                extract(&dest, dir, f, cancel, &on_held).await?;
                if let Err(e) =
                    held::retry(cancel, held::BRIEF, |_| {}, || tokio::fs::remove_file(&dest)).await
                {
                    tracing::warn!(file = %dest.display(), error = ?e, "cannot delete the archive");
                }
            }
            base.fetch_add(f.bytes.unwrap_or(0), Ordering::Relaxed);
        }
        Ok(())
    }

    /// Stops a running download and removes all files, including partial ones.
    pub async fn delete(&self, id: &str) -> Result<()> {
        let spec = self.spec(id)?;
        self.cancel_download(id);
        let one = lock(&self.locks).entry(id.to_string()).or_default().clone();
        let _one = one.lock().await;
        lock(&self.activity).remove(id);
        let dir = spec.dir(&self.root);
        // Only files that this store wrote: `dir` may be shared or hold the user's own files.
        for f in &spec.files {
            for name in f
                .outputs()
                .into_iter()
                .chain([f.path.as_str()])
                .flat_map(|n| [n.to_string(), format!("{n}.part")])
            {
                match tokio::fs::remove_file(dir.join(name)).await {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
        }
        remove_empty_dirs(&dir);
        Ok(())
    }
}

fn remove_empty_dirs(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                remove_empty_dirs(&e.path())
            }
        }
    }
    let _ = std::fs::remove_dir(dir); // fails when not empty, as intended
}

/// Unpacks next to the final names first. Programs are ready to start afterwards: a virus scanner
/// is done with them.
async fn extract(
    archive: &Path,
    dir: &Path,
    f: &FileSpec,
    cancel: &CancellationToken,
    on_held: &(dyn Fn(bool) + Send + Sync),
) -> Result<()> {
    held::retry(cancel, held::SCAN, on_held, || tokio::fs::File::open(archive)).await?;
    let (a, d, spec) = (archive.to_path_buf(), dir.to_path_buf(), f.clone());
    let new = tokio::task::spawn_blocking(move || unpack(&a, &d, &spec))
        .await
        .map_err(|e| MlError::Internal(e.to_string()))??;
    for (tmp, dest) in &new {
        held::retry(cancel, held::SCAN, on_held, || tokio::fs::rename(tmp, dest)).await?;
    }
    for (_, dest) in &new {
        held::retry(cancel, held::SCAN, on_held, || tokio::fs::File::open(dest)).await?;
    }
    if f.installed(dir) {
        Ok(())
    } else {
        Err(MlError::ModelFailed(format!("{}: expected files are missing", f.path)))
    }
}

/// The unpacked files and the names they are to get.
fn unpack(archive: &Path, dir: &Path, f: &FileSpec) -> Result<Vec<(PathBuf, PathBuf)>> {
    let new = std::cell::RefCell::new(vec![]);
    let bad = |e: String| MlError::ModelFailed(format!("{}: {e}", f.path));
    let write = |to: &str, run: bool, src: &mut dyn std::io::Read| -> Result<()> {
        // Archive member names are untrusted.
        if !manifest::safe(to) {
            return Err(bad(format!("unsafe member {to}")));
        }
        let dest = dir.join(to);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?
        }
        let tmp = dir.join(format!("{to}.part"));
        std::io::copy(src, &mut std::fs::File::create(&tmp)?)?;
        #[cfg(unix)]
        if run {
            std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o755))?
        }
        #[cfg(not(unix))]
        let _ = run;
        new.borrow_mut().push((tmp, dest));
        Ok(())
    };
    let is_zip = archive.extension().is_some_and(|e| e == "zip");
    let mut zip = if is_zip {
        Some(zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(|e| bad(e.to_string()))?)
    } else {
        None
    };
    match (&f.extract, &mut zip) {
        (Extract::No, _) => {}
        (Extract::Members(map), Some(z)) => {
            for (from, to) in map {
                write(to, false, &mut z.by_name(from).map_err(|e| bad(format!("{from}: {e}")))?)?
            }
        }
        (Extract::Members(map), None) => {
            for e in tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(archive)?))
                .entries()?
            {
                let mut e = e?;
                let name = e.path()?.to_string_lossy().trim_start_matches("./").to_string();
                if let Some(to) = map.get(&name) {
                    let run = e.header().mode().is_ok_and(|m| m & 0o100 != 0);
                    write(to, run, &mut e)?
                }
            }
        }
        (Extract::All(_), Some(z)) => {
            let names: Vec<String> =
                z.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
            let top = names
                .first()
                .and_then(|n| n.split_once('/'))
                .map(|(t, _)| format!("{t}/"))
                .filter(|t| names.iter().all(|n| n.starts_with(t.as_str())));
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| bad(e.to_string()))?;
                if e.is_dir() {
                    continue;
                }
                let name = e.name().map_err(|e| bad(e.to_string()))?.into_owned();
                write(
                    top.as_deref().and_then(|t| name.strip_prefix(t)).unwrap_or(&name),
                    false,
                    &mut e,
                )?;
            }
        }
        (Extract::All(kind), None) => return Err(bad(format!("unsupported archive type {kind}"))),
    }
    Ok(new.into_inner())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tiers from best to lightest, used to pick the best model a tier allows.
pub(crate) fn tier_rank(t: ModelTier) -> u8 {
    match t {
        ModelTier::Max => 3,
        ModelTier::Standard => 2,
        ModelTier::Light => 1,
        ModelTier::Auto | ModelTier::Off => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    fn spec(id: &str, url: &str, body: &[u8]) -> ModelSpec {
        ModelSpec {
            id: id.into(),
            files: vec![FileSpec {
                url: url.into(),
                path: "sub/m.bin".into(),
                bytes: Some(body.len() as u64),
                sha256: Some(crate::hex(&sha2::Sha256::digest(body))),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    #[tokio::test]
    async fn downloads_reports_and_deletes() {
        let body = vec![5u8; 200_000];
        let (url, hits, _) = download::tests::serve(body.clone(), None).await;
        let d = tempfile::tempdir().unwrap();
        let store = ModelStore::with_manifest(
            d.path(),
            Manifest { models: vec![spec("m", &url, &body)], ..Default::default() },
        );
        assert_eq!(store.list()[0].state, ModelState::Missing);
        let ctx = TaskCtx::detached();
        let (a, b) = tokio::join!(store.ensure("m", &ctx), store.ensure("m", &ctx));
        assert!(a.is_ok() && b.is_ok());
        assert_eq!(hits.load(Ordering::SeqCst), 1, "concurrent callers share one download");
        assert_eq!(store.list()[0].state, ModelState::Ready);
        store.delete("m").await.unwrap();
        assert_eq!(store.list()[0].state, ModelState::Missing);
        assert!(!d.path().join("m").exists());
    }
    #[tokio::test]
    async fn failure_is_visible_and_can_be_retried() {
        let body = vec![5u8; 2000];
        let (url, ..) = download::tests::serve(vec![6u8; 2000], None).await;
        let d = tempfile::tempdir().unwrap();
        let store = ModelStore::with_manifest(
            d.path(),
            Manifest { models: vec![spec("m", &url, &body)], ..Default::default() },
        );
        assert!(store.ensure("m", &TaskCtx::detached()).await.is_err());
        assert_eq!(store.get("m").unwrap().state, ModelState::Failed);
        assert!(
            store.last_error("m").is_some()
                && store.get("m").unwrap().error == Some(kara_core::ErrorCode::ModelFailed)
        );
    }
    #[tokio::test]
    async fn mirror_replaces_only_hugging_face() {
        let store = ModelStore::with_manifest("x", Manifest::default());
        store.set_mirror(Some("https://hf.example/".into()));
        assert_eq!(store.url("https://huggingface.co/a/b"), "https://hf.example/a/b");
        assert_eq!(store.url("https://github.com/a"), "https://github.com/a");
    }
    async fn extract(archive: &Path, dir: &Path, f: &FileSpec) -> Result<()> {
        super::extract(archive, dir, f, &CancellationToken::new(), &|_| {}).await
    }
    #[tokio::test]
    async fn extracts_only_listed_members() {
        let d = tempfile::tempdir().unwrap();
        let tgz = d.path().join("a.tgz");
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(
            std::fs::File::create(&tgz).unwrap(),
            Default::default(),
        ));
        for n in ["x/lib.so", "x/other"] {
            let mut h = tar::Header::new_gnu();
            h.set_size(3);
            h.set_mode(0o644);
            b.append_data(&mut h, n, &b"abc"[..]).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
        let spec = |from: &str| FileSpec {
            path: "a.tgz".into(),
            extract: Extract::Members([(from.to_string(), "lib.so".to_string())].into()),
            ..Default::default()
        };
        extract(&tgz, d.path(), &spec("x/lib.so")).await.unwrap();
        assert_eq!(std::fs::read(d.path().join("lib.so")).unwrap(), b"abc");
        assert!(!d.path().join("other").exists());
        std::fs::remove_file(d.path().join("lib.so")).unwrap();
        assert!(extract(&tgz, d.path(), &spec("nope")).await.is_err());
    }
    #[tokio::test]
    async fn unpacks_zip_without_its_top_folder_and_refuses_traversal() {
        use std::io::Write;
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str, members: &[&str]| {
            let p = d.path().join(name);
            let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
            for m in members {
                z.start_file(*m, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b"abc").unwrap();
            }
            z.finish().unwrap();
            p
        };
        let f = FileSpec {
            path: "a.zip".into(),
            extract: Extract::All("zip".into()),
            provides: vec!["m.onnx".into()],
            ..Default::default()
        };
        extract(&make("a.zip", &["GAME/m.onnx", "GAME/sub/c.json"]), d.path(), &f).await.unwrap();
        assert!(d.path().join("sub/c.json").is_file());
        assert!(f.installed(d.path()));
        assert!(extract(&make("b.zip", &["m.onnx", "../../evil"]), d.path(), &f).await.is_err());
    }
}
