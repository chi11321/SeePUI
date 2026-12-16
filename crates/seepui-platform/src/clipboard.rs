use seepui_core::RgbaImage;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClipboardError {
    #[error("clipboard unavailable: {0}")]
    Unavailable(String),
    #[error("core error: {0}")]
    Core(#[from] seepui_core::CoreError),
}

/// Cross-platform clipboard abstraction for screenshots and OCR/translated text.
///
/// Enable `os-clipboard` to back this with `arboard`, or use CPUI's built-in `Ui::copy_image`
/// inside active windows.
#[derive(Debug, Default)]
pub struct ClipboardService;

impl ClipboardService {
    pub fn copy_text(&self, text: &str) -> Result<(), ClipboardError> {
        #[cfg(feature = "os-clipboard")]
        {
            let mut cb = arboard::Clipboard::new()
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            cb.set_text(text.to_owned())
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            Ok(())
        }
        #[cfg(not(feature = "os-clipboard"))]
        {
            let _ = text;
            Ok(())
        }
    }

    /// Writes pre-encoded PNG bytes directly to the macOS pasteboard as `NSPasteboardTypePNG`
    /// inside an explicit autorelease pool, bypassing `NSBitmapImageRep` -> uncompressed
    /// `TIFFRepresentation` roundtrips that otherwise allocate 2x full uncompressed RGBA buffers
    /// (e.g. +320 MB on a tall scrolling screenshot).
    pub fn copy_png_bytes(&self, png: &[u8]) -> Result<(), ClipboardError> {
        #[cfg(target_os = "macos")]
        {
            if png.is_empty() {
                return Err(ClipboardError::Unavailable("empty PNG payload".into()));
            }
            use objc2::rc::autoreleasepool;
            use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};
            use objc2_foundation::NSData;

            let ok = autoreleasepool(|_| {
                let pb = NSPasteboard::generalPasteboard();
                pb.clearContents();
                let data = NSData::with_bytes(png);
                unsafe { pb.setData_forType(Some(&data), NSPasteboardTypePNG) }
            });
            if ok {
                return Ok(());
            }
            Err(ClipboardError::Unavailable(
                "NSPasteboard failed to store PNG data".into(),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = png;
            Err(ClipboardError::Unavailable(
                "direct PNG clipboard write is macOS-only".into(),
            ))
        }
    }

    /// Writes pre-encoded PNG bytes directly to the system clipboard, pairing them with a
    /// tone-mapped 8-bit SDR `CF_DIBV5` bitmap on Windows so HDR-aware apps receive the true
    /// 16-bit `PNG` payload while legacy/SDR apps paste clean tone-mapped colors instead of raw PQ.
    pub fn copy_png_with_sdr_fallback(
        &self,
        png: &[u8],
        sdr_fallback: Option<&RgbaImage>,
    ) -> Result<(), ClipboardError> {
        #[cfg(target_os = "macos")]
        {
            let _ = sdr_fallback;
            self.copy_png_bytes(png)
        }
        #[cfg(target_os = "windows")]
        {
            if png.is_empty() {
                return Err(ClipboardError::Unavailable("empty PNG payload".into()));
            }
            let Some(sdr) = sdr_fallback else {
                return Err(ClipboardError::Unavailable(
                    "missing SDR fallback for Windows clipboard".into(),
                ));
            };
            windows_copy_png_and_dibv5(png, sdr)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (png, sdr_fallback);
            Err(ClipboardError::Unavailable(
                "direct PNG+SDR clipboard write is macOS/Windows-only".into(),
            ))
        }
    }

    pub fn copy_image(&self, image: &RgbaImage) -> Result<(), ClipboardError> {
        #[cfg(feature = "os-clipboard")]
        {
            let mut cb = arboard::Clipboard::new()
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            let data = arboard::ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: std::borrow::Cow::Borrowed(image.as_bytes()),
            };
            cb.set_image(data)
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            Ok(())
        }
        #[cfg(not(feature = "os-clipboard"))]
        {
            let _ = image;
            Ok(())
        }
    }

    pub fn read_image(&self) -> Result<Option<RgbaImage>, ClipboardError> {
        #[cfg(feature = "os-clipboard")]
        {
            let mut cb = arboard::Clipboard::new()
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            match cb.get_image() {
                Ok(img) => Ok(Some(RgbaImage::from_raw(
                    img.width as u32,
                    img.height as u32,
                    img.bytes.into_owned(),
                )?)),
                Err(_) => Ok(None),
            }
        }
        #[cfg(not(feature = "os-clipboard"))]
        {
            Ok(None)
        }
    }

    /// Reads plain text from the system clipboard. Returns `Ok(None)` when the clipboard has
    /// no text payload (e.g. it holds an image instead).
    pub fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        #[cfg(feature = "os-clipboard")]
        {
            let mut cb = arboard::Clipboard::new()
                .map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
            match cb.get_text() {
                Ok(text) if !text.trim().is_empty() => Ok(Some(text)),
                Ok(_) => Ok(None),
                Err(_) => Ok(None),
            }
        }
        #[cfg(not(feature = "os-clipboard"))]
        {
            Ok(None)
        }
    }
}

