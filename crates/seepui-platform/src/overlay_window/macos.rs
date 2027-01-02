//! macOS AppKit / Quartz implementation of capture overlay, floating toolbar, live scroll, and pin helpers.

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSFloatingWindowLevel, NSImage,
    NSModalPanelWindowLevel, NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior,
    NSWindowSharingType,
};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
    CGEvent, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGMouseButton,
    CGScrollEventUnit,
};
use objc2_foundation::{NSData, NSPoint, NSProcessInfo, NSRect, NSSize, NSString};

/// Default capture overlay window levels above macOS Menu Bar (`24`) and Status Bar (`25`)
/// so fullscreen capture cleanly covers the top menu bar during selection and vector drawing.
const CAPTURE_OVERLAY_LEVEL: isize = NSStatusWindowLevel + 1;
const CAPTURE_TOOLBAR_LEVEL: isize = NSStatusWindowLevel + 2;

/// IME-safe window levels strictly BELOW macOS native Chinese Pinyin / IMK candidate layer (`20`),
/// while still floating above all normal app windows (`0`), floating panels (`3`), and modals (`8`).
/// Activated automatically whenever typing text on the capture overlay or watermark input so the
/// native macOS IME candidate selection bar always renders visibly on top.
const IME_SAFE_OVERLAY_LEVEL: isize = NSModalPanelWindowLevel + 10; // 18
const IME_SAFE_TOOLBAR_LEVEL: isize = NSModalPanelWindowLevel + 11; // 19

static CACHED_APP_ICON_PNG: OnceLock<Vec<u8>> = OnceLock::new();

pub fn supports_native_window_drag() -> bool {
    true
}

pub fn release_unused_memory() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    unsafe {
        let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

fn apply_app_icon_bytes(mtm: MainThreadMarker, png_bytes: &[u8]) {
    let data = NSData::with_bytes(png_bytes);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        let app = NSApplication::sharedApplication(mtm);
        unsafe {
            app.setApplicationIconImage(Some(&image));
        }
    }
}

pub fn set_process_name(name: &str) {
    let info = NSProcessInfo::processInfo();
    let ns_name = NSString::from_str(name);
    info.setProcessName(&ns_name);
}

pub fn set_app_icon_png(png_bytes: &[u8]) {
    let _ = CACHED_APP_ICON_PNG.set(png_bytes.to_vec());
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    apply_app_icon_bytes(mtm, png_bytes);
}

pub fn install_app_window_big_icons() {}

pub fn set_dock_visible(visible: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    if visible {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        if let Some(bytes) = CACHED_APP_ICON_PNG.get() {
            apply_app_icon_bytes(mtm, bytes);
        }
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    } else {
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.deactivate();
    }
}

pub fn deactivate_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.deactivate();
    }
}

pub fn activate_app_for_capture() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

fn primary_screen_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm)
        .firstObject()
        .map(|s| s.frame().size.height)
        .unwrap_or(900.0)
}

fn top_left_to_cocoa_rect(
    mtm: MainThreadMarker,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> NSRect {
    let primary_h = primary_screen_height(mtm);
    let cocoa_y = primary_h - (logical_y + logical_h);
    NSRect::new(
        NSPoint::new(logical_x, cocoa_y),
        NSSize::new(logical_w, logical_h),
    )
}

fn find_window_by_title(mtm: MainThreadMarker, title: &str) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    let count = windows.count();
    for i in 0..count {
        let win = windows.objectAtIndex(i);
        if win.title().to_string() == title {
            // Skip CPUI `Options::popups_outside(true)` child popup windows, which share their
            // parent window's title.
            if win
                .parentWindow()
                .is_some_and(|parent| parent.title().to_string() == title)
            {
                continue;
            }
            return Some(win);
        }
    }
    None
}

pub fn hide_window_by_title(title: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    win.orderOut(None);
    true
}

pub fn show_window_no_activate_by_title(title: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    // `orderFront` keeps the window's level and does not make it key.
    win.orderFront(None);
    true
}

