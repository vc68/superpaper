//! Image loading, resampling and perspective warping.
//!
//! Resampling uses `fast_image_resize` (SIMD accelerated Lanczos3) and all
//! per-display work is parallelised with rayon.

use std::path::Path;

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::replace;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Bilinear-ish filtering, used for fast GUI previews.
    Fast,
    /// Lanczos3, used for the final wallpaper.
    Best,
}

fn algorithm(q: Quality) -> ResizeAlg {
    match q {
        Quality::Fast => ResizeAlg::Convolution(FilterType::Bilinear),
        Quality::Best => ResizeAlg::Convolution(FilterType::Lanczos3),
    }
}

/// Load an image, honouring EXIF orientation, and convert it to 8-bit RGB.
pub fn load_image(path: &Path) -> Result<RgbImage, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("无法打开图片「{}」：{e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("无法打开图片「{}」：{e}", path.display()))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("无法解码图片「{}」：{e}", path.display()))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("无法解码图片「{}」：{e}", path.display()))?;
    img.apply_orientation(orientation);
    Ok(img.to_rgb8())
}

/// Decode an image from an in-memory buffer (used by tests and previews).
pub fn load_image_from_memory(bytes: &[u8]) -> Result<RgbImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("图片解码失败：{e}"))?;
    Ok(img.to_rgb8())
}

/// Resize a cropped region of `src` to `(dst_w, dst_h)`.
///
/// The crop rectangle is expressed in source pixel coordinates and may be
/// fractional. When the crop covers the whole source and the destination has
/// the same size, the source is returned unchanged.
pub fn resize_crop(
    src: &RgbImage,
    crop: (f64, f64, f64, f64),
    dst_w: u32,
    dst_h: u32,
    quality: Quality,
) -> RgbImage {
    let (l, t, w, h) = crop;
    let sw = src.width() as f64;
    let sh = src.height() as f64;
    let full = l <= 0.0 && t <= 0.0 && w >= sw - 1e-6 && h >= sh - 1e-6;
    if full && src.width() == dst_w && src.height() == dst_h {
        return src.clone();
    }
    // Clamp the crop box to the source image. `fast_image_resize` rejects a
    // crop whose right/bottom edge exceeds the image, and floating point
    // rounding can easily push a full-width crop one ulp past the edge.
    let eps = 1e-6;
    let l = l.clamp(0.0, (sw - eps).max(0.0));
    let t = t.clamp(0.0, (sh - eps).max(0.0));
    let w = w.clamp(eps, (sw - eps - l).max(eps));
    let h = h.clamp(eps, (sh - eps - t).max(eps));
    let dst_w = dst_w.max(1);
    let dst_h = dst_h.max(1);
    let mut dst = RgbImage::new(dst_w, dst_h);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new()
        .resize_alg(algorithm(quality))
        .crop(l, t, w, h);
    if let Err(err) = resizer.resize(src, &mut dst, &opts) {
        log::warn!("fast_image_resize failed for crop ({l}, {t}, {w}, {h}): {err}; falling back");
        // Fallback: integer crop + the image crate's filter.
        let x0 = l.floor() as u32;
        let y0 = t.floor() as u32;
        let cw = (w.round() as u32).clamp(1, src.width().saturating_sub(x0).max(1));
        let ch = (h.round() as u32).clamp(1, src.height().saturating_sub(y0).max(1));
        let sub = image::imageops::crop_imm(src, x0, y0, cw, ch).to_image();
        let filter = match quality {
            Quality::Fast => image::imageops::FilterType::Triangle,
            Quality::Best => image::imageops::FilterType::Lanczos3,
        };
        return image::imageops::resize(&sub, dst_w, dst_h, filter);
    }
    dst
}

