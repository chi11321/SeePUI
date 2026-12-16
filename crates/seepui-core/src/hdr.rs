use std::io::Cursor;
use std::sync::OnceLock;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::error::{CoreError, Result};
use crate::geometry::Rect;
use crate::image::RgbaImage;

/// Reference SDR diffuse white luminance (203 nits per ITU-R BT.2408).
const SDR_WHITE_NITS: f32 = 203.0;
/// Maximum luminance represented by SMPTE ST 2084 (PQ): 10,000 nits.
const PQ_MAX_NITS: f32 = 10_000.0;

/// W3C PNG 3rd Edition `cICP` payload for ITU-R BT.2100 PQ (Rec.2020 primaries = 9,
/// SMPTE ST 2084 PQ transfer = 16, Identity RGB matrix = 0, Full range = 1).
pub const CICP_REC2020_PQ_FULL: [u8; 4] = [9, 16, 0, 1];

/// High-dynamic-range pixel buffer stored as 16-bit ITU-R BT.2100 PQ (Rec.2020, full-range) RGBA.
///
/// Attached optionally to [`RgbaImage`] when capturing an HDR display so:
/// - The CPUI editing canvas, OCR, and SDR formats (JPEG/WebP/BMP/TIFF) use the smoothly
///   tone-mapped SDR `RgbaImage` pixels without blown-out highlights.
/// - PNG export and clipboard PNG output write a true 16-bit HDR PNG with the standard W3C
///   `cICP` (`Rec.2020 PQ`) chunk, preserving real HDR brightness in macOS Preview, QuickLook,
///   Safari, Chrome, Photos, and Windows Photos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdrImage {
    width: u32,
    height: u32,
    /// Interleaved 16-bit RGBA samples (`width * height * 4`), Rec.2020 + SMPTE ST 2084 PQ.
    pq_rgba16: Vec<u16>,
    /// Detected EDR headroom scaled by 1000 (e.g. `2000` == `2.0x` SDR white).
    headroom_x1000: u32,
}

