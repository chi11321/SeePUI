use std::path::PathBuf;
use std::time::Duration;

use cpui::{Bitmap, Color, FileDialog, FileDialogOutcome, Style, Ui, t};
use seepui_core::{AppConfig, ScreenshotFormat};
use seepui_ocr::{OcrBackendPreference, OcrDownloadTarget};

use crate::app::{SeePuiApp, format_epoch_ms};
use crate::i18n::{LANG_SYSTEM, SUPPORTED_LANGUAGES, apply_language};
use crate::icons::LucideIcon;
use crate::shortcut_ui::{
    render_keycaps, render_shortcut_recorder, render_tool_shortcut_recorder, shortcut_triggered,
};
use crate::state::{HotkeyField, SettingsTab, UpdateStatus};

const SAVE_DIR_DIALOG_ID: &str = "seepui-save-dir";
const OCR_MODEL_DIR_DIALOG_ID: &str = "seepui-ocr-model-dir";

struct HistoryRowData {
    id: u64,
    created_at_ms: u64,
    width: u32,
    height: u32,
    thumb: Option<Bitmap>,
}

#[derive(Default)]
struct HistoryUiActions {
    copy_id: Option<u64>,
    pin_id: Option<u64>,
    delete_id: Option<u64>,
    open_root_folder: bool,
    clear_all: bool,
}

