#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod icons;
mod shortcut_ui;
mod state;
mod text_raster;
mod windows;

use cpui::Options;
use seepui_core::AppConfig;

use crate::app::SeePuiApp;

fn main() -> Result<(), cpui::Error> {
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
