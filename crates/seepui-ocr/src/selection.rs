use seepui_core::{Point, Rect};

use crate::model::OcrResult;

/// Position inside an [`OcrResult`] represented by line index and character offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SelectionAnchor {
    pub line_index: usize,
    pub char_index: usize,
}

/// Interactive on-image text selection state over recognized OCR boxes.
///
/// Designed to be rendered directly on top of the original screenshot in CPUI.
#[derive(Debug, Default, Clone)]
pub struct OcrSelection {
    anchor: Option<SelectionAnchor>,
    focus: Option<SelectionAnchor>,
}

impl OcrSelection {
    pub fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
    }

    pub fn is_empty(&self) -> bool {
        match (self.anchor, self.focus) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        }
    }

    /// Starts a drag selection at image pixel coordinate `pos`.
    pub fn begin_drag(&mut self, ocr: &OcrResult, pos: Point) {
        if let Some(hit) = hit_test_anchor(ocr, pos) {
            self.anchor = Some(hit);
            self.focus = Some(hit);
        } else {
            self.clear();
        }
    }

    /// Updates drag selection as the pointer moves across the screenshot.
    pub fn update_drag(&mut self, ocr: &OcrResult, pos: Point) {
        if self.anchor.is_none() {
            return;
        }
        if let Some(hit) = hit_test_anchor(ocr, pos) {
            self.focus = Some(hit);
        }
    }

    /// Selects a single recognized line completely (e.g. on single click or double-click).
    pub fn select_line(&mut self, ocr: &OcrResult, line_index: usize) {
        let Some(line) = ocr.lines.get(line_index) else {
            self.clear();
            return;
        };
        let len = line.text.chars().count();
        if len == 0 {
            self.clear();
            return;
        }
        self.anchor = Some(SelectionAnchor {
            line_index,
            char_index: 0,
        });
        self.focus = Some(SelectionAnchor {
            line_index,
            char_index: len,
        });
    }

    /// Returns the index of the recognized line directly containing `pos`, if any.
    pub fn hit_test_line(ocr: &OcrResult, pos: Point) -> Option<usize> {
        ocr.lines
            .iter()
            .enumerate()
            .find_map(|(idx, line)| line.bounds.expand(3.0).contains(pos).then_some(idx))
    }

    /// Selects all recognized text in `ocr`.
    pub fn select_all(&mut self, ocr: &OcrResult) {
        let Some(last) = ocr.lines.last() else {
            self.clear();
            return;
        };
        self.anchor = Some(SelectionAnchor {
            line_index: 0,
            char_index: 0,
        });
        self.focus = Some(SelectionAnchor {
            line_index: ocr.lines.len() - 1,
            char_index: last.text.chars().count(),
        });
    }

    /// Returns ordered `(start, end)` anchors if a non-empty selection exists.
    pub fn ordered_range(&self) -> Option<(SelectionAnchor, SelectionAnchor)> {
        let (a, b) = (self.anchor?, self.focus?);
        if a == b {
            return None;
        }
        if a <= b { Some((a, b)) } else { Some((b, a)) }
    }

    /// Computes highlight rectangles in image pixel coordinates to paint directly over the original image.
    pub fn highlight_rects(&self, ocr: &OcrResult) -> Vec<Rect> {
        let Some((start, end)) = self.ordered_range() else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        for line_idx in start.line_index..=end.line_index {
            let Some(line) = ocr.lines.get(line_idx) else {
                continue;
            };
            let char_len = line.text.chars().count();
            let c_start = if line_idx == start.line_index {
                start.char_index
            } else {
                0
            };
            let c_end = if line_idx == end.line_index {
                end.char_index
            } else {
                char_len
            };
            if let Some(rect) = line.char_range_rect(c_start, c_end) {
                rects.push(rect);
            }
        }
        rects
    }

    /// Extracts the selected text for copying to the OS clipboard.
    pub fn selected_text(&self, ocr: &OcrResult) -> String {
        let Some((start, end)) = self.ordered_range() else {
            return String::new();
        };
        let mut parts = Vec::new();
        for line_idx in start.line_index..=end.line_index {
            let Some(line) = ocr.lines.get(line_idx) else {
                continue;
            };
            let chars: Vec<char> = line.text.chars().collect();
            let c_start = if line_idx == start.line_index {
                start.char_index.min(chars.len())
            } else {
                0
            };
            let c_end = if line_idx == end.line_index {
                end.char_index.min(chars.len())
            } else {
                chars.len()
            };
            if c_start < c_end {
                parts.push(chars[c_start..c_end].iter().collect::<String>());
            }
        }
        parts.join("\n")
    }
}

fn hit_test_anchor(ocr: &OcrResult, pos: Point) -> Option<SelectionAnchor> {
    // 1. Exact hit inside a line bounding box.
    for (idx, line) in ocr.lines.iter().enumerate() {
        if line.bounds.contains(pos) {
            return Some(SelectionAnchor {
                line_index: idx,
                char_index: line.char_index_at_x(pos.x),
            });
        }
    }
    // 2. Fallback to nearest line vertically so drag-selection across line gaps feels natural.
    ocr.lines
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let da = (a.bounds.center().y - pos.y).abs();
            let db = (b.bounds.center().y - pos.y).abs();
            da.total_cmp(&db)
        })
        .map(|(idx, line)| SelectionAnchor {
            line_index: idx,
            char_index: line.char_index_at_x(pos.x),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::OcrBackendKind;
    use crate::model::OcrLine;

    #[test]
    fn on_image_drag_selection_extracts_text_and_rects() {
        let ocr = OcrResult {
            image_width: 400,
            image_height: 200,
            backend: OcrBackendKind::AppleVision,
            lines: vec![
                OcrLine::from_rect("Hello World", Rect::new(20.0, 20.0, 220.0, 24.0), 0.99),
                OcrLine::from_rect("SeePUI OCR", Rect::new(20.0, 56.0, 200.0, 24.0), 0.98),
            ],
        };

        let mut sel = OcrSelection::default();
        sel.begin_drag(&ocr, Point::new(20.0, 30.0));
        sel.update_drag(&ocr, Point::new(140.0, 64.0));

        assert!(!sel.is_empty());
        assert_eq!(sel.highlight_rects(&ocr).len(), 2);
        let text = sel.selected_text(&ocr);
        assert!(text.starts_with("Hello World\nSeePUI"));
    }

    #[test]
    fn hit_test_line_and_select_line_distinguish_text_vs_blank_area() {
        let ocr = OcrResult {
            image_width: 400,
            image_height: 200,
            backend: OcrBackendKind::AppleVision,
            lines: vec![
                OcrLine::from_rect("First Line", Rect::new(20.0, 20.0, 180.0, 24.0), 0.99),
                OcrLine::from_rect("Second Line", Rect::new(20.0, 80.0, 200.0, 24.0), 0.98),
            ],
        };

        assert_eq!(
            OcrSelection::hit_test_line(&ocr, Point::new(50.0, 30.0)),
            Some(0)
        );
        assert_eq!(
            OcrSelection::hit_test_line(&ocr, Point::new(100.0, 90.0)),
            Some(1)
        );
        assert_eq!(
            OcrSelection::hit_test_line(&ocr, Point::new(350.0, 160.0)),
            None
        );

        let mut sel = OcrSelection::default();
        let line_idx = OcrSelection::hit_test_line(&ocr, Point::new(100.0, 90.0)).unwrap();
        sel.select_line(&ocr, line_idx);
        assert_eq!(sel.selected_text(&ocr), "Second Line");
        assert_eq!(sel.highlight_rects(&ocr).len(), 1);
    }
}
