use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use image::codecs::bmp::BmpEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, ImageBuffer, ImageEncoder, ImageFormat, Rgba};

use crate::color::RgbaColor;
use crate::config::ScreenshotFormat;
use crate::error::{CoreError, Result};
use crate::geometry::Rect;
use crate::hdr::HdrImage;

/// Owned RGBA8 image buffer shared across capture, editor, OCR, translation, and CPUI rendering.
///
/// Optionally carries an attached 16-bit Rec.2020 PQ [`HdrImage`] when captured from an HDR display
/// so PNG exports preserve full HDR luminance while the CPUI canvas renders tone-mapped SDR pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    hdr: Option<Box<HdrImage>>,
}

impl RgbaImage {
    /// Creates a new RGBA8 image after validating buffer length.
    pub fn from_raw(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| CoreError::InvalidImage("image dimensions overflow".into()))?;
        if pixels.len() != expected {
            return Err(CoreError::InvalidImage(format!(
                "expected {expected} bytes for {width}x{height} RGBA image, got {}",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
            hdr: None,
        })
    }

    /// Creates a solid-color RGBA8 image.
    pub fn filled(width: u32, height: u32, color: RgbaColor) -> Self {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count * 4);
        let px = color.to_array();
        for _ in 0..count {
            pixels.extend_from_slice(&px);
        }
        Self {
            width,
            height,
            pixels,
            hdr: None,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn is_hdr(&self) -> bool {
        self.hdr.is_some()
    }

    pub fn hdr(&self) -> Option<&HdrImage> {
        self.hdr.as_deref()
    }

    pub fn hdr_mut(&mut self) -> Option<&mut HdrImage> {
        self.hdr.as_deref_mut()
    }

    pub fn set_hdr(&mut self, hdr: Option<HdrImage>) {
        self.hdr = hdr.map(Box::new);
    }

    pub fn take_hdr(&mut self) -> Option<HdrImage> {
        self.hdr.take().map(|b| *b)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.pixels
    }

    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// Clones only the 8-bit SDR pixel buffer, omitting any attached 16-bit HDR payload.
    pub fn clone_sdr(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            pixels: self.pixels.clone(),
            hdr: None,
        }
    }

    pub fn to_arc_bytes(&self) -> Arc<[u8]> {
        Arc::from(self.pixels.as_slice())
    }

    /// Consumes this image and moves its RGBA pixel buffer into an `Arc<[u8]>` with zero extra copy.
    pub fn into_arc_bytes(self) -> Arc<[u8]> {
        Arc::from(self.pixels)
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> Option<RgbaColor> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Some(RgbaColor::new(
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ))
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, color: RgbaColor) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.pixels[idx..idx + 4].copy_from_slice(&color.to_array());
    }

    pub fn blend_pixel(&mut self, x: u32, y: u32, color: RgbaColor) {
        if let Some(dst) = self.get_pixel(x, y) {
            self.set_pixel(x, y, color.blend_over(dst));
        }
    }

