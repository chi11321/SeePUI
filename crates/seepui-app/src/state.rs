use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use cpui::{Bitmap, Window};
use seepui_capture::{ScrollStitcher, SmartSelector};
use seepui_core::{
    AppConfig, CodeImageConfig, HdrImage, HistoryStore, Point, Rect, RgbaColor, RgbaImage,
};
use seepui_editor::{Annotation, AnnotationId, EditorDocument, ToolKind};
use seepui_ocr::{OcrBackendKind, OcrDownloadProgress, OcrDownloadTarget, OcrResult, OcrSelection};

/// Window identifiers managed by [`crate::app::SeePuiApp`].
///
/// Note: `Window::MAIN` is the unified Settings main window.
pub fn capture_overlay_window(monitor_id: u32) -> Window {
    Window::named(("capture-overlay", monitor_id))
}

/// Unique native title per monitor overlay so platform promotion targets each exact display.
pub fn capture_overlay_title(monitor_id: u32) -> String {
    format!("SeePUI Capture #{monitor_id}")
}

/// Separate native borderless floating toolbar window
/// so dragging the toolbar is hardware-composited by the OS window server at 120fps with zero
/// CPU redraw of the fullscreen screenshot canvas.
pub fn capture_toolbar_window() -> Window {
    Window::named("capture-toolbar")
}

/// Click-through transparent live border window around the active scroll-capture region.
pub fn scroll_frame_window() -> Window {
    Window::named("scroll-frame")
}

/// Live stitched long-screenshot preview window rendered beside the scroll-capture region.
pub fn scroll_preview_window() -> Window {
    Window::named("scroll-preview")
}

pub fn pin_window(id: u64) -> Window {
    Window::named(("pin", id))
}

pub fn pin_window_title(id: u64) -> String {
    format!("SeePUI Pin #{id}")
}

pub fn about_window() -> Window {
    Window::named("about")
}

/// Language picker dialog shown when clipboard code language auto-detection fails.
pub fn code_image_language_window() -> Window {
    Window::named("code-image-language")
}

/// Built-in CPUI file/folder picker shown when the OS has no native file dialog backend
/// (e.g. minimal Linux desktops without `xdg-desktop-portal`, `zenity`, or `kdialog`).
pub fn file_picker_window() -> Window {
    Window::named("file-picker")
}

/// Destination of the built-in fallback file/folder picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePickerTarget {
    SaveCapture { default_ext: &'static str },
    SettingsSaveDir,
    SettingsOcrModelDir,
}

impl FilePickerTarget {
    pub fn is_save_file(self) -> bool {
        matches!(self, Self::SaveCapture { .. })
    }
}

/// One entry listed inside the built-in file/folder picker.
#[derive(Debug, Clone)]
pub struct FilePickerEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// State for the built-in CPUI file/folder picker window.
pub struct FilePickerState {
    pub target: FilePickerTarget,
    pub title: String,
    pub current_dir: PathBuf,
    pub path_input: String,
    pub file_name: String,
    pub entries: Arc<[FilePickerEntry]>,
    pub places: Arc<[(String, PathBuf)]>,
    pub show_hidden: bool,
    pub new_folder_open: bool,
    pub new_folder_name: String,
    pub error: Option<String>,
}

impl FilePickerState {
    pub fn new(
        target: FilePickerTarget,
        title: String,
        start_dir: Option<PathBuf>,
        default_file_name: String,
    ) -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        let current_dir = start_dir
            .filter(|p| p.is_dir())
            .or_else(|| {
                target
                    .is_save_file()
                    .then(AppConfig::default_user_pictures_dir)
                    .flatten()
                    .filter(|p| p.is_dir())
            })
            .or_else(|| home.clone())
            .or_else(|| std::env::current_dir().ok().filter(|p| p.is_dir()))
            .unwrap_or_else(|| PathBuf::from("/"));

        let mut places: Vec<(String, PathBuf)> = Vec::new();
        let mut push_place = |label: &str, p: PathBuf| {
            if p.is_dir() && !places.iter().any(|(_, existing)| existing == &p) {
                places.push((label.to_owned(), p));
            }
        };
        if let Some(ref h) = home {
            push_place("Home", h.clone());
            for sub in ["Desktop", "Pictures", "Downloads", "Documents"] {
                push_place(sub, h.join(sub));
            }
        }
        #[cfg(unix)]
        push_place("/", PathBuf::from("/"));

        let path_input = current_dir.display().to_string();
        let mut state = Self {
            target,
            title,
            current_dir,
            path_input,
            file_name: default_file_name,
            entries: Arc::from([]),
            places: Arc::from(places),
            show_hidden: false,
            new_folder_open: false,
            new_folder_name: String::new(),
            error: None,
        };
        state.refresh_entries();
        state
    }

    pub fn navigate(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.error = Some(format!("Not a directory: {}", dir.display()));
            return;
        }
        self.current_dir = dir;
        self.path_input = self.current_dir.display().to_string();
        self.error = None;
        self.new_folder_open = false;
        self.new_folder_name.clear();
        self.refresh_entries();
    }

    pub fn navigate_from_input(&mut self) {
        let trimmed = self.path_input.trim();
        if trimmed.is_empty() {
            return;
        }
        let expanded = if let Some(rest) = trimmed.strip_prefix("~/")
            && let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        {
            home.join(rest)
        } else if trimmed == "~"
            && let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        {
            home
        } else {
            PathBuf::from(trimmed)
        };
        self.navigate(expanded);
    }

    pub fn create_subfolder(&mut self) {
        let name = self.new_folder_name.trim().to_owned();
        if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
            self.error = Some("Invalid folder name".to_owned());
            return;
        }
        let next = self.current_dir.join(&name);
        match std::fs::create_dir_all(&next) {
            Ok(()) => self.navigate(next),
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    pub fn refresh_entries(&mut self) {
        let read = match std::fs::read_dir(&self.current_dir) {
            Ok(rd) => rd,
            Err(err) => {
                self.entries = Arc::from([]);
                self.error = Some(err.to_string());
                return;
            }
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let include_files = self.target.is_save_file();
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !self.show_hidden && name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let is_dir = entry
                .file_type()
                .map(|ft| ft.is_dir() || (ft.is_symlink() && path.is_dir()))
                .unwrap_or_else(|_| path.is_dir());
            if is_dir {
                dirs.push(FilePickerEntry {
                    name,
                    path,
                    is_dir: true,
                });
            } else if include_files {
                files.push(FilePickerEntry {
                    name,
                    path,
                    is_dir: false,
                });
            }
        }
        dirs.sort_by_key(|a| a.name.to_ascii_lowercase());
        files.sort_by_key(|a| a.name.to_ascii_lowercase());
        dirs.extend(files);
        self.entries = Arc::from(dirs);
    }

    pub fn resolved_selection(&self) -> Result<PathBuf, String> {
        match self.target {
            FilePickerTarget::SaveCapture { default_ext } => {
                let raw_name = self.file_name.trim();
                if raw_name.is_empty() {
                    return Err("Please enter a file name".to_owned());
                }
                let candidate = PathBuf::from(raw_name);
                let mut target = if candidate.is_absolute() {
                    candidate
                } else {
                    self.current_dir.join(candidate)
                };
                if target.extension().is_none() && !default_ext.is_empty() {
                    target.set_extension(default_ext);
                }
                if target.is_dir() {
                    return Err("Selected path is a directory".to_owned());
                }
                if let Some(parent) = target.parent()
                    && !parent.as_os_str().is_empty()
                    && !parent.is_dir()
                {
                    return Err(format!("Folder does not exist: {}", parent.display()));
                }
                Ok(target)
            }
            FilePickerTarget::SettingsSaveDir | FilePickerTarget::SettingsOcrModelDir => {
                let trimmed = self.path_input.trim();
                if !trimmed.is_empty() {
                    let typed = PathBuf::from(trimmed);
                    if typed.is_dir() {
                        return Ok(typed);
                    }
                }
                if self.current_dir.is_dir() {
                    Ok(self.current_dir.clone())
                } else {
                    Err(format!(
                        "Folder does not exist: {}",
                        self.current_dir.display()
                    ))
                }
            }
        }
    }
}

