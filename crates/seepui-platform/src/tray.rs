//! Cross-platform system tray / macOS menu bar status icon and native macOS application menu bar.
//!
//! - **macOS**: installs both a top-right `NSStatusBar` template icon with dropdown menu AND the
//!   native top-left Apple Application Menu Bar (`SeePUI -> 关于SeePUI / 设置… / 历史记录 / 开始截图 / 钉住剪贴板 / 隐藏 / 退出`).
//!   Intentionally avoids binding `PredefinedMenuItem::undo/redo/copy/select_all` in `NSMenu` so
//!   AppKit never swallows `Cmd+Z` / `Cmd+Shift+Z` / `Cmd+C` / `Cmd+A` before CPUI receives them.
//! - **Windows**: installs a native taskbar notification tray icon (`Shell_NotifyIconW`) with context menu.
//! - **Linux**: installs a pure-Rust D-Bus StatusNotifierItem + DBusMenu tray icon (`ksni` over
//!   `zbus`/`async-io`), eliminating runtime dependencies on GTK3, `libayatana-appindicator3`, and
//!   `libxdo` so AppImages run out of the box on both Wayland (COSMIC, KDE, GNOME) and X11.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::{Mutex, OnceLock};

use seepui_core::{TrayClickAction, TrayConfig};
#[cfg(target_os = "macos")]
use tray_icon::menu::Submenu;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

const STATUS_ICON_SIZE: u32 = 32;

/// Commands dispatched from the system tray icon or native macOS application menu bar into `SeePuiApp::update`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenSettings,
    OpenHistory,
    OpenAbout,
    Capture,
    PinFromClipboard,
    CodeImageFromClipboard,
    Quit,
}

