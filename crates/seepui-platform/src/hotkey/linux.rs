//! Native Linux global hotkey backend combining:
//! 1. Pure-Rust `x11rb` passive `XGrabKey` listener (fixes `global-hotkey`'s stuck `state.pressed`
//!    bug when `KeyRelease` goes to the newly-focused fullscreen capture overlay, handles
//!    CapsLock/NumLock/ScrollLock combinations, case-insensitive keysyms, and `MappingNotify`).
//! 2. Pure-Rust XDG Desktop Portal (`org.freedesktop.portal.GlobalShortcuts`) listener on Wayland
//!    sessions so shortcuts work even when a native Wayland window has focus.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
use std::collections::HashSet;

use super::HotkeyAction;

/// Normalized Linux hotkey specification parsed from user config (e.g. `"CmdOrCtrl+Alt+A"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLinuxHotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// Primary X11 keysym(s) to look up in the current keyboard mapping (lowercase + uppercase for letters).
    pub x11_keysyms: &'static [u32],
    /// XKB keysym name used by XDG Desktop Portal `GlobalShortcuts` `preferred_trigger`.
    pub xdg_key: &'static str,
}

impl ParsedLinuxHotkey {
    /// Formats as an XDG Shortcuts Specification trigger (e.g. `"CTRL+ALT+a"`, `"LOGO+SHIFT+s"`).
    pub fn to_xdg_trigger(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("CTRL");
        }
        if self.alt {
            parts.push("ALT");
        }
        if self.shift {
            parts.push("SHIFT");
        }
        if self.meta {
            parts.push("LOGO");
        }
        parts.push(self.xdg_key);
        parts.join("+")
    }
}

/// Parses a persisted shortcut spec string (e.g. `"CmdOrCtrl+Shift+A"`, `"Alt+F1"`) for Linux.
pub fn parse_linux_hotkey_spec(spec: &str) -> Option<ParsedLinuxHotkey> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut meta = false;
    let mut key_token: Option<&str> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "cmdorctrl" | "ctrl" | "control" => ctrl = true,
            "cmd" | "command" | "super" | "meta" | "win" => meta = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            _ => key_token = Some(raw),
        }
    }

    let (x11_keysyms, xdg_key) = parse_key_token(key_token?)?;
    Some(ParsedLinuxHotkey {
        ctrl,
        alt,
        shift,
        meta,
        x11_keysyms,
        xdg_key,
    })
}

