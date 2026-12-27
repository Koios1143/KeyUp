//! Small file helpers shared by tools and cache.

use crate::error::{MediaError, Result};
use kara_core::{ErrorCode, held};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// A file or folder name that is safe on Windows, macOS and Linux.
/// Names that had to be changed get a short hash, so different inputs never collide.
pub fn safe_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect();
    let clean = clean.trim_matches('.');
    let stem = clean.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    // IDs that differ only in letter case are different videos, but one folder on Windows and
    // macOS.
    let ambiguous = clean.chars().any(|c| c.is_ascii_uppercase());
    if clean == raw && !clean.is_empty() && !reserved && !ambiguous && clean.len() <= 64 {
        return clean.to_owned();
    }
    let short: String = clean.chars().take(48).collect();
    let hash = &crate::net::sha256_hex(raw)[..10];
    if short.is_empty() || reserved { format!("x-{hash}") } else { format!("{short}-{hash}") }
}

pub async fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::now_v7().simple()));
    let r = async {
        tokio::fs::write(&tmp, data).await?;
        rename_retry(&tmp, path).await
    }
    .await;
    if r.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    r
}

/// Virus scanners hold new files open for a moment, so renames may need a few tries.
pub async fn rename_retry(from: &Path, to: &Path) -> Result<()> {
    held::retry(&CancellationToken::new(), held::BRIEF, |_| {}, || tokio::fs::rename(from, to))
        .await
        .map_err(|e| MediaError::from(e).context("rename"))
}

/// Fails early when the target volume cannot hold `needed` bytes plus a small reserve.
pub fn ensure_space(dir: &Path, needed: u64) -> Result<()> {
    const RESERVE: u64 = 200 * 1024 * 1024;
    let free = fs4::available_space(dir).map_err(MediaError::from)?;
    if free < needed.saturating_add(RESERVE) {
        return Err(MediaError::new(
            ErrorCode::DiskFull,
            format!("need {} MB, {} MB free", (needed + RESERVE) >> 20, free >> 20),
        ));
    }
    Ok(())
}

/// A private folder that disappears on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new_in(parent: &Path) -> Result<Self> {
        let p = parent.join(uuid::Uuid::now_v7().simple().to_string());
        Self::at(p)
    }
    pub fn at(p: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }
    /// The folder stays.
    pub fn keep(self) {
        std::mem::forget(self);
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for i in 0..5 {
            match std::fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) if i < 4 => std::thread::sleep(Duration::from_millis(20 << i)),
                Err(e) => tracing::warn!("cannot remove {}: {e}", self.0.display()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_safe_and_distinct() {
        for raw in [
            "../../etc/passwd",
            "..",
            "",
            "CON",
            "com1.txt",
            "a/b\\c",
            "C:\\x",
            "名前",
            "a:b",
            "x\0y",
        ] {
            let s = safe_name(raw);
            assert!(
                !s.is_empty()
                    && !s.contains(['/', '\\', ':', '\0'])
                    && !s.starts_with('.')
                    && !s.ends_with('.'),
                "{raw} -> {s}"
            );
            assert_ne!(s.to_ascii_uppercase(), "CON");
        }
        assert_eq!(safe_name("abc_-1"), "abc_-1");
        assert_ne!(safe_name("aBc").to_ascii_lowercase(), safe_name("abc"));
        assert_ne!(safe_name("aBc").to_ascii_lowercase(), safe_name("Abc").to_ascii_lowercase());
        assert_ne!(safe_name("a/b"), safe_name("a:b"));
    }
    #[test]
    fn disk_check() {
        let d = std::env::temp_dir();
        assert_eq!(ensure_space(&d, u64::MAX / 2).unwrap_err().code, ErrorCode::DiskFull);
    }
    #[tokio::test]
    async fn atomic_write_replaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.json");
        write_atomic(&p, b"1").await.unwrap();
        write_atomic(&p, b"2").await.unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"2");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
