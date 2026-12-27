//! Where the data lives. Order of precedence: `--data-dir` → `KARAOKE_DATA` → portable mode → the
//! location chosen by the user → the system default.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A file with this name next to the executable means portable mode, with the data in `data` in the
/// same folder.
pub const PORTABLE_MARKER: &str = "portable";
const POINTER: &str = "location.json";

#[derive(Debug, Clone, PartialEq)]
pub struct DataDir {
    pub path: PathBuf,
    pub portable: bool,
    /// The UI cannot change it when it is set by an argument, an environment variable or portable
    /// mode.
    pub fixed: bool,
    /// The folder the user chose does not currently exist, e.g. an external drive is not connected.
    pub missing: bool,
}

#[derive(Serialize, Deserialize)]
struct Pointer {
    data_dir: PathBuf,
}

pub struct Lookup {
    pub arg: Option<PathBuf>,
    pub env: Option<PathBuf>,
    pub exe_dir: Option<PathBuf>,
    pub default: PathBuf,
}

pub fn resolve(l: Lookup) -> DataDir {
    if let Some(path) = l.arg.or(l.env) {
        return DataDir { path, portable: false, fixed: true, missing: false };
    }
    if let Some(d) = l.exe_dir.filter(|d| d.join(PORTABLE_MARKER).exists()) {
        return DataDir { path: d.join("data"), portable: true, fixed: true, missing: false };
    }
    match read_pointer(&l.default) {
        Some(path) => DataDir { missing: !path.is_dir(), path, portable: false, fixed: false },
        None => DataDir { path: l.default, portable: false, fixed: false, missing: false },
    }
}
fn read_pointer(default: &Path) -> Option<PathBuf> {
    let b = std::fs::read(default.join(POINTER)).ok()?;
    serde_json::from_slice::<Pointer>(&b).ok().map(|p| p.data_dir).filter(|p| p.is_absolute())
}
/// Remembers the new folder; takes effect on the next start. Old data is not moved.
pub fn set_pointer(default: &Path, to: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(to.is_absolute(), "path must be absolute");
    std::fs::create_dir_all(to)?;
    let probe = to.join(".write-test");
    std::fs::write(&probe, b"")?;
    std::fs::remove_file(probe)?;
    std::fs::create_dir_all(default)?;
    let file = default.join(POINTER);
    if to == default {
        if file.exists() {
            std::fs::remove_file(file)?;
        }
        return Ok(());
    }
    write_atomic(&file, &serde_json::to_vec_pretty(&Pointer { data_dir: to.into() })?)
}
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The same default location as `ServerConfig::from_env` in kara-server, so that the desktop app
/// and the server edition see the same library.
pub fn default_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = || var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_else(|| PathBuf::from("."));
    let slug = kara_core::PRODUCT_SLUG;
    if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(home).join(slug)
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support").join(slug)
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join(slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(t: &Path) -> Lookup {
        Lookup { arg: None, env: None, exe_dir: Some(t.join("app")), default: t.join("default") }
    }

    #[test]
    fn follows_the_documented_order() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("app")).unwrap();
        assert_eq!(resolve(at(t.path())).path, t.path().join("default"));
        let other = t.path().join("other");
        set_pointer(&t.path().join("default"), &other).unwrap();
        let d = resolve(at(t.path()));
        assert_eq!((d.path, d.fixed, d.missing), (other.clone(), false, false));
        std::fs::remove_dir_all(&other).unwrap();
        assert!(
            resolve(at(t.path())).missing,
            "a disconnected drive must be reported, not replaced"
        );
        std::fs::write(t.path().join("app").join(PORTABLE_MARKER), "").unwrap();
        let d = resolve(at(t.path()));
        assert_eq!((d.path, d.portable, d.fixed), (t.path().join("app/data"), true, true));
        assert_eq!(
            resolve(Lookup { env: Some("/e".into()), ..at(t.path()) }).path,
            PathBuf::from("/e")
        );
        assert_eq!(
            resolve(Lookup { env: Some("/e".into()), arg: Some("/a".into()), ..at(t.path()) }).path,
            PathBuf::from("/a")
        );
    }
    #[test]
    fn choosing_the_default_again_removes_the_pointer() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("default");
        set_pointer(&d, &t.path().join("x")).unwrap();
        set_pointer(&d, &d).unwrap();
        assert!(!d.join(POINTER).exists());
        assert!(set_pointer(&d, Path::new("relative")).is_err());
    }
}
