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
}
