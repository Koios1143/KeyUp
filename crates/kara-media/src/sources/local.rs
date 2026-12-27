//! Audio and video files on this machine, with their tags, cover art and lyrics.

use super::{
    AudioFormat, FetchOptions, FetchPhase, FetchProgress, FetchProgressFn, FetchedMedia, MediaInfo,
    MediaSource, VideoFormat,
};
use crate::decode::{self, FileProbe};
use crate::error::{MediaError, Result};
use crate::net::hex;
use crate::title::parse_title;
use crate::tools::Tools;
use async_trait::async_trait;
use kara_core::{ErrorCode, LyricOrigin, Platform, SearchHit};
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::id3::v2::{Frame, SyncTextContentType, SynchronizedTextFrame, TimestampFormat};
use lofty::picture::PictureType;
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const AUDIO: &[&str] = &[
    "mp3", "flac", "m4a", "m4b", "aac", "wav", "ogg", "oga", "opus", "wma", "aif", "aiff", "ape",
    "wv", "tta", "tak", "dsf", "caf", "mka", "ac3",
];
const VIDEO: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "ts", "m2ts", "mts", "mpg", "mpeg",
    "vob", "3gp", "ogv",
];
const MAX_LYRICS: u64 = 2 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricFormat {
    Plain,
    Lrc,
    Srt,
    Vtt,
    Ass,
    Ttml,
}

/// Lyrics that came with a file, still in their original format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricFile {
    /// `Embedded` for tags, `User` for files placed next to the song.
    pub origin: LyricOrigin,
    pub format: LyricFormat,
    pub text: String,
    /// File or tag name, for display.
    pub name: String,
    /// From names such as `song.ja.lrc`.
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct Tags {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    year: Option<u16>,
    lyrics: Vec<LyricFile>,
    cover: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct LocalSource {
    tools: Tools,
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

pub fn is_media(p: &Path) -> bool {
    let e = ext(p);
    AUDIO.contains(&e.as_str()) || VIDEO.contains(&e.as_str())
}

/// Decodes lyrics saved in whatever encoding: UTF-8, UTF-16, GBK, Big5, Shift_JIS, EUC-KR …
pub fn decode_text(bytes: &[u8]) -> String {
    let text = if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        enc.decode(bytes).0.into_owned()
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        s.to_owned()
    } else {
        let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
        d.feed(bytes, true);
        d.guess(None, chardetng::Utf8Detection::Allow).decode(bytes).0.into_owned()
    };
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "")
}

/// Text in a `.txt` file or a tag is often LRC.
fn sniff(text: &str) -> LyricFormat {
    let timed = text.lines().filter(|l| {
        let l = l.trim_start().as_bytes();
        l.first() == Some(&b'[')
            && l.get(1).is_some_and(u8::is_ascii_digit)
            && l.iter().take(6).any(|c| *c == b':')
    });
    if timed.count() >= 2 { LyricFormat::Lrc } else { LyricFormat::Plain }
}

fn lyric_format(ext: &str) -> Option<LyricFormat> {
    Some(match ext {
        "lrc" | "elrc" => LyricFormat::Lrc,
        "srt" => LyricFormat::Srt,
        "vtt" => LyricFormat::Vtt,
        "ass" | "ssa" => LyricFormat::Ass,
        "ttml" => LyricFormat::Ttml,
        "txt" => LyricFormat::Plain,
        _ => return None,
    })
}

/// `song.lrc` and `song.ja.lrc` next to `song.mp3`.
fn sidecars(media: &Path) -> Vec<LyricFile> {
    let (Some(dir), Some(stem)) = (media.parent(), media.file_stem().and_then(|s| s.to_str()))
    else {
        return Vec::new();
    };
    let stem = stem.to_lowercase();
    let mut out = Vec::new();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        let Some(format) = lyric_format(&ext(&p)) else { continue };
        let Some(name) = p.file_stem().and_then(|s| s.to_str()) else { continue };
        let lang = match name.to_lowercase().strip_prefix(&stem) {
            Some("") => None,
            Some(rest)
                if rest.starts_with('.')
                    && (3..=11).contains(&rest.len())
                    && rest[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
            {
                Some(name[name.len() - rest.len() + 1..].to_owned())
            }
            _ => continue,
        };
        let small = f.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_LYRICS);
        let Some(bytes) = small.then(|| std::fs::read(&p).ok()).flatten() else { continue };
        let text = decode_text(&bytes);
        if text.trim().is_empty() {
            continue;
        }
        let format = if format == LyricFormat::Plain { sniff(&text) } else { format };
        out.push(LyricFile {
            origin: LyricOrigin::User,
            format,
            text,
            name: f.file_name().to_string_lossy().into_owned(),
            lang,
        });
    }
    out.sort_by_key(|l| (l.lang.is_some(), l.format == LyricFormat::Plain, l.name.clone()));
    out
}

