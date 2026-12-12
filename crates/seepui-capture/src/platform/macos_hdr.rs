//! Native macOS HDR screenshot capture via ScreenCaptureKit (`SCScreenshotManager`, macOS 15+)
//! + CoreGraphics (`CGBitmapContext` in Extended Linear ITU-R BT.2020).
//!
//! Runtime-safe across all macOS versions: checks per-display `NSScreen` EDR headroom in <0.05ms
//! before ever invoking ScreenCaptureKit (so SDR displays stay instant), dynamically checks macOS 15
//! HDR selector availability, requests `kCGColorSpaceITUR_2100_PQ` so `captureImage` preserves
//! extended dynamic range, and avoids redundant fallback re-captures when a frame turns out SDR.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyClass;
use objc2::{AnyThread, MainThreadMarker, msg_send, sel};
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFRetained, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceExtendedLinearITUR_2020, kCGColorSpaceITUR_2100_PQ,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCCaptureDynamicRange, SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent,
    SCStreamConfiguration, SCWindow,
};
use seepui_core::{HdrImage, RgbaImage};

use crate::backend::{CaptureError, Result};

/// Wrapper allowing us to ferry a retained `CGImage` across the ScreenCaptureKit completion handler
/// callback onto the waiting capture thread safely (CoreGraphics `CGImage` is immutable & thread-safe).
struct SendCgImage(CFRetained<CGImage>);
unsafe impl Send for SendCgImage {}

struct SendShareableContent(Retained<SCShareableContent>);
unsafe impl Send for SendShareableContent {}

/// Attempts a native 16-bit HDR display capture on macOS 15+ using ScreenCaptureKit.
///
/// Returns:
/// - `Ok(Some(img))` with an attached [`HdrImage`] when the display has active EDR headroom and
///   contains actual super-white HDR luminance (`peak > 1.02`), or SDR `Ok(Some(img))` directly
///   from the already-captured `CGImage` without paying for a second capture.
/// - `Ok(None)` immediately (in <0.05ms) when no screen currently has active EDR headroom (`<= 1.01`)
///   or when the OS version doesn't support `SCScreenshotManager` HDR capture, so callers fall
///   straight through to fast native SDR capture.
pub fn try_capture_monitor_hdr(monitor_id: u32) -> Result<Option<RgbaImage>> {
    autoreleasepool(|_| try_capture_monitor_hdr_inner(monitor_id))
}