/// Scale `src` to cover `(dst_w, dst_h)` (preserving aspect ratio) and centre
/// crop the overflow. Equivalent to Pillow's `resize_to_fill` used upstream.
pub fn resize_cover(src: &RgbImage, dst_w: u32, dst_h: u32, quality: Quality) -> RgbImage {
    let (sw, sh) = (src.width() as f64, src.height() as f64);
    let (dw, dh) = (dst_w.max(1) as f64, dst_h.max(1) as f64);
    if src.width() == dst_w && src.height() == dst_h {
        return src.clone();
    }
    let src_aspect = sw / sh;
    let dst_aspect = dw / dh;
    let (cw, ch) = if src_aspect > dst_aspect {
        // Source is wider: crop horizontally.
        (sh * dst_aspect, sh)
    } else {
        // Source is taller: crop vertically.
        (sw, sw / dst_aspect)
    };
    let left = (sw - cw) / 2.0;
    let top = (sh - ch) / 2.0;
    resize_crop(src, (left, top, cw, ch), dst_w, dst_h, quality)
}

/// Build the final desktop canvas by pasting per-display images at their
/// virtual desktop offsets. Areas not covered by any display stay black.
pub fn compose_canvas(canvas: (u32, u32), pieces: &[(i32, i32, RgbImage)]) -> RgbImage {
    let mut out = RgbImage::from_pixel(canvas.0.max(1), canvas.1.max(1), image::Rgb([0, 0, 0]));
    for (x, y, img) in pieces {
        replace(&mut out, img, *x as i64, *y as i64);
    }
    out
}

/// Perspective-warp `src` into a `(dst_w, dst_h)` image.
///
/// `h` is a 3x3 homography mapping destination pixel coordinates (pixel
/// centres at integer positions) to continuous source coordinates.
pub fn warp_perspective(src: &RgbImage, dst_w: u32, dst_h: u32, h: &[[f64; 3]; 3]) -> RgbImage {
    let dst_w = dst_w.max(1);
    let dst_h = dst_h.max(1);
    let mut dst = RgbImage::new(dst_w, dst_h);
    let row_bytes = (dst_w as usize) * 3;
    let (sw, sh) = (src.width(), src.height());
    let src_buf = src.as_raw();
    let src_stride = (sw as usize) * 3;
    // Bounds for clamping samples inside the source image.
    let max_x = sw as i64 - 1;
    let max_y = sh as i64 - 1;

    dst.as_mut()
        .par_chunks_mut(row_bytes)
        .enumerate()
        .for_each(|(y, row)| {
            let fy = y as f64;
            let (h00, h01, h02) = (h[0][0], h[0][1], h[0][2]);
            let (h10, h11, h12) = (h[1][0], h[1][1], h[1][2]);
            let (h20, h21, h22) = (h[2][0], h[2][1], h[2][2]);
            let yy0 = h01 * fy + h02;
            let yy1 = h11 * fy + h12;
            let yy2 = h21 * fy + h22;
            for x in 0..dst_w as usize {
                let fx = x as f64;
                let denom = h20 * fx + yy2;
                if denom.abs() < 1e-12 {
                    continue;
                }
                let sx = (h00 * fx + yy0) / denom;
                let sy = (h10 * fx + yy1) / denom;
                if !sx.is_finite() || !sy.is_finite() {
                    continue;
                }
                let rgb = sample_bicubic(src_buf, src_stride, sw, sh, max_x, max_y, sx, sy);
                row[x * 3] = rgb[0];
                row[x * 3 + 1] = rgb[1];
                row[x * 3 + 2] = rgb[2];
            }
        });
    dst
}

#[inline]
fn pixel_at(buf: &[u8], stride: usize, x: i64, y: i64) -> [f32; 3] {
    let off = (y as usize) * stride + (x as usize) * 3;
    [buf[off] as f32, buf[off + 1] as f32, buf[off + 2] as f32]
}

