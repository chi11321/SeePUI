use std::sync::Mutex;
use std::time::Duration;

use cpui::{CursorIcon, Key, KeyCode, Shortcut, Style, Ui, t};
use seepui_platform::LiveModifiers;

/// Tracks the last physical shortcut key consumed via the Windows `GetAsyncKeyState` fallback so
/// holding down a `Ctrl+Alt+<key>` combo never double-triggers across frames or fires immediately
/// after finishing shortcut recording.
static LAST_CONSUMED_FALLBACK_KEY: Mutex<Option<&'static str>> = Mutex::new(None);

fn seed_windows_fallback_key() {
    let cur = seepui_platform::current_pressed_shortcut_key();
    if let Ok(mut guard) = LAST_CONSUMED_FALLBACK_KEY.lock() {
        *guard = cur;
    }
}

fn peek_windows_fallback_key() -> Option<&'static str> {
    let cur = seepui_platform::current_pressed_shortcut_key();
    let Ok(mut guard) = LAST_CONSUMED_FALLBACK_KEY.lock() else {
        return cur;
    };
    if *guard != cur {
        *guard = None;
    }
    if *guard == cur {
        return None;
    }
    cur
}

fn consume_windows_fallback_key(key: &'static str) {
    if let Ok(mut guard) = LAST_CONSUMED_FALLBACK_KEY.lock() {
        *guard = Some(key);
    }
}

/// Splits a persisted shortcut string (e.g. `"CmdOrCtrl+Shift+A"`) into visual keycap labels.
pub fn keycaps_for(spec: &str) -> Vec<String> {
    spec.split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(display_keycap)
        .collect()
}

/// Formats a shortcut string concisely for tooltips and shortcut inputs
/// (e.g. `"⌘⇧A"` on macOS, `"Ctrl+Shift+A"` on Win/Linux, `"1"`).
pub fn format_shortcut_hint(spec: &str) -> String {
    let caps = keycaps_for(spec);
    #[cfg(target_os = "macos")]
    {
        caps.join("")
    }
    #[cfg(not(target_os = "macos"))]
    {
        caps.join("+")
    }
}

/// Renders a horizontal row of keyboard keycap badges (`ui.kbd(...)`) for `spec`.
pub fn render_keycaps(ui: &mut Ui<'_>, spec: &str) {
    let caps = keycaps_for(spec);
    if caps.is_empty() {
        return;
    }
    ui.container(Style::row().gap(4)).children(|ui| {
        for cap in caps {
            ui.kbd(cap);
        }
    });
}

/// Checks whether any shortcut pressed this frame matches `spec` (supporting both modifier combos
/// like `CmdOrCtrl+S` and single-key post-capture tool shortcuts like `1`, `O`, `P`, `L`).
pub fn shortcut_triggered(ui: &Ui<'_>, spec: &str) -> bool {
    let Some(expected) = parse_spec(spec) else {
        return false;
    };
    let live = merge_live_mods(seepui_platform::current_modifiers(), ui);

    // 1. Check structured shortcuts from CPUI.
    for sc in &ui.input().shortcuts {
        let actual_mods = merge_shortcut_mods(sc.mods, live);
        if actual_mods == expected.mods && keycode_matches(sc.key, &expected.key) {
            return true;
        }
    }

    // 2. Check named keys (F1..F12, Enter, Tab, etc.) merged with live OS modifiers.
    for key in &ui.input().keys {
        if live == expected.mods
            && format_named_key(*key).is_some_and(|n| n.eq_ignore_ascii_case(&expected.key))
        {
            return true;
        }
    }

    // 3. For unmodified single-character shortcuts (e.g. `1`, `O`, `P`, `L`), CPUI delivers the key
    //    via `ui.input().text` rather than `ui.input().shortcuts`.
    if expected.mods == LiveModifiers::default() && live == LiveModifiers::default() {
        if expected.key.chars().count() == 1 {
            if let Some(expected_ch) = expected.key.chars().next() {
                if ui
                    .input()
                    .text
                    .chars()
                    .any(|c| c.to_ascii_lowercase() == expected_ch)
                {
                    return true;
                }
            }
        }
    }

    // 4. Windows fallback for `Ctrl+Alt+<key>` combos where `winit`'s `ToUnicodeEx` reports
    //    `Key::Unidentified` on non-AltGr layouts (US/Chinese) and `cpui` omits `input.shortcuts`.
    if expected.mods.ctrl && expected.mods.alt && live == expected.mods {
        if let Some(key_name) = peek_windows_fallback_key() {
            if key_name.eq_ignore_ascii_case(&expected.key) {
                consume_windows_fallback_key(key_name);
                return true;
            }
        }
    }

    false
}

