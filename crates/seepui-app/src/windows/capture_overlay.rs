mod paint;
mod toolbar;

use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui::{Color, CursorIcon, Key, KeyCode, Place, Rect, Sizing, Style, Ui, t};
use seepui_core::{Point, Rect as CoreRect, RgbaColor};
use seepui_editor::{
    Annotation, AnnotationId, AnnotationShape, MosaicMode, ToolKind, apply_mosaic_brush_segment,
    arrow_head_length_for_stroke, restore_eraser_segment,
};
use seepui_ocr::OcrSelection;

use crate::app::{CAPTURE_TOOLBAR_TITLE, SeePuiApp};
use crate::icons::LucideIcon;
use crate::shortcut_ui::shortcut_triggered;
use crate::state::{
    AnnotationHandle, AxProbeRequest, CanvasInteraction, CaptureSession, CaptureStage,
    DrawingDraft, ResizeHandle, TextDraft, capture_overlay_title, capture_toolbar_window,
};

pub use self::paint::paint_custom;
use self::paint::{
    ANNOTATION_HANDLE_SIZE, HANDLE_SIZE, annotation_handle_centers, clamp_stitched_pan,
    handle_centers, image_display_rect_with_view, map_rect, text_draft_caret_rect, to_cpui_color,
    zoom_stitched_at,
};
pub use self::toolbar::{
    EMBEDDED_TOOLBAR_IN_OVERLAY, EmbeddedToolbarContext, TOOLBAR_SECONDARY_HEIGHT, TOOLTIP_PAD_TOP,
    TOOLTIP_PAD_X, render_embedded_toolbar, render_toolbar, snap_toolbar_to_selection,
    toolbar_window_metrics,
};

/// Base tag for per-monitor custom canvas painting (`CAPTURE_CANVAS_TAG_BASE + mon_idx`).
pub const CAPTURE_CANVAS_TAG_BASE: u32 = 100;
const DOUBLE_CLICK_MAX_GAP: Duration = Duration::from_millis(360);
const DOUBLE_CLICK_MAX_DIST: f32 = 8.0;

/// Handles global capture-session keyboard shortcuts (Esc, Delete, Enter -> Copy, Cmd/Ctrl+C, Undo/Redo)
/// identically whether keyboard focus is on any monitor's capture overlay or the floating toolbar window.
///
/// Uses `ui.take_key(...)` so Enter / Escape / Delete always work even when a focusable canvas or
/// toolbar button holds CPUI widget focus.
///
/// Returns `true` if the capture session was closed during shortcut handling.
pub(crate) fn handle_capture_shortcuts(app: &mut SeePuiApp, ui: &mut Ui<'_>) -> bool {
    if ui.take_key(Key::Escape) {
        let is_scrolling = app
            .state
            .active_capture
            .as_ref()
            .is_some_and(CaptureSession::is_scroll_active);
        if is_scrolling {
            app.cancel_scroll_capture();
            return false;
        }
        let is_ocr = app
            .state
            .active_capture
            .as_ref()
            .is_some_and(|s| s.ocr_mode);
        let has_text_draft = app
            .state
            .active_capture
            .as_ref()
            .is_some_and(|s| s.text_draft.is_some());
        if has_text_draft {
            if let Some(s) = app.state.active_capture.as_mut() {
                s.text_draft = None;
                s.bump_revision();
            }
            app.sync_capture_ime_window_level();
            return false;
        }
        let closed_picker = app.state.active_capture.as_mut().is_some_and(|s| {
            if s.color_picker_open {
                s.color_picker_open = false;
                true
            } else {
                false
            }
        });
        if closed_picker {
            return false;
        }
        if is_ocr {
            app.exit_ocr_mode();
            return false;
        }
        let deselected = app.state.active_capture.as_mut().is_some_and(|s| {
            if s.selected_annotation.take().is_some() {
                s.bump_revision();
                true
            } else {
                false
            }
        });
        if deselected {
            return false;
        }
        app.begin_capture_fade_out(true);
        return true;
    }

    let mut shortcut_undo = false;
    let mut shortcut_redo = false;
    let mut shortcut_delete_selected = false;
    let mut shortcut_copy_and_close = false;
    let mut shortcut_scroll_copy = false;
    let mut shortcut_ocr_select_all = false;
    let mut shortcut_copy_ocr_text: Option<String> = None;
    let mut shortcut_select_tool: Option<ToolKind> = None;
    let mut shortcut_toggle_ocr = false;
    let mut shortcut_start_scroll = false;
    let mut shortcut_pin = false;
    let mut shortcut_save = false;
    let mut shortcut_stitched_zoom: Option<f32> = None;

    {
        let (
            has_text_draft,
            is_editing,
            is_scrolling,
            is_stitched,
            has_selected,
            is_ocr,
            ocr_copy_candidate,
            active_tool,
        ) = app
            .state
            .active_capture
            .as_ref()
            .map(|s| {
                let ocr_text = if s.ocr_mode {
                    s.ocr_result.as_ref().and_then(|r| {
                        let sel = s.ocr_selection.selected_text(r);
                        if !sel.is_empty() {
                            Some(sel)
                        } else {
                            let all = r.full_text();
                            (!all.is_empty()).then_some(all)
                        }
                    })
                } else {
                    None
                };
                (
                    s.text_draft.is_some(),
                    s.stage == CaptureStage::Editing,
                    s.is_scroll_active(),
                    s.is_stitched_image,
                    s.selected_annotation.is_some(),
                    s.ocr_mode,
                    ocr_text,
                    s.document.active_tool,
                )
            })
            .unwrap_or((
                false,
                false,
                false,
                false,
                false,
                false,
                None,
                ToolKind::Select,
            ));

        let color_picker_open = app
            .state
            .active_capture
            .as_ref()
            .is_some_and(|s| s.color_picker_open);
        let in_toolbar_text_input = color_picker_open
            || ((ui.window() == capture_toolbar_window() || EMBEDDED_TOOLBAR_IN_OVERLAY)
                && active_tool == ToolKind::Watermark);

        if !has_text_draft && !in_toolbar_text_input {
            if is_scrolling {
                if ui.take_key(Key::Enter) {
                    shortcut_scroll_copy = true;
                }
                for sc in &ui.input().shortcuts {
                    let is_cmd = sc.mods.cmd || sc.mods.ctrl;
                    if is_cmd && matches!(sc.key, KeyCode::Char('c' | 'C')) {
                        shortcut_scroll_copy = true;
                    }
                }
            } else if is_editing {
                if !is_ocr
                    && has_selected
                    && (ui.take_key(Key::Backspace) || ui.take_key(Key::Delete))
                {
                    shortcut_delete_selected = true;
                }
                if ui.take_key(Key::Enter) {
                    shortcut_copy_and_close = true;
                }
                for sc in &ui.input().shortcuts {
                    let is_cmd = sc.mods.cmd || sc.mods.ctrl;
                    if is_cmd && matches!(sc.key, KeyCode::Char('a' | 'A')) && is_ocr {
                        shortcut_ocr_select_all = true;
                    } else if is_cmd && matches!(sc.key, KeyCode::Char('c' | 'C')) {
                        if let Some(ref txt) = ocr_copy_candidate {
                            shortcut_copy_ocr_text = Some(txt.clone());
                        } else if !is_ocr {
                            shortcut_copy_and_close = true;
                        }
                    } else if is_cmd && matches!(sc.key, KeyCode::Char('z' | 'Z')) {
                        if sc.mods.shift || ui.input().shift {
                            shortcut_redo = true;
                        } else {
                            shortcut_undo = true;
                        }
                    } else if is_cmd && matches!(sc.key, KeyCode::Char('y' | 'Y')) {
                        shortcut_redo = true;
                    } else if is_cmd && is_stitched {
                        match sc.key {
                            KeyCode::Char('=' | '+') => shortcut_stitched_zoom = Some(1.25),
                            KeyCode::Char('-') => shortcut_stitched_zoom = Some(1.0 / 1.25),
                            KeyCode::Char('0') => shortcut_stitched_zoom = Some(0.0),
                            _ => {}
                        }
                    }
                }

                // Customizable post-capture tool & action hotkeys (Settings -> Hotkeys).
                let th = &app.state.config.hotkeys.tools;
                if shortcut_triggered(ui, &th.save) {
                    shortcut_save = true;
                } else if shortcut_triggered(ui, &th.pin) {
                    shortcut_pin = true;
                } else if seepui_ocr::OCR_AVAILABLE && shortcut_triggered(ui, &th.ocr) {
                    shortcut_toggle_ocr = true;
                } else if !is_stitched && shortcut_triggered(ui, &th.scroll) {
                    shortcut_start_scroll = true;
                } else if shortcut_triggered(ui, &th.rect) {
                    shortcut_select_tool = Some(ToolKind::Rectangle);
                } else if shortcut_triggered(ui, &th.line) {
                    shortcut_select_tool = Some(ToolKind::Line);
                } else if shortcut_triggered(ui, &th.ellipse) {
                    shortcut_select_tool = Some(ToolKind::Ellipse);
                } else if shortcut_triggered(ui, &th.arrow) {
                    shortcut_select_tool = Some(ToolKind::Arrow);
                } else if shortcut_triggered(ui, &th.brush) {
                    shortcut_select_tool = Some(ToolKind::Brush);
                } else if shortcut_triggered(ui, &th.highlighter) {
                    shortcut_select_tool = Some(ToolKind::Highlighter);
                } else if shortcut_triggered(ui, &th.mosaic) {
                    shortcut_select_tool = Some(ToolKind::Mosaic);
                } else if shortcut_triggered(ui, &th.text) {
                    shortcut_select_tool = Some(ToolKind::Text);
                } else if shortcut_triggered(ui, &th.watermark) {
                    shortcut_select_tool = Some(ToolKind::Watermark);
                } else if shortcut_triggered(ui, &th.eraser) {
                    shortcut_select_tool = Some(ToolKind::Eraser);
                }
            }
        }
    }

    if shortcut_ocr_select_all {
        if let Some(session) = app.state.active_capture.as_mut()
            && let Some(ocr) = session.ocr_result.as_ref() {
                session.ocr_selection.select_all(ocr);
                session.bump_revision();
            }
        return false;
    }
    if let Some(ocr_text) = shortcut_copy_ocr_text {
        ui.copy_text(&ocr_text);
        app.state.status_message = t!("status-copied-text").to_string();
        if let Some(session) = app.state.active_capture.as_mut() {
            session.ocr_copied_notice = Some((t!("ocr-copied").to_string(), Instant::now()));
        }
        return false;
    }
    if shortcut_scroll_copy {
        app.finish_scroll_capture_and_copy(ui);
        return true;
    }
    if shortcut_delete_selected
        && let Some(session) = app.state.active_capture.as_mut()
            && let Some(sel_id) = session.selected_annotation.take() {
                let was_baked = session
                    .document
                    .annotation(sel_id)
                    .is_some_and(Annotation::is_mosaic_effect);
                if session.document.remove_annotation(sel_id) {
                    if was_baked {
                        session.refresh_mosaic_layer();
                    } else {
                        session.bump_revision();
                    }
                }
            }
    if shortcut_undo {
        apply_undo(app);
    }
    if shortcut_redo {
        apply_redo(app);
    }
    if let Some(zoom_cmd) = shortcut_stitched_zoom {
        if let Some(session) = app.state.active_capture.as_mut()
            && session.is_stitched_image
        {
            session.pending_stitched_zoom = Some(zoom_cmd);
        }
        return false;
    }
    if let Some(tool) = shortcut_select_tool {
        if let Some(session) = app.state.active_capture.as_mut() {
            session.ocr_mode = false;
            session.ocr_loading = false;
            session.ocr_selection.clear();
            session.selected_annotation = None;
            session.color_picker_open = false;
            session.document.set_active_tool(tool);
            if tool == ToolKind::Watermark && session.document.style.watermark_tiled {
                ensure_tiled_watermark(session);
            } else {
                session.bump_revision();
            }
        }
        app.sync_capture_ime_window_level();
        if tool == ToolKind::Text {
            app.request_focus_overlay();
        }
        return false;
    }
    if shortcut_toggle_ocr {
        app.run_ocr_on_active_capture();
        return false;
    }
    if shortcut_start_scroll {
        app.begin_scroll_capture();
        return false;
    }
    if shortcut_save {
        app.save_active_capture(ui);
        return false;
    }
    if shortcut_pin {
        app.pin_active_capture(ui);
        return true;
    }
    if shortcut_copy_and_close {
        app.copy_active_capture_and_finish(ui);
        return true;
    }
    false
}

pub(crate) fn apply_undo(app: &mut SeePuiApp) {
    let mut selection_changed = false;
    if let Some(session) = app.state.active_capture.as_mut() {
        // The live scroll frame owns the selection, and the stitched result replaces the document.
        if session.is_scroll_active() {
            return;
        }
        if let Some(draft) = session.text_draft.take() {
            commit_text_draft(session, draft);
        }
        let had_baked = has_mosaic_annotation(session);
        let selection_before = session.selection_rect;
        if session.document.undo(&mut session.selection_rect) {
            if session.selection_rect != selection_before {
                selection_changed = true;
                after_selection_change(session);
                snap_toolbar_to_selection(session);
            } else {
                if let Some(sel_id) = session.selected_annotation
                    && session.document.annotation(sel_id).is_none() {
                        session.selected_annotation = None;
                    }
                if had_baked || has_mosaic_annotation(session) {
                    session.refresh_mosaic_layer();
                } else {
                    session.bump_revision();
                }
                // A restored tiled watermark may carry an older selection's bounds.
                sync_tiled_watermark_bounds(session);
            }
        }
    }
    if selection_changed {
        leave_ocr_for_new_selection(app);
        app.maybe_start_silent_ocr();
    }
    app.sync_capture_ime_window_level();
}

pub(crate) fn apply_redo(app: &mut SeePuiApp) {
    let mut selection_changed = false;
    if let Some(session) = app.state.active_capture.as_mut() {
        if session.is_scroll_active() {
            return;
        }
        let had_baked = has_mosaic_annotation(session);
        let selection_before = session.selection_rect;
        if session.document.redo(&mut session.selection_rect) {
            if session.selection_rect != selection_before {
                selection_changed = true;
                after_selection_change(session);
                snap_toolbar_to_selection(session);
            } else {
                if had_baked || has_mosaic_annotation(session) {
                    session.refresh_mosaic_layer();
                } else {
                    session.bump_revision();
                }
                sync_tiled_watermark_bounds(session);
            }
        }
    }
    if selection_changed {
        leave_ocr_for_new_selection(app);
        app.maybe_start_silent_ocr();
    }
}

/// OCR mode shows the text of the area it read; once undo or redo moves the selection away from
/// it, leave OCR mode as Esc would.
fn leave_ocr_for_new_selection(app: &mut SeePuiApp) {
    let stale = app
        .state
        .active_capture
        .as_ref()
        .is_some_and(|s| s.ocr_mode && s.ocr_result_rect != s.selection_rect);
    if stale {
        app.exit_ocr_mode();
    }
}

/// Follow-up work once the selection has settled on a new rect (drag released, undo, redo):
/// re-fit tiled watermarks, drop OCR results for the old area and repaint the clipped canvas.
fn after_selection_change(session: &mut CaptureSession) {
    sync_tiled_watermark_bounds(session);
    if session.ocr_result_rect != session.selection_rect {
        session.ocr_result = None;
        session.ocr_result_rect = None;
        session.ocr_error = None;
        session.silent_ocr_notice = None;
        session.ocr_selection.clear();
    }
    session.bump_revision();
}