pub fn promote_capture_overlay_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
    make_key: bool,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };

    let target_frame = top_left_to_cocoa_rect(mtm, logical_x, logical_y, logical_w, logical_h);
    win.setLevel(CAPTURE_OVERLAY_LEVEL);
    win.setHasShadow(false);
    win.setIgnoresMouseEvents(false);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    win.setFrame_display(target_frame, false);
    if make_key {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        win.makeKeyAndOrderFront(None);
    } else {
        win.orderFront(None);
    }
    true
}

pub fn promote_capture_toolbar_window(title: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };

    win.setLevel(CAPTURE_TOOLBAR_LEVEL);
    win.setHasShadow(false);
    win.setMovable(true);
    win.setIgnoresMouseEvents(false);
    win.setSharingType(NSWindowSharingType::None);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    win.orderFront(None);
    true
}

pub fn sync_capture_toolbar_owner(_toolbar_title: &str, _owner_overlay_title: Option<&str>) -> bool {
    true
}

pub fn set_capture_ime_window_level(
    overlay_titles: &[String],
    toolbar_title: Option<&str>,
    ime_active: bool,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let overlay_level = if ime_active {
        IME_SAFE_OVERLAY_LEVEL
    } else {
        CAPTURE_OVERLAY_LEVEL
    };
    let toolbar_level = if ime_active {
        IME_SAFE_TOOLBAR_LEVEL
    } else {
        CAPTURE_TOOLBAR_LEVEL
    };

    let mut updated = false;
    for title in overlay_titles {
        if let Some(win) = find_window_by_title(mtm, title) {
            win.setLevel(overlay_level);
            updated = true;
        }
    }
    if let Some(tb) = toolbar_title
        && let Some(win) = find_window_by_title(mtm, tb) {
            win.setLevel(toolbar_level);
            win.orderFront(None);
            updated = true;
        }
    updated
}

pub fn promote_scroll_frame_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };

    let target_frame = top_left_to_cocoa_rect(mtm, logical_x, logical_y, logical_w, logical_h);
    win.setLevel(CAPTURE_OVERLAY_LEVEL);
    win.setHasShadow(false);
    win.setIgnoresMouseEvents(true);
    win.setSharingType(NSWindowSharingType::None);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    win.setFrame_display(target_frame, false);
    win.orderFront(None);
    true
}

pub fn promote_scroll_auxiliary_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };

    let target_frame = top_left_to_cocoa_rect(mtm, logical_x, logical_y, logical_w, logical_h);
    win.setLevel(CAPTURE_TOOLBAR_LEVEL);
    win.setHasShadow(true);
    win.setIgnoresMouseEvents(false);
    win.setSharingType(NSWindowSharingType::None);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    win.setFrame_display(target_frame, false);
    win.orderFront(None);
    true
}

pub fn promote_pin_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };

    let target_frame = top_left_to_cocoa_rect(mtm, logical_x, logical_y, logical_w, logical_h);
    win.setLevel(NSFloatingWindowLevel);
    win.setHasShadow(true);
    win.setMovable(true);
    win.setIgnoresMouseEvents(false);
    win.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    win.setFrame_display(target_frame, false);
    win.orderFront(None);
    true
}

pub fn set_pin_window_resize_constraints(
    title: &str,
    aspect: Option<(f64, f64)>,
    min_logical: (f64, f64),
    max_logical: (f64, f64),
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    win.setContentMinSize(NSSize::new(min_logical.0.max(1.0), min_logical.1.max(1.0)));
    win.setContentMaxSize(NSSize::new(
        max_logical.0.max(min_logical.0),
        max_logical.1.max(min_logical.1),
    ));
    if let Some((aw, ah)) = aspect
        && aw > 0.0
        && ah > 0.0
    {
        win.setContentAspectRatio(NSSize::new(aw, ah));
    }
    true
}

