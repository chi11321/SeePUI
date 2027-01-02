use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui::{
    App, AppControl, Bitmap, ClipboardImage, FileDialogOutcome, Frame, Options, Rect, Ui, Waker,
    Window, t,
};
use seepui_capture::{
    CaptureError, FastRegionCapturer, ScreenCapturer, ScrollStitchConfig, ScrollStitchOutcome,
    ScrollStitcher, SmartSelector, WindowTarget,
};
use seepui_core::{
    AppConfig, HistoryAction, HistoryStore, Point, Rect as CoreRect, RgbaColor, RgbaImage,
    ScreenshotFormat,
};
use seepui_codeimage::{CodeImageOptions, Language as CodeLanguage};
use seepui_editor::ToolKind;
use seepui_ocr::{OcrBackendPreference, OcrDownloadTarget, OcrOptions, OcrRouter};
use seepui_platform::{
    ClipboardService, DesktopTrayService, GlobalHotkeyService, HotkeyAction, NativeDialogOutcome,
    TrayCommand, TrayLabels,
};

use crate::icons::LucideIconCache;
use crate::state::{
    AppState, AutoScrollDirection, AxProbeHandle, AxProbeRequest, AxProbeResult, CaptureSession,
    CaptureStage, FilePickerState, FilePickerTarget, LiveScrollSession, MonitorOverlay,
    OcrDownloadState, OcrDownloadWorkerMessage, OcrWorkerMessage, PendingCodeImage, PinWindowState,
    ScrollWorkerMessage, SettingsTab, SpilledDocumentBackup, about_window, capture_overlay_title,
    capture_overlay_window, capture_toolbar_window, code_image_language_window, file_picker_window,
    pin_window, pin_window_title, scroll_frame_window, scroll_preview_window,
};
use crate::windows;

pub const CAPTURE_TOOLBAR_TITLE: &str = "SeePUI Toolbar";
pub const SCROLL_FRAME_TITLE: &str = "SeePUI Scroll Frame";
pub const SCROLL_PREVIEW_TITLE: &str = "SeePUI Scroll Preview";
const SAVE_DIALOG_ID: &str = "seepui-save-capture";
const OCR_MODEL_IDLE_EVICT_AFTER: Duration = Duration::from_secs(45);

/// Result of an asynchronous background History thumbnail decode + downscale.
struct HistoryThumbResult {
    generation: u64,
    id: u64,
    thumb: Option<RgbaImage>,
}

/// Result of an asynchronous History Copy or Pin background file load.
enum HistoryActionResult {
    CopyReadyPng(Vec<u8>),
    PinReady(RgbaImage),
}

/// Request sent to the persistent background `seepui-codeimage` worker thread.
enum CodeImageJob {
    /// Auto-detect the language from clipboard text, and render+encode PNG immediately if detected.
    DetectAndRender {
        source: String,
        opts: CodeImageOptions,
    },
    /// Render+encode PNG for an explicit language chosen in the language picker dialog.
    Render {
        source: String,
        opts: CodeImageOptions,
    },
    /// Render the sample snippet for the Settings preview (no PNG, no clipboard).
    Preview {
        generation: u64,
        opts: CodeImageOptions,
    },
}

/// The snippet the Settings preview renders: a doc comment in Chinese shows the CJK fallback and
/// the comment slant, and the rest touches every common token color.
const CODE_IMAGE_PREVIEW_SOURCE: &str = "use std::time::Duration;

/// 截图完成后，编码为 PNG 并写入剪贴板
pub fn copy_capture(image: &RgbaImage, delay: u64) -> Result<()> {
    let png = encode_png(image)?;
    std::thread::sleep(Duration::from_millis(delay));
    clipboard::write_png(&png)?;
    Ok(())
}
";

/// How long the code image settings must stay unchanged before the preview re-renders.
const CODE_IMAGE_PREVIEW_SETTLE: Duration = Duration::from_millis(150);
/// Smallest gap between the preview's card and the edges of its box, in logical pixels.
const CODE_IMAGE_PREVIEW_MARGIN: f32 = 16.0;

/// Result delivered from the background `seepui-codeimage` worker thread back to the UI thread.
enum CodeImageWorkerResult {
    NeedsLanguagePicker {
        source: String,
    },
    Rendered {
        language: CodeLanguage,
        /// The pixels behind `png`, kept until the copy: Windows writes them as `CF_DIBV5`
        /// beside the PNG, which needs no open window.
        image: RgbaImage,
        png: Vec<u8>,
    },
    Failed(String),
    /// The Settings preview numbered `generation`.
    Preview {
        generation: u64,
        image: Result<RgbaImage, String>,
    },
}

/// What the toolbar customization tab's drag preview paints in its custom area: the icon bitmap
/// plus the box geometry/colors the settings UI computed for the current frame.
pub struct ToolbarDragPreviewPaint {
    pub bitmap: Bitmap,
    pub radius: f32,
    pub icon_size: f32,
    pub accent: cpui::Color,
    pub border: cpui::Color,
    pub shadow: cpui::Color,
    pub opacity: f32,
}

/// Main CPUI application controller coordinating background lifecycle, global OS hotkeys,
/// the Settings main window (`Window::MAIN`), multi-monitor fullscreen capture overlays,
/// native floating toolbar window, live scroll-capture frame/preview, and frameless Pin windows.
pub struct SeePuiApp {
    pub state: AppState,
    pub icons: LucideIconCache,
    capturer: Box<dyn ScreenCapturer>,
    ocr_router: Arc<OcrRouter>,
    last_ocr_used_at: Option<Instant>,
    pending_ocr_rx: Option<Receiver<OcrWorkerMessage>>,
    pending_ocr_download_rx: Option<Receiver<OcrDownloadWorkerMessage>>,
    pending_update_rx: Option<Receiver<Result<crate::update::ReleaseInfo, String>>>,
    pending_update_install_rx: Option<Receiver<crate::update::UpdateWorkerMessage>>,
    update_install_cancel: Option<Arc<AtomicBool>>,
    clipboard: ClipboardService,
    hotkey_service: Option<GlobalHotkeyService>,
    hotkey_rx: Option<Receiver<HotkeyAction>>,
    hotkey_init_attempted: bool,
    tray_service: Option<DesktopTrayService>,
    tray_rx: Option<Receiver<TrayCommand>>,
    tray_init_attempted: bool,
    /// This process's single-instance claim; its listener starts on the first `update`.
    instance_guard: Option<seepui_platform::InstanceGuard>,
    /// "Show Settings" requests from later launches of SeePUI.
    instance_rx: Option<Receiver<()>>,
    waker: Option<Waker>,
    open_main_on_startup: bool,
    /// Tracks whether the macOS Dock icon is currently shown (`Regular`) vs hidden (`Accessory`).
    dock_icon_visible: Option<bool>,
    /// Scheduled capture after hiding Settings (`Window::MAIN`) so it doesn't appear in the screenshot.
    pending_capture_at: Option<Instant>,
    /// Whether the scheduled capture locks the active monitor's full screen immediately into Editing mode.
    pending_capture_fullscreen: bool,
    /// Monitor IDs whose fullscreen overlay windows were opened for the current/previous session.
    active_overlay_monitors: Vec<u32>,
    /// Reopen the locked monitor's overlay window after finishing or cancelling live scroll capture.
    pending_reopen_overlay_after_scroll: bool,
    /// Restore `Window::MAIN` when the capture overlay closes if capture was triggered from Settings.
    restore_main_after_capture: bool,
    pending_restore_main: bool,
    /// Close all capture overlays, floating toolbar, and scroll auxiliary windows on next `update()`.
    pending_close_capture: bool,
    /// Return OS keyboard focus to the active capture overlay (e.g. after switching to Text tool on toolbar).
    pending_focus_overlay: bool,
    /// Encoded image bytes (in `pending_save_format`) awaiting confirmation from CPUI's native Save dialog.
    pending_save_bytes: Option<Vec<u8>>,
    /// Dimensions `(width, height)` of the image awaiting Save dialog confirmation.
    pending_save_dims: (u32, u32),
    /// Output format of `pending_save_bytes`.
    pending_save_format: ScreenshotFormat,
    /// Separate PNG bytes for History when `pending_save_format != ScreenshotFormat::Png`.
    pending_save_history_png: Option<Vec<u8>>,
    /// History action type for the pending Save dialog (`Save` vs `Scroll`).
    pending_save_action: HistoryAction,
    /// Result of the native Save dialog running on a worker thread (Windows / Linux), drained by `update()`.
    save_dialog_rx: Option<Receiver<NativeDialogOutcome>>,
    /// Tracks whether `file_picker_window()` has been observed open so closing it via OS chrome
    /// cleanly cancels any pending Save capture.
    file_picker_window_seen: bool,
    /// On Linux (Wayland `set_visible(false)` is a no-op in winit), close capture windows before
    /// launching the native Save dialog so the fullscreen surface never covers it, and reopen on cancel.
    #[cfg(target_os = "linux")]
    pending_linux_save_dialog: Option<(String, &'static str, &'static [&'static str])>,
    #[cfg(target_os = "linux")]
    pending_restore_capture_after_save: bool,
    /// Single background worker request queue for asynchronous History thumbnail decoding.
    history_thumb_req_tx: Option<Sender<(u64, u64, PathBuf)>>,
    /// Background worker result queue for asynchronous History thumbnail decoding.
    history_thumb_res_rx: Option<Receiver<HistoryThumbResult>>,
    /// Generation counter bumped on cache clear / tab leave so queued stale jobs skip decoding.
    history_thumb_gen: Arc<AtomicU64>,
    /// History entry IDs currently queued/decoding on the background thumbnail worker.
    history_thumb_pending: HashSet<u64>,
    /// History entry IDs whose backing PNG failed to decode.
    history_thumb_failed: HashSet<u64>,
    /// Channel delivering asynchronous History Copy / Pin results back to the UI thread.
    history_action_tx: Sender<HistoryActionResult>,
    history_action_rx: Receiver<HistoryActionResult>,
    /// Persistent background worker request/result channels for clipboard code-image detection,
    /// rendering, and PNG encoding (keeps the worker's `FontSystem` warm without blocking the UI).
    code_image_req_tx: Option<Sender<CodeImageJob>>,
    code_image_res_rx: Option<Receiver<CodeImageWorkerResult>>,
    /// PNG bytes the next UI pass copies: History Copy loads, and code images the direct copy in
    /// `update` could not place.
    pending_clipboard_png: Option<Vec<u8>>,
    /// Deferred post-window-close memory trim timestamp so `release_unused_memory()` runs AFTER
    /// CPUI destroys closed windows' framebuffers / `IOSurface`s and AppKit drains autorelease pools.
    pending_memory_trim_at: Option<Instant>,
    /// Drag preview drawn by the settings window's toolbar customization tab this frame.
    pub(crate) toolbar_drag_preview: Option<ToolbarDragPreviewPaint>,
}

impl SeePuiApp {
    pub fn new(
        mut config: AppConfig,
        open_main_on_startup: bool,
        instance_guard: seepui_platform::InstanceGuard,
    ) -> Self {
        seepui_capture::cleanup_stale_scroll_temp_files();
        config.launch_at_login = seepui_platform::is_autostart_enabled();
        // Rewrite the login entry so ones written by older versions gain `--autostart` (and a moved
        // executable is followed). Debug builds leave it alone so `cargo run` never points the
        // user's login entry at a target/debug binary.
        if config.launch_at_login && !cfg!(debug_assertions) {
            let _ = seepui_platform::set_autostart_enabled(true);
        }
        let (history_action_tx, history_action_rx) = channel();
        Self {
            state: AppState::new(config),
            icons: LucideIconCache::default(),
            capturer: seepui_capture::platform::default_capturer(),
            ocr_router: Arc::new(OcrRouter::with_apple_vision_subprocess()),
            last_ocr_used_at: None,
            pending_ocr_rx: None,
            pending_ocr_download_rx: None,
            pending_update_rx: None,
            pending_update_install_rx: None,
            update_install_cancel: None,
            clipboard: ClipboardService,
            hotkey_service: None,
            hotkey_rx: None,
            hotkey_init_attempted: false,
            tray_service: None,
            tray_rx: None,
            tray_init_attempted: false,
            instance_guard: Some(instance_guard),
            instance_rx: None,
            waker: None,
            open_main_on_startup,
            dock_icon_visible: None,
            pending_capture_at: None,
            pending_capture_fullscreen: false,
            active_overlay_monitors: Vec::new(),
            pending_reopen_overlay_after_scroll: false,
            restore_main_after_capture: false,
            pending_restore_main: false,
            pending_close_capture: false,
            pending_focus_overlay: false,
            pending_save_bytes: None,
            pending_save_dims: (0, 0),
            pending_save_format: ScreenshotFormat::Png,
            pending_save_history_png: None,
            pending_save_action: HistoryAction::Save,
            save_dialog_rx: None,
            file_picker_window_seen: false,
            #[cfg(target_os = "linux")]
            pending_linux_save_dialog: None,
            #[cfg(target_os = "linux")]
            pending_restore_capture_after_save: false,
            history_thumb_req_tx: None,
            history_thumb_res_rx: None,
            history_thumb_gen: Arc::new(AtomicU64::new(0)),
            history_thumb_pending: HashSet::new(),
            history_thumb_failed: HashSet::new(),
            history_action_tx,
            history_action_rx,
            code_image_req_tx: None,
            code_image_res_rx: None,
            pending_clipboard_png: None,
            pending_memory_trim_at: None,
            toolbar_drag_preview: None,
        }
    }

    /// Schedules `seepui_platform::release_unused_memory()` ~260ms from now so heap/zone relief
    /// runs AFTER CPUI processes queued window closes and drops Retina framebuffers/`IOSurface`s.
    pub fn schedule_memory_trim(&mut self) {
        self.pending_memory_trim_at = Some(Instant::now() + Duration::from_millis(260));
        self.schedule_wake(Duration::from_millis(280));
    }

    /// Exposes the shared OCR router so Settings can inspect live local model readiness.
    pub fn ocr_router(&self) -> &OcrRouter {
        &self.ocr_router
    }

    /// Shows or hides the macOS Dock icon and foreground menu bar presence.
    fn set_dock_visible(&mut self, visible: bool) {
        if self.dock_icon_visible != Some(visible) {
            seepui_platform::set_dock_visible(visible);
            self.dock_icon_visible = Some(visible);
        }
    }

    /// Synchronizes macOS Dock visibility with open Settings / About windows:
    /// visible while Settings or About is open (or scheduled to restore after capture),
    /// hidden (`Accessory`) once closed so SeePUI remains unobtrusively in the menu bar.
    fn sync_dock_visibility(&mut self, app: &AppControl<'_>, opened_foreground_window: bool) {
        let has_settings = app.windows().contains(&Window::MAIN)
            && (app.is_window_visible(Window::MAIN)
                || self.restore_main_after_capture
                || self.pending_restore_main);
        let has_about = app.windows().contains(&about_window());
        let want_dock = opened_foreground_window
            || has_settings
            || has_about
            || self.restore_main_after_capture
            || self.pending_restore_main;
        self.set_dock_visible(want_dock);
    }

    /// Schedules a quick update wake after closing Settings or About so macOS Dock visibility
    /// updates immediately once the window is removed from `AppControl::windows()`.
    pub fn notify_foreground_window_closed(&mut self) {
        self.schedule_wake(Duration::from_millis(20));
        self.schedule_memory_trim();
    }

    /// Releases transient auxiliary state and caches associated with an active capture session.
    fn cleanup_capture_aux_state(&mut self) {
        self.pending_ocr_rx = None;
        if let Some(dl) = self.state.ocr_download.as_mut() {
            dl.auto_rerun_capture = false;
        }
        self.pending_reopen_overlay_after_scroll = false;
        crate::text_raster::clear_watermark_mask_cache();
    }

    fn build_tray_labels() -> TrayLabels {
        TrayLabels {
            app_name: t!("app-title").to_string(),
            tooltip: t!("app-title").to_string(),
            capture: t!("menu-capture").to_string(),
            pin_clipboard: t!("menu-pin-clipboard").to_string(),
            code_image: t!("menu-code-image").to_string(),
            history: t!("menu-history").to_string(),
            settings: t!("menu-settings").to_string(),
            about: t!("menu-about").to_string(),
            quit: t!("menu-quit").to_string(),
            edit_menu: t!("menu-edit").to_string(),
        }
    }

    /// Refreshes localized status bar / tray menu and macOS application menu bar labels.
    pub fn refresh_tray_labels(&mut self) {
        if let Some(tray) = self.tray_service.as_mut() {
            tray.update_labels(&Self::build_tray_labels());
        }
    }

    /// Updates left- and right-click tray icon behaviors live when changed in Settings.
    pub fn refresh_tray_click_config(&mut self) {
        if let Some(tray) = self.tray_service.as_mut() {
            tray.update_click_config(self.state.config.tray);
        }
    }

    /// Dynamically lowers/restores macOS capture overlay & toolbar window levels so native IME
    /// candidate windows (rendered at `CGWindowLevel = 20`) appear cleanly above the overlay
    /// during on-canvas Text input or Watermark label editing.
    pub fn sync_capture_ime_window_level(&mut self) {
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };
        let want_ime = session.stage == CaptureStage::Editing
            && !session.is_scroll_active()
            && (session.text_draft.is_some()
                || session.document.active_tool == ToolKind::Watermark);
        if want_ime != session.ime_window_level_active {
            let titles: Vec<String> = session
                .monitors
                .iter()
                .map(|m| capture_overlay_title(m.monitor_id))
                .collect();
            seepui_platform::set_capture_ime_window_level(
                &titles,
                Some(CAPTURE_TOOLBAR_TITLE),
                want_ime,
            );
            session.ime_window_level_active = want_ime;
        }
    }

    /// Flattens the active capture document without consuming `session` (used when the Save dialog
    /// may be cancelled and the session restored), preserving HDR highlights on unannotated pixels.
    fn flatten_session_cropped(session: &CaptureSession) -> RgbaImage {
        let has_anns = !session.document.annotations().is_empty();
        let mut flattened = session
            .document
            .flatten_with(crate::text_raster::composite_single_text_or_watermark);
        if has_anns && let Some(mut hdr) = flattened.take_hdr() {
            hdr.apply_sdr_diff(session.document.base_image().as_bytes(), flattened.as_bytes());
            flattened.set_hdr(Some(hdr));
        }
        match session.selection_rect {
            Some(r) => flattened
                .crop_or_into(r)
                .unwrap_or_else(|_| RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT)),
            None => flattened,
        }
    }

