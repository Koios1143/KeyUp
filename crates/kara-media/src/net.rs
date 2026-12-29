//! HTTP client, checked downloads, URL validation and per-host pacing.

use crate::error::{MediaError, Result};
use futures_util::StreamExt;
use kara_core::ErrorCode;
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub const USER_AGENT: &str = "karaoke/0.1";

pub fn client(proxy: Option<&str>) -> Result<Client> {
    let mut b = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .cookie_store(true);
    if let Some(p) = proxy.filter(|p| !p.is_empty()) {
        b = b
            .proxy(reqwest::Proxy::all(p).map_err(|e| MediaError::invalid(format!("proxy: {e}")))?);
    }
    b.build().map_err(MediaError::from)
}

/// Small text or JSON response with a size limit.
pub async fn get_bytes(req: reqwest::RequestBuilder, limit: usize) -> Result<Vec<u8>> {
    let res = req.send().await?.error_for_status()?;
    if res.content_length().is_some_and(|n| n > limit as u64) {
        return Err(MediaError::new(ErrorCode::SourceUnavailable, "response too large"));
    }
    let mut out = Vec::new();
    let mut body = res.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        if out.len() + chunk.len() > limit {
            return Err(MediaError::new(ErrorCode::SourceUnavailable, "response too large"));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Streams to `dest` and returns the SHA-256 in lowercase hex. The file is removed on failure.
pub async fn download(
    client: &Client,
    url: &str,
    dest: &Path,
    cancel: &CancellationToken,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<String> {
    let res = async {
        let res = client.get(url).send().await?.error_for_status()?;
        let total = res.content_length();
        let mut file = tokio::fs::File::create(dest).await?;
        let mut hash = Sha256::new();
        let mut done = 0u64;
        let mut body = res.bytes_stream();
        loop {
            let chunk = tokio::select! {
                c = body.next() => c,
                () = cancel.cancelled() => return Err(MediaError::cancelled()),
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk?;
            hash.update(&chunk);
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        file.flush().await?;
        file.sync_all().await?;
        if total.is_some_and(|t| t != done) {
            return Err(MediaError::new(ErrorCode::Offline, "download was cut short"));
        }
        Ok(hex(&hash.finalize()))
    }
    .await;
    if res.is_err() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    res
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    hex(&Sha256::digest(data))
}

/// Parses a web address and rejects anything that is not plain http(s) or that carries credentials.
pub fn parse_web_url(raw: &str) -> Result<Url> {
    let raw = raw.trim();
    if raw.len() > 4096 || raw.chars().any(|c| c.is_control()) {
        return Err(MediaError::invalid("malformed URL"));
    }
    // People paste "youtu.be/xyz" without a scheme.
    let first = raw.split(['/', '?', '#']).next().unwrap_or_default();
    let bare = !raw.contains("://")
        && first.contains('.')
        && !first.starts_with(['-', '.'])
        && !first.contains([':', '\\', ' ']);
    let url = if bare { Url::parse(&format!("https://{raw}")) } else { Url::parse(raw) }
        .map_err(|e| MediaError::invalid(format!("malformed URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(MediaError::invalid("only http and https URLs are supported"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(MediaError::invalid("URLs with credentials are not supported"));
    }
    Ok(url)
}

/// `host` equals `domain` or is a subdomain of it.
pub fn host_is(url: &Url, domain: &str) -> bool {
    url.host_str().is_some_and(|h| {
        let h = h.trim_end_matches('.');
        h == domain || h.strip_suffix(domain).is_some_and(|p| p.ends_with('.'))
    })
}

fn v4_is_public(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || o[0] >= 240
        || (o[0] == 100 && (64..128).contains(&o[1]))
        // 198.18.0.0/15 is left out on purpose: local proxies such as Clash use it as "fake IP"
        // answers.
        || (o[0] == 192 && o[1] == 0 && o[2] == 0))
}

fn v6_is_public(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4() {
        return v4_is_public(v4);
    }
    let s = ip.segments();
    if s[0] == 0x64 && s[1] == 0xff9b {
        return v4_is_public(Ipv4Addr::from(((s[6] as u32) << 16) | s[7] as u32));
    }
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80)
}

pub fn ip_is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v4_is_public(v),
        IpAddr::V6(v) => v6_is_public(v),
    }
}

/// Guests may import links, so a link must not reach machines on the local network.
/// `resolve` is off when a proxy does the name lookup.
pub async fn ensure_public(url: &Url, resolve: bool) -> Result<()> {
    public_addrs(url, resolve).await.map(drop)
}

/// The addresses behind a URL, all of them on the public internet. Empty if `resolve` is off and
/// the host is a name.
pub(crate) async fn public_addrs(url: &Url, resolve: bool) -> Result<Vec<SocketAddr>> {
    let blocked = || MediaError::invalid("address is not on the public internet");
    match url.host() {
        Some(reqwest_host) => {
            let host = reqwest_host.to_string();
            let bare = host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim_end_matches('.')
                .to_ascii_lowercase();
            if let Ok(ip) = bare.parse::<IpAddr>() {
                return if ip_is_public(ip) {
                    Ok(vec![SocketAddr::new(ip, url.port_or_known_default().unwrap_or(443))])
                } else {
                    Err(blocked())
                };
            }
            if bare == "localhost"
                || !bare.contains('.')
                || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|s| bare.ends_with(s))
            {
                return Err(blocked());
            }
            if resolve {
                let port = url.port_or_known_default().unwrap_or(443);
                let addrs: Vec<_> = tokio::net::lookup_host((bare.as_str(), port))
                    .await
                    .map_err(|e| MediaError::new(ErrorCode::Offline, format!("name lookup: {e}")))?
                    .collect();
                if addrs.is_empty() || addrs.iter().any(|a| !ip_is_public(a.ip())) {
                    return Err(blocked());
                }
                return Ok(addrs);
            }
            Ok(vec![])
        }
        None => Err(blocked()),
    }
}

/// Host, port and login header of an `http://` proxy.
pub(crate) fn split_proxy(proxy: &str) -> Result<(String, u16, Option<String>)> {
    use base64::Engine;
    let bad = || MediaError::invalid("other sites can only be used with an http:// proxy");
    let url = Url::parse(&if proxy.contains("://") {
        proxy.to_owned()
    } else {
        format!("http://{proxy}")
    })
    .map_err(|_| bad())?;
    if url.scheme() != "http" {
        return Err(bad());
    }
    let host =
        url.host_str().ok_or_else(bad)?.trim_start_matches('[').trim_end_matches(']').to_owned();
    let login = (!url.username().is_empty()).then(|| {
        let l = [
            percent_decode(url.username()),
            b":".to_vec(),
            percent_decode(url.password().unwrap_or_default()),
        ]
        .concat();
        format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(l))
    });
    Ok((host, url.port_or_known_default().unwrap_or(80), login))
}

pub(crate) fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    out
}

