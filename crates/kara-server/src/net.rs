//! Listening ports, LAN addresses and mDNS. Settings changes do not require restarting the program.
pub mod lan;
use crate::{
    config::ServerConfig,
    security::Secure,
    state::{App, AppState},
    tls,
    tunnel::Through,
};
use axum::{Extension, Router};
use axum_server::{Handle, tls_rustls::RustlsConfig};
use kara_core::*;
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    sync::{Mutex, RwLock},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

struct Active {
    secure: bool,
    addr: SocketAddr,
    handle: Handle<SocketAddr>,
}
#[derive(Default)]
struct Info {
    addresses: Vec<IpAddr>,
    tailscale: Option<String>,
    https_error: Option<String>,
}
pub struct Net {
    port: Option<u16>,
    https_port: Option<u16>,
    bind: Option<IpAddr>,
    mdns_enabled: bool,
    host: Option<String>,
    info: RwLock<Info>,
    active: Mutex<Vec<Active>>,
    /// The ports used last time (HTTP, HTTPS). When set to 0 (any port), the same one is kept after
    /// settings change.
    kept: Mutex<[u16; 2]>,
    tls: Mutex<Option<RustlsConfig>>,
    mdns: Mutex<Option<(mdns_sd::ServiceDaemon, String)>>,
    apply_lock: tokio::sync::Mutex<()>,
    router: RwLock<Option<Router>>,
}

impl Net {
    pub fn new(cfg: &ServerConfig) -> Self {
        let host = ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .find_map(|k| std::env::var(k).ok())
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| {
                !h.is_empty()
                    && h.len() < 64
                    && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        Self {
            port: cfg.port,
            https_port: cfg.https_port,
            bind: cfg.bind,
            mdns_enabled: cfg.mdns,
            host,
            info: RwLock::new(Info { addresses: lan::addresses(), ..Default::default() }),
            active: Mutex::default(),
            kept: Mutex::default(),
            tls: Mutex::default(),
            mdns: Mutex::default(),
            apply_lock: Default::default(),
            router: RwLock::default(),
        }
    }
    pub fn set_router(&self, r: Option<Router>) {
        *self.router.write().unwrap_or_else(|e| e.into_inner()) = r;
    }
    fn info(&self) -> std::sync::RwLockReadGuard<'_, Info> {
        self.info.read().unwrap_or_else(|e| e.into_inner())
    }
    pub fn addresses(&self) -> Vec<IpAddr> {
        self.info().addresses.clone()
    }
    pub fn is_own(&self, ip: IpAddr) -> bool {
        self.info().addresses.contains(&ip)
    }
    pub fn names(&self) -> Vec<String> {
        self.host.iter().flat_map(|h| [h.clone(), format!("{h}.local")]).collect()
    }
    pub fn is_own_name(&self, h: &str) -> bool {
        self.names().iter().any(|n| n == h) || self.info().tailscale.as_deref() == Some(h)
    }
    pub fn set_tailscale(&self, n: Option<String>) {
        self.info.write().unwrap_or_else(|e| e.into_inner()).tailscale = n;
    }
    pub fn https_error(&self) -> Option<String> {
        self.info().https_error.clone()
    }
    fn lan(&self, n: &NetworkSettings) -> bool {
        self.bind.map_or(n.lan, |b| !b.is_loopback())
    }
    pub fn address(&self, secure: bool) -> Option<SocketAddr> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|a| a.secure == secure)
            .map(|a| a.addr)
    }

    /// The URL this computer itself uses to open the app.
    pub fn local_url(&self) -> Option<String> {
        self.address(false).map(|a| format!("http://localhost:{}", a.port()))
    }
    /// The URLs for phones to open, as (http, https); the first is the best one to put in a QR
    /// code.
    pub fn urls(&self, n: &NetworkSettings) -> (Vec<String>, Vec<String>) {
        let (mut plain, mut secure) = (vec![], vec![]);
        if let Some(u) = &n.public_url {
            let u = u.trim_end_matches('/').to_string();
            if u.starts_with("https") { secure.push(u) } else { plain.push(u) }
        }
        let mut hosts: Vec<String> = vec![];
        if self.lan(n) {
            hosts.extend(self.addresses().iter().filter(|i| i.is_ipv4()).map(|i| i.to_string()));
            if self.mdns.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                hosts.push("karaoke.local".into());
            }
        } else {
            hosts.push("localhost".into());
        }
        if let Some(a) = self.address(false) {
            plain.extend(hosts.iter().map(|h| format!("http://{h}:{}", a.port())));
        }
        if let Some(a) = self.address(true) {
            if let Some(t) = &self.info().tailscale {
                secure.push(format!("https://{t}:{}", a.port()));
            }
            if n.https != HttpsMode::Tailscale {
                secure.extend(hosts.iter().map(|h| format!("https://{h}:{}", a.port())));
            }
        }
        (plain, secure)
    }
    fn wanted(&self, n: &NetworkSettings) -> (Vec<IpAddr>, u16, Option<u16>) {
        let ips = match self.bind {
            Some(b) => vec![b],
            None if n.lan => vec![Ipv4Addr::UNSPECIFIED.into(), Ipv6Addr::LOCALHOST.into()],
            None => vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()],
        };
        (
            ips,
            self.port.unwrap_or(n.port),
            (n.https != HttpsMode::Off).then(|| self.https_port.unwrap_or(n.https_port)),
        )
    }
    /// Confirm the new ports are available before saving the settings.
    pub fn reserve(&self, old: &NetworkSettings, new: &NetworkSettings) -> Result<(), ApiError> {
        let ((_, op, os), (ips, np, ns)) = (self.wanted(old), self.wanted(new));
        for (o, n) in [(Some(op), Some(np)), (os, ns)] {
            let Some(p) = n.filter(|p| *p != 0 && n != o && Some(*p) != Some(op) && Some(*p) != os)
            else {
                continue;
            };
            if let Err(e) = TcpListener::bind(SocketAddr::new(ips[0], p)) {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    format!("port {p} is not available: {}", e.kind()),
                ));
            }
        }
        Ok(())
    }
}

