//! Desktop functions that web pages can call. `windows::grant` gives the permission only to the
//! origin of the app's own server.
use crate::{
    firewall::{self, Firewall},
    paths,
    shell::{self, Boot, Shell, get, lock},
    text, tray, update,
    windows::{self, Display},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
pub struct DesktopState {
    version: &'static str,
    platform: &'static str,
    portable: bool,
    data_dir: PathBuf,
    data_dir_fixed: bool,
    displays: Vec<Display>,
    stage_display: Option<String>,
    stage_fullscreen: bool,
    stage_separate: bool,
    stage_on_start: bool,
    stage_open: bool,
    keep_awake: bool,
    tray: bool,
    autostart: bool,
    firewall: Firewall,
}
#[tauri::command]
pub async fn desktop_state(app: AppHandle, s: State<'_, Shell>) -> Result<DesktopState, ()> {
    let p = s.prefs();
    let displays = windows::displays(&app);
    let stage_display = p
        .stage_display
        .as_ref()
        .and_then(|d| displays.iter().find(|x| x.name == d.name).map(|x| x.id.clone()));
    Ok(DesktopState {
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        portable: s.data.portable,
        data_dir: s.data.path.clone(),
        data_dir_fixed: s.data.fixed,
        displays,
        stage_display,
        stage_fullscreen: p.stage_fullscreen,
        stage_separate: windows::separate(&app),
        stage_on_start: p.stage_on_start,
        stage_open: windows::stage_active(&app),
        keep_awake: p.keep_awake,
        tray: p.tray,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        firewall: firewall::status(),
    })
}
/// `stage_display` is a display id or "auto".
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Patch {
    pub stage_display: Option<String>,
    pub stage_fullscreen: Option<bool>,
    pub stage_separate: Option<bool>,
    pub stage_on_start: Option<bool>,
    pub keep_awake: Option<bool>,
    pub tray: Option<bool>,
    pub autostart: Option<bool>,
    pub check_updates: Option<bool>,
    pub language: Option<String>,
}
pub fn apply(app: &AppHandle, c: Patch) {
    let display = c
        .stage_display
        .as_deref()
        .map(|id| if id == "auto" { None } else { windows::find_display(app, id) });
    let moves = display.is_some() || c.stage_fullscreen.is_some();
    get(app).update(|p| {
        if let Some(d) = display {
            p.stage_display = d;
        }
        if let Some(v) = c.stage_fullscreen {
            p.stage_fullscreen = v;
        }
        if let Some(v) = c.keep_awake {
            p.keep_awake = v;
        }
        if c.stage_separate.is_some() {
            p.stage_separate = c.stage_separate;
        }
        if let Some(v) = c.stage_on_start {
            p.stage_on_start = v;
        }
        if let Some(v) = c.tray {
            p.tray = v;
        }
        if let Some(v) = c.check_updates {
            p.check_updates = v;
        }
        if let Some(v) = c.language.filter(|v| text::known(v)) {
            text::choose(Some(&v));
            p.language = Some(v);
        }
    });
    if let Some(on) = c.autostart {
        let a = app.autolaunch();
        if let Err(e) = if on { a.enable() } else { a.disable() } {
            tracing::warn!("autostart: {e}");
        }
    }
    if moves {
        windows::move_stage(app);
    }
    windows::sync_flags(app);
    shell::sync_awake(app);
    tray::refresh(app);
}
#[tauri::command]
pub async fn desktop_set(app: AppHandle, patch: Patch) -> Result<(), ()> {
    apply(&app, patch);
    Ok(())
}

#[tauri::command]
pub async fn open_stage(app: AppHandle) {
    windows::open_stage(&app)
}
#[tauri::command]
pub async fn close_stage(app: AppHandle) {
    windows::close_stage(&app)
}
#[tauri::command]
pub async fn show_join(app: AppHandle) {
    windows::show_join(&app)
}
#[tauri::command]
pub async fn show_options(app: AppHandle) {
    windows::show_options(&app)
}
#[tauri::command]
pub async fn route_changed(app: AppHandle, w: WebviewWindow, path: String) {
    windows::route_changed(&app, w.label(), path)
}
#[tauri::command]
pub async fn set_fullscreen(w: WebviewWindow, on: bool) {
    let _ = w.set_fullscreen(on);
}
#[tauri::command]
pub async fn toggle_fullscreen(w: WebviewWindow) {
    let on = w.is_fullscreen().unwrap_or(false);
    let _ = w.set_fullscreen(!on);
}
#[tauri::command]
pub async fn restart_app(app: AppHandle) {
    shell::restart(&app)
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, start: Option<PathBuf>) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut d = app.dialog().file();
    if let Some(s) = start.filter(|s| s.is_dir()) {
        d = d.set_directory(s);
    }
    d.pick_folder(move |p| {
        let _ = tx.send(p.and_then(|p| p.into_path().ok()));
    });
    rx.await.ok().flatten()
}
#[tauri::command]
pub async fn pick_files(app: AppHandle) -> Vec<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter(text::pick_media(), &crate::links::MEDIA).pick_files(move |p| {
        let _ =
            tx.send(p.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect());
    });
    rx.await.unwrap_or_default()
}
/// Opens only a fixed set of folders, never an arbitrary path.
pub fn folder(app: &AppHandle, which: &str) {
    let s = get(app);
    let dir = match which {
        "library" => {
            s.peek().library.map(PathBuf::from).unwrap_or_else(|| s.data.path.join("library"))
        }
        "logs" => s.logs(),
        "data" => s.data.path.clone(),
        _ => return,
    };
    let _ = std::fs::create_dir_all(&dir);
    if let Err(e) = app.opener().open_path(dir.to_string_lossy(), None::<&str>) {
        tracing::warn!("open {}: {e}", dir.display());
    }
}
#[tauri::command]
pub async fn open_folder(app: AppHandle, which: String) {
    folder(&app, &which)
}

