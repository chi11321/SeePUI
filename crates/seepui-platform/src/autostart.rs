//! Cross-platform login autostart management (macOS LaunchAgent, Windows HKCU Run, Linux XDG autostart).
//!
//! Always launches the SeePUI executable silently without `--show`, so on system login only the
//! background screenshot service + status bar / tray icon start without popping up the main window.

use std::path::PathBuf;

/// Returns whether SeePUI is currently registered to launch silently at OS login.
pub fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::is_enabled()
    }
    #[cfg(target_os = "windows")]
    {
        windows_impl::is_enabled()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::is_enabled()
    }
}

/// Enables or disables silent login autostart across macOS, Windows, and Linux.
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos::set_enabled(enabled)
    }
    #[cfg(target_os = "windows")]
    {
        windows_impl::set_enabled(enabled)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::set_enabled(enabled)
    }
}

fn current_executable() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("failed to resolve current executable: {e}"))
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use super::current_executable;

    const LABEL: &str = "dev.seepui.app";

    fn plist_path() -> Result<PathBuf, String> {
        let home = std::env::var("HOME").map_err(|_| "HOME environment variable not set")?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    pub fn is_enabled() -> bool {
        plist_path().map(|p| p.exists()).unwrap_or(false)
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let path = plist_path()?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("failed to remove LaunchAgent plist: {e}"))?;
            }
            return Ok(());
        }

        let exe = current_executable()?;
        let exe_escaped = xml_escape(&exe.to_string_lossy());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create LaunchAgents directory: {e}"))?;
        }

        // Launch without `--show` so SeePUI starts silently in the menu bar with global hotkeys active.
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_escaped}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
        );

        std::fs::write(&path, plist)
            .map_err(|e| format!("failed to write LaunchAgent plist: {e}"))?;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    use super::current_executable;

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "SeePUI";

    struct OwnedHKey(HKEY);

    impl Drop for OwnedHKey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_enabled() -> bool {
        let subkey = to_wide(RUN_KEY);
        let name = to_wide(VALUE_NAME);
        let mut raw_hkey = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &mut raw_hkey,
            )
        }
        .is_err()
        {
            return false;
        }
        let hkey = OwnedHKey(raw_hkey);
        let mut size: u32 = 0;
        let exists = unsafe {
            RegQueryValueExW(
                hkey.0,
                PCWSTR(name.as_ptr()),
                None,
                None,
                None,
                Some(&mut size),
            )
        }
        .is_ok();
        exists && size > 0
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        // Resolve the executable before opening the registry key so error paths never leak handles.
        let wide_cmd = if enabled {
            let exe = current_executable()?;
            // Quoted path without `--show` launches silently in the tray.
            Some(to_wide(&format!("\"{}\"", exe.display())))
        } else {
            None
        };

        let subkey = to_wide(RUN_KEY);
        let name = to_wide(VALUE_NAME);
        let mut raw_hkey = HKEY::default();
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut raw_hkey,
            )
        }
        .ok()
        .map_err(|e| format!("failed to open HKCU Run registry key: {e}"))?;
        let hkey = OwnedHKey(raw_hkey);

        if let Some(wide_cmd) = wide_cmd {
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    wide_cmd.as_ptr().cast::<u8>(),
                    wide_cmd.len() * std::mem::size_of::<u16>(),
                )
            };
            unsafe { RegSetValueExW(hkey.0, PCWSTR(name.as_ptr()), Some(0), REG_SZ, Some(bytes)) }
                .ok()
                .map_err(|e| format!("failed to write autostart registry value: {e}"))
        } else {
            let _ = unsafe { RegDeleteValueW(hkey.0, PCWSTR(name.as_ptr())) };
            Ok(())
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use std::path::PathBuf;

    use super::current_executable;

    fn desktop_entry_path() -> Result<PathBuf, String> {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return Ok(PathBuf::from(xdg).join("autostart").join("seepui.desktop"));
            }
        }
        let home = std::env::var("HOME").map_err(|_| "HOME environment variable not set")?;
        Ok(PathBuf::from(home)
            .join(".config")
            .join("autostart")
            .join("seepui.desktop"))
    }

    pub fn is_enabled() -> bool {
        desktop_entry_path().map(|p| p.exists()).unwrap_or(false)
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let path = desktop_entry_path()?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("failed to remove autostart desktop entry: {e}"))?;
            }
            return Ok(());
        }

        let exe = current_executable()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create autostart directory: {e}"))?;
        }

        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Version=1.0\n\
             Name=SeePUI\n\
             Comment=Screenshot, annotation, OCR, and pin service\n\
             Exec=\"{}\"\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&path, content)
            .map_err(|e| format!("failed to write autostart desktop entry: {e}"))?;
        Ok(())
    }
}
