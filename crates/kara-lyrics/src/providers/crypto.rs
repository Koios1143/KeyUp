//! Reading the obfuscated QRC and KRC payloads.
//!
//! The QRC cipher is shaped like triple DES but is not DES: S-boxes, bit order and key
//! schedule differ. Tables ported from Unilyric's `lyrics_helper` (MIT, © 2025 UniLyric),
//! which credits Brad Conte's DES and SuJiKiNen/LyricDecoder. The KRC key is documented in
//! Lyricify-Lyrics-Helper (Apache-2.0). Not suitable for protecting anything.

use crate::error::{LyricsError, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use std::{io::Read, sync::LazyLock};

const MAX_TEXT: u64 = 8 * 1024 * 1024;

fn inflate(data: &[u8]) -> Result<String> {
    let mut out = Vec::new();
    ZlibDecoder::new(data)
        .take(MAX_TEXT)
        .read_to_end(&mut out)
        .map_err(|e| LyricsError::Protocol(format!("cannot inflate lyrics: {e}")))?;
    let s = String::from_utf8_lossy(&out);
    Ok(s.trim_start_matches('\u{FEFF}').to_string())
}

/// Hex-encoded QRC from the QQ Music endpoint.
pub fn decrypt_qrc(hex: &str) -> Result<String> {
    let hex = hex.trim();
    let bad = || LyricsError::Protocol("QRC payload is not hex".into());
    if hex.is_empty() || !hex.is_ascii() || !hex.len().is_multiple_of(16) {
        return Err(bad());
    }
    let mut data = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        data.push(u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad())?);
    }
    inflate(&data.chunks_exact(8).flat_map(|b| qrc_block(b, &SCHEDULE)).collect::<Vec<u8>>())
}

/// Base64 KRC from the Kugou endpoint: 4-byte magic, XOR, zlib.
pub fn decrypt_krc(b64: &str) -> Result<String> {
    const KEY: [u8; 16] = [
        0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e,
        0x69,
    ];
    let data = STANDARD
        .decode(b64.trim())
        .map_err(|_| LyricsError::Protocol("KRC payload is not base64".into()))?;
    let body = data
        .strip_prefix(b"krc1")
        .ok_or_else(|| LyricsError::Protocol("KRC magic missing".into()))?;
    inflate(&body.iter().zip(KEY.iter().cycle()).map(|(a, b)| a ^ b).collect::<Vec<u8>>())
}

type Rounds = [u64; 16];

static SCHEDULE: LazyLock<[Rounds; 3]> = LazyLock::new(|| {
    [schedule(b"!@#)(NHL", true), schedule(b"123ZXC!@", false), schedule(b"!@#)(*$%", true)]
});

fn schedule(key: &[u8; 8], decrypt: bool) -> Rounds {
    const SHIFT: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
    const C: [u32; 28] = [
        56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2,
        59, 51, 43, 35,
    ];
    const D: [u32; 28] = [
        62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12,
        4, 27, 19, 11, 3,
    ];
    const PC2: [u32; 48] = [
        13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40,
        51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
    ];
    // Each half of the key is read little-endian.
    let k = (u64::from(u32::from_le_bytes([key[0], key[1], key[2], key[3]])) << 32)
        | u64::from(u32::from_le_bytes([key[4], key[5], key[6], key[7]]));
    let pick =
        |t: &[u32; 28]| t.iter().fold(0u32, |a, p| (a << 1) | ((k >> (63 - p)) & 1) as u32) << 4;
    let (mut c, mut d) = (pick(&C), pick(&D));
    let rot = |v: u32, n: u32| ((v << n) | (v >> (28 - n))) & 0xFFFF_FFF0;
    let mut out = [0u64; 16];
    for (i, n) in SHIFT.into_iter().enumerate() {
        c = rot(c, n);
        d = rot(d, n);
        let sub = PC2.iter().fold(0u64, |a, &p| {
            // `p - 27`, where real DES uses `p - 28`.
            let bit = if p < 28 { (c >> (31 - p)) & 1 } else { (d >> (31 - (p - 27))) & 1 };
            (a << 1) | u64::from(bit)
        });
        out[if decrypt { 15 - i } else { i }] = sub;
    }
    out
}

const SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10,
        10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

