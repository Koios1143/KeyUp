//! The `.kuskin` file: a ZIP containing `skin.json` and files in fixed folders.
//! As with `.kara`: filenames are checked against an allowlist, size is limited before and after
//! unpacking, each file's format is judged by its content, and images and sound effects are
//! re-encoded. Unpack into a temporary folder and rename to the final name only when everything
//! succeeds.
use super::{css, sound};
use crate::{
    error::{ApiResult, AppError},
    images,
    util::{clean_text, is_color},
};
use kara_core::*;
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const FORMAT: u64 = 1;
/// The total of all files in a skin must not exceed this, before or after import.
pub const MAX_BYTES: u64 = 100 << 20;
pub const MAX_FILES: usize = 200;
const MAX_JSON: u64 = 64 << 10;
const MAX_NOTE: u64 = 64 << 10;
/// Large files compressed smaller than this ratio are rejected.
const MAX_RATIO: u64 = 200;
pub const INFO: &str = "skin.json";
pub const STYLE: &str = "style.css";

/// The role of a file. The extension does not matter: each slot holds one file, and the format is
/// judged by content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot {
    Rank,
    Judge,
    Background,
    Font,
    Sound,
    Image,
    Style,
    /** License and description */
    Note,
}
impl Slot {
    /// Whether `style.css` can use this file.
    pub fn in_css(self) -> bool {
        matches!(self, Slot::Rank | Slot::Judge | Slot::Background | Slot::Font | Slot::Image)
    }
    pub fn limit(self) -> u64 {
        match self {
            Slot::Rank | Slot::Judge | Slot::Background | Slot::Image | Slot::Font => 30 << 20,
            Slot::Sound => 10 << 20,
            Slot::Style => css::MAX_CSS as u64,
            Slot::Note => MAX_NOTE,
        }
    }
}
const RANKS: [&str; 10] = ["sss_plus", "sss", "ss", "s", "aaa", "aa", "a", "b", "c", "d"];
const JUDGES: [&str; 3] = ["perfect", "great", "good"];
const SOUNDS: [&str; 6] = ["select", "confirm", "countdown", "start", "result", "rank_up"];
const NOTES: [&str; 3] = ["license", "readme", "credits"];

/// Drop the extension and lowercase. The same file written differently gets the same name.
pub fn stem(path: &str) -> String {
    path.rsplit_once('.')
        .filter(|(_, e)| !e.contains('/'))
        .map_or(path, |x| x.0)
        .to_ascii_lowercase()
}
/// Only fixed folders and filenames are accepted; any other name is None.
pub fn slot(path: &str) -> Option<Slot> {
    let (name, ext) = path.rsplit_once('.').filter(|(_, e)| !e.contains('/')).unwrap_or((path, ""));
    if ext.len() > 5 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let name = name.to_ascii_lowercase();
    let Some((dir, n)) = name.split_once('/') else {
        let ext = ext.to_ascii_lowercase();
        return if name == "style" && ext == "css" {
            Some(Slot::Style)
        } else if NOTES.contains(&&*name) && matches!(&*ext, "txt" | "md") {
            Some(Slot::Note)
        } else {
            None
        };
    };
    if n.is_empty()
        || n.len() > 60
        || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    // Windows cannot use these names as filenames.
    if matches!(n, "con" | "prn" | "aux" | "nul")
        || (n.len() == 4
            && (n.starts_with("com") || n.starts_with("lpt"))
            && n.as_bytes()[3].is_ascii_digit())
    {
        return None;
    }
    match dir {
        "ranks" => RANKS.contains(&n).then_some(Slot::Rank),
        "judges" => JUDGES.contains(&n).then_some(Slot::Judge),
        "sounds" => SOUNDS.contains(&n).then_some(Slot::Sound),
        "backgrounds" => Some(Slot::Background),
        "fonts" => Some(Slot::Font),
        "images" => Some(Slot::Image),
        _ => None,
    }
}
fn font(b: &[u8]) -> Option<&'static str> {
    match b.get(..4)? {
        b"wOF2" => Some("woff2"),
        b"OTTO" => Some("otf"),
        [0, 1, 0, 0] | b"true" => Some("ttf"),
        _ => None,
    }
}

