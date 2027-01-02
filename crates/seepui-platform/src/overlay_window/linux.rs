//! Linux / Unix X11 implementation via pure-Rust `x11rb` with graceful Wayland fallback.
//!
//! When running under X11 (or XWayland with `DISPLAY` set), provides:
//! - Always-on-top window promotion (`_NET_WM_STATE_ABOVE` / `_NET_WM_STATE_STICKY`)
//! - Click-through live scroll border frame via XShape empty input region
//! - Native window opacity via `_NET_WM_WINDOW_OPACITY`
//! - Instant zero-flash hide (`unmap_window`)
//! - Global pointer query, button state, atomic frame move/resize, and `XTest` scroll wheel injection
//!
//! On pure Wayland (where `DISPLAY` is absent or windows are native Wayland surfaces), every
//! helper degrades cleanly (`false` / `None`) so UI callers automatically use CPUI fallbacks.

use std::sync::OnceLock;

use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt, EventMask, InputFocus,
    KeyButMask, PropMode, StackMode, Window,
};
use x11rb::protocol::xtest;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const NET_WM_STATE_ADD: u32 = 1;

fn connect_x11() -> Option<(RustConnection, Window)> {
    // On Wayland sessions winit creates native Wayland surfaces (`wl_surface`) that are absent
    // from XWayland's window tree, and XWayland's `query_pointer` returns stale coordinates when
    // the pointer is over native Wayland windows. Skip X11 helpers completely on Wayland.
    if is_wayland_session() || std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    let (conn, screen_num) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen_num)?.root;
    Some((conn, root))
}

/// Whether this is a Wayland session, where XWayland's root window does not see pointer state
/// over native Wayland surfaces and client-side top-level positioning is forbidden.
fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|s| s.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false)
}

/// Reads the X11 desktop scale factor (`Xft.dpi / 96.0`, matching `xcap` and `winit`) so logical
/// coordinates from CPUI convert accurately to/from X11 physical pixels on HiDPI X11 setups.
fn x11_dpi_scale(conn: &RustConnection, root: Window) -> f64 {
    let reply = conn
        .get_property(
            false,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            0,
            1024,
        )
        .ok()
        .and_then(|c| c.reply().ok());
    let Some(reply) = reply else {
        return 1.0;
    };
    let text = String::from_utf8_lossy(&reply.value);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Xft.dpi:")
            && let Ok(dpi) = rest.trim().parse::<f64>()
            && dpi.is_finite()
            && dpi >= 48.0
        {
            return (dpi / 96.0).clamp(1.0, 4.0);
        }
    }
    1.0
}

pub fn supports_native_window_drag() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        // Pure Wayland forbids client-side window positioning; let CPUI `.drag_window()` handle it.
        if is_wayland_session() {
            return false;
        }
        connect_x11().is_some()
    })
}

