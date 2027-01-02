use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Bitmap, Color, FileDialog, FileDialogOutcome, Rect, Style, Ui, t};
use seepui_core::{AppConfig, ScreenshotFormat, TrayClickAction};
use seepui_ocr::{OcrBackendPreference, OcrDownloadTarget};

use crate::app::{SeePuiApp, format_epoch_ms};
use crate::i18n::{LANG_SYSTEM, SUPPORTED_LANGUAGES, apply_language};
use crate::icons::LucideIcon;
use crate::shortcut_ui::{
    render_keycaps, render_shortcut_recorder, render_tool_shortcut_recorder, shortcut_triggered,
};
use crate::state::{FilePickerTarget, HotkeyField, SettingsTab, UpdateStatus};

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
    let icon_toolbar = app.icons.get(LucideIcon::SquareScissors, fg);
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
    let mut install_update_requested = false;
    let mut cancel_update_requested = false;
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
    if app.state.settings_tab != SettingsTab::CodeImage {
        app.release_code_image_preview();
    }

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
    // When the OS has no native file dialog backend (e.g. minimal Linux without portal/zenity),
    // automatically open SeePUI's built-in CPUI folder picker.
    match ui.file_dialog_outcome(SAVE_DIR_DIALOG_ID) {
        Some(FileDialogOutcome::Chosen(paths)) => {
            if let Some(dir) = paths.first() {
                app.state.settings_form.save_dir_input = dir.display().to_string();
            }
        }
        Some(FileDialogOutcome::Unavailable) => {
            let start_dir = app
                .state
                .config
                .default_save_dir
                .clone()
                .filter(|p| p.is_dir());
            app.open_fallback_folder_picker(
                ui,
                FilePickerTarget::SettingsSaveDir,
                t!("settings-save-dir").to_string(),
                start_dir,
            );
        }
        _ => {}
    }
    match ui.file_dialog_outcome(OCR_MODEL_DIR_DIALOG_ID) {
        Some(FileDialogOutcome::Chosen(paths)) => {
            if let Some(dir) = paths.first() {
                app.state.settings_form.ocr_model_dir_input = dir.display().to_string();
            }
        }
        Some(FileDialogOutcome::Unavailable) => {
            let start_dir = app
                .state
                .config
                .ocr
                .model_dir
                .clone()
                .filter(|p| p.is_dir())
                .or_else(|| {
                    let dir = AppConfig::default_ocr_model_dir();
                    dir.is_dir().then_some(dir)
                });
            app.open_fallback_folder_picker(
                ui,
                FilePickerTarget::SettingsOcrModelDir,
                t!("settings-ocr-model-dir").to_string(),
                start_dir,
            );
        }
        _ => {}
    }

    if app.state.update_status.is_busy() {
        ui.request_repaint_after(Duration::from_millis(120));
    }

    if app
        .state
        .ocr_download
        .as_ref()
        .is_some_and(|d| d.in_progress)
    {
        ui.request_repaint_after(Duration::from_millis(120));
    }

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
                        let brand_size = theme.font_size + 2.0;
                        let brand_icon = app.icons.brand((brand_size * 2.0).round() as u32);
                        #[cfg(target_os = "macos")]
                        let brand_row = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .px(8)
                                    .pt(8)
                                    .pb(4)
                                    .gap(8)
                                    .items_center(),
                            )
                            .font_bold();
                        #[cfg(not(target_os = "macos"))]
                        let brand_row = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(drag_bar_h)
                                    .px(8)
                                    .gap(8)
                                    .items_center(),
                            )
                            .drag_window()
                            .font_bold();
                        brand_row.children(|ui| {
                            ui.image(&brand_icon).size(brand_size, brand_size);
                            ui.text(t!("app-title")).text_size(theme.font_size);
                        });
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Capture,
                                    t!("settings-tab-capture"),
                                )
                                .icon(&icon_capture);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Hotkeys,
                                    t!("settings-tab-hotkeys"),
                                )
                                .icon(&icon_hotkeys);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::Toolbar,
                                    t!("settings-tab-toolbar"),
                                )
                                .icon(&icon_toolbar);
                                ui.sidebar_item(
                                    &mut app.state.settings_tab,
                                    SettingsTab::CodeImage,
                                    t!("settings-tab-code-image"),
                                )
                                .icon(&icon_code_image);
                                if seepui_ocr::OCR_AVAILABLE {
                                    ui.sidebar_item(
                                        &mut app.state.settings_tab,
                                        SettingsTab::Ocr,
                                        t!("settings-tab-ocr"),
                                    )
                                    .icon(&icon_ocr);
                                }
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
                        #[cfg(not(target_os = "macos"))]
                        render_window_action_bar(app, ui, drag_bar_h, fg);

                        let content_style = Style::column().w_fill().px(22).pb(20).gap(14);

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

                                        render_section_header(ui, t!("settings-tray-section"));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(12),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let tray_action_options: Vec<(String, String)> =
                                                TrayClickAction::ALL
                                                    .iter()
                                                    .map(|&action| {
                                                        (
                                                            action.as_str().to_owned(),
                                                            tray_click_action_label(action),
                                                        )
                                                    })
                                                    .collect();

                                            let mut left_str =
                                                app.state.config.tray.left_click.as_str().to_owned();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(|ui| {
                                                ui.text(t!("settings-tray-left-click"));
                                                ui.spacer();
                                                ui.select(&mut left_str, &tray_action_options);
                                            });
                                            app.state.config.tray.left_click =
                                                TrayClickAction::parse(&left_str);

                                            ui.separator();

                                            let mut right_str = app
                                                .state
                                                .config
                                                .tray
                                                .right_click
                                                .as_str()
                                                .to_owned();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(|ui| {
                                                ui.text(t!("settings-tray-right-click"));
                                                ui.spacer();
                                                ui.select(&mut right_str, &tray_action_options);
                                            });
                                            app.state.config.tray.right_click =
                                                TrayClickAction::parse(&right_str);
                                        });

                                        render_section_header(ui, t!("settings-update-section"));

                                        ui.container(
                                            Style::column().w_fill().p(14).rounded(12).gap(10),
                                        )
                                        .bg_surface()
                                        .bordered()
                                        .children(|ui| {
                                            let update_busy = app.state.update_status.is_busy();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(|ui| {
                                                ui.text(t!(
                                                    "settings-update-current",
                                                    version = env!("CARGO_PKG_VERSION")
                                                ));
                                                ui.spacer();
                                                if !update_busy
                                                    && ui
                                                        .button(t!("settings-update-check"))
                                                        .small()
                                                        .clicked()
                                                {
                                                    check_update_requested = true;
                                                }
                                            });

                                            match &app.state.update_status {
                                                UpdateStatus::Idle => {}
                                                UpdateStatus::Checking => {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12)
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(t!("settings-update-checking"));
                                                        });
                                                }
                                                UpdateStatus::UpToDate => {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12)
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(t!(
                                                                "settings-update-up-to-date"
                                                            ));
                                                        });
                                                }
                                                UpdateStatus::Available {
                                                    release,
                                                    can_self_update,
                                                } => {
                                                    let mut label = t!(
                                                        "settings-update-available",
                                                        version = release.version.clone()
                                                    )
                                                    .to_string();
                                                    if let Some(asset) = release.asset.as_ref()
                                                        && asset.size > 0
                                                    {
                                                        label.push_str(&format!(
                                                            " ({:.1} MB)",
                                                            asset.size as f64 / 1_048_576.0
                                                        ));
                                                    }
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(8),
                                                    )
                                                    .text_size(12)
                                                    .text_color(muted)
                                                    .children(|ui| {
                                                        ui.text(label);
                                                        ui.spacer();
                                                        if *can_self_update {
                                                            if ui
                                                                .button(t!(
                                                                    "settings-update-release-page"
                                                                ))
                                                                .small()
                                                                .outline()
                                                                .clicked()
                                                            {
                                                                open_update_url =
                                                                    Some(release.url.clone());
                                                            }
                                                            if ui
                                                                .button(t!(
                                                                    "settings-update-install"
                                                                ))
                                                                .small()
                                                                .primary()
                                                                .clicked()
                                                            {
                                                                install_update_requested = true;
                                                            }
                                                        } else if ui
                                                            .button(t!("settings-update-download"))
                                                            .small()
                                                            .clicked()
                                                        {
                                                            open_update_url =
                                                                Some(release.url.clone());
                                                        }
                                                    });
                                                }
                                                UpdateStatus::Downloading {
                                                    downloaded_bytes,
                                                    total_bytes,
                                                    ..
                                                } => {
                                                    let frac =
                                                        app.state.update_status.download_fraction();
                                                    let pct = (frac * 100.0).round() as u32;
                                                    let size_note = match total_bytes {
                                                        Some(tot) if *tot > 0 => format!(
                                                            "{pct}% ({:.1}/{:.1} MB)",
                                                            *downloaded_bytes as f64 / 1_048_576.0,
                                                            *tot as f64 / 1_048_576.0
                                                        ),
                                                        _ if *downloaded_bytes > 0 => format!(
                                                            "{:.1} MB",
                                                            *downloaded_bytes as f64 / 1_048_576.0
                                                        ),
                                                        _ => String::new(),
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
                                                        ui.text(t!("settings-update-downloading"));
                                                        ui.spacer();
                                                        if !size_note.is_empty() {
                                                            ui.text(size_note);
                                                        }
                                                        if ui
                                                            .button(t!("settings-update-cancel"))
                                                            .small()
                                                            .outline()
                                                            .clicked()
                                                        {
                                                            cancel_update_requested = true;
                                                        }
                                                    });

                                                    let bar_w = 420.0_f32;
                                                    let fill_w = (bar_w * frac).max(6.0);
                                                    ui.canvas(bar_w as u32, 6).paint(|p| {
                                                        p.rounded(
                                                            cpui::Rect::new(0.0, 0.0, bar_w, 6.0),
                                                            3.0,
                                                            Color::hex(0x334155).alpha(0.35),
                                                        );
                                                        p.rounded(
                                                            cpui::Rect::new(0.0, 0.0, fill_w, 6.0),
                                                            3.0,
                                                            accent,
                                                        );
                                                    });
                                                }
                                                UpdateStatus::Installing { .. } => {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12)
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(t!(
                                                                "settings-update-installing"
                                                            ));
                                                        });
                                                }
                                                UpdateStatus::Restarting { .. } => {
                                                    ui.container(Style::row().w_fill())
                                                        .text_size(12)
                                                        .text_color(accent)
                                                        .children(|ui| {
                                                            ui.text(t!(
                                                                "settings-update-restarting"
                                                            ));
                                                        });
                                                }
                                                UpdateStatus::Failed {
                                                    error,
                                                    release,
                                                    can_self_update,
                                                } => {
                                                    let msg = if release.is_some() {
                                                        t!(
                                                            "settings-update-install-failed",
                                                            error = error.clone()
                                                        )
                                                        .to_string()
                                                    } else {
                                                        t!(
                                                            "settings-update-failed",
                                                            error = error.clone()
                                                        )
                                                        .to_string()
                                                    };
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(8),
                                                    )
                                                    .text_size(12)
                                                    .text_color(Color::hex(0xf59e0b))
                                                    .children(|ui| {
                                                        ui.text(msg);
                                                        if let Some(rel) = release.as_ref() {
                                                            ui.spacer();
                                                            if ui
                                                                .button(t!(
                                                                    "settings-update-download"
                                                                ))
                                                                .small()
                                                                .outline()
                                                                .clicked()
                                                            {
                                                                open_update_url =
                                                                    Some(rel.url.clone());
                                                            }
                                                            if *can_self_update
                                                                && ui
                                                                    .button(t!(
                                                                        "settings-update-retry"
                                                                    ))
                                                                    .small()
                                                                    .clicked()
                                                            {
                                                                install_update_requested = true;
                                                            }
                                                        }
                                                    });
                                                }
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
                                            let mut fmt_str =
                                                app.state.config.image_format.as_str().to_owned();
                                            ui.container(
                                                Style::row().w_fill().items_center().gap(12),
                                            )
                                            .children(
                                                |ui| {
                                                    ui.text(t!("settings-save-format"));
                                                    ui.spacer();
                                                    ui.select(&mut fmt_str, &format_options);
                                                },
                                            );
                                            app.state.config.image_format =
                                                ScreenshotFormat::parse(&fmt_str);

                                            let show_jpeg_quality = app.state.config.image_format
                                                == ScreenshotFormat::Jpeg;
                                            render_presence_section(
                                                ui,
                                                "save-jpeg-quality-presence",
                                                "save-jpeg-quality-h",
                                                show_jpeg_quality,
                                                10.0,
                                                |ui| {
                                                    ui.separator();
                                                    let quality_options: Vec<(String, String)> =
                                                        [80u8, 85, 90, 92, 95, 100]
                                                            .iter()
                                                            .map(|q| {
                                                                (q.to_string(), format!("{q}%"))
                                                            })
                                                            .collect();
                                                    let mut q_str = app
                                                        .state
                                                        .config
                                                        .jpeg_quality
                                                        .to_string();
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(12),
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
                                                },
                                            );

                                            let show_hdr = app.state.config.image_format
                                                == ScreenshotFormat::Png;
                                            render_presence_section(
                                                ui,
                                                "save-hdr-presence",
                                                "save-hdr-h",
                                                show_hdr,
                                                10.0,
                                                |ui| {
                                                    ui.separator();
                                                    render_switch_with_desc(
                                                        ui,
                                                        &mut app.state.config.capture_hdr,
                                                        t!("settings-capture-hdr"),
                                                        t!("settings-capture-hdr-desc"),
                                                        muted,
                                                    );
                                                },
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
                                                t!("settings-hotkey-capture-fullscreen"),
                                                &mut app.state.config.hotkeys.capture_fullscreen,
                                                &mut app.state.settings_form.recording_hotkey,
                                                HotkeyField::CaptureFullscreen,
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
                                                t!("tool-eraser"),
                                                &mut tools.eraser,
                                                rec,
                                                HotkeyField::ToolEraser,
                                                true,
                                            );
                                            if seepui_ocr::OCR_AVAILABLE {
                                                ui.separator();
                                                render_hotkey_row(
                                                    ui,
                                                    t!("action-ocr"),
                                                    &mut tools.ocr,
                                                    rec,
                                                    HotkeyField::ToolOcr,
                                                    true,
                                                );
                                            }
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
                                    SettingsTab::Toolbar => {
                                        render_toolbar_tab(ui, app, muted);
                                    }
                                    SettingsTab::CodeImage => {
                                        let preview_box = render_code_image_tab(
                                            ui,
                                            &mut app.state.config.code_image,
                                            &app.state.code_image_preview,
                                            &app.state.config.language,
                                            muted,
                                        );
                                        if let Some(wait) =
                                            app.refresh_code_image_preview(preview_box)
                                        {
                                            ui.request_repaint_after(wait);
                                        }
                                    }
                                    SettingsTab::Ocr if seepui_ocr::OCR_AVAILABLE => {
                                        render_section_header(
                                            ui,
                                            t!("settings-ocr-engine-section"),
                                        );

                                        // Fall back to `auto` when the persisted engine is not
                                        // compiled into this build (e.g. `--no-default-features`).
                                        let effective_pref = OcrBackendPreference::parse(
                                            &app.state.config.ocr.backend,
                                        )
                                        .effective();
                                        let effective_backend = match effective_pref {
                                            OcrBackendPreference::AppleVision => "apple_vision",
                                            OcrBackendPreference::WindowsOcr => "windows_ocr",
                                            OcrBackendPreference::PureRustModel => "pure_rust",
                                            OcrBackendPreference::FrankenOcr => "franken_ocr",
                                            OcrBackendPreference::Auto => "auto",
                                        };
                                        if app.state.config.ocr.backend != effective_backend {
                                            app.state.config.ocr.backend =
                                                effective_backend.to_owned();
                                        }

                                        let mut ocr_backends = vec![(
                                            "auto".to_owned(),
                                            t!("settings-ocr-backend-auto").to_string(),
                                        )];
                                        #[cfg(target_os = "macos")]
                                        ocr_backends.push((
                                            "apple_vision".to_owned(),
                                            t!("settings-ocr-backend-apple").to_string(),
                                        ));
                                        #[cfg(target_os = "windows")]
                                        ocr_backends.push((
                                            "windows_ocr".to_owned(),
                                            t!("settings-ocr-backend-windows").to_string(),
                                        ));
                                        if seepui_ocr::PURE_RUST_OCR_ENABLED {
                                            ocr_backends.push((
                                                "pure_rust".to_owned(),
                                                t!("settings-ocr-backend-rust").to_string(),
                                            ));
                                        }
                                        if seepui_ocr::FRANKEN_OCR_ENABLED {
                                            ocr_backends.push((
                                                "franken_ocr".to_owned(),
                                                t!("settings-ocr-backend-franken").to_string(),
                                            ));
                                        }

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
                                        )
                                        .effective();
                                        let show_model_card = (seepui_ocr::PURE_RUST_OCR_ENABLED
                                            && pref == OcrBackendPreference::PureRustModel)
                                            || (seepui_ocr::FRANKEN_OCR_ENABLED
                                                && pref == OcrBackendPreference::FrankenOcr)
                                            || (cfg!(not(any(
                                                target_os = "macos",
                                                target_os = "windows"
                                            )))
                                                && (seepui_ocr::PURE_RUST_OCR_ENABLED
                                                    || seepui_ocr::FRANKEN_OCR_ENABLED)
                                                && pref == OcrBackendPreference::Auto);

                                        // The model card (and its section title) expands when the user picks an
                                        // engine that needs local models, pushing the content below down; it
                                        // collapses again when switching back. Modelled on Winc's `Presence`
                                        // animation: height eases out while content fades in near the end,
                                        // and on exit the content fades out before the height collapses.
                                        let (
                                            model_share,
                                            model_opacity,
                                            model_visible,
                                            model_moving,
                                        ) = ui.local_mut(
                                            "ocr-model-presence",
                                            SectionPresence::default,
                                            |p| p.frame(show_model_card, Instant::now()),
                                        );
                                        if model_moving {
                                            ui.request_repaint();
                                        }
                                        // Kept declared each frame so the measured height survives while
                                        // the card is hidden.
                                        let full_h: f32 = ui.local("ocr-model-card-h", || 0.0_f32);
                                        if model_visible {
                                            if show_model_card && full_h <= 0.0 {
                                                ui.request_repaint();
                                            }
                                            let share = model_share.clamp(0.0, 1.0);
                                            let clipped = share < 0.999 || model_opacity < 0.999;
                                            let mut outer = Style::column().w_fill().gap(14);
                                            if clipped {
                                                // The negative top margin cancels the parent's column gap as
                                                // the height collapses, so nothing jumps at the end.
                                                outer = outer
                                                    .mt(-14.0 * (1.0 - share))
                                                    .h((full_h * share).max(0.0))
                                                    .overflow_hidden()
                                                    .opacity(model_opacity.clamp(0.0, 1.0));
                                            }
                                            let (inner_resp, _) =
                                                ui.container(outer).children_with_response(|ui| {
                                                    let (_, inner_resp) = ui
                                                        .container(
                                                            Style::column().w_fill().gap(14),
                                                        )
                                                        .children_with_response(|ui| {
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
                                                        });
                                                    inner_resp
                                                });
                                            let measured = inner_resp.rect().h;
                                            if measured > 0.0 {
                                                ui.local_mut(
                                                    "ocr-model-card-h",
                                                    || 0.0_f32,
                                                    |h| *h = measured,
                                                );
                                            }
                                        }
                                    }
                                    SettingsTab::Ocr => {}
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
    if install_update_requested {
        app.start_update_install();
    }
    if cancel_update_requested {
        app.cancel_update_install();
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
        app.refresh_tray_click_config();
        persist_config(app);
        app.state.status_message = t!("status-settings-reset").to_string();
        app.wake_now();
    } else {
        if app.state.config.launch_at_login != prev_autostart
            && let Err(err) =
                seepui_platform::set_autostart_enabled(app.state.config.launch_at_login)
            {
                app.state.config.launch_at_login = prev_autostart;
                app.state.status_message = t!("status-autostart-error", error = err).to_string();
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
        if app.state.config.tray != prev_config.tray {
            app.refresh_tray_click_config();
        }
        if app.state.config != prev_config {
            persist_config(app);
            app.wake_now();
        } else if app.state.settings_form.recording_hotkey != prev_recording {
            app.wake_now();
        }
    }
}

