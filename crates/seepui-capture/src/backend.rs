use seepui_core::{Rect, RgbaImage};
use thiserror::Error;

pub type Result<T> = std::result::Result<T, CaptureError>;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("screen capture permission denied: {0}")]
    PermissionDenied(String),
    #[error("capture target not found: {0}")]
    TargetNotFound(String),
    #[error("backend unavailable: {0}")]
    BackendUnavailable(String),
    #[error("stitch error: {0}")]
    Stitch(String),
    #[error("core error: {0}")]
    Core(#[from] seepui_core::CoreError),
}

/// Physical/logical monitor descriptor.
#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub bounds: Rect,
    pub scale_factor: f32,
    pub is_primary: bool,
}

/// Top-level window candidate used by [`crate::SmartSelector`].
#[derive(Debug, Clone)]
pub struct WindowTarget {
    pub id: u64,
    /// Owning OS process ID (used for Accessibility DOM/UI element hit-testing).
    pub owner_pid: i32,
    pub title: String,
    pub app_name: String,
    pub bounds: Rect,
    /// Smaller z_order means closer to the front.
    pub z_order: i32,
}

/// Resolved accessible UI / webpage DOM element candidate (in global top-left logical coordinates).
#[derive(Debug, Clone)]
pub struct ElementTarget {
    pub bounds: Rect,
    pub label: String,
}

/// Cross-platform screen capture interface.
pub trait ScreenCapturer: Send + Sync {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>>;
    fn list_windows(&self) -> Result<Vec<WindowTarget>>;
    fn capture_monitor(&self, monitor_id: u32) -> Result<RgbaImage>;
    /// Captures a monitor, optionally preserving 16-bit HDR luminance when `hdr == true` and
    /// the current OS/display supports HDR capture (gracefully falling back to SDR otherwise).
    fn capture_monitor_with_options(&self, monitor_id: u32, hdr: bool) -> Result<RgbaImage> {
        let _ = hdr;
        self.capture_monitor(monitor_id)
    }
    fn capture_region(&self, monitor_id: u32, region: Rect) -> Result<RgbaImage> {
        let full = self.capture_monitor(monitor_id)?;
        Ok(full.crop(region)?)
    }
}
