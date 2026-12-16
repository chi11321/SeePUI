//! Platform-specific screen capture backends and cross-platform UI/webpage element hit-testing.

pub mod generic;
#[cfg(all(unix, not(target_os = "macos")))]
pub mod linux_x11;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub mod macos_ax;
#[cfg(target_os = "macos")]
pub mod macos_hdr;
#[cfg(target_os = "windows")]
pub mod windows_gdi;
#[cfg(target_os = "windows")]
pub mod windows_hdr;
#[cfg(target_os = "windows")]
pub mod windows_uia;

use seepui_core::Rect;

use crate::backend::{ElementTarget, ScreenCapturer};
pub use generic::FastRegionCapturer;

/// Returns whether the current process has OS screen capture permission.
pub fn has_screen_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::has_screen_capture_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Requests OS screen capture permission if applicable (macOS).
pub fn request_screen_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::request_screen_capture_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Returns whether `monitor_id` supports HDR capture on the current OS/display.
///
/// - **macOS**: inspects the display's `NSScreen` EDR capability when called on the main thread
///   so SDR-only monitors skip ScreenCaptureKit overhead.
/// - **Windows**: inspects `IDXGIOutput6::GetDesc1()` for active HDR compositing
///   (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`).
pub fn monitor_supports_hdr(monitor_id: u32) -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_hdr::monitor_supports_hdr(monitor_id)
    }
    #[cfg(target_os = "windows")]
    {
        windows_hdr::monitor_supports_hdr(monitor_id)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = monitor_id;
        false
    }
}

/// Returns whether the current process holds OS Accessibility / UI Automation capability for
/// webpage HTML tag & UI element smart selection.
///
/// - **macOS**: requires Accessibility permission (`AXIsProcessTrusted`).
/// - **Windows**: UI Automation (`IUIAutomation`) is available without special permissions.
/// - **Linux**: X11 child-window & visual block detection work without special permissions.
pub fn has_accessibility_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_ax::has_accessibility_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Prompts OS Accessibility permission dialog if applicable (macOS).
pub fn request_accessibility_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_ax::request_accessibility_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Queries accessible UI / webpage HTML DOM elements under `(global_x, global_y)` inside the
/// target application (`owner_pid`), returning an ancestor chain `[innermost .. outer]`.
///
/// - **macOS**: native `AXUIElement` DOM & control drill-down (`macos_ax`).
/// - **Windows**: native COM `IUIAutomation::ElementFromPoint` + `ControlViewWalker` (`windows_uia`).
/// - **Linux**: X11 nested child-window hierarchy (`linux_x11`), supplemented everywhere by
///   `visual_select` pixel-level webpage/UI block detection.
pub fn hit_test_element_chain(
    owner_pid: i32,
    app_name: &str,
    global_x: f64,
    global_y: f64,
    window_bounds: Rect,
) -> Vec<ElementTarget> {
    #[cfg(target_os = "macos")]
    {
        macos_ax::hit_test_element_chain(owner_pid, app_name, global_x, global_y, window_bounds)
    }
    #[cfg(target_os = "windows")]
    {
        windows_uia::hit_test_element_chain(owner_pid, app_name, global_x, global_y, window_bounds)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_x11::hit_test_element_chain(owner_pid, app_name, global_x, global_y, window_bounds)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        let _ = (owner_pid, app_name, global_x, global_y, window_bounds);
        Vec::new()
    }
}

/// Constructs the default screen capturer for the current platform.
pub fn default_capturer() -> Box<dyn ScreenCapturer> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsCapturer)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(generic::GenericCapturer::default())
    }
}