    /// Crops the image (and any attached HDR buffer) to `rect`, clamped to image bounds.
    pub fn crop(&self, rect: Rect) -> Result<Self> {
        let bounds = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let clamped = rect.clamp_to(bounds);
        let x0 = clamped.x.floor() as u32;
        let y0 = clamped.y.floor() as u32;
        let w = clamped.width.round().max(1.0) as u32;
        let h = clamped.height.round().max(1.0) as u32;
        let w = w.min(self.width.saturating_sub(x0));
        let h = h.min(self.height.saturating_sub(y0));
        if w == 0 || h == 0 {
            return Err(CoreError::InvalidImage("crop rectangle is empty".into()));
        }

        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        let src_stride = (self.width as usize) * 4;
        let row_bytes = (w as usize) * 4;
        for row in 0..h {
            let start = ((y0 + row) as usize) * src_stride + (x0 as usize) * 4;
            out.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        let mut cropped = Self::from_raw(w, h, out)?;
        if let Some(hdr) = self.hdr.as_deref()
            && let Ok(cropped_hdr) = hdr.crop_px(x0, y0, w, h) {
                cropped.set_hdr(Some(cropped_hdr));
            }
        Ok(cropped)
    }

    /// Crops the image in-place when `rect` already covers the entire image (zero allocation/copy),
    /// otherwise delegates to [`Self::crop`].
    pub fn crop_or_into(self, rect: Rect) -> Result<Self> {
        let bounds = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let clamped = rect.clamp_to(bounds);
        let x0 = clamped.x.floor() as u32;
        let y0 = clamped.y.floor() as u32;
        let w = (clamped.width.round().max(1.0) as u32).min(self.width.saturating_sub(x0));
        let h = (clamped.height.round().max(1.0) as u32).min(self.height.saturating_sub(y0));
        if x0 == 0 && y0 == 0 && w == self.width && h == self.height {
            return Ok(self);
        }
        self.crop(rect)
    }

    /// Samples the average border color around `rect`, useful for inpainting translated text blocks.
    pub fn sample_border_color(&self, rect: Rect) -> RgbaColor {
        let x0 = (rect.x.floor() as i32).clamp(0, self.width.saturating_sub(1) as i32) as u32;
        let y0 = (rect.y.floor() as i32).clamp(0, self.height.saturating_sub(1) as i32) as u32;
        let x1 = (rect.right().ceil() as i32).clamp(0, self.width.saturating_sub(1) as i32) as u32;
        let y1 =
            (rect.bottom().ceil() as i32).clamp(0, self.height.saturating_sub(1) as i32) as u32;

        let mut r_sum: u64 = 0;
        let mut g_sum: u64 = 0;
        let mut b_sum: u64 = 0;
        let mut count: u64 = 0;

        let mut push = |x: u32, y: u32| {
            if let Some(c) = self.get_pixel(x, y) {
                r_sum += u64::from(c.r);
                g_sum += u64::from(c.g);
                b_sum += u64::from(c.b);
                count += 1;
            }
        };

        for x in x0..=x1 {
            push(x, y0);
            push(x, y1);
        }
        for y in y0..=y1 {
            push(x0, y);
            push(x1, y);
        }

        if count == 0 {
            return RgbaColor::WHITE;
        }
        RgbaColor::rgb(
            (r_sum / count) as u8,
            (g_sum / count) as u8,
            (b_sum / count) as u8,
        )
    }

    /// Converts RGBA8 pixels into tightly packed RGB8 composited over opaque white (for JPEG/BMP).
    fn to_rgb8_bytes(&self) -> Vec<u8> {
        let pixel_count = (self.width as usize) * (self.height as usize);
        let mut rgb = Vec::with_capacity(pixel_count * 3);
        for px in self.pixels.as_chunks::<4>().0 {
            let a = u16::from(px[3]);
            if a == 255 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            } else {
                let inv = 255 - a;
                rgb.push(((u16::from(px[0]) * a + 255 * inv + 127) / 255) as u8);
                rgb.push(((u16::from(px[1]) * a + 255 * inv + 127) / 255) as u8);
                rgb.push(((u16::from(px[2]) * a + 255 * inv + 127) / 255) as u8);
            }
        }
        rgb
    }

    /// Encodes the image as 8-bit SDR PNG without cloning the pixel buffer.
    pub fn encode_sdr_png(&self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        let encoder = PngEncoder::new(Cursor::new(&mut buf));
        encoder
            .write_image(
                &self.pixels,
                self.width,
                self.height,
                ExtendedColorType::Rgba8,
            )
            .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
        Ok(buf)
    }

    /// Encodes the image as PNG bytes (zero-copy borrow of pixels).
    ///
    /// When an [`HdrImage`] is attached, automatically emits a standards-compliant 16-bit HDR PNG
    /// with a W3C `cICP` (`Rec.2020 PQ`) chunk; otherwise emits a standard 8-bit RGBA PNG.
    pub fn encode_png(&self) -> Result<Vec<u8>> {
        if let Some(hdr) = self.hdr.as_deref() {
            return hdr.encode_hdr_png();
        }
        self.encode_sdr_png()
    }

