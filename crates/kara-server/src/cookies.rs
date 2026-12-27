//! Sign-in state used to download videos, one file per website, in `cookies/` under the data
//! folder. The content amounts to a sign-in, so it is never returned or included in backups.
use crate::{
    error::{ApiResult, AppError},
    tls::write_private,
};
use kara_core::Platform;
use std::path::{Path, PathBuf};

/// The websites whose cookies can be imported, their domains, and the cookies that indicate being
/// signed in.
const SITES: [(Platform, &str, &str, &[&str]); 2] = [
    (
        Platform::Youtube,
        "youtube",
        "youtube.com",
        &["LOGIN_INFO", "__Secure-3PSID", "__Secure-1PSID", "SID"],
    ),
    (Platform::Bilibili, "bilibili", "bilibili.com", &["SESSDATA"]),
];

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Cookies {
    pub platform: Platform,
    /// When it was imported, null when not imported.
    pub added_at: Option<f64>,
    /// The file contains sign-in information. false for a file exported without being signed in.
    pub signed_in: bool,
    /// Expiry of the sign-in information. The website may invalidate it earlier.
    pub expires_at: Option<f64>,
}

struct Kept {
    text: String,
    signed_in: bool,
    expires_at: Option<f64>,
}
/// Keeps only this website's cookies. Browser extensions often export all sites into one file.
fn keep(all: &str, domain: &str, login: &[&str]) -> Option<Kept> {
    let mut k =
        Kept { text: "# Netscape HTTP Cookie File\n".into(), signed_in: false, expires_at: None };
    let mut n = 0;
    for line in all.trim_start_matches('\u{feff}').lines() {
        let body = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        let f: Vec<&str> = body.split('\t').collect();
        if body.starts_with('#') || f.len() != 7 {
            continue;
        }
        let host = f[0].trim_start_matches('.').to_ascii_lowercase();
        if host != domain && !host.strip_suffix(domain).is_some_and(|h| h.ends_with('.')) {
            continue;
        }
        if login.contains(&f[5]) && !f[6].trim().is_empty() {
            k.signed_in = true;
            // 0 means it expires when the browser closes, so there is no expiry to show.
            if let Some(t) = f[4].parse::<f64>().ok().filter(|t| *t > 0.0) {
                k.expires_at = Some(k.expires_at.map_or(t * 1000.0, |x| x.max(t * 1000.0)))
            }
        }
        k.text.push_str(line);
        k.text.push('\n');
        n += 1;
    }
    (n > 0).then_some(k)
}

fn site(
    id: &str,
) -> ApiResult<&'static (Platform, &'static str, &'static str, &'static [&'static str])> {
    SITES.iter().find(|s| s.1 == id).ok_or_else(|| AppError::not_found("platform"))
}
fn file(data: &Path, id: &str) -> PathBuf {
    data.join("cookies").join(format!("{id}.txt"))
}

pub fn list(data: &Path) -> Vec<Cookies> {
    SITES
        .iter()
        .map(|(platform, id, domain, login)| {
            let f = file(data, id);
            let added = std::fs::metadata(&f)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as f64);
            let k = std::fs::read_to_string(&f).ok().and_then(|t| keep(&t, domain, login));
            Cookies {
                platform: *platform,
                added_at: added,
                signed_in: k.as_ref().is_some_and(|k| k.signed_in),
                expires_at: k.and_then(|k| k.expires_at),
            }
        })
        .collect()
}
pub fn save(data: &Path, id: &str, body: &[u8]) -> ApiResult<()> {
    let (_, id, domain, login) = site(id)?;
    let k = keep(&String::from_utf8_lossy(body), domain, login).ok_or_else(|| {
        AppError::invalid(format!(
            "no cookies for {domain} in this file, a cookies.txt in Netscape format is needed"
        ))
    })?;
    std::fs::create_dir_all(data.join("cookies"))?;
    Ok(write_private(&file(data, id), k.text.as_bytes())?)
}
pub fn remove(data: &Path, id: &str) -> ApiResult<()> {
    match std::fs::remove_file(file(data, site(id)?.1)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cookies_of_the_site_are_kept() {
        let d = std::env::temp_dir().join(crate::util::new_id());
        let all = "\u{feff}# Netscape HTTP Cookie File\r\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t2000000000\tLOGIN_INFO\tfake\r\n.youtube.com\tTRUE\t/\tTRUE\t0\tPREF\tx\r\nnotyoutube.com\tFALSE\t/\tFALSE\t0\tSID\tother\r\n.bank.example\tTRUE\t/\tTRUE\t0\tsession\tsecret\r\n.bilibili.com\tTRUE\t/\tFALSE\t0\tbuvid3\ty\r\n";
        save(&d, "youtube", all.as_bytes()).unwrap();
        let kept = std::fs::read_to_string(d.join("cookies/youtube.txt")).unwrap();
        assert!(
            kept.contains("LOGIN_INFO")
                && kept.contains("PREF")
                && !kept.contains("secret")
                && !kept.contains("other")
                && !kept.contains("bilibili")
        );
        save(&d, "bilibili", all.as_bytes()).unwrap();
        let l = list(&d);
        assert!(l[0].signed_in && l[0].expires_at == Some(2e12) && l[0].added_at.is_some());
        assert!(!l[1].signed_in && l[1].added_at.is_some());
        remove(&d, "youtube").unwrap();
        remove(&d, "youtube").unwrap();
        assert!(list(&d)[0].added_at.is_none());
        assert!(
            save(&d, "youtube", b"{\"json\": true}").is_err()
                && save(&d, "../x", all.as_bytes()).is_err()
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
