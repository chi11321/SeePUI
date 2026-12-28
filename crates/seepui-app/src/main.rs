#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod icons;
mod shortcut_ui;
mod state;
mod text_raster;
mod update;
mod windows;

use cpui::{Color, Options, Theme};
use seepui_core::AppConfig;
use seepui_platform::InstanceRole;

use crate::app::SeePuiApp;

fn main() -> Result<(), cpui::Error> {
    // Headless Apple Vision OCR worker subprocess: dispatch BEFORE AppKit/CPUI/tray initialize so
    // the helper has zero Dock icon / GUI overhead and macOS reclaims all Vision/Espresso RAM on exit.
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == seepui_ocr::APPLE_VISION_WORKER_ARG)
    {
        seepui_ocr::run_apple_vision_ocr_worker();
        return Ok(());
    }

    let args: Vec<String> = std::env::args().skip(1).collect();

    // After a Windows self-update restart, wait for the old instance to exit and remove its
    // `.old` executable before claiming the single-instance mutex.
    update::handle_post_update_startup(&args);

    // One SeePUI per session: a later launch asks the running one to show Settings and exits. A
    // login launch that finds SeePUI already running exits quietly.
    let instance = match seepui_platform::single_instance::acquire() {
        InstanceRole::Primary(guard) => guard,
        InstanceRole::Secondary => {
            if !args.iter().any(|arg| arg == seepui_platform::AUTOSTART_ARG) {
                seepui_platform::single_instance::notify_primary_show();
            }
            return Ok(());
        }
    };

    seepui_platform::set_process_name("SeePUI");
    let config = AppConfig::load_or_default(AppConfig::default_path());
    i18n::install(&config.language);

    let open_main_on_startup = opens_settings_on_launch(&args, config.show_settings_on_launch);

    let app = SeePuiApp::new(config, open_main_on_startup, instance);

    let options = Options::new("SeePUI")
        .app_id("dev.seepui.app")
        .themes(seepui_light_theme(), seepui_dark_theme())
        .icon(icons::render_app_icon_bitmap(64));
    cpui::run_in_background(options, app)
}

/// Light theme kept close to CPUI 0.2 colors: white text on the success/warning fills.
fn seepui_light_theme() -> Theme {
    Theme {
        success_foreground: Color::hex(0xffffff),
        warning_foreground: Color::hex(0xffffff),
        ..Theme::light()
    }
}

/// Dark theme kept close to CPUI 0.2 colors: white text on accent/danger fills (CPUI 0.3 switched
/// these to black, which turned e.g. the switch knob dark when toggled on).
fn seepui_dark_theme() -> Theme {
    Theme {
        accent_foreground: Color::hex(0xffffff),
        danger_foreground: Color::hex(0xffffff),
        ..Theme::dark()
    }
}

/// Whether this launch opens the Settings window or stays in the tray. `--show` / `--settings`
/// always open it; a login launch (`--autostart`) always stays in the tray; any other launch
/// follows the "Show Settings on launch" setting.
fn opens_settings_on_launch(args: &[String], show_settings_on_launch: bool) -> bool {
    if args.iter().any(|arg| arg == "--show" || arg == "--settings") {
        return true;
    }
    if args.iter().any(|arg| arg == seepui_platform::AUTOSTART_ARG) {
        return false;
    }
    show_settings_on_launch
}

#[cfg(test)]
mod tests {
    use super::opens_settings_on_launch;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn launch_flags_and_setting_decide_whether_settings_opens() {
        assert!(!opens_settings_on_launch(&args(&[]), false));
        assert!(opens_settings_on_launch(&args(&[]), true));
        assert!(!opens_settings_on_launch(&args(&["--autostart"]), true));
        assert!(opens_settings_on_launch(&args(&["--show"]), false));
        assert!(opens_settings_on_launch(&args(&["--settings"]), false));
        assert!(opens_settings_on_launch(&args(&["--autostart", "--show"]), false));
    }
}
