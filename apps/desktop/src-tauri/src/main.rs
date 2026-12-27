#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 桌面程式：把伺服器跑在同一個程序，用系統的網頁元件顯示介面。
mod backend;
mod commands;
mod firewall;
mod handover;
mod links;
mod logs;
mod paths;
mod prefs;
mod shell;
mod text;
mod tray;
mod update;
mod windows;

use shell::Shell;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};
use tauri::{AppHandle, RunEvent};
use tauri_plugin_deep_link::DeepLinkExt;

/// 介面頁面可以使用的命令。build.rs 用同一份清單產生權限。
pub const SPA_COMMANDS: &[&str] = &[
    "desktop_state",
    "desktop_set",
    "open_stage",
    "close_stage",
    "show_join",
    "show_options",
    "route_changed",
    "set_fullscreen",
    "toggle_fullscreen",
    "restart_app",
    "pick_folder",
    "pick_files",
    "open_folder",
    "choose_data_dir",
    "import_failed",
    "open_firewall_settings",
    "no_decoder",
    "update_state",
    "update_check",
    "update_install",
    "update_page",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    pub data: Option<PathBuf>,
    pub port: Option<u16>,
    /** 由系統在登入時啟動 */
    pub autostart: bool,
    pub demo: bool,
    /** 請執行中的程式結束 */
    pub quit: bool,
}
impl Args {
    fn parse(it: impl IntoIterator<Item = String>) -> Self {
        let (mut a, mut it) = (Self::default(), it.into_iter());
        while let Some(x) = it.next() {
            match x.as_str() {
                "--data-dir" => a.data = it.next().map(PathBuf::from),
                "--port" => a.port = it.next().and_then(|p| p.parse().ok()),
                "--autostart" => a.autostart = true,
                "--demo" => a.demo = true,
                "--quit" => a.quit = true,
                _ => {}
            }
        }
        a
    }
}

/// 命令列或另一次啟動傳來的檔案與連結。
fn handle(app: &AppHandle, argv: &[String], cwd: &Path) {
    windows::import(app, links::file_args(argv.iter().cloned(), cwd));
}
fn open_links(app: &AppHandle, urls: &[url::Url]) {
    for u in urls {
        if links::is_options(u) {
            let a = app.clone();
            std::thread::spawn(move || windows::show_options(&a));
            continue;
        }
        match links::page(u.as_str()) {
            Some(p) => {
                windows::go(app, &p);
                windows::show_main(app);
            }
            None => tracing::warn!("ignored link {u}"),
        }
    }
}

