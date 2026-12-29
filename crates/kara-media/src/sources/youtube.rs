use super::resolve::{ListRef, Sink, hit_from_json};
use super::ytdlp::{Site, YtDlp, media_info};
use super::{
    FetchOptions, FetchProgressFn, FetchedMedia, MediaInfo, MediaSource, Recall, Shared,
    SourceConfig,
};
use crate::cache::MediaCache;
use crate::error::{MediaError, Result};
use crate::net::{HostGate, host_is, parse_web_url};
use crate::tools::Tools;
use async_trait::async_trait;
use kara_core::{ErrorCode, Platform, SearchHit};
use reqwest::Url;
use serde_json::Value;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const SITE: Site = Site {
    platform: Platform::Youtube,
    user_agent: None,
    // yt-dlp's own default first; the others are used only when it finds no working format.
    variants: &[
        None,
        Some("youtube:player_client=visionos,android_vr"),
        Some("youtube:player_client=web_safari,mweb"),
    ],
    needs_js: true,
    guarded: false,
};

#[derive(Clone)]
pub struct YoutubeSource(Arc<Shared>);

impl YoutubeSource {
    pub fn new(tools: Tools, cache: MediaCache, config: SourceConfig) -> Result<Self> {
        Ok(Self(Shared::new(tools, cache, config, HostGate::default())?))
    }
    pub(crate) fn with(shared: Arc<Shared>) -> Self {
        Self(shared)
    }

