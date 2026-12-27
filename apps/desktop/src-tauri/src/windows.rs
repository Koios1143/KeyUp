//! 主視窗、舞台視窗、手機加入視窗，以及螢幕的選擇。
use crate::{
    handover,
    prefs::{DisplayId, Geometry},
    shell::{self, Boot, get, lock},
    text, tray,
};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
    webview::{
        Color, DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse,
    },
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;
use url::Url;

pub const MAIN: &str = "main";
pub const STAGE: &str = "stage";
pub const JOIN: &str = "join";
pub const OPTIONS: &str = "options";
const BLACK: Color = Color(8, 8, 10, 255);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Display {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}
impl Display {
    fn key(&self) -> DisplayId {
        DisplayId { name: self.name.clone(), x: self.x, y: self.y }
    }
    fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x + self.width as i32
            && y < self.y + self.height as i32
    }
}
pub fn displays(app: &AppHandle) -> Vec<Display> {
    let primary = app.primary_monitor().ok().flatten().map(|m| *m.position());
    let mut v: Vec<Display> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let (p, s) = (*m.position(), *m.size());
            let name = m.name().cloned().unwrap_or_default();
            Display {
                id: format!("{name}@{},{}", p.x, p.y),
                name,
                x: p.x,
                y: p.y,
                width: s.width,
                height: s.height,
                primary: primary == Some(p),
            }
        })
        .collect();
    v.sort_by_key(|d| (!d.primary, d.x, d.y));
    v
}
/// 先找使用者選的（名稱與位置都相同，其次名稱相同），再找主視窗以外的，優先選非主要螢幕。
fn pick<'a>(
    all: &'a [Display],
    saved: Option<&DisplayId>,
    main_at: Option<(i32, i32)>,
) -> Option<&'a Display> {
    if let Some(s) = saved
        && let Some(d) =
            all.iter().find(|d| d.key() == *s).or_else(|| all.iter().find(|d| d.name == s.name))
    {
        return Some(d);
    }
    let free = |d: &&Display| main_at.is_none_or(|(x, y)| !d.holds(x, y));
    all.iter()
        .filter(free)
        .find(|d| !d.primary)
        .or_else(|| all.iter().find(free))
        .or_else(|| all.first())
}
fn centre(w: &WebviewWindow) -> Option<(i32, i32)> {
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some((p.x + s.width as i32 / 2, p.y + s.height as i32 / 2))
}

/// 另外開一個舞台視窗，還是直接用主視窗。
pub fn separate(app: &AppHandle) -> bool {
    app.get_webview_window(STAGE).is_some()
        || get(app).prefs().stage_separate.unwrap_or_else(|| displays(app).len() > 1)
}
pub fn sync_flags(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.eval(format!("window.__karaHost?.separate({})", separate(app)));
    }
}
pub fn stage_active(app: &AppHandle) -> bool {
    app.get_webview_window(STAGE).is_some()
        || lock(&get(app).routes).values().any(|p| p == "/stage")
}

fn is_local_page(u: &Url) -> bool {
    u.scheme() == "tauri" || u.host_str() == Some("tauri.localhost")
}
fn same_origin(a: &Url, b: &Url) -> bool {
    a.origin() == b.origin()
}