    /// Consumes `session` to flatten & crop in place with zero redundant base-image clone,
    /// preserving HDR highlights on unannotated pixels.
    fn take_flattened_cropped(session: CaptureSession) -> RgbaImage {
        let sel = session.selection_rect;
        let has_anns = !session.document.annotations().is_empty();
        let orig_sdr = if has_anns && session.document.base_image().is_hdr() {
            Some(session.document.base_image().as_bytes().to_vec())
        } else {
            None
        };
        let mut flattened = session
            .document
            .into_flattened_with(crate::text_raster::composite_single_text_or_watermark);
        if has_anns && let (Some(orig), Some(mut hdr)) = (orig_sdr, flattened.take_hdr()) {
            hdr.apply_sdr_diff(&orig, flattened.as_bytes());
            flattened.set_hdr(Some(hdr));
        }
        match sel {
            Some(r) => flattened
                .crop_or_into(r)
                .unwrap_or_else(|_| RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT)),
            None => flattened,
        }
    }

    /// Records an already-encoded PNG into persistent disk-backed History without re-encoding.
    pub fn record_history_png(
        &mut self,
        width: u32,
        height: u32,
        png_bytes: &[u8],
        action: HistoryAction,
        saved_path: Option<PathBuf>,
    ) {
        if self
            .state
            .history
            .record_encoded_png(
                &self.state.history_dir,
                width,
                height,
                png_bytes,
                action,
                saved_path,
            )
            .is_ok()
        {
            let valid_ids: HashSet<u64> =
                self.state.history.entries().iter().map(|e| e.id).collect();
            self.state
                .history_thumbs
                .retain(|id, _| valid_ids.contains(id));
            self.history_thumb_pending
                .retain(|id| valid_ids.contains(id));
            self.history_thumb_failed
                .retain(|id| valid_ids.contains(id));
        }
    }

    /// Clears all cached History thumbnails, cancels queued stale decodes, and returns freed heap pages.
    pub fn clear_history_thumbs(&mut self) {
        let had_any = !self.state.history_thumbs.is_empty()
            || !self.history_thumb_pending.is_empty()
            || !self.history_thumb_failed.is_empty();
        self.history_thumb_gen.fetch_add(1, Ordering::Relaxed);
        self.state.history_thumbs.clear();
        self.history_thumb_pending.clear();
        self.history_thumb_failed.clear();
        if had_any {
            seepui_platform::release_unused_memory();
            self.schedule_memory_trim();
        }
    }

    /// Drops the Code Image tab's preview once it is out of sight (another tab, or Settings
    /// closed); it renders again when the tab comes back.
    pub fn release_code_image_preview(&mut self) {
        let preview = &mut self.state.code_image_preview;
        if preview.image.is_none() && preview.requested.is_none() {
            return;
        }
        preview.clear();
        self.schedule_memory_trim();
    }

    /// Frees what only the Settings window shows, when it closes or hides.
    pub fn release_settings_caches(&mut self) {
        self.clear_history_thumbs();
        self.release_code_image_preview();
    }

    /// Lazily starts the single persistent background worker thread for History thumbnail decoding.
    fn ensure_history_thumb_worker(&mut self) {
        if self.history_thumb_req_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = channel::<(u64, u64, PathBuf)>();
        let (res_tx, res_rx) = channel::<HistoryThumbResult>();
        let gen_counter = Arc::clone(&self.history_thumb_gen);
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("seepui-history-thumb".into())
            .spawn(move || {
                while let Ok((job_gen, id, path)) = req_rx.recv() {
                    if gen_counter.load(Ordering::Relaxed) != job_gen {
                        continue;
                    }
                    let thumb = RgbaImage::load_png_thumbnail(&path, 320, 200).ok();
                    let _ = res_tx.send(HistoryThumbResult {
                        generation: job_gen,
                        id,
                        thumb,
                    });
                    if let Some(w) = waker.as_ref() {
                        w.wake();
                    }
                    seepui_platform::release_unused_memory();
                }
            });
        self.history_thumb_req_tx = Some(req_tx);
        self.history_thumb_res_rx = Some(res_rx);
    }

    /// Returns a cached History preview thumbnail, or enqueues an asynchronous background decode
    /// without blocking the UI thread.
    pub fn get_or_load_history_thumb(&mut self, id: u64) -> Option<Bitmap> {
        if let Some(bmp) = self.state.history_thumbs.get(&id) {
            return Some(bmp.clone());
        }
        if self.history_thumb_pending.contains(&id) || self.history_thumb_failed.contains(&id) {
            return None;
        }
        let entry = self.state.history.entries().iter().find(|e| e.id == id)?;
        let path = HistoryStore::entry_image_path(&self.state.history_dir, entry);
        self.ensure_history_thumb_worker();
        if let Some(tx) = self.history_thumb_req_tx.as_ref() {
            let current_gen = self.history_thumb_gen.load(Ordering::Relaxed);
            self.history_thumb_pending.insert(id);
            let _ = tx.send((current_gen, id, path));
        }
        None
    }

    /// Asynchronously reads a saved history PNG off the UI thread and queues it for clipboard copy.
    pub fn copy_history_entry(&mut self, id: u64) {
        let Some(entry) = self.state.history.entries().iter().find(|e| e.id == id) else {
            return;
        };
        let path = HistoryStore::entry_image_path(&self.state.history_dir, entry);
        let tx = self.history_action_tx.clone();
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("seepui-history-copy".into())
            .spawn(move || {
                if let Ok(bytes) = std::fs::read(&path) {
                    let _ = tx.send(HistoryActionResult::CopyReadyPng(bytes));
                    if let Some(w) = waker.as_ref() {
                        w.wake();
                    }
                }
            });
    }

    /// Asynchronously decodes a saved history PNG off the UI thread and opens it as a Pin window.
    pub fn pin_history_entry(&mut self, id: u64) {
        let Some(entry) = self.state.history.entries().iter().find(|e| e.id == id) else {
            return;
        };
        let path = HistoryStore::entry_image_path(&self.state.history_dir, entry);
        let tx = self.history_action_tx.clone();
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("seepui-history-pin".into())
            .spawn(move || {
                if let Ok(image) = RgbaImage::load_png(&path) {
                    let _ = tx.send(HistoryActionResult::PinReady(image));
                    if let Some(w) = waker.as_ref() {
                        w.wake();
                    }
                }
            });
    }

    /// Opens the persistent history storage folder in the OS file manager.
    pub fn open_history_folder(&self) {
        let _ = std::fs::create_dir_all(&self.state.history_dir);
        let _ = seepui_platform::open_directory(&self.state.history_dir);
    }

    /// Deletes a single screenshot from History and removes its thumbnail from memory.
    pub fn delete_history_entry(&mut self, id: u64) {
        let _ = self.state.history.delete(&self.state.history_dir, id);
        self.state.history_thumbs.remove(&id);
        self.history_thumb_pending.remove(&id);
        self.history_thumb_failed.remove(&id);
    }

    /// Clears all screenshots from History and releases all cached thumbnails.
    pub fn clear_history(&mut self) {
        let _ = self.state.history.clear(&self.state.history_dir);
        self.clear_history_thumbs();
    }

    /// Starts a background check of the latest GitHub Release (no-op while one is running).
    pub fn start_update_check(&mut self) {
        if self.pending_update_rx.is_some() || self.pending_update_install_rx.is_some() {
            return;
        }
        self.state.update_status = crate::state::UpdateStatus::Checking;
        let (tx, rx) = channel();
        self.pending_update_rx = Some(rx);
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("seepui-update-check".into())
            .spawn(move || {
                let _ = tx.send(crate::update::fetch_latest_release());
                if let Some(w) = waker.as_ref() {
                    w.wake();
                }
            });
        if spawned.is_err() {
            self.pending_update_rx = None;
            self.state.update_status = crate::state::UpdateStatus::Failed {
                error: "failed to start worker thread".into(),
                release: None,
                can_self_update: false,
            };
        }
    }

    fn poll_update_check(&mut self) {
        use crate::state::UpdateStatus;
        let Some(rx) = self.pending_update_rx.as_ref() else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("update worker stopped".to_string()),
        };
        self.pending_update_rx = None;
        self.state.update_status = match result {
            Ok(info) if crate::update::is_newer(&info.version, env!("CARGO_PKG_VERSION")) => {
                let can_self_update =
                    info.asset.is_some() && crate::update::UpdateTarget::detect().is_some();
                UpdateStatus::Available {
                    release: info,
                    can_self_update,
                }
            }
            Ok(_) => UpdateStatus::UpToDate,
            Err(e) => UpdateStatus::Failed {
                error: e,
                release: None,
                can_self_update: false,
            },
        };
    }

    /// Starts benchmarking GitHub mirrors, downloading the matched release package, verifying
    /// its SHA-256 digest, replacing the app in place, and restarting.
    pub fn start_update_install(&mut self) {
        use crate::state::UpdateStatus;
        if self.pending_update_install_rx.is_some() {
            return;
        }
        let release = match &self.state.update_status {
            UpdateStatus::Available {
                release,
                can_self_update: true,
            } => release.clone(),
            UpdateStatus::Failed {
                release: Some(release),
                can_self_update: true,
                ..
            } => release.clone(),
            _ => return,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let total_bytes = release
            .asset
            .as_ref()
            .and_then(|a| (a.size > 0).then_some(a.size));
        self.pending_update_install_rx = Some(rx);
        self.update_install_cancel = Some(Arc::clone(&cancel));
        self.state.update_status = UpdateStatus::Downloading {
            release: release.clone(),
            downloaded_bytes: 0,
            total_bytes,
        };

        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("seepui-update-installer".into())
            .spawn(move || {
                crate::update::download_and_install(&release, cancel, |msg| {
                    let _ = tx.send(msg);
                    if let Some(w) = waker.as_ref() {
                        w.wake();
                    }
                });
            });
        if spawned.is_err() {
            self.pending_update_install_rx = None;
            self.update_install_cancel = None;
            let rel = match &self.state.update_status {
                UpdateStatus::Downloading { release, .. } => Some(release.clone()),
                _ => None,
            };
            self.state.update_status = UpdateStatus::Failed {
                error: "failed to start update worker".into(),
                release: rel,
                can_self_update: true,
            };
        }
    }

    /// Signals an in-flight mirror benchmark or download to cancel cleanly.
    pub fn cancel_update_install(&mut self) {
        if let Some(flag) = self.update_install_cancel.as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Polls self-update worker progress. Returns `true` when the app has called `app.quit()`
    /// to hand off to the newly installed version.
    fn poll_update_install(&mut self, app: &mut AppControl<'_>) -> bool {
        use crate::state::UpdateStatus;
        use crate::update::UpdateWorkerMessage;

        let Some(rx) = self.pending_update_install_rx.as_ref() else {
            return false;
        };
        let mut msgs = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(msg) => msgs.push(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        let current_release = |status: &UpdateStatus| match status {
            UpdateStatus::Downloading { release, .. }
            | UpdateStatus::Installing { release }
            | UpdateStatus::Available { release, .. } => Some(release.clone()),
            UpdateStatus::Failed { release, .. } => release.clone(),
            _ => None,
        };

        let mut finished = false;
        for msg in msgs {
            match msg {
                UpdateWorkerMessage::Downloading {
                    downloaded_bytes,
                    total_bytes,
                } => {
                    if let Some(release) = current_release(&self.state.update_status) {
                        self.state.update_status = UpdateStatus::Downloading {
                            release,
                            downloaded_bytes,
                            total_bytes,
                        };
                    }
                }
                UpdateWorkerMessage::Installing => {
                    if let Some(release) = current_release(&self.state.update_status) {
                        self.state.update_status = UpdateStatus::Installing { release };
                    }
                }
                UpdateWorkerMessage::ReadyToRestart { version } => {
                    self.pending_update_install_rx = None;
                    self.update_install_cancel = None;
                    self.state.update_status = UpdateStatus::Restarting { version };
                    // Release the single-instance lock immediately before quitting so the newly
                    // launched version claims it cleanly.
                    self.instance_guard = None;
                    app.quit();
                    return true;
                }
                UpdateWorkerMessage::Cancelled => {
                    finished = true;
                    if let Some(release) = current_release(&self.state.update_status) {
                        self.state.update_status = UpdateStatus::Available {
                            release,
                            can_self_update: true,
                        };
                    } else {
                        self.state.update_status = UpdateStatus::Idle;
                    }
                }
                UpdateWorkerMessage::Failed(error) => {
                    finished = true;
                    let release = current_release(&self.state.update_status);
                    let can_self_update = release.is_some();
                    self.state.update_status = UpdateStatus::Failed {
                        error,
                        release,
                        can_self_update,
                    };
                }
            }
        }

        if finished || disconnected {
            self.pending_update_install_rx = None;
            self.update_install_cancel = None;
            if disconnected && !finished {
                let release = current_release(&self.state.update_status);
                let can_self_update = release.is_some();
                self.state.update_status = UpdateStatus::Failed {
                    error: "update worker stopped unexpectedly".into(),
                    release,
                    can_self_update,
                };
            }
        }
        false
    }

    pub fn start_ocr_model_download(
        &mut self,
        target: OcrDownloadTarget,
        auto_rerun_capture: bool,
    ) {
        if !seepui_ocr::OCR_AVAILABLE {
            return;
        }
        if self
            .state
            .ocr_download
            .as_ref()
            .is_some_and(|d| d.in_progress)
        {
            if auto_rerun_capture
                && let Some(dl) = self.state.ocr_download.as_mut() {
                    dl.auto_rerun_capture = true;
                }
            return;
        }

        self.state.ocr_download = Some(OcrDownloadState::starting(target, auto_rerun_capture));
        let model_dir = self.state.config.ocr.model_dir.clone();
        let (tx, rx) = channel();
        self.pending_ocr_download_rx = Some(rx);
        let waker = self.waker.clone();

        let _ = std::thread::Builder::new()
            .name("seepui-ocr-downloader".into())
            .spawn(move || {
                let tx_progress = tx.clone();
                let waker_progress = waker.clone();
                let outcome = seepui_ocr::download_ocr_models(
                    target,
                    model_dir.as_deref(),
                    move |progress| {
                        let _ = tx_progress.send(OcrDownloadWorkerMessage::Progress(progress));
                        if let Some(w) = waker_progress.as_ref() {
                            w.wake();
                        }
                    },
                );
                let final_msg = match outcome {
                    Ok(_) => OcrDownloadWorkerMessage::Done,
                    Err(error) => OcrDownloadWorkerMessage::Failed { target, error },
                };
                let _ = tx.send(final_msg);
                if let Some(w) = waker.as_ref() {
                    w.wake();
                }
            });
    }

    /// Returns `true` when the global capture shortcut is actively registered with the OS.
    pub fn is_global_capture_active(&self) -> bool {
        self.hotkey_service
            .as_ref()
            .is_some_and(|service| service.is_registered(HotkeyAction::Capture))
    }

    /// Wakes the CPUI event loop immediately so `App::update` processes state transitions without delay.
    pub fn wake_now(&self) {
        if let Some(waker) = self.waker.as_ref() {
            waker.wake();
        }
    }

    /// Schedules returning OS keyboard focus to the active fullscreen capture overlay.
    pub fn request_focus_overlay(&mut self) {
        self.pending_focus_overlay = true;
        self.wake_now();
    }

    /// Synchronously hides (`NSWindow::orderOut`) every capture overlay, floating toolbar, and
    /// live scroll auxiliary window BEFORE CPUI submits a closing blank frame, completely eliminating
    /// 1-frame close flashes on Enter/Esc/Confirm/Close/Pin/Save.
    pub fn hide_all_capture_windows_immediately(&self) {
        seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
        seepui_platform::hide_window_by_title(CAPTURE_TOOLBAR_TITLE);
        seepui_platform::hide_window_by_title(SCROLL_FRAME_TITLE);
        seepui_platform::hide_window_by_title(SCROLL_PREVIEW_TITLE);
        for &mon_id in &self.active_overlay_monitors {
            seepui_platform::hide_window_by_title(&capture_overlay_title(mon_id));
        }
    }

    /// Configures `Window::MAIN` (Settings) without the default OS title bar:
    /// - macOS: native traffic lights integrated into custom drag region (`integrated_title_bar`)
    /// - Windows / Linux: frameless (`decorations(false)`) with custom drag region & window action buttons
    pub fn main_window_options() -> Options {
        let base = Options::new(t!("app-title").to_string())
            .icon(crate::icons::render_app_icon_bitmap(64))
            .size(720, 500)
            .min_size(600, 420)
            .centered();

        #[cfg(target_os = "macos")]
        {
            base.integrated_title_bar(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            base.decorations(false)
        }
    }

    /// Triggers capture from the Settings window: checks macOS Screen Recording permission first
    /// (avoiding capturing a wallpaper-only empty desktop), then hides `Window::MAIN` briefly
    /// before capturing all connected displays cleanly.
    pub fn request_capture_from_settings(&mut self, ui: &mut Ui<'_>) {
        if !seepui_capture::platform::has_screen_capture_permission() {
            let _ = seepui_capture::platform::request_screen_capture_permission();
            self.state.status_message = t!("status-capture-permission-denied").to_string();
            return;
        }
        ui.hide_window();
        self.restore_main_after_capture = true;
        self.pending_capture_fullscreen = false;
        self.pending_capture_at = Some(Instant::now() + Duration::from_millis(160));
        self.schedule_wake(Duration::from_millis(170));
    }

    fn clear_pending_save(&mut self) {
        self.pending_save_bytes = None;
        self.pending_save_dims = (0, 0);
        self.pending_save_history_png = None;
        #[cfg(target_os = "linux")]
        {
            self.pending_linux_save_dialog = None;
            self.pending_restore_capture_after_save = false;
        }
    }

    /// Marks the capture session as finished, synchronously hides & closes all overlays + toolbar +
    /// scroll windows with zero flash, and restores Settings if needed.
    pub fn finish_capture_session(&mut self, restore_settings: bool) {
        self.hide_all_capture_windows_immediately();
        self.clear_pending_save();
        self.cleanup_capture_aux_state();
        self.ocr_router.shutdown_apple_vision_worker();
        self.state.active_capture = None;
        seepui_platform::release_unused_memory();
        self.schedule_memory_trim();
        if self.state.status_message == t!("status-capture-started").to_string() {
            self.state.status_message.clear();
        }
        self.pending_close_capture = true;
        if restore_settings && std::mem::take(&mut self.restore_main_after_capture) {
            self.pending_restore_main = true;
            self.schedule_wake(Duration::from_millis(16));
        } else {
            self.restore_main_after_capture = false;
            if self.dock_icon_visible == Some(false) {
                seepui_platform::deactivate_app();
            }
            self.wake_now();
        }
    }

    /// Copies pre-encoded PNG bytes to the system clipboard.
    ///
    /// On macOS, writes `NSPasteboardTypePNG` directly to `NSPasteboard` (avoiding CPUI's
    /// `NSBitmapImageRep` -> uncompressed `TIFFRepresentation` roundtrip that allocates 2x full
    /// uncompressed RGBA memory). On other platforms, delegates to CPUI / `ClipboardService`.
    fn copy_png_to_clipboard(
        &self,
        ui: &mut Ui<'_>,
        png: Vec<u8>,
        fallback_image: Option<&RgbaImage>,
    ) -> bool {
        if self
            .clipboard
            .copy_png_with_sdr_fallback(&png, fallback_image)
            .is_ok()
        {
            return true;
        }
        if let Some(clip) = ClipboardImage::from_png(png) {
            ui.copy_image(clip);
            return true;
        }
        fallback_image.is_some_and(|img| self.clipboard.copy_image(img).is_ok())
    }

    /// Copies a CPUI [`Bitmap`] (e.g. from a Pin window) to the clipboard without macOS TIFF blowup.
    pub fn copy_bitmap_to_clipboard(&self, ui: &mut Ui<'_>, bitmap: &Bitmap) -> bool {
        let Some(clip) = ClipboardImage::from_bitmap(bitmap) else {
            return false;
        };
        if self.clipboard.copy_png_bytes(clip.png()).is_ok() {
            return true;
        }
        ui.copy_image(clip);
        true
    }

    /// Begins a smooth 120ms scrim fade-out before closing the capture overlay windows.
    /// Floating toolbar and auxiliary windows hide immediately so the exit feels crisp and clean.
    pub fn begin_capture_fade_out(&mut self, restore_settings: bool) {
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };
        if session.is_scroll_active() || session.is_closing() {
            self.finish_capture_session(restore_settings);
            return;
        }
        seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
        seepui_platform::hide_window_by_title(CAPTURE_TOOLBAR_TITLE);
        seepui_platform::hide_window_by_title(SCROLL_FRAME_TITLE);
        seepui_platform::hide_window_by_title(SCROLL_PREVIEW_TITLE);
        self.clear_pending_save();
        self.cleanup_capture_aux_state();
        if let Some(session) = self.state.active_capture.as_mut() {
            session.ax_probe = None;
            session.text_draft = None;
            session.ocr_mode = false;
            session.ocr_loading = false;
            session.color_picker_open = false;
            session.selected_annotation = None;
            session.interaction = crate::state::CanvasInteraction::Idle;
            session.closing = Some((Instant::now(), restore_settings));
        }
        self.schedule_wake(Duration::from_millis(
            CaptureSession::SCRIM_FADE_OUT_MS as u64 + 8,
        ));
        self.wake_now();
    }

    /// Flattens and copies the active cropped screenshot to the clipboard, then smoothly fades out.
    pub fn copy_active_capture_and_finish(&mut self, ui: &mut Ui<'_>) {
        if let Some(session) = self.state.active_capture.as_mut()
            && let Some(draft) = session.text_draft.take() {
                windows::capture_overlay::commit_text_draft(session, draft);
            }
        let cropped = self
            .state
            .active_capture
            .as_ref()
            .map(Self::flatten_session_cropped);
        if let Some(cropped) = cropped {
            let (w, h) = (cropped.width(), cropped.height());
            if let Ok(png) = cropped.encode_png() {
                // Drop uncompressed RGBA buffer before clipboard IPC to minimize peak RSS.
                drop(cropped);
                self.record_history_png(w, h, &png, HistoryAction::Copy, None);
                if self.copy_png_to_clipboard(ui, png, None) {
                    self.state.status_message = t!("status-copied-image").to_string();
                }
            } else {
                if self.clipboard.copy_image(&cropped).is_ok() {
                    self.state.status_message = t!("status-copied-image").to_string();
                }
                drop(cropped);
            }
        }
        self.begin_capture_fade_out(true);
    }

    /// Saves `image` directly to `config.default_save_dir` when configured, or opens CPUI's native
    /// Save dialog (`NSSavePanel` on macOS) after hiding the capture windows so it stays visible.
    /// Encodes in the configured [`ScreenshotFormat`] and immediately drops the uncompressed `RgbaImage`.
    fn start_save_image(&mut self, ui: &mut Ui<'_>, image: RgbaImage, action: HistoryAction) {
        let format = self.state.config.image_format;
        let jpeg_quality = self.state.config.jpeg_quality;
        let (w, h) = (image.width(), image.height());
        let encoded = match image.encode_with_format(format, jpeg_quality) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.state.status_message =
                    t!("status-save-failed", error = err.to_string()).to_string();
                return;
            }
        };
        // History always stores PNG; reuse `encoded` when already PNG to avoid duplicating memory.
        let history_png = if format == ScreenshotFormat::Png {
            None
        } else {
            image.encode_png().ok()
        };
        drop(image);
        self.start_save_encoded(ui, (w, h), format, encoded, history_png, action);
    }

    /// Saves already-encoded image bytes (direct save when `default_save_dir` is set, or opens the
    /// native OS Save dialog), used by both normal captures and zero-RGBA streaming scroll PNG saves.
    fn start_save_encoded(
        &mut self,
        ui: &mut Ui<'_>,
        dims: (u32, u32),
        format: ScreenshotFormat,
        encoded: Vec<u8>,
        history_png: Option<Vec<u8>>,
        action: HistoryAction,
    ) {
        let (w, h) = dims;
        let default_dir = self
            .state
            .config
            .default_save_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty());

        if let Some(dir) = default_dir {
            let target = dir.join(default_screenshot_filename(format));
            match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&target, &encoded)) {
                Ok(()) => {
                    self.state.status_message =
                        t!("status-saved-image", path = target.display().to_string()).to_string();
                    let hist_bytes = history_png.as_deref().unwrap_or(&encoded);
                    self.record_history_png(w, h, hist_bytes, action, Some(target));
                }
                Err(err) => {
                    self.state.status_message =
                        t!("status-save-failed", error = err.to_string()).to_string();
                }
            }
            drop(history_png);
            drop(encoded);
            self.finish_capture_session(true);
            ui.close_window();
            return;
        }

        // Hide elevated capture windows before presenting the native OS Save dialog.
        self.pending_save_bytes = Some(encoded);
        self.pending_save_dims = (w, h);
        self.pending_save_format = format;
        self.pending_save_history_png = history_png;
        self.pending_save_action = action;
        self.hide_all_capture_windows_immediately();
        seepui_platform::release_unused_memory();
        let (filter_name, filter_exts) = format.dialog_filter();
        // CPUI hands its dialog result to a frame of the hidden toolbar/overlay, which Windows and
        // Linux X11/Wayland do not repaint while hidden. Run the native Save dialog on a worker
        // thread with an empty parent handle and finish the save from `update()`.
        #[cfg(target_os = "windows")]
        self.spawn_save_dialog(default_screenshot_filename(format), filter_name, filter_exts);
        #[cfg(target_os = "linux")]
        {
            // On Wayland, `winit`'s `Window::set_visible(false)` is a no-op, so keeping the
            // fullscreen overlay open would cover the Save dialog. Close the capture windows now
            // (preserving `active_capture` state in memory) and spawn the Save dialog right after
            // `update()` closes any remaining capture windows; cancelling reopens the overlay.
            ui.close_window();
            self.pending_linux_save_dialog =
                Some((default_screenshot_filename(format), filter_name, filter_exts));
            self.pending_restore_capture_after_save = false;
            self.wake_now();
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        ui.show_file_dialog(
            SAVE_DIALOG_ID,
            cpui::FileDialog::save_file()
                .file_name(default_screenshot_filename(format))
                .filter(filter_name, filter_exts),
        );
    }

    /// Runs the native Save dialog on a named worker thread; the chosen path (or `None` on cancel)
    /// comes back through `save_dialog_rx` and `update()` hands it to [`Self::complete_pending_save`].
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn spawn_save_dialog(
        &mut self,
        default_name: String,
        filter_name: &'static str,
        filter_exts: &'static [&'static str],
    ) {
        let (tx, rx) = channel();
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("seepui-save-dialog".into())
            .spawn(move || {
                let chosen = seepui_platform::save_file_dialog_blocking(
                    &default_name,
                    filter_name,
                    filter_exts,
                );
                let _ = tx.send(chosen);
                if let Some(w) = waker.as_ref() {
                    w.wake();
                }
            });
        if spawned.is_ok() {
            self.save_dialog_rx = Some(rx);
        } else {
            // No dialog could be shown: restore the capture windows as if it were cancelled.
            self.complete_pending_save(None);
        }
    }

    /// Flattens, crops, and saves the active screenshot (direct save or native Save dialog).
    pub fn save_active_capture(&mut self, ui: &mut Ui<'_>) {
        if let Some(session) = self.state.active_capture.as_mut()
            && let Some(draft) = session.text_draft.take() {
                windows::capture_overlay::commit_text_draft(session, draft);
            }
        let cropped = self
            .state
            .active_capture
            .as_ref()
            .map(Self::flatten_session_cropped);
        if let Some(image) = cropped {
            self.start_save_image(ui, image, HistoryAction::Save);
        }
    }

    /// Pauses live scrolling and saves the stitched long screenshot (restoring live scroll on cancel).
    ///
    /// For PNG output (the default), streams rows directly from `PagedRows` into `png::Encoder`
    /// without ever allocating a full contiguous uncompressed RGBA buffer.
    pub fn finish_scroll_capture_and_save(&mut self, ui: &mut Ui<'_>) {
        let format = self.state.config.image_format;
        let has_default_dir = self
            .state
            .config
            .default_save_dir
            .as_ref()
            .is_some_and(|p| !p.as_os_str().is_empty());

        if format == ScreenshotFormat::Png {
            let encoded = if has_default_dir {
                self.state
                    .active_capture
                    .as_mut()
                    .and_then(|s| s.live_scroll.take())
                    .and_then(|ls| ls.take_encoded_png())
            } else {
                self.state
                    .active_capture
                    .as_mut()
                    .and_then(|s| s.live_scroll.as_mut())
                    .and_then(|ls| {
                        ls.auto_scroll_dir = AutoScrollDirection::Off;
                        ls.auto_scroll_flag
                            .store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
                        ls.pause_flag.store(true, Ordering::Relaxed);
                        ls.snapshot_encoded_png()
                    })
            };
            if let Some((dims, png)) = encoded {
                self.start_save_encoded(
                    ui,
                    dims,
                    ScreenshotFormat::Png,
                    png,
                    None,
                    HistoryAction::Scroll,
                );
                return;
            }
        } else {
            let image = if has_default_dir {
                self.state
                    .active_capture
                    .as_mut()
                    .and_then(|s| s.live_scroll.take())
                    .and_then(|ls| ls.take_full_image())
            } else {
                self.state
                    .active_capture
                    .as_mut()
                    .and_then(|s| s.live_scroll.as_mut())
                    .and_then(|ls| {
                        ls.auto_scroll_dir = AutoScrollDirection::Off;
                        ls.auto_scroll_flag
                            .store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
                        ls.pause_flag.store(true, Ordering::Relaxed);
                        ls.snapshot_full_image()
                    })
            };
            if let Some(img) = image {
                self.start_save_image(ui, img, HistoryAction::Scroll);
                return;
            }
        }

        if let Some(ls) = self
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.as_mut())
        {
            ls.pause_flag.store(false, Ordering::Relaxed);
        }
    }

    /// Polls CPUI's native Save FileDialog outcome while `pending_save_bytes` is awaiting completion.
    ///
    /// Returns `true` if the toolbar should skip normal rendering this frame (dialog still open or
    /// save completed and closed the session). On Windows the dialog runs on a worker thread
    /// instead (see [`Self::spawn_save_dialog`]), so CPUI never reports an outcome here.
    pub fn handle_pending_save_dialog(&mut self, ui: &mut Ui<'_>) -> bool {
        match ui.file_dialog_outcome(SAVE_DIALOG_ID) {
            Some(FileDialogOutcome::Chosen(paths)) if !paths.is_empty() => {
                self.complete_pending_save(paths.first().cloned());
                ui.close_window();
                true
            }
            Some(FileDialogOutcome::Unavailable) => {
                self.open_fallback_save_picker_via_ui(ui);
                true
            }
            Some(_) => {
                self.complete_pending_save(None);
                false
            }
            None => self.pending_save_bytes.is_some(),
        }
    }

    fn file_picker_window_options(title: &str) -> Options {
        let opts = Options::new(title.to_owned())
            .icon(crate::icons::render_app_icon_bitmap(64))
            .size(640, 440)
            .min_size(500, 360)
            .resizable(true)
            .decorations(false)
            .centered()
            .focused(true);
        #[cfg(target_os = "macos")]
        {
            opts.integrated_title_bar(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            opts
        }
    }

    /// Opens the built-in CPUI folder picker when the OS native folder dialog is unavailable.
    pub fn open_fallback_folder_picker(
        &mut self,
        ui: &mut Ui<'_>,
        target: FilePickerTarget,
        title: String,
        start_dir: Option<PathBuf>,
    ) {
        let picker = FilePickerState::new(target, title.clone(), start_dir, String::new());
        self.state.file_picker = Some(picker);
        self.file_picker_window_seen = false;
        ui.open_window(file_picker_window(), Self::file_picker_window_options(&title));
    }

    fn prepare_fallback_save_picker(&mut self) -> Options {
        let format = self.pending_save_format;
        let title = t!("action-save").to_string();
        let default_name = default_screenshot_filename(format);
        let picker = FilePickerState::new(
            FilePickerTarget::SaveCapture {
                default_ext: format.extension(),
            },
            title.clone(),
            None,
            default_name,
        );
        self.state.file_picker = Some(picker);
        self.file_picker_window_seen = false;
        Self::file_picker_window_options(&title)
    }

    fn open_fallback_save_picker_via_ui(&mut self, ui: &mut Ui<'_>) {
        let opts = self.prepare_fallback_save_picker();
        ui.open_window(file_picker_window(), opts);
    }

    fn open_fallback_save_picker_from_control(&mut self, app: &mut AppControl<'_>) {
        let opts = self.prepare_fallback_save_picker();
        self.set_dock_visible(true);
        app.open_window(file_picker_window(), opts);
    }

    /// Confirms the built-in fallback file/folder picker selection.
    pub fn confirm_file_picker(&mut self, ui: &mut Ui<'_>) {
        let resolved = match self.state.file_picker.as_ref() {
            Some(picker) => match picker.resolved_selection() {
                Ok(path) => (picker.target, path),
                Err(err) => {
                    if let Some(p) = self.state.file_picker.as_mut() {
                        p.error = Some(err);
                    }
                    return;
                }
            },
            None => {
                ui.close_window();
                return;
            }
        };
        self.state.file_picker = None;
        self.file_picker_window_seen = false;
        ui.close_window();

        match resolved {
            (FilePickerTarget::SaveCapture { .. }, path) => {
                self.complete_pending_save(Some(path));
            }
            (FilePickerTarget::SettingsSaveDir, dir) => {
                self.state.settings_form.save_dir_input = dir.display().to_string();
            }
            (FilePickerTarget::SettingsOcrModelDir, dir) => {
                self.state.settings_form.ocr_model_dir_input = dir.display().to_string();
            }
        }
    }

    /// Cancels the built-in fallback file/folder picker (restoring capture overlay on Save cancel).
    pub fn cancel_file_picker(&mut self, ui: &mut Ui<'_>) {
        let target = self.state.file_picker.take().map(|p| p.target);
        self.file_picker_window_seen = false;
        ui.close_window();
        if matches!(target, Some(FilePickerTarget::SaveCapture { .. })) {
            self.complete_pending_save(None);
        }
    }

    /// Finishes a Save whose native dialog has closed. With a `chosen` path, writes the pending
    /// bytes (adding the format's extension when the name has none), records History and ends the
    /// capture session, returning `true`. With `None` (cancelled), restores the hidden overlays,
    /// toolbar and scroll windows so annotations and scroll progress stay intact, returning `false`.
    fn complete_pending_save(&mut self, chosen: Option<PathBuf>) -> bool {
        let Some(raw_path) = chosen else {
            self.clear_pending_save();
            seepui_platform::release_unused_memory();
            // Restore hidden overlays & toolbar cleanly so user annotations/scroll progress stay intact.
            seepui_platform::activate_app_for_capture();
            if let Some(session) = self.state.active_capture.as_mut() {
                if let Some(ls) = session.live_scroll.as_mut() {
                    ls.pause_flag.store(false, Ordering::Relaxed);
                    let r = ls.region_logical;
                    let outset = windows::scroll_capture::SCROLL_FRAME_OUTSET;
                    seepui_platform::promote_scroll_frame_window(
                        SCROLL_FRAME_TITLE,
                        f64::from(r.x - outset),
                        f64::from(r.y - outset),
                        f64::from((r.width + outset * 2.0).max(16.0)),
                        f64::from((r.height + outset * 2.0).max(16.0)),
                    );
                    if ls.show_preview {
                        let (px, py, pw, ph) = windows::scroll_capture::compute_preview_window_rect(
                            ls.region_logical,
                            ls.monitor_bounds,
                        );
                        seepui_platform::promote_scroll_auxiliary_window(
                            SCROLL_PREVIEW_TITLE,
                            f64::from(px),
                            f64::from(py),
                            f64::from(pw),
                            f64::from(ph),
                        );
                    }
                } else {
                    let active_id = session.active_monitor_id;
                    for mon in &session.monitors {
                        let b = mon.monitor_bounds;
                        seepui_platform::promote_capture_overlay_window(
                            &capture_overlay_title(mon.monitor_id),
                            f64::from(b.x),
                            f64::from(b.y),
                            f64::from(b.width),
                            f64::from(b.height),
                            mon.monitor_id == active_id,
                        );
                    }
                    session.ime_window_level_active = false;
                }
                session.toolbar_promoted = false;
            }
            let separate_toolbar = !windows::capture_overlay::EMBEDDED_TOOLBAR_IN_OVERLAY
                || self
                    .state
                    .active_capture
                    .as_ref()
                    .is_some_and(CaptureSession::is_scroll_active);
            if separate_toolbar {
                seepui_platform::promote_capture_toolbar_window(CAPTURE_TOOLBAR_TITLE);
                let owner_title = self
                    .state
                    .active_capture
                    .as_ref()
                    .filter(|s| !s.is_scroll_active())
                    .map(|s| capture_overlay_title(s.active_monitor_id));
                seepui_platform::sync_capture_toolbar_owner(
                    CAPTURE_TOOLBAR_TITLE,
                    owner_title.as_deref(),
                );
            }
            #[cfg(target_os = "linux")]
            {
                self.pending_linux_save_dialog = None;
                self.pending_restore_capture_after_save = true;
            }
            self.wake_now();
            return false;
        };

        let bytes = self.pending_save_bytes.take();
        let history_png = self.pending_save_history_png.take();
        let (w, h) = self.pending_save_dims;
        let format = self.pending_save_format;
        let action = self.pending_save_action;
        self.clear_pending_save();
        if let Some(bytes) = bytes {
            let target = if raw_path.extension().is_none() {
                raw_path.with_extension(format.extension())
            } else {
                raw_path
            };
            match std::fs::write(&target, &bytes) {
                Ok(()) => {
                    self.state.status_message =
                        t!("status-saved-image", path = target.display().to_string()).to_string();
                    if w > 0 && h > 0 {
                        let hist_bytes = history_png.as_deref().unwrap_or(&bytes);
                        self.record_history_png(w, h, hist_bytes, action, Some(target));
                    }
                }
                Err(err) => {
                    self.state.status_message =
                        t!("status-save-failed", error = err.to_string()).to_string();
                }
            }
        }
        self.finish_capture_session(true);
        true
    }

    /// Starts high-FPS `snapit`-style live scrolling capture:
    /// - Synchronously hides frozen monitor overlays so the real window underneath is live & scrollable.
    /// - Uses a cached native [`FastRegionCapturer`] (sub-rect capture only, zero full-monitor capture)
    ///   and an amortized in-place [`ScrollStitcher`] with L1-cached 1D row profiles.
    /// - Streams compact `280px` thumbnails to the preview panel with zero full-res per-frame cloning.
    pub fn begin_scroll_capture(&mut self) {
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };
        if session.is_scroll_active() {
            return;
        }
        let Some(sel) = session.selection_rect else {
            return;
        };
        let Some(region_logical) = session.selection_screen_rect() else {
            return;
        };
        let monitor_id = session.active_monitor_id;
        let monitor_bounds = session.monitor_bounds;

        let mut initial = match session.document.base_image().crop(sel) {
            Ok(img) => img,
            Err(err) => {
                self.state.status_message =
                    t!("status-scroll-failed", error = err.to_string()).to_string();
                return;
            }
        };

        initial.set_hdr(None);
        let init_w = initial.width();
        let init_h = initial.height();
        let px_scale = (sel.width / region_logical.width.max(1.0)).clamp(1.0, 4.0);
        let mut init_stitcher = ScrollStitcher::new(ScrollStitchConfig::default().with_scale(px_scale));
        let _ = init_stitcher.push_frame_owned(initial);
        let preview_bitmap = init_stitcher
            .build_preview_thumbnail(220)
            .and_then(|t| Bitmap::from_rgba(t.width(), t.height(), t.into_arc_bytes()));
        let shared_stitcher = Arc::new(Mutex::new(init_stitcher));

        // Spill the full-screen frozen screenshot (25-100 MB SDR+HDR) to a temp file while live
        // scrolling runs, keeping only a 1x1 placeholder in `session.document`. Restored on Cancel.
        session.mosaic_baked_image = None;
        let spilled_base = SpilledDocumentBackup::spill(session.document.base_image());
        if spilled_base.is_some() {
            let _ = session
                .document
                .swap_base_image(RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT));
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let auto_scroll_flag = Arc::new(AtomicI8::new(AutoScrollDirection::Off.to_atomic()));
        let reset_flag = Arc::new(AtomicBool::new(false));
        let show_preview_flag = Arc::new(AtomicBool::new(true));
        let (tx, rx) = sync_channel::<ScrollWorkerMessage>(1);

        let worker_stitcher = Arc::clone(&shared_stitcher);
        let worker_stop = Arc::clone(&stop_flag);
        let worker_pause = Arc::clone(&pause_flag);
        let worker_auto = Arc::clone(&auto_scroll_flag);
        let worker_reset = Arc::clone(&reset_flag);
        let worker_show_preview = Arc::clone(&show_preview_flag);
        let worker_waker = self.waker.clone();

        let scroll_center_x = f64::from(region_logical.x + region_logical.width * 0.5);
        let scroll_center_y = f64::from(region_logical.y + region_logical.height * 0.5);
        let region_logical_h = region_logical.height.max(64.0);
        let region_px_h = sel.height.max(64.0);

        let _ = std::thread::Builder::new()
            .name("seepui-scroll-worker".into())
            .spawn(move || {
                use std::sync::atomic::AtomicI32;

                // Prefer cached native sub-region capturer (avoids full-monitor capture & monitor enumeration).
                let fast_cap = FastRegionCapturer::new(monitor_id, sel).ok();
                let fallback_cap = seepui_capture::platform::default_capturer();
                let capture_once = || -> seepui_capture::Result<RgbaImage> {
                    if let Some(fc) = fast_cap.as_ref() {
                        fc.capture()
                    } else {
                        fallback_cap.capture_region(monitor_id, sel)
                    }
                };

                // Brief pause so the frozen overlay hides cleanly before capturing the first live frame.
                for _ in 0..4 {
                    if worker_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }

                // Dedicated lightweight paced wheel pulser thread (snapit-style continuous pacing):
                // macOS receives smooth 60Hz pixel wheel pulses while capture/stitch runs concurrently;
                // Windows/Linux receive paced wheel notches without blocking frame capture.
                let pulse_active = Arc::new(AtomicBool::new(false));
                let pulse_delta_px = Arc::new(AtomicI32::new(-18));
                let pulse_interval_ms = Arc::new(AtomicI32::new(16));
                let pulser_stop = Arc::clone(&worker_stop);
                let pulser_active = Arc::clone(&pulse_active);
                let pulser_delta = Arc::clone(&pulse_delta_px);
                let pulser_interval = Arc::clone(&pulse_interval_ms);
                let pulser_handle = std::thread::Builder::new()
                    .name("seepui-scroll-pulser".into())
                    .spawn(move || {
                        while !pulser_stop.load(Ordering::Relaxed) {
                            if !pulser_active.load(Ordering::Acquire) {
                                std::thread::sleep(Duration::from_millis(12));
                                continue;
                            }
                            let delta = pulser_delta.load(Ordering::Relaxed);
                            let interval = pulser_interval.load(Ordering::Relaxed).clamp(12, 200) as u64;
                            if delta != 0 {
                                let _ = seepui_platform::post_scroll_wheel_at(
                                    scroll_center_x,
                                    scroll_center_y,
                                    delta,
                                );
                            }
                            std::thread::sleep(Duration::from_millis(interval));
                        }
                    })
                    .ok();

                /// RAII cursor guard inspired by `snapit::ScrollInputGuard`:
                /// warps the physical pointer into the scrollable capture region (essential on macOS
                /// where HID scroll wheel events always target the window under the physical cursor),
                /// detects deliberate user takeover (>20px cursor move, any mouse click, or any
                /// non-modifier key), and restores the user's cursor cleanly when stopping unless
                /// the user intentionally moved it away.
                struct ScrollInputGuard {
                    original_cursor: Option<(f64, f64)>,
                    anchor: Option<(f64, f64)>,
                    grace_until: Instant,
                    warped: bool,
                }

                impl ScrollInputGuard {
                    fn new() -> Self {
                        Self {
                            original_cursor: None,
                            anchor: None,
                            grace_until: Instant::now(),
                            warped: false,
                        }
                    }

                    fn engage(&mut self, target_x: f64, target_y: f64) {
                        if !self.warped {
                            self.original_cursor = seepui_platform::current_mouse_location_top_left();
                        }
                        let _ = seepui_platform::warp_cursor_top_left(target_x, target_y);
                        self.warped = true;
                        std::thread::sleep(Duration::from_millis(28));
                        self.anchor = seepui_platform::current_mouse_location_top_left()
                            .or(Some((target_x, target_y)));
                        self.grace_until = Instant::now() + Duration::from_millis(160);
                    }

                    fn release(&mut self, restore_cursor: bool) {
                        if self.warped && restore_cursor
                            && let Some((ox, oy)) = self.original_cursor {
                                let _ = seepui_platform::warp_cursor_top_left(ox, oy);
                            }
                        self.warped = false;
                        self.anchor = None;
                        self.original_cursor = None;
                    }

                    /// Returns `Some(should_restore_cursor)` if the user intervened.
                    fn check_intervention(&self) -> Option<bool> {
                        if Instant::now() < self.grace_until {
                            return None;
                        }
                        if seepui_platform::any_mouse_button_down()
                            || seepui_platform::any_non_modifier_key_down()
                        {
                            return Some(true);
                        }
                        if let (Some((ax, ay)), Some((cx, cy))) =
                            (self.anchor, seepui_platform::current_mouse_location_top_left())
                            && ((cx - ax).abs() > 20.0 || (cy - ay).abs() > 20.0) {
                                // User intentionally moved the mouse away — do NOT yank it back.
                                return Some(false);
                            }
                        None
                    }
                }

                impl Drop for ScrollInputGuard {
                    fn drop(&mut self) {
                        self.release(true);
                    }
                }

                let compute_pulse_params =
                    |gain: f32, dir: AutoScrollDirection| -> (i32, i32) {
                        let sign = match dir {
                            AutoScrollDirection::Down => -1,
                            AutoScrollDirection::Up => 1,
                            AutoScrollDirection::Off => 0,
                        };
                        let g = gain.clamp(0.20, 1.40);
                        let vps = 1.55_f32; // ~1.55 viewports/sec smooth auto-scroll
                        #[cfg(target_os = "macos")]
                        {
                            let base_ms = 16.0_f32;
                            let raw_px = region_logical_h * vps * g * (base_ms / 1000.0);
                            let max_px = (region_logical_h * 0.22).max(10.0);
                            if raw_px < 8.0 {
                                let ms = (base_ms * (8.0 / raw_px.max(1.0)))
                                    .round()
                                    .clamp(base_ms, 120.0)
                                    as i32;
                                (sign * 8, ms)
                            } else {
                                (sign * (raw_px.round().clamp(8.0, max_px) as i32), base_ms as i32)
                            }
                        }
                        #[cfg(not(target_os = "macos"))]
                        {
                            let base_ms = 36.0_f32;
                            let raw_px = region_logical_h * vps * g * (base_ms / 1000.0);
                            let max_px = (region_logical_h * 0.25).max(40.0);
                            (
                                sign * (raw_px.round().clamp(36.0, max_px) as i32),
                                base_ms as i32,
                            )
                        }
                    };

                const PREVIEW_MIN_INTERVAL: Duration = Duration::from_millis(100);
                const IDLE_FLUSH_DELAY: Duration = Duration::from_millis(110);
                const AUTO_STALL_LIMIT: u32 = 18;

                let mut guard = ScrollInputGuard::new();
                let mut active_auto_dir = AutoScrollDirection::Off;
                let mut gain: f32 = 1.0;
                let mut unchanged_streak: u32 = 0;
                let mut moved_since_flush = false;
                let mut last_motion = Instant::now();
                let mut last_grew_up = false;
                let mut rewind_pause_until: Option<Instant> = None;
                let mut last_preview_sent = Instant::now()
                    .checked_sub(Duration::from_millis(100))
                    .unwrap_or_else(Instant::now);
                let mut preview_dirty = false;

                let send_preview = |st: &mut ScrollStitcher, grew_up: bool| -> bool {
                    let preview_thumb = if worker_show_preview.load(Ordering::Relaxed) {
                        st.build_preview_thumbnail(220)
                    } else {
                        None
                    };
                    let (fw, fh) = st.dimensions();
                    let _ = tx.try_send(ScrollWorkerMessage::Stitched {
                        preview_thumb,
                        full_width: fw,
                        full_height: fh,
                        frame_count: st.frame_count(),
                        grew_up,
                    });
                    if let Some(w) = worker_waker.as_ref() {
                        w.wake();
                    }
                    true
                };

                let stop_auto = |guard: &mut ScrollInputGuard,
                                 active_auto_dir: &mut AutoScrollDirection,
                                 unchanged_streak: &mut u32,
                                 rewind_pause_until: &mut Option<Instant>,
                                 restore_cursor: bool| {
                    pulse_active.store(false, Ordering::Release);
                    worker_auto.store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
                    *active_auto_dir = AutoScrollDirection::Off;
                    *unchanged_streak = 0;
                    *rewind_pause_until = None;
                    guard.release(restore_cursor);
                    let _ = tx.try_send(ScrollWorkerMessage::AutoScrollStopped);
                    if let Some(w) = worker_waker.as_ref() {
                        w.wake();
                    }
                };

                while !worker_stop.load(Ordering::Relaxed) {
                    if worker_pause.load(Ordering::Relaxed) {
                        if active_auto_dir.is_active() {
                            pulse_active.store(false, Ordering::Release);
                            active_auto_dir = AutoScrollDirection::Off;
                            guard.release(true);
                        }
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }

                    if worker_reset.swap(false, Ordering::AcqRel) {
                        if let Ok(fresh) = capture_once() {
                            if let Ok(mut st) = worker_stitcher.lock() {
                                st.reset_with_frame_owned(fresh);
                                if send_preview(&mut st, false) {
                                    last_preview_sent = Instant::now();
                                    preview_dirty = false;
                                }
                            }
                            seepui_platform::release_unused_memory();
                        }
                        unchanged_streak = 0;
                        moved_since_flush = false;
                        last_grew_up = false;
                        gain = 1.0;
                        rewind_pause_until = None;
                    }

                    let mut desired_dir =
                        AutoScrollDirection::from_atomic(worker_auto.load(Ordering::Relaxed));
                    if desired_dir.is_active() {
                        if !active_auto_dir.is_active() || desired_dir != active_auto_dir {
                            pulse_active.store(false, Ordering::Release);
                            // Wait briefly for the toolbar button click to release before warping cursor.
                            for _ in 0..28 {
                                if worker_stop.load(Ordering::Relaxed)
                                    || !AutoScrollDirection::from_atomic(
                                        worker_auto.load(Ordering::Relaxed),
                                    )
                                    .is_active()
                                {
                                    break;
                                }
                                if !seepui_platform::any_mouse_button_down() {
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(15));
                            }
                            desired_dir = AutoScrollDirection::from_atomic(
                                worker_auto.load(Ordering::Relaxed),
                            );
                            if desired_dir.is_active() && !worker_stop.load(Ordering::Relaxed) {
                                guard.engage(scroll_center_x, scroll_center_y);
                                active_auto_dir = desired_dir;
                                gain = 1.0;
                                unchanged_streak = 0;
                                rewind_pause_until = None;
                                let (delta, interval) =
                                    compute_pulse_params(gain, active_auto_dir);
                                pulse_delta_px.store(delta, Ordering::Relaxed);
                                pulse_interval_ms.store(interval, Ordering::Relaxed);
                                pulse_active.store(true, Ordering::Release);
                            }
                        } else if let Some(restore_cursor) = guard.check_intervention() {
                            stop_auto(
                                &mut guard,
                                &mut active_auto_dir,
                                &mut unchanged_streak,
                                &mut rewind_pause_until,
                                restore_cursor,
                            );
                        } else if let Some(until) = rewind_pause_until
                            && Instant::now() >= until
                        {
                            rewind_pause_until = None;
                            let (delta, interval) = compute_pulse_params(gain, active_auto_dir);
                            pulse_delta_px.store(delta, Ordering::Relaxed);
                            pulse_interval_ms.store(interval, Ordering::Relaxed);
                            pulse_active.store(true, Ordering::Release);
                        }
                    } else if active_auto_dir.is_active() {
                        pulse_active.store(false, Ordering::Release);
                        active_auto_dir = AutoScrollDirection::Off;
                        unchanged_streak = 0;
                        rewind_pause_until = None;
                        guard.release(true);
                    }

                    let tick_start = Instant::now();
                    if let Ok(frame) = capture_once() {
                        let should_emit_preview =
                            last_preview_sent.elapsed() >= PREVIEW_MIN_INTERVAL;
                        let idle_flush_due = moved_since_flush
                            && last_motion.elapsed() >= IDLE_FLUSH_DELAY;
                        let outcome = worker_stitcher.lock().ok().and_then(|mut st| {
                            let res = st.push_frame_owned(frame).ok()?;
                            let mut emitted = false;
                            let mut flushed_up = false;
                            match res {
                                ScrollStitchOutcome::AppendedDown(_) => {
                                    if should_emit_preview {
                                        emitted = send_preview(&mut st, false);
                                    }
                                }
                                ScrollStitchOutcome::PrependedUp(_) => {
                                    flushed_up = true;
                                    if should_emit_preview {
                                        emitted = send_preview(&mut st, true);
                                    }
                                }
                                ScrollStitchOutcome::Unchanged => {
                                    if idle_flush_due {
                                        let before_above = st.dimensions().1;
                                        let _ = st.flush_pending();
                                        let after_h = st.dimensions().1;
                                        if after_h != before_above || preview_dirty {
                                            emitted = send_preview(&mut st, last_grew_up);
                                        }
                                    } else if preview_dirty && should_emit_preview {
                                        emitted = send_preview(&mut st, last_grew_up);
                                    }
                                }
                                ScrollStitchOutcome::Moved(_)
                                | ScrollStitchOutcome::LowMatch
                                | ScrollStitchOutcome::Initialized(_) => {}
                            }
                            Some((res, emitted, flushed_up))
                        });

                        if let Some((res, emitted, _flushed_up)) = outcome {
                            if emitted {
                                last_preview_sent = Instant::now();
                                preview_dirty = false;
                            }
                            match res {
                                ScrollStitchOutcome::AppendedDown(rows) => {
                                    unchanged_streak = 0;
                                    moved_since_flush = false;
                                    last_motion = Instant::now();
                                    last_grew_up = false;
                                    if !emitted {
                                        preview_dirty = true;
                                    }
                                    if active_auto_dir == AutoScrollDirection::Down {
                                        let ratio = rows as f32 / region_px_h;
                                        if ratio > 0.45 {
                                            gain = (gain * 0.72).max(0.25);
                                        } else if ratio < 0.25 {
                                            gain = (gain + 0.06).min(1.15);
                                        }
                                        let (delta, interval) =
                                            compute_pulse_params(gain, active_auto_dir);
                                        pulse_delta_px.store(delta, Ordering::Relaxed);
                                        pulse_interval_ms.store(interval, Ordering::Relaxed);
                                    }
                                }
                                ScrollStitchOutcome::PrependedUp(rows) => {
                                    unchanged_streak = 0;
                                    moved_since_flush = false;
                                    last_motion = Instant::now();
                                    last_grew_up = true;
                                    if !emitted {
                                        preview_dirty = true;
                                    }
                                    if active_auto_dir == AutoScrollDirection::Up {
                                        let ratio = rows as f32 / region_px_h;
                                        if ratio > 0.45 {
                                            gain = (gain * 0.72).max(0.25);
                                        } else if ratio < 0.25 {
                                            gain = (gain + 0.06).min(1.15);
                                        }
                                        let (delta, interval) =
                                            compute_pulse_params(gain, active_auto_dir);
                                        pulse_delta_px.store(delta, Ordering::Relaxed);
                                        pulse_interval_ms.store(interval, Ordering::Relaxed);
                                    }
                                }
                                ScrollStitchOutcome::Moved(dy) => {
                                    unchanged_streak = 0;
                                    moved_since_flush = true;
                                    last_motion = Instant::now();
                                    if dy < 0 {
                                        last_grew_up = true;
                                    } else if dy > 0 {
                                        last_grew_up = false;
                                    }
                                    if active_auto_dir.is_active()
                                        && dy.abs() as f32 > region_px_h * 0.45
                                    {
                                        gain = (gain * 0.72).max(0.25);
                                        let (delta, interval) =
                                            compute_pulse_params(gain, active_auto_dir);
                                        pulse_delta_px.store(delta, Ordering::Relaxed);
                                        pulse_interval_ms.store(interval, Ordering::Relaxed);
                                    }
                                }
                                ScrollStitchOutcome::Unchanged => {
                                    if idle_flush_due {
                                        moved_since_flush = false;
                                    }
                                    if active_auto_dir.is_active()
                                        && AutoScrollDirection::from_atomic(
                                            worker_auto.load(Ordering::Relaxed),
                                        )
                                        .is_active()
                                        && rewind_pause_until.is_none()
                                    {
                                        unchanged_streak += 1;
                                        if unchanged_streak >= AUTO_STALL_LIMIT {
                                            // Reached scroll boundary (top or bottom): flush trailing delta, stop auto-scroll, restore cursor.
                                            if let Ok(mut st) = worker_stitcher.lock() {
                                                let _ = st.flush_pending();
                                                let _ = send_preview(&mut st, last_grew_up);
                                            }
                                            stop_auto(
                                                &mut guard,
                                                &mut active_auto_dir,
                                                &mut unchanged_streak,
                                                &mut rewind_pause_until,
                                                true,
                                            );
                                        }
                                    }
                                }
                                ScrollStitchOutcome::LowMatch => {
                                    if active_auto_dir.is_active() && rewind_pause_until.is_none() {
                                        // Overshot: damp speed, briefly pause forward pulses, and nudge back to re-lock overlap.
                                        pulse_active.store(false, Ordering::Release);
                                        gain = (gain * 0.55).max(0.25);
                                        let rewind_abs = ((region_logical_h * 0.14).round() as i32)
                                            .clamp(24, 96);
                                        let rewind_px = match active_auto_dir {
                                            AutoScrollDirection::Down => rewind_abs,
                                            AutoScrollDirection::Up => -rewind_abs,
                                            AutoScrollDirection::Off => 0,
                                        };
                                        if rewind_px != 0 {
                                            let _ = seepui_platform::post_scroll_wheel_at(
                                                scroll_center_x,
                                                scroll_center_y,
                                                rewind_px,
                                            );
                                        }
                                        rewind_pause_until =
                                            Some(Instant::now() + Duration::from_millis(220));
                                    }
                                    let _ = tx.try_send(ScrollWorkerMessage::LowMatchWarning);
                                    if let Some(w) = worker_waker.as_ref() {
                                        w.wake();
                                    }
                                }
                                ScrollStitchOutcome::Initialized(_) => {}
                            }
                        }
                    }

                    // High-responsiveness ~33 FPS capture loop for both manual bidirectional scrolling & auto-scroll.
                    let target_interval = Duration::from_millis(30);
                    let remaining = target_interval.saturating_sub(tick_start.elapsed());
                    if !remaining.is_zero() && !worker_stop.load(Ordering::Relaxed) {
                        std::thread::sleep(remaining);
                    }
                    if active_auto_dir.is_active()
                        && AutoScrollDirection::from_atomic(worker_auto.load(Ordering::Relaxed))
                            .is_active()
                        && let Some(restore_cursor) = guard.check_intervention()
                    {
                        stop_auto(
                            &mut guard,
                            &mut active_auto_dir,
                            &mut unchanged_streak,
                            &mut rewind_pause_until,
                            restore_cursor,
                        );
                    }
                }

                pulse_active.store(false, Ordering::Release);
                if let Ok(mut st) = worker_stitcher.lock() {
                    let _ = st.flush_pending();
                }
                drop(guard);
                if let Some(h) = pulser_handle {
                    let _ = h.join();
                }
                seepui_platform::release_unused_memory();
            });

        session.live_scroll = Some(LiveScrollSession {
            monitor_bounds,
            region_px: sel,
            region_logical,
            frame_promoted: false,
            preview_promoted: false,
            show_preview: true,
            auto_scroll_dir: AutoScrollDirection::Off,
            last_direction_up: false,
            frame_count: 1,
            stitched_width: init_w,
            stitched_height: init_h,
            stitcher: shared_stitcher,
            preview_bitmap,
            warning_until: None,
            stop_flag,
            pause_flag,
            auto_scroll_flag,
            reset_flag,
            show_preview_flag,
            update_rx: rx,
            spilled_base,
        });
        session.selected_annotation = None;
        session.ocr_mode = false;
        session.text_draft = None;
        session.toolbar_promoted = false;

        // Detach toolbar ownership before hiding/closing overlays so Windows keeps the toolbar alive.
        seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
        // Immediately hide all frozen monitor overlays so entering live scroll has zero close flash.
        for &mon_id in &self.active_overlay_monitors {
            seepui_platform::hide_window_by_title(&capture_overlay_title(mon_id));
        }
        seepui_platform::release_unused_memory();
        self.schedule_memory_trim();
        self.wake_now();
    }

    pub fn toggle_scroll_auto(&mut self, target: AutoScrollDirection) {
        let next_dir = self
            .state
            .active_capture
            .as_ref()
            .and_then(|s| s.live_scroll.as_ref())
            .map(|ls| ls.auto_scroll_dir.toggled(target))
            .unwrap_or(AutoScrollDirection::Off);
        if next_dir.is_active() && !seepui_capture::platform::has_accessibility_permission() {
            let _ = seepui_capture::platform::request_accessibility_permission();
            if let Some(ls) = self
                .state
                .active_capture
                .as_mut()
                .and_then(|s| s.live_scroll.as_mut())
            {
                ls.warning_until = Some(Instant::now() + Duration::from_millis(2200));
            }
            self.state.status_message =
                "macOS Accessibility permission is required for Auto-Scroll".to_owned();
            self.wake_now();
            return;
        }
        if let Some(ls) = self
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.as_mut())
        {
            ls.auto_scroll_dir = next_dir;
            ls.auto_scroll_flag
                .store(next_dir.to_atomic(), Ordering::Relaxed);
            self.wake_now();
        }
    }

    pub fn toggle_scroll_preview(&mut self) {
        if let Some(ls) = self
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.as_mut())
        {
            ls.show_preview = !ls.show_preview;
            ls.show_preview_flag
                .store(ls.show_preview, Ordering::Relaxed);
            ls.preview_promoted = false;
            if ls.show_preview {
                ls.preview_bitmap = ls
                    .stitcher
                    .lock()
                    .ok()
                    .and_then(|mut st| st.build_preview_thumbnail(220))
                    .and_then(|t| Bitmap::from_rgba(t.width(), t.height(), t.into_arc_bytes()));
            } else {
                ls.preview_bitmap = None;
                seepui_platform::hide_window_by_title(SCROLL_PREVIEW_TITLE);
            }
            self.wake_now();
        }
    }

    pub fn reset_scroll_capture(&mut self) {
        if let Some(ls) = self
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.as_mut())
        {
            ls.warning_until = None;
            ls.reset_flag.store(true, Ordering::Release);
            self.wake_now();
        }
    }

    /// Commits the live stitched long screenshot into the annotation editor overlay.
    pub fn finish_scroll_capture_to_edit(&mut self) {
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };
        let Some(ls) = session.live_scroll.take() else {
            return;
        };
        seepui_platform::hide_window_by_title(SCROLL_FRAME_TITLE);
        seepui_platform::hide_window_by_title(SCROLL_PREVIEW_TITLE);
        let frames = ls.frame_count;
        let stitched = ls.take_full_image();
        drop(ls);

        if let Some(img) = stitched {
            session.replace_with_stitched_image(img);
        }
        seepui_platform::release_unused_memory();
        if let Some(mon) = session.monitor_mut(session.active_monitor_id) {
            mon.overlay_promoted = false;
        }
        self.pending_reopen_overlay_after_scroll = true;
        self.state.status_message = t!("status-scroll-stitched", frames = frames).to_string();
        self.maybe_start_silent_ocr();
        self.wake_now();
    }

    /// Copies the live stitched long screenshot straight to the clipboard and finishes the session.
    ///
    /// Streams rows directly from `PagedRows` into PNG bytes and writes `NSPasteboardTypePNG` on
    /// macOS, eliminating both the full contiguous RGBA assembly buffer (~160 MB) and the macOS
    /// `NSBitmapImageRep` -> `TIFFRepresentation` roundtrip (~320 MB).
    pub fn finish_scroll_capture_and_copy(&mut self, ui: &mut Ui<'_>) {
        let encoded = self
            .state
            .active_capture
            .as_mut()
            .and_then(|s| s.live_scroll.take())
            .and_then(|ls| ls.take_encoded_png());
        if let Some(((w, h), png)) = encoded {
            self.record_history_png(w, h, &png, HistoryAction::Scroll, None);
            if self.copy_png_to_clipboard(ui, png, None) {
                self.state.status_message = t!("status-copied-image").to_string();
            }
        }
        self.finish_capture_session(true);
        ui.close_window();
    }

    /// Pins the live stitched long screenshot directly as a scrollable `snapit`-style Pin window.
    pub fn finish_scroll_capture_and_pin(&mut self, ui: &mut Ui<'_>) {
        let Some(mut session) = self.state.active_capture.take() else {
            return;
        };
        let Some(ls) = session.live_scroll.take() else {
            self.finish_capture_session(false);
            ui.close_window();
            return;
        };
        self.hide_all_capture_windows_immediately();
        self.clear_pending_save();
        self.cleanup_capture_aux_state();
        let Some(image) = ls.take_full_image() else {
            self.finish_capture_session(false);
            ui.close_window();
            return;
        };
        let region_logical = ls.region_logical;
        let mon_bounds = ls.monitor_bounds;
        let px_scale = (ls.region_px.width / region_logical.width.max(1.0)).max(1.0);
        drop(ls);
        drop(session);

        let (w, h) = (image.width(), image.height());
        if let Ok(png) = image.encode_png() {
            self.record_history_png(w, h, &png, HistoryAction::Scroll, None);
            let _ = self.copy_png_to_clipboard(ui, png, Some(&image));
        }
        self.restore_main_after_capture = false;
        self.pending_close_capture = true;
        self.wake_now();

        let (base_size, screen_pos, is_scrollable) =
            compute_stitched_pin_geometry(&image, region_logical, mon_bounds, px_scale);
        self.open_pin_window_via_ui(ui, image, base_size, Some(screen_pos), is_scrollable);
        seepui_platform::release_unused_memory();
        self.schedule_memory_trim();
        ui.close_window();
    }

    /// Cancels live scroll capture and returns cleanly to the frozen `Editing` overlay.
    pub fn cancel_scroll_capture(&mut self) {
        if let Some(session) = self.state.active_capture.as_mut()
            && let Some(mut ls) = session.live_scroll.take() {
                seepui_platform::hide_window_by_title(SCROLL_FRAME_TITLE);
                seepui_platform::hide_window_by_title(SCROLL_PREVIEW_TITLE);
                ls.stop_flag.store(true, Ordering::Relaxed);
                let spilled = ls.spilled_base.take();
                drop(ls);
                if let Some(backup) = spilled
                    && let Some(restored) = backup.restore() {
                        let _ = session.document.swap_base_image(restored);
                        session.refresh_mosaic_layer();
                    }
                seepui_platform::release_unused_memory();
                if let Some(mon) = session.monitor_mut(session.active_monitor_id) {
                    mon.overlay_promoted = false;
                }
                session.toolbar_promoted = false;
                session.ime_window_level_active = false;
                session.bump_revision();
                self.pending_reopen_overlay_after_scroll = true;
                self.wake_now();
            }
    }

    fn schedule_wake(&self, delay: Duration) {
        if let Some(waker) = self.waker.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                waker.wake();
            });
        }
    }

    /// Spawns a coalesced, 0%-idle-CPU background worker thread for hybrid smart-element selection:
    /// 1. OS Accessibility DOM/UI element hit-testing (macOS `AXUIElement` when permitted)
    /// 2. Pure-Rust cross-platform visual webpage/UI block detector fallback (macOS/Windows/Linux,
    ///    zero permissions required).
    fn spawn_ax_probe_worker(&self) -> Option<AxProbeHandle> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let pending_req: Arc<(Mutex<Option<AxProbeRequest>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let (tx, rx) = channel();

        let worker_stop = Arc::clone(&stop_flag);
        let worker_pending = Arc::clone(&pending_req);
        let worker_waker = self.waker.clone();

        let _ = std::thread::Builder::new()
            .name("seepui-smart-probe".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_pending;
                while !worker_stop.load(Ordering::Acquire) {
                    let req = {
                        let Ok(mut guard) = lock.lock() else {
                            return;
                        };
                        while guard.is_none() && !worker_stop.load(Ordering::Acquire) {
                            let Ok(g) = cvar.wait(guard) else {
                                return;
                            };
                            guard = g;
                        }
                        if worker_stop.load(Ordering::Acquire) {
                            return;
                        }
                        guard.take()
                    };

                    let Some(req) = req else {
                        continue;
                    };

                    let mb = req.monitor_bounds;
                    let img_bounds = CoreRect::new(0.0, 0.0, req.img_w, req.img_h);
                    let probe_img = Point::new(
                        ((req.global_x as f32 - mb.x) * req.scale_x).clamp(0.0, req.img_w),
                        ((req.global_y as f32 - mb.y) * req.scale_y).clamp(0.0, req.img_h),
                    );

                    // Tier 1: Native OS Accessibility DOM / UI element tree (exact HTML tags on macOS).
                    let ax_hits = if req.owner_pid > 0
                        && seepui_capture::platform::has_accessibility_permission()
                    {
                        seepui_capture::platform::hit_test_element_chain(
                            req.owner_pid,
                            &req.app_name,
                            req.global_x,
                            req.global_y,
                            req.window_bounds_logical,
                        )
                    } else {
                        Vec::new()
                    };

                    if worker_stop.load(Ordering::Acquire) {
                        return;
                    }

                    let min_w = 80.0 * req.scale_x;
                    let min_h = 44.0 * req.scale_y;
                    let min_area = 6400.0 * req.scale_x * req.scale_y;

                    let mut chain: Vec<(CoreRect, String)> = ax_hits
                        .into_iter()
                        .filter_map(|el| {
                            let mapped = CoreRect::new(
                                (el.bounds.x - mb.x) * req.scale_x,
                                (el.bounds.y - mb.y) * req.scale_y,
                                el.bounds.width * req.scale_x,
                                el.bounds.height * req.scale_y,
                            )
                            .clamp_to(img_bounds);
                            if mapped.width >= min_w
                                && mapped.height >= min_h
                                && mapped.width * mapped.height >= min_area
                            {
                                Some((mapped, el.label))
                            } else {
                                None
                            }
                        })
                        .collect();

                    // Tier 2: Cross-platform pure-Rust visual webpage/UI block detector fallback
                    // (works out-of-the-box on macOS even without Accessibility, Windows, and Linux!).
                    if chain.is_empty() {
                        let visual_hits = seepui_capture::detect_visual_element_chain(
                            &req.monitor_image,
                            req.window_bounds_img,
                            probe_img,
                        );
                        chain = visual_hits
                            .into_iter()
                            .map(|el| (el.bounds.clamp_to(img_bounds), el.label))
                            .filter(|(r, _)| {
                                r.width >= min_w
                                    && r.height >= min_h
                                    && r.width * r.height >= min_area
                            })
                            .collect();
                    }

                    if worker_stop.load(Ordering::Acquire) {
                        return;
                    }

                    let _ = tx.send(AxProbeResult {
                        monitor_id: req.monitor_id,
                        probe_img,
                        chain,
                    });
                    if let Some(w) = worker_waker.as_ref() {
                        w.wake();
                    }
                }
            });

        Some(AxProbeHandle {
            stop_flag,
            pending_req,
            result_rx: rx,
        })
    }

    /// Lazily spawns the persistent background `seepui-codeimage` worker thread so detection,
    /// CPU rasterization, and PNG encoding never stall the UI event loop while keeping the
    /// worker thread's `FontSystem` cache warm across repeated requests.
    fn ensure_code_image_worker(&mut self) {
        if self.code_image_req_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = channel::<CodeImageJob>();
        let (res_tx, res_rx) = channel::<CodeImageWorkerResult>();
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("seepui-codeimage".into())
            .spawn(move || {
                while let Ok(job) = req_rx.recv() {
                    let result = match job {
                        CodeImageJob::DetectAndRender { source, mut opts } => {
                            match seepui_codeimage::detect(&source) {
                                Some(language) => {
                                    opts.language = language;
                                    render_code_image_job(&source, &opts)
                                }
                                None => CodeImageWorkerResult::NeedsLanguagePicker { source },
                            }
                        }
                        CodeImageJob::Render { source, opts } => {
                            render_code_image_job(&source, &opts)
                        }
                        CodeImageJob::Preview { generation, opts } => {
                            CodeImageWorkerResult::Preview {
                                generation,
                                image: seepui_codeimage::render_code_image(
                                    CODE_IMAGE_PREVIEW_SOURCE,
                                    &opts,
                                ),
                            }
                        }
                    };
                    let should_trim = matches!(result, CodeImageWorkerResult::Rendered { .. });
                    let _ = res_tx.send(result);
                    if let Some(w) = waker.as_ref() {
                        w.wake();
                    }
                    if should_trim {
                        seepui_platform::release_unused_memory();
                    }
                }
            });
        self.code_image_req_tx = Some(req_tx);
        self.code_image_res_rx = Some(res_rx);
    }

    /// Builds [`CodeImageOptions`] from the current user settings.
    fn code_image_options(&self, language: CodeLanguage) -> CodeImageOptions {
        let cfg = &self.state.config.code_image;
        CodeImageOptions {
            language,
            line_numbers: cfg.line_numbers,
            // Long image: no width/height budget, height grows with the line count.
            max_width: None,
            scale: 2.0,
            theme: seepui_codeimage::CodeTheme::parse(&cfg.theme),
            background: seepui_codeimage::BackgroundStyle::parse(&cfg.background),
            font_family: Some(cfg.font_family.clone()).filter(|s| !s.trim().is_empty()),
            overrides: code_image_palette_overrides(&cfg.colors),
            ..Default::default()
        }
    }

    /// Keeps the Settings preview in step with the code image settings. The first preview
    /// renders at once; after that a change waits until the settings have been still for
    /// [`CODE_IMAGE_PREVIEW_SETTLE`], then the sample renders on the code image worker.
    ///
    /// The sample renders at exactly `box_size`, the preview box's logical size as last laid
    /// out, so its background fills the box; a new size renders again like a new setting.
    ///
    /// Returns when the Settings window should draw again to check, while a render is pending
    /// or in flight, or the box has not been laid out yet.
    pub fn refresh_code_image_preview(&mut self, box_size: (f32, f32)) -> Option<Duration> {
        const POLL: Duration = Duration::from_millis(100);
        // Whole pixels, rounded up: the box clips the fraction, where a gap would show.
        let size = [box_size.0.max(0.0).ceil() as u32, box_size.1.max(0.0).ceil() as u32];
        if size[0] < 2 || size[1] < 2 {
            return Some(Duration::from_millis(16));
        }
        let current = &self.state.config.code_image;
        let preview = &mut self.state.code_image_preview;
        if preview
            .requested
            .as_ref()
            .is_some_and(|(config, at)| config == current && *at == size)
        {
            preview.changed_at = None;
            return preview.in_flight.then_some(POLL);
        }
        let now = Instant::now();
        let changed_at = *preview.changed_at.get_or_insert(now);
        if preview.requested.is_some() {
            let still_for = now.saturating_duration_since(changed_at);
            if still_for < CODE_IMAGE_PREVIEW_SETTLE {
                return Some(CODE_IMAGE_PREVIEW_SETTLE - still_for);
            }
        }
        preview.requested = Some((current.clone(), size));
        preview.changed_at = None;
        preview.generation += 1;
        let generation = preview.generation;
        let opts = CodeImageOptions {
            fit: Some(seepui_codeimage::FitCanvas {
                width: size[0] as f32,
                height: size[1] as f32,
                margin: CODE_IMAGE_PREVIEW_MARGIN,
            }),
            ..self.code_image_options(CodeLanguage::Rust)
        };
        self.ensure_code_image_worker();
        let sent = self
            .code_image_req_tx
            .as_ref()
            .is_some_and(|tx| tx.send(CodeImageJob::Preview { generation, opts }).is_ok());
        self.state.code_image_preview.in_flight = sent;
        if !sent {
            self.state.code_image_preview.error = Some("code image worker unavailable".into());
        }
        Some(POLL)
    }

    /// Opens or focuses the manual language picker dialog for `source`.
    fn open_code_image_language_picker(&mut self, app: &mut AppControl<'_>, source: String) {
        self.state.pending_code_image = Some(PendingCodeImage::new(source));
        seepui_platform::activate_app_for_capture();
        if app.windows().contains(&code_image_language_window()) {
            app.show_window(code_image_language_window());
            app.focus_window(code_image_language_window());
        } else {
            let mut opts = Options::new(t!("code-image-language-title").to_string())
                .icon(self.icons.brand(64))
                .size(460, 380)
                .resizable(false)
                .popups_outside(true)
                .centered()
                .always_on_top(true);
            #[cfg(target_os = "macos")]
            {
                opts = opts.integrated_title_bar(true);
            }
            #[cfg(not(target_os = "macos"))]
            {
                opts = opts.decorations(false);
            }
            // A frameless window gets the system shadow and Windows 11's rounded corners only
            // when it is resizable; the size limits keep it a dialog, maximized included.
            #[cfg(target_os = "windows")]
            {
                opts = opts.resizable(true).min_size(460, 380).max_size(760, 640);
            }
            app.open_window(code_image_language_window(), opts);
        }
    }

    /// Triggers the `Code Image` action: reads clipboard text and dispatches language detection +
    /// rendering to the background worker thread so the UI never freezes on large snippets.
    fn trigger_code_image_from_clipboard(&mut self) {
        if self.state.active_capture.is_some() {
            return;
        }
        let text = match self.clipboard.read_text() {
            Ok(Some(text)) => text,
            _ => {
                self.state.status_message = t!("code-image-clipboard-empty").to_string();
                self.wake_now();
                return;
            }
        };
        let opts = self.code_image_options(CodeLanguage::PlainText);
        self.ensure_code_image_worker();
        if let Some(tx) = self.code_image_req_tx.as_ref() {
            let _ = tx.send(CodeImageJob::DetectAndRender { source: text, opts });
        }
    }

    /// Confirm handler for the language picker dialog: closes the picker immediately and
    /// dispatches code-image rendering to the background worker thread.
    pub fn confirm_pending_code_image(&mut self, ui: &mut Ui<'_>) {
        let Some(pending) = self.state.pending_code_image.take() else {
            ui.close_window();
            return;
        };
        ui.close_window();
        let opts = self.code_image_options(pending.language);
        self.ensure_code_image_worker();
        if let Some(tx) = self.code_image_req_tx.as_ref() {
            let _ = tx.send(CodeImageJob::Render {
                source: pending.source,
                opts,
            });
        }
    }

    /// Cancel handler for the language picker dialog.
    pub fn cancel_pending_code_image(&mut self, ui: &mut Ui<'_>) {
        self.state.pending_code_image = None;
        ui.close_window();
    }

    /// Triggers capture from a background global hotkey or tray command.
    /// Immediately captures the active monitor's full screen (under the cursor, or primary)
    /// directly into `Editing` mode with the floating toolbar ready for annotation, OCR, Pin,
    /// Save, or Copy.
    fn trigger_instant_fullscreen_capture(&mut self, app: &mut AppControl<'_>) -> bool {
        self.trigger_global_capture_with_mode(app, true)
    }

    fn trigger_global_capture(&mut self, app: &mut AppControl<'_>) -> bool {
        self.trigger_global_capture_with_mode(app, false)
    }

    fn trigger_global_capture_with_mode(
        &mut self,
        app: &mut AppControl<'_>,
        lock_fullscreen: bool,
    ) -> bool {
        if self
            .state
            .active_capture
            .as_ref()
            .is_some_and(CaptureSession::is_closing)
        {
            self.finish_capture_session(false);
        }
        // Self-heal if all overlay windows were closed externally (e.g. by a WM shortcut like
        // Alt+F4 / Super+Q on Linux) while not waiting on a Save dialog or running live scroll.
        if self.state.active_capture.is_some()
            && self.pending_save_bytes.is_none()
            && self.save_dialog_rx.is_none()
            && !self
                .state
                .active_capture
                .as_ref()
                .is_some_and(CaptureSession::is_scroll_active)
            && !self.active_overlay_monitors.is_empty()
            && !self
                .active_overlay_monitors
                .iter()
                .any(|&id| app.windows().contains(&capture_overlay_window(id)))
        {
            self.finish_capture_session(false);
        }
        if self.state.active_capture.is_some() || self.pending_capture_at.is_some() {
            return false;
        }
        if !seepui_capture::platform::has_screen_capture_permission() {
            let _ = seepui_capture::platform::request_screen_capture_permission();
            self.state.status_message = t!("status-capture-permission-denied").to_string();
            self.state.sync_settings_form_from_config();
            self.set_dock_visible(true);
            seepui_platform::activate_app_for_capture();
            if app.windows().contains(&Window::MAIN) {
                app.show_window(Window::MAIN);
                app.focus_window(Window::MAIN);
            } else {
                app.open_window(Window::MAIN, Self::main_window_options());
            }
            return true;
        }

        self.restore_main_after_capture = false;
        if app.windows().contains(&Window::MAIN) && app.is_window_visible(Window::MAIN) {
            self.release_settings_caches();
            app.close_window(Window::MAIN);
            self.pending_capture_fullscreen = lock_fullscreen;
            self.pending_capture_at = Some(Instant::now() + Duration::from_millis(160));
            self.schedule_wake(Duration::from_millis(170));
        } else {
            self.start_capture_from_control(app, lock_fullscreen);
        }
        false
    }

    /// Opens a frameless `snapit`-style Pin window from clipboard image (triggered by global hotkey/tray).
    fn open_pin_window_from_image(&mut self, app: &mut AppControl<'_>, image: RgbaImage) {
        let (mon_bounds, scale) = self
            .capturer
            .list_monitors()
            .ok()
            .and_then(|mons| {
                mons.into_iter()
                    .find(|m| m.is_primary)
                    .map(|m| (m.bounds, m.scale_factor.max(1.0)))
            })
            .unwrap_or((CoreRect::new(0.0, 0.0, 1440.0, 900.0), 2.0));

        let logical_w = (image.width() as f32 / scale).max(64.0);
        let logical_h = (image.height() as f32 / scale).max(64.0);
        let max_w = (mon_bounds.width * 0.80).max(240.0);
        let max_h = (mon_bounds.height * 0.75).max(240.0);

        let (win_w, win_h, is_scrollable) = if logical_h > max_h && logical_h > logical_w * 1.4 {
            let w = logical_w.min(max_w);
            (w, max_h.round(), true)
        } else {
            let fit = (max_w / logical_w).min(max_h / logical_h).min(1.0);
            (logical_w * fit, logical_h * fit, false)
        };

        let pos_x = (mon_bounds.x + (mon_bounds.width - win_w) * 0.5).round();
        let pos_y = (mon_bounds.y + (mon_bounds.height - win_h) * 0.5).round();

        let id = self.state.next_pin_id;
        self.state.next_pin_id += 1;

        let pin = PinWindowState::new(
            id,
            image,
            (win_w, win_h),
            Some((pos_x, pos_y)),
            is_scrollable,
        );
        self.state.pins.insert(id, pin);

        app.open_window(
            pin_window(id),
            Options::new(pin_window_title(id))
                .position(pos_x, pos_y)
                .size(win_w, win_h)
                .decorations(false)
                .always_on_top(true)
                .transparent(true)
                .popups_outside(true)
                .skip_taskbar(true),
        );
        self.state.status_message = t!("status-pinned", id = id).to_string();
    }

    fn open_pin_window_via_ui(
        &mut self,
        ui: &mut Ui<'_>,
        image: RgbaImage,
        base_size: (f32, f32),
        initial_pos: Option<(f32, f32)>,
        is_scrollable: bool,
    ) {
        let id = self.state.next_pin_id;
        self.state.next_pin_id += 1;

        let (win_w, win_h) = (base_size.0.max(48.0), base_size.1.max(48.0));
        let pin = PinWindowState::new(id, image, (win_w, win_h), initial_pos, is_scrollable);
        self.state.pins.insert(id, pin);

        let mut opts = Options::new(pin_window_title(id))
            .size(win_w, win_h)
            .decorations(false)
            .always_on_top(true)
            .transparent(true)
            .popups_outside(true)
            .skip_taskbar(true);
        if let Some((x, y)) = initial_pos {
            opts = opts.position(x, y);
        } else {
            opts = opts.centered();
        }
        ui.open_window(pin_window(id), opts);
        self.state.status_message = t!("status-pinned", id = id).to_string();
    }

    /// Builds window options for a fullscreen capture overlay.
    ///
    /// On Linux, `resizable(true)` is required because `winit` locks `min_size == max_size` when
    /// `resizable(false)`, causing GNOME Mutter / COSMIC / KWin (both Wayland and X11) to reject
    /// fullscreen requests and push the window beneath the top panel bar.
    fn capture_overlay_options(
        mon_id: u32,
        bounds: CoreRect,
        focused: bool,
        single_monitor: bool,
    ) -> Options {
        #[cfg(target_os = "linux")]
        {
            let opts = Options::new(capture_overlay_title(mon_id))
                .position(bounds.x, bounds.y)
                .size(bounds.width, bounds.height)
                .decorations(false)
                .resizable(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .focused(focused);
            if single_monitor {
                opts.fullscreen(true)
            } else {
                opts
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = single_monitor;
            Options::new(capture_overlay_title(mon_id))
                .position(bounds.x, bounds.y)
                .size(bounds.width, bounds.height)
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .focused(focused)
        }
    }

    fn start_capture_from_control(&mut self, app: &mut AppControl<'_>, lock_fullscreen: bool) {
        let prepared = if lock_fullscreen {
            self.prepare_fullscreen_capture_session()
        } else {
            self.prepare_capture_session()
        };
        if let Some(windows_to_open) = prepared {
            seepui_platform::activate_app_for_capture();
            let single_monitor = windows_to_open.len() == 1;
            for (mon_id, bounds, is_initial) in windows_to_open {
                app.open_window(
                    capture_overlay_window(mon_id),
                    Self::capture_overlay_options(mon_id, bounds, is_initial, single_monitor),
                );
            }
            if lock_fullscreen {
                self.maybe_start_silent_ocr();
            }
        } else if std::mem::take(&mut self.restore_main_after_capture) {
            self.pending_restore_main = true;
        }
    }

    /// Captures the active monitor's full screen (under the cursor, or primary) and locks it
    /// immediately into `CaptureStage::Editing` so the overlay & toolbar appear right away.
    fn prepare_fullscreen_capture_session(&mut self) -> Option<Vec<(u32, CoreRect, bool)>> {
        let monitors = match self.capturer.list_monitors() {
            Ok(m) if !m.is_empty() => m,
            Ok(_) => {
                self.state.status_message = t!("status-no-monitors").to_string();
                return None;
            }
            Err(err) => {
                self.state.status_message =
                    t!("status-capture-failed", error = err.to_string()).to_string();
                return None;
            }
        };

        let cursor = seepui_platform::current_mouse_location_top_left();
        let target_mon = cursor
            .and_then(|(cx, cy)| {
                let (cx, cy) = (cx as f32, cy as f32);
                monitors.iter().find(|m| {
                    cx >= m.bounds.x
                        && cx < m.bounds.x + m.bounds.width
                        && cy >= m.bounds.y
                        && cy < m.bounds.y + m.bounds.height
                })
            })
            .or_else(|| monitors.iter().find(|m| m.is_primary))
            .unwrap_or(&monitors[0]);

        let want_hdr = self.state.config.capture_hdr
            && seepui_capture::platform::monitor_supports_hdr(target_mon.id);
        let image = match self
            .capturer
            .capture_monitor_with_options(target_mon.id, want_hdr)
        {
            Ok(img) => img,
            Err(CaptureError::PermissionDenied(_)) => {
                self.state.status_message = t!("status-capture-permission-denied").to_string();
                return None;
            }
            Err(err) => {
                self.state.status_message =
                    t!("status-capture-failed", error = err.to_string()).to_string();
                return None;
            }
        };

        let logical_w = if target_mon.bounds.width > 1.0 {
            target_mon.bounds.width
        } else {
            image.width() as f32 / target_mon.scale_factor.max(1.0)
        };
        let logical_h = if target_mon.bounds.height > 1.0 {
            target_mon.bounds.height
        } else {
            image.height() as f32 / target_mon.scale_factor.max(1.0)
        };
        let monitor_bounds =
            CoreRect::new(target_mon.bounds.x, target_mon.bounds.y, logical_w, logical_h);
        let full_img_rect = CoreRect::new(0.0, 0.0, image.width() as f32, image.height() as f32);
        let smart_selector = SmartSelector::new(full_img_rect, Vec::new());

        let mon_id = target_mon.id;
        let overlays = vec![MonitorOverlay {
            monitor_id: mon_id,
            monitor_bounds,
            image: Arc::new(image),
            smart_selector,
            overlay_promoted: false,
            hover_candidate: None,
            hover_candidate_label: None,
            ax_chain: Vec::new(),
            ax_depth: 0,
            ax_last_probe: None,
            ax_last_probe_at: None,
            hover_switched_at: None,
            hover_window_id: None,
            live_cursor_img: None,
        }];

        let mut session = CaptureSession::new(overlays, mon_id, None);
        session.lock_to_monitor(mon_id, full_img_rect);

        self.active_overlay_monitors = vec![mon_id];
        self.state.active_capture = Some(session);
        self.clear_pending_save();
        self.pending_close_capture = false;
        self.pending_reopen_overlay_after_scroll = false;
        self.state.status_message = t!("status-capture-started").to_string();
        Some(vec![(mon_id, monitor_bounds, true)])
    }

    /// Captures ALL connected displays simultaneously for multi-monitor selection.
    fn prepare_capture_session(&mut self) -> Option<Vec<(u32, CoreRect, bool)>> {
        let monitors = match self.capturer.list_monitors() {
            Ok(m) if !m.is_empty() => m,
            Ok(_) => {
                self.state.status_message = t!("status-no-monitors").to_string();
                return None;
            }
            Err(err) => {
                self.state.status_message =
                    t!("status-capture-failed", error = err.to_string()).to_string();
                return None;
            }
        };

        let capture_hdr = self.state.config.capture_hdr;
        // Query per-display HDR capability on the UI/main thread before spawning worker threads
        // (macOS `NSScreen` EDR headroom must be read on the main thread).
        let monitor_plans: Vec<(u32, bool)> = monitors
            .iter()
            .map(|mon| {
                let want_hdr =
                    capture_hdr && seepui_capture::platform::monitor_supports_hdr(mon.id);
                (mon.id, want_hdr)
            })
            .collect();
        let (raw_windows, captured_monitors): (Vec<WindowTarget>, Vec<_>) =
            std::thread::scope(|scope| {
                let mon_handles: Vec<_> = monitor_plans
                    .iter()
                    .map(|&(mon_id, want_hdr)| {
                        scope.spawn(move || {
                            seepui_capture::platform::default_capturer()
                                .capture_monitor_with_options(mon_id, want_hdr)
                        })
                    })
                    .collect();
                // Enumerate windows on THIS (UI) thread while the monitor captures run in
                // parallel. On Windows, `xcap::Window::all()` calls `GetWindowText*` on visible
                // `WS_EX_TOOLWINDOW` windows before skipping our own process — including winit's
                // UI-thread event-target window. For a window owned by this process that sends a
                // synchronous `WM_GETTEXT` to the UI thread, which would deadlock if the UI thread
                // were blocked joining a worker running this call.
                let wins = seepui_capture::platform::default_capturer()
                    .list_windows()
                    .unwrap_or_default();
                let imgs = mon_handles
                    .into_iter()
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(seepui_capture::CaptureError::BackendUnavailable(
                                "monitor capture thread panicked".into(),
                            ))
                        })
                    })
                    .collect();
                (wins, imgs)
            });

        let mut overlays = Vec::with_capacity(monitors.len());
        let mut primary_id: Option<u32> = None;

        for (mon, capture_res) in monitors.iter().zip(captured_monitors) {
            match capture_res {
                Ok(image) => {
                    if mon.is_primary {
                        primary_id = Some(mon.id);
                    }
                    let logical_w = if mon.bounds.width > 1.0 {
                        mon.bounds.width
                    } else {
                        image.width() as f32 / mon.scale_factor.max(1.0)
                    };
                    let logical_h = if mon.bounds.height > 1.0 {
                        mon.bounds.height
                    } else {
                        image.height() as f32 / mon.scale_factor.max(1.0)
                    };
                    let monitor_bounds =
                        CoreRect::new(mon.bounds.x, mon.bounds.y, logical_w, logical_h);

                    let sx = image.width() as f32 / logical_w.max(1.0);
                    let sy = image.height() as f32 / logical_h.max(1.0);
                    let scaled_windows: Vec<WindowTarget> = raw_windows
                        .iter()
                        .filter(|w| {
                            let intersects = w.bounds.x < monitor_bounds.right()
                                && w.bounds.right() > monitor_bounds.x
                                && w.bounds.y < monitor_bounds.bottom()
                                && w.bounds.bottom() > monitor_bounds.y;
                            let is_backdrop = w.title.is_empty()
                                && w.bounds.width >= logical_w * 0.99
                                && w.bounds.height >= logical_h * 0.99;
                            intersects && !is_backdrop
                        })
                        .map(|w| {
                            let mut cloned = w.clone();
                            cloned.bounds = CoreRect::new(
                                (w.bounds.x - monitor_bounds.x) * sx,
                                (w.bounds.y - monitor_bounds.y) * sy,
                                w.bounds.width * sx,
                                w.bounds.height * sy,
                            );
                            cloned
                        })
                        .collect();
                    let image_bounds =
                        CoreRect::new(0.0, 0.0, image.width() as f32, image.height() as f32);
                    let smart_selector = SmartSelector::new(image_bounds, scaled_windows);

                    overlays.push(MonitorOverlay {
                        monitor_id: mon.id,
                        monitor_bounds,
                        image: Arc::new(image),
                        smart_selector,
                        overlay_promoted: false,
                        hover_candidate: None,
                        hover_candidate_label: None,
                        ax_chain: Vec::new(),
                        ax_depth: 0,
                        ax_last_probe: None,
                        ax_last_probe_at: None,
                        hover_switched_at: None,
                        hover_window_id: None,
                        live_cursor_img: None,
                    });
                }
                Err(CaptureError::PermissionDenied(_)) => {
                    self.state.status_message = t!("status-capture-permission-denied").to_string();
                    return None;
                }
                Err(err) => {
                    if overlays.is_empty() && monitors.len() == 1 {
                        self.state.status_message =
                            t!("status-capture-failed", error = err.to_string()).to_string();
                        return None;
                    }
                }
            }
        }

        if overlays.is_empty() {
            self.state.status_message = t!("status-no-monitors").to_string();
            return None;
        }

        let cursor_monitor_id =
            seepui_platform::current_mouse_location_top_left().and_then(|(gx, gy)| {
                let gx = gx as f32;
                let gy = gy as f32;
                overlays.iter().find_map(|m| {
                    let b = m.monitor_bounds;
                    if gx >= b.x && gx < b.x + b.width && gy >= b.y && gy < b.y + b.height {
                        Some(m.monitor_id)
                    } else {
                        None
                    }
                })
            });
        let initial_monitor_id = cursor_monitor_id
            .or(primary_id)
            .unwrap_or(overlays[0].monitor_id);

        let windows_to_open: Vec<(u32, CoreRect, bool)> = overlays
            .iter()
            .map(|m| {
                (
                    m.monitor_id,
                    m.monitor_bounds,
                    m.monitor_id == initial_monitor_id,
                )
            })
            .collect();
        self.active_overlay_monitors = overlays.iter().map(|m| m.monitor_id).collect();
        let ax_probe = self.spawn_ax_probe_worker();
        self.state.active_capture =
            Some(CaptureSession::new(overlays, initial_monitor_id, ax_probe));
        self.clear_pending_save();
        self.pending_close_capture = false;
        self.pending_reopen_overlay_after_scroll = false;
        self.state.status_message = t!("status-capture-started").to_string();
        Some(windows_to_open)
    }

    /// Cleanly exits OCR mode (cancelling pending OCR/download, clearing selection & panel,
    /// and restoring OS keyboard focus to the fullscreen capture overlay so the next `Esc` closes capture).
    pub fn exit_ocr_mode(&mut self) {
        let mut cancel_worker = true;
        if let Some(session) = self.state.active_capture.as_mut() {
            session.ocr_mode = false;
            session.ocr_loading = false;
            session.ocr_panel_visible = false;
            session.ocr_selection.clear();
            session.selected_annotation = None;
            if session.ocr_silent_pending {
                cancel_worker = false;
            } else {
                session.ocr_pending_rect = None;
            }
            session.bump_revision();
        }
        if cancel_worker {
            self.pending_ocr_rx = None;
        }
        if let Some(dl) = self.state.ocr_download.as_mut() {
            dl.auto_rerun_capture = false;
        }
        self.request_focus_overlay();
    }

    /// Silently kicks off background OCR on the active selection when `config.ocr.silent_ocr` is
    /// enabled, without entering OCR UI mode, showing a spinner, or triggering model downloads.
    pub fn maybe_start_silent_ocr(&mut self) {
        if !seepui_ocr::OCR_AVAILABLE || !self.state.config.ocr.silent_ocr {
            return;
        }
        let Some(session) = self.state.active_capture.as_ref() else {
            return;
        };
        if session.stage != CaptureStage::Editing
            || session.is_scroll_active()
            || session.is_stitched_image
            || session.ocr_mode
        {
            return;
        }
        let Some(sel) = session.selection_rect else {
            return;
        };
        if sel.width < 8.0 || sel.height < 8.0 || sel.width * sel.height > 8_000_000.0 {
            return;
        }
        if session.ocr_result.is_some() && session.ocr_result_rect == Some(sel) {
            return;
        }
        if self.pending_ocr_rx.is_some() && session.ocr_pending_rect == Some(sel) {
            return;
        }

        let preference = OcrBackendPreference::parse(&self.state.config.ocr.backend).effective();
        let needs_local_model = (seepui_ocr::PURE_RUST_OCR_ENABLED
            && preference == OcrBackendPreference::PureRustModel)
            || (seepui_ocr::FRANKEN_OCR_ENABLED && preference == OcrBackendPreference::FrankenOcr)
            || (cfg!(not(any(target_os = "macos", target_os = "windows")))
                && (seepui_ocr::PURE_RUST_OCR_ENABLED || seepui_ocr::FRANKEN_OCR_ENABLED)
                && preference == OcrBackendPreference::Auto);
        if needs_local_model {
            let status = self
                .ocr_router
                .probe_status(preference, self.state.config.ocr.model_dir.as_deref());
            if !status.ready {
                return;
            }
        }

        self.launch_ocr_worker_internal(true);
    }

    pub fn run_ocr_on_active_capture(&mut self) {
        if !seepui_ocr::OCR_AVAILABLE {
            return;
        }
        let already_ocr = self
            .state
            .active_capture
            .as_ref()
            .is_some_and(|s| s.ocr_mode);
        if already_ocr {
            self.exit_ocr_mode();
            return;
        }
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };

        // Reuse cached silent/previous OCR result instantly if selection has not changed.
        if session.ocr_result.is_some() && session.ocr_result_rect == session.selection_rect {
            session.ocr_mode = true;
            session.ocr_loading = false;
            session.ocr_panel_visible = true;
            session.ocr_error = None;
            session.ocr_selection.clear();
            session.selected_annotation = None;
            session.bump_revision();
            return;
        }

        // Promote an in-flight silent OCR worker for the same selection instead of running twice.
        if self.pending_ocr_rx.is_some() && session.ocr_pending_rect == session.selection_rect {
            session.ocr_silent_pending = false;
            session.ocr_mode = true;
            session.ocr_loading = true;
            session.ocr_panel_visible = true;
            session.ocr_error = None;
            session.silent_ocr_notice = None;
            session.ocr_selection.clear();
            session.selected_annotation = None;
            session.bump_revision();
            return;
        }

        let preference = OcrBackendPreference::parse(&self.state.config.ocr.backend).effective();
        let needs_local_download = (seepui_ocr::PURE_RUST_OCR_ENABLED
            && preference == OcrBackendPreference::PureRustModel)
            || (seepui_ocr::FRANKEN_OCR_ENABLED && preference == OcrBackendPreference::FrankenOcr)
            || (cfg!(not(any(target_os = "macos", target_os = "windows")))
                && (seepui_ocr::PURE_RUST_OCR_ENABLED || seepui_ocr::FRANKEN_OCR_ENABLED)
                && preference == OcrBackendPreference::Auto);

        if needs_local_download {
            let status = self
                .ocr_router
                .probe_status(preference, self.state.config.ocr.model_dir.as_deref());
            if !status.ready {
                session.ocr_result = None;
                session.ocr_result_rect = None;
                session.ocr_pending_rect = None;
                session.ocr_silent_pending = false;
                session.ocr_error = None;
                session.ocr_selection.clear();
                session.ocr_copied_notice = None;
                session.ocr_mode = true;
                session.ocr_loading = true;
                session.ocr_panel_visible = true;
                session.selected_annotation = None;
                session.bump_revision();

                let target = if preference == OcrBackendPreference::FrankenOcr {
                    OcrDownloadTarget::FrankenOcr
                } else {
                    OcrDownloadTarget::PureRustPpOcrV6Small
                };
                self.start_ocr_model_download(target, true);
                return;
            }
        }

        self.launch_ocr_worker_internal(false);
    }

    fn launch_ocr_worker_internal(&mut self, silent: bool) {
        let Some(session) = self.state.active_capture.as_mut() else {
            return;
        };
        let preference = OcrBackendPreference::parse(&self.state.config.ocr.backend);
        let options = OcrOptions {
            languages: self.state.config.ocr.languages.clone(),
            accurate: true,
            model_dir: self.state.config.ocr.model_dir.clone(),
        };
        let base = session.document.base_image();
        let base_w = base.width();
        let base_h = base.height();
        let (target_img, offset_x, offset_y) = if let Some(sel) = session.selection_rect {
            match base.crop(sel) {
                Ok(cropped) => (cropped, sel.x.floor().max(0.0), sel.y.floor().max(0.0)),
                Err(_) => (base.clone(), 0.0, 0.0),
            }
        } else {
            (base.clone(), 0.0, 0.0)
        };

        session.ocr_pending_rect = session.selection_rect;
        session.ocr_silent_pending = silent;

        if !silent {
            // Enter OCR mode immediately with a live non-blocking loading indicator so heavier
            // CPU neural models (PP-OCRv5/v6 ONNX or FrankenOCR 3B VLM) never freeze the UI.
            session.ocr_result = None;
            session.ocr_result_rect = None;
            session.ocr_error = None;
            session.ocr_selection.clear();
            session.ocr_copied_notice = None;
            session.silent_ocr_notice = None;
            session.ocr_mode = true;
            session.ocr_loading = true;
            session.ocr_panel_visible = true;
            session.selected_annotation = None;
            session.bump_revision();
        }

        self.last_ocr_used_at = Some(Instant::now());
        let (tx, rx) = channel();
        self.pending_ocr_rx = Some(rx);
        let router = Arc::clone(&self.ocr_router);
        let waker = self.waker.clone();

        let _ = std::thread::Builder::new()
            .name("seepui-ocr-worker".into())
            .spawn(move || {
                let msg = match router.recognize(preference, &target_img, &options) {
                    Ok((backend, result)) => {
                        let mapped = if offset_x > 0.0 || offset_y > 0.0 {
                            result.offset_by(offset_x, offset_y, base_w, base_h)
                        } else {
                            result
                        };
                        OcrWorkerMessage::Done {
                            backend,
                            result: mapped,
                        }
                    }
                    Err(err) => OcrWorkerMessage::Failed {
                        error: err.to_string(),
                    },
                };
                let _ = tx.send(msg);
                if let Some(w) = waker {
                    w.wake();
                }
            });
    }

    /// Pins the active cropped screenshot as a frameless `snapit`-style floating window at the exact
    /// original screen selection position & logical size (scrollable when height exceeds 75% of screen).
    pub fn pin_active_capture(&mut self, ui: &mut Ui<'_>) {
        if let Some(session) = self.state.active_capture.as_mut()
            && let Some(draft) = session.text_draft.take() {
                windows::capture_overlay::commit_text_draft(session, draft);
            }
        let Some(session) = self.state.active_capture.take() else {
            return;
        };
        self.hide_all_capture_windows_immediately();
        self.clear_pending_save();
        self.cleanup_capture_aux_state();
        self.restore_main_after_capture = false;
        self.pending_close_capture = true;
        self.wake_now();

        let mon_bounds = session.monitor_bounds;
        let is_stitched = session.is_stitched_image;
        let sel_screen = session.selection_screen_rect();
        let px_scale = session.display_scale_factor();
        let cropped = Self::take_flattened_cropped(session);
        let (w, h) = (cropped.width(), cropped.height());
        if let Ok(png) = cropped.encode_png() {
            self.record_history_png(w, h, &png, HistoryAction::Pin, None);
            let _ = self.copy_png_to_clipboard(ui, png, Some(&cropped));
        }

        let (base_size, screen_pos, is_scrollable) = if is_stitched {
            let anchor = sel_screen.unwrap_or(CoreRect::new(
                mon_bounds.x + 80.0,
                mon_bounds.y + 80.0,
                cropped.width() as f32 / px_scale,
                cropped.height() as f32 / px_scale,
            ));
            compute_stitched_pin_geometry(&cropped, anchor, mon_bounds, px_scale)
        } else if let Some(sel) = sel_screen {
            let max_h = (mon_bounds.height * 0.75).round().max(240.0);
            // Derive exact logical size from cropped physical pixels so 100% zoom renders 1:1
            // on fractional DPI displays (125% / 150% / 175%) with zero resampling blur.
            let w = (cropped.width() as f32 / px_scale).max(48.0);
            let h = (cropped.height() as f32 / px_scale).max(48.0);
            if h > max_h && h > w * 1.4 {
                ((w, max_h), (sel.x.round(), sel.y.round()), true)
            } else {
                ((w, h), (sel.x.round(), sel.y.round()), false)
            }
        } else {
            let w = (cropped.width() as f32 / px_scale).clamp(120.0, mon_bounds.width * 0.8);
            let h = (cropped.height() as f32 / px_scale).clamp(120.0, mon_bounds.height * 0.75);
            let x = (mon_bounds.x + (mon_bounds.width - w) * 0.5).round();
            let y = (mon_bounds.y + (mon_bounds.height - h) * 0.5).round();
            ((w, h), (x, y), false)
        };

        self.open_pin_window_via_ui(ui, cropped, base_size, Some(screen_pos), is_scrollable);
        seepui_platform::release_unused_memory();
        ui.close_window();
    }
}