async fn bind(ip: IpAddr, port: u16) -> std::io::Result<TcpListener> {
    let mut last = None;
    // A listener that has just closed may take a moment to release its port.
    for _ in 0..20 {
        match TcpListener::bind(SocketAddr::new(ip, port)) {
            Ok(l) => {
                l.set_nonblocking(true)?;
                return Ok(l);
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::AddrInUse
                    || e.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                last = Some(e)
            }
            Err(e) => return Err(e),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AddrInUse.into()))
}

/// Reopen after settings change. If another program has just taken the port, keep trying; otherwise
/// the program would have to be restarted to be reachable.
pub async fn reapply(app: &AppState) {
    while !apply(app).await {
        tokio::select! { _ = app.shutdown.cancelled() => return, _ = tokio::time::sleep(Duration::from_secs(1)) => {} }
    }
}
/// Open and close listening ports according to the current settings. Returns whether HTTP opened.
pub async fn apply(app: &AppState) -> bool {
    let _guard = app.net.apply_lock.lock().await;
    if app.shutdown.is_cancelled() {
        return false;
    }
    let n = app.settings().network.clone();
    let (ips, http, https) = app.net.wanted(&n);
    let kept = *app.net.kept.lock().unwrap_or_else(|e| e.into_inner());
    let (http, https) =
        (if http == 0 { kept[0] } else { http }, https.map(|p| if p == 0 { kept[1] } else { p }));
    let old: Vec<Active> =
        std::mem::take(&mut *app.net.active.lock().unwrap_or_else(|e| e.into_inner()));
    for a in &old {
        a.handle.graceful_shutdown(Some(Duration::from_secs(3)));
    }
    if !old.is_empty() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut ok = false;
    let mut port = http;
    for (i, ip) in ips.iter().enumerate() {
        match bind(*ip, port).await {
            Ok(l) => {
                if let Some(a) = serve(app, l, None) {
                    port = a.port();
                    ok = true;
                    tracing::info!("http://{a}");
                }
            }
            Err(e) if i == 0 => tracing::error!("cannot use {ip}:{port}: {e}"),
            Err(_) => {}
        }
        if !ok {
            break;
        }
    }
    let mut error = None;
    if let Some(p) = https.filter(|_| ok) {
        match tls::load(app).await {
            Ok(cfg) => {
                *app.net.tls.lock().unwrap_or_else(|e| e.into_inner()) = Some(cfg.clone());
                match bind(ips[0], p).await {
                    Ok(l) => {
                        if let Some(a) = serve(app, l, Some(cfg)) {
                            tracing::info!("https://{a}");
                        }
                    }
                    Err(e) => error = Some(format!("port {p}: {e}")),
                }
            }
            Err(e) => error = Some(format!("{e:#}")),
        }
        if let Some(e) = &error {
            tracing::error!("HTTPS is off: {e}");
        }
    }
    app.net.info.write().unwrap_or_else(|e| e.into_inner()).https_error = error;
    advertise(app);
    ok
}
fn serve(app: &AppState, l: TcpListener, tls: Option<RustlsConfig>) -> Option<SocketAddr> {
    let addr = l.local_addr().ok()?;
    let handle = Handle::new();
    let make = app
        .net
        .router
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()?
        .layer(Extension(Secure(tls.is_some())))
        .into_make_service_with_connect_info::<SocketAddr>();
    app.net.kept.lock().unwrap_or_else(|e| e.into_inner())[usize::from(tls.is_some())] =
        addr.port();
    app.net.active.lock().unwrap_or_else(|e| e.into_inner()).push(Active {
        secure: tls.is_some(),
        addr,
        handle: handle.clone(),
    });
    let stop = app.shutdown.clone();
    app.spawn(async move {
        // The port may be changing while shutting down; a listener opened a moment late must end
        // too.
        let h = handle.clone();
        let _end = tokio_util::task::AbortOnDropHandle::new(tokio::spawn(async move {
            stop.cancelled().await;
            h.graceful_shutdown(Some(Duration::from_secs(5)));
        }));
        let r = match tls {
            None => match axum_server::from_tcp(l) {
                Ok(s) => s.handle(handle).serve(make).await,
                Err(e) => Err(e),
            },
            Some(c) => match axum_server::from_tcp_rustls(l, c) {
                Ok(s) => s.handle(handle).serve(make).await,
                Err(e) => Err(e),
            },
        };
        if let Err(e) = r {
            tracing::error!("listener {addr}: {e}");
        }
    });
    Some(addr)
}
/// A listener only for invite links: it cannot be reached from outside, only the tunnel program on
/// this computer connects to it, and everyone coming through it is treated as an outsider.
pub fn serve_tunnel(
    app: &AppState,
    through: Through,
    stop: &CancellationToken,
) -> Result<u16, String> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|l| {
            l.set_nonblocking(true)?;
            Ok(l)
        })
        .map_err(|e| e.to_string())?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    let make = app
        .net
        .router
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or("shutting down")?
        .layer(Extension(Secure(true)))
        .layer(Extension(through))
        .into_make_service_with_connect_info::<SocketAddr>();
    let (handle, stop) = (Handle::new(), stop.clone());
    let server = axum_server::from_tcp(l).map_err(|e| e.to_string())?.handle(handle.clone());
    // Closing the link is meant to make outsiders leave, so do not wait for them to disconnect on
    // their own.
    app.spawn(async move {
        stop.cancelled().await;
        handle.graceful_shutdown(Some(Duration::from_secs(1)));
    });
    app.spawn(async move {
        if let Err(e) = server.serve(make).await {
            tracing::error!("invite link listener: {e}");
        }
    });
    Ok(port)
}
pub fn stop(app: &App) {
    for a in app.net.active.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        a.handle.graceful_shutdown(Some(Duration::from_secs(5)));
    }
    if let Some((d, name)) = app.net.mdns.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = d.unregister(&name);
        let _ = d.shutdown();
    }
}