/// Shows the floating toolbar again once the selection move / resize that hid it has ended,
/// placed beside the new selection unless the user had dragged it elsewhere. Runs every frame so
/// the toolbar also returns when the drag ends some other way than a release on the canvas.
fn restore_toolbar_after_drag(session: &mut CaptureSession) {
    if !session.toolbar_hidden_for_drag
        || matches!(
            session.interaction,
            CanvasInteraction::MovingSelection { .. } | CanvasInteraction::ResizingSelection { .. }
        )
    {
        return;
    }
    session.toolbar_hidden_for_drag = false;
    if EMBEDDED_TOOLBAR_IN_OVERLAY && !session.is_scroll_active() {
        return;
    }
    snap_toolbar_to_selection(session);
    seepui_platform::show_window_no_activate_by_title(CAPTURE_TOOLBAR_TITLE);
    // Re-apply target position after mapping so X11 window managers that ignore ConfigureWindow on
    // unmapped windows still place the toolbar cleanly below the updated selection.
    #[cfg(target_os = "linux")]
    if !session.toolbar_user_moved
        && session.toolbar_promoted
        && let Some((main_x, main_y)) = session.toolbar_main_origin_tl
    {
        let (win_w, win_h) = session.toolbar_last_size;
        let win_x = (main_x - TOOLTIP_PAD_X).round();
        let win_y = (main_y - session.toolbar_extra_top - TOOLTIP_PAD_TOP).round();
        seepui_platform::set_window_frame_top_left(
            CAPTURE_TOOLBAR_TITLE,
            f64::from(win_x),
            f64::from(win_y),
            f64::from(win_w),
            f64::from(win_h),
        );
    }
}

/// Ensures at least one tiled watermark annotation exists across `selection_rect` (or the full canvas).
pub(crate) fn ensure_tiled_watermark(session: &mut CaptureSession) {
    let already_exists = session
        .document
        .annotations()
        .iter()
        .any(|a| matches!(a.shape, AnnotationShape::Watermark { tiled: true, .. }));
    if already_exists {
        sync_active_watermarks(session, None);
        return;
    }
    let bounds = session.selection_rect.unwrap_or_else(|| {
        let base = session.document.base_image();
        CoreRect::new(0.0, 0.0, base.width() as f32, base.height() as f32)
    });
    let style = session.document.style;
    let display_scale = session.display_scale_factor();
    let label = if session.watermark_text.trim().is_empty() {
        "SeePUI".to_owned()
    } else {
        session.watermark_text.clone()
    };
    let id = session.document.add_annotation(AnnotationShape::Watermark {
        bounds,
        text: label,
        font_size: style.font_size * display_scale,
        opacity: style.watermark_opacity,
        angle_deg: style.watermark_angle_deg,
        tiled: true,
    });
    if let Some(ann) = session.document.annotation_mut(id) {
        ann.color = style.color;
    }
    session.refresh_mosaic_layer();
}

/// Applies the latest Watermark style & text from `session` onto the selected watermark (if any)
/// or all existing tiled watermarks, then re-bakes the canvas immediately.
pub(crate) fn sync_active_watermarks(
    session: &mut CaptureSession,
    selected_id: Option<AnnotationId>,
) {
    let style = session.document.style;
    let display_scale = session.display_scale_factor();
    let img_font_size = style.font_size * display_scale;
    let sel_bounds = session.selection_rect.unwrap_or_else(|| {
        let base = session.document.base_image();
        CoreRect::new(0.0, 0.0, base.width() as f32, base.height() as f32)
    });
    let text_val = session.watermark_text.clone();
    let mut changed = false;

    if let Some(id) = selected_id
        && let Some(ann) = session.document.annotation_mut(id)
            && let AnnotationShape::Watermark {
                bounds,
                text,
                font_size,
                opacity,
                angle_deg,
                tiled,
            } = &mut ann.shape
            {
                ann.color = style.color;
                *text = text_val.clone();
                *font_size = img_font_size;
                *opacity = style.watermark_opacity;
                *angle_deg = style.watermark_angle_deg;
                if *tiled != style.watermark_tiled {
                    *tiled = style.watermark_tiled;
                    if *tiled {
                        *bounds = sel_bounds;
                    } else {
                        let w = (240.0 * display_scale).min(sel_bounds.width.max(48.0));
                        let h = (84.0 * display_scale).min(sel_bounds.height.max(32.0));
                        *bounds = CoreRect::new(
                            sel_bounds.x + (sel_bounds.width - w) * 0.5,
                            sel_bounds.y + (sel_bounds.height - h) * 0.5,
                            w,
                            h,
                        );
                    }
                }
                changed = true;
            }

    if !changed {
        let tiled_ids: Vec<AnnotationId> = session
            .document
            .annotations()
            .iter()
            .filter_map(|a| {
                matches!(a.shape, AnnotationShape::Watermark { tiled: true, .. }).then_some(a.id)
            })
            .collect();
        for id in tiled_ids {
            if let Some(ann) = session.document.annotation_mut(id) {
                ann.color = style.color;
                if let AnnotationShape::Watermark {
                    bounds,
                    text,
                    font_size,
                    opacity,
                    angle_deg,
                    ..
                } = &mut ann.shape
                {
                    *bounds = sel_bounds;
                    *text = text_val.clone();
                    *font_size = img_font_size;
                    *opacity = style.watermark_opacity;
                    *angle_deg = style.watermark_angle_deg;
                    changed = true;
                }
            }
        }
    }

    if changed {
        session.refresh_mosaic_layer();
    }
}

/// Keeps any tiled watermark's bounds aligned with `selection_rect` when the user moves/resizes selection.
fn sync_tiled_watermark_bounds(session: &mut CaptureSession) {
    let Some(sel) = session.selection_rect else {
        return;
    };
    let mut updated = false;
    let tiled_ids: Vec<AnnotationId> = session
        .document
        .annotations()
        .iter()
        .filter_map(|a| {
            matches!(a.shape, AnnotationShape::Watermark { tiled: true, .. }).then_some(a.id)
        })
        .collect();
    for id in tiled_ids {
        if let Some(ann) = session.document.annotation_mut(id)
            && let AnnotationShape::Watermark { bounds, .. } = &mut ann.shape
                && *bounds != sel {
                    *bounds = sel;
                    updated = true;
                }
    }
    if updated {
        session.refresh_mosaic_layer();
    }
}

const MAGNIFIER_COLS: i32 = 15;
const MAGNIFIER_ROWS: i32 = 11;
const MAGNIFIER_CELL: f32 = 8.0;
const MAGNIFIER_CANVAS_W: f32 = MAGNIFIER_COLS as f32 * MAGNIFIER_CELL; // 120.0
const MAGNIFIER_CANVAS_H: f32 = MAGNIFIER_ROWS as f32 * MAGNIFIER_CELL; // 88.0
const MAGNIFIER_BOX_W: f32 = 132.0;
const MAGNIFIER_BOX_H: f32 = 134.0;

