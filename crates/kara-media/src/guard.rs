//! A small HTTP proxy on this computer that only lets connections to the public internet through.
//!
//! An address that was checked can still redirect elsewhere, and a name can resolve differently the
//! second time. Programs that follow links on their own (yt-dlp) go through here, so every
//! connection is checked, and it is made to the very address that was checked.

use crate::error::{MediaError, Result};
use crate::net::{public_addrs, split_proxy};
use kara_core::ErrorCode;
use reqwest::Url;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, JoinSet};

/// Appears in the answer to a refused request, so that it can be told apart from what a site says.
pub(crate) const REFUSED: &str = "Kara-Private-Address";
const MAX_HEAD: usize = 64 << 10;
const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Guard {
    addr: SocketAddr,
    task: AbortHandle,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Rules {
    /// The user's own proxy: host, port and login.
    upstream: Option<(String, u16, Option<String>)>,
    /// Addresses that tests may reach although they are local.
    also: Vec<SocketAddr>,
}

impl Guard {
    pub async fn start(upstream: Option<&str>) -> Result<Self> {
        Self::with(upstream, vec![]).await
    }

    pub(crate) async fn with(upstream: Option<&str>, also: Vec<SocketAddr>) -> Result<Self> {
        let rules = Arc::new(Rules { upstream: upstream.map(split_proxy).transpose()?, also });
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            // Ends all connections together with the task.
            let mut open = JoinSet::new();
            loop {
                tokio::select! {
                    c = listener.accept() => match c {
                        Ok((c, _)) => { let r = rules.clone(); open.spawn(async move { if let Err(e) = serve(c, &r).await { tracing::debug!("guarded connection: {e}") } }); }
                        Err(e) => { tracing::debug!("guard: {e}"); tokio::time::sleep(Duration::from_millis(50)).await }
                    },
                    Some(_) = open.join_next() => {}
                }
            }
        })
        .abort_handle();
        Ok(Self { addr, task })
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

/// Reads up to the empty line that ends a head. Returns the head and what came after it.
async fn read_head(c: &mut TcpStream) -> Result<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let read = async {
        loop {
            if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let rest = buf.split_off(end + 4);
                let head = String::from_utf8(buf)
                    .map_err(|_| MediaError::invalid("request is not text"))?;
                return Ok((head, rest));
            }
            if buf.len() > MAX_HEAD {
                return Err(MediaError::invalid("request is too long"));
            }
            if c.read_buf(&mut buf).await? == 0 {
                return Err(MediaError::new(ErrorCode::Offline, "connection closed"));
            }
        }
    };
    tokio::time::timeout(PATIENCE, read)
        .await
        .map_err(|_| MediaError::new(ErrorCode::Offline, "no request"))?
}

async fn dial(to: impl tokio::net::ToSocketAddrs) -> Result<TcpStream> {
    let failed = |e: String| MediaError::new(ErrorCode::Offline, format!("connection failed: {e}"));
    let c = tokio::time::timeout(PATIENCE, TcpStream::connect(to))
        .await
        .map_err(|_| failed("timed out".into()))?
        .map_err(|e| failed(e.to_string()))?;
    let _ = c.set_nodelay(true);
    Ok(c)
}

async fn serve(mut c: TcpStream, rules: &Rules) -> Result<()> {
    let (head, rest) = read_head(&mut c).await?;
    match forward(&mut c, rules, &head, &rest).await {
        Ok(mut there) => {
            copy_bidirectional(&mut c, &mut there).await?;
            Ok(())
        }
        Err(e) => {
            let status = if e.code == ErrorCode::InvalidInput {
                format!("403 {REFUSED}")
            } else {
                "502 Connection-Failed".into()
            };
            c.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await?;
            let _ = c.shutdown().await;
            Err(e)
        }
    }
}