/// Pending clipboard snippet awaiting a manual language choice in the picker window.
pub struct PendingCodeImage {
    /// Raw clipboard text captured when the hotkey fired.
    pub source: String,
    /// Pre-formatted, bounded preview lines displayed in the picker dialog (computed once so
    /// repaints never re-format huge clipboard buffers).
    pub preview_lines: Vec<String>,
    /// Language currently highlighted in the picker.
    pub language: seepui_codeimage::Language,
}

impl PendingCodeImage {
    pub fn new(source: String) -> Self {
        let preview_lines = build_code_image_preview_lines(&source);
        Self {
            source,
            preview_lines,
            language: seepui_codeimage::Language::Rust,
        }
    }
}

fn build_code_image_preview_lines(source: &str) -> Vec<String> {
    const MAX_PREVIEW_LINES: usize = 40;
    const MAX_PREVIEW_CHARS: usize = 2400;
    let lines = seepui_codeimage::format_source_limited(source, MAX_PREVIEW_LINES);
    let mut out = Vec::with_capacity(lines.len());
    let mut remaining = MAX_PREVIEW_CHARS;
    for line in lines {
        let char_count = line.chars().count();
        if char_count <= remaining {
            remaining -= char_count;
            out.push(line);
            if remaining == 0 {
                out.push("…".to_string());
                break;
            }
            remaining = remaining.saturating_sub(1); // account for newline
        } else {
            let truncated: String = line.chars().take(remaining).collect();
            if !truncated.is_empty() {
                out.push(truncated);
            }
            out.push("…".to_string());
            break;
        }
    }
    out
}

/// Progress of the "Check for updates" and in-place self-update workflow in Settings → General.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available {
        release: crate::update::ReleaseInfo,
        can_self_update: bool,
    },
    Downloading {
        release: crate::update::ReleaseInfo,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Installing {
        release: crate::update::ReleaseInfo,
    },
    Restarting {
        version: String,
    },
    Failed {
        error: String,
        release: Option<crate::update::ReleaseInfo>,
        can_self_update: bool,
    },
}

impl UpdateStatus {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking
                | Self::Downloading { .. }
                | Self::Installing { .. }
                | Self::Restarting { .. }
        )
    }

    pub fn download_fraction(&self) -> f32 {
        match self {
            Self::Downloading {
                downloaded_bytes,
                total_bytes: Some(total),
                ..
            } if *total > 0 => (*downloaded_bytes as f64 / *total as f64).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Capture,
    History,
    General,
    Hotkeys,
    Toolbar,
    CodeImage,
    Ocr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyField {
    Capture,
    CaptureFullscreen,
    Pin,
    CodeImage,
    ToolRect,
    ToolLine,
    ToolEllipse,
    ToolArrow,
    ToolBrush,
    ToolHighlighter,
    ToolMosaic,
    ToolText,
    ToolWatermark,
    ToolEraser,
    ToolOcr,
    ToolScroll,
    ToolPin,
    ToolSave,
}

/// Editable text-field buffers backing optional directory fields in [`AppConfig`].
#[derive(Debug, Clone, Default)]
pub struct SettingsFormState {
    pub save_dir_input: String,
    pub ocr_model_dir_input: String,
    pub recording_hotkey: Option<HotkeyField>,
}

impl SettingsFormState {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            save_dir_input: config
                .default_save_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            ocr_model_dir_input: config
                .ocr
                .model_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            recording_hotkey: None,
        }
    }
}

/// Lifecycle phase of an active capture overlay session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureStage {
    /// Hovering highlights smart windows & webpage DOM tags / visual blocks across all displays.
    Selecting,
    /// Selection is locked on `active_monitor_id`; floating draggable toolbar window is visible.
    Editing,
}

/// Which handle of `selection_rect` (or box annotation) is being dragged during resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Which control handle of a selected annotation is being dragged during secondary editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationHandle {
    LineStart,
    LineEnd,
    BoxCorner(ResizeHandle),
}

/// Deferred native window drag state: armed on mouse-down, and only activated on the
/// following frame once pointer displacement occurs so clicks never cause a render flash.
#[derive(Debug, Clone, Copy)]
pub struct ToolbarDragState {
    pub mouse_x0: f64,
    pub mouse_y0: f64,
    pub win_x0: f64,
    pub win_y0: f64,
    pub last_win_x: f64,
    pub last_win_y: f64,
    pub moving: bool,
}

/// Live preview of an annotation currently being dragged on the canvas (image pixel coordinates).
#[derive(Debug, Clone)]
pub struct DrawingDraft {
    pub tool: ToolKind,
    pub start: Point,
    pub current: Point,
    pub points: Vec<Point>,
    pub color: RgbaColor,
    pub stroke_width: f32,
    pub mosaic_block_size: u32,
    pub brush_mosaic: bool,
}

/// Direct on-image text editing state (rendered straight onto the screenshot canvas with no popup box).
#[derive(Debug, Clone)]
pub struct TextDraft {
    /// Existing annotation being re-edited, or `None` when placing a new text annotation.
    pub editing_id: Option<AnnotationId>,
    /// Original annotation snapshot for undo history when re-editing an existing text annotation.
    pub before: Option<Annotation>,
    /// Image pixel position of the text top-left anchor.
    pub origin_img: Point,
    pub content: String,
    /// Caret position in Unicode scalar values (`chars`).
    pub cursor_chars: usize,
    /// Live IME composition string (e.g. Chinese Pinyin preedit), drawn underlined at the caret.
    pub preedit: String,
    pub color: RgbaColor,
    pub font_size: f32,
}

impl TextDraft {
    pub fn insert_str(&mut self, text: &str) {
        let byte_idx = self.cursor_byte_index();
        self.content.insert_str(byte_idx, text);
        self.cursor_chars += text.chars().count();
    }

