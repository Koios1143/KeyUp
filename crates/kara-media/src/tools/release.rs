//! Finds the right download and its published checksum for each tool and platform.

use super::Tool;
use super::version::numbers;
use crate::error::{MediaError, Result};
use crate::net::get_bytes;
use kara_core::ErrorCode;
use reqwest::Client;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Macos,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arm64: bool,
    pub musl: bool,
}

impl Platform {
    pub fn current() -> Result<Self> {
        let os = match std::env::consts::OS {
            "windows" => Os::Windows,
            "macos" => Os::Macos,
            "linux" => Os::Linux,
            o => return Err(MediaError::unsupported(format!("no tool downloads for {o}"))),
        };
        let arm64 = match std::env::consts::ARCH {
            "x86_64" => false,
            "aarch64" => true,
            a => return Err(MediaError::unsupported(format!("no tool downloads for {a}"))),
        };
        let musl = os == Os::Linux
            && std::path::Path::new(if arm64 {
                "/lib/ld-musl-aarch64.so.1"
            } else {
                "/lib/ld-musl-x86_64.so.1"
            })
            .exists();
        Ok(Self { os, arm64, musl })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub files: Vec<ReleaseFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    pub name: String,
    pub url: String,
    pub sha256: String,
}

/// Where downloads come from. Only the address changes; checksums are always verified.
#[derive(Debug, Clone)]
pub struct Origins {
    pub github: String,
    pub mac_ffmpeg: String,
}

impl Default for Origins {
    fn default() -> Self {
        Self {
            github: "https://github.com".into(),
            mac_ffmpeg: "https://ffmpeg.martin-riedl.de".into(),
        }
    }
}

fn ytdlp_asset(p: Platform) -> &'static str {
    // The folder builds start in under a second; the single-file builds unpack themselves on every
    // run.
    match (p.os, p.arm64, p.musl) {
        (Os::Windows, false, _) => "yt-dlp_win.zip",
        (Os::Windows, true, _) => "yt-dlp_win_arm64.zip",
        (Os::Macos, ..) => "yt-dlp_macos.zip",
        (Os::Linux, false, false) => "yt-dlp_linux.zip",
        (Os::Linux, true, false) => "yt-dlp_linux_aarch64.zip",
        (Os::Linux, false, true) => "yt-dlp_musllinux.zip",
        (Os::Linux, true, true) => "yt-dlp_musllinux_aarch64.zip",
    }
}

fn arch(p: Platform) -> &'static str {
    if p.arm64 { "aarch64" } else { "x86_64" }
}

fn deno_asset(p: Platform) -> Result<String> {
    Ok(match p.os {
        Os::Windows => format!("deno-{}-pc-windows-msvc.zip", arch(p)),
        Os::Macos => format!("deno-{}-apple-darwin.zip", arch(p)),
        Os::Linux if p.musl => {
            return Err(MediaError::unsupported(
                "Deno has no musl build; install Node.js 22 or newer",
            ));
        }
        Os::Linux => format!("deno-{}-unknown-linux-gnu.zip", arch(p)),
    })
}

fn uv_asset(p: Platform) -> String {
    match p.os {
        Os::Windows => format!("uv-{}-pc-windows-msvc.zip", arch(p)),
        Os::Macos => format!("uv-{}-apple-darwin.tar.gz", arch(p)),
        Os::Linux => format!("uv-{}-unknown-linux-musl.tar.gz", arch(p)),
    }
}