    /// Encodes the image in the requested [`ScreenshotFormat`] without cloning the RGBA pixel buffer.
    pub fn encode_with_format(
        &self,
        format: ScreenshotFormat,
        jpeg_quality: u8,
    ) -> Result<Vec<u8>> {
        match format {
            ScreenshotFormat::Png => self.encode_png(),
            ScreenshotFormat::Jpeg => {
                let rgb = self.to_rgb8_bytes();
                let mut buf = Vec::new();
                let quality = jpeg_quality.clamp(50, 100);
                let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
                encoder
                    .encode(&rgb, self.width, self.height, ExtendedColorType::Rgb8)
                    .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
                Ok(buf)
            }
            ScreenshotFormat::Webp => {
                let mut buf = Vec::new();
                let encoder = WebPEncoder::new_lossless(&mut buf);
                encoder
                    .encode(
                        &self.pixels,
                        self.width,
                        self.height,
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
                Ok(buf)
            }
            ScreenshotFormat::Bmp => {
                let rgb = self.to_rgb8_bytes();
                let mut buf = Vec::new();
                let mut encoder = BmpEncoder::new(&mut buf);
                encoder
                    .encode(&rgb, self.width, self.height, ExtendedColorType::Rgb8)
                    .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
                Ok(buf)
            }
            ScreenshotFormat::Tiff => {
                let mut buf = Vec::new();
                let encoder = TiffEncoder::new(Cursor::new(&mut buf));
                encoder
                    .write_image(
                        &self.pixels,
                        self.width,
                        self.height,
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
                Ok(buf)
            }
        }
    }

    /// Decodes PNG bytes into an [`RgbaImage`].
    pub fn decode_png(bytes: &[u8]) -> Result<Self> {
        let dyn_img = image::load_from_memory_with_format(bytes, ImageFormat::Png)
            .map_err(|e| CoreError::ImageCodec(e.to_string()))?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        Self::from_raw(w, h, rgba.into_raw())
    }

    /// Loads a PNG file from `path` into an [`RgbaImage`].
    pub fn load_png(path: impl AsRef<Path>) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::decode_png(&bytes)
    }

    /// Streams a PNG file row-by-row and box-downsamples it directly into a bounded thumbnail
    /// fitting within `max_width x max_height`, avoiding decoding giant scrolling screenshots
    /// (e.g. 2000x20000 = 160 MB RGBA) into memory just to display a History preview.
    pub fn load_png_thumbnail(
        path: impl AsRef<Path>,
        max_width: u32,
        max_height: u32,
    ) -> Result<Self> {
        let path = path.as_ref();
        let max_w = max_width.max(1);
        let max_h = max_height.max(1);

        let file = std::fs::File::open(path)?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| CoreError::ImageCodec(e.to_string()))?;

        let (src_w, src_h, color_type, interlaced) = {
            let info = reader.info();
            (info.width, info.height, info.color_type, info.interlaced)
        };
        if src_w == 0 || src_h == 0 {
            return Err(CoreError::InvalidImage("PNG thumbnail has zero dimension".into()));
        }
        // Interlaced PNGs cannot use `next_row()`; fall back to full decode for them.
        if interlaced {
            return Self::load_png(path)?.resize_fit(max_w, max_h);
        }

        let (target_w, target_h) = if src_w <= max_w && src_h <= max_h {
            (src_w, src_h)
        } else {
            let scale = (max_w as f32 / src_w as f32).min(max_h as f32 / src_h as f32);
            (
                ((src_w as f32 * scale).round() as u32).clamp(1, max_w),
                ((src_h as f32 * scale).round() as u32).clamp(1, max_h),
            )
        };

        let x_buckets: Vec<usize> = (0..src_w as usize)
            .map(|sx| ((sx as u64 * target_w as u64) / src_w as u64).min(target_w as u64 - 1) as usize)
            .collect();

        // Accumulate one destination row band at a time (`[r, g, b, a, count]` per target pixel)
        // so memory usage is O(src_width + target_width * target_height) regardless of image height.
        let mut out = vec![0u8; target_w as usize * target_h as usize * 4];
        let mut accum = vec![[0u64; 5]; target_w as usize];
        let mut cur_dy: usize = 0;

        let flush_row = |dy: usize, accum: &mut [[u64; 5]], out: &mut [u8]| {
            let row_off = dy * target_w as usize * 4;
            for (dx, slot) in accum.iter_mut().enumerate() {
                if let Some(count) = std::num::NonZeroU64::new(slot[4]) {
                    let count = count.get();
                    let off = row_off + dx * 4;
                    out[off] = ((slot[0] + count / 2) / count).min(255) as u8;
                    out[off + 1] = ((slot[1] + count / 2) / count).min(255) as u8;
                    out[off + 2] = ((slot[2] + count / 2) / count).min(255) as u8;
                    out[off + 3] = ((slot[3] + count / 2) / count).min(255) as u8;
                }
                *slot = [0; 5];
            }
        };

        for sy in 0..src_h as usize {
            let Some(row) = reader
                .next_row()
                .map_err(|e| CoreError::ImageCodec(e.to_string()))?
            else {
                break;
            };
            let dy = ((sy as u64 * target_h as u64) / src_h as u64).min(target_h as u64 - 1) as usize;
            if dy != cur_dy {
                flush_row(cur_dy, &mut accum, &mut out);
                cur_dy = dy;
            }
            let data = row.data();
            match color_type {
                png::ColorType::Rgba => {
                    for (sx, px) in data.as_chunks::<4>().0.iter().take(src_w as usize).enumerate() {
                        let slot = &mut accum[x_buckets[sx]];
                        slot[0] += u64::from(px[0]);
                        slot[1] += u64::from(px[1]);
                        slot[2] += u64::from(px[2]);
                        slot[3] += u64::from(px[3]);
                        slot[4] += 1;
                    }
                }
                png::ColorType::Rgb => {
                    for (sx, px) in data.as_chunks::<3>().0.iter().take(src_w as usize).enumerate() {
                        let slot = &mut accum[x_buckets[sx]];
                        slot[0] += u64::from(px[0]);
                        slot[1] += u64::from(px[1]);
                        slot[2] += u64::from(px[2]);
                        slot[3] += 255;
                        slot[4] += 1;
                    }
                }
                png::ColorType::GrayscaleAlpha => {
                    for (sx, px) in data.as_chunks::<2>().0.iter().take(src_w as usize).enumerate() {
                        let slot = &mut accum[x_buckets[sx]];
                        let g = u64::from(px[0]);
                        slot[0] += g;
                        slot[1] += g;
                        slot[2] += g;
                        slot[3] += u64::from(px[1]);
                        slot[4] += 1;
                    }
                }
                png::ColorType::Grayscale => {
                    for (sx, &g) in data.iter().take(src_w as usize).enumerate() {
                        let slot = &mut accum[x_buckets[sx]];
                        let g = u64::from(g);
                        slot[0] += g;
                        slot[1] += g;
                        slot[2] += g;
                        slot[3] += 255;
                        slot[4] += 1;
                    }
                }
                png::ColorType::Indexed => {
                    // EXPAND transforms indexed into RGB/RGBA, so this is unreachable in practice.
                    return Self::load_png(path)?.resize_fit(max_w, max_h);
                }
            }
        }
        flush_row(cur_dy, &mut accum, &mut out);

        Self::from_raw(target_w, target_h, out)
    }

