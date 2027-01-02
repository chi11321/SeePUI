#[cfg(any(all(feature = "os-hotkey", target_os = "linux"), test))]
mod linux;
#[cfg(all(feature = "os-hotkey", target_os = "macos"))]
mod macos;

#[cfg(all(feature = "os-hotkey", target_os = "windows"))]
use std::collections::{HashMap, HashSet};
#[cfg(all(feature = "os-hotkey", target_os = "windows"))]
use std::sync::{Arc, Mutex};

/// Global shortcut actions that wake the CPUI event loop via `cpui::Waker`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Capture,
    CaptureFullscreen,
    PinClipboard,
    CodeImage,
}

/// Manages OS-level global hotkeys that trigger even while SeePUI runs in the background.
pub struct GlobalHotkeyService {
    #[cfg(all(feature = "os-hotkey", target_os = "macos"))]
    backend: macos::MacHotkeyBackend,

    #[cfg(all(feature = "os-hotkey", target_os = "linux"))]
    backend: linux::LinuxHotkeyBackend,

    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    manager: global_hotkey::GlobalHotKeyManager,
    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    id_map: Arc<Mutex<HashMap<u32, HotkeyAction>>>,
    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    registered: Vec<global_hotkey::hotkey::HotKey>,
    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    registered_actions: HashSet<HotkeyAction>,
    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    active_specs: Option<(String, String, String, String)>,
}

impl GlobalHotkeyService {
    /// Creates the OS global hotkey manager (must be called on the main thread on macOS/Windows)
    /// and forwards pressed actions to `on_action`.
    pub fn new(on_action: impl Fn(HotkeyAction) + Send + Sync + 'static) -> Result<Self, String> {
        #[cfg(all(feature = "os-hotkey", target_os = "macos"))]
        {
            Ok(Self {
                backend: macos::MacHotkeyBackend::new(on_action)?,
            })
        }

        #[cfg(all(feature = "os-hotkey", target_os = "linux"))]
        {
            Ok(Self {
                backend: linux::LinuxHotkeyBackend::new(on_action)?,
            })
        }

        #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
        {
            use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

            let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
            let id_map: Arc<Mutex<HashMap<u32, HotkeyAction>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let listener_map = Arc::clone(&id_map);

            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.state != HotKeyState::Pressed {
                    return;
                }
                let action = listener_map
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&event.id).copied());
                if let Some(action) = action {
                    on_action(action);
                }
            }));

            Ok(Self {
                manager,
                id_map,
                registered: Vec::new(),
                registered_actions: HashSet::new(),
                active_specs: None,
            })
        }

        #[cfg(not(all(
            feature = "os-hotkey",
            any(target_os = "macos", target_os = "linux", target_os = "windows")
        )))]
        {
            let _ = on_action;
            Ok(Self {})
        }
    }

    /// Returns whether the given global shortcut action is currently active.
    pub fn is_registered(&self, action: HotkeyAction) -> bool {
        #[cfg(all(feature = "os-hotkey", any(target_os = "macos", target_os = "linux")))]
        {
            self.backend.is_registered(action)
        }
        #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
        {
            self.registered_actions.contains(&action)
        }
        #[cfg(not(all(
            feature = "os-hotkey",
            any(target_os = "macos", target_os = "linux", target_os = "windows")
        )))]
        {
            let _ = action;
            false
        }
    }

    /// Registers (or updates) global capture, fullscreen capture, pin, and code-image hotkeys
    /// from persisted shortcut specs.
    ///
    /// Returns any non-fatal registration error descriptions (e.g. if another app already
    /// reserved a shortcut).
    pub fn sync_bindings(
        &mut self,
        capture_spec: &str,
        capture_fullscreen_spec: &str,
        pin_spec: &str,
        code_image_spec: &str,
    ) -> Result<(), String> {
        #[cfg(all(feature = "os-hotkey", any(target_os = "macos", target_os = "linux")))]
        {
            self.backend.sync_bindings(
                capture_spec,
                capture_fullscreen_spec,
                pin_spec,
                code_image_spec,
            )
        }

        #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
        {
            let desired = (
                capture_spec.to_owned(),
                capture_fullscreen_spec.to_owned(),
                pin_spec.to_owned(),
                code_image_spec.to_owned(),
            );
            if self.active_specs.as_ref() == Some(&desired) {
                return Ok(());
            }

            self.unregister_all_inner();

            let mut errors = Vec::new();
            let mut new_map = HashMap::new();
            let mut new_registered = Vec::new();
            let mut new_actions = HashSet::new();

            let pairs = [
                (HotkeyAction::Capture, capture_spec),
                (HotkeyAction::CaptureFullscreen, capture_fullscreen_spec),
                (HotkeyAction::PinClipboard, pin_spec),
                (HotkeyAction::CodeImage, code_image_spec),
            ];
            for (action, spec) in pairs {
                let trimmed = spec.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match parse_hotkey_spec(trimmed) {
                    Some(hk) => {
                        if new_registered
                            .iter()
                            .any(|existing: &global_hotkey::hotkey::HotKey| existing.id == hk.id)
                        {
                            continue;
                        }
                        match self.manager.register(hk) {
                            Ok(()) => {
                                new_map.insert(hk.id, action);
                                new_registered.push(hk);
                                new_actions.insert(action);
                            }
                            Err(err) => {
                                errors.push(format!("{trimmed}: {err}"));
                            }
                        }
                    }
                    None => {
                        errors.push(format!("unsupported shortcut: {trimmed}"));
                    }
                }
            }

            if let Ok(mut guard) = self.id_map.lock() {
                *guard = new_map;
            }
            self.registered = new_registered;
            self.registered_actions = new_actions;
            self.active_specs = Some(desired);

            if errors.is_empty() {
                Ok(())
            } else {
                Err(errors.join("; "))
            }
        }

        #[cfg(not(all(
            feature = "os-hotkey",
            any(target_os = "macos", target_os = "linux", target_os = "windows")
        )))]
        {
            let _ = (capture_spec, pin_spec, code_image_spec);
            Ok(())
        }
    }

    /// Temporarily unregisters all active global hotkeys (used while recording a new shortcut
    /// in Settings so the OS does not intercept the keystroke before the recorder sees it).
    pub fn suspend(&mut self) {
        #[cfg(all(feature = "os-hotkey", any(target_os = "macos", target_os = "linux")))]
        {
            self.backend.suspend();
        }
        #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
        {
            if self.active_specs.is_some() || !self.registered.is_empty() {
                self.unregister_all_inner();
                self.active_specs = None;
            }
        }
    }

    #[cfg(all(feature = "os-hotkey", target_os = "windows"))]
    fn unregister_all_inner(&mut self) {
        if !self.registered.is_empty() {
            let _ = self.manager.unregister_all(&self.registered);
            self.registered.clear();
        }
        self.registered_actions.clear();
        if let Ok(mut guard) = self.id_map.lock() {
            guard.clear();
        }
    }
}

