//! Windows Win32 implementation of capture overlay, floating toolbar, live scroll, and pin helpers.
//!
//! Uses official Win32 APIs (`HWND_TOPMOST`, `WDA_EXCLUDEFROMCAPTURE`, `WS_EX_LAYERED`,
//! `WS_EX_TRANSPARENT`, `SetLayeredWindowAttributes`, `ShowWindow(SW_HIDE)`, `SendInput`)
//! so Windows has 1:1 feature parity with macOS:
//! - Multi-monitor fullscreen capture overlays positioned cleanly over taskbar/chrome
//! - Floating toolbar, live scroll border frame, and preview window excluded from capture APIs
//! - Click-through live scroll border (`WS_EX_TRANSPARENT | WS_EX_LAYERED`)
//! - Zero-flash instant hide (`SW_HIDE`) on Esc/Enter/Confirm/Save/Pin
//! - Smooth deferred screen-space dragging + native opacity (`Alt+Wheel`) + auto-scroll wheel injection

use std::collections::HashMap;
use std::mem::size_of;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{
    COLORREF, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
    VK_CONTROL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU,
    VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, EVENT_OBJECT_SHOW, EnumWindows, GA_ROOT, GW_HWNDNEXT, GW_OWNER, GWL_EXSTYLE,
    GWLP_HWNDPARENT, GetAncestor, GetClientRect, GetCursorPos, GetSystemMetrics, GetTopWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HICON,
    HWND_TOPMOST, ICON_BIG, IMAGE_ICON, IsWindowVisible, LR_DEFAULTCOLOR, LR_SHARED, LWA_ALPHA,
    LoadImageW, MINMAXINFO, OBJID_WINDOW, SM_CXICON, SM_CYICON, SM_SWAPBUTTON, SMTO_ABORTIFHUNG,
    SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SendMessageTimeoutW, SendMessageW, SetCursorPos, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WDA_EXCLUDEFROMCAPTURE, WHEEL_DELTA, WINEVENT_OUTOFCONTEXT, WM_GETICON,
    WM_GETMINMAXINFO, WM_MOUSEWHEEL, WM_NCDESTROY, WM_SETICON, WM_SIZING, WMSZ_BOTTOM,
    WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT,
    WMSZ_TOPRIGHT, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows::core::{BOOL, PCWSTR};

pub fn supports_native_window_drag() -> bool {
    true
}

/// Compacts the Win32 process heap and asks Windows to trim unused pages from the process
/// Working Set immediately (so Task Manager memory drops promptly after screenshots, scrolling
/// captures, clipboard DIB copies, or ONNX OCR model eviction).
pub fn release_unused_memory() {
    use windows::Win32::System::Memory::{GetProcessHeap, HEAP_NONE, HeapCompact};
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

    unsafe {
        if let Ok(heap) = GetProcessHeap() {
            let _ = HeapCompact(heap, HEAP_NONE);
        }
        // `(usize::MAX, usize::MAX)` == `(-1, -1)` trims idle pages without capping future growth.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn set_process_name(_name: &str) {}

pub fn set_app_icon_png(_png_bytes: &[u8]) {}

/// Large icon loaded once from the executable (0 = unavailable, e.g. resource missing).
static EXE_BIG_ICON: OnceLock<isize> = OnceLock::new();

fn exe_big_icon() -> Option<HICON> {
    let raw = *EXE_BIG_ICON.get_or_init(|| unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return 0;
        };
        // Resource 1 is the `.ico` that `seepui.rc` embeds in SeePUI.exe. `LR_SHARED` lets the
        // system own the handle, so it is never destroyed while windows use it.
        LoadImageW(
            Some(HINSTANCE(module.0)),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR | LR_SHARED,
        )
        .map(|handle| handle.0 as isize)
        .unwrap_or(0)
    });
    (raw != 0).then_some(HICON(raw as *mut core::ffi::c_void))
}

/// Sets the exe icon as `hwnd`'s large icon if it is a top-level window of this thread that has
/// none yet. Only this thread's windows: a `SendMessage` to another thread could block the UI.
fn apply_exe_big_icon(hwnd: HWND, icon: HICON) {
    unsafe {
        if hwnd.is_invalid()
            || GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId()
            || GetAncestor(hwnd, GA_ROOT) != hwnd
        {
            return;
        }
        let big = WPARAM(ICON_BIG as usize);
        if SendMessageW(hwnd, WM_GETICON, Some(big), Some(LPARAM(0))).0 != 0 {
            return;
        }
        SendMessageW(hwnd, WM_SETICON, Some(big), Some(LPARAM(icon.0 as isize)));
    }
}

unsafe extern "system" fn on_window_shown(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object == OBJID_WINDOW.0
        && id_child == CHILDID_SELF as i32
        && let Some(icon) = exe_big_icon()
    {
        apply_exe_big_icon(hwnd, icon);
    }
}

unsafe extern "system" fn apply_exe_big_icon_enum(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    if unsafe { IsWindowVisible(hwnd) }.as_bool()
        && let Some(icon) = exe_big_icon()
    {
        apply_exe_big_icon(hwnd, icon);
    }
    BOOL(1)
}

pub fn install_app_window_big_icons() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        if exe_big_icon().is_none() {
            return;
        }
        unsafe {
            // Out-of-context hook limited to this process: Windows queues each event to this
            // thread and runs the callback while the thread pumps messages, so the windows CPUI
            // opens later get the icon as soon as they appear.
            let _ = SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(on_window_shown),
                GetCurrentProcessId(),
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            // Windows that were already visible before the hook existed.
            let _ = EnumWindows(Some(apply_exe_big_icon_enum), LPARAM(0));
        }
    });
}