/// Renders a Winc-style shortcut recorder input for global OS hotkeys (requires modifiers or F-keys).
/// Left-click starts recording; right-click clears/removes the shortcut.
pub fn render_shortcut_recorder(ui: &mut Ui<'_>, spec: &mut String, recording: &mut bool) {
    render_shortcut_recorder_impl(ui, spec, recording, false);
}

/// Renders a Winc-style shortcut recorder input for in-overlay tool hotkeys (accepts single keys or combos).
/// Left-click starts recording; right-click clears/removes the shortcut.
pub fn render_tool_shortcut_recorder(ui: &mut Ui<'_>, spec: &mut String, recording: &mut bool) {
    render_shortcut_recorder_impl(ui, spec, recording, true);
}

fn render_shortcut_recorder_impl(
    ui: &mut Ui<'_>,
    spec: &mut String,
    recording: &mut bool,
    allow_single_key: bool,
) {
    let live = merge_live_mods(seepui_platform::current_modifiers(), ui);

    if *recording {
        // Poll lightly while recording so live modifier badges (`Alt+…`, `Ctrl+Alt+…`, `Win+…`)
        // update immediately on Windows/Linux where `cpui` only redraws on Shift/Command changes.
        ui.request_repaint_after(Duration::from_millis(32));
        if ui.key_pressed(Key::Escape) {
            *recording = false;
        } else if let Some(formatted) = capture_shortcut_from_input(ui, live, allow_single_key) {
            *spec = formatted;
            *recording = false;
            seed_windows_fallback_key();
        }
    }

    let theme = ui.theme().clone();
    let (display_text, text_color, text_size) = if *recording {
        let held = format_live_modifiers(live);
        if held.is_empty() {
            (
                t!("hotkey-recording").to_string(),
                theme.muted_foreground,
                12.0,
            )
        } else {
            (held, theme.foreground, 12.5)
        }
    } else {
        let hint = format_shortcut_hint(spec);
        if hint.is_empty() {
            (
                t!("hotkey-unassigned").to_string(),
                theme.muted_foreground,
                12.0,
            )
        } else {
            (hint, theme.foreground, 12.5)
        }
    };

    let (border_w, border_color) = if *recording {
        (1.5, theme.accent)
    } else {
        (1.0, theme.border)
    };

    let (_, resp) = ui
        .container(
            Style::row()
                .min_w(136.0)
                .h(30.0)
                .px(12.0)
                .rounded(6.0)
                .items_center()
                .justify_center()
                .bg(theme.background)
                .border(border_w, border_color),
        )
        .text_size(text_size)
        .text_color(text_color)
        .children_with_response(|ui| {
            ui.text(&display_text);
        });

    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }

    if !*recording {
        ui.tooltip(&resp, t!("hotkey-edit-hint"));
    }

    if resp.secondary_clicked() {
        spec.clear();
        *recording = false;
    } else if resp.clicked() {
        *recording = true;
        seed_windows_fallback_key();
    } else if *recording && ui.input().pressed && !resp.hovered() {
        *recording = false;
    }
}

fn merge_live_mods(mut live: LiveModifiers, ui: &Ui<'_>) -> LiveModifiers {
    live.shift |= ui.input().shift;
    #[cfg(target_os = "macos")]
    {
        live.cmd |= ui.input().command;
    }
    #[cfg(not(target_os = "macos"))]
    {
        live.ctrl |= ui.input().command;
    }
    live
}

fn merge_shortcut_mods(mods: cpui::Mods, live: LiveModifiers) -> LiveModifiers {
    LiveModifiers {
        cmd: mods.cmd || live.cmd,
        ctrl: mods.ctrl || live.ctrl,
        alt: mods.alt || live.alt,
        shift: mods.shift || live.shift,
    }
}

fn live_modifier_keycaps(mods: LiveModifiers) -> Vec<String> {
    let mut out = Vec::new();
    if mods.ctrl {
        out.push(display_keycap("Ctrl"));
    }
    if mods.alt {
        out.push(display_keycap("Alt"));
    }
    if mods.shift {
        out.push(display_keycap("Shift"));
    }
    if mods.cmd {
        out.push(display_keycap("Cmd"));
    }
    out
}

fn format_live_modifiers(mods: LiveModifiers) -> String {
    let caps = live_modifier_keycaps(mods);
    if caps.is_empty() {
        return String::new();
    }
    #[cfg(target_os = "macos")]
    {
        format!("{}…", caps.join(""))
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!("{}+…", caps.join("+"))
    }
}

