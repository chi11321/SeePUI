//! macOS Accessibility (`AXUIElement`) hit-testing for element-level & webpage HTML DOM tag
//! smart selection (Safari, Chrome, Chromium, Arc, Brave, Edge, Firefox, Electron, and native apps).
//!
//! All queries are executed with a strict 60ms IPC timeout (`AXUIElementSetMessagingTimeout`)
//! and designed to run on a background worker thread so the capture overlay stays 100% fluid.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CGPoint, CGSize};
use seepui_core::{Point, Rect};

use crate::backend::ElementTarget;

const K_AX_ERROR_SUCCESS: i32 = 0;
const K_AX_VALUE_TYPE_CG_POINT: u32 = 1;
const K_AX_VALUE_TYPE_CG_SIZE: u32 = 2;
/// Minimum logical element dimensions kept by smart selection so tiny icons, badges, checkboxes,
/// and inline text spans never cause jittery micro-snapping inside nested containers.
const MIN_SMART_W: f32 = 80.0;
const MIN_SMART_H: f32 = 44.0;
const MIN_SMART_AREA: f32 = 6400.0;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: *const c_void;
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, timeout_in_seconds: f32) -> i32;
    fn AXUIElementSetAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *const c_void,
    ) -> i32;
    fn AXUIElementCopyElementAtPosition(
        application: *const c_void,
        x: f32,
        y: f32,
        element: *mut *const c_void,
    ) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXValueGetValue(value: *const c_void, value_type: u32, value_ptr: *mut c_void) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, idx: isize) -> *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const CFDictionary;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

/// RAII wrapper around an owned `+1` retained CoreFoundation / AXUIElement pointer.
struct OwnedCf(*const c_void);

impl OwnedCf {
    fn new(ptr: *const c_void) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }

    fn retain(ptr: *const c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            unsafe { Some(Self(CFRetain(ptr))) }
        }
    }

    fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for OwnedCf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Returns whether the current process holds macOS Accessibility permission required for
/// webpage DOM tag and fine-grained UI element smart selection.
pub fn has_accessibility_permission() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Prompts macOS System Settings -> Privacy & Security -> Accessibility so the user can
/// enable webpage DOM tag & UI element smart selection in one click.
pub fn request_accessibility_permission() -> bool {
    unsafe {
        if AXIsProcessTrusted() {
            return true;
        }
        let key = kAXTrustedCheckOptionPrompt;
        let val_ref = CFBoolean::new(true);
        let val: *const c_void = (&*val_ref as *const CFBoolean).cast();
        let keys = [key];
        let values = [val];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        if dict.is_null() {
            return AXIsProcessTrusted();
        }
        let trusted = AXIsProcessTrustedWithOptions(dict.cast());
        CFRelease(dict.cast());
        trusted
    }
}

/// Enables Chromium/Electron/Firefox manual DOM accessibility tree once per process ID so webpage
/// HTML tags (`<a>`, `<button>`, `<img>`, `<div>`, `<article>`, etc.) are exposed to hit-testing.
///
/// Returns `true` when accessibility was newly activated for a browser/Electron process (so the
/// caller can give Blink/Gecko a brief moment to build its accessibility tree on the very first hit).
fn ensure_dom_accessibility_enabled(app_ax: *const c_void, pid: i32, app_name: &str) -> bool {
    static ENABLED_PIDS: OnceLock<Mutex<HashSet<i32>>> = OnceLock::new();
    let set = ENABLED_PIDS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(guard) = set.lock() {
        if guard.contains(&pid) {
            return false;
        }
    }

    let lower = app_name.to_ascii_lowercase();
    let needs_manual_dom = lower.contains("chrome")
        || lower.contains("chromium")
        || lower.contains("edge")
        || lower.contains("brave")
        || lower.contains("arc")
        || lower.contains("opera")
        || lower.contains("vivaldi")
        || lower.contains("dia")
        || lower.contains("firefox")
        || lower.contains("electron")
        || lower.contains("code")
        || lower.contains("cursor")
        || lower.contains("slack")
        || lower.contains("discord")
        || lower.contains("notion")
        || lower.contains("obsidian")
        || lower.contains("lark")
        || lower.contains("feishu");

    if needs_manual_dom {
        let cf_true = CFBoolean::new(true);
        let val_ptr: *const c_void = (&*cf_true as *const CFBoolean).cast();
        for attr_name in ["AXEnhancedUserInterface", "AXManualAccessibility"] {
            let attr = CFString::from_str(attr_name);
            let attr_ptr: *const c_void = (&*attr as *const CFString).cast();
            unsafe {
                let _ = AXUIElementSetAttributeValue(app_ax, attr_ptr, val_ptr);
            }
        }
    }

    if let Ok(mut guard) = set.lock() {
        guard.insert(pid);
    }
    needs_manual_dom
}