pub fn release_unused_memory() {
    #[cfg(target_env = "gnu")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}

pub fn set_process_name(_name: &str) {}

pub fn set_app_icon_png(_png_bytes: &[u8]) {}

pub fn install_app_window_big_icons() {}

pub fn set_dock_visible(_visible: bool) {}

pub fn deactivate_app() {}

fn intern(conn: &RustConnection, name: &[u8]) -> Option<u32> {
    conn.intern_atom(false, name)
        .ok()?
        .reply()
        .ok()
        .map(|r| r.atom)
}

fn window_pid(conn: &RustConnection, win: Window, net_wm_pid: u32) -> Option<u32> {
    let reply = conn
        .get_property(false, win, net_wm_pid, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    reply.value32()?.next()
}

fn window_title(
    conn: &RustConnection,
    win: Window,
    net_wm_name: u32,
    utf8_string: u32,
) -> Option<String> {
    if let Ok(cookie) = conn.get_property(false, win, net_wm_name, utf8_string, 0, 256) {
        if let Ok(reply) = cookie.reply() {
            if !reply.value.is_empty() {
                if let Ok(s) = String::from_utf8(reply.value) {
                    return Some(s);
                }
            }
        }
    }
    let reply = conn
        .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 256)
        .ok()?
        .reply()
        .ok()?;
    if reply.value.is_empty() {
        None
    } else {
        Some(String::from_utf8_lossy(&reply.value).into_owned())
    }
}

fn find_window_by_title(conn: &RustConnection, root: Window, title: &str) -> Option<Window> {
    let net_wm_pid = intern(conn, b"_NET_WM_PID")?;
    let net_wm_name = intern(conn, b"_NET_WM_NAME")?;
    let utf8_string = intern(conn, b"UTF8_STRING")?;
    let my_pid = std::process::id();

    let mut stack = vec![root];
    let mut visited = 0usize;
    while let Some(win) = stack.pop() {
        visited += 1;
        if visited > 4096 {
            break;
        }
        if win != root && window_pid(conn, win, net_wm_pid) == Some(my_pid) {
            if window_title(conn, win, net_wm_name, utf8_string).as_deref() == Some(title) {
                // Skip CPUI `Options::popups_outside(true)` override-redirect popup windows,
                // which share their host window's title.
                let is_popup = conn
                    .get_window_attributes(win)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_some_and(|a| a.override_redirect);
                if !is_popup {
                    return Some(win);
                }
            }
        }
        if let Ok(cookie) = conn.query_tree(win) {
            if let Ok(reply) = cookie.reply() {
                stack.extend(reply.children);
            }
        }
    }
    None
}

fn send_net_wm_state(conn: &RustConnection, root: Window, win: Window, atoms: &[&[u8]]) {
    let Some(net_wm_state) = intern(conn, b"_NET_WM_STATE") else {
        return;
    };
    let resolved: Vec<u32> = atoms.iter().filter_map(|name| intern(conn, name)).collect();
    if resolved.is_empty() {
        return;
    }
    // Also set property directly for newly created/unmapped windows.
    let _ = conn.change_property32(
        PropMode::APPEND,
        win,
        net_wm_state,
        AtomEnum::ATOM,
        &resolved,
    );
    for chunk in resolved.chunks(2) {
        let a1 = chunk[0];
        let a2 = chunk.get(1).copied().unwrap_or(0);
        let event =
            ClientMessageEvent::new(32, win, net_wm_state, [NET_WM_STATE_ADD, a1, a2, 1, 0]);
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        );
    }
}

pub fn activate_app_for_capture() {}

pub fn hide_window_by_title(title: &str) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let _ = conn.unmap_window(win);
    let _ = conn.flush();
    true
}

pub fn show_window_no_activate_by_title(title: &str) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let _ = conn.map_window(win);
    let _ = conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    let _ = conn.flush();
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
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((logical_x * scale).round() as i32)
        .y((logical_y * scale).round() as i32)
        .width((logical_w * scale).round().max(1.0) as u32)
        .height((logical_h * scale).round().max(1.0) as u32)
        .stack_mode(StackMode::ABOVE);
    let _ = conn.configure_window(win, &aux);
    // Request EWMH `_NET_WM_STATE_FULLSCREEN` after placing the window on the target monitor so
    // X11 window managers cover the top panel / status bar and dock instead of clamping to workarea.
    send_net_wm_state(
        &conn,
        root,
        win,
        &[
            b"_NET_WM_STATE_FULLSCREEN",
            b"_NET_WM_STATE_ABOVE",
            b"_NET_WM_STATE_STICKY",
            b"_NET_WM_STATE_SKIP_TASKBAR",
        ],
    );
    if make_key {
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
    }
    let _ = conn.flush();
    true
}

pub fn promote_capture_toolbar_window(title: &str) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    if let (Some(wm_type), Some(utility)) = (
        intern(&conn, b"_NET_WM_WINDOW_TYPE"),
        intern(&conn, b"_NET_WM_WINDOW_TYPE_UTILITY"),
    ) {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            wm_type,
            AtomEnum::ATOM,
            &[utility],
        );
    }
    send_net_wm_state(
        &conn,
        root,
        win,
        &[
            b"_NET_WM_STATE_ABOVE",
            b"_NET_WM_STATE_STICKY",
            b"_NET_WM_STATE_SKIP_TASKBAR",
        ],
    );
    let _ = conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    let _ = conn.flush();
    true
}

pub fn sync_capture_toolbar_owner(toolbar_title: &str, owner_overlay_title: Option<&str>) -> bool {
    if owner_overlay_title.is_none() {
        return true;
    }
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, toolbar_title) else {
        return false;
    };
    let _ = conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    let _ = conn.flush();
    true
}

