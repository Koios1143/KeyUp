//! HTTP client that calls the compute host.
use super::{PairRequest, Paired};
use crate::{security::is_private, services::SvcResult};
use kara_core::*;
use reqwest::{Client, Method, RequestBuilder, Response, header};
use serde::de::DeserializeOwned;
use std::{net::SocketAddr, path::Path, time::Duration};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

/// The progress stream sends a keep-alive message every 15 seconds; no data for longer than this is
/// treated as a disconnection.
const SILENCE: Duration = Duration::from_secs(45);

#[derive(Clone)]
pub struct Host {
    base: String,
    token: String,
    http: Client,
}
fn offline(m: impl std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::Offline, m.to_string())
}
fn network(e: reqwest::Error) -> ApiError {
    offline(e.without_url())
}
fn unreadable(e: std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("the file cannot be read: {e}"))
}
#[derive(serde::Deserialize)]
pub struct Upload {
    pub upload_id: String,
    offset: u64,
    done: bool,
}
/// May recover on its own later, so it is worth waiting a while and trying again.
pub fn temporary(e: &ApiError) -> bool {
    matches!(
        e.code,
        ErrorCode::Offline
            | ErrorCode::RateLimited
            | ErrorCode::FeatureDisabled
            | ErrorCode::WorkerUnavailable
    )
}

