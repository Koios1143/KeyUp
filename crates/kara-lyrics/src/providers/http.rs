//! Shared HTTP client: one User-Agent, short timeouts, bounded bodies, no cookies.

use crate::error::{LyricsError, Result};
use reqwest::{Client, RequestBuilder, Response, StatusCode, header::RETRY_AFTER};
use std::time::Duration;

const MAX_BODY: usize = 12 * 1024 * 1024;

#[derive(Clone)]
pub struct Http {
    client: Client,
}

impl Http {
    pub fn new(timeout: Duration) -> Result<Self> {
        let client = Client::builder()
            .user_agent("karaoke/0.1")
            .connect_timeout(timeout.min(Duration::from_secs(5)))
            .timeout(timeout)
            .build()?;
        Ok(Self { client })
    }
    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// Sends and checks the status; the body is not read yet.
    pub(crate) async fn send(&self, req: RequestBuilder) -> Result<Response> {
        let r = req.send().await?;
        match r.status() {
            s if s.is_success() || s == StatusCode::NOT_MODIFIED => Ok(r),
            StatusCode::NOT_FOUND => Err(LyricsError::NotFound),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                let after = r
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse().ok())
                    .map(Duration::from_secs);
                Err(LyricsError::RateLimited(after))
            }
            s if s.is_client_error() => Err(LyricsError::Protocol(format!("status {s}"))),
            s => Err(LyricsError::Network(format!("status {s}"))),
        }
    }

    pub(crate) async fn body(mut r: Response) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        while let Some(c) = r.chunk().await? {
            if out.len() + c.len() > MAX_BODY {
                return Err(LyricsError::Protocol("response too large".into()));
            }
            out.extend_from_slice(&c);
        }
        Ok(out)
    }

    pub(crate) async fn text(&self, req: RequestBuilder) -> Result<String> {
        let r = self.send(req).await?;
        Ok(String::from_utf8_lossy(&Self::body(r).await?).into_owned())
    }

    pub(crate) async fn json<T: serde::de::DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Result<T> {
        let r = self.send(req).await?;
        serde_json::from_slice(&Self::body(r).await?)
            .map_err(|e| LyricsError::Protocol(e.to_string()))
    }
}
