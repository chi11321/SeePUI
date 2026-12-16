#[cfg(not(feature = "xcap-backend"))]
use seepui_core::RgbaColor;
use seepui_core::{Rect, RgbaImage};

use crate::backend::CaptureError;
use crate::backend::{MonitorInfo, Result, ScreenCapturer, WindowTarget};

/// Returns whether the process currently holds macOS Screen Recording permission.
pub fn has_screen_capture_permission() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

/// Prompts macOS to register the app in Privacy & Security -> Screen Recording.
pub fn request_screen_capture_permission() -> bool {
    objc2_core_graphics::CGRequestScreenCaptureAccess()
}

/// macOS screen capture backend.
///
/// Checks `CGPreflightScreenCaptureAccess()` before capturing so macOS does not silently return
/// a wallpaper-only image with all desktop application windows stripped out, enumerates visible
/// application windows via a single `CGWindowListCopyWindowInfo` call, and captures regions
/// directly via native `capture_region` without capturing the full Retina display.
#[derive(Debug, Default)]
pub struct MacOsCapturer;

impl ScreenCapturer for MacOsCapturer {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>> {
        #[cfg(feature = "xcap-backend")]
        {
            crate::platform::generic::xcap_list_monitors()
        }
        #[cfg(not(feature = "xcap-backend"))]
        Ok(vec![MonitorInfo {
            id: 0,
            name: "Main Display (Stub)".into(),
            bounds: Rect::new(0.0, 0.0, 1440.0, 900.0),
            scale_factor: 2.0,
            is_primary: true,
        }])
    }

    fn list_windows(&self) -> Result<Vec<WindowTarget>> {
        if !has_screen_capture_permission() {
            return Ok(Vec::new());
        }
        Ok(macos_list_windows())
    }

    fn capture_monitor(&self, monitor_id: u32) -> Result<RgbaImage> {
        #[cfg(feature = "xcap-backend")]
        {
            if !has_screen_capture_permission() {
                let _ = request_screen_capture_permission();
                return Err(CaptureError::PermissionDenied(
                    "missing macOS Screen Recording permission".into(),
                ));
            }
            if let Ok(img) = macos_fast_capture_monitor(monitor_id) {
                return Ok(img);
            }
            crate::platform::generic::xcap_capture_monitor(monitor_id)
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            if monitor_id != 0 {
                return Err(CaptureError::TargetNotFound(format!(
                    "monitor {monitor_id} not found (enable `xcap-backend` or wire CoreGraphics)"
                )));
            }
            Ok(RgbaImage::filled(1440, 900, RgbaColor::rgb(28, 32, 42)))
        }
    }

    fn capture_monitor_with_options(&self, monitor_id: u32, hdr: bool) -> Result<RgbaImage> {
        if hdr {
            if !has_screen_capture_permission() {
                let _ = request_screen_capture_permission();
                return Err(CaptureError::PermissionDenied(
                    "missing macOS Screen Recording permission".into(),
                ));
            }
            if let Ok(Some(img)) = crate::platform::macos_hdr::try_capture_monitor_hdr(monitor_id) {
                return Ok(img);
            }
        }
        self.capture_monitor(monitor_id)
    }

    fn capture_region(&self, monitor_id: u32, region: Rect) -> Result<RgbaImage> {
        #[cfg(feature = "xcap-backend")]
        {
            if !has_screen_capture_permission() {
                return Err(CaptureError::PermissionDenied(
                    "missing macOS Screen Recording permission".into(),
                ));
            }
            crate::platform::generic::xcap_capture_region(monitor_id, region)
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            let full = self.capture_monitor(monitor_id)?;
            Ok(full.crop(region)?)
        }
    }
}