    /// Downscales the image preserving aspect ratio so it fits within `max_width x max_height`,
    /// borrowing `self.pixels` directly with zero full-buffer clone.
    /// Returns a clone unchanged if already smaller than or equal to the bounds.
    pub fn resize_fit(&self, max_width: u32, max_height: u32) -> Result<Self> {
        let max_w = max_width.max(1);
        let max_h = max_height.max(1);
        if self.width <= max_w && self.height <= max_h {
            return Ok(self.clone());
        }
        let scale =
            (max_w as f32 / self.width.max(1) as f32).min(max_h as f32 / self.height.max(1) as f32);
        let target_w = ((self.width as f32 * scale).round() as u32).clamp(1, max_w);
        let target_h = ((self.height as f32 * scale).round() as u32).clamp(1, max_h);
        let src: ImageBuffer<Rgba<u8>, &[u8]> =
            ImageBuffer::from_raw(self.width, self.height, self.pixels.as_slice())
                .ok_or_else(|| CoreError::InvalidImage("failed to wrap RGBA image".into()))?;
        let resized = image::imageops::resize(&src, target_w, target_h, FilterType::Triangle);
        Self::from_raw(target_w, target_h, resized.into_raw())
    }

    /// Saves the image as PNG to `path`.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<()> {
        let bytes = self.encode_png()?;
        std::fs::write(path, bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_encode_png_work() {
        let img = RgbaImage::filled(16, 16, RgbaColor::BLUE);
        let cropped = img.crop(Rect::new(4.0, 4.0, 8.0, 6.0)).unwrap();
        assert_eq!((cropped.width(), cropped.height()), (8, 6));
        let png = cropped.encode_png().unwrap();
        assert!(png.starts_with(&[137, 80, 78, 71]));
        let decoded = RgbaImage::decode_png(&png).unwrap();
        assert_eq!(decoded, cropped);
        let thumb = decoded.resize_fit(4, 4).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (4, 3));
    }

