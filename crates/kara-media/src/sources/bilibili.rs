use super::resolve::{ListRef, Sink, hit_from_json};
use super::ytdlp::{Site, https, media_info};
use super::{
    FetchOptions, FetchProgressFn, FetchedMedia, MediaInfo, MediaSource, Recall, Shared,
    SourceConfig,
};
use crate::cache::MediaCache;
use crate::error::{MediaError, Result};
use crate::net::{HostGate, USER_AGENT, get_bytes, host_is, parse_web_url};
use crate::tools::Tools;
use async_trait::async_trait;
use kara_core::{ErrorCode, Platform, SearchHit};
use reqwest::Url;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

const SITE: Site = Site {
    platform: Platform::Bilibili,
    // Bilibili answers 412 to yt-dlp's imitation of Chrome but accepts a plain client name.
    user_agent: Some(USER_AGENT),
    variants: &[None],
    needs_js: false,
    guarded: false,
};

#[derive(Clone)]
pub struct BilibiliSource {
    shared: Arc<Shared>,
    /// The search API wants the anonymous visitor cookie that the front page hands out.
    visited: Arc<OnceCell<()>>,
    front: String,
    api: String,
}

impl BilibiliSource {
    pub fn new(tools: Tools, cache: MediaCache, config: SourceConfig) -> Result<Self> {
        Ok(Self::with(Shared::new(tools, cache, config, HostGate::default())?))
    }
    pub(crate) fn with(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            visited: Arc::default(),
            front: "https://www.bilibili.com/".into(),
            api: "https://api.bilibili.com".into(),
        }
    }

    /// Follows a b23.tv short link by hand, so it can only lead to Bilibili.
    async fn expand(&self, raw: &str) -> Result<Url> {
        let mut url = parse_web_url(raw)?;
        for _ in 0..4 {
            if !host_is(&url, "b23.tv") {
                break;
            }
            url.set_scheme("https").map_err(|()| MediaError::invalid("bad link"))?;
            // `Policy::none` needs its own client.
            let mut b = reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(20));
            if let Some(p) = &self.shared.config.proxy {
                b = b
                    .proxy(reqwest::Proxy::all(p).map_err(|e| MediaError::invalid(e.to_string()))?);
            }
            let res = b.build()?.get(url.clone()).send().await?;
            let to = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "short link leads nowhere"))?;
            url = url.join(to).map_err(|e| MediaError::invalid(e.to_string()))?;
        }
        if !host_is(&url, "bilibili.com") {
            return Err(MediaError::invalid("short link does not lead to Bilibili"));
        }
        Ok(url)
    }

    /// Calls a public API as an anonymous visitor and returns its `data`.
    async fn api(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let http = &self.shared.http;
        self.visited
            .get_or_try_init(|| async { http.get(&self.front).send().await.map(|_| ()) })
            .await?;
        let req = http
            .get(format!("{}{path}", self.api))
            .query(query)
            .header("Referer", "https://www.bilibili.com/");
        let body = get_bytes(req, 8 << 20).await?;
        let mut v: Value = serde_json::from_slice(&body).map_err(|_| {
            MediaError::new(ErrorCode::SourceUnavailable, "Bilibili sent something unexpected")
        })?;
        check_answer(&v)?;
        Ok(v["data"].take())
    }

    async fn paced(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.shared.gate.run("api.bilibili.com", |_| self.api(path, query)).await
    }

    async fn ask(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let size = limit.to_string();
        let data = self
            .api(
                "/x/web-interface/search/type",
                &[
                    ("search_type", "video"),
                    ("page", "1"),
                    ("page_size", &size),
                    ("keyword", query),
                ],
            )
            .await?;
        Ok(search_hits(&data, limit))
    }

    pub(crate) async fn link(&self, raw: &str) -> Result<Link> {
        let url = self.expand(raw).await?;
        link(&url)
            .ok_or_else(|| MediaError::invalid("this Bilibili link is neither a video nor a list"))
    }

    /// Hands over the video, its parts, or every entry of the list.
    pub(crate) async fn open(&self, link: &Link, sink: &Sink<'_>) -> Result<()> {
        match link {
            Link::Episode(t) => {
                let (v, _) = self.shared.probe_json(SITE, &t.url, sink.cancel).await?;
                sink.add(Some(hit_from_json(&v, Platform::Bilibili, t.id.clone(), t.url.clone())?));
                Ok(())
            }
            Link::Video { bv, page } => {
                let d = self.paced("/x/web-interface/view", &[("bvid", bv)]).await?;
                self.video(&d, bv, *page, sink)
            }
            Link::Favourites(id) => self.favourites(id, sink).await,
            Link::Season { id, mid } => self.season(id, mid, sink).await,
            Link::Series { id, mid } => self.series(id, mid, sink).await,
            Link::SeasonOrSeries { id, mid } => {
                // Both kinds have their own numbering, and the API does not check the owner.
                match self.season_page(id, mid, 1).await {
                    Ok(d) if d["meta"]["mid"].as_u64().is_some_and(|m| m.to_string() == *mid) => {
                        self.season(id, mid, sink).await
                    }
                    Ok(_) => self.series(id, mid, sink).await,
                    Err(e) if e.code == ErrorCode::NotFound => self.series(id, mid, sink).await,
                    Err(e) => Err(e),
                }
            }
        }
    }

    fn video(&self, d: &Value, bv: &str, page: Option<u32>, sink: &Sink<'_>) -> Result<()> {
        let title = d["title"].as_str().unwrap_or_default();
        let pages = d["pages"].as_array().map(Vec::as_slice).unwrap_or_default();
        let base = hit(d, d["owner"]["name"].as_str().unwrap_or_default())
            .ok_or_else(|| MediaError::new(ErrorCode::NotFound, "this video cannot be played"))?;
        let whole = format!("https://www.bilibili.com/video/{bv}");
        let part = |n: u32, p: &Value| {
            let t = Target::new(bv, Some(n).filter(|n| *n > 1));
            SearchHit {
                external_id: t.id,
                url: t.url,
                title: part_title(title, p["part"].as_str().unwrap_or_default(), n),
                duration_ms: ms(&p["duration"]),
                ..base.clone()
            }
        };
        if pages.len() > 1 {
            if let Some(n) = page {
                let p = pages.iter().find(|p| p["page"].as_u64() == Some(n.into())).ok_or_else(
                    || MediaError::new(ErrorCode::NotFound, "the video has no such part"),
                )?;
                sink.part_of(Some(ListRef {
                    title: Some(title.to_owned()),
                    url: whole,
                    count: Some(pages.len()),
                }));
                sink.add(Some(part(n, p)));
                return Ok(());
            }
            sink.list(Some(title), Some(pages.len()));
            for (i, p) in pages.iter().take(sink.per_list).enumerate() {
                sink.add(Some(part(
                    p["page"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(i as u32 + 1),
                    p,
                )));
            }
            return Ok(());
        }
        let s = &d["ugc_season"];
        if let (Some(id), Some(mid)) = (s["id"].as_u64(), s["mid"].as_u64()) {
            sink.part_of(Some(ListRef {
                title: s["title"].as_str().map(str::to_owned),
                url: format!("https://space.bilibili.com/{mid}/lists/{id}?type=season"),
                count: s["ep_count"].as_u64().map(|n| n as usize),
            }));
        }
        sink.add(Some(base));
        Ok(())
    }

    /// Public favourites folder. The API gives at most 40 entries at a time.
    async fn favourites(&self, id: &str, sink: &Sink<'_>) -> Result<()> {
        const SIZE: usize = 40;
        sink.list(None, None);
        let mut read = 0;
        for page in 1.. {
            let d = self
                .paced(
                    "/x/v3/fav/resource/list",
                    &[
                        ("media_id", id),
                        ("pn", &page.to_string()),
                        ("ps", &SIZE.to_string()),
                        ("platform", "web"),
                    ],
                )
                .await?;
            if d["info"].is_null() {
                return Err(MediaError::new(
                    ErrorCode::NotFound,
                    "this favourites folder does not exist or is private",
                ));
            }
            sink.list(d["info"]["title"].as_str(), count(&d["info"]["media_count"]));
            let list = d["medias"].as_array().map(Vec::as_slice).unwrap_or_default();
            for e in list.iter().take(sink.per_list - read) {
                // Type 2 is a video; others are audio and collections.
                sink.add(
                    hit(e, e["upper"]["name"].as_str().unwrap_or_default())
                        .filter(|_| e["type"] == 2 && e["attr"] == 0),
                );
            }
            read += list.len();
            if list.is_empty() || d["has_more"] != true {
                break;
            }
            if read >= sink.per_list {
                sink.truncated();
                break;
            }
        }
        Ok(())
    }

    async fn season_page(&self, id: &str, mid: &str, page: usize) -> Result<Value> {
        self.paced(
            "/x/polymer/web-space/seasons_archives_list",
            &[
                ("mid", mid),
                ("season_id", id),
                ("sort_reverse", "false"),
                ("page_num", &page.to_string()),
                ("page_size", "100"),
            ],
        )
        .await
    }

    async fn season(&self, id: &str, mid: &str, sink: &Sink<'_>) -> Result<()> {
        self.archives(id, mid, None, sink).await
    }

    async fn series(&self, id: &str, mid: &str, sink: &Sink<'_>) -> Result<()> {
        let info = self.paced("/x/series/series", &[("series_id", id)]).await?;
        self.archives(id, mid, Some(info["meta"]["name"].as_str().unwrap_or_default()), sink).await
    }

    /// Reads all pages of a season, or of the series called `series`. Both look alike.
    async fn archives(
        &self,
        id: &str,
        mid: &str,
        series: Option<&str>,
        sink: &Sink<'_>,
    ) -> Result<()> {
        sink.list(None, None);
        let (mut read, mut uploader) = (0, None);
        for n in 1.. {
            let d = match series {
                Some(_) => {
                    self.paced(
                        "/x/series/archives",
                        &[
                            ("mid", mid),
                            ("series_id", id),
                            ("only_normal", "true"),
                            ("sort", "desc"),
                            ("pn", &n.to_string()),
                            ("ps", "100"),
                        ],
                    )
                    .await?
                }
                None => self.season_page(id, mid, n).await?,
            };
            let name = series
                .or_else(|| d["meta"]["name"].as_str())
                .map(|n| n.trim_start_matches("合集·"));
            let list = d["archives"].as_array().map(Vec::as_slice).unwrap_or_default();
            if n == 1 && list.is_empty() {
                return Err(MediaError::new(
                    ErrorCode::NotFound,
                    "this collection does not exist or is empty",
                ));
            }
            let total = count(&d["page"]["total"]);
            sink.list(name, total);
            if uploader.is_none() {
                // Entries do not name the uploader, but all belong to the same one.
                let v = match list.iter().find_map(|e| e["bvid"].as_str()) {
                    Some(b) => self
                        .paced("/x/web-interface/view", &[("bvid", b)])
                        .await
                        .unwrap_or_default(),
                    None => Value::Null,
                };
                uploader = Some(v["owner"]["name"].as_str().unwrap_or_default().to_owned());
            }
            for e in list.iter().take(sink.per_list - read) {
                sink.add(hit(e, uploader.as_deref().unwrap_or_default()));
            }
            read += list.len();
            if list.is_empty() || read >= sink.per_list || total.is_none_or(|t| read >= t) {
                break;
            }
        }
        Ok(())
    }

    async fn target(&self, raw: &str) -> Result<Target> {
        let url = self.expand(raw).await?;
        target(&url).ok_or_else(|| {
            MediaError::invalid("this Bilibili link does not point to a single video")
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// "BV…", "BV…_p2" or "ep123".
    id: String,
    url: String,
}

impl Target {
    fn new(bv: &str, page: Option<u32>) -> Self {
        match page {
            Some(p) => Self {
                id: format!("{bv}_p{p}"),
                url: format!("https://www.bilibili.com/video/{bv}?p={p}"),
            },
            None => Self { id: bv.to_owned(), url: format!("https://www.bilibili.com/video/{bv}") },
        }
    }
}

/// What a link shows. Ids are digits only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Link {
    Video {
        bv: String,
        page: Option<u32>,
    },
    Episode(Target),
    Favourites(String),
    /// A collection (`合集`).
    Season {
        id: String,
        mid: String,
    },
    /// A series (`系列`).
    Series {
        id: String,
        mid: String,
    },
    SeasonOrSeries {
        id: String,
        mid: String,
    },
}

pub(crate) fn is_ours(url: &Url) -> bool {
    host_is(url, "bilibili.com") || host_is(url, "b23.tv")
}

pub(crate) fn is_bv(s: &str) -> bool {
    s.len() == 12
        && s.bytes().all(|b| b.is_ascii_alphanumeric())
        && s[..3].eq_ignore_ascii_case("bv1")
}

/// The path without the language in front, as in `/zh-Hant/video/BV…`, where short links can lead.
fn segments(url: &Url) -> Option<impl Iterator<Item = &str>> {
    let language = |s: &str| {
        let (l, region) = s.split_once('-').unwrap_or((s, "xx"));
        l.len() == 2
            && l.bytes().all(|b| b.is_ascii_lowercase())
            && (2..=4).contains(&region.len())
            && region.bytes().all(|b| b.is_ascii_alphabetic())
    };
    let mut path = url.path_segments()?.filter(|s| !s.is_empty()).peekable();
    path.next_if(|s| language(s));
    Some(path)
}

fn link(url: &Url) -> Option<Link> {
    if let Some((bv, page)) = video(url) {
        return Some(Link::Video { bv, page });
    }
    if let Some(t) = target(url) {
        return Some(Link::Episode(t));
    }
    let digits = |s: &str| {
        (!s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.to_owned())
    };
    let q = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    let path: Vec<&str> = segments(url)?.collect();
    if let Some(id) = path.last().and_then(|p| p.strip_prefix("ml")).and_then(digits) {
        return matches!(path[0], "medialist" | "list").then_some(Link::Favourites(id));
    }
    let (mid, rest) = match path.as_slice() {
        ["list", mid] => (digits(mid)?, &[][..]),
        [mid, rest @ ..] if host_is(url, "space.bilibili.com") => (digits(mid)?, rest),
        _ => return None,
    };
    let sid = q("sid").and_then(|s| digits(&s));
    match rest {
        ["favlist"] => {
            let id = digits(&q("fid")?)?;
            // A collection by somebody else that was added to the favourites.
            Some(
                if q("ftype").as_deref() == Some("collect") && q("ctype").as_deref() == Some("21") {
                    Link::Season { id, mid }
                } else {
                    Link::Favourites(id)
                },
            )
        }
        ["channel", "collectiondetail"] => Some(Link::Season { id: sid?, mid }),
        ["channel", "seriesdetail"] => Some(Link::Series { id: sid?, mid }),
        ["lists", tail @ ..] => {
            let id = tail.first().and_then(|s| digits(s)).or(sid)?;
            Some(match q("type").as_deref() {
                Some("season") => Link::Season { id, mid },
                Some("series") => Link::Series { id, mid },
                _ => Link::SeasonOrSeries { id, mid },
            })
        }
        [] => Some(Link::SeasonOrSeries { id: sid?, mid }),
        _ => None,
    }
}

const BV_CHARS: &[u8; 58] = b"FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";

/// Old "av" numbers and "BV" ids are two spellings of the same video.
fn av_to_bv(av: u64) -> Option<String> {
    const MAX: u64 = 1 << 51;
    if av == 0 || av >= MAX {
        return None;
    }
    let mut out = *b"BV1000000000";
    let mut n = (MAX | av) ^ 23_442_827_791_579;
    for i in (3..12).rev() {
        out[i] = BV_CHARS[(n % 58) as usize];
        n /= 58;
    }
    out.swap(3, 9);
    out.swap(4, 7);
    String::from_utf8(out.to_vec()).ok()
}

fn target(url: &Url) -> Option<Target> {
    if let Some((bv, page)) = video(url) {
        return Some(Target::new(&bv, page));
    }
    let mut path = segments(url)?;
    let id = path.next().filter(|p| *p == "bangumi").and_then(|_| path.nth(1))?;
    let ok = id
        .strip_prefix("ep")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| Target {
        id: id.to_owned(),
        url: format!("https://www.bilibili.com/bangumi/play/{id}"),
    })
}

/// BV id and the part. The app adds `p=1` to every link it shares, so that says nothing.
fn video(url: &Url) -> Option<(String, Option<u32>)> {
    let mut path = segments(url)?;
    let page = url
        .query_pairs()
        .find(|(k, _)| k == "p")
        .and_then(|(_, v)| v.parse::<u32>().ok())
        .filter(|p| *p > 1);
    let name = match path.next()? {
        "video" => path.next()?,
        n => n,
    };
    let lower = name.to_ascii_lowercase();
    let bv = if let Some(n) = lower.strip_prefix("av") {
        av_to_bv(n.parse().ok()?)?
    } else if is_bv(name) {
        format!("BV{}", &name[2..])
    } else {
        return None;
    };
    Some((bv, page))
}

fn count(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok())
}

