use cpui::{Key, Style, Ui, t};
use seepui_codeimage::Language;

use crate::app::SeePuiApp;

/// Language picker dialog shown when clipboard code language auto-detection fails.
///
/// Uses a macOS-style title bar (traffic lights + centered title) on every platform instead of
/// the platform-specific custom title bar. The user chooses the language, then confirms to
/// render the code image and copy it.
pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    if ui.take_key(Key::Escape) {
        app.cancel_pending_code_image(ui);
        return;
    }

    let Some(pending) = app.state.pending_code_image.as_ref() else {
        ui.close_window();
        return;
    };

    let muted = ui.theme().muted_foreground;

    let options: Vec<(String, String)> = Language::ALL
        .iter()
        .map(|lang| (lang.id().to_string(), lang.display_name().to_string()))
        .collect();
    let mut selected_id = pending.language.id().to_string();
    let preview = format_preview(&pending.source);

    let mut confirm = false;
    let mut cancel = false;

    let insets = ui.title_bar_insets();
    let drag_bar_h = insets.height.max(38.0);

    ui.container(Style::column().w_fill().h_fill())
        .children(|ui| {
            if render_macos_title_bar(ui, drag_bar_h, insets.left) {
                cancel = true;
            }

            ui.container(Style::column().w_fill().h_fill().px(22).pb(20).gap(14))
                .children(|ui| {
                    ui.container(Style::row().w_fill())
                        .text_size(12)
                        .text_color(muted)
                        .children(|ui| {
                            ui.text(t!("code-image-language-desc"));
                        });

                    ui.container(
                        Style::row()
                            .w_fill()
                            .p(12)
                            .rounded(10)
                            .items_center()
                            .gap(12),
                    )
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(t!("code-image-language-field"));
                        ui.spacer();
                        ui.select(&mut selected_id, &options).w(190);
                    });

                    // Compact monospace preview of the snippet so the user can tell the language apart.
                    ui.container(Style::column().w_fill().h_fill().p(12).rounded(10).gap(2))
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.scroll().w_fill().h_fill().children(|ui| {
                                for line in preview.lines() {
                                    ui.container(Style::row())
                                        .text_size(12)
                                        .text_color(muted)
                                        .children(|ui| {
                                            ui.text(if line.is_empty() { " " } else { line })
                                                .mono();
                                        });
                                }
                            });
                        });

                    ui.container(Style::row().w_fill().items_center().gap(10))
                        .children(|ui| {
                            if ui.button(t!("action-cancel")).ghost().small().clicked() {
                                cancel = true;
                            }
                            ui.spacer();
                            if ui
                                .button(t!("code-image-language-confirm"))
                                .primary()
                                .small()
                                .clicked()
                            {
                                confirm = true;
                            }
                        });
                });
        });

    if cancel {
        app.cancel_pending_code_image(ui);
        return;
    }
    if let Some(pending) = app.state.pending_code_image.as_mut() {
        if let Some(lang) = Language::parse_id(&selected_id) {
            pending.language = lang;
        }
    }
    if confirm {
        app.confirm_pending_code_image(ui);
    }
}

/// Draws a macOS-style title bar: traffic lights on the left (native and clickable on macOS via
/// the integrated title bar; painted with a working red close dot on Windows/Linux), a centered
/// window title, and a draggable background.
///
/// Returns `true` when the red close dot was clicked (Windows/Linux only; macOS uses the native
/// close button).
fn render_macos_title_bar(ui: &mut Ui<'_>, height: f32, left_inset: f32) -> bool {
    #[cfg_attr(target_os = "macos", allow(unused_variables, unused_mut))]
    let mut close = false;
    let title = t!("code-image-language-title").to_string();
    let muted = ui.theme().muted_foreground;

    #[cfg(target_os = "macos")]
    let dots_w = left_inset.max(64.0);
    #[cfg(target_os = "macos")]
    let row = ui.container(
        Style::row()
            .w_fill()
            .h(height)
            .pl(left_inset + 14.0)
            .pr(14)
            .items_center(),
    );
    #[cfg(not(target_os = "macos"))]
    let dots_w = 64.0_f32;
    #[cfg(not(target_os = "macos"))]
    let row = ui.container(Style::row().w_fill().h(height).px(14).items_center());

    row.drag_window().children(|ui| {
        #[cfg(not(target_os = "macos"))]
        {
            use cpui::{Color, CursorIcon, Rect};
            let dot_size = 12.0_f32;
            // Traffic lights: red closes the dialog, yellow/green are decorative.
            ui.container(Style::row().h(height).w(dots_w).gap(8).items_center())
                .children(|ui| {
                    let colors = [
                        Color::hex(0xff5f57),
                        Color::hex(0xfebc2e),
                        Color::hex(0x28c840),
                    ];
                    for (i, color) in colors.into_iter().enumerate() {
                        let resp = ui.canvas(dot_size as u32, dot_size as u32).paint(move |p| {
                            p.rounded(
                                Rect::new(0.0, 0.0, dot_size, dot_size),
                                dot_size * 0.5,
                                color,
                            );
                        });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if i == 0 && resp.clicked() {
                            close = true;
                        }
                    }
                });
        }

        // Centered title; the trailing spacer keeps the title optically centered.
        ui.container(Style::row().w_fill().justify_center().items_center())
            .text_size(13)
            .text_color(muted)
            .children(|ui| {
                ui.text(&title);
            });

        ui.container(Style::row().w(dots_w)).children(|_| {});
    });
    ui.separator();
    close
}

fn format_preview(source: &str) -> String {
    let lines = seepui_codeimage::format_source(source);
    let lines: Vec<String> = lines.into_iter().take(40).collect();
    let joined = lines.join("\n");
    if joined.chars().count() > 2400 {
        joined.chars().take(2400).collect::<String>() + "\n…"
    } else {
        joined
    }
}