/// Check and convert one file. Returns the content to store and its description; `style.css` is
/// checked separately, because the existing files must be known first.
pub fn accept(path: &str, bytes: Vec<u8>) -> ApiResult<(SkinFile, Vec<u8>)> {
    let s = slot(path).ok_or_else(|| AppError::new(ErrorCode::SkinInvalid, "unexpected file"))?;
    if bytes.len() as u64 > s.limit() {
        return Err(AppError::new(ErrorCode::FileTooLarge, "file is too large"));
    }
    let (mut width, mut height, mut duration_ms) = (None, None, None);
    let (bytes, ext) = match s {
        Slot::Rank | Slot::Judge | Slot::Image | Slot::Background => {
            // Other formats (such as GIF) are not accepted, same as slideshow backgrounds.
            if !(bytes.starts_with(&[0xFF, 0xD8, 0xFF])
                || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
            {
                return Err(AppError::new(
                    ErrorCode::UnsupportedFormat,
                    "pictures must be PNG, WebP or JPEG",
                ));
            }
            let side = match s {
                Slot::Background => 3840,
                Slot::Image => 2560,
                _ => 1024,
            };
            let (b, ext, w, h) = images::redraw(&bytes, side, s == Slot::Background)?;
            (width, height) = (Some(w), Some(h));
            (b, ext)
        }
        Slot::Font => {
            let ext = font(&bytes).ok_or_else(|| {
                AppError::new(ErrorCode::UnsupportedFormat, "fonts must be WOFF2, TTF or OTF")
            })?;
            (bytes, ext)
        }
        Slot::Sound => {
            let (b, ms) = sound::encode(bytes)?;
            duration_ms = Some(ms);
            (b, "flac")
        }
        Slot::Style => (bytes, "css"),
        Slot::Note => {
            if std::str::from_utf8(&bytes).is_err() {
                return Err(AppError::new(ErrorCode::UnsupportedFormat, "text must be UTF-8"));
            }
            (bytes, "txt")
        }
    };
    Ok((
        SkinFile {
            path: format!("{}.{ext}", stem(path)),
            bytes: bytes.len() as f64,
            width,
            height,
            duration_ms,
        },
        bytes,
    ))
}

/// The contents of `skin.json`.
#[derive(serde::Serialize, serde::Deserialize)]
struct Info {
    #[serde(default)]
    format: u64,
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    /// The KeyUp version it was made with.
    #[serde(default)]
    app: String,
    #[serde(default)]
    theme: SkinTheme,
    /// Which parts it has, for people to read; on import this is determined from the files and
    /// settings.
    #[serde(default)]
    parts: Vec<serde_json::Value>,
}
#[derive(serde::Deserialize)]
struct Format {
    #[serde(default)]
    format: u64,
}

fn within(name: &str, v: Option<f32>, lo: f32, hi: f32) -> ApiResult<()> {
    if v.is_none_or(|v| (lo..=hi).contains(&v)) {
        Ok(())
    } else {
        Err(AppError::invalid(format!("{name} must be {lo}..{hi}")))
    }
}
pub fn check_theme(t: &SkinTheme) -> ApiResult<()> {
    if t.colors.as_ref().is_some_and(|c| c.len() != 5 || !c.iter().all(|c| is_color(c))) {
        return Err(AppError::invalid("theme.colors must be five #rrggbb values"));
    }
    let (l, p) = (&t.lyrics, &t.pitch);
    for (name, c) in [
        ("lyrics.outline_color", &l.outline_color),
        ("lyrics.unsung", &l.unsung),
        ("lyrics.sung", &l.sung),
        ("pitch.note", &p.note),
        ("pitch.trail", &p.trail),
        ("pitch.perfect", &p.perfect),
        ("pitch.great", &p.great),
        ("pitch.good", &p.good),
    ] {
        if c.as_ref().is_some_and(|c| !is_color(c)) {
            return Err(AppError::invalid(format!("theme.{name} must be #rrggbb")));
        }
    }
    for (name, v, lo, hi) in [
        ("radius_px", t.radius_px, 0.0, 60.0),
        ("glass_opacity", t.glass_opacity, 0.0, 1.0),
        ("glass_blur_px", t.glass_blur_px, 0.0, 120.0),
        ("lyrics.scale", l.scale, 0.3, 4.0),
        ("lyrics.outline", l.outline, 0.0, 20.0),
        ("lyrics.idle_opacity", l.idle_opacity, 0.2, 1.0),
        ("pitch.note_width", p.note_width, 0.4, 2.5),
        ("pitch.trail_width", p.trail_width, 0.4, 2.5),
    ] {
        within(&format!("theme.{name}"), v, lo, hi)?;
    }
    if t.font.as_ref().is_some_and(|f| f.is_empty() || f.len() > 100 || !crate::util::is_id(f)) {
        return Err(AppError::invalid("theme.font must be a built-in font"));
    }
    Ok(())
}

fn damaged(m: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::SkinInvalid, format!("damaged skin: {m}"))
}
/// Point out which file it is.
pub fn at(mut e: AppError, path: &str) -> AppError {
    e.0.file = Some(clean_text(path, 100));
    e
}

