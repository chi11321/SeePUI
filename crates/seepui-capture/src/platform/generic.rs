#[cfg(not(feature = "xcap-backend"))]
use seepui_core::RgbaColor;
use seepui_core::{Rect, RgbaImage};

#[cfg(feature = "xcap-backend")]
use crate::backend::CaptureError;
use crate::backend::{MonitorInfo, Result, ScreenCapturer, WindowTarget};

#[cfg(all(feature = "xcap-backend", target_os = "macos"))]
#[inline]
fn with_autoreleasepool<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| f())
}

#[cfg(all(feature = "xcap-backend", not(target_os = "macos")))]
#[inline]
fn with_autoreleasepool<R>(f: impl FnOnce() -> R) -> R {
    f()
}

/// Cross-platform capture backend (Windows / Linux) backed by `xcap` when enabled.
#[derive(Debug, Default)]
pub struct GenericCapturer;

impl ScreenCapturer for GenericCapturer {
    fn list_monitors(&self) -> Result<Vec<MonitorInfo>> {
        #[cfg(feature = "xcap-backend")]
        {
            xcap_list_monitors()
        }
        #[cfg(not(feature = "xcap-backend"))]
        Ok(vec![MonitorInfo {
            id: 0,
            name: "Primary Monitor (Stub)".into(),
            bounds: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale_factor: 1.0,
            is_primary: true,
        }])
    }

    fn list_windows(&self) -> Result<Vec<WindowTarget>> {
        #[cfg(feature = "xcap-backend")]
        {
            xcap_list_windows()
        }
        #[cfg(not(feature = "xcap-backend"))]
        Ok(Vec::new())
    }

    fn capture_monitor(&self, monitor_id: u32) -> Result<RgbaImage> {
        #[cfg(feature = "xcap-backend")]
        {
            xcap_capture_monitor(monitor_id)
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            let _ = monitor_id;
            Ok(RgbaImage::filled(1280, 720, RgbaColor::rgb(32, 36, 46)))
        }
    }

    fn capture_monitor_with_options(&self, monitor_id: u32, hdr: bool) -> Result<RgbaImage> {
        #[cfg(target_os = "windows")]
        if hdr
            && let Ok(Some(img)) = crate::platform::windows_hdr::try_capture_monitor_hdr(monitor_id)
        {
            return Ok(img);
        }
        let _ = hdr;
        self.capture_monitor(monitor_id)
    }

    fn capture_region(&self, monitor_id: u32, region: Rect) -> Result<RgbaImage> {
        #[cfg(feature = "xcap-backend")]
        {
            xcap_capture_region(monitor_id, region)
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            let full = self.capture_monitor(monitor_id)?;
            Ok(full.crop(region)?)
        }
    }
}

/// Reusable, zero-enumeration fast region capturer for high-FPS live scroll capture.
///
/// Caches the native `xcap::Monitor` handle and precomputed logical/sub-crop geometry so each
/// live scroll tick captures ONLY the selected sub-rectangle instead of the entire 4K/Retina display.
pub struct FastRegionCapturer {
    #[cfg(all(feature = "xcap-backend", target_os = "macos"))]
    macos_cg_rect: Option<objc2_core_foundation::CGRect>,
    #[cfg(all(feature = "xcap-backend", target_os = "windows"))]
    windows_abs_rect: Option<(i32, i32, i32, i32)>,
    #[cfg(feature = "xcap-backend")]
    monitor: Option<xcap::Monitor>,
    #[cfg(feature = "xcap-backend")]
    req_x: u32,
    #[cfg(feature = "xcap-backend")]
    req_y: u32,
    #[cfg(feature = "xcap-backend")]
    req_w: u32,
    #[cfg(feature = "xcap-backend")]
    req_h: u32,
    #[cfg(feature = "xcap-backend")]
    sub_crop: Option<Rect>,
    #[cfg(not(feature = "xcap-backend"))]
    monitor_id: u32,
    #[cfg(not(feature = "xcap-backend"))]
    region_px: Rect,
}