/// Executes code-image rendering and PNG encoding on the background worker thread.
fn render_code_image_job(source: &str, opts: &CodeImageOptions) -> CodeImageWorkerResult {
    let image = match seepui_codeimage::render_code_image(source, opts) {
        Ok(img) => img,
        Err(err) => return CodeImageWorkerResult::Failed(err),
    };
    match image.encode_png() {
        Ok(png) => CodeImageWorkerResult::Rendered {
            language: opts.language,
            image,
            png,
        },
        Err(err) => CodeImageWorkerResult::Failed(err.to_string()),
    }
}

/// Converts configured `#RRGGBB` strings into [`seepui_codeimage::PaletteOverrides`].
fn code_image_palette_overrides(
    colors: &seepui_core::CodeImageColors,
) -> seepui_codeimage::PaletteOverrides {
    use seepui_codeimage::Palette;
    let parse = |s: &str| Palette::parse_hex(s);
    seepui_codeimage::PaletteOverrides {
        background: parse(&colors.background),
        title_bar: parse(&colors.title_bar),
        text: parse(&colors.text),
        keyword: parse(&colors.keyword),
        type_color: parse(&colors.type_color),
        constant: parse(&colors.constant),
        string: parse(&colors.string),
        number: parse(&colors.number),
        comment: parse(&colors.comment),
        function: parse(&colors.function),
        property: parse(&colors.property),
        operator: parse(&colors.operator),
        attribute: parse(&colors.attribute),
    }
}

