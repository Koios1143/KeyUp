//! Turns pasted text into songs that can be queued: finds every link and opens playlists.

use super::ytdlp::media_info;
use super::{MediaInfo, Sources, bilibili, servers, youtube};
use crate::error::{MediaError, Result};
use crate::net::{host_is, parse_web_url};
use futures_util::StreamExt;
use kara_core::{ApiError, Platform, SearchHit};
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Entries read from one playlist.
pub const MAX_PER_LIST: usize = 200;
/// Links read from one paste.
pub const MAX_LINKS: usize = 100;
/// Songs returned for one paste.
pub const MAX_TOTAL: usize = 1000;
const MAX_TEXT: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct ResolveOptions {
    /// At most [`MAX_PER_LIST`].
    pub per_list: usize,
    pub cancel: CancellationToken,
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self { per_list: MAX_PER_LIST, cancel: CancellationToken::new() }
    }
}

/// A list that can be opened by resolving `url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListRef {
    pub title: Option<String>,
    pub url: String,
    pub count: Option<usize>,
}

/// What became of one link.
#[derive(Debug, Clone, Serialize)]
pub struct LinkReport {
    /// As written in the text.
    pub url: String,
    pub is_list: bool,
    /// Name of the playlist or multi-part video.
    pub title: Option<String>,
    /// Entries in the list, when the site says so.
    pub total: Option<usize>,
    pub found: usize,
    /// Deleted, private or live entries that were left out.
    pub unavailable: usize,
    /// Entries already returned for this paste.
    pub duplicates: usize,
    /// There is more than was read.
    pub truncated: bool,
    /// The link names one video that was opened from inside this list. Only the video is returned.
    pub part_of: Option<ListRef>,
    pub error: Option<ApiError>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // one per link
pub enum ResolveEvent {
    /// Sent first. `link` in later events counts from 0.
    Started {
        links: usize,
    },
    /// Several links are read at once, so their hits may be mixed.
    Hit {
        link: usize,
        hit: Box<SearchHit>,
    },
    LinkDone {
        link: usize,
        report: LinkReport,
    },
}

pub type ResolveFn<'a> = dyn Fn(ResolveEvent) + Send + Sync + 'a;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Resolved {
    /// Without duplicates, in the order of the text and of each list.
    pub hits: Vec<SearchHit>,
    pub links: Vec<LinkReport>,
    pub unavailable: usize,
    /// A list was cut, or there were too many links or songs.
    pub truncated: bool,
}

/// Collects what one link yields. A retry starts again from the top, so already sent hits are not
/// sent twice.
pub(crate) struct Sink<'a> {
    link: usize,
    pub per_list: usize,
    pub cancel: &'a CancellationToken,
    all: &'a Mutex<Collected>,
    on: &'a ResolveFn<'a>,
    state: Mutex<(LinkReport, HashSet<String>)>,
}

#[derive(Default)]
struct Collected {
    /// Which link brought each song.
    owner: HashMap<(Platform, String), usize>,
    hits: Vec<(usize, SearchHit)>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sink<'_> {
    pub fn restart(&self) {
        let mut s = lock(&self.state);
        (s.0.found, s.0.unavailable, s.0.duplicates, s.0.truncated) = (0, 0, 0, false);
        s.1.clear();
    }

