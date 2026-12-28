//! Unpacks release archives. Every entry is checked so nothing is written outside `dest`.

use crate::error::{MediaError, Result};
use std::fs::{self, File};
use std::io::{BufReader, Read, copy};
use std::path::{Component, Path, PathBuf};

const MAX_UNPACKED: u64 = 1 << 30;

fn checked(dest: &Path, name: &Path) -> Result<Option<PathBuf>> {
    let mut out = dest.to_path_buf();
    let mut any = false;
    for c in name.components() {
        match c {
            Component::Normal(p) if !p.to_string_lossy().contains(':') => {
                out.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => {
                return Err(MediaError::internal(format!(
                    "archive entry escapes its folder: {}",
                    name.display()
                )));
            }
        }
    }
    Ok(any.then_some(out))
}

fn write_entry(mut from: impl Read, to: &Path, mode: Option<u32>, total: &mut u64) -> Result<()> {
    if let Some(p) = to.parent() {
        fs::create_dir_all(p)?;
    }
    let mut f = File::create(to)?;
    let left = MAX_UNPACKED.saturating_sub(*total);
    let n = copy(&mut from.by_ref().take(left + 1), &mut f)?;
    if n > left {
        return Err(MediaError::internal("archive is unreasonably large"));
    }
    *total += n;
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(to, fs::Permissions::from_mode(0o644 | (m & 0o111)))?;
    }
    let _ = mode;
    Ok(())
}

/// `keep` filters by path inside the archive ('/' separated).
pub fn unpack(archive: &Path, name: &str, dest: &Path, keep: impl Fn(&str) -> bool) -> Result<()> {
    let bad = |e: &dyn std::fmt::Display| MediaError::internal(format!("archive {name}: {e}"));
    let mut total = 0;
    let file = BufReader::new(File::open(archive)?);
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|e| bad(&e))?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).map_err(|e| bad(&e))?;
            let entry_name = e.name().map_err(|e| bad(&e))?.replace('\\', "/");
            if e.is_dir() || !keep(&entry_name) {
                continue;
            }
            if e.is_symlink() {
                return Err(bad(&"unexpected symlink"));
            }
            if let Some(to) = checked(dest, Path::new(&entry_name))? {
                let mode = e.unix_mode();
                write_entry(&mut e, &to, mode, &mut total)?;
            }
        }
        return Ok(());
    }
    // Some projects publish the bare program: "cloudflared-linux-amd64",
    // "cloudflared-windows-amd64.exe".
    if name.ends_with(".exe") || !name.contains('.') {
        let program = format!(
            "{}{}",
            name.split('-').next().unwrap_or(name),
            if name.ends_with(".exe") { ".exe" } else { "" }
        );
        if let Some(to) = checked(dest, Path::new(&program))? {
            write_entry(file, &to, Some(0o755), &mut total)?;
        }
        return Ok(());
    }
    let tar: Box<dyn Read> = if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Box::new(flate2::read::GzDecoder::new(file))
    } else if name.ends_with(".tar.xz") {
        Box::new(lzma_rust2::XzReader::new(file, true))
    } else {
        return Err(bad(&"unknown archive type"));
    };
    let mut tar = tar::Archive::new(tar);
    for e in tar.entries().map_err(|e| bad(&e))? {
        let mut e = e.map_err(|e| bad(&e))?;
        let path = e.path().map_err(|e| bad(&e))?.into_owned();
        if !e.header().entry_type().is_file() || !keep(&path.to_string_lossy().replace('\\', "/")) {
            continue;
        }
        if let Some(to) = checked(dest, &path)? {
            let mode = e.header().mode().ok();
            write_entry(&mut e, &to, mode, &mut total)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn zip_slip_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        for (i, bad) in
            ["../evil.txt", "a/../../evil.txt", "/abs.txt", "C:/evil.txt", "..\\evil.txt"]
                .iter()
                .enumerate()
        {
            let p = d.path().join(format!("{i}.zip"));
            let mut z = zip::ZipWriter::new(File::create(&p).unwrap());
            z.start_file(*bad, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
            let out = d.path().join("out");
            let r = unpack(&p, "a.zip", &out, |_| true);
            assert!(r.is_err() || !d.path().join("evil.txt").exists(), "{bad}");
            assert!(!d.path().join("evil.txt").exists());
        }
    }

    #[test]
    fn a_bare_program_keeps_only_its_name() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("download");
        fs::write(&p, b"abc").unwrap();
        for (name, want) in [
            ("cloudflared-linux-amd64", "cloudflared"),
            ("cloudflared-windows-amd64.exe", "cloudflared.exe"),
        ] {
            unpack(&p, name, d.path(), |_| true).unwrap();
            assert_eq!(fs::read(d.path().join(want)).unwrap(), b"abc");
            #[cfg(unix)]
            assert_eq!(
                std::os::unix::fs::PermissionsExt::mode(
                    &fs::metadata(d.path().join(want)).unwrap().permissions()
                ) & 0o777,
                0o755
            );
        }
    }

    #[test]
    fn tar_gz_and_xz_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let mut b = tar::Builder::new(Vec::new());
        let mut h = tar::Header::new_gnu();
        h.set_size(3);
        h.set_mode(0o755);
        b.append_data(&mut h.clone(), "pkg/bin/tool", &b"abc"[..]).unwrap();
        b.append_data(&mut h, "pkg/doc/readme", &b"def"[..]).unwrap();
        let raw = b.into_inner().unwrap();

        let gz = d.path().join("a.tar.gz");
        let mut e =
            flate2::write::GzEncoder::new(File::create(&gz).unwrap(), flate2::Compression::fast());
        e.write_all(&raw).unwrap();
        e.finish().unwrap();
        let xz = d.path().join("a.tar.xz");
        let mut e = lzma_rust2::XzWriter::new(
            File::create(&xz).unwrap(),
            lzma_rust2::XzOptions::with_preset(1),
        )
        .unwrap();
        e.write_all(&raw).unwrap();
        e.finish().unwrap();

        for (p, n) in [(&gz, "a.tar.gz"), (&xz, "a.tar.xz")] {
            let out = d.path().join(n.replace('.', "_"));
            unpack(p, n, &out, |p| p.contains("/bin/")).unwrap();
            assert_eq!(fs::read(out.join("pkg/bin/tool")).unwrap(), b"abc");
            assert!(!out.join("pkg/doc").exists());
        }
    }
}