/// 介面視窗共用的設定：只能停留在自己的伺服器，其他連結交給系統瀏覽器。
fn base<'a>(
    app: &'a AppHandle,
    label: &str,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let (nav, open) = (app.clone(), app.clone());
    let external = |app: &AppHandle, u: &Url| {
        if matches!(u.scheme(), "http" | "https" | "mailto") {
            let _ = app.opener().open_url(u.as_str(), None::<&str>);
        }
    };
    let mut b = WebviewWindowBuilder::new(app, label, url)
        .title(kara_core::PRODUCT_NAME)
        .background_color(BLACK)
        .theme(Some(tauri::Theme::Dark))
        .visible(false)
        // 介面自己處理拖放（資料夾、歌詞配對）；開著 Tauri 的處理器會讓網頁收不到。
        .disable_drag_drop_handler()
        .initialization_script(format!("window.__lang = '{}';", text::code()))
        .data_directory(get(app).data.path.join("webview"))
        .on_navigation(move |u| {
            if is_local_page(u)
                || matches!(u.scheme(), "about" | "blob")
                || lock(&get(&nav).origin).as_ref().is_some_and(|o| same_origin(o, u))
            {
                return true;
            }
            external(&nav, u);
            false
        })
        .on_new_window(move |u, _| {
            external(&open, &u);
            NewWindowResponse::Deny
        })
        .on_download(|_, e| {
            if let DownloadEvent::Finished { url, success, .. } = e {
                tracing::info!("download {url}: {success}");
            }
            true
        })
        // 收音是唯一需要的權限；頁面只可能來自自己的伺服器，所以不必再問一次。作業系統的麥克風隱私設定仍然有效。
        .on_permission_request(|w, kind| {
            let ours = w.url().is_ok_and(|u| {
                lock(&get(w.app_handle()).origin).as_ref().is_some_and(|o| same_origin(o, &u))
            });
            match kind {
                PermissionKind::Microphone if ours => PermissionResponse::Allow,
                _ => PermissionResponse::Deny,
            }
        });
    if label != JOIN && label != OPTIONS {
        b = b.initialization_script(
            include_str!("bridge.js")
                .replace("%LABEL%", label)
                .replace("%SEPARATE%", if separate(app) { "true" } else { "false" }),
        );
    }
    // 舞台要能自動播放。指定參數會取代預設值，所以把 wry 的預設值一併帶上。
    #[cfg(windows)]
    {
        b = b.additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding");
    }
    b
}

/// 一開始主視窗的樣子。登入時啟動不打擾使用者，但沒有系統匣圖示時一定要在工作列看得到。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    Shown,
    Minimized,
    Hidden,
}
impl Start {
    pub fn new(autostart: bool, tray: bool) -> Self {
        match (autostart, tray) {
            (false, _) => Self::Shown,
            (true, false) => Self::Minimized,
            (true, true) => Self::Hidden,
        }
    }
}

/// 程式一開始就建立，先顯示啟動畫面。
pub fn create_main(app: &AppHandle, start: Start) -> tauri::Result<()> {
    let s = get(app);
    let w = base(app, MAIN, WebviewUrl::App("index.html".into()))
        .inner_size(1280.0, 800.0)
        .min_inner_size(380.0, 560.0)
        .center()
        .on_page_load(|w, p| {
            if p.event() != PageLoadEvent::Finished || is_local_page(p.url()) {
                return;
            }
            let app = w.app_handle().clone();
            tracing::info!("page loaded after {} ms", get(&app).started.elapsed().as_millis());
            flush(&app);
        })
        .build()?;
    if let Some(g) = s.prefs().window {
        place(app, &w, g);
    }
    w.on_window_event({
        let app = app.clone();
        move |e| {
            let WindowEvent::CloseRequested { api, .. } = e else { return };
            api.prevent_close();
            // 舞台還開著時關主視窗，不應該讓歌停下來。
            if get(&app).prefs().tray || app.get_webview_window(STAGE).is_some() {
                remember(&app);
                if let Some(w) = app.get_webview_window(MAIN) {
                    let _ = w.hide();
                }
            } else {
                shell::quit(&app);
            }
        }
    });
    match start {
        Start::Shown => {
            let _ = w.show();
        }
        Start::Minimized => {
            let _ = w.minimize();
            let _ = w.show();
        }
        Start::Hidden => {}
    }
    tracing::info!("window after {} ms", s.started.elapsed().as_millis());
    Ok(())
}
pub fn show_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}
fn place(app: &AppHandle, w: &WebviewWindow, g: Geometry) {
    // 螢幕拔掉後，不要把視窗放回看不到的地方。
    let (cx, cy) = (g.x + g.w as i32 / 2, g.y + g.h as i32 / 2);
    if g.w < 200 || g.h < 200 || !displays(app).iter().any(|d| d.holds(cx, cy)) {
        return;
    }
    let _ = w.set_position(PhysicalPosition::new(g.x, g.y));
    let _ = w.set_size(PhysicalSize::new(g.w, g.h));
    if g.maximized {
        let _ = w.maximize();
    }
}
pub fn remember(app: &AppHandle) {
    let read = |label: &str, old: Option<Geometry>| -> Option<Geometry> {
        let w = app.get_webview_window(label)?;
        if w.is_minimized().unwrap_or(false) || w.is_fullscreen().unwrap_or(false) {
            return old;
        }
        let maximized = w.is_maximized().unwrap_or(false);
        // 最大化時保留還原後的大小。
        if maximized && let Some(o) = old {
            return Some(Geometry { maximized, ..o });
        }
        let (p, s) = (w.outer_position().ok()?, w.inner_size().ok()?);
        Some(Geometry { x: p.x, y: p.y, w: s.width, h: s.height, maximized })
    };
    let old = get(app).prefs();
    let (main, stage) = (read(MAIN, old.window), read(STAGE, old.stage_window));
    get(app).update(|p| {
        p.window = main.or(old.window);
        p.stage_window = stage.or(old.stage_window);
    });
}