fn copy_attr(elem: *const c_void, name: &str) -> Option<OwnedCf> {
    let attr = CFString::from_str(name);
    let attr_ptr: *const c_void = (&*attr as *const CFString).cast();
    let mut out: *const c_void = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(elem, attr_ptr, &mut out) };
    if err == K_AX_ERROR_SUCCESS {
        OwnedCf::new(out)
    } else {
        None
    }
}

fn copy_string_attr(elem: *const c_void, name: &str) -> Option<String> {
    let val = copy_attr(elem, name)?;
    unsafe {
        if CFGetTypeID(val.as_ptr()) != CFStringGetTypeID() {
            return None;
        }
        let s = &*(val.as_ptr().cast::<CFString>());
        let text = s.to_string();
        (!text.is_empty()).then_some(text)
    }
}

fn copy_element_rect(elem: *const c_void) -> Option<Rect> {
    let pos_val = copy_attr(elem, "AXPosition")?;
    let size_val = copy_attr(elem, "AXSize")?;
    let mut pt = CGPoint::ZERO;
    let mut sz = CGSize::ZERO;
    let ok_pt = unsafe {
        AXValueGetValue(
            pos_val.as_ptr(),
            K_AX_VALUE_TYPE_CG_POINT,
            (&mut pt as *mut CGPoint).cast(),
        )
    };
    let ok_sz = unsafe {
        AXValueGetValue(
            size_val.as_ptr(),
            K_AX_VALUE_TYPE_CG_SIZE,
            (&mut sz as *mut CGSize).cast(),
        )
    };
    if !ok_pt
        || !ok_sz
        || !pt.x.is_finite()
        || !pt.y.is_finite()
        || sz.width <= 0.0
        || sz.height <= 0.0
    {
        return None;
    }
    Some(Rect::new(
        pt.x as f32,
        pt.y as f32,
        sz.width as f32,
        sz.height as f32,
    ))
}

/// If `AXUIElementCopyElementAtPosition` stops at a high-level container (`AXWebArea`,
/// `AXScrollArea`, `AXSplitGroup`, or `AXGroup`), walks down `AXChildren` (strictly bounded)
/// to reach the deepest HTML tag / UI control containing `(gx, gy)`.
fn drill_down_container(start: OwnedCf, gx: f32, gy: f32) -> OwnedCf {
    let pt = Point::new(gx, gy);
    let mut current = start;

    for _ in 0..7 {
        let role = copy_string_attr(current.as_ptr(), "AXRole").unwrap_or_default();
        let should_descend = matches!(
            role.as_str(),
            "AXWebArea" | "AXScrollArea" | "AXSplitGroup" | "AXGroup" | "AXLayoutArea" | "AXList"
        );
        if !should_descend {
            break;
        }
        let Some(children_cf) = copy_attr(current.as_ptr(), "AXChildren") else {
            break;
        };
        let is_array = unsafe { CFGetTypeID(children_cf.as_ptr()) == CFArrayGetTypeID() };
        if !is_array {
            break;
        }
        let count = unsafe { CFArrayGetCount(children_cf.as_ptr()) };
        if count <= 0 {
            break;
        }
        let limit = count.min(64);
        let cur_area = copy_element_rect(current.as_ptr())
            .map(|r| r.area())
            .unwrap_or(f32::INFINITY);

        let mut best_child: Option<(OwnedCf, f32)> = None;
        for i in 0..limit {
            let ptr = unsafe { CFArrayGetValueAtIndex(children_cf.as_ptr(), i) };
            if ptr.is_null() {
                continue;
            }
            if let Some(r) = copy_element_rect(ptr) {
                if r.width >= MIN_SMART_W && r.height >= MIN_SMART_H && r.area() >= MIN_SMART_AREA && r.contains(pt) {
                    let area = r.area();
                    let is_better = best_child.as_ref().is_none_or(|(_, best_a)| area < *best_a);
                    if is_better && area <= cur_area * 1.02 {
                        if let Some(retained) = OwnedCf::retain(ptr) {
                            best_child = Some((retained, area));
                        }
                    }
                }
            }
        }

        if let Some((next, _)) = best_child {
            current = next;
        } else {
            break;
        }
    }

    current
}