fn tray_click_action_label(action: TrayClickAction) -> String {
    match action {
        TrayClickAction::OpenMenu => t!("settings-tray-action-menu").to_string(),
        TrayClickAction::Capture => t!("menu-capture").to_string(),
        TrayClickAction::PinFromClipboard => t!("menu-pin-clipboard").to_string(),
        TrayClickAction::CodeImageFromClipboard => t!("menu-code-image").to_string(),
        TrayClickAction::OpenHistory => t!("menu-history").to_string(),
        TrayClickAction::OpenSettings => t!("menu-settings").to_string(),
        TrayClickAction::OpenAbout => t!("menu-about").to_string(),
        TrayClickAction::Quit => t!("menu-quit").to_string(),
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

/// Frameless top-right window action strip rendered on Windows and Linux inside the content pane
/// (no title text and no horizontal separator, mirroring macOS's integrated sidebar layout).
/// All three ghost buttons share identical square dimensions and identical 10x10px optical glyph bounds.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn render_window_action_bar(app: &mut SeePuiApp, ui: &mut Ui<'_>, height: f32, fg: cpui::Color) {
    /// Identical square size (width == height) for all three ghost action buttons.
    const BTN_SIZE: u32 = 28;
    /// Identical optical bounding box (10x10px) shared by minimize, maximize, restore, and close.
    const GLYPH_HALF: f32 = 5.0;
    const STROKE: f32 = 1.4;

    let maximized = ui.window_maximized();
    let theme = ui.theme();
    let radius = theme.radius;
    let hover_bg = theme.muted;
    let press_bg = hover_bg.mix(fg, 0.06);
    let min_label = t!("window-minimize").to_string();
    let max_label = if maximized {
        t!("window-restore").to_string()
    } else {
        t!("window-maximize").to_string()
    };
    let close_label = t!("action-close").to_string();

    ui.container(Style::row().w_fill().h(height).pr(10).items_center().gap(4))
        .drag_window()
        .children(|ui| {
            ui.spacer();

            // Minimize button (28x28 square ghost pill, 10px wide bar)
            let min_resp = ui
                .canvas(BTN_SIZE, BTN_SIZE)
                .aria_role(cpui::accesskit::Role::Button)
                .aria_label(&min_label)
                .paint(move |p| {
                    let (w, h) = p.size();
                    if p.response().pressed() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, press_bg);
                    } else if p.response().hovered() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, hover_bg);
                    }
                    let (cx, cy) = ((w * 0.5).round(), (h * 0.5).round());
                    p.line((cx - GLYPH_HALF, cy), (cx + GLYPH_HALF, cy), STROKE, fg);
                });
            if min_resp.clicked() {
                ui.minimize_window();
            }

            // Maximize / Restore button (28x28 square ghost pill, 10x10px square / twin squares)
            let max_resp = ui
                .canvas(BTN_SIZE, BTN_SIZE)
                .aria_role(cpui::accesskit::Role::Button)
                .aria_label(&max_label)
                .paint(move |p| {
                    let (w, h) = p.size();
                    if p.response().pressed() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, press_bg);
                    } else if p.response().hovered() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, hover_bg);
                    }
                    let (cx, cy) = ((w * 0.5).round(), (h * 0.5).round());
                    let (x0, y0) = (cx - GLYPH_HALF, cy - GLYPH_HALF);
                    let (x1, y1) = (cx + GLYPH_HALF, cy + GLYPH_HALF);
                    if maximized {
                        // Back square upper-right arms (spans x0+2..x1, y0..y1-2)
                        p.line((x0 + 2.0, y0), (x1, y0), STROKE, fg);
                        p.line((x1, y0), (x1, y1 - 2.0), STROKE, fg);
                        // Front square (spans x0..x1-2, y0+2..y1)
                        p.line((x0, y0 + 2.0), (x1 - 2.0, y0 + 2.0), STROKE, fg);
                        p.line((x1 - 2.0, y0 + 2.0), (x1 - 2.0, y1), STROKE, fg);
                        p.line((x1 - 2.0, y1), (x0, y1), STROKE, fg);
                        p.line((x0, y1), (x0, y0 + 2.0), STROKE, fg);
                    } else {
                        p.line((x0, y0), (x1, y0), STROKE, fg);
                        p.line((x1, y0), (x1, y1), STROKE, fg);
                        p.line((x1, y1), (x0, y1), STROKE, fg);
                        p.line((x0, y1), (x0, y0), STROKE, fg);
                    }
                });
            if max_resp.clicked() {
                ui.set_window_maximized(!maximized);
            }

            // Close button (28x28 square ghost pill, 10x10px X)
            let close_resp = ui
                .canvas(BTN_SIZE, BTN_SIZE)
                .aria_role(cpui::accesskit::Role::Button)
                .aria_label(&close_label)
                .paint(move |p| {
                    let (w, h) = p.size();
                    if p.response().pressed() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, press_bg);
                    } else if p.response().hovered() {
                        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), radius, hover_bg);
                    }
                    let (cx, cy) = ((w * 0.5).round(), (h * 0.5).round());
                    p.line(
                        (cx - GLYPH_HALF, cy - GLYPH_HALF),
                        (cx + GLYPH_HALF, cy + GLYPH_HALF),
                        STROKE,
                        fg,
                    );
                    p.line(
                        (cx - GLYPH_HALF, cy + GLYPH_HALF),
                        (cx + GLYPH_HALF, cy - GLYPH_HALF),
                        STROKE,
                        fg,
                    );
                });
            if close_resp.clicked() {
                app.release_settings_caches();
                app.notify_foreground_window_closed();
                ui.close_window();
            }
        });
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
/// Winc-style presence animation for a settings section that appears/disappears as a whole.
///
/// Like Winc's `Presence`, appearing expands the section's height with an ease-out curve while its
/// content fades in near the end of the expansion; disappearing first fades the content out in
/// place, then collapses the height. Neighbours below are pushed down/pulled up by the changing
/// height. The first frame only records the state so opening the tab shows the settled result.
#[derive(Default)]
struct SectionPresence {
    primed: bool,
    shown: bool,
    /// Height share transition: `(start, duration, from_share)`.
    height: Option<(Instant, Duration, f32)>,
    /// Exit fade: `(start, duration, from_opacity)`.
    fade: Option<(Instant, Duration, f32)>,
}