pub fn set_window_alpha(title: &str, alpha: f64) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    win.setAlphaValue(alpha.clamp(0.2, 1.0));
    true
}

pub fn current_mouse_location_screen() -> Option<(f64, f64)> {
    let _mtm = MainThreadMarker::new()?;
    let pt = NSEvent::mouseLocation();
    Some((pt.x, pt.y))
}

pub fn current_mouse_location_top_left() -> Option<(f64, f64)> {
    if let Some(mtm) = MainThreadMarker::new() {
        let primary_h = primary_screen_height(mtm);
        let pt = NSEvent::mouseLocation();
        return Some((pt.x, primary_h - pt.y));
    }
    // Thread-safe CoreGraphics fallback so background workers (e.g. live auto-scroll)
    // can detect user mouse takeover immediately on macOS.
    let ev = CGEvent::new(None)?;
    let pt = CGEvent::location(Some(&ev));
    Some((pt.x, pt.y))
}

pub fn primary_mouse_button_down() -> bool {
    // Thread-safe CoreGraphics query (zero AppKit/ObjC autorelease allocations, safe from
    // background scroll workers as well as the main UI thread).
    CGEventSource::button_state(
        CGEventSourceStateID::CombinedSessionState,
        CGMouseButton::Left,
    )
}

pub fn primary_mouse_button_state() -> Option<bool> {
    Some(primary_mouse_button_down())
}

pub fn any_mouse_button_down() -> bool {
    CGEventSource::button_state(
        CGEventSourceStateID::CombinedSessionState,
        CGMouseButton::Left,
    ) || CGEventSource::button_state(
        CGEventSourceStateID::CombinedSessionState,
        CGMouseButton::Right,
    ) || CGEventSource::button_state(
        CGEventSourceStateID::CombinedSessionState,
        CGMouseButton::Center,
    )
}

pub fn any_non_modifier_key_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
    }
    const COMBINED_SESSION_STATE: i32 = 0;
    // macOS virtual keycodes 0..128; exclude Command/Shift/Option/Control/CapsLock/Fn (54..=61, 63).
    (0u16..128).any(|key| {
        !matches!(key, 54..=61 | 63) && unsafe { CGEventSourceKeyState(COMBINED_SESSION_STATE, key) }
    })
}

pub fn warp_cursor_top_left(logical_x: f64, logical_y: f64) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
    }
    unsafe { CGWarpMouseCursorPosition(CGPoint::new(logical_x, logical_y)) == 0 }
}

pub fn get_window_origin_screen(title: &str) -> Option<(f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    let win = find_window_by_title(mtm, title)?;
    let origin = win.frame().origin;
    Some((origin.x, origin.y))
}

pub fn get_window_frame_top_left(title: &str) -> Option<(f64, f64, f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    let win = find_window_by_title(mtm, title)?;
    let primary_h = primary_screen_height(mtm);
    let f = win.frame();
    let top_y = primary_h - (f.origin.y + f.size.height);
    Some((f.origin.x, top_y, f.size.width, f.size.height))
}

pub fn set_window_origin_screen(title: &str, x: f64, y: f64) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    win.setFrameOrigin(NSPoint::new(x, y));
    true
}

pub fn set_window_frame_top_left(title: &str, x: f64, y: f64, w: f64, h: f64) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(win) = find_window_by_title(mtm, title) else {
        return false;
    };
    let rect = top_left_to_cocoa_rect(mtm, x, y, w, h);
    win.setFrame_display(rect, false);
    true
}

pub fn post_scroll_wheel_at(_logical_x: f64, _logical_y: f64, delta_pixels: i32) -> bool {
    if delta_pixels == 0 {
        return false;
    }
    // On macOS, HID wheel events always route to the window under the physical cursor
    // (CGEvent::set_location is ignored for scroll wheel events); callers warp the cursor
    // into the target region via `warp_cursor_top_left` with a guard that restores it.
    let Some(event) =
        CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, delta_pixels, 0, 0)
    else {
        return false;
    };
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    true
}