pub fn set_dock_visible(_visible: bool) {}

pub fn deactivate_app() {}

struct EnumSearch<'a> {
    target_pid: u32,
    target_title: &'a str,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = unsafe { &mut *(lparam.0 as *mut EnumSearch<'_>) };
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid != search.target_pid {
        return BOOL(1);
    }

    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]);
    if title == search.target_title {
        // CPUI `Options::popups_outside(true)` creates owned popup windows (menus, tooltips,
        // selects) with the exact same title as their host window. Skip them so callers always
        // resolve the real host window.
        if let Ok(owner) = unsafe { GetWindow(hwnd, GW_OWNER) }
            && !owner.0.is_null()
        {
            let mut obuf = [0u16; 256];
            let olen = unsafe { GetWindowTextW(owner, &mut obuf) };
            if olen > 0 && String::from_utf16_lossy(&obuf[..olen as usize]) == search.target_title {
                return BOOL(1);
            }
        }
        search.found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

fn find_hwnd_by_title(title: &str) -> Option<HWND> {
    let mut search = EnumSearch {
        target_pid: unsafe { GetCurrentProcessId() },
        target_title: title,
        found: None,
    };
    let _ = unsafe {
        EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut search as *mut EnumSearch<'_> as isize),
        )
    };
    search.found
}

fn dpi_scale_for_hwnd(hwnd: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 48 {
        f64::from(dpi) / 96.0
    } else {
        1.0
    }
}

fn dpi_scale_for_physical_point(px: i32, py: i32) -> f64 {
    let hmon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_invalid() {
        return 1.0;
    }
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
        && dpi_x >= 48
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    }
}

fn add_ex_style(hwnd: HWND, bits: u32) -> bool {
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = cur | (bits as isize);
        if next != cur {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            return true;
        }
    }
    false
}

/// Disables Windows 10/11 DWM open/close/hide/show transition animations on `hwnd`.
///
/// Without `DWMWA_TRANSITIONS_FORCEDISABLED`, hiding or closing a fullscreen capture overlay on
/// Windows 11 plays DWM's default window dismiss animation (zoom-out + fade), making the entire
/// monitor visibly flash when exiting capture.
fn disable_dwm_transitions(hwnd: HWND) {
    let disable = BOOL(1);
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disable).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

