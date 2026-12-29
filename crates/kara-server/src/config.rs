use crate::services::Services;
use kara_core::Scenario;
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
};

/// An address or a network range, e.g. `172.30.78.2`, `172.30.78.0/24`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    ip: IpAddr,
    bits: u32,
}
impl FromStr for Range {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let (ip, bits) = s.trim().split_once('/').map_or((s.trim(), None), |(a, b)| (a, Some(b)));
        let ip =
            ip.parse::<IpAddr>().map_err(|_| format!("{s} is not an IP address"))?.to_canonical();
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            None => max,
            Some(b) => b
                .parse()
                .ok()
                .filter(|b| *b <= max)
                .ok_or_else(|| format!("{s} has a wrong prefix length"))?,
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

/// Options for demo data.
#[derive(Debug, Clone, Default)]
pub struct DemoOptions {
    /// Stop at the first-time setup screen, for developing the setup flow.
    pub setup: bool,
    /// Drive the stage with fake native audio, which sends pitch and scores automatically.
    pub native_audio: bool,
}
#[derive(Clone)]
pub struct ServerConfig {
    pub data_dir: PathBuf,
    pub models_dir: PathBuf,
    /// Overrides the port in the config file; 0 picks one automatically (for tests).
    pub port: Option<u16>,
    pub https_port: Option<u16>,
    /// Overrides the bind address; by default decided by the "local network" setting.
    pub bind: Option<IpAddr>,
    /// The scenario defaults used when not set up yet.
    pub scenario: Option<Scenario>,
    /// No screen: print the one-time setup code on the console.
    pub headless: bool,
    /// Running embedded in the desktop app.
    pub embedded: bool,
    pub demo: Option<DemoOptions>,
    /// The frontend is served by the Vite development server instead, e.g. http://localhost:5173.
    pub dev_proxy: Option<String>,
    pub allow_hosts: Vec<String>,
    /// Additional allowed web origins (cross-origin API calls).
    pub allow_origins: Vec<String>,
    pub mdns: bool,
    /// Trust connections from 127.0.0.1 as "operating in front of the host". Turn this off when
    /// exposing publicly through a plain TCP tunnel.
    pub trust_local: bool,
    /// Reverse proxies that are not on this machine. Only source addresses forwarded by them are
    /// used.
    pub trusted_proxies: Vec<Range>,
    /// A forwarded address among these stands for many people (e.g. a Docker gateway) and is always
    /// treated as outside.
    pub shared_addresses: Vec<Range>,
    /// Queries free disk space; replaced in tests.
    pub disk_free: fn(&Path) -> Option<u64>,
    /// In place of `https://plex.tv`, for tests.
    pub plex_tv: Option<String>,
    /// Inject custom implementations for tests or when embedded.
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
            plex_tv: None,
            services: None,
        }
    }
    /// `KARAOKE_DATA` and `KARAOKE_MODELS`, otherwise the system folders.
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