async fn confirm(app: &AppHandle, title: &str, body: String, ok: &str) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .message(body)
        .title(title)
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCancelCustom(ok.into(), text::cancel().into()))
        .show(move |y| {
            let _ = tx.send(y);
        });
    rx.await.unwrap_or(false)
}
/// Picks a new folder and restarts. The location can only be chosen by the user in the system
/// dialog; a web page cannot specify it.
#[tauri::command]
pub async fn choose_data_dir(app: AppHandle) -> Result<bool, String> {
    let s = get(&app);
    if s.data.fixed {
        return Err("fixed".into());
    }
    let Some(to) = pick_folder(app.clone(), Some(s.data.path.clone())).await else {
        return Ok(false);
    };
    if to == s.data.path && !s.data.missing {
        return Ok(false);
    }
    if !confirm(&app, text::move_title(), text::move_body(&to.to_string_lossy()), text::proceed())
        .await
    {
        return Ok(false);
    }
    paths::set_pointer(&s.default_data, &to).map_err(|e| {
        tracing::error!("change data folder: {e:#}");
        "not_writable".to_string()
    })?;
    shell::restart(&app);
    Ok(true)
}
#[tauri::command]
pub async fn import_failed(app: AppHandle, code: String, paths: Vec<PathBuf>) {
    let mut names: Vec<String> = paths
        .iter()
        .take(5)
        .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
        .collect();
    if paths.len() > 5 {
        names.push(text::others(paths.len() - 5));
    }
    app.dialog()
        .message(text::import_failed(&code, &names.join("\n")))
        .title(text::import_title())
        .kind(MessageDialogKind::Warning)
        .show(|_| {});
}
#[tauri::command]
pub async fn open_firewall_settings() {
    #[cfg(windows)]
    if let Err(e) = std::process::Command::new("control.exe")
        .args(["/name", "Microsoft.WindowsFirewall", "/page", "pageConfigureApps"])
        .spawn()
    {
        tracing::warn!("open firewall settings: {e}");
    }
}
/// Remind only once.
#[tauri::command]
pub async fn no_decoder(app: AppHandle) {
    tracing::warn!("no H.264 decoder for GStreamer");
    let s = get(&app);
    if s.prefs().decoder_explained {
        return;
    }
    s.update(|p| p.decoder_explained = true);
    app.dialog()
        .message(text::no_decoder())
        .title(text::no_decoder_title())
        .kind(MessageDialogKind::Warning)
        .show(|_| {});
}

#[tauri::command]
pub async fn update_state(app: AppHandle) -> Result<update::UpdateState, ()> {
    Ok(update::state(&app))
}
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<update::UpdateState, ()> {
    update::check(&app).await;
    Ok(update::state(&app))
}
/// Fails with `busy` (importing or singing), `manual` or `none`; download progress and errors are
/// read through `update_state`.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), &'static str> {
    update::install(&app).await
}
#[tauri::command]
pub async fn update_page(app: AppHandle) {
    update::page(&app)
}

// The startup screen and the phone join window (pages shipped with the app).
#[tauri::command]
pub async fn boot_state(s: State<'_, Shell>) -> Result<Boot, ()> {
    Ok(lock(&s.boot).clone())
}
#[tauri::command]
pub async fn retry_start(app: AppHandle) {
    // The folder is decided at startup, so a reconnected drive is only picked up after a restart.
    if get(&app).data.missing { shell::restart(&app) } else { shell::boot(app).await }
}
#[tauri::command]
pub async fn join_info(app: AppHandle) -> Result<windows::JoinInfo, String> {
    windows::join_info(&app).await.map_err(|e| {
        tracing::warn!("join info: {e:#}");
        e.to_string()
    })
}
#[tauri::command]
pub async fn open_settings(app: AppHandle) {
    windows::go(&app, "/settings/network");
    windows::show_main(&app);
}
