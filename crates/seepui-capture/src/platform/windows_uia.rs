//! Windows native UI Automation (`IUIAutomation`) hit-testing for exact webpage HTML DOM tags
//! (Chrome / Edge / Firefox / Electron) and native Win32 / WPF / UWP / WinUI controls.

use seepui_core::Rect;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, UIA_ButtonControlTypeId,
    UIA_CONTROLTYPE_ID, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_DataGridControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_GroupControlTypeId, UIA_HeaderControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuBarControlTypeId, UIA_MenuControlTypeId,
    UIA_MenuItemControlTypeId, UIA_PaneControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_TabControlTypeId, UIA_TabItemControlTypeId, UIA_TableControlTypeId, UIA_TextControlTypeId,
    UIA_ToolBarControlTypeId, UIA_TreeControlTypeId, UIA_TreeItemControlTypeId,
    UIA_WindowControlTypeId,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::backend::ElementTarget;

const MAX_ANCESTORS: usize = 16;
const MIN_ELEMENT_W: f32 = 80.0;
const MIN_ELEMENT_H: f32 = 44.0;
const MIN_ELEMENT_AREA: f32 = 6400.0;

/// RAII guard balancing `CoInitializeEx` with `CoUninitialize` once all COM interfaces created
/// after this guard have been dropped.
struct ComInitGuard {
    should_uninit: bool,
}