impl FastRegionCapturer {
    /// Creates a fast region capturer locked to `monitor_id` and `region_px` (physical monitor pixels).
    pub fn new(monitor_id: u32, region_px: Rect) -> Result<Self> {
        #[cfg(feature = "xcap-backend")]
        {
            with_autoreleasepool(|| {
                let monitors = xcap::Monitor::all()
                    .map_err(|e| CaptureError::BackendUnavailable(e.to_string()))?;
                let monitor = monitors
                    .into_iter()
                    .find(|m| m.id().ok() == Some(monitor_id))
                    .ok_or_else(|| CaptureError::TargetNotFound(format!("monitor {monitor_id}")))?;
                let (req_x, req_y, req_w, req_h, sub_crop) =
                    compute_xcap_region_request(&monitor, region_px);
                #[cfg(target_os = "macos")]
                let macos_cg_rect = crate::platform::macos::macos_monitor_subrect_cg(
                    monitor_id, req_x, req_y, req_w, req_h,
                );
                #[cfg(target_os = "windows")]
                let windows_abs_rect = monitor
                    .x()
                    .ok()
                    .zip(monitor.y().ok())
                    .and_then(|(mx, my)| {
                        let ax = mx.checked_add(i32::try_from(req_x).ok()?)?;
                        let ay = my.checked_add(i32::try_from(req_y).ok()?)?;
                        let aw = i32::try_from(req_w).ok()?;
                        let ah = i32::try_from(req_h).ok()?;
                        (aw > 0 && ah > 0).then_some((ax, ay, aw, ah))
                    });
                Ok(Self {
                    #[cfg(target_os = "macos")]
                    macos_cg_rect,
                    #[cfg(target_os = "windows")]
                    windows_abs_rect,
                    monitor: Some(monitor),
                    req_x,
                    req_y,
                    req_w,
                    req_h,
                    sub_crop,
                })
            })
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            Ok(Self {
                monitor_id,
                region_px,
            })
        }
    }

    /// Captures ONLY the target sub-rectangle at exact physical dimensions matching `region_px`.
    pub fn capture(&self) -> Result<RgbaImage> {
        #[cfg(feature = "xcap-backend")]
        {
            #[cfg(target_os = "macos")]
            if let Some(cg_rect) = self.macos_cg_rect
                && let Ok(img) =
                    crate::platform::macos::macos_fast_capture_cg_rect(cg_rect, self.sub_crop)
                {
                    return Ok(img);
                }
            #[cfg(target_os = "windows")]
            if let Some((ax, ay, aw, ah)) = self.windows_abs_rect {
                if let Ok(img) =
                    crate::platform::windows_gdi::windows_fast_capture_region(ax, ay, aw, ah)
                {
                    return Ok(img);
                }
            }
            with_autoreleasepool(|| {
                let monitor = self
                    .monitor
                    .as_ref()
                    .ok_or_else(|| CaptureError::BackendUnavailable("monitor handle missing".into()))?;
                let img = monitor
                    .capture_region(self.req_x, self.req_y, self.req_w, self.req_h)
                    .map_err(|e| CaptureError::PermissionDenied(e.to_string()))?;
                let raw = RgbaImage::from_raw(img.width(), img.height(), img.into_raw())?;
                if let Some(sub) = self.sub_crop {
                    let clamped = Rect::new(
                        sub.x.clamp(0.0, (raw.width().saturating_sub(1)) as f32),
                        sub.y.clamp(0.0, (raw.height().saturating_sub(1)) as f32),
                        sub.width.min(raw.width() as f32),
                        sub.height.min(raw.height() as f32),
                    );
                    if clamped.width >= 1.0
                        && clamped.height >= 1.0
                        && (clamped.x > 0.0
                            || clamped.y > 0.0
                            || (clamped.width as u32) != raw.width()
                            || (clamped.height as u32) != raw.height())
                    {
                        return Ok(raw.crop(clamped)?);
                    }
                }
                Ok(raw)
            })
        }
        #[cfg(not(feature = "xcap-backend"))]
        {
            let full = GenericCapturer.capture_monitor(self.monitor_id)?;
            Ok(full.crop(self.region_px)?)
        }
    }
}

