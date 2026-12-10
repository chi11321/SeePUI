use cpui::{Key, Style, Ui, t};

use crate::app::SeePuiApp;

/// Renders the compact About SeePUI window showing the brand icon, title, and version number.
pub fn render(app: &mut SeePuiApp, ui: &mut Ui<'_>) {
    if ui.take_key(Key::Escape) {
        app.notify_foreground_window_closed();
        ui.close_window();
        return;
    }

    let muted = ui.theme().muted_foreground;
    let brand_icon = app.icons.brand(144);

    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .p(24)
            .gap(10)
            .items_center()
            .justify_center(),
    )
    .children(|ui| {
        ui.image(&brand_icon).size(72.0, 72.0);

        ui.container(Style::column().gap(4).items_center())
            .children(|ui| {
                ui.container(Style::row().items_center())
                    .text_size(18)
                    .children(|ui| {
                        ui.text(t!("app-title"));
                    });
                ui.container(Style::row().items_center())
                    .text_size(12.5)
                    .text_color(muted)
                    .children(|ui| {
                        ui.text(t!("about-version", version = env!("CARGO_PKG_VERSION")));
                    });
            });
    });
}
