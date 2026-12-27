//! 只屬於這台桌面程式的偏好，存在 `<data>/desktop.json`。卡拉OK本身的設定在伺服器的 `settings.json`。
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

/// 螢幕沒有穩定的編號，所以同時記名稱與位置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayId {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub window: Option<Geometry>,
    pub stage_window: Option<Geometry>,
    /// None：自動選主視窗以外的螢幕。
    pub stage_display: Option<DisplayId>,
    pub stage_fullscreen: bool,
    /// None：有兩個以上的螢幕時另開視窗。
    pub stage_separate: Option<bool>,
    /// 以下預設都關閉，由使用者自己開啟。
    pub stage_on_start: bool,
    /// 顯示系統匣圖示，關閉視窗後繼續執行。
    pub tray: bool,
    /// 匯入或演唱時不讓電腦睡眠。
    pub keep_awake: bool,
    pub firewall_explained: bool,
    /// 已經說明過缺少影片解碼器（Linux）。
    pub decoder_explained: bool,
    /// 每天檢查一次新版本。
    pub check_updates: bool,
    /// 主視窗目前的介面語言。None：依作業系統。
    pub language: Option<String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            window: None,
            stage_window: None,
            stage_display: None,
            stage_fullscreen: true,
            stage_separate: None,
            stage_on_start: false,
            tray: false,
            keep_awake: true,
            firewall_explained: false,
            decoder_explained: false,
            check_updates: true,
            language: None,
        }
    }
}
impl Prefs {
    pub fn load(data: &Path) -> Self {
        let path = data.join("desktop.json");
        match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}; using defaults", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }
    pub fn save(&self, data: &Path) {
        let r = std::fs::create_dir_all(data).map_err(anyhow::Error::from).and_then(|_| {
            crate::paths::write_atomic(
                &data.join("desktop.json"),
                &serde_json::to_vec_pretty(self)?,
            )
        });
        if let Err(e) = r {
            tracing::warn!("save desktop.json: {e:#}");
        }
    }
}

/// 伺服器設定中桌面程式需要先知道的部分。伺服器還沒啟動時從檔案讀。
#[derive(Debug, Clone, PartialEq)]
pub struct ServerPeek {
    pub setup_done: bool,
    pub personal: bool,
    pub lan: bool,
    pub port: u16,
    pub library: Option<String>,
}
impl ServerPeek {
    pub fn read(data: &Path) -> Self {
        let v: serde_json::Value = std::fs::read(data.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let scenario = v["scenario"].as_str().unwrap_or("personal");
        let d = kara_core::AppSettings::for_scenario(
            serde_json::from_value(v["scenario"].clone()).unwrap_or_default(),
            String::new(),
        );
        Self {
            setup_done: v["setup_done"].as_bool().unwrap_or(false),
            personal: scenario == "personal",
            lan: v["network"]["lan"].as_bool().unwrap_or(d.network.lan),
            port: v["network"]["port"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p > 0)
                .unwrap_or(d.network.port),
            library: v["library_path"].as_str().map(str::to_string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips_and_survives_damage() {
        let t = tempfile::tempdir().unwrap();
        let p = Prefs {
            tray: true,
            stage_display: Some(DisplayId { name: "HDMI".into(), x: -1920, y: 0 }),
            ..Default::default()
        };
        p.save(t.path());
        assert_eq!(Prefs::load(t.path()), p);
        std::fs::write(t.path().join("desktop.json"), r#"{"keep_awake":false}"#).unwrap();
        assert_eq!(Prefs::load(t.path()), Prefs { keep_awake: false, ..Default::default() });
        std::fs::write(t.path().join("desktop.json"), "{{{").unwrap();
        assert_eq!(Prefs::load(t.path()), Prefs::default());
    }
    #[test]
    fn nothing_stays_running_unless_asked() {
        let p = Prefs::default();
        assert!(!p.tray && !p.stage_on_start && p.keep_awake);
    }
    #[test]
    fn peek_uses_scenario_defaults() {
        let t = tempfile::tempdir().unwrap();
        let p = ServerPeek::read(t.path());
        assert!(!p.setup_done && p.personal && !p.lan && p.port == 7800);
        std::fs::write(
            t.path().join("settings.json"),
            r#"{"setup_done":true,"scenario":"console","network":{"port":9000}}"#,
        )
        .unwrap();
        let p = ServerPeek::read(t.path());
        assert!(p.setup_done && !p.personal && p.lan && p.port == 9000);
    }
}