impl SectionPresence {
    /// Time for the height to expand when the section appears.
    const EXPAND: Duration = Duration::from_millis(240);
    /// Time for the height to collapse and the content to fade out when it disappears.
    const COLLAPSE: Duration = Duration::from_millis(240);
    /// Share range over which content fades in while the section expands.
    const REVEAL_FROM: f32 = 0.05;
    const REVEAL_TO: f32 = 0.95;

    fn ease_out(t: f32) -> f32 {
        1.0 - (1.0 - t).powi(3)
    }

    fn stage(t: f32, start: f32, end: f32) -> f32 {
        let x = ((t - start) / (end - start)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    fn progress(start: Instant, duration: Duration, now: Instant) -> f32 {
        (now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32())
            .clamp(0.0, 1.0)
    }

    fn share_at(&self, now: Instant) -> f32 {
        let target = if self.shown { 1.0 } else { 0.0 };
        match self.height {
            Some((start, duration, from)) => {
                from + (target - from) * Self::ease_out(Self::progress(start, duration, now))
            }
            None => target,
        }
    }

    fn opacity_at(&self, shown: bool, share: f32, now: Instant) -> f32 {
        let reveal = Self::stage(share, Self::REVEAL_FROM, Self::REVEAL_TO);
        let base = if shown { reveal } else { 0.0 };
        match self.fade {
            Some((start, duration, from)) => {
                from * (1.0 - Self::stage(Self::progress(start, duration, now), 0.0, 1.0))
            }
            None => base,
        }
    }

    /// Advances the presence for `present` at `now` and returns `(share, opacity, visible, moving)`.
    fn frame(&mut self, present: bool, now: Instant) -> (f32, f32, bool, bool) {
        if !self.primed {
            self.primed = true;
            self.shown = present;
        } else if self.shown != present {
            let from = self.share_at(now);
            let opacity_from = self.opacity_at(self.shown, from, now);
            self.shown = present;
            if present {
                self.height = Some((now, Self::EXPAND, from));
                self.fade = None;
            } else {
                // Fade the content out with the same eased duration as the collapse.
                self.fade = Some((now, Self::COLLAPSE, opacity_from));
                self.height = Some((now, Self::COLLAPSE, from));
            }
        }

        // Expire finished clocks.
        if let Some((start, duration, _)) = self.height
            && now.saturating_duration_since(start) >= duration {
                self.height = None;
            }
        if let Some((start, duration, _)) = self.fade
            && now.saturating_duration_since(start) >= duration {
                self.fade = None;
            }
        if self.shown && self.height.is_none() {
            self.fade = None;
        }
        let share = self.share_at(now);
        let opacity = self.opacity_at(self.shown, share, now);
        let moving = self.height.is_some() || self.fade.is_some();
        let visible = self.shown || share > 0.0 || opacity > 0.0;
        (share, opacity, visible, moving)
    }
}

/// Renders an inline settings section with the same eased height + opacity presence animation used
/// by the OCR model card. `gap` must match the enclosing column's gap so negative top margin
/// cancels the parent spacing smoothly as the height collapses to zero.
fn render_presence_section(
    ui: &mut Ui<'_>,
    presence_key: &'static str,
    height_key: &'static str,
    present: bool,
    gap: f32,
    build: impl FnOnce(&mut Ui<'_>),
) {
    let (share, opacity, visible, moving) = ui.local_mut(
        presence_key,
        SectionPresence::default,
        |p| p.frame(present, Instant::now()),
    );
    if moving {
        ui.request_repaint();
    }
    // Kept declared each frame so the measured height survives while the section is hidden.
    let full_h: f32 = ui.local(height_key, || 0.0_f32);
    if !visible {
        return;
    }
    if present && full_h <= 0.0 {
        ui.request_repaint();
    }
    let share = share.clamp(0.0, 1.0);
    let clipped = share < 0.999 || opacity < 0.999;
    let mut outer = Style::column().w_fill().gap(gap);
    if clipped {
        outer = outer
            .mt(-gap * (1.0 - share))
            .h((full_h * share).max(0.0))
            .overflow_hidden()
            .opacity(opacity.clamp(0.0, 1.0));
    }
    let (inner_resp, _) = ui.container(outer).children_with_response(|ui| {
        let (_, inner_resp) = ui
            .container(Style::column().w_fill().gap(gap))
            .children_with_response(build);
        inner_resp
    });
    let measured = inner_resp.rect().h;
    if measured > 0.0 {
        ui.local_mut(height_key, || 0.0_f32, |h| *h = measured);
    }
}

/// Drag payload carrying a toolbar item's source area and index.
#[derive(Debug, Clone, Copy)]
struct ToolbarDragPayload {
    item: seepui_core::ToolbarItem,
    from_enabled: bool,
    index: usize,
}

/// One insertion placeholder in the enabled area: where it sits, whether the pointer is asking
/// for it, and whether it is brand new this frame.
#[derive(Debug, Clone, Copy)]
struct ToolbarPlaceholderSlot {
    idx: usize,
    active: bool,
    fresh: bool,
}

/// An entry shown in one of the toolbar lists: a live item or a ghost of a just-removed item.
#[derive(Debug, Clone, Copy)]
enum ToolbarFlowEntry {
    Present(seepui_core::ToolbarItem),
    Ghost(seepui_core::ToolbarItem),
}

/// Per-tab animation and layout state kept between frames of the toolbar customization tab.
#[derive(Default)]
struct ToolbarTabAnim {
    enabled_present: Vec<seepui_core::ToolbarItem>,
    available_present: Vec<seepui_core::ToolbarItem>,
    enabled_entering: Vec<seepui_core::ToolbarItem>,
    available_entering: Vec<seepui_core::ToolbarItem>,
    enabled_leaving: Vec<(usize, seepui_core::ToolbarItem)>,
    available_leaving: Vec<(usize, seepui_core::ToolbarItem)>,
    /// The enabled area card's rectangle from the previous layout.
    enabled_card_rect: Option<Rect>,
    /// The available area card's rectangle from the previous layout.
    available_card_rect: Option<Rect>,
    /// Insertion slot previews shown (or still shrinking away) in the enabled area.
    placeholder_slots: Vec<ToolbarPlaceholderSlot>,
    /// Insertion slot previews shown (or still shrinking away) in the available area.
    available_placeholder_slots: Vec<ToolbarPlaceholderSlot>,
    /// Last computed content height of each area while it held visible tools, used to keep the
    /// card height stable (so its placeholder shows) when everything is dragged out.
    enabled_last_content_h: f32,
    available_last_content_h: f32,
    /// Whether the drag preview is visible (including its fade-out after a drop).
    preview_visible: bool,
    /// The item and pointer position of the drag preview, kept for the fade-out.
    preview_item: Option<seepui_core::ToolbarItem>,
    preview_pos: (f32, f32),
    /// The item being dragged last frame, kept for the frame a drag ends on so its source cell
    /// stays collapsed while the drop is applied.
    drag_session: Option<(seepui_core::ToolbarItem, bool)>,
}

/// Updates presence tracking for one list and returns the items that just arrived.
fn sync_toolbar_anim_list(
    present: &mut Vec<seepui_core::ToolbarItem>,
    entering: &mut Vec<seepui_core::ToolbarItem>,
    leaving: &mut Vec<(usize, seepui_core::ToolbarItem)>,
    current: &[seepui_core::ToolbarItem],
    animate: bool,
) -> Vec<seepui_core::ToolbarItem> {
    let mut newly = Vec::new();
    for item in current {
        if !present.contains(item)
            && animate {
                newly.push(*item);
                if !entering.contains(item) {
                    entering.push(*item);
                }
            }
    }
    if !animate {
        *present = current.to_vec();
        return newly;
    }
    entering.retain(|item| current.contains(item));
    for (idx, item) in present.iter().enumerate() {
        if !current.contains(item) && !leaving.iter().any(|(_, l)| l == item) {
            leaving.push((idx, *item));
        }
    }
    leaving.retain(|(_, item)| !current.contains(item));
    *present = current.to_vec();
    newly
}

/// Eases a list item between collapsed (0) and shown (1), with a one-frame start at 0 so newly
/// arrived items fade/grow in on the following frames.
#[allow(clippy::too_many_arguments)]
fn toolbar_item_anim(
    ui: &mut Ui<'_>,
    entering: &mut Vec<seepui_core::ToolbarItem>,
    area: &'static str,
    item: seepui_core::ToolbarItem,
    newly: bool,
    collapsed: bool,
    at_rest: bool,
    motion: cpui::Motion,
) -> f32 {
    let key = ("toolbar-item-anim", area, item.id());
    if newly && !collapsed {
        ui.request_repaint();
        return ui.animate_with(key, 0.0, motion);
    }
    if collapsed {
        entering.retain(|i| *i != item);
        return ui.animate_with(key, 0.0, cpui::Motion::new(0.14).ease_out());
    }
    if entering.contains(&item) {
        let v = ui.animate_with(key, 1.0, motion);
        if v >= 0.999 {
            entering.retain(|i| *i != item);
        }
        v
    } else if at_rest {
        1.0
    } else {
        ui.animate_with(key, 1.0, motion)
    }
}

/// Eases a just-removed item from shown to collapsed using the same animation key as when it was
/// live, so it shrinks away smoothly where it used to sit.
fn toolbar_item_leave_anim(
    ui: &mut Ui<'_>,
    area: &'static str,
    item: seepui_core::ToolbarItem,
    motion: cpui::Motion,
) -> f32 {
    ui.animate_with(("toolbar-item-anim", area, item.id()), 0.0, motion)
}

/// Renders the insertion placeholder slot at scale `t` (0..=1); its width, height and gap
/// contribution all scale together so items after it slide right smoothly.
fn render_toolbar_placeholder(ui: &mut Ui<'_>, cell: f32, gap: f32, t: f32, accent: Color) {
    let t = t.clamp(0.0, 1.0);
    let size = (cell * t).max(0.0);
    ui.container(
        Style::row()
            .w(size)
            .h(size)
            .mr(gap * (t - 1.0))
            .rounded(8.0 * t)
            .bg(accent.alpha(0.14))
            .border(1.0, accent.alpha(0.75))
            .opacity(t),
    )
    .children(|_| {});
}

/// Computes the flow height for `count` cells in a card of width `card_w`, using the same uniform
/// grid the insertion preview uses.
fn toolbar_flow_height(card_w: f32, count: usize, cell: f32, gap: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let inner_w = (card_w - TOOLBAR_CARD_PAD * 2.0).max(0.0);
    let cols = if inner_w > 0.0 {
        (((inner_w + gap) / (cell + gap)).floor() as usize).max(1)
    } else {
        1
    };
    let rows = count.div_ceil(cols).max(1);
    rows as f32 * cell + (rows as f32 - 1.0) * gap
}

/// Renders the dashed placeholder shown when a toolbar area has no visible tools.
fn render_toolbar_empty_placeholder(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    height: f32,
    muted: Color,
    border: Color,
) {
    ui.container(
        Style::row()
            .w_fill()
            .h(height)
            .rounded(8)
            .items_center()
            .justify_center()
            .border(1.0, border)
            .border_dashed(),
    )
    .text_size(12)
    .text_color(muted)
    .children(|ui| {
        ui.text(label);
    });
}

/// Renders a toolbar item cell scaled by `v` (0..=1), keeping its gap contribution in step so the
/// surrounding items slide without jumps.
fn render_toolbar_ghost_cell(
    ui: &mut Ui<'_>,
    bmp: &Bitmap,
    cell: f32,
    icon_px: f32,
    gap: f32,
    v: f32,
    bg: Color,
) {
    let v = v.clamp(0.0, 1.0);
    let size = (cell * v).max(0.0);
    let icon = (icon_px * v).max(0.0);
    ui.container(
        Style::row()
            .w(size)
            .h(size)
            .mr(gap * (v - 1.0))
            .rounded(8.0 * v)
            .items_center()
            .justify_center()
            .opacity(v),
    )
    .bg(bg)
    .children(|ui| {
        ui.image(bmp).size(icon, icon);
    });
}

/// Inner padding of the enabled/available cards, matching `p(12)`.
const TOOLBAR_CARD_PAD: f32 = 12.0;

/// Finds the insertion slot for `pointer` in the enabled card using its fixed uniform grid
/// (cells of `cell` with `gap`), independent of placeholder/animation shifts so the slot never
/// jitters at cell or card edges. `count` excludes the dragged item when reordering in place.
fn toolbar_grid_insertion(
    card: Rect,
    count: usize,
    cell: f32,
    gap: f32,
    pointer: (f32, f32),
) -> Option<usize> {
    let inner_x = card.x + TOOLBAR_CARD_PAD;
    let inner_y = card.y + TOOLBAR_CARD_PAD;
    let inner_w = card.w - TOOLBAR_CARD_PAD * 2.0;
    if inner_w <= 0.0 {
        return None;
    }
    let cols = (((inner_w + gap) / (cell + gap)).floor() as usize).max(1);
    let rows = count.div_ceil(cols).max(1);
    let step = cell + gap;
    let content_h = rows as f32 * step - gap;
    let area = Rect::new(
        inner_x - gap,
        inner_y - gap,
        inner_w + gap * 2.0,
        content_h + gap * 2.0,
    );
    if !area.contains(pointer.0, pointer.1) {
        return None;
    }
    if count == 0 {
        return Some(0);
    }
    let (px, py) = pointer;
    let mut best = 0usize;
    let mut best_d = f32::MAX;
    let mut best_cx = inner_x;
    for idx in 0..count {
        let col = idx % cols;
        let row = idx / cols;
        let cx = inner_x + col as f32 * step + cell * 0.5;
        let cy = inner_y + row as f32 * step + cell * 0.5;
        let dx = px - cx;
        let dy = py - cy;
        let d = dx * dx + dy * dy;
        if d < best_d {
            best_d = d;
            best = idx;
            best_cx = cx;
        }
    }
    Some(if px < best_cx { best } else { best + 1 })
}

/// Builds the ordered flow entries for a list, interleaving leaving ghosts near where they sat.
fn toolbar_flow_entries(
    items: &[seepui_core::ToolbarItem],
    leaving: &[(usize, seepui_core::ToolbarItem)],
) -> Vec<ToolbarFlowEntry> {
    let mut ghosts = leaving.to_vec();
    ghosts.sort_by_key(|(idx, _)| *idx);
    let mut entries = Vec::new();
    let mut gi = 0usize;
    for i in 0..=items.len() {
        while gi < ghosts.len() && ghosts[gi].0 <= i {
            entries.push(ToolbarFlowEntry::Ghost(ghosts[gi].1));
            gi += 1;
        }
        if i < items.len() {
            entries.push(ToolbarFlowEntry::Present(items[i]));
        }
    }
    while gi < ghosts.len() {
        entries.push(ToolbarFlowEntry::Ghost(ghosts[gi].1));
        gi += 1;
    }
    entries
}

/// Custom-area tag used to paint the toolbar drag preview in the settings window.
pub const TOOLBAR_PREVIEW_TAG: u32 = 9000;

/// Paints the toolbar customization tab's drag preview from the state the UI computed this frame.
pub fn paint_toolbar_drag_preview(app: &SeePuiApp, frame: &mut cpui::Frame<'_>, rect: Rect) {
    use cpui::StrokeStyle;
    let Some(preview) = app.toolbar_drag_preview.as_ref() else {
        return;
    };
    let opacity = preview.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = preview.radius;
    let icon = preview.icon_size;
    let icon_rect = Rect::new(
        rect.x + (rect.w - icon) * 0.5,
        rect.y + (rect.h - icon) * 0.5,
        icon,
        icon,
    );
    let (bw, bh) = preview.bitmap.size();
    frame.with_opacity(opacity, |frame| {
        let bounds = frame.bounds();
        frame.shadow(rect, radius, 16.0, 4.0, preview.shadow, None);
        frame.rounded(rect, radius, preview.accent);
        frame.stroke_rounded(rect, radius, StrokeStyle::new(1.0), preview.border, bounds);
        frame.pixels_scaled(icon_rect, bw, bh, preview.bitmap.rgba(), bounds);
    });
}

/// Draws the dragging icon preview centered on the pointer, scaled and faded by `t` (0..=1).
/// The overlay root is zero-sized and the preview itself is a pointer-passive custom area, so it
/// never blocks drop targets underneath.
#[expect(clippy::too_many_arguments)]
fn render_toolbar_drag_preview(
    ui: &mut Ui<'_>,
    app: &mut SeePuiApp,
    bmp: &Bitmap,
    pointer: (f32, f32),
    icon_px: f32,
    min_cell: f32,
    t: f32,
    accent: Color,
    active_fg: Color,
    shadow: Color,
) {
    use cpui::Place;
    let tc = t.clamp(0.0, 1.0);
    let preview_cell = (icon_px + 16.0).max(min_cell);
    let scale = 0.86 + 0.14 * tc;
    let size = preview_cell * scale;
    let place = Place::At(pointer.0 - size * 0.5, pointer.1 - size * 0.5);
    app.toolbar_drag_preview = Some(crate::app::ToolbarDragPreviewPaint {
        bitmap: bmp.clone(),
        radius: 9.0 * scale,
        icon_size: icon_px * scale,
        accent,
        border: active_fg.alpha(0.22),
        shadow: shadow.alpha(0.35),
        opacity: tc,
    });
    ui.overlay(place).w(0.0).h(0.0).children(|ui| {
        ui.custom_area(TOOLBAR_PREVIEW_TAG, size, size)
            .pointer_events_none();
    });
}

/// Renders the Toolbar customization tab: the enabled items area on top (drag to reorder or
/// remove) and the available items area below (drag up to enable). Clicking an icon toggles its
/// enabled state. Also exposes the toolbar icon-size slider.
fn render_toolbar_tab(ui: &mut Ui<'_>, app: &mut SeePuiApp, muted: Color) {
    use cpui::{CursorIcon, Motion};
    use seepui_core::ToolbarItem;

    let theme = ui.theme();
    let fg = theme.foreground;
    let active_fg = theme.accent_foreground;
    let accent = theme.accent;
    let shadow = theme.shadow;

    let icon_px = app.state.config.toolbar.icon_px();
    let cache_icon = |app: &mut SeePuiApp, item: ToolbarItem, color: Color| -> Bitmap {
        let icon = match item {
            ToolbarItem::Rectangle => LucideIcon::Square,
            ToolbarItem::Line => LucideIcon::Minus,
            ToolbarItem::Ellipse => LucideIcon::Circle,
            ToolbarItem::Arrow => LucideIcon::ArrowUpRight,
            ToolbarItem::Brush => LucideIcon::Brush,
            ToolbarItem::Highlighter => LucideIcon::Highlighter,
            ToolbarItem::Mosaic => LucideIcon::Grid3x3,
            ToolbarItem::Text => LucideIcon::Type,
            ToolbarItem::Watermark => LucideIcon::Stamp,
            ToolbarItem::Eraser => LucideIcon::Eraser,
            ToolbarItem::Undo => LucideIcon::Undo2,
            ToolbarItem::Redo => LucideIcon::Redo2,
            ToolbarItem::Scroll => LucideIcon::ScrollText,
            ToolbarItem::Ocr => LucideIcon::ScanText,
            ToolbarItem::Save => LucideIcon::Save,
            ToolbarItem::Pin => LucideIcon::Pin,
            ToolbarItem::Close => LucideIcon::X,
            ToolbarItem::Confirm => LucideIcon::Check,
        };
        app.icons.get(icon, color)
    };
    let item_label = |item: ToolbarItem| -> String {
        match item {
            ToolbarItem::Rectangle => t!("tool-rect").to_string(),
            ToolbarItem::Line => t!("tool-line").to_string(),
            ToolbarItem::Ellipse => t!("tool-ellipse").to_string(),
            ToolbarItem::Arrow => t!("tool-arrow").to_string(),
            ToolbarItem::Brush => t!("tool-brush").to_string(),
            ToolbarItem::Highlighter => t!("tool-highlighter").to_string(),
            ToolbarItem::Mosaic => t!("tool-mosaic").to_string(),
            ToolbarItem::Text => t!("tool-text").to_string(),
            ToolbarItem::Watermark => t!("tool-watermark").to_string(),
            ToolbarItem::Eraser => t!("tool-eraser").to_string(),
            ToolbarItem::Undo => t!("action-undo").to_string(),
            ToolbarItem::Redo => t!("action-redo").to_string(),
            ToolbarItem::Scroll => t!("action-scroll").to_string(),
            ToolbarItem::Ocr => t!("action-ocr").to_string(),
            ToolbarItem::Save => t!("action-save").to_string(),
            ToolbarItem::Pin => t!("action-pin").to_string(),
            ToolbarItem::Close => t!("action-close").to_string(),
            ToolbarItem::Confirm => t!("action-confirm").to_string(),
        }
    };

    let cell = (icon_px + 16.0).max(26.0).round();
    let gap = 6.0_f32;
    let motion_in = Motion::new(0.18).cubic_bezier(0.2, 0.0, 0.0, 1.0);
    let motion_out = Motion::new(0.14).ease_out();
    let motion_ph = Motion::new(0.16).cubic_bezier(0.2, 0.0, 0.0, 1.0);
    let motion_preview = Motion::new(0.16).cubic_bezier(0.2, 0.0, 0.0, 1.0);

    // First time the tab renders (e.g. after switching tabs) the lists are shown at rest: no
    // enter animation, no layout settling from a previous visit.
    let first_render = !ui.local("toolbar-tab-primed", || false);
    if first_render {
        ui.local_mut("toolbar-tab-primed", || false, |primed| *primed = true);
    }

    app.toolbar_drag_preview = None;

    // Tab-level animation/layout state, taken out for this frame and stored back at the end.
    let mut anim: ToolbarTabAnim = if first_render {
        ToolbarTabAnim::default()
    } else {
        ui.local_mut("toolbar-tab-anim", ToolbarTabAnim::default, std::mem::take)
    };
    let pointer = ui.pointer();
    let drag_payload_now = ui.drag_payload::<ToolbarDragPayload>().copied();
    let drag_session = anim.drag_session;
    // Keeps the dragged item's own cell collapsed on the frame the drag ends (when the payload is
    // already gone but the drop is applied at the end of this frame).
    let drag_payload =
        drag_payload_now.or(drag_session.map(|(item, from_enabled)| ToolbarDragPayload {
            item,
            from_enabled,
            index: 0,
        }));

    // Pending edits applied after rendering so both areas observe the same state this frame.
    let mut enabled = app.state.config.toolbar.items.clone();
    let current_available: Vec<ToolbarItem> = ToolbarItem::ALL
        .iter()
        .copied()
        .filter(|item| !enabled.contains(item))
        .collect();
    let new_enabled = sync_toolbar_anim_list(
        &mut anim.enabled_present,
        &mut anim.enabled_entering,
        &mut anim.enabled_leaving,
        &enabled,
        !first_render,
    );
    let new_available = sync_toolbar_anim_list(
        &mut anim.available_present,
        &mut anim.available_entering,
        &mut anim.available_leaving,
        &current_available,
        !first_render,
    );

    // Count visible (non-collapsed) items in each area and remember the area's content height so
    // an emptied area keeps its height and can still show its placeholder.
    let enabled_visible_count = enabled
        .iter()
        .filter(|item| !drag_payload.is_some_and(|p| p.from_enabled && p.item == **item))
        .count();
    let available_visible_count = current_available
        .iter()
        .filter(|item| !drag_payload.is_some_and(|p| !p.from_enabled && p.item == **item))
        .count();
    if enabled_visible_count > 0 {
        anim.enabled_last_content_h = match anim.enabled_card_rect {
            Some(card) => toolbar_flow_height(card.w, enabled_visible_count, cell, gap),
            None => anim.enabled_last_content_h.max(cell),
        };
    }
    if available_visible_count > 0 {
        anim.available_last_content_h = match anim.available_card_rect {
            Some(card) => toolbar_flow_height(card.w, available_visible_count, cell, gap),
            None => anim.available_last_content_h.max(cell),
        };
    }
    let enabled_empty_h = anim.enabled_last_content_h.max(cell);
    let available_empty_h = anim.available_last_content_h.max(cell);

    // Where the dragged icon would be inserted in the enabled area right now.
    let mut active_insert: Option<usize> = None;
    if let Some(payload) = drag_payload_now
        && let (Some(ptr), Some(card)) = (pointer, anim.enabled_card_rect) {
            let count = enabled.len()
                - usize::from(payload.from_enabled && enabled.contains(&payload.item));
            active_insert = toolbar_grid_insertion(card, count, cell, gap, ptr);
        }
    if let Some(idx) = active_insert {
        if let Some(slot) = anim
            .placeholder_slots
            .iter_mut()
            .find(|slot| slot.idx == idx)
        {
            slot.active = true;
        } else {
            anim.placeholder_slots.push(ToolbarPlaceholderSlot {
                idx,
                active: true,
                fresh: true,
            });
        }
    }
    for slot in &mut anim.placeholder_slots {
        if Some(slot.idx) != active_insert {
            slot.active = false;
        }
    }

    // Where the dragged icon would be inserted in the available area: for an enabled item being
    // dragged down, the spot matching the default all-tools order it will take once disabled.
    let mut available_active_insert: Option<usize> = None;
    if let Some(payload) = drag_payload_now.filter(|p| p.from_enabled)
        && let (Some(ptr), Some(card)) = (pointer, anim.available_card_rect)
            && card.inset(-6.0, -6.0).contains(ptr.0, ptr.1) {
                let order = ToolbarItem::ALL
                    .iter()
                    .position(|it| *it == payload.item)
                    .unwrap_or(usize::MAX);
                let insert = current_available
                    .iter()
                    .filter(|other| {
                        ToolbarItem::ALL
                            .iter()
                            .position(|it| it == *other)
                            .unwrap_or(usize::MAX)
                            < order
                    })
                    .count();
                available_active_insert = Some(insert);
            }
    if let Some(idx) = available_active_insert {
        if let Some(slot) = anim
            .available_placeholder_slots
            .iter_mut()
            .find(|slot| slot.idx == idx)
        {
            slot.active = true;
        } else {
            anim.available_placeholder_slots
                .push(ToolbarPlaceholderSlot {
                    idx,
                    active: true,
                    fresh: true,
                });
        }
    }
    for slot in &mut anim.available_placeholder_slots {
        if Some(slot.idx) != available_active_insert {
            slot.active = false;
        }
    }

    let mut move_to_enabled: Option<(usize, usize)> = None; // (from, insert index without source)
    let mut remove_from_enabled: Option<usize> = None;
    let mut disable_item: Option<usize> = None;
    let mut enable_item: Option<(ToolbarItem, Option<usize>)> = None;

    ui.container(Style::row().w_fill().items_center().gap(12))
        .children(|ui| {
            ui.container(Style::row().w_fill())
                .text_size(12)
                .text_color(muted)
                .children(|ui| {
                    ui.text(t!("settings-toolbar-hint"));
                });
        });

    render_section_header(ui, t!("settings-toolbar-enabled-section"));

    let enabled_show_empty = enabled_visible_count == 0
        && anim.enabled_leaving.is_empty()
        && anim.placeholder_slots.is_empty();
    let mut enabled_card_style = Style::column().w_fill().p(12).rounded(12).gap(8);
    if enabled_visible_count == 0 {
        enabled_card_style = enabled_card_style.min_h(enabled_empty_h + TOOLBAR_CARD_PAD * 2.0);
    }
    let enabled_card = ui.container(enabled_card_style).bg_surface().bordered();
    let (_, card_resp) = enabled_card.children_with_response(|ui| {
        if enabled_show_empty {
            render_toolbar_empty_placeholder(
                ui,
                t!("settings-toolbar-placeholder-enable"),
                enabled_empty_h,
                muted,
                theme.border_strong,
            );
            return;
        }

        ui.flow().w_fill().gap(gap).children(|ui| {
            // Placeholder scales (0..=1); a new insertion slot starts at 0 for one frame, then
            // eases to 1 so existing icons are pushed right smoothly. Old slots shrink away.
            let mut slot_ts: Vec<(usize, f32)> = Vec::new();
            for slot in &anim.placeholder_slots {
                let key = ("toolbar-placeholder", slot.idx);
                let t = if slot.active && slot.fresh {
                    ui.request_repaint();
                    ui.animate_with(key, 0.0, motion_ph)
                } else {
                    ui.animate_with(key, if slot.active { 1.0 } else { 0.0 }, motion_ph)
                };
                slot_ts.push((slot.idx, t));
            }
            for slot in &mut anim.placeholder_slots {
                if slot.active {
                    slot.fresh = false;
                }
            }
            let mut drawn_slots = vec![false; slot_ts.len()];
            let draw_slot_at = |ui: &mut Ui<'_>, at: usize, drawn: &mut [bool]| {
                let mut drew = false;
                for (i, (idx, t)) in slot_ts.iter().enumerate() {
                    if !drawn[i] && *idx == at {
                        render_toolbar_placeholder(ui, cell, gap, *t, accent);
                        drawn[i] = true;
                        drew = true;
                    }
                }
                drew
            };

            let entries = toolbar_flow_entries(&enabled, &anim.enabled_leaving);
            let mut non_source = 0usize;
            let mut keep_leaving: Vec<(usize, ToolbarItem)> = Vec::new();

            for entry in entries {
                match entry {
                    ToolbarFlowEntry::Ghost(item) => {
                        let v = toolbar_item_leave_anim(ui, "enabled", item, motion_out);
                        if v > 0.002 {
                            if let Some(pos) =
                                anim.enabled_leaving.iter().position(|(_, it)| *it == item)
                            {
                                keep_leaving.push(anim.enabled_leaving[pos]);
                            }
                            let bmp = cache_icon(app, item, active_fg);
                            render_toolbar_ghost_cell(ui, &bmp, cell, icon_px, gap, v, accent);
                        }
                    }
                    ToolbarFlowEntry::Present(item) => {
                        draw_slot_at(ui, non_source, &mut drawn_slots);
                        let is_source =
                            drag_payload.is_some_and(|p| p.from_enabled && p.item == item);
                        let newly = new_enabled.contains(&item);
                        let v = toolbar_item_anim(
                            ui,
                            &mut anim.enabled_entering,
                            "enabled",
                            item,
                            newly,
                            is_source,
                            first_render,
                            motion_in,
                        );
                        let idx = enabled.iter().position(|i| *i == item).unwrap_or(0);
                        let label = item_label(item);
                        let bmp = cache_icon(app, item, active_fg);
                        let vc = v.clamp(0.0, 1.0);
                        let size = (cell * vc).max(0.0);
                        let icon_size = (icon_px * vc).max(0.0);
                        let resp = ui.key(("toolbar-cell-enabled", item), |ui| {
                            let cell_el = ui
                                .container(
                                    Style::row()
                                        .w(size)
                                        .h(size)
                                        .mr(gap * (vc - 1.0))
                                        .rounded(8.0 * vc)
                                        .items_center()
                                        .justify_center()
                                        .opacity(vc),
                                )
                                .bg(accent);
                            let (_, resp) = cell_el.children_with_response(|ui| {
                                ui.image(&bmp).size(icon_size, icon_size);
                            });
                            resp
                        });
                        if vc > 0.5 {
                            ui.tooltip(&resp, &label);
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Grab);
                            }
                        }
                        let dragging = ui.drag_source(&resp, || ToolbarDragPayload {
                            item,
                            from_enabled: true,
                            index: idx,
                        });
                        if dragging {
                            ui.set_cursor(CursorIcon::Grabbing);
                        }
                        if resp.clicked() && !dragging {
                            disable_item = Some(idx);
                        }
                        if !is_source {
                            non_source += 1;
                        }
                    }
                }
            }
            draw_slot_at(ui, non_source, &mut drawn_slots);
            anim.enabled_leaving = keep_leaving;
            anim.placeholder_slots.retain(|slot| {
                slot.active
                    || slot_ts
                        .iter()
                        .any(|(idx, t)| *idx == slot.idx && *t > 0.002)
            });
        });
    });