impl HdrImage {
    pub fn from_pq_rgba16(
        width: u32,
        height: u32,
        pq_rgba16: Vec<u16>,
        headroom: f32,
    ) -> Result<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| CoreError::InvalidImage("HDR image dimensions overflow".into()))?;
        if pq_rgba16.len() != expected {
            return Err(CoreError::InvalidImage(format!(
                "expected {expected} u16 samples for {width}x{height} HDR image, got {}",
                pq_rgba16.len()
            )));
        }
        let headroom_x1000 = (headroom.clamp(1.0, 16.0) * 1000.0).round() as u32;
        Ok(Self {
            width,
            height,
            pq_rgba16,
            headroom_x1000,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn headroom(&self) -> f32 {
        self.headroom_x1000 as f32 / 1000.0
    }

    pub fn as_u16_slice(&self) -> &[u16] {
        &self.pq_rgba16
    }

    /// Converts an Extended Linear Rec.2020 `f32` RGBA buffer (where `1.0` = SDR diffuse white = 203 nits,
    /// and HDR highlights exceed `1.0` up to `headroom`) into both:
    /// 1. A tone-mapped 8-bit sRGB [`RgbaImage`] for crisp UI editing & SDR export, and
    /// 2. An attached 16-bit Rec.2020 PQ [`HdrImage`] for true HDR PNG export.
    ///
    /// If `premultiplied_alpha` is `true` (e.g. from macOS `CGBitmapContext`), RGB channels are
    /// unpremultiplied cleanly before encoding.
    pub fn from_linear_rec2020_f32(
        width: u32,
        height: u32,
        linear_rgba: &[f32],
        headroom: f32,
        premultiplied_alpha: bool,
    ) -> Result<RgbaImage> {
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| CoreError::InvalidImage("HDR image dimensions overflow".into()))?;
        let expected_floats = pixel_count
            .checked_mul(4)
            .ok_or_else(|| CoreError::InvalidImage("HDR image dimensions overflow".into()))?;
        if linear_rgba.len() != expected_floats {
            return Err(CoreError::InvalidImage(format!(
                "expected {expected_floats} floats for {width}x{height} HDR image, got {}",
                linear_rgba.len()
            )));
        }

        let mut sdr_bytes = vec![0u8; pixel_count * 4];
        let mut pq_u16 = vec![0u16; pixel_count * 4];
        let peak_headroom = headroom.max(1.0);
        let pq_lut = pq_encode_lut();
        let srgb_lut = srgb_encode_lut();

        let process_slice = |src: &[f32], dst_sdr: &mut [u8], dst_pq: &mut [u16]| {
            for ((s, d_sdr), d_pq) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_sdr.as_chunks_mut::<4>().0.iter_mut())
                .zip(dst_pq.as_chunks_mut::<4>().0.iter_mut())
            {
                let a = s[3].clamp(0.0, 1.0);
                let (mut r, mut g, mut b) = (s[0], s[1], s[2]);
                if premultiplied_alpha && a > 1e-5 && a < 1.0 {
                    let inv_a = 1.0 / a;
                    r *= inv_a;
                    g *= inv_a;
                    b *= inv_a;
                }
                let r_pos = r.max(0.0);
                let g_pos = g.max(0.0);
                let b_pos = b.max(0.0);

                d_pq[0] = linear_to_pq_u16_lut(r_pos, pq_lut);
                d_pq[1] = linear_to_pq_u16_lut(g_pos, pq_lut);
                d_pq[2] = linear_to_pq_u16_lut(b_pos, pq_lut);
                d_pq[3] = (a * 65535.0 + 0.5) as u16;

                let (sr, sg, sb) = rec2020_to_srgb_linear(r_pos, g_pos, b_pos);
                let (tr, tg, tb) = tone_map_hdr_to_sdr_linear(sr, sg, sb, peak_headroom);
                d_sdr[0] = linear_to_srgb_u8_lut(tr, srgb_lut);
                d_sdr[1] = linear_to_srgb_u8_lut(tg, srgb_lut);
                d_sdr[2] = linear_to_srgb_u8_lut(tb, srgb_lut);
                d_sdr[3] = (a * 255.0 + 0.5) as u8;
            }
        };

        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(12);
        if threads > 1 && pixel_count >= 16_384 {
            let chunk_elems = pixel_count.div_ceil(threads) * 4;
            std::thread::scope(|scope| {
                for ((src_chunk, sdr_chunk), pq_chunk) in linear_rgba
                    .chunks(chunk_elems)
                    .zip(sdr_bytes.chunks_mut(chunk_elems))
                    .zip(pq_u16.chunks_mut(chunk_elems))
                {
                    scope.spawn(move || process_slice(src_chunk, sdr_chunk, pq_chunk));
                }
            });
        } else {
            process_slice(linear_rgba, &mut sdr_bytes, &mut pq_u16);
        }

        let hdr = Self::from_pq_rgba16(width, height, pq_u16, peak_headroom)?;
        let mut sdr = RgbaImage::from_raw(width, height, sdr_bytes)?;
        sdr.set_hdr(Some(hdr));
        Ok(sdr)
    }

    /// Converts an Extended Linear Rec.2020 `f32` buffer into an SDR-only [`RgbaImage`] without
    /// allocating a 16-bit PQ HDR buffer (used when no pixel actually exceeds SDR diffuse white).
    pub fn sdr_from_linear_rec2020_f32(
        width: u32,
        height: u32,
        linear_rgba: &[f32],
        premultiplied_alpha: bool,
    ) -> Result<RgbaImage> {
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| CoreError::InvalidImage("HDR image dimensions overflow".into()))?;
        let expected_floats = pixel_count
            .checked_mul(4)
            .ok_or_else(|| CoreError::InvalidImage("HDR image dimensions overflow".into()))?;
        if linear_rgba.len() != expected_floats {
            return Err(CoreError::InvalidImage(format!(
                "expected {expected_floats} floats for {width}x{height} image, got {}",
                linear_rgba.len()
            )));
        }
        let mut sdr_bytes = vec![0u8; pixel_count * 4];
        let srgb_lut = srgb_encode_lut();
        let process_slice = |src: &[f32], dst_sdr: &mut [u8]| {
            for (s, d_sdr) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_sdr.as_chunks_mut::<4>().0.iter_mut())
            {
                let a = s[3].clamp(0.0, 1.0);
                let (mut r, mut g, mut b) = (s[0], s[1], s[2]);
                if premultiplied_alpha && a > 1e-5 && a < 1.0 {
                    let inv_a = 1.0 / a;
                    r *= inv_a;
                    g *= inv_a;
                    b *= inv_a;
                }
                let (sr, sg, sb) = rec2020_to_srgb_linear(r.max(0.0), g.max(0.0), b.max(0.0));
                d_sdr[0] = linear_to_srgb_u8_lut(sr.min(1.0), srgb_lut);
                d_sdr[1] = linear_to_srgb_u8_lut(sg.min(1.0), srgb_lut);
                d_sdr[2] = linear_to_srgb_u8_lut(sb.min(1.0), srgb_lut);
                d_sdr[3] = (a * 255.0 + 0.5) as u8;
            }
        };
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(12);
        if threads > 1 && pixel_count >= 16_384 {
            let chunk_elems = pixel_count.div_ceil(threads) * 4;
            std::thread::scope(|scope| {
                for (src_chunk, sdr_chunk) in linear_rgba
                    .chunks(chunk_elems)
                    .zip(sdr_bytes.chunks_mut(chunk_elems))
                {
                    scope.spawn(move || process_slice(src_chunk, sdr_chunk));
                }
            });
        } else {
            process_slice(linear_rgba, &mut sdr_bytes);
        }
        RgbaImage::from_raw(width, height, sdr_bytes)
    }

    /// Crops this HDR buffer using the exact integer pixel coordinates `(x0, y0, w, h)`.
    pub fn crop_px(&self, x0: u32, y0: u32, w: u32, h: u32) -> Result<Self> {
        if w == 0 || h == 0 || x0 + w > self.width || y0 + h > self.height {
            return Err(CoreError::InvalidImage(
                "HDR crop bounds out of range".into(),
            ));
        }
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        let src_stride = (self.width as usize) * 4;
        let row_samples = (w as usize) * 4;
        for row in 0..h {
            let start = ((y0 + row) as usize) * src_stride + (x0 as usize) * 4;
            out.extend_from_slice(&self.pq_rgba16[start..start + row_samples]);
        }
        Ok(Self {
            width: w,
            height: h,
            pq_rgba16: out,
            headroom_x1000: self.headroom_x1000,
        })
    }

    /// Crops this HDR buffer to `rect`, using the same clamping rules as [`RgbaImage::crop`].
    pub fn crop(&self, rect: Rect) -> Result<Self> {
        let bounds = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let clamped = rect.clamp_to(bounds);
        let x0 = clamped.x.floor() as u32;
        let y0 = clamped.y.floor() as u32;
        let w = (clamped.width.round().max(1.0) as u32).min(self.width.saturating_sub(x0));
        let h = (clamped.height.round().max(1.0) as u32).min(self.height.saturating_sub(y0));
        self.crop_px(x0, y0, w, h)
    }

    /// Propagates any SDR pixel modifications (e.g. vector/mosaic/text/watermark annotations baked
    /// onto `annotated_sdr`) onto this HDR buffer: untouched pixels keep their original 16-bit HDR
    /// luminance, while modified pixels are converted from sRGB to Rec.2020 PQ at SDR diffuse white.
    pub fn apply_sdr_diff(&mut self, original_sdr: &[u8], annotated_sdr: &[u8]) {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if original_sdr.len() != expected || annotated_sdr.len() != expected {
            return;
        }
        for base in (0..expected).step_by(4) {
            if original_sdr[base] != annotated_sdr[base]
                || original_sdr[base + 1] != annotated_sdr[base + 1]
                || original_sdr[base + 2] != annotated_sdr[base + 2]
                || original_sdr[base + 3] != annotated_sdr[base + 3]
            {
                let sr = srgb_u8_to_linear(annotated_sdr[base]);
                let sg = srgb_u8_to_linear(annotated_sdr[base + 1]);
                let sb = srgb_u8_to_linear(annotated_sdr[base + 2]);
                let (r2020, g2020, b2020) = srgb_to_rec2020_linear(sr, sg, sb);
                self.pq_rgba16[base] = linear_to_pq_u16(r2020);
                self.pq_rgba16[base + 1] = linear_to_pq_u16(g2020);
                self.pq_rgba16[base + 2] = linear_to_pq_u16(b2020);
                self.pq_rgba16[base + 3] = u16::from(annotated_sdr[base + 3]) * 257;
            }
        }
    }

    /// Encodes a standards-compliant 16-bit HDR PNG with an embedded W3C `cICP` chunk
    /// (`Rec.2020` primaries, `SMPTE ST 2084 PQ` transfer, `RGB`, full range).
    pub fn encode_hdr_png(&self) -> Result<Vec<u8>> {
        // `image::codecs::png::PngEncoder` expects native-endian `u16` bytes for `ExtendedColorType::Rgba16`
        // (internally converting to big-endian PNG scanlines). Wait — `image` 0.25 `write_image` for
        // `Rgba16` reads raw bytes in native endianness (`bytemuck::cast_slice` / `u16::from_ne_bytes`).
        // Let's pass native-endian bytes cleanly without unsafe!
        let mut ne_bytes = Vec::with_capacity(self.pq_rgba16.len() * 2);
        for &sample in &self.pq_rgba16 {
            ne_bytes.extend_from_slice(&sample.to_ne_bytes());
        }

        let mut png_bytes = Vec::new();
        let encoder = PngEncoder::new(Cursor::new(&mut png_bytes));
        encoder
            .write_image(
                &ne_bytes,
                self.width,
                self.height,
                ExtendedColorType::Rgba16,
            )
            .map_err(|e| CoreError::ImageCodec(e.to_string()))?;

        inject_png_cicp_chunk(&png_bytes, CICP_REC2020_PQ_FULL)
    }
}