/// Renders one display's fullscreen capture / smart-selection / annotation / OCR overlay window.
///
/// Every connected display receives its own borderless overlay window (`capture_overlay_window(monitor_id)`),
/// allowing seamless smart-window snapping, pixel magnification, and region selection on any screen.
pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>, monitor_id: u32) {
    // Process any open native Save FileDialog opened via keyboard shortcut on this overlay window
    // BEFORE promoting windows or handling input, so Cancel/Save always resolves cleanly.
    if app.handle_pending_save_dialog(ui) {
        ui.request_repaint_after(Duration::from_millis(32));
        return;
    }

    let (mon_idx, mon_bounds, is_scrolling) = {
        let Some(session) = app.state.active_capture.as_ref() else {
            ui.close_window();
            return;
        };
        let Some(idx) = session.monitor_index(monitor_id) else {
            ui.close_window();
            return;
        };
        (
            idx,
            session.monitors[idx].monitor_bounds,
            session.is_scroll_active(),
        )
    };

    // During live scrolling capture, frozen overlays dismiss immediately so the real desktop is live.
    if is_scrolling {
        seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
        ui.close_window();
        return;
    }

    // Promote this display's overlay window above the macOS menu bar & Dock on first frame so the
    // screenshot aligns 1:1 with the physical display without vertical squash or offset.
    if let Some(session) = app.state.active_capture.as_mut() {
        let make_key = session.active_monitor_id == monitor_id;
        let mut just_promoted = false;
        if let Some(mon) = session.monitor_mut(monitor_id)
            && !mon.overlay_promoted {
                let b = mon.monitor_bounds;
                let title = capture_overlay_title(monitor_id);
                if seepui_platform::promote_capture_overlay_window(
                    &title,
                    f64::from(b.x),
                    f64::from(b.y),
                    f64::from(b.width),
                    f64::from(b.height),
                    make_key,
                ) {
                    mon.overlay_promoted = true;
                    just_promoted = true;
                }
            }
        if just_promoted
            && session.stage == CaptureStage::Editing
            && !session.is_scroll_active()
            && session.toolbar_promoted
        {
            seepui_platform::sync_capture_toolbar_owner(
                CAPTURE_TOOLBAR_TITLE,
                Some(&capture_overlay_title(session.active_monitor_id)),
            );
        }
        if session.monitor(monitor_id).is_some_and(|m| m.overlay_promoted) {
            session.mark_first_painted();
        }
    }

    // Keep macOS overlay/toolbar window levels below IME candidate layer (20) whenever typing text/watermark.
    app.sync_capture_ime_window_level();

    let mut is_closing = app
        .state
        .active_capture
        .as_ref()
        .is_some_and(CaptureSession::is_closing);

    // Shared keyboard shortcuts (Esc, Delete, Enter -> Copy, Cmd+C, Undo/Redo).
    if !is_closing && handle_capture_shortcuts(app, ui) {
        // If shortcut triggered scrim fade-out (Esc / Enter / Cmd+C), stay in this frame and fall
        // through to paint the cached screenshot + fading scrim; only early-return if session ended
        // immediately (e.g. Pin).
        if app.state.active_capture.is_none() {
            return;
        }
        is_closing = app
            .state
            .active_capture
            .as_ref()
            .is_some_and(CaptureSession::is_closing);
    }

    // Track live global cursor position across ALL monitors during `Selecting` so hovering onto
    // any display seamlessly activates smart-window snap & pixel magnifier on that display.
    let global_mouse_in_this_monitor: Option<(f32, f32)> =
        seepui_platform::current_mouse_location_top_left().and_then(|(gx, gy)| {
            let gx = gx as f32;
            let gy = gy as f32;
            if gx >= mon_bounds.x
                && gx < mon_bounds.x + mon_bounds.width
                && gy >= mon_bounds.y
                && gy < mon_bounds.y + mon_bounds.height
            {
                Some((gx - mon_bounds.x, gy - mon_bounds.y))
            } else {
                None
            }
        });

    // While a canvas drag runs on the locked editing monitor, read the primary button from the OS.
    // The floating toolbar is its own native window: a release over it never reaches this overlay,
    // which would leave the drag latched to the pointer. `None` = the OS state can't be read here.
    let canvas_drag_active = app.state.active_capture.as_ref().is_some_and(|s| {
        s.stage == CaptureStage::Editing
            && s.active_monitor_id == monitor_id
            && !matches!(
                s.interaction,
                CanvasInteraction::Idle
                    | CanvasInteraction::PanningStitched {
                        via_middle: true,
                        ..
                    }
            )
    });
    let global_primary_down = canvas_drag_active
        .then(seepui_platform::primary_mouse_button_state)
        .flatten();
    let pointer_pressed = ui.input().pressed;
    let (pointer_down, pointer_released) = match global_primary_down {
        Some(down) => (down, ui.input().released || !down),
        None => (ui.input().down, ui.input().released),
    };
    let pointer_secondary = ui.input().secondary;
    let middle_pressed = ui.input().middle_pressed;
    let middle_down = ui.input().middle_down;
    let middle_released = ui.input().middle_released;
    let shift_held = ui.input().shift;

    if let Some(session) = app.state.active_capture.as_mut()
        && session.stage == CaptureStage::Selecting
        && matches!(session.interaction, CanvasInteraction::Idle)
        && (global_mouse_in_this_monitor.is_some()
            || pointer_pressed
            || (seepui_platform::current_mouse_location_top_left().is_none()
                && ui.input().pointer.is_some()))
    {
        session.active_monitor_id = monitor_id;
    }

    if (pointer_pressed || pointer_secondary)
        && app
            .state
            .active_capture
            .as_ref()
            .is_some_and(|s| s.stage == CaptureStage::Editing && !s.is_scroll_active())
    {
        seepui_platform::sync_capture_toolbar_owner(
            CAPTURE_TOOLBAR_TITLE,
            Some(&capture_overlay_title(monitor_id)),
        );
    }

    let (
        stage,
        is_active_monitor,
        canvas_revision,
        img_w,
        img_h,
        is_stitched,
        stitched_zoom,
        stitched_pan,
    ) = {
        let Some(s) = app.state.active_capture.as_ref() else {
            ui.close_window();
            return;
        };
        let is_active = s.active_monitor_id == monitor_id;
        let is_active_editing = s.stage == CaptureStage::Editing && is_active;
        let (w, h) = if is_active_editing {
            let base = s.document.base_image();
            (base.width().max(1) as f32, base.height().max(1) as f32)
        } else if let Some(mon) = s.monitor(monitor_id) {
            (
                mon.image.width().max(1) as f32,
                mon.image.height().max(1) as f32,
            )
        } else {
            ui.close_window();
            return;
        };
        (
            s.stage,
            is_active,
            s.canvas_revision,
            w,
            h,
            is_active_editing && s.is_stitched_image,
            s.stitched_zoom,
            s.stitched_pan,
        )
    };

    // Lightweight repaint polling keeps hover updates, cross-monitor handoff, and pixel magnifier
    // 100% fluid at ~120Hz with zero canvas pixel re-blitting (`custom_area` is cached by revision).
    match stage {
        CaptureStage::Selecting if is_active_monitor => {
            ui.request_repaint_after(Duration::from_millis(8));
        }
        CaptureStage::Selecting => {
            ui.request_repaint_after(Duration::from_millis(24));
        }
        CaptureStage::Editing if is_active_monitor => {
            if global_primary_down.is_some() {
                // Keep polling the OS button and cursor while a drag runs, since this window may
                // get no input events while the pointer is over another window.
                ui.request_repaint_after(Duration::from_millis(8));
            } else if !canvas_drag_active {
                ui.request_repaint_after(Duration::from_millis(24));
            }
        }
        CaptureStage::Editing => {}
    }

    // 1. Full-bleed interactive screenshot canvas (attach native OS IME strictly while typing text
    // so IME candidates float cleanly above the caret and never hijack single-key tool hotkeys).
    let has_text_draft_before = app.state.active_capture.as_ref().is_some_and(|s| {
        s.stage == CaptureStage::Editing
            && s.active_monitor_id == monitor_id
            && s.text_draft.is_some()
    });
    let canvas_tag = CAPTURE_CANVAS_TAG_BASE + mon_idx as u32;
    let mut canvas_el = ui
        .custom_area(canvas_tag, Sizing::FILL, Sizing::FILL)
        .opaque()
        .revision(canvas_revision)
        .focusable()
        .aria_label(t!("canvas-aria-label"));
    if has_text_draft_before {
        canvas_el = canvas_el.ime();
    }
    let canvas_resp = canvas_el.response();
    let canvas_rect = canvas_resp.rect();
    let mut img_rect = image_display_rect_with_view(
        canvas_rect,
        img_w,
        img_h,
        is_stitched,
        stitched_zoom,
        stitched_pan,
    );

    // During scrim fade-out, render ONLY the frozen screenshot + fading scrim with zero interaction.
    if is_closing {
        ui.request_repaint_after(Duration::from_millis(8));
        render_selection_overlays(app, ui, monitor_id, canvas_rect, img_rect, img_w, img_h);
        return;
    }

    // 2. Direct on-image text typing & IME composition (only on the locked editing monitor).
    if stage == CaptureStage::Editing && is_active_monitor {
        handle_text_draft_input(app, ui, &canvas_resp, canvas_rect, img_rect, img_w, img_h);
    }

    // Resolve monitor-local pointer coordinates (preferring OS global cursor in Selecting so
    // non-key secondary monitors immediately track hover without requiring a click first).
    let pointer = if stage == CaptureStage::Selecting {
        global_mouse_in_this_monitor
            .map(|(lx, ly)| {
                (
                    (canvas_rect.x + lx).clamp(canvas_rect.x, canvas_rect.x + canvas_rect.w),
                    (canvas_rect.y + ly).clamp(canvas_rect.y, canvas_rect.y + canvas_rect.h),
                )
            })
            .or(ui.input().pointer)
    } else if global_primary_down.is_some() {
        // Mid-drag, follow the OS cursor even over the toolbar window or past the monitor edge,
        // clamped to the canvas, so the drag tracks and finishes where the button is released.
        seepui_platform::current_mouse_location_top_left()
            .map(|(gx, gy)| {
                (
                    (canvas_rect.x + gx as f32 - mon_bounds.x)
                        .clamp(canvas_rect.x, canvas_rect.x + canvas_rect.w),
                    (canvas_rect.y + gy as f32 - mon_bounds.y)
                        .clamp(canvas_rect.y, canvas_rect.y + canvas_rect.h),
                )
            })
            .or(ui.input().pointer)
    } else {
        ui.input().pointer.or_else(|| {
            global_mouse_in_this_monitor.map(|(lx, ly)| {
                (
                    (canvas_rect.x + lx).clamp(canvas_rect.x, canvas_rect.x + canvas_rect.w),
                    (canvas_rect.y + ly).clamp(canvas_rect.y, canvas_rect.y + canvas_rect.h),
                )
            })
        })
    };

    // Pressing `Tab` during `Selecting` cycles through webpage DOM / UI element hierarchy levels
    // (innermost HTML tag -> parent container -> ... -> full window).
    if stage == CaptureStage::Selecting && is_active_monitor && ui.take_key(Key::Tab)
        && let Some(session) = app.state.active_capture.as_mut()
            && let Some(mon) = session.monitor_mut(monitor_id)
                && !mon.ax_chain.is_empty() {
                    let levels = mon.ax_chain.len() + 1;
                    mon.ax_depth = (mon.ax_depth + 1) % levels;
                    if let Some((rect, label)) = mon.ax_chain.get(mon.ax_depth) {
                        mon.hover_candidate = Some(*rect);
                        mon.hover_candidate_label = Some(label.clone());
                    } else if let Some(last_pt) = mon.ax_last_probe {
                        let hit = mon.smart_selector.hit_test(last_pt);
                        mon.hover_candidate = Some(hit.bounds);
                        mon.hover_candidate_label = hit.source_window_id.map(|_| hit.label);
                    }
                }

    // Pressing `F` during `Selecting` locks the entire active monitor immediately.
    let mut entered_editing = false;
    if stage == CaptureStage::Selecting && is_active_monitor {
        let live_mods = seepui_platform::current_modifiers();
        let f_pressed = !live_mods.ctrl
            && !live_mods.cmd
            && !live_mods.alt
            && (ui.input().text.eq_ignore_ascii_case("f")
                || ui.input().shortcuts.iter().any(|sc| {
                    !sc.mods.ctrl
                        && !sc.mods.cmd
                        && !sc.mods.alt
                        && matches!(sc.key, KeyCode::Char('f' | 'F'))
                }));
        if f_pressed
            && let Some(session) = app.state.active_capture.as_mut() {
                session.interaction = CanvasInteraction::Idle;
                session.lock_to_monitor(monitor_id, CoreRect::new(0.0, 0.0, img_w, img_h));
                entered_editing = true;
            }
    }

    // Ensure an auto-snapped window highlight appears immediately on frame 1 in Selecting mode.
    if stage == CaptureStage::Selecting
        && is_active_monitor
        && !entered_editing
        && img_rect.w > 1.0
        && img_rect.h > 1.0
        && let Some(session) = app.state.active_capture.as_mut()
            && let Some(mon) = session.monitor_mut(monitor_id)
                && mon.hover_candidate.is_none() {
                    let probe = if let Some((px, py)) = pointer {
                        let sx = img_rect.w / img_w;
                        let sy = img_rect.h / img_h;
                        Point::new(
                            ((px - img_rect.x) / sx).clamp(0.0, img_w),
                            ((py - img_rect.y) / sy).clamp(0.0, img_h),
                        )
                    } else {
                        Point::new(img_w * 0.5, img_h * 0.5)
                    };
                    let hit = mon.smart_selector.hit_test(probe);
                    mon.hover_candidate = Some(hit.bounds);
                    mon.hover_candidate_label = hit.source_window_id.map(|_| hit.label);
                }

    // Compute OCR results panel bounds upfront so clicks inside the panel never leak into canvas OcrDrag.
    let active_ocr_panel_rect = app.state.active_capture.as_ref().and_then(|s| {
        if s.stage == CaptureStage::Editing
            && s.active_monitor_id == monitor_id
            && s.ocr_mode
            && s.ocr_panel_visible
        {
            Some(compute_ocr_panel_rect(
                s,
                canvas_rect,
                img_rect,
                img_w,
                img_h,
            ))
        } else {
            None
        }
    });
    let pointer_in_ocr_panel = active_ocr_panel_rect
        .zip(pointer)
        .is_some_and(|(r, (px, py))| rect_contains(r, px, py));

    // When the toolbar is embedded inside the capture overlay (Linux non-scroll editing), block
    // canvas pointer interactions while dragging the toolbar or hovering/clicking inside its rect
    // when no canvas drag is already active.
    let pointer_blocked_by_embedded_toolbar = EMBEDDED_TOOLBAR_IN_OVERLAY
        && app.state.active_capture.as_ref().is_some_and(|s| {
            s.stage == CaptureStage::Editing
                && s.active_monitor_id == monitor_id
                && !s.is_scroll_active()
                && !s.toolbar_hidden_for_drag
                && matches!(s.interaction, CanvasInteraction::Idle)
                && (s.toolbar_drag.is_some()
                    || s.toolbar_embedded_rect
                        .zip(pointer)
                        .is_some_and(|((tx, ty, tw, th), (px, py))| {
                            rect_contains(Rect::new(tx - 2.0, ty - 2.0, tw + 4.0, th + 4.0), px, py)
                        }))
        });

    // 2b. Mouse-wheel / trackpad-pinch / keyboard zoom & Shift-wheel pan on stitched scroll captures.
    if stage == CaptureStage::Editing
        && is_active_monitor
        && is_stitched
        && canvas_rect.w > 1.0
        && canvas_rect.h > 1.0
    {
        let canvas_center = (
            canvas_rect.x + canvas_rect.w * 0.5,
            canvas_rect.y + canvas_rect.h * 0.5,
        );
        let zoom_anchor = pointer.unwrap_or(canvas_center);
        let allow_wheel = !pointer_in_ocr_panel && !pointer_blocked_by_embedded_toolbar;
        let scroll_y = if allow_wheel { ui.input().scroll } else { 0.0 };
        let scroll_x = if allow_wheel { ui.input().scroll_x } else { 0.0 };
        let scroll_notches = ui.input().scroll_notches;
        let pinch = if allow_wheel { ui.input().pinch } else { None };

        if let Some(session) = app.state.active_capture.as_mut() {
            let mut view_changed = false;

            if let Some(zoom_cmd) = session.pending_stitched_zoom.take() {
                let (next_z, next_p) = if zoom_cmd <= 0.0 {
                    (1.0, (0.0, 0.0))
                } else {
                    zoom_stitched_at(
                        canvas_rect,
                        img_w,
                        img_h,
                        session.stitched_zoom,
                        session.stitched_pan,
                        zoom_cmd,
                        zoom_anchor,
                    )
                };
                if (next_z - session.stitched_zoom).abs() > 0.0005
                    || (next_p.0 - session.stitched_pan.0).abs() > 0.25
                    || (next_p.1 - session.stitched_pan.1).abs() > 0.25
                {
                    session.stitched_zoom = next_z;
                    session.stitched_pan = next_p;
                    view_changed = true;
                }
            }

            if let Some(pinch) = pinch
                && pinch.factor.is_finite()
                && (pinch.factor - 1.0).abs() > 0.0005
            {
                let (next_z, next_p) = zoom_stitched_at(
                    canvas_rect,
                    img_w,
                    img_h,
                    session.stitched_zoom,
                    session.stitched_pan,
                    pinch.factor,
                    pinch.center,
                );
                if (next_z - session.stitched_zoom).abs() > 0.0005
                    || (next_p.0 - session.stitched_pan.0).abs() > 0.25
                    || (next_p.1 - session.stitched_pan.1).abs() > 0.25
                {
                    session.stitched_zoom = next_z;
                    session.stitched_pan = next_p;
                    view_changed = true;
                }
            }

            if shift_held || scroll_x.abs() > 0.01 {
                if session.stitched_zoom > 1.0001 && (scroll_x.abs() > 0.01 || scroll_y.abs() > 0.01)
                {
                    let next_p = clamp_stitched_pan(
                        canvas_rect,
                        img_w,
                        img_h,
                        session.stitched_zoom,
                        (
                            session.stitched_pan.0 - scroll_x,
                            session.stitched_pan.1 - scroll_y,
                        ),
                    );
                    if (next_p.0 - session.stitched_pan.0).abs() > 0.25
                        || (next_p.1 - session.stitched_pan.1).abs() > 0.25
                    {
                        session.stitched_pan = next_p;
                        view_changed = true;
                    }
                }
            } else if scroll_y.abs() > 0.01 {
                let factor = if scroll_notches {
                    let raw_notches = (-scroll_y / 36.0).clamp(-3.0, 3.0);
                    let step = if raw_notches.abs() < 0.35 {
                        raw_notches.signum()
                    } else {
                        raw_notches
                    };
                    1.18_f32.powf(step)
                } else {
                    (1.0 + (-scroll_y * 0.006)).clamp(0.75, 1.35)
                };
                let (next_z, next_p) = zoom_stitched_at(
                    canvas_rect,
                    img_w,
                    img_h,
                    session.stitched_zoom,
                    session.stitched_pan,
                    factor,
                    zoom_anchor,
                );
                if (next_z - session.stitched_zoom).abs() > 0.0005
                    || (next_p.0 - session.stitched_pan.0).abs() > 0.25
                    || (next_p.1 - session.stitched_pan.1).abs() > 0.25
                {
                    session.stitched_zoom = next_z;
                    session.stitched_pan = next_p;
                    view_changed = true;
                }
            }

            if view_changed {
                session.bump_revision();
                img_rect = image_display_rect_with_view(
                    canvas_rect,
                    img_w,
                    img_h,
                    true,
                    session.stitched_zoom,
                    session.stitched_pan,
                );
            }
        }
    }

    // 3. Canvas pointer interaction (smart selection, drag rect, resize/move handles, secondary editing, drawing tools).
    if !entered_editing && img_rect.w > 1.0 && img_rect.h > 1.0 {
        let can_interact = is_active_monitor || pointer_secondary;
        if can_interact
            && !(pointer_in_ocr_panel && pointer_pressed)
            && !pointer_blocked_by_embedded_toolbar
        {
            let prev_stage = app.state.active_capture.as_ref().map(|s| s.stage);
            let result = handle_canvas_pointer(
                app,
                ui,
                monitor_id,
                canvas_rect,
                img_rect,
                img_w,
                img_h,
                pointer,
                pointer_pressed,
                pointer_down,
                pointer_released,
                pointer_secondary,
                middle_pressed,
                middle_down,
                middle_released,
                shift_held,
            );
            if is_stitched
                && let Some(session) = app.state.active_capture.as_ref()
            {
                img_rect = image_display_rect_with_view(
                    canvas_rect,
                    img_w,
                    img_h,
                    true,
                    session.stitched_zoom,
                    session.stitched_pan,
                );
            }
            let next_stage = app.state.active_capture.as_ref().map(|s| s.stage);
            if prev_stage == Some(CaptureStage::Selecting)
                && next_stage == Some(CaptureStage::Editing)
            {
                entered_editing = true;
            }
            let has_text_draft_after = app.state.active_capture.as_ref().is_some_and(|s| {
                s.stage == CaptureStage::Editing
                    && s.active_monitor_id == monitor_id
                    && s.text_draft.is_some()
            });
            if !has_text_draft_before && has_text_draft_after {
                // Request immediate next-frame repaint so `handle_text_draft_input` locks CPUI focus
                // on a non-pressed frame (bypassing `input.pressed && !focus_claimed` focus clear)
                // and lower macOS overlay level below the native IME candidate window (level 20).
                ui.focus(&canvas_resp);
                ui.request_repaint_after(Duration::from_millis(8));
                app.sync_capture_ime_window_level();
            } else if has_text_draft_before && !has_text_draft_after {
                app.sync_capture_ime_window_level();
            }
            match result {
                CanvasAction::None => {}
                CanvasAction::CancelOverlay => {
                    app.begin_capture_fade_out(true);
                    ui.request_repaint_after(Duration::from_millis(8));
                    render_selection_overlays(
                        app,
                        ui,
                        monitor_id,
                        canvas_rect,
                        img_rect,
                        img_w,
                        img_h,
                    );
                    return;
                }
                CanvasAction::CopyAndClose => {
                    app.copy_active_capture_and_finish(ui);
                    ui.request_repaint_after(Duration::from_millis(8));
                    render_selection_overlays(
                        app,
                        ui,
                        monitor_id,
                        canvas_rect,
                        img_rect,
                        img_w,
                        img_h,
                    );
                    return;
                }
                CanvasAction::SelectionUpdated => {
                    app.maybe_start_silent_ocr();
                }
            }
        }
    }

    if stage == CaptureStage::Editing
        && is_active_monitor
        && let Some(session) = app.state.active_capture.as_mut()
    {
        restore_toolbar_after_drag(session);
    }

    if entered_editing {
        if app.state.config.toolbar.is_disabled() {
            // No toolbar tools enabled: copy the selection straight to the clipboard.
            app.copy_active_capture_and_finish(ui);
            return;
        }
        app.maybe_start_silent_ocr();
        // Wake `App::update` immediately so the separate native floating toolbar window opens right away.
        app.wake_now();
    }

    // 4. Lightweight overlay layers for dimming scrim, auto-snap / selection highlight, dimension badge, and 8 crop handles.
    render_selection_overlays(app, ui, monitor_id, canvas_rect, img_rect, img_w, img_h);

    // 4b. Floating recognized-text preview & 1-click copy panel while OCR mode is active.
    if let Some(panel_rect) = active_ocr_panel_rect {
        render_ocr_panel(app, ui, panel_rect);
    }

    // 4c. On Linux (non-scroll editing), render the capture toolbar directly as an overlay inside
    // this fullscreen capture window so it always anchors cleanly beneath the active selection on
    // both Wayland and X11 without top-level window placement/Z-order glitches.
    if EMBEDDED_TOOLBAR_IN_OVERLAY
        && app.state.active_capture.as_ref().is_some_and(|s| {
            s.stage == CaptureStage::Editing
                && s.active_monitor_id == monitor_id
                && !s.is_closing()
                && !s.is_scroll_active()
        })
    {
        render_embedded_toolbar(
            app,
            ui,
            EmbeddedToolbarContext {
                canvas_rect,
                img_rect,
                img_w,
                img_h,
            },
        );
    }

    // 5. Pixel magnifier loupe + live #RRGGBB HEX color readout during Selecting stage on the active monitor.
    if app
        .state
        .active_capture
        .as_ref()
        .is_some_and(|s| s.stage == CaptureStage::Selecting && s.active_monitor_id == monitor_id)
    {
        render_pixel_magnifier(
            app,
            ui,
            monitor_id,
            canvas_rect,
            img_rect,
            img_w,
            img_h,
            pointer,
        );
    }
}