/// Fast single-call macOS window enumeration via `CGWindowListCopyWindowInfo`.
///
/// Strictly filters to on-screen, visible (`alpha > 0.01`), application window layers
/// (`0` normal, `3` floating panel, `8` modal sheet/panel) excluding our own process and
/// system chrome, preserving front-to-back z-order and `owner_pid`.
fn macos_list_windows() -> Vec<WindowTarget> {
    use std::ffi::c_void;

    use objc2_core_foundation::{CFDictionary, CFNumber, CFNumberType, CFString, CGRect};
    use objc2_core_graphics::{
        CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
        kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowNumber,
        kCGWindowOwnerName, kCGWindowOwnerPID,
    };

    const IGNORED_APPS: &[&str] = &[
        "Window Server",
        "Dock",
        "DockHelper",
        "Control Center",
        "SystemUIServer",
        "Notification Center",
        "Wallpaper",
        "WindowManager",
        "Spotlight",
        "loginwindow",
        "ScreenCapture",
        "AutoFill",
        "OSDUIHelper",
        "TextInputMenuAgent",
        "TextInputSwitcher",
        "CoreServicesUIAgent",
    ];

    let current_pid = std::process::id() as i64;
    let Some(cf_array) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) else {
        return Vec::new();
    };

    let count = cf_array.count();
    let mut out = Vec::with_capacity(count.max(0) as usize);

    for idx in 0..count {
        let dict_ptr = unsafe { cf_array.value_at_index(idx) }.cast::<CFDictionary>();
        if dict_ptr.is_null() {
            continue;
        }
        let dict = unsafe { &*dict_ptr };

        // Snap normal desktop windows (0), floating app palettes (3), and modal panels (8),
        // skipping Dock (20), Menu Bar (24), Status Items (25), and ScreenSaver layers.
        let layer = dict_i64(dict, unsafe { kCGWindowLayer }).unwrap_or(-1);
        if !matches!(layer, 0 | 3 | 8) {
            continue;
        }

        let alpha = dict_f64(dict, unsafe { kCGWindowAlpha }).unwrap_or(1.0);
        if alpha <= 0.01 {
            continue;
        }

        let pid = dict_i64(dict, unsafe { kCGWindowOwnerPID }).unwrap_or(-1);
        if pid == current_pid {
            continue;
        }

        let Some(bounds_dict_ptr) = dict_raw_value(dict, unsafe { kCGWindowBounds }) else {
            continue;
        };
        let bounds_dict = unsafe { &*bounds_dict_ptr.cast::<CFDictionary>() };
        let mut cg_rect = CGRect::ZERO;
        let ok = unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut cg_rect) };
        if !ok || cg_rect.size.width < 32.0 || cg_rect.size.height < 32.0 {
            continue;
        }

        let app_name = dict_string(dict, unsafe { kCGWindowOwnerName }).unwrap_or_default();
        let title = dict_string(dict, unsafe { kCGWindowName }).unwrap_or_default();

        if app_name.eq_ignore_ascii_case("seepui")
            || app_name.eq_ignore_ascii_case("seepui-app")
            || title == "SeePUI Capture"
            || title == "SeePUI Toolbar"
            || IGNORED_APPS
                .iter()
                .any(|ignored| app_name.eq_ignore_ascii_case(ignored))
            || (app_name.eq_ignore_ascii_case("Finder") && title.is_empty())
        {
            continue;
        }

        let id = dict_i64(dict, unsafe { kCGWindowNumber }).unwrap_or(0) as u64;
        out.push(WindowTarget {
            id,
            owner_pid: pid.max(0) as i32,
            title,
            app_name,
            bounds: Rect::new(
                cg_rect.origin.x as f32,
                cg_rect.origin.y as f32,
                cg_rect.size.width as f32,
                cg_rect.size.height as f32,
            ),
            z_order: idx as i32,
        });
    }

    return out;

    fn dict_raw_value(dict: &CFDictionary, key: &CFString) -> Option<*const c_void> {
        let key_ptr: *const c_void = (key as *const CFString).cast();
        let val = unsafe { dict.value(key_ptr) };
        (!val.is_null()).then_some(val)
    }

    fn dict_i64(dict: &CFDictionary, key: &CFString) -> Option<i64> {
        let val_ptr = dict_raw_value(dict, key)?;
        let num = unsafe { &*val_ptr.cast::<CFNumber>() };
        let mut out: i64 = 0;
        let ok = unsafe {
            num.value(
                CFNumberType::SInt64Type,
                (&mut out as *mut i64).cast::<c_void>(),
            )
        };
        ok.then_some(out)
    }

    fn dict_f64(dict: &CFDictionary, key: &CFString) -> Option<f64> {
        let val_ptr = dict_raw_value(dict, key)?;
        let num = unsafe { &*val_ptr.cast::<CFNumber>() };
        let mut out: f64 = 0.0;
        let ok = unsafe {
            num.value(
                CFNumberType::Float64Type,
                (&mut out as *mut f64).cast::<c_void>(),
            )
        };
        ok.then_some(out)
    }

    fn dict_string(dict: &CFDictionary, key: &CFString) -> Option<String> {
        let val_ptr = dict_raw_value(dict, key)?;
        let cf_str = unsafe { &*val_ptr.cast::<CFString>() };
        Some(cf_str.to_string())
    }
}