/// Keeps only the site itself: both `100.64.0.2:7800` and `https://home.example.ts.net` work.
pub fn origin(input: &str) -> SvcResult<String> {
    let bad = |m: &str| ApiError::new(ErrorCode::InvalidInput, m);
    let s = input.trim();
    let u = url::Url::parse(&if s.contains("://") { s.to_string() } else { format!("http://{s}") })
        .map_err(|_| bad("not a valid address"))?;
    if !matches!(u.scheme(), "http" | "https")
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(bad("not a valid address"));
    }
    Ok(u.origin().ascii_serialization())
}
impl Host {
    /// http can only connect to private networks or Tailscale, and the connection is pinned to the
    /// checked address without another DNS lookup.
    pub async fn open(url: &str, token: &str) -> SvcResult<Self> {
        let base = origin(url)?;
        let u = url::Url::parse(&base).map_err(offline)?;
        let mut b = Client::builder()
            .user_agent("karaoke/0.1")
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(SILENCE);
        if u.scheme() == "http" {
            let host = u.host_str().unwrap_or_default().trim_matches(['[', ']']).to_string();
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), u.port_or_known_default().unwrap_or(80)))
                    .await
                    .map_err(offline)?
                    .collect();
            if found.is_empty() {
                return Err(offline("address not found"));
            }
            if !found.iter().all(|a| is_private(a.ip())) {
                return Err(ApiError::new(
                    ErrorCode::InvalidInput,
                    "use https outside of a private network",
                ));
            }
            b = b.no_proxy().resolve_to_addrs(&host, &found);
        }
        Ok(Self {
            base,
            token: token.into(),
            http: b.build().map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?,
        })
    }
    pub fn of(h: &ComputeHost) -> impl Future<Output = SvcResult<Self>> {
        let (u, t) = (h.url.clone(), h.token.clone());
        async move { Self::open(&u, &t).await }
    }
    fn req(&self, m: Method, path: &str) -> RequestBuilder {
        let r = self.http.request(m, format!("{}/api/v1/compute{path}", self.base));
        if self.token.is_empty() { r } else { r.bearer_auth(&self.token) }
    }
    async fn send(r: RequestBuilder) -> SvcResult<Response> {
        let r = r.send().await.map_err(network)?;
        if r.status().is_success() || r.status().as_u16() == 416 {
            return Ok(r);
        }
        let status = r.status();
        let e = r.json::<ApiError>().await.unwrap_or_else(|_| {
            if status.is_server_error() {
                offline(status)
            } else {
                ApiError::new(ErrorCode::Internal, format!("unexpected answer {status}"))
            }
        });
        Err(e)
    }
    async fn json<T: DeserializeOwned>(r: RequestBuilder) -> SvcResult<T> {
        Self::send(r.timeout(Duration::from_secs(60))).await?.json().await.map_err(network)
    }

    pub async fn pair(url: &str, code: &str, name: &str) -> SvcResult<(String, String)> {
        let h = Self::open(url, "").await?;
        let p: Paired = Self::json(
            h.req(Method::POST, "/pair")
                .json(&PairRequest { code: code.into(), name: name.into() }),
        )
        .await?;
        Ok((h.base, p.token))
    }
    pub async fn unpair(&self) -> SvcResult<()> {
        Self::send(self.req(Method::DELETE, "/pair").timeout(Duration::from_secs(10)))
            .await
            .map(drop)
    }
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> SvcResult<T> {
        Self::json(self.req(Method::GET, path)).await
    }
    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl serde::Serialize,
    ) -> SvcResult<T> {
        Self::json(self.req(Method::POST, path).json(body)).await
    }
    pub async fn delete(&self, path: &str) -> SvcResult<()> {
        Self::send(self.req(Method::DELETE, path).timeout(Duration::from_secs(20))).await.map(drop)
    }

    /// Small files, such as covers.
    pub async fn bytes(&self, path: &str, max: usize) -> SvcResult<Vec<u8>> {
        let mut r =
            Self::send(self.req(Method::GET, path).timeout(Duration::from_secs(30))).await?;
        let mut out = vec![];
        while let Some(c) = r.chunk().await.map_err(network)? {
            out.extend_from_slice(&c);
            if out.len() > max {
                return Err(offline("unexpected answer"));
            }
        }
        Ok(out)
    }
    /// Uploads a prepared `.kara` and returns the upload id.
    pub async fn send_archive(
        &self,
        d: &crate::services::Download,
        progress: impl Fn(f32),
    ) -> SvcResult<Id> {
        use futures_util::StreamExt;
        let mut u: Upload = self
            .post("/uploads", &serde_json::json!({ "name": "song.kara", "bytes": d.bytes }))
            .await?;
        if !crate::util::is_id(&u.upload_id) {
            return Err(offline("unexpected answer"));
        }
        while !u.done {
            if u.offset >= d.bytes {
                return Err(offline("unexpected answer"));
            }
            let end = (u.offset + (8 << 20)).min(d.bytes);
            let mut b = Vec::with_capacity((end - u.offset) as usize);
            let mut part = (d.open)(u.offset, end);
            while let Some(c) = part.next().await {
                b.extend_from_slice(&c.map_err(unreadable)?);
            }
            u = Self::send(
                self.req(Method::PUT, &format!("/uploads/{}?offset={}", u.upload_id, u.offset))
                    .body(b),
            )
            .await?
            .json()
            .await
            .map_err(network)?;
            progress(u.offset as f32 / d.bytes.max(1) as f32);
        }
        Ok(u.upload_id)
    }
    /// Starts an upload, or finds an earlier unfinished one. The id must be saved first so it can
    /// resume after a disconnection.
    pub async fn begin_upload(&self, file: &Path, have: Option<String>) -> SvcResult<Upload> {
        if let Some(id) = have {
            match self.get(&format!("/uploads/{id}")).await {
                Err(e) if e.code == ErrorCode::NotFound => {}
                r => return r,
            }
        }
        let bytes = tokio::fs::metadata(file).await.map_err(unreadable)?.len();
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("audio.flac");
        let u: Upload =
            self.post("/uploads", &serde_json::json!({ "name": name, "bytes": bytes })).await?;
        if crate::util::is_id(&u.upload_id) { Ok(u) } else { Err(offline("unexpected answer")) }
    }
    /// Sends from the position the other side has received until the end.
    pub async fn finish_upload(
        &self,
        file: &Path,
        mut u: Upload,
        progress: impl Fn(f32),
    ) -> SvcResult<()> {
        let mut f = tokio::fs::File::open(file).await.map_err(unreadable)?;
        let bytes = f.metadata().await.map_err(unreadable)?.len();
        while !u.done {
            if u.offset >= bytes {
                return Err(offline("unexpected answer"));
            }
            f.seek(std::io::SeekFrom::Start(u.offset)).await.map_err(unreadable)?;
            let mut b = vec![0u8; (bytes - u.offset).min(8 << 20) as usize];
            f.read_exact(&mut b).await.map_err(unreadable)?;
            u = Self::send(
                self.req(Method::PUT, &format!("/uploads/{}?offset={}", u.upload_id, u.offset))
                    .body(b),
            )
            .await?
            .json()
            .await
            .map_err(network)?;
            progress(u.offset as f32 / bytes.max(1) as f32);
        }
        Ok(())
    }
    /// The progress of a job, until the job ends. When only a keep-alive message arrives, `on` gets
    /// None.
    pub async fn watch(
        &self,
        job: &str,
        mut on: impl FnMut(Option<ImportJob>),
    ) -> SvcResult<ImportJob> {
        let mut r = Self::send(self.req(Method::GET, &format!("/jobs/{job}/events"))).await?;
        let mut buf: Vec<u8> = vec![];
        while let Some(c) = r.chunk().await.map_err(network)? {
            on(None);
            buf.extend_from_slice(&c);
            if buf.len() > 1 << 20 {
                return Err(offline("unexpected answer"));
            }
            while let Some(n) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=n).collect();
                let Some(d) = line.strip_prefix(b"data:") else { continue };
                let j: ImportJob = serde_json::from_slice(d).map_err(offline)?;
                if !crate::services::active(&j) {
                    return Ok(j);
                }
                on(Some(j));
            }
        }
        Err(offline("connection closed"))
    }
    /// Downloads to `to` without fetching existing parts again. Starts over when the content has
    /// changed (different ETag). The `.etag` next to `to` records which version it is.
    pub async fn download(
        &self,
        path: &str,
        to: &Path,
        progress: impl Fn(u64, u64),
    ) -> SvcResult<()> {
        let io = |e: std::io::Error| {
            ApiError::new(
                if kara_ml::is_disk_full(&e) { ErrorCode::DiskFull } else { ErrorCode::Internal },
                e.to_string(),
            )
        };
        let tag = to.with_extension("etag");
        if let Some(d) = to.parent() {
            tokio::fs::create_dir_all(d).await.map_err(io)?;
        }
        let have = tokio::fs::metadata(to).await.map_or(0, |m| m.len());
        let etag = tokio::fs::read_to_string(&tag).await.ok().filter(|_| have > 0);
        let mut r = self.req(Method::GET, path);
        if let Some(e) = &etag {
            r = r.header(header::RANGE, format!("bytes={have}-")).header(header::IF_RANGE, e);
        }
        let mut r = Self::send(r).await?;
        let head = |k| r.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
        let all = |v: Option<String>| v.and_then(|v| v.rsplit('/').next()?.parse::<u64>().ok());
        // Already fully fetched; only the final processing is left.
        if r.status().as_u16() == 416 {
            if all(head(header::CONTENT_RANGE)) == Some(have) {
                return Ok(());
            }
            let _ = tokio::fs::remove_file(&tag).await;
            return Err(offline("the file has changed"));
        }
        let (mut at, total) = if r.status().as_u16() == 206 {
            (have, all(head(header::CONTENT_RANGE)))
        } else {
            (0, r.content_length())
        };
        let total = total.ok_or_else(|| offline("unexpected answer"))?;
        if kara_ml::disk_free_bytes(to.parent().unwrap_or(to))
            .is_some_and(|f| f < (total - at.min(total)) * 2 + (1 << 30))
        {
            return Err(ApiError::new(ErrorCode::DiskFull, "not enough disk space"));
        }
        let etag = head(header::ETAG);
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(at == 0)
            .open(to)
            .await
            .map_err(io)?;
        if at == 0 {
            match etag {
                Some(e) => tokio::fs::write(&tag, e).await.map_err(io)?,
                None => {
                    let _ = tokio::fs::remove_file(&tag).await;
                }
            }
        }
        f.seek(std::io::SeekFrom::Start(at)).await.map_err(io)?;
        let done: SvcResult<()> = async {
            while let Some(c) = r.chunk().await.map_err(network)? {
                f.write_all(&c).await.map_err(io)?;
                at += c.len() as u64;
                progress(at, total);
            }
            Ok(())
        }
        .await;
        // What has been received must be kept on disconnection.
        f.flush().await.map_err(io)?;
        done?;
        if at == total { Ok(()) } else { Err(offline("connection closed")) }
    }
}
/// Asks a host for its status. `hops` is the number of hosts already asked before; at the limit, do
/// not ask further.
pub async fn status(h: &ComputeHost, hops: usize) -> SvcResult<ComputeStatus> {
    let limit = Duration::from_secs(12 - 2 * hops.min(super::MAX_HOPS) as u64);
    tokio::time::timeout(limit, async {
        Host::of(h).await?.get(&format!("/status?hops={hops}")).await
    })
    .await
    .unwrap_or_else(|_| Err(offline("no answer")))
}
pub fn unreachable(h: &ComputeHost, e: ApiError) -> ComputeStatus {
    ComputeStatus {
        online: false,
        name: h.name.clone(),
        version: String::new(),
        gpu: None,
        queued: 0,
        error: Some(e),
        process: false,
        songs: None,
        path: vec![],
        hosts: vec![],
        busy: None,
        parallel: 0,
        tier: None,
    }
}
/// Deletes the temporary files used for downloading.
pub async fn discard(to: &Path) {
    for p in [to.to_path_buf(), to.with_extension("etag")] {
        let _ = tokio::fs::remove_file(p).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        for (a, b) in [
            ("100.64.0.2:7800", "http://100.64.0.2:7800"),
            (" https://home.ts.net/x?y ", "https://home.ts.net"),
            ("http://[fd7a::1]:7800/", "http://[fd7a::1]:7800"),
        ] {
            assert_eq!(origin(a).unwrap(), b);
        }
        for a in ["", "ftp://a", "http://u:p@10.0.0.1", "file:///c:/x"] {
            assert!(origin(a).is_err(), "{a}");
        }
    }
    #[tokio::test]
    async fn plain_http_needs_a_private_address() {
        assert_eq!(
            Host::open("http://8.8.8.8:7800", "t").await.err().unwrap().code,
            ErrorCode::InvalidInput
        );
        assert!(
            Host::open("http://192.168.1.5:7800", "t").await.is_ok()
                && Host::open("https://8.8.8.8", "t").await.is_ok()
        );
    }
}