/// Renders the dimming scrim, highlighted auto-snap/selection border, 8 crop resize handles,
/// and dimension/window pill badge as lightweight `ui.overlay` elements.
///
/// The scrim, border, and resize handles are painted inside a single edge-to-edge `Place::Fill`
/// canvas overlay so they are completely immune to CPUI's `FLOAT_GAP` (4px edge clamping on
/// `Place::At`) which would otherwise create dark overlapping horizontal lines.
fn render_selection_overlays(
    app: &SeePuiApp,
    ui: &mut Ui<'_>,
    monitor_id: u32,
    canvas_rect: Rect,
    img_rect: Rect,
    img_w: f32,
    img_h: f32,
) {
    let Some(session) = app.state.active_capture.as_ref() else {
        return;
    };
    if canvas_rect.w <= 1.0 || canvas_rect.h <= 1.0 || img_rect.w <= 1.0 || img_rect.h <= 1.0 {
        return;
    }

    // Snap outer canvas and inner selection edges strictly to integer logical coordinates.
    let cx0 = canvas_rect.x.floor();
    let cy0 = canvas_rect.y.floor();
    let cx1 = (canvas_rect.x + canvas_rect.w).ceil();
    let cy1 = (canvas_rect.y + canvas_rect.h).ceil();
    let cw = (cx1 - cx0).max(0.0);
    let ch = (cy1 - cy0).max(0.0);

    let (scrim_alpha, scrim_animating) = session.scrim_alpha();
    if scrim_animating {
        ui.request_repaint_after(Duration::from_millis(8));
    }
    let is_closing = session.is_closing();
    let scrim_color = Color::hex(0x000000).alpha(scrim_alpha);
    let Some(sel_img) = session.active_display_rect_for(monitor_id) else {
        ui.overlay(Place::Fill)
            .style(Style::column().w(cw).h(ch))
            .children(|ui| {
                ui.canvas(cw, ch).pointer_events_none().paint(move |p| {
                    p.rounded(Rect::new(0.0, 0.0, cw, ch), 0.0, scrim_color);
                });
            });
        return;
    };

    let scale_x = img_rect.w / img_w;
    let scale_y = img_rect.h / img_h;
    let raw_sel = map_rect(sel_img, img_rect, scale_x, scale_y);

    let x0 = raw_sel.x.round().clamp(cx0, cx1);
    let y0 = raw_sel.y.round().clamp(cy0, cy1);
    let x1 = (raw_sel.x + raw_sel.w).round().clamp(x0, cx1);
    let y1 = (raw_sel.y + raw_sel.h).round().clamp(y0, cy1);
    let sw = (x1 - x0).max(0.0);
    let sh = (y1 - y0).max(0.0);

    // Local coordinates inside the edge-to-edge `Place::Fill` canvas.
    let rx0 = (x0 - cx0).clamp(0.0, cw);
    let ry0 = (y0 - cy0).clamp(0.0, ch);
    let rx1 = (x1 - cx0).clamp(rx0, cw);
    let ry1 = (y1 - cy0).clamp(ry0, ch);
    let local_sel = Rect::new(rx0, ry0, sw, sh);

    // Highlight border: vivid 3px sky-blue auto-snap highlight in Selecting Idle, 2px blue/green otherwise.
    let is_auto_snap = session.stage == CaptureStage::Selecting
        && match &session.interaction {
            CanvasInteraction::Idle => true,
            CanvasInteraction::SelectingDrag {
                start_img,
                current_img,
            } => {
                let d = CoreRect::from_points(*start_img, *current_img);
                d.width < 6.0 && d.height < 6.0
            }
            _ => false,
        };
    let border_color = if session.is_scroll_active() {
        Color::hex(0x22c55e)
    } else if is_auto_snap {
        Color::hex(0x38bdf8)
    } else {
        Color::hex(0x3b82f6)
    };
    let bw = if is_auto_snap { 3.0_f32 } else { 2.0_f32 };
    let show_crop_handles = session.stage == CaptureStage::Editing
        && session.active_monitor_id == monitor_id
        && session.document.active_tool == ToolKind::Select
        && !session.is_scroll_active()
        && !session.ocr_mode;

    let local_raw_sel = Rect::new(raw_sel.x - cx0, raw_sel.y - cy0, raw_sel.w, raw_sel.h);
    let avg_scale = ((scale_x + scale_y) * 0.5).max(0.01);

    let eraser_ring = if !is_closing
        && session.stage == CaptureStage::Editing
        && session.active_monitor_id == monitor_id
        && session.document.active_tool == ToolKind::Eraser
        && !session.is_scroll_active()
        && !session.ocr_mode
    {
        session.eraser_cursor_img.map(|pt_img| {
            let ex = (img_rect.x + pt_img.x * scale_x - cx0).clamp(0.0, cw);
            let ey = (img_rect.y + pt_img.y * scale_y - cy0).clamp(0.0, ch);
            let radius =
                (session.document.style.stroke_width * session.display_scale_factor() * avg_scale * 0.5)
                    .max(3.0);
            (ex, ey, radius)
        })
    } else {
        None
    };

    // Single edge-to-edge `Place::Fill` canvas overlay: zero `FLOAT_GAP` clamping, zero overlap seams!
    ui.overlay(Place::Fill)
        .style(Style::column().w(cw).h(ch))
        .children(|ui| {
            ui.canvas(cw, ch).pointer_events_none().paint(move |p| {
                // 4 strictly disjoint dimming scrim strips outside `(rx0, ry0)..(rx1, ry1)`.
                if ry0 > 0.0 {
                    p.rounded(Rect::new(0.0, 0.0, cw, ry0), 0.0, scrim_color);
                }
                let bot_h = (ch - ry1).max(0.0);
                if bot_h > 0.0 {
                    p.rounded(Rect::new(0.0, ry1, cw, bot_h), 0.0, scrim_color);
                }
                if rx0 > 0.0 && sh > 0.0 {
                    p.rounded(Rect::new(0.0, ry0, rx0, sh), 0.0, scrim_color);
                }
                let right_w = (cw - rx1).max(0.0);
                if right_w > 0.0 && sh > 0.0 {
                    p.rounded(Rect::new(rx1, ry0, right_w, sh), 0.0, scrim_color);
                }

                // 4 crisp selection border edges strictly inside `(rx0, ry0)..(rx1, ry1)` (hidden while fading out).
                if !is_closing && sw >= 1.0 && sh >= 1.0 {
                    let side_h = (sh - bw * 2.0).max(0.0);
                    p.rounded(Rect::new(rx0, ry0, sw, bw), 0.0, border_color);
                    p.rounded(
                        Rect::new(rx0, (ry1 - bw).max(ry0), sw, bw),
                        0.0,
                        border_color,
                    );
                    if side_h > 0.0 {
                        p.rounded(Rect::new(rx0, ry0 + bw, bw, side_h), 0.0, border_color);
                        p.rounded(
                            Rect::new((rx1 - bw).max(rx0), ry0 + bw, bw, side_h),
                            0.0,
                            border_color,
                        );
                    }
                }

                // 8 crop resize handles in Editing stage when Select tool is active (and not scrolling/OCR).
                if !is_closing && show_crop_handles {
                    let half = HANDLE_SIZE * 0.5;
                    let inner = (HANDLE_SIZE - 3.0).max(1.0);
                    let white = Color::hex(0xffffff);
                    let handle_rect = if session.is_stitched_image {
                        local_raw_sel
                    } else {
                        local_sel
                    };
                    for (_, (hx_c, hy_c)) in handle_centers(handle_rect) {
                        if hx_c < -HANDLE_SIZE
                            || hx_c > cw + HANDLE_SIZE
                            || hy_c < -HANDLE_SIZE
                            || hy_c > ch + HANDLE_SIZE
                        {
                            continue;
                        }
                        let hx = (hx_c - half)
                            .round()
                            .clamp(0.0, (cw - HANDLE_SIZE).max(0.0));
                        let hy = (hy_c - half)
                            .round()
                            .clamp(0.0, (ch - HANDLE_SIZE).max(0.0));
                        p.rounded(
                            Rect::new(hx, hy, HANDLE_SIZE, HANDLE_SIZE),
                            2.0,
                            border_color,
                        );
                        p.rounded(Rect::new(hx + 1.5, hy + 1.5, inner, inner), 1.0, white);
                    }
                }

                // Live circular brush cursor preview for the Eraser tool.
                if let Some((ex, ey, r)) = eraser_ring {
                    p.circle((ex, ey), r + 1.0, 1.5, Color::hex(0x0f172a).alpha(0.75));
                    p.circle((ex, ey), r, 1.5, Color::hex(0xffffff).alpha(0.95));
                }
            });
        });

    if is_closing {
        return;
    }

    // Dimension + auto-snapped window label pill badge (e.g. "1280 × 720 · Safari").
    let dims = format!(
        "{} × {}",
        sel_img.width.round().max(0.0) as u32,
        sel_img.height.round().max(0.0) as u32
    );
    let (hover_label, has_smart_levels) = session
        .monitor(monitor_id)
        .map(|m| (m.hover_candidate_label.as_deref(), !m.ax_chain.is_empty()))
        .unwrap_or((None, false));
    let badge_text = if is_auto_snap {
        if let Some(label) = hover_label {
            let trimmed: String = label.chars().take(24).collect();
            let base = if label.chars().count() > 24 {
                format!("{dims} · {trimmed}…")
            } else {
                format!("{dims} · {trimmed}")
            };
            if has_smart_levels {
                format!("{base} · Tab")
            } else {
                base
            }
        } else {
            dims
        }
    } else if session.stage == CaptureStage::Editing
        && session.active_monitor_id == monitor_id
        && session.is_stitched_image
    {
        let zoom_pct = (scale_x * session.display_scale_factor() * 100.0)
            .round()
            .max(1.0) as u32;
        format!("{dims} · {zoom_pct}%")
    } else {
        dims
    };
    let est_badge_w = (badge_text.chars().count() as f32 * 8.0 + 20.0).clamp(78.0, 320.0);
    let badge_h = 24.0;
    let badge_x = x0.clamp(cx0 + 6.0, (cx1 - est_badge_w - 6.0).max(cx0 + 6.0));
    let badge_y = if y0 - badge_h - 6.0 >= cy0 + 4.0 {
        y0 - badge_h - 6.0
    } else {
        y0 + 6.0
    };
    selection_badge(
        ui,
        badge_x.round(),
        badge_y.round(),
        badge_text,
        border_color,
    );

    // Brief on-overlay notice when double-clicking while silent OCR is recognizing or found no text.
    if session.stage == CaptureStage::Editing
        && session.active_monitor_id == monitor_id
        && !session.ocr_mode
        && let Some((msg, at)) = session.silent_ocr_notice.as_ref()
        && at.elapsed() <= Duration::from_millis(2200)
    {
        ui.request_repaint_after(Duration::from_millis(120));
        let est_w = (msg.chars().count() as f32 * 11.0 + 28.0).clamp(110.0, 320.0);
        let notice_x = (x0 + (sw - est_w) * 0.5)
            .clamp(cx0 + 8.0, (cx1 - est_w - 8.0).max(cx0 + 8.0));
        let notice_y = (y0 + 10.0).clamp(cy0 + 8.0, (cy1 - 36.0).max(cy0 + 8.0));
        selection_badge(
            ui,
            notice_x.round(),
            notice_y.round(),
            msg.clone(),
            Color::hex(0xf59e0b),
        );
    }
}

/// Draws the dark selection-size badge (e.g. "1280 × 720 · Safari") with its top-left at `(x, y)`.
fn selection_badge(ui: &mut Ui<'_>, x: f32, y: f32, text: String, border_color: Color) {
    ui.overlay(Place::At(x, y))
        .style(
            Style::row()
                .px(8)
                .py(3)
                .rounded(5)
                .bg(Color::hex(0x0f172a).alpha(0.88))
                .border(1.0, border_color.alpha(0.55)),
        )
        .children(|ui| {
            // Colour and size go on the Text itself: CPUI overlays drop inherited text styles, so
            // set on the overlay they fell back to the theme foreground (near-black in light mode).
            ui.text(text).text_color(Color::hex(0xf8fafc)).text_size(12);
        });
}

/// Computes screen-local bounds for the floating OCR recognized-text & copy panel, placing it
/// beside `selection_rect` (right -> left -> top-right inside canvas) without covering the text.
fn compute_ocr_panel_rect(
    session: &CaptureSession,
    canvas_rect: Rect,
    img_rect: Rect,
    img_w: f32,
    img_h: f32,
) -> Rect {
    let panel_w = 328.0_f32.min((canvas_rect.w - 24.0).max(220.0));
    let panel_h = (canvas_rect.h - 150.0).clamp(180.0, 420.0);
    let margin = 12.0;

    let sel_log = session.selection_rect.map(|sel_img| {
        let sx = img_rect.w / img_w.max(1.0);
        let sy = img_rect.h / img_h.max(1.0);
        map_rect(sel_img, img_rect, sx, sy)
    });

    let (x, y) = if let Some(sel) = sel_log {
        let right_x = sel.x + sel.w + margin;
        let left_x = sel.x - panel_w - margin;
        let px = if right_x + panel_w <= canvas_rect.x + canvas_rect.w - margin {
            right_x
        } else if left_x >= canvas_rect.x + margin {
            left_x
        } else {
            (canvas_rect.x + canvas_rect.w - panel_w - margin).max(canvas_rect.x + margin)
        };
        let py = sel.y.clamp(
            canvas_rect.y + margin,
            (canvas_rect.y + canvas_rect.h - panel_h - margin).max(canvas_rect.y + margin),
        );
        (px, py)
    } else {
        (
            (canvas_rect.x + canvas_rect.w - panel_w - margin).max(canvas_rect.x + margin),
            canvas_rect.y + margin,
        )
    };

    Rect::new(x.round(), y.round(), panel_w.round(), panel_h.round())
}