    pub fn backspace(&mut self) -> bool {
        if self.cursor_chars == 0 {
            return false;
        }
        let end = self.cursor_byte_index();
        self.cursor_chars -= 1;
        let start = self.cursor_byte_index();
        self.content.replace_range(start..end, "");
        true
    }

    pub fn delete_forward(&mut self) -> bool {
        let len = self.content.chars().count();
        if self.cursor_chars >= len {
            return false;
        }
        let start = self.cursor_byte_index();
        let next_ch_len = self.content[start..]
            .chars()
            .next()
            .map_or(0, char::len_utf8);
        self.content.replace_range(start..start + next_ch_len, "");
        true
    }

    pub fn move_left(&mut self) -> bool {
        if self.cursor_chars > 0 {
            self.cursor_chars -= 1;
            true
        } else {
            false
        }
    }

    pub fn move_right(&mut self) -> bool {
        let len = self.content.chars().count();
        if self.cursor_chars < len {
            self.cursor_chars += 1;
            true
        } else {
            false
        }
    }

    pub fn cursor_byte_index(&self) -> usize {
        self.content
            .char_indices()
            .nth(self.cursor_chars)
            .map_or(self.content.len(), |(idx, _)| idx)
    }
}

/// Active pointer interaction on the capture canvas.
#[derive(Debug, Clone, Default)]
pub enum CanvasInteraction {
    #[default]
    Idle,
    /// Dragging a new selection rectangle during `CaptureStage::Selecting`.
    SelectingDrag {
        start_img: Point,
        current_img: Point,
    },
    /// Moving the existing `selection_rect`.
    MovingSelection { start_img: Point, orig_rect: Rect },
    /// Resizing `selection_rect` via one of its 8 handles.
    ResizingSelection {
        handle: ResizeHandle,
        start_img: Point,
        orig_rect: Rect,
    },
    /// Moving an already-placed annotation (secondary editing).
    MovingAnnotation {
        id: AnnotationId,
        start_img: Point,
        before: Annotation,
    },
    /// Resizing or moving an endpoint/corner handle of an already-placed annotation.
    ResizingAnnotation {
        id: AnnotationId,
        handle: AnnotationHandle,
        start_img: Point,
        before: Annotation,
    },
    /// Drawing a vector/mosaic/eraser annotation preview.
    Drawing(DrawingDraft),
    /// Dragging text selection directly over recognized OCR boxes.
    OcrDrag { start_img: Point, dragged: bool },
    /// Panning a zoomed stitched scroll screenshot while editing.
    PanningStitched {
        start_ptr: (f32, f32),
        orig_pan: (f32, f32),
        via_middle: bool,
    },
}

/// Coalesced background hybrid smart-element probe request (OS Accessibility DOM + pure-Rust
/// cross-platform visual webpage/UI block detector).
#[derive(Debug, Clone)]
pub struct AxProbeRequest {
    pub monitor_id: u32,
    pub owner_pid: i32,
    pub app_name: String,
    pub global_x: f64,
    pub global_y: f64,
    pub window_bounds_logical: Rect,
    pub window_bounds_img: Rect,
    pub monitor_bounds: Rect,
    pub monitor_image: Arc<RgbaImage>,
    pub scale_x: f32,
    pub scale_y: f32,
    pub img_w: f32,
    pub img_h: f32,
}

/// Background smart-element hit-test result delivered back to the UI thread.
#[derive(Debug, Clone)]
pub struct AxProbeResult {
    pub monitor_id: u32,
    pub probe_img: Point,
    /// Ancestor chain `[innermost DOM tag / visual block, parent container, ...]` in monitor image pixels.
    pub chain: Vec<(Rect, String)>,
}

/// Handle to the coalesced background smart-element hit-testing worker thread (0% CPU when idle,
/// automatically stops on `Drop` or when leaving `CaptureStage::Selecting`).
pub struct AxProbeHandle {
    pub stop_flag: Arc<AtomicBool>,
    pub pending_req: Arc<(Mutex<Option<AxProbeRequest>>, Condvar)>,
    pub result_rx: Receiver<AxProbeResult>,
}

impl AxProbeHandle {
    /// Submits a coalesced probe request (overwriting any unprocessed older cursor position).
    pub fn submit(&self, req: AxProbeRequest) {
        let (lock, cvar) = &*self.pending_req;
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(req);
            cvar.notify_one();
        }
    }
}

impl Drop for AxProbeHandle {
    fn drop(&mut self) {
        // Lock the mutex before setting stop_flag & notifying so `spawn_ax_probe_worker` can
        // never suffer a lost wakeup, and immediately clear any queued full-screen `Arc<RgbaImage>`.
        let (lock, cvar) = &*self.pending_req;
        if let Ok(mut guard) = lock.lock() {
            *guard = None;
            self.stop_flag.store(true, Ordering::Release);
            cvar.notify_all();
        } else {
            self.stop_flag.store(true, Ordering::Release);
            cvar.notify_all();
        }
    }
}

/// Per-display frozen screenshot overlay state for multi-monitor capture.
pub struct MonitorOverlay {
    pub monitor_id: u32,
    /// Global top-left logical display bounds.
    pub monitor_bounds: Rect,
    pub image: Arc<RgbaImage>,
    pub smart_selector: SmartSelector,
    pub overlay_promoted: bool,
    pub hover_candidate: Option<Rect>,
    pub hover_candidate_label: Option<String>,
    /// Last resolved DOM / visual block ancestor chain `[innermost .. outer]` in image pixels.
    pub ax_chain: Vec<(Rect, String)>,
    /// Current ancestor index into `ax_chain` (`0` = innermost element; `ax_chain.len()` = full window).
    pub ax_depth: usize,
    /// Last cursor position (image px) submitted to the background probe worker.
    pub ax_last_probe: Option<Point>,
    /// Timestamp of the last submitted probe (throttles IPC frequency to eliminate jitter).
    pub ax_last_probe_at: Option<Instant>,
    /// Timestamp when `hover_candidate` last switched (hysteresis prevents rapid oscillation).
    pub hover_switched_at: Option<Instant>,
    /// Top-level window ID currently under cursor (prevents synchronous flicker inside same window).
    pub hover_window_id: Option<u64>,
    /// Actual live cursor coordinate in monitor image pixels during `Selecting`.
    pub live_cursor_img: Option<Point>,
}

/// Incremental lightweight update sent from the background live scroll-capture worker thread.
///
/// Only sends a compact downscaled thumbnail (`~280px` wide) when the preview panel is visible,
/// avoiding cloning the multi-megabyte full-resolution stitched image on every frame.
pub enum ScrollWorkerMessage {
    Stitched {
        preview_thumb: Option<RgbaImage>,
        full_width: u32,
        full_height: u32,
        frame_count: usize,
        grew_up: bool,
    },
    LowMatchWarning,
    AutoScrollStopped,
}

static NEXT_SPILL_BACKUP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Disk-backed temporary backup of the frozen full-screen capture image spilled while live
/// scrolling is active (freeing 25-100 MB of SDR+HDR RAM during scroll capture). Restored only if
/// the user cancels live scroll; automatically deleted on `Drop`.
pub struct SpilledDocumentBackup {
    sdr_path: PathBuf,
    hdr_path: Option<(PathBuf, u32, u32, f32)>,
    width: u32,
    height: u32,
}