fn ms(seconds: &Value) -> Option<u32> {
    seconds.as_f64().filter(|d| *d > 0.0).map(|d| (d * 1000.0) as u32)
}

/// Part names are often the song title, but may be empty or just "P3".
fn part_title(video: &str, part: &str, n: u32) -> String {
    let part = part.trim();
    let bare = part.trim_start_matches(['P', 'p']);
    if bare.chars().any(char::is_alphabetic) { part.to_owned() } else { format!("{video} P{n}") }
}

/// Reads a video from the "view", favourites, season and series answers. `None` when it was
/// removed.
fn hit(e: &Value, uploader: &str) -> Option<SearchHit> {
    let id = e["bvid"].as_str().filter(|b| is_bv(b))?;
    let title = e["title"].as_str().filter(|t| !matches!(*t, "" | "已失效视频"))?;
    if e["state"].as_i64().is_some_and(|s| s < 0) {
        return None;
    }
    let t = Target::new(id, None);
    Some(SearchHit {
        platform: Platform::Bilibili,
        external_id: t.id,
        url: t.url,
        title: title.to_owned(),
        uploader: uploader.to_owned(),
        duration_ms: ms(&e["duration"]),
        thumbnail: e["pic"]
            .as_str()
            .or_else(|| e["cover"].as_str())
            .filter(|p| !p.is_empty())
            .map(|p| https(p.to_owned())),
        views: e["stat"]["view"].as_f64().or_else(|| e["cnt_info"]["play"].as_f64()),
        song_id: None,
        album: None,
        list: None,
    })
}