/// Fast single-pass macOS display capture using CoreGraphics directly (`CGDisplayCreateImage`
/// with rotated-display fallback to `CGWindowListCreateImage`) and multi-threaded BGRA->RGBA
/// conversion, avoiding `xcap` double-copy and single-threaded channel swaps.
#[cfg(feature = "xcap-backend")]
#[allow(deprecated)]
fn macos_fast_capture_monitor(monitor_id: u32) -> Result<RgbaImage> {
    use objc2_core_foundation::CGRect;
    use objc2_core_graphics::{
        CGDataProvider, CGDisplayBounds, CGDisplayCreateImage, CGImage, CGWindowImageOption,
        CGWindowListCreateImage, CGWindowListOption,
    };

    objc2::rc::autoreleasepool(|_| {
        let bounds: CGRect = CGDisplayBounds(monitor_id);
        let bw = bounds.size.width;
        let bh = bounds.size.height;
        if bw <= 0.0 || bh <= 0.0 {
            return Err(CaptureError::TargetNotFound(format!(
                "display {monitor_id} has empty bounds"
            )));
        }
        let aspect = bw / bh;
        let image = CGDisplayCreateImage(monitor_id)
            .filter(|img| {
                let h = CGImage::height(Some(img));
                h > 0 && ((CGImage::width(Some(img)) as f64 / h as f64) - aspect).abs() < 0.01
            })
            .or_else(|| {
                CGWindowListCreateImage(
                    bounds,
                    CGWindowListOption::OptionOnScreenOnly,
                    0,
                    CGWindowImageOption::Default,
                )
            })
            .ok_or_else(|| {
                CaptureError::BackendUnavailable(format!(
                    "CoreGraphics returned no image for display {monitor_id}"
                ))
            })?;

        let width = CGImage::width(Some(&image));
        let height = CGImage::height(Some(&image));
        let stride = CGImage::bytes_per_row(Some(&image));
        let bpp = CGImage::bits_per_pixel(Some(&image));
        if width == 0 || height == 0 || bpp != 32 || stride < width * 4 {
            return Err(CaptureError::BackendUnavailable(format!(
                "unexpected CGImage layout {width}x{height} bpp={bpp} stride={stride}"
            )));
        }
        let provider = CGImage::data_provider(Some(&image)).ok_or_else(|| {
            CaptureError::BackendUnavailable("CGImage has no data provider".into())
        })?;
        let data = CGDataProvider::data(Some(&provider))
            .ok_or_else(|| CaptureError::BackendUnavailable("CGImage has no data".into()))?;
        let len = data.length() as usize;
        if len < (height - 1) * stride + width * 4 {
            return Err(CaptureError::BackendUnavailable(format!(
                "CGImage buffer too short: {len} bytes for {width}x{height}"
            )));
        }
        // SAFETY: `data` owns `len` bytes for the duration of this borrow.
        let raw = unsafe { std::slice::from_raw_parts(data.byte_ptr(), len) };

        let mut pixels = vec![0u8; width * height * 4];
        bgra_to_rgba_parallel(raw, &mut pixels, width, height, stride);
        RgbaImage::from_raw(width as u32, height as u32, pixels)
            .map_err(|e| CaptureError::BackendUnavailable(e.to_string()))
    })
}