    /// Hands over the video or every entry of the playlist.
    pub(crate) async fn open(&self, t: &Target, sink: &Sink<'_>) -> Result<()> {
        let s = &self.0;
        match t {
            Target::Video { id, list } => {
                sink.part_of(list.as_ref().map(|l| ListRef {
                    title: None,
                    url: list_url(l),
                    count: None,
                }));
                let (v, _) = s.probe_json(SITE, &canonical(id), sink.cancel).await?;
                sink.add(Some(hit_from_json(&v, Platform::Youtube, id.clone(), canonical(id))?));
                Ok(())
            }
            Target::List(id) => {
                sink.list(None, None);
                // No video page is opened, so the JavaScript runtime is not needed.
                let y = YtDlp::new(s, Site { needs_js: false, ..SITE }, sink.cancel).await?;
                let url = list_url(id);
                s.gate
                    .run("www.youtube.com", |_| {
                        sink.restart();
                        let mut n = 0;
                        // One more than wanted shows whether the list goes on.
                        y.entries(&url, sink.per_list + 1, sink.cancel, move |e| {
                            n += 1;
                            if n > sink.per_list {
                                return sink.truncated();
                            }
                            sink.list(e["playlist_title"].as_str(), None);
                            sink.add(hit(&e));
                        })
                    })
                    .await
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// `list` is the playlist the video was opened from.
    Video {
        id: String,
        list: Option<String>,
    },
    List(String),
}

pub(crate) fn is_ours(url: &Url) -> bool {
    ["youtube.com", "youtu.be", "youtube-nocookie.com"].iter().any(|d| host_is(url, d))
}

fn list_url(id: &str) -> String {
    format!("https://www.youtube.com/playlist?list={id}")
}

/// Endless "Mix" lists made up for each viewer. "RDCLAK…" are normal lists edited by YouTube Music.
fn is_mix(list: &str) -> bool {
    list.starts_with("RD") && !list.starts_with("RDCLAK")
}

pub(crate) fn target(url: &Url) -> Result<Target> {
    let list =
        url.query_pairs().find(|(k, _)| k == "list").map(|(_, v)| v.into_owned()).filter(|l| {
            (2..=64).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    // "Watch later" and "Liked videos" exist only for their owner.
    let private = |l: &str| matches!(l, "WL" | "LL" | "LM");
    if let Some(id) = video_id(url.as_str()) {
        return Ok(Target::Video { id, list: list.filter(|l| !is_mix(l) && !private(l)) });
    }
    match list {
        Some(l) if is_mix(&l) => Err(MediaError::unsupported(
            "YouTube Mix lists are generated for each viewer and cannot be imported",
        )),
        Some(l) if private(&l) => Err(MediaError::new(
            ErrorCode::SourceNeedsLogin,
            "this list is only visible to its owner",
        )),
        Some(l) => Ok(Target::List(l)),
        None => Err(MediaError::invalid("this YouTube link is neither a video nor a playlist")),
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The 11-character id from any kind of YouTube link.
pub fn video_id(raw: &str) -> Option<String> {
    let url = parse_web_url(raw).ok()?;
    let mut path = url.path_segments()?;
    let id = if host_is(&url, "youtu.be") {
        path.next()?.to_owned()
    } else if host_is(&url, "youtube.com") || host_is(&url, "youtube-nocookie.com") {
        match path.next()? {
            "watch" => url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
            "shorts" | "live" | "embed" | "v" => path.next()?.to_owned(),
            _ => return None,
        }
    } else {
        return None;
    };
    valid_id(&id).then_some(id)
}

fn canonical(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

fn need_id(url: &str) -> Result<String> {
    video_id(url)
        .ok_or_else(|| MediaError::invalid("this YouTube link does not point to a single video"))
}

fn search_hits(v: &Value) -> Vec<SearchHit> {
    v["entries"].as_array().into_iter().flatten().filter_map(hit).collect()
}

/// `None` for channels, live streams and videos that were deleted or made private.
fn hit(e: &Value) -> Option<SearchHit> {
    let id = e["id"].as_str().filter(|i| valid_id(i))?;
    let title = e["title"].as_str().filter(|t| {
        !matches!(*t, "" | "[Private video]" | "[Deleted video]" | "[Unavailable video]")
    })?;
    // Live streams have no length and cannot be sung.
    if matches!(e["live_status"].as_str(), Some("is_live" | "is_upcoming"))
        || matches!(
            e["availability"].as_str(),
            Some("private" | "needs_auth" | "premium_only" | "subscriber_only")
        )
    {
        return None;
    }
    let thumbnail = e["thumbnails"]
        .as_array()
        .into_iter()
        .flatten()
        .max_by_key(|t| t["width"].as_u64().unwrap_or(0))
        .and_then(|t| t["url"].as_str())
        .map(str::to_owned);
    Some(SearchHit {
        platform: Platform::Youtube,
        external_id: id.to_owned(),
        url: canonical(id),
        title: title.to_owned(),
        uploader: e["channel"]
            .as_str()
            .or_else(|| e["uploader"].as_str())
            .unwrap_or_default()
            .to_owned(),
        duration_ms: e["duration"].as_f64().filter(|d| *d > 0.0).map(|d| (d * 1000.0) as u32),
        thumbnail: thumbnail.or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))),
        views: e["view_count"].as_f64(),
        song_id: None,
        album: None,
        list: None,
    })
}

#[async_trait]
impl MediaSource for YoutubeSource {
    fn platform(&self) -> Platform {
        Platform::Youtube
    }

    fn matches(&self, url: &str) -> bool {
        parse_web_url(url).is_ok_and(|u| is_ours(&u))
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let s = &self.0;
        let (q, n) = match s.recall(Platform::Youtube, query, limit)? {
            Recall::Known(hits) => return Ok(hits),
            Recall::Ask(q, n) => (q, n),
        };
        let cancel = CancellationToken::new();
        // No video page is opened, so the JavaScript runtime is not needed.
        let y = YtDlp::new(s, Site { needs_js: false, ..SITE }, &cancel).await?;
        let target = format!("ytsearch{n}:{q}");
        let v = s
            .gate
            .run("www.youtube.com", |_| y.json(&target, &["--flat-playlist"], None, &cancel))
            .await?;
        let hits = search_hits(&v);
        s.remember(Platform::Youtube, &q, n, &hits);
        Ok(hits)
    }

    async fn probe(&self, url: &str) -> Result<MediaInfo> {
        let id = need_id(url)?;
        let (v, _) = self.0.probe_json(SITE, &canonical(&id), &CancellationToken::new()).await?;
        Ok(MediaInfo { external_id: id, ..media_info(&v, Platform::Youtube) })
    }

    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let id = need_id(url)?;
        self.0.fetch_online(SITE, &canonical(&id), Some(id), opts, progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ids_in_links() {
        for ok in [
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            "https://youtube.com/watch?app=desktop&v=aqz-KE-bpKQ&list=PL123&t=5s",
            "https://youtu.be/aqz-KE-bpKQ?si=abc",
            "youtu.be/aqz-KE-bpKQ",
            "https://music.youtube.com/watch?v=aqz-KE-bpKQ",
            "https://m.youtube.com/shorts/aqz-KE-bpKQ",
            "https://www.youtube.com/live/aqz-KE-bpKQ",
            "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ",
        ] {
            assert_eq!(video_id(ok).as_deref(), Some("aqz-KE-bpKQ"), "{ok}");
        }
        for bad in [
            "https://www.youtube.com/playlist?list=PL1",
            "https://www.youtube.com/watch?v=--exec=calc",
            "https://youtube.com.evil.net/watch?v=aqz-KE-bpKQ",
            "https://www.youtube.com/@Blender",
            "https://youtu.be/",
            "aqz-KE-bpKQ",
        ] {
            assert_eq!(video_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn tells_videos_from_lists() {
        let t = |s: &str| target(&Url::parse(s).unwrap());
        let v = |list: Option<&str>| Target::Video {
            id: "aqz-KE-bpKQ".into(),
            list: list.map(str::to_owned),
        };
        assert_eq!(
            t("https://www.youtube.com/playlist?list=PLabc_-1").unwrap(),
            Target::List("PLabc_-1".into())
        );
        assert_eq!(
            t("https://music.youtube.com/playlist?list=OLAK5uy_x&si=1").unwrap(),
            Target::List("OLAK5uy_x".into())
        );
        assert_eq!(
            t("https://music.youtube.com/playlist?list=RDCLAK5uy_x").unwrap(),
            Target::List("RDCLAK5uy_x".into())
        );
        assert_eq!(t("https://youtu.be/aqz-KE-bpKQ?list=PLabc").unwrap(), v(Some("PLabc")));
        for mix in ["RDaqz-KE-bpKQ", "RDMMaqz-KE-bpKQ", "RDAMVMaqz-KE-bpKQ", "WL"] {
            assert_eq!(
                t(&format!("https://www.youtube.com/watch?v=aqz-KE-bpKQ&list={mix}&start_radio=1"))
                    .unwrap(),
                v(None),
                "{mix}"
            );
        }
        assert_eq!(
            t("https://www.youtube.com/playlist?list=RDMMaqz-KE-bpKQ").unwrap_err().code,
            ErrorCode::UnsupportedFormat
        );
        assert_eq!(
            t("https://www.youtube.com/playlist?list=LL").unwrap_err().code,
            ErrorCode::SourceNeedsLogin
        );
        for bad in [
            "https://www.youtube.com/@Blender",
            "https://www.youtube.com/playlist?list=a%20--exec",
            "https://www.youtube.com/",
        ] {
            assert_eq!(t(bad).unwrap_err().code, ErrorCode::InvalidInput, "{bad}");
        }
    }

    #[test]
    fn reads_search_results() {
        let v = serde_json::json!({"entries": [
            {"id": "aaaaaaaaaa1", "title": "One", "channel": "Ch", "duration": 61.0, "view_count": 5, "thumbnails": [{"url": "s", "width": 360}, {"url": "l", "width": 720}]},
            {"id": "aaaaaaaaaa2", "title": "Live", "live_status": "is_live"},
            {"id": "UCchannelid", "url": "x"},
            null
        ]});
        let h = search_hits(&v);
        assert_eq!(h.len(), 1);
        assert_eq!(
            (h[0].duration_ms, h[0].thumbnail.as_deref(), h[0].views),
            (Some(61_000), Some("l"), Some(5.0))
        );
    }
}
