//! Checks for and installs new versions. Downloads only after the user clicks update, and does not
//! run an installer whose signature or version does not match.
use crate::shell::{self, get, lock};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// Installations that cannot update themselves are downloaded from here by the user.
const PAGE: &str = "https://github.com/owenliu0924/KeyUp/releases/latest";

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    /// Not checked yet.
    #[default]
    Unknown,
    Checking,
    Latest,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        done: u64,
        total: Option<u64>,
    },
    Installing {
        version: String,
    },
    /// Could not connect, or the downloaded file is wrong.
    Failed {
        offline: bool,
    },
}
#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    found: Mutex<Option<Update>>,
}

#[derive(Debug, serde::Serialize)]
pub struct UpdateState {
    auto: bool,
    /** false: can only open the download page. */
    can_install: bool,
    #[serde(flatten)]
    status: Status,
}

fn set(app: &AppHandle, s: Status) {
    *lock(&app.state::<Updates>().status) = s
}
fn status(app: &AppHandle) -> Status {
    lock(&app.state::<Updates>().status).clone()
}
fn working(s: &Status) -> bool {
    matches!(s, Status::Checking | Status::Downloading { .. } | Status::Installing { .. })
}

/// Portable builds, deb packages and development builds cannot update themselves.
fn can_install(portable: bool) -> bool {
    if portable || cfg!(debug_assertions) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    if cfg!(windows) {
        exe.with_file_name("uninstall.exe").is_file()
    }
    // When run directly from a disk image or a quarantined location, the place the app is in is not
    // writable.
    else if cfg!(target_os = "macos") {
        let p = exe.to_string_lossy();
        p.contains(".app/Contents/MacOS/")
            && !p.starts_with("/Volumes/")
            && !p.contains("/AppTranslocation/")
    } else {
        std::env::var_os("APPIMAGE").is_some()
    }
}
pub fn state(app: &AppHandle) -> UpdateState {
    let s = get(app);
    UpdateState {
        auto: s.prefs().check_updates,
        can_install: can_install(s.data.portable),
        status: status(app),
    }
}

pub async fn check(app: &AppHandle) {
    let before = {
        let u = app.state::<Updates>();
        let mut now = lock(&u.status);
        if working(&now) {
            return;
        }
        std::mem::replace(&mut *now, Status::Checking)
    };
    let r = async { app.updater_builder().timeout(Duration::from_secs(30)).build()?.check().await }
        .await;
    let next = match &r {
        Ok(Some(u)) => {
            tracing::info!("version {} is available", u.version);
            Status::Available { version: u.version.clone() }
        }
        // This version is not provided for this kind of computer.
        Ok(None) | Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => Status::Latest,
        Err(e) => {
            tracing::warn!("check for updates: {e}");
            // A new version that was already found does not disappear because of one lost
            // connection.
            set(
                app,
                if matches!(before, Status::Available { .. }) {
                    before
                } else {
                    Status::Failed { offline: offline(e) }
                },
            );
            return;
        }
    };
    *lock(&app.state::<Updates>().found) = r.ok().flatten();
    set(app, next);
}
fn offline(e: &Error) -> bool {
    matches!(e, Error::Reqwest(_) | Error::Network(_))
}

/// Downloads, verifies, shuts down the server, then hands over to the installer. On success the app
/// exits and the new version takes over.
pub async fn install(app: &AppHandle) -> Result<(), &'static str> {
    if !can_install(get(app).data.portable) {
        return Err("manual");
    }
    if shell::busy(app).await {
        return Err("busy");
    }
    let Some(mut u) = lock(&app.state::<Updates>().found).clone() else { return Err("none") };
    let version = u.version.clone();
    {
        let s = app.state::<Updates>();
        let mut now = lock(&s.status);
        if working(&now) {
            return Ok(());
        }
        *now = Status::Downloading { version: version.clone(), done: 0, total: None };
    }
    // The time limit used for checking is too short for downloading.
    u.timeout = Some(Duration::from_secs(60 * 60));
    let mut done = 0;
    let got = u
        .download(
            |n, total| {
                done += n as u64;
                set(app, Status::Downloading { version: version.clone(), done, total })
            },
            || {},
        )
        .await;
    let bytes = match got {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("download update: {e}");
            set(app, Status::Failed { offline: offline(&e) });
            return Ok(());
        }
    };
    // Someone may have started singing during the download.
    if shell::busy(app).await {
        set(app, Status::Available { version });
        return Err("busy");
    }
    tracing::info!("installing version {version}");
    set(app, Status::Installing { version });
    if !shell::close(app).await {
        return Ok(());
    }
    // On Windows the app exits here; on other systems, and when installation fails, it restarts.
    if let Err(e) = u.install(bytes) {
        tracing::error!("install update: {e}")
    }
    app.request_restart();
    Ok(())
}
pub fn page(app: &AppHandle) {
    if let Err(e) = app.opener().open_url(PAGE, None::<&str>) {
        tracing::warn!("open {PAGE}: {e}")
    }
}

