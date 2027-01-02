//! Real-time OS modifier key state and privacy settings helpers (macOS, Windows, Linux X11).

/// Snapshot of currently held keyboard modifiers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveModifiers {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl LiveModifiers {
    pub fn any(self) -> bool {
        self.cmd || self.ctrl || self.alt || self.shift
    }
}

/// Spawns `cmd` and reaps the child exit status on a short-lived background thread so
/// fire-and-forget launcher commands (`open`, `xdg-open`, `explorer`) never block the UI
/// and never leave `<defunct>` zombie processes behind.
fn spawn_and_reap(mut cmd: std::process::Command) -> bool {
    match cmd.spawn() {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("seepui-reaper".into())
                .spawn(move || {
                    let _ = child.wait();
                });
            true
        }
        Err(_) => false,
    }
}

/// Returns the live modifier keys currently held on the OS keyboard.
///
/// - **macOS**: queries `+[NSEvent modifierFlags]` directly.
/// - **Windows**: queries `GetAsyncKeyState` for Win, Ctrl, Alt, and Shift.
/// - **Linux (X11)**: queries root pointer modifier mask via `x11rb` (graceful default on Wayland).
#[cfg(target_os = "macos")]
pub fn current_modifiers() -> LiveModifiers {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};

    let flags = NSEvent::modifierFlags_class();
    LiveModifiers {
        cmd: flags.contains(NSEventModifierFlags::Command),
        ctrl: flags.contains(NSEventModifierFlags::Control),
        alt: flags.contains(NSEventModifierFlags::Option),
        shift: flags.contains(NSEventModifierFlags::Shift),
    }
}

#[cfg(target_os = "windows")]
pub fn current_modifiers() -> LiveModifiers {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
        VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    };

    let pressed = |vk: u16| unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    LiveModifiers {
        cmd: pressed(VK_LWIN.0) || pressed(VK_RWIN.0),
        ctrl: pressed(VK_CONTROL.0) || pressed(VK_LCONTROL.0) || pressed(VK_RCONTROL.0),
        alt: pressed(VK_MENU.0) || pressed(VK_LMENU.0) || pressed(VK_RMENU.0),
        shift: pressed(VK_SHIFT.0) || pressed(VK_LSHIFT.0) || pressed(VK_RSHIFT.0),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn current_modifiers() -> LiveModifiers {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, KeyButMask};

    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return LiveModifiers::default();
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return LiveModifiers::default();
    };
    let Ok(cookie) = conn.query_pointer(screen.root) else {
        return LiveModifiers::default();
    };
    let Ok(reply) = cookie.reply() else {
        return LiveModifiers::default();
    };
    let mask = reply.mask;
    LiveModifiers {
        cmd: mask.contains(KeyButMask::MOD4),
        ctrl: mask.contains(KeyButMask::CONTROL),
        alt: mask.contains(KeyButMask::MOD1),
        shift: mask.contains(KeyButMask::SHIFT),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
pub fn current_modifiers() -> LiveModifiers {
    LiveModifiers::default()
}

/// Returns the canonical shortcut token of a currently pressed non-modifier keyboard key when
/// the foreground window belongs to the current process (Windows fallback).
///
/// On Windows, `winit`'s `ToUnicodeEx` translation produces `Key::Unidentified` for `Ctrl+Alt+<key>`
/// combinations on non-AltGr layouts (such as US English / Chinese Pinyin), causing `cpui` to omit
/// them from `ui.input().shortcuts`. Scanning physical Win32 virtual keys while a SeePUI window is
/// foreground restores full `Ctrl+Alt+A` (and similar multi-modifier) shortcut recording & matching.
#[cfg(target_os = "windows")]
pub fn current_pressed_shortcut_key() -> Option<&'static str> {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3,
        VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_HOME, VK_LEFT,
        VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
        VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT,
        VK_SPACE, VK_TAB, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return None;
    }
    let mut fg_pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    }
    if fg_pid != unsafe { GetCurrentProcessId() } {
        return None;
    }

    let pressed = |vk: u16| unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    if pressed(VK_ESCAPE.0) {
        return None;
    }

    const LETTERS: [(u16, &str); 26] = [
        (0x41, "A"), (0x42, "B"), (0x43, "C"), (0x44, "D"), (0x45, "E"), (0x46, "F"),
        (0x47, "G"), (0x48, "H"), (0x49, "I"), (0x4A, "J"), (0x4B, "K"), (0x4C, "L"),
        (0x4D, "M"), (0x4E, "N"), (0x4F, "O"), (0x50, "P"), (0x51, "Q"), (0x52, "R"),
        (0x53, "S"), (0x54, "T"), (0x55, "U"), (0x56, "V"), (0x57, "W"), (0x58, "X"),
        (0x59, "Y"), (0x5A, "Z"),
    ];
    for (vk, name) in LETTERS {
        if pressed(vk) {
            return Some(name);
        }
    }

    const DIGITS: [(u16, &str); 10] = [
        (0x30, "0"), (0x31, "1"), (0x32, "2"), (0x33, "3"), (0x34, "4"),
        (0x35, "5"), (0x36, "6"), (0x37, "7"), (0x38, "8"), (0x39, "9"),
    ];
    for (vk, name) in DIGITS {
        if pressed(vk) {
            return Some(name);
        }
    }

    let special: [(u16, &str); 35] = [
        (VK_F1.0, "F1"),
        (VK_F2.0, "F2"),
        (VK_F3.0, "F3"),
        (VK_F4.0, "F4"),
        (VK_F5.0, "F5"),
        (VK_F6.0, "F6"),
        (VK_F7.0, "F7"),
        (VK_F8.0, "F8"),
        (VK_F9.0, "F9"),
        (VK_F10.0, "F10"),
        (VK_F11.0, "F11"),
        (VK_F12.0, "F12"),
        (VK_SPACE.0, "Space"),
        (VK_RETURN.0, "Enter"),
        (VK_TAB.0, "Tab"),
        (VK_BACK.0, "Backspace"),
        (VK_DELETE.0, "Delete"),
        (VK_UP.0, "Up"),
        (VK_DOWN.0, "Down"),
        (VK_LEFT.0, "Left"),
        (VK_RIGHT.0, "Right"),
        (VK_HOME.0, "Home"),
        (VK_END.0, "End"),
        (VK_PRIOR.0, "PageUp"),
        (VK_NEXT.0, "PageDown"),
        (VK_OEM_MINUS.0, "-"),
        (VK_OEM_PLUS.0, "="),
        (VK_OEM_4.0, "["),
        (VK_OEM_6.0, "]"),
        (VK_OEM_5.0, "\\"),
        (VK_OEM_1.0, ";"),
        (VK_OEM_7.0, "'"),
        (VK_OEM_3.0, "`"),
        (VK_OEM_COMMA.0, ","),
        (VK_OEM_PERIOD.0, "."),
    ];
    for (vk, name) in special {
        if pressed(vk) {
            return Some(name);
        }
    }
    if pressed(VK_OEM_2.0) {
        return Some("/");
    }
    None
}