impl SpilledDocumentBackup {
    /// Writes `image` (plus any attached 16-bit HDR payload) to temporary raw files in `temp_dir`.
    pub fn spill(image: &RgbaImage) -> Option<Self> {
        let width = image.width();
        let height = image.height();
        if width <= 1 || height <= 1 {
            return None;
        }
        let seq = NEXT_SPILL_BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let sdr_path = std::env::temp_dir().join(format!("seepui-scroll-base-{pid}-{seq}.rgba"));
        std::fs::write(&sdr_path, image.as_bytes()).ok()?;

        let hdr_path = if let Some(hdr) = image.hdr() {
            let hp = std::env::temp_dir().join(format!("seepui-scroll-hdr-{pid}-{seq}.bin"));
            let samples = hdr.as_u16_slice();
            let mut raw = Vec::with_capacity(samples.len() * 2);
            for &v in samples {
                raw.extend_from_slice(&v.to_le_bytes());
            }
            if std::fs::write(&hp, &raw).is_ok() {
                Some((hp, hdr.width(), hdr.height(), hdr.headroom()))
            } else {
                None
            }
        } else {
            None
        };

        Some(Self {
            sdr_path,
            hdr_path,
            width,
            height,
        })
    }

    /// Reads the spilled image back into memory (deleting the temp files on `Drop`).
    pub fn restore(self) -> Option<RgbaImage> {
        let pixels = std::fs::read(&self.sdr_path).ok()?;
        let mut img = RgbaImage::from_raw(self.width, self.height, pixels).ok()?;
        if let Some((ref hp, hw, hh, headroom)) = self.hdr_path
            && let Ok(raw) = std::fs::read(hp)
                && raw.len() % 2 == 0 {
                    let samples: Vec<u16> = raw
                        .as_chunks::<2>().0.iter()
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    if let Ok(hdr) = HdrImage::from_pq_rgba16(hw, hh, samples, headroom) {
                        img.set_hdr(Some(hdr));
                    }
                }
        Some(img)
    }
}

impl Drop for SpilledDocumentBackup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.sdr_path);
        if let Some((ref hp, _, _, _)) = self.hdr_path {
            let _ = std::fs::remove_file(hp);
        }
    }
}

/// Active auto-scroll direction during live scrolling capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoScrollDirection {
    #[default]
    Off,
    Down,
    Up,
}

impl AutoScrollDirection {
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }

    pub const fn to_atomic(self) -> i8 {
        match self {
            Self::Off => 0,
            Self::Down => 1,
            Self::Up => -1,
        }
    }

    pub const fn from_atomic(v: i8) -> Self {
        match v {
            1 => Self::Down,
            -1 => Self::Up,
            _ => Self::Off,
        }
    }

    /// Toggles `target`: turns off if already active in `target`, otherwise switches to `target`.
    pub const fn toggled(self, target: Self) -> Self {
        if matches!(target, Self::Off) {
            Self::Off
        } else if matches!(
            (self, target),
            (Self::Down, Self::Down) | (Self::Up, Self::Up)
        ) {
            Self::Off
        } else {
            target
        }
    }
}

/// Active live scrolling-capture session (`snapit`-style click-through border + real-time stitching).
pub struct LiveScrollSession {
    pub monitor_bounds: Rect,
    /// Capture region in monitor-local physical pixels.
    pub region_px: Rect,
    /// Capture region in global top-left logical screen coordinates.
    pub region_logical: Rect,
    pub frame_promoted: bool,
    pub preview_promoted: bool,
    pub show_preview: bool,
    pub auto_scroll_dir: AutoScrollDirection,
    pub last_direction_up: bool,
    pub frame_count: usize,
    pub stitched_width: u32,
    pub stitched_height: u32,
    /// Full-resolution stitcher shared with the background worker (locked only briefly on stitch/finish).
    pub stitcher: Arc<Mutex<ScrollStitcher>>,
    /// Compact downscaled thumbnail uploaded to GPU for the live preview side panel.
    pub preview_bitmap: Option<Bitmap>,
    pub warning_until: Option<Instant>,
    pub stop_flag: Arc<AtomicBool>,
    pub pause_flag: Arc<AtomicBool>,
    pub auto_scroll_flag: Arc<AtomicI8>,
    pub reset_flag: Arc<AtomicBool>,
    pub show_preview_flag: Arc<AtomicBool>,
    pub update_rx: Receiver<ScrollWorkerMessage>,
    /// Disk-spilled original full-screen screenshot restored only if live scroll is cancelled.
    pub spilled_base: Option<SpilledDocumentBackup>,
}

impl LiveScrollSession {
    /// Extracts a copy of the full-resolution stitched [`RgbaImage`] (e.g. for non-PNG Save dialog
    /// where the user might cancel).
    pub fn snapshot_full_image(&self) -> Option<RgbaImage> {
        self.stitcher.lock().ok().and_then(|mut s| s.to_image())
    }

    /// Streams the current stitched image directly to PNG bytes without allocating a full
    /// contiguous uncompressed RGBA buffer (keeps stitcher intact for Save dialog cancel).
    pub fn snapshot_encoded_png(&self) -> Option<((u32, u32), Vec<u8>)> {
        self.stitcher
            .lock()
            .ok()
            .and_then(|mut s| s.encode_png_streaming().ok().flatten())
    }

    /// Streams the final stitched image directly to PNG bytes on terminal Copy/Save and immediately
    /// releases all paged segments and temporary files (never allocates a full RGBA buffer).
    pub fn take_encoded_png(&self) -> Option<((u32, u32), Vec<u8>)> {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.auto_scroll_flag
            .store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
        self.stitcher
            .lock()
            .ok()
            .and_then(|mut s| s.take_png_streaming().ok().flatten())
    }

    /// Moves the full-resolution stitched [`RgbaImage`] out on terminal finish (Pin / Finish & Edit /
    /// non-PNG Save), incrementally draining and releasing the stitcher's buffer.
    pub fn take_full_image(&self) -> Option<RgbaImage> {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.auto_scroll_flag
            .store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
        self.stitcher.lock().ok().and_then(|mut s| s.take_image())
    }
}
impl Drop for LiveScrollSession {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.auto_scroll_flag
            .store(AutoScrollDirection::Off.to_atomic(), Ordering::Relaxed);
        self.preview_bitmap = None;
        // Release the (potentially huge) stitched canvas immediately even if the background
        // worker still holds an `Arc` to the stitcher for a few more milliseconds.
        if let Ok(mut stitcher) = self.stitcher.lock() {
            stitcher.clear_and_shrink();
        }
    }
}

/// Progress / completion messages from the background OCR model auto-downloader.
pub enum OcrDownloadWorkerMessage {
    Progress(OcrDownloadProgress),
    Done,
    Failed {
        target: OcrDownloadTarget,
        error: String,
    },
}