fn clean(s: Option<&str>) -> Option<String> {
    let s = s?.split('\0').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    (!s.is_empty()).then_some(s)
}

fn read_tags(p: &Path) -> Tags {
    let mut t = Tags::default();
    let file = match lofty::read_from_path(p) {
        Ok(f) => f,
        Err(e) => {
            // Containers lofty does not know, such as MKV; ffprobe's tags are used instead.
            tracing::debug!("tags of {}: {e}", p.display());
            return t;
        }
    };
    for tag in file.primary_tag().into_iter().chain(file.tags()) {
        let get = |k: ItemKey| clean(tag.get_string(k));
        t.title = t.title.or_else(|| get(ItemKey::TrackTitle));
        t.artist = t.artist.or_else(|| {
            let all = tag.get_strings(ItemKey::TrackArtist).collect::<Vec<_>>().join("\0");
            clean(Some(&all)).or_else(|| get(ItemKey::AlbumArtist))
        });
        t.album = t.album.or_else(|| get(ItemKey::AlbumTitle));
        t.year = t.year.or_else(|| {
            [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]
                .into_iter()
                .find_map(get)
                .and_then(|y| year(&y))
        });
        for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
            for text in tag.get_strings(key) {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if !text.trim().is_empty() && !t.lyrics.iter().any(|l| l.text == text) {
                    t.lyrics.push(LyricFile {
                        origin: LyricOrigin::Embedded,
                        format: sniff(&text),
                        text,
                        name: "tag".into(),
                        lang: None,
                    });
                }
            }
        }
        if t.cover.is_none() {
            let pics = tag.pictures();
            t.cover = pics
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or(pics.first())
                .map(|p| p.data().to_vec());
        }
    }
    if ext(p) == "mp3"
        && let Some(l) = synced_id3(p)
    {
        t.lyrics.insert(0, l);
    }
    t
}

fn year(s: &str) -> Option<u16> {
    s.get(..4)?.parse().ok().filter(|y| (1000..3000).contains(y))
}

/// ID3 SYLT frame → LRC. `None` when absent or timed in MPEG frames.
fn synced_id3(p: &Path) -> Option<LyricFile> {
    let mut f = std::io::BufReader::new(std::fs::File::open(p).ok()?);
    let mpeg = lofty::mpeg::MpegFile::read_from(
        &mut f,
        ParseOptions::new().read_properties(false).read_cover_art(false),
    )
    .ok()?;
    let frames = mpeg.id3v2()?.into_iter().filter_map(|fr| match fr {
        Frame::Binary(b) if fr.id_str() == "SYLT" => {
            SynchronizedTextFrame::parse(&b.data, ParsingMode::BestAttempt, fr.flags()).ok()
        }
        _ => None,
    });
    let s = frames
        .filter(|s| {
            s.timestamp_format == TimestampFormat::MS
                && matches!(
                    s.content_type,
                    SyncTextContentType::Lyrics
                        | SyncTextContentType::TextTranscription
                        | SyncTextContentType::Other
                )
        })
        .max_by_key(|s| s.content.len())?;
    let text = sylt_to_lrc(&s.content);
    (!text.is_empty()).then(|| LyricFile {
        origin: LyricOrigin::Embedded,
        format: LyricFormat::Lrc,
        text,
        name: "SYLT".into(),
        lang: std::str::from_utf8(&s.language)
            .ok()
            .filter(|l| *l != "XXX" && *l != "und")
            .map(str::to_owned),
    })
}

