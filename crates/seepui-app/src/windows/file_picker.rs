//! Built-in CPUI file & folder picker fallback.
//!
//! Shown automatically when the OS has no native file dialog backend available (for example,
//! minimal Linux installations without `xdg-desktop-portal`, `zenity`, `kdialog`, `yad`, or
//! `qarma`). Supports both saving screenshots and choosing folders in Settings.

use std::path::PathBuf;
use std::sync::Arc;

use cpui::{CursorIcon, Key, Style, Ui, t};

use crate::app::SeePuiApp;
use crate::icons::LucideIcon;

pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    if ui.take_key(Key::Escape) {
        app.cancel_file_picker(ui);
        return;
    }

    let Some(picker) = app.state.file_picker.as_ref() else {
        ui.close_window();
        return;
    };

    let theme = ui.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let accent = theme.accent;
    let danger = theme.danger;

    let icon_folder = app.icons.get(LucideIcon::FolderOpen, accent);
    let icon_folder_muted = app.icons.get(LucideIcon::FolderOpen, muted);
    let icon_close = app.icons.get(LucideIcon::X, fg);

    let is_save = picker.target.is_save_file();
    let title = picker.title.clone();
    let current_dir = picker.current_dir.clone();
    let parent_dir = current_dir.parent().map(PathBuf::from);
    let mut path_input = picker.path_input.clone();
    let mut file_name = picker.file_name.clone();
    let mut show_hidden = picker.show_hidden;
    let mut new_folder_open = picker.new_folder_open;
    let mut new_folder_name = picker.new_folder_name.clone();
    let places = Arc::clone(&picker.places);
    let entries = Arc::clone(&picker.entries);
    let error = picker.error.clone();

    let mut navigate_to: Option<PathBuf> = None;
    let mut navigate_from_input = false;
    let mut create_subfolder = false;
    let mut confirm = false;
    let mut cancel = false;

    let insets = ui.title_bar_insets();
    let drag_bar_h = insets.height.max(38.0);

    ui.container(Style::column().w_fill().h_fill())
        .children(|ui| {
            // Top title bar
            ui.container(
                Style::row()
                    .w_fill()
                    .h(drag_bar_h)
                    .px(16)
                    .items_center()
                    .gap(8),
            )
            .bg_surface()
            .drag_window()
            .children(|ui| {
                ui.text(&title);
                ui.spacer();
                let close_resp = ui
                    .button(t!("action-cancel"))
                    .icon(&icon_close)
                    .icon_only()
                    .ghost()
                    .small()
                    .response();
                if close_resp.clicked() {
                    cancel = true;
                }
            });

            ui.separator();

            // Path & navigation toolbar
            ui.container(Style::row().w_fill().px(14).py(10).items_center().gap(8))
                .children(|ui| {
                    let up_btn = ui.button("..").outline().small();
                    let up_resp = if parent_dir.is_some() {
                        up_btn.response()
                    } else {
                        up_btn.disabled(true).response()
                    };
                    if up_resp.clicked()
                        && let Some(parent) = parent_dir.as_ref()
                    {
                        navigate_to = Some(parent.clone());
                    }

                    let path_resp = ui.text_input(&mut path_input).w_fill();
                    if path_resp.submitted() {
                        navigate_from_input = true;
                    }

                    if ui.button("Go").outline().small().clicked() {
                        navigate_from_input = true;
                    }

                    if ui
                        .button("+ Dir")
                        .outline()
                        .small()
                        .clicked()
                    {
                        new_folder_open = !new_folder_open;
                        if !new_folder_open {
                            new_folder_name.clear();
                        }
                    }

                    ui.checkbox(&mut show_hidden, ".*");
                });

            // Optional inline new-folder creator
            if new_folder_open {
                ui.container(Style::row().w_fill().px(14).pb(8).items_center().gap(8))
                    .children(|ui| {
                        let nf_resp = ui
                            .text_input(&mut new_folder_name)
                            .placeholder("New folder name")
                            .w_fill();
                        if nf_resp.submitted() {
                            create_subfolder = true;
                        }
                        if ui.button("Create").primary().small().clicked() {
                            create_subfolder = true;
                        }
                        if ui.button(t!("action-cancel")).ghost().small().clicked() {
                            new_folder_open = false;
                            new_folder_name.clear();
                        }
                    });
            }

            // Main body: Quick Places sidebar + directory listing
            ui.container(Style::row().w_fill().h_fill().px(14).gap(12))
                .children(|ui| {
                    // Left sidebar: quick places
                    ui.container(Style::column().w(136).h_fill().p(8).rounded(10).gap(4))
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.scroll().w_fill().h_fill().children(|ui| {
                                for (label, path) in places.iter() {
                                    let is_active = *path == current_dir;
                                    let btn = ui
                                        .button(label)
                                        .icon(if is_active {
                                            &icon_folder
                                        } else {
                                            &icon_folder_muted
                                        })
                                        .small()
                                        .w_fill();
                                    let resp = if is_active {
                                        btn.primary().response()
                                    } else {
                                        btn.ghost().response()
                                    };
                                    if resp.clicked() {
                                        navigate_to = Some(path.clone());
                                    }
                                }
                            });
                        });

                    // Right directory listing
                    ui.container(Style::column().w_fill().h_fill().p(8).rounded(10))
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.scroll().w_fill().h_fill().children(|ui| {
                                if entries.is_empty() {
                                    ui.container(Style::row().w_fill().p(12))
                                        .text_size(12)
                                        .text_color(muted)
                                        .children(|ui| {
                                            ui.text("Empty folder");
                                        });
                                } else {
                                    let hover_bg = theme.muted;
                                    for entry in entries.iter() {
                                        let (_, resp) = ui
                                            .container(
                                                Style::row()
                                                    .w_fill()
                                                    .px(8)
                                                    .py(6)
                                                    .rounded(6)
                                                    .items_center()
                                                    .gap(8),
                                            )
                                            .hover(move |s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                if entry.is_dir {
                                                    ui.image(&icon_folder).size(14.0, 14.0);
                                                    ui.text(&entry.name);
                                                } else {
                                                    ui.container(Style::row())
                                                        .text_color(muted)
                                                        .children(|ui| {
                                                            ui.text(&entry.name);
                                                        });
                                                }
                                            });
                                        if resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if resp.clicked() {
                                            if entry.is_dir {
                                                navigate_to = Some(entry.path.clone());
                                            } else if is_save {
                                                file_name = entry.name.clone();
                                            }
                                        }
                                    }
                                }
                            });
                        });
                });

            // Inline error banner if any
            if let Some(err) = error.as_deref() {
                ui.container(Style::row().w_fill().px(16).pt(6))
                    .text_size(12)
                    .text_color(danger)
                    .children(|ui| {
                        ui.text(err);
                    });
            }

            // Bottom action bar: filename input (Save mode) + Cancel / Confirm
            ui.container(Style::row().w_fill().px(14).py(12).items_center().gap(10))
                .children(|ui| {
                    if is_save {
                        let name_resp = ui
                            .text_input(&mut file_name)
                            .placeholder("filename.png")
                            .w_fill();
                        if name_resp.submitted() {
                            confirm = true;
                        }
                    } else {
                        ui.container(Style::row().w_fill())
                            .text_size(12)
                            .text_color(muted)
                            .children(|ui| {
                                ui.text(current_dir.display().to_string()).mono();
                            });
                    }

                    if ui.button(t!("action-cancel")).ghost().small().clicked() {
                        cancel = true;
                    }
                    let ok_label = if is_save {
                        t!("action-save").to_string()
                    } else {
                        t!("action-confirm").to_string()
                    };
                    if ui.button(&ok_label).primary().small().clicked() {
                        confirm = true;
                    }
                });
        });

    if cancel {
        app.cancel_file_picker(ui);
        return;
    }

    if let Some(picker) = app.state.file_picker.as_mut() {
        picker.path_input = path_input;
        picker.file_name = file_name;
        picker.new_folder_open = new_folder_open;
        picker.new_folder_name = new_folder_name;
        if picker.show_hidden != show_hidden {
            picker.show_hidden = show_hidden;
            picker.refresh_entries();
        }
        if create_subfolder {
            picker.create_subfolder();
        } else if let Some(dir) = navigate_to {
            picker.navigate(dir);
        } else if navigate_from_input {
            picker.navigate_from_input();
        }
    }

    if confirm {
        app.confirm_file_picker(ui);
    }
}