#[cfg(all(feature = "os-hotkey", target_os = "windows"))]
impl Drop for GlobalHotkeyService {
    fn drop(&mut self) {
        self.unregister_all_inner();
    }
}

#[cfg(all(feature = "os-hotkey", target_os = "windows"))]
fn parse_hotkey_spec(spec: &str) -> Option<global_hotkey::hotkey::HotKey> {
    use global_hotkey::hotkey::{CMD_OR_CTRL, HotKey, Modifiers};

    let mut mods = Modifiers::empty();
    let mut key_token: Option<&str> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "cmdorctrl" => mods |= CMD_OR_CTRL,
            "cmd" | "command" | "super" | "meta" | "win" => mods |= Modifiers::META,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" | "option" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            _ => key_token = Some(raw),
        }
    }

    let code = parse_key_code(key_token?)?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Some(HotKey::new(mods_opt, code))
}

#[cfg(all(feature = "os-hotkey", target_os = "windows"))]
fn parse_key_code(token: &str) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code;

    let upper = token.trim().to_ascii_uppercase();
    let code = match upper.as_str() {
        "A" | "KEYA" => Code::KeyA,
        "B" | "KEYB" => Code::KeyB,
        "C" | "KEYC" => Code::KeyC,
        "D" | "KEYD" => Code::KeyD,
        "E" | "KEYE" => Code::KeyE,
        "F" | "KEYF" => Code::KeyF,
        "G" | "KEYG" => Code::KeyG,
        "H" | "KEYH" => Code::KeyH,
        "I" | "KEYI" => Code::KeyI,
        "J" | "KEYJ" => Code::KeyJ,
        "K" | "KEYK" => Code::KeyK,
        "L" | "KEYL" => Code::KeyL,
        "M" | "KEYM" => Code::KeyM,
        "N" | "KEYN" => Code::KeyN,
        "O" | "KEYO" => Code::KeyO,
        "P" | "KEYP" => Code::KeyP,
        "Q" | "KEYQ" => Code::KeyQ,
        "R" | "KEYR" => Code::KeyR,
        "S" | "KEYS" => Code::KeyS,
        "T" | "KEYT" => Code::KeyT,
        "U" | "KEYU" => Code::KeyU,
        "V" | "KEYV" => Code::KeyV,
        "W" | "KEYW" => Code::KeyW,
        "X" | "KEYX" => Code::KeyX,
        "Y" | "KEYY" => Code::KeyY,
        "Z" | "KEYZ" => Code::KeyZ,
        "0" | "DIGIT0" => Code::Digit0,
        "1" | "DIGIT1" => Code::Digit1,
        "2" | "DIGIT2" => Code::Digit2,
        "3" | "DIGIT3" => Code::Digit3,
        "4" | "DIGIT4" => Code::Digit4,
        "5" | "DIGIT5" => Code::Digit5,
        "6" | "DIGIT6" => Code::Digit6,
        "7" | "DIGIT7" => Code::Digit7,
        "8" | "DIGIT8" => Code::Digit8,
        "9" | "DIGIT9" => Code::Digit9,
        "F1" => Code::F1,
        "F2" => Code::F2,
        "F3" => Code::F3,
        "F4" => Code::F4,
        "F5" => Code::F5,
        "F6" => Code::F6,
        "F7" => Code::F7,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "F12" => Code::F12,
        "SPACE" => Code::Space,
        "ENTER" | "RETURN" => Code::Enter,
        "TAB" => Code::Tab,
        "BACKSPACE" => Code::Backspace,
        "DELETE" => Code::Delete,
        "UP" | "ARROWUP" => Code::ArrowUp,
        "DOWN" | "ARROWDOWN" => Code::ArrowDown,
        "LEFT" | "ARROWLEFT" => Code::ArrowLeft,
        "RIGHT" | "ARROWRIGHT" => Code::ArrowRight,
        "HOME" => Code::Home,
        "END" => Code::End,
        "PAGEUP" => Code::PageUp,
        "PAGEDOWN" => Code::PageDown,
        "-" | "MINUS" => Code::Minus,
        "=" | "EQUAL" => Code::Equal,
        "[" | "BRACKETLEFT" => Code::BracketLeft,
        "]" | "BRACKETRIGHT" => Code::BracketRight,
        "\\" | "BACKSLASH" => Code::Backslash,
        ";" | "SEMICOLON" => Code::Semicolon,
        "'" | "QUOTE" => Code::Quote,
        "`" | "BACKQUOTE" => Code::Backquote,
        "," | "COMMA" => Code::Comma,
        "." | "PERIOD" => Code::Period,
        "/" | "SLASH" => Code::Slash,
        _ => return None,
    };
    Some(code)
}

#[cfg(all(test, feature = "os-hotkey", target_os = "windows"))]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{CMD_OR_CTRL, Code, Modifiers};

    #[test]
    fn parses_global_hotkey_specs_with_ctrl_and_cmd() {
        let hk1 = parse_hotkey_spec("CmdOrCtrl+Shift+A").unwrap();
        assert_eq!(hk1.mods, CMD_OR_CTRL | Modifiers::SHIFT);
        assert_eq!(hk1.key, Code::KeyA);

        let hk2 = parse_hotkey_spec("Ctrl+Cmd+1").unwrap();
        assert_eq!(hk2.mods, Modifiers::CONTROL | Modifiers::META);
        assert_eq!(hk2.key, Code::Digit1);

        let hk3 = parse_hotkey_spec("Alt+F4").unwrap();
        assert_eq!(hk3.mods, Modifiers::ALT);
        assert_eq!(hk3.key, Code::F4);

        let hk4 = parse_hotkey_spec("Ctrl+Alt+A").unwrap();
        assert_eq!(hk4.mods, Modifiers::CONTROL | Modifiers::ALT);
        assert_eq!(hk4.key, Code::KeyA);
    }
}