/// Immediately cloaks or uncloaks `hwnd` from DWM composition without triggering any transition
/// animation. Cloaking right before `SW_HIDE` guarantees a single-frame zero-flash dismissal on
/// Windows 11, and uncloaking before re-showing restores visibility cleanly.
fn set_dwm_cloaked(hwnd: HWND, cloaked: bool) {
    let val = BOOL(i32::from(cloaked));
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            (&raw const val).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

/// Disables Windows 11 rounded corners and outer DWM border on fullscreen capture overlays so the
/// frozen screenshot aligns edge-to-edge with the physical monitor without corner/edge artifacts.
fn disable_dwm_rounded_corners(hwnd: HWND) {
    let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const pref).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    };
}

fn exclude_from_capture(hwnd: HWND) {
    let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
}

pub fn activate_app_for_capture() {
    // Individual overlay windows call `SetForegroundWindow` when promoted with `make_key = true`.
}

pub fn hide_window_by_title(title: &str) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, true);
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    true
}

pub fn show_window_no_activate_by_title(title: &str) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, false);
    // `SWP_SHOWWINDOW | SWP_NOACTIVATE` shows it without stealing activation, and keeps the
    // extended styles (`WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`) the promote helpers added.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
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
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let scale = dpi_scale_for_hwnd(hwnd);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    let pw = (logical_w * scale).round().max(1.0) as i32;
    let ph = (logical_h * scale).round().max(1.0) as i32;

    disable_dwm_transitions(hwnd);
    disable_dwm_rounded_corners(hwnd);
    set_dwm_cloaked(hwnd, false);
    let style_changed = add_ex_style(hwnd, WS_EX_TOOLWINDOW.0);
    let mut flags = if make_key {
        SWP_SHOWWINDOW
    } else {
        SWP_SHOWWINDOW | SWP_NOACTIVATE
    };
    if style_changed {
        flags |= SWP_FRAMECHANGED;
    }
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), px, py, pw, ph, flags) };
    if make_key {
        let _ = unsafe { SetForegroundWindow(hwnd) };
    }
    true
}

pub fn promote_capture_toolbar_window(title: &str) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, false);
    let style_changed = add_ex_style(hwnd, WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0);
    exclude_from_capture(hwnd);
    let mut flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE;
    if style_changed {
        flags |= SWP_FRAMECHANGED;
    }
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    true
}

/// Keeps the floating capture toolbar strictly above its active fullscreen capture overlay on
/// Windows by setting Win32 top-level ownership (`GWLP_HWNDPARENT`), and cleanly detaches ownership
/// (`owner_overlay_title = None`) before overlays hide or close (e.g. when entering live scroll
/// capture) so Windows never cascade-destroys the toolbar.
pub fn sync_capture_toolbar_owner(toolbar_title: &str, owner_overlay_title: Option<&str>) -> bool {
    let Some(toolbar_hwnd) = find_hwnd_by_title(toolbar_title) else {
        return false;
    };
    let mut attached = true;
    unsafe {
        let cur_owner = GetWindowLongPtrW(toolbar_hwnd, GWLP_HWNDPARENT);
        match owner_overlay_title {
            Some(owner_title) => {
                if let Some(owner_hwnd) = find_hwnd_by_title(owner_title) {
                    if owner_hwnd != toolbar_hwnd {
                        let desired = owner_hwnd.0 as isize;
                        if cur_owner != desired {
                            SetWindowLongPtrW(toolbar_hwnd, GWLP_HWNDPARENT, desired);
                        }
                    }
                } else {
                    attached = false;
                }
            }
            None => {
                if cur_owner != 0 {
                    SetWindowLongPtrW(toolbar_hwnd, GWLP_HWNDPARENT, 0);
                }
            }
        }
        // Re-assert topmost Z-order without activating or changing visibility.
        let _ = SetWindowPos(
            toolbar_hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    attached
}

pub fn promote_scroll_frame_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let scale = dpi_scale_for_hwnd(hwnd);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    let pw = (logical_w * scale).round().max(1.0) as i32;
    let ph = (logical_h * scale).round().max(1.0) as i32;

    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, false);
    let style_changed = add_ex_style(
        hwnd,
        WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0,
    );
    exclude_from_capture(hwnd);
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if style_changed {
        flags |= SWP_FRAMECHANGED;
    }
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), px, py, pw, ph, flags) };
    true
}