#[cfg(feature = "xcap-backend")]
fn compute_xcap_region_request(
    monitor: &xcap::Monitor,
    region_px: Rect,
) -> (u32, u32, u32, u32, Option<Rect>) {
    let mon_w = monitor.width().unwrap_or(1).max(1);
    let mon_h = monitor.height().unwrap_or(1).max(1);
    // On macOS, `xcap::Monitor::{width, height, capture_region}` operate in logical points and
    // return a Retina physical image (`w * scale x h * scale`). On Windows/Linux, `xcap` uses
    // physical pixels directly.
    let coord_scale = if cfg!(target_os = "macos") {
        monitor.scale_factor().unwrap_or(1.0).max(1.0)
    } else {
        1.0
    };

    let target_x = region_px.x.max(0.0).floor();
    let target_y = region_px.y.max(0.0).floor();
    let target_w = region_px.width.max(1.0).round();
    let target_h = region_px.height.max(1.0).round();

    let lx = ((target_x / coord_scale).floor() as u32).min(mon_w.saturating_sub(1));
    let ly = ((target_y / coord_scale).floor() as u32).min(mon_h.saturating_sub(1));
    let lr = (((target_x + target_w) / coord_scale).ceil() as u32).clamp(lx + 1, mon_w);
    let lb = (((target_y + target_h) / coord_scale).ceil() as u32).clamp(ly + 1, mon_h);
    let lw = (lr - lx).max(1);
    let lh = (lb - ly).max(1);

    let sub_x = (target_x - (lx as f32) * coord_scale).max(0.0).round();
    let sub_y = (target_y - (ly as f32) * coord_scale).max(0.0).round();
    let sub_crop = Some(Rect::new(sub_x, sub_y, target_w, target_h));
    (lx, ly, lw, lh, sub_crop)
}

#[cfg(feature = "xcap-backend")]
pub(crate) fn xcap_list_monitors() -> Result<Vec<MonitorInfo>> {
    let monitors =
        xcap::Monitor::all().map_err(|e| CaptureError::BackendUnavailable(e.to_string()))?;
    let mut out = Vec::with_capacity(monitors.len());
    for m in monitors {
        let scale = m.scale_factor().unwrap_or(1.0).max(1.0);
        // On Windows, `xcap` reports `DEVMODEW` physical pixel coordinates/dimensions. Normalize
        // to logical coordinates so CPUI window sizing and overlay positioning match macOS/Linux.
        let div = if cfg!(target_os = "windows") {
            scale
        } else {
            1.0
        };
        out.push(MonitorInfo {
            id: m.id().unwrap_or(0),
            name: m.name().unwrap_or_default(),
            bounds: Rect::new(
                m.x().unwrap_or(0) as f32 / div,
                m.y().unwrap_or(0) as f32 / div,
                m.width().unwrap_or(0) as f32 / div,
                m.height().unwrap_or(0) as f32 / div,
            ),
            scale_factor: scale,
            is_primary: m.is_primary().unwrap_or(false),
        });
    }
    Ok(out)
}