/// Renders the modernized Settings window (`Window::MAIN`) using clean grouped cards,
/// crisp section titles, concise single-line descriptions, and scrollable content.
pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let accent = theme.accent;
    let active_fg = theme.accent_foreground;

    let icon_capture = app.icons.get(LucideIcon::Crop, fg);
    let icon_capture_primary = app.icons.get(LucideIcon::Crop, active_fg);
    let icon_history = app.icons.get(LucideIcon::History, fg);
    let icon_general = app.icons.get(LucideIcon::Settings, fg);
    let icon_hotkeys = app.icons.get(LucideIcon::Keyboard, fg);
    let icon_ocr = app.icons.get(LucideIcon::ScanText, fg);
    let icon_code_image = app.icons.get(LucideIcon::SquareCode, fg);
    let icon_reset = app.icons.get(LucideIcon::RotateCcw, fg);
    let icon_clear = app.icons.get(LucideIcon::X, muted);
    let icon_copy = app.icons.get(LucideIcon::Copy, fg);
    let icon_pin = app.icons.get(LucideIcon::Pin, fg);
    let icon_folder = app.icons.get(LucideIcon::FolderOpen, fg);
    let icon_trash = app.icons.get(LucideIcon::Trash2, fg);
    let icon_trash_muted = app.icons.get(LucideIcon::Trash2, muted);

    let prev_config = app.state.config.clone();
    let prev_recording = app.state.settings_form.recording_hotkey;
    let prev_save_dir = app.state.settings_form.save_dir_input.clone();
    let prev_ocr_model_dir = app.state.settings_form.ocr_model_dir_input.clone();
    let prev_autostart = app.state.config.launch_at_login;

    // Local shortcut fallback ONLY when the OS-level global capture hotkey is not registered.
    let mut requested_capture = !app.is_global_capture_active()
        && app.state.settings_form.recording_hotkey.is_none()
        && shortcut_triggered(ui, &app.state.config.hotkeys.capture);
    let mut should_reset = false;
    let mut open_permission_settings = false;
    #[cfg(target_os = "macos")]
    let mut open_accessibility_settings = false;
    let mut language_changed: Option<String> = None;
    let mut download_requested: Option<OcrDownloadTarget> = None;
    let mut check_update_requested = false;
    let mut open_update_url: Option<String> = None;
    let mut history_actions = HistoryUiActions::default();

    // Pre-fetch history entries + cached thumbnails ONLY while viewing the History tab,
    // and release decoded thumbnail textures immediately when switching to another tab.
    let history_rows: Vec<HistoryRowData> = if app.state.settings_tab == SettingsTab::History {
        let entries: Vec<_> = app
            .state
            .history
            .entries()
            .iter()
            .map(|e| (e.id, e.created_at_ms, e.width, e.height))
            .collect();
        entries
            .into_iter()
            .map(|(id, created_at_ms, width, height)| {
                let thumb = app.get_or_load_history_thumb(id);
                HistoryRowData {
                    id,
                    created_at_ms,
                    width,
                    height,
                    thumb,
                }
            })
            .collect()
    } else {
        app.clear_history_thumbs();
        Vec::new()
    };

    // Query OS privacy permission APIs only while viewing the Capture tab.
    let has_capture_permission = if app.state.settings_tab == SettingsTab::Capture {
        seepui_capture::platform::has_screen_capture_permission()
    } else {
        true
    };
    #[cfg(target_os = "macos")]
    let has_ax_permission = if app.state.settings_tab == SettingsTab::Capture {
        seepui_capture::platform::has_accessibility_permission()
    } else {
        true
    };

    let insets = ui.title_bar_insets();
    let drag_bar_h = insets.height.max(38.0);

    // Poll native folder pickers before rendering fields so chosen paths appear immediately.
    if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome(SAVE_DIR_DIALOG_ID) {
        if let Some(dir) = paths.first() {
            app.state.settings_form.save_dir_input = dir.display().to_string();
        }
    }
    if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome(OCR_MODEL_DIR_DIALOG_ID)
    {
        if let Some(dir) = paths.first() {
            app.state.settings_form.ocr_model_dir_input = dir.display().to_string();
        }
    }

    if matches!(app.state.update_status, UpdateStatus::Checking) {
        ui.request_repaint_after(Duration::from_millis(150));
    }

    if app
        .state
        .ocr_download
        .as_ref()
        .is_some_and(|d| d.in_progress)
    {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    ui.container(Style::column().w_fill().h_fill())
        .children(|ui| {
            #[cfg(not(target_os = "macos"))]
            render_custom_title_bar(app, ui, drag_bar_h, fg);

            ui.container(Style::row().w_fill().h_fill()).children(|ui| {
                // Left sidebar navigation.
                ui.container(Style::column().w(168).h_fill())
                    .children(|ui| {
                        #[cfg(target_os = "macos")]
                        {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(drag_bar_h)
                                    .pl(insets.left + 8.0)
                                    .pr(8)
                                    .items_center(),
                            )
                            .drag_window()
                            .children(|ui| {
                                ui.spacer();
                            });
                        }

                        ui.container(Style::column().w_fill().h_fill().px(10).pb(12).gap(4))
                            .children(|ui| {
                                ui.sidebar_label(t!("app-title"));
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Capture,
                                    t!("settings-tab-capture"),
                                )
                                .icon(&icon_capture);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::History,
                                    t!("settings-tab-history"),
                                )
                                .icon(&icon_history);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::General,
                                    t!("settings-tab-general"),
                                )
                                .icon(&icon_general);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Hotkeys,
                                    t!("settings-tab-hotkeys"),
                                )
                                .icon(&icon_hotkeys);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::CodeImage,
                                    t!("settings-tab-code-image"),
                                )
                                .icon(&icon_code_image);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Ocr,
                                    t!("settings-tab-ocr"),
                                )
                                .icon(&icon_ocr);

                                ui.spacer();

                                if !app.state.pins.is_empty() {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .px(10)
                                            .py(6)
                                            .rounded(8)
                                            .items_center(),
                                    )
                                    .bg_surface()
                                    .bordered()
                                    .text_size(12)
                                    .text_color(muted)
                                    .children(|ui| {
                                        ui.text(t!(
                                            "launcher-pins-count",
                                            count = app.state.pins.len()
                                        ));
                                    });
                                }
                            });
                    });

                ui.vertical_separator();

                // Right scrollable content pane.
                ui.container(Style::column().w_fill().h_fill())
                    .children(|ui| {
                        #[cfg(target_os = "macos")]
                        {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(drag_bar_h)
                                    .pr(insets.right + 16.0)
                                    .items_center(),
                            )
                            .drag_window()
                            .children(|ui| {
                                ui.spacer();
                            });
                        }

                        #[cfg(target_os = "macos")]
                        let content_style = Style::column().w_fill().px(22).pb(20).gap(14);
                        #[cfg(not(target_os = "macos"))]
                        let content_style = Style::column().w_fill().p(22).gap(14);

                        ui.scroll().w_fill().h_fill().children(|ui| {
                            ui.container(content_style).children(|ui| {
                                match app.state.settings_tab {
                                    SettingsTab::Capture => {
                                        render_section_header(ui, t!("settings-capture-section"));

                                        // Hero capture card (displays current shortcut as read-only keycaps;
                                        // shortcut customization lives in the dedicated Hotkeys tab).
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .p(16)
                                                .rounded(12)
                                                .items_center()
                                                .gap(12),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            if ui
                                                .button(t!("action-capture"))
                                                .icon(&icon_capture_primary)
                                                .primary()
                                                .clicked()
                                            {
                                                requested_capture = true;
                                            }
                                            ui.spacer();
                                            render_keycaps(ui, &app.state.config.hotkeys.capture);
                                        });

                                        // Concise keyboard tips card.
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .px(14)
                                                .py(10)
                                                .rounded(10)
                                                .items_center(),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .text_size(12)
                                        .text_color(muted)
                                        .children(|ui| {
                                            ui.text(t!("settings-capture-tips"));
                                        });

                                        // Compact permission cards (only shown when missing).
                                        if !has_capture_permission {
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .px(14)
                                                    .py(10)
                                                    .rounded(10)
                                                    .items_center()
                                                    .gap(10),
                                            )
                                            .bg_surface()
                                            .bordered()
                                            .children(
                                                |ui| {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12.5)
                                                        .text_color(Color::hex(0xf59e0b))
                                                        .children(|ui| {
                                                            ui.text(t!(
                                                                "capture-permission-warning"
                                                            ));
                                                        });
                                                    if ui
                                                        .button(t!(
                                                            "action-open-permission-settings"
                                                        ))
                                                        .outline()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        open_permission_settings = true;
                                                    }
                                                },
                                            );
                                        }

                                        #[cfg(target_os = "macos")]
                                        if !has_ax_permission {
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .px(14)
                                                    .py(10)
                                                    .rounded(10)
                                                    .items_center()
                                                    .gap(10),
                                            )
                                            .bg_surface()
                                            .bordered()
                                            .children(
                                                |ui| {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12.5)
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(t!(
                                                                "capture-accessibility-warning"
                                                            ));
                                                        });
                                                    if ui
                                                        .button(t!(
                                                            "action-open-accessibility-settings"
                                                        ))
                                                        .outline()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        open_accessibility_settings = true;
                                                    }
                                                },
                                            );
                                        }

                                        if !app.state.status_message.is_empty() {
                                            ui.container(
                                                Style::row().w_fill().px(4).pt(4).items_center(),
                                            )
                                            .text_size(12)
                                            .text_color(muted)
                                            .children(
                                                |ui| {
                                                    ui.text(app.state.status_message.as_str());
                                                },
                                            );
                                        }
                                    }
                                    SettingsTab::History => {
                                        render_history_tab(
                                            ui,
                                            &history_rows,
                                            theme.background,
                                            muted,
                                            &icon_copy,
                                            &icon_pin,
                                            &icon_folder,
                                            &icon_trash,
                                            &icon_trash_muted,
                                            &mut history_actions,
                                        );
                                    }
                                    SettingsTab::General => {
                                        render_section_header(ui, t!("settings-general-section"));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(12),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let mut lang_options =
                                                Vec::with_capacity(SUPPORTED_LANGUAGES.len() + 1);
                                            lang_options.push((
                                                LANG_SYSTEM.to_owned(),
                                                t!("settings-language-system").to_string(),
                                            ));
                                            for &(code, native_name) in SUPPORTED_LANGUAGES {
                                                lang_options.push((
                                                    code.to_owned(),
                                                    native_name.to_owned(),
                                                ));
                                            }
                                            let prev_lang = app.state.config.language.clone();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(
                                                |ui| {
                                                    ui.text(t!("settings-language"));
                                                    ui.spacer();
                                                    ui.select(
                                                        &mut app.state.config.language,
                                                        &lang_options,
                                                    );
                                                },
                                            );
                                            if app.state.config.language != prev_lang {
                                                language_changed =
                                                    Some(app.state.config.language.clone());
                                            }

                                            ui.separator();

                                            render_switch_with_desc(
                                                ui,
                                                &mut app.state.config.launch_at_login,
                                                t!("settings-launch-at-login"),
                                                t!("settings-launch-at-login-desc"),
                                                muted,
                                            );

                                            render_switch_with_desc(
                                                ui,
                                                &mut app.state.config.show_settings_on_launch,
                                                t!("settings-show-on-launch"),
                                                t!("settings-show-on-launch-desc"),
                                                muted,
                                            );
                                        });

                                        render_section_header(ui, t!("settings-update-section"));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(8),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let checking = matches!(
                                                app.state.update_status,
                                                UpdateStatus::Checking
                                            );
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(|ui| {
                                                ui.text(t!(
                                                    "settings-update-current",
                                                    version = env!("CARGO_PKG_VERSION")
                                                ));
                                                ui.spacer();
                                                if !checking
                                                    && ui
                                                        .button(t!("settings-update-check"))
                                                        .small()
                                                        .clicked()
                                                {
                                                    check_update_requested = true;
                                                }
                                            });
                                            let status_line = match &app.state.update_status {
                                                UpdateStatus::Idle => None,
                                                UpdateStatus::Checking => {
                                                    Some(t!("settings-update-checking").to_string())
                                                }
                                                UpdateStatus::UpToDate => {
                                                    Some(t!("settings-update-up-to-date").to_string())
                                                }
                                                UpdateStatus::Available { version, .. } => Some(
                                                    t!(
                                                        "settings-update-available",
                                                        version = version.clone()
                                                    )
                                                    .to_string(),
                                                ),
                                                UpdateStatus::Failed(e) => Some(
                                                    t!("settings-update-failed", error = e.clone())
                                                        .to_string(),
                                                ),
                                            };
                                            if let Some(line) = status_line {
                                                ui.container(
                                                    Style::row().w_fill().items_center().gap(12),
                                                )
                                                .text_size(12)
                                                .text_color(muted)
                                                .children(|ui| {
                                                    ui.text(line);
                                                    if let UpdateStatus::Available { url, .. } =
                                                        &app.state.update_status
                                                    {
                                                        ui.spacer();
                                                        if ui
                                                            .button(t!("settings-update-download"))
                                                            .small()
                                                            .clicked()
                                                        {
                                                            open_update_url = Some(url.clone());
                                                        }
                                                    }
                                                });
                                            }
                                        });

                                        render_section_header(ui, t!("settings-save-section"));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(10),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let format_options: Vec<(String, String)> =
                                                ScreenshotFormat::ALL
                                                    .iter()
                                                    .map(|f| {
                                                        (
                                                            f.as_str().to_owned(),
                                                            f.label().to_owned(),
                                                        )
                                                    })
                                                    .collect();
                                            let mut fmt_str = app
                                                .state
                                                .config
                                                .image_format
                                                .as_str()
                                                .to_owned();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(|ui| {
                                                ui.text(t!("settings-save-format"));
                                                ui.spacer();
                                                ui.select(&mut fmt_str, &format_options);
                                            });
                                            app.state.config.image_format =
                                                ScreenshotFormat::parse(&fmt_str);

                                            if app.state.config.image_format
                                                == ScreenshotFormat::Jpeg
                                            {
                                                let quality_options: Vec<(String, String)> =
                                                    [80u8, 85, 90, 92, 95, 100]
                                                        .iter()
                                                        .map(|q| (q.to_string(), format!("{q}%")))
                                                        .collect();
                                                let mut q_str =
                                                    app.state.config.jpeg_quality.to_string();
                                                ui.container(
                                                    Style::row().w_fill().items_center().gap(12),
                                                )
                                                .children(|ui| {
                                                    ui.text(t!("settings-jpeg-quality"));
                                                    ui.spacer();
                                                    ui.select(&mut q_str, &quality_options);
                                                });
                                                if let Ok(q) = q_str.parse::<u8>() {
                                                    app.state.config.jpeg_quality =
                                                        q.clamp(50, 100);
                                                }
                                            }

                                            ui.separator();

                                            render_switch_with_desc(
                                                ui,
                                                &mut app.state.config.capture_hdr,
                                                t!("settings-capture-hdr"),
                                                t!("settings-capture-hdr-desc"),
                                                muted,
                                            );

                                            ui.separator();

                                            ui.text(t!("settings-save-dir"));
                                            ui.container(Style::row().w_fill())
                                                .text_size(12)
                                                .text_color(muted)
                                                .children(|ui| {
                                                    ui.text(t!("settings-save-dir-desc"));
                                                });
                                            let dir_act = render_dir_picker_button(
                                                ui,
                                                &app.state.settings_form.save_dir_input,
                                                t!("settings-save-dir-placeholder"),
                                                t!("settings-dir-button-hint"),
                                                t!("action-reset"),
                                                &icon_clear,
                                            );
                                            if dir_act.pick {
                                                let mut dlg = FileDialog::open_folder()
                                                    .title(t!("settings-save-dir").to_string());
                                                if let Some(dir) = app
                                                    .state
                                                    .config
                                                    .default_save_dir
                                                    .as_ref()
                                                    .filter(|p| p.exists())
                                                {
                                                    dlg = dlg.directory(dir.clone());
                                                }
                                                ui.show_file_dialog(SAVE_DIR_DIALOG_ID, dlg);
                                            }
                                            if dir_act.open {
                                                let target = app
                                                    .state
                                                    .config
                                                    .default_save_dir
                                                    .clone()
                                                    .filter(|p| !p.as_os_str().is_empty())
                                                    .and_then(|p| {
                                                        if p.exists() {
                                                            Some(p)
                                                        } else {
                                                            p.parent()
                                                                .filter(|par| par.exists())
                                                                .map(PathBuf::from)
                                                        }
                                                    })
                                                    .or_else(AppConfig::default_user_pictures_dir);
                                                if let Some(dir) = target {
                                                    seepui_platform::open_directory(&dir);
                                                }
                                            }
                                            if dir_act.clear {
                                                app.state.settings_form.save_dir_input.clear();
                                            }
                                        });
                                    }
                                    SettingsTab::Hotkeys => {
                                        render_section_header(
                                            ui,
                                            t!("settings-hotkeys-global-section"),
                                        );

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(10),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            render_hotkey_row(
                                                ui,
                                                t!("settings-hotkey-capture"),
                                                &mut app.state.config.hotkeys.capture,
                                                &mut app.state.settings_form.recording_hotkey,
                                                HotkeyField::Capture,
                                                false,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("settings-hotkey-pin"),
                                                &mut app.state.config.hotkeys.pin_clipboard,
                                                &mut app.state.settings_form.recording_hotkey,
                                                HotkeyField::Pin,
                                                false,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("settings-hotkey-code-image"),
                                                &mut app.state.config.hotkeys.code_image,
                                                &mut app.state.settings_form.recording_hotkey,
                                                HotkeyField::CodeImage,
                                                false,
                                            );
                                        });

                                        render_section_header(
                                            ui,
                                            t!("settings-hotkeys-tools-section"),
                                        );

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(10),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let tools = &mut app.state.config.hotkeys.tools;
                                            let rec = &mut app.state.settings_form.recording_hotkey;
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-rect"),
                                                &mut tools.rect,
                                                rec,
                                                HotkeyField::ToolRect,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-line"),
                                                &mut tools.line,
                                                rec,
                                                HotkeyField::ToolLine,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-ellipse"),
                                                &mut tools.ellipse,
                                                rec,
                                                HotkeyField::ToolEllipse,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-arrow"),
                                                &mut tools.arrow,
                                                rec,
                                                HotkeyField::ToolArrow,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-brush"),
                                                &mut tools.brush,
                                                rec,
                                                HotkeyField::ToolBrush,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-highlighter"),
                                                &mut tools.highlighter,
                                                rec,
                                                HotkeyField::ToolHighlighter,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-mosaic"),
                                                &mut tools.mosaic,
                                                rec,
                                                HotkeyField::ToolMosaic,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-text"),
                                                &mut tools.text,
                                                rec,
                                                HotkeyField::ToolText,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("tool-watermark"),
                                                &mut tools.watermark,
                                                rec,
                                                HotkeyField::ToolWatermark,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("action-ocr"),
                                                &mut tools.ocr,
                                                rec,
                                                HotkeyField::ToolOcr,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("action-scroll"),
                                                &mut tools.scroll,
                                                rec,
                                                HotkeyField::ToolScroll,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("action-pin"),
                                                &mut tools.pin,
                                                rec,
                                                HotkeyField::ToolPin,
                                                true,
                                            );
                                            ui.separator();
                                            render_hotkey_row(
                                                ui,
                                                t!("action-save"),
                                                &mut tools.save,
                                                rec,
                                                HotkeyField::ToolSave,
                                                true,
                                            );
                                        });
                                    }
                                    SettingsTab::CodeImage => {
                                        render_code_image_tab(
                                            ui,
                                            &mut app.state.config.code_image,
                                            muted,
                                        );
                                    }
                                    SettingsTab::Ocr => {
                                        render_section_header(
                                            ui,
                                            t!("settings-ocr-engine-section"),
                                        );

                                        let mut ocr_backends = vec![(
                                            "auto".to_owned(),
                                            t!("settings-ocr-backend-auto").to_string(),
                                        )];
                                        #[cfg(target_os = "macos")]
                                        ocr_backends.push((
                                            "apple_vision".to_owned(),
                                            t!("settings-ocr-backend-apple").to_string(),
                                        ));
                                        ocr_backends.push((
                                            "pure_rust".to_owned(),
                                            t!("settings-ocr-backend-rust").to_string(),
                                        ));
                                        ocr_backends.push((
                                            "franken_ocr".to_owned(),
                                            t!("settings-ocr-backend-franken").to_string(),
                                        ));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(12),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(
                                                |ui| {
                                                    ui.text(t!("settings-ocr-backend"));
                                                    ui.spacer();
                                                    ui.select(
                                                        &mut app.state.config.ocr.backend,
                                                        &ocr_backends,
                                                    );
                                                },
                                            );
                                            ui.separator();
                                            render_switch_with_desc(
                                                ui,
                                                &mut app.state.config.ocr.silent_ocr,
                                                t!("settings-ocr-silent"),
                                                t!("settings-ocr-silent-desc"),
                                                muted,
                                            );
                                        });

                                        let pref = OcrBackendPreference::parse(
                                            &app.state.config.ocr.backend,
                                        );
                                        let show_model_card = matches!(
                                            pref,
                                            OcrBackendPreference::PureRustModel
                                                | OcrBackendPreference::FrankenOcr
                                        ) || (cfg!(not(target_os = "macos"))
                                            && pref == OcrBackendPreference::Auto);

                                        if show_model_card {
                                            render_section_header(
                                                ui,
                                                t!("settings-ocr-model-section"),
                                            );

                                            let status = app.ocr_router().probe_status(
                                                pref,
                                                app.state.config.ocr.model_dir.as_deref(),
                                            );
                                            let dl_target =
                                                if pref == OcrBackendPreference::FrankenOcr {
                                                    OcrDownloadTarget::FrankenOcr
                                                } else {
                                                    OcrDownloadTarget::PureRustPpOcrV6Small
                                                };
                                            let dl_snapshot = app.state.ocr_download.clone();

                                            ui.container(
                                                Style::column().w_fill().p(14).rounded(12).gap(12),
                                            )
                                            .bg_surface()
                                            .bordered()
                                            .children(
                                                |ui| {
                                                    // Model status + Download button.
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(10),
                                                    )
                                                    .children(|ui| {
                                                        let dot_color = if status.ready {
                                                            Color::hex(0x22c55e)
                                                        } else {
                                                            Color::hex(0xf59e0b)
                                                        };
                                                        let badge_text = if status.ready {
                                                            t!("settings-ocr-status-ready")
                                                                .to_string()
                                                        } else {
                                                            t!("settings-ocr-status-missing")
                                                                .to_string()
                                                        };
                                                        ui.container(
                                                            Style::row()
                                                                .w(8)
                                                                .h(8)
                                                                .rounded(4)
                                                                .bg(dot_color),
                                                        )
                                                        .children(|_| {});
                                                        ui.container(Style::row().items_center())
                                                            .text_size(12.5)
                                                            .text_color(dot_color)
                                                            .children(|ui| {
                                                                ui.text(badge_text);
                                                            });

                                                        ui.spacer();

                                                        let is_busy = dl_snapshot
                                                            .as_ref()
                                                            .is_some_and(|d| d.in_progress);
                                                        if !is_busy {
                                                            let btn = ui
                                                                .button(t!("settings-ocr-download"))
                                                                .small();
                                                            let clicked = if status.ready {
                                                                btn.outline().clicked()
                                                            } else {
                                                                btn.primary().clicked()
                                                            };
                                                            if clicked {
                                                                download_requested =
                                                                    Some(dl_target);
                                                            }
                                                        }
                                                    });

                                                    // Live progress bar while downloading.
                                                    if let Some(dl) = dl_snapshot.as_ref() {
                                                        if dl.in_progress {
                                                            let pct = (dl.fraction() * 100.0)
                                                                .round()
                                                                as u32;
                                                            let size_note = match dl.total_bytes {
                                                                Some(tot) if tot > 0 => format!(
                                                                    "{pct}% ({:.1}/{:.1} MB)",
                                                                    dl.downloaded_bytes as f64
                                                                        / 1_048_576.0,
                                                                    tot as f64 / 1_048_576.0
                                                                ),
                                                                _ => format!("{pct}%"),
                                                            };
                                                            ui.container(
                                                                Style::row()
                                                                    .w_fill()
                                                                    .items_center()
                                                                    .gap(8),
                                                            )
                                                            .text_size(12)
                                                            .text_color(muted)
                                                            .children(|ui| {
                                                                ui.text(t!(
                                                                    "settings-ocr-downloading",
                                                                    step = dl.file_index,
                                                                    total = dl.file_total,
                                                                    label = dl.label.clone()
                                                                ));
                                                                ui.spacer();
                                                                ui.text(size_note);
                                                            });

                                                            let bar_w = 420.0_f32;
                                                            let fill_w =
                                                                (bar_w * dl.fraction()).max(6.0);
                                                            ui.canvas(bar_w as u32, 6).paint(|p| {
                                                                p.rounded(
                                                                    cpui::Rect::new(
                                                                        0.0, 0.0, bar_w, 6.0,
                                                                    ),
                                                                    3.0,
                                                                    Color::hex(0x334155)
                                                                        .alpha(0.35),
                                                                );
                                                                p.rounded(
                                                                    cpui::Rect::new(
                                                                        0.0, 0.0, fill_w, 6.0,
                                                                    ),
                                                                    3.0,
                                                                    accent,
                                                                );
                                                            });
                                                        } else if let Some(ref err) = dl.error {
                                                            ui.container(Style::row().w_fill())
                                                                .text_size(12)
                                                                .text_color(Color::hex(0xf59e0b))
                                                                .children(|ui| {
                                                                    ui.text(t!(
                                                                    "settings-ocr-download-failed",
                                                                    error = err.clone()
                                                                ));
                                                                });
                                                        }
                                                    }

                                                    ui.separator();

                                                    // Model folder picker + short helper text.
                                                    ui.text(t!("settings-ocr-model-dir"));
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12)
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(t!("settings-ocr-model-desc"));
                                                        });
                                                    let default_model_dir =
                                                        AppConfig::default_ocr_model_dir();
                                                    let ocr_dir_act = render_dir_picker_button(
                                                        ui,
                                                        &app.state
                                                            .settings_form
                                                            .ocr_model_dir_input,
                                                        default_model_dir.display(),
                                                        t!("settings-dir-button-hint"),
                                                        t!("action-reset"),
                                                        &icon_clear,
                                                    );
                                                    if ocr_dir_act.pick {
                                                        let start_dir = app
                                                            .state
                                                            .config
                                                            .ocr
                                                            .model_dir
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                default_model_dir.clone()
                                                            });
                                                        let mut dlg = FileDialog::open_folder()
                                                            .title(
                                                                t!("settings-ocr-model-dir")
                                                                    .to_string(),
                                                            );
                                                        if start_dir.exists() {
                                                            dlg = dlg.directory(start_dir);
                                                        }
                                                        ui.show_file_dialog(
                                                            OCR_MODEL_DIR_DIALOG_ID,
                                                            dlg,
                                                        );
                                                    }
                                                    if ocr_dir_act.open {
                                                        let dir = app
                                                            .state
                                                            .config
                                                            .ocr
                                                            .model_dir
                                                            .clone()
                                                            .filter(|p| !p.as_os_str().is_empty())
                                                            .unwrap_or(default_model_dir);
                                                        let _ = std::fs::create_dir_all(&dir);
                                                        seepui_platform::open_directory(&dir);
                                                    }
                                                    if ocr_dir_act.clear {
                                                        app.state
                                                            .settings_form
                                                            .ocr_model_dir_input
                                                            .clear();
                                                    }
                                                },
                                            );
                                        }
                                    }
                                }

                                if !matches!(
                                    app.state.settings_tab,
                                    SettingsTab::Capture | SettingsTab::History
                                ) {
                                    ui.container(Style::row().w_fill().pt(4).items_center().gap(8))
                                        .children(|ui| {
                                            if ui
                                                .button(t!("action-reset"))
                                                .icon(&icon_reset)
                                                .ghost()
                                                .small()
                                                .clicked()
                                            {
                                                should_reset = true;
                                            }
                                            ui.spacer();
                                        });
                                }
                            });
                        });
                    });
            });
        });

    if open_permission_settings {
        let _ = seepui_capture::platform::request_screen_capture_permission();
        seepui_platform::open_screen_capture_privacy_settings();
    }

    #[cfg(target_os = "macos")]
    if open_accessibility_settings {
        let _ = seepui_capture::platform::request_accessibility_permission();
    }

    if check_update_requested {
        app.start_update_check();
    }
    if let Some(url) = open_update_url {
        seepui_platform::open_url(&url);
    }
    if let Some(target) = download_requested {
        app.start_ocr_model_download(target, false);
    }

    if requested_capture {
        app.request_capture_from_settings(ui);
    }

    if let Some(id) = history_actions.copy_id {
        app.copy_history_entry(id);
    }
    if let Some(id) = history_actions.pin_id {
        app.pin_history_entry(id);
    }
    if let Some(id) = history_actions.delete_id {
        app.delete_history_entry(id);
    }
    if history_actions.open_root_folder {
        app.open_history_folder();
    }
    if history_actions.clear_all {
        app.clear_history();
    }

    if let Some(lang) = language_changed {
        apply_language(ui, &lang);
        app.refresh_tray_labels();
    }

    if should_reset {
        app.state.config = AppConfig::default();
        app.state.sync_settings_form_from_config();
        app.ocr_router().clear_cached_models();
        let _ = seepui_platform::set_autostart_enabled(app.state.config.launch_at_login);
        apply_language(ui, &app.state.config.language);
        app.refresh_tray_labels();
        persist_config(app);
        app.state.status_message = t!("status-settings-reset").to_string();
        app.wake_now();
    } else {
        if app.state.config.launch_at_login != prev_autostart {
            if let Err(err) =
                seepui_platform::set_autostart_enabled(app.state.config.launch_at_login)
            {
                app.state.config.launch_at_login = prev_autostart;
                app.state.status_message = t!("status-autostart-error", error = err).to_string();
            }
        }

        let form_changed = app.state.settings_form.save_dir_input != prev_save_dir
            || app.state.settings_form.ocr_model_dir_input != prev_ocr_model_dir;
        if form_changed {
            commit_form_to_config(app);
        }
        if app.state.config.ocr.backend != prev_config.ocr.backend
            || app.state.config.ocr.model_dir != prev_config.ocr.model_dir
        {
            app.ocr_router().clear_cached_models();
        }
        if app.state.config != prev_config {
            persist_config(app);
            app.wake_now();
        } else if app.state.settings_form.recording_hotkey != prev_recording {
            app.wake_now();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_history_tab(
    ui: &mut Ui<'_>,
    rows: &[HistoryRowData],
    bg_inner: Color,
    muted: Color,
    icon_copy: &Bitmap,
    icon_pin: &Bitmap,
    icon_folder: &Bitmap,
    icon_trash: &Bitmap,
    icon_trash_muted: &Bitmap,
    actions: &mut HistoryUiActions,
) {
    // Header bar: title + count badge + Open Folder + Clear All.
    ui.container(Style::row().w_fill().px(2).items_center().gap(8))
        .children(|ui| {
            ui.container(Style::row().items_center())
                .text_size(14)
                .children(|ui| {
                    ui.text(t!("history-section-title"));
                });
            ui.container(Style::row().px(8).py(2).rounded(10).items_center())
                .bg_surface()
                .bordered()
                .text_size(11.5)
                .text_color(muted)
                .children(|ui| {
                    ui.text(t!("history-count", count = rows.len()));
                });
            ui.spacer();
            if ui
                .button(t!("history-open-folder"))
                .icon(icon_folder)
                .outline()
                .small()
                .clicked()
            {
                actions.open_root_folder = true;
            }
            if !rows.is_empty()
                && ui
                    .button(t!("history-clear"))
                    .icon(icon_trash)
                    .ghost()
                    .small()
                    .clicked()
            {
                actions.clear_all = true;
            }
        });

    if rows.is_empty() {
        ui.container(
            Style::column()
                .w_fill()
                .p(28)
                .rounded(12)
                .items_center()
                .justify_center()
                .gap(6),
        )
        .bg_surface()
        .bordered()
        .text_size(13)
        .text_color(muted)
        .children(|ui| {
            ui.text(t!("history-empty"));
        });
    } else {
        for row in rows {
            let timestamp = format_epoch_ms(row.created_at_ms);
            let dims = format!("{} × {}", row.width, row.height);

            ui.container(
                Style::row()
                    .w_fill()
                    .p(12)
                    .rounded(12)
                    .items_center()
                    .gap(12),
            )
            .bg_surface()
            .bordered()
            .children(|ui| {
                // Aspect-preserving thumbnail frame.
                ui.container(
                    Style::row()
                        .w(120)
                        .h(72)
                        .rounded(8)
                        .items_center()
                        .justify_center()
                        .bg(bg_inner),
                )
                .bordered()
                .children(|ui| {
                    if let Some(bmp) = &row.thumb {
                        let bw = row.width.max(1) as f32;
                        let bh = row.height.max(1) as f32;
                        let scale = (114.0 / bw).min(66.0 / bh).min(2.0);
                        let draw_w = (bw * scale).max(1.0);
                        let draw_h = (bh * scale).max(1.0);
                        ui.image(bmp).size(draw_w, draw_h);
                    } else {
                        ui.container(Style::row().items_center().justify_center())
                            .text_size(11)
                            .text_color(muted)
                            .children(|ui| {
                                ui.text(t!("history-loading"));
                            });
                    }
                });

                // Metadata + quick action row.
                ui.container(Style::column().w_fill().gap(8))
                    .children(|ui| {
                        ui.container(Style::row().w_fill().items_center().gap(8))
                            .children(|ui| {
                                ui.container(Style::row().items_center())
                                    .text_size(12.5)
                                    .children(|ui| {
                                        ui.text(&timestamp);
                                    });
                                ui.spacer();
                                ui.container(Style::row().items_center())
                                    .text_size(11.5)
                                    .text_color(muted)
                                    .children(|ui| {
                                        ui.text(&dims);
                                    });
                            });

                        ui.container(Style::row().w_fill().items_center().gap(6))
                            .children(|ui| {
                                if ui
                                    .button(t!("action-copy"))
                                    .icon(icon_copy)
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    actions.copy_id = Some(row.id);
                                }
                                if ui
                                    .button(t!("action-pin"))
                                    .icon(icon_pin)
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    actions.pin_id = Some(row.id);
                                }
                                ui.spacer();
                                if ui
                                    .button(t!("history-delete"))
                                    .icon(icon_trash_muted)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(t!("history-delete"))
                                    .clicked()
                                {
                                    actions.delete_id = Some(row.id);
                                }
                            });
                    });
            });
        }
    }
}