/// Opens the connection that a request asks for and passes the request on.
async fn forward(c: &mut TcpStream, rules: &Rules, head: &str, rest: &[u8]) -> Result<TcpStream> {
    let bad = || MediaError::invalid("malformed request");
    let (line, headers) = head.split_once("\r\n").ok_or_else(bad)?;
    let [method, target, version] = line.split(' ').collect::<Vec<_>>()[..] else {
        return Err(bad());
    };
    let tunnel = method == "CONNECT";
    let url = Url::parse(&if tunnel { format!("http://{target}") } else { target.to_owned() })
        .map_err(|_| bad())?;
    if url.scheme() != "http" {
        return Err(bad());
    }
    // The site is reached directly, or the user's proxy resolves the name.
    let direct = rules.upstream.is_none();
    let allowed = || {
        let ip: IpAddr = url.host_str()?.parse().ok()?;
        let a = SocketAddr::new(ip, url.port_or_known_default()?);
        rules.also.contains(&a).then_some(a)
    };
    let addrs = match allowed() {
        Some(a) => vec![a],
        None => public_addrs(&url, direct).await?,
    };
    let mut there = match &rules.upstream {
        None => dial(&addrs[..]).await?,
        Some((host, port, _)) => dial((host.as_str(), *port)).await?,
    };
    let login = rules
        .upstream
        .as_ref()
        .and_then(|u| u.2.as_ref())
        .map(|l| format!("Proxy-Authorization: {l}\r\n"))
        .unwrap_or_default();
    if tunnel {
        if !direct {
            there
                .write_all(
                    format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{login}\r\n")
                        .as_bytes(),
                )
                .await?;
            let (answer, early) = read_head(&mut there).await?;
            if answer.split(' ').nth(1) != Some("200") {
                return Err(MediaError::new(
                    ErrorCode::Offline,
                    "the proxy refused the connection",
                ));
            }
            c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await?;
            c.write_all(&early).await?;
        } else {
            c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await?;
        }
        there.write_all(rest).await?;
        return Ok(there);
    }
    // One request per connection, because the next one may be for another site.
    let own = format!("{}{}", url.path(), url.query().map(|q| format!("?{q}")).unwrap_or_default());
    let path = if direct { own.as_str() } else { target };
    let mut out = format!("{method} {path} {version}\r\n");
    for h in headers.split("\r\n").filter(|h| !h.is_empty()) {
        let name = h.split(':').next().unwrap_or_default();
        if !["connection", "proxy-connection", "proxy-authorization", "keep-alive"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
        {
            out += h;
            out += "\r\n";
        }
    }
    out += &login;
    out += "Connection: close\r\n\r\n";
    there.write_all(out.as_bytes()).await?;
    there.write_all(rest).await?;
    Ok(there)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    /// Answers every request with `head` and `body`, and counts them.
    async fn site(head: String, body: &'static str) -> (SocketAddr, Arc<AtomicU32>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (addr, hits) = (l.local_addr().unwrap(), Arc::new(AtomicU32::new(0)));
        let n = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                n.fetch_add(1, Relaxed);
                let Ok((_, _)) = read_head(&mut c).await else { continue };
                let _ = c.write_all(format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                let _ = c.shutdown().await;
            }
        });
        (addr, hits)
    }

    #[tokio::test]
    async fn redirects_to_the_local_network_are_refused() {
        let (secret, hits) = site("200 OK".into(), "secret").await;
        let (good, _) = site("200 OK".into(), "hello").await;
        let (open, seen) = site(format!("302 Found\r\nLocation: http://{secret}/admin"), "").await;
        let g = Guard::with(None, vec![open, good]).await.unwrap();
        let c = crate::net::client(Some(&g.url())).unwrap();
        assert_eq!(
            c.get(format!("http://{good}/a?b=c")).send().await.unwrap().text().await.unwrap(),
            "hello"
        );
        let r = c.get(format!("http://{open}/")).send().await.unwrap();
        assert_eq!((r.status().as_u16(), seen.load(Relaxed), hits.load(Relaxed)), (403, 1, 0));
        // Tunnels, names and other spellings of the same address.
        for host in [
            secret.to_string(),
            format!("localhost:{}", secret.port()),
            format!("127.1:{}", secret.port()),
            format!("[::ffff:127.0.0.1]:{}", secret.port()),
            "192.168.1.1:443".into(),
            "169.254.169.254:80".into(),
            "router.lan:80".into(),
        ] {
            let mut s = TcpStream::connect(g.addr).await.unwrap();
            s.write_all(format!("CONNECT {host} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let (head, _) = read_head(&mut s).await.unwrap();
            assert!(head.starts_with(&format!("HTTP/1.1 403 {REFUSED}")), "{host}: {head}");
        }
        assert_eq!(hits.load(Relaxed), 0);
        // An allowed tunnel carries data in both directions.
        let mut s = TcpStream::connect(g.addr).await.unwrap();
        s.write_all(format!("CONNECT {good} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
        assert!(read_head(&mut s).await.unwrap().0.contains(" 200 "));
        s.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).await.unwrap();
        assert!(all.ends_with("hello"));
        // It ends with its owner.
        let at = g.addr;
        drop(g);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(TcpStream::connect(at).await.is_err());
    }

    #[tokio::test]
    async fn the_users_proxy_is_used_and_checked_as_far_as_possible() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up = l.local_addr().unwrap();
        let seen = tokio::spawn(async move {
            let mut heads = vec![];
            for answer in
                ["HTTP/1.1 200 OK\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"]
            {
                let (mut c, _) = l.accept().await.unwrap();
                heads.push(read_head(&mut c).await.unwrap().0);
                c.write_all(answer.as_bytes()).await.unwrap();
            }
            heads
        });
        let g = Guard::start(Some(&format!("http://me:p%40ss@{up}"))).await.unwrap();
        let ask = async |text: &str| {
            let mut s = TcpStream::connect(g.addr).await.unwrap();
            s.write_all(text.as_bytes()).await.unwrap();
            read_head(&mut s).await.unwrap().0
        };
        assert!(ask("CONNECT 10.0.0.1:443 HTTP/1.1\r\n\r\n").await.contains("403"));
        assert!(ask("CONNECT example.com:443 HTTP/1.1\r\n\r\n").await.contains(" 200 "));
        assert!(ask("GET http://example.com/a HTTP/1.1\r\nHost: example.com\r\nProxy-Authorization: Basic x\r\n\r\n").await.contains(" 200 "));
        let heads = seen.await.unwrap();
        let login = "Proxy-Authorization: Basic bWU6cEBzcw==\r\n";
        assert!(heads[0].starts_with("CONNECT example.com:443 ") && heads[0].contains(login));
        assert!(
            heads[1].starts_with("GET http://example.com/a ")
                && heads[1].contains(login)
                && !heads[1].contains("Basic x")
        );
        assert!(Guard::start(Some("socks5://127.0.0.1:1")).await.is_err());
    }
}