/// Live UI state of an active or recently finished OCR model download.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct OcrDownloadState {
    pub target: OcrDownloadTarget,
    pub in_progress: bool,
    pub label: String,
    pub file_index: usize,
    pub file_total: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
    pub auto_rerun_capture: bool,
}

impl OcrDownloadState {
    pub fn starting(target: OcrDownloadTarget, auto_rerun_capture: bool) -> Self {
        Self {
            target,
            in_progress: true,
            label: String::new(),
            file_index: 1,
            file_total: match target {
                OcrDownloadTarget::PureRustPpOcrV6Small => 4,
                OcrDownloadTarget::FrankenOcr => 2,
            },
            downloaded_bytes: 0,
            total_bytes: None,
            error: None,
            auto_rerun_capture,
        }
    }

    pub fn fraction(&self) -> f32 {
        let step_base = self.file_index.saturating_sub(1) as f32;
        let step_frac = self
            .total_bytes
            .filter(|&t| t > 0)
            .map(|t| (self.downloaded_bytes as f64 / t as f64).clamp(0.0, 1.0) as f32)
            .unwrap_or(0.0);
        ((step_base + step_frac) / self.file_total.max(1) as f32).clamp(0.0, 1.0)
    }
}

/// Asynchronous OCR worker result delivered back to the UI thread without freezing the overlay.
pub enum OcrWorkerMessage {
    Done {
        backend: OcrBackendKind,
        result: OcrResult,
    },
    Failed {
        error: String,
    },
}

/// Active screenshot capture / annotation / scrolling-stitch / OCR session rendered across monitors.
#[allow(dead_code)]
pub struct CaptureSession {
    /// All frozen display overlays captured simultaneously for multi-monitor selection.
    pub monitors: Vec<MonitorOverlay>,
    /// Currently hovered monitor (in `Selecting`) or locked selection monitor (in `Editing`).
    pub active_monitor_id: u32,
    pub monitor_id: u32,
    /// Logical bounds of the active monitor in global top-left screen coordinates.
    pub monitor_bounds: Rect,
    /// Whether the separate floating toolbar window has been promoted above the capture overlay.
    pub toolbar_promoted: bool,
    /// Deferred native floating toolbar drag state (armed on press, moves starting next frame).
    pub toolbar_drag: Option<ToolbarDragState>,
    /// Last applied logical size `(w, h)` of the floating toolbar window (including tooltip headroom).
    pub toolbar_last_size: (f32, f32),
    /// Logical height of the main toolbar pill for this session's icon size.
    pub toolbar_pill_h: f32,
    /// Whether the secondary tool/OCR options bar was rendered in the previous frame.
    pub toolbar_had_secondary: bool,
    /// Whether the secondary tool/OCR bar is currently stacked ABOVE the main bar.
    pub toolbar_secondary_above: bool,
    /// Top-left logical screen coordinates of the main toolbar pill (kept stationary on bar toggle/flip).
    pub toolbar_main_origin_tl: Option<(f32, f32)>,
    pub toolbar_extra_top: f32,
    /// Set once the user drags the toolbar by hand; it then stops following the selection for
    /// the rest of this capture.
    pub toolbar_user_moved: bool,
    /// Set while the toolbar window is hidden because the selection is being moved or resized,
    /// so it neither sits under the pointer nor swallows the release; shown again on release.
    pub toolbar_hidden_for_drag: bool,
    /// Last rendered bounds `(x, y, w, h)` in canvas-local logical coordinates when the toolbar is
    /// embedded directly inside the fullscreen capture overlay (Linux non-scroll editing).
    pub toolbar_embedded_rect: Option<(f32, f32, f32, f32)>,
    pub color_picker_open: bool,
    pub color_picker_hex: String,
    pub color_picker_hsv: (f32, f32, f32),
    /// Editable watermark label shared by the Watermark tool bar & live watermark annotations.
    pub watermark_text: String,
    /// Whether macOS overlay/toolbar windows are currently lowered to IME-safe levels (`18`/`19`).
    pub ime_window_level_active: bool,
    /// Non-blocking background hybrid probe (OS Accessibility DOM + cross-platform visual block detector).
    pub ax_probe: Option<AxProbeHandle>,
    pub stage: CaptureStage,
    pub document: EditorDocument,
    /// Base screenshot + baked Mosaic / Highlighter / Watermark underlay effects. `None` while
    /// no underlay annotation exists (rendering then reads `document.base_image()` directly,
    /// avoiding a second full-resolution RGBA copy).
    pub mosaic_baked_image: Option<RgbaImage>,
    /// Physical-to-logical scale captured when the session locked onto a monitor.
    pub locked_scale: Option<f32>,
    pub selection_rect: Option<Rect>,
    /// Brief feedback after pressing `C` in Selecting stage to copy a pixel's HEX color.
    pub copied_color_notice: Option<(String, Instant)>,
    /// Currently selected committed annotation for secondary editing (move/resize/restyle/delete).
    pub selected_annotation: Option<AnnotationId>,
    pub interaction: CanvasInteraction,
    pub text_draft: Option<TextDraft>,
    pub last_click: Option<(Instant, Point)>,
    /// True after scrolling capture stitches a tall image replacing the full-screen canvas.
    pub is_stitched_image: bool,
    /// Zoom multiplier (`1.0` = fit-to-canvas) when editing a stitched scroll screenshot.
    pub stitched_zoom: f32,
    /// Pan offset `(dx, dy)` in canvas logical pixels when zoomed into a stitched scroll screenshot.
    pub stitched_pan: (f32, f32),
    /// Queued keyboard zoom action from either overlay or toolbar (`Some(0.0)` resets to fit,
    /// `Some(factor)` zooms by `factor` around the canvas center).
    pub pending_stitched_zoom: Option<f32>,
    /// Active live scroll-capture session (replaces frozen overlay with click-through frame).
    pub live_scroll: Option<LiveScrollSession>,
    pub ocr_result: Option<OcrResult>,
    /// Selection rectangle (image pixels) that `ocr_result` was computed for.
    pub ocr_result_rect: Option<Rect>,
    /// Selection rectangle (image pixels) for the currently running OCR worker, if any.
    pub ocr_pending_rect: Option<Rect>,
    /// True when the in-flight OCR worker was started silently in the background.
    pub ocr_silent_pending: bool,
    pub ocr_selection: OcrSelection,
    pub ocr_mode: bool,
    /// True while a background OCR model inference worker is running.
    pub ocr_loading: bool,
    /// Whether the floating recognized-text preview & copy panel is shown during OCR mode.
    pub ocr_panel_visible: bool,
    /// Last OCR error message if recognition failed (displayed visibly instead of failing silently).
    pub ocr_error: Option<String>,
    /// Brief feedback after copying recognized OCR text (`label`, timestamp).
    pub ocr_copied_notice: Option<(String, Instant)>,
    /// Brief on-overlay notice when silent OCR is still recognizing or found no text on double-click.
    pub silent_ocr_notice: Option<(String, Instant)>,
    /// Current eraser cursor position in image pixels when hovering/dragging with `ToolKind::Eraser`.
    pub eraser_cursor_img: Option<Point>,
    /// Monotonically incremented ONLY when canvas pixels/annotations/text/OCR change (never while resizing selection).
    pub canvas_revision: u64,
    /// Timestamp of the first rendered frame after the overlay window became visible (drives smooth scrim fade-in).
    pub first_painted_at: Option<Instant>,
    /// When set (`(started_at, restore_settings)`), the overlay is smoothly fading its scrim out before closing.
    pub closing: Option<(Instant, bool)>,
}

