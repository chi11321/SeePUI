use std::sync::OnceLock;

use cpui::{Key, Style, Ui, t};
use seepui_codeimage::Language;

use crate::app::SeePuiApp;

fn language_options() -> &'static [(Language, &'static str)] {
    static OPTIONS: OnceLock<Vec<(Language, &'static str)>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        Language::ALL
            .iter()
            .copied()
            .map(|lang| (lang, lang.display_name()))
            .collect()
    })
}

/// Language picker dialog shown when clipboard code language auto-detection fails.
///
/// macOS keeps its native traffic lights with a centered title; Windows and Linux get a
/// Windows-style bar with the title on the left and a single close button. The user chooses the
/// language, then confirms to render the code image and copy it.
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

    let options = language_options();
    let mut selected_language = pending.language;

    let mut confirm = false;
    let mut cancel = false;

    let insets = ui.title_bar_insets();
    let drag_bar_h = insets.height.max(38.0);

    ui.container(Style::column().w_fill().h_fill())
        .children(|ui| {
            if render_title_bar(ui, drag_bar_h, insets.left) {
                cancel = true;
            }

            ui.container(Style::column().w_fill().h_fill().px(22).pt(16).pb(20).gap(14))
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
                        ui.select(&mut selected_language, options).w(190);
                    });

                    // Compact monospace preview of the snippet so the user can tell the language apart.
                    ui.container(Style::column().w_fill().h_fill().p(12).rounded(10).gap(2))
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.scroll().w_fill().h_fill().children(|ui| {
                                for line in &pending.preview_lines {
                                    ui.container(Style::row())
                                        .text_size(12)
                                        .text_color(muted)
                                        .children(|ui| {
                                            ui.text(if line.is_empty() {
                                                " "
                                            } else {
                                                line.as_str()
                                            })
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
        pending.language = selected_language;
    }
    if confirm {
        app.confirm_pending_code_image(ui);
    }
}

/// macOS title bar: the native traffic lights sit in the integrated title bar's left inset, so
/// this only draws the centered title over a draggable background. Never asks to close: the
/// native close button does that.
#[cfg(target_os = "macos")]
fn render_title_bar(ui: &mut Ui<'_>, height: f32, left_inset: f32) -> bool {
    let title = t!("code-image-language-title").to_string();
    let muted = ui.theme().muted_foreground;
    let side_w = left_inset.max(64.0);
    ui.container(
        Style::row()
            .w_fill()
            .h(height)
            .pl(left_inset + 14.0)
            .pr(14)
            .items_center(),
    )
    .drag_window()
    .children(|ui| {
        // The trailing spacer as wide as the traffic lights keeps the title optically centered.
        ui.container(Style::row().w_fill().justify_center().items_center())
            .text_size(13)
            .text_color(muted)
            .children(|ui| {
                ui.text(&title);
            });
        ui.container(Style::row().w(side_w)).children(|_| {});
    });
    ui.separator();
    false
}

/// Windows / Linux title bar, laid out like Windows' own: the title on the left and a single
/// close button flush with the top-right corner that turns red on hover. The rest of the bar
/// drags the window. Returns `true` when the close button was clicked.
#[cfg(not(target_os = "macos"))]
fn render_title_bar(ui: &mut Ui<'_>, height: f32, _left_inset: f32) -> bool {
    use cpui::Color;

    /// Width of a Windows caption button.
    const CLOSE_W: u32 = 46;
    /// Half the size of the close glyph's X.
    const GLYPH_HALF: f32 = 5.0;

    let title = t!("code-image-language-title").to_string();
    let close_label = t!("action-close").to_string();
    let fg = ui.theme().foreground;
    let mut close = false;

    ui.container(Style::row().w_fill().h(height).pl(14).items_center())
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().w_fill().items_center())
                .children(|ui| {
                    ui.text(&title);
                });
            let resp = ui
                .canvas(CLOSE_W, height.round() as u32)
                .aria_role(cpui::accesskit::Role::Button)
                .aria_label(&close_label)
                .paint(move |p| {
                    let (w, h) = p.size();
                    let ink = if p.response().hovered() {
                        p.rect(cpui::Rect::new(0.0, 0.0, w, h), Color::hex(0xc42b1c));
                        Color::hex(0xffffff)
                    } else {
                        fg
                    };
                    let (cx, cy) = ((w * 0.5).round(), (h * 0.5).round());
                    p.line(
                        (cx - GLYPH_HALF, cy - GLYPH_HALF),
                        (cx + GLYPH_HALF, cy + GLYPH_HALF),
                        1.0,
                        ink,
                    );
                    p.line(
                        (cx - GLYPH_HALF, cy + GLYPH_HALF),
                        (cx + GLYPH_HALF, cy - GLYPH_HALF),
                        1.0,
                        ink,
                    );
                });
            if resp.clicked() {
                close = true;
            }
        });
    ui.separator();
    close
}