fn try_capture_monitor_hdr_inner(monitor_id: u32) -> Result<Option<RgbaImage>> {
    // Ultra-fast AppKit EDR pre-check when called on the main thread: skip ScreenCaptureKit on
    // SDR-only displays (avoiding ~150ms of IPC/compositor latency). Off the main thread, callers
    // such as `prepare_capture_session` should pre-check `monitor_supports_hdr(monitor_id)` on the
    // UI thread before spawning worker threads.
    if !monitor_supports_hdr(monitor_id) {
        return Ok(None);
    }

    // Runtime check for macOS 14+ SCScreenshotManager and macOS 15+ HDR configuration selectors.
    if AnyClass::get(c"SCScreenshotManager").is_none() {
        return Ok(None);
    }

    let config = unsafe { SCStreamConfiguration::new() };
    let supports_hdr: bool = unsafe {
        msg_send![&*config, respondsToSelector: sel!(setCaptureDynamicRange:)]
            && msg_send![&*config, respondsToSelector: sel!(setColorSpaceName:)]
    };
    if !supports_hdr {
        return Ok(None);
    }

    // Fetch SCShareableContent asynchronously with a bounded timeout so we never hang the UI.
    let (sc_tx, sc_rx) = mpsc::sync_channel::<std::result::Result<SendShareableContent, String>>(1);
    let sc_block = RcBlock::new(
        move |content_ptr: *mut SCShareableContent, err_ptr: *mut NSError| {
            if !err_ptr.is_null() {
                let err = unsafe { &*err_ptr };
                let _ = sc_tx.send(Err(err.localizedDescription().to_string()));
                return;
            }
            if let Some(nn) = NonNull::new(content_ptr) {
                if let Some(retained) = unsafe { Retained::retain(nn.as_ptr()) } {
                    let _ = sc_tx.send(Ok(SendShareableContent(retained)));
                    return;
                }
            }
            let _ = sc_tx.send(Err("empty SCShareableContent".into()));
        },
    );
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false,
            true,
            &sc_block,
        );
    }

    let content = match sc_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(c)) => c.0,
        Ok(Err(msg)) => {
            if msg.to_ascii_lowercase().contains("declined")
                || msg.to_ascii_lowercase().contains("permission")
            {
                return Err(CaptureError::PermissionDenied(msg));
            }
            return Ok(None);
        }
        Err(_) => return Ok(None),
    };

    let displays = unsafe { content.displays() };
    let mut target_display: Option<Retained<SCDisplay>> = None;
    for i in 0..displays.count() {
        let disp = displays.objectAtIndex(i);
        if unsafe { disp.displayID() } == monitor_id {
            target_display = Some(disp);
            break;
        }
    }
    let Some(display) = target_display else {
        return Ok(None);
    };

    // Exclude our own process's windows (e.g. hidden Settings or status overlays) from the screenshot.
    let my_pid = std::process::id() as i32;
    let all_windows = unsafe { content.windows() };
    let mut excluded_vec: Vec<Retained<SCWindow>> = Vec::new();
    for i in 0..all_windows.count() {
        let win = all_windows.objectAtIndex(i);
        if let Some(app) = unsafe { win.owningApplication() } {
            if unsafe { app.processID() } == my_pid {
                excluded_vec.push(win);
            }
        }
    }
    let excluded_refs: Vec<&SCWindow> = excluded_vec.iter().map(|w| &**w).collect();
    let excluded_array = NSArray::from_slice(&excluded_refs);

    let filter = unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &excluded_array,
        )
    };

    // Configure native Retina physical resolution + canonical HDR dynamic range in ITU-R BT.2100 PQ.
    // Explicitly setting `kCGColorSpaceITUR_2100_PQ` is critical on macOS 15+: leaving `colorSpaceName`
    // unset (or using extended linear P3/sRGB) causes `SCScreenshotManager::captureImage` to tag the
    // returned `CGImage` with a non-extended display ICC profile (`content_headroom == 1.0`) and clamp
    // pixel values to SDR during `CGContext::draw_image`.
    let logical_w = unsafe { display.width() }.max(1) as usize;
    let logical_h = unsafe { display.height() }.max(1) as usize;
    let scale = display_pixel_scale(monitor_id, logical_w);
    let phys_w = ((logical_w as f64) * scale).round().max(1.0) as usize;
    let phys_h = ((logical_h as f64) * scale).round().max(1.0) as usize;

    unsafe {
        config.setWidth(phys_w);
        config.setHeight(phys_h);
        config.setShowsCursor(false);
        config.setCaptureDynamicRange(SCCaptureDynamicRange::HDRCanonicalDisplay);
        // FourCC 'RGhA' = kCVPixelFormatType_64RGBAHalf (16-bit half-float RGBA).
        config.setPixelFormat(u32::from_be_bytes(*b"RGhA"));
        config.setColorSpaceName(kCGColorSpaceITUR_2100_PQ);
    }

    let (img_tx, img_rx) = mpsc::sync_channel::<std::result::Result<SendCgImage, String>>(1);
    let img_block = RcBlock::new(move |cg_ptr: *mut CGImage, err_ptr: *mut NSError| {
        if !err_ptr.is_null() {
            let err = unsafe { &*err_ptr };
            let _ = img_tx.send(Err(err.localizedDescription().to_string()));
            return;
        }
        if let Some(nn) = NonNull::new(cg_ptr) {
            // `CFRetained::retain` increments the CF refcount so the CGImage survives past callback exit.
            let retained = unsafe { CFRetained::retain(nn) };
            let _ = img_tx.send(Ok(SendCgImage(retained)));
            return;
        }
        let _ = img_tx.send(Err("empty CGImage from SCScreenshotManager".into()));
    });

    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &config,
            Some(&img_block),
        );
    }

    let cg_image = match img_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(img)) => img.0,
        _ => return Ok(None),
    };

    let width = CGImage::width(Some(&cg_image)) as u32;
    let height = CGImage::height(Some(&cg_image)) as u32;
    if width == 0 || height == 0 {
        return Ok(None);
    }

    let headroom = CGImage::content_headroom(Some(&cg_image));
    // If ScreenCaptureKit reports pure SDR (`headroom <= 1.01`), convert `cg_image` directly to
    // 8-bit sRGB RGBA without discarding it and paying for a second SDR screen capture.
    if headroom <= 1.01 {
        return cg_image_to_sdr_rgba(&cg_image, width, height).map(Some);
    }

    // Convert any macOS HDR CGImage colorspace/format cleanly into Extended Linear ITU-R BT.2020 f32 RGBA
    // using hardware-accelerated CoreGraphics ColorSync conversion.
    let Some(linear_cs) =
        CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedLinearITUR_2020 }))
    else {
        return cg_image_to_sdr_rgba(&cg_image, width, height).map(Some);
    };

    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut linear_rgba = vec![0.0_f32; pixel_count.saturating_mul(4)];
    let bytes_per_row = (width as usize).saturating_mul(16); // 4 × f32 = 16 bytes/pixel
    #[allow(deprecated)]
    let bitmap_info = CGBitmapInfo::FloatComponents.0
        | CGImageAlphaInfo::PremultipliedLast.0
        | CGImageByteOrderInfo::Order32Host.0;

    let Some(ctx) = (unsafe {
        CGBitmapContextCreate(
            linear_rgba.as_mut_ptr().cast::<c_void>(),
            width as usize,
            height as usize,
            32,
            bytes_per_row,
            Some(&linear_cs),
            bitmap_info,
        )
    }) else {
        return cg_image_to_sdr_rgba(&cg_image, width, height).map(Some);
    };

    let draw_rect = CGRect::new(
        objc2_core_foundation::CGPoint::new(0.0, 0.0),
        CGSize::new(f64::from(width), f64::from(height)),
    );
    CGContext::draw_image(Some(&ctx), draw_rect, Some(&cg_image));
    drop(ctx);
    drop(cg_image);

    // Check if the frame actually contains any super-white HDR luminance (> 1.02) or if the display
    // simply had EDR enabled without HDR pixels on screen.
    let mut peak = 0.0_f32;
    for chunk in linear_rgba.chunks_exact(4) {
        peak = peak.max(chunk[0]).max(chunk[1]).max(chunk[2]);
    }
    if peak <= 1.02 {
        let img = HdrImage::sdr_from_linear_rec2020_f32(width, height, &linear_rgba, true)?;
        return Ok(Some(img));
    }
    // Use the actual measured frame peak for SDR canvas tone-mapping rather than the fixed PQ
    // container headroom (~4.93x), while the 16-bit PQ PNG itself encodes absolute BT.2408 luminance.
    let detected_headroom = peak.clamp(1.0, 16.0);

    let img =
        HdrImage::from_linear_rec2020_f32(width, height, &linear_rgba, detected_headroom, true)?;
    Ok(Some(img))
}

