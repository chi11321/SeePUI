use cpui::{Color, Key, Style, Ui, t};
use seepui_codeimage::Language;

use crate::app::SeePuiApp;
use crate::icons::LucideIcon;

/// Language picker dialog shown when clipboard code language auto-detection fails.
///
/// Uses the same frameless / integrated-title-bar chrome as the Settings window so no native
/// OS title bar is shown. The user chooses the language, then confirms to render the code image
/// and copy it.
pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    if ui.take_key(Key::Escape) {
        app.cancel_pending_code_image(ui);
        return;
    }

    let Some(pending) = app.state.pending_code_image.as_mut() else {
        ui.close_window();
        return;
    };

    let theme = ui.theme();
    let muted = theme.muted_foreground;
    #[cfg(not(target_os = "macos"))]
    let fg = theme.foreground;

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
            #[cfg(not(target_os = "macos"))]
            render_custom_title_bar(app, ui, drag_bar_h, fg);

            #[cfg(target_os = "macos")]
            {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(drag_bar_h)
                        .pl(insets.left + 12.0)
                        .pr(insets.right + 12.0)
                        .items_center(),
                )
                .drag_window()
                .children(|ui| {
                    ui.spacer();
                });
            }

            ui.container(Style::column().w_fill().h_fill().px(22).pb(20).gap(14))
                .children(|ui| {
                    ui.container(Style::column().w_fill().gap(4))
                        .children(|ui| {
                            ui.container(Style::row().w_fill().items_center())
                                .text_size(16)
                                .children(|ui| {
                                    ui.text(t!("code-image-language-title"));
                                });
                            ui.container(Style::row().w_fill())
                                .text_size(12)
                                .text_color(muted)
                                .children(|ui| {
                                    ui.text(t!("code-image-language-desc"));
                                });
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
    if let Some(lang) = Language::parse_id(&selected_id) {
        pending.language = lang;
    }
    if confirm {
        app.confirm_pending_code_image(ui);
    }
}

/// Frameless window title bar for Windows and Linux (matches Settings' custom title bar).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn render_custom_title_bar(app: &mut SeePuiApp, ui: &mut Ui<'_>, height: f32, fg: Color) {
    let icon_close = app.icons.get(LucideIcon::X, fg);

    ui.container(Style::row().w_fill().h(height).px(12).items_center().gap(4))
        .drag_window()
        .children(|ui| {
            ui.text(t!("code-image-language-title"));
            ui.spacer();

            if ui
                .button(t!("action-close"))
                .icon(&icon_close)
                .icon_only()
                .ghost()
                .small()
                .tooltip(t!("action-close"))
                .clicked()
            {
                app.cancel_pending_code_image(ui);
            }
        });
    ui.separator();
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