impl CaptureSession {
    pub fn new(
        monitors: Vec<MonitorOverlay>,
        initial_monitor_id: u32,
        ax_probe: Option<AxProbeHandle>,
    ) -> Self {
        let initial_idx = monitors
            .iter()
            .position(|m| m.monitor_id == initial_monitor_id)
            .unwrap_or(0);
        let initial = &monitors[initial_idx];
        let monitor_id = initial.monitor_id;
        let monitor_bounds = initial.monitor_bounds;
        // Defer cloning the full-screen screenshot until `lock_to_monitor()` enters `Editing`
        // (during `Selecting`, rendering reads `&mon.image` directly — saving 2× full-screen RGBA).
        let placeholder_doc = RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT);
        Self {
            monitors,
            active_monitor_id: monitor_id,
            monitor_id,
            monitor_bounds,
            toolbar_promoted: false,
            toolbar_drag: None,
            toolbar_last_size: (704.0, 118.0),
            toolbar_pill_h: 46.0,
            toolbar_had_secondary: false,
            toolbar_secondary_above: false,
            toolbar_main_origin_tl: None,
            toolbar_extra_top: 0.0,
            toolbar_user_moved: false,
            toolbar_hidden_for_drag: false,
            toolbar_embedded_rect: None,
            color_picker_open: false,
            color_picker_hex: "#EF4444".to_owned(),
            color_picker_hsv: (0.0, 0.72, 0.94),
            watermark_text: "SeePUI".to_owned(),
            ime_window_level_active: false,
            ax_probe,
            stage: CaptureStage::Selecting,
            document: EditorDocument::new(placeholder_doc),
            mosaic_baked_image: None,
            locked_scale: None,
            selection_rect: None,
            copied_color_notice: None,
            selected_annotation: None,
            interaction: CanvasInteraction::Idle,
            text_draft: None,
            last_click: None,
            is_stitched_image: false,
            stitched_zoom: 1.0,
            stitched_pan: (0.0, 0.0),
            pending_stitched_zoom: None,
            live_scroll: None,
            ocr_result: None,
            ocr_result_rect: None,
            ocr_pending_rect: None,
            ocr_silent_pending: false,
            ocr_selection: OcrSelection::default(),
            ocr_mode: false,
            ocr_loading: false,
            ocr_panel_visible: true,
            ocr_error: None,
            ocr_copied_notice: None,
            silent_ocr_notice: None,
            eraser_cursor_img: None,
            canvas_revision: 1,
            first_painted_at: None,
            closing: None,
        }
    }

    pub const SCRIM_TARGET_ALPHA: f32 = 0.45;
    pub const SCRIM_FADE_IN_MS: f32 = 180.0;
    pub const SCRIM_FADE_OUT_MS: f32 = 160.0;

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// Latches the first visible frame timestamp so fade-in always starts from 0.0 on screen
    /// rather than burning elapsed time while the OS window is being created.
    pub fn mark_first_painted(&mut self) {
        if self.first_painted_at.is_none() {
            self.first_painted_at = Some(Instant::now());
        }
    }

    /// Returns `(alpha, still_animating)` for the capture background dimming scrim.
    /// Uses cubic ease-out for smooth 180ms fade-in and 160ms fade-out.
    pub fn scrim_alpha(&self) -> (f32, bool) {
        if let Some((started, _)) = self.closing {
            let t = (started.elapsed().as_secs_f32() * 1000.0 / Self::SCRIM_FADE_OUT_MS)
                .clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let alpha = Self::SCRIM_TARGET_ALPHA * (1.0 - eased);
            (alpha, t < 1.0)
        } else {
            let Some(started) = self.first_painted_at else {
                return (0.0, true);
            };
            let t = (started.elapsed().as_secs_f32() * 1000.0 / Self::SCRIM_FADE_IN_MS)
                .clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let alpha = Self::SCRIM_TARGET_ALPHA * eased;
            (alpha, t < 1.0)
        }
    }

    pub fn monitor(&self, monitor_id: u32) -> Option<&MonitorOverlay> {
        self.monitors.iter().find(|m| m.monitor_id == monitor_id)
    }

    pub fn monitor_mut(&mut self, monitor_id: u32) -> Option<&mut MonitorOverlay> {
        self.monitors
            .iter_mut()
            .find(|m| m.monitor_id == monitor_id)
    }

    pub fn monitor_index(&self, monitor_id: u32) -> Option<usize> {
        self.monitors
            .iter()
            .position(|m| m.monitor_id == monitor_id)
    }

    /// Locks the capture session onto `monitor_id` when entering `CaptureStage::Editing`.
    pub fn lock_to_monitor(&mut self, monitor_id: u32, selection: Rect) {
        if self.stage == CaptureStage::Editing {
            return;
        }
        if let Some(mon) = self.monitors.iter_mut().find(|m| m.monitor_id == monitor_id) {
            // Move the frozen screenshot into the editor document instead of cloning it: in
            // `Editing` the active display renders from the document, so the monitor overlay only
            // needs a 1×1 placeholder (saves one full-screen RGBA buffer per capture).
            let bounds = mon.monitor_bounds;
            let shared = std::mem::replace(
                &mut mon.image,
                Arc::new(RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT)),
            );
            let image = Arc::try_unwrap(shared).unwrap_or_else(|arc| (*arc).clone());
            if bounds.width > 1.0 && image.width() > 1 {
                self.locked_scale = Some((image.width() as f32 / bounds.width).clamp(1.0, 4.0));
            }
            self.active_monitor_id = monitor_id;
            self.monitor_id = monitor_id;
            self.monitor_bounds = bounds;
            self.mosaic_baked_image = None;
            self.document = EditorDocument::new(image);
            self.selection_rect = Some(selection);
            self.stage = CaptureStage::Editing;
            // Stop the hover probe thread immediately once selection is locked.
            self.ax_probe = None;
            self.toolbar_promoted = false;
            self.toolbar_had_secondary = false;
            self.toolbar_main_origin_tl = None;
            self.toolbar_secondary_above = false;
            self.toolbar_user_moved = false;
            self.toolbar_hidden_for_drag = false;
            self.toolbar_embedded_rect = None;
            self.ime_window_level_active = false;
            self.ocr_result = None;
            self.ocr_result_rect = None;
            self.ocr_pending_rect = None;
            self.ocr_silent_pending = false;
            self.ocr_error = None;
            self.silent_ocr_notice = None;
            self.eraser_cursor_img = None;
            self.bump_revision();
        }
        // Release unselected displays immediately so multi-monitor 4K/Retina buffers do not sit in RAM.
        if self.monitors.len() > 1 {
            self.monitors.retain(|m| m.monitor_id == monitor_id);
            seepui_platform::release_unused_memory();
        }
    }

    /// Image rendered for the active display while editing: the baked underlay layer when
    /// Mosaic / Highlighter / Watermark annotations exist, otherwise the untouched base image.
    pub fn display_image(&self) -> &RgbaImage {
        self.mosaic_baked_image
            .as_ref()
            .unwrap_or_else(|| self.document.base_image())
    }

    pub fn is_scroll_active(&self) -> bool {
        self.live_scroll.is_some()
    }

    /// Physical-to-logical pixel ratio of the active display (e.g. `2.0` on Retina, `1.0` on 1×).
    pub fn display_scale_factor(&self) -> f32 {
        if let Some(scale) = self.locked_scale {
            return scale;
        }
        if let Some(mon) = self.monitor(self.active_monitor_id)
            && mon.monitor_bounds.width > 1.0 && mon.image.width() > 1 {
                return (mon.image.width() as f32 / mon.monitor_bounds.width).clamp(1.0, 4.0);
            }
        if self.monitor_bounds.width > 1.0 {
            return (self.display_image().width() as f32 / self.monitor_bounds.width)
                .clamp(1.0, 4.0);
        }
        1.0
    }

    pub fn bump_revision(&mut self) {
        self.canvas_revision = self.canvas_revision.wrapping_add(1);
    }

    /// Re-bakes Mosaic, Highlighter, Watermark, and pixel-restore Eraser layers onto the base image
    /// and invalidates the canvas.
    pub fn refresh_mosaic_layer(&mut self) {
        if let Some(last_eraser) = self.document.last_eraser_index() {
            let split = last_eraser + 1;
            let mut baked = self
                .document
                .flatten_prefix_with(split, crate::text_raster::composite_single_text_or_watermark);
            // Also bake any underlay annotations (Mosaic/Highlighter/Watermark) added after the last eraser.
            let tail = &self.document.annotations()[split..];
            for ann in tail {
                match &ann.shape {
                    seepui_editor::AnnotationShape::Mosaic {
                        bounds,
                        block_size,
                        mode,
                    } => seepui_editor::apply_mosaic(&mut baked, *bounds, *block_size, *mode),
                    seepui_editor::AnnotationShape::MosaicBrush {
                        points,
                        block_size,
                        mode,
                    } => seepui_editor::apply_mosaic_brush(
                        &mut baked,
                        points,
                        ann.stroke_width,
                        *block_size,
                        *mode,
                    ),
                    seepui_editor::AnnotationShape::Highlighter { .. } => {
                        // Re-bake via full prefix when a highlighter appears after an eraser.
                        baked = self.document.flatten_prefix_with(
                            self.document.annotations().len(),
                            crate::text_raster::composite_single_text_or_watermark,
                        );
                        break;
                    }
                    seepui_editor::AnnotationShape::Watermark { .. } => {
                        crate::text_raster::composite_single_text_or_watermark(&mut baked, ann);
                    }
                    _ => {}
                }
            }
            self.mosaic_baked_image = Some(baked);
        } else if self.document.has_underlay_annotations() {
            let mut baked = self.document.flatten_mosaics_only();
            crate::text_raster::composite_watermarks_only(&mut baked, self.document.annotations());
            self.mosaic_baked_image = Some(baked);
        } else {
            self.mosaic_baked_image = None;
        }
        self.bump_revision();
    }

    /// Prepares `mosaic_baked_image` with every committed annotation baked in strict Z-order so a
    /// live Eraser drag can restore pixels from any underlying annotation in <0.1ms per segment.
    pub fn prepare_live_eraser_canvas(&mut self) {
        let len = self.document.annotations().len();
        let baked = self
            .document
            .flatten_prefix_with(len, crate::text_raster::composite_single_text_or_watermark);
        self.mosaic_baked_image = Some(baked);
    }

    /// Replaces the active canvas with a finished scrolling-capture stitched image for annotation/copy/pin.
    pub fn replace_with_stitched_image(&mut self, stitched: RgbaImage) {
        let full = Rect::new(0.0, 0.0, stitched.width() as f32, stitched.height() as f32);
        // Drop old full-screen monitor screenshots once replaced by the stitched long image.
        let tiny = Arc::new(RgbaImage::filled(1, 1, RgbaColor::TRANSPARENT));
        for mon in &mut self.monitors {
            mon.image = Arc::clone(&tiny);
        }
        self.mosaic_baked_image = None;
        self.document = EditorDocument::new(stitched);
        self.selection_rect = Some(full);
        self.selected_annotation = None;
        self.is_stitched_image = true;
        self.stitched_zoom = 1.0;
        self.stitched_pan = (0.0, 0.0);
        self.pending_stitched_zoom = None;
        self.live_scroll = None;
        self.ocr_result = None;
        self.ocr_result_rect = None;
        self.ocr_pending_rect = None;
        self.ocr_silent_pending = false;
        self.ocr_error = None;
        self.ocr_copied_notice = None;
        self.silent_ocr_notice = None;
        self.eraser_cursor_img = None;
        self.ocr_mode = false;
        self.text_draft = None;
        self.interaction = CanvasInteraction::Idle;
        self.toolbar_promoted = false;
        self.toolbar_had_secondary = false;
        self.toolbar_main_origin_tl = None;
        self.toolbar_user_moved = false;
        self.toolbar_hidden_for_drag = false;
        self.toolbar_embedded_rect = None;
        self.ime_window_level_active = false;
        self.bump_revision();
    }

    /// Converts the active selection rectangle (image pixels) into global top-left logical screen coordinates.
    pub fn selection_screen_rect(&self) -> Option<Rect> {
        let sel = self.selection_rect?;
        let base = self.document.base_image();
        let img_w = base.width().max(1) as f32;
        let img_h = base.height().max(1) as f32;
        let mon = self.monitor_bounds;
        let sx = mon.width / img_w;
        let sy = mon.height / img_h;
        Some(Rect::new(
            mon.x + sel.x * sx,
            mon.y + sel.y * sy,
            sel.width * sx,
            sel.height * sy,
        ))
    }

    /// Computes initial top-left global screen position `(main_x, main_y)` of the main toolbar pill
    /// (excluding transparent tooltip padding) and whether the secondary bar should open above.
    pub fn compute_toolbar_initial_layout(
        &self,
        pill_w: f32,
        pill_h: f32,
        secondary_h: f32,
    ) -> ((f32, f32), bool) {
        let mon = self.monitor_bounds;
        let sel = self.selection_screen_rect().unwrap_or(mon);

        let min_x = mon.x + 12.0;
        let max_x = (mon.x + mon.width - pill_w - 12.0).max(min_x);
        let x = (sel.x + sel.width - pill_w).clamp(min_x, max_x);

        let below_y = sel.y + sel.height + 10.0;
        let above_y = sel.y - pill_h - 10.0;
        let (y, placed_above_selection) = if below_y + pill_h <= mon.y + mon.height - 12.0 {
            (below_y, false)
        } else if above_y >= mon.y + 12.0 {
            (above_y, true)
        } else {
            (
                (mon.y + mon.height - pill_h - 16.0).max(mon.y + 12.0),
                false,
            )
        };

        let room_below = (mon.y + mon.height) - (y + pill_h);
        let room_above = y - mon.y;
        let needed = secondary_h + 16.0;
        let secondary_above = if placed_above_selection {
            // Keep the secondary bar stacked upward away from the selection's top handles.
            room_above >= needed || room_below < needed
        } else {
            room_below < needed && room_above >= needed
        };
        ((x.round(), y.round()), secondary_above)
    }

    /// Returns the active display rect for `monitor_id` during `Selecting` or `Editing`.
    pub fn active_display_rect_for(&self, monitor_id: u32) -> Option<Rect> {
        match (&self.stage, &self.interaction) {
            (
                CaptureStage::Selecting,
                CanvasInteraction::SelectingDrag {
                    start_img,
                    current_img,
                },
            ) if self.active_monitor_id == monitor_id => {
                let dragged = Rect::from_points(*start_img, *current_img);
                if dragged.width >= 6.0 || dragged.height >= 6.0 {
                    Some(dragged)
                } else {
                    self.monitor(monitor_id).and_then(|m| m.hover_candidate)
                }
            }
            (CaptureStage::Selecting, _) if self.active_monitor_id == monitor_id => {
                self.monitor(monitor_id).and_then(|m| m.hover_candidate)
            }
            (CaptureStage::Selecting, _) => None,
            (CaptureStage::Editing, _) if self.active_monitor_id == monitor_id => {
                self.selection_rect
            }
            (CaptureStage::Editing, _) => None,
        }
    }
}