    pub fn list(&self, title: Option<&str>, total: Option<usize>) {
        let r = &mut lock(&self.state).0;
        r.is_list = true;
        r.title =
            title.map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).or(r.title.take());
        r.total = total.or(r.total);
        if total.is_some_and(|t| t > self.per_list) {
            r.truncated = true;
        }
    }

    pub fn truncated(&self) {
        lock(&self.state).0.truncated = true;
    }

    pub fn part_of(&self, list: Option<ListRef>) {
        lock(&self.state).0.part_of = list;
    }

    /// `None` is an entry that exists but cannot be played.
    pub fn add(&self, hit: Option<SearchHit>) {
        if self.cancel.is_cancelled() {
            return;
        }
        let mut s = lock(&self.state);
        let Some(hit) = hit else {
            s.0.unavailable += 1;
            return;
        };
        if !s.1.insert(hit.external_id.clone()) {
            s.0.duplicates += 1;
            return;
        }
        let mut all = lock(self.all);
        let key = (hit.platform, hit.external_id.clone());
        match all.owner.get(&key) {
            Some(l) if *l == self.link => s.0.found += 1,
            Some(_) => s.0.duplicates += 1,
            None if all.hits.len() >= MAX_TOTAL => s.0.truncated = true,
            None => {
                all.owner.insert(key, self.link);
                all.hits.push((self.link, hit.clone()));
                s.0.found += 1;
                // Sent while locked, so events keep the order of the list.
                (self.on)(ResolveEvent::Hit { link: self.link, hit: Box::new(hit) });
            }
        }
    }
}

pub(crate) fn hit_from_info(i: MediaInfo) -> SearchHit {
    SearchHit {
        platform: i.platform,
        external_id: i.external_id,
        url: i.url,
        title: i.title,
        uploader: i.uploader,
        duration_ms: i.duration_ms,
        thumbnail: i.thumbnail,
        views: i.views,
        song_id: None,
        album: i.album,
        list: None,
    }
}

pub(crate) fn hit_from_json(
    v: &serde_json::Value,
    platform: Platform,
    id: String,
    url: String,
) -> Result<SearchHit> {
    if v["is_live"] == true || matches!(v["live_status"].as_str(), Some("is_live" | "is_upcoming"))
    {
        return Err(MediaError::unsupported("live streams cannot be imported"));
    }
    Ok(hit_from_info(MediaInfo { external_id: id, url, ..media_info(v, platform) }))
}

static START: LazyLock<Regex> = LazyLock::new(|| {
    let hosts = r"(?:[a-z0-9-]+\.)*(?:youtube\.com|youtu\.be|bilibili\.com|b23\.tv)/";
    Regex::new(&format!(r"(?i)https?://|library://|{hosts}|bv1[a-z0-9]{{9}}"))
        .expect("link pattern")
});

