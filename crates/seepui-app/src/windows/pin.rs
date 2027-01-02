use std::time::{Duration, Instant};

use cpui::{CursorIcon, Key, KeyCode, Place, Shortcut, Style, Ui, t};

use crate::app::SeePuiApp;
use crate::state::{ToolbarDragState, pin_window_title};

const DOUBLE_CLICK_MAX_GAP: Duration = Duration::from_millis(340);
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const MIN_OPACITY: f32 = 0.2;
const MAX_PIN_WIDTH: f32 = 2400.0;
const MAX_PIN_HEIGHT: f32 = 1600.0;
const MIN_PIN_EDGE: f32 = 48.0;
/// Right-edge hit strip reserved for CPUI's vertical scrollbar (`BAR_WIDE=10 + 2*BAR_INSET=4`, plus 4px margin)
/// so dragging/clicking the scrollbar on tall scrolled pins never triggers window dragging or double-click close.
const PIN_SCROLLBAR_GUTTER: f32 = 18.0;

/// Returns true when `pointer` lies in the vertical scrollbar strip of an overflowing scrollable Pin.
fn is_pointer_on_pin_scrollbar(
    pointer: Option<(f32, f32)>,
    win_w: f32,
    win_h: f32,
    draw_h: f32,
    is_scrollable: bool,
) -> bool {
    if !is_scrollable || draw_h <= win_h + 0.5 || win_w <= PIN_SCROLLBAR_GUTTER {
        return false;
    }
    pointer.is_some_and(|(px, py)| {
        px >= (win_w - PIN_SCROLLBAR_GUTTER).max(0.0) && px <= win_w && py >= 0.0 && py <= win_h
    })
}

/// Computes the logical `(min_size, max_size)` resize bounds for a Pin window.
fn pin_resize_bounds(base: (f32, f32), is_scrollable: bool) -> ((f64, f64), (f64, f64)) {
    let bw = base.0.max(MIN_PIN_EDGE);
    let bh = base.1.max(MIN_PIN_EDGE);
    if is_scrollable {
        let min_w = (bw * MIN_ZOOM).max(MIN_PIN_EDGE).min(bw).round();
        let min_h = (bh * MIN_ZOOM).max(60.0).min(bh).round();
        let max_w = (bw * MAX_ZOOM).min(MAX_PIN_WIDTH).max(bw).round();
        let max_h = MAX_PIN_HEIGHT.max(bh).round();
        return (
            (f64::from(min_w), f64::from(min_h)),
            (f64::from(max_w), f64::from(max_h)),
        );
    }

    let min_zoom = MIN_ZOOM.max(MIN_PIN_EDGE / bw).max(MIN_PIN_EDGE / bh).min(1.0);
    let max_zoom = MAX_ZOOM
        .min(MAX_PIN_WIDTH / bw)
        .min(MAX_PIN_HEIGHT / bh)
        .max(1.0);
    let min_w = (bw * min_zoom).round().max(MIN_PIN_EDGE);
    let min_h = (bh * min_zoom).round().max(MIN_PIN_EDGE);
    let max_w = (bw * max_zoom).round().max(min_w);
    let max_h = (bh * max_zoom).round().max(min_h);
    (
        (f64::from(min_w), f64::from(min_h)),
        (f64::from(max_w), f64::from(max_h)),
    )
}

/// Computes the target logical window size for a given `zoom` while preserving aspect ratio
/// inside the Pin's min/max bounds.
fn compute_zoomed_pin_size(base: (f32, f32), zoom: f32, is_scrollable: bool) -> (f32, f32, f32) {
    let bw = base.0.max(MIN_PIN_EDGE);
    let bh = base.1.max(MIN_PIN_EDGE);
    if is_scrollable {
        let z = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let w = (bw * z).clamp(MIN_PIN_EDGE, MAX_PIN_WIDTH).round();
        let h = (bh * z).clamp(60.0, MAX_PIN_HEIGHT).round();
        return (w, h, w / bw);
    }
    let min_zoom = MIN_ZOOM.max(MIN_PIN_EDGE / bw).max(MIN_PIN_EDGE / bh).min(1.0);
    let max_zoom = MAX_ZOOM
        .min(MAX_PIN_WIDTH / bw)
        .min(MAX_PIN_HEIGHT / bh)
        .max(1.0);
    let clamped_zoom = zoom.clamp(min_zoom, max_zoom);
    let w = (bw * clamped_zoom).round().max(MIN_PIN_EDGE);
    let h = (bh * clamped_zoom).round().max(MIN_PIN_EDGE);
    (w, h, clamped_zoom)
}