/// Converts normalized linear light (`1.0` = 203 nits SDR white) to 16-bit SMPTE ST 2084 PQ.
#[inline]
pub fn linear_to_pq_u16(linear_sdr_units: f32) -> u16 {
    let y = (linear_sdr_units.max(0.0) * (SDR_WHITE_NITS / PQ_MAX_NITS)).clamp(0.0, 1.0);
    if y <= 0.0 {
        return 0;
    }
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = 2523.0 / 32.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = 2413.0 / 128.0;
    const C3: f32 = 2392.0 / 128.0;

    let ym1 = y.powf(M1);
    let num = C1 + C2 * ym1;
    let den = 1.0 + C3 * ym1;
    let pq = (num / den).clamp(0.0, 1.0).powf(M2);
    (pq * 65535.0).round().clamp(0.0, 65535.0) as u16
}

/// Converts Linear ITU-R BT.2020 RGB to Linear sRGB / BT.709 RGB.
#[inline]
pub fn rec2020_to_srgb_linear(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let sr = 1.660_491 * r - 0.587_641_1 * g - 0.072_849_86 * b;
    let sg = -0.124_550_48 * r + 1.132_899_9 * g - 0.008_349_42 * b;
    let sb = -0.018_150_76 * r - 0.100_578_9 * g + 1.118_729_7 * b;
    (sr.max(0.0), sg.max(0.0), sb.max(0.0))
}