/// Localized labels used to construct the tray menu and macOS native menu bar.
#[derive(Debug, Clone)]
pub struct TrayLabels {
    pub app_name: String,
    pub tooltip: String,
    pub capture: String,
    pub pin_clipboard: String,
    pub code_image: String,
    pub history: String,
    pub settings: String,
    pub about: String,
    pub quit: String,
    pub edit_menu: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            app_name: "SeePUI".into(),
            tooltip: "SeePUI".into(),
            capture: "Capture".into(),
            pin_clipboard: "Pin Clipboard".into(),
            code_image: "Code Image from Clipboard".into(),
            history: "History".into(),
            settings: "Settings…".into(),
            about: "About SeePUI".into(),
            quit: "Quit SeePUI".into(),
            edit_menu: "Edit".into(),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_CAPTURE: &str = "seepui.tray.capture";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_PIN: &str = "seepui.tray.pin";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_CODE_IMAGE: &str = "seepui.tray.code_image";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_HISTORY: &str = "seepui.tray.history";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_SETTINGS: &str = "seepui.tray.settings";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_ABOUT: &str = "seepui.tray.about";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_TRAY_QUIT: &str = "seepui.tray.quit";

#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_ABOUT: &str = "seepui.app.about";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_SETTINGS: &str = "seepui.app.settings";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_HISTORY: &str = "seepui.app.history";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_CAPTURE: &str = "seepui.app.capture";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_PIN: &str = "seepui.app.pin";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_CODE_IMAGE: &str = "seepui.app.code_image";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ID_APP_QUIT: &str = "seepui.app.quit";

fn command_for_click_action(action: TrayClickAction) -> Option<TrayCommand> {
    match action {
        TrayClickAction::OpenMenu => None,
        TrayClickAction::Capture => Some(TrayCommand::Capture),
        TrayClickAction::PinFromClipboard => Some(TrayCommand::PinFromClipboard),
        TrayClickAction::CodeImageFromClipboard => Some(TrayCommand::CodeImageFromClipboard),
        TrayClickAction::OpenHistory => Some(TrayCommand::OpenHistory),
        TrayClickAction::OpenSettings => Some(TrayCommand::OpenSettings),
        TrayClickAction::OpenAbout => Some(TrayCommand::OpenAbout),
        TrayClickAction::Quit => Some(TrayCommand::Quit),
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct MenuDispatchState {
    tx: Sender<TrayCommand>,
    on_command: Arc<dyn Fn() + Send + Sync>,
    click_config: TrayConfig,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
static MENU_DISPATCH: OnceLock<Mutex<Option<MenuDispatchState>>> = OnceLock::new();
#[cfg(any(target_os = "macos", target_os = "windows"))]
static HANDLER_INSTALLED: OnceLock<()> = OnceLock::new();

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn command_for_menu_id(id: &MenuId) -> Option<TrayCommand> {
    match id.as_ref() {
        ID_TRAY_CAPTURE | ID_APP_CAPTURE => Some(TrayCommand::Capture),
        ID_TRAY_PIN | ID_APP_PIN => Some(TrayCommand::PinFromClipboard),
        ID_TRAY_CODE_IMAGE | ID_APP_CODE_IMAGE => Some(TrayCommand::CodeImageFromClipboard),
        ID_TRAY_HISTORY | ID_APP_HISTORY => Some(TrayCommand::OpenHistory),
        ID_TRAY_SETTINGS | ID_APP_SETTINGS => Some(TrayCommand::OpenSettings),
        ID_TRAY_ABOUT | ID_APP_ABOUT => Some(TrayCommand::OpenAbout),
        ID_TRAY_QUIT | ID_APP_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

/// Holds the live OS tray icon and native macOS menu bar items alive for the lifetime of the app.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct DesktopTrayService {
    tray_icon: TrayIcon,
    /// Colour the tray glyph was last drawn in (tracks the Windows taskbar theme).
    #[cfg(target_os = "windows")]
    glyph_rgb: (u8, u8, u8),
    #[cfg(target_os = "macos")]
    _app_menu: Menu,
    tray_capture: MenuItem,
    tray_pin: MenuItem,
    tray_code_image: MenuItem,
    tray_history: MenuItem,
    tray_settings: MenuItem,
    tray_about: MenuItem,
    tray_quit: MenuItem,
    #[cfg(target_os = "macos")]
    app_about: MenuItem,
    #[cfg(target_os = "macos")]
    app_settings: MenuItem,
    #[cfg(target_os = "macos")]
    app_history: MenuItem,
    #[cfg(target_os = "macos")]
    app_capture: MenuItem,
    #[cfg(target_os = "macos")]
    app_pin: MenuItem,
    #[cfg(target_os = "macos")]
    app_code_image: MenuItem,
    #[cfg(target_os = "macos")]
    app_quit: MenuItem,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl DesktopTrayService {
    /// Initializes the OS tray / status bar icon (and macOS native Apple menu bar).
    ///
    /// Must be called on the UI main thread (e.g. during `cpui::App::update`).
    pub fn start<F>(
        labels: &TrayLabels,
        click_config: TrayConfig,
        on_command: F,
    ) -> Result<(Self, Receiver<TrayCommand>), String>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let (tx, rx) = channel();
        let on_command: Arc<dyn Fn() + Send + Sync> = Arc::new(on_command);
        let dispatch_slot = MENU_DISPATCH.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = dispatch_slot.lock() {
            *guard = Some(MenuDispatchState {
                tx,
                on_command: Arc::clone(&on_command),
                click_config,
            });
        }
        // Watch before reading the theme below, so a switch in between is not missed.
        #[cfg(target_os = "windows")]
        windows_theme::watch(Arc::clone(&on_command));

        HANDLER_INSTALLED.get_or_init(|| {
            MenuEvent::set_event_handler(Some(|event: MenuEvent| {
                if let Some(cmd) = command_for_menu_id(event.id())
                    && let Some(slot) = MENU_DISPATCH.get()
                    && let Ok(guard) = slot.lock()
                    && let Some(state) = guard.as_ref()
                {
                    let _ = state.tx.send(cmd);
                    (state.on_command)();
                }
            }));
            TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
                let TrayIconEvent::Click {
                    button,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                else {
                    return;
                };
                if let Some(slot) = MENU_DISPATCH.get()
                    && let Ok(guard) = slot.lock()
                    && let Some(state) = guard.as_ref()
                {
                    let action = match button {
                        MouseButton::Left => state.click_config.left_click,
                        MouseButton::Right => state.click_config.right_click,
                        _ => return,
                    };
                    if let Some(cmd) = command_for_click_action(action) {
                        let _ = state.tx.send(cmd);
                        (state.on_command)();
                    }
                }
            }));
        });

        // Build tray dropdown menu (shared structure across macOS / Windows / Linux).
        let tray_capture = MenuItem::with_id(ID_TRAY_CAPTURE, &labels.capture, true, None);
        let tray_pin = MenuItem::with_id(ID_TRAY_PIN, &labels.pin_clipboard, true, None);
        let tray_code_image = MenuItem::with_id(ID_TRAY_CODE_IMAGE, &labels.code_image, true, None);
        let tray_history = MenuItem::with_id(ID_TRAY_HISTORY, &labels.history, true, None);
        let tray_settings = MenuItem::with_id(
            ID_TRAY_SETTINGS,
            &labels.settings,
            true,
            Some(Accelerator::new(Some(Modifiers::SUPER), Code::Comma)),
        );
        let tray_about = MenuItem::with_id(ID_TRAY_ABOUT, &labels.about, true, None);
        let tray_quit = MenuItem::with_id(
            ID_TRAY_QUIT,
            &labels.quit,
            true,
            Some(Accelerator::new(Some(Modifiers::SUPER), Code::KeyQ)),
        );

        let tray_menu = Menu::new();
        tray_menu
            .append_items(&[
                &tray_capture,
                &tray_pin,
                &tray_code_image,
                &tray_history,
                &PredefinedMenuItem::separator(),
                &tray_settings,
                &tray_about,
                &PredefinedMenuItem::separator(),
                &tray_quit,
            ])
            .map_err(|e| format!("failed to build tray menu: {e}"))?;

        let glyph_rgb = status_glyph_rgb();
        let icon = build_status_icon(glyph_rgb)?;
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(tray_menu))
            .with_menu_on_left_click(click_config.left_click == TrayClickAction::OpenMenu)
            .with_menu_on_right_click(click_config.right_click == TrayClickAction::OpenMenu)
            .with_tooltip(&labels.tooltip)
            .with_icon(icon);
        #[cfg(target_os = "macos")]
        {
            // Template icon automatically adapts to macOS Light/Dark menu bar & wallpaper tinting.
            builder = builder.with_icon_as_template(true);
        }
        let tray_icon = builder
            .build()
            .map_err(|e| format!("failed to create system tray icon: {e}"))?;

        // macOS: install the native top-left Apple application menu bar (`SeePUI`).
        // Note: intentionally omit `PredefinedMenuItem::undo/redo/copy/select_all` so AppKit
        // never intercepts `Cmd+Z`, `Cmd+Shift+Z`, `Cmd+C`, `Cmd+A` ahead of CPUI's key dispatch.
        #[cfg(target_os = "macos")]
        let (
            app_menu,
            app_about,
            app_settings,
            app_history,
            app_capture,
            app_pin,
            app_code_image,
            app_quit,
        ) = {
            let app_about = MenuItem::with_id(ID_APP_ABOUT, &labels.about, true, None);
            let app_settings = MenuItem::with_id(
                ID_APP_SETTINGS,
                &labels.settings,
                true,
                Some(Accelerator::new(Some(Modifiers::SUPER), Code::Comma)),
            );
            let app_history = MenuItem::with_id(ID_APP_HISTORY, &labels.history, true, None);
            let app_capture = MenuItem::with_id(ID_APP_CAPTURE, &labels.capture, true, None);
            let app_pin = MenuItem::with_id(ID_APP_PIN, &labels.pin_clipboard, true, None);
            let app_code_image =
                MenuItem::with_id(ID_APP_CODE_IMAGE, &labels.code_image, true, None);
            let app_quit = MenuItem::with_id(
                ID_APP_QUIT,
                &labels.quit,
                true,
                Some(Accelerator::new(Some(Modifiers::SUPER), Code::KeyQ)),
            );

            let app_submenu = Submenu::new(&labels.app_name, true);
            app_submenu
                .append_items(&[
                    &app_about,
                    &PredefinedMenuItem::separator(),
                    &app_settings,
                    &app_history,
                    &PredefinedMenuItem::separator(),
                    &app_capture,
                    &app_pin,
                    &app_code_image,
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::hide(None),
                    &PredefinedMenuItem::hide_others(None),
                    &PredefinedMenuItem::show_all(None),
                    &PredefinedMenuItem::separator(),
                    &app_quit,
                ])
                .map_err(|e| format!("failed to build macOS app menu: {e}"))?;

            let app_menu = Menu::new();
            app_menu
                .append_items(&[&app_submenu])
                .map_err(|e| format!("failed to assemble macOS menu bar: {e}"))?;
            crate::overlay_window::set_process_name(&labels.app_name);
            app_menu.init_for_nsapp();

            (
                app_menu,
                app_about,
                app_settings,
                app_history,
                app_capture,
                app_pin,
                app_code_image,
                app_quit,
            )
        };

        Ok((
            Self {
                tray_icon,
                #[cfg(target_os = "windows")]
                glyph_rgb,
                #[cfg(target_os = "macos")]
                _app_menu: app_menu,
                tray_capture,
                tray_pin,
                tray_code_image,
                tray_history,
                tray_settings,
                tray_about,
                tray_quit,
                #[cfg(target_os = "macos")]
                app_about,
                #[cfg(target_os = "macos")]
                app_settings,
                #[cfg(target_os = "macos")]
                app_history,
                #[cfg(target_os = "macos")]
                app_capture,
                #[cfg(target_os = "macos")]
                app_pin,
                #[cfg(target_os = "macos")]
                app_code_image,
                #[cfg(target_os = "macos")]
                app_quit,
            },
            rx,
        ))
    }

    /// Updates menu item texts live when the user switches the UI language in Settings.
    pub fn update_labels(&mut self, labels: &TrayLabels) {
        self.tray_capture.set_text(&labels.capture);
        self.tray_pin.set_text(&labels.pin_clipboard);
        self.tray_code_image.set_text(&labels.code_image);
        self.tray_history.set_text(&labels.history);
        self.tray_settings.set_text(&labels.settings);
        self.tray_about.set_text(&labels.about);
        self.tray_quit.set_text(&labels.quit);
        let _ = self.tray_icon.set_tooltip(Some(&labels.tooltip));
        #[cfg(target_os = "macos")]
        {
            self.app_about.set_text(&labels.about);
            self.app_settings.set_text(&labels.settings);
            self.app_history.set_text(&labels.history);
            self.app_capture.set_text(&labels.capture);
            self.app_pin.set_text(&labels.pin_clipboard);
            self.app_code_image.set_text(&labels.code_image);
            self.app_quit.set_text(&labels.quit);
        }
    }

    /// Updates left- and right-click tray behaviors live when changed in Settings.
    pub fn update_click_config(&mut self, click_config: TrayConfig) {
        if let Some(slot) = MENU_DISPATCH.get()
            && let Ok(mut guard) = slot.lock()
            && let Some(state) = guard.as_mut()
        {
            state.click_config = click_config;
        }
        self.tray_icon
            .set_show_menu_on_left_click(click_config.left_click == TrayClickAction::OpenMenu);
        self.tray_icon
            .set_show_menu_on_right_click(click_config.right_click == TrayClickAction::OpenMenu);
    }

    /// Redraws the tray glyph after the Windows taskbar switched between light and dark. Cheap
    /// when nothing changed, so call it on every update pass (UI thread). No-op elsewhere.
    pub fn sync_taskbar_theme(&mut self) {
        #[cfg(target_os = "windows")]
        if windows_theme::take_changed() {
            let rgb = status_glyph_rgb();
            if rgb != self.glyph_rgb
                && let Ok(icon) = build_status_icon(rgb)
                && self.tray_icon.set_icon(Some(icon)).is_ok()
            {
                self.glyph_rgb = rgb;
            }
        }
    }
}

/// Pure-Rust Linux StatusNotifierItem (`ksni`) tray implementation.
#[cfg(all(unix, not(target_os = "macos")))]
struct LinuxKsniTray {
    labels: TrayLabels,
    icon_argb: Vec<u8>,
    left_click: TrayClickAction,
    tx: Sender<TrayCommand>,
    on_command: Arc<dyn Fn() + Send + Sync>,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl LinuxKsniTray {
    fn emit(&self, cmd: TrayCommand) {
        let _ = self.tx.send(cmd);
        (self.on_command)();
    }

    fn standard_item<T: ksni::Tray>(
        label: &str,
        cmd: TrayCommand,
        emit_fn: fn(&mut T, TrayCommand),
    ) -> ksni::MenuItem<T> {
        ksni::menu::StandardItem {
            label: escape_dbus_menu_label(label),
            activate: Box::new(move |tray: &mut T| emit_fn(tray, cmd)),
            ..Default::default()
        }
        .into()
    }

    fn build_menu<T: ksni::Tray>(&self, emit_fn: fn(&mut T, TrayCommand)) -> Vec<ksni::MenuItem<T>> {
        vec![
            Self::standard_item(&self.labels.capture, TrayCommand::Capture, emit_fn),
            Self::standard_item(
                &self.labels.pin_clipboard,
                TrayCommand::PinFromClipboard,
                emit_fn,
            ),
            Self::standard_item(
                &self.labels.code_image,
                TrayCommand::CodeImageFromClipboard,
                emit_fn,
            ),
            Self::standard_item(&self.labels.history, TrayCommand::OpenHistory, emit_fn),
            ksni::MenuItem::Separator,
            Self::standard_item(&self.labels.settings, TrayCommand::OpenSettings, emit_fn),
            Self::standard_item(&self.labels.about, TrayCommand::OpenAbout, emit_fn),
            ksni::MenuItem::Separator,
            Self::standard_item(&self.labels.quit, TrayCommand::Quit, emit_fn),
        ]
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: STATUS_ICON_SIZE as i32,
            height: STATUS_ICON_SIZE as i32,
            data: self.icon_argb.clone(),
        }]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.labels.tooltip.clone(),
            ..Default::default()
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
struct LinuxKsniMenuTray(LinuxKsniTray);

#[cfg(all(unix, not(target_os = "macos")))]
impl ksni::Tray for LinuxKsniMenuTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "dev.seepui.app".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn title(&self) -> String {
        self.0.labels.app_name.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.0.icon_pixmap()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        self.0.tool_tip()
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.0.build_menu(|tray, cmd| tray.0.emit(cmd))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
struct LinuxKsniActivateTray(LinuxKsniTray);

#[cfg(all(unix, not(target_os = "macos")))]
impl ksni::Tray for LinuxKsniActivateTray {
    const MENU_ON_ACTIVATE: bool = false;

    fn id(&self) -> String {
        "dev.seepui.app".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn title(&self) -> String {
        self.0.labels.app_name.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if let Some(cmd) = command_for_click_action(self.0.left_click) {
            self.0.emit(cmd);
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.0.icon_pixmap()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        self.0.tool_tip()
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.0.build_menu(|tray, cmd| tray.0.emit(cmd))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
enum LinuxTrayHandle {
    MenuOnActivate(ksni::blocking::Handle<LinuxKsniMenuTray>),
    CustomActivate(ksni::blocking::Handle<LinuxKsniActivateTray>),
}

#[cfg(all(unix, not(target_os = "macos")))]
impl LinuxTrayHandle {
    fn spawn(
        labels: &TrayLabels,
        icon_argb: &[u8],
        left_click: TrayClickAction,
        tx: &Sender<TrayCommand>,
        on_command: &Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        use ksni::blocking::TrayMethods;

        let make_inner = || LinuxKsniTray {
            labels: labels.clone(),
            icon_argb: icon_argb.to_vec(),
            left_click,
            tx: tx.clone(),
            on_command: Arc::clone(on_command),
        };

        // Prefer a spec-compliant well-known D-Bus name, falling back to anonymous registration
        // in sandboxed environments (e.g. Flatpak) where owning a bus name is restricted.
        if left_click == TrayClickAction::OpenMenu {
            let handle = match LinuxKsniMenuTray(make_inner()).spawn() {
                Ok(h) => h,
                Err(first_err) => LinuxKsniMenuTray(make_inner())
                    .disable_dbus_name(true)
                    .spawn()
                    .map_err(|_| {
                        format!("failed to create Linux StatusNotifierItem tray: {first_err}")
                    })?,
            };
            Ok(Self::MenuOnActivate(handle))
        } else {
            let handle = match LinuxKsniActivateTray(make_inner()).spawn() {
                Ok(h) => h,
                Err(first_err) => LinuxKsniActivateTray(make_inner())
                    .disable_dbus_name(true)
                    .spawn()
                    .map_err(|_| {
                        format!("failed to create Linux StatusNotifierItem tray: {first_err}")
                    })?,
            };
            Ok(Self::CustomActivate(handle))
        }
    }

    fn shutdown(&self) {
        match self {
            Self::MenuOnActivate(h) => {
                let _ = h.shutdown();
            }
            Self::CustomActivate(h) => {
                let _ = h.shutdown();
            }
        }
    }
}

/// Holds the live OS tray icon alive for the lifetime of the app.
#[cfg(all(unix, not(target_os = "macos")))]
pub struct DesktopTrayService {
    handle: LinuxTrayHandle,
    labels: TrayLabels,
    icon_argb: Vec<u8>,
    tx: Sender<TrayCommand>,
    on_command: Arc<dyn Fn() + Send + Sync>,
    click_config: TrayConfig,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl DesktopTrayService {
    /// Initializes the Linux StatusNotifierItem tray icon over D-Bus without requiring GTK,
    /// `libayatana-appindicator3`, or `libxdo`.
    pub fn start<F>(
        labels: &TrayLabels,
        click_config: TrayConfig,
        on_command: F,
    ) -> Result<(Self, Receiver<TrayCommand>), String>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let (tx, rx) = channel();
        let on_command: Arc<dyn Fn() + Send + Sync> = Arc::new(on_command);
        let icon_argb = rgba_to_argb_network_order(render_status_glyph_rgba(status_glyph_rgb()));

        let handle = LinuxTrayHandle::spawn(
            labels,
            &icon_argb,
            click_config.left_click,
            &tx,
            &on_command,
        )?;

        Ok((
            Self {
                handle,
                labels: labels.clone(),
                icon_argb,
                tx,
                on_command,
                click_config,
            },
            rx,
        ))
    }

    /// Updates menu item texts live when the user switches the UI language in Settings.
    pub fn update_labels(&mut self, labels: &TrayLabels) {
        self.labels = labels.clone();
        let updated = labels.clone();
        match &self.handle {
            LinuxTrayHandle::MenuOnActivate(h) => {
                let _ = h.update(move |tray| {
                    tray.0.labels = updated;
                });
            }
            LinuxTrayHandle::CustomActivate(h) => {
                let _ = h.update(move |tray| {
                    tray.0.labels = updated;
                });
            }
        }
    }

    /// Updates tray click behavior live when changed in Settings.
    ///
    /// On Linux StatusNotifierItem, right-click is owned by the desktop panel (always opens the
    /// DBusMenu), while left-click (`Activate`) switches between opening the menu and dispatching
    /// the configured action.
    pub fn update_click_config(&mut self, click_config: TrayConfig) {
        if click_config == self.click_config {
            return;
        }
        let prev_menu = self.click_config.left_click == TrayClickAction::OpenMenu;
        let next_menu = click_config.left_click == TrayClickAction::OpenMenu;
        self.click_config = click_config;

        if prev_menu == next_menu {
            if let LinuxTrayHandle::CustomActivate(h) = &self.handle {
                let left_click = click_config.left_click;
                let _ = h.update(move |tray| {
                    tray.0.left_click = left_click;
                });
            }
            return;
        }

        self.handle.shutdown();
        if let Ok(new_handle) = LinuxTrayHandle::spawn(
            &self.labels,
            &self.icon_argb,
            click_config.left_click,
            &self.tx,
            &self.on_command,
        ) {
            self.handle = new_handle;
        }
    }

    /// No-op on Linux (Windows taskbar theme sync only).
    pub fn sync_taskbar_theme(&mut self) {}
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Drop for DesktopTrayService {
    fn drop(&mut self) {
        self.handle.shutdown();
    }
}

/// Colour of the status glyph: black on macOS, where it is a template image the system tints.
#[cfg(target_os = "macos")]
fn status_glyph_rgb() -> (u8, u8, u8) {
    (0, 0, 0)
}

#[cfg(not(target_os = "macos"))]
fn status_glyph_rgb() -> (u8, u8, u8) {
    #[cfg(target_os = "windows")]
    let light_taskbar = windows_theme::taskbar_uses_light_theme();
    #[cfg(not(target_os = "windows"))]
    let light_taskbar = None;
    tray_glyph_rgb(light_taskbar)
}

/// Monochrome tray glyph colour on Windows and Linux: dark on a light taskbar, light on a dark
/// one or when the taskbar colour is unknown.
#[cfg(not(target_os = "macos"))]
fn tray_glyph_rgb(light_taskbar: Option<bool>) -> (u8, u8, u8) {
    if light_taskbar == Some(true) {
        (24, 24, 27)
    } else {
        (244, 244, 245)
    }
}

/// Reads and watches the Windows taskbar theme (`SystemUsesLightTheme`).
#[cfg(target_os = "windows")]
mod windows_theme {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};

    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD,
        RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
    };
    use windows::core::{PCWSTR, w};

    const PERSONALIZE_KEY: PCWSTR =
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

    /// Set by the watcher thread after the Personalize key changed.
    static CHANGED: AtomicBool = AtomicBool::new(false);

    /// `Some(true)` for a light taskbar, `None` when the value is missing (older Windows, whose
    /// taskbar is always dark).
    pub fn taskbar_uses_light_theme() -> Option<bool> {
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE_KEY,
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&mut size),
            )
        };
        status.is_ok().then_some(value != 0)
    }

    pub fn take_changed() -> bool {
        CHANGED.swap(false, Ordering::AcqRel)
    }

    /// Starts (once) a thread that blocks on the Personalize key and calls `wake` after each
    /// change, so `App::update` redraws the tray glyph on the UI thread.
    pub fn watch(wake: Arc<dyn Fn() + Send + Sync>) {
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(move || {
            let _ = std::thread::Builder::new()
                .name("seepui-taskbar-theme".into())
                .spawn(move || {
                    let mut hkey = HKEY::default();
                    if unsafe {
                        RegOpenKeyExW(
                            HKEY_CURRENT_USER,
                            PERSONALIZE_KEY,
                            Some(0),
                            KEY_NOTIFY,
                            &mut hkey,
                        )
                    }
                    .is_err()
                    {
                        return;
                    }
                    // Blocks until a value under the key is written.
                    while unsafe {
                        RegNotifyChangeKeyValue(hkey, false, REG_NOTIFY_CHANGE_LAST_SET, None, false)
                    }
                    .is_ok()
                    {
                        CHANGED.store(true, Ordering::Release);
                        wake();
                    }
                    unsafe {
                        let _ = RegCloseKey(hkey);
                    }
                });
        });
    }
}

/// Procedurally renders a crisp 32x32 RGBA status bar icon matching the SeePUI brand:
/// precision viewfinder corner brackets framing the geometric CPUI "C" + cube dot mark.
fn render_status_glyph_rgba((r, g, b): (u8, u8, u8)) -> Vec<u8> {
    let mut rgba = vec![0u8; (STATUS_ICON_SIZE * STATUS_ICON_SIZE * 4) as usize];

    let mut set_px = |x: i32, y: i32, alpha: u8| {
        if x < 0 || y < 0 || x >= STATUS_ICON_SIZE as i32 || y >= STATUS_ICON_SIZE as i32 {
            return;
        }
        let idx = ((y as u32 * STATUS_ICON_SIZE + x as u32) * 4) as usize;
        if alpha > rgba[idx + 3] {
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = alpha;
        }
    };

    let mut fill_rect = |x0: i32, y0: i32, w: i32, h: i32| {
        for y in y0..(y0 + h) {
            for x in x0..(x0 + w) {
                set_px(x, y, 255);
            }
        }
    };

    // Four precision viewfinder corner brackets (outer box 2..30, arm length 7, thickness 3).
    let m = 2;
    let max = 30;
    let arm = 7;
    let t = 3;
    // Top-left
    fill_rect(m, m, arm, t);
    fill_rect(m, m, t, arm);
    // Top-right
    fill_rect(max - arm, m, arm, t);
    fill_rect(max - t, m, t, arm);
    // Bottom-left
    fill_rect(m, max - t, arm, t);
    fill_rect(m, max - arm, t, arm);
    // Bottom-right
    fill_rect(max - arm, max - t, arm, t);
    fill_rect(max - t, max - arm, t, arm);

    // Centered geometric CPUI "C" + floating cube dot inside the viewfinder.
    fill_rect(9, 9, 3, 14); // Left spine of C
    fill_rect(9, 9, 12, 3); // Top arm of C
    fill_rect(9, 20, 12, 3); // Bottom arm of C
    fill_rect(17, 14, 5, 4); // Floating CPUI cube dot

    rgba
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn build_status_icon(rgb: (u8, u8, u8)) -> Result<Icon, String> {
    let rgba = render_status_glyph_rgba(rgb);
    Icon::from_rgba(rgba, STATUS_ICON_SIZE, STATUS_ICON_SIZE)
        .map_err(|e| format!("failed to build tray RGBA icon: {e}"))
}

/// Escapes underscores for DBusMenu (`StandardItem::label`), where a single `_` marks a mnemonic.
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn escape_dbus_menu_label(label: &str) -> String {
    label.replace('_', "__")
}

/// Converts interleaved RGBA8 bytes into ARGB32 network byte order (`[A, R, G, B]`) expected by
/// the Freedesktop StatusNotifierItem `IconPixmap` property.
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
fn rgba_to_argb_network_order(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.as_chunks_mut::<4>().0 {
        px.rotate_right(1);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn tray_glyph_is_dark_only_on_a_light_taskbar() {
        assert_eq!(tray_glyph_rgb(Some(true)), (24, 24, 27));
        assert_eq!(tray_glyph_rgb(Some(false)), (244, 244, 245));
        // Unknown (Linux, or Windows without the value) keeps the light glyph.
        assert_eq!(tray_glyph_rgb(None), (244, 244, 245));
    }

    #[test]
    fn dbus_menu_label_escapes_underscores() {
        assert_eq!(escape_dbus_menu_label("SeePUI"), "SeePUI");
        assert_eq!(escape_dbus_menu_label("copy_image"), "copy__image");
    }

    #[test]
    fn rgba_converts_to_argb_network_order() {
        assert_eq!(
            rgba_to_argb_network_order(vec![10, 20, 30, 255, 1, 2, 3, 128]),
            vec![255, 10, 20, 30, 128, 1, 2, 3]
        );
    }

    #[test]
    fn click_actions_map_to_expected_tray_commands() {
        assert_eq!(command_for_click_action(TrayClickAction::OpenMenu), None);
        assert_eq!(
            command_for_click_action(TrayClickAction::Capture),
            Some(TrayCommand::Capture)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::PinFromClipboard),
            Some(TrayCommand::PinFromClipboard)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::CodeImageFromClipboard),
            Some(TrayCommand::CodeImageFromClipboard)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::OpenHistory),
            Some(TrayCommand::OpenHistory)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::OpenSettings),
            Some(TrayCommand::OpenSettings)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::OpenAbout),
            Some(TrayCommand::OpenAbout)
        );
        assert_eq!(
            command_for_click_action(TrayClickAction::Quit),
            Some(TrayCommand::Quit)
        );
    }
}