    // Dropping on the enabled card inserts at the position previewed by the pointer.
    {
        let mut target = ui.drop_target::<ToolbarDragPayload>(&card_resp);
        if target.hovered()
            && let Some(payload) = target.drop() {
                let card_rect = card_resp.rect();
                let insert = match pointer {
                    Some(ptr) => {
                        let count = enabled.len()
                            - usize::from(payload.from_enabled && enabled.contains(&payload.item));
                        toolbar_grid_insertion(card_rect, count, cell, gap, ptr)
                            .unwrap_or(enabled.len())
                    }
                    None => enabled.len(),
                };
                if payload.from_enabled {
                    move_to_enabled = Some((payload.index, insert));
                } else {
                    enable_item = Some((payload.item, Some(insert)));
                }
            }
    }
    anim.enabled_card_rect = Some(card_resp.rect());

    render_section_header(ui, t!("settings-toolbar-available-section"));

    let available_children = current_available;
    let available_show_empty = available_visible_count == 0
        && anim.available_leaving.is_empty()
        && anim.available_placeholder_slots.is_empty();
    let mut available_card_style = Style::column().w_fill().p(12).rounded(12).gap(8);
    if available_visible_count == 0 {
        available_card_style =
            available_card_style.min_h(available_empty_h + TOOLBAR_CARD_PAD * 2.0);
    }
    let available_card = ui.container(available_card_style).bg_surface().bordered();
    let (_, avail_resp) = available_card.children_with_response(|ui| {
        if available_show_empty {
            render_toolbar_empty_placeholder(
                ui,
                t!("settings-toolbar-placeholder-disable"),
                available_empty_h,
                muted,
                theme.border_strong,
            );
            return;
        }
        ui.flow().w_fill().gap(gap).children(|ui| {
            let mut slot_ts: Vec<(usize, f32)> = Vec::new();
            for slot in &anim.available_placeholder_slots {
                let key = ("toolbar-available-placeholder", slot.idx);
                let t = if slot.active && slot.fresh {
                    ui.request_repaint();
                    ui.animate_with(key, 0.0, motion_ph)
                } else {
                    ui.animate_with(key, if slot.active { 1.0 } else { 0.0 }, motion_ph)
                };
                slot_ts.push((slot.idx, t));
            }
            for slot in &mut anim.available_placeholder_slots {
                if slot.active {
                    slot.fresh = false;
                }
            }
            let mut drawn_slots = vec![false; slot_ts.len()];
            let draw_slot_at = |ui: &mut Ui<'_>, at: usize, drawn: &mut [bool]| {
                for (i, (idx, t)) in slot_ts.iter().enumerate() {
                    if !drawn[i] && *idx == at {
                        render_toolbar_placeholder(ui, cell, gap, *t, accent);
                        drawn[i] = true;
                    }
                }
            };
            let entries = toolbar_flow_entries(&available_children, &anim.available_leaving);
            let mut keep_leaving: Vec<(usize, ToolbarItem)> = Vec::new();
            let mut present_idx = 0usize;
            for entry in entries {
                match entry {
                    ToolbarFlowEntry::Ghost(item) => {
                        let v = toolbar_item_leave_anim(ui, "available", item, motion_out);
                        if v > 0.002 {
                            if let Some(pos) = anim
                                .available_leaving
                                .iter()
                                .position(|(_, it)| *it == item)
                            {
                                keep_leaving.push(anim.available_leaving[pos]);
                            }
                            let bmp = cache_icon(app, item, fg);
                            render_toolbar_ghost_cell(ui, &bmp, cell, icon_px, gap, v, theme.muted);
                        }
                    }
                    ToolbarFlowEntry::Present(item) => {
                        draw_slot_at(ui, present_idx, &mut drawn_slots);
                        present_idx += 1;
                        let is_source =
                            drag_payload.is_some_and(|p| !p.from_enabled && p.item == item);
                        let newly = new_available.contains(&item);
                        let v = toolbar_item_anim(
                            ui,
                            &mut anim.available_entering,
                            "available",
                            item,
                            newly,
                            is_source,
                            first_render,
                            motion_in,
                        );
                        let label = item_label(item);
                        let bmp = cache_icon(app, item, fg);
                        let vc = v.clamp(0.0, 1.0);
                        let size = (cell * vc).max(0.0);
                        let icon_size = (icon_px * vc).max(0.0);
                        let resp = ui.key(("toolbar-cell-available", item), |ui| {
                            let cell_el = ui
                                .container(
                                    Style::row()
                                        .w(size)
                                        .h(size)
                                        .mr(gap * (vc - 1.0))
                                        .rounded(8.0 * vc)
                                        .items_center()
                                        .justify_center()
                                        .opacity(vc),
                                )
                                .bg(theme.muted);
                            let (_, resp) = cell_el.children_with_response(|ui| {
                                ui.image(&bmp).size(icon_size, icon_size);
                            });
                            resp
                        });
                        if vc > 0.5 {
                            ui.tooltip(&resp, &label);
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Grab);
                            }
                        }
                        let dragging = ui.drag_source(&resp, || ToolbarDragPayload {
                            item,
                            from_enabled: false,
                            index: 0,
                        });
                        if dragging {
                            ui.set_cursor(CursorIcon::Grabbing);
                        }
                        if resp.clicked() && !dragging {
                            enable_item = Some((item, None));
                        }
                    }
                }
            }
            draw_slot_at(ui, present_idx, &mut drawn_slots);
            anim.available_leaving = keep_leaving;
            anim.available_placeholder_slots.retain(|slot| {
                slot.active
                    || slot_ts
                        .iter()
                        .any(|(idx, t)| *idx == slot.idx && *t > 0.002)
            });
        });
    });

    anim.available_card_rect = Some(avail_resp.rect());

    // Dropping an enabled icon onto the available card disables it.
    {
        let mut target = ui.drop_target::<ToolbarDragPayload>(&avail_resp);
        if target.hovered()
            && let Some(payload) = target.drop()
                && payload.from_enabled {
                    remove_from_enabled = Some(payload.index);
                }
    }

    // Icon-size slider.
    ui.container(Style::row().w_fill().items_center().gap(12))
        .children(|ui| {
            ui.text(t!("settings-toolbar-icon-size"));
            ui.spacer();
            let mut size = i32::from(app.state.config.toolbar.icon_size.clamp(10, 28));
            if ui.slider(&mut size, 10..=28).w(160).changed() {
                app.state.config.toolbar.icon_size = size.clamp(10, 28) as u8;
                app.wake_now();
            }
            ui.container(Style::row().w(42).justify_end())
                .text_size(12.5)
                .text_color(muted)
                .children(|ui| {
                    ui.text(format!("{size}px"));
                });
        });

    // Drag preview: the dragged icon follows the pointer centered exactly under it, popping in
    // with a small scale/fade animation and shrinking away after a drop.
    let preview_key = "toolbar-drag-preview";
    if let Some(payload) = ui.drag_payload::<ToolbarDragPayload>() {
        if let Some((px, py)) = pointer {
            let fresh = !anim.preview_visible;
            anim.preview_visible = true;
            anim.preview_item = Some(payload.item);
            anim.preview_pos = (px, py);
            let bmp = cache_icon(app, payload.item, active_fg);
            let t = if fresh {
                ui.request_repaint();
                ui.animate_with(preview_key, 0.0, motion_preview)
            } else {
                ui.animate_with(preview_key, 1.0, motion_preview)
            };
            render_toolbar_drag_preview(
                ui,
                app,
                &bmp,
                (px, py),
                icon_px,
                cell,
                t,
                accent,
                active_fg,
                shadow,
            );
        } else if anim.preview_visible {
            let t = ui.animate_with(preview_key, 0.0, motion_out);
            if t > 0.002 {
                if let Some(item) = anim.preview_item {
                    let bmp = cache_icon(app, item, active_fg);
                    render_toolbar_drag_preview(
                        ui,
                        app,
                        &bmp,
                        anim.preview_pos,
                        icon_px,
                        cell,
                        t,
                        accent,
                        active_fg,
                        shadow,
                    );
                }
            } else {
                anim.preview_visible = false;
                anim.preview_item = None;
            }
        }
    } else if anim.preview_visible {
        let t = ui.animate_with(preview_key, 0.0, motion_out);
        if t > 0.002 {
            if let Some(item) = anim.preview_item {
                let bmp = cache_icon(app, item, active_fg);
                render_toolbar_drag_preview(
                    ui,
                    app,
                    &bmp,
                    anim.preview_pos,
                    icon_px,
                    cell,
                    t,
                    accent,
                    active_fg,
                    shadow,
                );
            }
        } else {
            anim.preview_visible = false;
            anim.preview_item = None;
        }
    }

    // Apply edits.
    if let Some(idx) = disable_item
        && idx < enabled.len() {
            enabled.remove(idx);
        }
    if let Some((from, to)) = move_to_enabled
        && from < enabled.len() {
            let item = enabled.remove(from);
            let target = to.min(enabled.len());
            enabled.insert(target, item);
        }
    if let Some(idx) = remove_from_enabled
        && idx < enabled.len() {
            enabled.remove(idx);
        }
    if let Some((item, pos)) = enable_item
        && !enabled.contains(&item) {
            let target = pos.unwrap_or(enabled.len()).min(enabled.len());
            enabled.insert(target, item);
        }
    if enabled != app.state.config.toolbar.items {
        app.state.config.toolbar.items = enabled;
        app.wake_now();
    }
    anim.drag_session = drag_payload_now.map(|p| (p.item, p.from_enabled));
    ui.local_mut("toolbar-tab-anim", ToolbarTabAnim::default, |s| {
        *s = anim;
    });
}

