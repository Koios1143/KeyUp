//! Cover images: decode, trim black bars, shrink, save as JPEG and find a colour for the interface.

use crate::error::{MediaError, Result};
use image::{
    DynamicImage, ImageReader, Limits, Rgb, RgbImage, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::Path;

pub const MAX_COVER: u32 = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub width: u32,
    pub height: u32,
    /// "#rrggbb"; `None` when the picture has no colour of its own.
    pub color: Option<String>,
}

fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let bad = |e: &dyn std::fmt::Display| MediaError::unsupported(format!("picture: {e}"));
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| bad(&e))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(400 << 20);
    r.limits(limits);
    r.decode().map_err(|e| bad(&e))
}

/// Writes `dest` as JPEG with at most [`MAX_COVER`] pixels per side.
pub async fn make_cover(bytes: Vec<u8>, dest: &Path) -> Result<Cover> {
    let (jpeg, cover) = tokio::task::spawn_blocking(move || -> Result<_> {
        let img = trim_bars(flatten(decode(&bytes)?));
        let (w, h) = img.dimensions();
        let img = if w.max(h) > MAX_COVER {
            DynamicImage::ImageRgb8(img)
                .resize(MAX_COVER, MAX_COVER, FilterType::Lanczos3)
                .into_rgb8()
        } else {
            img
        };
        let color = dominant_color(&img).map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 88)
            .encode_image(&img)
            .map_err(|e| MediaError::internal(e.to_string()))?;
        Ok((out, Cover { width: img.width(), height: img.height(), color }))
    })
    .await
    .map_err(|e| MediaError::internal(e.to_string()))??;
    if let Some(p) = dest.parent() {
        tokio::fs::create_dir_all(p).await?;
    }
    crate::fsx::write_atomic(dest, &jpeg).await?;
    Ok(cover)
}

/// Transparent areas become dark grey rather than undefined colours.
fn flatten(img: DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    let rgba = img.into_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((u32::from(c) * u32::from(a) + 24 * (255 - u32::from(a))) / 255) as u8;
        Rgb([mix(r), mix(g), mix(b)])
    })
}

/// Removes black bars that sit evenly on two opposite sides, as in 4:3 thumbnails of 16:9 videos.
fn trim_bars(img: RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    if w < 32 || h < 32 {
        return img;
    }
    let dark =
        |mut px: Box<dyn Iterator<Item = &Rgb<u8>> + '_>| px.all(|p| p.0.iter().all(|c| *c < 20));
    let row = |y: u32| {
        dark(Box::new((0..w).step_by(4).map(move |x| (x, y)).map(|(x, y)| img.get_pixel(x, y))))
    };
    let col = |x: u32| {
        dark(Box::new((0..h).step_by(4).map(move |y| (x, y)).map(|(x, y)| img.get_pixel(x, y))))
    };
    let bar = |len: u32, test: &dyn Fn(u32) -> bool| {
        let a = (0..len / 3).take_while(|i| test(*i)).count() as u32;
        let b = (0..len / 3).take_while(|i| test(len - 1 - *i)).count() as u32;
        // Uneven darkness belongs to the picture itself.
        if a.min(b) * 20 >= len && a.abs_diff(b) * 50 <= len { a.max(b) } else { 0 }
    };
    let (top, side) = (bar(h, &row), bar(w, &col));
    if top == 0 && side == 0 {
        return img;
    }
    image::imageops::crop_imm(&img, side, top, w - 2 * side, h - 2 * top).to_image()
}

fn to_hsl([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-4 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s.min(1.0), l]
}