pub fn promote_scroll_frame_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    send_net_wm_state(
        &conn,
        root,
        win,
        &[b"_NET_WM_STATE_ABOVE", b"_NET_WM_STATE_SKIP_TASKBAR"],
    );
    // Set an empty XShape input region so all clicks & scroll-wheel events pass straight through.
    let _ = shape::rectangles(&conn, SO::SET, SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &[]);
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((logical_x * scale).round() as i32)
        .y((logical_y * scale).round() as i32)
        .width((logical_w * scale).round().max(1.0) as u32)
        .height((logical_h * scale).round().max(1.0) as u32)
        .stack_mode(StackMode::ABOVE);
    let _ = conn.configure_window(win, &aux);
    let _ = conn.flush();
    true
}

pub fn promote_scroll_auxiliary_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    send_net_wm_state(
        &conn,
        root,
        win,
        &[b"_NET_WM_STATE_ABOVE", b"_NET_WM_STATE_SKIP_TASKBAR"],
    );
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((logical_x * scale).round() as i32)
        .y((logical_y * scale).round() as i32)
        .width((logical_w * scale).round().max(1.0) as u32)
        .height((logical_h * scale).round().max(1.0) as u32)
        .stack_mode(StackMode::ABOVE);
    let _ = conn.configure_window(win, &aux);
    let _ = conn.flush();
    true
}

pub fn promote_pin_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return true;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    send_net_wm_state(
        &conn,
        root,
        win,
        &[b"_NET_WM_STATE_ABOVE", b"_NET_WM_STATE_SKIP_TASKBAR"],
    );
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((logical_x * scale).round() as i32)
        .y((logical_y * scale).round() as i32)
        .width((logical_w * scale).round().max(1.0) as u32)
        .height((logical_h * scale).round().max(1.0) as u32)
        .stack_mode(StackMode::ABOVE);
    let _ = conn.configure_window(win, &aux);
    let _ = conn.flush();
    true
}

pub fn set_pin_window_resize_constraints(
    title: &str,
    aspect: Option<(f64, f64)>,
    min_logical: (f64, f64),
    max_logical: (f64, f64),
) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let scale = x11_dpi_scale(&conn, root);
    let min_w = (min_logical.0 * scale).round().max(1.0) as u32;
    let min_h = (min_logical.1 * scale).round().max(1.0) as u32;
    let max_w = (max_logical.0 * scale).round().max(f64::from(min_w)) as u32;
    let max_h = (max_logical.1 * scale).round().max(f64::from(min_h)) as u32;

    // ICCCM WM_NORMAL_HINTS (18 x u32 XSizeHints struct):
    // PMinSize (1<<4), PMaxSize (1<<5), PAspect (1<<7).
    const P_MIN_SIZE: u32 = 1 << 4;
    const P_MAX_SIZE: u32 = 1 << 5;
    const P_ASPECT: u32 = 1 << 7;

    let mut flags = P_MIN_SIZE | P_MAX_SIZE;
    let mut hints = [0u32; 18];
    hints[5] = min_w;
    hints[6] = min_h;
    hints[7] = max_w;
    hints[8] = max_h;
    if let Some((aw, ah)) = aspect
        && aw > 0.0
        && ah > 0.0
    {
        flags |= P_ASPECT;
        let num = (aw * 100.0).round().max(1.0) as u32;
        let den = (ah * 100.0).round().max(1.0) as u32;
        hints[11] = num;
        hints[12] = den;
        hints[13] = num;
        hints[14] = den;
    }
    hints[0] = flags;

    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NORMAL_HINTS,
        AtomEnum::WM_SIZE_HINTS,
        &hints,
    );
    let _ = conn.flush();
    true
}

pub fn set_window_alpha(title: &str, alpha: f64) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let Some(atom) = intern(&conn, b"_NET_WM_WINDOW_OPACITY") else {
        return false;
    };
    let opacity = (alpha.clamp(0.2, 1.0) * f64::from(u32::MAX)).round() as u32;
    let ok = conn
        .change_property32(PropMode::REPLACE, win, atom, AtomEnum::CARDINAL, &[opacity])
        .is_ok();
    let _ = conn.flush();
    ok
}

pub fn current_mouse_location_screen() -> Option<(f64, f64)> {
    let (conn, root) = connect_x11()?;
    let scale = x11_dpi_scale(&conn, root);
    let reply = conn.query_pointer(root).ok()?.reply().ok()?;
    Some((
        f64::from(reply.root_x) / scale,
        f64::from(reply.root_y) / scale,
    ))
}

pub fn current_mouse_location_top_left() -> Option<(f64, f64)> {
    current_mouse_location_screen()
}

fn query_primary_mouse_button() -> Option<bool> {
    let (conn, root) = connect_x11()?;
    let reply = conn.query_pointer(root).ok()?.reply().ok()?;
    Some(reply.mask.contains(KeyButMask::BUTTON1))
}

