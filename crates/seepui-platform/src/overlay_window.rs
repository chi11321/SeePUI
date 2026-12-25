//! Cross-platform capture overlay, floating toolbar, live scroll capture, and pin window helpers.
//!
//! - **macOS** (`overlay_window/macos.rs`): AppKit `NSWindow` (`NSStatusWindowLevel + 1/2` during
//!   capture, dynamically lowered to `18/19` below native Pinyin IMK layer `20` while typing text,
//!   `NSWindowSharingType::None`, `setIgnoresMouseEvents`, `orderOut`, `setApplicationIconImage`,
//!   `NSApplicationActivationPolicy::Regular` / `Accessory`, Quartz `CGEvent`,
//!   `malloc_zone_pressure_relief`).
//! - **Windows** (`overlay_window/windows.rs`): Win32 `HWND` (`HWND_TOPMOST`,
//!   `WDA_EXCLUDEFROMCAPTURE`, `WS_EX_LAYERED | WS_EX_TRANSPARENT`, `SetLayeredWindowAttributes`,
//!   `ShowWindow(SW_HIDE)`, `SendInput(MOUSEEVENTF_WHEEL)`).
//! - **Linux** (`overlay_window/linux.rs`): Pure-Rust X11 via `x11rb` (`_NET_WM_STATE_ABOVE`,
//!   XShape empty input mask for click-through scroll frame, `_NET_WM_WINDOW_OPACITY`,
//!   `XTest` synthetic scroll wheel), degrading gracefully on pure Wayland.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as imp;

/// Returns whether the active OS/display server supports deferred native screen-space window
/// dragging (`current_mouse_location_screen` + `get/set_window_origin_screen`).
///
/// Returns `true` on macOS, Windows, and Linux X11; returns `false` on pure Wayland where
/// client-side window positioning is disallowed so UI callers fall back to `.drag_window()`.
pub fn supports_native_window_drag() -> bool {
    imp::supports_native_window_drag()
}

/// Hints the OS heap allocator to release freed large pixel buffers back to the operating system
/// immediately (e.g. `malloc_zone_pressure_relief` on macOS, `malloc_trim` on glibc Linux) so
/// resident memory drops promptly after finishing long screenshots or closing Pin windows.
pub fn release_unused_memory() {
    imp::release_unused_memory();
}

/// Sets the OS-level process display name (used by macOS's top-left Apple application menu bar
/// when running outside an `.app` bundle). Must be called before AppKit initializes the menu bar.
pub fn set_process_name(name: &str) {
    imp::set_process_name(name);
}

/// Sets the OS-level application Dock / app switcher icon from PNG bytes where applicable (macOS).
/// On Windows and Linux, per-window taskbar icons are supplied via `cpui::Options::icon`.
pub fn set_app_icon_png(png_bytes: &[u8]) {
    imp::set_app_icon_png(png_bytes);
}

/// Windows: gives each of this thread's top-level windows the executable's icon as its large icon
/// (`WM_SETICON` / `ICON_BIG`) as it is shown. CPUI sets only the small icon, which the taskbar
/// and Alt+Tab would otherwise scale up. Installs a hook once; call on the UI thread. No-op on
/// macOS and Linux.
pub fn install_app_window_big_icons() {
    imp::install_app_window_big_icons();
}

/// Shows or hides the application's Dock icon and foreground presence on macOS
/// (`NSApplicationActivationPolicy::Regular` vs `Accessory`, keeping the menu bar tray icon
/// and always-on-top Pin windows intact). No-op on Windows and Linux.
pub fn set_dock_visible(visible: bool) {
    imp::set_dock_visible(visible);
}

/// Cleanly yields foreground focus back to the previously active application on macOS
/// without hiding always-on-top Pin windows. No-op on Windows and Linux.
pub fn deactivate_app() {
    imp::deactivate_app();
}

/// Activates the application so a capture triggered by a background global hotkey immediately
/// brings the fullscreen overlay to the front and receives live pointer/key input.
pub fn activate_app_for_capture() {
    imp::activate_app_for_capture();
}

/// Immediately hides the native window matching `title` before CPUI submits an empty closing
/// frame, completely eliminating 1-frame close flashes on Enter/Esc/Confirm/Save/Close/Pin.
pub fn hide_window_by_title(title: &str) -> bool {
    imp::hide_window_by_title(title)
}

/// Shows again a window hidden with [`hide_window_by_title`], above other windows and without
/// activating it or taking keyboard focus.
pub fn show_window_no_activate_by_title(title: &str) -> bool {
    imp::show_window_no_activate_by_title(title)
}

/// Promotes the capture overlay window identified by `title` so it covers the exact full target
/// display `(logical_x, logical_y, logical_w, logical_h)` in top-left global logical coordinates.
pub fn promote_capture_overlay_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
    make_key: bool,
) -> bool {
    imp::promote_capture_overlay_window(title, logical_x, logical_y, logical_w, logical_h, make_key)
}

/// Promotes the floating capture toolbar window above the fullscreen capture overlay and excludes
/// it from screen-capture APIs so it never contaminates live scroll captures.
pub fn promote_capture_toolbar_window(title: &str) -> bool {
    imp::promote_capture_toolbar_window(title)
}

/// Synchronizes native toolbar-over-overlay Z-order ownership.
///
/// On Windows, both the fullscreen capture overlay and floating toolbar are `HWND_TOPMOST` windows;
/// attaching `GWLP_HWNDPARENT` to the active capture overlay guarantees clicking or focusing the
/// overlay while using annotation tools never buries the toolbar behind it. Pass `None` before
/// hiding or closing overlays (e.g. entering live scroll capture) to detach ownership cleanly.
pub fn sync_capture_toolbar_owner(toolbar_title: &str, owner_overlay_title: Option<&str>) -> bool {
    imp::sync_capture_toolbar_owner(toolbar_title, owner_overlay_title)
}

