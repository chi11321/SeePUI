use std::ffi::c_void;

use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use objc2_foundation::{NSArray, NSRect, NSString};
use seepui_core::{NormalizedRect, RgbaImage};

use crate::engine::{OcrBackendKind, OcrEngine, OcrError, OcrOptions, Result};
use crate::model::{OcrLine, OcrResult};

const K_CG_IMAGE_ALPHA_NONE_SKIP_LAST: u32 = 5;
const K_CG_RENDERING_INTENT_DEFAULT: i32 = 0;
const VN_RECOGNITION_LEVEL_ACCURATE: isize = 0;
const VN_RECOGNITION_LEVEL_FAST: isize = 1;

/// Opaque CoreGraphics `CGImage` struct carrying the exact Objective-C type encoding `^{CGImage=}`
/// expected by `-[VNImageRequestHandler initWithCGImage:options:]`.
#[repr(C)]
struct CGImage {
    _private: [u8; 0],
}

unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGDataProviderCreateWithCFData(data: *const c_void) -> *mut c_void;
    fn CGDataProviderRelease(provider: *mut c_void);
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *mut c_void,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> *mut CGImage;
    fn CGImageRelease(image: *mut CGImage);
}

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

struct OwnedCgImage(*mut CGImage);

impl Drop for OwnedCgImage {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CGImageRelease(self.0) };
        }
    }
}

fn create_cg_image(image: &RgbaImage) -> Result<OwnedCgImage> {
    let w = image.width() as usize;
    let h = image.height() as usize;
    if w == 0 || h == 0 {
        return Err(OcrError::InferenceFailed("empty image for OCR".into()));
    }
    let bytes = image.as_bytes();
    let expected = w.saturating_mul(h).saturating_mul(4);
    if bytes.len() < expected {
        return Err(OcrError::InferenceFailed(
            "invalid RGBA buffer length for OCR".into(),
        ));
    }

    unsafe {
        let cf_data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), expected as isize);
        if cf_data.is_null() {
            return Err(OcrError::InferenceFailed(
                "CFDataCreate failed for OCR image".into(),
            ));
        }
        let provider = CGDataProviderCreateWithCFData(cf_data);
        CFRelease(cf_data);
        if provider.is_null() {
            return Err(OcrError::InferenceFailed(
                "CGDataProviderCreateWithCFData failed".into(),
            ));
        }
        let color_space = CGColorSpaceCreateDeviceRGB();
        if color_space.is_null() {
            CGDataProviderRelease(provider);
            return Err(OcrError::InferenceFailed(
                "CGColorSpaceCreateDeviceRGB failed".into(),
            ));
        }

        let cg_img = CGImageCreate(
            w,
            h,
            8,
            32,
            w * 4,
            color_space,
            K_CG_IMAGE_ALPHA_NONE_SKIP_LAST,
            provider,
            std::ptr::null(),
            true,
            K_CG_RENDERING_INTENT_DEFAULT,
        );
        CGColorSpaceRelease(color_space);
        CGDataProviderRelease(provider);

        if cg_img.is_null() {
            return Err(OcrError::InferenceFailed("CGImageCreate failed".into()));
        }
        Ok(OwnedCgImage(cg_img))
    }
}

/// macOS native OCR backend using Apple Vision (`VNRecognizeTextRequest` + `VNImageRequestHandler`).
///
/// Runs entirely offline using Apple's built-in Neural Engine / GPU / CPU text recognizer,
/// supporting Chinese (`zh-Hans`, `zh-Hant`), English (`en-US`), Japanese, Korean, and more.
#[derive(Debug, Default)]
pub struct AppleVisionOcr;