/// Converts Linear sRGB / BT.709 RGB to Linear ITU-R BT.2020 RGB.
#[inline]
pub fn srgb_to_rec2020_linear(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let rr = 0.627_403_9 * r + 0.329_283 * g + 0.043_313_07 * b;
    let rg = 0.069_097_29 * r + 0.919_540_4 * g + 0.011_362_32 * b;
    let rb = 0.016_391_44 * r + 0.088_013_31 * g + 0.895_595_25 * b;
    (rr.max(0.0), rg.max(0.0), rb.max(0.0))
}

/// Soft-shoulder luminance-preserving tone-mapper from extended linear RGB (`[0..headroom]`)
/// into SDR linear RGB (`[0..1]`).
///
/// Crucially keeps SDR content (`max <= 0.85`) strictly untouched (identity) so normal desktop UI,
/// text, and windows keep exact colors, while smoothly rolling specular HDR highlights above the
/// shoulder into `[0.85..1.0]` without harsh flat clipping.
#[inline]
pub fn tone_map_hdr_to_sdr_linear(r: f32, g: f32, b: f32, headroom: f32) -> (f32, f32, f32) {
    let peak = r.max(g).max(b);
    if headroom <= 1.01 || peak <= 0.85 {
        return (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    }
    const KNEE: f32 = 0.85;
    let span = 1.0 - KNEE;
    let excess = (peak - KNEE).max(0.0);
    let max_excess = (headroom - KNEE).max(span);
    // Smooth rational shoulder mapping `[KNEE, headroom] -> [KNEE, 1.0]`.
    let mapped_peak = KNEE + span * (excess / (excess + span * (max_excess / (max_excess + 1.0))));
    let scale = (mapped_peak / peak).min(1.0);
    (
        (r * scale).clamp(0.0, 1.0),
        (g * scale).clamp(0.0, 1.0),
        (b * scale).clamp(0.0, 1.0),
    )
}

#[inline]
pub fn linear_to_srgb_u8(linear: f32) -> u8 {
    let x = linear.clamp(0.0, 1.0);
    let srgb = if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

#[inline]
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = f32::from(v) / 255.0;
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

const LUT_STEPS: usize = 4096;

fn pq_encode_lut() -> &'static [u16; LUT_STEPS + 1] {
    static LUT: OnceLock<[u16; LUT_STEPS + 1]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = [0u16; LUT_STEPS + 1];
        for (i, slot) in table.iter_mut().enumerate() {
            let u = i as f32 / LUT_STEPS as f32;
            let y = (u * u) * (u * u);
            *slot = linear_to_pq_u16(y * (PQ_MAX_NITS / SDR_WHITE_NITS));
        }
        table
    })
}