/// cloudflared publishes no checksum file, so version and SHA-256 are fixed here and only change
/// with a new KeyUp. The digests are those GitHub computes for the files of the release (`digest`
/// in its API).
const CLOUDFLARED: &str = "2026.12.2";
/// (system, arm64, file, bytes, SHA-256)
const CLOUDFLARED_FILES: [(Os, bool, &str, u32, &str); 5] = [
    (
        Os::Windows,
        false,
        "cloudflared-windows-amd64.exe",
        56_006_800,
        "6957105acaf646bd45a85f651057bde93738a7124dc41d6324f8abfe530a7264",
    ),
    (
        Os::Macos,
        false,
        "cloudflared-darwin-amd64.tgz",
        22_082_726,
        "f64432dc7b116f78f70853900cc2bb2fd8bc2d9b38acd704b23dcdce2cacfa97",
    ),
    (
        Os::Macos,
        true,
        "cloudflared-darwin-arm64.tgz",
        20_120_113,
        "9a01239dc2fbdb1af4b7ea7230db612069ae2e6a2ca4466ee70e18b04b7156e3",
    ),
    (
        Os::Linux,
        false,
        "cloudflared-linux-amd64",
        40_733_367,
        "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2",
    ),
    (
        Os::Linux,
        true,
        "cloudflared-linux-arm64",
        38_129_246,
        "4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947",
    ),
];
fn cloudflared_file(p: Platform) -> Option<&'static (Os, bool, &'static str, u32, &'static str)> {
    CLOUDFLARED_FILES.iter().find(|f| f.0 == p.os && f.1 == p.arm64)
}
/// Size of the download for this machine.
pub fn cloudflared_megabytes() -> f64 {
    Platform::current().ok().and_then(cloudflared_file).map_or(40.0, |f| f64::from(f.3) / 1e6)
}

/// `<sha256>  <name>` lines, with or without the `*` binary marker.
pub fn sums(text: &str) -> impl Iterator<Item = (String, &str)> {
    text.lines().filter_map(|l| {
        let (hash, name) = l.trim().split_once(char::is_whitespace)?;
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| (hash.to_ascii_lowercase(), name.trim().trim_start_matches('*')))
    })
}

/// First SHA-256 in the text. Covers `sha256sum` files and PowerShell's `Get-FileHash` output.
pub fn any_sha256(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

/// Newest numbered LGPL build in a BtbN checksum list.
pub fn pick_btbn(text: &str, p: Platform) -> Option<(String, String, String)> {
    let plat = match (p.os, p.arm64) {
        (Os::Windows, false) => "win64",
        (Os::Windows, true) => "winarm64",
        (Os::Linux, false) => "linux64",
        (Os::Linux, true) => "linuxarm64",
        (Os::Macos, _) => return None,
    };
    // The shared build is half the size, and on Windows its DLLs simply sit next to the program.
    let (flavour, ext) =
        if p.os == Os::Windows { ("lgpl-shared", "zip") } else { ("lgpl", "tar.xz") };
    sums(text)
        .filter_map(|(sha, name)| {
            let rest = name.strip_prefix("ffmpeg-n")?;
            let (v, rest) = rest.split_once("-latest-")?;
            (rest == format!("{plat}-{flavour}-{v}.{ext}"))
                .then(|| (v.to_owned(), name.to_owned(), sha))
        })
        .max_by_key(|(v, ..)| numbers(v))
}

/// Newest release build linked from the macOS build server's index page: (version, folder path).
pub fn pick_mac(html: &str, arm64: bool) -> Option<(String, String)> {
    let prefix = format!("/download/macos/{}/", if arm64 { "arm64" } else { "amd64" });
    html.split(['"', '\''])
        .filter_map(|s| s.strip_prefix(&prefix)?.strip_suffix("/ffmpeg.zip"))
        .filter_map(|dir| {
            let v = dir.split_once('_')?.1;
            (v.starts_with(|c: char| c.is_ascii_digit())
                && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .then(|| (v.to_owned(), format!("{prefix}{dir}")))
        })
        .max_by_key(|(v, d)| (numbers(v), d.clone()))
}

fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() < 64
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !tag.starts_with(['.', '-'])
}

pub struct Resolver<'a> {
    pub http: &'a Client,
    pub origins: &'a Origins,
    pub platform: Platform,
}

