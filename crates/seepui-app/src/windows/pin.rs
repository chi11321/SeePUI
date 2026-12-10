use std::time::{Duration, Instant};

use cpui::{CursorIcon, Key, KeyCode, Place, Rect, Style, Ui, t};

use crate::app::SeePuiApp;
use crate::state::{ToolbarDragState, pin_window_title};

const DOUBLE_CLICK_MAX_GAP: Duration = Duration::from_millis(340);
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const MIN_OPACITY: f32 = 0.2;

/// Renders a `snapit`-style frameless, always-on-top pinned screenshot window across macOS, Windows, and Linux:
/// - Pure edge-to-edge image with zero title bar chrome, opened at the exact selection position & size
/// - Drag anywhere on the image to move smoothly (deferred next-frame native drag on macOS/Win/X11,
///   automatic `.drag_window()` fallback on Wayland)
/// - Scroll wheel zooms (or scrolls vertically on tall stitched images; Cmd/Ctrl + wheel zooms)
/// - Alt/Option + scroll adjusts opacity (20%..100%) on the pinned image only (never dimming HUD or menu)
/// - Double-click, Esc, or Cmd/Ctrl+W closes; Cmd/Ctrl+C copies; Cmd/Ctrl+=/−/0 zooms
/// - Right-click opens an in-window floating context menu (Copy, 100%, Opacity presets, Close)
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
    let mut reset_zoom = false;

    if ui.take_key(Key::Escape) {
        let had_menu = app
            .state
            .pins
            .get_mut(&pin_id)
            .is_some_and(|p| p.context_menu_pos.take().is_some());
        if !had_menu {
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
    if native_drag {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            if let Some(mut drag) = pin.drag {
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
        }
    }

    // Scroll wheel: Alt+scroll adjusts opacity; normal scroll zooms (or scrolls tall stitched pins).
    let scroll_y = ui.input().scroll;
    let live_mods = seepui_platform::current_modifiers();
    let alt_held = live_mods.alt;
    let cmd_held = ui.input().command || live_mods.cmd || live_mods.ctrl;
    let is_scrollable = app.state.pins.get(&pin_id).is_some_and(|p| p.is_scrollable);
    let menu_open = app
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

    // Apply zoom update from keyboard/scroll and resize the frameless window proportionally.
    let mut new_opacity_preset: Option<f32> = None;
    if reset_zoom || zoom_delta_factor.is_some() {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            let next_zoom = if reset_zoom {
                1.0
            } else {
                (pin.zoom * zoom_delta_factor.unwrap_or(1.0)).clamp(MIN_ZOOM, MAX_ZOOM)
            };
            if (next_zoom - pin.zoom).abs() > 0.001 {
                pin.zoom = next_zoom;
                let new_w = (pin.base_logical_size.0 * pin.zoom)
                    .clamp(80.0, 2400.0)
                    .round();
                let new_h = (pin.base_logical_size.1 * pin.zoom)
                    .clamp(60.0, 1600.0)
                    .round();
                pin.last_window_size = (new_w, new_h);
                pin.hud_notice = Some((
                    format!("{}%", (pin.zoom * 100.0).round() as u32),
                    Instant::now(),
                ));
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

    // Right-click opens/moves context menu; left-click outside closes menu.
    if ui.input().secondary {
        if let Some((px, py)) = ui.input().pointer {
            if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                pin.context_menu_pos = Some((px, py));
            }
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
                let draw_w = (win_w - 2.0).max(40.0);
                let draw_h = (draw_w * (img_h / img_w)).max(40.0);
                ui.scroll()
                    .style(Style::column().w_fill().h_fill())
                    .children(|ui| {
                        ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
                    });
            } else {
                let draw_w = (win_w - 2.0).max(40.0);
                let draw_h = (win_h - 2.0).max(40.0);
                ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
            }
        }
    });

    if context_menu_pos.is_none() {
        if native_drag && !is_actively_moving && img_resp.hovered() {
            ui.set_cursor(CursorIcon::Grab);
        }
        if ui.input().pressed {
            image_pressed = true;
            if native_drag {
                arm_drag = true;
            }
        }
    }

    // Double-click closes the pinned screenshot (matching `snapit`).
    if image_pressed && context_menu_pos.is_none() {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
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
    }

    // Arm deferred next-frame native drag on mouse-down (macOS, Windows, Linux X11).
    if native_drag && arm_drag && !is_actively_moving && !should_close && !ui.input().released {
        let already_armed = app
            .state
            .pins
            .get(&pin_id)
            .is_some_and(|p| p.drag.is_some());
        if !already_armed {
            if let (Some((mx0, my0)), Some((wx0, wy0))) = (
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

    // Floating right-click context menu inside the pin window (always 100% opaque).
    if let Some((mx, my)) = context_menu_pos {
        let mut close_menu = false;
        let menu_w = 176.0_f32;
        let menu_h = 198.0_f32;
        let px = mx.clamp(4.0, (win_w - menu_w - 4.0).max(4.0)).round();
        let py = my.clamp(4.0, (win_h - menu_h - 4.0).max(4.0)).round();
        let preset_cell_w = ((menu_w - 12.0 - 4.0) * 0.5).floor();

        let (_, menu_resp) = ui
            .overlay(Place::At(px, py))
            .style(
                Style::column()
                    .w(menu_w)
                    .p(6)
                    .gap(4)
                    .rounded(8)
                    .bg(theme_surface)
                    .border(1.0, theme_border),
            )
            .children_with_response(|ui| {
                if ui
                    .button(t!("pin-menu-copy"))
                    .ghost()
                    .small()
                    .w_fill()
                    .clicked()
                {
                    should_copy = true;
                    close_menu = true;
                }
                if ui
                    .button(t!("pin-menu-reset-zoom"))
                    .ghost()
                    .small()
                    .w_fill()
                    .clicked()
                {
                    reset_zoom = true;
                    close_menu = true;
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
                                        new_opacity_preset = Some(target);
                                        close_menu = true;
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
                    should_close = true;
                    close_menu = true;
                }
            });

        // Use bounding rect containment instead of `menu_resp.hovered()`, because hovering a child
        // button inside the menu makes the parent container report `hovered() == false` — which
        // previously dismissed the menu on mouse-down before child `.clicked()` could fire on mouse-up.
        let laid_out = menu_resp.rect();
        let menu_rect = if laid_out.w > 1.0 && laid_out.h > 1.0 {
            laid_out
        } else {
            Rect::new(px, py, menu_w, menu_h)
        };
        let pointer_in_menu = ui.input().pointer.is_some_and(|(x, y)| {
            x >= menu_rect.x
                && x <= menu_rect.x + menu_rect.w
                && y >= menu_rect.y
                && y <= menu_rect.y + menu_rect.h
        });
        if close_menu || (ui.input().pressed && !pointer_in_menu) {
            if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                pin.context_menu_pos = None;
            }
        }
    }

    if let Some(alpha) = new_opacity_preset {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            pin.opacity = alpha;
            pin.hud_notice = Some((
                format!("{}%", (alpha * 100.0).round() as u32),
                Instant::now(),
            ));
        }
    }

    if reset_zoom {
        if let Some(pin) = app.state.pins.get_mut(&pin_id) {
            pin.zoom = 1.0;
            let (new_w, new_h) = (
                pin.base_logical_size.0.round(),
                pin.base_logical_size.1.round(),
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
    }

    if should_copy {
        let bmp = app
            .state
            .pins
            .get(&pin_id)
            .and_then(|p| p.bitmap.clone());
        if let Some(bmp) = bmp {
            if app.copy_bitmap_to_clipboard(ui, &bmp) {
                if let Some(pin) = app.state.pins.get_mut(&pin_id) {
                    pin.hud_notice = Some((t!("pin-copied").to_string(), Instant::now()));
                }
                app.state.status_message = t!("status-copied-image").to_string();
                app.schedule_memory_trim();
            }
        }
    }

    if should_close {
        seepui_platform::hide_window_by_title(&title);
        app.state.pins.remove(&pin_id);
        seepui_platform::release_unused_memory();
        app.schedule_memory_trim();
        ui.close_window();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cpui::{App, Bitmap, Color, Context, Offscreen, Place, Style, Theme, Ui};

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
