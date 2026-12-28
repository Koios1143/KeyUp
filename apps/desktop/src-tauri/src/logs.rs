//! Log files and crash logs, both in `<data>/logs`. They are never sent anywhere.
use std::{
    backtrace::Backtrace,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX: u64 = 5 << 20;
const KEEP_CRASHES: usize = 20;

pub fn init(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("desktop.log");
    if path.metadata().is_ok_and(|m| m.len() > MAX) {
        let _ = std::fs::rename(&path, dir.join("desktop.1.log"));
    }
    let filter = || {
        tracing_subscriber::EnvFilter::try_from_env("KARAOKE_LOG")
            .unwrap_or_else(|_| "info,tao=warn,wry=warn,mdns_sd=warn".into())
    };
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(f) => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter())
                .with_ansi(false)
                .with_writer(Mutex::new(f))
                .try_init();
        }
        Err(_) => {
            let _ = tracing_subscriber::fmt().with_env_filter(filter()).try_init();
        }
    }
    hook(dir.to_path_buf());
}

fn hook(dir: PathBuf) {
    let main = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let now = chrono::Local::now();
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".into());
        let text = format!(
            "time: {}\nversion: {}\nsystem: {} {}\nthread: {}\nlocation: {}\nmessage: {what}\n\n{}\n",
            now.to_rfc3339(),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::thread::current().name().unwrap_or("?"),
            info.location().map(|l| l.to_string()).unwrap_or_default(),
            Backtrace::force_capture()
        );
        tracing::error!(
            "panic: {what} at {}",
            info.location().map(|l| l.to_string()).unwrap_or_default()
        );
        let path = dir.join(format!("crash-{}.log", now.format("%Y%m%d-%H%M%S%3f")));
        let saved = write(&path, &text).is_ok();
        prune(&dir);
        // The server can carry on when a background thread fails; a failure on the main thread
        // means the window is about to close, so the user has to be told.
        if std::thread::current().id() == main {
            let at = if saved {
                format!(
                    "\n\n{}",
                    crate::text::crash_log().replace("{path}", &path.to_string_lossy())
                )
            } else {
                String::new()
            };
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(kara_core::PRODUCT_NAME)
                .set_description(format!("{}{at}", crate::text::crashed()))
                .show();
        }
    }));
}
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = File::create(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}
fn prune(dir: &Path) {
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-")))
        .collect();
    old.sort();
    for p in old.iter().rev().skip(KEEP_CRASHES) {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_only_recent_crashes() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..30 {
            std::fs::write(t.path().join(format!("crash-20260101-{i:06}000.log")), "").unwrap();
        }
        prune(t.path());
        let left: Vec<_> = std::fs::read_dir(t.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        assert_eq!(left.len(), KEEP_CRASHES);
        assert!(left.iter().all(|n| n.as_str() >= "crash-20260101-000010"));
    }
}