/// Formats a Unix millisecond timestamp as `YYYY-MM-DD HH:MM:SS` (UTC) in pure Rust.
pub fn format_epoch_ms(ms: u64) -> String {
    let secs = ms / 1_000;
    let (year, month, day, hour, minute, second) = civil_from_unix_secs(secs);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn civil_from_unix_secs(secs: u64) -> (i64, u64, u64, u64, u64, u64) {
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;

    // Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day, hour, minute, second)
}

/// Generates a timestamped default filename (`SeePUI_YYYYMMDD_HHMMSS.<ext>`, UTC)
/// matching the selected [`ScreenshotFormat`].
fn default_screenshot_filename(format: ScreenshotFormat) -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, hour, minute, second) = civil_from_unix_secs(secs);
    let ext = format.extension();
    format!("SeePUI_{year:04}{month:02}{day:02}_{hour:02}{minute:02}{second:02}.{ext}")
}

/// Computes `(window_size, top_left_pos, is_scrollable)` for a stitched long screenshot pin window:
/// preserves 1:1 logical width and caps height to 75% of screen height with smooth vertical scroll.
fn compute_stitched_pin_geometry(
    image: &RgbaImage,
    anchor_logical: CoreRect,
    mon_bounds: CoreRect,
    px_scale: f32,
) -> ((f32, f32), (f32, f32), bool) {
    let logical_w = (image.width() as f32 / px_scale.max(1.0))
        .round()
        .clamp(120.0, (mon_bounds.width * 0.85).round().max(240.0));
    let logical_h = (image.height() as f32 / px_scale.max(1.0))
        .round()
        .max(64.0);
    let max_h = (mon_bounds.height * 0.75).round().max(240.0);
    let (win_h, is_scrollable) = if logical_h > max_h {
        (max_h, true)
    } else {
        (logical_h, false)
    };
    let x = anchor_logical.x.clamp(
        mon_bounds.x + 12.0,
        (mon_bounds.x + mon_bounds.width - logical_w - 12.0).max(mon_bounds.x + 12.0),
    );
    let y = anchor_logical.y.clamp(
        mon_bounds.y + 12.0,
        (mon_bounds.y + mon_bounds.height - win_h - 12.0).max(mon_bounds.y + 12.0),
    );
    ((logical_w, win_h), (x.round(), y.round()), is_scrollable)
}