impl Resolver<'_> {
    async fn text(&self, url: &str) -> Result<String> {
        let b = get_bytes(self.http.get(url), 4 << 20).await?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    /// Tag of the newest release, read from the redirect so the rate-limited GitHub API is not
    /// needed.
    async fn latest_tag(&self, repo: &str) -> Result<String> {
        let res = self
            .http
            .head(format!("{}/{repo}/releases/latest", self.origins.github))
            .send()
            .await?
            .error_for_status()?;
        let tag = res.url().path().rsplit('/').next().unwrap_or_default().to_owned();
        if !valid_tag(&tag) || !res.url().path().contains("/tag/") {
            return Err(MediaError::new(
                ErrorCode::SourceUnavailable,
                format!("no release found for {repo}"),
            ));
        }
        Ok(tag)
    }

    async fn github(
        &self,
        repo: &str,
        version: Option<&str>,
        prefix: &str,
    ) -> Result<(String, String)> {
        let tag = match version {
            Some(v) => format!("{prefix}{}", v.trim_start_matches(prefix)),
            None => self.latest_tag(repo).await?,
        };
        if !valid_tag(&tag) {
            return Err(MediaError::invalid("invalid version"));
        }
        let base = format!("{}/{repo}/releases/download/{tag}", self.origins.github);
        Ok((tag.trim_start_matches(prefix).to_owned(), base))
    }

    pub async fn resolve(&self, tool: Tool, version: Option<&str>) -> Result<Release> {
        let no_sum = || {
            MediaError::new(
                ErrorCode::SourceUnavailable,
                format!("{}: published checksum missing", tool.id()),
            )
        };
        match tool {
            Tool::YtDlp => {
                let (version, base) = self.github("yt-dlp/yt-dlp", version, "").await?;
                let name = ytdlp_asset(self.platform);
                let text = self.text(&format!("{base}/SHA2-256SUMS")).await?;
                let sha256 =
                    sums(&text).find(|(_, n)| *n == name).map(|(h, _)| h).ok_or_else(no_sum)?;
                Ok(Release {
                    version,
                    files: vec![ReleaseFile {
                        name: name.into(),
                        url: format!("{base}/{name}"),
                        sha256,
                    }],
                })
            }
            Tool::JsRuntime | Tool::Uv => {
                let (repo, prefix, name, ext) = match tool {
                    Tool::Uv => ("astral-sh/uv", "", uv_asset(self.platform), "sha256"),
                    _ => ("denoland/deno", "v", deno_asset(self.platform)?, "sha256sum"),
                };
                let (version, base) = self.github(repo, version, prefix).await?;
                let sha256 = any_sha256(&self.text(&format!("{base}/{name}.{ext}")).await?)
                    .ok_or_else(no_sum)?;
                Ok(Release {
                    version,
                    files: vec![ReleaseFile { url: format!("{base}/{name}"), name, sha256 }],
                })
            }
            Tool::Cloudflared => {
                if version.is_some_and(|v| v != CLOUDFLARED) {
                    return Err(MediaError::new(
                        ErrorCode::NotFound,
                        format!("only cloudflared {CLOUDFLARED} is offered"),
                    ));
                }
                let (_, _, name, _, sha256) = cloudflared_file(self.platform).ok_or_else(|| {
                    MediaError::unsupported("cloudflared has no build for this system")
                })?;
                let url = format!(
                    "{}/cloudflare/cloudflared/releases/download/{CLOUDFLARED}/{name}",
                    self.origins.github
                );
                Ok(Release {
                    version: CLOUDFLARED.into(),
                    files: vec![ReleaseFile {
                        name: (*name).into(),
                        url,
                        sha256: (*sha256).into(),
                    }],
                })
            }
            Tool::Ffmpeg if self.platform.os == Os::Macos => {
                let page = self.text(&format!("{}/", self.origins.mac_ffmpeg)).await?;
                let (found, dir) = pick_mac(&page, self.platform.arm64).ok_or_else(|| {
                    MediaError::new(ErrorCode::SourceUnavailable, "no macOS ffmpeg build found")
                })?;
                if version.is_some_and(|v| v != found) {
                    return Err(MediaError::new(
                        ErrorCode::NotFound,
                        format!("only ffmpeg {found} is offered"),
                    ));
                }
                let mut files = Vec::new();
                for name in ["ffmpeg.zip", "ffprobe.zip"] {
                    let url = format!("{}{dir}/{name}", self.origins.mac_ffmpeg);
                    let sha256 = any_sha256(&self.text(&format!("{url}.sha256")).await?)
                        .ok_or_else(no_sum)?;
                    files.push(ReleaseFile { name: name.into(), url, sha256 });
                }
                Ok(Release { version: found, files })
            }
            Tool::Ffmpeg => {
                let base =
                    format!("{}/BtbN/FFmpeg-Builds/releases/download/latest", self.origins.github);
                let text = self.text(&format!("{base}/checksums.sha256")).await?;
                let (found, name, sha256) = pick_btbn(&text, self.platform).ok_or_else(no_sum)?;
                if version.is_some_and(|v| v != found) {
                    return Err(MediaError::new(
                        ErrorCode::NotFound,
                        format!("only ffmpeg {found} is offered"),
                    ));
                }
                Ok(Release {
                    version: found,
                    files: vec![ReleaseFile { url: format!("{base}/{name}"), name, sha256 }],
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WIN: Platform = Platform { os: Os::Windows, arm64: false, musl: false };
    const LINUX_ARM: Platform = Platform { os: Os::Linux, arm64: true, musl: false };

    #[test]
    fn picks_ffmpeg_builds() {
        let h = |c: char| c.to_string().repeat(64);
        let list = format!(
            "{}  ffmpeg-master-latest-win64-lgpl-shared.zip\n{}  ffmpeg-n8.1-latest-win64-lgpl-shared-8.1.zip\n{}  ffmpeg-n10.0-latest-win64-lgpl-shared-10.0.zip\n{}  ffmpeg-n9.1-latest-win64-gpl-shared-9.1.zip\n{}  ffmpeg-n9.1-latest-linuxarm64-lgpl-9.1.tar.xz\n",
            h('a'),
            h('b'),
            h('c'),
            h('d'),
            h('e')
        );
        let (v, n, s) = pick_btbn(&list, WIN).unwrap();
        assert_eq!(
            (v.as_str(), n.as_str(), s),
            ("10.0", "ffmpeg-n10.0-latest-win64-lgpl-shared-10.0.zip", h('c'))
        );
        assert_eq!(pick_btbn(&list, LINUX_ARM).unwrap().0, "9.1");
    }

    #[test]
    fn picks_mac_release_not_snapshot() {
        let html = r#"<a href="/download/macos/arm64/1797088830_N-129895-g2e35c08f41/ffmpeg.zip"> <a href="/download/macos/arm64/1795207104_9.1/ffmpeg.zip"> <a href="/download/macos/amd64/1_10.0/ffmpeg.zip">"#;
        assert_eq!(
            pick_mac(html, true).unwrap(),
            ("9.1".into(), "/download/macos/arm64/1795207104_9.1".into())
        );
    }

    #[test]
    fn reads_checksum_formats() {
        let h = "A450F28DE01BCAD49005EB4A1963883E871C19A0A1F642292882E5D079F3482D";
        assert_eq!(
            any_sha256(&format!(
                "\r\nAlgorithm : SHA256\r\nHash      : {h}\r\nPath : C:\\a\\deno.zip\r\n"
            )),
            Some(h.to_ascii_lowercase())
        );
        assert_eq!(sums(&format!("{h} *yt-dlp_win.zip")).next().unwrap().1, "yt-dlp_win.zip");
        assert!(any_sha256("<html>not found</html>").is_none());
    }

    #[test]
    fn asset_names_exist_for_every_platform() {
        for os in [Os::Windows, Os::Macos, Os::Linux] {
            for arm64 in [false, true] {
                let p = Platform { os, arm64, musl: false };
                assert!(ytdlp_asset(p).ends_with(".zip"));
                assert!(deno_asset(p).unwrap().starts_with("deno-"));
                assert!(uv_asset(p).starts_with("uv-"));
            }
        }
    }

    #[test]
    fn cloudflared_is_pinned_for_every_platform() {
        for (os, arm64) in [
            (Os::Windows, false),
            (Os::Macos, false),
            (Os::Macos, true),
            (Os::Linux, false),
            (Os::Linux, true),
        ] {
            let f = cloudflared_file(Platform { os, arm64, musl: false }).unwrap();
            assert!(
                f.4.len() == 64
                    && f.4.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    && f.3 > 10_000_000
            );
        }
        // Cloudflare offers no Windows build for ARM.
        assert!(cloudflared_file(Platform { os: Os::Windows, arm64: true, musl: false }).is_none());
        let mut all: Vec<_> = CLOUDFLARED_FILES.iter().map(|f| f.4).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 5);
    }

    #[test]
    fn tags_cannot_change_the_path() {
        assert!(valid_tag("2026.12.12") && valid_tag("v2.9.10"));
        assert!(!valid_tag("../x") && !valid_tag("a/b") && !valid_tag("") && !valid_tag("-U"));
    }
}