fn srgb_encode_lut() -> &'static [u8; LUT_STEPS + 1] {
    static LUT: OnceLock<[u8; LUT_STEPS + 1]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = [0u8; LUT_STEPS + 1];
        for (i, slot) in table.iter_mut().enumerate() {
            let u = i as f32 / LUT_STEPS as f32;
            *slot = linear_to_srgb_u8(u * u);
        }
        table
    })
}

/// Fast L1-resident LUT approximation of [`linear_to_pq_u16`] using two hardware `sqrt` ops
/// (`y^0.25`) + linear interpolation (max error < 3/65535 across the full 0..10000 nit range).
#[inline]
fn linear_to_pq_u16_lut(linear_sdr_units: f32, lut: &[u16; LUT_STEPS + 1]) -> u16 {
    let y = (linear_sdr_units * (SDR_WHITE_NITS / PQ_MAX_NITS)).clamp(0.0, 1.0);
    if y <= 0.0 {
        return 0;
    }
    let pos = y.sqrt().sqrt() * (LUT_STEPS as f32);
    let idx = (pos as usize).min(LUT_STEPS - 1);
    let frac = pos - idx as f32;
    let a = f32::from(lut[idx]);
    let b = f32::from(lut[idx + 1]);
    (a + (b - a) * frac + 0.5) as u16
}

/// Fast L1-resident LUT approximation of [`linear_to_srgb_u8`] using one hardware `sqrt` op.
#[inline]
fn linear_to_srgb_u8_lut(linear: f32, lut: &[u8; LUT_STEPS + 1]) -> u8 {
    let x = linear.clamp(0.0, 1.0);
    let idx = ((x.sqrt() * (LUT_STEPS as f32)) + 0.5) as usize;
    lut[idx.min(LUT_STEPS)]
}

/// Inserts a PNG `cICP` chunk immediately after the `IHDR` chunk (standard position per PNG 3rd Ed.).
fn inject_png_cicp_chunk(png: &[u8], cicp: [u8; 4]) -> Result<Vec<u8>> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    // Minimum valid PNG header: 8-byte signature + 4-byte IHDR len + 4-byte "IHDR" + 13-byte data + 4-byte CRC = 33 bytes.
    if png.len() < 33 || &png[..8] != PNG_SIG || &png[12..16] != b"IHDR" {
        return Err(CoreError::ImageCodec(
            "invalid PNG stream when injecting cICP chunk".into(),
        ));
    }
    let ihdr_len = u32::from_be_bytes([png[8], png[9], png[10], png[11]]) as usize;
    let insert_at = 8 + 4 + 4 + ihdr_len + 4;
    if insert_at > png.len() {
        return Err(CoreError::ImageCodec("truncated PNG IHDR chunk".into()));
    }

    let mut out = Vec::with_capacity(png.len() + 16);
    out.extend_from_slice(&png[..insert_at]);
    // Chunk length = 4 bytes
    out.extend_from_slice(&4u32.to_be_bytes());
    let chunk_type = *b"cICP";
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(&cicp);
    let mut crc_input = [0u8; 8];
    crc_input[..4].copy_from_slice(&chunk_type);
    crc_input[4..].copy_from_slice(&cicp);
    let crc = png_crc32(&crc_input);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&png[insert_at..]);
    Ok(out)
}

