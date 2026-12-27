//! Determines the file format from its content, and reads the picture size and length of MP4 and
//! WebM. Reads only the headers, without decoding.
//!
//! Only formats recognized here are given to FFmpeg: text files such as playlists would make it
//! read other files.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Jpeg,
    Png,
    WebP,
    Mp4,
    WebM,
    /** iPhone .mov; browsers mostly cannot play it. */
    Mov,
    Mkv,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Video {
    pub width: u32,
    pub height: u32,
    pub duration_ms: Option<f64>,
}

/// Read at most this much index information; normal files are far smaller.
const MAX_INDEX: u64 = 64 << 20;
/// Look at no more than this many boxes, so that a deliberately broken file cannot keep the loop
/// running forever.
const MAX_PARTS: usize = 100_000;

pub fn sniff(path: &Path) -> io::Result<Option<Kind>> {
    let mut b = [0u8; 64];
    let mut f = File::open(path)?;
    let mut n = 0;
    while n < b.len() {
        match f.read(&mut b[n..])? {
            0 => break,
            x => n += x,
        }
    }
    let b = &b[..n];
    Ok(if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Kind::Jpeg)
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Some(Kind::WebP)
    } else if b.get(4..8) == Some(b"ftyp") {
        match b.get(8..12).unwrap_or_default() {
            b"qt  " => Some(Kind::Mov),
            // HEIC and AVIF are images with the same container.
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
            | b"avif" | b"avis" => None,
            _ => Some(Kind::Mp4),
        }
    } else if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        let doc = |name: &[u8]| {
            let el = [&[0x42, 0x82, 0x80 | name.len() as u8], name].concat();
            b.windows(el.len()).any(|w| w == el)
        };
        if doc(b"webm") {
            Some(Kind::WebM)
        } else if doc(b"matroska") {
            Some(Kind::Mkv)
        } else {
            None
        }
    } else {
        None
    })
}
/// None when there is no picture or the file is incomplete.
pub fn video(path: &Path, kind: Kind) -> io::Result<Option<Video>> {
    let mut f = File::open(path)?;
    let v = match kind {
        Kind::Mp4 => mp4(&mut f)?,
        Kind::WebM => webm(&mut f)?,
        _ => None,
    };
    Ok(v.filter(|v| (1..=16_384).contains(&v.width) && (1..=16_384).contains(&v.height))
        .map(|v| Video { duration_ms: v.duration_ms.filter(|d| d.is_finite() && *d > 0.0), ..v }))
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |x, y| x << 8 | *y as u64)
}
fn at(b: &[u8], from: usize, n: usize) -> Option<u64> {
    b.get(from..from.checked_add(n)?).map(be)
}

// ---- MP4 ----
/// Each box in one level: name and content. Stops when a length is implausible.
fn boxes(mut b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (head, size) = match at(b, 0, 4)? {
            0 => (8, b.len() as u64),
            1 => (16, at(b, 8, 8)?),
            n => (8, n),
        };
        let size = usize::try_from(size).ok().filter(|s| *s >= head && *s <= b.len())?;
        let one = (&b[4..8], &b[head..size]);
        b = &b[size..];
        Some(one)
    })
    .take(MAX_PARTS)
}
fn inside<'a>(b: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).find(|x| x.0 == name).map(|x| x.1)
}
fn mp4(f: &mut File) -> io::Result<Option<Video>> {
    let len = f.metadata()?.len();
    let mut pos = 0;
    for _ in 0..MAX_PARTS {
        if pos + 8 > len {
            return Ok(None);
        }
        f.seek(SeekFrom::Start(pos))?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8])?;
        let (head, size) = match be(&h[..4]) {
            0 => (8, len - pos),
            1 => {
                if pos + 16 > len {
                    return Ok(None);
                }
                f.read_exact(&mut h[8..])?;
                (16, be(&h[8..]))
            }
            n => (8, n),
        };
        if size < head || size > len - pos {
            return Ok(None);
        }
        if &h[4..8] == b"moov" {
            if size > MAX_INDEX {
                return Ok(None);
            }
            let mut b = vec![0; (size - head) as usize];
            f.read_exact(&mut b)?;
            return Ok(moov(&b));
        }
        pos += size;
    }
    Ok(None)
}
fn moov(b: &[u8]) -> Option<Video> {
    let h = inside(b, b"mvhd")?;
    let (scale, dur) = if *h.first()? == 1 {
        (at(h, 20, 4)?, at(h, 24, 8)?)
    } else {
        (at(h, 12, 4)?, at(h, 16, 4)?)
    };
    let unknown = if h[0] == 1 { u64::MAX } else { u32::MAX as u64 };
    let duration_ms = (scale > 0 && dur != unknown).then(|| dur as f64 * 1000.0 / scale as f64);
    boxes(b).filter(|x| x.0 == b"trak").find_map(|(_, t)| {
        // hdlr: 4 bytes of version, 4 reserved, then the type.
        if inside(inside(t, b"mdia")?, b"hdlr")?.get(8..12)? != b"vide" {
            return None;
        }
        let k = inside(t, b"tkhd")?;
        let m = if *k.first()? == 1 { 52 } else { 40 };
        // a and b of the matrix; a being 0 means rotated 90 degrees, as all videos shot vertically
        // on phones are.
        let turned = at(k, m, 4)? == 0 && at(k, m + 4, 4)? != 0;
        let (w, h) = ((at(k, m + 36, 4)? >> 16) as u32, (at(k, m + 40, 4)? >> 16) as u32);
        let (width, height) = if turned { (h, w) } else { (w, h) };
        (width > 0 && height > 0).then_some(Video { width, height, duration_ms })
    })
}