/// Advertise karaoke.local over mDNS. Only done when the local network is open.
fn advertise(app: &App) {
    let mut slot = app.net.mdns.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((d, name)) = slot.take() {
        let _ = d.unregister(&name);
        let _ = d.shutdown();
    }
    let n = app.settings().network.clone();
    if !app.net.mdns_enabled || !app.net.lan(&n) {
        return;
    }
    let Some(addr) = app.net.address(false) else { return };
    let ips: Vec<IpAddr> = app.net.addresses().into_iter().filter(|i| i.is_ipv4()).collect();
    let r = (|| -> Result<_, mdns_sd::Error> {
        let d = mdns_sd::ServiceDaemon::new()?;
        let name = app.net.host.clone().unwrap_or_else(|| PRODUCT_SLUG.into());
        let s = mdns_sd::ServiceInfo::new(
            "_http._tcp.local.",
            &format!("{PRODUCT_NAME} ({name})"),
            "karaoke.local.",
            &ips[..],
            addr.port(),
            &[("path", "/"), ("product", PRODUCT_SLUG)][..],
        )?;
        let full = s.get_fullname().to_string();
        d.register(s)?;
        Ok((d, full))
    })();
    match r {
        Ok(x) => *slot = Some(x),
        Err(e) => tracing::warn!("mDNS is off: {e}"),
    }
}

/// Update the addresses, certificate and mDNS when the network changes (such as joining another
/// Wi-Fi); also renews the certificate before it expires.
pub async fn watch(app: AppState) {
    let mut every = tokio::time::interval(Duration::from_secs(20));
    let mut renewed = std::time::Instant::now();
    loop {
        tokio::select! { _ = app.shutdown.cancelled() => return, _ = every.tick() => {} }
        let Ok(now) = tokio::task::spawn_blocking(lan::addresses).await else { continue };
        let set = |v: &[IpAddr]| v.iter().filter(|i| i.is_ipv4()).copied().collect::<HashSet<_>>();
        let moved = set(&now) != set(&app.net.addresses());
        app.net.info.write().unwrap_or_else(|e| e.into_inner()).addresses = now;
        if !moved && renewed.elapsed() < Duration::from_secs(20 * 86_400) {
            continue;
        }
        renewed = std::time::Instant::now();
        if moved {
            tracing::info!("the network address changed, updating the certificate and mDNS");
            advertise(&app);
        }
        let tls = app.net.tls.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(t) = tls {
            match tls::load(&app).await {
                Ok(new) => t.reload_from_config(new.get_inner()),
                Err(e) => tracing::error!("cannot update the certificate: {e:#}"),
            }
        }
    }
}
