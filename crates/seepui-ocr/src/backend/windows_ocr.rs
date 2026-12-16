//! Native Windows 10/11 OCR backend using WinRT `Windows.Media.Ocr.OcrEngine`.
//!
//! Zero model downloads and zero external runtimes: runs directly against the OS-installed OCR
//! language packs and returns word- and line-level bounding boxes in original image coordinates.

#[cfg(target_os = "windows")]
use seepui_core::{Quad, Rect, RgbaImage};

#[cfg(target_os = "windows")]
use crate::engine::{ModelStatus, OcrBackendKind, OcrEngine, OcrError, OcrOptions, Result};
#[cfg(target_os = "windows")]
use crate::model::{OcrLine, OcrResult, OcrWord, sort_lines_reading_order};

#[cfg(target_os = "windows")]
use windows::Globalization::Language as WinLanguage;
#[cfg(target_os = "windows")]
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
#[cfg(target_os = "windows")]
use windows::Media::Ocr::OcrEngine as WinOcrEngine;
#[cfg(target_os = "windows")]
use windows::Storage::Streams::DataWriter;
#[cfg(target_os = "windows")]
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
#[cfg(target_os = "windows")]
use windows::core::HSTRING;

/// Windows 10/11 built-in WinRT OCR engine (`Windows.Media.Ocr`).
#[cfg(target_os = "windows")]
#[derive(Debug, Default)]
pub struct WindowsOcr;

#[cfg(target_os = "windows")]
struct RoInitGuard {
    initialized: bool,
}

#[cfg(target_os = "windows")]
impl RoInitGuard {
    fn acquire() -> Self {
        // Worker threads typically start uninitialized (Ok => must uninitialize on drop).
        // If the thread is already initialized in STA/MTA (e.g. RPC_E_CHANGED_MODE), WinRT calls
        // still succeed without us uninitializing the caller's apartment.
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        Self { initialized }
    }
}

#[cfg(target_os = "windows")]
impl Drop for RoInitGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl WindowsOcr {
    /// Checks whether at least one Windows OCR language pack is installed and ready.
    pub fn probe_status(&self) -> ModelStatus {
        let _ro = RoInitGuard::acquire();
        let tags = available_language_tags();
        if !tags.is_empty() {
            let preview = tags.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            let suffix = if tags.len() > 3 { ", …" } else { "" };
            return ModelStatus {
                ready: true,
                detail: format!("Windows OCR ({preview}{suffix})"),
            };
        }
        if WinOcrEngine::TryCreateFromUserProfileLanguages().is_ok() {
            return ModelStatus {
                ready: true,
                detail: "Windows OCR (built-in)".into(),
            };
        }
        ModelStatus {
            ready: false,
            detail: "No Windows OCR language pack installed".into(),
        }
    }
}

