use std::time::{Duration, Instant};

use cpui::{CursorIcon, Key, KeyCode, Place, Rect, Style, Ui, t};
use seepui_core::Rect as CoreRect;

use crate::app::{PIN_MENU_TITLE, SeePuiApp};
use crate::state::{ToolbarDragState, pin_window_title};

const DOUBLE_CLICK_MAX_GAP: Duration = Duration::from_millis(340);
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const MIN_OPACITY: f32 = 0.2;

pub const PIN_MENU_WIDTH: f32 = 176.0;
pub const PIN_MENU_HEIGHT: f32 = 212.0;
/// Outer transparent window bounds around the floating Pin context menu card.
pub const PIN_MENU_WINDOW_WIDTH: f32 = PIN_MENU_WIDTH + 4.0;
pub const PIN_MENU_WINDOW_HEIGHT: f32 = PIN_MENU_HEIGHT + 8.0;

#[derive(Default)]
struct PinMenuActions {
    copy: bool,
    reset_zoom: bool,
    opacity_preset: Option<f32>,
    close: bool,
    dismiss: bool,
}

/// Computes a screen-clamped top-left logical position for the floating Pin context menu so it
/// opens at `cursor`, flips left/up near screen edges, and never gets clipped off-screen.
pub fn clamp_pin_menu_position(
    cursor: (f32, f32),
    menu_size: (f32, f32),
    monitor_bounds: Option<CoreRect>,
) -> (f32, f32) {
    let (mut x, mut y) = cursor;
    let (menu_w, menu_h) = menu_size;
    if let Some(b) = monitor_bounds {
        let margin = 4.0;
        let max_x = (b.x + b.width - menu_w - margin).max(b.x + margin);
        let max_y = (b.y + b.height - menu_h - margin).max(b.y + margin);
        if x + menu_w > b.x + b.width - margin {
            x -= menu_w;
        }
        if y + menu_h > b.y + b.height - margin {
            y -= menu_h;
        }
        x = x.clamp(b.x + margin, max_x);
        y = y.clamp(b.y + margin, max_y);
    }
    (x.round(), y.round())
}

