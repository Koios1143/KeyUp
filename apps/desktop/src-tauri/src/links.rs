//! Things passed in from outside: `karaoke://` links and file paths. Any web page can trigger a
//! link, so links only open pages or prefill fields and never perform actions directly.
use std::path::{Path, PathBuf};
use url::Url;

pub const SCHEME: &str = "karaoke";
const PAGES: [(&str, &str); 7] = [
    ("songs", "/"),
    ("import", "/import"),
    ("room", "/room"),
    ("remote", "/remote"),
    ("stage", "/stage"),
    ("me", "/me"),
    ("settings", "/settings"),
];
/// The same extensions the server accepts (kara-server/src/api/imports.rs).
pub const MEDIA: [&str; 22] = [
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "wma", "aiff", "aif", "ape", "alac", "mp4",
    "mkv", "webm", "mov", "avi", "m4v", "ts", "flv", "mka", "weba",
];

/// An exported song file. The import page lists its content and imports it only after the user
/// confirms.
pub const ARCHIVE: &str = "kara";

/// `karaoke://options` opens the desktop app options.
pub fn is_options(u: &Url) -> bool {
    u.scheme() == SCHEME && u.host_str() == Some("options") && u.path().trim_matches('/').is_empty()
}

/// Converts to a path inside the UI; returns None if not recognized.
pub fn page(link: &str) -> Option<String> {
    let u = Url::parse(link).ok().filter(|u| u.scheme() == SCHEME)?;
    let word = |s: &str, max: usize| {
        (!s.is_empty()
            && s.len() <= max
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| s.to_string())
    };
    let arg = u.path().trim_matches('/');
    match u.host_str()? {
        "join" => word(arg, 8).map(|c| format!("/r/{c}")),
        "song" => word(arg, 64).map(|i| format!("/songs/{i}")),
        "import" if arg.is_empty() && u.query().is_some() => {
            let target = u.query_pairs().find(|(k, _)| k == "url")?.1.into_owned();
            Url::parse(&target).ok().filter(|t| matches!(t.scheme(), "http" | "https"))?;
            let q: String = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("url", &target)
                .finish();
            Some(format!("/import?{q}"))
        }
        "open" => PAGES.iter().find(|(n, _)| *n == arg).map(|(_, p)| p.to_string()),
        host if arg.is_empty() => {
            PAGES.iter().find(|(n, _)| *n == host).map(|(_, p)| p.to_string())
        }
        _ => None,
    }
}
pub fn is_media(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_archive(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ARCHIVE))
}

/// Picks media files and song files from the command line. Relative paths are resolved against the
/// caller's folder.
pub fn file_args<I: IntoIterator<Item = String>>(args: I, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|a| !a.starts_with("--") && !a.starts_with(&format!("{SCHEME}:")))
        .map(|a| cwd.join(a))
        .filter(|p| (is_media(p) || is_archive(p)) && p.is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_only_reach_known_pages() {
        let ok = |a: &str, b: &str| assert_eq!(page(a).as_deref(), Some(b), "{a}");
        ok("karaoke://room", "/room");
        ok("karaoke://open/stage", "/stage");
        ok("karaoke://join/4821", "/r/4821");
        ok("karaoke://song/0197-abc", "/songs/0197-abc");
        ok(
            "karaoke://import?url=https%3A%2F%2Fexample.com%2Fw%3Fv%3D1%26t%3D2",
            "/import?url=https%3A%2F%2Fexample.com%2Fw%3Fv%3D1%26t%3D2",
        );
        for bad in [
            "https://room",
            "karaoke://open/../../api/v1/settings",
            "karaoke://join/a%2F..",
            "karaoke://join/123456789",
            "karaoke://import?url=javascript:alert(1)",
            "karaoke://import?url=file:///c:/x",
            "karaoke://nope",
            "karaoke:room",
            "",
        ] {
            assert_eq!(page(bad), None, "{bad}");
        }
    }
    #[test]
    fn options_link() {
        let is = |s: &str| is_options(&Url::parse(s).unwrap());
        assert!(is("karaoke://options") && is("karaoke://options/"));
        assert!(!is("https://options") && !is("karaoke://options/x") && !is("karaoke://settings"));
    }
    #[test]
    fn picks_existing_files() {
        let t = tempfile::tempdir().unwrap();
        for f in ["歌 1.MP3", "b.mkv", "c.txt", "歌單.Kara"] {
            std::fs::write(t.path().join(f), "").unwrap();
        }
        let got = file_args(
            [
                "--autostart",
                "歌 1.MP3",
                "b.mkv",
                "c.txt",
                "歌單.Kara",
                "missing.mp3",
                "karaoke://room",
            ]
            .map(String::from),
            t.path(),
        );
        assert_eq!(
            got,
            [t.path().join("歌 1.MP3"), t.path().join("b.mkv"), t.path().join("歌單.Kara")]
        );
        assert!(
            is_archive(Path::new("x/A.KARA"))
                && !is_archive(Path::new("kara"))
                && !is_media(Path::new("a.kara"))
        );
    }
}