pub fn promote_scroll_auxiliary_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let scale = dpi_scale_for_hwnd(hwnd);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    let pw = (logical_w * scale).round().max(1.0) as i32;
    let ph = (logical_h * scale).round().max(1.0) as i32;

    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, false);
    let style_changed = add_ex_style(hwnd, WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0);
    exclude_from_capture(hwnd);
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if style_changed {
        flags |= SWP_FRAMECHANGED;
    }
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), px, py, pw, ph, flags) };
    true
}

pub fn promote_pin_window(
    title: &str,
    logical_x: f64,
    logical_y: f64,
    logical_w: f64,
    logical_h: f64,
) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let scale = dpi_scale_for_hwnd(hwnd);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    let pw = (logical_w * scale).round().max(1.0) as i32;
    let ph = (logical_h * scale).round().max(1.0) as i32;

    disable_dwm_transitions(hwnd);
    set_dwm_cloaked(hwnd, false);
    let style_changed = add_ex_style(hwnd, WS_EX_TOOLWINDOW.0);
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if style_changed {
        flags |= SWP_FRAMECHANGED;
    }
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), px, py, pw, ph, flags) };
    true
}

pub fn set_window_alpha(title: &str, alpha: f64) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    add_ex_style(hwnd, WS_EX_LAYERED.0);
    let byte = (alpha.clamp(0.2, 1.0) * 255.0).round() as u8;
    unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), byte, LWA_ALPHA) }.is_ok()
}

pub fn current_mouse_location_screen() -> Option<(f64, f64)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    Some((f64::from(pt.x), f64::from(pt.y)))
}

pub fn current_mouse_location_top_left() -> Option<(f64, f64)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    let scale = dpi_scale_for_physical_point(pt.x, pt.y);
    Some((f64::from(pt.x) / scale, f64::from(pt.y) / scale))
}

pub fn primary_mouse_button_down() -> bool {
    // `GetAsyncKeyState` reads physical buttons, so with swapped buttons (left-handed setting)
    // the primary button is the physical right one.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let vk = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    unsafe { (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0 }
}

pub fn primary_mouse_button_state() -> Option<bool> {
    Some(primary_mouse_button_down())
}

pub fn any_mouse_button_down() -> bool {
    unsafe {
        (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(i32::from(VK_RBUTTON.0)) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(i32::from(VK_MBUTTON.0)) as u16 & 0x8000) != 0
    }
}

pub fn any_non_modifier_key_down() -> bool {
    let modifiers = [
        i32::from(VK_SHIFT.0),
        i32::from(VK_LSHIFT.0),
        i32::from(VK_RSHIFT.0),
        i32::from(VK_CONTROL.0),
        i32::from(VK_LCONTROL.0),
        i32::from(VK_RCONTROL.0),
        i32::from(VK_MENU.0),
        i32::from(VK_LMENU.0),
        i32::from(VK_RMENU.0),
        i32::from(VK_LWIN.0),
        i32::from(VK_RWIN.0),
    ];
    unsafe {
        (8..=254).any(|key| {
            !modifiers.contains(&key) && (GetAsyncKeyState(key) as u16 & 0x8000) != 0
        })
    }
}

pub fn warp_cursor_top_left(logical_x: f64, logical_y: f64) -> bool {
    let approx_x = logical_x.round() as i32;
    let approx_y = logical_y.round() as i32;
    let scale = dpi_scale_for_physical_point(approx_x, approx_y);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;
    unsafe { SetCursorPos(px, py) }.is_ok()
}

pub fn get_window_origin_screen(title: &str) -> Option<(f64, f64)> {
    let hwnd = find_hwnd_by_title(title)?;
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some((f64::from(rect.left), f64::from(rect.top)))
}

