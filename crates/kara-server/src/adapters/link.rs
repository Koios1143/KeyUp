//! Creates invitation links with cloudflared quick tunnels. No account is needed, and the URL is
//! different every time.
use crate::{
    services::{LinkEvent, LinkService, ModelService, SvcResult},
    tunnel::Pace,
};
use async_trait::async_trait;
use kara_core::*;
use kara_media::{Tool, Tools, ToolsOptions, process};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const DOMAIN: &str = ".trycloudflare.com";
const DNS: [&str; 2] = ["https://cloudflare-dns.com/dns-query", "https://dns.google/resolve"];

pub struct Cloudflared {
    models: Arc<dyn ModelService>,
    data: PathBuf,
    asked: std::sync::atomic::AtomicUsize,
}
impl Cloudflared {
    pub fn new(data: &Path, models: Arc<dyn ModelService>) -> Self {
        Self { models, data: data.into(), asked: Default::default() }
    }
    fn tools(&self) -> kara_media::Result<Tools> {
        match self.models.tool_box() {
            Some(t) => Ok(t),
            None => Tools::new(self.data.join("tools"), ToolsOptions::default()),
        }
    }
}
fn api(e: kara_media::MediaError) -> ApiError {
    ApiError::new(e.code, e.message)
}

/// Works out what happened from one log line.
fn read(line: &str) -> Option<LinkEvent> {
    if line.contains("Registered tunnel connection") {
        return Some(LinkEvent::Joined);
    }
    if let Some(u) =
        line.split_whitespace().find(|w| w.starts_with("https://") && w.ends_with(DOMAIN))
    {
        let name = &u["https://".len()..u.len() - DOMAIN.len()];
        // api.trycloudflare.com appears in error messages.
        if name != "api"
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Some(LinkEvent::Url(u.into()));
        }
    }
    // The line for a failed request has no time or level.
    let text = line
        .split_once(" ERR ")
        .map(|x| x.1)
        .or_else(|| {
            (line.starts_with("failed to") || line.contains("quick Tunnel:")).then_some(line)
        })?
        .trim();
    let has = |v: &[&str]| v.iter().any(|x| text.contains(x));
    let p = if has(&["429", "1015", "Too Many Requests", "unmarshal"]) {
        LinkProblem::Busy
    } else if has(&[
        "no such host",
        "lookup ",
        "network is unreachable",
        "unreachable network",
        "failed to request quick Tunnel",
    ]) {
        LinkProblem::NoInternet
    } else if has(&["edge", "with quic", "quic connection", "dial"]) {
        LinkProblem::Blocked
    } else {
        return None;
    };
    Some(LinkEvent::Trouble(p, text.chars().take(300).collect()))
}

