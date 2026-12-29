//! Requests to configured servers. Every request goes to the origin the owner entered, nothing is
//! sent on to another one, and every answer has a size and a time limit.

use crate::error::{MediaError, Result};
use crate::net::USER_AGENT;
use kara_core::ErrorCode;
use reqwest::{Client, RequestBuilder, Response, Url, header, redirect::Policy};
use serde_json::Value;
use std::time::Duration;

const MAX_JSON: usize = 8 << 20;
const JSON_TIME: Duration = Duration::from_secs(20);
const MAX_REDIRECTS: usize = 3;

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// Goes straight to the server: these are usually at home, where a proxy cannot reach them.
pub(super) fn client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .no_proxy()
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(30))
        .redirect(Policy::custom(|a| {
            let stays = a.previous().last().is_some_and(|p| same_origin(p, a.url()));
            if stays && a.previous().len() <= MAX_REDIRECTS { a.follow() } else { a.stop() }
        }))
        .build()
        .map_err(MediaError::from)
}

/// The address of a server as people type or copy it, without the path of its web page.
pub(super) fn base(raw: &str) -> Result<Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 500 || raw.chars().any(|c| c.is_control()) {
        return Err(MediaError::invalid("malformed server address"));
    }
    let mut url = if raw.contains("://") {
        Url::parse(raw)
    } else {
        // Names on the internet have certificates, addresses at home rarely do.
        let host = raw.split('/').next().unwrap_or_default();
        let public = host.contains('.')
            && !host.contains(':')
            && !host.ends_with(".local")
            && !host.ends_with(".lan")
            && host.parse::<std::net::IpAddr>().is_err();
        Url::parse(&format!("{}://{raw}", if public { "https" } else { "http" }))
    }
    .map_err(|_| MediaError::invalid("malformed server address"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(MediaError::invalid("a server address starts with http or https"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(MediaError::invalid("the server address must not contain a sign-in"));
    }
    url.set_query(None);
    url.set_fragment(None);
    let mut path: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    if let Some(i) = path.iter().position(|s| matches!(*s, "web" | "app" | "rest")) {
        path.truncate(i);
    }
    let path = path.join("/");
    url.set_path(&path);
    Ok(url)
}

/// `base` plus path segments, which are escaped.
pub(super) fn at(base: &Url, path: &[&str], query: &[(&str, &str)]) -> Result<Url> {
    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|()| MediaError::invalid("malformed server address"))?
        .pop_if_empty()
        .extend(path);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// A path the server gave us, which must stay on that server.
pub(super) fn below(base: &Url, path: &str) -> Result<Url> {
    let odd = || MediaError::new(ErrorCode::SourceUnavailable, "the server sent an odd path");
    if !path.starts_with('/')
        || path.contains("//")
        || path.contains("..")
        || path.contains(['\\', '?', '#'])
        || path.chars().any(char::is_control)
    {
        return Err(odd());
    }
    let mut url = base.clone();
    url.set_path(&format!("{}{path}", base.path().trim_end_matches('/')));
    if same_origin(&url, base) { Ok(url) } else { Err(odd()) }
}

/// Where a plain http server sends everybody: the same place with https.
pub(super) fn upgraded(asked: &Url, base: &Url, res: &Response) -> Option<Url> {
    let to = res.headers().get(header::LOCATION)?.to_str().ok()?;
    let to = asked.join(to).ok()?;
    if !res.status().is_redirection()
        || base.scheme() != "http"
        || to.scheme() != "https"
        || to.host_str() != base.host_str()
        || to.path() != asked.path()
    {
        return None;
    }
    let mut new = base.clone();
    new.set_scheme("https").ok()?;
    new.set_port(to.port()).ok()?;
    Some(new)
}

fn says(e: &dyn std::error::Error, words: &[&str]) -> bool {
    let mut next = Some(e);
    while let Some(e) = next {
        let text = e.to_string().to_ascii_lowercase();
        if words.iter().any(|w| text.contains(w)) {
            return true;
        }
        next = e.source();
    }
    false
}

pub(super) fn failed(e: reqwest::Error) -> MediaError {
    let code = if says(&e, &["certificate"]) {
        ErrorCode::MusicServerCertificate
    } else {
        ErrorCode::MusicServerOffline
    };
    MediaError::new(code, format!("music server: {}", e.without_url()))
}

pub(super) async fn send(req: RequestBuilder) -> Result<Response> {
    let res = req.send().await.map_err(failed)?;
    let s = res.status();
    let code = match s.as_u16() {
        200..=299 => return Ok(res),
        401 => ErrorCode::MusicServerLogin,
        403 => ErrorCode::MusicServerDenied,
        404 | 410 => ErrorCode::NotFound,
        429 => ErrorCode::RateLimited,
        502..=504 => ErrorCode::MusicServerOffline,
        // Another origin, or going round in circles.
        300..=399 => ErrorCode::MusicServerKind,
        _ => ErrorCode::SourceUnavailable,
    };
    Err(MediaError::new(code, format!("music server: HTTP {}", s.as_u16())))
}

/// The whole body, at most `limit` bytes.
pub(super) async fn bytes(req: RequestBuilder, limit: usize) -> Result<Vec<u8>> {
    use futures_util::StreamExt;
    let work = async {
        let res = send(req).await?;
        let big =
            || MediaError::new(ErrorCode::SourceUnavailable, "music server: answer too large");
        if res.content_length().is_some_and(|n| n > limit as u64) {
            return Err(big());
        }
        let mut out = Vec::new();
        let mut body = res.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(failed)?;
            if out.len() + chunk.len() > limit {
                return Err(big());
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    };
    tokio::time::timeout(JSON_TIME, work).await.map_err(|_| {
        MediaError::new(ErrorCode::MusicServerOffline, "music server: no complete answer in time")
    })?
}

pub(super) async fn json(req: RequestBuilder) -> Result<Value> {
    let body = bytes(req.header(header::ACCEPT, "application/json"), MAX_JSON).await?;
    // The text of a parser error quotes the answer, so it is left out.
    serde_json::from_slice(&body)
        .map_err(|_| MediaError::new(ErrorCode::MusicServerKind, "music server: not JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_enter_them() {
        for (raw, want) in [
            ("http://nas:8096", "http://nas:8096/"),
            ("nas:8096", "http://nas:8096/"),
            ("192.168.1.5:4533", "http://192.168.1.5:4533/"),
            ("192.168.1.5", "http://192.168.1.5/"),
            ("music.example.com", "https://music.example.com/"),
            ("nas.local", "http://nas.local/"),
            (" https://example.com/jellyfin/ ", "https://example.com/jellyfin"),
            ("http://nas:8096/web/index.html#!/home.html", "http://nas:8096/"),
            ("https://example.com/jellyfin/web/#/home", "https://example.com/jellyfin"),
            ("http://nas:4533/app/#/album?x=1", "http://nas:4533/"),
            ("http://[::1]:32400/web", "http://[::1]:32400/"),
        ] {
            assert_eq!(base(raw).unwrap().as_str(), want, "{raw}");
        }
        for bad in ["", "ftp://nas", "file:///etc", "http://u:p@nas", "http://", "a\nb", "a b"] {
            assert!(base(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn paths_stay_on_the_server() {
        let b = base("http://nas:32400/plex").unwrap();
        assert_eq!(
            at(&b, &["Items", "a/b?c#d %", "x"], &[("q", "a&b=音")]).unwrap().as_str(),
            "http://nas:32400/plex/Items/a%2Fb%3Fc%23d%20%25/x?q=a%26b%3D%E9%9F%B3"
        );
        assert_eq!(
            below(&b, "/library/parts/1/2/a.flac").unwrap().as_str(),
            "http://nas:32400/plex/library/parts/1/2/a.flac"
        );
        for bad in ["http://evil/x", "//evil/x", "/../x", "x", "/a\\b", "/a?token=1", "@evil/"] {
            assert!(below(&b, bad).is_err(), "{bad}");
        }
    }
}