    #[test]
    fn encode_all_supported_formats_produces_valid_images() {
        let img = RgbaImage::filled(12, 8, RgbaColor::new(42, 160, 220, 255));

        let png = img.encode_with_format(ScreenshotFormat::Png, 92).unwrap();
        assert!(png.starts_with(b"\x89PNG"));

        let jpg = img.encode_with_format(ScreenshotFormat::Jpeg, 90).unwrap();
        assert!(jpg.starts_with(&[0xFF, 0xD8, 0xFF]));

        let webp = img.encode_with_format(ScreenshotFormat::Webp, 92).unwrap();
        assert!(webp.starts_with(b"RIFF") && &webp[8..12] == b"WEBP");

        let bmp = img.encode_with_format(ScreenshotFormat::Bmp, 92).unwrap();
        assert!(bmp.starts_with(b"BM"));

        let tiff = img.encode_with_format(ScreenshotFormat::Tiff, 92).unwrap();
        assert!(tiff.starts_with(b"II*\0") || tiff.starts_with(b"MM\0*"));

        for (bytes, fmt) in [
            (png, ImageFormat::Png),
            (jpg, ImageFormat::Jpeg),
            (webp, ImageFormat::WebP),
            (bmp, ImageFormat::Bmp),
            (tiff, ImageFormat::Tiff),
        ] {
            let decoded = image::load_from_memory_with_format(&bytes, fmt).unwrap();
            assert_eq!(decoded.width(), 12);
            assert_eq!(decoded.height(), 8);
        }
    }

    #[test]
    fn crop_or_into_moves_full_image_without_reallocation() {
        let img = RgbaImage::filled(10, 10, RgbaColor::RED);
        let ptr_before = img.as_bytes().as_ptr();
        let moved = img.crop_or_into(Rect::new(0.0, 0.0, 10.0, 10.0)).unwrap();
        assert_eq!(moved.as_bytes().as_ptr(), ptr_before);
    }

    #[test]
    fn load_png_thumbnail_streams_tall_image_with_accurate_color() {
        let mut img = RgbaImage::filled(120, 600, RgbaColor::rgb(20, 120, 220));
        for y in 300..600 {
            for x in 0..120 {
                img.set_pixel(x, y, RgbaColor::rgb(240, 80, 40));
            }
        }
        let path = std::env::temp_dir().join(format!(
            "seepui-thumb-test-{}.png",
            std::process::id()
        ));
        img.save_png(&path).unwrap();
        let thumb = RgbaImage::load_png_thumbnail(&path, 320, 200).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((thumb.width(), thumb.height()), (40, 200));
        assert_eq!(thumb.get_pixel(20, 10), Some(RgbaColor::rgb(20, 120, 220)));
        assert_eq!(thumb.get_pixel(20, 190), Some(RgbaColor::rgb(240, 80, 40)));
    }
}