/// Switches capture overlay + toolbar window levels into or out of IME-safe mode.
///
/// On macOS, native Chinese Pinyin / IMK candidate windows render at `CGWindowLevel = 20`, so
/// while typing text (`ime_active == true`) the overlay and toolbar temporarily drop to `18`/`19`
/// and restore to `NSStatusWindowLevel + 1/2` once text editing ends.
pub fn set_capture_ime_window_level(
    overlay_titles: &[String],
    toolbar_title: Option<&str>,
    ime_active: bool,
) -> bool {
    imp::set_capture_ime_window_level(overlay_titles, toolbar_title, ime_active)
}

/// Promotes a live scroll-capture border overlay window so it sits above normal apps, passes ALL
/// mouse/scroll events straight through to the underlying window, and is excluded from capture.
pub fn promote_scroll_frame_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    imp::promote_scroll_frame_window(title, logical_x, logical_y, logical_w, logical_h)
}

/// Promotes an auxiliary live-scroll window (such as the live stitched preview panel) so it floats
/// above apps and is excluded from screen capture.
pub fn promote_scroll_auxiliary_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    imp::promote_scroll_auxiliary_window(title, logical_x, logical_y, logical_w, logical_h)
}

/// Promotes a frameless always-on-top Pin window at its exact top-left logical screen rect.
pub fn promote_pin_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    imp::promote_pin_window(title, logical_x, logical_y, logical_w, logical_h)
}

/// Installs synchronous OS-level resize constraints (optional locked aspect ratio + logical
/// min/max bounds) on a Pin window so dragging any edge or corner scales smoothly without
/// fighting the UI framework's asynchronous resize loop:
/// - **Windows**: subclasses the `HWND` to enforce aspect ratio and bounds synchronously inside
///   `WM_SIZING` and `WM_GETMINMAXINFO`.
/// - **macOS**: applies native `NSWindow::setContentAspectRatio` / `setContentMinSize` /
///   `setContentMaxSize`.
/// - **Linux X11**: writes ICCCM `WM_NORMAL_HINTS` (`PAspect`, `PMinSize`, `PMaxSize`).
/// - **Linux Wayland**: no-op (UI rendering preserves aspect ratio gracefully inside any size).
pub fn set_pin_window_resize_constraints(
    title: &str,
    aspect: Option<(f64, f64)>,
    min_logical: (f64, f64),
    max_logical: (f64, f64),
) -> bool {
    imp::set_pin_window_resize_constraints(title, aspect, min_logical, max_logical)
}

/// Sets native window opacity (`0.2..=1.0`) for the window matching `title`.
pub fn set_window_alpha(title: &str, alpha: f64) -> bool {
    imp::set_window_alpha(title, alpha)
}

/// Returns the current global cursor position in native screen coordinates for smooth window dragging.
pub fn current_mouse_location_screen() -> Option<(f64, f64)> {
    imp::current_mouse_location_screen()
}

/// Returns the current global cursor position in top-left global logical coordinates.
pub fn current_mouse_location_top_left() -> Option<(f64, f64)> {
    imp::current_mouse_location_top_left()
}

/// Returns whether the primary (left) mouse button is currently pressed anywhere on screen.
pub fn primary_mouse_button_down() -> bool {
    imp::primary_mouse_button_down()
}

/// Like [`primary_mouse_button_down`], but `None` when this session cannot read the button
/// state (for example on Linux without an X11 connection), so callers can fall back to their
/// window's own input instead of reading that as a release.
pub fn primary_mouse_button_state() -> Option<bool> {
    imp::primary_mouse_button_state()
}

/// Returns whether any mouse button (left, right, or middle) is currently pressed anywhere on screen.
pub fn any_mouse_button_down() -> bool {
    imp::any_mouse_button_down()
}

/// Returns whether any non-modifier keyboard key is currently pressed (used to yield auto-scroll
/// immediately upon user intervention).
pub fn any_non_modifier_key_down() -> bool {
    imp::any_non_modifier_key_down()
}

/// Warps the global pointer to top-left logical coordinate `(logical_x, logical_y)` so synthetic
/// scroll-wheel events route cleanly to the underlying target window.
pub fn warp_cursor_top_left(logical_x: f64, logical_y: f64) -> bool {
    imp::warp_cursor_top_left(logical_x, logical_y)
}

/// Returns the frame origin `(x, y)` in native screen coordinates for the window matching `title`.
pub fn get_window_origin_screen(title: &str) -> Option<(f64, f64)> {
    imp::get_window_origin_screen(title)
}

/// Returns the frame `(x, y, w, h)` in global top-left logical coordinates for `title`.
pub fn get_window_frame_top_left(title: &str) -> Option<(f64, f64, f64, f64)> {
    imp::get_window_frame_top_left(title)
}

/// Moves the native window matching `title` directly in native screen coordinates without redrawing.
pub fn set_window_origin_screen(title: &str, x: f64, y: f64) -> bool {
    imp::set_window_origin_screen(title, x, y)
}

/// Sets the native window frame `(x, y, w, h)` atomically in global top-left logical coordinates.
pub fn set_window_frame_top_left(title: &str, x: f64, y: f64, w: f64, h: f64) -> bool {
    imp::set_window_frame_top_left(title, x, y, w, h)
}

/// Posts a synthetic scroll-wheel event at global top-left logical coordinate `(x, y)`.
/// Negative `delta_pixels` scrolls content downward (revealing lower content); positive scrolls upward.
pub fn post_scroll_wheel_at(logical_x: f64, logical_y: f64, delta_pixels: i32) -> bool {
    imp::post_scroll_wheel_at(logical_x, logical_y, delta_pixels)
}