/// 只讓這一個來源的這兩個視窗呼叫桌面功能；其他網頁一律沒有權限。
fn grant(app: &AppHandle, origin: &Url) {
    let port = origin.port().unwrap_or(80);
    let host = origin.host_str().unwrap_or("127.0.0.1");
    let permissions: Vec<String> =
        crate::SPA_COMMANDS.iter().map(|c| format!("allow-{}", c.replace('_', "-"))).collect();
    let cap = serde_json::json!({ "identifier": format!("spa-{host}-{port}"), "windows": [MAIN, STAGE], "local": false, "remote": { "urls": [format!("http://{host}:{port}/*")] }, "permissions": permissions });
    if let Err(e) = app.add_capability(cap.to_string()) {
        tracing::error!("grant desktop commands: {e}");
    }
}
/// 伺服器有了（新的）位址：開放權限並把視窗帶過去，保留目前所在的頁面。
pub fn attach(app: &AppHandle, origin: Url) {
    let s = get(app);
    grant(app, &origin);
    *lock(&s.origin) = Some(origin.clone());
    let first = lock(&s.pending).page.take();
    for label in [MAIN, STAGE] {
        let Some(w) = app.get_webview_window(label) else { continue };
        let at = lock(&s.routes)
            .get(label)
            .cloned()
            .or_else(|| (label == MAIN).then(|| first.clone()).flatten())
            .unwrap_or_else(|| if label == STAGE { "/stage".into() } else { "/".into() });
        if let Ok(u) = origin.join(&at)
            && let Err(e) = w.navigate(u)
        {
            tracing::error!("navigate {label}: {e}");
        }
    }
}

