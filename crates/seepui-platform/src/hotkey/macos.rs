//! Native macOS global hotkey backend combining Carbon `RegisterEventHotKey`
//! (with automatic non-exclusive fallback when another app or macOS Service shares the shortcut)
//! plus `NSEvent` global and local key-down monitors with deduplication.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

use super::HotkeyAction;

const DEDUP_WINDOW: Duration = Duration::from_millis(180);

// Carbon HIToolbox / CarbonEvents constants & FFI.
#[allow(non_camel_case_types)]
type OSStatus = i32;
#[allow(non_camel_case_types)]
type OSType = u32;
#[allow(non_camel_case_types)]
type OptionBits = u32;
#[allow(non_camel_case_types)]
type EventKind = u32;
#[allow(non_camel_case_types)]
type EventParamName = OSType;
#[allow(non_camel_case_types)]
type EventParamType = OSType;
#[allow(non_camel_case_types)]
type ByteCount = std::os::raw::c_ulong;
#[allow(non_camel_case_types)]
type ItemCount = std::os::raw::c_ulong;

#[repr(C)]
struct OpaqueEventRef {
    _unused: [u8; 0],
}
type EventRef = *mut OpaqueEventRef;

#[repr(C)]
struct OpaqueEventHandlerRef {
    _unused: [u8; 0],
}
type EventHandlerRef = *mut OpaqueEventHandlerRef;

#[repr(C)]
struct OpaqueEventHandlerCallRef {
    _unused: [u8; 0],
}
type EventHandlerCallRef = *mut OpaqueEventHandlerCallRef;

#[repr(C)]
struct OpaqueEventTargetRef {
    _unused: [u8; 0],
}
type EventTargetRef = *mut OpaqueEventTargetRef;

#[repr(C)]
struct OpaqueEventHotKeyRef {
    _unused: [u8; 0],
}
type EventHotKeyRef = *mut OpaqueEventHotKeyRef;

type EventHandlerUPP = Option<
    unsafe extern "C" fn(
        in_handler_call_ref: EventHandlerCallRef,
        in_event: EventRef,
        in_user_data: *mut c_void,
    ) -> OSStatus,
>;

#[repr(C, packed(2))]
#[derive(Debug, Copy, Clone)]
struct EventHotKeyID {
    signature: OSType,
    id: u32,
}

#[repr(C, packed(2))]
#[derive(Debug, Copy, Clone)]
struct EventTypeSpec {
    event_class: OSType,
    event_kind: EventKind,
}

const NO_ERR: OSStatus = 0;
const EVENT_HOT_KEY_EXISTS_ERR: OSStatus = -9878;
const EVENT_NOT_HANDLED_ERR: OSStatus = -9874;
const K_EVENT_CLASS_KEYBOARD: OSType = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: EventKind = 5;
const K_EVENT_PARAM_DIRECT_OBJECT: EventParamName = u32::from_be_bytes(*b"----");
const TYPE_EVENT_HOT_KEY_ID: EventParamType = u32::from_be_bytes(*b"hkid");
const K_EVENT_HOT_KEY_EXCLUSIVE: OptionBits = 1 << 0;
const HOTKEY_SIGNATURE: OSType = u32::from_be_bytes(*b"SPUI");

// Carbon modifier bitmasks (`cmdKey`, `shiftKey`, `optionKey`, `controlKey`).
const CARBON_CMD_KEY: u32 = 1 << 8; // 256
const CARBON_SHIFT_KEY: u32 = 1 << 9; // 512
const CARBON_OPTION_KEY: u32 = 1 << 11; // 2048
const CARBON_CONTROL_KEY: u32 = 1 << 12; // 4096

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        in_target: EventTargetRef,
        in_handler: EventHandlerUPP,
        in_num_types: ItemCount,
        in_list: *const EventTypeSpec,
        in_user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus;
    fn RemoveEventHandler(in_handler_ref: EventHandlerRef) -> OSStatus;
    fn RegisterEventHotKey(
        in_hot_key_code: u32,
        in_hot_key_modifiers: u32,
        in_hot_key_id: EventHotKeyID,
        in_target: EventTargetRef,
        in_options: OptionBits,
        out_ref: *mut EventHotKeyRef,
    ) -> OSStatus;
    fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> OSStatus;
    fn GetEventKind(in_event: EventRef) -> EventKind;
    fn GetEventParameter(
        in_event: EventRef,
        in_name: EventParamName,
        in_desired_type: EventParamType,
        out_actual_type: *mut EventParamType,
        in_buffer_size: ByteCount,
        out_actual_size: *mut ByteCount,
        out_data: *mut c_void,
    ) -> OSStatus;
}