fn main() {
    let started = Instant::now();
    let args = Args::parse(std::env::args().skip(1));
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let default_data = paths::default_dir();
    let data = paths::resolve(paths::Lookup {
        arg: args.data.clone(),
        env: var("KARAOKE_DATA"),
        exe_dir: std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)),
        default: default_data.clone(),
    });
    // 資料夾不在時不能擅自建立，記錄先放預設位置。
    logs::init(&if data.missing { default_data.join("logs") } else { data.path.join("logs") });
    text::choose(None);
    #[cfg(windows)]
    if tauri::webview_version().is_err() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(kara_core::PRODUCT_NAME)
            .set_description(text::no_webview())
            .show();
        return;
    }
    // 開發用的執行檔旁邊沒有附帶這些檔案，但開發環境的系統裡一定有。
    #[cfg(all(windows, feature = "embedded"))]
    if !args.quit && kara_ml::crt_missing() {
        tracing::error!("the Visual C++ runtime is missing");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(kara_core::PRODUCT_NAME)
            .set_description(text::no_runtime())
            .show();
    }
    tracing::info!(
        "version {} data {} portable {}",
        env!("CARGO_PKG_VERSION"),
        data.path.display(),
        data.portable
    );

    let mut context = tauri::generate_context!();
    if data.portable {
        context.config_mut().identifier.push_str(".portable");
    }
    let quit_only = args.quit;
    let app = tauri::Builder::default()
        // 必須最先註冊：第二次啟動時把參數交給已經在執行的程式後就離開。
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            let args = argv.get(1..).unwrap_or_default();
            if args.iter().any(|a| a == "--quit") {
                return shell::quit(app);
            }
            windows::show_main(app);
            handle(app, args, Path::new(&cwd));
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        // 外部連結由視窗的 on_new_window 開啟。套件自己的點擊處理要另外的權限，網頁沒有，會讓左鍵點連結沒有反應。
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--autostart")
                .app_name(kara_core::PRODUCT_NAME)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::desktop_state,
            commands::desktop_set,
            commands::open_stage,
            commands::close_stage,
            commands::show_join,
            commands::show_options,
            commands::route_changed,
            commands::set_fullscreen,
            commands::toggle_fullscreen,
            commands::restart_app,
            commands::pick_folder,
            commands::pick_files,
            commands::open_folder,
            commands::choose_data_dir,
            commands::import_failed,
            commands::open_firewall_settings,
            commands::no_decoder,
            commands::boot_state,
            commands::retry_start,
            commands::join_info,
            commands::open_settings,
            commands::update_state,
            commands::update_check,
            commands::update_install,
            commands::update_page
        ])
        .manage(update::Updates::default())
        .manage(Shell::new(args, data, default_data, started))
        .setup(move |app| {
            let h = app.handle().clone();
            // 走到這裡代表沒有其他程式在執行，沒有東西要結束。
            if quit_only {
                h.exit(0);
                return Ok(());
            }
            let (autostart, with_tray) = {
                let s = shell::get(&h);
                (s.args.autostart, s.prefs().tray)
            };
            windows::create_main(&h, windows::Start::new(autostart, with_tray))?;
            tray::refresh(&h);
            let on_link = h.clone();
            app.deep_link().on_open_url(move |e| open_links(&on_link, &e.urls()));
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                open_links(&h, &urls);
            }
            handle(
                &h,
                &std::env::args().skip(1).collect::<Vec<_>>(),
                &std::env::current_dir().unwrap_or_default(),
            );
            tauri::async_runtime::spawn(shell::boot(h));
            Ok(())
        })
        .build(context)
        .expect("build tauri app");
    app.run(|app, e| match e {
        // 視窗全關時由 shell 決定是否結束，並先關閉伺服器。
        RunEvent::ExitRequested { api, code: None, .. } => {
            api.prevent_exit();
            if !shell::get(app).prefs().tray {
                shell::quit(app);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => windows::show_main(app),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => windows::import(
            app,
            urls.iter()
                .filter_map(|u| u.to_file_path().ok())
                .filter(|p| links::is_media(p) || links::is_archive(p))
                .collect(),
        ),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_arguments() {
        let a = Args::parse(
            ["--data-dir", "D:/x y", "--port", "0", "song.mp3", "--autostart"].map(String::from),
        );
        assert_eq!(
            a,
            Args {
                data: Some("D:/x y".into()),
                port: Some(0),
                autostart: true,
                ..Default::default()
            }
        );
        assert_eq!(Args::parse(["--port".into(), "abc".into()]).port, None);
    }
    /// 名稱、版本與命令清單散在設定檔裡，改一處忘了另一處就會在這裡失敗。
    #[test]
    fn config_matches_code() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["productName"], kara_core::PRODUCT_NAME);
        assert_eq!(conf["plugins"]["deep-link"]["desktop"]["schemes"][0], links::SCHEME);
        let build = include_str!("../build.rs");
        for c in SPA_COMMANDS {
            assert!(build.contains(&format!("\"{c}\"")), "{c} missing in build.rs");
        }
        let hooks = include_str!("../windows/hooks.nsh");
        for e in links::MEDIA {
            assert!(hooks.contains(&format!("\"{e}\"")), "{e} missing in hooks.nsh");
        }
        assert!(
            hooks.contains(&format!("Classes\\.{}\"", links::ARCHIVE)),
            "archive type missing in hooks.nsh"
        );
        for f in
            [include_str!("../tauri.macos.conf.json"), include_str!("../tauri.linux.conf.json")]
        {
            assert!(f.contains(&format!("\"{}\"", links::ARCHIVE)));
        }
    }
}