/// 在主視窗切換頁面；介面還沒好就先記著。
pub fn go(app: &AppHandle, path: &str) {
    let ready = matches!(*lock(&get(app).boot), Boot::Ready);
    if ready && let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.eval(format!("window.__karaHost?.go({})", serde_json::json!(path)));
    } else {
        lock(&get(app).pending).page = Some(path.into());
    }
}
/// 從檔案總管開啟的檔案。影音檔直接以路徑匯入，不複製；`.kara` 交給匯入頁確認內容。
pub fn import(app: &AppHandle, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    show_main(app);
    let on_page =
        app.get_webview_window(MAIN).filter(|w| w.url().is_ok_and(|u| !is_local_page(&u)));
    match on_page {
        Some(w) => {
            let (packs, media): (Vec<_>, Vec<_>) =
                files.into_iter().partition(|p| crate::links::is_archive(p));
            if !media.is_empty() {
                let _ = w.eval(format!("window.__karaHost?.files({})", serde_json::json!(media)));
            }
            if !packs.is_empty() {
                let app = app.clone();
                handover::give(&w, packs, move || {
                    go(&app, "/import");
                    app.dialog()
                        .message(text::open_by_hand())
                        .title(text::import_title())
                        .kind(MessageDialogKind::Info)
                        .show(|_| {});
                });
            }
        }
        None => lock(&get(app).pending).files.extend(files),
    }
}
fn flush(app: &AppHandle) {
    let files = std::mem::take(&mut lock(&get(app).pending).files);
    import(app, files);
}
/// 依偏好或螢幕數量另開舞台視窗，否則主視窗直接切到舞台。
/// 必須在背景執行緒呼叫：Windows 不能在主執行緒的事件裡建立網頁視窗。
pub fn open_stage(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(STAGE) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let s = get(app);
    let Some(origin) = lock(&s.origin).clone() else { return show_main(app) };
    let p = s.prefs();
    let all = displays(app);
    if !separate(app) {
        go(app, "/stage");
        show_main(app);
        if p.stage_fullscreen
            && let Some(w) = app.get_webview_window(MAIN)
        {
            let _ = w.set_fullscreen(true);
        }
        return after_stage(app);
    }
    let Ok(url) = origin.join("/stage") else { return };
    let main_at = app
        .get_webview_window(MAIN)
        .filter(|w| w.is_visible().unwrap_or(false))
        .as_ref()
        .and_then(centre);
    let target = pick(&all, p.stage_display.as_ref(), main_at);
    let built = base(app, STAGE, WebviewUrl::External(url))
        .title(format!("{} - {}", kara_core::PRODUCT_NAME, text::stage()))
        .inner_size(1280.0, 720.0)
        .build();
    let w = match built {
        Ok(w) => w,
        Err(e) => {
            tracing::error!("open stage: {e}");
            return;
        }
    };
    if let Some(d) = target {
        let _ = w.set_position(PhysicalPosition::new(d.x + 60, d.y + 60));
        if !p.stage_fullscreen
            && let Some(g) =
                p.stage_window.filter(|g| d.holds(g.x + g.w as i32 / 2, g.y + g.h as i32 / 2))
        {
            place(app, &w, g);
        }
        tracing::info!("stage on {} ({}x{})", d.id, d.width, d.height);
    }
    if p.stage_fullscreen {
        fill(&w, target);
    }
    w.on_window_event({
        let app = app.clone();
        move |e| match e {
            WindowEvent::CloseRequested { .. } => remember(&app),
            WindowEvent::Destroyed => {
                lock(&get(&app).routes).remove(STAGE);
                after_stage(&app);
                // 主視窗已經收起來又沒有常駐，代表使用者要結束。
                let hidden =
                    app.get_webview_window(MAIN).is_none_or(|m| !m.is_visible().unwrap_or(true));
                if hidden && !get(&app).prefs().tray {
                    shell::quit(&app);
                }
            }
            _ => {}
        }
    });
    let _ = w.show();
    let _ = w.set_focus();
    after_stage(app);
}
pub fn close_stage(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(STAGE) {
        let _ = w.close();
        return;
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.set_fullscreen(false);
    }
    if stage_active(app) {
        go(app, "/");
    }
}
/// Wayland 不讓程式決定視窗的位置，只有全螢幕能指定螢幕。
fn fill(w: &WebviewWindow, on: Option<&Display>) {
    let _ = match on {
        Some(d) if cfg!(target_os = "linux") => {
            w.set_fullscreen_on_monitor(PhysicalPosition::new(d.x as f64, d.y as f64))
        }
        _ => w.set_fullscreen(true),
    };
}
fn after_stage(app: &AppHandle) {
    sync_flags(app);
    tray::refresh(app);
    shell::sync_awake(app);
}

pub fn route_changed(app: &AppHandle, label: &str, path: String) {
    let before = stage_active(app);
    lock(&get(app).routes).insert(label.into(), path);
    if stage_active(app) != before {
        after_stage(app);
    }
}
/// 改了舞台螢幕：開著的舞台視窗立即搬過去。
pub fn move_stage(app: &AppHandle) {
    let Some(w) = app.get_webview_window(STAGE) else { return };
    let p = get(app).prefs();
    let all = displays(app);
    let main_at = app.get_webview_window(MAIN).as_ref().and_then(centre);
    let target = pick(&all, p.stage_display.as_ref(), main_at);
    if let Some(d) = target {
        let _ = w.set_fullscreen(false);
        let _ = w.set_position(PhysicalPosition::new(d.x + 60, d.y + 60));
    }
    if p.stage_fullscreen {
        fill(&w, target);
    } else {
        let _ = w.set_fullscreen(false);
    }
}
pub fn find_display(app: &AppHandle, id: &str) -> Option<DisplayId> {
    displays(app).iter().find(|d| d.id == id).map(Display::key)
}