pub fn get_window_frame_top_left(title: &str) -> Option<(f64, f64, f64, f64)> {
    let hwnd = find_hwnd_by_title(title)?;
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    let scale = dpi_scale_for_hwnd(hwnd);
    let w = (rect.right - rect.left).max(0);
    let h = (rect.bottom - rect.top).max(0);
    Some((
        f64::from(rect.left) / scale,
        f64::from(rect.top) / scale,
        f64::from(w) / scale,
        f64::from(h) / scale,
    ))
}

pub fn set_window_origin_screen(title: &str, x: f64, y: f64) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x.round() as i32,
            y.round() as i32,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .is_ok()
}

pub fn set_window_frame_top_left(title: &str, x: f64, y: f64, w: f64, h: f64) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let scale = dpi_scale_for_hwnd(hwnd);
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            (x * scale).round() as i32,
            (y * scale).round() as i32,
            (w * scale).round().max(1.0) as i32,
            (h * scale).round().max(1.0) as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .is_ok()
}

fn target_window_at_physical_point(px: i32, py: i32) -> Option<HWND> {
    let own_pid = unsafe { GetCurrentProcessId() };
    unsafe {
        let mut hwnd = GetTopWindow(None).ok()?;
        loop {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let mut rect = RECT::default();
            let contains = GetWindowRect(hwnd, &mut rect).is_ok()
                && px >= rect.left
                && px < rect.right
                && py >= rect.top
                && py < rect.bottom;
            if pid != own_pid && IsWindowVisible(hwnd).as_bool() && contains {
                return Some(hwnd);
            }
            hwnd = GetWindow(hwnd, GW_HWNDNEXT).ok()?;
        }
    }
}

pub fn post_scroll_wheel_at(logical_x: f64, logical_y: f64, delta_pixels: i32) -> bool {
    if delta_pixels == 0 {
        return false;
    }
    // Convert logical position into physical virtual-screen coordinates.
    let approx_x = logical_x.round() as i32;
    let approx_y = logical_y.round() as i32;
    let scale = dpi_scale_for_physical_point(approx_x, approx_y);
    let px = (logical_x * scale).round() as i32;
    let py = (logical_y * scale).round() as i32;

    // Convert pixel delta into Win32 WHEEL_DELTA units (~120 units per ~40px wheel notch, at least 1 notch).
    let raw_delta = (i64::from(delta_pixels) * i64::from(WHEEL_DELTA)) / 40;
    let wheel_delta = if raw_delta == 0 {
        delta_pixels.signum() * i32::from(WHEEL_DELTA as i16)
    } else {
        raw_delta.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i32
    };

    // Prefer targeted WM_MOUSEWHEEL directly to the underlying non-SeePUI window so scrolling works
    // reliably even when our floating toolbar or scroll frame is topmost.
    if let Some(hwnd) = target_window_at_physical_point(px, py) {
        let wparam = WPARAM(((wheel_delta as i16 as u16) as usize) << 16);
        let lparam = LPARAM((((py as u16) as usize) << 16 | ((px as u16) as usize)) as isize);
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let result: LRESULT = SendMessageTimeoutW(
                hwnd,
                WM_MOUSEWHEEL,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                120,
                None,
            );
            if result.0 == 0 && GetLastError().0 == 0 {
                return true;
            }
        }
    }

    // Fallback to SendInput wheel at the current cursor position.
    let _ = unsafe { SetCursorPos(px, py) };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: wheel_delta as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

#[derive(Debug, Clone, Copy)]
struct PinResizeConstraint {
    aspect: Option<f64>,
    min_logical: (f64, f64),
    max_logical: (f64, f64),
}

const PIN_RESIZE_SUBCLASS_ID: usize = 0x5350_5049;