fn screen_display_id(screen: &NSScreen) -> Option<u32> {
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSString;

    let dict: *mut AnyObject = unsafe { msg_send![screen, deviceDescription] };
    if dict.is_null() {
        return None;
    }
    let key = NSString::from_str("NSScreenNumber");
    let num: *mut AnyObject = unsafe { msg_send![dict, objectForKey: &*key] };
    if num.is_null() {
        return None;
    }
    let id: u32 = unsafe { msg_send![num, unsignedIntValue] };
    Some(id)
}

/// Returns `true` when `monitor_id` supports HDR (potential or active EDR headroom > 1.01).
///
/// Inspects `NSScreen` directly when called on the macOS main thread. Off the main thread, returns
/// `true` conservatively so background callers can still probe ScreenCaptureKit.
pub fn monitor_supports_hdr(monitor_id: u32) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    autoreleasepool(|_| {
        let screens = NSScreen::screens(mtm);
        for i in 0..screens.count() {
            let screen = screens.objectAtIndex(i);
            if screen_display_id(&screen) == Some(monitor_id) {
                return screen.maximumPotentialExtendedDynamicRangeColorComponentValue() > 1.01
                    || screen.maximumExtendedDynamicRangeColorComponentValue() > 1.01;
            }
        }
        false
    })
}

/// Fast hardware-accelerated ColorSync conversion from `CGImage` directly into 8-bit sRGB RGBA.
fn cg_image_to_sdr_rgba(cg_image: &CGImage, width: u32, height: u32) -> Result<RgbaImage> {
    let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).ok_or_else(|| {
        CaptureError::BackendUnavailable("failed to create sRGB CGColorSpace".into())
    })?;
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    let bytes_per_row = (width as usize) * 4;
    let bitmap_info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    let ctx = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast::<c_void>(),
            width as usize,
            height as usize,
            8,
            bytes_per_row,
            Some(&srgb),
            bitmap_info,
        )
    }
    .ok_or_else(|| {
        CaptureError::BackendUnavailable("failed to create sRGB CGBitmapContext".into())
    })?;
    let draw_rect = CGRect::new(
        objc2_core_foundation::CGPoint::new(0.0, 0.0),
        CGSize::new(f64::from(width), f64::from(height)),
    );
    CGContext::draw_image(Some(&ctx), draw_rect, Some(cg_image));
    drop(ctx);
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = ((f32::from(px[0]) / af).min(255.0) + 0.5) as u8;
            px[1] = ((f32::from(px[1]) / af).min(255.0) + 0.5) as u8;
            px[2] = ((f32::from(px[2]) / af).min(255.0) + 0.5) as u8;
        }
    }
    Ok(RgbaImage::from_raw(width, height, pixels)?)
}

/// Queries the physical-to-logical pixel scale for `monitor_id` (falling back to 2.0 on Retina or 1.0).
fn display_pixel_scale(monitor_id: u32, logical_w: usize) -> f64 {
    if let Some(mtm) = MainThreadMarker::new() {
        let screens = NSScreen::screens(mtm);
        let mut fallback_by_width = None;
        for i in 0..screens.count() {
            let screen = screens.objectAtIndex(i);
            let factor = screen.backingScaleFactor();
            if factor < 1.0 {
                continue;
            }
            if screen_display_id(&screen) == Some(monitor_id) {
                return factor;
            }
            let frame = screen.frame();
            if fallback_by_width.is_none() && (frame.size.width.round() as usize) == logical_w {
                fallback_by_width = Some(factor);
            }
        }
        if let Some(factor) = fallback_by_width {
            return factor;
        }
    }
    #[cfg(feature = "xcap-backend")]
    {
        if let Ok(mons) = xcap::Monitor::all() {
            if let Some(m) = mons.into_iter().find(|m| m.id().ok() == Some(monitor_id)) {
                if let Ok(scale) = m.scale_factor() {
                    if scale >= 1.0 {
                        return f64::from(scale);
                    }
                }
            }
        }
    }
    let _ = monitor_id;
    2.0
}