pub fn show_join(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(JOIN) {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let r = base(app, JOIN, WebviewUrl::App("join.html".into()))
        .title(text::join())
        .inner_size(420.0, 660.0)
        .resizable(false)
        .maximizable(false)
        .center()
        .build();
    match r {
        Ok(w) => {
            let _ = w.show();
            let _ = w.set_focus();
        }
        Err(e) => tracing::error!("join window: {e}"),
    }
}

/// 桌面程式選項。必須在背景執行緒呼叫，原因同 `open_stage`。
pub fn show_options(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(OPTIONS) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let r = base(app, OPTIONS, WebviewUrl::App("options.html".into()))
        .title(text::options())
        .inner_size(560.0, 720.0)
        .min_inner_size(420.0, 420.0)
        .center()
        .build();
    match r {
        Ok(w) => {
            let _ = w.show();
            let _ = w.set_focus();
        }
        Err(e) => tracing::error!("options window: {e}"),
    }
}

#[derive(Serialize)]
pub struct JoinInfo {
    lan: bool,
    url: String,
    secure_url: Option<String>,
    code: String,
    qr: String,
    firewall: crate::firewall::Firewall,
}
/// 手機加入視窗的內容，向自己的伺服器查詢。
pub async fn join_info(app: &AppHandle) -> anyhow::Result<JoinInfo> {
    let origin =
        lock(&get(app).origin).clone().ok_or_else(|| anyhow::anyhow!("server is not running"))?;
    let http = reqwest::Client::builder()
        .no_proxy()
        .user_agent(concat!("karaoke/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    let api = |p: &str| origin.join(&format!("/api/v1{p}"));
    let info: kara_core::ServerInfo =
        http.get(api("/info")?).send().await?.error_for_status()?.json().await?;
    let room: kara_core::Room =
        http.get(api("/rooms/local")?).send().await?.error_for_status()?.json().await?;
    let join = |u: &String| format!("{}/r/{}", u.trim_end_matches('/'), room.code);
    let reachable = |u: &&String| {
        Url::parse(u)
            .ok()
            .and_then(|u| u.host_str().map(|h| h != "localhost" && h != "127.0.0.1"))
            .unwrap_or(false)
    };
    let url = info
        .urls
        .iter()
        .find(reachable)
        .or_else(|| info.secure_urls.iter().find(reachable))
        .map(join);
    let mut qr = api("/qr.svg")?;
    qr.query_pairs_mut().append_pair("text", url.as_deref().unwrap_or(origin.as_str()));
    let svg = http.get(qr).send().await?.error_for_status()?.text().await?;
    Ok(JoinInfo {
        lan: url.is_some(),
        url: url.unwrap_or_default(),
        secure_url: info.secure_urls.iter().find(reachable).map(join),
        code: room.code,
        qr: svg,
        firewall: crate::firewall::status(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(name: &str, x: i32, primary: bool) -> Display {
        Display {
            id: format!("{name}@{x},0"),
            name: name.into(),
            x,
            y: 0,
            width: 1920,
            height: 1080,
            primary,
        }
    }
    #[test]
    fn never_starts_out_of_reach() {
        assert_eq!(Start::new(false, true), Start::Shown);
        assert_eq!(Start::new(true, true), Start::Hidden);
        assert_eq!(Start::new(true, false), Start::Minimized);
    }
    #[test]
    fn picks_the_right_display() {
        let all = [d("A", 0, true), d("B", 1920, false), d("C", 3840, false)];
        let name = |s: Option<&DisplayId>, m| pick(&all, s, m).map(|d| d.name.clone());
        assert_eq!(name(None, Some((100, 100))).as_deref(), Some("B"));
        assert_eq!(
            name(None, Some((2000, 100))).as_deref(),
            Some("C"),
            "stays off the display with the main window"
        );
        assert_eq!(name(None, None).as_deref(), Some("B"));
        assert_eq!(
            name(Some(&DisplayId { name: "C".into(), x: 3840, y: 0 }), None).as_deref(),
            Some("C")
        );
        assert_eq!(
            name(Some(&DisplayId { name: "C".into(), x: -9, y: 5 }), None).as_deref(),
            Some("C"),
            "same display after rearranging"
        );
        assert_eq!(
            name(Some(&DisplayId { name: "gone".into(), x: 0, y: 0 }), Some((5, 5))).as_deref(),
            Some("B")
        );
        assert_eq!(pick(&all[..1], None, Some((5, 5))).map(|d| d.name.as_str()), Some("A"));
        assert!(pick(&[], None, None).is_none());
    }
}