/// Parsed macOS shortcut specification using hardware virtual keycode + modifier booleans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MacHotkeySpec {
    pub keycode: u16,
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl MacHotkeySpec {
    pub(crate) fn carbon_modifiers(self) -> u32 {
        let mut mods = 0_u32;
        if self.cmd {
            mods |= CARBON_CMD_KEY;
        }
        if self.shift {
            mods |= CARBON_SHIFT_KEY;
        }
        if self.alt {
            mods |= CARBON_OPTION_KEY;
        }
        if self.ctrl {
            mods |= CARBON_CONTROL_KEY;
        }
        mods
    }

    pub(crate) fn matches_ns_event(self, keycode: u16, flags: NSEventModifierFlags) -> bool {
        if keycode != self.keycode {
            return false;
        }
        let relevant = flags
            & (NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option
                | NSEventModifierFlags::Shift);
        let has_cmd = relevant.contains(NSEventModifierFlags::Command);
        let has_ctrl = relevant.contains(NSEventModifierFlags::Control);
        let has_alt = relevant.contains(NSEventModifierFlags::Option);
        let has_shift = relevant.contains(NSEventModifierFlags::Shift);
        has_cmd == self.cmd
            && has_ctrl == self.ctrl
            && has_alt == self.alt
            && has_shift == self.shift
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveBinding {
    id: u32,
    action: HotkeyAction,
    spec: MacHotkeySpec,
}

struct SharedState {
    bindings: Mutex<Vec<ActiveBinding>>,
    last_fired: Mutex<HashMap<HotkeyAction, Instant>>,
    callback: Arc<dyn Fn(HotkeyAction) + Send + Sync + 'static>,
}

impl SharedState {
    fn dispatch(&self, action: HotkeyAction) {
        let now = Instant::now();
        if let Ok(mut guard) = self.last_fired.lock() {
            if let Some(prev) = guard.get(&action)
                && now.duration_since(*prev) < DEDUP_WINDOW {
                    return;
                }
            guard.insert(action, now);
        }
        (self.callback)(action);
    }

    fn match_ns_key_event(
        &self,
        keycode: u16,
        flags: NSEventModifierFlags,
    ) -> Option<HotkeyAction> {
        let guard = self.bindings.lock().ok()?;
        guard
            .iter()
            .find(|b| b.spec.matches_ns_event(keycode, flags))
            .map(|b| b.action)
    }

    fn action_for_id(&self, id: u32) -> Option<HotkeyAction> {
        let guard = self.bindings.lock().ok()?;
        guard.iter().find(|b| b.id == id).map(|b| b.action)
    }
}

unsafe extern "C" fn carbon_hotkey_handler(
    _next_handler: EventHandlerCallRef,
    event: EventRef,
    user_data: *mut c_void,
) -> OSStatus {
    if user_data.is_null() {
        return EVENT_NOT_HANDLED_ERR;
    }
    let kind = unsafe { GetEventKind(event) };
    if kind != K_EVENT_HOT_KEY_PRESSED {
        return EVENT_NOT_HANDLED_ERR;
    }

    let mut hotkey_id = EventHotKeyID {
        signature: 0,
        id: 0,
    };
    let status = unsafe {
        GetEventParameter(
            event,
            K_EVENT_PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            ptr::null_mut(),
            std::mem::size_of::<EventHotKeyID>() as ByteCount,
            ptr::null_mut(),
            (&mut hotkey_id as *mut EventHotKeyID).cast::<c_void>(),
        )
    };
    if status != NO_ERR || hotkey_id.signature != HOTKEY_SIGNATURE {
        return EVENT_NOT_HANDLED_ERR;
    }

    let shared = unsafe { &*(user_data.cast::<SharedState>()) };
    if let Some(action) = shared.action_for_id(hotkey_id.id) {
        shared.dispatch(action);
        NO_ERR
    } else {
        EVENT_NOT_HANDLED_ERR
    }
}

pub(crate) struct MacHotkeyBackend {
    shared: Arc<SharedState>,
    carbon_handler_ref: Option<EventHandlerRef>,
    carbon_hotkeys: Vec<EventHotKeyRef>,
    global_monitor: Option<Retained<AnyObject>>,
    local_monitor: Option<Retained<AnyObject>>,
    registered_actions: HashSet<HotkeyAction>,
    active_specs: Option<(String, String, String, String)>,
}

impl MacHotkeyBackend {
    pub(crate) fn new(
        on_action: impl Fn(HotkeyAction) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let shared = Arc::new(SharedState {
            bindings: Mutex::new(Vec::new()),
            last_fired: Mutex::new(HashMap::new()),
            callback: Arc::new(on_action),
        });

        // 1. Install Carbon Application Event Handler for background global hotkeys (works without Accessibility).
        let event_types = [EventTypeSpec {
            event_class: K_EVENT_CLASS_KEYBOARD,
            event_kind: K_EVENT_HOT_KEY_PRESSED,
        }];
        let mut handler_ref: EventHandlerRef = ptr::null_mut();
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                Some(carbon_hotkey_handler),
                event_types.len() as ItemCount,
                event_types.as_ptr(),
                Arc::as_ptr(&shared).cast::<c_void>() as *mut c_void,
                &mut handler_ref,
            )
        };
        let carbon_handler_ref = if status == NO_ERR && !handler_ref.is_null() {
            Some(handler_ref)
        } else {
            None
        };

        // 2. Install NSEvent global keyDown monitor (catches background hotkeys even if another app
        //    or macOS Service holds the key exclusively when Accessibility/Input Monitoring is granted).
        let global_shared = Arc::clone(&shared);
        let global_block = RcBlock::new(move |event_ptr: NonNull<NSEvent>| {
            let event = unsafe { event_ptr.as_ref() };
            if event.isARepeat() {
                return;
            }
            if let Some(action) =
                global_shared.match_ns_key_event(event.keyCode(), event.modifierFlags())
            {
                global_shared.dispatch(action);
            }
        });
        let global_monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::KeyDown,
            &global_block,
        );

        // 3. Install NSEvent local keyDown monitor (catches hotkeys whenever any SeePUI window is focused
        //    and consumes the event so AppKit does not beep).
        let local_shared = Arc::clone(&shared);
        let local_block = RcBlock::new(move |event_ptr: NonNull<NSEvent>| -> *mut NSEvent {
            let event = unsafe { event_ptr.as_ref() };
            if !event.isARepeat()
                && let Some(action) =
                    local_shared.match_ns_key_event(event.keyCode(), event.modifierFlags())
                {
                    local_shared.dispatch(action);
                    return ptr::null_mut();
                }
            event_ptr.as_ptr()
        });
        let local_monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown,
                &local_block,
            )
        };

        if carbon_handler_ref.is_none() && global_monitor.is_none() && local_monitor.is_none() {
            return Err("failed to initialize macOS hotkey monitors".into());
        }

        Ok(Self {
            shared,
            carbon_handler_ref,
            carbon_hotkeys: Vec::new(),
            global_monitor,
            local_monitor,
            registered_actions: HashSet::new(),
            active_specs: None,
        })
    }

    pub(crate) fn is_registered(&self, action: HotkeyAction) -> bool {
        self.registered_actions.contains(&action)
    }

    pub(crate) fn sync_bindings(
        &mut self,
        capture_spec: &str,
        capture_fullscreen_spec: &str,
        pin_spec: &str,
        code_image_spec: &str,
    ) -> Result<(), String> {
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
        let mut active_bindings = Vec::new();
        let pairs = [
            (1_u32, HotkeyAction::Capture, capture_spec),
            (2_u32, HotkeyAction::PinClipboard, pin_spec),
            (3_u32, HotkeyAction::CodeImage, code_image_spec),
            (4_u32, HotkeyAction::CaptureFullscreen, capture_fullscreen_spec),
        ];

        for (id, action, raw_spec) in pairs {
            let trimmed = raw_spec.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(parsed) = parse_macos_hotkey_spec(trimmed) else {
                errors.push(format!("unsupported shortcut: {trimmed}"));
                continue;
            };
            if active_bindings
                .iter()
                .any(|existing: &ActiveBinding| existing.spec == parsed)
            {
                continue;
            }

            // Always register in the shared table so NSEvent global & local monitors work immediately.
            active_bindings.push(ActiveBinding {
                id,
                action,
                spec: parsed,
            });

            // Register with Carbon for background delivery without requiring Accessibility permissions.
            // Try exclusive first, then automatically fall back to non-exclusive (`0`) if macOS Services
            // or another app already registered the same key combination (e.g. `Cmd+Shift+A`).
            let mut carbon_ok = false;
            if self.carbon_handler_ref.is_some() {
                let hotkey_id = EventHotKeyID {
                    signature: HOTKEY_SIGNATURE,
                    id,
                };
                let mut hk_ref: EventHotKeyRef = ptr::null_mut();
                let mut status = unsafe {
                    RegisterEventHotKey(
                        u32::from(parsed.keycode),
                        parsed.carbon_modifiers(),
                        hotkey_id,
                        GetApplicationEventTarget(),
                        K_EVENT_HOT_KEY_EXCLUSIVE,
                        &mut hk_ref,
                    )
                };
                if status == EVENT_HOT_KEY_EXISTS_ERR {
                    hk_ref = ptr::null_mut();
                    status = unsafe {
                        RegisterEventHotKey(
                            u32::from(parsed.keycode),
                            parsed.carbon_modifiers(),
                            hotkey_id,
                            GetApplicationEventTarget(),
                            0,
                            &mut hk_ref,
                        )
                    };
                }
                if status == NO_ERR && !hk_ref.is_null() {
                    self.carbon_hotkeys.push(hk_ref);
                    carbon_ok = true;
                } else {
                    errors.push(format!("{trimmed}: Carbon OSStatus {status}"));
                }
            }

            if carbon_ok || self.global_monitor.is_some() || self.local_monitor.is_some() {
                self.registered_actions.insert(action);
            }
        }

        if let Ok(mut guard) = self.shared.bindings.lock() {
            *guard = active_bindings;
        }
        self.active_specs = Some(desired);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    pub(crate) fn suspend(&mut self) {
        if self.active_specs.is_some()
            || !self.carbon_hotkeys.is_empty()
            || !self.registered_actions.is_empty()
        {
            self.unregister_all_inner();
            self.active_specs = None;
        }
    }

    fn unregister_all_inner(&mut self) {
        for hk_ref in self.carbon_hotkeys.drain(..) {
            unsafe {
                let _ = UnregisterEventHotKey(hk_ref);
            }
        }
        self.registered_actions.clear();
        if let Ok(mut guard) = self.shared.bindings.lock() {
            guard.clear();
        }
    }
}

