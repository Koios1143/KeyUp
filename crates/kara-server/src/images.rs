//! 頭像與橫幅：一律重新編碼，順便去除 EXIF（可能含拍攝地點）。
use crate::error::{ApiResult, AppError};
use base64::Engine;
use image::{
    DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use kara_core::ErrorCode;
use std::io::{BufRead, Cursor, Seek};

pub enum Avatar {
    Preset(String),
    Image(Vec<u8>),
}
/// 建立帳號時的頭像：內建代號（例如 "preset:3"）或 data URL。
pub async fn avatar_input(s: String) -> ApiResult<Avatar> {
    if let Some(rest) = s.strip_prefix("data:image/") {
        let (_, b64) =
            rest.split_once(";base64,").ok_or_else(|| AppError::invalid("bad data URL"))?;
        return base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map(Avatar::Image)
            .map_err(|_| AppError::invalid("bad data URL"));
    }
    if preset_ok(&s) {
        Ok(Avatar::Preset(s))
    } else {
        Err(AppError::invalid("avatar must be preset:<id> or a data URL"))
    }
}
/// 內建頭像的代號。
pub fn preset_ok(s: &str) -> bool {
    s.strip_prefix("preset:").is_some_and(|r| {
        !r.is_empty()
            && r.len() <= 40
            && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}
/// 解開後的像素最多佔多少記憶體。
const MAX_PIXELS: u64 = 160 << 20;
/// 同時最多處理兩張，免得很多人一起上傳時吃光記憶體。
static JOBS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub async fn process(bytes: Vec<u8>, w: u32, h: u32) -> ApiResult<Vec<u8>> {
    let one = JOBS.acquire().await.map_err(AppError::internal)?;
    // 用戶端中途離開時工作仍會做完，所以名額跟著工作走。
    tokio::task::spawn_blocking(move || {
        let _one = one;
        reencode(&bytes, w, h)
    })
    .await
    .map_err(AppError::internal)?
}
/// 目標比例在原圖裡置中的範圍 (x, y, 寬, 高)，至少 1 像素。
fn crop(w: u32, h: u32, tw: u32, th: u32) -> (u32, u32, u32, u32) {
    let (w64, h64, tw, th) = (w as u64, h as u64, tw as u64, th as u64);
    let (cw, ch) = if w64 * th > h64 * tw {
        ((h64 * tw / th).clamp(1, w64) as u32, h)
    } else {
        (w, (w64 * th / tw).clamp(1, h64) as u32)
    };
    ((w - cw) / 2, (h - ch) / 2, cw, ch)
}
/// 讀出圖片並套用 EXIF 的方向。
fn decode(from: impl BufRead + Seek) -> ApiResult<DynamicImage> {
    let bad = |e: image::ImageError| {
        AppError::new(ErrorCode::UnsupportedFormat, format!("cannot read image: {e}"))
    };
    let mut r = ImageReader::new(from).with_guessed_format()?;
    let mut limits = Limits::default();
    // 擋掉解壓縮炸彈。手機的 4800 萬像素照片（8064×6048）仍然讀得進來。
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) =
        (Some(8_192), Some(8_192), Some(MAX_PIXELS));
    r.limits(limits);
    let mut d = r.into_decoder().map_err(bad)?;
    // max_alloc 只管解碼過程，不管整張圖的大小。
    if d.total_bytes() > MAX_PIXELS {
        return Err(AppError::invalid("image is too large"));
    }
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).map_err(bad)?;
    img.apply_orientation(turn);
    Ok(img)
}
/// 透明處疊在深色底上，存成 JPEG。
fn jpeg(img: &image::RgbaImage, quality: u8) -> ApiResult<Vec<u8>> {
    let rgb = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let a = p[3] as u32;
        image::Rgb([0, 1, 2].map(|i| ((p[i] as u32 * a + 24 * (255 - a)) / 255) as u8))
    });
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(&rgb)
        .map_err(AppError::internal)?;
    Ok(out)
}
/// 置中裁切並縮放成固定大小的 JPEG。
pub fn reencode(bytes: &[u8], w: u32, h: u32) -> ApiResult<Vec<u8>> {
    let img = decode(Cursor::new(bytes))?;
    // 先裁切再縮放：反過來的話，細長的圖會先放大成好幾 GB。
    let (x, y, cw, ch) = crop(img.width(), img.height(), w, h);
    jpeg(&img.crop_imm(x, y, cw, ch).resize_exact(w, h, FilterType::Lanczos3).to_rgba8(), 88)
}
/// 整張保留，長邊縮到 `side` 以內，不放大。回傳 JPEG 與大小。
pub async fn fit(path: std::path::PathBuf, side: u32) -> ApiResult<(Vec<u8>, u32, u32)> {
    let one = JOBS.acquire().await.map_err(AppError::internal)?;
    tokio::task::spawn_blocking(move || {
        let _one = one;
        let mut img = decode(std::io::BufReader::new(std::fs::File::open(path)?))?;
        if img.width().max(img.height()) > side {
            img = img.resize(side, side, FilterType::CatmullRom);
        }
        let img = img.into_rgba8();
        Ok((jpeg(&img, 90)?, img.width(), img.height()))
    })
    .await
    .map_err(AppError::internal)?
}

/// skin 的圖：整張保留，長邊縮到 `side` 以內。`photo` 是背景，一律存成 JPEG；其他的圖有透明或原本是 PNG 時存成 PNG，邊緣才不會糊。
/// 動畫只留第一格。回傳內容、副檔名與大小。
pub fn redraw(
    bytes: &[u8],
    side: u32,
    photo: bool,
) -> ApiResult<(Vec<u8>, &'static str, u32, u32)> {
    let png = bytes.starts_with(b"\x89PNG");
    let mut img = decode(Cursor::new(bytes))?;
    if img.width().max(img.height()) > side {
        img = img.resize(side, side, FilterType::CatmullRom);
    }
    let img = img.into_rgba8();
    let (w, h) = img.dimensions();
    if photo || !(png || img.pixels().any(|p| p[3] < 255)) {
        return Ok((jpeg(&img, 90)?, "jpg", w, h));
    }
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).map_err(AppError::internal)?;
    Ok((out.into_inner(), "png", w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::RgbImage::from_fn(w, h, |x, _| {
            image::Rgb([if x < w / 2 { 255 } else { 0 }, 40, 40])
        })
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
        out.into_inner()
    }
    #[test]
    fn crops_before_scaling() {
        // 縮放的來源永遠不比目標比例更細長，中間結果也就不會變大。
        assert_eq!(crop(8000, 1, 1500, 500), (3998, 0, 3, 1));
        assert_eq!(crop(1, 8000, 512, 512), (0, 3999, 1, 1));
        assert_eq!(crop(3000, 1000, 1500, 500), (0, 0, 3000, 1000));
        assert_eq!(crop(1, 1, 1500, 500), (0, 0, 1, 1));
        for (w, h) in [(8000, 1), (1, 8000), (640, 480)] {
            let j = image::load_from_memory(&reencode(&png(w, h), 1500, 500).unwrap()).unwrap();
            assert_eq!((j.width(), j.height()), (1500, 500));
        }
        let j = image::load_from_memory(&reencode(&png(900, 300), 1500, 500).unwrap())
            .unwrap()
            .to_rgb8();
        assert!(j.get_pixel(100, 250)[0] > 200 && j.get_pixel(1400, 250)[0] < 50);
        assert!(reencode(&png(8193, 1), 512, 512).is_err());
    }
}
