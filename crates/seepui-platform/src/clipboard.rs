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
            return Ok(());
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
            return Err(ClipboardError::Unavailable(
                "NSPasteboard failed to store PNG data".into(),
            ));
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = png;
            Err(ClipboardError::Unavailable(
                "direct PNG clipboard write is macOS-only".into(),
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
            return Ok(());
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