/// S-box and P-box combined.
static SP: LazyLock<[[u32; 64]; 8]> = LazyLock::new(|| {
    const P: [u32; 32] = [
        16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9,
        19, 13, 30, 6, 22, 11, 4, 25,
    ];
    std::array::from_fn(|s| {
        std::array::from_fn(|x| {
            let x = x as u32;
            let i = (x & 0x20) | ((x & 0x1f) >> 1) | ((x & 1) << 4);
            let v = u32::from(SBOX[s][i as usize]) << (28 - s * 4);
            P.iter().fold(0, |a, p| (a << 1) | ((v >> (32 - p)) & 1))
        })
    })
});

fn permute(v: u64, table: &[u32; 64]) -> u64 {
    table.iter().fold(0, |a, p| (a << 1) | ((v >> (64 - p)) & 1))
}

const IP: [u32; 64] = [
    34, 42, 50, 58, 2, 10, 18, 26, 36, 44, 52, 60, 4, 12, 20, 28, 38, 46, 54, 62, 6, 14, 22, 30,
    40, 48, 56, 64, 8, 16, 24, 32, 33, 41, 49, 57, 1, 9, 17, 25, 35, 43, 51, 59, 3, 11, 19, 27, 37,
    45, 53, 61, 5, 13, 21, 29, 39, 47, 55, 63, 7, 15, 23, 31,
];
const INV_IP: [u32; 64] = [
    37, 5, 45, 13, 53, 21, 61, 29, 38, 6, 46, 14, 54, 22, 62, 30, 39, 7, 47, 15, 55, 23, 63, 31,
    40, 8, 48, 16, 56, 24, 64, 32, 33, 1, 41, 9, 49, 17, 57, 25, 34, 2, 42, 10, 50, 18, 58, 26, 35,
    3, 43, 11, 51, 19, 59, 27, 36, 4, 44, 12, 52, 20, 60, 28,
];

fn feistel(half: u32, key: u64) -> u32 {
    // Expansion: eight overlapping groups of six bits.
    let mut e = 0u64;
    for g in 0..8u32 {
        for b in 0..6u32 {
            let pos = (g * 4 + b + 31) % 32;
            e = (e << 1) | u64::from((half >> (31 - pos)) & 1);
        }
    }
    let x = e ^ key;
    (0..8).fold(0, |a, s| a | SP[s][((x >> (42 - 6 * s)) & 0x3f) as usize])
}

fn des(block: u64, keys: &Rounds) -> u64 {
    let v = permute(block, &IP);
    let (mut l, mut r) = ((v >> 32) as u32, v as u32);
    for k in &keys[..15] {
        (l, r) = (r, l ^ feistel(r, *k));
    }
    l ^= feistel(r, keys[15]);
    permute((u64::from(l) << 32) | u64::from(r), &INV_IP)
}

fn qrc_block(b: &[u8], s: &[Rounds; 3]) -> [u8; 8] {
    let mut v = 0u64;
    for x in b {
        v = (v << 8) | u64::from(*x);
    }
    for k in s {
        v = des(v, k);
    }
    v.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    fn deflate(s: &str) -> Vec<u8> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(s.as_bytes()).unwrap();
        e.finish().unwrap()
    }
    #[test]
    fn krc_round_trip() {
        const KEY: [u8; 16] = [
            0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2,
            0x6e, 0x69,
        ];
        let text = "\u{FEFF}[0,100]<0,100,0>測試";
        let mut d = b"krc1".to_vec();
        d.extend(deflate(text).iter().zip(KEY.iter().cycle()).map(|(a, b)| a ^ b));
        assert_eq!(decrypt_krc(&STANDARD.encode(d)).unwrap(), "[0,100]<0,100,0>測試");
        assert!(decrypt_krc("AAAA").is_err());
    }
    #[test]
    fn qrc_round_trip() {
        // Encryption is the inverse order of the same rounds.
        let enc = [
            schedule(b"!@#)(*$%", false),
            schedule(b"123ZXC!@", true),
            schedule(b"!@#)(NHL", false),
        ];
        let text = "[0,100]測(0,50)試(50,50)".repeat(20);
        let mut d = deflate(&text);
        while !d.len().is_multiple_of(8) {
            d.push(0);
        }
        let hex: String = d
            .chunks_exact(8)
            .flat_map(|b| qrc_block(b, &enc))
            .map(|b| format!("{b:02X}"))
            .collect();
        assert_eq!(decrypt_qrc(&hex).unwrap(), text);
        assert!(decrypt_qrc("zz").is_err());
        assert!(decrypt_qrc(&"00".repeat(16)).is_err());
    }
}
