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
    // 沒有安全亂數來源時不能繼續發憑證。
    getrandom::fill(&mut b).expect("OS random source unavailable");
    b
}
/// 均勻分布的亂數，0..n。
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

/// 先寫暫存檔再改名，中途斷電不會留下半個檔案。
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
/// 去除控制字元並限制長度（以字元計）。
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
/// 要求標頭裡的第一個語言，例如 `zh-Hans`。介面會送出目前選的語言。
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
