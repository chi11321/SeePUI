//! Screen capture primitives: display capture, smart window/element selection, and scrolling stitch.

pub mod backend;
pub mod paged_rows;
pub mod platform;
pub mod scroll;
pub mod smart_select;
pub mod visual_select;

pub use backend::{CaptureError, ElementTarget, MonitorInfo, Result, ScreenCapturer, WindowTarget};
pub use paged_rows::cleanup_stale_scroll_temp_files;
pub use platform::FastRegionCapturer;
pub use scroll::{ScrollDirection, ScrollStitchConfig, ScrollStitchOutcome, ScrollStitcher};
pub use smart_select::{SelectionCandidate, SmartSelector};
pub use visual_select::detect_visual_element_chain;