#[cfg(target_os = "windows")]
fn available_language_tags() -> Vec<String> {
    let Ok(langs) = WinOcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for lang in langs {
        if let Ok(tag) = lang.LanguageTag() {
            out.push(tag.to_string());
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn create_win_ocr_engine(preferred_languages: &[String]) -> Result<WinOcrEngine> {
    let available = available_language_tags();
    if let Some(best_tag) = select_best_language_tag(preferred_languages, &available)
        && let Ok(lang) = WinLanguage::CreateLanguage(&HSTRING::from(best_tag))
        && WinOcrEngine::IsLanguageSupported(&lang).unwrap_or(false)
        && let Ok(engine) = WinOcrEngine::TryCreateFromLanguage(&lang)
    {
        return Ok(engine);
    }

    if let Ok(engine) = WinOcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }

    if let Some(first_tag) = available.first()
        && let Ok(lang) = WinLanguage::CreateLanguage(&HSTRING::from(first_tag))
        && let Ok(engine) = WinOcrEngine::TryCreateFromLanguage(&lang)
    {
        return Ok(engine);
    }

    Err(OcrError::BackendUnavailable(
        "no Windows OCR language pack is installed (add a language in Windows Settings → Time & Language)"
            .into(),
    ))
}

#[cfg(target_os = "windows")]
impl OcrEngine for WindowsOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::WindowsOcr
    }

    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
        let orig_w = image.width();
        let orig_h = image.height();
        if orig_w == 0 || orig_h == 0 {
            return Ok(OcrResult {
                image_width: orig_w,
                image_height: orig_h,
                backend: OcrBackendKind::WindowsOcr,
                lines: Vec::new(),
            });
        }

        let _ro = RoInitGuard::acquire();
        let engine = create_win_ocr_engine(&options.languages)?;
        let engine_lang = engine
            .RecognizerLanguage()
            .ok()
            .and_then(|l| l.LanguageTag().ok())
            .map(|s| s.to_string());

        let max_dim = WinOcrEngine::MaxImageDimension().unwrap_or(2600).max(256);
        let (dst_w, dst_h, bgra) = prepare_bgra_for_winrt(image.as_bytes(), orig_w, orig_h, max_dim);
        let scale_x = orig_w as f32 / dst_w as f32;
        let scale_y = orig_h as f32 / dst_h as f32;

        let writer = DataWriter::new()
            .map_err(|e| OcrError::InferenceFailed(format!("DataWriter::new failed: {e}")))?;
        writer
            .WriteBytes(&bgra)
            .map_err(|e| OcrError::InferenceFailed(format!("DataWriter::WriteBytes failed: {e}")))?;
        let buffer = writer.DetachBuffer().map_err(|e| {
            OcrError::InferenceFailed(format!("DataWriter::DetachBuffer failed: {e}"))
        })?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            dst_w as i32,
            dst_h as i32,
            BitmapAlphaMode::Ignore,
        )
        .map_err(|e| {
            OcrError::InferenceFailed(format!("SoftwareBitmap creation failed: {e}"))
        })?;

        let win_result = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| OcrError::InferenceFailed(format!("OcrEngine::RecognizeAsync failed: {e}")))?
            .join()
            .map_err(|e| OcrError::InferenceFailed(format!("Windows OCR failed: {e}")))?;

        let win_lines = win_result
            .Lines()
            .map_err(|e| OcrError::InferenceFailed(format!("OcrResult::Lines failed: {e}")))?;

        let mut lines = Vec::new();
        for win_line in win_lines {
            let Ok(win_words) = win_line.Words() else {
                continue;
            };
            let mut words = Vec::new();
            let mut word_texts = Vec::new();
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;

            for win_word in win_words {
                let Ok(w_text) = win_word.Text() else {
                    continue;
                };
                let text = w_text.to_string();
                if text.is_empty() {
                    continue;
                }
                let Ok(r) = win_word.BoundingRect() else {
                    continue;
                };
                let x = (r.X * scale_x).clamp(0.0, orig_w as f32);
                let y = (r.Y * scale_y).clamp(0.0, orig_h as f32);
                let w = (r.Width * scale_x).max(1.0);
                let h = (r.Height * scale_y).max(1.0);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
                word_texts.push(text.clone());
                words.push(OcrWord {
                    text,
                    bounds: Rect::new(x, y, w, h),
                    confidence: 0.95,
                });
            }

            if words.is_empty() {
                continue;
            }
            let text = join_ocr_words(&word_texts);
            if text.trim().is_empty() {
                continue;
            }
            let bounds = Rect::new(
                min_x,
                min_y,
                (max_x - min_x).max(1.0),
                (max_y - min_y).max(1.0),
            );
            lines.push(OcrLine {
                text,
                confidence: 0.95,
                quad: Quad::from_rect(bounds),
                bounds,
                words,
                language: engine_lang.clone(),
            });
        }

        sort_lines_reading_order(&mut lines);
        Ok(OcrResult {
            image_width: orig_w,
            image_height: orig_h,
            backend: OcrBackendKind::WindowsOcr,
            lines,
        })
    }
}

/// Picks the best installed Windows OCR BCP-47 language tag matching `preferred` hints.
#[cfg(any(target_os = "windows", test))]
fn select_best_language_tag<'a>(preferred: &[String], available: &'a [String]) -> Option<&'a str> {
    if available.is_empty() {
        return None;
    }
    for hint in preferred {
        let hint_norm = hint.trim().to_ascii_lowercase();
        if hint_norm.is_empty() {
            continue;
        }
        // 1. Exact tag match (e.g. `en-US` == `en-US`).
        if let Some(exact) = available
            .iter()
            .find(|tag| tag.eq_ignore_ascii_case(&hint_norm))
        {
            return Some(exact.as_str());
        }
        // 2. Prefix match (e.g. `zh-Hans` matches `zh-Hans-CN`).
        if let Some(prefixed) = available.iter().find(|tag| {
            let t = tag.to_ascii_lowercase();
            t.starts_with(&hint_norm)
                && t.as_bytes().get(hint_norm.len()) == Some(&b'-')
        }) {
            return Some(prefixed.as_str());
        }
        // 3. Primary subtag match (e.g. `zh-Hans` matches `zh-CN`, `en-US` matches `en-GB`).
        let primary = hint_norm.split('-').next().unwrap_or("");
        if !primary.is_empty()
            && let Some(by_primary) = available.iter().find(|tag| {
                tag.split('-')
                    .next()
                    .is_some_and(|p| p.eq_ignore_ascii_case(primary))
            })
        {
            return Some(by_primary.as_str());
        }
    }
    None
}