/// Paces requests: few at a time per host, quick retries for network trouble,
/// and a growing pause after the host says "too many requests".
#[derive(Clone)]
pub struct HostGate {
    hosts: Arc<Mutex<HashMap<String, Arc<HostState>>>>,
    base_delay: Duration,
    cooldown: Duration,
}

struct HostState {
    slots: Semaphore,
    limited: Mutex<(u32, Option<Instant>)>,
}

impl Default for HostGate {
    fn default() -> Self {
        Self::with_delays(Duration::from_secs(1), Duration::from_secs(30))
    }
}

impl HostGate {
    const PER_HOST: usize = 3;
    const ATTEMPTS: u32 = 3;
    const MAX_COOLDOWN: Duration = Duration::from_secs(15 * 60);

    pub fn with_delays(base_delay: Duration, cooldown: Duration) -> Self {
        Self { hosts: Arc::default(), base_delay, cooldown }
    }

    fn host(&self, name: &str) -> Arc<HostState> {
        let mut map = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 256 {
            map.retain(|_, h| {
                Arc::strong_count(h) > 1
                    || h.limited.lock().is_ok_and(|l| l.1.is_some_and(|t| t > Instant::now()))
            });
        }
        map.entry(name.to_owned())
            .or_insert_with(|| {
                Arc::new(HostState {
                    slots: Semaphore::new(Self::PER_HOST),
                    limited: Mutex::new((0, None)),
                })
            })
            .clone()
    }