fn from_hsl([h, s, l]: [f32; 3]) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let rgb = match (h / 60.0) as u32 % 6 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    rgb.map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Most prominent colour that is neither black, white nor grey, adjusted so it reads well on a
/// dark interface. `None` for pictures without colour.
pub fn dominant_color(img: &RgbImage) -> Option<[u8; 3]> {
    const BINS: usize = 24;
    let step = ((img.width() * img.height()) as f32 / 40_000.0).sqrt().max(1.0) as usize;
    // Per hue: weight, saturation, lightness, hue vector.
    let mut bins = [[0f32; 5]; BINS];
    let mut seen = 0f32;
    for y in (0..img.height()).step_by(step) {
        for x in (0..img.width()).step_by(step) {
            seen += 1.0;
            let [h, s, l] = to_hsl(img.get_pixel(x, y).0);
            // HSL saturation is meaningless near black and white; chroma is not.
            let chroma = s * (1.0 - (2.0 * l - 1.0).abs());
            if chroma < 0.12 || !(0.08..0.95).contains(&l) {
                continue;
            }
            let w = chroma * chroma.sqrt();
            let b = &mut bins[(h / 360.0 * BINS as f32) as usize % BINS];
            let (sin, cos) = h.to_radians().sin_cos();
            for (slot, v) in b.iter_mut().zip([w, w * s, w * l, w * cos, w * sin]) {
                *slot += v;
            }
        }
    }
    // Neighbouring hues count together, so a colour on a bin edge is not split in two.
    let score =
        |i: usize| bins[i][0] + 0.5 * (bins[(i + 1) % BINS][0] + bins[(i + BINS - 1) % BINS][0]);
    let best = (0..BINS).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    let [w, s, l, cos, sin] = bins[best];
    if w <= 0.0 || score(best) < seen * 0.002 {
        return None;
    }
    let hue = sin.atan2(cos).to_degrees().rem_euclid(360.0);
    Some(from_hsl([hue, (s / w).clamp(0.45, 0.9), (l / w).clamp(0.52, 0.7)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(img: RgbImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn hsl_roundtrip() {
        for c in [[255, 0, 0], [12, 200, 90], [1, 2, 250], [128, 128, 128], [250, 240, 10]] {
            let back = from_hsl(to_hsl(c));
            assert!(c.iter().zip(back).all(|(a, b)| a.abs_diff(b) <= 1), "{c:?} {back:?}");
        }
    }

    #[test]
    fn finds_the_colour_between_black_and_white() {
        // Mostly black, a white block and a smaller deep blue area.
        let img = RgbImage::from_fn(200, 200, |x, y| {
            if x < 120 {
                Rgb([4, 4, 6])
            } else if y < 120 {
                Rgb([250, 250, 250])
            } else {
                Rgb([20, 40, 160])
            }
        });
        let [r, g, b] = dominant_color(&img).unwrap();
        let [h, s, l] = to_hsl([r, g, b]);
        assert!(
            (215.0..245.0).contains(&h) && s >= 0.44 && (0.5..0.72).contains(&l),
            "{h} {s} {l}"
        );
    }

    #[test]
    fn hue_near_red_does_not_wrap_to_cyan() {
        let img = RgbImage::from_fn(100, 100, |x, _| {
            if x % 2 == 0 { Rgb([200, 20, 30]) } else { Rgb([200, 30, 20]) }
        });
        let [h, ..] = to_hsl(dominant_color(&img).unwrap());
        assert!(!(20.0..340.0).contains(&h), "{h}");
    }

    #[test]
    fn grey_pictures_have_no_colour() {
        assert_eq!(dominant_color(&RgbImage::from_fn(64, 64, |x, _| Rgb([x as u8 * 4; 3]))), None);
        assert_eq!(dominant_color(&RgbImage::new(64, 64)), None);
    }

    #[tokio::test]
    async fn cover_is_trimmed_and_shrunk() {
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("a/cover.jpg");
        // 4:3 with 12.5% bars at top and bottom holds a 16:9 picture.
        let img = RgbImage::from_fn(1600, 1200, |_, y| {
            if (150..1050).contains(&y) { Rgb([220, 90, 40]) } else { Rgb([0, 0, 0]) }
        });
        let c = make_cover(png(img), &out).await.unwrap();
        assert_eq!((c.width, c.height), (1000, 563));
        assert!(c.color.is_some());
        assert_eq!(image::image_dimensions(&out).unwrap(), (1000, 563));
        assert!(make_cover(b"not a picture".to_vec(), &out).await.is_err());
    }
}
