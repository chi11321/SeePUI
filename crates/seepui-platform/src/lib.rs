//! OS desktop integration: clipboard, global hotkeys, modifiers, overlay elevation, autostart,
//! system tray icon, and native macOS application menu bar.

pub mod autostart;
pub mod clipboard;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod dbus_portal;
pub mod file_dialog;
pub mod hotkey;
pub mod modifiers;
pub mod overlay_window;
pub mod single_instance;
pub mod tray;

pub use autostart::{AUTOSTART_ARG, is_autostart_enabled, set_autostart_enabled};
pub use clipboard::{ClipboardError, ClipboardService};
pub use file_dialog::NativeDialogOutcome;
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub use file_dialog::save_file_dialog_blocking;
pub use hotkey::{GlobalHotkeyService, HotkeyAction};
pub use modifiers::{
    LiveModifiers, current_modifiers, current_pressed_shortcut_key, open_directory,
    open_screen_capture_privacy_settings, open_url, wait_for_process_exit,
};
pub use overlay_window::{
    activate_app_for_capture, any_mouse_button_down, any_non_modifier_key_down,
    current_mouse_location_screen, current_mouse_location_top_left,
    deactivate_app, get_window_frame_top_left, get_window_origin_screen, hide_window_by_title,
    install_app_window_big_icons, post_scroll_wheel_at, primary_mouse_button_down,
    primary_mouse_button_state, promote_capture_overlay_window, promote_capture_toolbar_window,
    promote_pin_window, promote_scroll_auxiliary_window, promote_scroll_frame_window,
    release_unused_memory, set_app_icon_png, set_capture_ime_window_level, set_dock_visible,
    set_pin_window_resize_constraints, set_process_name, set_window_alpha,
    set_window_frame_top_left, set_window_origin_screen, show_window_no_activate_by_title,
    supports_native_window_drag, sync_capture_toolbar_owner, warp_cursor_top_left,
};
pub use single_instance::{InstanceGuard, InstanceRole};
pub use tray::{DesktopTrayService, TrayCommand, TrayLabels};