/// Check the number of directory entries first, because the zip library reads the whole directory
/// into memory. The end record must be at the very end of the file with the directory immediately
/// before it, so the library uses the same record.
fn check_end(r: &mut (impl Read + Seek)) -> ApiResult<()> {
    let len = r.seek(SeekFrom::End(0))?;
    let mut e = [0u8; 22];
    if len < 22 {
        return Err(damaged("not a ZIP file"));
    }
    r.seek(SeekFrom::Start(len - 22))?;
    r.read_exact(&mut e)?;
    let (u16_at, u32_at) = (
        |i: usize| u16::from_le_bytes([e[i], e[i + 1]]) as u64,
        |i: usize| u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]) as u64,
    );
    let (count, size, start) = (u16_at(10), u32_at(12), u32_at(16));
    if !e.starts_with(b"PK\x05\x06")
        || u16_at(20) != 0
        || u16_at(4) != 0
        || u16_at(6) != 0
        || u16_at(8) != count
    {
        return Err(damaged("not a ZIP file"));
    }
    if count > MAX_FILES as u64 * 2 || size > 1 << 20 {
        return Err(damaged("too many files"));
    }
    if count == 0 || size < count * 46 || start + size != len - 22 {
        return Err(damaged("table of contents"));
    }
    Ok(())
}
/// Files the operating system adds to a ZIP on its own.
fn junk(n: &str) -> bool {
    n.ends_with('/')
        || n.starts_with("__MACOSX/")
        || matches!(n.rsplit('/').next(), Some(".DS_Store" | "Thumbs.db" | "desktop.ini"))
}