/// Converts RGBA8 pixels to BGRA8 for `Windows.Media.Ocr`, proportionally downscaling when either
/// dimension exceeds `max_dim` (WinRT `OcrEngine::MaxImageDimension`, typically 2600px).
#[cfg(any(target_os = "windows", test))]
fn prepare_bgra_for_winrt(rgba: &[u8], width: u32, height: u32, max_dim: u32) -> (u32, u32, Vec<u8>) {
    let max_dim = max_dim.max(1);
    if width <= max_dim && height <= max_dim {
        let mut bgra = vec![0u8; rgba.len()];
        for (src, dst) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
        {
            *dst = [src[2], src[1], src[0], 255];
        }
        return (width, height, bgra);
    }

    let scale = (max_dim as f64 / width.max(height) as f64).min(1.0);
    let dst_w = ((width as f64 * scale).round() as u32).clamp(1, max_dim);
    let dst_h = ((height as f64 * scale).round() as u32).clamp(1, max_dim);
    let mut bgra = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    // Fast box-averaged downscale directly into opaque BGRA8.
    let src_w = width as usize;
    let src_h = height as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    for dy in 0..dh {
        let sy0 = (dy * src_h) / dh;
        let sy1 = (((dy + 1) * src_h) / dh).max(sy0 + 1).min(src_h);
        for dx in 0..dw {
            let sx0 = (dx * src_w) / dw;
            let sx1 = (((dx + 1) * src_w) / dw).max(sx0 + 1).min(src_w);
            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut count = 0u32;
            for sy in sy0..sy1 {
                let row = sy * src_w * 4;
                for sx in sx0..sx1 {
                    let off = row + sx * 4;
                    sum_r += u32::from(rgba[off]);
                    sum_g += u32::from(rgba[off + 1]);
                    sum_b += u32::from(rgba[off + 2]);
                    count += 1;
                }
            }
            let out_off = (dy * dw + dx) * 4;
            let half = count / 2;
            bgra[out_off] = ((sum_b + half) / count) as u8;
            bgra[out_off + 1] = ((sum_g + half) / count) as u8;
            bgra[out_off + 2] = ((sum_r + half) / count) as u8;
            bgra[out_off + 3] = 255;
        }
    }

    (dst_w, dst_h, bgra)
}

/// Joins WinRT `OcrWord` tokens into a natural line string.
///
/// `Windows.Media.Ocr` emits each CJK ideograph as an individual word, so naive space-joining
/// produces `"你 好 世 界"`. We omit spaces when both adjacent tokens end/start with CJK
/// characters (or CJK punctuation), while preserving spaces between Latin/ASCII words.
#[cfg(any(target_os = "windows", test))]
fn join_ocr_words(words: &[String]) -> String {
    let mut out = String::new();
    let mut prev_cjk = false;
    for word in words {
        if word.is_empty() {
            continue;
        }
        let first_cjk = word.chars().next().is_some_and(is_cjk_char);
        let last_cjk = word.chars().next_back().is_some_and(is_cjk_char);
        if !out.is_empty() && !(prev_cjk && first_cjk) {
            out.push(' ');
        }
        out.push_str(word);
        prev_cjk = last_cjk;
    }
    out
}

#[cfg(any(target_os = "windows", test))]
fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK symbols & punctuation
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFF00..=0xFFEF // Halfwidth & Fullwidth Forms
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_cjk_words_without_spurious_spaces_while_preserving_latin() {
        let cjk = vec!["你".into(), "好".into(), "世".into(), "界".into()];
        assert_eq!(join_ocr_words(&cjk), "你好世界");

        let mixed = vec![
            "使".into(),
            "用".into(),
            "Rust".into(),
            "and".into(),
            "Windows".into(),
            "引".into(),
            "擎".into(),
        ];
        assert_eq!(join_ocr_words(&mixed), "使用 Rust and Windows 引擎");
    }

    #[test]
    fn selects_best_matching_language_tag() {
        let installed = vec!["en-US".into(), "zh-Hans-CN".into(), "ja".into()];
        assert_eq!(
            select_best_language_tag(&["zh-Hans".into(), "en-US".into()], &installed),
            Some("zh-Hans-CN")
        );
        assert_eq!(
            select_best_language_tag(&["en-GB".into()], &installed),
            Some("en-US")
        );
        assert_eq!(
            select_best_language_tag(&["fr-FR".into()], &installed),
            None
        );
    }

    #[test]
    fn prepares_bgra_and_downscales_oversized_images() {
        // 2x1 RGBA -> BGRA swap without scaling
        let rgba = [10u8, 20, 30, 128, 40, 50, 60, 255];
        let (w, h, bgra) = prepare_bgra_for_winrt(&rgba, 2, 1, 2600);
        assert_eq!((w, h), (2, 1));
        assert_eq!(bgra, vec![30, 20, 10, 255, 60, 50, 40, 255]);

        // 4x2 solid RGBA downscaled to max_dim=2 -> 2x1 BGRA
        let solid: Vec<u8> = [100u8, 150, 200, 255].repeat(8);
        let (dw, dh, small) = prepare_bgra_for_winrt(&solid, 4, 2, 2);
        assert_eq!((dw, dh), (2, 1));
        assert_eq!(small, vec![200, 150, 100, 255, 200, 150, 100, 255]);
    }
}