/// Renders the floating OCR recognized-text preview & 1-click copy card beside the selection.
fn render_ocr_panel(app: &mut SeePuiApp, ui: &mut Ui<'_>, panel_rect: Rect) {
    let (lines, selected_range, error_msg, ocr_loading) = {
        let Some(session) = app.state.active_capture.as_ref() else {
            return;
        };
        let lines: Vec<String> = session
            .ocr_result
            .as_ref()
            .map(|r| r.lines.iter().map(|l| l.text.clone()).collect())
            .unwrap_or_default();
        let sel_range = session.ocr_selection.ordered_range();
        let err = session.ocr_error.clone();
        (lines, sel_range, err, session.ocr_loading)
    };

    if ocr_loading {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    let theme = ui.theme();
    let active_fg = theme.accent_foreground;
    let icon_copy_primary = app.icons.get(LucideIcon::Copy, active_fg);
    let icon_close = app.icons.get(LucideIcon::X, theme.muted_foreground);

    let mut copy_all = false;
    let mut hide_panel = false;
    let mut clicked_line: Option<usize> = None;

    ui.overlay(Place::At(panel_rect.x, panel_rect.y))
        .style(
            Style::column()
                .w(panel_rect.w)
                .h(panel_rect.h)
                .p(10)
                .gap(8)
                .rounded(12)
                .bg(theme.background)
                .border(1.0, theme.border_strong),
        )
        .children(|ui| {
            // Header row: title + line count + Copy All + Hide.
            ui.container(Style::row().w_fill().items_center().gap(6))
                .children(|ui| {
                    ui.container(Style::row().items_center().gap(6))
                        .text_color(theme.foreground)
                        .text_size(13)
                        .children(|ui| {
                            ui.text(t!("ocr-panel-title"));
                        });
                    if !lines.is_empty() {
                        ui.container(Style::row().px(6).py(2).rounded(4).bg(theme.secondary))
                            .text_color(theme.secondary_foreground)
                            .text_size(11)
                            .children(|ui| {
                                ui.text(t!("ocr-lines-count", count = lines.len()));
                            });
                    }
                    ui.spacer();
                    if !lines.is_empty()
                        && ui
                            .button(t!("action-ocr-copy-all"))
                            .icon(&icon_copy_primary)
                            .small()
                            .primary()
                            .clicked()
                        {
                            copy_all = true;
                        }
                    if ui
                        .button(t!("action-close"))
                        .icon(&icon_close)
                        .icon_only()
                        .small()
                        .ghost()
                        .tooltip(t!("action-close"))
                        .clicked()
                    {
                        hide_panel = true;
                    }
                });

            if !lines.is_empty() {
                ui.container(Style::row().w_fill().px(2))
                    .text_color(theme.muted_foreground)
                    .text_size(11)
                    .children(|ui| {
                        ui.text(t!("ocr-panel-hint"));
                    });
            }

            // Scrollable recognized text lines (click any line to select & copy immediately).
            ui.scroll()
                .style(Style::column().w_fill().h_fill().gap(4))
                .children(|ui| {
                    if ocr_loading {
                        ui.container(Style::column().w_fill().p(14).items_center())
                            .text_color(theme.muted_foreground)
                            .text_size(12.5)
                            .children(|ui| {
                                let loading_txt = if let Some(dl) =
                                    app.state.ocr_download.as_ref().filter(|d| d.in_progress)
                                {
                                    let pct = (dl.fraction() * 100.0).round() as u32;
                                    format!("{} {pct}%", t!("ocr-downloading"))
                                } else {
                                    t!("ocr-recognizing").to_string()
                                };
                                ui.text(loading_txt);
                            });
                    } else if let Some(ref err) = error_msg {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(8)
                                .rounded(6)
                                .bg(theme.warning.alpha(0.14))
                                .border(1.0, theme.warning.alpha(0.45)),
                        )
                        .text_color(theme.warning)
                        .text_size(12)
                        .children(|ui| {
                            ui.text(t!("status-ocr-failed", error = err.clone()));
                        });
                    } else if lines.is_empty() {
                        ui.container(Style::column().w_fill().p(12).items_center())
                            .text_color(theme.muted_foreground)
                            .text_size(12)
                            .children(|ui| {
                                ui.text(t!("ocr-empty"));
                            });
                    } else {
                        for (idx, line_text) in lines.iter().enumerate() {
                            let is_sel = selected_range
                                .is_some_and(|(a, b)| idx >= a.line_index && idx <= b.line_index);
                            let bg = if is_sel {
                                theme.accent.alpha(0.14)
                            } else {
                                theme.surface
                            };
                            let border = if is_sel { theme.accent } else { theme.border };
                            let border_w = if is_sel { 1.5 } else { 1.0 };
                            let (_, row_resp) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .px(8)
                                        .py(6)
                                        .rounded(6)
                                        .bg(bg)
                                        .border(border_w, border),
                                )
                                .text_color(theme.foreground)
                                .text_size(12.5)
                                .children_with_response(|ui| {
                                    ui.text(line_text.clone());
                                });
                            if row_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if row_resp.clicked() {
                                clicked_line = Some(idx);
                            }
                        }
                    }
                });
        });

    if copy_all {
        let full = lines.join("\n");
        if !full.is_empty() {
            ui.copy_text(&full);
            app.state.status_message = t!("status-copied-text").to_string();
            if let Some(session) = app.state.active_capture.as_mut() {
                session.ocr_copied_notice = Some((t!("ocr-copied").to_string(), Instant::now()));
            }
        }
    } else if let Some(idx) = clicked_line
        && let Some(line_str) = lines.get(idx) {
            ui.copy_text(line_str);
            app.state.status_message = t!("status-copied-text").to_string();
            if let Some(session) = app.state.active_capture.as_mut() {
                if let Some(ocr) = session.ocr_result.as_ref() {
                    session.ocr_selection.select_line(ocr, idx);
                }
                session.ocr_copied_notice = Some((t!("ocr-copied").to_string(), Instant::now()));
                session.bump_revision();
            }
        }
    if hide_panel {
        app.exit_ocr_mode();
    }
}

/// Renders a live pixel magnifier loupe + uppercase `#RRGGBB` HEX color readout beside the cursor
/// during `CaptureStage::Selecting` (without ever repainting the full-screen screenshot canvas).
#[allow(clippy::too_many_arguments)]
fn render_pixel_magnifier(
    app: &mut SeePuiApp,
    ui: &mut Ui<'_>,
    monitor_id: u32,
    canvas_rect: Rect,
    img_rect: Rect,
    img_w: f32,
    img_h: f32,
    pointer: Option<(f32, f32)>,
) {
    let Some((px, py)) = pointer else {
        return;
    };
    if img_rect.w <= 1.0 || img_rect.h <= 1.0 {
        return;
    }

    let scale_x = img_rect.w / img_w;
    let scale_y = img_rect.h / img_h;
    let ix = (((px - img_rect.x) / scale_x).floor() as i32).clamp(0, (img_w as i32 - 1).max(0));
    let iy = (((py - img_rect.y) / scale_y).floor() as i32).clamp(0, (img_h as i32 - 1).max(0));

    let half_c = MAGNIFIER_COLS / 2;
    let half_r = MAGNIFIER_ROWS / 2;

    // Sample the 15×11 pixel neighborhood once (~165 lookups, <0.02ms) from THIS display's image.
    let (center_rgba, grid, copied_notice) = {
        let Some(session) = app.state.active_capture.as_ref() else {
            return;
        };
        let Some(mon) = session.monitor(monitor_id) else {
            return;
        };
        let img = &mon.image;
        let iw = img.width() as i32;
        let ih = img.height() as i32;
        let center = img
            .get_pixel(ix as u32, iy as u32)
            .unwrap_or(RgbaColor::rgb(0, 0, 0));

        let mut samples = Vec::with_capacity((MAGNIFIER_COLS * MAGNIFIER_ROWS) as usize);
        for row in 0..MAGNIFIER_ROWS {
            let sy = iy + (row - half_r);
            for col in 0..MAGNIFIER_COLS {
                let sx = ix + (col - half_c);
                let color = if sx >= 0 && sx < iw && sy >= 0 && sy < ih {
                    img.get_pixel(sx as u32, sy as u32)
                        .map(to_cpui_color)
                        .unwrap_or(Color::hex(0x0f172a))
                } else if (sx + sy).rem_euclid(2) == 0 {
                    Color::hex(0x1e293b)
                } else {
                    Color::hex(0x334155)
                };
                samples.push(color);
            }
        }
        let notice = session.copied_color_notice.as_ref().and_then(|(hex, at)| {
            if at.elapsed() <= Duration::from_millis(1200) {
                Some(hex.clone())
            } else {
                None
            }
        });
        (center, samples, notice)
    };

    let hex_str = format!(
        "#{:02X}{:02X}{:02X}",
        center_rgba.r, center_rgba.g, center_rgba.b
    );

    // Pressing `C` while selecting copies the hovered pixel's HEX color immediately.
    let live_mods = seepui_platform::current_modifiers();
    let c_pressed = !live_mods.ctrl
        && !live_mods.cmd
        && !live_mods.alt
        && (ui.input().text.eq_ignore_ascii_case("c")
            || ui.input().shortcuts.iter().any(|sc| {
                !sc.mods.ctrl
                    && !sc.mods.cmd
                    && !sc.mods.alt
                    && matches!(sc.key, KeyCode::Char('c' | 'C'))
            }));
    if c_pressed {
        ui.copy_text(&hex_str);
        if let Some(session) = app.state.active_capture.as_mut() {
            session.copied_color_notice = Some((hex_str.clone(), Instant::now()));
        }
    }

    // Place loupe near the cursor, flipping cleanly away from screen edges.
    let offset_x = 18.0;
    let offset_y = 22.0;
    let lx = if px + offset_x + MAGNIFIER_BOX_W <= canvas_rect.x + canvas_rect.w - 8.0 {
        px + offset_x
    } else {
        (px - offset_x - MAGNIFIER_BOX_W).max(canvas_rect.x + 8.0)
    };
    let ly = if py + offset_y + MAGNIFIER_BOX_H <= canvas_rect.y + canvas_rect.h - 8.0 {
        py + offset_y
    } else {
        (py - offset_y - MAGNIFIER_BOX_H).max(canvas_rect.y + 8.0)
    };

    let swatch_color = to_cpui_color(center_rgba);
    let (hex_display, hex_color) = if let Some(copied) = copied_notice {
        (format!("✓ {copied}"), Color::hex(0x4ade80))
    } else {
        (hex_str, Color::hex(0xf8fafc))
    };
    let coord_display = format!("({ix}, {iy}) [C]");

    ui.overlay(Place::At(lx.round(), ly.round()))
        .style(
            Style::column()
                .w(MAGNIFIER_BOX_W)
                .p(5)
                .gap(5)
                .rounded(8)
                .bg(Color::hex(0x0f172a).alpha(0.94))
                .border(1.0, Color::hex(0x38bdf8).alpha(0.6)),
        )
        .children(|ui| {
            // Magnified 15×11 pixel grid with crosshair & highlighted center pixel.
            ui.canvas(MAGNIFIER_CANVAS_W, MAGNIFIER_CANVAS_H)
                .rounded(4)
                .pointer_events_none()
                .paint(move |p| {
                    for row in 0..MAGNIFIER_ROWS {
                        let y = row as f32 * MAGNIFIER_CELL;
                        for col in 0..MAGNIFIER_COLS {
                            let x = col as f32 * MAGNIFIER_CELL;
                            let idx = (row * MAGNIFIER_COLS + col) as usize;
                            p.rounded(
                                Rect::new(x, y, MAGNIFIER_CELL, MAGNIFIER_CELL),
                                0.0,
                                grid[idx],
                            );
                        }
                    }

                    // Translucent sky-blue crosshair along center row and column.
                    let cx0 = half_c as f32 * MAGNIFIER_CELL;
                    let cy0 = half_r as f32 * MAGNIFIER_CELL;
                    let cross = Color::hex(0x38bdf8).alpha(0.32);
                    p.rounded(Rect::new(0.0, cy0, cx0, MAGNIFIER_CELL), 0.0, cross);
                    p.rounded(
                        Rect::new(
                            cx0 + MAGNIFIER_CELL,
                            cy0,
                            MAGNIFIER_CANVAS_W - cx0 - MAGNIFIER_CELL,
                            MAGNIFIER_CELL,
                        ),
                        0.0,
                        cross,
                    );
                    p.rounded(Rect::new(cx0, 0.0, MAGNIFIER_CELL, cy0), 0.0, cross);
                    p.rounded(
                        Rect::new(
                            cx0,
                            cy0 + MAGNIFIER_CELL,
                            MAGNIFIER_CELL,
                            MAGNIFIER_CANVAS_H - cy0 - MAGNIFIER_CELL,
                        ),
                        0.0,
                        cross,
                    );

                    // Crisp double frame around the exact center sampled pixel.
                    let dark = Color::hex(0x000000).alpha(0.85);
                    let light = Color::hex(0xffffff);
                    p.rounded(
                        Rect::new(cx0 - 1.0, cy0 - 1.0, MAGNIFIER_CELL + 2.0, 1.0),
                        0.0,
                        dark,
                    );
                    p.rounded(
                        Rect::new(cx0 - 1.0, cy0 + MAGNIFIER_CELL, MAGNIFIER_CELL + 2.0, 1.0),
                        0.0,
                        dark,
                    );
                    p.rounded(Rect::new(cx0 - 1.0, cy0, 1.0, MAGNIFIER_CELL), 0.0, dark);
                    p.rounded(
                        Rect::new(cx0 + MAGNIFIER_CELL, cy0, 1.0, MAGNIFIER_CELL),
                        0.0,
                        dark,
                    );
                    p.rounded(Rect::new(cx0, cy0, MAGNIFIER_CELL, 1.0), 0.0, light);
                    p.rounded(
                        Rect::new(cx0, cy0 + MAGNIFIER_CELL - 1.0, MAGNIFIER_CELL, 1.0),
                        0.0,
                        light,
                    );
                    p.rounded(Rect::new(cx0, cy0, 1.0, MAGNIFIER_CELL), 0.0, light);
                    p.rounded(
                        Rect::new(cx0 + MAGNIFIER_CELL - 1.0, cy0, 1.0, MAGNIFIER_CELL),
                        0.0,
                        light,
                    );
                });

            // Footer HUD: live color swatch + uppercase #RRGGBB + pixel coordinates.
            ui.container(Style::row().w_fill().items_center().gap(6).px(2))
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w(16)
                            .h(16)
                            .rounded(3)
                            .bg(swatch_color)
                            .border(1.0, Color::hex(0xffffff).alpha(0.7)),
                    )
                    .children(|_| {});
                    ui.container(Style::column().gap(1)).children(|ui| {
                        ui.container(Style::row())
                            .text_color(hex_color)
                            .text_size(11.5)
                            .children(|ui| {
                                ui.text(hex_display);
                            });
                        ui.container(Style::row())
                            .text_color(Color::hex(0x94a3b8))
                            .text_size(10)
                            .children(|ui| {
                                ui.text(coord_display);
                            });
                    });
                });
        });
}