/// Every link in a text, in order and without exact repeats. Links need no separator between them
/// and may touch Chinese text. Bare "BV1…" ids count too.
pub fn find_links(text: &str) -> Vec<String> {
    let mut starts: Vec<usize> = Vec::new();
    let mut from = 0;
    while let Some(m) = START.find_at(text, from) {
        let before = text[..m.start()].chars().next_back();
        let scheme = m.as_str().ends_with("://");
        // "…?url=https://…" and "web/2020/https://…" are single links; a word before a bare host is
        // not a link.
        let inside = if scheme {
            matches!(before, Some('=' | '/'))
        } else {
            before.is_some_and(|c| c.is_ascii_alphanumeric() || "/.-_@=%:?&#+~".contains(c))
        };
        let id_goes_on = !scheme
            && !m.as_str().ends_with('/')
            && text[m.end()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        if !inside && !id_goes_on {
            starts.push(m.start());
        }
        from = m.end();
    }
    let mut out: Vec<String> = Vec::new();
    for (i, &a) in starts.iter().enumerate() {
        let rest = &text[a..starts.get(i + 1).copied().unwrap_or(text.len())];
        let end = rest
            .find(|c: char| c.is_whitespace() || c.is_control() || "<>\"'`|\\{}^".contains(c))
            .unwrap_or(rest.len());
        let mut link = &rest[..end];
        // These sites only use ASCII; elsewhere letters may be part of the address, CJK punctuation
        // is not.
        let known = servers::is_address(link)
            || START.find(link).is_some_and(|m| !m.as_str().ends_with("://"))
            || parse_web_url(link).is_ok_and(|u| {
                ["youtube.com", "youtu.be", "bilibili.com", "b23.tv"].iter().any(|d| host_is(&u, d))
            });
        let stop = |c: char| !c.is_ascii() && (known || !c.is_alphanumeric());
        link = &link[..link.find(stop).unwrap_or(link.len())];
        loop {
            let open = |o: char, c: char| {
                link.ends_with(c) && link.matches(c).count() > link.matches(o).count()
            };
            if link.ends_with(['.', ',', ';', ':', '!', '?', '*', '~', '&'])
                || open('(', ')')
                || open('[', ']')
            {
                link = &link[..link.len() - 1];
            } else {
                break;
            }
        }
        let link = link.replace("&amp;", "&");
        if !link.is_empty() && !link.ends_with("://") && !out.contains(&link) {
            out.push(link);
        }
    }
    out
}

enum Target {
    Youtube(youtube::Target),
    Bilibili(bilibili::Link),
    Server(String),
    Other(String),
}

impl Target {
    fn key(&self) -> String {
        match self {
            Self::Youtube(t) => format!("{t:?}"),
            Self::Bilibili(t) => format!("{t:?}"),
            Self::Server(u) | Self::Other(u) => u.clone(),
        }
    }
}

impl Sources {
    /// Finds every link in `text` and lists the songs behind it. Playlists, collections, public
    /// favourites and multi-part videos are opened. A link to one video inside a list gives that
    /// video and names the list in [`LinkReport::part_of`]. Problems with single links are reported
    /// there too; the call itself only fails when cancelled, when the text is too long or when
    /// tools have to be installed first.
    pub async fn resolve(
        &self,
        text: &str,
        opts: &ResolveOptions,
        on: &ResolveFn<'_>,
    ) -> Result<Resolved> {
        if text.len() > MAX_TEXT {
            return Err(MediaError::invalid("text is too long"));
        }
        let mut links = find_links(text);
        let ignored = links.len() > MAX_LINKS;
        links.truncate(MAX_LINKS);
        on(ResolveEvent::Started { links: links.len() });

        let all = Mutex::new(Collected::default());
        let seen = Mutex::new(HashSet::new());
        let work = async {
            let mut reports: Vec<(usize, LinkReport)> =
                futures_util::stream::iter(links.into_iter().enumerate())
                    .map(|(link, url)| {
                        let report = LinkReport {
                            url: url.clone(),
                            is_list: false,
                            title: None,
                            total: None,
                            found: 0,
                            unavailable: 0,
                            duplicates: 0,
                            truncated: false,
                            part_of: None,
                            error: None,
                        };
                        let sink = Sink {
                            link,
                            per_list: opts.per_list.clamp(1, MAX_PER_LIST),
                            cancel: &opts.cancel,
                            all: &all,
                            on,
                            state: Mutex::new((report, HashSet::new())),
                        };
                        let seen = &seen;
                        async move {
                            let result = self.open(&url, &sink, seen).await;
                            let mut report = lock(&sink.state).0.clone();
                            report.error = result.err().map(Into::into);
                            if !opts.cancel.is_cancelled() {
                                on(ResolveEvent::LinkDone { link, report: report.clone() });
                            }
                            (link, report)
                        }
                    })
                    .buffer_unordered(6)
                    .collect()
                    .await;
            reports.sort_by_key(|r| r.0);
            reports
        };
        // Child processes stop by themselves; the short wait lets them clean up.
        let reports: Vec<(usize, LinkReport)> = tokio::select! {
            r = work => r,
            () = async { opts.cancel.cancelled().await; tokio::time::sleep(Duration::from_secs(1)).await } => return Err(MediaError::cancelled()),
        };
        if opts.cancel.is_cancelled() {
            return Err(MediaError::cancelled());
        }
        if let Some(e) = reports
            .iter()
            .filter_map(|r| r.1.error.as_ref())
            .find(|e| e.code == kara_core::ErrorCode::ToolsMissing)
        {
            return Err(MediaError {
                items: e.items.clone(),
                ..MediaError::new(e.code, e.message.clone())
            });
        }
        let mut hits = all.into_inner().unwrap_or_else(|e| e.into_inner()).hits;
        hits.sort_by_key(|h| h.0);
        let links: Vec<LinkReport> = reports.into_iter().map(|r| r.1).collect();
        Ok(Resolved {
            unavailable: links.iter().map(|l| l.unavailable).sum(),
            truncated: ignored || links.iter().any(|l| l.truncated),
            hits: hits.into_iter().map(|h| h.1).collect(),
            links,
        })
    }

    async fn open(&self, raw: &str, sink: &Sink<'_>, seen: &Mutex<HashSet<String>>) -> Result<()> {
        let target = if bilibili::is_bv(raw) {
            Target::Bilibili(
                self.bilibili.link(&format!("https://www.bilibili.com/video/{raw}")).await?,
            )
        } else if servers::is_address(raw) {
            Target::Server(raw.to_owned())
        } else {
            let url = parse_web_url(raw)?;
            if youtube::is_ours(&url) {
                Target::Youtube(youtube::target(&url)?)
            } else if bilibili::is_ours(&url) {
                Target::Bilibili(self.bilibili.link(raw).await?)
            } else {
                Target::Other(url.into())
            }
        };
        if !lock(seen).insert(target.key()) {
            lock(&sink.state).0.duplicates = 1;
            return Ok(());
        }
        match target {
            Target::Youtube(t) => self.youtube.open(&t, sink).await,
            Target::Bilibili(t) => self.bilibili.open(&t, sink).await,
            Target::Server(u) => self.servers.open(&u, sink).await,
            Target::Other(u) => {
                let info = super::MediaSource::probe(&*self.generic, &u).await?;
                sink.add(Some(hit_from_info(info)));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_in_messy_text() {
        let f = |s: &str| find_links(s);
        let y = "https://youtu.be/aaaaaaaaaa1";
        let b = "https://b23.tv/AbCd123";
        for (text, want) in [
            ("https://youtu.be/aaaaaaaaaa1\r\nhttps://b23.tv/AbCd123", vec![y, b]),
            (
                "https://youtu.be/aaaaaaaaaa1,https://b23.tv/AbCd123;https://youtu.be/aaaaaaaaaa1",
                vec![y, b],
            ),
            ("https://youtu.be/aaaaaaaaaa1https://b23.tv/AbCd123", vec![y, b]),
            ("【明天要唱-哔哩哔哩】 https://b23.tv/AbCd123复制打开", vec![b]),
            ("先唱這首：https://youtu.be/aaaaaaaaaa1，然後https://b23.tv/AbCd123。", vec![y, b]),
            ("[song](https://youtu.be/aaaaaaaaaa1) and <https://b23.tv/AbCd123|x>", vec![y, b]),
            ("https://youtu.be/aaaaaaaaaa1、https://b23.tv/AbCd123　!", vec![y, b]),
            ("youtu.be/aaaaaaaaaa1 b23.tv/AbCd123", vec!["youtu.be/aaaaaaaaaa1", "b23.tv/AbCd123"]),
            ("看BV1Fb4111732和BV1Fb41117321 xBV1Fb4111732", vec!["BV1Fb4111732"]),
            (
                "https://www.bilibili.com/video/BV1Fb4111732/?p=2&amp;t=3",
                vec!["https://www.bilibili.com/video/BV1Fb4111732/?p=2&t=3"],
            ),
            (
                "https://web.archive.org/web/2020/https://a.org/x_(y) https://a.org/音樂。",
                vec!["https://web.archive.org/web/2020/https://a.org/x_(y)", "https://a.org/音樂"],
            ),
            ("HTTPS://YOUTU.BE/aaaaaaaaaa1", vec!["HTTPS://YOUTU.BE/aaaaaaaaaa1"]),
            ("me@youtube.com/ notyoutube.com/x https:// 夜曲 周杰倫", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(f(text), want, "{text}");
        }
    }

    #[test]
    fn odd_text_does_not_panic() {
        for s in [
            "https://",
            "https://é",
            "https://\u{200b}",
            "ＨＴＴＰＳ://x",
            "https://a.b/🎤)",
            "bv1",
            "BV1Fb411173\u{301}",
            "https://.,;",
        ] {
            find_links(s);
            find_links(&s.repeat(3));
        }
    }
}