/// Cached monospace font combobox options so repaints never re-clone every installed font family.
#[derive(Default)]
struct CachedFontOptions {
    language: String,
    extra_family: String,
    options: std::sync::Arc<[(String, String)]>,
}

/// Shows the sample code image in a box as wide as the section. The sample is rendered at the
/// box's size, so its background fills the box and the card is the same size on every
/// background; a transparent one shows a checkerboard behind it.
///
/// Returns the box's logical size as last laid out, (0, 0) before its first layout.
fn render_code_image_preview(
    ui: &mut Ui<'_>,
    preview: &crate::state::CodeImagePreview,
    transparent: bool,
    muted: Color,
) -> (f32, f32) {
    const BOX_H: f32 = 192.0;
    const BOX_RADIUS: f32 = 10.0;
    const CELL: f32 = 8.0;

    let theme = ui.theme();
    let (base, check) = (theme.muted, theme.border.alpha(0.6));
    let mut box_size = (0.0, 0.0);
    ui.container(
        Style::stack()
            .w_fill()
            .h(BOX_H)
            .rounded(BOX_RADIUS)
            .overflow_hidden()
            .items_center()
            .justify_center()
            .bg(base),
    )
    .children(|ui| {
        // Measures the box, and draws the checkerboard a transparent sample shows through.
        ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL)
            .pointer_events_none()
            .paint(|p| {
                box_size = p.size();
                if !transparent {
                    return;
                }
                let (w, h) = box_size;
                let (cols, rows) = ((w / CELL).ceil() as u32, (h / CELL).ceil() as u32);
                for row in 0..rows {
                    for col in 0..cols {
                        if (row + col) % 2 == 1 {
                            let (x, y) = (col as f32 * CELL, row as f32 * CELL);
                            p.rect(Rect::new(x, y, CELL.min(w - x), CELL.min(h - y)), check);
                        }
                    }
                }
            });
        match (&preview.image, &preview.error) {
            (Some((bmp, w, h)), _) => {
                // Rendered at 2x the box's size; until a resized box renders again, the stale
                // image stays centered at its own size and the box clips it.
                ui.image(bmp)
                    .size(*w as f32 / 2.0, *h as f32 / 2.0)
                    .alt(t!("settings-code-image-preview-alt"));
            }
            (None, Some(err)) => {
                ui.container(Style::row().px(12))
                    .text_size(12)
                    .text_color(muted)
                    .children(|ui| {
                        ui.text(t!("code-image-failed", error = err.as_str()));
                    });
            }
            (None, None) => {
                ui.container(Style::row())
                    .text_size(12)
                    .text_color(muted)
                    .children(|ui| {
                        ui.text(t!("settings-code-image-preview-loading"));
                    });
            }
        }
    });
    box_size
}