/// Handles keyboard & OS IME input directly on the screenshot canvas while a `TextDraft` is active.
fn handle_text_draft_input(
    app: &mut SeePuiApp,
    ui: &mut Ui<'_>,
    canvas_resp: &cpui::Response,
    canvas_rect: Rect,
    img_rect: Rect,
    img_w: f32,
    img_h: f32,
) {
    let has_draft = app
        .state
        .active_capture
        .as_ref()
        .is_some_and(|s| s.text_draft.is_some());
    if !has_draft {
        return;
    }

    // Keep OS IME focused on the canvas and position the candidate window right beside the caret.
    ui.focus(canvas_resp);
    let scale_x = img_rect.w / img_w;
    let scale_y = img_rect.h / img_h;
    if let Some(draft) = app
        .state
        .active_capture
        .as_ref()
        .and_then(|s| s.text_draft.as_ref())
    {
        let caret = text_draft_caret_rect(draft, img_rect, scale_x, scale_y);
        let rel_caret = Rect::new(
            (caret.x - canvas_rect.x).max(0.0),
            (caret.y - canvas_rect.y).max(0.0),
            caret.w,
            caret.h,
        );
        ui.set_ime_caret(canvas_resp, rel_caret);
    }

    let (committed_text, preedit_text) = if let Some(ime) = ui.ime_on(canvas_resp) {
        (ime.text().to_owned(), ime.preedit().to_owned())
    } else {
        (ui.input().text.clone(), String::new())
    };
    let keys = ui.input().keys.clone();
    let shift = ui.input().shift;

    let Some(session) = app.state.active_capture.as_mut() else {
        return;
    };
    let mut should_commit = false;
    let mut dirty = false;

    if let Some(draft) = session.text_draft.as_mut() {
        if draft.preedit != preedit_text {
            draft.preedit = preedit_text;
            dirty = true;
        }
        if !committed_text.is_empty() {
            let filtered: String = committed_text
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect();
            if !filtered.is_empty() {
                draft.insert_str(&filtered);
                dirty = true;
            }
        }

        // Only process navigation/commit keys when OS IME is not mid-composition.
        if draft.preedit.is_empty() {
            for key in keys {
                match key {
                    Key::Backspace => {
                        if draft.backspace() {
                            dirty = true;
                        }
                    }
                    Key::Delete => {
                        if draft.delete_forward() {
                            dirty = true;
                        }
                    }
                    Key::Left => {
                        if draft.move_left() {
                            dirty = true;
                        }
                    }
                    Key::Right => {
                        if draft.move_right() {
                            dirty = true;
                        }
                    }
                    Key::Home => {
                        if draft.cursor_chars != 0 {
                            draft.cursor_chars = 0;
                            dirty = true;
                        }
                    }
                    Key::End => {
                        let end = draft.content.chars().count();
                        if draft.cursor_chars != end {
                            draft.cursor_chars = end;
                            dirty = true;
                        }
                    }
                    Key::Enter => {
                        if shift {
                            draft.insert_str("\n");
                            dirty = true;
                        } else {
                            should_commit = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if should_commit {
        if let Some(draft) = session.text_draft.take() {
            commit_text_draft(session, draft);
        }
        app.sync_capture_ime_window_level();
    } else if dirty {
        session.bump_revision();
    }
}

enum CanvasAction {
    None,
    CancelOverlay,
    CopyAndClose,
    SelectionUpdated,
}

#[allow(clippy::too_many_arguments)]
fn handle_canvas_pointer(
    app: &mut SeePuiApp,
    ui: &mut Ui<'_>,
    monitor_id: u32,
    canvas_rect: Rect,
    img_rect: Rect,
    img_w: f32,
    img_h: f32,
    pointer: Option<(f32, f32)>,
    pointer_pressed: bool,
    pointer_down: bool,
    pointer_released: bool,
    pointer_secondary: bool,
    middle_pressed: bool,
    middle_down: bool,
    middle_released: bool,
    shift_held: bool,
) -> CanvasAction {
    let silent_ocr_enabled = app.state.config.ocr.silent_ocr && seepui_ocr::OCR_AVAILABLE;
    let Some(session) = app.state.active_capture.as_mut() else {
        return CanvasAction::None;
    };

    let scale_x = img_rect.w / img_w;
    let scale_y = img_rect.h / img_h;
    let avg_scale = ((scale_x + scale_y) * 0.5).max(0.01);
    let raw_to_img = |(px, py): (f32, f32)| -> Point {
        Point::new((px - img_rect.x) / scale_x, (py - img_rect.y) / scale_y)
    };
    let to_img = |(px, py): (f32, f32)| -> Point {
        let p = raw_to_img((px, py));
        Point::new(p.x.clamp(0.0, img_w), p.y.clamp(0.0, img_h))
    };

    // Right click cancels text draft / selection / overlay quickly.
    if pointer_secondary {
        if session.text_draft.take().is_some() {
            session.bump_revision();
            return CanvasAction::None;
        }
        return CanvasAction::CancelOverlay;
    }

    // While scrolling capture is active, freeze canvas selection & drawing edits.
    if session.is_scroll_active() {
        return CanvasAction::None;
    }

    match session.stage {
        CaptureStage::Selecting => {
            if session.active_monitor_id != monitor_id {
                return CanvasAction::None;
            }
            ui.set_cursor(CursorIcon::Crosshair);

            if let Some(ptr) = pointer {
                let pt_img = to_img(ptr);
                let mut finalized_selection: Option<CoreRect> = None;
                let mut reset_interaction = false;

                match &mut session.interaction {
                    CanvasInteraction::Idle => {
                        // NOTE: Do NOT call `session.bump_revision()` while hovering or dragging selection!
                        // Selection scrim, border & magnifier are rendered in lightweight overlays.
                        let mut probe_req: Option<AxProbeRequest> = None;
                        if let Some(mon) = session.monitor_mut(monitor_id) {
                            mon.live_cursor_img = Some(pt_img);
                            let sx_probe = (img_w / mon.monitor_bounds.width.max(1.0)).max(1.0);
                            let cur_win_id =
                                mon.smart_selector.hit_test_window(pt_img).map(|w| w.id);

                            // Only snap synchronously when entering a DIFFERENT top-level window (or on first frame).
                            // While moving inside the SAME window, keep `hover_candidate` rock-steady until the
                            // async probe resolves — completely eliminating frame-to-frame ping-pong flicker!
                            let mut force_probe = false;
                            if mon.hover_candidate.is_none() || cur_win_id != mon.hover_window_id {
                                let hit = mon.smart_selector.hit_test(pt_img);
                                let label = hit.source_window_id.map(|_| hit.label);
                                mon.hover_window_id = cur_win_id;
                                mon.ax_chain.clear();
                                mon.ax_depth = 0;
                                mon.hover_candidate = Some(hit.bounds);
                                mon.hover_candidate_label = label;
                                mon.hover_switched_at = Some(Instant::now());
                                force_probe = true;
                            }

                            let margin = 4.0 * sx_probe;
                            let outside_current = mon.hover_candidate.is_none_or(|r| {
                                pt_img.x < r.x - margin
                                    || pt_img.x > r.right() + margin
                                    || pt_img.y < r.y - margin
                                    || pt_img.y > r.bottom() + margin
                            });
                            let (move_thresh, min_interval) = if outside_current {
                                (10.0 * sx_probe, Duration::from_millis(35))
                            } else {
                                (22.0 * sx_probe, Duration::from_millis(90))
                            };
                            let moved_enough = mon.ax_last_probe.is_none_or(|prev| {
                                (prev.x - pt_img.x).hypot(prev.y - pt_img.y) >= move_thresh
                            });
                            let interval_ok = mon
                                .ax_last_probe_at
                                .is_none_or(|t0| t0.elapsed() >= min_interval);
                            if force_probe || (moved_enough && interval_ok) {
                                mon.ax_last_probe = Some(pt_img);
                                mon.ax_last_probe_at = Some(Instant::now());
                                let mb = mon.monitor_bounds;
                                let sx = img_w / mb.width.max(1.0);
                                let sy = img_h / mb.height.max(1.0);
                                let gx = f64::from(mb.x + pt_img.x / sx);
                                let gy = f64::from(mb.y + pt_img.y / sy);
                                let img_bounds = CoreRect::new(0.0, 0.0, img_w, img_h);
                                let (owner_pid, app_name, win_logical, win_img) =
                                    if let Some(win) = mon.smart_selector.hit_test_window(pt_img) {
                                        let clipped_img = win.bounds.clamp_to(img_bounds);
                                        let wl = CoreRect::new(
                                            mb.x + clipped_img.x / sx,
                                            mb.y + clipped_img.y / sy,
                                            clipped_img.width / sx,
                                            clipped_img.height / sy,
                                        );
                                        (win.owner_pid, win.app_name.clone(), wl, clipped_img)
                                    } else {
                                        (0, String::new(), mb, img_bounds)
                                    };
                                probe_req = Some(AxProbeRequest {
                                    monitor_id,
                                    owner_pid,
                                    app_name,
                                    global_x: gx,
                                    global_y: gy,
                                    window_bounds_logical: win_logical,
                                    window_bounds_img: win_img,
                                    monitor_bounds: mb,
                                    monitor_image: Arc::clone(&mon.image),
                                    scale_x: sx,
                                    scale_y: sy,
                                    img_w,
                                    img_h,
                                });
                            }
                        }
                        if let (Some(probe), Some(req)) = (session.ax_probe.as_ref(), probe_req) {
                            probe.submit(req);
                        }
                        if pointer_pressed {
                            session.interaction = CanvasInteraction::SelectingDrag {
                                start_img: pt_img,
                                current_img: pt_img,
                            };
                        }
                    }
                    CanvasInteraction::SelectingDrag {
                        start_img,
                        current_img,
                    } => {
                        if pointer_down && *current_img != pt_img {
                            *current_img = pt_img;
                        }
                        if pointer_released || !pointer_down {
                            let dragged = CoreRect::from_points(*start_img, *current_img);
                            let hover_fallback = session
                                .monitors
                                .iter()
                                .find(|m| m.monitor_id == monitor_id)
                                .and_then(|m| m.hover_candidate);
                            let chosen = if dragged.width >= 6.0 && dragged.height >= 6.0 {
                                dragged
                            } else {
                                hover_fallback.unwrap_or(CoreRect::new(0.0, 0.0, img_w, img_h))
                            };
                            finalized_selection = Some(chosen);
                            reset_interaction = true;
                        }
                    }
                    _ => {
                        reset_interaction = true;
                    }
                }

                if reset_interaction {
                    session.interaction = CanvasInteraction::Idle;
                }
                if let Some(chosen) = finalized_selection {
                    session.lock_to_monitor(monitor_id, chosen);
                }
            }
        }
        CaptureStage::Editing => {
            if session.active_monitor_id != monitor_id {
                return CanvasAction::None;
            }
            let active_tool = session.document.active_tool;
            let is_freehand_tool = matches!(active_tool, ToolKind::Brush | ToolKind::Highlighter);
            let hit_tol_img = (7.0 / avg_scale).max(4.0);
            // Drawing and annotation editing stay inside the selection: everything outside it is
            // cropped away on Copy / Save / Pin, and annotations there are not shown.
            let selection = session.selection_rect;
            let inside_selection = |p: Point| selection.is_none_or(|sel| sel.contains(p));
            let clamp_to_selection = |p: Point| match selection {
                Some(sel) => Point::new(p.x.max(sel.x).min(sel.right()), p.y.max(sel.y).min(sel.bottom())),
                None => p,
            };

            // Track live eraser cursor preview position inside the selection.
            if active_tool == ToolKind::Eraser && !session.ocr_mode {
                session.eraser_cursor_img = pointer.and_then(|ptr| {
                    let raw_img = raw_to_img(ptr);
                    if inside_selection(raw_img)
                        || matches!(
                            &session.interaction,
                            CanvasInteraction::Drawing(d) if d.tool == ToolKind::Eraser
                        )
                    {
                        Some(clamp_to_selection(to_img(ptr)))
                    } else {
                        None
                    }
                });
            } else {
                session.eraser_cursor_img = None;
            }

            // Update hover cursor when idle.
            if matches!(session.interaction, CanvasInteraction::Idle)
                && let Some((px, py)) = pointer {
                    let raw_img = raw_to_img((px, py));
                    let pt_img = to_img((px, py));
                    let hover_inside = inside_selection(raw_img);
                    if session.ocr_mode {
                        ui.set_cursor(CursorIcon::Text);
                    } else if active_tool != ToolKind::Select && !hover_inside {
                        ui.set_cursor(CursorIcon::Default);
                    } else if active_tool == ToolKind::Eraser {
                        ui.set_cursor(CursorIcon::Crosshair);
                    } else if let Some(handle) = selected_annotation_handle_at(
                        session, img_rect, scale_x, scale_y, px, py,
                    )
                    .filter(|_| hover_inside)
                    {
                        ui.set_cursor(cursor_for_annotation_handle(handle));
                    } else if (hover_inside
                        && !is_freehand_tool
                        && session
                            .document
                            .hit_test_annotation(pt_img, hit_tol_img)
                            .is_some())
                        || (is_freehand_tool
                            && session
                                .selected_annotation
                                .and_then(|id| session.document.annotation(id))
                                .is_some_and(|a| a.hit_test(pt_img, hit_tol_img)))
                    {
                        ui.set_cursor(CursorIcon::Move);
                    } else if active_tool == ToolKind::Select {
                        if let Some(sel_img) = session.selection_rect {
                            let sel_log = map_rect(sel_img, img_rect, scale_x, scale_y);
                            let full_stitched_zoomed = session.is_stitched_image
                                && session.stitched_zoom > 1.0001
                                && sel_img.width >= img_w - 1.0
                                && sel_img.height >= img_h - 1.0;
                            if let Some(handle) = hit_test_handle(sel_log, px, py) {
                                ui.set_cursor(cursor_for_handle(handle));
                            } else if full_stitched_zoomed
                                || (session.is_stitched_image
                                    && session.stitched_zoom > 1.0001
                                    && !rect_contains(sel_log, px, py))
                            {
                                ui.set_cursor(CursorIcon::Grab);
                            } else if rect_contains(sel_log, px, py) {
                                ui.set_cursor(CursorIcon::Move);
                            } else {
                                ui.set_cursor(CursorIcon::Default);
                            }
                        }
                    } else if active_tool == ToolKind::Text {
                        ui.set_cursor(CursorIcon::Text);
                    } else if active_tool == ToolKind::Watermark
                        && session.document.style.watermark_tiled
                    {
                        ui.set_cursor(CursorIcon::Default);
                    } else {
                        ui.set_cursor(CursorIcon::Crosshair);
                    }
                }

            let Some(ptr) = pointer else {
                return CanvasAction::None;
            };
            let pt_img = to_img(ptr);

            // Start a new interaction when pressing anywhere in the capture overlay window
            // (the floating toolbar lives in its own separate native window).
            let crop_handle_hit = if active_tool == ToolKind::Select && !session.ocr_mode {
                session.selection_rect.and_then(|sel_img| {
                    let sel_log = map_rect(sel_img, img_rect, scale_x, scale_y);
                    hit_test_handle(sel_log, ptr.0, ptr.1)
                })
            } else {
                None
            };

            // Middle-button drag pans a zoomed stitched scroll image regardless of active tool.
            if matches!(session.interaction, CanvasInteraction::Idle)
                && middle_pressed
                && session.is_stitched_image
                && session.stitched_zoom > 1.0001
            {
                session.interaction = CanvasInteraction::PanningStitched {
                    start_ptr: ptr,
                    orig_pan: session.stitched_pan,
                    via_middle: true,
                };
                ui.set_cursor(CursorIcon::Grabbing);
                return CanvasAction::None;
            }

            if matches!(session.interaction, CanvasInteraction::Idle) && pointer_pressed {
                session.color_picker_open = false;
                let now = Instant::now();
                let is_double_click = session.last_click.is_some_and(|(prev_t, prev_pt)| {
                    now.duration_since(prev_t) <= DOUBLE_CLICK_MAX_GAP
                        && prev_pt.distance_to(pt_img) * avg_scale <= DOUBLE_CLICK_MAX_DIST
                });
                session.last_click = if is_double_click {
                    None
                } else {
                    Some((now, pt_img))
                };

                // Commit any open on-image text draft before starting another action.
                if let Some(draft) = session.text_draft.take() {
                    commit_text_draft(session, draft);
                }

                if session.ocr_mode {
                    if let Some(ocr) = session.ocr_result.as_ref() {
                        if is_double_click {
                            session.ocr_selection.select_all(ocr);
                        } else {
                            session.ocr_selection.begin_drag(ocr, pt_img);
                            session.interaction = CanvasInteraction::OcrDrag {
                                start_img: pt_img,
                                dragged: false,
                            };
                        }
                        session.bump_revision();
                    }
                    return CanvasAction::None;
                }

                let pressed_inside = inside_selection(raw_to_img(ptr));

                // Eraser bypasses annotation selection/dragging and restores swept pixels from the base image.
                if active_tool == ToolKind::Eraser {
                    if !pressed_inside {
                        return CanvasAction::None;
                    }
                    session.selected_annotation = None;
                    let style = session.document.style;
                    let eraser_w_img =
                        (style.stroke_width * session.display_scale_factor()).max(6.0);
                    session.prepare_live_eraser_canvas();
                    if let Some(baked) = session.mosaic_baked_image.as_mut() {
                        restore_eraser_segment(
                            baked,
                            session.document.base_image(),
                            pt_img,
                            pt_img,
                            eraser_w_img,
                        );
                    }
                    session.interaction = CanvasInteraction::Drawing(DrawingDraft {
                        tool: ToolKind::Eraser,
                        start: pt_img,
                        current: pt_img,
                        points: vec![pt_img],
                        color: style.color,
                        stroke_width: eraser_w_img,
                        mosaic_block_size: style.mosaic_block_size,
                        brush_mosaic: false,
                    });
                    session.bump_revision();
                    return CanvasAction::None;
                }

                // A. Check control handles of the currently selected annotation first (works in any tool!).
                if let Some(sel_id) = session.selected_annotation.filter(|_| pressed_inside)
                    && let Some(ann) = session.document.annotation(sel_id).cloned()
                        && let Some(handle) = hit_test_annotation_handle(
                            &ann, img_rect, scale_x, scale_y, ptr.0, ptr.1,
                        ) {
                            session.interaction = CanvasInteraction::ResizingAnnotation {
                                id: sel_id,
                                handle,
                                start_img: pt_img,
                                before: ann,
                            };
                            return CanvasAction::None;
                        }

                // B. Check hitting an existing annotation for secondary editing (move / restyle / re-type text).
                let hit_ann = if pressed_inside {
                    session.document.hit_test_annotation(pt_img, hit_tol_img)
                } else {
                    None
                };
                let allow_grab_hit = match hit_ann {
                    Some(hit_id) => {
                        !is_freehand_tool || session.selected_annotation == Some(hit_id)
                    }
                    None => false,
                };
                if allow_grab_hit
                    && let Some(hit_id) = hit_ann
                        && let Some(ann) = session.document.annotation(hit_id).cloned() {
                            session.selected_annotation = Some(hit_id);
                            if is_double_click
                                && let AnnotationShape::Text {
                                    origin,
                                    content,
                                    font_size,
                                    ..
                                } = &ann.shape
                                {
                                    let cursor_chars = content.chars().count();
                                    session.text_draft = Some(TextDraft {
                                        editing_id: Some(hit_id),
                                        before: Some(ann.clone()),
                                        origin_img: *origin,
                                        content: content.clone(),
                                        cursor_chars,
                                        preedit: String::new(),
                                        color: ann.color,
                                        font_size: *font_size,
                                    });
                                    session.bump_revision();
                                    return CanvasAction::None;
                                }
                            session.interaction = CanvasInteraction::MovingAnnotation {
                                id: hit_id,
                                start_img: pt_img,
                                before: ann,
                            };
                            session.bump_revision();
                            return CanvasAction::None;
                        }

                // C. Nothing hit on an existing annotation -> clear selection and perform tool/crop action.
                if session.selected_annotation.take().is_some() {
                    session.bump_revision();
                }

                // Drawing tools do nothing outside the selection (crop mode still resizes it from
                // its handles, which straddle the edge).
                if active_tool != ToolKind::Select && !pressed_inside {
                    return CanvasAction::None;
                }

                if active_tool == ToolKind::Select {
                    if let Some(sel_img) = session.selection_rect {
                        let full_stitched_zoomed = session.is_stitched_image
                            && session.stitched_zoom > 1.0001
                            && sel_img.width >= img_w - 1.0
                            && sel_img.height >= img_h - 1.0;
                        if let Some(handle) = crop_handle_hit {
                            session.interaction = CanvasInteraction::ResizingSelection {
                                handle,
                                start_img: pt_img,
                                orig_rect: sel_img,
                            };
                        } else if !rect_contains(img_rect, ptr.0, ptr.1)
                            && session.is_stitched_image
                        {
                            if is_double_click && session.stitched_zoom > 1.0001 {
                                session.stitched_zoom = 1.0;
                                session.stitched_pan = (0.0, 0.0);
                                session.bump_revision();
                            } else if session.stitched_zoom > 1.0001 {
                                session.interaction = CanvasInteraction::PanningStitched {
                                    start_ptr: ptr,
                                    orig_pan: session.stitched_pan,
                                    via_middle: false,
                                };
                                ui.set_cursor(CursorIcon::Grabbing);
                            }
                        } else if sel_img.contains(pt_img) {
                            if is_double_click {
                                if session.ocr_result_rect == session.selection_rect
                                    && let Some(ocr) = session.ocr_result.as_ref()
                                        && let Some(line_idx) =
                                            OcrSelection::hit_test_line(ocr, pt_img)
                                        {
                                            session.ocr_mode = true;
                                            session.ocr_loading = false;
                                            session.ocr_panel_visible = false;
                                            session.silent_ocr_notice = None;
                                            session.selected_annotation = None;
                                            session.ocr_selection.select_line(ocr, line_idx);
                                            session.bump_revision();
                                            return CanvasAction::None;
                                        }
                                if silent_ocr_enabled {
                                    if session.ocr_silent_pending
                                        && session.ocr_pending_rect == session.selection_rect
                                    {
                                        session.silent_ocr_notice = Some((
                                            t!("ocr-silent-recognizing").to_string(),
                                            Instant::now(),
                                        ));
                                        return CanvasAction::None;
                                    }
                                    if session.ocr_result_rect == session.selection_rect
                                        && session
                                            .ocr_result
                                            .as_ref()
                                            .is_none_or(|r| r.lines.is_empty())
                                    {
                                        session.silent_ocr_notice = Some((
                                            t!("ocr-silent-no-text").to_string(),
                                            Instant::now(),
                                        ));
                                        return CanvasAction::None;
                                    }
                                }
                                return CanvasAction::CopyAndClose;
                            }
                            if full_stitched_zoomed {
                                session.interaction = CanvasInteraction::PanningStitched {
                                    start_ptr: ptr,
                                    orig_pan: session.stitched_pan,
                                    via_middle: false,
                                };
                                ui.set_cursor(CursorIcon::Grabbing);
                            } else {
                                session.interaction = CanvasInteraction::MovingSelection {
                                    start_img: pt_img,
                                    orig_rect: sel_img,
                                };
                            }
                        }
                    }
                } else if active_tool == ToolKind::Text {
                    let style = session.document.style;
                    let display_scale = session.display_scale_factor();
                    session.text_draft = Some(TextDraft {
                        editing_id: None,
                        before: None,
                        origin_img: pt_img,
                        content: String::new(),
                        cursor_chars: 0,
                        preedit: String::new(),
                        color: style.color,
                        font_size: style.font_size * display_scale,
                    });
                    session.bump_revision();
                } else if active_tool == ToolKind::Watermark
                    && session.document.style.watermark_tiled
                {
                    ensure_tiled_watermark(session);
                } else {
                    let style = session.document.style;
                    let brush_mosaic = active_tool == ToolKind::Brush && style.brush_mosaic;
                    if brush_mosaic {
                        apply_mosaic_brush_segment(
                            session
                                .mosaic_baked_image
                                .get_or_insert_with(|| session.document.base_image().clone_sdr()),
                            session.document.base_image(),
                            pt_img,
                            pt_img,
                            style.stroke_width,
                            style.mosaic_block_size,
                            MosaicMode::Pixelate,
                        );
                    }
                    session.interaction = CanvasInteraction::Drawing(DrawingDraft {
                        tool: active_tool,
                        start: pt_img,
                        current: pt_img,
                        points: vec![pt_img],
                        color: style.color,
                        stroke_width: style.stroke_width,
                        mosaic_block_size: style.mosaic_block_size,
                        brush_mosaic,
                    });
                    session.bump_revision();
                }
                return CanvasAction::None;
            }

            // Continue or finish active canvas interaction.
            let mut commit_draft: Option<DrawingDraft> = None;
            let mut commit_ann_edit: Option<(AnnotationId, Annotation)> = None;
            let mut live_mosaic_seg: Option<(Point, Point, f32, u32)> = None;
            let mut live_eraser_seg: Option<(Point, Point, f32)> = None;
            let mut selection_changed = false;
            let mut selection_moved_live = false;
            // Selection rect when the move / resize started, for its single undo entry.
            let mut selection_drag_origin: Option<CoreRect> = None;
            let mut finish_interaction = false;
            let mut dirty_canvas = false;

            match &mut session.interaction {
                CanvasInteraction::Idle => {}
                CanvasInteraction::OcrDrag { start_img, dragged } => {
                    ui.set_cursor(CursorIcon::Text);
                    if pointer_down {
                        if start_img.distance_to(pt_img) * avg_scale >= 4.0 {
                            *dragged = true;
                        }
                        if *dragged
                            && let Some(ocr) = session.ocr_result.as_ref() {
                                session.ocr_selection.update_drag(ocr, pt_img);
                                dirty_canvas = true;
                            }
                    }
                    if pointer_released || !pointer_down {
                        if !*dragged
                            && let Some(ocr) = session.ocr_result.as_ref() {
                                if let Some(line_idx) = OcrSelection::hit_test_line(ocr, pt_img) {
                                    session.ocr_selection.select_line(ocr, line_idx);
                                } else {
                                    session.ocr_selection.clear();
                                }
                                dirty_canvas = true;
                            }
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::MovingSelection {
                    start_img,
                    orig_rect,
                } => {
                    ui.set_cursor(CursorIcon::Move);
                    if pointer_down {
                        let dx = pt_img.x - start_img.x;
                        let dy = pt_img.y - start_img.y;
                        let new_x =
                            (orig_rect.x + dx).clamp(0.0, (img_w - orig_rect.width).max(0.0));
                        let new_y =
                            (orig_rect.y + dy).clamp(0.0, (img_h - orig_rect.height).max(0.0));
                        let moved = CoreRect::new(new_x, new_y, orig_rect.width, orig_rect.height);
                        if session.selection_rect != Some(moved) {
                            session.selection_rect = Some(moved);
                            selection_moved_live = true;
                        }
                    }
                    if pointer_released || !pointer_down {
                        selection_changed = session.selection_rect != Some(*orig_rect);
                        selection_drag_origin = Some(*orig_rect);
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::ResizingSelection {
                    handle,
                    start_img,
                    orig_rect,
                } => {
                    ui.set_cursor(cursor_for_handle(*handle));
                    if pointer_down {
                        let resized = apply_resize(
                            *orig_rect,
                            *handle,
                            pt_img.x - start_img.x,
                            pt_img.y - start_img.y,
                            img_w,
                            img_h,
                        );
                        if session.selection_rect != Some(resized) {
                            session.selection_rect = Some(resized);
                            selection_moved_live = true;
                        }
                    }
                    if pointer_released || !pointer_down {
                        selection_changed = session.selection_rect != Some(*orig_rect);
                        selection_drag_origin = Some(*orig_rect);
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::MovingAnnotation {
                    id,
                    start_img,
                    before,
                } => {
                    ui.set_cursor(CursorIcon::Move);
                    if pointer_down {
                        let dx = pt_img.x - start_img.x;
                        let dy = pt_img.y - start_img.y;
                        let mut moved = before.clone();
                        moved.translate(dx, dy);
                        if let Some(slot) = session.document.annotation_mut(*id)
                            && *slot != moved {
                                *slot = moved;
                                dirty_canvas = true;
                            }
                    }
                    if pointer_released || !pointer_down {
                        commit_ann_edit = Some((*id, before.clone()));
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::ResizingAnnotation {
                    id,
                    handle,
                    start_img,
                    before,
                } => {
                    ui.set_cursor(cursor_for_annotation_handle(*handle));
                    if pointer_down {
                        let mut updated = before.clone();
                        match *handle {
                            AnnotationHandle::LineStart => {
                                let anchor =
                                    before.endpoint_handles().map(|(_, e)| e).unwrap_or(pt_img);
                                let snapped =
                                    snap_point(before.tool_kind(), anchor, pt_img, shift_held);
                                updated.set_endpoint(false, snapped);
                            }
                            AnnotationHandle::LineEnd => {
                                let anchor =
                                    before.endpoint_handles().map(|(s, _)| s).unwrap_or(pt_img);
                                let snapped =
                                    snap_point(before.tool_kind(), anchor, pt_img, shift_held);
                                updated.set_endpoint(true, snapped);
                            }
                            AnnotationHandle::BoxCorner(corner) => {
                                if let Some(orig_bounds) = before.box_bounds() {
                                    let resized = apply_resize(
                                        orig_bounds,
                                        corner,
                                        pt_img.x - start_img.x,
                                        pt_img.y - start_img.y,
                                        img_w,
                                        img_h,
                                    );
                                    updated.set_box_bounds(resized);
                                }
                            }
                        }
                        if let Some(slot) = session.document.annotation_mut(*id)
                            && *slot != updated {
                                *slot = updated;
                                dirty_canvas = true;
                            }
                    }
                    if pointer_released || !pointer_down {
                        commit_ann_edit = Some((*id, before.clone()));
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::Drawing(draft) => {
                    ui.set_cursor(CursorIcon::Crosshair);
                    if pointer_down {
                        // Strokes and shapes dragged past the selection stop at its edge.
                        let snapped = clamp_to_selection(snap_point(
                            draft.tool,
                            draft.start,
                            clamp_to_selection(pt_img),
                            shift_held,
                        ));
                        if matches!(
                            draft.tool,
                            ToolKind::Brush | ToolKind::Highlighter | ToolKind::Eraser
                        ) {
                            if draft
                                .points
                                .last()
                                .is_none_or(|last| last.distance_to(snapped) >= 2.0)
                            {
                                let prev_pt = draft.points.last().copied().unwrap_or(snapped);
                                draft.points.push(snapped);
                                draft.current = snapped;
                                if draft.tool == ToolKind::Brush && draft.brush_mosaic {
                                    live_mosaic_seg = Some((
                                        prev_pt,
                                        snapped,
                                        draft.stroke_width,
                                        draft.mosaic_block_size,
                                    ));
                                } else if draft.tool == ToolKind::Eraser {
                                    live_eraser_seg = Some((prev_pt, snapped, draft.stroke_width));
                                }
                                dirty_canvas = true;
                            }
                        } else if draft.current != snapped {
                            draft.current = snapped;
                            dirty_canvas = true;
                        }
                    }
                    if pointer_released || !pointer_down {
                        commit_draft = Some(draft.clone());
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::PanningStitched {
                    start_ptr,
                    orig_pan,
                    via_middle,
                } => {
                    ui.set_cursor(CursorIcon::Grabbing);
                    let still_down = if *via_middle {
                        middle_down && !middle_released
                    } else {
                        pointer_down && !pointer_released
                    };
                    if still_down {
                        let raw_pan = (
                            orig_pan.0 + (ptr.0 - start_ptr.0),
                            orig_pan.1 + (ptr.1 - start_ptr.1),
                        );
                        let clamped = clamp_stitched_pan(
                            canvas_rect,
                            img_w,
                            img_h,
                            session.stitched_zoom,
                            raw_pan,
                        );
                        if (clamped.0 - session.stitched_pan.0).abs() > 0.25
                            || (clamped.1 - session.stitched_pan.1).abs() > 0.25
                        {
                            session.stitched_pan = clamped;
                            dirty_canvas = true;
                        }
                    } else {
                        finish_interaction = true;
                    }
                }
                CanvasInteraction::SelectingDrag { .. } => {
                    finish_interaction = true;
                }
            }

            if let Some((a, b, stroke_w, block_size)) = live_mosaic_seg {
                apply_mosaic_brush_segment(
                    session
                        .mosaic_baked_image
                        .get_or_insert_with(|| session.document.base_image().clone_sdr()),
                    session.document.base_image(),
                    a,
                    b,
                    stroke_w,
                    block_size,
                    MosaicMode::Pixelate,
                );
            }
            if let Some((a, b, eraser_w)) = live_eraser_seg
                && let Some(baked) = session.mosaic_baked_image.as_mut()
            {
                restore_eraser_segment(baked, session.document.base_image(), a, b, eraser_w);
            }
            if finish_interaction {
                session.interaction = CanvasInteraction::Idle;
            }
            if selection_moved_live {
                // The canvas clips annotations to the selection, so it must repaint as it moves.
                if !session.document.annotations().is_empty()
                    || session.mosaic_baked_image.is_some()
                {
                    session.bump_revision();
                }
                // Hide the toolbar for the rest of the drag rather than moving it along: placed
                // beside the dragged edge it sits in the pointer's path. It comes back on release
                // (`restore_toolbar_after_drag`). Hiding on the first movement keeps a plain
                // click on the selection from flashing it.
                if !session.toolbar_hidden_for_drag && !session.is_scroll_active() {
                    if EMBEDDED_TOOLBAR_IN_OVERLAY {
                        session.toolbar_hidden_for_drag = true;
                        session.toolbar_embedded_rect = None;
                    } else if session.toolbar_promoted
                        && seepui_platform::hide_window_by_title(CAPTURE_TOOLBAR_TITLE)
                    {
                        session.toolbar_hidden_for_drag = true;
                    }
                }
            }
            if selection_changed {
                if let (Some(before), Some(after)) = (selection_drag_origin, session.selection_rect)
                {
                    session.document.record_selection_change(before, after);
                }
                after_selection_change(session);
            }
            if let Some(draft) = commit_draft {
                commit_drawing_draft(session, draft);
            } else if let Some((id, before)) = commit_ann_edit {
                if let Some(after) = session.document.annotation(id).cloned() {
                    let is_baked =
                        after.is_mosaic_effect() || session.document.has_eraser_annotations();
                    let changed = session.document.commit_annotation_update(before, after);
                    if is_baked && changed {
                        session.refresh_mosaic_layer();
                    } else {
                        session.bump_revision();
                    }
                }
            } else if dirty_canvas {
                session.bump_revision();
            }
            if selection_changed {
                return CanvasAction::SelectionUpdated;
            }
        }
    }

    CanvasAction::None
}

fn commit_drawing_draft(session: &mut CaptureSession, draft: DrawingDraft) {
    let is_baked = matches!(
        draft.tool,
        ToolKind::Mosaic | ToolKind::Highlighter | ToolKind::Watermark | ToolKind::Eraser
    ) || (draft.tool == ToolKind::Brush && draft.brush_mosaic);

    let shape = match draft.tool {
        ToolKind::Line => {
            if draft.start.distance_to(draft.current) < 2.0 {
                session.bump_revision();
                return;
            }
            AnnotationShape::Line {
                start: draft.start,
                end: draft.current,
            }
        }
        ToolKind::Arrow => {
            if draft.start.distance_to(draft.current) < 2.0 {
                session.bump_revision();
                return;
            }
            AnnotationShape::Arrow {
                start: draft.start,
                end: draft.current,
                head_length: arrow_head_length_for_stroke(draft.stroke_width),
            }
        }
        ToolKind::Rectangle => {
            let bounds = CoreRect::from_points(draft.start, draft.current);
            if bounds.width < 2.0 || bounds.height < 2.0 {
                session.bump_revision();
                return;
            }
            AnnotationShape::Rectangle {
                bounds,
                corner_radius: 0.0,
                filled: false,
            }
        }
        ToolKind::Ellipse => {
            let bounds = CoreRect::from_points(draft.start, draft.current);
            if bounds.width < 2.0 || bounds.height < 2.0 {
                session.bump_revision();
                return;
            }
            AnnotationShape::Ellipse {
                bounds,
                filled: false,
            }
        }
        ToolKind::Brush => {
            if draft.points.is_empty() {
                session.bump_revision();
                return;
            }
            if draft.brush_mosaic {
                AnnotationShape::MosaicBrush {
                    points: draft.points,
                    block_size: draft.mosaic_block_size,
                    mode: MosaicMode::Pixelate,
                }
            } else {
                AnnotationShape::Brush {
                    points: draft.points,
                }
            }
        }
        ToolKind::Highlighter => {
            if draft.points.is_empty() {
                session.bump_revision();
                return;
            }
            AnnotationShape::Highlighter {
                points: draft.points,
            }
        }
        ToolKind::Mosaic => {
            let bounds = CoreRect::from_points(draft.start, draft.current);
            if bounds.width < 2.0 || bounds.height < 2.0 {
                session.bump_revision();
                return;
            }
            AnnotationShape::Mosaic {
                bounds,
                block_size: draft.mosaic_block_size,
                mode: MosaicMode::Pixelate,
            }
        }
        ToolKind::Watermark => {
            let style = session.document.style;
            let display_scale = session.display_scale_factor();
            let raw = CoreRect::from_points(draft.start, draft.current);
            let bounds = if raw.width >= 24.0 && raw.height >= 16.0 {
                raw
            } else {
                let w = 240.0 * display_scale;
                let h = 84.0 * display_scale;
                CoreRect::new(draft.start.x - w * 0.5, draft.start.y - h * 0.5, w, h)
            };
            let label = if session.watermark_text.trim().is_empty() {
                "SeePUI".to_owned()
            } else {
                session.watermark_text.clone()
            };
            AnnotationShape::Watermark {
                bounds,
                text: label,
                font_size: style.font_size * display_scale,
                opacity: style.watermark_opacity,
                angle_deg: style.watermark_angle_deg,
                tiled: false,
            }
        }
        ToolKind::Eraser => {
            if draft.points.is_empty() {
                session.refresh_mosaic_layer();
                return;
            }
            AnnotationShape::Eraser {
                points: draft.points,
            }
        }
        ToolKind::Select | ToolKind::Text => return,
    };

    let id = if draft.tool == ToolKind::Eraser {
        session
            .document
            .add_annotation_with_stroke_width(shape, draft.stroke_width)
    } else {
        session.document.add_annotation(shape)
    };
    if draft.tool == ToolKind::Eraser {
        session.selected_annotation = None;
    } else {
        session.selected_annotation = Some(id);
    }
    if is_baked {
        session.refresh_mosaic_layer();
    } else {
        session.bump_revision();
    }
}

pub(crate) fn commit_text_draft(session: &mut CaptureSession, draft: TextDraft) {
    let trimmed = draft.content.trim().to_owned();
    if let Some(edit_id) = draft.editing_id {
        if trimmed.is_empty() {
            session.document.remove_annotation(edit_id);
            if session.selected_annotation == Some(edit_id) {
                session.selected_annotation = None;
            }
        } else if let Some(before) = draft.before {
            let mut after = before.clone();
            after.color = draft.color;
            after.shape = AnnotationShape::Text {
                origin: draft.origin_img,
                content: trimmed,
                font_size: draft.font_size,
                background: None,
            };
            session.document.commit_annotation_update(before, after);
            session.selected_annotation = Some(edit_id);
        }
        session.bump_revision();
        return;
    }

    if trimmed.is_empty() {
        session.bump_revision();
        return;
    }

    let id = session.document.add_annotation(AnnotationShape::Text {
        origin: draft.origin_img,
        content: trimmed,
        font_size: draft.font_size,
        background: None,
    });
    if let Some(ann) = session.document.annotation_mut(id) {
        ann.color = draft.color;
    }
    session.selected_annotation = Some(id);
    session.bump_revision();
}

fn has_mosaic_annotation(session: &CaptureSession) -> bool {
    session
        .document
        .annotations()
        .iter()
        .any(Annotation::is_mosaic_effect)
}

fn rect_contains(r: Rect, x: f32, y: f32) -> bool {
    r.w > 0.0 && r.h > 0.0 && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

fn hit_test_handle(sel: Rect, px: f32, py: f32) -> Option<ResizeHandle> {
    let hit_r = HANDLE_SIZE + 6.0;
    for (handle, (cx, cy)) in handle_centers(sel) {
        if (px - cx).abs() <= hit_r * 0.5 && (py - cy).abs() <= hit_r * 0.5 {
            return Some(handle);
        }
    }
    None
}

fn hit_test_annotation_handle(
    ann: &Annotation,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    px: f32,
    py: f32,
) -> Option<AnnotationHandle> {
    let hit_r = ANNOTATION_HANDLE_SIZE + 8.0;
    for (handle, (cx, cy)) in annotation_handle_centers(ann, img_rect, scale_x, scale_y) {
        if (px - cx).abs() <= hit_r * 0.5 && (py - cy).abs() <= hit_r * 0.5 {
            return Some(handle);
        }
    }
    None
}

fn selected_annotation_handle_at(
    session: &CaptureSession,
    img_rect: Rect,
    scale_x: f32,
    scale_y: f32,
    px: f32,
    py: f32,
) -> Option<AnnotationHandle> {
    let sel_id = session.selected_annotation?;
    let ann = session.document.annotation(sel_id)?;
    hit_test_annotation_handle(ann, img_rect, scale_x, scale_y, px, py)
}

fn cursor_for_handle(handle: ResizeHandle) -> CursorIcon {
    match handle {
        ResizeHandle::TopLeft | ResizeHandle::BottomRight => CursorIcon::ResizeNwse,
        ResizeHandle::TopRight | ResizeHandle::BottomLeft => CursorIcon::ResizeNesw,
        ResizeHandle::Top | ResizeHandle::Bottom => CursorIcon::ResizeVertical,
        ResizeHandle::Left | ResizeHandle::Right => CursorIcon::ResizeHorizontal,
    }
}

fn cursor_for_annotation_handle(handle: AnnotationHandle) -> CursorIcon {
    match handle {
        AnnotationHandle::LineStart | AnnotationHandle::LineEnd => CursorIcon::Grab,
        AnnotationHandle::BoxCorner(corner) => cursor_for_handle(corner),
    }
}

fn apply_resize(
    orig: CoreRect,
    handle: ResizeHandle,
    dx: f32,
    dy: f32,
    max_w: f32,
    max_h: f32,
) -> CoreRect {
    let mut left = orig.x;
    let mut top = orig.y;
    let mut right = orig.right();
    let mut bottom = orig.bottom();

    match handle {
        ResizeHandle::TopLeft => {
            left += dx;
            top += dy;
        }
        ResizeHandle::Top => {
            top += dy;
        }
        ResizeHandle::TopRight => {
            right += dx;
            top += dy;
        }
        ResizeHandle::Right => {
            right += dx;
        }
        ResizeHandle::BottomRight => {
            right += dx;
            bottom += dy;
        }
        ResizeHandle::Bottom => {
            bottom += dy;
        }
        ResizeHandle::BottomLeft => {
            left += dx;
            bottom += dy;
        }
        ResizeHandle::Left => {
            left += dx;
        }
    }

    let x0 = left.min(right).clamp(0.0, max_w);
    let x1 = left.max(right).clamp(0.0, max_w);
    let y0 = top.min(bottom).clamp(0.0, max_h);
    let y1 = top.max(bottom).clamp(0.0, max_h);
    CoreRect::new(x0, y0, (x1 - x0).max(8.0), (y1 - y0).max(8.0))
}

fn snap_point(tool: ToolKind, start: Point, current: Point, shift: bool) -> Point {
    if !shift {
        return current;
    }
    let dx = current.x - start.x;
    let dy = current.y - start.y;
    match tool {
        ToolKind::Line | ToolKind::Arrow => {
            let angle = dy.atan2(dx);
            let snapped_angle =
                (angle / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
            let len = dx.hypot(dy);
            Point::new(
                start.x + len * snapped_angle.cos(),
                start.y + len * snapped_angle.sin(),
            )
        }
        ToolKind::Rectangle | ToolKind::Ellipse => {
            let side = dx.abs().max(dy.abs());
            Point::new(start.x + side * dx.signum(), start.y + side * dy.signum())
        }
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use cpui::{App, Color, Context, Offscreen, Rect, Theme, Ui};

    use crate::state::AutoScrollDirection;

    use super::paint::{
        clamp_stitched_pan, image_display_rect_with_view, stitched_max_zoom, zoom_stitched_at,
    };
    use super::selection_badge;

    struct BadgeApp;

    impl App for BadgeApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            selection_badge(
                ui,
                4.0,
                4.0,
                "1280 × 720".to_string(),
                Color::hex(0x0f172a),
            );
        }
    }

    /// The badge text must stay light on its dark background even when the system theme is light
    /// (it used to fall back to the light theme's near-black foreground).
    #[test]
    fn selection_badge_text_is_light_in_light_theme() {
        let mut target = Offscreen::new_transparent(160.0, 40.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::light());
        ctx.frame(&mut target, &mut BadgeApp);
        let snap = target.snapshot();
        // The darkest colour channel of the whitest pixel: high only for near-white text, and
        // independent of the snapshot's channel order.
        let whitest = snap
            .pixels
            .iter()
            .map(|px| {
                let (a, b, c) = (px & 0xff, (px >> 8) & 0xff, (px >> 16) & 0xff);
                a.min(b).min(c)
            })
            .max()
            .unwrap_or(0);
        assert!(
            whitest > 200,
            "expected near-white badge text, whitest pixel's darkest channel was {whitest}"
        );
    }

    #[test]
    fn auto_scroll_direction_toggles_and_roundtrips_atomic() {
        assert_eq!(
            AutoScrollDirection::Off.toggled(AutoScrollDirection::Up),
            AutoScrollDirection::Up
        );
        assert_eq!(
            AutoScrollDirection::Up.toggled(AutoScrollDirection::Up),
            AutoScrollDirection::Off
        );
        assert_eq!(
            AutoScrollDirection::Up.toggled(AutoScrollDirection::Down),
            AutoScrollDirection::Down
        );
        assert_eq!(
            AutoScrollDirection::Down.toggled(AutoScrollDirection::Up),
            AutoScrollDirection::Up
        );
        for dir in [
            AutoScrollDirection::Off,
            AutoScrollDirection::Down,
            AutoScrollDirection::Up,
        ] {
            assert_eq!(AutoScrollDirection::from_atomic(dir.to_atomic()), dir);
        }
    }

    #[test]
    fn stitched_zoom_anchors_cursor_and_resets_cleanly_at_fit() {
        let canvas = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let img_w = 800.0;
        let img_h = 8000.0;

        // Tall stitched screenshots must be able to zoom well past 100% pixel scale.
        let max_z = stitched_max_zoom(canvas, img_w, img_h);
        assert!(max_z >= 25.0, "expected high max zoom for 8000px image, got {max_z}");

        let fit_rect = image_display_rect_with_view(canvas, img_w, img_h, true, 1.0, (0.0, 0.0));
        // Anchor at a point 70% down the image.
        let anchor = (fit_rect.x + fit_rect.w * 0.5, fit_rect.y + fit_rect.h * 0.7);
        let before_v = (anchor.1 - fit_rect.y) / fit_rect.h;

        let (z1, pan1) = zoom_stitched_at(canvas, img_w, img_h, 1.0, (0.0, 0.0), 4.0, anchor);
        assert!((z1 - 4.0).abs() < 1e-3);
        let zoomed_rect = image_display_rect_with_view(canvas, img_w, img_h, true, z1, pan1);
        let after_v = (anchor.1 - zoomed_rect.y) / zoomed_rect.h;
        assert!(
            (after_v - before_v).abs() < 0.002,
            "vertical anchor drifted: before={before_v}, after={after_v}"
        );
        // Narrow width stays centered horizontally until wider than canvas.
        assert_eq!(pan1.0, 0.0);

        // Pan clamping keeps the image inside comfortable bounds.
        let extreme = clamp_stitched_pan(canvas, img_w, img_h, z1, (99999.0, 99999.0));
        let top_rect = image_display_rect_with_view(canvas, img_w, img_h, true, z1, extreme);
        assert!(top_rect.y <= 29.0);

        // Zooming back to fit resets pan to (0, 0).
        let (z_reset, pan_reset) =
            zoom_stitched_at(canvas, img_w, img_h, z1, pan1, 0.1, anchor);
        assert_eq!(z_reset, 1.0);
        assert_eq!(pan_reset, (0.0, 0.0));
    }
}