/// Entries that start with a line break begin a new line; the others continue it word by word.
fn sylt_to_lrc(content: &[(u32, String)]) -> String {
    use std::fmt::Write;
    let stamp = |ms: u32| format!("{:02}:{:02}.{:02}", ms / 60_000, ms / 1000 % 60, ms / 10 % 100);
    let per_word = content.iter().skip(1).any(|(_, t)| t.starts_with('\n'));
    let mut out = String::new();
    for (i, (ms, t)) in content.iter().enumerate() {
        let new_line = i == 0 || !per_word || t.starts_with('\n');
        let t = t.trim_matches(['\n', '\r']).replace('\n', " ");
        if new_line {
            if i > 0 {
                out.push('\n');
            }
            let _ = write!(out, "[{}]", stamp(*ms));
        }
        if per_word {
            let _ = write!(out, "<{}>", stamp(*ms));
        }
        out.push_str(&t);
    }
    out
}

/// Same content gives the same id wherever the file lies.
fn fingerprint(p: &Path) -> Result<String> {
    const PART: u64 = 1 << 20;
    let mut f = std::fs::File::open(p)?;
    let len = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    for at in [0, len / 2, len.saturating_sub(PART)] {
        f.seek(SeekFrom::Start(at))?;
        let mut buf = Vec::new();
        f.by_ref().take(PART).read_to_end(&mut buf)?;
        h.update(&buf);
    }
    Ok(hex(&h.finalize())[..24].to_owned())
}

/// File name without "01 - " style track numbers.
fn display_name(p: &Path) -> String {
    let s = p.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &s[digits..];
    if (1..=3).contains(&digits)
        && let Some(r) = [". ", " - ", "- ", ") "]
            .iter()
            .find_map(|sep| rest.strip_prefix(sep))
            .filter(|r| !r.trim().is_empty())
    {
        return r.trim().to_owned();
    }
    s.trim().to_owned()
}

/// `C:\x\song.mp3`, `/x/song.mp3` or `file:///…`
fn to_path(raw: &str) -> Option<PathBuf> {
    let p = if raw.starts_with("file://") {
        reqwest::Url::parse(raw).ok()?.to_file_path().ok()?
    } else {
        PathBuf::from(raw)
    };
    p.is_absolute().then_some(p)
}

impl LocalSource {
    pub fn new(tools: Tools) -> Self {
        Self { tools }
    }

    /// Playable files below `folder`, sorted by path. Does not follow links or enter hidden
    /// folders.
    pub async fn scan(&self, folder: &Path) -> Result<Vec<PathBuf>> {
        let folder = folder.to_owned();
        tokio::task::spawn_blocking(move || {
            const MAX: usize = 100_000;
            let mut out = Vec::new();
            let mut dirs = vec![(folder.clone(), 0)];
            while let Some((dir, depth)) = dirs.pop() {
                let list = match std::fs::read_dir(&dir) {
                    Ok(l) => l,
                    Err(e) if dir == folder => return Err(MediaError::from(e)),
                    Err(e) => {
                        tracing::warn!("skipping {}: {e}", dir.display());
                        continue;
                    }
                };
                for f in list.flatten() {
                    let Ok(kind) = f.file_type() else { continue };
                    if f.file_name().to_string_lossy().starts_with(['.', '$']) {
                        continue;
                    }
                    if kind.is_dir() && depth < 32 {
                        dirs.push((f.path(), depth + 1));
                    } else if kind.is_file() && is_media(&f.path()) {
                        out.push(f.path());
                        if out.len() >= MAX {
                            return Err(MediaError::invalid(format!(
                                "folder holds more than {MAX} files"
                            )));
                        }
                    }
                }
            }
            out.sort();
            Ok(out)
        })
        .await
        .map_err(|e| MediaError::internal(e.to_string()))?
    }