fn format_element_label(elem: *const c_void, is_web_context: bool) -> String {
    let role = copy_string_attr(elem, "AXRole").unwrap_or_default();
    let subrole = copy_string_attr(elem, "AXSubrole").unwrap_or_default();

    let tag: &str = match (role.as_str(), subrole.as_str()) {
        ("AXImage", _) => "<img>",
        ("AXLink", _) => "<a>",
        ("AXButton", _) => "<button>",
        ("AXHeading", _) => "<heading>",
        ("AXTextField", "AXSearchField") => "<search>",
        ("AXTextField", _) | ("AXComboBox", _) => "<input>",
        ("AXTextArea", _) => "<textarea>",
        ("AXCheckBox", _) => "<checkbox>",
        ("AXRadioButton", _) => {
            if is_web_context {
                "<radio>"
            } else {
                "Tab"
            }
        }
        ("AXPopUpButton", _) | ("AXMenuButton", _) => "<select>",
        ("AXStaticText", _) => {
            if is_web_context {
                "<text>"
            } else {
                "Text"
            }
        }
        ("AXTable", _) => "<table>",
        ("AXRow", _) => "<tr>",
        ("AXCell", _) => "<td>",
        ("AXList", _) => "<ul>",
        ("AXWebArea", _) => "<page>",
        ("AXGroup", "AXLandmarkNavigation") => "<nav>",
        ("AXGroup", "AXLandmarkMain") => "<main>",
        ("AXGroup", "AXLandmarkBanner") => "<header>",
        ("AXGroup", "AXLandmarkContentInfo") => "<footer>",
        ("AXGroup", "AXLandmarkComplementary") => "<aside>",
        ("AXGroup", "AXLandmarkSearch") => "<search>",
        ("AXGroup", "AXDocumentArticle") => "<article>",
        ("AXGroup", "AXDocumentRegion") | ("AXGroup", "AXRegion") => "<section>",
        ("AXGroup", "AXCodeStyleGroup") => "<code>",
        ("AXGroup", "AXTabPanel") => "<tabpanel>",
        ("AXGroup", _) => {
            if is_web_context {
                "<div>"
            } else {
                "Group"
            }
        }
        ("AXToolbar", _) => "Toolbar",
        ("AXTabGroup", _) => "Tabs",
        ("AXScrollArea", _) => "ScrollArea",
        ("AXSplitGroup", _) => "Pane",
        ("AXSheet", _) | ("AXPopover", _) => "Popover",
        ("AXWindow", _) => "Window",
        (r, _) => r.strip_prefix("AX").unwrap_or("Element"),
    };

    let title = copy_string_attr(elem, "AXTitle")
        .or_else(|| copy_string_attr(elem, "AXDescription"))
        .map(|s| s.trim().replace('\n', " "))
        .filter(|s| !s.is_empty());

    if let Some(t) = title {
        let short: String = t.chars().take(18).collect();
        if t.chars().count() > 18 {
            format!("{tag} {short}…")
        } else {
            format!("{tag} {short}")
        }
    } else {
        tag.to_string()
    }
}

fn rects_nearly_equal(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 14.0
        && (a.y - b.y).abs() <= 14.0
        && (a.width - b.width).abs() <= 16.0
        && (a.height - b.height).abs() <= 16.0
}

fn is_noisy_inline_role(role: &str) -> bool {
    matches!(
        role,
        "AXStaticText"
            | "AXLink"
            | "AXCheckBox"
            | "AXRadioButton"
            | "AXMenuItem"
            | "AXSplitter"
            | "AXScrollBar"
            | "AXValueIndicator"
            | "AXRuler"
            | "AXHeading"
    )
}

/// Queries the target application (`owner_pid`) at global top-left logical coordinate `(global_x, global_y)`
/// and returns the ancestor hierarchy of distinct UI / webpage HTML DOM elements `[innermost .. outer]`,
/// strictly clipped inside `window_bounds`.
///
/// Directly targets `owner_pid` (instead of the system-wide element) so it sees right through
/// SeePUI's own fullscreen capture overlay!
pub fn hit_test_element_chain(
    owner_pid: i32,
    app_name: &str,
    global_x: f64,
    global_y: f64,
    window_bounds: Rect,
) -> Vec<ElementTarget> {
    objc2::rc::autoreleasepool(|_| {
        hit_test_element_chain_inner(owner_pid, app_name, global_x, global_y, window_bounds)
    })
}