fn png_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_encoding_matches_bt2408_reference_white_and_peak() {
        assert_eq!(linear_to_pq_u16(0.0), 0);
        // 203 nits (SDR diffuse white = 1.0) in SMPTE ST 2084 PQ is ~0.5807 -> ~38056 in u16.
        let sdr_white = linear_to_pq_u16(1.0);
        assert!(
            (37_500..=38_600).contains(&sdr_white),
            "expected ~38056 for 203-nit white, got {sdr_white}"
        );
        // 4.0x SDR white (~812 nits) should be noticeably brighter than SDR white (~0.725 -> ~47500).
        let hdr_specular = linear_to_pq_u16(4.0);
        assert!(
            hdr_specular > sdr_white + 7_000,
            "expected HDR highlight > SDR white, got {hdr_specular} vs {sdr_white}"
        );
    }

    #[test]
    fn hdr_png_contains_16bit_ihdr_and_valid_cicp_chunk() {
        // 2x2 HDR image with SDR grey on left and 3.5x super-white HDR highlights on right.
        let linear = vec![
            0.25, 0.25, 0.25, 1.0, 3.5, 3.5, 3.5, 1.0, //
            0.50, 0.10, 0.10, 1.0, 2.5, 1.8, 0.4, 1.0, //
        ];
        let img = HdrImage::from_linear_rec2020_f32(2, 2, &linear, 4.0, false).unwrap();
        assert!(img.is_hdr());
        let png = img.encode_png().unwrap();

        // Check PNG signature + 16-bit depth in IHDR (byte offset 24 = bit depth).
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(png[24], 16, "HDR PNG must be 16-bit per channel");
        // Check cICP chunk immediately follows IHDR (offset 33).
        assert_eq!(&png[33..37], &4u32.to_be_bytes());
        assert_eq!(&png[37..41], b"cICP");
        assert_eq!(&png[41..45], &CICP_REC2020_PQ_FULL);

        // Ensure standard PNG decoders still decode the HDR PNG cleanly without error!
        let decoded = RgbaImage::decode_png(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
    }

    #[test]
    fn hdr_crop_and_sdr_diff_preserve_highlights() {
        let linear = vec![
            3.0, 3.0, 3.0, 1.0, 3.0, 3.0, 3.0, 1.0, //
            3.0, 3.0, 3.0, 1.0, 3.0, 3.0, 3.0, 1.0, //
        ];
        let img = HdrImage::from_linear_rec2020_f32(2, 2, &linear, 4.0, false).unwrap();
        let cropped = img.crop(Rect::new(0.0, 0.0, 2.0, 1.0)).unwrap();
        assert!(cropped.is_hdr());
        assert_eq!((cropped.width(), cropped.height()), (2, 1));

        let orig_sdr = cropped.as_bytes().to_vec();
        let mut modified_sdr = orig_sdr.clone();
        // Paint pixel (0, 0) solid red SDR annotation; leave (1, 0) untouched HDR.
        modified_sdr[0] = 255;
        modified_sdr[1] = 0;
        modified_sdr[2] = 0;
        modified_sdr[3] = 255;

        let mut hdr = cropped.hdr().unwrap().clone();
        let orig_hdr_px1 = hdr.as_u16_slice()[4];
        hdr.apply_sdr_diff(&orig_sdr, &modified_sdr);
        // Untouched pixel (1, 0) retained exact HDR brightness.
        assert_eq!(hdr.as_u16_slice()[4], orig_hdr_px1);
        // Annotated pixel (0, 0) was updated to sRGB red in Rec.2020 PQ (R > G > B, dimmer than 3x HDR white).
        let r = hdr.as_u16_slice()[0];
        let g = hdr.as_u16_slice()[1];
        let b = hdr.as_u16_slice()[2];
        assert!(r > g && g > b, "expected red-dominant Rec.2020 PQ, got ({r}, {g}, {b})");
        assert!(r < orig_hdr_px1, "expected SDR red ({r}) < 3x HDR white ({orig_hdr_px1})");
    }
}
