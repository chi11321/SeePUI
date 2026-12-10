//! Leak-free single-pass Win32 GDI sub-region capture for high-FPS live scroll capture.
//!
//! `xcap 0.9.11`'s `gdi::capture_monitor` selects an `HBITMAP` into a compatible DC without
//! restoring the previous GDI object before calling `DeleteObject(h_bitmap)`, which can leak
//! GDI bitmap memory at 33 FPS during long scrolling captures. This helper restores the original
//! GDI object before deletion, guarantees deterministic RAII cleanup on every exit path, and
//! performs an in-place BGRA->RGBA conversion directly in one output buffer.

use std::mem::size_of;

use seepui_core::RgbaImage;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};

use crate::backend::{CaptureError, Result};

struct ScreenDc(HDC);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemoryDc(HDC);
impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct OwnedBitmap(HBITMAP);
impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }
}

struct SelectedObjectGuard {
    hdc: HDC,
    prev: HGDIOBJ,
}
impl Drop for SelectedObjectGuard {
    fn drop(&mut self) {
        if !self.hdc.is_invalid() && !self.prev.is_invalid() {
            unsafe {
                let _ = SelectObject(self.hdc, self.prev);
            }
        }
    }
}

/// Captures a physical desktop rectangle `(abs_x, abs_y, width, height)` in a single pass with
/// deterministic GDI handle cleanup (zero `HBITMAP` leak).
pub(crate) fn windows_fast_capture_region(
    abs_x: i32,
    abs_y: i32,
    width: i32,
    height: i32,
) -> Result<RgbaImage> {
    if width <= 0 || height <= 0 {
        return Err(CaptureError::BackendUnavailable(
            "empty Windows capture region".into(),
        ));
    }

    let w = width as usize;
    let h = height as usize;
    let buffer_size = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| CaptureError::BackendUnavailable("Windows capture buffer overflow".into()))?;
    let bi_size_image = u32::try_from(buffer_size)
        .map_err(|_| CaptureError::BackendUnavailable("Windows capture exceeds 4 GiB".into()))?;

    unsafe {
        let hdc_screen = ScreenDc(GetDC(None));
        if hdc_screen.0.is_invalid() {
            return Err(CaptureError::BackendUnavailable(
                "GetDC(None) returned invalid handle".into(),
            ));
        }

        let hdc_mem = MemoryDc(CreateCompatibleDC(Some(hdc_screen.0)));
        if hdc_mem.0.is_invalid() {
            return Err(CaptureError::BackendUnavailable(
                "CreateCompatibleDC failed".into(),
            ));
        }

        let hbm = OwnedBitmap(CreateCompatibleBitmap(hdc_screen.0, width, height));
        if hbm.0.is_invalid() {
            return Err(CaptureError::BackendUnavailable(
                "CreateCompatibleBitmap failed".into(),
            ));
        }

        // Scope `SelectObject` so `hbm` is ALWAYS deselected BEFORE `OwnedBitmap::drop` calls `DeleteObject`.
        {
            let prev = SelectObject(hdc_mem.0, hbm.0.into());
            if prev.is_invalid() {
                return Err(CaptureError::BackendUnavailable(
                    "SelectObject failed".into(),
                ));
            }
            let _restore_guard = SelectedObjectGuard {
                hdc: hdc_mem.0,
                prev,
            };
            BitBlt(
                hdc_mem.0,
                0,
                0,
                width,
                height,
                Some(hdc_screen.0),
                abs_x,
                abs_y,
                SRCCOPY,
            )
            .map_err(|e| CaptureError::BackendUnavailable(format!("BitBlt failed: {e}")))?;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: bi_size_image,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; buffer_size];
        let lines = GetDIBits(
            hdc_mem.0,
            hbm.0,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            return Err(CaptureError::BackendUnavailable("GetDIBits failed".into()));
        }

        // Convert BGRA -> opaque RGBA in-place (desktop GDI captures may leave alpha as 0).
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        RgbaImage::from_raw(width as u32, height as u32, pixels)
            .map_err(|e| CaptureError::BackendUnavailable(e.to_string()))
    }
}