fn parse_key_token(token: &str) -> Option<(&'static [u32], &'static str)> {
    let upper = token.trim().to_ascii_uppercase();
    Some(match upper.as_str() {
        "A" | "KEYA" => (&[0x0061, 0x0041], "a"),
        "B" | "KEYB" => (&[0x0062, 0x0042], "b"),
        "C" | "KEYC" => (&[0x0063, 0x0043], "c"),
        "D" | "KEYD" => (&[0x0064, 0x0044], "d"),
        "E" | "KEYE" => (&[0x0065, 0x0045], "e"),
        "F" | "KEYF" => (&[0x0066, 0x0046], "f"),
        "G" | "KEYG" => (&[0x0067, 0x0047], "g"),
        "H" | "KEYH" => (&[0x0068, 0x0048], "h"),
        "I" | "KEYI" => (&[0x0069, 0x0049], "i"),
        "J" | "KEYJ" => (&[0x006a, 0x004a], "j"),
        "K" | "KEYK" => (&[0x006b, 0x004b], "k"),
        "L" | "KEYL" => (&[0x006c, 0x004c], "l"),
        "M" | "KEYM" => (&[0x006d, 0x004d], "m"),
        "N" | "KEYN" => (&[0x006e, 0x004e], "n"),
        "O" | "KEYO" => (&[0x006f, 0x004f], "o"),
        "P" | "KEYP" => (&[0x0070, 0x0050], "p"),
        "Q" | "KEYQ" => (&[0x0071, 0x0051], "q"),
        "R" | "KEYR" => (&[0x0072, 0x0052], "r"),
        "S" | "KEYS" => (&[0x0073, 0x0053], "s"),
        "T" | "KEYT" => (&[0x0074, 0x0054], "t"),
        "U" | "KEYU" => (&[0x0075, 0x0055], "u"),
        "V" | "KEYV" => (&[0x0076, 0x0056], "v"),
        "W" | "KEYW" => (&[0x0077, 0x0057], "w"),
        "X" | "KEYX" => (&[0x0078, 0x0058], "x"),
        "Y" | "KEYY" => (&[0x0079, 0x0059], "y"),
        "Z" | "KEYZ" => (&[0x007a, 0x005a], "z"),
        "0" | "DIGIT0" => (&[0x0030], "0"),
        "1" | "DIGIT1" => (&[0x0031], "1"),
        "2" | "DIGIT2" => (&[0x0032], "2"),
        "3" | "DIGIT3" => (&[0x0033], "3"),
        "4" | "DIGIT4" => (&[0x0034], "4"),
        "5" | "DIGIT5" => (&[0x0035], "5"),
        "6" | "DIGIT6" => (&[0x0036], "6"),
        "7" | "DIGIT7" => (&[0x0037], "7"),
        "8" | "DIGIT8" => (&[0x0038], "8"),
        "9" | "DIGIT9" => (&[0x0039], "9"),
        "F1" => (&[0xffbe], "F1"),
        "F2" => (&[0xffbf], "F2"),
        "F3" => (&[0xffc0], "F3"),
        "F4" => (&[0xffc1], "F4"),
        "F5" => (&[0xffc2], "F5"),
        "F6" => (&[0xffc3], "F6"),
        "F7" => (&[0xffc4], "F7"),
        "F8" => (&[0xffc5], "F8"),
        "F9" => (&[0xffc6], "F9"),
        "F10" => (&[0xffc7], "F10"),
        "F11" => (&[0xffc8], "F11"),
        "F12" => (&[0xffc9], "F12"),
        "SPACE" => (&[0x0020], "space"),
        "ENTER" | "RETURN" => (&[0xff0d], "Return"),
        "TAB" => (&[0xff09], "Tab"),
        "BACKSPACE" => (&[0xff08], "BackSpace"),
        "DELETE" => (&[0xffff], "Delete"),
        "UP" | "ARROWUP" => (&[0xff52], "Up"),
        "DOWN" | "ARROWDOWN" => (&[0xff54], "Down"),
        "LEFT" | "ARROWLEFT" => (&[0xff51], "Left"),
        "RIGHT" | "ARROWRIGHT" => (&[0xff53], "Right"),
        "HOME" => (&[0xff50], "Home"),
        "END" => (&[0xff57], "End"),
        "PAGEUP" => (&[0xff55], "Page_Up"),
        "PAGEDOWN" => (&[0xff56], "Page_Down"),
        "PRINTSCREEN" | "PRINT" => (&[0xff61], "Print"),
        "-" | "MINUS" => (&[0x002d], "minus"),
        "=" | "EQUAL" => (&[0x003d], "equal"),
        "[" | "BRACKETLEFT" => (&[0x005b], "bracketleft"),
        "]" | "BRACKETRIGHT" => (&[0x005d], "bracketright"),
        "\\" | "BACKSLASH" => (&[0x005c], "backslash"),
        ";" | "SEMICOLON" => (&[0x003b], "semicolon"),
        "'" | "QUOTE" => (&[0x0027], "apostrophe"),
        "`" | "BACKQUOTE" => (&[0x0060], "grave"),
        "," | "COMMA" => (&[0x002c], "comma"),
        "." | "PERIOD" => (&[0x002e], "period"),
        "/" | "SLASH" => (&[0x002f], "slash"),
        _ => return None,
    })
}

fn action_portal_id(action: HotkeyAction) -> &'static str {
    match action {
        HotkeyAction::Capture => "capture",
        HotkeyAction::CaptureFullscreen => "capture_fullscreen",
        HotkeyAction::PinClipboard => "pin_clipboard",
        HotkeyAction::CodeImage => "code_image",
    }
}

fn action_from_portal_id(id: &str) -> Option<HotkeyAction> {
    match id {
        "capture" => Some(HotkeyAction::Capture),
        "capture_fullscreen" => Some(HotkeyAction::CaptureFullscreen),
        "pin_clipboard" => Some(HotkeyAction::PinClipboard),
        "code_image" => Some(HotkeyAction::CodeImage),
        _ => None,
    }
}

fn action_portal_description(action: HotkeyAction) -> &'static str {
    match action {
        HotkeyAction::Capture => "Capture screenshot",
        HotkeyAction::CaptureFullscreen => "Capture full screen",
        HotkeyAction::PinClipboard => "Pin clipboard image",
        HotkeyAction::CodeImage => "Render clipboard code image",
    }
}