fn pin_resize_constraints() -> &'static Mutex<HashMap<isize, PinResizeConstraint>> {
    static CONSTRAINTS: OnceLock<Mutex<HashMap<isize, PinResizeConstraint>>> = OnceLock::new();
    CONSTRAINTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Synchronously adjusts a Win32 `WM_SIZING` proposed rectangle to preserve `aspect` (client
/// width / client height) and stay within `[min_px, max_px]` while anchoring the opposite edge or
/// corner.
fn constrain_sizing_rect(
    edge: u32,
    rect: RECT,
    deco: (i32, i32),
    aspect: f64,
    min_px: (f64, f64),
    max_px: (f64, f64),
) -> RECT {
    let (deco_w, deco_h) = (deco.0.max(0), deco.1.max(0));
    let raw_w = f64::from((rect.right - rect.left - deco_w).max(1));
    let raw_h = f64::from((rect.bottom - rect.top - deco_h).max(1));

    let min_w = min_px.0.max(1.0);
    let min_h = min_px.1.max(1.0);
    let max_w = max_px.0.max(min_w);
    let max_h = max_px.1.max(min_h);

    let eff_min_w = min_w.max(min_h * aspect);
    let eff_max_w = max_w.min(max_h * aspect).max(eff_min_w);

    let target_client_w = match edge {
        WMSZ_LEFT | WMSZ_RIGHT => raw_w,
        WMSZ_TOP | WMSZ_BOTTOM => raw_h * aspect,
        _ => {
            // Orthogonal projection of `(raw_w, raw_h)` onto the aspect ray `(W, W / aspect)`:
            // smooth and monotonic in both axes with no jump across the diagonal.
            (raw_w * aspect + raw_h) * aspect / (aspect * aspect + 1.0)
        }
    }
    .clamp(eff_min_w, eff_max_w);

    let final_w = target_client_w.round().max(1.0) as i32 + deco_w;
    let final_h = (target_client_w / aspect).round().max(1.0) as i32 + deco_h;

    let mut out = rect;
    match edge {
        WMSZ_LEFT => {
            out.left = out.right - final_w;
            out.bottom = out.top + final_h;
        }
        WMSZ_RIGHT => {
            out.right = out.left + final_w;
            out.bottom = out.top + final_h;
        }
        WMSZ_TOP => {
            out.top = out.bottom - final_h;
            out.right = out.left + final_w;
        }
        WMSZ_BOTTOM => {
            out.bottom = out.top + final_h;
            out.right = out.left + final_w;
        }
        WMSZ_TOPLEFT => {
            out.left = out.right - final_w;
            out.top = out.bottom - final_h;
        }
        WMSZ_TOPRIGHT => {
            out.right = out.left + final_w;
            out.top = out.bottom - final_h;
        }
        WMSZ_BOTTOMLEFT => {
            out.left = out.right - final_w;
            out.bottom = out.top + final_h;
        }
        WMSZ_BOTTOMRIGHT => {
            out.right = out.left + final_w;
            out.bottom = out.top + final_h;
        }
        _ => {
            out.right = out.left + final_w;
            out.bottom = out.top + final_h;
        }
    }
    out
}

fn non_client_overhead(hwnd: HWND) -> (i32, i32) {
    let mut win_rect = RECT::default();
    let mut client_rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut win_rect) }.is_ok()
        && unsafe { GetClientRect(hwnd, &mut client_rect) }.is_ok()
    {
        let deco_w = (win_rect.right - win_rect.left) - (client_rect.right - client_rect.left);
        let deco_h = (win_rect.bottom - win_rect.top) - (client_rect.bottom - client_rect.top);
        (deco_w.max(0), deco_h.max(0))
    } else {
        (0, 0)
    }
}