    async fn read(&self, path: &Path) -> Result<(MediaInfo, FileProbe, Option<Vec<u8>>)> {
        if !path.is_file() {
            return Err(MediaError::new(ErrorCode::NotFound, "file does not exist"));
        }
        let ff = self.tools.ffmpeg().await?;
        let probe = decode::probe(&ff, path).await?;
        let audio =
            probe.audio.clone().ok_or_else(|| MediaError::unsupported("file has no sound"))?;
        let p = path.to_owned();
        let (tags, sidecars, id) =
            tokio::task::spawn_blocking(move || (read_tags(&p), sidecars(&p), fingerprint(&p)))
                .await
                .map_err(|e| MediaError::internal(e.to_string()))?;
        let from_probe = |k: &str| clean(probe.tags.get(k).map(String::as_str));
        let name = display_name(path);
        let title = tags.title.or_else(|| from_probe("title"));
        let artist =
            tags.artist.or_else(|| from_probe("artist")).or_else(|| from_probe("album_artist"));
        let mut lyrics = sidecars;
        lyrics.extend(tags.lyrics);
        if let Some(text) =
            from_probe("lyrics").filter(|t| !lyrics.iter().any(|l| l.text.trim() == t.trim()))
        {
            lyrics.push(LyricFile {
                origin: LyricOrigin::Embedded,
                format: sniff(&text),
                text,
                name: "tag".into(),
                lang: None,
            });
        }
        // Tags sometimes hold a whole video title, so the tag text is parsed as well.
        let mut guess = parse_title(title.as_deref().unwrap_or(&name), None);
        if guess.artist.is_none() {
            guess.artist.clone_from(&artist);
        }
        let info = MediaInfo {
            external_id: id?,
            title: title.clone().unwrap_or(name),
            uploader: String::new(),
            duration_ms: probe.duration_ms,
            // A title such as "Artist - Song (Live)" is worth splitting; a clean one is final.
            track: title.filter(|t| artist.is_some() || *t == guess.title),
            artist,
            album: tags.album.or_else(|| from_probe("album")),
            year: tags.year.or_else(|| from_probe("date").and_then(|d| year(&d))),
            guess,
            videos: probe
                .video
                .iter()
                .map(|v| VideoFormat {
                    width: v.width,
                    height: v.height,
                    fps: v.fps,
                    codec: v.codec.clone(),
                    bytes: None,
                })
                .collect(),
            audios: vec![AudioFormat { codec: audio.codec, kbps: 0.0, bytes: None }],
            lyrics,
            ..MediaInfo::empty(Platform::Local)
        };
        Ok((info, probe, tags.cover))
    }

    /// Cover picture bytes: embedded art, then `cover.jpg`, `folder.jpg` or `<name>.jpg` next to
    /// the file. Pass them to [`crate::picture::make_cover`].
    pub async fn cover(&self, path: &Path) -> Option<Vec<u8>> {
        let p = path.to_owned();
        tokio::task::spawn_blocking(move || {
            if let Some(c) = read_tags(&p).cover {
                return Some(c);
            }
            let dir = p.parent()?;
            let stem = p.file_stem()?.to_str()?.to_owned();
            let files: Vec<PathBuf> = std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|f| f.path())
                .filter(|f| ["jpg", "jpeg", "png", "webp"].contains(&ext(f).as_str()))
                .collect();
            [stem.as_str(), "cover", "folder", "front", "album"]
                .iter()
                .find_map(|n| {
                    files.iter().find(|f| {
                        f.file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case(n))
                    })
                })
                .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() < 30 << 20))
                .and_then(|f| std::fs::read(f).ok())
        })
        .await
        .ok()
        .flatten()
    }
}

#[async_trait]
impl MediaSource for LocalSource {
    fn platform(&self) -> Platform {
        Platform::Local
    }

    fn matches(&self, url: &str) -> bool {
        to_path(url).is_some_and(|p| p.is_file() && is_media(&p))
    }

    async fn search(&self, _query: &str, _limit: usize) -> Result<Vec<SearchHit>> {
        Err(MediaError::unsupported("local files have no search"))
    }

    async fn probe(&self, url: &str) -> Result<MediaInfo> {
        let p = to_path(url).ok_or_else(|| MediaError::invalid("path must be absolute"))?;
        Ok(self.read(&p).await?.0)
    }