/// Catmull-Rom bicubic interpolation on a clamped RGB8 buffer.
#[allow(clippy::too_many_arguments)]
fn sample_bicubic(
    buf: &[u8],
    stride: usize,
    w: u32,
    h: u32,
    max_x: i64,
    max_y: i64,
    x: f64,
    y: f64,
) -> [u8; 3] {
    if w == 0 || h == 0 {
        return [0, 0, 0];
    }
    // Fast path: outside the image, clamp to border pixel.
    if x <= -0.5 || y <= -0.5 || x >= max_x as f64 + 0.5 || y >= max_y as f64 + 0.5 {
        let cx = x.round().clamp(0.0, max_x as f64) as i64;
        let cy = y.round().clamp(0.0, max_y as f64) as i64;
        let p = pixel_at(buf, stride, cx, cy);
        return [p[0] as u8, p[1] as u8, p[2] as u8];
    }
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = (x - ix as f64) as f32;
    let fy = (y - iy as f64) as f32;
    let wx = cubic_weights(fx);
    let wy = cubic_weights(fy);
    let mut acc = [0f32; 3];
    for j in 0..4 {
        let yy = (iy + j as i64 - 1).clamp(0, max_y);
        let mut row_acc = [0f32; 3];
        for i in 0..4 {
            let xx = (ix + i as i64 - 1).clamp(0, max_x);
            let p = pixel_at(buf, stride, xx, yy);
            let w = wx[i];
            row_acc[0] += p[0] * w;
            row_acc[1] += p[1] * w;
            row_acc[2] += p[2] * w;
        }
        let w = wy[j];
        acc[0] += row_acc[0] * w;
        acc[1] += row_acc[1] * w;
        acc[2] += row_acc[2] * w;
    }
    [
        acc[0].round().clamp(0.0, 255.0) as u8,
        acc[1].round().clamp(0.0, 255.0) as u8,
        acc[2].round().clamp(0.0, 255.0) as u8,
    ]
}

#[inline]
fn cubic_weights(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

/// Save an image; the format is chosen from the file extension
/// (`.png` → PNG, everything else → JPEG at `jpeg_quality`).
pub fn save_image(img: &RgbImage, path: &Path, jpeg_quality: u8) -> Result<(), String> {
    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("png"))
        .unwrap_or(false);
    if is_png {
        img.save(path)
            .map_err(|e| format!("保存「{}」失败：{e}", path.display()))
    } else {
        let file = std::fs::File::create(path)
            .map_err(|e| format!("保存「{}」失败：{e}", path.display()))?;
        let mut writer = std::io::BufWriter::new(file);
        let mut enc = JpegEncoder::new_with_quality(&mut writer, jpeg_quality.clamp(1, 100));
        enc.encode_image(img)
            .map_err(|e| format!("保存「{}」失败：{e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 128])
        })
    }

    #[test]
    fn cover_resize_preserves_aspect_and_size() {
        let src = gradient(800, 400);
        let out = resize_cover(&src, 300, 300, Quality::Best);
        assert_eq!(out.dimensions(), (300, 300));
        // Center column of a horizontal gradient should stay in the middle
        // range (cropped from the centre, not stretched).
        let px = out.get_pixel(150, 150);
        assert!(px[0] > 100 && px[0] < 160, "unexpected center pixel {px:?}");
        let out_fast = resize_cover(&src, 150, 150, Quality::Fast);
        assert_eq!(out_fast.dimensions(), (150, 150));
    }

    #[test]
    fn compose_pastes_pieces_at_offsets() {
        let left = RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0]));
        let right = RgbImage::from_pixel(10, 10, image::Rgb([0, 255, 0]));
        let canvas = compose_canvas((20, 10), &[(0, 0, left), (10, 0, right)]);
        assert_eq!(*canvas.get_pixel(5, 5), image::Rgb([255, 0, 0]));
        assert_eq!(*canvas.get_pixel(15, 5), image::Rgb([0, 255, 0]));
    }

    #[test]
    fn identity_warp_matches_source() {
        let src = gradient(64, 48);
        let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let out = warp_perspective(&src, 64, 48, &ident);
        let mut max_diff = 0i32;
        for (a, b) in src.pixels().zip(out.pixels()) {
            for c in 0..3 {
                max_diff = max_diff.max((a[c] as i32 - b[c] as i32).abs());
            }
        }
        assert!(max_diff <= 1, "identity warp differs by {max_diff}");
    }

    #[test]
    fn warp_shift_samples_source() {
        let src = gradient(64, 48);
        // Map destination (x,y) to source (x+5, y+3).
        let h = [[1.0, 0.0, 5.0], [0.0, 1.0, 3.0], [0.0, 0.0, 1.0]];
        let out = warp_perspective(&src, 32, 32, &h);
        let a = out.get_pixel(10, 10);
        let b = src.get_pixel(15, 13);
        assert!((a[0] as i32 - b[0] as i32).abs() <= 2, "{a:?} vs {b:?}");
        assert!((a[1] as i32 - b[1] as i32).abs() <= 2, "{a:?} vs {b:?}");
    }
}