#[cfg(test)]
mod tests {
    use crate::state::{FilePickerState, FilePickerTarget};

    #[test]
    fn fallback_file_picker_navigates_and_resolves_paths() {
        let base = std::env::temp_dir().join(format!(
            "seepui-picker-test-{}",
            std::process::id()
        ));
        let sub = base.join("sub");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&sub).expect("create temp test dir");
        std::fs::write(base.join("a.png"), b"ok").expect("write test file");

        let mut save_picker = FilePickerState::new(
            FilePickerTarget::SaveCapture { default_ext: "png" },
            "Save".into(),
            Some(base.clone()),
            "shot".into(),
        );
        assert!(save_picker.entries.iter().any(|e| e.is_dir && e.name == "sub"));
        assert!(save_picker.entries.iter().any(|e| !e.is_dir && e.name == "a.png"));
        assert_eq!(
            save_picker.resolved_selection().unwrap(),
            base.join("shot.png")
        );

        save_picker.navigate(sub.clone());
        assert_eq!(save_picker.current_dir, sub);
        assert_eq!(
            save_picker.resolved_selection().unwrap(),
            sub.join("shot.png")
        );

        let folder_picker = FilePickerState::new(
            FilePickerTarget::SettingsSaveDir,
            "Folder".into(),
            Some(base.clone()),
            String::new(),
        );
        // Folder mode lists only directories.
        assert!(folder_picker.entries.iter().all(|e| e.is_dir));
        assert_eq!(folder_picker.resolved_selection().unwrap(), base);

        let _ = std::fs::remove_dir_all(&base);
    }
}