fn render_section_header(ui: &mut Ui<'_>, title: impl std::fmt::Display) {
    ui.container(Style::row().w_fill().px(2).items_center())
        .text_size(14)
        .children(|ui| {
            ui.text(title);
        });
}

#[derive(Default)]
struct DirButtonAction {
    pick: bool,
    open: bool,
    clear: bool,
}

fn render_dir_picker_button(
    ui: &mut Ui<'_>,
    value: &str,
    placeholder: impl std::fmt::Display,
    tooltip: impl std::fmt::Display,
    clear_tooltip: impl std::fmt::Display,
    icon_clear: &Bitmap,
) -> DirButtonAction {
    let mut act = DirButtonAction::default();
    let trimmed = value.trim();
    let label = if trimmed.is_empty() {
        placeholder.to_string()
    } else {
        trimmed.to_owned()
    };

    ui.container(Style::row().w_fill().items_center().gap(6))
        .children(|ui| {
            let resp = ui
                .button(&label)
                .outline()
                .w_fill()
                .tooltip(tooltip)
                .response();
            if resp.clicked() {
                act.pick = true;
            }
            if resp.secondary_clicked() {
                act.open = true;
            }
            if !trimmed.is_empty() {
                let clear_tip = clear_tooltip.to_string();
                if ui
                    .button(&clear_tip)
                    .icon(icon_clear)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(&clear_tip)
                    .clicked()
                {
                    act.clear = true;
                }
            }
        });
    act
}