pub fn primary_mouse_button_down() -> bool {
    query_primary_mouse_button().unwrap_or(false)
}

pub fn primary_mouse_button_state() -> Option<bool> {
    // XWayland reports no buttons while the pointer is over a native Wayland window, which would
    // read as "released" mid-drag.
    if is_wayland_session() {
        return None;
    }
    query_primary_mouse_button()
}

pub fn any_mouse_button_down() -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Ok(cookie) = conn.query_pointer(root) else {
        return false;
    };
    let Ok(reply) = cookie.reply() else {
        return false;
    };
    reply.mask.contains(KeyButMask::BUTTON1)
        || reply.mask.contains(KeyButMask::BUTTON2)
        || reply.mask.contains(KeyButMask::BUTTON3)
}

pub fn any_non_modifier_key_down() -> bool {
    false
}

pub fn warp_cursor_top_left(logical_x: f64, logical_y: f64) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let scale = x11_dpi_scale(&conn, root);
    let ok = conn
        .warp_pointer(
            x11rb::NONE,
            root,
            0,
            0,
            0,
            0,
            (logical_x * scale).round() as i16,
            (logical_y * scale).round() as i16,
        )
        .is_ok();
    let _ = conn.flush();
    ok
}

pub fn get_window_origin_screen(title: &str) -> Option<(f64, f64)> {
    let (x, y, _, _) = get_window_frame_top_left(title)?;
    Some((x, y))
}

pub fn get_window_frame_top_left(title: &str) -> Option<(f64, f64, f64, f64)> {
    let (conn, root) = connect_x11()?;
    let win = find_window_by_title(&conn, root, title)?;
    let scale = x11_dpi_scale(&conn, root);
    let geom = conn.get_geometry(win).ok()?.reply().ok()?;
    let pos = conn
        .translate_coordinates(win, root, 0, 0)
        .ok()?
        .reply()
        .ok()?;
    Some((
        f64::from(pos.dst_x) / scale,
        f64::from(pos.dst_y) / scale,
        f64::from(geom.width) / scale,
        f64::from(geom.height) / scale,
    ))
}

pub fn set_window_origin_screen(title: &str, x: f64, y: f64) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((x * scale).round() as i32)
        .y((y * scale).round() as i32);
    let ok = conn.configure_window(win, &aux).is_ok();
    let _ = conn.flush();
    ok
}

pub fn set_window_frame_top_left(title: &str, x: f64, y: f64, w: f64, h: f64) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    let Some(win) = find_window_by_title(&conn, root, title) else {
        return false;
    };
    let scale = x11_dpi_scale(&conn, root);
    let aux = ConfigureWindowAux::new()
        .x((x * scale).round() as i32)
        .y((y * scale).round() as i32)
        .width((w * scale).round().max(1.0) as u32)
        .height((h * scale).round().max(1.0) as u32);
    let ok = conn.configure_window(win, &aux).is_ok();
    let _ = conn.flush();
    ok
}

pub fn post_scroll_wheel_at(logical_x: f64, logical_y: f64, delta_pixels: i32) -> bool {
    let Some((conn, root)) = connect_x11() else {
        return false;
    };
    if delta_pixels == 0 {
        return false;
    }
    let scale = x11_dpi_scale(&conn, root);
    let _ = conn.warp_pointer(
        x11rb::NONE,
        root,
        0,
        0,
        0,
        0,
        (logical_x * scale).round() as i16,
        (logical_y * scale).round() as i16,
    );
    // X11 Button 5 = scroll down (reveal lower content), Button 4 = scroll up.
    let button: u8 = if delta_pixels < 0 { 5 } else { 4 };
    let ticks = (delta_pixels.abs() / 36).clamp(1, 6);
    for _ in 0..ticks {
        let _ = xtest::fake_input(
            &conn,
            x11rb::protocol::xproto::BUTTON_PRESS_EVENT,
            button,
            0,
            root,
            0,
            0,
            0,
        );
        let _ = xtest::fake_input(
            &conn,
            x11rb::protocol::xproto::BUTTON_RELEASE_EVENT,
            button,
            0,
            root,
            0,
            0,
            0,
        );
    }
    let _ = conn.flush();
    true
}

pub fn set_capture_ime_window_level(
    _overlay_titles: &[String],
    _toolbar_title: Option<&str>,
    _ime_active: bool,
) -> bool {
    true
}
