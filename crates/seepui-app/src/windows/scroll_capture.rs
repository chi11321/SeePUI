use std::time::Duration;

use cpui::{Rect, Style, Ui, t};

use crate::app::{SCROLL_FRAME_TITLE, SCROLL_PREVIEW_TITLE, SeePuiApp};

/// Thickness (logical px) of the click-through outer border ring drawn outside the live capture area.
pub const SCROLL_FRAME_OUTSET: f32 = 4.0;
pub const SCROLL_PREVIEW_WIDTH: f32 = 220.0;

/// Renders the transparent, click-through border frame around the live scrolling region.
///
/// The border lies strictly in the outer `4px` ring outside `region_logical` and the window is
/// configured with `ignoresMouseEvents = true` and `NSWindowSharingType::None` on macOS so the
/// user scrolls the real app underneath directly and the border never appears in captured frames.
pub fn render_frame(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    let Some(scroll) = app
        .state
        .active_capture
        .as_mut()
        .and_then(|s| s.live_scroll.as_mut())
    else {
        ui.close_window();
        return;
    };

    let r = scroll.region_logical;
    let frame_x = r.x - SCROLL_FRAME_OUTSET;
    let frame_y = r.y - SCROLL_FRAME_OUTSET;
    let frame_w = (r.width + SCROLL_FRAME_OUTSET * 2.0).max(16.0);
    let frame_h = (r.height + SCROLL_FRAME_OUTSET * 2.0).max(16.0);

    if !scroll.frame_promoted
        && seepui_platform::promote_scroll_frame_window(
            SCROLL_FRAME_TITLE,
            f64::from(frame_x),
            f64::from(frame_y),
            f64::from(frame_w),
            f64::from(frame_h),
        )
    {
        scroll.frame_promoted = true;
    }

    let is_warning = scroll
        .warning_until
        .is_some_and(|until| std::time::Instant::now() < until);
    let theme = ui.theme();
    let outer_contrast = theme.background.alpha(0.75);
    let border_color = if is_warning {
        theme.warning
    } else if scroll.auto_scroll_dir.is_active() {
        theme.accent
    } else {
        theme.foreground.alpha(0.85)
    };

    if is_warning {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    let outer = 3.0_f32;
    let inner = 2.0_f32;
    ui.container(Style::column().w_fill().h_fill())
        .children(|ui| {
            ui.canvas(frame_w, frame_h)
                .pointer_events_none()
                .paint(move |p| {
                    // Draw 4 outer edge strips strictly in `[0..3]` and `[len-3..len]`,
                    // leaving the entire interior capture area 100% clear and unobstructed.
                    p.rounded(Rect::new(0.0, 0.0, frame_w, outer), 0.0, outer_contrast);
                    p.rounded(
                        Rect::new(0.0, (frame_h - outer).max(0.0), frame_w, outer),
                        0.0,
                        outer_contrast,
                    );
                    let outer_side_h = (frame_h - outer * 2.0).max(0.0);
                    if outer_side_h > 0.0 {
                        p.rounded(
                            Rect::new(0.0, outer, outer, outer_side_h),
                            0.0,
                            outer_contrast,
                        );
                        p.rounded(
                            Rect::new((frame_w - outer).max(0.0), outer, outer, outer_side_h),
                            0.0,
                            outer_contrast,
                        );
                    }

                    // Crisp 2px theme-matched inner frame line.
                    let inset = 0.5_f32;
                    let w_in = (frame_w - inset * 2.0).max(0.0);
                    let h_in = (frame_h - inset * 2.0).max(0.0);
                    p.rounded(Rect::new(inset, inset, w_in, inner), 0.0, border_color);
                    p.rounded(
                        Rect::new(inset, (inset + h_in - inner).max(inset), w_in, inner),
                        0.0,
                        border_color,
                    );
                    let side_h = (h_in - inner * 2.0).max(0.0);
                    if side_h > 0.0 {
                        p.rounded(
                            Rect::new(inset, inset + inner, inner, side_h),
                            0.0,
                            border_color,
                        );
                        p.rounded(
                            Rect::new(
                                (inset + w_in - inner).max(inset),
                                inset + inner,
                                inner,
                                side_h,
                            ),
                            0.0,
                            border_color,
                        );
                    }
                });
        });
}

/// Computes the screen rect `(x, y, w, h)` for the live scroll preview side window,
/// placed cleanly beside the active capture region (preferring left or right space).
pub fn compute_preview_window_rect(
    region: seepui_core::Rect,
    mon: seepui_core::Rect,
) -> (f32, f32, f32, f32) {
    let w = SCROLL_PREVIEW_WIDTH;
    let h = region.height.clamp(220.0, (mon.height * 0.72).max(240.0));
    let gap = 14.0;
    let x = if region.x - gap - w >= mon.x + 8.0 {
        region.x - gap - w
    } else if region.x + region.width + gap + w <= mon.x + mon.width - 8.0 {
        region.x + region.width + gap
    } else {
        (mon.x + 12.0).min(mon.x + mon.width - w - 8.0)
    };
    let y = region.y.clamp(
        mon.y + 12.0,
        (mon.y + mon.height - h - 12.0).max(mon.y + 12.0),
    );
    (x.round(), y.round(), w.round(), h.round())
}

/// Renders the live growing long-screenshot preview window beside the capture area.
pub fn render_preview(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    let (frame_count, img_w, img_h, preview_bmp, is_warning, last_direction_up, win_rect) = {
        let Some(scroll) = app
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.as_mut())
        else {
            ui.close_window();
            return;
        };
        if !scroll.show_preview {
            ui.close_window();
            return;
        }
        let rect = compute_preview_window_rect(scroll.region_logical, scroll.monitor_bounds);
        if !scroll.preview_promoted
            && seepui_platform::promote_scroll_auxiliary_window(
                SCROLL_PREVIEW_TITLE,
                f64::from(rect.0),
                f64::from(rect.1),
                f64::from(rect.2),
                f64::from(rect.3),
            )
        {
            scroll.preview_promoted = true;
        }
        let warn = scroll
            .warning_until
            .is_some_and(|until| std::time::Instant::now() < until);
        (
            scroll.frame_count,
            scroll.stitched_width.max(1),
            scroll.stitched_height.max(1),
            scroll.preview_bitmap.clone(),
            warn,
            scroll.last_direction_up,
            rect,
        )
    };

    if is_warning {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    let theme = ui.theme();
    let inner_w = (win_rect.2 - 18.0).max(120.0);
    let draw_h = (inner_w * (img_h as f32 / img_w as f32)).max(40.0);
    let status_color = if is_warning {
        theme.warning
    } else {
        theme.muted_foreground
    };

    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .p(8)
            .gap(6)
            .rounded(12)
            .bg(theme.background)
            .border(1.0, theme.border_strong),
    )
    .children(|ui| {
        ui.container(Style::row().w_fill().items_center().px(2))
            .text_size(11.5)
            .text_color(status_color)
            .children(|ui| {
                if is_warning {
                    ui.text(t!("scroll-slow-down"));
                } else {
                    ui.text(t!(
                        "scroll-live-status",
                        frames = frame_count,
                        width = img_w,
                        height = img_h
                    ));
                }
            });

        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .rounded(8)
                .bg(theme.surface)
                .border(1.0, theme.border),
        )
        .children(|ui| {
            let mut scroll_box = ui
                .scroll()
                .style(Style::column().w_fill().h_fill().rounded(8));
            if !last_direction_up {
                scroll_box = scroll_box.stick_to_end();
            }
            scroll_box.children(|ui| {
                if let Some(bmp) = preview_bmp.as_ref() {
                    ui.image(bmp).size(inner_w, draw_h);
                }
            });
        });
    });
}