pub struct Unpacked {
    pub name: String,
    pub author: String,
    pub version: String,
    pub theme: SkinTheme,
    pub files: Vec<SkinFile>,
    pub css: bool,
}
/// Unpack the files into `dir`. On failure the caller deletes the folder.
pub fn unpack(mut r: impl Read + Seek, dir: &Path) -> ApiResult<Unpacked> {
    check_end(&mut r)?;
    let mut zip = ZipArchive::new(r).map_err(damaged)?;
    if zip.has_duplicate_names() || zip.has_overlapping_entries().map_err(damaged)? {
        return Err(damaged("files overlap"));
    }
    let (mut names, mut total) = (vec![], 0u64);
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(damaged)?;
        let n = f.name().map_err(damaged)?.into_owned();
        if junk(&n) {
            continue;
        }
        if f.encrypted() {
            return Err(at(damaged("encrypted"), &n));
        }
        if !matches!(f.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) {
            return Err(at(damaged("unknown compression"), &n));
        }
        if f.size() > 1 << 20 && f.size() / f.compressed_size().max(1) > MAX_RATIO {
            return Err(at(damaged("packed suspiciously well"), &n));
        }
        total = total.saturating_add(f.size());
        names.push((i, n));
    }
    if total > MAX_BYTES {
        return Err(AppError::new(ErrorCode::FileTooLarge, "the skin is too large"));
    }
    if names.len() > MAX_FILES {
        return Err(AppError::new(ErrorCode::SkinLimit, "too many files"));
    }
    // Compressing a whole folder adds one extra level on the outside.
    let root = names
        .iter()
        .find(|(_, n)| n == INFO)
        .map(|_| String::new())
        .or_else(|| {
            names.iter().find_map(|(_, n)| {
                let r = n.strip_suffix(INFO)?;
                (r.matches('/').count() == 1 && r.ends_with('/')).then(|| r.to_string())
            })
        })
        .ok_or_else(|| damaged("no skin.json"))?;
    let mut read = |i: usize, name: &str, max: u64| -> ApiResult<Vec<u8>> {
        let f = zip.by_index(i).map_err(damaged)?;
        let large = || at(AppError::new(ErrorCode::FileTooLarge, "file is too large"), name);
        if f.size() > max {
            return Err(large());
        }
        // The size written in the header is not necessarily true.
        let mut b = vec![];
        f.take(max + 1).read_to_end(&mut b).map_err(|e| at(damaged(e), name))?;
        if b.len() as u64 > max { Err(large()) } else { Ok(b) }
    };
    let (mut info, mut style, mut files, mut kept) = (None, None, BTreeMap::new(), 0u64);
    for (i, full) in &names {
        let n = full.strip_prefix(&root).ok_or_else(|| at(damaged("unexpected file"), full))?;
        if n == INFO {
            let b = read(*i, n, MAX_JSON)?;
            let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b);
            match serde_json::from_slice::<Format>(b).map_err(|e| at(damaged(e), n))?.format {
                FORMAT => {}
                f if f > FORMAT => {
                    return Err(AppError::new(ErrorCode::SkinNewer, format!("format {f}")));
                }
                _ => return Err(at(damaged("no format"), n)),
            }
            let x: Info = serde_json::from_slice(b).map_err(|e| at(damaged(e), n))?;
            check_theme(&x.theme).map_err(|e| at(e, n))?;
            info = Some(x);
            continue;
        }
        let s = slot(n).ok_or_else(|| at(damaged("unexpected file"), n))?;
        let b = read(*i, n, s.limit())?;
        let (f, b) = accept(n, b).map_err(|e| at(e, n))?;
        kept += b.len() as u64;
        if kept > MAX_BYTES {
            return Err(AppError::new(ErrorCode::FileTooLarge, "the skin is too large"));
        }
        if s == Slot::Style {
            style = Some(b);
            continue;
        }
        // Fixed folders and checked filenames cannot leave `dir`.
        let to = dir.join(&f.path);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&to, b)?;
        if files.insert(stem(&f.path), f).is_some() {
            return Err(at(damaged("two files with the same name"), n));
        }
    }
    let info = info.ok_or_else(|| damaged("no skin.json"))?;
    if let Some(b) = &style {
        let text = std::str::from_utf8(b).map_err(|_| {
            at(AppError::new(ErrorCode::UnsupportedFormat, "text must be UTF-8"), STYLE)
        })?;
        check_css(text, &|p| files.contains_key(&stem(p)))?;
        std::fs::write(dir.join(STYLE), b)?;
    }
    let name = clean_text(&info.name, 60);
    if name.is_empty() {
        return Err(at(damaged("no name"), INFO));
    }
    Ok(Unpacked {
        name,
        author: clean_text(&info.author, 60),
        version: clean_text(&info.version, 20),
        theme: info.theme,
        files: files.into_values().collect(),
        css: style.is_some(),
    })
}
pub fn check_css(text: &str, exists: &dyn Fn(&str) -> bool) -> ApiResult<String> {
    css::check(text, exists).map_err(|p| {
        let mut e = AppError::new(
            ErrorCode::SkinCss,
            format!("style.css line {}: {:?} {}", p[0].line, p[0].rule, p[0].text),
        );
        (e.0.css, e.0.file) = (p, Some(STYLE.into()));
        e
    })
}