/// Floating always-on-top `snapit`-style pinned screenshot window state (borderless pure image,
/// draggable anywhere, wheel zoom, Alt+wheel opacity, double-click / Esc close, right-click menu).
#[allow(dead_code)]
pub struct PinWindowState {
    pub id: u64,
    /// Physical pixel size of the pinned image. Pixels live only in the GPU-uploadable `bitmap`
    /// (no duplicate CPU-side `RgbaImage` is retained).
    pub image_size: (u32, u32),
    pub bitmap: Option<Bitmap>,
    /// Original 100% logical size `(w, h)` on screen.
    pub base_logical_size: (f32, f32),
    /// Initial global top-left screen position `(x, y)` (matches original selection when pinned from capture).
    pub initial_screen_pos: Option<(f32, f32)>,
    /// True for tall stitched screenshots whose height exceeds 75% of screen height (scroll to browse).
    pub is_scrollable: bool,
    pub zoom: f32,
    pub opacity: f32,
    pub promoted: bool,
    pub drag: Option<ToolbarDragState>,
    pub last_window_size: (f32, f32),
    /// Pending size from programmatic zoom/reset so we don't treat the pre-resize frame as a user border drag.
    pub expected_window_size: Option<((f32, f32), Instant)>,
    pub last_click: Option<Instant>,
    /// Tracks whether CPUI's native right-click context menu was open on the previous frame so
    /// dismissing the menu never triggers pin drag, double-click close, or `Esc` close.
    pub context_menu_open: bool,
    pub hud_notice: Option<(String, Instant)>,
}