/// Single-pass macOS sub-region capture via `CGWindowListCreateImage`, borrowing `CGDataProvider`
/// directly and cropping + swapping BGRA->RGBA into ONE exact-sized output buffer (eliminating
/// `xcap`'s `CFData::to_vec()` + full-region RGBA + `raw.crop()` triple copy at 33 FPS).
#[cfg(feature = "xcap-backend")]
#[allow(deprecated)]
pub(crate) fn macos_fast_capture_cg_rect(
    cg_rect: objc2_core_foundation::CGRect,
    sub_crop: Option<Rect>,
) -> Result<RgbaImage> {
    use objc2_core_graphics::{
        CGDataProvider, CGImage, CGWindowImageOption, CGWindowListCreateImage, CGWindowListOption,
    };

    objc2::rc::autoreleasepool(|_| {
        let image = CGWindowListCreateImage(
            cg_rect,
            CGWindowListOption::OptionOnScreenOnly,
            0,
            CGWindowImageOption::Default,
        )
        .ok_or_else(|| {
            CaptureError::PermissionDenied("CoreGraphics returned no image for region".into())
        })?;

        let width = CGImage::width(Some(&image));
        let height = CGImage::height(Some(&image));
        let stride = CGImage::bytes_per_row(Some(&image));
        let bpp = CGImage::bits_per_pixel(Some(&image));
        if width == 0 || height == 0 || bpp != 32 || stride < width * 4 {
            return Err(CaptureError::BackendUnavailable(format!(
                "unexpected CGImage region layout {width}x{height} bpp={bpp} stride={stride}"
            )));
        }
        let provider = CGImage::data_provider(Some(&image)).ok_or_else(|| {
            CaptureError::BackendUnavailable("CGImage has no data provider".into())
        })?;
        let data = CGDataProvider::data(Some(&provider))
            .ok_or_else(|| CaptureError::BackendUnavailable("CGImage has no data".into()))?;
        let len = data.length() as usize;
        if len < (height - 1) * stride + width * 4 {
            return Err(CaptureError::BackendUnavailable(format!(
                "CGImage region buffer too short: {len} bytes for {width}x{height}"
            )));
        }
        // SAFETY: `data` owns `len` bytes for the duration of this borrow.
        let raw = unsafe { std::slice::from_raw_parts(data.byte_ptr(), len) };

        let (x0, y0, out_w, out_h) = if let Some(sub) = sub_crop {
            let sx = (sub.x.floor() as isize).clamp(0, width.saturating_sub(1) as isize) as usize;
            let sy = (sub.y.floor() as isize).clamp(0, height.saturating_sub(1) as isize) as usize;
            let sw = (sub.width.round().max(1.0) as usize).min(width.saturating_sub(sx));
            let sh = (sub.height.round().max(1.0) as usize).min(height.saturating_sub(sy));
            if sw > 0 && sh > 0 {
                (sx, sy, sw, sh)
            } else {
                (0, 0, width, height)
            }
        } else {
            (0, 0, width, height)
        };

        let mut pixels = vec![0u8; out_w * out_h * 4];
        let src_offset = y0 * stride + x0 * 4;
        bgra_to_rgba_parallel(&raw[src_offset..], &mut pixels, out_w, out_h, stride);
        RgbaImage::from_raw(out_w as u32, out_h as u32, pixels)
            .map_err(|e| CaptureError::BackendUnavailable(e.to_string()))
    })
}

/// Computes the global macOS CoreGraphics logical `CGRect` for a monitor-local logical rectangle.
#[cfg(feature = "xcap-backend")]
pub(crate) fn macos_monitor_subrect_cg(
    monitor_id: u32,
    lx: u32,
    ly: u32,
    lw: u32,
    lh: u32,
) -> Option<objc2_core_foundation::CGRect> {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_core_graphics::CGDisplayBounds;

    let bounds = CGDisplayBounds(monitor_id);
    if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
        return None;
    }
    Some(CGRect::new(
        CGPoint::new(bounds.origin.x + f64::from(lx), bounds.origin.y + f64::from(ly)),
        CGSize::new(f64::from(lw), f64::from(lh)),
    ))
}

#[cfg(feature = "xcap-backend")]
fn bgra_to_rgba_parallel(src: &[u8], dst: &mut [u8], width: usize, height: usize, stride: usize) {
    let row_bytes = width * 4;
    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .clamp(2, 8)
        .min(height);
    if threads <= 1 || row_bytes * height < 1024 * 1024 {
        for (row, out) in dst.chunks_mut(row_bytes).enumerate() {
            swap_bgra_row(&src[row * stride..row * stride + row_bytes], out);
        }
        return;
    }
    let band_rows = height.div_ceil(threads);
    std::thread::scope(|scope| {
        for (band, out) in dst.chunks_mut(band_rows * row_bytes).enumerate() {
            let first_row = band * band_rows;
            scope.spawn(move || {
                for (row, out_row) in out.chunks_mut(row_bytes).enumerate() {
                    let at = (first_row + row) * stride;
                    swap_bgra_row(&src[at..at + row_bytes], out_row);
                }
            });
        }
    });
}

#[cfg(feature = "xcap-backend")]
#[inline]
fn swap_bgra_row(src: &[u8], dst: &mut [u8]) {
    for (from, to) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        to[0] = from[2];
        to[1] = from[1];
        to[2] = from[0];
        to[3] = from[3];
    }
}

#[cfg(all(test, feature = "xcap-backend"))]
mod fast_capture_tests {
    use super::bgra_to_rgba_parallel;

    #[test]
    fn converts_strided_bgra_rows_to_rgba() {
        let src = [
            1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 0, 0, 0, 0, 0, //
            7, 8, 9, 255, 10, 11, 12, 255, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut dst = vec![0u8; 16];
        bgra_to_rgba_parallel(&src, &mut dst, 2, 2, 16);
        assert_eq!(
            dst,
            [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]
        );
    }
}