#[cfg(feature = "xcap-backend")]
fn is_system_chrome_window(app_name: &str, title: &str, y: i32, height: u32) -> bool {
    const IGNORED_APPS: &[&str] = &[
        // macOS system chrome
        "Window Server",
        "Dock",
        "DockHelper",
        "Control Center",
        "SystemUIServer",
        "Notification Center",
        "Wallpaper",
        "WindowManager",
        "Spotlight",
        "loginwindow",
        "ScreenCapture",
        "AutoFill",
        "OSDUIHelper",
        "TextInputMenuAgent",
        "TextInputSwitcher",
        "CoreServicesUIAgent",
        // Windows system chrome
        "Program Manager",
        "Windows Input Experience",
        "TextInputHost",
        "ShellExperienceHost",
        "StartMenuExperienceHost",
        "SearchHost",
        // Linux desktop panels / shells
        "gnome-shell",
        "plasmashell",
        "xfce4-panel",
        "polybar",
        "waybar",
    ];
    if IGNORED_APPS
        .iter()
        .any(|ignored| app_name.eq_ignore_ascii_case(ignored))
    {
        return true;
    }
    if title.eq_ignore_ascii_case("Program Manager")
        || title.eq_ignore_ascii_case("Windows Input Experience")
    {
        return true;
    }
    // macOS Finder desktop backdrop window has an empty title and spans the screen.
    if app_name.eq_ignore_ascii_case("Finder") && title.is_empty() {
        return true;
    }
    // Thin top menu-bar strips or status-bar item windows.
    if y <= 2 && height <= 44 {
        return true;
    }
    false
}

#[cfg(feature = "xcap-backend")]
pub(crate) fn xcap_list_windows() -> Result<Vec<WindowTarget>> {
    let current_pid = std::process::id();
    let windows =
        xcap::Window::all().map_err(|e| CaptureError::BackendUnavailable(e.to_string()))?;
    let mut out = Vec::with_capacity(windows.len());
    for (idx, w) in windows.into_iter().enumerate() {
        let pid = w.pid().unwrap_or(0);
        if pid == current_pid {
            continue;
        }
        if w.is_minimized().unwrap_or(false) {
            continue;
        }
        let width = w.width().unwrap_or(0);
        let height = w.height().unwrap_or(0);
        if width < 24 || height < 24 {
            continue;
        }
        let x = w.x().unwrap_or(0);
        let y = w.y().unwrap_or(0);
        let app_name = w.app_name().unwrap_or_default();
        let title = w.title().unwrap_or_default();
        if app_name.eq_ignore_ascii_case("seepui")
            || app_name.eq_ignore_ascii_case("seepui-app")
            || title.starts_with("SeePUI ")
            || is_system_chrome_window(&app_name, &title, y, height)
        {
            continue;
        }
        // On Windows, `xcap::Window` bounds are physical pixels; normalize via its containing
        // monitor's DPI scale factor so bounds align 1:1 with `MonitorInfo.bounds`.
        let div = if cfg!(target_os = "windows") {
            w.current_monitor()
                .ok()
                .and_then(|m| m.scale_factor().ok())
                .unwrap_or(1.0)
                .max(1.0)
        } else {
            1.0
        };
        out.push(WindowTarget {
            id: u64::from(w.id().unwrap_or(0)),
            owner_pid: pid as i32,
            title,
            app_name,
            bounds: Rect::new(
                x as f32 / div,
                y as f32 / div,
                width as f32 / div,
                height as f32 / div,
            ),
            z_order: idx as i32,
        });
    }
    Ok(out)
}

#[cfg(feature = "xcap-backend")]
pub(crate) fn xcap_capture_monitor(monitor_id: u32) -> Result<RgbaImage> {
    with_autoreleasepool(|| {
        let monitors =
            xcap::Monitor::all().map_err(|e| CaptureError::BackendUnavailable(e.to_string()))?;
        let target = monitors
            .into_iter()
            .find(|m| m.id().ok() == Some(monitor_id))
            .ok_or_else(|| CaptureError::TargetNotFound(format!("monitor {monitor_id}")))?;
        let img = target
            .capture_image()
            .map_err(|e| CaptureError::PermissionDenied(e.to_string()))?;
        Ok(RgbaImage::from_raw(
            img.width(),
            img.height(),
            img.into_raw(),
        )?)
    })
}

#[cfg(feature = "xcap-backend")]
pub(crate) fn xcap_capture_region(monitor_id: u32, region_px: Rect) -> Result<RgbaImage> {
    FastRegionCapturer::new(monitor_id, region_px)?.capture()
}