impl App for SeePuiApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(png) = self.pending_clipboard_png.take() {
            if self.copy_png_to_clipboard(ui, png, None) {
                self.state.status_message = t!("status-copied-image").to_string();
            }
            self.schedule_memory_trim();
        }
        let current = ui.window();
        if current == Window::MAIN {
            windows::settings::render(self, ui);
        } else if current == about_window() {
            windows::about::render(self, ui);
        } else if current == code_image_language_window() {
            windows::code_image_language::render(self, ui);
        } else if current == file_picker_window() {
            windows::file_picker::render(self, ui);
        } else if current == capture_toolbar_window() {
            windows::capture_overlay::render_toolbar(self, ui);
        } else if current == scroll_frame_window() {
            windows::scroll_capture::render_frame(self, ui);
        } else if current == scroll_preview_window() {
            windows::scroll_capture::render_preview(self, ui);
        } else if let Some(mon_id) = self.state.active_capture.as_ref().and_then(|s| {
            s.monitors
                .iter()
                .find(|m| capture_overlay_window(m.monitor_id) == current)
                .map(|m| m.monitor_id)
        }) {
            windows::capture_overlay::render(self, ui, mon_id);
        } else if self
            .active_overlay_monitors
            .iter()
            .any(|&id| capture_overlay_window(id) == current)
        {
            ui.close_window();
        } else if let Some(&pin_id) = self
            .state
            .pins
            .keys()
            .find(|&&id| pin_window(id) == current)
        {
            windows::pin::render(self, pin_id, ui);
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == windows::settings::TOOLBAR_PREVIEW_TAG {
            windows::settings::paint_toolbar_drag_preview(self, frame, rect);
            return;
        }
        windows::capture_overlay::paint_custom(self, tag, frame, rect);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.waker.is_none() {
            self.waker = Some(app.waker());
        }

        // Deferred post-close memory trim: runs after CPUI has actually destroyed closed windows
        // and dropped their Retina framebuffers / `IOSurface`s.
        if let Some(trim_at) = self.pending_memory_trim_at
            && Instant::now() >= trim_at {
                self.pending_memory_trim_at = None;
                seepui_platform::release_unused_memory();
            }

        // Release cached local ONNX OCR sessions after idle timeout so Windows/Linux RSS stays low.
        if self.pending_ocr_rx.is_none()
            && self
                .last_ocr_used_at
                .is_some_and(|t| t.elapsed() >= OCR_MODEL_IDLE_EVICT_AFTER)
        {
            self.ocr_router.clear_cached_models();
            self.last_ocr_used_at = None;
            seepui_platform::release_unused_memory();
            self.schedule_memory_trim();
        }

        // Drain asynchronously decoded History thumbnails without blocking the UI thread.
        if let Some(rx) = self.history_thumb_res_rx.as_ref() {
            let current_gen = self.history_thumb_gen.load(Ordering::Relaxed);
            while let Ok(res) = rx.try_recv() {
                if res.generation != current_gen {
                    continue;
                }
                self.history_thumb_pending.remove(&res.id);
                if let Some(thumb) = res.thumb {
                    if let Some(bmp) =
                        Bitmap::from_rgba(thumb.width(), thumb.height(), thumb.into_arc_bytes())
                    {
                        self.state.history_thumbs.insert(res.id, bmp);
                    } else {
                        self.history_thumb_failed.insert(res.id);
                    }
                } else {
                    self.history_thumb_failed.insert(res.id);
                }
            }
        }

        // Drain asynchronous History Copy / Pin background file loads.
        let history_actions: Vec<HistoryActionResult> =
            self.history_action_rx.try_iter().collect();
        for act in history_actions {
            match act {
                HistoryActionResult::CopyReadyPng(png) => {
                    self.pending_clipboard_png = Some(png);
                }
                HistoryActionResult::PinReady(img) => {
                    self.open_pin_window_from_image(app, img);
                }
            }
        }

        // Finish a Save whose native dialog ran on a worker thread (Windows / Linux). A finished
        // save sets `pending_close_capture`, which closes every capture window further down this pass.
        let save_outcome = self.save_dialog_rx.as_ref().map(Receiver::try_recv);
        match save_outcome {
            Some(Ok(NativeDialogOutcome::Chosen(path))) => {
                self.save_dialog_rx = None;
                if self.pending_save_bytes.is_some() {
                    self.complete_pending_save(Some(path));
                }
            }
            Some(Ok(NativeDialogOutcome::Cancelled)) => {
                self.save_dialog_rx = None;
                if self.pending_save_bytes.is_some() {
                    self.complete_pending_save(None);
                }
            }
            Some(Ok(NativeDialogOutcome::Unavailable)) => {
                self.save_dialog_rx = None;
                if self.pending_save_bytes.is_some() {
                    self.open_fallback_save_picker_from_control(app);
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.save_dialog_rx = None;
                if self.pending_save_bytes.is_some() {
                    self.complete_pending_save(None);
                }
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }

        // If the user closed the built-in fallback picker window via OS chrome, treat it as Cancel.
        if self.state.file_picker.is_some() {
            if app.windows().contains(&file_picker_window()) {
                self.file_picker_window_seen = true;
            } else if self.file_picker_window_seen {
                self.file_picker_window_seen = false;
                let target = self.state.file_picker.take().map(|p| p.target);
                if matches!(target, Some(FilePickerTarget::SaveCapture { .. })) {
                    self.complete_pending_save(None);
                }
            }
        }

        #[cfg(target_os = "linux")]
        if let Some((default_name, filter_name, filter_exts)) = self.pending_linux_save_dialog.take()
        {
            // Close every capture window before opening the native Save dialog so the fullscreen
            // Wayland/X11 surface never sits in front of the file chooser.
            for &mon_id in &self.active_overlay_monitors {
                let win = capture_overlay_window(mon_id);
                if app.windows().contains(&win) {
                    app.close_window(win);
                }
            }
            for win in [
                capture_toolbar_window(),
                scroll_frame_window(),
                scroll_preview_window(),
            ] {
                if app.windows().contains(&win) {
                    app.close_window(win);
                }
            }
            self.spawn_save_dialog(default_name, filter_name, filter_exts);
        }

        #[cfg(target_os = "linux")]
        if std::mem::take(&mut self.pending_restore_capture_after_save)
            && let Some(session) = self.state.active_capture.as_mut()
            && !session.is_scroll_active()
        {
            let active_id = session.active_monitor_id;
            let bounds = session.monitor_bounds;
            if let Some(mon) = session.monitor_mut(active_id) {
                mon.overlay_promoted = false;
            }
            let win = capture_overlay_window(active_id);
            if app.windows().contains(&win) {
                app.show_window(win);
                app.focus_window(win);
            } else {
                let single_monitor = session.monitors.len() <= 1;
                app.open_window(
                    win,
                    Self::capture_overlay_options(active_id, bounds, true, single_monitor),
                );
            }
        }

        // Keep macOS overlay/toolbar window levels below IME candidate layer (20) while typing text/watermark.
        self.sync_capture_ime_window_level();

        // Initialize OS status bar / system tray icon (plus native macOS Apple application menu bar).
        if !self.tray_init_attempted {
            self.tray_init_attempted = true;
            // Give windows the exe's large icon for the taskbar and Alt+Tab (Windows only).
            seepui_platform::install_app_window_big_icons();
            #[cfg(target_os = "macos")]
            if let Some(png) = crate::icons::render_app_icon_png(512) {
                seepui_platform::set_app_icon_png(&png);
            }
            let labels = Self::build_tray_labels();
            let waker = app.waker();
            match DesktopTrayService::start(&labels, self.state.config.tray, move || {
                waker.wake();
            }) {
                Ok((service, rx)) => {
                    self.tray_service = Some(service);
                    self.tray_rx = Some(rx);
                }
                Err(err) => {
                    self.state.status_message = err;
                    // On Linux desktops without a StatusNotifierWatcher daemon, fall back to
                    // opening Settings so the app never appears stuck silently in the background.
                    #[cfg(all(unix, not(target_os = "macos")))]
                    {
                        self.open_main_on_startup = true;
                    }
                }
            }
        }

        // Initialize OS-level global hotkeys once on the main thread so capture & pin work in the background.
        if !self.hotkey_init_attempted {
            self.hotkey_init_attempted = true;
            let (tx, rx) = channel();
            let waker = app.waker();
            match GlobalHotkeyService::new(move |action| {
                let _ = tx.send(action);
                waker.wake();
            }) {
                Ok(service) => {
                    self.hotkey_service = Some(service);
                    self.hotkey_rx = Some(rx);
                }
                Err(err) => {
                    self.state.status_message = t!("status-hotkey-error", error = err).to_string();
                }
            }
        }

        // Listen for later launches of SeePUI asking this instance to show Settings.
        if self.instance_rx.is_none()
            && let Some(guard) = self.instance_guard.as_mut() {
                let (tx, rx) = channel();
                let waker = app.waker();
                guard.listen(move || {
                    let _ = tx.send(());
                    waker.wake();
                });
                self.instance_rx = Some(rx);
            }

        // Keep OS global hotkeys synchronized with Settings, and suspend them while recording a new shortcut.
        if let Some(service) = self.hotkey_service.as_mut() {
            if self.state.settings_form.recording_hotkey.is_some() {
                service.suspend();
            } else if let Err(err) = service.sync_bindings(
                &self.state.config.hotkeys.capture,
                &self.state.config.hotkeys.capture_fullscreen,
                &self.state.config.hotkeys.pin_clipboard,
                &self.state.config.hotkeys.code_image,
            ) {
                self.state.status_message = t!("status-hotkey-error", error = err).to_string();
            }
        }

        let mut opened_foreground_window = false;
        if std::mem::take(&mut self.open_main_on_startup) {
            self.state.sync_settings_form_from_config();
            self.set_dock_visible(true);
            app.open_window(Window::MAIN, Self::main_window_options());
            opened_foreground_window = true;
        }

        // Process global OS hotkey triggers (works even when SeePUI is in the background with no focused window).
        let pending_hotkeys: Vec<HotkeyAction> = self
            .hotkey_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for action in pending_hotkeys {
            match action {
                HotkeyAction::Capture => {
                    if self.trigger_global_capture(app) {
                        opened_foreground_window = true;
                    }
                }
                HotkeyAction::CaptureFullscreen => {
                    if self.trigger_instant_fullscreen_capture(app) {
                        opened_foreground_window = true;
                    }
                }
                HotkeyAction::PinClipboard => {
                    if let Ok(Some(img)) = self.clipboard.read_image() {
                        self.open_pin_window_from_image(app, img);
                    }
                }
                HotkeyAction::CodeImage => {
                    self.trigger_code_image_from_clipboard();
                }
            }
        }

        // Drain asynchronous background code-image detection & rendering results.
        let code_image_results: Vec<CodeImageWorkerResult> = self
            .code_image_res_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for res in code_image_results {
            match res {
                CodeImageWorkerResult::NeedsLanguagePicker { source } => {
                    self.open_code_image_language_picker(app, source);
                    opened_foreground_window = true;
                }
                CodeImageWorkerResult::Rendered {
                    language,
                    image,
                    png,
                } => {
                    self.record_history_png(
                        image.width(),
                        image.height(),
                        &png,
                        HistoryAction::Copy,
                        None,
                    );
                    // The tray and the hotkey often get here with no window open, so `ui`, which
                    // copies a parked PNG, may not run for a long time: copy now instead.
                    let copied = self
                        .clipboard
                        .copy_png_with_sdr_fallback(&png, Some(&image))
                        .is_ok();
                    // Linux has no direct PNG write. A shown window's CPUI copy keeps the
                    // clipboard for the app's lifetime, so park for that; with none shown, arboard
                    // copies now, and the image outlives the call only if a clipboard manager
                    // takes it over.
                    #[cfg(all(unix, not(target_os = "macos")))]
                    let copied = copied
                        || (!app.windows().iter().any(|&w| app.is_window_visible(w))
                            && self.clipboard.copy_image(&image).is_ok());
                    drop(image);
                    if copied {
                        self.state.status_message = t!(
                            "status-code-image-created",
                            language = language.display_name()
                        )
                        .to_string();
                    } else {
                        self.pending_clipboard_png = Some(png);
                    }
                    self.schedule_memory_trim();
                    self.wake_now();
                }
                CodeImageWorkerResult::Failed(err) => {
                    self.state.status_message = t!("code-image-failed", error = err).to_string();
                    self.wake_now();
                }
                CodeImageWorkerResult::Preview { generation, image } => {
                    let preview = &mut self.state.code_image_preview;
                    if generation == preview.generation {
                        preview.in_flight = false;
                        match image {
                            Ok(img) => {
                                let (w, h) = (img.width(), img.height());
                                preview.image = Bitmap::from_rgba(w, h, img.into_arc_bytes())
                                    .map(|bmp| (bmp, w, h));
                                preview.error = None;
                            }
                            Err(err) => preview.error = Some(err),
                        }
                    }
                }
            }
        }

        self.poll_update_check();
        if self.poll_update_install(app) {
            return;
        }

        // Drain background OCR model auto-download progress & completion events.
        let mut finished_download = false;
        let mut download_disconnected = false;
        let mut rerun_capture_ocr = false;
        let mut download_msgs = Vec::new();
        if let Some(rx) = self.pending_ocr_download_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(msg) => download_msgs.push(msg),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        download_disconnected = true;
                        break;
                    }
                }
            }
        }
        for msg in download_msgs {
            match msg {
                OcrDownloadWorkerMessage::Progress(p) => {
                    let dl = self
                        .state
                        .ocr_download
                        .get_or_insert_with(|| OcrDownloadState::starting(p.target, false));
                    dl.in_progress = true;
                    dl.label = p.label;
                    dl.file_index = p.file_index;
                    dl.file_total = p.file_total;
                    dl.downloaded_bytes = p.downloaded_bytes;
                    dl.total_bytes = p.total_bytes;
                    dl.error = None;
                }
                OcrDownloadWorkerMessage::Done => {
                    finished_download = true;
                    if let Some(dl) = self.state.ocr_download.take() {
                        rerun_capture_ocr = dl.auto_rerun_capture;
                    }
                    self.state.status_message = t!("settings-ocr-download-done").to_string();
                }
                OcrDownloadWorkerMessage::Failed { target, error } => {
                    finished_download = true;
                    let should_report_to_capture = self
                        .state
                        .ocr_download
                        .as_ref()
                        .is_some_and(|d| d.auto_rerun_capture);
                    let dl = self
                        .state
                        .ocr_download
                        .get_or_insert_with(|| OcrDownloadState::starting(target, false));
                    dl.in_progress = false;
                    dl.auto_rerun_capture = false;
                    dl.error = Some(error.clone());
                    self.state.status_message =
                        t!("settings-ocr-download-failed", error = error.clone()).to_string();
                    if should_report_to_capture
                        && let Some(session) = self.state.active_capture.as_mut()
                            && session.ocr_mode {
                                session.ocr_loading = false;
                                session.ocr_error = Some(error);
                                session.bump_revision();
                            }
                }
            }
        }
        if finished_download || download_disconnected {
            self.pending_ocr_download_rx = None;
            if download_disconnected && !finished_download {
                if let Some(dl) = self.state.ocr_download.as_mut() {
                    dl.in_progress = false;
                    dl.auto_rerun_capture = false;
                }
                if let Some(session) = self.state.active_capture.as_mut()
                    && session.ocr_mode && session.ocr_loading {
                        session.ocr_loading = false;
                        session.bump_revision();
                    }
            }
        }
        if rerun_capture_ocr {
            self.launch_ocr_worker_internal(false);
        }

        // Drain asynchronous OCR worker results (Apple Vision / Pure-Rust ONNX / FrankenOCR).
        let ocr_poll = self.pending_ocr_rx.as_ref().map(|rx| rx.try_recv());
        match ocr_poll {
            Some(Ok(msg)) => {
                self.pending_ocr_rx = None;
                self.last_ocr_used_at = Some(Instant::now());
                // Ensure `update()` wakes after the idle window even while resident in the tray so
                // Windows/Linux ONNX weights are actually evicted instead of waiting for user input.
                self.schedule_wake(OCR_MODEL_IDLE_EVICT_AFTER + Duration::from_secs(1));
                if let Some(session) = self.state.active_capture.as_mut() {
                    let pending_rect = session.ocr_pending_rect.take();
                    let was_silent = std::mem::replace(&mut session.ocr_silent_pending, false);
                    let rect_matches = pending_rect == session.selection_rect;
                    if session.ocr_mode {
                        session.ocr_loading = false;
                        match msg {
                            OcrWorkerMessage::Done { backend, result } => {
                                let count = result.lines.len();
                                session.ocr_result = Some(result);
                                session.ocr_result_rect = pending_rect;
                                session.ocr_error = None;
                                session.ocr_selection.clear();
                                session.bump_revision();
                                self.state.status_message = t!(
                                    "status-ocr-done",
                                    backend = backend.display_name(),
                                    count = count
                                )
                                .to_string();
                            }
                            OcrWorkerMessage::Failed { error } => {
                                session.ocr_result = None;
                                session.ocr_result_rect = None;
                                session.ocr_error = Some(error.clone());
                                session.ocr_selection.clear();
                                session.bump_revision();
                                self.state.status_message =
                                    t!("status-ocr-failed", error = error).to_string();
                            }
                        }
                    } else if was_silent && rect_matches {
                        match msg {
                            OcrWorkerMessage::Done { result, .. } => {
                                let is_empty = result.lines.is_empty();
                                session.ocr_result = Some(result);
                                session.ocr_result_rect = pending_rect;
                                session.ocr_error = None;
                                if session.silent_ocr_notice.is_some() {
                                    if is_empty {
                                        session.silent_ocr_notice = Some((
                                            t!("ocr-silent-no-text").to_string(),
                                            Instant::now(),
                                        ));
                                    } else {
                                        session.silent_ocr_notice = None;
                                    }
                                }
                            }
                            OcrWorkerMessage::Failed { error } => {
                                session.ocr_result = None;
                                session.ocr_result_rect = pending_rect;
                                session.ocr_error = Some(error);
                                if session.silent_ocr_notice.is_some() {
                                    session.silent_ocr_notice = Some((
                                        t!("ocr-silent-no-text").to_string(),
                                        Instant::now(),
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.pending_ocr_rx = None;
                if let Some(session) = self.state.active_capture.as_mut() {
                    let pending_rect = session.ocr_pending_rect.take();
                    let was_silent = std::mem::replace(&mut session.ocr_silent_pending, false);
                    if session.ocr_mode && session.ocr_loading {
                        session.ocr_loading = false;
                        session.ocr_error = Some("OCR worker exited unexpectedly".to_owned());
                        session.bump_revision();
                    } else if was_silent && pending_rect == session.selection_rect {
                        session.ocr_result = None;
                        session.ocr_result_rect = pending_rect;
                        session.ocr_error = Some("OCR worker exited unexpectedly".to_owned());
                        if session.silent_ocr_notice.is_some() {
                            session.silent_ocr_notice = Some((
                                t!("ocr-silent-no-text").to_string(),
                                Instant::now(),
                            ));
                        }
                    }
                }
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }

        // Drain non-blocking Accessibility webpage DOM/UI element probe results during `Selecting`.
        if let Some(session) = self.state.active_capture.as_mut()
            && session.stage == CaptureStage::Selecting {
                let ax_results: Vec<AxProbeResult> = session
                    .ax_probe
                    .as_ref()
                    .map(|p| p.result_rx.try_iter().collect())
                    .unwrap_or_default();
                let now = Instant::now();
                for res in ax_results {
                    if let Some(mon) = session.monitor_mut(res.monitor_id) {
                        let scale_x =
                            (mon.image.width() as f32 / mon.monitor_bounds.width.max(1.0)).max(1.0);
                        let live_pt = mon.live_cursor_img.or(mon.ax_last_probe);
                        let still_near = live_pt.is_none_or(|cur| {
                            (cur.x - res.probe_img.x).hypot(cur.y - res.probe_img.y)
                                <= 32.0 * scale_x
                        });
                        if !still_near {
                            continue;
                        }
                        mon.ax_chain = res.chain;
                        mon.ax_depth = 0;

                        let candidate = mon
                            .ax_chain
                            .first()
                            .filter(|(r, _)| live_pt.is_none_or(|cur| r.contains(cur)))
                            .map(|(r, l)| (*r, Some(l.clone())))
                            .or_else(|| {
                                live_pt.map(|cur| {
                                    let hit = mon.smart_selector.hit_test(cur);
                                    let label = hit.source_window_id.map(|_| hit.label);
                                    (hit.bounds, label)
                                })
                            });

                        if let Some((new_rect, new_label)) = candidate {
                            let prev_still_valid = mon
                                .hover_candidate
                                .is_some_and(|prev| live_pt.is_some_and(|cur| prev.contains(cur)));
                            if !prev_still_valid {
                                // Cursor left the previous box: switch immediately and cleanly.
                                mon.hover_candidate = Some(new_rect);
                                mon.hover_candidate_label = new_label;
                                mon.hover_switched_at = Some(now);
                            } else if let Some(prev) = mon.hover_candidate {
                                let edge_tol = 14.0 * scale_x;
                                let nearly_same = (prev.x - new_rect.x).abs() <= edge_tol
                                    && (prev.y - new_rect.y).abs() <= edge_tol
                                    && (prev.right() - new_rect.right()).abs() <= edge_tol
                                    && (prev.bottom() - new_rect.bottom()).abs() <= edge_tol;
                                // Never bounce outward to a larger container while cursor sits comfortably
                                // inside the current valid box (user can press Tab to step outward).
                                let inset = 6.0 * scale_x;
                                let comfortably_inside = live_pt.is_some_and(|cur| {
                                    cur.x >= prev.x + inset
                                        && cur.x <= prev.right() - inset
                                        && cur.y >= prev.y + inset
                                        && cur.y <= prev.bottom() - inset
                                });
                                let bouncing_outward =
                                    comfortably_inside && new_rect.area() > prev.area() * 1.05;
                                let in_cooldown = mon.hover_switched_at.is_some_and(|t| {
                                    now.duration_since(t) < Duration::from_millis(120)
                                });
                                if !nearly_same && !bouncing_outward && !in_cooldown {
                                    mon.hover_candidate = Some(new_rect);
                                    mon.hover_candidate_label = new_label;
                                    mon.hover_switched_at = Some(now);
                                }
                            }
                        }
                    }
                }
            }

        // Drive smooth scrim fade-out to completion (120ms) and close toolbar immediately while fading.
        if let Some((closing_started, restore_settings)) = self
            .state
            .active_capture
            .as_ref()
            .and_then(|s| s.closing)
        {
            if app.windows().contains(&capture_toolbar_window()) {
                app.close_window(capture_toolbar_window());
            }
            if closing_started.elapsed()
                >= Duration::from_millis(CaptureSession::SCRIM_FADE_OUT_MS as u64)
            {
                self.finish_capture_session(restore_settings);
            }
        }

        // Once Editing locks onto a single monitor, close any extra unselected monitor overlays
        // whose full-screen RGBA buffers have already been released.
        if let Some(session) = self.state.active_capture.as_ref()
            && session.stage == CaptureStage::Editing && self.active_overlay_monitors.len() > 1 {
                let active_id = session.active_monitor_id;
                let stale: Vec<u32> = self
                    .active_overlay_monitors
                    .iter()
                    .copied()
                    .filter(|&id| id != active_id)
                    .collect();
                for mon_id in stale {
                    seepui_platform::hide_window_by_title(&capture_overlay_title(mon_id));
                    let win = capture_overlay_window(mon_id);
                    if app.windows().contains(&win) {
                        app.close_window(win);
                    }
                }
                self.active_overlay_monitors.retain(|&id| id == active_id);
            }

        // Ensure ALL monitor overlays, floating toolbar, and scroll auxiliary windows close together when a session ends.
        if std::mem::take(&mut self.pending_close_capture) || self.state.active_capture.is_none() {
            seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
            if app.windows().contains(&capture_toolbar_window()) {
                app.close_window(capture_toolbar_window());
            }
            if app.windows().contains(&scroll_frame_window()) {
                app.close_window(scroll_frame_window());
            }
            if app.windows().contains(&scroll_preview_window()) {
                app.close_window(scroll_preview_window());
            }
            let mon_ids: Vec<u32> = if self.state.active_capture.is_none() {
                std::mem::take(&mut self.active_overlay_monitors)
            } else {
                self.active_overlay_monitors.clone()
            };
            for mon_id in mon_ids {
                let win = capture_overlay_window(mon_id);
                if app.windows().contains(&win) {
                    seepui_platform::hide_window_by_title(&capture_overlay_title(mon_id));
                    app.close_window(win);
                }
            }
        }

        if let Some(due) = self.pending_capture_at
            && Instant::now() >= due {
                self.pending_capture_at = None;
                let lock_fullscreen = std::mem::take(&mut self.pending_capture_fullscreen);
                self.start_capture_from_control(app, lock_fullscreen);
            }

        // Drain live scrolling-capture worker messages & orchestrate click-through frame + live preview windows.
        if let Some(session) = self.state.active_capture.as_mut() {
            if let Some(ls) = session.live_scroll.as_mut() {
                let mut latest_stitched: Option<(Option<RgbaImage>, u32, u32, usize, bool)> = None;
                let mut got_warning = false;
                let mut auto_stopped = false;
                while let Ok(msg) = ls.update_rx.try_recv() {
                    match msg {
                        ScrollWorkerMessage::Stitched {
                            preview_thumb,
                            full_width,
                            full_height,
                            frame_count,
                            grew_up,
                        } => {
                            latest_stitched = Some((
                                preview_thumb,
                                full_width,
                                full_height,
                                frame_count,
                                grew_up,
                            ));
                        }
                        ScrollWorkerMessage::LowMatchWarning => {
                            got_warning = true;
                        }
                        ScrollWorkerMessage::AutoScrollStopped => {
                            auto_stopped = true;
                        }
                    }
                }
                if let Some((thumb_opt, fw, fh, frame_count, grew_up)) = latest_stitched {
                    if let Some(thumb) = thumb_opt {
                        ls.preview_bitmap =
                            Bitmap::from_rgba(thumb.width(), thumb.height(), thumb.into_arc_bytes());
                    }
                    ls.stitched_width = fw;
                    ls.stitched_height = fh;
                    ls.frame_count = frame_count;
                    ls.last_direction_up = grew_up;
                }
                if got_warning {
                    ls.warning_until = Some(Instant::now() + Duration::from_millis(1400));
                }
                if auto_stopped {
                    ls.auto_scroll_dir = AutoScrollDirection::Off;
                }

                // Detach toolbar ownership before closing overlays so Windows never cascade-destroys toolbar.
                seepui_platform::sync_capture_toolbar_owner(CAPTURE_TOOLBAR_TITLE, None);
                // Close frozen monitor overlays immediately so the desktop underneath is live & scrollable.
                for mon in &session.monitors {
                    let win = capture_overlay_window(mon.monitor_id);
                    if app.windows().contains(&win) {
                        seepui_platform::hide_window_by_title(&capture_overlay_title(
                            mon.monitor_id,
                        ));
                        app.close_window(win);
                    }
                }

                // Open click-through outer border frame window around the capture region.
                if self.pending_save_bytes.is_none()
                    && !app.windows().contains(&scroll_frame_window())
                {
                    let r = ls.region_logical;
                    let outset = windows::scroll_capture::SCROLL_FRAME_OUTSET;
                    ls.frame_promoted = false;
                    app.open_window(
                        scroll_frame_window(),
                        Options::new(SCROLL_FRAME_TITLE)
                            .position(r.x - outset, r.y - outset)
                            .size(
                                (r.width + outset * 2.0).max(16.0),
                                (r.height + outset * 2.0).max(16.0),
                            )
                            .decorations(false)
                            .transparent(true)
                            .always_on_top(true)
                            .skip_taskbar(true)
                            .resizable(false)
                            .focused(false),
                    );
                }

                // Open or close the live growing preview side panel window.
                if ls.show_preview {
                    if self.pending_save_bytes.is_none()
                        && !app.windows().contains(&scroll_preview_window())
                    {
                        let (px, py, pw, ph) = windows::scroll_capture::compute_preview_window_rect(
                            ls.region_logical,
                            ls.monitor_bounds,
                        );
                        ls.preview_promoted = false;
                        app.open_window(
                            scroll_preview_window(),
                            Options::new(SCROLL_PREVIEW_TITLE)
                                .position(px, py)
                                .size(pw, ph)
                                .decorations(false)
                                .transparent(true)
                                .always_on_top(true)
                                .skip_taskbar(true)
                                .resizable(false)
                                .focused(false),
                        );
                    }
                } else if app.windows().contains(&scroll_preview_window()) {
                    app.close_window(scroll_preview_window());
                }
            } else {
                // Ensure scroll auxiliary windows close once live scrolling finishes or cancels.
                if app.windows().contains(&scroll_frame_window()) {
                    app.close_window(scroll_frame_window());
                }
                if app.windows().contains(&scroll_preview_window()) {
                    app.close_window(scroll_preview_window());
                }
            }
        }

        // Reopen the active monitor's editing overlay when returning from live scroll capture to Editor.
        if std::mem::take(&mut self.pending_reopen_overlay_after_scroll)
            && let Some(session) = self.state.active_capture.as_mut() {
                let mon_id = session.active_monitor_id;
                let bounds = session.monitor_bounds;
                if let Some(mon) = session.monitor_mut(mon_id) {
                    mon.overlay_promoted = false;
                }
                let win = capture_overlay_window(mon_id);
                if !app.windows().contains(&win) {
                    seepui_platform::activate_app_for_capture();
                    let single_monitor = session.monitors.len() <= 1;
                    app.open_window(
                        win,
                        Self::capture_overlay_options(mon_id, bounds, true, single_monitor),
                    );
                }
            }

        // Automatically open the dedicated borderless floating toolbar window once selection enters
        // Editing stage (on Linux, only during live scroll capture because non-scroll editing embeds
        // the toolbar directly inside the fullscreen capture overlay).
        let use_separate_toolbar = !windows::capture_overlay::EMBEDDED_TOOLBAR_IN_OVERLAY
            || self
                .state
                .active_capture
                .as_ref()
                .is_some_and(CaptureSession::is_scroll_active);
        let should_open_toolbar = use_separate_toolbar
            && self.pending_save_bytes.is_none()
            && self.save_dialog_rx.is_none()
            && self
                .state
                .active_capture
                .as_ref()
                .is_some_and(|s| s.stage == CaptureStage::Editing && !s.is_closing())
            && !self.state.config.toolbar.is_disabled()
            && !app.windows().contains(&capture_toolbar_window());
        if should_open_toolbar {
            let is_stitched = self
                .state
                .active_capture
                .as_ref()
                .is_some_and(|s| s.is_stitched_image);
            let (pill_w, pill_h, win_w, win_h) =
                windows::capture_overlay::toolbar_window_metrics(
                    &self.state.config.toolbar,
                    cpui::Theme::dark().control_height,
                    is_stitched,
                );
            let secondary_h = windows::capture_overlay::TOOLBAR_SECONDARY_HEIGHT;
            let pad_x = windows::capture_overlay::TOOLTIP_PAD_X;
            let pad_top = windows::capture_overlay::TOOLTIP_PAD_TOP;

            let (win_x, win_y) = {
                let s = self.state.active_capture.as_mut().unwrap();
                let ((main_x, main_y), secondary_above) =
                    s.compute_toolbar_initial_layout(pill_w, pill_h, secondary_h);
                s.toolbar_promoted = false;
                s.toolbar_drag = None;
                s.toolbar_last_size = (win_w, win_h);
                s.toolbar_pill_h = pill_h;
                s.toolbar_had_secondary = false;
                s.toolbar_secondary_above = secondary_above;
                s.toolbar_main_origin_tl = Some((main_x, main_y));
                ((main_x - pad_x).round(), (main_y - pad_top).round())
            };
            app.open_window(
                capture_toolbar_window(),
                Options::new(CAPTURE_TOOLBAR_TITLE)
                    .position(win_x, win_y)
                    .size(win_w, win_h)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .popups_outside(true)
                    .skip_taskbar(true)
                    .resizable(false)
                    .focused(false),
            );
        }

        if std::mem::take(&mut self.pending_focus_overlay)
            && let Some(mon_id) = self
                .state
                .active_capture
                .as_ref()
                .map(|s| s.active_monitor_id)
            {
                let win = capture_overlay_window(mon_id);
                if app.windows().contains(&win) {
                    seepui_platform::sync_capture_toolbar_owner(
                        CAPTURE_TOOLBAR_TITLE,
                        Some(&capture_overlay_title(mon_id)),
                    );
                    app.focus_window(win);
                }
            }

        if std::mem::take(&mut self.pending_restore_main) {
            self.set_dock_visible(true);
            app.show_window(Window::MAIN);
            app.focus_window(Window::MAIN);
            opened_foreground_window = true;
        }

        if app.reopened() && app.windows().is_empty() {
            self.state.sync_settings_form_from_config();
            self.set_dock_visible(true);
            app.open_window(Window::MAIN, Self::main_window_options());
            opened_foreground_window = true;
        }

        // Redraw the tray glyph if the Windows taskbar switched between light and dark.
        if let Some(tray) = self.tray_service.as_mut() {
            tray.sync_taskbar_theme();
        }

        let mut pending_cmds: Vec<TrayCommand> = self
            .tray_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        // A second launch of SeePUI opens Settings here, the same way the tray item does.
        if self
            .instance_rx
            .as_ref()
            .is_some_and(|rx| rx.try_iter().count() > 0)
        {
            pending_cmds.push(TrayCommand::OpenSettings);
        }

        for cmd in pending_cmds {
            match cmd {
                TrayCommand::OpenSettings => {
                    self.state.sync_settings_form_from_config();
                    self.set_dock_visible(true);
                    seepui_platform::activate_app_for_capture();
                    if app.windows().contains(&Window::MAIN) {
                        app.show_window(Window::MAIN);
                        app.focus_window(Window::MAIN);
                    } else {
                        app.open_window(Window::MAIN, Self::main_window_options());
                    }
                    opened_foreground_window = true;
                }
                TrayCommand::OpenHistory => {
                    self.state.settings_tab = SettingsTab::History;
                    self.state.sync_settings_form_from_config();
                    self.set_dock_visible(true);
                    seepui_platform::activate_app_for_capture();
                    if app.windows().contains(&Window::MAIN) {
                        app.show_window(Window::MAIN);
                        app.focus_window(Window::MAIN);
                    } else {
                        app.open_window(Window::MAIN, Self::main_window_options());
                    }
                    opened_foreground_window = true;
                }
                TrayCommand::OpenAbout => {
                    self.set_dock_visible(true);
                    seepui_platform::activate_app_for_capture();
                    let win = about_window();
                    if app.windows().contains(&win) {
                        app.show_window(win);
                        app.focus_window(win);
                    } else {
                        app.open_window(
                            win,
                            Options::new(t!("about-title").to_string())
                                .icon(self.icons.brand(64))
                                .size(260, 184)
                                .resizable(false)
                                .centered(),
                        );
                    }
                    opened_foreground_window = true;
                }
                TrayCommand::Capture => {
                    if self.trigger_global_capture(app) {
                        opened_foreground_window = true;
                    }
                }
                TrayCommand::PinFromClipboard => {
                    if let Ok(Some(img)) = self.clipboard.read_image() {
                        self.open_pin_window_from_image(app, img);
                    }
                }
                TrayCommand::CodeImageFromClipboard => {
                    self.trigger_code_image_from_clipboard();
                }
                TrayCommand::Quit => {
                    app.quit();
                    return;
                }
            }
        }

        self.sync_dock_visibility(app, opened_foreground_window);
    }

    fn close_requested(&mut self, window: Window) -> bool {
        let is_scrolling = self
            .state
            .active_capture
            .as_ref()
            .is_some_and(CaptureSession::is_scroll_active);
        let is_overlay_win = self
            .active_overlay_monitors
            .iter()
            .any(|&id| capture_overlay_window(id) == window);

        if window == Window::MAIN {
            self.release_settings_caches();
            self.notify_foreground_window_closed();
        } else if window == about_window() {
            self.notify_foreground_window_closed();
        } else if window == code_image_language_window() {
            self.state.pending_code_image = None;
        } else if window == capture_toolbar_window() || (is_overlay_win && !is_scrolling) {
            self.finish_capture_session(true);
        } else if let Some(&pin_id) = self.state.pins.keys().find(|&&id| pin_window(id) == window) {
            self.state.pins.remove(&pin_id);
            seepui_platform::release_unused_memory();
            self.schedule_memory_trim();
        }
        true
    }
}
