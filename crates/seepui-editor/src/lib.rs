//! Non-destructive screenshot annotation model, undo/redo history, mosaic filter, and rasterizer.

pub mod annotation;
pub mod document;
pub mod history;
pub mod mosaic;
pub mod tool;

pub use annotation::{Annotation, AnnotationId, AnnotationShape, MosaicMode};
pub use document::{EditorDocument, restore_eraser_segment};
pub use history::EditHistory;
pub use mosaic::{apply_mosaic, apply_mosaic_brush, apply_mosaic_brush_segment};
pub use tool::{HIGHLIGHTER_ALPHA, ToolKind, ToolStyle, arrow_head_length_for_stroke};