// ---- WebM ----
/// Variable-length number. Returns the value and the bytes used; `keep` keeps the length marker
/// (element ID). All ones means unknown length.
fn vint(b: &[u8], keep: bool) -> Option<(u64, usize)> {
    let n = b.first()?.leading_zeros() as usize + 1;
    if n > 8 {
        return None;
    }
    let v = at(b, 0, n)?;
    let mask = (1u64 << (7 * n)) - 1;
    if keep {
        return Some((v, n));
    }
    Some((if v & mask == mask { u64::MAX } else { v & mask }, n))
}
fn elements(mut b: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        let (id, i) = vint(b, true)?;
        let (size, s) = vint(&b[i..], false)?;
        let end = usize::try_from(size).ok()?.checked_add(i + s).filter(|e| *e <= b.len())?;
        let one = (id, &b[i + s..end]);
        b = &b[end..];
        Some(one)
    })
    .take(MAX_PARTS)
}
fn child(b: &[u8], id: u64) -> Option<&[u8]> {
    elements(b).find(|x| x.0 == id).map(|x| x.1)
}
fn webm(f: &mut File) -> io::Result<Option<Video>> {
    let len = f.metadata()?.len();
    let (mut pos, mut inside_segment) = (0, false);
    let (mut size_of, mut length) = (None, None);
    for _ in 0..MAX_PARTS {
        if pos >= len {
            break;
        }
        f.seek(SeekFrom::Start(pos))?;
        let mut h = vec![];
        f.take(12).read_to_end(&mut h)?;
        let Some((id, i)) = vint(&h, true) else { break };
        let Some((size, s)) = vint(&h[i..], false) else { break };
        let body = pos + (i + s) as u64;
        // Segment: look inside; the length may be unknown.
        if id == 0x1853_8067 && !inside_segment {
            inside_segment = true;
            pos = body;
            continue;
        }
        if size == u64::MAX || size > len.saturating_sub(body) {
            break;
        }
        if inside_segment && matches!(id, 0x1549_A966 | 0x1654_AE6B) {
            if size > MAX_INDEX {
                break;
            }
            let mut b = vec![0; size as usize];
            f.seek(SeekFrom::Start(body))?;
            f.read_exact(&mut b)?;
            if id == 0x1549_A966 {
                let scale =
                    child(&b, 0x2A_D7B1).filter(|x| x.len() <= 8).map_or(1_000_000, be) as f64;
                length = Some(
                    child(&b, 0x4489)
                        .and_then(|d| match d.len() {
                            4 => Some(f32::from_be_bytes(d.try_into().ok()?) as f64),
                            8 => Some(f64::from_be_bytes(d.try_into().ok()?)),
                            _ => None,
                        })
                        .map(|d| d * scale / 1e6),
                );
            } else {
                size_of = elements(&b).filter(|x| x.0 == 0xAE).find_map(|(_, t)| {
                    let v = child(t, 0xE0)?;
                    let n = |id| child(v, id).filter(|x| x.len() <= 4).map(|x| be(x) as u32);
                    Some((n(0xB0)?, n(0xBA)?))
                });
                if size_of.is_none() {
                    break;
                }
            }
            if size_of.is_some() && length.is_some() {
                break;
            }
        }
        pos = body + size;
    }
    Ok(size_of.map(|(width, height)| Video { width, height, duration_ms: length.flatten() }))
}