impl Drop for MacHotkeyBackend {
    fn drop(&mut self) {
        self.unregister_all_inner();
        if let Some(handler_ref) = self.carbon_handler_ref.take() {
            unsafe {
                let _ = RemoveEventHandler(handler_ref);
            }
        }
        if let Some(monitor) = self.global_monitor.take() {
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
        if let Some(monitor) = self.local_monitor.take() {
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
    }
}

/// Parses a persisted shortcut spec (e.g. `"CmdOrCtrl+Shift+A"`, `"Ctrl+Cmd+1"`, `"Alt+F4"`)
/// into a macOS virtual keycode and modifier flags.
pub(crate) fn parse_macos_hotkey_spec(spec: &str) -> Option<MacHotkeySpec> {
    let mut cmd = false;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key_token: Option<&str> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "cmdorctrl" | "cmd" | "command" | "super" | "meta" | "win" => cmd = true,
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            _ => key_token = Some(raw),
        }
    }

    let keycode = parse_macos_keycode(key_token?)?;
    Some(MacHotkeySpec {
        keycode,
        cmd,
        ctrl,
        alt,
        shift,
    })
}

/// Maps key token strings into Apple HIToolbox / `NSEvent` ANSI hardware virtual keycodes.
pub(crate) fn parse_macos_keycode(token: &str) -> Option<u16> {
    let upper = token.trim().to_ascii_uppercase();
    let code = match upper.as_str() {
        "A" | "KEYA" => 0x00,
        "S" | "KEYS" => 0x01,
        "D" | "KEYD" => 0x02,
        "F" | "KEYF" => 0x03,
        "H" | "KEYH" => 0x04,
        "G" | "KEYG" => 0x05,
        "Z" | "KEYZ" => 0x06,
        "X" | "KEYX" => 0x07,
        "C" | "KEYC" => 0x08,
        "V" | "KEYV" => 0x09,
        "B" | "KEYB" => 0x0B,
        "Q" | "KEYQ" => 0x0C,
        "W" | "KEYW" => 0x0D,
        "E" | "KEYE" => 0x0E,
        "R" | "KEYR" => 0x0F,
        "Y" | "KEYY" => 0x10,
        "T" | "KEYT" => 0x11,
        "1" | "DIGIT1" => 0x12,
        "2" | "DIGIT2" => 0x13,
        "3" | "DIGIT3" => 0x14,
        "4" | "DIGIT4" => 0x15,
        "6" | "DIGIT6" => 0x16,
        "5" | "DIGIT5" => 0x17,
        "=" | "EQUAL" => 0x18,
        "9" | "DIGIT9" => 0x19,
        "7" | "DIGIT7" => 0x1A,
        "-" | "MINUS" => 0x1B,
        "8" | "DIGIT8" => 0x1C,
        "0" | "DIGIT0" => 0x1D,
        "]" | "BRACKETRIGHT" => 0x1E,
        "O" | "KEYO" => 0x1F,
        "U" | "KEYU" => 0x20,
        "[" | "BRACKETLEFT" => 0x21,
        "I" | "KEYI" => 0x22,
        "P" | "KEYP" => 0x23,
        "ENTER" | "RETURN" => 0x24,
        "L" | "KEYL" => 0x25,
        "J" | "KEYJ" => 0x26,
        "'" | "QUOTE" => 0x27,
        "K" | "KEYK" => 0x28,
        ";" | "SEMICOLON" => 0x29,
        "\\" | "BACKSLASH" => 0x2A,
        "," | "COMMA" => 0x2B,
        "/" | "SLASH" => 0x2C,
        "N" | "KEYN" => 0x2D,
        "M" | "KEYM" => 0x2E,
        "." | "PERIOD" => 0x2F,
        "TAB" => 0x30,
        "SPACE" => 0x31,
        "`" | "BACKQUOTE" => 0x32,
        "BACKSPACE" => 0x33,
        "F5" => 0x60,
        "F6" => 0x61,
        "F7" => 0x62,
        "F3" => 0x63,
        "F8" => 0x64,
        "F9" => 0x65,
        "F11" => 0x67,
        "F10" => 0x6D,
        "F12" => 0x6F,
        "HOME" => 0x73,
        "PAGEUP" => 0x74,
        "DELETE" => 0x75,
        "F4" => 0x76,
        "END" => 0x77,
        "F2" => 0x78,
        "PAGEDOWN" => 0x79,
        "F1" => 0x7A,
        "LEFT" | "ARROWLEFT" => 0x7B,
        "RIGHT" | "ARROWRIGHT" => 0x7C,
        "DOWN" | "ARROWDOWN" => 0x7D,
        "UP" | "ARROWUP" => 0x7E,
        _ => return None,
    };
    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_matches_macos_hotkeys() {
        let s1 = parse_macos_hotkey_spec("CmdOrCtrl+Shift+A").unwrap();
        assert_eq!(s1.keycode, 0x00);
        assert!(s1.cmd && s1.shift && !s1.ctrl && !s1.alt);
        assert_eq!(s1.carbon_modifiers(), CARBON_CMD_KEY | CARBON_SHIFT_KEY);
        assert!(s1.matches_ns_event(
            0x00,
            NSEventModifierFlags::Command
                | NSEventModifierFlags::Shift
                | NSEventModifierFlags::CapsLock
        ));
        assert!(!s1.matches_ns_event(0x00, NSEventModifierFlags::Command));

        let s2 = parse_macos_hotkey_spec("Ctrl+Cmd+1").unwrap();
        assert_eq!(s2.keycode, 0x12);
        assert!(s2.ctrl && s2.cmd && !s2.shift && !s2.alt);

        let s3 = parse_macos_hotkey_spec("Alt+F4").unwrap();
        assert_eq!(s3.keycode, 0x76);
        assert!(s3.alt && !s3.cmd && !s3.ctrl && !s3.shift);
    }
}