/// Renders the dedicated Code Image settings tab: a live preview with the background style
/// and theme, typography, and per-token color overrides (defaults to Timbre Night).
///
/// Returns the preview box's logical size, for the next preview render.
fn render_code_image_tab(
    ui: &mut Ui<'_>,
    cfg: &mut seepui_core::CodeImageConfig,
    preview: &crate::state::CodeImagePreview,
    language: &str,
    muted: Color,
) -> (f32, f32) {
    use seepui_codeimage::{BackgroundStyle, CodeTheme, Palette};

    const fn theme_option(theme: CodeTheme) -> (CodeTheme, &'static str) {
        (theme, theme.display_name())
    }
    const THEME_OPTIONS: [(CodeTheme, &str); 7] = [
        theme_option(CodeTheme::ALL[0]),
        theme_option(CodeTheme::ALL[1]),
        theme_option(CodeTheme::ALL[2]),
        theme_option(CodeTheme::ALL[3]),
        theme_option(CodeTheme::ALL[4]),
        theme_option(CodeTheme::ALL[5]),
        theme_option(CodeTheme::ALL[6]),
    ];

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

    render_section_header(ui, t!("settings-code-image-style-section"));

    let mut preview_box = (0.0, 0.0);
    ui.container(Style::column().w_fill().p(14).rounded(12).gap(12))
        .bg_surface()
        .bordered()
        .children(|ui| {
            let mut background = BackgroundStyle::parse(&cfg.background);
            preview_box = render_code_image_preview(
                ui,
                preview,
                background == BackgroundStyle::Transparent,
                muted,
            );

            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.text(t!("settings-code-image-background"));
                    ui.spacer();
                    ui.segmented(&mut background)
                        .aria_label(t!("settings-code-image-background"))
                        .children(|group| {
                            group.item(
                                BackgroundStyle::Gradient,
                                t!("settings-code-image-background-gradient"),
                            );
                            group.item(
                                BackgroundStyle::Solid,
                                t!("settings-code-image-background-solid"),
                            );
                            group.item(
                                BackgroundStyle::Transparent,
                                t!("settings-code-image-background-transparent"),
                            );
                        });
                });
            if cfg.background != background.id() {
                cfg.background = background.id().to_owned();
            }

            ui.separator();

            let mut selected_theme = CodeTheme::parse(&cfg.theme);
            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.text(t!("settings-code-image-theme"));
                    ui.spacer();
                    ui.select(&mut selected_theme, &THEME_OPTIONS).w(220);
                });
            if cfg.theme != selected_theme.id() {
                cfg.theme = selected_theme.id().to_owned();
            }
        });

    render_section_header(ui, t!("settings-code-image-font-section"));

    ui.container(Style::column().w_fill().p(14).rounded(12).gap(12))
        .bg_surface()
        .bordered()
        .children(|ui| {
            // Monospaced font family picker (System mono + installed monospaced families).
            let font_options = ui.local_mut(
                "code-image-font-options",
                CachedFontOptions::default,
                |cache| {
                    let mono_families = seepui_codeimage::installed_monospace_families();
                    let extra = if !cfg.font_family.is_empty()
                        && !mono_families.iter().any(|f| f == &cfg.font_family)
                    {
                        cfg.font_family.as_str()
                    } else {
                        ""
                    };
                    if cache.options.is_empty()
                        || cache.language != language
                        || cache.extra_family != extra
                    {
                        let mut opts = Vec::with_capacity(
                            1 + mono_families.len() + usize::from(!extra.is_empty()),
                        );
                        opts.push((
                            String::new(),
                            t!("settings-code-image-font-default").to_string(),
                        ));
                        for family in mono_families {
                            opts.push((family.clone(), family.clone()));
                        }
                        if !extra.is_empty() {
                            opts.push((extra.to_owned(), extra.to_owned()));
                        }
                        cache.language.clear();
                        cache.language.push_str(language);
                        cache.extra_family.clear();
                        cache.extra_family.push_str(extra);
                        cache.options = opts.into();
                    }
                    std::sync::Arc::clone(&cache.options)
                },
            );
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
    preview_box
}