impl OcrEngine for AppleVisionOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::AppleVision
    }

    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
        let w = image.width();
        let h = image.height();
        if w == 0 || h == 0 {
            return Ok(OcrResult {
                image_width: w,
                image_height: h,
                backend: OcrBackendKind::AppleVision,
                lines: Vec::new(),
            });
        }

        let cg_image = create_cg_image(image)?;

        autoreleasepool(|_| {
            let req_cls = AnyClass::get(c"VNRecognizeTextRequest").ok_or_else(|| {
                OcrError::BackendUnavailable(
                    "Vision.framework VNRecognizeTextRequest unavailable".into(),
                )
            })?;
            let handler_cls = AnyClass::get(c"VNImageRequestHandler").ok_or_else(|| {
                OcrError::BackendUnavailable(
                    "Vision.framework VNImageRequestHandler unavailable".into(),
                )
            })?;
            let dict_cls = AnyClass::get(c"NSDictionary").ok_or_else(|| {
                OcrError::BackendUnavailable("Foundation NSDictionary unavailable".into())
            })?;

            let req: Retained<AnyObject> = unsafe {
                let alloc: *mut AnyObject = msg_send![req_cls, alloc];
                let raw: *mut AnyObject = msg_send![alloc, init];
                Retained::from_raw(raw).ok_or_else(|| {
                    OcrError::InferenceFailed("failed to initialize VNRecognizeTextRequest".into())
                })?
            };

            unsafe {
                let level = if options.accurate {
                    VN_RECOGNITION_LEVEL_ACCURATE
                } else {
                    VN_RECOGNITION_LEVEL_FAST
                };
                let _: () = msg_send![&*req, setRecognitionLevel: level];
                let _: () = msg_send![&*req, setUsesLanguageCorrection: Bool::YES];

                let supports_auto_lang: Bool =
                    msg_send![&*req, respondsToSelector: sel!(setAutomaticallyDetectsLanguage:)];
                if supports_auto_lang.as_bool() {
                    let _: () = msg_send![&*req, setAutomaticallyDetectsLanguage: Bool::YES];
                }

                if !options.languages.is_empty() {
                    let ns_langs: Vec<Retained<NSString>> = options
                        .languages
                        .iter()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(NSString::from_str)
                        .collect();
                    if !ns_langs.is_empty() {
                        let refs: Vec<&NSString> = ns_langs.iter().map(|s| &**s).collect();
                        let arr = NSArray::from_slice(&refs);
                        let _: () = msg_send![&*req, setRecognitionLanguages: &*arr];
                    }
                }
            }

            let handler: Retained<AnyObject> = unsafe {
                let empty_opts: Retained<AnyObject> = msg_send![dict_cls, dictionary];
                let alloc: *mut AnyObject = msg_send![handler_cls, alloc];
                let raw: *mut AnyObject = msg_send![alloc, initWithCGImage: cg_image.0 as *const CGImage, options: &*empty_opts];
                Retained::from_raw(raw).ok_or_else(|| {
                    OcrError::InferenceFailed("failed to initialize VNImageRequestHandler".into())
                })?
            };

            let req_arr = NSArray::from_slice(&[&*req]);
            let mut err_ptr: *mut AnyObject = std::ptr::null_mut();
            let performed: Bool =
                unsafe { msg_send![&*handler, performRequests: &*req_arr, error: &mut err_ptr] };
            if !performed.as_bool() {
                let msg = if !err_ptr.is_null() {
                    let desc: Option<Retained<NSString>> =
                        unsafe { msg_send![err_ptr, localizedDescription] };
                    desc.map(|s| s.to_string())
                        .unwrap_or_else(|| "VNImageRequestHandler failed".into())
                } else {
                    "VNImageRequestHandler failed".into()
                };
                return Err(OcrError::InferenceFailed(msg));
            }

            let mut lines = Vec::new();
            let results: Option<Retained<NSArray<AnyObject>>> =
                unsafe { msg_send![&*req, results] };
            if let Some(obs_array) = results {
                let count = obs_array.len();
                lines.reserve(count);
                for idx in 0..count {
                    let obs = obs_array.objectAtIndex(idx);
                    let candidates: Option<Retained<NSArray<AnyObject>>> =
                        unsafe { msg_send![&*obs, topCandidates: 1usize] };
                    let Some(cands) = candidates else {
                        continue;
                    };
                    if cands.is_empty() {
                        continue;
                    }
                    let top = cands.objectAtIndex(0);
                    let text_ns: Option<Retained<NSString>> = unsafe { msg_send![&*top, string] };
                    let Some(text_str) = text_ns.map(|s| s.to_string()) else {
                        continue;
                    };
                    let trimmed = text_str.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let confidence: f32 = unsafe { msg_send![&*top, confidence] };
                    let bbox: NSRect = unsafe { msg_send![&*obs, boundingBox] };
                    let rect = NormalizedRect::from_bottom_left(
                        bbox.origin.x as f32,
                        bbox.origin.y as f32,
                        bbox.size.width as f32,
                        bbox.size.height as f32,
                    )
                    .to_pixel_rect(w, h);
                    lines.push(OcrLine::from_rect(trimmed.to_owned(), rect, confidence));
                }
            }

            crate::model::sort_lines_reading_order(&mut lines);

            Ok(OcrResult {
                image_width: w,
                image_height: h,
                backend: OcrBackendKind::AppleVision,
                lines,
            })
        })
    }
}


#[cfg(test)]
mod tests {
    use seepui_core::RgbaColor;

    use super::*;

    fn draw_block(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: RgbaColor) {
        for py in y..(y + h).min(img.height()) {
            for px in x..(x + w).min(img.width()) {
                img.set_pixel(px, py, color);
            }
        }
    }

    fn draw_5x7(img: &mut RgbaImage, ox: u32, oy: u32, scale: u32, glyph: [&str; 7]) {
        let black = RgbaColor::rgb(15, 23, 42);
        for (r, row) in glyph.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                if ch == b'#' {
                    draw_block(
                        img,
                        ox + c as u32 * scale,
                        oy + r as u32 * scale,
                        scale,
                        scale,
                        black,
                    );
                }
            }
        }
    }

    #[test]
    fn apple_vision_handles_blank_image_cleanly() {
        let blank = RgbaImage::filled(240, 80, RgbaColor::rgb(255, 255, 255));
        let engine = AppleVisionOcr;
        let result = engine
            .recognize(&blank, &OcrOptions::default())
            .expect("Apple Vision OCR should succeed on a valid blank image");
        assert_eq!(result.backend, OcrBackendKind::AppleVision);
        assert!(result.lines.is_empty());
    }

    #[test]
    fn apple_vision_recognizes_rendered_text() {
        let mut img = RgbaImage::filled(420, 120, RgbaColor::rgb(255, 255, 255));
        let g_h = [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ];
        let g_e = [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ];
        let g_l = [
            "#....", "#....", "#....", "#....", "#....", "#....", "#####",
        ];
        let g_o = [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ];
        let glyphs = [g_h, g_e, g_l, g_l, g_o];
        for (i, g) in glyphs.into_iter().enumerate() {
            draw_5x7(&mut img, 40 + i as u32 * 64, 30, 8, g);
        }

        let engine = AppleVisionOcr;
        let result = engine
            .recognize(&img, &OcrOptions::default())
            .expect("Apple Vision OCR should recognize crisp text");
        let full = result.full_text().to_ascii_uppercase();
        assert!(
            full.contains("HELLO"),
            "expected HELLO in Vision OCR output, got: {full:?}"
        );
    }
}