/// Checks once right after startup, so that the main window can ask in time; then once a day.
pub async fn watch(app: AppHandle) {
    if cfg!(debug_assertions) || get(&app).args.demo {
        return;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    // When started automatically at boot, the network may not be up yet, so retry a few times at
    // shorter intervals first.
    for _ in 0..10 {
        if get(&app).prefs().check_updates {
            check(&app).await
        }
        if !matches!(status(&app), Status::Failed { offline: true }) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
    let mut first = true;
    loop {
        if !std::mem::take(&mut first) && get(&app).prefs().check_updates {
            check(&app).await
        }
        // Time the computer spends asleep is not counted, so wait in small slices.
        let wait = if matches!(status(&app), Status::Failed { .. }) { 1 } else { 24 };
        let since = std::time::SystemTime::now();
        while since.elapsed().is_ok_and(|d| d < Duration::from_secs(wait * 3600)) {
            tokio::time::sleep(Duration::from_secs(300)).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tells_the_page_what_to_show() {
        let s = |status| {
            serde_json::to_value(UpdateState { auto: true, can_install: false, status }).unwrap()
        };
        assert_eq!(
            s(Status::Unknown),
            serde_json::json!({ "auto": true, "can_install": false, "state": "unknown" })
        );
        assert_eq!(
            s(Status::Downloading { version: "1.2.3".into(), done: 5, total: Some(9) }),
            serde_json::json!({ "auto": true, "can_install": false, "state": "downloading", "version": "1.2.3", "done": 5, "total": 9 })
        );
    }
    #[test]
    fn a_copy_that_was_not_installed_cannot_replace_itself() {
        assert!(!can_install(true) && !can_install(false));
    }
    /// Run both before and after a release: `cargo test published -- --ignored --nocapture`.
    /// `KARAOKE_UPDATE_URL` can point to a latest.json that is not public yet.
    #[tokio::test]
    #[ignore = "downloads the published installer"]
    async fn published_update_is_valid() {
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(tauri::generate_context!())
            .unwrap();
        for target in ["windows-x86_64", "darwin-aarch64", "linux-x86_64"] {
            let mut b =
                app.handle().updater_builder().target(target).version_comparator(|_, _| true);
            if let Ok(u) = std::env::var("KARAOKE_UPDATE_URL") {
                b = b.endpoints(vec![u.parse().unwrap()]).unwrap()
            }
            let u = b.build().unwrap().check().await.unwrap().unwrap();
            let got = u.download(|_, _| {}, || {}).await.unwrap();
            println!(
                "{target}: version {} with {} bytes has a valid signature",
                u.version,
                got.len()
            );
            let mut broken = got.clone();
            broken[1000] ^= 1;
            assert!(u.verify(&broken).is_err());
            let mut renamed = u.clone();
            renamed.version = "99.0.0".into();
            assert!(renamed.verify(&got).is_err(), "the signature belongs to one version");
        }
    }
    /// The key and the URL may only be in the config file, and the signature must always include
    /// the version.
    #[test]
    fn only_signed_versions_from_our_page() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let u = &conf["plugins"]["updater"];
        assert_eq!(u["requireSignedVersion"], true);
        assert_eq!(u["endpoints"], serde_json::json!([format!("{PAGE}/download/latest.json")]));
        assert!(u["pubkey"].as_str().is_some_and(|k| k.len() > 100));
    }
}