fn is_function_key(key: Key) -> bool {
    matches!(
        key,
        Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
    )
}

fn capture_shortcut_from_input(
    ui: &Ui<'_>,
    live: LiveModifiers,
    allow_single_key: bool,
) -> Option<String> {
    let has_primary_mod = live.cmd || live.ctrl || live.alt;

    // 1. Primary path: structured CPUI shortcuts merged with real-time OS modifier flags.
    for sc in &ui.input().shortcuts {
        let merged = merge_shortcut_mods(sc.mods, live);
        let has_mod = merged.cmd || merged.ctrl || merged.alt;
        let is_fn = matches!(sc.key, KeyCode::Named(k) if is_function_key(k));
        if allow_single_key || has_mod || is_fn {
            if let Some(formatted) = format_shortcut(*sc, live) {
                return Some(formatted);
            }
        }
    }

    // 2. Fallback: editing/named keys in `input.keys` merged with live OS modifiers.
    for key in &ui.input().keys {
        if *key == Key::Escape {
            continue;
        }
        if !allow_single_key && !has_primary_mod && !is_function_key(*key) {
            continue;
        }
        if let Some(key_name) = format_named_key(*key) {
            return Some(join_mods_and_key(live, key_name));
        }
    }

    // 3. Typed character (with modifiers, or single ASCII letter/digit for in-overlay tool hotkeys).
    if has_primary_mod || allow_single_key {
        if let Some(ch) = ui.input().text.chars().find(|c| {
            if has_primary_mod {
                !c.is_control() && !c.is_whitespace()
            } else {
                c.is_ascii_alphanumeric()
            }
        }) {
            let effective_mods = if has_primary_mod {
                live
            } else {
                LiveModifiers::default()
            };
            return Some(join_mods_and_key(
                effective_mods,
                ch.to_ascii_uppercase().to_string(),
            ));
        }
    }

    // 4. Windows physical-key fallback for combos such as `Ctrl+Alt+A` where `winit` emits
    //    `Key::Unidentified` on non-AltGr layouts and `cpui` drops the key from `input.shortcuts`.
    if let Some(key_name) = peek_windows_fallback_key() {
        if let Some(formatted) = format_fallback_shortcut(live, key_name, allow_single_key) {
            consume_windows_fallback_key(key_name);
            return Some(formatted);
        }
    }

    None
}

fn is_function_key_name(key_name: &str) -> bool {
    matches!(
        key_name,
        "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F8" | "F9" | "F10" | "F11" | "F12"
    )
}

fn format_fallback_shortcut(
    live: LiveModifiers,
    key_name: &str,
    allow_single_key: bool,
) -> Option<String> {
    let has_primary_mod = live.cmd || live.ctrl || live.alt;
    let is_fn = is_function_key_name(key_name);
    if has_primary_mod || is_fn {
        return Some(join_mods_and_key(live, key_name.to_owned()));
    }
    if allow_single_key
        && key_name.len() == 1
        && key_name.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Some(join_mods_and_key(
            LiveModifiers::default(),
            key_name.to_owned(),
        ));
    }
    None
}

fn display_keycap(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    #[cfg(target_os = "macos")]
    {
        match lower.as_str() {
            "cmdorctrl" | "cmd" | "command" | "super" | "meta" => "⌘".into(),
            "ctrl" | "control" => "⌃".into(),
            "alt" | "option" => "⌥".into(),
            "shift" => "⇧".into(),
            "enter" | "return" => "↩".into(),
            "escape" | "esc" => "⎋".into(),
            "backspace" => "⌫".into(),
            "delete" => "⌦".into(),
            "tab" => "⇥".into(),
            "space" => "␣".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "left" => "←".into(),
            "right" => "→".into(),
            _ => token.to_ascii_uppercase(),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        match lower.as_str() {
            "cmdorctrl" | "ctrl" | "control" => "Ctrl".into(),
            "cmd" | "command" | "super" | "meta" | "win" => "Win".into(),
            "alt" | "option" => "Alt".into(),
            "shift" => "Shift".into(),
            "escape" | "esc" => "Esc".into(),
            _ => token.to_ascii_uppercase(),
        }
    }
}

fn format_shortcut(shortcut: Shortcut, live: LiveModifiers) -> Option<String> {
    let mods = merge_shortcut_mods(shortcut.mods, live);
    let key = match shortcut.key {
        KeyCode::Char(c) if !c.is_control() => {
            if c == ' ' {
                "Space".into()
            } else {
                c.to_ascii_uppercase().to_string()
            }
        }
        KeyCode::Named(named) => format_named_key(named)?,
        _ => return None,
    };
    Some(join_mods_and_key(mods, key))
}

fn join_mods_and_key(mods: LiveModifiers, key: String) -> String {
    let mut parts: Vec<String> = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl".into());
    }
    if mods.alt {
        parts.push("Alt".into());
    }
    if mods.shift {
        parts.push("Shift".into());
    }
    if mods.cmd {
        parts.push("Cmd".into());
    }
    parts.push(key);
    parts.join("+")
}