fn render_switch_with_desc(
    ui: &mut Ui<'_>,
    value: &mut bool,
    label: impl std::fmt::Display,
    desc: impl std::fmt::Display,
    muted: Color,
) {
    ui.container(Style::column().w_fill().gap(3))
        .children(|ui| {
            ui.switch(value, label);
            ui.container(Style::row().w_fill())
                .text_size(12)
                .text_color(muted)
                .children(|ui| {
                    ui.text(desc);
                });
        });
}

/// Custom title bar rendered on Windows and Linux (frameless window with drag region and window action buttons).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn render_custom_title_bar(app: &mut SeePuiApp, ui: &mut Ui<'_>, height: f32, fg: cpui::Color) {
    let icon_min = app.icons.get(LucideIcon::Minus, fg);
    let icon_max = app.icons.get(LucideIcon::Square, fg);
    let icon_restore = app.icons.get(LucideIcon::Copy, fg);
    let icon_close = app.icons.get(LucideIcon::X, fg);
    let maximized = ui.window_maximized();

    ui.container(Style::row().w_fill().h(height).px(12).items_center().gap(4))
        .drag_window()
        .children(|ui| {
            ui.text(t!("app-title"));
            ui.spacer();

            if ui
                .button(t!("window-minimize"))
                .icon(&icon_min)
                .icon_only()
                .ghost()
                .small()
                .tooltip(t!("window-minimize"))
                .clicked()
            {
                ui.minimize_window();
            }

            let (max_label, max_icon) = if maximized {
                (t!("window-restore").to_string(), &icon_restore)
            } else {
                (t!("window-maximize").to_string(), &icon_max)
            };
            if ui
                .button(&max_label)
                .icon(max_icon)
                .icon_only()
                .ghost()
                .small()
                .tooltip(&max_label)
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }

            if ui
                .button(t!("action-close"))
                .icon(&icon_close)
                .icon_only()
                .ghost()
                .small()
                .tooltip(t!("action-close"))
                .clicked()
            {
                app.clear_history_thumbs();
                app.notify_foreground_window_closed();
                ui.close_window();
            }
        });
    ui.separator();
}