    /// Returns the original file; nothing is copied. `cover` is always empty, see
    /// [`LocalSource::cover`].
    async fn fetch(
        &self,
        url: &str,
        opts: &FetchOptions,
        progress: &FetchProgressFn<'_>,
    ) -> Result<FetchedMedia> {
        let p = to_path(url).ok_or_else(|| MediaError::invalid("path must be absolute"))?;
        let (info, probe, _) = tokio::select! {
            r = self.read(&p) => r?,
            () = opts.cancel.cancelled() => return Err(MediaError::cancelled()),
        };
        if let (Some(d), Some(max)) = (info.duration_ms, opts.max_duration_ms)
            && d > max
        {
            return Err(MediaError::invalid("file is longer than the limit"));
        }
        progress(FetchProgress {
            phase: FetchPhase::Finishing,
            value: 1.0,
            done_bytes: 0,
            total_bytes: None,
            bytes_per_s: None,
        });
        Ok(FetchedMedia {
            info,
            video: (opts.video && probe.video.is_some()).then(|| p.clone()),
            audio: p,
            cover: None,
            from_cache: false,
            video_error: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_asian_encodings() {
        let text = "[00:01.00]今夜的燈火慢慢熄滅\n[00:05.00]我們在車站等待最後一班列車\n";
        assert_eq!(decode_text(text.as_bytes()), text);
        let (big5, _, bad) = encoding_rs::BIG5.encode(text);
        assert!(!bad);
        assert_eq!(decode_text(&big5), text);
        let ja = "[00:01.00]夜の駅で電車を待っている\n[00:05.00]あしたはきっと晴れるでしょう\n";
        let (sjis, ..) = encoding_rs::SHIFT_JIS.encode(ja);
        assert_eq!(decode_text(&sjis), ja);
        let zh = "[00:01.00]今夜的灯火慢慢熄灭\n[00:05.00]我们在车站等待最后一班列车\n";
        let (gbk, ..) = encoding_rs::GBK.encode(zh);
        assert_eq!(decode_text(&gbk), zh);
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("早安\r\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode_text(&utf16), "早安\n");
    }

    #[test]
    fn finds_sidecar_lyrics() {
        let d = tempfile::tempdir().unwrap();
        let w = |n: &str, t: &str| std::fs::write(d.path().join(n), t).unwrap();
        w("Song.mp3", "");
        w("song.lrc", "[00:01.00]a\n[00:02.00]b");
        w("Song.ja.srt", "1\n00:00:01,000 --> 00:00:02,000\nx");
        w("Song.txt", "[00:01.00]a\n[00:02.00]b");
        w("Song 2.lrc", "[00:01.00]other song");
        w("Song.empty.lrc", " ");
        let l = sidecars(&d.path().join("Song.mp3"));
        assert_eq!(
            l.iter().map(|l| (l.name.as_str(), l.format, l.lang.as_deref())).collect::<Vec<_>>(),
            [
                ("Song.txt", LyricFormat::Lrc, None),
                ("song.lrc", LyricFormat::Lrc, None),
                ("Song.ja.srt", LyricFormat::Srt, Some("ja"))
            ]
        );
    }

    #[test]
    fn synced_lyrics_become_lrc() {
        let words = [
            (1000, "Pa".to_owned()),
            (1500, "per".to_owned()),
            (3000, "\nLan".to_owned()),
            (3500, "terns".to_owned()),
        ];
        assert_eq!(
            sylt_to_lrc(&words),
            "[00:01.00]<00:01.00>Pa<00:01.50>per\n[00:03.00]<00:03.00>Lan<00:03.50>terns"
        );
        assert_eq!(
            sylt_to_lrc(&[(61_230, "one".into()), (62_000, "two".into())]),
            "[01:01.23]one\n[01:02.00]two"
        );
    }

    #[test]
    fn names_and_paths() {
        assert_eq!(
            display_name(Path::new("/m/01 - Mara_Quill - Lanterns.mp3")),
            "Mara Quill - Lanterns"
        );
        assert_eq!(display_name(Path::new("/m/1999.mp3")), "1999");
        assert_eq!(display_name(Path::new("/m/07. x.mp3")), "x");
        assert!(to_path("relative.mp3").is_none() && to_path("https://a.com/x.mp3").is_none());
    }
}