/// Renders a `snapit`-style frameless, always-on-top pinned screenshot window across macOS, Windows, and Linux:
/// - Pure edge-to-edge image with zero title bar chrome, opened at the exact selection position & size
/// - Drag anywhere on the image to move smoothly (deferred next-frame native drag on macOS/Win/X11,
///   automatic `.drag_window()` fallback on Wayland)
/// - Scroll wheel zooms (or scrolls vertically on tall stitched images; Cmd/Ctrl + wheel zooms)
/// - Alt/Option + scroll adjusts opacity (20%..100%) on the pinned image only (never dimming HUD or menu)
/// - Double-click, Esc, or Cmd/Ctrl+W closes; Cmd/Ctrl+C copies; Cmd/Ctrl+=/−/0 zooms
/// - Right-click opens an independent floating context menu window (Copy, 100%, Opacity presets,
///   Close) that extends cleanly beyond tiny pinned screenshots without clipping
pub fn render(app: &mut SeePuiApp, pin_id: u64, ui: &mut Ui<'_>) {
    let title = pin_window_title(pin_id);
    let native_drag = seepui_platform::supports_native_window_drag();

    // Promote native floating Pin window on first frame to its exact original screen position & size.
    if let Some(pin) = app.state.pins.get_mut(&pin_id) {
        if !pin.promoted {
            let (w, h) = pin.last_window_size;
            if let Some((x, y)) = pin.initial_screen_pos {
                if seepui_platform::promote_pin_window(
                    &title,
                    f64::from(x),
                    f64::from(y),
                    f64::from(w),
                    f64::from(h),
                ) {
                    pin.promoted = true;
                }
            } else if let Some((x, y, fw, fh)) = seepui_platform::get_window_frame_top_left(&title)
            {
                if seepui_platform::promote_pin_window(&title, x, y, fw, fh) {
                    pin.promoted = true;
                }
            } else {
                pin.promoted = true;
            }
        }
    } else {
        ui.close_window();
        return;
    }

    // Keyboard shortcuts: Esc / Cmd+W close, Cmd+C copy, Cmd+=/−/0 zoom.
    let mut should_close = false;
    let mut should_copy = false;
    let mut zoom_delta_factor: Option<f32> = None;
    let mut reset_zoom = app
        .state
        .pins
        .get_mut(&pin_id)
        .is_some_and(|p| std::mem::take(&mut p.pending_reset_zoom));

    if ui.take_key(Key::Escape) {
        let had_in_window_menu = app
            .state
            .pins
            .get_mut(&pin_id)
            .is_some_and(|p| p.context_menu_pos.take().is_some());
        let had_floating_menu = app
            .state
            .pin_menu
            .as_ref()
            .is_some_and(|m| m.pin_id == pin_id);
        if had_floating_menu {
            seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
            app.state.pin_menu = None;
            app.wake_now();
        }
        if !had_in_window_menu && !had_floating_menu {
            should_close = true;
        }
    }

    for sc in &ui.input().shortcuts {
        let is_cmd = sc.mods.cmd || sc.mods.ctrl;
        if !is_cmd {
            continue;
        }
        match sc.key {
            KeyCode::Char('w' | 'W') => should_close = true,
            KeyCode::Char('c' | 'C') => should_copy = true,
            KeyCode::Char('=' | '+') => zoom_delta_factor = Some(1.12),
            KeyCode::Char('-') => zoom_delta_factor = Some(1.0 / 1.12),
            KeyCode::Char('0') => reset_zoom = true,
            _ => {}
        }
    }

    // Deferred native drag: moves starting strictly on the frame AFTER mouse-down (macOS, Win, X11).
    let mut is_actively_moving = false;
    if native_drag
        && let Some(pin) = app.state.pins.get_mut(&pin_id)
            && let Some(mut drag) = pin.drag {
                let still_down =
                    !ui.input().released && seepui_platform::primary_mouse_button_down();
                if !still_down {
                    pin.drag = None;
                } else {
                    if let Some((mx, my)) = seepui_platform::current_mouse_location_screen() {
                        let dx = mx - drag.mouse_x0;
                        let dy = my - drag.mouse_y0;
                        if !drag.moving && dx.hypot(dy) >= 4.0 {
                            drag.moving = true;
                        }
                        if drag.moving {
                            is_actively_moving = true;
                            let nx = (drag.win_x0 + dx).round();
                            let ny = (drag.win_y0 + dy).round();
                            if nx != drag.last_win_x || ny != drag.last_win_y {
                                seepui_platform::set_window_origin_screen(&title, nx, ny);
                                drag.last_win_x = nx;
                                drag.last_win_y = ny;
                            }
                            ui.set_cursor(CursorIcon::Grabbing);
                        }
                    }
                    pin.drag = Some(drag);
                    ui.request_repaint_after(Duration::from_millis(8));
                }
            }

    // Scroll wheel: Alt+scroll adjusts opacity; normal scroll zooms (or scrolls tall stitched pins).
    let scroll_y = ui.input().scroll;
    let live_mods = seepui_platform::current_modifiers();
    let alt_held = live_mods.alt;
    let cmd_held = ui.input().command || live_mods.cmd || live_mods.ctrl;
    let is_scrollable = app.state.pins.get(&pin_id).is_some_and(|p| p.is_scrollable);
    let floating_menu_open = app
        .state
        .pin_menu
        .as_ref()
        .is_some_and(|m| m.pin_id == pin_id);
    let menu_open = floating_menu_open
        || app
            .state
            .pins
            .get(&pin_id)
            .is_some_and(|p| p.context_menu_pos.is_some());

    if !menu_open && scroll_y.abs() > 0.01 {
        if alt_held {
            if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                let step = if scroll_y > 0.0 { -0.05 } else { 0.05 };
                let next = (pin.opacity + step).clamp(MIN_OPACITY, 1.0);
                if (next - pin.opacity).abs() > 0.001 {
                    pin.opacity = next;
                    pin.hud_notice = Some((
                        format!("{}%", (next * 100.0).round() as u32),
                        Instant::now(),
                    ));
                }
            }
        } else if !is_scrollable || cmd_held {
            let factor = if scroll_y < 0.0 { 1.06 } else { 1.0 / 1.06 };
            zoom_delta_factor = Some(factor);
        }
    }

    // Apply zoom update from keyboard/scroll/menu and resize the frameless window proportionally.
    let mut new_opacity_preset: Option<f32> = None;
    if reset_zoom || zoom_delta_factor.is_some() {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            if reset_zoom {
                pin.zoom = 1.0;
                let (new_w, new_h) = (
                    pin.base_logical_size.0.round().max(16.0),
                    pin.base_logical_size.1.round().max(16.0),
                );
                pin.last_window_size = (new_w, new_h);
                pin.hud_notice = Some(("100%".to_owned(), Instant::now()));
                ui.set_window_size(new_w, new_h);
                if let Some((wx, wy, _, _)) = seepui_platform::get_window_frame_top_left(&title) {
                    let _ = seepui_platform::set_window_frame_top_left(
                        &title,
                        wx,
                        wy,
                        f64::from(new_w),
                        f64::from(new_h),
                    );
                }
            } else {
                let next_zoom =
                    (pin.zoom * zoom_delta_factor.unwrap_or(1.0)).clamp(MIN_ZOOM, MAX_ZOOM);
                if (next_zoom - pin.zoom).abs() > 0.001 {
                    pin.zoom = next_zoom;
                    let min_w = pin.base_logical_size.0.clamp(24.0, 80.0);
                    let min_h = pin.base_logical_size.1.clamp(24.0, 60.0);
                    let new_w = (pin.base_logical_size.0 * pin.zoom)
                        .clamp(min_w, 2400.0)
                        .round();
                    let new_h = (pin.base_logical_size.1 * pin.zoom)
                        .clamp(min_h, 1600.0)
                        .round();
                    pin.last_window_size = (new_w, new_h);
                    pin.hud_notice = Some((
                        format!("{}%", (pin.zoom * 100.0).round() as u32),
                        Instant::now(),
                    ));
                    ui.set_window_size(new_w, new_h);
                    if let Some((wx, wy, _, _)) = seepui_platform::get_window_frame_top_left(&title)
                    {
                        let _ = seepui_platform::set_window_frame_top_left(
                            &title,
                            wx,
                            wy,
                            f64::from(new_w),
                            f64::from(new_h),
                        );
                    }
                }
            }
        }
        reset_zoom = false;
    }

    // Snapshot display data for rendering and expire old HUD notices cleanly.
    let (bitmap, win_w, win_h, img_w, img_h, opacity, context_menu_pos, hud_notice) = {
        let Some(pin) = app.state.pins.get_mut(&pin_id) else {
            ui.close_window();
            return;
        };
        let notice = if let Some((msg, at)) = pin.hud_notice.as_ref() {
            if at.elapsed() <= Duration::from_millis(950) {
                Some(msg.clone())
            } else {
                pin.hud_notice = None;
                None
            }
        } else {
            None
        };
        (
            pin.bitmap.clone(),
            pin.last_window_size.0,
            pin.last_window_size.1,
            pin.image_size.0.max(1) as f32,
            pin.image_size.1.max(1) as f32,
            pin.opacity,
            pin.context_menu_pos,
            notice,
        )
    };

    if hud_notice.is_some() {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    // Right-click opens/moves context menu.
    // On platforms supporting native window positioning (Windows, macOS, X11) — or on Wayland
    // when the Pin window is too small to fit the menu — open an independent floating overlay
    // window so small pinned screenshots never clip the context menu.
    if ui.input().secondary
        && let Some((px, py)) = ui.input().pointer
    {
        let use_floating =
            native_drag || win_w < PIN_MENU_WIDTH + 8.0 || win_h < PIN_MENU_HEIGHT + 8.0;
        if use_floating {
            if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                pin.context_menu_pos = None;
            }
            let cursor = seepui_platform::current_mouse_location_top_left()
                .map(|(x, y)| (x as f32, y as f32))
                .or_else(|| {
                    seepui_platform::get_window_frame_top_left(&title)
                        .map(|(wx, wy, _, _)| (wx as f32 + px, wy as f32 + py))
                })
                .unwrap_or((px, py));
            app.open_pin_menu(pin_id, cursor);
        } else if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            pin.context_menu_pos = Some((px, py));
        }
    }

    let theme = ui.theme();
    let theme_surface = theme.surface;
    let theme_border = theme.border;
    let theme_border_strong = theme.border_strong;
    let theme_fg = theme.foreground;
    let theme_muted = theme.muted_foreground;

    let mut arm_drag = false;
    let mut image_pressed = false;

    // Opacity is applied ONLY to the pinned image + frame container on the transparent window,
    // leaving the right-click context menu and HUD overlays completely unaffected (100% opaque).
    let mut outer = ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .opacity(opacity)
            .border(1.0, theme_border_strong),
    );
    if !native_drag {
        outer = outer.drag_window();
    }

    let (_, img_resp) = outer.children_with_response(|ui| {
        if let Some(bmp) = bitmap.as_ref() {
            if is_scrollable {
                let draw_w = win_w.max(40.0);
                let draw_h = (draw_w * (img_h / img_w)).max(40.0);
                ui.scroll()
                    .style(Style::column().w_fill().h_fill())
                    .children(|ui| {
                        ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
                    });
            } else {
                let draw_w = win_w.max(40.0);
                let draw_h = win_h.max(40.0);
                ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
            }
        }
    });

    if context_menu_pos.is_none() {
        if native_drag && !is_actively_moving && img_resp.hovered() {
            ui.set_cursor(CursorIcon::Grab);
        }
        if ui.input().pressed {
            if app.state.pin_menu.is_some() {
                seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
                app.state.pin_menu = None;
                app.wake_now();
            } else {
                image_pressed = true;
                if native_drag {
                    arm_drag = true;
                }
            }
        }
    }

    // Double-click closes the pinned screenshot (matching `snapit`).
    if image_pressed && context_menu_pos.is_none()
        && let Some(pin) = app.state.pins.get_mut(&pin_id) {
            let now = Instant::now();
            if pin
                .last_click
                .is_some_and(|prev| now.duration_since(prev) <= DOUBLE_CLICK_MAX_GAP)
            {
                pin.last_click = None;
                should_close = true;
            } else {
                pin.last_click = Some(now);
            }
        }

    // Arm deferred next-frame native drag on mouse-down (macOS, Windows, Linux X11).
    if native_drag && arm_drag && !is_actively_moving && !should_close && !ui.input().released {
        let already_armed = app
            .state
            .pins
            .get(&pin_id)
            .is_some_and(|p| p.drag.is_some());
        if !already_armed
            && let (Some((mx0, my0)), Some((wx0, wy0))) = (
                seepui_platform::current_mouse_location_screen(),
                seepui_platform::get_window_origin_screen(&title),
            ) {
                if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                    pin.drag = Some(ToolbarDragState {
                        mouse_x0: mx0,
                        mouse_y0: my0,
                        win_x0: wx0,
                        win_y0: wy0,
                        last_win_x: wx0,
                        last_win_y: wy0,
                        moving: false,
                    });
                }
                ui.request_repaint_after(Duration::from_millis(8));
            }
    }

    // Transient HUD badge (zoom %, opacity %, or "已复制").
    if let Some(notice) = hud_notice {
        ui.overlay(Place::At(8.0, 8.0))
            .style(
                Style::row()
                    .px(8)
                    .py(3)
                    .rounded(6)
                    .bg(theme_surface.alpha(0.92))
                    .border(1.0, theme_border_strong),
            )
            .text_color(theme_fg)
            .text_size(12)
            .children(|ui| {
                ui.text(notice);
            });
    }

    // In-window right-click context menu fallback (used on Wayland when the pin is large enough).
    if let Some((mx, my)) = context_menu_pos {
        let px = mx
            .clamp(4.0, (win_w - PIN_MENU_WIDTH - 4.0).max(4.0))
            .round();
        let py = my
            .clamp(4.0, (win_h - PIN_MENU_HEIGHT - 4.0).max(4.0))
            .round();
        let mut actions = PinMenuActions::default();

        let (_, menu_resp) = ui
            .overlay(Place::At(px, py))
            .style(
                Style::column()
                    .w(PIN_MENU_WIDTH)
                    .p(6)
                    .gap(4)
                    .rounded(8)
                    .bg(theme_surface)
                    .border(1.0, theme_border),
            )
            .children_with_response(|ui| {
                render_pin_menu_contents(ui, opacity, theme_muted, &mut actions);
            });

        if actions.copy {
            should_copy = true;
        }
        if actions.reset_zoom {
            reset_zoom = true;
        }
        if actions.opacity_preset.is_some() {
            new_opacity_preset = actions.opacity_preset;
        }
        if actions.close {
            should_close = true;
        }

        // Use bounding rect containment instead of `menu_resp.hovered()`, because hovering a child
        // button inside the menu makes the parent container report `hovered() == false` — which
        // previously dismissed the menu on mouse-down before child `.clicked()` could fire on mouse-up.
        let laid_out = menu_resp.rect();
        let menu_rect = if laid_out.w > 1.0 && laid_out.h > 1.0 {
            laid_out
        } else {
            Rect::new(px, py, PIN_MENU_WIDTH, PIN_MENU_HEIGHT)
        };
        let pointer_in_menu = ui.input().pointer.is_some_and(|(x, y)| {
            x >= menu_rect.x
                && x <= menu_rect.x + menu_rect.w
                && y >= menu_rect.y
                && y <= menu_rect.y + menu_rect.h
        });
        if (actions.dismiss || (ui.input().pressed && !pointer_in_menu))
            && let Some(pin) = app.state.pins.get_mut(&pin_id)
        {
            pin.context_menu_pos = None;
        }
    }

    if let Some(alpha) = new_opacity_preset
        && let Some(pin) = app.state.pins.get_mut(&pin_id) {
            pin.opacity = alpha;
            pin.hud_notice = Some((
                format!("{}%", (alpha * 100.0).round() as u32),
                Instant::now(),
            ));
        }

    if reset_zoom
        && let Some(pin) = app.state.pins.get_mut(&pin_id) {
            pin.zoom = 1.0;
            let (new_w, new_h) = (
                pin.base_logical_size.0.round().max(16.0),
                pin.base_logical_size.1.round().max(16.0),
            );
            pin.last_window_size = (new_w, new_h);
            pin.hud_notice = Some(("100%".to_owned(), Instant::now()));
            ui.set_window_size(new_w, new_h);
            if let Some((wx, wy, _, _)) = seepui_platform::get_window_frame_top_left(&title) {
                let _ = seepui_platform::set_window_frame_top_left(
                    &title,
                    wx,
                    wy,
                    f64::from(new_w),
                    f64::from(new_h),
                );
            }
        }

    if should_copy {
        let bmp = app
            .state
            .pins
            .get(&pin_id)
            .and_then(|p| p.bitmap.clone());
        if let Some(bmp) = bmp
            && app.copy_bitmap_to_clipboard(ui, &bmp) {
                if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                    pin.hud_notice = Some((t!("pin-copied").to_string(), Instant::now()));
                }
                app.state.status_message = t!("status-copied-image").to_string();
                app.schedule_memory_trim();
            }
    }

    if should_close {
        if app
            .state
            .pin_menu
            .as_ref()
            .is_some_and(|m| m.pin_id == pin_id)
        {
            seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
            app.state.pin_menu = None;
        }
        seepui_platform::hide_window_by_title(&title);
        app.state.pins.remove(&pin_id);
        seepui_platform::release_unused_memory();
        app.schedule_memory_trim();
        ui.close_window();
    }
}