fn format_named_key(key: Key) -> Option<String> {
    let s = match key {
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::Space => "Space",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Up => "Up",
        Key::Down => "Down",
        Key::Left => "Left",
        Key::Right => "Right",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        _ => return None,
    };
    Some(s.into())
}

struct ParsedSpec {
    mods: LiveModifiers,
    key: String,
}

fn parse_spec(spec: &str) -> Option<ParsedSpec> {
    let mut mods = LiveModifiers::default();
    let mut key: Option<String> = None;
    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "cmdorctrl" => {
                #[cfg(target_os = "macos")]
                {
                    mods.cmd = true;
                }
                #[cfg(not(target_os = "macos"))]
                {
                    mods.ctrl = true;
                }
            }
            "cmd" | "command" | "super" | "meta" | "win" => mods.cmd = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "option" => mods.alt = true,
            "shift" => mods.shift = true,
            other => key = Some(other.to_owned()),
        }
    }
    Some(ParsedSpec { mods, key: key? })
}

fn keycode_matches(code: KeyCode, expected_lower: &str) -> bool {
    match code {
        KeyCode::Char(c) => {
            if expected_lower == "space" {
                c == ' '
            } else {
                c.to_ascii_lowercase().to_string() == expected_lower
            }
        }
        KeyCode::Named(named) => {
            format_named_key(named).is_some_and(|n| n.eq_ignore_ascii_case(expected_lower))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcut_into_keycaps() {
        let caps = keycaps_for("CmdOrCtrl+Shift+A");
        assert_eq!(caps.len(), 3);
        assert_eq!(caps[2], "A");
    }

    #[test]
    fn formats_ctrl_and_cmd_distinctly() {
        let mods = LiveModifiers {
            cmd: true,
            ctrl: true,
            alt: false,
            shift: false,
        };
        assert_eq!(join_mods_and_key(mods, "A".into()), "Ctrl+Cmd+A");
        let parsed = parse_spec("Ctrl+Cmd+A").unwrap();
        assert!(parsed.mods.ctrl);
        assert!(parsed.mods.cmd);
        assert_eq!(parsed.key, "a");
    }

    #[test]
    fn parses_single_key_tool_shortcuts() {
        let parsed = parse_spec("1").unwrap();
        assert_eq!(parsed.mods, LiveModifiers::default());
        assert_eq!(parsed.key, "1");
        assert_eq!(format_shortcut_hint("O"), "O");
    }

    #[test]
    fn empty_shortcut_spec_is_unassigned_and_never_triggers() {
        assert!(keycaps_for("").is_empty());
        assert!(keycaps_for("   ").is_empty());
        assert_eq!(format_shortcut_hint(""), "");
        assert!(parse_spec("").is_none());
        assert!(parse_spec("   ").is_none());
    }

    #[test]
    fn formats_and_parses_ctrl_alt_combos_from_windows_fallback() {
        let ctrl_alt = LiveModifiers {
            cmd: false,
            ctrl: true,
            alt: true,
            shift: false,
        };
        assert_eq!(
            format_fallback_shortcut(ctrl_alt, "A", false).as_deref(),
            Some("Ctrl+Alt+A")
        );
        let parsed = parse_spec("Ctrl+Alt+A").unwrap();
        assert_eq!(parsed.mods, ctrl_alt);
        assert_eq!(parsed.key, "a");

        let ctrl_alt_shift = LiveModifiers {
            shift: true,
            ..ctrl_alt
        };
        assert_eq!(
            format_fallback_shortcut(ctrl_alt_shift, "S", false).as_deref(),
            Some("Ctrl+Alt+Shift+S")
        );

        // Global shortcut recorder rejects unmodified single letters, but accepts F-keys.
        assert_eq!(
            format_fallback_shortcut(LiveModifiers::default(), "A", false),
            None
        );
        assert_eq!(
            format_fallback_shortcut(LiveModifiers::default(), "F4", false).as_deref(),
            Some("F4")
        );
        // Tool shortcut recorder accepts single alphanumeric keys.
        assert_eq!(
            format_fallback_shortcut(LiveModifiers::default(), "A", true).as_deref(),
            Some("A")
        );
    }
}