/// Minimal files for testing, headers only.
pub mod samples {
    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat()
    }
    pub fn mp4(w: u32, h: u32, ms: u32, turned: bool) -> Vec<u8> {
        let mut mvhd = vec![0u8; 100];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&ms.to_be_bytes());
        let mut tkhd = vec![0u8; 84];
        tkhd[if turned { 44 } else { 40 }..][..4].copy_from_slice(&0x1_0000u32.to_be_bytes());
        tkhd[76..80].copy_from_slice(&(w << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(h << 16).to_be_bytes());
        let mdia =
            |k: &[u8; 4]| boxed(b"mdia", &boxed(b"hdlr", &[&[0; 8][..], k, &[0; 12]].concat()));
        let sound = boxed(b"trak", &mdia(b"soun"));
        let moov = boxed(
            b"moov",
            &[
                boxed(b"mvhd", &mvhd),
                sound,
                boxed(b"trak", &[boxed(b"tkhd", &tkhd), mdia(b"vide")].concat()),
            ]
            .concat(),
        );
        // moov comes last, as in the output of editing software.
        [boxed(b"ftyp", b"isom\0\0\0\0isommp42"), boxed(b"mdat", &[7; 5000]), moov].concat()
    }
    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        [id, &(0x1000_0000 | body.len() as u32).to_be_bytes(), body].concat()
    }
    /// When `ms` is None there is no length, as with browser recordings.
    pub fn webm(doc: &[u8], w: u16, h: u16, ms: Option<f64>) -> Vec<u8> {
        let head = [
            &[
                0x1A,
                0x45,
                0xDF,
                0xA3,
                0x80 | (doc.len() as u8 + 3),
                0x42,
                0x82,
                0x80 | doc.len() as u8,
            ][..],
            doc,
        ]
        .concat();
        let info = el(
            &[0x15, 0x49, 0xA9, 0x66],
            &[
                el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
                ms.map_or(vec![], |m| el(&[0x44, 0x89], &m.to_be_bytes())),
            ]
            .concat(),
        );
        let video =
            el(&[0xE0], &[el(&[0xB0], &w.to_be_bytes()), el(&[0xBA], &h.to_be_bytes())].concat());
        let tracks = el(
            &[0x16, 0x54, 0xAE, 0x6B],
            &[el(&[0xAE], &el(&[0x83], &[2])), el(&[0xAE], &[el(&[0x83], &[1]), video].concat())]
                .concat(),
        );
        [
            head,
            vec![0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
            info,
            tracks,
            el(&[0x1F, 0x43, 0xB6, 0x75], &[0; 100]),
        ]
        .concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(b: &[u8]) -> (Option<Kind>, Option<Video>) {
        let p = std::env::temp_dir().join(format!("kara-box-{}", crate::util::new_id()));
        std::fs::write(&p, b).unwrap();
        let k = sniff(&p).unwrap();
        // An incomplete file may give an error or None, but must not crash
        let v = k.and_then(|k| video(&p, k).ok().flatten());
        std::fs::remove_file(p).unwrap();
        (k, v)
    }
    #[test]
    fn reads_size_and_length() {
        let v = |width, height, duration_ms| Some(Video { width, height, duration_ms });
        assert_eq!(
            read(&samples::mp4(1920, 1080, 12_500, false)),
            (Some(Kind::Mp4), v(1920, 1080, Some(12_500.0)))
        );
        assert_eq!(
            read(&samples::mp4(1920, 1080, 0, true)),
            (Some(Kind::Mp4), v(1080, 1920, None))
        );
        assert_eq!(
            read(&samples::webm(b"webm", 1280, 720, Some(3000.0))),
            (Some(Kind::WebM), v(1280, 720, Some(3000.0)))
        );
        assert_eq!(
            read(&samples::webm(b"webm", 1280, 720, None)),
            (Some(Kind::WebM), v(1280, 720, None))
        );
        assert_eq!(read(&samples::webm(b"matroska", 1280, 720, None)), (Some(Kind::Mkv), None));
        assert_eq!(read(b"\0\0\0\x18ftypqt  ").0, Some(Kind::Mov));
    }
    #[test]
    fn broken_files_do_not_crash() {
        for full in
            [samples::mp4(640, 360, 1000, false), samples::webm(b"webm", 640, 360, Some(1.0))]
        {
            for cut in 0..200 {
                let _ = read(&full[..full.len() * cut / 200]);
            }
            // Change the bytes near the header one by one
            for i in (0..full.len()).filter(|i| *i < 300 || *i + 500 > full.len()).step_by(3) {
                let mut b = full.clone();
                b[i] = 0xFF;
                let _ = read(&b);
            }
        }
        for b in [
            &b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..],
            b"GIF89a",
            b"",
            b"\0\0\0\x18ftypheic",
            b"#EXTM3U\nfile:///etc/passwd",
            b"ffconcat version 1.0",
        ] {
            assert_eq!(read(b), (None, None));
        }
    }
}