/// Renders the independent floating right-click context menu window (`pin_menu_window()`).
///
/// Running the context menu in its own top-level transparent overlay window (natively parented to
/// the Pin window via `Options::parent`) guarantees that even tiny pinned screenshots (e.g. `48×48`)
/// display the complete menu without clipping.
pub fn render_menu(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    let Some((
        pin_id,
        anchor_cursor,
        screen_pos,
        window_size,
        promoted,
        mut opening_button_released,
        mut focus_grace_since,
        had_focus,
    )) = app.state.pin_menu.as_ref().map(|m| {
        (
            m.pin_id,
            m.anchor_cursor,
            m.screen_pos,
            m.window_size,
            m.promoted,
            m.opening_button_released,
            m.focus_grace_since,
            m.had_focus,
        )
    }) else {
        seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
        ui.close_window();
        return;
    };

    let Some(opacity) = app.state.pins.get(&pin_id).map(|p| p.opacity) else {
        seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
        app.state.pin_menu = None;
        ui.close_window();
        return;
    };

    if !promoted
        && seepui_platform::promote_pin_window(
            PIN_MENU_TITLE,
            f64::from(screen_pos.0),
            f64::from(screen_pos.1),
            f64::from(window_size.0),
            f64::from(window_size.1),
        )
        && let Some(menu) = app.state.pin_menu.as_mut()
    {
        menu.promoted = true;
        ui.focus_window();
    }

    let mut actions = PinMenuActions::default();

    // The menu opens on right-button-down over the Pin window; Windows/macOS may keep focus on the
    // Pin window until the right button is released (even if held >250ms). Wait until the opening
    // button is released before starting the focus-settlement grace window.
    let any_btn_down = seepui_platform::any_mouse_button_down();
    if !opening_button_released {
        if any_btn_down {
            ui.request_repaint_after(Duration::from_millis(16));
        } else {
            opening_button_released = true;
            let now = Instant::now();
            focus_grace_since = Some(now);
            if let Some(menu) = app.state.pin_menu.as_mut() {
                menu.opening_button_released = true;
                menu.focus_grace_since = Some(now);
            }
            ui.focus_window();
            ui.request_repaint_after(Duration::from_millis(16));
        }
    }

    if opening_button_released {
        let in_focus_grace =
            focus_grace_since.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        if !had_focus {
            if ui.window_focused() {
                if let Some(menu) = app.state.pin_menu.as_mut() {
                    menu.had_focus = true;
                }
            } else if in_focus_grace {
                ui.focus_window();
                ui.request_repaint_after(Duration::from_millis(16));
            } else if any_btn_down && ui.input().pointer.is_none() {
                // Fallback when the WM refused to focus the popup: an outside press still dismisses it.
                actions.dismiss = true;
            } else if ui.input().pointer.is_none() {
                // Lightly poll for an outside click only in the rare case where the WM never granted focus.
                ui.request_repaint_after(Duration::from_millis(60));
            }
        } else if !ui.window_focused() && ui.input().pointer.is_none() {
            actions.dismiss = true;
        }
    }

    if ui.take_key(Key::Escape) {
        actions.dismiss = true;
    }

    let theme = ui.theme();
    let theme_surface = theme.surface;
    let theme_border = theme.border;
    let theme_muted = theme.muted_foreground;

    let mut measured_card_h = 0.0_f32;
    ui.container(Style::column().w_fill().h_fill().p(2))
        .children(|ui| {
            let (_, card_resp) = ui
                .container(
                    Style::column()
                        .w(PIN_MENU_WIDTH)
                        .p(6)
                        .gap(4)
                        .rounded(8)
                        .bg(theme_surface)
                        .border(1.0, theme_border),
                )
                .children_with_response(|ui| {
                    render_pin_menu_contents(ui, opacity, theme_muted, &mut actions);
                });
            measured_card_h = card_resp.rect().h;
        });

    // Dynamically expand the floating menu window if larger system text scales make the card taller
    // than the initial estimate, re-clamping against the monitor so the bottom button never clips.
    if !actions.dismiss && measured_card_h > 1.0 {
        let needed_h = (measured_card_h + 6.0).ceil().max(PIN_MENU_WINDOW_HEIGHT);
        if (needed_h - window_size.1).abs() >= 2.0 {
            let next_size = (window_size.0, needed_h);
            let next_pos = app.compute_pin_menu_screen_pos(anchor_cursor, next_size);
            if let Some(menu) = app.state.pin_menu.as_mut() {
                menu.window_size = next_size;
                menu.screen_pos = next_pos;
            }
            ui.set_window_size(next_size.0, next_size.1);
            let _ = seepui_platform::set_window_frame_top_left(
                PIN_MENU_TITLE,
                f64::from(next_pos.0),
                f64::from(next_pos.1),
                f64::from(next_size.0),
                f64::from(next_size.1),
            );
        }
    }

    if let Some(alpha) = actions.opacity_preset
        && let Some(pin) = app.state.pins.get_mut(&pin_id)
    {
        pin.opacity = alpha;
        pin.hud_notice = Some((
            format!("{}%", (alpha * 100.0).round() as u32),
            Instant::now(),
        ));
    }

    if actions.reset_zoom
        && let Some(pin) = app.state.pins.get_mut(&pin_id)
    {
        pin.pending_reset_zoom = true;
    }

    if actions.copy {
        let bmp = app
            .state
            .pins
            .get(&pin_id)
            .and_then(|p| p.bitmap.clone());
        if let Some(bmp) = bmp
            && app.copy_bitmap_to_clipboard(ui, &bmp)
        {
            if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                pin.hud_notice = Some((t!("pin-copied").to_string(), Instant::now()));
            }
            app.state.status_message = t!("status-copied-image").to_string();
            app.schedule_memory_trim();
        }
    }

    if actions.close {
        app.request_close_pin(pin_id);
    }

    if actions.dismiss {
        seepui_platform::hide_window_by_title(PIN_MENU_TITLE);
        app.state.pin_menu = None;
        app.wake_now();
        ui.close_window();
    }
}

