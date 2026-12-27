//! 桌面程式與伺服器的邊界。正式版把 kara-server 跑在同一個程序內；開發時可以改接已經在執行的伺服器。
use async_trait::async_trait;
use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    time::Duration,
};
use url::Url;

#[cfg_attr(not(feature = "embedded"), allow(dead_code))]
pub struct StartOptions {
    pub data: PathBuf,
    /** 覆寫設定檔；0 為自動選擇 */
    pub port: Option<u16>,
    pub demo: bool,
}

#[async_trait]
pub trait Backend: Send + Sync {
    async fn start(&self, o: StartOptions) -> anyhow::Result<Box<dyn Running>>;
}
#[async_trait]
pub trait Running: Send + Sync {
    /// 介面的來源，例如 `http://127.0.0.1:7800`。使用者在設定改埠號後會變。
    fn origin(&self) -> Option<Url>;
    /// 正在匯入、同步或演唱。
    async fn busy(&self) -> bool {
        false
    }
    async fn shutdown(self: Box<Self>);
}
#[cfg_attr(not(feature = "embedded"), allow(dead_code))]
pub fn local(port: u16) -> Option<Url> {
    Url::parse(&format!("http://127.0.0.1:{port}/")).ok()
}

/// `KARAOKE_DESKTOP_URL`（只接受本機位址）用於前端開發，否則用內嵌伺服器。
pub fn select() -> anyhow::Result<Box<dyn Backend>> {
    if let Some(u) = std::env::var("KARAOKE_DESKTOP_URL").ok().filter(|u| !u.is_empty()) {
        return Ok(Box::new(External(external(&u)?)));
    }
    #[cfg(feature = "embedded")]
    {
        Ok(Box::new(Embedded))
    }
    #[cfg(not(feature = "embedded"))]
    {
        anyhow::bail!("this build has no server; set KARAOKE_DESKTOP_URL")
    }
}
fn external(u: &str) -> anyhow::Result<Url> {
    let u = Url::parse(u)?;
    anyhow::ensure!(
        u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost")),
        "KARAOKE_DESKTOP_URL must be http://127.0.0.1:<port> or http://localhost:<port>"
    );
    Ok(u)
}

struct External(Url);
#[async_trait]
impl Backend for External {
    async fn start(&self, _: StartOptions) -> anyhow::Result<Box<dyn Running>> {
        let addr =
            SocketAddr::from((Ipv4Addr::LOCALHOST, self.0.port_or_known_default().unwrap_or(80)));
        for _ in 0..60 {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
                return Ok(Box::new(Attached(self.0.clone())));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        anyhow::bail!("nothing is listening at {}", self.0)
    }
}
struct Attached(Url);
#[async_trait]
impl Running for Attached {
    fn origin(&self) -> Option<Url> {
        Some(self.0.clone())
    }
    async fn shutdown(self: Box<Self>) {}
}

#[cfg(feature = "embedded")]
struct Embedded;
#[cfg(feature = "embedded")]
#[async_trait]
impl Backend for Embedded {
    async fn start(&self, o: StartOptions) -> anyhow::Result<Box<dyn Running>> {
        let mut c = kara_server::ServerConfig::new(&o.data);
        if let Some(m) = std::env::var_os("KARAOKE_MODELS").filter(|m| !m.is_empty()) {
            c.models_dir = m.into();
        }
        c.port = o.port;
        c.embedded = true;
        c.demo = o.demo.then(Default::default);
        Ok(Box::new(InProcess(kara_server::run(c).await?)))
    }
}
#[cfg(feature = "embedded")]
struct InProcess(kara_server::ServerHandle);
#[cfg(feature = "embedded")]
#[async_trait]
impl Running for InProcess {
    fn origin(&self) -> Option<Url> {
        self.0.addr().and_then(|a| local(a.port()))
    }
    async fn busy(&self) -> bool {
        use kara_core::{JobState, SyncState};
        let s = self.0.state();
        if s.rooms.all().iter().any(|r| r.lock().room.transport.playing) {
            return true;
        }
        if s.remote.sync_state().is_some_and(|c| c.state == SyncState::Running) {
            return true;
        }
        // 連不上運算主機時可能等上好幾天，不為它保持清醒。
        s.services.imports.jobs().await.iter().any(|j| {
            matches!(
                j.state,
                JobState::Queued
                    | JobState::Running
                    | JobState::WaitingForGpu
                    | JobState::DownloadingModel
            )
        })
    }
    async fn shutdown(self: Box<Self>) {
        self.0.shutdown().await;
    }
}

/// 設定的埠號被其他程式占用時回 0，讓系統挑一個。
pub fn usable_port(want: u16) -> u16 {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, want));
    // Windows 允許在別人占用 0.0.0.0 時綁定 127.0.0.1，所以還要確認沒有人回應。
    let taken = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
        || TcpListener::bind(addr).is_err();
    if taken { 0 } else { want }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoids_ports_in_use() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let p = l.local_addr().unwrap().port();
        assert_eq!(usable_port(p), 0);
        drop(l);
        assert_eq!(usable_port(p), p);
    }
    #[test]
    fn external_must_be_local() {
        assert!(external("http://127.0.0.1:5173").is_ok());
        for bad in
            ["http://example.com", "https://127.0.0.1", "file:///x", "http://127.0.0.1.example.com"]
        {
            assert!(external(bad).is_err(), "{bad}");
        }
    }
}
