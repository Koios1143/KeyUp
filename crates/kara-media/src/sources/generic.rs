use super::ytdlp::{Site, media_info};
use super::{
    FetchOptions, FetchProgressFn, FetchedMedia, MediaInfo, MediaSource, Shared, SourceConfig,
};
use crate::cache::MediaCache;
use crate::error::{MediaError, Result};
use crate::net::{HostGate, ensure_public, parse_web_url, sha256_hex};
use crate::tools::Tools;
use async_trait::async_trait;
use kara_core::{Platform, SearchHit};
use reqwest::Url;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const SITE: Site = Site {
    platform: Platform::Other,
    user_agent: None,
    variants: &[None],
    needs_js: false,
    guarded: true,
};

/// Any other site yt-dlp can read. Addresses on the local network are refused, also when a site redirects to them:
/// yt-dlp reaches the internet only through [`crate::guard`].
#[derive(Clone)]
pub struct GenericSource(Arc<Shared>);

impl GenericSource {
    pub fn new(tools: Tools, cache: MediaCache, config: SourceConfig) -> Result<Self> {
        Ok(Self(Shared::new(tools, cache, config, HostGate::default())?))
    }
    pub(crate) fn with(shared: Arc<Shared>) -> Self {
        Self(shared)
    }

    async fn check(&self, raw: &str) -> Result<Url> {
        let mut url = parse_web_url(raw)?;
        url.set_fragment(None);
        // With a proxy the name may only resolve on the other side.
        ensure_public(&url, self.0.config.proxy.is_none()).await?;
        Ok(url)
    }
}

/// Ids are only unique within a site, so the address itself is the key.
fn key(url: &Url) -> String {
    format!(
        "{}-{}",
        url.host_str().unwrap_or("site").replace(['[', ']', ':'], "_"),
        &sha256_hex(url.as_str())[..20]
    )
}

#[async_trait]
impl MediaSource for GenericSource {
    fn platform(&self) -> Platform {
        Platform::Other
    }

    fn matches(&self, url: &str) -> bool {
        parse_web_url(url).is_ok()
    }

    async fn search(&self, _query: &str, _limit: usize) -> Result<Vec<SearchHit>> {
        Err(MediaError::unsupported("this source has no search"))
    }

    async fn probe(&self, url: &str) -> Result<MediaInfo> {
        let url = self.check(url).await?;
        let (v, _) = self.0.probe_json(SITE, url.as_str(), &CancellationToken::new()).await?;
        Ok(MediaInfo { external_id: key(&url), ..media_info(&v, Platform::Other) })
    }

    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let url = self.check(url).await?;
        self.0.fetch_online(SITE, url.as_str(), Some(key(&url)), opts, progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_differ_by_address() {
        let k = |s: &str| key(&Url::parse(s).unwrap());
        assert_ne!(k("https://a.com/1"), k("https://a.com/2"));
        assert!(k("https://a.com/1").starts_with("a.com-"));
    }
}