fn render_pin_menu_contents(
    ui: &mut Ui<'_>,
    opacity: f32,
    theme_muted: cpui::Color,
    actions: &mut PinMenuActions,
) {
    let preset_cell_w = ((PIN_MENU_WIDTH - 12.0 - 4.0) * 0.5).floor();

    if ui
        .button(t!("pin-menu-copy"))
        .ghost()
        .small()
        .w_fill()
        .clicked()
    {
        actions.copy = true;
        actions.dismiss = true;
    }
    if ui
        .button(t!("pin-menu-reset-zoom"))
        .ghost()
        .small()
        .w_fill()
        .clicked()
    {
        actions.reset_zoom = true;
        actions.dismiss = true;
    }
    ui.separator();
    ui.container(Style::row().px(4).py(1))
        .text_size(11)
        .text_color(theme_muted)
        .children(|ui| {
            ui.text(t!("pin-menu-opacity"));
        });
    for row in [[100u32, 80], [60, 40]] {
        ui.container(Style::row().w_fill().gap(4)).children(|ui| {
            for pct in row {
                let target = pct as f32 / 100.0;
                let active = (opacity - target).abs() < 0.05;
                ui.container(Style::column().w(preset_cell_w))
                    .children(|ui| {
                        let btn = ui.button(format!("{pct}%")).small().w_fill();
                        let clicked = if active {
                            btn.primary().clicked()
                        } else {
                            btn.ghost().clicked()
                        };
                        if clicked {
                            actions.opacity_preset = Some(target);
                            actions.dismiss = true;
                        }
                    });
            }
        });
    }
    ui.separator();
    if ui
        .button(t!("action-close"))
        .ghost()
        .small()
        .w_fill()
        .clicked()
    {
        actions.close = true;
        actions.dismiss = true;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cpui::{App, Bitmap, Color, Context, Offscreen, Place, Style, Theme, Ui};

    use super::{CoreRect, PIN_MENU_WINDOW_HEIGHT, PIN_MENU_WINDOW_WIDTH, clamp_pin_menu_position};

    struct OpacityIsolationApp {
        bmp: Bitmap,
    }

    impl App for OpacityIsolationApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::column().w_fill().h_fill().opacity(0.4))
                .children(|ui| {
                    ui.image(&self.bmp).size(120.0, 120.0);
                });
            ui.overlay(Place::At(60.0, 60.0))
                .style(Style::column().w(50.0).h(50.0).bg(Color::hex(0x1e293b)))
                .children(|_| {});
        }
    }

    #[test]
    fn clamp_pin_menu_position_flips_and_stays_within_monitor() {
        let monitor = Some(CoreRect::new(0.0, 0.0, 1920.0, 1080.0));
        let size = (PIN_MENU_WINDOW_WIDTH, PIN_MENU_WINDOW_HEIGHT);

        // Normal interior position stays at cursor.
        assert_eq!(
            clamp_pin_menu_position((300.0, 400.0), size, monitor),
            (300.0, 400.0)
        );

        // Near bottom-right corner flips left and up so menu stays completely on-screen.
        let (x, y) = clamp_pin_menu_position((1900.0, 1060.0), size, monitor);
        assert!(x >= 4.0 && x + size.0 <= 1916.0, "x={x}");
        assert!(y >= 4.0 && y + size.1 <= 1076.0, "y={y}");

        // Negative secondary monitor coordinates are respected.
        let left_monitor = Some(CoreRect::new(-1920.0, 0.0, 1920.0, 1080.0));
        let (lx, ly) = clamp_pin_menu_position((-10.0, 20.0), size, left_monitor);
        assert!(lx >= -1916.0 && lx + size.0 <= -4.0, "lx={lx}");
        assert_eq!(ly, 20.0);
    }

    #[test]
    fn pin_image_opacity_does_not_affect_context_menu_overlay() {
        let rgba: Arc<[u8]> = vec![255u8; 4 * 120 * 120].into();
        let bmp = Bitmap::from_rgba(120, 120, rgba).expect("bitmap");
        let mut target = Offscreen::new_transparent(120.0, 120.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        let mut app = OpacityIsolationApp { bmp };
        ctx.frame(&mut target, &mut app);
        let snap = target.snapshot();

        let alpha_at = |x: u32, y: u32| -> u8 {
            ((snap.pixels[(y * snap.width + x) as usize] >> 24) & 0xff) as u8
        };
        let img_alpha = alpha_at(20, 20);
        let menu_alpha = alpha_at(80, 80);

        assert!(
            (85..=120).contains(&img_alpha),
            "expected translucent image pixel alpha (~102), got {img_alpha}"
        );
        assert_eq!(
            menu_alpha, 255,
            "expected context menu overlay to remain fully opaque, got {menu_alpha}"
        );
    }
}
