#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod icons;
mod shortcut_ui;
mod state;
mod text_raster;
mod update;
mod windows;

use cpui::Options;
use seepui_core::AppConfig;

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

    seepui_platform::set_process_name("SeePUI");
    let config = AppConfig::load_or_default(AppConfig::default_path());
    i18n::install(&config.language);

    let open_main_on_startup = std::env::args()
        .skip(1)
        .any(|arg| arg == "--show" || arg == "--settings");

    let app = SeePuiApp::new(config, open_main_on_startup);

    // Run resident in the background by default; pass `--show` / `--settings` to open the Settings window immediately.
    let options = Options::new("SeePUI")
        .app_id("dev.seepui.app")
        .icon(icons::render_app_icon_bitmap(64));
    cpui::run_in_background(options, app)
}