unsafe extern "system" fn pin_resize_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    _ref_data: usize,
) -> LRESULT {
    match msg {
        WM_NCDESTROY => {
            if let Ok(mut map) = pin_resize_constraints().lock() {
                map.remove(&(hwnd.0 as isize));
            }
            let _ = unsafe {
                RemoveWindowSubclass(hwnd, Some(pin_resize_subclass_proc), subclass_id)
            };
        }
        WM_GETMINMAXINFO => {
            let constraint = pin_resize_constraints()
                .lock()
                .ok()
                .and_then(|map| map.get(&(hwnd.0 as isize)).copied());
            if let Some(c) = constraint {
                let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                let scale = dpi_scale_for_hwnd(hwnd);
                let (deco_w, deco_h) = non_client_overhead(hwnd);
                let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                info.ptMinTrackSize.x = (c.min_logical.0 * scale).round().max(1.0) as i32 + deco_w;
                info.ptMinTrackSize.y = (c.min_logical.1 * scale).round().max(1.0) as i32 + deco_h;
                info.ptMaxTrackSize.x = (c.max_logical.0 * scale)
                    .round()
                    .max(f64::from(info.ptMinTrackSize.x)) as i32
                    + deco_w;
                info.ptMaxTrackSize.y = (c.max_logical.1 * scale)
                    .round()
                    .max(f64::from(info.ptMinTrackSize.y)) as i32
                    + deco_h;
                return res;
            }
        }
        WM_SIZING => {
            let constraint = pin_resize_constraints()
                .lock()
                .ok()
                .and_then(|map| map.get(&(hwnd.0 as isize)).copied());
            if let Some(c) = constraint
                && let Some(aspect) = c.aspect
                && aspect.is_finite()
                && aspect > 0.0
            {
                let scale = dpi_scale_for_hwnd(hwnd);
                let deco = non_client_overhead(hwnd);
                let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
                *rect = constrain_sizing_rect(
                    wparam.0 as u32,
                    *rect,
                    deco,
                    aspect,
                    (c.min_logical.0 * scale, c.min_logical.1 * scale),
                    (c.max_logical.0 * scale, c.max_logical.1 * scale),
                );
                return LRESULT(1);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub fn set_pin_window_resize_constraints(
    title: &str,
    aspect: Option<(f64, f64)>,
    min_logical: (f64, f64),
    max_logical: (f64, f64),
) -> bool {
    let Some(hwnd) = find_hwnd_by_title(title) else {
        return false;
    };
    let ratio = aspect.and_then(|(w, h)| (w > 0.0 && h > 0.0).then_some(w / h));
    if let Ok(mut map) = pin_resize_constraints().lock() {
        map.insert(
            hwnd.0 as isize,
            PinResizeConstraint {
                aspect: ratio,
                min_logical,
                max_logical,
            },
        );
    }
    unsafe {
        SetWindowSubclass(
            hwnd,
            Some(pin_resize_subclass_proc),
            PIN_RESIZE_SUBCLASS_ID,
            0,
        )
        .as_bool()
    }
}

pub fn set_capture_ime_window_level(
    _overlay_titles: &[String],
    _toolbar_title: Option<&str>,
    _ime_active: bool,
) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_sizing_preserves_aspect_ratio_and_anchors_opposite_edge() {
        let aspect = 2.0; // 2:1 landscape image
        let min_px = (80.0, 40.0);
        let max_px = (2400.0, 1200.0);

        // Dragging right edge wider adjusts bottom while keeping left and top fixed.
        let r = constrain_sizing_rect(
            WMSZ_RIGHT,
            RECT {
                left: 100,
                top: 200,
                right: 500, // width = 400
                bottom: 350,
            },
            (0, 0),
            aspect,
            min_px,
            max_px,
        );
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 200, 500, 400));

        // Dragging top-left corner keeps bottom-right (500, 400) anchored.
        let tl = constrain_sizing_rect(
            WMSZ_TOPLEFT,
            RECT {
                left: 300,
                top: 300,
                right: 500,
                bottom: 400,
            },
            (0, 0),
            aspect,
            min_px,
            max_px,
        );
        assert_eq!((tl.right, tl.bottom), (500, 400));
        assert_eq!(tl.right - tl.left, 200);
        assert_eq!(tl.bottom - tl.top, 100);

        // Shrinking below minimum clamps both axes while keeping aspect ratio intact.
        let tiny = constrain_sizing_rect(
            WMSZ_BOTTOMRIGHT,
            RECT {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            (0, 0),
            aspect,
            min_px,
            max_px,
        );
        assert_eq!((tiny.right - tiny.left, tiny.bottom - tiny.top), (80, 40));
    }
}
