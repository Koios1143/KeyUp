use crate::services::Services;
use kara_core::Scenario;
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
};

/// 一個位址或一段網路，例如 `172.30.78.2`、`172.30.78.0/24`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    ip: IpAddr,
    bits: u32,
}
impl FromStr for Range {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let (ip, bits) = s.trim().split_once('/').map_or((s.trim(), None), |(a, b)| (a, Some(b)));
        let ip = ip.parse::<IpAddr>().map_err(|_| format!("{s} 不是 IP 位址"))?.to_canonical();
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            None => max,
            Some(b) => {
                b.parse().ok().filter(|b| *b <= max).ok_or_else(|| format!("{s} 的網路長度有誤"))?
            }
        };
        Ok(Self { ip, bits })
    }
}
impl Range {
    pub fn contains(&self, ip: IpAddr) -> bool {
        let (a, b, size) = match (self.ip, ip.to_canonical()) {
            (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a) as u128, u32::from(b) as u128, 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a), u128::from(b), 128),
            _ => return false,
        };
        self.bits == 0 || (a ^ b) >> (size - self.bits) == 0
    }
}

/// 示範資料的選項。
#[derive(Debug, Clone, Default)]
pub struct DemoOptions {
    /// 停在首次設定畫面，方便開發設定流程。
    pub setup: bool,
    /// 以假的原生音訊驅動舞台，會自動送出音高與分數。
    pub native_audio: bool,
}
#[derive(Clone)]
pub struct ServerConfig {
    pub data_dir: PathBuf,
    pub models_dir: PathBuf,
    /// 覆寫設定檔的埠號；0 為自動選擇（測試用）。
    pub port: Option<u16>,
    pub https_port: Option<u16>,
    /// 覆寫綁定位址；預設由「區域網路」設定決定。
    pub bind: Option<IpAddr>,
    /// 尚未設定時採用的情境預設值。
    pub scenario: Option<Scenario>,
    /// 沒有螢幕：把一次性設定碼印在主控台。
    pub headless: bool,
    /// 內嵌在桌面程式中執行。
    pub embedded: bool,
    pub demo: Option<DemoOptions>,
    /// 前端改由 Vite 開發伺服器提供，例如 http://localhost:5173。
    pub dev_proxy: Option<String>,
    pub allow_hosts: Vec<String>,
    /// 額外允許的網頁來源（跨來源呼叫 API）。
    pub allow_origins: Vec<String>,
    pub mdns: bool,
    /// 信任來自 127.0.0.1 的連線等於「在主機前操作」。用純 TCP 通道對外公開時要關掉。
    pub trust_local: bool,
    /// 不在這台機器上的反向代理。只有它們轉送的來源位址會被採用。
    pub trusted_proxies: Vec<Range>,
    /// 轉送來的位址是這些時，代表很多人（例如 Docker 的閘道），一律視為外部。
    pub shared_addresses: Vec<Range>,
    /// 查詢磁碟剩餘空間；測試時替換。
    pub disk_free: fn(&Path) -> Option<u64>,
    /// 測試或內嵌時注入自訂實作。
    pub services: Option<Services>,
}
impl ServerConfig {
    pub fn peer(&self, parts: &axum::http::request::Parts) -> crate::security::Peer {
        crate::security::Peer::of(
            parts,
            self.trust_local,
            &self.trusted_proxies,
            &self.shared_addresses,
        )
    }
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        Self {
            models_dir: data_dir.join("models"),
            data_dir,
            port: None,
            https_port: None,
            bind: None,
            scenario: None,
            headless: false,
            embedded: false,
            demo: None,
            dev_proxy: None,
            allow_hosts: vec![],
            allow_origins: vec![],
            mdns: true,
            trust_local: true,
            trusted_proxies: vec![],
            shared_addresses: vec![],
            disk_free: kara_ml::disk_free_bytes,
            services: None,
        }
    }
    /// `KARAOKE_DATA`、`KARAOKE_MODELS`，否則用系統的資料夾。
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = || var("HOME").unwrap_or_else(|| PathBuf::from("."));
        let data = var("KARAOKE_DATA").unwrap_or_else(|| {
            if cfg!(windows) {
                var("LOCALAPPDATA").unwrap_or_else(home).join(kara_core::PRODUCT_SLUG)
            } else if cfg!(target_os = "macos") {
                home().join("Library/Application Support").join(kara_core::PRODUCT_SLUG)
            } else {
                var("XDG_DATA_HOME")
                    .unwrap_or_else(|| home().join(".local/share"))
                    .join(kara_core::PRODUCT_SLUG)
            }
        });
        let mut c = Self::new(data);
        if let Some(m) = var("KARAOKE_MODELS") {
            c.models_dir = m;
        }
        c
    }
}