#[async_trait]
impl LinkService for Cloudflared {
    async fn program(&self) -> Option<PathBuf> {
        self.tools()
            .ok()?
            .ready(Tool::Cloudflared, &CancellationToken::new())
            .await
            .ok()
            .map(|t| t.path)
    }
    fn tool(&self) -> PlanItem {
        PlanItem {
            approximate: false,
            ..super::downloads::tool(Tool::Cloudflared, ModelState::Missing, 0.0, None)
        }
    }
    async fn download(
        &self,
        progress: &(dyn Fn(f32) + Send + Sync),
        cancel: &CancellationToken,
    ) -> SvcResult<PathBuf> {
        let say = |p: kara_media::tools::ToolProgress| {
            if let Some(t) = p.total.filter(|t| *t > 1) {
                progress(p.done as f32 / t as f32)
            }
        };
        Ok(self
            .tools()
            .map_err(api)?
            .install(Tool::Cloudflared, None, &say, cancel)
            .await
            .map_err(api)?
            .path)
    }
    async fn run(
        &self,
        program: &Path,
        port: u16,
        cancel: &CancellationToken,
        say: &(dyn Fn(LinkEvent) + Send + Sync),
    ) -> SvcResult<()> {
        // The user may have their own tunnel. Both the config file and the home directory are
        // replaced with ours, and environment variables are not passed on, so the two are fully
        // separate.
        let home = self.data.join("link");
        let config = home.join("config.yml");
        tokio::fs::create_dir_all(&home)
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        tokio::fs::write(&config, "no-autoupdate: true\n")
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
        let mut c = process::command(program, false);
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.to_ascii_uppercase().starts_with("TUNNEL_")) {
                c.env_remove(k);
            }
        }
        c.env("HOME", &home).env("USERPROFILE", &home).current_dir(&home);
        c.arg("tunnel")
            .arg("--config")
            .arg(&config)
            .args(["--no-autoupdate", "--metrics", "127.0.0.1:0", "--url"])
            .arg(format!("http://127.0.0.1:{port}"));
        let last = std::sync::Mutex::new(String::new());
        process::run_service(c, cancel, |l| {
            tracing::debug!("cloudflared: {l}");
            if let Some(e) = read(l) {
                say(e);
            }
            // Unclassified reasons are kept too, so they can be looked up when the owner reports a
            // problem.
            if !l.contains(" INF ")
                && let Ok(mut x) = last.lock()
            {
                *x = l.chars().take(300).collect();
            }
        })
        .await
        .map_err(api)?;
        let last = last.into_inner().unwrap_or_default();
        if last.is_empty() { Ok(()) } else { Err(ApiError::new(ErrorCode::Internal, last)) }
    }
    async fn ask(&self, url: &str, nonce: &str, quick: bool) -> Result<String, LinkProblem> {
        let http = || {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .connect_timeout(Duration::from_secs(6))
                .redirect(reqwest::redirect::Policy::limited(3))
        };
        let mut c = http();
        if quick {
            let host = url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .ok_or(LinkProblem::NoName)?;
            // A new name takes a few seconds to take effect. Asking too early makes both DNS and
            // Cloudflare remember "does not exist" for about a minute, which in testing meant
            // waiting over half a minute longer. So the system DNS is not asked, and the connection
            // is made only after the name is confirmed to exist; the two providers are asked in
            // turn, so that when one has it wrong the other can still answer. The system is used
            // only when neither can be reached.
            if let Some(ips) = known(
                &http().build().map_err(why)?,
                DNS[self.asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % DNS.len()],
                &host,
            )
            .await
            {
                let ip = *ips.first().ok_or(LinkProblem::NotAnswering)?;
                c = c.resolve(&host, std::net::SocketAddr::new(ip, 443));
            }
        }
        let r = c
            .build()
            .map_err(why)?
            .get(format!("{}/api/v1/ping", url.trim_end_matches('/')))
            .query(&[("n", nonce)])
            .send()
            .await
            .map_err(why)?;
        let s = r.status().as_u16();
        // The name exists but the tunnel is not connected yet: Cloudflare returns 502 or 530.
        if s >= 500 {
            return Err(LinkProblem::NotAnswering);
        }
        if s == 429 {
            return Err(LinkProblem::Busy);
        }
        if !r.status().is_success() || r.content_length().is_some_and(|n| n > 4096) {
            return Err(LinkProblem::NotThisServer);
        }
        r.json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v["proof"].as_str().map(str::to_string))
            .ok_or(LinkProblem::NotThisServer)
    }
    fn pace(&self) -> Pace {
        Pace::default()
    }
}
/// None means it could not be asked; empty means the name does not exist yet.
async fn known(http: &reqwest::Client, dns: &str, host: &str) -> Option<Vec<std::net::IpAddr>> {
    let v: serde_json::Value = http
        .get(dns)
        .query(&[("name", host), ("type", "A")])
        .header("accept", "application/dns-json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    Some(
        v["Answer"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["data"].as_str()?.parse().ok())
            .collect(),
    )
}
fn why(e: reqwest::Error) -> LinkProblem {
    let mut all = String::new();
    let mut s: Option<&dyn std::error::Error> = Some(&e);
    while let Some(x) = s {
        all.push_str(&x.to_string().to_ascii_lowercase());
        all.push(' ');
        s = x.source();
    }
    if all.contains("certificate") {
        LinkProblem::BadCertificate
    } else if all.contains("dns error") || all.contains("lookup") {
        LinkProblem::NoName
    } else {
        LinkProblem::NotAnswering
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn say(l: &str) -> String {
        format!("{:?}", read(l))
    }
    #[test]
    fn the_log_tells_the_address_and_the_reason() {
        assert_eq!(
            say(
                "2026-12-27T13:48:49Z INF |  https://chelsea-skip-compaq-regard.trycloudflare.com                                      |"
            ),
            r#"Some(Url("https://chelsea-skip-compaq-regard.trycloudflare.com"))"#
        );
        assert_eq!(
            say(
                "2026-12-27T13:48:49Z INF Registered tunnel connection connIndex=0 event=0 location=hkg01 protocol=quic"
            ),
            "Some(Joined)"
        );
        assert_eq!(
            say("2026-12-27T13:48:45Z INF Requesting new quick Tunnel on trycloudflare.com..."),
            "None"
        );
        assert_eq!(
            say("2026-12-27T13:48:45Z INF please follow https://developers.cloudflare.com/x"),
            "None"
        );
        for (l, p) in [
            (
                "failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": dial tcp: lookup api.trycloudflare.com: no such host",
                "NoInternet",
            ),
            (
                "2026-12-27T13:48:45Z ERR Error unmarshaling QuickTunnel response: error code: 1015 status_code=\"429 Too Many Requests\"",
                "Busy",
            ),
            // A rate limit actually encountered: these two lines appear one after the other.
            (
                "2026-12-27T14:38:12Z ERR Error unmarshaling QuickTunnel response: error code: 1015",
                "Busy",
            ),
            (
                "failed to unmarshal quick Tunnel: invalid character 'e' looking for beginning of value",
                "Busy",
            ),
            (
                "2026-12-27T13:48:45Z ERR Failed to dial a quic connection error=\"failed to dial to edge with quic: timeout: no recent network activity\"",
                "Blocked",
            ),
        ] {
            assert!(say(l).starts_with(&format!("Some(Trouble({p}, ")), "{l}: {}", say(l));
        }
        // The address must match exactly; a similar beginning is not enough.
        assert_eq!(say("INF https://evil.example/.trycloudflare.com"), "None");
    }
}