#[cfg(target_os = "windows")]
fn windows_copy_png_and_dibv5(png: &[u8], sdr: &RgbaImage) -> Result<(), ClipboardError> {
    use std::mem::size_of;

    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::Graphics::Gdi::{BI_BITFIELDS, BITMAPV5HEADER};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::core::w;

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    unsafe fn put_clipboard_bytes(format: u32, bytes: &[u8]) -> bool {
        let Ok(hmem) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }) else {
            return false;
        };
        let ptr = unsafe { GlobalLock(hmem) }.cast::<u8>();
        if ptr.is_null() {
            unsafe {
                let _ = GlobalFree(Some(hmem));
            }
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(hmem);
        }
        if unsafe { SetClipboardData(format, Some(HANDLE(hmem.0))) }.is_err() {
            unsafe {
                let _ = GlobalFree(Some(hmem));
            }
            return false;
        }
        true
    }

    // Build a top-down 32-bit BGRA BITMAPV5HEADER DIB from the tone-mapped SDR RGBA pixels.
    const CF_DIBV5: u32 = 17;
    const LCS_SRGB: u32 = 0x7352_4742; // 'sRGB'
    let width = sdr.width();
    let height = sdr.height();
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| ClipboardError::Unavailable("clipboard bitmap dimensions overflow".into()))?;
    let header_size = size_of::<BITMAPV5HEADER>();
    let mut dib = Vec::with_capacity(header_size + pixel_bytes);
    let header = BITMAPV5HEADER {
        bV5Size: header_size as u32,
        bV5Width: width as i32,
        bV5Height: -(height as i32), // top-down DIB
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: u32::try_from(pixel_bytes).unwrap_or(0),
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        bV5CSType: LCS_SRGB,
        ..Default::default()
    };
    let header_bytes =
        unsafe { std::slice::from_raw_parts((&header as *const BITMAPV5HEADER).cast::<u8>(), header_size) };
    dib.extend_from_slice(header_bytes);
    for px in sdr.as_bytes().as_chunks::<4>().0 {
        dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }

    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    unsafe {
        OpenClipboard(None)
            .map_err(|e| ClipboardError::Unavailable(format!("OpenClipboard failed: {e}")))?;
    }
    let _guard = ClipboardGuard;
    unsafe {
        EmptyClipboard()
            .map_err(|e| ClipboardError::Unavailable(format!("EmptyClipboard failed: {e}")))?;
    }
    let png_ok = png_format != 0 && unsafe { put_clipboard_bytes(png_format, png) };
    let dib_ok = unsafe { put_clipboard_bytes(CF_DIBV5, &dib) };
    if png_ok || dib_ok {
        Ok(())
    } else {
        Err(ClipboardError::Unavailable(
            "SetClipboardData failed for PNG and CF_DIBV5".into(),
        ))
    }
}