fn render_hotkey_row(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    spec: &mut String,
    active_recording: &mut Option<HotkeyField>,
    field: HotkeyField,
    allow_single_key: bool,
) {
    let mut is_recording = *active_recording == Some(field);
    ui.container(Style::row().w_fill().items_center().gap(12))
        .children(|ui| {
            ui.text(label);
            ui.spacer();
            if allow_single_key {
                render_tool_shortcut_recorder(ui, spec, &mut is_recording);
            } else {
                render_shortcut_recorder(ui, spec, &mut is_recording);
            }
        });
    if is_recording {
        *active_recording = Some(field);
    } else if *active_recording == Some(field) {
        *active_recording = None;
    }
}

fn commit_form_to_config(app: &mut SeePuiApp) {
    let form = &app.state.settings_form;
    let cfg = &mut app.state.config;

    let save_dir = form.save_dir_input.trim();
    cfg.default_save_dir = if save_dir.is_empty() {
        None
    } else {
        Some(PathBuf::from(save_dir))
    };

    let model_dir = form.ocr_model_dir_input.trim();
    cfg.ocr.model_dir = if model_dir.is_empty() {
        None
    } else {
        Some(PathBuf::from(model_dir))
    };
}

fn persist_config(app: &mut SeePuiApp) {
    let path = AppConfig::default_path();
    if let Err(err) = app.state.config.save_to(&path) {
        app.state.status_message =
            t!("status-settings-save-failed", error = err.to_string()).to_string();
    }
}