/// "21:10", "1:02:03" or "83:5".
fn clock_ms(s: &str) -> Option<u32> {
    let mut total = 0u32;
    for p in s.split(':') {
        total = total.checked_mul(60)?.checked_add(p.trim().parse().ok()?)?;
    }
    total.checked_mul(1000).filter(|t| *t > 0)
}

/// Removes the search highlight tags and decodes the few entities the API uses.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag = &rest[i..];
        if let Some(end) =
            tag.find('>').filter(|_| tag.starts_with("<em") || tag.starts_with("</em"))
        {
            rest = &tag[end + 1..];
        } else {
            out.push('<');
            rest = &tag[1..];
        }
    }
    out.push_str(rest);
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&#x27;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(out, |s, (a, b)| s.replace(a, b))
}

fn check_answer(v: &Value) -> Result<()> {
    let text = v["message"].as_str().unwrap_or_default();
    match v["code"].as_i64() {
        Some(0) if !v["data"]["v_voucher"].is_null() => {
            Err(MediaError::new(ErrorCode::RateLimited, "Bilibili asked for a verification"))
        }
        Some(0) => Ok(()),
        Some(-412 | -352 | -509 | -799) => {
            Err(MediaError::new(ErrorCode::RateLimited, "Bilibili asked us to slow down"))
        }
        Some(-404 | 62002 | 62004 | 62012 | 11010) => {
            Err(MediaError::new(ErrorCode::NotFound, format!("Bilibili: {text}")))
        }
        Some(-101 | -403) => {
            Err(MediaError::new(ErrorCode::SourceNeedsLogin, format!("Bilibili: {text}")))
        }
        c => Err(MediaError::new(
            ErrorCode::SourceUnavailable,
            format!("Bilibili answered {c:?} {text}"),
        )),
    }
}