#[cfg(not(target_os = "windows"))]
pub fn current_pressed_shortcut_key() -> Option<&'static str> {
    None
}

/// Opens the OS Screen Recording privacy settings pane when applicable (macOS).
#[cfg(target_os = "macos")]
pub fn open_screen_capture_privacy_settings() {
    let mut cmd = std::process::Command::new("open");
    cmd.arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
    let _ = spawn_and_reap(cmd);
}

#[cfg(not(target_os = "macos"))]
pub fn open_screen_capture_privacy_settings() {}

/// Strips AppImage-injected library/plugin environment variables before spawning host desktop
/// utilities (`xdg-open`, `zenity`, `kdialog`, `yad`, `qarma`) so bundled libraries never break them.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn scrub_appimage_env(cmd: &mut std::process::Command) {
    if std::env::var_os("APPIMAGE").is_some() {
        for var in [
            "LD_LIBRARY_PATH",
            "GTK_PATH",
            "GIO_MODULE_DIR",
            "GSETTINGS_SCHEMA_DIR",
            "QT_PLUGIN_PATH",
        ] {
            cmd.env_remove(var);
        }
    }
}

/// Opens `url` in the default web browser. Only `http(s)://` URLs are accepted.
pub fn open_url(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(url);
        spawn_and_reap(cmd)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = std::process::Command::new("rundll32");
        cmd.args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW);
        spawn_and_reap(cmd)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(url);
        scrub_appimage_env(&mut cmd);
        spawn_and_reap(cmd)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        false
    }
}

/// Opens `path` in the OS file manager (Finder on macOS, Explorer on Windows, `xdg-open` on Linux).
pub fn open_directory(path: &std::path::Path) -> bool {
    if !path.exists() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(path);
        spawn_and_reap(cmd)
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(path);
        spawn_and_reap(cmd)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(path);
        scrub_appimage_env(&mut cmd);
        spawn_and_reap(cmd)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        let _ = path;
        false
    }
}

/// Waits up to `timeout_ms` milliseconds for the process with ID `pid` to exit.
///
/// Used after an in-place self-update restart so the newly launched process waits until the old
/// process releases its single-instance lock and executable file lock before initializing.
pub fn wait_for_process_exit(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        if let Ok(handle) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            unsafe {
                let _ = WaitForSingleObject(handle, timeout_ms);
                let _ = CloseHandle(handle);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pid, timeout_ms);
    }
}