/// Renders the dedicated Code Image settings tab: typography, theme selection, and per-token
/// color overrides (defaults to the GitHub Dark highlighter theme).
fn render_code_image_tab(
    ui: &mut Ui<'_>,
    cfg: &mut seepui_core::CodeImageConfig,
    muted: Color,
) {
    use seepui_codeimage::{CodeTheme, Palette};

    let to_cpui = |c: seepui_core::RgbaColor| Color {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: 1.0,
    };
    let from_cpui = |c: Color| {
        seepui_core::RgbaColor::rgb(
            (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    };

    render_section_header(ui, t!("settings-code-image-font-section"));

    ui.container(Style::column().w_fill().p(14).rounded(12).gap(12))
        .bg_surface()
        .bordered()
        .children(|ui| {
            // Monospaced font family picker (System mono + installed monospaced families).
            let mono_families = seepui_codeimage::installed_monospace_families();
            let mut font_options: Vec<(String, String)> =
                vec![(String::new(), t!("settings-code-image-font-default").to_string())];
            for family in mono_families {
                font_options.push((family.clone(), family.clone()));
            }
            if !cfg.font_family.is_empty()
                && !mono_families.iter().any(|f| f == &cfg.font_family)
            {
                font_options.push((cfg.font_family.clone(), cfg.font_family.clone()));
            }
            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.text(t!("settings-code-image-font"));
                    ui.spacer();
                    ui.combobox(&mut cfg.font_family, &font_options).w(220);
                });


            ui.separator();

            render_switch_with_desc(
                ui,
                &mut cfg.line_numbers,
                t!("settings-code-image-line-numbers"),
                t!("settings-code-image-line-numbers-desc"),
                muted,
            );
        });

    render_section_header(ui, t!("settings-code-image-theme-section"));

    ui.container(Style::column().w_fill().p(14).rounded(12).gap(12))
        .bg_surface()
        .bordered()
        .children(|ui| {
            let theme_options: Vec<(String, String)> = CodeTheme::ALL
                .iter()
                .map(|t| (t.id().to_string(), t.display_name().to_string()))
                .collect();
            let mut theme_id = CodeTheme::parse(&cfg.theme).id().to_string();
            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.text(t!("settings-code-image-theme"));
                    ui.spacer();
                    ui.select(&mut theme_id, &theme_options);
                });
            cfg.theme = theme_id;
        });

    render_section_header(ui, t!("settings-code-image-colors-section"));

    ui.container(Style::column().w_fill().p(14).rounded(12).gap(10))
        .bg_surface()
        .bordered()
        .children(|ui| {
            ui.container(Style::row().w_fill())
                .text_size(12)
                .text_color(muted)
                .children(|ui| {
                    ui.text(t!("settings-code-image-colors-desc"));
                });

            let base = Palette::for_theme(CodeTheme::parse(&cfg.theme));
            let rows: [(&str, &mut String, seepui_core::RgbaColor); 13] = [
                (
                    "settings-code-image-color-background",
                    &mut cfg.colors.background,
                    base.background,
                ),
                (
                    "settings-code-image-color-title-bar",
                    &mut cfg.colors.title_bar,
                    base.title_bar,
                ),
                (
                    "settings-code-image-color-text",
                    &mut cfg.colors.text,
                    base.text,
                ),
                (
                    "settings-code-image-color-keyword",
                    &mut cfg.colors.keyword,
                    base.keyword,
                ),
                (
                    "settings-code-image-color-type",
                    &mut cfg.colors.type_color,
                    base.type_color,
                ),
                (
                    "settings-code-image-color-constant",
                    &mut cfg.colors.constant,
                    base.constant,
                ),
                (
                    "settings-code-image-color-string",
                    &mut cfg.colors.string,
                    base.string,
                ),
                (
                    "settings-code-image-color-number",
                    &mut cfg.colors.number,
                    base.number,
                ),
                (
                    "settings-code-image-color-comment",
                    &mut cfg.colors.comment,
                    base.comment,
                ),
                (
                    "settings-code-image-color-function",
                    &mut cfg.colors.function,
                    base.function,
                ),
                (
                    "settings-code-image-color-property",
                    &mut cfg.colors.property,
                    base.property,
                ),
                (
                    "settings-code-image-color-operator",
                    &mut cfg.colors.operator,
                    base.operator,
                ),
                (
                    "settings-code-image-color-attribute",
                    &mut cfg.colors.attribute,
                    base.attribute,
                ),
            ];
            for (label_key, slot, fallback) in rows {
                let current = Palette::parse_hex(slot).unwrap_or(fallback);
                let mut cpui_color = to_cpui(current);
                ui.container(Style::row().w_fill().items_center().gap(12))
                    .children(|ui| {
                        ui.text(t!(label_key));
                        ui.spacer();
                        if ui.color_picker(&mut cpui_color).changed() {
                            *slot = Palette::hex_string(from_cpui(cpui_color));
                        }
                    });
            }

            ui.separator();
            if ui
                .button(t!("settings-code-image-colors-reset"))
                .ghost()
                .small()
                .clicked()
            {
                cfg.colors = seepui_core::CodeImageColors::default();
            }
        });
}