    pub async fn run<T, F: Future<Output = Result<T>> + Send>(
        &self,
        host: &str,
        mut op: impl FnMut(u32) -> F + Send,
    ) -> Result<T> {
        let state = self.host(host);
        let _slot =
            state.slots.acquire().await.map_err(|_| MediaError::internal("host gate closed"))?;
        let mut attempt = 0;
        loop {
            let until = state.limited.lock().unwrap_or_else(|e| e.into_inner()).1;
            if let Some(left) = until
                .and_then(|t| t.checked_duration_since(Instant::now()))
                .filter(|d| !d.is_zero())
            {
                return Err(MediaError::new(
                    ErrorCode::RateLimited,
                    format!("{host} asked us to slow down; next try in {} s", left.as_secs() + 1),
                ));
            }
            match op(attempt).await {
                Ok(v) => {
                    *state.limited.lock().unwrap_or_else(|e| e.into_inner()) = (0, None);
                    return Ok(v);
                }
                Err(e) if e.code == ErrorCode::RateLimited => {
                    let mut l = state.limited.lock().unwrap_or_else(|e| e.into_inner());
                    let pause = (self.cooldown * 2u32.pow(l.0.min(8))).min(Self::MAX_COOLDOWN);
                    *l = (l.0 + 1, Some(Instant::now() + pause));
                    return Err(e);
                }
                Err(e)
                    if matches!(e.code, ErrorCode::Offline | ErrorCode::SourceUnavailable)
                        && attempt + 1 < Self::ATTEMPTS =>
                {
                    let jitter = u32::from(uuid::Uuid::now_v7().as_bytes()[15]);
                    let delay =
                        self.base_delay * 3u32.pow(attempt) + self.base_delay * jitter / 1024;
                    tracing::debug!(host, attempt, "retrying in {delay:?}: {e}");
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert_eq!(parse_web_url("youtu.be/abc").unwrap().as_str(), "https://youtu.be/abc");
        for bad in [
            "--exec=calc",
            "file:///etc/passwd",
            "ftp://example.com/a",
            "javascript:alert(1)",
            "https://u:p@example.com/",
            "ytsearch:hello",
            "",
            "https://a\n.com",
            "C:\\Windows\\win.ini",
            "/etc/passwd",
            "../x.mp4",
            "song.mp3 name",
        ] {
            assert!(parse_web_url(bad).is_err(), "{bad}");
        }
        let u = parse_web_url("https://evil-youtube.com/watch").unwrap();
        assert!(!host_is(&u, "youtube.com"));
        assert!(host_is(&parse_web_url("https://m.youtube.com/").unwrap(), "youtube.com"));
        assert!(!host_is(&parse_web_url("https://youtube.com.evil.net/").unwrap(), "youtube.com"));
    }

    #[tokio::test]
    async fn private_addresses_are_rejected() {
        for bad in [
            "http://127.0.0.1/",
            "http://192.168.1.1/x",
            "http://10.0.0.1",
            "http://169.254.169.254/latest",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/",
            "http://localhost:7800/",
            "http://nas/",
            "http://nas.local/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://100.64.0.1/",
        ] {
            assert!(ensure_public(&Url::parse(bad).unwrap(), false).await.is_err(), "{bad}");
        }
        assert!(ensure_public(&Url::parse("https://1.1.1.1/").unwrap(), true).await.is_ok());
        assert!(ensure_public(&Url::parse("https://example.com/").unwrap(), false).await.is_ok());
    }

    #[tokio::test]
    async fn gate_retries_then_backs_off() {
        let gate = HostGate::with_delays(Duration::from_millis(1), Duration::from_secs(60));
        let mut n = 0;
        let r = gate
            .run("a", |_| {
                n += 1;
                std::future::ready(if n < 3 {
                    Err(MediaError::new(ErrorCode::Offline, "x"))
                } else {
                    Ok(n)
                })
            })
            .await;
        assert_eq!(r.unwrap(), 3);

        let mut calls = 0;
        let r: Result<()> = gate
            .run("a", |_| {
                calls += 1;
                std::future::ready(Err(MediaError::new(ErrorCode::RateLimited, "429")))
            })
            .await;
        assert_eq!((r.unwrap_err().code, calls), (ErrorCode::RateLimited, 1));
        // The second request is refused locally, without touching the host.
        let r: Result<()> = gate.run("a", |_| async { panic!("must not run") }).await;
        assert_eq!(r.unwrap_err().code, ErrorCode::RateLimited);
        assert!(gate.run("b", |_| async { Ok(()) }).await.is_ok());
    }
}