impl ComInitGuard {
    fn init_mta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // `S_OK` / `S_FALSE` increment the thread COM init refcount and MUST be paired with
        // `CoUninitialize`; `RPC_E_CHANGED_MODE` (error) does not increment the refcount.
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn dpi_scale_for_point(px: i32, py: i32) -> f64 {
    let hmon = unsafe { MonitorFromPoint(POINT { x: px, y: py }, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_invalid() {
        return 1.0;
    }
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
        && dpi_x >= 48
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    }
}

#[allow(non_upper_case_globals)]
fn friendly_control_type(ct: UIA_CONTROLTYPE_ID) -> String {
    match ct {
        UIA_ButtonControlTypeId => "Button",
        UIA_HyperlinkControlTypeId => "Link",
        UIA_ImageControlTypeId => "Image",
        UIA_TextControlTypeId => "Text",
        UIA_EditControlTypeId => "Input",
        UIA_CheckBoxControlTypeId => "Checkbox",
        UIA_RadioButtonControlTypeId => "Radio",
        UIA_ComboBoxControlTypeId => "Select",
        UIA_ListControlTypeId => "List",
        UIA_ListItemControlTypeId => "ListItem",
        UIA_TableControlTypeId | UIA_DataGridControlTypeId => "Table",
        UIA_DataItemControlTypeId => "Cell",
        UIA_HeaderControlTypeId => "Header",
        UIA_TabControlTypeId => "Tabs",
        UIA_TabItemControlTypeId => "Tab",
        UIA_ToolBarControlTypeId => "Toolbar",
        UIA_MenuBarControlTypeId | UIA_MenuControlTypeId => "Menu",
        UIA_MenuItemControlTypeId => "MenuItem",
        UIA_TreeControlTypeId => "Tree",
        UIA_TreeItemControlTypeId => "TreeItem",
        UIA_DocumentControlTypeId => "Web",
        UIA_GroupControlTypeId => "Group",
        UIA_PaneControlTypeId => "Panel",
        UIA_WindowControlTypeId => "Window",
        _ => "Element",
    }
    .to_owned()
}

fn element_bounds_logical(el: &IUIAutomationElement, scale: f64) -> Option<Rect> {
    let r = unsafe { el.CurrentBoundingRectangle() }.ok()?;
    let w = (r.right - r.left) as f64 / scale;
    let h = (r.bottom - r.top) as f64 / scale;
    if !w.is_finite()
        || !h.is_finite()
        || w < f64::from(MIN_ELEMENT_W)
        || h < f64::from(MIN_ELEMENT_H)
        || (w * h) < f64::from(MIN_ELEMENT_AREA)
    {
        return None;
    }
    Some(Rect::new(
        (r.left as f64 / scale) as f32,
        (r.top as f64 / scale) as f32,
        w as f32,
        h as f32,
    ))
}

fn rects_nearly_equal(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 14.0
        && (a.y - b.y).abs() <= 14.0
        && (a.width - b.width).abs() <= 16.0
        && (a.height - b.height).abs() <= 16.0
}

#[allow(non_upper_case_globals)]
fn is_noisy_inline_control(ct: UIA_CONTROLTYPE_ID) -> bool {
    matches!(
        ct,
        UIA_TextControlTypeId
            | UIA_HyperlinkControlTypeId
            | UIA_CheckBoxControlTypeId
            | UIA_RadioButtonControlTypeId
            | UIA_MenuItemControlTypeId
    )
}

fn clip_to_window(el: Rect, win: Rect) -> Option<Rect> {
    let left = el.x.max(win.x);
    let top = el.y.max(win.y);
    let right = el.right().min(win.right());
    let bottom = el.bottom().min(win.bottom());
    let w = right - left;
    let h = bottom - top;
    if w >= MIN_ELEMENT_W && h >= MIN_ELEMENT_H && w * h >= MIN_ELEMENT_AREA {
        Some(Rect::new(left, top, w, h))
    } else {
        None
    }
}

/// Queries Windows UI Automation under `(global_x, global_y)` (top-left logical coordinates)
/// and returns `[innermost .. outer]` semantic UI/webpage elements clipped to `window_bounds`.
pub fn hit_test_element_chain(
    owner_pid: i32,
    _app_name: &str,
    global_x: f64,
    global_y: f64,
    window_bounds: Rect,
) -> Vec<ElementTarget> {
    if !global_x.is_finite() || !global_y.is_finite() {
        return Vec::new();
    }

    // Declared first so every COM interface below drops strictly before `CoUninitialize`.
    let _com_guard = ComInitGuard::init_mta();

    let automation: IUIAutomation =
        match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
            Ok(a) => a,
            Err(_) => return Vec::new(),
        };

    // Estimate DPI scale at probe location to map logical -> physical for ElementFromPoint.
    let approx_scale = dpi_scale_for_point(global_x.round() as i32, global_y.round() as i32);
    let px = (global_x * approx_scale).round() as i32;
    let py = (global_y * approx_scale).round() as i32;
    let scale = dpi_scale_for_point(px, py);

    let start_el = match unsafe { automation.ElementFromPoint(POINT { x: px, y: py }) } {
        Ok(el) => el,
        Err(_) => return Vec::new(),
    };

    let walker = match unsafe { automation.ControlViewWalker() } {
        Ok(w) => w,
        Err(_) => return Vec::new(),
    };

    let mut chain: Vec<ElementTarget> = Vec::new();
    let mut current = Some(start_el);

    for _ in 0..MAX_ANCESTORS {
        let Some(el) = current.take() else {
            break;
        };

        // Stop if we climbed into a completely different process (e.g. desktop root).
        if owner_pid > 0 {
            if let Ok(pid) = unsafe { el.CurrentProcessId() } {
                if pid != 0 && pid != owner_pid {
                    break;
                }
            }
        }

        if let Some(raw_bounds) = element_bounds_logical(&el, scale) {
            if let Some(clipped) = clip_to_window(raw_bounds, window_bounds) {
                let nearly_full_window = rects_nearly_equal(clipped, window_bounds);
                let ct = unsafe { el.CurrentControlType() }.ok();
                let noisy_inline = ct.is_some_and(is_noisy_inline_control);
                let duplicate = chain.last().is_some_and(|prev| {
                    rects_nearly_equal(prev.bounds, clipped)
                        || (clipped.area() < prev.bounds.area() * 1.30
                            && prev.bounds.area() < clipped.area() * 1.30)
                });
                if !nearly_full_window && !noisy_inline && !duplicate {
                    let role = ct
                        .map(friendly_control_type)
                        .unwrap_or_else(|| "Element".into());
                    chain.push(ElementTarget {
                        bounds: clipped,
                        label: role,
                    });
                }
            }
        }

        current = unsafe { walker.GetParentElement(&el) }.ok();
    }

    chain
}