fn hit_test_element_chain_inner(
    owner_pid: i32,
    app_name: &str,
    global_x: f64,
    global_y: f64,
    window_bounds: Rect,
) -> Vec<ElementTarget> {
    if owner_pid <= 0 || !has_accessibility_permission() {
        return Vec::new();
    }

    let Some(app_ax) = OwnedCf::new(unsafe { AXUIElementCreateApplication(owner_pid) }) else {
        return Vec::new();
    };
    // Hard 60ms IPC timeout guarantees a busy/hung target app can never stall smart selection.
    unsafe {
        let _ = AXUIElementSetMessagingTimeout(app_ax.as_ptr(), 0.06);
    }
    let newly_enabled_browser =
        ensure_dom_accessibility_enabled(app_ax.as_ptr(), owner_pid, app_name);
    if newly_enabled_browser {
        // Give Chromium/Electron/Firefox a brief moment to hydrate its DOM AX tree on first hover.
        std::thread::sleep(Duration::from_millis(45));
    }

    let mut hit_ptr: *const c_void = std::ptr::null();
    let err = unsafe {
        AXUIElementCopyElementAtPosition(
            app_ax.as_ptr(),
            global_x as f32,
            global_y as f32,
            &mut hit_ptr,
        )
    };
    let Some(raw_leaf) = (err == K_AX_ERROR_SUCCESS)
        .then(|| OwnedCf::new(hit_ptr))
        .flatten()
    else {
        return Vec::new();
    };

    // If the browser stopped at `AXWebArea` / container, drill down into `AXChildren` for the leaf DOM tag.
    let leaf = drill_down_container(raw_leaf, global_x as f32, global_y as f32);

    // Walk up AXParent up to 10 hops so we collect the leaf DOM tag plus enclosing containers
    // (card -> section -> pane -> window) for crisp snapping and Tab-key hierarchy stepping.
    let mut nodes: Vec<(OwnedCf, Option<Rect>, String)> = Vec::with_capacity(10);
    let mut is_web_context = false;
    let mut current = Some(leaf);

    for _ in 0..10 {
        let Some(elem) = current.take() else {
            break;
        };
        let role = copy_string_attr(elem.as_ptr(), "AXRole").unwrap_or_default();
        if role == "AXApplication" {
            break;
        }
        if role == "AXWebArea" {
            is_web_context = true;
        }
        let rect = copy_element_rect(elem.as_ptr());
        let parent = if role == "AXWindow" {
            None
        } else {
            copy_attr(elem.as_ptr(), "AXParent")
        };
        nodes.push((elem, rect, role));
        current = parent;
    }

    // Also treat known browsers as web context even if AXWebArea was beyond 10 parent hops.
    if !is_web_context {
        let lower = app_name.to_ascii_lowercase();
        is_web_context = lower.contains("safari")
            || lower.contains("chrome")
            || lower.contains("chromium")
            || lower.contains("firefox")
            || lower.contains("edge")
            || lower.contains("brave")
            || lower.contains("arc")
            || lower.contains("opera")
            || lower.contains("vivaldi")
            || lower.contains("dia");
    }

    let mut chain: Vec<ElementTarget> = Vec::with_capacity(nodes.len());
    for (elem, raw_rect, role) in nodes {
        if role == "AXWindow" {
            break;
        }
        // Skip noisy inline text/link/heading leaf nodes so hovering paragraphs/cards never
        // oscillates between individual text lines and their enclosing container.
        if is_noisy_inline_role(&role) {
            continue;
        }
        let Some(r) = raw_rect else {
            continue;
        };
        let clipped = r.clamp_to(window_bounds);
        // Ignore tiny elements (icons, inline spans, badges) so nested smart selection stays calm & jitter-free.
        if clipped.width < MIN_SMART_W
            || clipped.height < MIN_SMART_H
            || clipped.area() < MIN_SMART_AREA
        {
            continue;
        }
        if rects_nearly_equal(clipped, window_bounds) {
            continue;
        }
        if chain.last().is_some_and(|prev| {
            rects_nearly_equal(prev.bounds, clipped)
                || (clipped.area() < prev.bounds.area() * 1.30
                    && prev.bounds.area() < clipped.area() * 1.30)
        })
        {
            continue;
        }
        let label = format_element_label(elem.as_ptr(), is_web_context);
        chain.push(ElementTarget {
            bounds: clipped,
            label,
        });
    }

    chain
}