/// Computes the rendered `(draw_w, draw_h)` of the pinned image inside the window's inner bounds.
///
/// When the OS enforces the locked aspect ratio (Windows `WM_SIZING`, macOS `setContentAspectRatio`,
/// X11 `PAspect`), the image fills edge-to-edge without any 1px rounding seam. If a display server
/// allows free-form resizing (e.g. Wayland), the image scales proportionally to fit without distortion.
fn compute_pin_image_draw_size(
    inner: (f32, f32),
    img: (f32, f32),
    is_scrollable: bool,
) -> (f32, f32) {
    let inner_w = inner.0.max(1.0);
    let inner_h = inner.1.max(1.0);
    let img_w = img.0.max(1.0);
    let img_h = img.1.max(1.0);

    if is_scrollable {
        let draw_w = inner_w.max(40.0);
        let draw_h = (draw_w * (img_h / img_w)).max(40.0);
        return (draw_w, draw_h);
    }

    let img_aspect = img_w / img_h;
    let win_aspect = inner_w / inner_h;
    if ((win_aspect - img_aspect) / img_aspect).abs() <= 0.03 {
        (inner_w, inner_h)
    } else {
        let fit = (inner_w / img_w).min(inner_h / img_h);
        ((img_w * fit).max(1.0), (img_h * fit).max(1.0))
    }
}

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

    // Promote native floating Pin window on first frame to its exact original screen position & size,
    // and attach synchronous OS-level resize constraints (locked aspect ratio + min/max bounds).
    if let Some(pin) = app.state.pins.get_mut(&pin_id) {
        if !pin.promoted {
            let (w, h) = pin.last_window_size;
            let did_promote = if let Some((x, y)) = pin.initial_screen_pos {
                seepui_platform::promote_pin_window(
                    &title,
                    f64::from(x),
                    f64::from(y),
                    f64::from(w),
                    f64::from(h),
                )
            } else if let Some((x, y, fw, fh)) = seepui_platform::get_window_frame_top_left(&title)
            {
                seepui_platform::promote_pin_window(&title, x, y, fw, fh)
            } else {
                true
            };
            if did_promote {
                pin.promoted = true;
                let aspect = (!pin.is_scrollable).then_some((
                    f64::from(pin.base_logical_size.0),
                    f64::from(pin.base_logical_size.1),
                ));
                let (min_size, max_size) = pin_resize_bounds(pin.base_logical_size, pin.is_scrollable);
                let _ = seepui_platform::set_pin_window_resize_constraints(
                    &title, aspect, min_size, max_size,
                );
            }
        }
    } else {
        ui.close_window();
        return;
    }

    // Sync Pin state when the user resizes the window directly by dragging its edges/corners.
    let (live_w, live_h) = ui.window_size();
    if live_w >= 16.0
        && live_h >= 16.0
        && let Some(pin) = app.state.pins.get_mut(&pin_id)
        && pin.promoted
    {
        let mut accept_live_resize = true;
        if let Some(((exp_w, exp_h), at)) = pin.expected_window_size {
            if (live_w - exp_w).abs() <= 2.0 && (live_h - exp_h).abs() <= 2.0 {
                pin.expected_window_size = None;
                pin.last_window_size = (live_w, live_h);
                accept_live_resize = false;
            } else if at.elapsed() >= Duration::from_millis(180) {
                pin.expected_window_size = None;
            } else {
                accept_live_resize = false;
            }
        }
        if accept_live_resize
            && ((live_w - pin.last_window_size.0).abs() >= 1.0
                || (live_h - pin.last_window_size.1).abs() >= 1.0)
        {
            pin.last_window_size = (live_w, live_h);
            pin.drag = None;
            let raw_zoom = if pin.is_scrollable {
                live_w / pin.base_logical_size.0.max(1.0)
            } else {
                (live_w / pin.base_logical_size.0.max(1.0))
                    .min(live_h / pin.base_logical_size.1.max(1.0))
            };
            pin.zoom = raw_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
            pin.hud_notice = Some((
                format!("{}%", (pin.zoom * 100.0).round() as u32),
                Instant::now(),
            ));
        }
    }

    // Keyboard shortcuts: Cmd+W close, Cmd+C copy, Cmd+=/−/0 zoom.
    // (`Escape` is handled AFTER `ui.context_menu` so pressing Escape closes an open menu first.)
    let mut should_close = false;
    let mut should_copy = false;
    let mut zoom_delta_factor: Option<f32> = None;
    let mut reset_zoom = false;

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
    let was_menu_open = app
        .state
        .pins
        .get(&pin_id)
        .is_some_and(|p| p.context_menu_open);

    if !was_menu_open && scroll_y.abs() > 0.01 {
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
            let desired_zoom = if reset_zoom {
                1.0
            } else {
                pin.zoom * zoom_delta_factor.unwrap_or(1.0)
            };
            let (new_w, new_h, next_zoom) =
                compute_zoomed_pin_size(pin.base_logical_size, desired_zoom, pin.is_scrollable);
            if (next_zoom - pin.zoom).abs() > 0.001
                || (new_w - pin.last_window_size.0).abs() >= 1.0
                || (new_h - pin.last_window_size.1).abs() >= 1.0
            {
                pin.zoom = next_zoom;
                pin.last_window_size = (new_w, new_h);
                pin.expected_window_size = Some(((new_w, new_h), Instant::now()));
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
    let (bitmap, win_w, win_h, img_w, img_h, opacity, hud_notice) = {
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
        let render_w = if live_w >= 16.0 {
            live_w
        } else {
            pin.last_window_size.0
        };
        let render_h = if live_h >= 16.0 {
            live_h
        } else {
            pin.last_window_size.1
        };
        (
            pin.bitmap.clone(),
            render_w,
            render_h,
            pin.image_size.0.max(1) as f32,
            pin.image_size.1.max(1) as f32,
            pin.opacity,
            notice,
        )
    };

    if hud_notice.is_some() {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    let theme = ui.theme();
    let theme_surface = theme.surface;
    let theme_border_strong = theme.border_strong;
    let theme_fg = theme.foreground;

    let mut arm_drag = false;
    let mut image_pressed = false;

    // Opacity is applied ONLY to the pinned image + inset border on the transparent window,
    // leaving the right-click context menu and HUD overlays completely unaffected (100% opaque).
    // Note: the image fills `(0, 0, win_w, win_h)` directly without subtracting a border inset, so
    // at 100% zoom `drawn_size == bitmap.size()` (exact 1:1 pixel blit with zero resampling blur).
    let (draw_w, draw_h) = compute_pin_image_draw_size((win_w, win_h), (img_w, img_h), is_scrollable);
    let pointer_on_scrollbar = is_pointer_on_pin_scrollbar(
        ui.input().pointer,
        win_w,
        win_h,
        draw_h,
        is_scrollable,
    );

    let mut outer_style = Style::column().w_fill().h_fill().opacity(opacity);
    if !is_scrollable {
        outer_style = outer_style.items_center().justify_center();
    }
    let mut outer = ui.container(outer_style);
    if !native_drag && !pointer_on_scrollbar {
        outer = outer.drag_window();
    }

    let (_, img_resp) = outer.children_with_response(|ui| {
        if let Some(bmp) = bitmap.as_ref() {
            if is_scrollable {
                ui.scroll()
                    .style(Style::column().w_fill().h_fill())
                    .children(|ui| {
                        ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
                    });
            } else {
                ui.image(bmp).size(draw_w, draw_h).alt(t!("pin-image-alt"));
            }
        }
    });

    // Crisp 1px inset frame drawn over the image without shifting/shrinking the bitmap or
    // intercepting pointer/right-click hits from `img_resp`.
    let border_color = theme_border_strong.alpha(opacity);
    ui.overlay(Place::At(0.0, 0.0))
        .w(0.0)
        .h(0.0)
        .children(|ui| {
            ui.canvas(win_w, win_h)
                .pointer_events_none()
                .paint(move |p| {
                    p.rounded(cpui::Rect::new(0.0, 0.0, win_w, 1.0), 0.0, border_color);
                    p.rounded(
                        cpui::Rect::new(0.0, (win_h - 1.0).max(0.0), win_w, 1.0),
                        0.0,
                        border_color,
                    );
                    p.rounded(
                        cpui::Rect::new(0.0, 1.0, 1.0, (win_h - 2.0).max(0.0)),
                        0.0,
                        border_color,
                    );
                    p.rounded(
                        cpui::Rect::new((win_w - 1.0).max(0.0), 1.0, 1.0, (win_h - 2.0).max(0.0)),
                        0.0,
                        border_color,
                    );
                });
        });

    // Native CPUI right-click context menu backed by `Options::popups_outside(true)` so even
    // tiny Pin windows (e.g. 48x48) render the full menu & opacity submenu without clipping.
    let menu_open = ui
        .context_menu(&img_resp)
        .children(|ui| {
            if ui
                .menu_item(t!("pin-menu-copy"))
                .shortcut(Shortcut::command('c'))
                .clicked()
            {
                should_copy = true;
            }
            if ui
                .menu_item(t!("pin-menu-reset-zoom"))
                .shortcut(Shortcut::command('0'))
                .clicked()
            {
                reset_zoom = true;
            }
            ui.menu_separator();
            ui.submenu(t!("pin-menu-opacity")).children(|ui| {
                for pct in [100u32, 80, 60, 40] {
                    let target = pct as f32 / 100.0;
                    let active = (opacity - target).abs() < 0.05;
                    if ui
                        .menu_item(format!("{pct}%"))
                        .checked(active)
                        .keep_open(false)
                        .clicked()
                    {
                        new_opacity_preset = Some(target);
                    }
                }
            });
            ui.menu_separator();
            if ui
                .menu_item(t!("action-close"))
                .shortcut(Shortcut::command('w'))
                .danger()
                .clicked()
            {
                should_close = true;
            }
        })
        .is_some();

    if let Some(pin) = app.state.pins.get_mut(&pin_id) {
        pin.context_menu_open = menu_open;
    }

    let suppress_canvas_input = menu_open || was_menu_open;

    if !suppress_canvas_input && ui.take_key(Key::Escape) {
        should_close = true;
    }

    if !suppress_canvas_input && !pointer_on_scrollbar {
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
    if image_pressed && !suppress_canvas_input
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
            let (new_w, new_h) = pin.base_logical_size;
            pin.last_window_size = (new_w, new_h);
            pin.expected_window_size = Some(((new_w, new_h), Instant::now()));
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

    use super::{
        compute_pin_image_draw_size, compute_zoomed_pin_size, is_pointer_on_pin_scrollbar,
        pin_resize_bounds,
    };

    #[test]
    fn pin_scrollbar_hit_strip_only_claims_right_edge_when_overflowing() {
        // Non-scrollable pin never reserves a scrollbar gutter.
        assert!(!is_pointer_on_pin_scrollbar(
            Some((395.0, 100.0)),
            400.0,
            600.0,
            1800.0,
            false
        ));
        // Scrollable pin whose image fits without overflow has no scrollbar.
        assert!(!is_pointer_on_pin_scrollbar(
            Some((395.0, 100.0)),
            400.0,
            600.0,
            600.0,
            true
        ));
        // Overflowing scrollable pin reserves the right-edge scrollbar strip only.
        assert!(is_pointer_on_pin_scrollbar(
            Some((390.0, 120.0)),
            400.0,
            600.0,
            1800.0,
            true
        ));
        assert!(!is_pointer_on_pin_scrollbar(
            Some((350.0, 120.0)),
            400.0,
            600.0,
            1800.0,
            true
        ));
    }

    #[test]
    fn pin_image_draw_size_scales_with_window_and_preserves_aspect_on_free_resize() {
        // Aspect-locked resize fills edge-to-edge cleanly.
        assert_eq!(
            compute_pin_image_draw_size((400.0, 200.0), (800.0, 400.0), false),
            (400.0, 200.0)
        );
        // 1px rounding tolerance still fills edge-to-edge without a transparent sliver.
        assert_eq!(
            compute_pin_image_draw_size((401.0, 200.0), (800.0, 400.0), false),
            (401.0, 200.0)
        );
        // Free-form resize (e.g. Wayland WM ignoring PAspect) fits proportionally without stretching.
        assert_eq!(
            compute_pin_image_draw_size((400.0, 400.0), (800.0, 400.0), false),
            (400.0, 200.0)
        );
        // Scrollable tall pin matches viewport width and preserves full image aspect ratio.
        assert_eq!(
            compute_pin_image_draw_size((300.0, 500.0), (600.0, 3000.0), true),
            (300.0, 1500.0)
        );
    }

    #[test]
    fn pin_zoom_and_bounds_preserve_aspect_ratio_when_clamped() {
        let base = (400.0, 200.0);
        let ((min_w, min_h), (max_w, max_h)) = pin_resize_bounds(base, false);
        assert_eq!((min_w, min_h), (100.0, 50.0));
        assert_eq!((max_w, max_h), (1600.0, 800.0));

        // Clamping extreme zoom-out preserves 2:1 ratio instead of distorting one axis.
        let (w, h, z) = compute_zoomed_pin_size(base, 0.05, false);
        assert_eq!((w, h), (100.0, 50.0));
        assert!((z - 0.25).abs() < 1e-4);
    }

    #[test]
    fn pin_100_percent_renders_bit_exact_interior_pixels_without_resampling() {
        // 1px alternating black/white checkerboard: ANY fractional resampling (like a 2px border
        // inset shrink) smears 0x00 and 0xff into gray instead of preserving exact pixels.
        let (w, h) = (64u32, 64u32);
        let mut raw = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = if (x + y) % 2 == 0 { 255u8 } else { 0u8 };
                let idx = ((y * w + x) * 4) as usize;
                raw[idx] = v;
                raw[idx + 1] = v;
                raw[idx + 2] = v;
                raw[idx + 3] = 255;
            }
        }
        let rgba: Arc<[u8]> = raw.into();
        let bmp = Bitmap::from_rgba(w, h, rgba).expect("bitmap");

        struct SharpPinApp {
            bmp: Bitmap,
            w: f32,
            h: f32,
        }
        impl App for SharpPinApp {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.container(Style::column().w_fill().h_fill().items_center().justify_center())
                    .children(|ui| {
                        ui.image(&self.bmp).size(self.w, self.h);
                    });
            }
        }

        let mut target = Offscreen::new_transparent(w as f32, h as f32, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        let mut app = SharpPinApp {
            bmp,
            w: w as f32,
            h: h as f32,
        };
        ctx.frame(&mut target, &mut app);
        let snap = target.snapshot();

        for y in 2..(h - 2) {
            for x in 2..(w - 2) {
                let px = snap.pixels[(y * snap.width + x) as usize];
                let r = ((px >> 16) & 0xff) as u8;
                let expected = if (x + y) % 2 == 0 { 255u8 } else { 0u8 };
                assert_eq!(r, expected, "pixel ({x}, {y}) was resampled/blurred: got {r}");
            }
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
