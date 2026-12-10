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
        GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };

    let pressed = |vk: u16| unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    LiveModifiers {
        cmd: pressed(VK_LWIN.0) || pressed(VK_RWIN.0),
        ctrl: pressed(VK_CONTROL.0),
        alt: pressed(VK_MENU.0),
        shift: pressed(VK_SHIFT.0),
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

/// Opens the OS Screen Recording privacy settings pane when applicable (macOS).
#[cfg(target_os = "macos")]
pub fn open_screen_capture_privacy_settings() {
    let mut cmd = std::process::Command::new("open");
    cmd.arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
    let _ = spawn_and_reap(cmd);
}

#[cfg(not(target_os = "macos"))]
pub fn open_screen_capture_privacy_settings() {}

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
        spawn_and_reap(cmd)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        let _ = path;
        false
    }
}
