//! The Visual C++ runtime. ONNX Runtime, llama.cpp and PyTorch need it, and not every PC has it. It
//! comes with the program, next to the executable: ONNX Runtime, loaded into this process, finds it
//! there by itself; child processes are told where it is.

use std::path::{Path, PathBuf};
use tokio::process::Command;

const FILES: [&str; 4] =
    ["msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
fn complete(d: &Path) -> bool {
    FILES.iter().all(|f| d.join(f).is_file())
}

/// Where the program brought it.
fn bundled() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::current_exe().ok()?.parent().filter(|d| complete(d)).map(Path::to_path_buf)
}
/// Neither came with the program nor is part of this Windows: models will not run.
pub fn crt_missing() -> bool {
    let system =
        || std::env::var_os("SystemRoot").is_none_or(|r| complete(&Path::new(&r).join("System32")));
    cfg!(windows) && bundled().is_none() && !system()
}
pub(crate) fn share(cmd: &mut Command) -> &mut Command {
    if let Some(d) = bundled() {
        add(cmd, &d)
    }
    cmd
}
/// `PATH` for programs; the Python worker reads `KARAOKE_DLLS`, because Python does not search
/// `PATH` for libraries.
fn add(cmd: &mut Command, dir: &Path) {
    let old = std::env::var_os("PATH").unwrap_or_default();
    if let Ok(p) =
        std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&old)))
    {
        cmd.env("PATH", p);
    }
    cmd.env("KARAOKE_DLLS", dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn needs_all_files_and_tells_child_processes() {
        let d = tempfile::tempdir().unwrap();
        for f in &FILES[1..] {
            std::fs::write(d.path().join(f), "").unwrap();
        }
        assert!(!complete(d.path()));
        std::fs::write(d.path().join(FILES[0]), "").unwrap();
        assert!(complete(d.path()));
        let mut c = Command::new("x");
        add(&mut c, d.path());
        let env: Vec<_> =
            c.as_std().get_envs().map(|(k, v)| (k.to_owned(), v.unwrap().to_owned())).collect();
        assert!(
            env.iter().any(|(k, v)| k == "PATH"
                && std::env::split_paths(v).next().as_deref() == Some(d.path()))
                && env.iter().any(|(k, v)| k == "KARAOKE_DLLS" && v == d.path())
        );
    }
}
