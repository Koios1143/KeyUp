//! `.kara`: one or more finished songs in a single file. The format is described in
//! docs/CONTRACTS.md.
//!
//! Writing: [`export`] reads every file once for its checksums and then knows each byte of the
//! archive, so [`Export::reader`] can serve any part of it without a temporary copy. Reading:
//! nothing in an archive is trusted. Names come from a fixed list, sizes are limited before and
//! while unpacking, and a song enters the library only as a whole.

use crate::{
    Library, Pipeline, PipelineError, PipelineEvent, Result,
    library::{
        CANDIDATES, CHART, CONFLICTS, F0, SONG, asset_in, new_id, read_json, upgrade,
        validate_chart, write_json,
    },
    pipeline::now,
    ports::{FileKind, Progress},
};
use kara_core::{
    ArchiveInfo, ArchiveSong, Asset, Chart, ErrorCode, ExportOptions, F0Track, LyricCandidate,
    LyricConflict, OnDuplicate, PACKAGE_VERSION, Platform, Readiness, Song, SourceRef, StemKind,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio_util::sync::CancellationToken;
use zip::{CompressionMethod, ZipArchive};

/// Version of the archive itself. Song packages inside have their own (`PACKAGE_VERSION`).
pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const PARTS: [&str; 4] = [CHART, F0, CONFLICTS, CANDIDATES];
const VIDEOS: [&str; 4] = ["video.mp4", "video.m4v", "video.webm", "video.mkv"];
const COVERS: [&str; 4] = ["cover.jpg", "cover.jpeg", "cover.png", "cover.webp"];
const STEMS: [StemKind; 7] = [
    StemKind::Original,
    StemKind::Instrumental,
    StemKind::Vocals,
    StemKind::Lead,
    StemKind::Backing,
    StemKind::Male,
    StemKind::Female,
];

const MAX_SONGS: usize = 2000;
const MAX_MANIFEST: u64 = 8 << 20;
/// A description takes a few KB. Files much larger than real ones only serve to fill the memory.
const MAX_SONG: u64 = 1 << 20;
/// Half an hour of singing takes about 1 MB, both as words with times and as a pitch curve.
const MAX_CHART: u64 = 8 << 20;
const MAX_F0: u64 = 8 << 20;
const MAX_LYRICS: u64 = 4 << 20;
const MAX_COVER: u64 = 32 << 20;
const MAX_AUDIO: u64 = 2 << 30;
const MAX_VIDEO: u64 = 16 << 30;
/// Deflate reaches about 1000:1 on nothing but zeros; real song data stays far below this.
const MAX_RATIO: u64 = 100;
/// The same limit as for imports.
const MAX_SONG_MS: u32 = kara_media::decode::MAX_LENGTH_MS;
/// How long looking into an archive waits for another one.
const WAIT: Duration = Duration::from_secs(20);
/// Every song has at most 16 files, and there is the manifest.
const MAX_ENTRIES: u64 = MAX_SONGS as u64 * 16 + 1;
/// The table of contents. Our own needs about 130 bytes per file.
const MAX_DIRECTORY: u64 = 8 << 20;
/// Stays free after unpacking.
const SPARE: u64 = 1 << 30;

/// Reports progress from 0 to 1 and can be stopped.
#[derive(Clone)]
pub struct Control {
    pub cancel: CancellationToken,
    pub progress: Progress,
}
impl Default for Control {
    fn default() -> Self {
        Self { cancel: CancellationToken::new(), progress: Arc::new(|_| {}) }
    }
}
impl Control {
    fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() { Err(PipelineError::cancelled()) } else { Ok(()) }
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    /// Version of the program that wrote it.
    app: String,
    created_at: f64,
    #[serde(default)]
    playlist_name: Option<String>,
    songs: Vec<Listed>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Listed {
    files: Vec<ListedFile>,
}
#[derive(Clone, Serialize, Deserialize)]
struct ListedFile {
    name: String,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
struct SongFile<'a> {
    version: u32,
    #[serde(flatten)]
    song: &'a Song,
}

fn entry_name(song: usize, file: &str) -> String {
    format!("songs/{song}/{file}")
}

// ---- writing ----

enum Source {
    Bytes(Vec<u8>),
    /// Read again when the archive is sent, so it must not have changed since.
    File {
        path: PathBuf,
        modified: Option<SystemTime>,
    },
    #[cfg(test)]
    Zeros,
}
/// Consecutive bytes of the archive.
struct Segment {
    start: u64,
    len: u64,
    source: Source,
}

/// A finished plan of an archive: its length is known and any part can be read at any time.
pub struct Export {
    segments: Vec<Segment>,
    len: u64,
    /// "Artist - Title.kara", safe on every system.
    pub file_name: String,
    /// Songs that are not in the archive, because they are missing or cannot be sung yet.
    pub skipped: Vec<(String, PipelineError)>,
}

/// Prepares an archive of `opts.song_ids`; a playlist has to be resolved to its songs by the
/// caller. Reads all files once. Blocking.
pub fn export(
    lib: &Library,
    opts: &ExportOptions,
    playlist_name: Option<&str>,
    ctl: &Control,
) -> Result<Export> {
    let mut seen = HashSet::new();
    let ids: Vec<&String> = opts.song_ids.iter().filter(|i| seen.insert(*i)).collect();
    if ids.len() > MAX_SONGS {
        return Err(PipelineError::invalid(format!("more than {MAX_SONGS} songs")));
    }
    let (mut songs, mut skipped) = (vec![], vec![]);
    for id in ids {
        match collect(lib, id, opts) {
            Ok(v) => songs.push(v),
            Err(e) => skipped.push((id.clone(), e)),
        }
    }
    if songs.is_empty() {
        return Err(skipped
            .into_iter()
            .next()
            .map_or_else(|| PipelineError::invalid("no songs"), |(_, e)| e));
    }

    let total: u64 = songs.iter().flat_map(|(_, f)| f).map(|f| f.1.size()).sum::<u64>().max(1);
    let mut read = 0;
    let mut listed = vec![];
    let mut entries = vec![];
    for (i, (_, files)) in songs.iter_mut().enumerate() {
        let mut l = Listed { files: vec![] };
        for (name, body) in std::mem::take(files) {
            let (crc, sha256) = body.sums(ctl, &mut |n| {
                read += n;
                (ctl.progress)(read as f32 / total as f32)
            })?;
            l.files.push(ListedFile { name: name.clone(), bytes: body.size(), sha256 });
            entries.push(Entry::new(entry_name(i, &name), crc, body)?);
        }
        listed.push(l);
    }
    let manifest = Manifest {
        format: FORMAT,
        app: env!("CARGO_PKG_VERSION").into(),
        created_at: now(),
        playlist_name: playlist_name.map(String::from),
        songs: listed,
    };
    let body = Body::Bytes(serde_json::to_vec(&manifest)?);
    let crc = body.sums(ctl, &mut |_| {})?.0;
    // First, so that it can be read from an incomplete download as well.
    entries.insert(0, Entry::new(MANIFEST.into(), crc, body)?);
    let title = match (playlist_name, songs.as_slice()) {
        (Some(n), _) => n.to_string(),
        (None, [(s, _)]) if s.artist.is_empty() => s.title.clone(),
        (None, [(s, _)]) => format!("{} - {}", s.artist, s.title),
        (None, all) => format!("{} songs", all.len()),
    };
    let (segments, len) = layout(entries);
    Ok(Export { segments, len, file_name: format!("{}.kara", safe_name(&title)), skipped })
}

enum Body {
    Bytes(Vec<u8>),
    File {
        path: PathBuf,
        bytes: u64,
        modified: Option<SystemTime>,
    },
    #[cfg(test)]
    Zeros(u64),
}
impl Body {
    fn size(&self) -> u64 {
        match self {
            Body::Bytes(b) => b.len() as u64,
            Body::File { bytes, .. } => *bytes,
            #[cfg(test)]
            Body::Zeros(n) => *n,
        }
    }
    fn sums(&self, ctl: &Control, read: &mut dyn FnMut(u64)) -> Result<(u32, String)> {
        let (mut crc, mut sha) = (crc32fast::Hasher::new(), Sha256::new());
        match self {
            Body::Bytes(b) => {
                crc.update(b);
                sha.update(b);
                read(b.len() as u64)
            }
            Body::File { path, bytes, .. } => {
                let n = pump(&mut File::open(path)?, u64::MAX, ctl, &mut |b| {
                    crc.update(b);
                    sha.update(b);
                    read(b.len() as u64);
                    Ok(())
                })?;
                if n != *bytes {
                    return Err(changed(path).into());
                }
            }
            #[cfg(test)]
            Body::Zeros(n) => {
                pump(&mut io::repeat(0), *n, ctl, &mut |b| {
                    crc.update(b);
                    Ok(())
                })?;
            }
        }
        Ok((crc.finalize(), kara_media::net::hex(&sha.finalize())))
    }
}
/// Copies at most `max` bytes in blocks and returns how many there were.
fn pump(
    from: &mut dyn Read,
    max: u64,
    ctl: &Control,
    to: &mut dyn FnMut(&[u8]) -> Result<()>,
) -> Result<u64> {
    let mut buf = vec![0; 256 * 1024];
    let mut done = 0;
    while done < max {
        ctl.check()?;
        let want = buf.len().min(usize::try_from(max - done).unwrap_or(usize::MAX));
        let n = match from.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        to(&buf[..n])?;
        done += n as u64;
    }
    Ok(done)
}
fn changed(p: &Path) -> io::Error {
    io::Error::other(format!(
        "{} changed while it was exported",
        p.file_name().unwrap_or_default().to_string_lossy()
    ))
}

/// The files of one song without anything private.
fn collect(lib: &Library, id: &str, opts: &ExportOptions) -> Result<(Song, Vec<(String, Body)>)> {
    let mut s = (*lib.require(id)?).clone();
    let dir = lib.dir(id)?;
    let instrumental = lib.stem(&s, StemKind::Instrumental).is_some();
    // Without separated stems the original is all there is to sing to.
    if !opts.original && instrumental {
        s.stems.remove(StemKind::Original.key());
    }
    s.stems.retain(|k, a| {
        stem_kind(k).is_some()
            && allowed(&a.path) == Some(FileKind::Audio)
            && dir.join(&a.path).is_file()
    });
    if !s.stems.contains_key(StemKind::Original.key()) && !instrumental {
        return Err(PipelineError::new(ErrorCode::Conflict, "the song cannot be sung yet"));
    }
    s.video = s.video.take().filter(|a| {
        opts.video && allowed(&a.path) == Some(FileKind::Video) && dir.join(&a.path).is_file()
    });
    s.cover = s
        .cover
        .take()
        .filter(|a| allowed(&a.path) == Some(FileKind::Image) && dir.join(&a.path).is_file());
    s.readiness.video = s.video.is_some();
    s.source = public_source(s.source);
    (s.added_at, s.added_by, s.play_count, s.last_played_at, s.temporary, s.confirmed) =
        (0.0, None, 0, None, false, true);

    let mut files = vec![(
        SONG.to_string(),
        Body::Bytes(serde_json::to_vec(&SongFile { version: PACKAGE_VERSION, song: &s })?),
    )];
    for f in PARTS {
        match fs::read(dir.join(f)) {
            Ok(b) => files.push((f.into(), Body::Bytes(b))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    // Nobody could read such an archive.
    if let Some((n, _)) = files.iter().find(|(n, b)| b.size() > limit(n)) {
        return Err(PipelineError::invalid(format!("{n} is too large for an archive")));
    }
    // `lead` and `vocals` may be the same file.
    let mut names: Vec<&String> =
        s.stems.values().chain(&s.video).chain(&s.cover).map(|a| &a.path).collect();
    names.sort();
    names.dedup();
    for n in names {
        let path = dir.join(n);
        let m = fs::metadata(&path)?;
        files.push((n.clone(), Body::File { path, bytes: m.len(), modified: m.modified().ok() }));
    }
    Ok((s, files))
}
/// Keeps where a song came from, but no local paths, accounts or access keys.
fn public_source(s: SourceRef) -> SourceRef {
    let s = s.shared();
    let url = s
        .url
        .and_then(|u| {
            let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"))?;
            if rest.split(['/', '?', '#']).next()?.contains('@') {
                return None;
            }
            // Only the big sites are known to keep nothing personal in the query.
            Some(if matches!(s.platform, Platform::Youtube | Platform::Bilibili) {
                u
            } else {
                u.split(['?', '#']).next()?.to_string()
            })
        })
        .filter(|_| s.platform != Platform::Local);
    let uploader = s.uploader.filter(|_| s.platform != Platform::Local);
    // For local files this is a digest of the content, which finds duplicates.
    let external_id = s.external_id.filter(|x| x.len() <= 256 && !x.contains(['/', '\\']));
    SourceRef { url, uploader, external_id, ..s }
}

struct Entry {
    name: String,
    crc: u32,
    size: u64,
    packed: u64,
    method: u16,
    body: Body,
}
impl Entry {
    fn new(name: String, crc: u32, body: Body) -> Result<Self> {
        let size = body.size();
        Ok(match body {
            Body::Bytes(b) => {
                let mut z =
                    flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
                z.write_all(&b)?;
                let b = z.finish()?;
                Self { name, crc, size, packed: b.len() as u64, method: 8, body: Body::Bytes(b) }
            }
            // FLAC, MP4 and JPEG do not get any smaller.
            body => Self { name, crc, size, packed: size, method: 0, body },
        })
    }
    /// The fields that the local and the central header share, and the ZIP64 field if one is
    /// needed.
    fn common(&self, offset: Option<u64>) -> (Vec<u8>, Vec<u8>) {
        const BIG: u64 = u32::MAX as u64;
        let big_size = self.size >= BIG || self.packed >= BIG;
        let big_offset = offset.is_some_and(|o| o >= BIG);
        let mut extra = vec![];
        if big_size {
            put(&mut extra, &[self.size, self.packed])
        }
        if big_offset {
            put(&mut extra, &[offset.unwrap_or(0)])
        }
        if !extra.is_empty() {
            let n = (extra.len() as u16).to_le_bytes();
            extra.splice(0..0, [1, 0, n[0], n[1]]);
        }
        let need = if extra.is_empty() { 20u16 } else { 45 };
        let mut h = vec![];
        // Flag 11: names are UTF-8. The date is the earliest possible one; when a song was added is
        // private.
        for v in [need, 1 << 11, self.method, 0, 0x21] {
            h.extend(v.to_le_bytes())
        }
        let field = |v: u64| if big_size { u32::MAX } else { v as u32 };
        for v in [self.crc, field(self.packed), field(self.size)] {
            h.extend(v.to_le_bytes())
        }
        for v in [self.name.len() as u16, extra.len() as u16] {
            h.extend(v.to_le_bytes())
        }
        (h, extra)
    }
}
fn put(to: &mut Vec<u8>, v: &[u64]) {
    for v in v {
        to.extend(v.to_le_bytes())
    }
}

/// Turns entries into the bytes of a ZIP file, with ZIP64 fields where the old ones are too small.
fn layout(entries: Vec<Entry>) -> (Vec<Segment>, u64) {
    let (mut out, mut at) = (vec![], 0u64);
    let mut add = |len: u64, source: Source| {
        if len > 0 {
            out.push(Segment { start: at, len, source });
            at += len
        }
        at
    };
    let (mut central, count) = (vec![], entries.len() as u64);
    let mut offset = 0;
    for e in entries {
        let (h, extra) = e.common(None);
        let head = [b"PK\x03\x04", h.as_slice(), e.name.as_bytes(), &extra].concat();
        let (h, extra) = e.common(Some(offset));
        central.extend(
            [
                b"PK\x01\x02".as_slice(),
                &45u16.to_le_bytes(),
                &h,
                &[0; 10],
                &(offset.min(u32::MAX as u64) as u32).to_le_bytes(),
                e.name.as_bytes(),
                &extra,
            ]
            .concat(),
        );
        add(head.len() as u64, Source::Bytes(head));
        let packed = e.packed;
        offset = add(
            packed,
            match e.body {
                Body::Bytes(b) => Source::Bytes(b),
                Body::File { path, modified, .. } => Source::File { path, modified },
                #[cfg(test)]
                Body::Zeros(_) => Source::Zeros,
            },
        );
    }
    let size = central.len() as u64;
    if count >= u16::MAX as u64 || size >= u32::MAX as u64 || offset >= u32::MAX as u64 {
        let end = offset + size;
        central.extend(b"PK\x06\x06");
        put(&mut central, &[44]);
        central.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        put(&mut central, &[count, count, size, offset]);
        central.extend(b"PK\x06\x07\0\0\0\0");
        put(&mut central, &[end]);
        central.extend(1u32.to_le_bytes());
    }
    central.extend(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 {
        central.extend((count.min(u16::MAX as u64) as u16).to_le_bytes())
    }
    for v in [size, offset] {
        central.extend((v.min(u32::MAX as u64) as u32).to_le_bytes())
    }
    central.extend([0, 0]);
    let len = add(central.len() as u64, Source::Bytes(central));
    (out, len)
}

impl Export {
    /// Length of the file, e.g. for `Content-Length` and `Range`.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> u64 {
        self.len
    }
    /// Blocking reader. Seeking is cheap.
    pub fn reader(self: &Arc<Self>) -> ExportReader {
        ExportReader { export: self.clone(), at: 0, open: None }
    }
    /// Writes the whole archive to a file, which appears only when complete. Blocking.
    pub fn save(self: &Arc<Self>, to: &Path, ctl: &Control) -> Result<()> {
        let tmp = to.with_extension("kara.part");
        let r = (|| {
            let mut f = File::create(&tmp)?;
            let mut done = 0;
            pump(&mut self.reader(), u64::MAX, ctl, &mut |b| {
                f.write_all(b)?;
                done += b.len() as u64;
                (ctl.progress)(done as f32 / self.len as f32);
                Ok(())
            })?;
            f.sync_all()?;
            drop(f);
            Ok(crate::library::rename_retry(&tmp, to)?)
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r
    }
    /// Blocks from `start` to `end` (exclusive) for an HTTP response. Reads off the async threads.
    pub fn stream(
        self: &Arc<Self>,
        start: u64,
        end: u64,
    ) -> impl futures_util::Stream<Item = io::Result<Vec<u8>>> + Send + 'static {
        let mut r = self.reader();
        r.at = start;
        let end = end.min(self.len);
        futures_util::stream::try_unfold(r, move |mut r| async move {
            let want = end.saturating_sub(r.at).min(256 * 1024) as usize;
            if want == 0 {
                return Ok(None);
            }
            tokio::task::spawn_blocking(move || {
                let mut b = vec![0; want];
                r.read_exact(&mut b)?;
                Ok(Some((b, r)))
            })
            .await
            .map_err(io::Error::other)?
        })
    }
}

pub struct ExportReader {
    export: Arc<Export>,
    at: u64,
    open: Option<(usize, File)>,
}
impl Read for ExportReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.export.len || buf.is_empty() {
            return Ok(0);
        }
        let i = self.export.segments.partition_point(|s| s.start + s.len <= self.at);
        let s = &self.export.segments[i];
        let from = self.at - s.start;
        let want = buf.len().min(usize::try_from(s.len - from).unwrap_or(usize::MAX));
        let buf = &mut buf[..want];
        let n = match &s.source {
            Source::Bytes(b) => {
                buf.copy_from_slice(&b[from as usize..][..want]);
                want
            }
            #[cfg(test)]
            Source::Zeros => {
                buf.fill(0);
                want
            }
            Source::File { path, modified } => {
                if self.open.as_ref().is_none_or(|o| o.0 != i) {
                    let f = File::open(path)?;
                    let m = f.metadata()?;
                    // The checksums were made for the earlier content.
                    if m.len() != s.len || m.modified().ok() != *modified {
                        return Err(changed(path));
                    }
                    self.open = Some((i, f));
                }
                let Some((_, f)) = &mut self.open else { return Err(changed(path)) };
                f.seek(SeekFrom::Start(from))?;
                let n = f.read(buf)?;
                if n == 0 {
                    return Err(changed(path));
                }
                n
            }
        };
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for ExportReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.export.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// A file name that Windows, macOS and Linux accept.
fn safe_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c })
        .collect();
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let s = s.trim_matches(['.', ' ']);
    if s.is_empty() { "songs".into() } else { s.into() }
}

// ---- reading ----

struct Archive<R: Read + Seek> {
    zip: ZipArchive<R>,
    manifest: Manifest,
}

fn damaged(m: impl std::fmt::Display) -> PipelineError {
    PipelineError::invalid(format!("damaged archive: {m}"))
}
fn too_new(m: impl std::fmt::Display) -> PipelineError {
    PipelineError::new(
        ErrorCode::UnsupportedFormat,
        format!("written by a newer version of the program: {m}"),
    )
}

fn stem_kind(key: &str) -> Option<StemKind> {
    STEMS.into_iter().find(|k| k.key() == key)
}
/// The only names that a song package may contain.
fn allowed(name: &str) -> Option<FileKind> {
    if name == SONG || PARTS.contains(&name) {
        Some(FileKind::Json)
    } else if VIDEOS.contains(&name) {
        Some(FileKind::Video)
    } else if COVERS.contains(&name) {
        Some(FileKind::Image)
    } else if name.strip_suffix(".flac").and_then(stem_kind).is_some() {
        Some(FileKind::Audio)
    } else {
        None
    }
}
fn limit(name: &str) -> u64 {
    match allowed(name) {
        None => 0,
        Some(FileKind::Json) => match name {
            SONG => MAX_SONG,
            CHART => MAX_CHART,
            F0 => MAX_F0,
            _ => MAX_LYRICS,
        },
        Some(k) => limit_of(k),
    }
}
fn limit_of(k: FileKind) -> u64 {
    match k {
        FileKind::Json => 0,
        FileKind::Image => MAX_COVER,
        FileKind::Audio => MAX_AUDIO,
        FileKind::Video => MAX_VIDEO,
    }
}

/// Looks at the end record before the whole table of contents is read into memory: the zip library
/// keeps a few hundred bytes for each of the files, and a gigabyte has room for twenty million of
/// them.
///
/// Stricter than the format. The record has to be the last thing in the file, and the table of
/// contents has to end right before it. The library then accepts or refuses exactly this record.
/// Otherwise it would search for another one further ahead, which nobody has checked.
fn check_end(r: &mut (impl Read + Seek)) -> Result<()> {
    const END: usize = 22;
    const LOCATOR: usize = 20;
    const END64: usize = 56;
    fn u16_at(b: &[u8], i: usize) -> u64 {
        u64::from(u16::from_le_bytes([b[i], b[i + 1]]))
    }
    fn u32_at(b: &[u8], i: usize) -> u64 {
        u16_at(b, i) | u16_at(b, i + 2) << 16
    }
    fn u64_at(b: &[u8], i: usize) -> u64 {
        u32_at(b, i) | u32_at(b, i + 4) << 32
    }
    let len = r.seek(SeekFrom::End(0))?;
    let mut tail = vec![0; len.min((END64 + LOCATOR + END) as u64) as usize];
    r.seek(SeekFrom::Start(len - tail.len() as u64))?;
    r.read_exact(&mut tail)?;
    let e = tail
        .len()
        .checked_sub(END)
        .map(|i| &tail[i..])
        .filter(|e| e.starts_with(b"PK\x05\x06") && u16_at(e, 20) == 0)
        .ok_or_else(|| damaged("no end record"))?;
    let (mut disks, mut count, mut size, mut start) =
        ([u16_at(e, 4), u16_at(e, 6), u16_at(e, 8)], u16_at(e, 10), u32_at(e, 12), u32_at(e, 16));
    let mut end = len - END as u64;
    if count == u64::from(u16::MAX) || size == u64::from(u32::MAX) || start == u64::from(u32::MAX) {
        // The numbers did not fit, so there is a larger record in front.
        let b = tail
            .first_chunk::<{ END64 + LOCATOR + END }>()
            .ok_or_else(|| damaged("no end record"))?;
        let (e, l) = (&b[..END64], &b[END64..]);
        end = len - b.len() as u64;
        // The position and length of the record, the number of disks, and nothing after the fixed
        // part.
        if !e.starts_with(b"PK\x06\x06")
            || !l.starts_with(b"PK\x06\x07")
            || u64_at(e, 4) != END64 as u64 - 12
            || u64_at(l, 8) != end
            || u32_at(l, 4) != 0
            || u32_at(l, 16) != 1
        {
            return Err(damaged("no end record"));
        }
        (disks, count, size, start) = (
            [u32_at(e, 16), u32_at(e, 20), u64_at(e, 24)],
            u64_at(e, 32),
            u64_at(e, 40),
            u64_at(e, 48),
        );
    }
    if disks != [0, 0, count] {
        return Err(damaged("more than one part"));
    }
    if count > MAX_ENTRIES || size > MAX_DIRECTORY {
        return Err(damaged("too many files"));
    }
    let mut first = [0; 4];
    if count == 0 || size < count * 46 || start.checked_add(size) != Some(end) {
        return Err(damaged("table of contents"));
    }
    r.seek(SeekFrom::Start(start))?;
    r.read_exact(&mut first)?;
    if &first != b"PK\x01\x02" {
        return Err(damaged("table of contents"));
    }
    Ok(())
}

impl<R: Read + Seek> Archive<R> {
    /// Checks everything that concerns the file as a whole.
    fn open(mut r: R) -> Result<Self> {
        check_end(&mut r)?;
        let mut zip = ZipArchive::new(r).map_err(damaged)?;
        // One stored block that several names point to is a way to fill the disk.
        if zip.has_duplicate_names() || zip.has_overlapping_entries().map_err(damaged)? {
            return Err(damaged("files overlap"));
        }
        let mut names = HashSet::new();
        for i in 0..zip.len() {
            let f = zip.by_index_raw(i).map_err(damaged)?;
            let name = f.name().map_err(damaged)?.into_owned();
            if f.encrypted() {
                return Err(damaged("encrypted"));
            }
            if !matches!(f.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) {
                return Err(damaged("unknown compression"));
            }
            if f.size() > 1 << 20 && f.size() / f.compressed_size().max(1) > MAX_RATIO {
                return Err(damaged(format_args!("{name} is packed suspiciously well")));
            }
            names.insert(name);
        }
        let mut a = Self {
            zip,
            manifest: Manifest {
                format: 0,
                app: String::new(),
                created_at: 0.0,
                playlist_name: None,
                songs: vec![],
            },
        };
        let text = a.bytes(MANIFEST, MAX_MANIFEST)?;
        // The rest of a newer manifest may look different.
        match serde_json::from_slice::<Format>(&text).map_err(damaged)?.format {
            f if f == u64::from(FORMAT) => {}
            f if f > u64::from(FORMAT) => return Err(too_new(format_args!("format {f}"))),
            _ => return Err(damaged("no format")),
        }
        a.manifest = serde_json::from_slice(&text).map_err(damaged)?;
        if a.manifest.songs.is_empty() || a.manifest.songs.len() > MAX_SONGS {
            return Err(damaged("number of songs"));
        }
        names.remove(MANIFEST);
        for (i, s) in a.manifest.songs.iter().enumerate() {
            for f in &s.files {
                if allowed(&f.name).is_none() {
                    return Err(damaged(format_args!("unexpected file {:?}", f.name)));
                }
                names.remove(&entry_name(i, &f.name));
            }
        }
        if let Some(n) = names.iter().next() {
            return Err(damaged(format_args!("unexpected file {n:?}")));
        }
        Ok(a)
    }
    fn bytes(&mut self, name: &str, max: u64) -> Result<Vec<u8>> {
        let f = self.zip.by_name(name).map_err(damaged)?;
        if f.size() > max {
            return Err(damaged(format_args!("{name} is too large")));
        }
        let mut b = vec![];
        // The size in the header is only a claim.
        f.take(max + 1).read_to_end(&mut b).map_err(damaged)?;
        if b.len() as u64 > max {
            return Err(damaged(format_args!("{name} is too large")));
        }
        Ok(b)
    }
    fn json(&mut self, song: usize, f: &ListedFile) -> Result<Vec<u8>> {
        let b = self.bytes(&entry_name(song, &f.name), limit(&f.name))?;
        if b.len() as u64 != f.bytes
            || !kara_media::net::hex(&Sha256::digest(&b)).eq_ignore_ascii_case(&f.sha256)
        {
            return Err(damaged(format_args!("{} does not match its checksum", f.name)));
        }
        Ok(b)
    }
    /// Quick checks of one song: complete, plausible sizes, readable description.
    fn song(&mut self, i: usize) -> Result<Song> {
        let l = self
            .manifest
            .songs
            .get(i)
            .cloned()
            .ok_or_else(|| PipelineError::not_found("song in the archive"))?;
        let mut seen = HashSet::new();
        for f in &l.files {
            let name = entry_name(i, &f.name);
            let max = limit(&f.name);
            let at = self
                .zip
                .index_for_name(&name)
                .ok_or_else(|| damaged(format_args!("{} is missing", f.name)))?;
            let size = self.zip.by_index_raw(at).map_err(damaged)?.size();
            if !seen.insert(&f.name) || size != f.bytes || size > max {
                return Err(damaged(format_args!("size of {}", f.name)));
            }
        }
        let f = l.files.iter().find(|f| f.name == SONG).ok_or_else(|| damaged("no song.json"))?;
        let text = self.json(i, f)?;
        let version = package_version(&text)?;
        if version == PACKAGE_VERSION {
            let s: Song = serde_json::from_slice(&text).map_err(damaged)?;
            let have = |a: &Asset| seen.contains(&a.path);
            if !s.stems.values().chain(&s.video).chain(&s.cover).all(have) {
                return Err(damaged("a file is missing"));
            }
            return Ok(s);
        }
        // Older ones are upgraded in a folder of their own.
        let d = tempdir()?;
        fs::write(d.0.join(SONG), text)?;
        upgrade(&d.0, version)?;
        read_song(&d.0)
    }
    /// Writes a song to `dir` and compares every checksum.
    fn unpack(
        &mut self,
        i: usize,
        dir: &Path,
        ctl: &Control,
        step: &mut dyn FnMut(u64),
    ) -> Result<()> {
        let files = self.manifest.songs[i].files.clone();
        fs::create_dir_all(dir)?;
        for f in files {
            // Checked before, but this is where it would do harm.
            if allowed(&f.name).is_none() {
                return Err(damaged("file name"));
            }
            let mut from = self.zip.by_name(&entry_name(i, &f.name)).map_err(damaged)?;
            let mut out = File::create_new(dir.join(&f.name))?;
            let mut sha = Sha256::new();
            let mut written = Ok(());
            let n = pump(&mut from, f.bytes + 1, ctl, &mut |b| {
                sha.update(b);
                if let Err(e) = out.write_all(b) {
                    written = Err(PipelineError::from(e));
                    return Err(PipelineError::internal("write"));
                }
                step(b.len() as u64);
                Ok(())
            });
            // A read error is the fault of the archive, a write error is not.
            written?;
            let n = n.map_err(|e| if e.is_cancelled() { e } else { damaged(e) })?;
            if n != f.bytes
                || !kara_media::net::hex(&sha.finalize()).eq_ignore_ascii_case(&f.sha256)
            {
                return Err(damaged(format_args!("{} does not match its checksum", f.name)));
            }
            out.sync_all()?;
        }
        Ok(())
    }
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tempdir() -> Result<Temp> {
    let d = std::env::temp_dir().join(format!("kara-{}", new_id()));
    fs::create_dir(&d)?;
    Ok(Temp(d))
}

/// Only the field that is needed, so nothing else takes memory.
#[derive(Deserialize)]
struct Format {
    #[serde(default)]
    format: u64,
}
#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    version: u32,
}
/// Between 1 and the current one.
fn package_version(song: &[u8]) -> Result<u32> {
    match serde_json::from_slice::<Version>(song).map_err(damaged)?.version {
        0 => Err(damaged("no version")),
        v if v > PACKAGE_VERSION => Err(too_new(format_args!("song version {v}"))),
        v => Ok(v),
    }
}
fn read_song(dir: &Path) -> Result<Song> {
    part(dir, SONG)?.ok_or_else(|| damaged("no song.json"))
}
fn part<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<Option<T>> {
    read_json(&dir.join(name)).map_err(|e| {
        tracing::warn!("archive: {}", e.message);
        damaged(format_args!("{name} cannot be read"))
    })
}

/// What an archive contains, before importing it. Checksums of large files are left for the import.
/// One archive at a time, together with imports; [`ErrorCode::RateLimited`] if another one takes
/// too long. Waiting does not occupy a thread.
pub async fn inspect(lib: &Arc<Library>, path: &Path, upload_id: &str) -> Result<ArchiveInfo> {
    let one = tokio::time::timeout(WAIT, lib.archives.clone().acquire_owned())
        .await
        .map_err(|_| PipelineError::new(ErrorCode::RateLimited, "another archive is being read"))?
        .map_err(|e| PipelineError::internal(e.to_string()))?;
    let (lib, path, id) = (lib.clone(), path.to_path_buf(), upload_id.to_string());
    // The turn ends with the work, even if nobody waits for the answer any more.
    work(move || {
        let _one = one;
        look(&lib, &path, &id)
    })
    .await
}
fn look(lib: &Library, path: &Path, upload_id: &str) -> Result<ArchiveInfo> {
    let f = File::open(path)?;
    let bytes = f.metadata()?.len() as f64;
    let mut a = Archive::open(io::BufReader::new(f))?;
    let songs = (0..a.manifest.songs.len())
        .map(|i| {
            let bytes = a.manifest.songs[i].files.iter().map(|f| f.bytes as f64).sum();
            let empty = ArchiveSong {
                index: i as u32,
                title: String::new(),
                artist: String::new(),
                duration_ms: 0,
                bytes,
                has_video: false,
                duplicate_of: None,
                problem: None,
            };
            match a.song(i).and_then(|mut s| {
                tidy(&mut s)?;
                Ok(s)
            }) {
                Ok(s) => ArchiveSong {
                    duplicate_of: duplicate(lib, &s).map(|d| d.id.clone()),
                    has_video: s.video.is_some(),
                    duration_ms: s.duration_ms,
                    title: s.title,
                    artist: s.artist,
                    ..empty
                },
                Err(e) => {
                    tracing::warn!(song = i, error = %e, "unusable song in an archive");
                    ArchiveSong {
                        problem: Some(
                            if e.code == ErrorCode::UnsupportedFormat {
                                "too_new"
                            } else {
                                "damaged"
                            }
                            .into(),
                        ),
                        ..empty
                    }
                }
            }
        })
        .collect();
    Ok(ArchiveInfo {
        upload_id: upload_id.into(),
        playlist_name: a
            .manifest
            .playlist_name
            .as_deref()
            .map(|n| clean(n, 200))
            .filter(|n| !n.is_empty()),
        songs,
        bytes,
    })
}

/// The same recording: from the same page, or with the same names and length.
fn duplicate(lib: &Library, s: &Song) -> Option<Arc<Song>> {
    // A one-off song is about to disappear, so it does not count.
    if let Some(x) = lib.get(&s.id).filter(|x| !x.temporary) {
        return Some(x);
    }
    if let Some(x) = &s.source.external_id
        && let Some(have) = lib.find_by_source(s.source.platform, x).filter(|x| !x.temporary)
    {
        return Some(have);
    }
    let key = |s: &Song| (s.title.trim().to_lowercase(), s.artist.trim().to_lowercase());
    let k = key(s);
    lib.list().into_iter().find(|o| o.duration_ms.abs_diff(s.duration_ms) <= 1000 && key(o) == k)
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}
/// Brings a description from outside into the range that the program itself would produce.
fn tidy(s: &mut Song) -> Result<()> {
    if s.duration_ms == 0 || s.duration_ms > MAX_SONG_MS {
        return Err(damaged("length of the song"));
    }
    let opt = |v: &mut Option<String>, max| {
        *v = v.take().map(|v| clean(&v, max)).filter(|v| !v.is_empty())
    };
    // Somebody has made this song and passed it on.
    (s.temporary, s.confirmed) = (false, true);
    s.title = clean(&s.title, 500);
    s.artist = clean(&s.artist, 500);
    for v in [&mut s.title_reading, &mut s.artist_reading, &mut s.album] {
        opt(v, 500)
    }
    opt(&mut s.musical_key, 16);
    s.tags = s.tags.iter().take(50).map(|t| clean(t, 100)).filter(|t| !t.is_empty()).collect();
    // Used in style sheets.
    s.color = s.color.take().filter(|c| {
        c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
    });
    s.source = public_source(std::mem::replace(
        &mut s.source,
        SourceRef { platform: Platform::Other, url: None, external_id: None, uploader: None },
    ));
    opt(&mut s.source.url, 2000);
    opt(&mut s.source.external_id, 256);
    opt(&mut s.source.uploader, 500);
    let good = |v: Option<f32>, a: f32, b: f32| v.filter(|v| (a..=b).contains(v));
    s.bpm = good(s.bpm, 20.0, 400.0);
    s.difficulty = good(s.difficulty, 1.0, 10.0);
    s.difficulty_parts = s.difficulty_parts.take().filter(|p| {
        [p.range, p.leaps, p.speed, p.runs, p.long_notes].iter().all(|v| (0.0..=1.0).contains(v))
    });
    s.contour = s.contour.take().filter(|c| {
        c.len() == 64 && c.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z' | b'.'))
    });
    s.range = s
        .range
        .take()
        .filter(|r| [r.low, r.high, r.p10, r.p90].iter().all(|v| (0.0..=127.0).contains(v)));
    s.preview_ms = s.preview_ms.min(s.duration_ms);
    s.sections.retain(|x| x.start_ms < x.end_ms && x.start_ms < s.duration_ms);
    s.sections.truncate(200);
    s.parts = s.parts.clamp(1, 4);
    for q in [&mut s.quality.lyrics, &mut s.quality.timing, &mut s.quality.melody] {
        *q = if q.is_finite() { q.clamp(0.0, 1.0) } else { 0.0 }
    }
    Ok(())
}

/// Length of a FLAC file from its header; an error if it is something else.
fn flac_ms(p: &Path) -> Result<u32> {
    let mut h = [0u8; 26];
    File::open(p)?.read_exact(&mut h).map_err(|_| damaged("not a FLAC file"))?;
    let rate = u32::from_be_bytes([0, h[18], h[19], h[20]]) >> 4;
    let samples =
        u64::from(h[21] & 15) << 32 | u64::from(u32::from_be_bytes([h[22], h[23], h[24], h[25]]));
    if &h[..4] != b"fLaC" || h[4] & 127 != 0 || rate == 0 {
        return Err(damaged("not a FLAC file"));
    }
    Ok((samples * 1000 / u64::from(rate)).min(u32::MAX as u64) as u32)
}
fn has_magic(p: &Path) -> Result<bool> {
    let mut h = vec![];
    File::open(p)?.take(16).read_to_end(&mut h)?;
    let at = |i: usize, m: &[u8]| h.get(i..i + m.len()) == Some(m);
    Ok(match p.extension().and_then(|e| e.to_str()) {
        Some("jpg" | "jpeg") => at(0, b"\xff\xd8\xff"),
        Some("png") => at(0, b"\x89PNG"),
        Some("webp") => at(0, b"RIFF") && at(8, b"WEBP"),
        Some("mp4" | "m4v") => at(4, b"ftyp"),
        Some("webm" | "mkv") => at(0, b"\x1a\x45\xdf\xa3"),
        _ => false,
    })
}

/// Checks an unpacked song and rewrites its description from what is really there.
fn settle(dir: &Path) -> Result<Song> {
    let version = package_version(&fs::read(dir.join(SONG)).map_err(damaged)?)?;
    if version < PACKAGE_VERSION {
        upgrade(dir, version).map_err(|e| damaged(e.message))?
    }
    let mut s = read_song(dir)?;
    tidy(&mut s)?;

    let gain = |a: &Asset| if a.gain_db.is_finite() { a.gain_db.clamp(-40.0, 40.0) } else { 0.0 };
    let mut stems = BTreeMap::new();
    for (k, a) in &s.stems {
        if stem_kind(k).is_none() || allowed(&a.path) != Some(FileKind::Audio) {
            return Err(damaged("audio file"));
        }
        // All stems play together.
        if flac_ms(&dir.join(&a.path))?.abs_diff(s.duration_ms) > 1000 {
            return Err(damaged("the files differ in length"));
        }
        stems.insert(k.clone(), asset_in(dir, &a.path, gain(a))?);
    }
    s.stems = stems;
    for (a, kind) in [(&mut s.video, FileKind::Video), (&mut s.cover, FileKind::Image)] {
        let Some(x) = a else { continue };
        if allowed(&x.path) != Some(kind) || !has_magic(&dir.join(&x.path))? {
            return Err(damaged("picture or video"));
        }
        *a = Some(asset_in(dir, &x.path, gain(x))?);
    }

    let chart: Option<Chart> = part(dir, CHART)?;
    if let Some(c) = &chart {
        validate_chart(c)?;
        let long = |t: &str, n: usize| t.chars().count() > n;
        let bad = |l: &kara_core::Line| {
            long(&l.id, 64)
                || l.tokens.len() > 1000
                || l.translations.len() > 32
                || l.tokens.iter().any(|t| {
                    long(&t.text, 200)
                        || t.ruby.as_deref().is_some_and(|r| long(r, 200))
                        || t.roman.as_deref().is_some_and(|r| long(r, 200))
                })
                || l.translations.iter().any(|(k, v)| long(k, 32) || long(v, 2000))
        };
        if c.lines.len() > 10_000
            || c.notes.len() > 100_000
            || c.beats_ms.len() > 100_000
            || c.downbeats_ms.len() > 100_000
            || c.lines.iter().any(bad)
        {
            return Err(damaged("chart"));
        }
    }
    let f0: Option<F0Track> = part(dir, F0)?;
    if f0.as_ref().is_some_and(|f| {
        !(f.hop_ms.is_finite() && f.hop_ms >= 1.0)
            || f.cents.len() != f.rms_db.len()
            || f.cents.len() as f32 * f.hop_ms > s.duration_ms as f32 + 5000.0
    }) {
        return Err(damaged("pitch track"));
    }
    let conflicts: Vec<LyricConflict> = part(dir, CONFLICTS)?.unwrap_or_default();
    let candidates: Vec<LyricCandidate> = part(dir, CANDIDATES)?.unwrap_or_default();
    if conflicts.len() > 10_000 || candidates.len() > 1000 {
        return Err(damaged("lyrics"));
    }

    let r = &s.readiness;
    let (lines, notes) =
        chart.as_ref().map_or((false, false), |c| (!c.lines.is_empty(), !c.notes.is_empty()));
    let stem = |k: StemKind| s.stems.contains_key(k.key());
    s.readiness = Readiness {
        stems: stem(StemKind::Instrumental),
        playable: stem(StemKind::Instrumental) || stem(StemKind::Original),
        lyrics: lines,
        timing: r.timing && lines,
        melody: r.melody && notes && f0.is_some(),
        video: s.video.is_some(),
    };
    s.quality.conflicts = conflicts.iter().filter(|c| !c.resolved).count() as u32;
    if !s.readiness.playable {
        return Err(damaged("no audio"));
    }
    // Anything that the description does not mention would stay forever.
    for e in fs::read_dir(dir)?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let used = allowed(&n) == Some(FileKind::Json)
            || s.stems.values().chain(&s.video).chain(&s.cover).any(|a| a.path == n);
        if !used {
            fs::remove_file(e.path())?
        }
    }
    Ok(s)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Added,
    Replaced,
    /** Was in the library and stays as it is. */
    Existing,
}
#[derive(Debug, Clone, Default)]
pub struct Imported {
    /// In the order of the archive.
    pub songs: Vec<(u32, Arc<Song>, Outcome)>,
    /// One damaged song does not keep the others out.
    pub failed: Vec<(u32, PipelineError)>,
}

/// How a song was processed again on another computer.
#[derive(Debug, Clone)]
pub struct Redone {
    pub song: String,
    /// Only the voices were separated again: lyrics, times and notes stay.
    pub keep_chart: bool,
    /// The lyrics were searched again.
    pub new_lyrics: bool,
}

struct Staging {
    root: PathBuf,
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Pipeline {
    /// Prepares a download. Blocking; see [`export`].
    pub fn export(
        &self,
        opts: &ExportOptions,
        playlist_name: Option<&str>,
        ctl: &Control,
    ) -> Result<Arc<Export>> {
        Ok(Arc::new(export(self.library(), opts, playlist_name, ctl)?))
    }
    /// Reads the table of contents of an uploaded archive.
    pub async fn inspect_archive(&self, upload_id: &str) -> Result<ArchiveInfo> {
        inspect(self.library(), &self.upload(upload_id)?, upload_id).await
    }
    /// Adds songs from an uploaded archive; no `indexes` means all of them.
    pub async fn import_archive(
        self: &Arc<Self>,
        upload_id: &str,
        indexes: &[u32],
        dup: OnDuplicate,
        by: Option<String>,
        ctl: &Control,
    ) -> Result<Imported> {
        let path = self.upload(upload_id)?;
        self.import_archive_file(&path, indexes, dup, by, ctl).await
    }
    /// The lyrics that go along when another computer processes the song again.
    pub fn lyrics_to_send(&self, song: &str) -> Result<Option<String>> {
        let lib = self.library();
        crate::stages::redo::lyrics_to_send(lib, &*lib.require(song)?)
    }
    /// Puts a song that another computer has processed again in the place of `redone.song`. What
    /// belongs to the song here stays, see [`crate::stages::redo::merge`].
    pub async fn import_redone(
        self: &Arc<Self>,
        path: &Path,
        redone: Redone,
        ctl: &Control,
    ) -> Result<Arc<Song>> {
        let lib = self.library().clone();
        let one = Arc::new(
            tokio::select! { p = lib.archives.clone().acquire_owned() => p.map_err(|e| PipelineError::internal(e.to_string()))?, () = ctl.cancel.cancelled() => return Err(PipelineError::cancelled()) },
        );
        let (p, path, c, turn) = (self.clone(), path.to_path_buf(), ctl.clone(), one.clone());
        let (staging, staged, out) = work(move || {
            let _turn = turn;
            p.stage(&path, &[0], OnDuplicate::Replace, &c)
        })
        .await?;
        let Some((i, new)) = staged.into_iter().next() else {
            return Err(out
                .failed
                .into_iter()
                .next()
                .map_or_else(|| damaged("no song inside"), |f| f.1));
        };
        self.look_inside(&staging.root.join(i.to_string()), &new, ctl).await?;
        ctl.check()?;
        let p = self.clone();
        let song = work(move || {
            let lib = p.library();
            let _one = lib.adopting();
            let old = lib.require(&redone.song)?;
            if p.active_songs().contains(&old.id) {
                return Err(PipelineError::new(
                    ErrorCode::Conflict,
                    "this song is being processed",
                ));
            }
            if new.duration_ms.abs_diff(old.duration_ms) > 1000 {
                return Err(damaged("this is another recording"));
            }
            let dir = staging.root.join(i.to_string());
            let song = crate::stages::redo::merge(lib, &old, new, &dir, &redone)?;
            lib.adopt(&dir, song, true)
        })
        .await?;
        self.emit(PipelineEvent::SongUpdated((*song).clone()));
        Ok(song)
    }
    /// Unpacks next to the library, checks everything, and only then moves the songs in.
    /// After an error or cancellation the library is as before.
    pub async fn import_archive_file(
        self: &Arc<Self>,
        path: &Path,
        indexes: &[u32],
        dup: OnDuplicate,
        by: Option<String>,
        ctl: &Control,
    ) -> Result<Imported> {
        let lib = self.library().clone();
        // One at a time, so that many large ones do not add up.
        let one = Arc::new(
            tokio::select! { p = lib.archives.clone().acquire_owned() => p.map_err(|e| PipelineError::internal(e.to_string()))?, () = ctl.cancel.cancelled() => return Err(PipelineError::cancelled()) },
        );
        let (p, path, mut want, c, turn) =
            (self.clone(), path.to_path_buf(), indexes.to_vec(), ctl.clone(), one.clone());
        want.sort_unstable();
        want.dedup();
        let (staging, mut staged, mut out) = work(move || {
            let _turn = turn;
            p.stage(&path, &want, dup, &c)
        })
        .await?;

        // With the media tools, look inside as well: a matching checksum only proves that nothing
        // got lost.
        for (n, (i, s)) in std::mem::take(&mut staged).into_iter().enumerate() {
            match self.look_inside(&staging.root.join(i.to_string()), &s, ctl).await {
                Ok(()) => staged.push((i, s)),
                Err(e) if e.is_fatal() => return Err(e),
                Err(e) => out.failed.push((i, e)),
            }
            (ctl.progress)(
                0.9 + 0.08 * (n + 1) as f32 / (staged.len() + out.failed.len()).max(n + 1) as f32,
            );
        }
        ctl.check()?;

        let p = self.clone();
        let out = work(move || Ok(p.commit(&staging, staged, dup, by, out))).await?;
        for (_, s, o) in &out.songs {
            if *o != Outcome::Existing {
                self.emit(PipelineEvent::SongUpdated((**s).clone()))
            }
        }
        for (i, e) in &out.failed {
            tracing::warn!(song = i, error = %e, "song from an archive not imported")
        }
        (ctl.progress)(1.0);
        Ok(out)
    }

    /// Decodes every media file of an unpacked song.
    async fn look_inside(&self, dir: &Path, s: &Song, ctl: &Control) -> Result<()> {
        let mut files: Vec<(&str, FileKind)> = s
            .stems
            .values()
            .map(|a| (a.path.as_str(), FileKind::Audio))
            .chain(s.video.iter().map(|a| (a.path.as_str(), FileKind::Video)))
            .chain(s.cover.iter().map(|a| (a.path.as_str(), FileKind::Image)))
            .collect();
        files.sort_by_key(|f| f.0);
        files.dedup();
        for (f, kind) in files {
            self.media.check(&dir.join(f), kind, &ctl.cancel).await?
        }
        Ok(())
    }

    #[allow(clippy::type_complexity)]
    fn stage(
        &self,
        path: &Path,
        want: &[u32],
        dup: OnDuplicate,
        ctl: &Control,
    ) -> Result<(Staging, Vec<(u32, Song)>, Imported)> {
        let lib = self.library();
        let mut a = Archive::open(io::BufReader::new(File::open(path)?))?;
        let all: Vec<u32> = if want.is_empty() {
            (0..a.manifest.songs.len() as u32).collect()
        } else {
            want.to_vec()
        };
        let (mut out, mut todo) = (Imported::default(), vec![]);
        for i in all {
            match a.song(i as usize) {
                Ok(s) => match duplicate(lib, &s).filter(|_| dup == OnDuplicate::Skip) {
                    Some(have) => out.songs.push((i, have, Outcome::Existing)),
                    None => todo.push(i),
                },
                Err(e) => out.failed.push((i, e)),
            }
        }
        let total: u64 =
            todo.iter().flat_map(|i| &a.manifest.songs[*i as usize].files).map(|f| f.bytes).sum();
        if kara_ml::disk_free_bytes(lib.root())
            .is_some_and(|free| free < total.saturating_add(SPARE))
        {
            return Err(PipelineError::new(
                ErrorCode::DiskFull,
                format!("{} MB needed", total >> 20),
            ));
        }
        let staging =
            Staging { root: lib.root().join(format!("{}{}", crate::library::STAGING, new_id())) };
        fs::create_dir_all(&staging.root)?;
        let (mut done, mut staged) = (0u64, vec![]);
        for i in todo {
            let dir = staging.root.join(i.to_string());
            let r = a
                .unpack(i as usize, &dir, ctl, &mut |n| {
                    done += n;
                    (ctl.progress)(0.9 * done as f32 / total.max(1) as f32)
                })
                .and_then(|()| settle(&dir));
            match r {
                Ok(s) => staged.push((i, s)),
                Err(e) if e.is_fatal() => return Err(e),
                Err(e) => {
                    let _ = fs::remove_dir_all(&dir);
                    out.failed.push((i, e))
                }
            }
        }
        Ok((staging, staged, out))
    }

    fn commit(
        &self,
        staging: &Staging,
        staged: Vec<(u32, Song)>,
        dup: OnDuplicate,
        by: Option<String>,
        mut out: Imported,
    ) -> Imported {
        let lib = self.library();
        // Two imports of the same archive at once must see each other's songs.
        let _one = lib.adopting();
        let start = now();
        for (n, (i, mut s)) in staged.into_iter().enumerate() {
            let have = duplicate(lib, &s);
            let old = match (have, dup) {
                (Some(have), OnDuplicate::Skip) => {
                    out.songs.push((i, have, Outcome::Existing));
                    continue;
                }
                (Some(have), OnDuplicate::Replace) => Some(have),
                _ => None,
            };
            if let Some(o) = &old
                && self.active_songs().contains(&o.id)
            {
                out.failed.push((
                    i,
                    PipelineError::new(ErrorCode::Conflict, "this song is being processed"),
                ));
                continue;
            }
            // Queues, playlists and scores keep pointing to the song that is replaced.
            s.id = match &old {
                Some(o) => o.id.clone(),
                // Ids from outside could be names that the system reserves.
                None => uuid::Uuid::parse_str(&s.id)
                    .map(|u| u.to_string())
                    .ok()
                    .filter(|id| lib.is_free(id))
                    .unwrap_or_else(new_id),
            };
            // The newest song comes first in the library, so the first of the archive gets the
            // latest time.
            (s.added_at, s.added_by, s.play_count, s.last_played_at) =
                old.as_ref().map_or((start - n as f64, by.clone(), 0, None), |o| {
                    (o.added_at, o.added_by.clone(), o.play_count, o.last_played_at)
                });
            let dir = staging.root.join(i.to_string());
            let r = (|| {
                if let Some(mut c) = read_json::<Chart>(&dir.join(CHART))? {
                    c.song_id = s.id.clone();
                    write_json(&dir.join(CHART), &c)?
                }
                lib.adopt(&dir, s, old.is_some())
            })();
            match r {
                Ok(s) => out.songs.push((
                    i,
                    s,
                    if old.is_some() { Outcome::Replaced } else { Outcome::Added },
                )),
                Err(e) => out.failed.push((i, e)),
            }
        }
        out.songs.sort_by_key(|s| s.0);
        out.failed.sort_by_key(|s| s.0);
        out
    }
}
async fn work<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| PipelineError::internal(format!("task failed: {e}")))?
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