fn search_hits(data: &Value, limit: usize) -> Vec<SearchHit> {
    data["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["type"] == "video")
        .filter_map(|e| {
            let id = e["bvid"].as_str().filter(|b| b.starts_with("BV"))?;
            Some(SearchHit {
                platform: Platform::Bilibili,
                external_id: id.to_owned(),
                url: format!("https://www.bilibili.com/video/{id}"),
                title: plain(e["title"].as_str()?),
                uploader: plain(e["author"].as_str().unwrap_or_default()),
                duration_ms: e["duration"].as_str().and_then(clock_ms),
                thumbnail: e["pic"].as_str().filter(|p| !p.is_empty()).map(|p| https(p.to_owned())),
                views: e["play"].as_f64(),
                song_id: None,
                album: None,
                list: None,
            })
        })
        .take(limit)
        .collect()
}

#[async_trait]
impl MediaSource for BilibiliSource {
    fn platform(&self) -> Platform {
        Platform::Bilibili
    }

    fn matches(&self, url: &str) -> bool {
        parse_web_url(url).is_ok_and(|u| is_ours(&u))
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let s = &self.shared;
        let (q, n) = match s.recall(Platform::Bilibili, query, limit)? {
            Recall::Known(hits) => return Ok(hits),
            Recall::Ask(q, n) => (q, n),
        };
        let hits = s.gate.run("api.bilibili.com", |_| self.ask(&q, n)).await?;
        s.remember(Platform::Bilibili, &q, n, &hits);
        Ok(hits)
    }

    async fn probe(&self, url: &str) -> Result<MediaInfo> {
        let t = self.target(url).await?;
        let (v, _) = self.shared.probe_json(SITE, &t.url, &CancellationToken::new()).await?;
        Ok(MediaInfo { external_id: t.id, url: t.url, ..media_info(&v, Platform::Bilibili) })
    }

    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let t = self.target(url).await?;
        self.shared.fetch_online(SITE, &t.url, Some(t.id), opts, progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn av_and_bv_are_the_same_video() {
        // Pairs returned by the public API for two Creative Commons uploads.
        assert_eq!(av_to_bv(43_861_136).as_deref(), Some("BV1Fb4111732"));
        assert_eq!(av_to_bv(938_739_469).as_deref(), Some("BV1DT4y1z7a1"));
        assert_eq!(av_to_bv(0), None);
        assert_eq!(av_to_bv(u64::MAX), None);
    }

    #[test]
    fn reads_links() {
        let t = |s: &str| target(&Url::parse(s).unwrap());
        assert_eq!(
            t("https://www.bilibili.com/video/BV1Fb4111732/?spm_id_from=333").unwrap().id,
            "BV1Fb4111732"
        );
        assert_eq!(t("https://m.bilibili.com/video/av43861136").unwrap().id, "BV1Fb4111732");
        assert_eq!(
            t("https://www.bilibili.com/video/BV1Fb4111732?p=3").unwrap(),
            Target {
                id: "BV1Fb4111732_p3".into(),
                url: "https://www.bilibili.com/video/BV1Fb4111732?p=3".into()
            }
        );
        assert_eq!(t("https://www.bilibili.com/bangumi/play/ep12345").unwrap().id, "ep12345");
        for lang in ["zh-Hant", "zh-CN", "en"] {
            assert_eq!(
                t(&format!("https://www.bilibili.com/{lang}/video/BV1Fb4111732?p=1")).unwrap().url,
                "https://www.bilibili.com/video/BV1Fb4111732"
            );
            assert_eq!(
                t(&format!("https://www.bilibili.com/{lang}/bangumi/play/ep12345")).unwrap().id,
                "ep12345"
            );
        }
        for bad in [
            "https://www.bilibili.com/",
            "https://www.bilibili.com/video/BV1",
            "https://space.bilibili.com/123",
            "https://www.bilibili.com/bangumi/play/ep",
            "https://www.bilibili.com/bangumi/play/ep1;x",
        ] {
            assert_eq!(t(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_list_links() {
        let l = |s: &str| link(&Url::parse(s).unwrap());
        let (id, mid) = ("12".to_owned(), "34".to_owned());
        let season = Some(Link::Season { id: id.clone(), mid: mid.clone() });
        let series = Some(Link::Series { id: id.clone(), mid: mid.clone() });
        let either = Some(Link::SeasonOrSeries { id: id.clone(), mid });
        let fav = Some(Link::Favourites(id));
        for (url, want) in [
            ("https://space.bilibili.com/34/lists/12?type=season", &season),
            ("https://space.bilibili.com/34/channel/collectiondetail?sid=12", &season),
            ("https://space.bilibili.com/34/favlist?fid=12&ftype=collect&ctype=21", &season),
            ("https://space.bilibili.com/34/lists/12?type=series", &series),
            ("https://space.bilibili.com/34/channel/seriesdetail?sid=12", &series),
            ("https://space.bilibili.com/34/lists?sid=12", &either),
            ("https://www.bilibili.com/list/34?sid=12&oid=9&bvid=BV1Fb4111732", &either),
            ("https://space.bilibili.com/34/favlist?fid=12&ftype=create", &fav),
            ("https://www.bilibili.com/list/ml12", &fav),
            ("https://www.bilibili.com/zh-Hant/list/ml12", &fav),
            ("https://www.bilibili.com/zh-Hant/list/34?sid=12", &either),
            ("https://www.bilibili.com/medialist/detail/ml12?type=3", &fav),
            ("https://space.bilibili.com/34", &None),
            ("https://space.bilibili.com/34/favlist", &None),
            ("https://www.bilibili.com/list/34", &None),
            ("https://www.bilibili.com/list/ml1%262", &None),
            ("https://live.bilibili.com/34", &None),
        ] {
            assert_eq!(&l(url), want, "{url}");
        }
        assert_eq!(
            l("https://www.bilibili.com/video/BV1Fb4111732?p=1&share_source=copy"),
            Some(Link::Video { bv: "BV1Fb4111732".into(), page: None })
        );
        assert_eq!(
            l("https://www.bilibili.com/video/BV1Fb4111732?p=3"),
            Some(Link::Video { bv: "BV1Fb4111732".into(), page: Some(3) })
        );
    }

    #[test]
    fn names_parts() {
        assert_eq!(part_title("Concert", "02 Paper Lanterns", 2), "02 Paper Lanterns");
        for empty in ["", "P2", "2"] {
            assert_eq!(part_title("Concert", empty, 2), "Concert P2");
        }
    }

    mod lists {
        use super::super::*;
        use crate::sources::{ResolveEvent, ResolveOptions, Resolved, Sources};
        use crate::{Tools, ToolsOptions};
        use serde_json::json;
        use std::sync::Mutex;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        fn bv(n: usize) -> String {
            format!("BV1{n:09}")
        }

        fn entry(n: usize) -> Value {
            json!({"bvid": bv(n), "title": format!("Song {n}"), "duration": 200, "pic": "//i0.hdslb.com/a.jpg", "state": 0, "stat": {"view": n}})
        }

        /// Invented answers in the shape of the public API.
        fn answer(path: &str) -> Value {
            let url = Url::parse(&format!("http://x{path}")).unwrap();
            let q = |k: &str| {
                url.query_pairs()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_default()
            };
            let n = |k: &str| q(k).parse::<usize>().unwrap_or(0);
            let ok = |d: Value| json!({"code": 0, "message": "OK", "data": d});
            let slice = |total: usize, page: usize, size: usize| {
                (page - 1) * size..(page * size).min(total)
            };
            match url.path() {
                "/" => json!({}),
                "/x/web-interface/view" => {
                    let id = q("bvid");
                    let mut d = json!({"bvid": id, "title": "Concert", "duration": 600, "pic": "http://i0.hdslb.com/c.jpg", "state": 0, "stat": {"view": 9}, "owner": {"name": "Mara", "mid": 34}, "pages": [{"page": 1, "part": "x", "duration": 600}]});
                    if id == bv(900) {
                        d["pages"] = (1..=250).map(|p| json!({"page": p, "part": if p == 2 { "Paper Lanterns".into() } else { format!("P{p}") }, "duration": p})).collect();
                    } else if id == bv(901) {
                        d["ugc_season"] =
                            json!({"id": 12, "mid": 34, "title": "Covers", "ep_count": 130});
                    } else if id == bv(902) {
                        return json!({"code": 62002, "message": "稿件不可见"});
                    }
                    ok(d)
                }
                "/x/polymer/web-space/seasons_archives_list" => match q("season_id").as_str() {
                    "12" => ok(
                        json!({"archives": slice(130, n("page_num"), 100).map(entry).collect::<Vec<_>>(), "meta": {"name": "合集·Covers", "mid": 34}, "page": {"total": 130}}),
                    ),
                    // Somebody else's season with the number of a series of ours.
                    "13" => ok(
                        json!({"archives": [entry(700)], "meta": {"name": "合集·Other", "mid": 99}, "page": {"total": 1}}),
                    ),
                    _ => ok(json!({"archives": [], "page": {"total": 0}})),
                },
                "/x/series/series" => ok(json!({"meta": {"name": "Old songs"}})),
                "/x/series/archives" => ok(
                    json!({"archives": if q("series_id") == "13" { json!([entry(800), entry(801)]) } else { Value::Null }, "page": {"total": 2}}),
                ),
                "/x/v3/fav/resource/list" => match q("media_id").as_str() {
                    "1" => ok(Value::Null),
                    id => {
                        let total = if id == "5" { 535 } else { 45 };
                        let medias: Vec<_> = slice(total, n("pn"), n("ps"))
                            .map(|i| json!({"bvid": bv(i), "type": 2, "attr": if i == 3 { 9 } else { 0 }, "title": if i == 3 { "已失效视频".into() } else { format!("Fav {i}") }, "duration": 100, "cover": "http://i0.hdslb.com/f.jpg", "upper": {"name": "Someone"}, "cnt_info": {"play": 5}}))
                            .collect();
                        ok(
                            json!({"info": {"title": "Tomorrow", "media_count": total}, "medias": medias, "has_more": n("pn") * n("ps") < total}),
                        )
                    }
                },
                p => panic!("unexpected request {p}"),
            }
        }

        async fn resolve(
            text: &str,
            opts: &ResolveOptions,
        ) -> (Result<Resolved>, Vec<ResolveEvent>) {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", l.local_addr().unwrap());
            tokio::spawn(async move {
                while let Ok((mut s, _)) = l.accept().await {
                    tokio::spawn(async move {
                        let mut buf = vec![0; 16384];
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let body = answer(text.split(' ').nth(1).unwrap()).to_string();
                        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                    });
                }
            });
            let dir = tempfile::tempdir().unwrap();
            let mut s = Sources::new(
                Tools::new(dir.path().join("t"), ToolsOptions::default()).unwrap(),
                MediaCache::open(dir.path().join("c")).unwrap(),
                SourceConfig::default(),
            )
            .unwrap();
            (s.bilibili.front, s.bilibili.api) = (format!("{base}/"), base);
            let events = Mutex::new(Vec::new());
            let r = s.resolve(text, opts, &|e| events.lock().unwrap().push(e)).await;
            (r, events.into_inner().unwrap())
        }

        #[tokio::test]
        async fn opens_every_kind_of_list() {
            let text = format!(
                "分P {}\n合集 https://space.bilibili.com/34/lists/12?type=season\n系列 https://www.bilibili.com/list/34?sid=13\n收藏 https://space.bilibili.com/34/favlist?fid=6\n私人 https://www.bilibili.com/list/ml1",
                bv(900)
            );
            let (r, events) = resolve(&text, &ResolveOptions::default()).await;
            let r = r.unwrap();
            let l = &r.links;
            assert_eq!(
                (l[0].title.as_deref(), l[0].total, l[0].found, l[0].truncated),
                (Some("Concert"), Some(250), 200, true)
            );
            assert_eq!(
                (r.hits[0].external_id.as_str(), r.hits[0].title.as_str()),
                (bv(900).as_str(), "Concert P1")
            );
            assert_eq!(
                (r.hits[1].external_id.clone(), r.hits[1].title.as_str(), r.hits[1].duration_ms),
                (format!("{}_p2", bv(900)), "Paper Lanterns", Some(2000))
            );
            assert!(r.hits[1].url.ends_with("?p=2"));

            assert_eq!(
                (l[1].title.as_deref(), l[1].total, l[1].truncated),
                (Some("Covers"), Some(130), false)
            );
            assert_eq!(
                (l[2].title.as_deref(), l[2].found),
                (Some("Old songs"), 2),
                "not the other person's season"
            );
            assert_eq!((l[3].title.as_deref(), l[3].unavailable), (Some("Tomorrow"), 1));
            // 45 favourites, of which 44 are also in the collection; whichever came first keeps
            // them.
            assert_eq!(l[1].found + l[3].found, 130);
            assert_eq!(l[1].duplicates + l[3].duplicates, 44);
            assert_eq!(l[4].error.as_ref().unwrap().code, ErrorCode::NotFound);
            assert_eq!((r.hits.len(), r.unavailable, r.truncated), (332, 1, true));
            assert!(r.hits.iter().any(|h| h.title == "Song 100"
                && h.uploader == "Mara"
                && h.thumbnail.as_deref() == Some("https://i0.hdslb.com/a.jpg")));
            let sent = events.iter().filter(|e| matches!(e, ResolveEvent::Hit { .. })).count();
            assert_eq!(
                (
                    sent,
                    events.iter().filter(|e| matches!(e, ResolveEvent::LinkDone { .. })).count()
                ),
                (332, 5)
            );
            assert!(matches!(events[0], ResolveEvent::Started { links: 5 }));
        }

        #[tokio::test]
        async fn one_video_stays_one_video() {
            let (r, _) = resolve(
                &format!("https://www.bilibili.com/video/{}?p=2 {} {}", bv(900), bv(901), bv(902)),
                &ResolveOptions::default(),
            )
            .await;
            let r = r.unwrap();
            assert_eq!(
                r.hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
                ["Paper Lanterns", "Concert"]
            );
            assert_eq!(r.links[0].part_of.as_ref().unwrap().count, Some(250));
            let season = r.links[1].part_of.as_ref().unwrap();
            assert_eq!(
                (season.title.as_deref(), season.url.as_str(), season.count),
                (Some("Covers"), "https://space.bilibili.com/34/lists/12?type=season", Some(130))
            );
            assert_eq!(r.links[2].error.as_ref().unwrap().code, ErrorCode::NotFound);
        }

        #[tokio::test]
        async fn long_favourites_are_cut() {
            let (r, _) =
                resolve("https://www.bilibili.com/list/ml5", &ResolveOptions::default()).await;
            let r = r.unwrap();
            assert_eq!(
                (r.hits.len(), r.unavailable, r.links[0].total, r.truncated),
                (199, 1, Some(535), true)
            );
            let (r, _) = resolve(
                "https://www.bilibili.com/list/ml5",
                &ResolveOptions { per_list: 50, ..Default::default() },
            )
            .await;
            assert_eq!(r.unwrap().hits.len(), 49);
        }
    }

    #[test]
    fn reads_search_results() {
        let v = serde_json::json!({"code": 0, "data": {"result": [
            {"type": "ketang", "title": "ad"},
            {"type": "video", "bvid": "BV1Fb4111732", "title": "【<em class=\"keyword\">Big</em>】a &amp; b &lt;3", "author": "x", "duration": "10:35", "pic": "//i0.hdslb.com/a.jpg", "play": 12}
        ]}});
        check_answer(&v).unwrap();
        let h = search_hits(&v["data"], 5);
        assert_eq!(
            (h.len(), h[0].title.as_str(), h[0].duration_ms, h[0].thumbnail.as_deref()),
            (1, "【Big】a & b <3", Some(635_000), Some("https://i0.hdslb.com/a.jpg"))
        );
        assert_eq!(
            check_answer(&serde_json::json!({"code": -412})).unwrap_err().code,
            ErrorCode::RateLimited
        );
        assert_eq!(
            check_answer(&serde_json::json!({"code": 0, "data": {"v_voucher": "x"}}))
                .unwrap_err()
                .code,
            ErrorCode::RateLimited
        );
        assert_eq!(
            (clock_ms("1:02:03"), clock_ms("83:5"), clock_ms("x")),
            (Some(3_723_000), Some(4_985_000), None)
        );
    }
}