impl PinWindowState {
    pub fn new(
        id: u64,
        image: RgbaImage,
        base_logical_size: (f32, f32),
        initial_screen_pos: Option<(f32, f32)>,
        is_scrollable: bool,
    ) -> Self {
        let image_size = (image.width(), image.height());
        let bitmap = Bitmap::from_rgba(image_size.0, image_size.1, image.into_arc_bytes());
        // Preserve fractional logical dimensions (e.g. 401px @ 1.5x = 267.333 logical px) so
        // physical window size matches `image_size` 1:1 without resampling blur on 125%/150% DPI.
        let w = base_logical_size.0.max(48.0);
        let h = base_logical_size.1.max(48.0);
        Self {
            id,
            image_size,
            bitmap,
            base_logical_size: (w, h),
            initial_screen_pos,
            is_scrollable,
            zoom: 1.0,
            opacity: 1.0,
            promoted: false,
            drag: None,
            last_window_size: (w, h),
            expected_window_size: None,
            last_click: None,
            context_menu_open: false,
            hud_notice: None,
        }
    }
}

/// The sample code image the Settings tab shows, rendered on the code image worker from the
/// current settings.
#[derive(Default)]
pub struct CodeImagePreview {
    /// The latest rendered preview, with its size in pixels.
    pub image: Option<(Bitmap, u32, u32)>,
    /// Why the latest render failed, if it did.
    pub error: Option<String>,
    /// The settings and the preview box size, in whole logical pixels, the latest requested
    /// render used.
    pub requested: Option<(CodeImageConfig, [u32; 2])>,
    /// Number of the latest requested render; results of older ones are dropped.
    pub generation: u64,
    /// When the settings first differed from `requested`. The preview re-renders once they
    /// have stopped changing for a moment, so dragging a color picker does not queue a render
    /// per frame.
    pub changed_at: Option<Instant>,
    /// Whether the render numbered `generation` has not come back yet.
    pub in_flight: bool,
}

impl CodeImagePreview {
    /// Drops the image and forgets what it was rendered from. The generation moves on, so a
    /// render still in flight is dropped when it comes back instead of refilling `image`.
    pub fn clear(&mut self) {
        self.image = None;
        self.error = None;
        self.requested = None;
        self.changed_at = None;
        self.in_flight = false;
        self.generation += 1;
    }
}

/// Global state shared across all CPUI windows.
pub struct AppState {
    pub config: AppConfig,
    pub settings_tab: SettingsTab,
    pub settings_form: SettingsFormState,
    pub active_capture: Option<CaptureSession>,
    pub pins: BTreeMap<u64, PinWindowState>,
    pub pending_code_image: Option<PendingCodeImage>,
    /// Active built-in fallback file/folder picker (when the OS has no native file dialog backend).
    pub file_picker: Option<FilePickerState>,
    pub next_pin_id: u64,
    pub history_dir: PathBuf,
    pub history: HistoryStore,
    pub history_thumbs: HashMap<u64, Bitmap>,
    pub code_image_preview: CodeImagePreview,
    pub ocr_download: Option<OcrDownloadState>,
    pub update_status: UpdateStatus,
    pub status_message: String,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        let settings_form = SettingsFormState::from_config(&config);
        let history_dir = HistoryStore::default_dir();
        let history = HistoryStore::load_from(&history_dir);
        Self {
            config,
            settings_tab: SettingsTab::Capture,
            settings_form,
            active_capture: None,
            pins: BTreeMap::new(),
            pending_code_image: None,
            file_picker: None,
            next_pin_id: 1,
            history_dir,
            history,
            history_thumbs: HashMap::new(),
            code_image_preview: CodeImagePreview::default(),
            ocr_download: None,
            update_status: UpdateStatus::Idle,
            status_message: String::new(),
        }
    }

    pub fn sync_settings_form_from_config(&mut self) {
        self.settings_form = SettingsFormState::from_config(&self.config);
    }
}