#[cfg(target_os = "linux")]
pub struct LinuxHotkeyBackend {
    x11_tx: Option<std::sync::mpsc::Sender<X11Command>>,
    portal_tx: Option<std::sync::mpsc::Sender<PortalCommand>>,
    portal_registered: std::sync::Arc<std::sync::Mutex<HashSet<HotkeyAction>>>,
    suspended: std::sync::Arc<std::sync::atomic::AtomicBool>,
    x11_registered: HashSet<HotkeyAction>,
    active_specs: Option<(String, String, String, String)>,
    last_portal_specs: Option<Vec<(HotkeyAction, String)>>,
}

#[cfg(target_os = "linux")]
enum X11Command {
    Sync {
        bindings: Vec<(HotkeyAction, ParsedLinuxHotkey)>,
        reply: std::sync::mpsc::Sender<(HashSet<HotkeyAction>, Vec<String>)>,
    },
    UnregisterAll,
    Shutdown,
}

#[cfg(target_os = "linux")]
enum PortalCommand {
    Sync(Vec<(HotkeyAction, String)>),
    Shutdown,
}

#[cfg(target_os = "linux")]
impl LinuxHotkeyBackend {
    pub fn new(on_action: impl Fn(HotkeyAction) + Send + Sync + 'static) -> Result<Self, String> {
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        let suspended = Arc::new(AtomicBool::new(false));
        let last_fired: Arc<Mutex<HashMap<HotkeyAction, Instant>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let on_action = Arc::new(on_action);

        let dispatch: Arc<dyn Fn(HotkeyAction) + Send + Sync> = {
            let suspended = Arc::clone(&suspended);
            let last_fired = Arc::clone(&last_fired);
            let on_action = Arc::clone(&on_action);
            Arc::new(move |action: HotkeyAction| {
                if suspended.load(Ordering::Acquire) {
                    return;
                }
                let now = Instant::now();
                if let Ok(mut guard) = last_fired.lock() {
                    if guard
                        .get(&action)
                        .is_some_and(|prev| now.duration_since(*prev) < Duration::from_millis(250))
                    {
                        return;
                    }
                    guard.insert(action, now);
                }
                on_action(action);
            })
        };

        // Start X11 passive-grab backend whenever DISPLAY is available (native X11 or XWayland).
        let x11_tx = if std::env::var_os("DISPLAY").is_some() {
            x11_backend::spawn(Arc::clone(&dispatch)).ok()
        } else {
            None
        };

        // Start XDG Desktop Portal GlobalShortcuts backend on Wayland sessions so shortcuts
        // trigger even while native Wayland applications have keyboard focus.
        let portal_registered = Arc::new(Mutex::new(HashSet::new()));
        let portal_tx = if is_wayland_session() {
            portal_backend::spawn(Arc::clone(&dispatch), Arc::clone(&portal_registered))
        } else {
            None
        };

        if x11_tx.is_none() && portal_tx.is_none() {
            return Err("Neither X11 nor Wayland GlobalShortcuts portal is available".into());
        }

        Ok(Self {
            x11_tx,
            portal_tx,
            portal_registered,
            suspended,
            x11_registered: HashSet::new(),
            active_specs: None,
            last_portal_specs: None,
        })
    }

    pub fn is_registered(&self, action: HotkeyAction) -> bool {
        if self.x11_registered.contains(&action) {
            return true;
        }
        self.portal_registered
            .lock()
            .is_ok_and(|set| set.contains(&action))
    }