/// Images, sound effects and fonts are already compressed; only text is compressed again.
pub fn pack(skin: &Skin, dir: &Path) -> ApiResult<Vec<u8>> {
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    let zipped = |e: zip::result::ZipError| AppError::internal(e);
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let text = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let info = Info {
        format: FORMAT,
        name: skin.name.clone(),
        author: skin.author.clone(),
        version: skin.version.clone(),
        app: env!("CARGO_PKG_VERSION").into(),
        theme: skin.theme.clone(),
        parts: super::parts(skin).iter().map(serde_json::to_value).collect::<Result<_, _>>()?,
    };
    z.start_file(INFO, text).map_err(zipped)?;
    z.write_all(&serde_json::to_vec_pretty(&info)?)?;
    if skin.css {
        z.start_file(STYLE, text).map_err(zipped)?;
        z.write_all(&std::fs::read(dir.join(STYLE))?)?;
    }
    for f in &skin.files {
        z.start_file(&f.path, plain).map_err(zipped)?;
        std::io::copy(&mut std::fs::File::open(dir.join(&f.path))?, &mut z)?;
    }
    Ok(z.finish().map_err(zipped)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::RgbaImage::from_fn(w, h, |x, _| {
            image::Rgba([200, 30, 30, if alpha && x < w / 4 { 0 } else { 255 }])
        })
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
        out.into_inner()
    }
    fn wav(ms: u32) -> Vec<u8> {
        let n = 8000 * ms / 1000 * 2;
        [
            &b"RIFF"[..],
            &(36 + n).to_le_bytes(),
            b"WAVEfmt ",
            &16u32.to_le_bytes(),
            &1u16.to_le_bytes(),
            &1u16.to_le_bytes(),
            &8000u32.to_le_bytes(),
            &16000u32.to_le_bytes(),
            &2u16.to_le_bytes(),
            &16u16.to_le_bytes(),
            b"data",
            &n.to_le_bytes(),
            &(0..n).map(|i| (i % 251 * (i % 7)) as u8).collect::<Vec<_>>(),
        ]
        .concat()
    }
    fn build(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(vec![]));
        for (n, b) in files {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("kuskin-{}", crate::util::new_id()));
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn open(b: Vec<u8>) -> ApiResult<Unpacked> {
        let d = Dir::new();
        unpack(Cursor::new(b), &d.0)
    }
    fn code(b: Vec<u8>) -> (ErrorCode, Option<String>) {
        match open(b) {
            Ok(_) => panic!("accepted"),
            Err(e) => (e.0.code, e.0.file),
        }
    }
    const JSON: &[u8] = br##"{"format":1,"name":"Flower","author":"Mika","theme":{"colors":["#ffffff","#000000","#111111","#222222","#333333"],"later":1}}"##;

    #[test]
    fn names_are_an_allow_list() {
        for (p, s) in [
            ("ranks/sss_plus.png", Slot::Rank),
            ("RANKS/S.PNG", Slot::Rank),
            ("judges/perfect.webp", Slot::Judge),
            ("backgrounds/night-1.jpg", Slot::Background),
            ("fonts/lyrics.woff2", Slot::Font),
            ("sounds/rank_up.wav", Slot::Sound),
            ("images/a_b", Slot::Image),
            ("style.css", Slot::Style),
            ("LICENSE.txt", Slot::Note),
        ] {
            assert_eq!(slot(p), Some(s), "{p}");
        }
        for p in [
            "",
            "/",
            "ranks/",
            "ranks/e.png",
            "judges/miss.png",
            "sounds/x.wav",
            "../style.css",
            "images/../a.png",
            "images//a.png",
            "images/a/b.png",
            "images/a.b.png",
            "images\\a.png",
            "/images/a.png",
            "C:/a.png",
            "images/con.png",
            "images/COM1.png",
            "images/圖.png",
            "images/a b.png",
            "images/a:b.png",
            "script.js",
            "style.css.js",
            "style",
            "skin.json",
            "images/a.toolongext",
            "images/a.p%6eg",
        ] {
            assert_eq!(slot(p), None, "{p}");
        }
        assert_eq!((stem("Images/A.PNG"), stem("a.b/c")), ("images/a".into(), "a.b/c".into()));
    }
    #[test]
    fn a_skin_survives_a_round_trip() {
        let d = Dir::new();
        let css = b"[data-skin=nav]{background:url(images/bar.webp)}";
        let raw = build(&[
            ("flower/skin.json", JSON),
            ("flower/ranks/S.png", &png(2000, 1000, true)),
            ("flower/images/bar.png", &png(8, 8, false)),
            ("flower/backgrounds/night.png", &png(8, 8, true)),
            ("flower/fonts/lyrics.ttf", b"\0\x01\0\0rest"),
            ("flower/sounds/select.wav", &wav(500)),
            ("flower/style.css", css),
            ("flower/readme.md", "說明".as_bytes()),
            ("flower/.DS_Store", b"x"),
            ("__MACOSX/flower/._a", b"x"),
        ]);
        let u = unpack(Cursor::new(raw), &d.0).unwrap();
        assert_eq!((&u.name[..], &u.author[..], u.css), ("Flower", "Mika", true));
        let find = |p: &str| {
            u.files
                .iter()
                .find(|f| f.path == p)
                .unwrap_or_else(|| panic!("{p} missing in {:?}", u.files))
        };
        // Transparent images stay transparent and are shrunk; the background becomes JPEG
        assert_eq!(
            (
                find("ranks/s.png").width,
                find("images/bar.png").height,
                find("backgrounds/night.jpg").width
            ),
            (Some(1024), Some(8), Some(8))
        );
        assert_eq!(image::open(d.0.join("ranks/s.png")).unwrap().to_rgba8().get_pixel(0, 0)[3], 0);
        assert_eq!(find("sounds/select.flac").duration_ms, Some(500.0));
        assert!(std::fs::read(d.0.join("sounds/select.flac")).unwrap().starts_with(b"fLaC"));
        let skin = Skin {
            id: "x".into(),
            name: u.name.clone(),
            author: u.author.clone(),
            version: "1".into(),
            theme: u.theme.clone(),
            files: u.files.clone(),
            css: true,
            bytes: 0.0,
            rev: "r".into(),
            updated_at: 0.0,
        };
        let b = open(pack(&skin, &d.0).unwrap()).unwrap();
        // Very short sound effects must be readable back too
        for ms in [20, 80, 300] {
            let a = super::super::sound::encode(wav(ms)).unwrap();
            assert!(super::super::sound::encode(a.0).unwrap().1 >= ms as f64, "{ms}");
        }
        assert_eq!((b.name, b.theme, b.files.len(), b.css), (u.name, u.theme, u.files.len(), true));
    }
    #[test]
    fn bad_archives_are_refused() {
        use ErrorCode::*;
        let j = ("skin.json", JSON);
        for (files, want, name) in [
            (vec![("ranks/s.png", &png(4, 4, true)[..])], SkinInvalid, None),
            (vec![("skin.json", &br#"{"format":2,"name":"x"}"#[..])], SkinNewer, None),
            (vec![("skin.json", &br#"{"name":"x"}"#[..])], SkinInvalid, Some("skin.json")),
            (
                vec![("skin.json", &br#"{"format":1,"name":" "}"#[..])],
                SkinInvalid,
                Some("skin.json"),
            ),
            (
                vec![(
                    "skin.json",
                    &br##"{"format":1,"name":"x","theme":{"pitch":{"note":"red"}}}"##[..],
                )],
                InvalidInput,
                Some("skin.json"),
            ),
            (vec![j, ("../evil.png", &png(4, 4, true)[..])], SkinInvalid, Some("../evil.png")),
            (
                vec![j, ("images/../../evil.png", &png(4, 4, true)[..])],
                SkinInvalid,
                Some("images/../../evil.png"),
            ),
            (vec![j, ("script.js", b"alert(1)")], SkinInvalid, Some("script.js")),
            (
                vec![j, ("ranks/s.svg", b"<svg onload='x'/>")],
                UnsupportedFormat,
                Some("ranks/s.svg"),
            ),
            (vec![j, ("ranks/s.png", b"GIF89a")], UnsupportedFormat, Some("ranks/s.png")),
            (vec![j, ("fonts/a.woff2", b"MZ..")], UnsupportedFormat, Some("fonts/a.woff2")),
            (
                vec![j, ("sounds/select.mp3", b"not audio at all")],
                SkinSound,
                Some("sounds/select.mp3"),
            ),
            (
                vec![j, ("sounds/select.wav", &wav(10_500)[..])],
                SkinSound,
                Some("sounds/select.wav"),
            ),
            (
                vec![
                    j,
                    ("ranks/s.png", &png(4, 4, true)[..]),
                    ("ranks/S.webp", &png(4, 4, true)[..]),
                ],
                SkinInvalid,
                Some("ranks/S.webp"),
            ),
            (
                vec![j, ("style.css", b"@import 'https://evil.example';")],
                SkinCss,
                Some("style.css"),
            ),
            (vec![j, ("style.css", b"\xff\xfe")], UnsupportedFormat, Some("style.css")),
            (vec![j, ("images/a.png", &vec![0; 31 << 20][..])], SkinInvalid, Some("images/a.png")),
        ] {
            assert_eq!(
                code(build(&files)),
                (want, name.map(String::from)),
                "{:?}",
                files.last().unwrap().0
            );
        }
        assert_eq!(code(b"hello, this is certainly not a zip".to_vec()).0, SkinInvalid);
        // Extra data after the file, a tampered directory
        let mut z = build(&[j]);
        z.extend(b"tail");
        assert_eq!(code(z).0, SkinInvalid);
        let many: Vec<(String, Vec<u8>)> =
            (0..450).map(|i| (format!("images/{i}.png"), vec![])).collect();
        assert_eq!(
            code(build(&many.iter().map(|(n, b)| (&n[..], &b[..])).collect::<Vec<_>>())).0,
            SkinInvalid
        );
    }
}
