//! The tray icon, off by default and turned on by the user in the options. It is rebuilt as a whole
//! when the state changes, so its content always matches reality.
use crate::{
    commands,
    shell::{self, get},
    text as t, windows,
};
use tauri::{
    AppHandle, Wry,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;

const ID: &str = "tray";

fn create(app: &AppHandle) -> tauri::Result<()> {
    let mut b = TrayIconBuilder::with_id(ID)
        .tooltip(kara_core::PRODUCT_NAME)
        .menu(&menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| on_click(app, e.id().as_ref()))
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                windows::show_main(tray.app_handle());
            }
        });
    if let Some(i) = app.default_window_icon() {
        b = b.icon(i.clone());
    }
    b.build(app)?;
    Ok(())
}
/// Creates, updates or removes the icon according to the preferences.
pub fn refresh(app: &AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let r = match (get(&a).prefs().tray, a.tray_by_id(ID)) {
            (true, Some(tray)) => menu(&a).and_then(|m| tray.set_menu(Some(m))),
            (true, None) => create(&a),
            (false, Some(_)) => {
                a.remove_tray_by_id(ID);
                Ok(())
            }
            (false, None) => Ok(()),
        };
        if let Err(e) = r {
            tracing::warn!("tray: {e}");
        }
    });
}
fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let s = get(app);
    let p = s.prefs();
    let ready = shell::lock(&s.origin).is_some();
    let item =
        |id: &str, label: &str, on: bool| MenuItem::with_id(app, id, label, on, None::<&str>);
    let check = |id: &str, label: &str, v: bool| {
        CheckMenuItem::with_id(app, id, label, true, v, None::<&str>)
    };
    let line = || PredefinedMenuItem::separator(app);

    let all = windows::displays(app);
    let chosen = p.stage_display.as_ref().and_then(|d| {
        all.iter()
            .find(|x| x.name == d.name && (x.x, x.y) == (d.x, d.y))
            .or_else(|| all.iter().find(|x| x.name == d.name))
    });
    let auto = check("display:auto", t::auto(), p.stage_display.is_none())?;
    let each = all
        .iter()
        .enumerate()
        .map(|(i, d)| {
            check(
                &format!("display:{}", d.id),
                &t::display(i + 1, d.width as _, d.height as _),
                chosen == Some(d),
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&auto];
    items.extend(each.iter().map(|x| x as &dyn IsMenuItem<Wry>));
    let display = Submenu::with_items(app, t::stage_display(), all.len() > 1, &items)?;

    let folders = Submenu::with_items(
        app,
        t::folders(),
        true,
        &[
            &item("folder:library", t::library(), true)?,
            &item("folder:data", t::data(), true)?,
            &item("folder:logs", t::logs(), true)?,
        ],
    )?;
    let stage = if windows::stage_active(app) {
        item("close_stage", t::close_stage(), true)?
    } else {
        item("stage", t::open_stage(), ready)?
    };
    Menu::with_items(
        app,
        &[
            &item("open", t::open(), true)?,
            &stage,
            &item("join", t::join(), ready)?,
            &line()?,
            &display,
            &check("separate", t::stage_window(), windows::separate(app))?,
            &check("fullscreen", t::fullscreen(), p.stage_fullscreen)?,
            &check("stage_on_start", t::stage_on_start(), p.stage_on_start)?,
            &check("keep_awake", t::keep_awake(), p.keep_awake)?,
            &line()?,
            &check("autostart", t::autostart(), app.autolaunch().is_enabled().unwrap_or(false))?,
            &item("options", t::options(), true)?,
            &folders,
            &line()?,
            &item("quit", t::quit(), true)?,
        ],
    )
}
fn on_click(app: &AppHandle, id: &str) {
    let s = get(app);
    let p = s.prefs();
    let set = |patch: commands::Patch| commands::apply(app, patch);
    match id {
        "open" => windows::show_main(app),
        "close_stage" => windows::close_stage(app),
        "stage" => later(app, windows::open_stage),
        "join" => later(app, windows::show_join),
        "fullscreen" => set(commands::Patch {
            stage_fullscreen: Some(!p.stage_fullscreen),
            ..Default::default()
        }),
        "separate" => set(commands::Patch {
            stage_separate: Some(!windows::separate(app)),
            ..Default::default()
        }),
        "stage_on_start" => {
            set(commands::Patch { stage_on_start: Some(!p.stage_on_start), ..Default::default() })
        }
        "keep_awake" => {
            set(commands::Patch { keep_awake: Some(!p.keep_awake), ..Default::default() })
        }
        "options" => later(app, windows::show_options),
        "autostart" => set(commands::Patch {
            autostart: Some(!app.autolaunch().is_enabled().unwrap_or(false)),
            ..Default::default()
        }),
        "quit" => shell::quit(app),
        _ => {
            if let Some(d) = id.strip_prefix("display:") {
                set(commands::Patch { stage_display: Some(d.into()), ..Default::default() })
            } else if let Some(f) = id.strip_prefix("folder:") {
                commands::folder(app, f)
            }
        }
    }
}
fn later(app: &AppHandle, f: fn(&AppHandle)) {
    let a = app.clone();
    std::thread::spawn(move || f(&a));
}