    pub fn sync_bindings(
        &mut self,
        capture_spec: &str,
        capture_fullscreen_spec: &str,
        pin_spec: &str,
        code_image_spec: &str,
    ) -> Result<(), String> {
        use std::sync::atomic::Ordering;

        self.suspended.store(false, Ordering::Release);
        let desired = (
            capture_spec.to_owned(),
            capture_fullscreen_spec.to_owned(),
            pin_spec.to_owned(),
            code_image_spec.to_owned(),
        );
        if self.active_specs.as_ref() == Some(&desired) {
            return Ok(());
        }

        let mut errors = Vec::new();
        let mut parsed = Vec::new();
        let mut portal_specs = Vec::new();

        for (action, spec) in [
            (HotkeyAction::Capture, capture_spec),
            (HotkeyAction::CaptureFullscreen, capture_fullscreen_spec),
            (HotkeyAction::PinClipboard, pin_spec),
            (HotkeyAction::CodeImage, code_image_spec),
        ] {
            let trimmed = spec.trim();
            if trimmed.is_empty() {
                continue;
            }
            match parse_linux_hotkey_spec(trimmed) {
                Some(hk) => {
                    portal_specs.push((action, hk.to_xdg_trigger()));
                    parsed.push((action, hk));
                }
                None => errors.push(format!("unsupported shortcut: {trimmed}")),
            }
        }

        self.x11_registered.clear();
        if let Some(tx) = self.x11_tx.as_ref() {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            if tx
                .send(X11Command::Sync {
                    bindings: parsed,
                    reply: reply_tx,
                })
                .is_ok()
                && let Ok((ok_actions, x11_errs)) =
                    reply_rx.recv_timeout(std::time::Duration::from_secs(2))
            {
                self.x11_registered = ok_actions;
                // Only surface X11 grab errors if Portal is not handling Wayland shortcuts.
                if self.portal_tx.is_none() {
                    errors.extend(x11_errs);
                }
            }
        }

        if let Some(tx) = self.portal_tx.as_ref()
            && self.last_portal_specs.as_ref() != Some(&portal_specs)
        {
            self.last_portal_specs = Some(portal_specs.clone());
            let _ = tx.send(PortalCommand::Sync(portal_specs));
        }

        self.active_specs = Some(desired);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    pub fn suspend(&mut self) {
        use std::sync::atomic::Ordering;

        self.suspended.store(true, Ordering::Release);
        if self.active_specs.is_some() || !self.x11_registered.is_empty() {
            if let Some(tx) = self.x11_tx.as_ref() {
                let _ = tx.send(X11Command::UnregisterAll);
            }
            self.x11_registered.clear();
            self.active_specs = None;
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for LinuxHotkeyBackend {
    fn drop(&mut self) {
        if let Some(tx) = self.x11_tx.take() {
            let _ = tx.send(X11Command::Shutdown);
        }
        if let Some(tx) = self.portal_tx.take() {
            let _ = tx.send(PortalCommand::Shutdown);
        }
    }
}

#[cfg(target_os = "linux")]
fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|s| s.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false)
}

#[cfg(target_os = "linux")]
mod x11_backend {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::errors::ReplyError;
    use x11rb::protocol::xproto::{
        ConnectionExt, GrabMode, KeyButMask, Keycode, ModMask, Window,
    };
    use x11rb::protocol::{ErrorKind, Event, xkb};
    use x11rb::rust_connection::RustConnection;

    use super::{HotkeyAction, ParsedLinuxHotkey, X11Command};

    /// Auto-repeat suppression window when a `KeyRelease` event is missed (e.g. because SeePUI's
    /// fullscreen capture overlay grabbed input focus immediately on `KeyPress`).
    const STUCK_RELEASE_TIMEOUT: Duration = Duration::from_millis(400);

    /// Modifier combinations ignored by `XGrabKey`:
    /// first 4 are required (base, NumLock, CapsLock, NumLock+CapsLock);
    /// last 4 cover ScrollLock/AltGr (`M5`) as best-effort.
    fn ignored_mods() -> [ModMask; 8] {
        [
            ModMask::default(),
            ModMask::M2,
            ModMask::LOCK,
            ModMask::M2 | ModMask::LOCK,
            ModMask::M5,
            ModMask::M2 | ModMask::M5,
            ModMask::LOCK | ModMask::M5,
            ModMask::M2 | ModMask::LOCK | ModMask::M5,
        ]
    }

    struct GrabbedEntry {
        action: HotkeyAction,
        mods: ModMask,
        pressed: bool,
        last_fired: Option<Instant>,
    }

    pub fn spawn(
        on_action: Arc<dyn Fn(HotkeyAction) + Send + Sync>,
    ) -> Result<Sender<X11Command>, String> {
        let (cmd_tx, cmd_rx) = channel::<X11Command>();
        let (init_tx, init_rx) = channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("seepui-x11-hotkey".into())
            .spawn(move || run_loop(cmd_rx, init_tx, on_action))
            .map_err(|e| e.to_string())?;
        init_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "X11 hotkey thread failed to initialize".to_owned())??;
        Ok(cmd_tx)
    }

    fn mods_to_x11(hk: &ParsedLinuxHotkey) -> ModMask {
        let mut mask: u16 = 0;
        if hk.shift {
            mask |= u16::from(ModMask::SHIFT);
        }
        if hk.ctrl {
            mask |= u16::from(ModMask::CONTROL);
        }
        if hk.alt {
            mask |= u16::from(ModMask::M1);
        }
        if hk.meta {
            mask |= u16::from(ModMask::M4);
        }
        ModMask::from(mask)
    }

    fn keysyms_to_keycodes(conn: &RustConnection, targets: &[u32]) -> Result<Vec<Keycode>, String> {
        let setup = conn.setup();
        let min_kc = setup.min_keycode;
        let max_kc = setup.max_keycode;
        let count = max_kc.saturating_sub(min_kc).saturating_add(1);
        let mapping = conn
            .get_keyboard_mapping(min_kc, count)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let per = mapping.keysyms_per_keycode as usize;
        if per == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for (i, row) in mapping.keysyms.chunks(per).enumerate() {
            if row.iter().any(|ks| targets.contains(ks)) {
                out.push(min_kc.wrapping_add(i as u8));
            }
        }
        Ok(out)
    }

    fn ungrab_all(
        conn: &RustConnection,
        root: Window,
        grabbed: &mut HashMap<Keycode, Vec<GrabbedEntry>>,
    ) {
        for (&keycode, entries) in grabbed.iter() {
            for entry in entries {
                for ignored in ignored_mods() {
                    let mods = entry.mods | ignored;
                    if let Ok(cookie) = conn.ungrab_key(keycode, root, mods) {
                        cookie.ignore_error();
                    }
                }
            }
        }
        grabbed.clear();
        let _ = conn.flush();
    }

    fn grab_bindings(
        conn: &RustConnection,
        root: Window,
        bindings: &[(HotkeyAction, ParsedLinuxHotkey)],
        grabbed: &mut HashMap<Keycode, Vec<GrabbedEntry>>,
    ) -> (HashSet<HotkeyAction>, Vec<String>) {
        ungrab_all(conn, root, grabbed);
        let mut ok_actions = HashSet::new();
        let mut errors = Vec::new();

        for (action, hk) in bindings {
            let mods = mods_to_x11(hk);
            let keycodes = match keysyms_to_keycodes(conn, hk.x11_keysyms) {
                Ok(kcs) if !kcs.is_empty() => kcs,
                Ok(_) => {
                    errors.push(format!("{}: keycode not found in keymap", hk.xdg_key));
                    continue;
                }
                Err(err) => {
                    errors.push(format!("{}: {err}", hk.xdg_key));
                    continue;
                }
            };

            let mut any_grabbed = false;
            let mut last_err: Option<String> = None;
            for keycode in keycodes {
                // Skip exact duplicate (keycode, mods).
                if grabbed
                    .get(&keycode)
                    .is_some_and(|list| list.iter().any(|e| e.mods == mods))
                {
                    any_grabbed = true;
                    continue;
                }

                // Grab base + Lock/NumLock combinations; tolerate Access error on rare M5 alias.
                let mut base_ok = true;
                for (idx, ignored) in ignored_mods().into_iter().enumerate() {
                    let combined = mods | ignored;
                    let check = match conn.grab_key(
                        false,
                        root,
                        combined,
                        keycode,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    ) {
                        Ok(cookie) => cookie.check(),
                        Err(err) => Err(ReplyError::ConnectionError(err)),
                    };
                    if let Err(err) = check {
                        // First 4 combinations (base, NumLock, CapsLock, NumLock+CapsLock) are required.
                        if idx < 4 {
                            base_ok = false;
                            last_err = Some(match err {
                                ReplyError::X11Error(e) if e.error_kind == ErrorKind::Access => {
                                    format!("{} already grabbed by another application", hk.xdg_key)
                                }
                                other => format!("{}: {other:?}", hk.xdg_key),
                            });
                            break;
                        }
                    }
                }
                if base_ok {
                    grabbed.entry(keycode).or_default().push(GrabbedEntry {
                        action: *action,
                        mods,
                        pressed: false,
                        last_fired: None,
                    });
                    any_grabbed = true;
                } else {
                    for ignored in ignored_mods() {
                        let combined = mods | ignored;
                        if let Ok(c) = conn.ungrab_key(keycode, root, combined) {
                            c.ignore_error();
                        }
                    }
                }
            }

            if any_grabbed {
                ok_actions.insert(*action);
            } else if let Some(err) = last_err {
                errors.push(err);
            }
        }
        let _ = conn.flush();
        (ok_actions, errors)
    }

    fn run_loop(
        cmd_rx: Receiver<X11Command>,
        init_tx: Sender<Result<(), String>>,
        on_action: Arc<dyn Fn(HotkeyAction) + Send + Sync>,
    ) {
        let (conn, screen) = match RustConnection::connect(None) {
            Ok(pair) => pair,
            Err(err) => {
                let _ = init_tx.send(Err(format!("X11 connect failed: {err}")));
                return;
            }
        };

        // Best-effort detectable auto-repeat so held keys don't synthesize fake KeyRelease pairs.
        if let Ok(cookie) = xkb::ConnectionExt::xkb_use_extension(&conn, 1, 0)
            && cookie.reply().is_ok()
            && let Ok(c) = xkb::ConnectionExt::xkb_per_client_flags(
                &conn,
                xkb::ID::USE_CORE_KBD.into(),
                xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
                xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT,
                Default::default(),
                Default::default(),
                Default::default(),
            )
        {
            let _ = c.reply();
        }

        let root = conn.setup().roots[screen].root;
        let _ = init_tx.send(Ok(()));

        let relevant_mask =
            KeyButMask::CONTROL | KeyButMask::SHIFT | KeyButMask::MOD1 | KeyButMask::MOD4;
        let mut grabbed: HashMap<Keycode, Vec<GrabbedEntry>> = HashMap::new();
        let mut active_bindings: Vec<(HotkeyAction, ParsedLinuxHotkey)> = Vec::new();

        loop {
            while let Ok(Some(event)) = conn.poll_for_event() {
                match event {
                    Event::KeyPress(ev) => {
                        let mods = ModMask::from(u16::from(ev.state & relevant_mask));
                        let now = Instant::now();
                        if let Some(entries) = grabbed.get_mut(&ev.detail) {
                            for entry in entries {
                                if entry.mods == mods {
                                    // Never stay permanently stuck if a KeyRelease went to the
                                    // newly-focused capture overlay window.
                                    let is_recent_repeat = entry.pressed
                                        && entry.last_fired.is_some_and(|t| {
                                            now.duration_since(t) < STUCK_RELEASE_TIMEOUT
                                        });
                                    if !is_recent_repeat {
                                        entry.pressed = true;
                                        entry.last_fired = Some(now);
                                        on_action(entry.action);
                                    }
                                }
                            }
                        }
                    }
                    Event::KeyRelease(ev) => {
                        if let Some(entries) = grabbed.get_mut(&ev.detail) {
                            for entry in entries {
                                entry.pressed = false;
                            }
                        }
                    }
                    Event::MappingNotify(_) if !active_bindings.is_empty() => {
                        let _ = grab_bindings(&conn, root, &active_bindings, &mut grabbed);
                    }
                    _ => {}
                }
            }

            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    X11Command::Sync { bindings, reply } => {
                        active_bindings = bindings;
                        let res = grab_bindings(&conn, root, &active_bindings, &mut grabbed);
                        let _ = reply.send(res);
                    }
                    X11Command::UnregisterAll => {
                        active_bindings.clear();
                        ungrab_all(&conn, root, &mut grabbed);
                    }
                    X11Command::Shutdown => {
                        ungrab_all(&conn, root, &mut grabbed);
                        return;
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

#[cfg(target_os = "linux")]
mod portal_backend {
    use std::collections::HashSet;
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::dbus_portal::{
        self, Body, Kind, Message, PORTAL_DEST, PORTAL_PATH, PORTAL_REQUEST_IFACE, Writer,
    };

    use super::{
        HotkeyAction, PortalCommand, action_from_portal_id, action_portal_description,
        action_portal_id,
    };

    const GLOBAL_SHORTCUTS_IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

    pub fn spawn(
        on_action: Arc<dyn Fn(HotkeyAction) + Send + Sync>,
        registered: Arc<Mutex<HashSet<HotkeyAction>>>,
    ) -> Option<Sender<PortalCommand>> {
        let (tx, rx) = channel::<PortalCommand>();
        let spawn_ok = std::thread::Builder::new()
            .name("seepui-wayland-hotkey".into())
            .spawn(move || {
                // Connect and create the portal session on the worker thread so UI startup
                // never blocks if xdg-desktop-portal is slow or absent.
                let Some(mut bus) = dbus_portal::connect_session_bus() else {
                    return;
                };
                let Some(unique_name) = dbus_portal::hello(&mut bus) else {
                    return;
                };
                let Some((session_handle, portal_sender)) = create_session(&mut bus, &unique_name)
                else {
                    return;
                };
                run_portal_loop(
                    bus,
                    unique_name,
                    session_handle,
                    portal_sender,
                    rx,
                    on_action,
                    registered,
                );
            })
            .is_ok();
        spawn_ok.then_some(tx)
    }

    fn create_session(bus: &mut UnixStream, unique_name: &str) -> Option<(String, String)> {
        let sender_seg = dbus_portal::sender_path_segment(unique_name);
        let handle_token = dbus_portal::next_token("seepui_gs");
        let session_token = dbus_portal::next_token("seepui_gssess");
        let mut request_path = format!("{PORTAL_PATH}/request/{sender_seg}/{handle_token}");

        let match_rule = format!(
            "type='signal',sender='{PORTAL_DEST}',interface='{PORTAL_REQUEST_IFACE}',member='Response',path='{request_path}'"
        );
        dbus_portal::add_match(bus, 2, &match_rule)?;

        let mut body = Writer::default();
        body.array(8, |opts| {
            opts.entry("handle_token", "s", |w| w.string(&handle_token));
            opts.entry("session_handle_token", "s", |w| w.string(&session_token));
        });
        let msg = dbus_portal::call(
            3,
            PORTAL_DEST,
            PORTAL_PATH,
            GLOBAL_SHORTCUTS_IFACE,
            "CreateSession",
            "a{sv}",
            body,
        );
        bus.write_all(&msg).ok()?;
        bus.set_read_timeout(Some(Duration::from_secs(3))).ok()?;

        let mut portal_sender: Option<String> = None;
        loop {
            let reply = Message::read(bus)?;
            match reply.kind {
                Kind::Error if reply.reply_to == Some(3) => return None,
                Kind::Return if reply.reply_to == Some(3) => {
                    portal_sender = reply.sender.clone();
                    if let Some(path) = Body::new(&reply.body, reply.big)
                        .string()
                        .map(str::to_owned)
                        && path != request_path
                    {
                        let rule = format!(
                            "type='signal',sender='{PORTAL_DEST}',interface='{PORTAL_REQUEST_IFACE}',member='Response',path='{path}'"
                        );
                        dbus_portal::add_match(bus, 4, &rule)?;
                        request_path = path;
                    }
                }
                Kind::Signal
                    if reply.member.as_deref() == Some("Response")
                        && reply.path.as_deref() == Some(request_path.as_str())
                        && portal_sender.is_some()
                        && reply.sender == portal_sender =>
                {
                    let mut reader = Body::new(&reply.body, reply.big);
                    if reader.u32()? != 0 {
                        return None;
                    }
                    let mut session_handle = None;
                    reader.entries(|b, key, sig| {
                        if key == "session_handle" && (sig == "s" || sig == "o") {
                            session_handle = b.string().map(str::to_owned);
                            Some(())
                        } else {
                            b.skip(sig)
                        }
                    })?;
                    return Some((session_handle?, portal_sender?));
                }
                _ => {}
            }
        }
    }

    fn bind_shortcuts(
        bus: &mut UnixStream,
        unique_name: &str,
        session_handle: &str,
        serial: &mut u32,
        specs: &[(HotkeyAction, String)],
    ) -> Option<String> {
        let sender_seg = dbus_portal::sender_path_segment(unique_name);
        let handle_token = dbus_portal::next_token("seepui_bind");
        let request_path = format!("{PORTAL_PATH}/request/{sender_seg}/{handle_token}");
        *serial += 1;
        let match_rule = format!(
            "type='signal',sender='{PORTAL_DEST}',interface='{PORTAL_REQUEST_IFACE}',member='Response',path='{request_path}'"
        );
        dbus_portal::add_match(bus, *serial, &match_rule)?;

        let mut body = Writer::default();
        body.object_path(session_handle);
        body.array(8, |arr| {
            for (action, trigger) in specs {
                arr.structure(|s| {
                    s.string(action_portal_id(*action));
                    s.array(8, |props| {
                        props.entry("description", "s", |w| {
                            w.string(action_portal_description(*action));
                        });
                        props.entry("preferred_trigger", "s", |w| w.string(trigger));
                    });
                });
            }
        });
        body.string(""); // parent_window
        body.array(8, |opts| {
            opts.entry("handle_token", "s", |w| w.string(&handle_token));
        });

        *serial += 1;
        let msg = dbus_portal::call(
            *serial,
            PORTAL_DEST,
            PORTAL_PATH,
            GLOBAL_SHORTCUTS_IFACE,
            "BindShortcuts",
            "oa(sa{sv})sa{sv}",
            body,
        );
        bus.write_all(&msg).ok()?;
        Some(request_path)
    }

    fn run_portal_loop(
        mut bus: UnixStream,
        unique_name: String,
        session_handle: String,
        portal_sender: String,
        rx: Receiver<PortalCommand>,
        on_action: Arc<dyn Fn(HotkeyAction) + Send + Sync>,
        registered: Arc<Mutex<HashSet<HotkeyAction>>>,
    ) {
        let mut serial: u32 = 10;
        let activated_rule = format!(
            "type='signal',sender='{PORTAL_DEST}',interface='{GLOBAL_SHORTCUTS_IFACE}',member='Activated'"
        );
        if dbus_portal::add_match(&mut bus, serial, &activated_rule).is_none() {
            return;
        }
        let _ = bus.set_read_timeout(Some(Duration::from_millis(80)));

        let mut pending_bind_request: Option<(String, Vec<HotkeyAction>)> = None;

        loop {
            loop {
                match rx.try_recv() {
                    Ok(PortalCommand::Sync(specs)) => {
                        if specs.is_empty() {
                            continue;
                        }
                        let actions: Vec<HotkeyAction> = specs.iter().map(|(a, _)| *a).collect();
                        if let Some(req_path) = bind_shortcuts(
                            &mut bus,
                            &unique_name,
                            &session_handle,
                            &mut serial,
                            &specs,
                        ) {
                            pending_bind_request = Some((req_path, actions));
                        }
                    }
                    Ok(PortalCommand::Shutdown) | Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => break,
                }
            }

            let msg = match Message::read_outcome(&mut bus) {
                dbus_portal::ReadOutcome::Message(msg) => msg,
                dbus_portal::ReadOutcome::Timeout => continue,
                dbus_portal::ReadOutcome::Closed => return,
            };

            if msg.kind == Kind::Signal && msg.sender.as_deref() == Some(portal_sender.as_str()) {
                if msg.interface.as_deref() == Some(GLOBAL_SHORTCUTS_IFACE)
                    && msg.member.as_deref() == Some("Activated")
                {
                    let mut reader = Body::new(&msg.body, msg.big);
                    if let (Some(sess), Some(id)) = (reader.string(), reader.string())
                        && sess == session_handle
                        && let Some(action) = action_from_portal_id(id)
                    {
                        on_action(action);
                    }
                } else if msg.member.as_deref() == Some("Response")
                    && let Some((ref req_path, ref actions)) = pending_bind_request
                    && msg.path.as_deref() == Some(req_path.as_str())
                {
                    let mut reader = Body::new(&msg.body, msg.big);
                    if reader.u32() == Some(0)
                        && let Ok(mut guard) = registered.lock()
                    {
                        guard.clear();
                        guard.extend(actions.iter().copied());
                    }
                    pending_bind_request = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_specs_and_formats_xdg_triggers() {
        let hk1 = parse_linux_hotkey_spec("CmdOrCtrl+Shift+A").unwrap();
        assert!(hk1.ctrl && hk1.shift && !hk1.alt && !hk1.meta);
        assert_eq!(hk1.x11_keysyms, &[0x0061, 0x0041]);
        assert_eq!(hk1.to_xdg_trigger(), "CTRL+SHIFT+a");

        let hk2 = parse_linux_hotkey_spec("Ctrl+Alt+A").unwrap();
        assert_eq!(hk2.to_xdg_trigger(), "CTRL+ALT+a");

        let hk3 = parse_linux_hotkey_spec("Super+Shift+F1").unwrap();
        assert_eq!(hk3.to_xdg_trigger(), "SHIFT+LOGO+F1");
    }

    #[test]
    fn roundtrips_portal_action_ids() {
        for action in [
            HotkeyAction::Capture,
            HotkeyAction::CaptureFullscreen,
            HotkeyAction::PinClipboard,
            HotkeyAction::CodeImage,
        ] {
            assert_eq!(action_from_portal_id(action_portal_id(action)), Some(action));
        }
    }
}
