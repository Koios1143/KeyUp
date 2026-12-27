use kara_core::{Id, UnixMs};
use std::{
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now_ms() -> UnixMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as f64 / 1000.0)
        .unwrap_or(0.0)
}
pub fn new_id() -> Id {
    uuid::Uuid::now_v7().to_string()
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // Without a secure random source, no more tokens can be issued.
    getrandom::fill(&mut b).expect("OS random source unavailable");
    b
}
/// A uniformly distributed random number, 0..n.
pub fn random_below(n: u32) -> u32 {
    let zone = u32::MAX - u32::MAX % n;
    loop {
        let v = u32::from_le_bytes(random_bytes());
        if v < zone {
            return v % n;
        }
    }
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(b))
}

/// Write a temporary file, then rename, so a power cut cannot leave half a file.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", hex(&random_bytes::<4>())));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}
/// Remove control characters and limit the length (counted in characters).
pub fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}
/// The first language in the request headers, such as `zh-Hans`. The interface sends the currently
/// selected language.
pub fn spoken(h: &axum::http::HeaderMap) -> Option<String> {
    let s = h.get("accept-language")?.to_str().ok()?.split([',', ';']).next()?.trim();
    (!s.is_empty() && s != "*" && s.len() <= 35).then(|| s.into())
}
pub fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub fn is_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
