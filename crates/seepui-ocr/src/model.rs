use seepui_core::{Point, Quad, Rect};
use serde::{Deserialize, Serialize};

use crate::engine::OcrBackendKind;

/// Recognized word/token span inside an [`OcrLine`], in image pixel coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrWord {
    pub text: String,
    pub bounds: Rect,
    pub confidence: f32,
}

/// Recognized line of text with both axis-aligned bounds and 4-corner polygon for rotated text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrLine {
    pub text: String,
    pub confidence: f32,
    pub quad: Quad,
    pub bounds: Rect,
    pub words: Vec<OcrWord>,
    /// Optional detected BCP-47 language tag (e.g., `"en"`, `"zh-Hans"`).
    pub language: Option<String>,
}

impl OcrLine {
    /// Builds an [`OcrLine`] from an axis-aligned rectangle and approximates per-character spans
    /// when the backend only emits line-level geometry.
    pub fn from_rect(text: impl Into<String>, bounds: Rect, confidence: f32) -> Self {
        let text = text.into();
        let words = split_words_with_bounds(&text, bounds, confidence);
        Self {
            text,
            confidence,
            quad: Quad::from_rect(bounds),
            bounds,
            words,
            language: None,
        }
    }

    /// Translates this line's geometry by `(dx, dy)` pixels (used when mapping cropped selection
    /// OCR boxes back onto the full capture canvas or vice versa).
    pub fn offset_by(&mut self, dx: f32, dy: f32) {
        self.bounds.x += dx;
        self.bounds.y += dy;
        self.quad = Quad {
            top_left: Point::new(self.quad.top_left.x + dx, self.quad.top_left.y + dy),
            top_right: Point::new(self.quad.top_right.x + dx, self.quad.top_right.y + dy),
            bottom_right: Point::new(self.quad.bottom_right.x + dx, self.quad.bottom_right.y + dy),
            bottom_left: Point::new(self.quad.bottom_left.x + dx, self.quad.bottom_left.y + dy),
        };
        for word in &mut self.words {
            word.bounds.x += dx;
            word.bounds.y += dy;
        }
    }

    /// Estimates the highlight rectangle for a character range `[start_char, end_char)` within this line.
    pub fn char_range_rect(&self, start_char: usize, end_char: usize) -> Option<Rect> {
        let total = self.text.chars().count();
        if total == 0 || start_char >= end_char || start_char >= total {
            return None;
        }
        let end = end_char.min(total);
        let x0 = self.bounds.x + self.bounds.width * (start_char as f32 / total as f32);
        let x1 = self.bounds.x + self.bounds.width * (end as f32 / total as f32);
        Some(Rect::new(
            x0,
            self.bounds.y,
            (x1 - x0).max(1.0),
            self.bounds.height,
        ))
    }

    /// Maps an X coordinate in image space to the nearest character boundary index `[0, char_count]`.
    pub fn char_index_at_x(&self, x: f32) -> usize {
        let total = self.text.chars().count();
        if total == 0 || self.bounds.width <= f32::EPSILON {
            return 0;
        }
        let ratio = ((x - self.bounds.x) / self.bounds.width).clamp(0.0, 1.0);
        (ratio * total as f32).round() as usize
    }
}

/// Complete OCR output for a screenshot, ready for on-image selection and translation overlays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrResult {
    pub image_width: u32,
    pub image_height: u32,
    pub backend: OcrBackendKind,
    pub lines: Vec<OcrLine>,
}

impl OcrResult {
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Returns a translated copy of this result with every line/word shifted by `(dx, dy)` pixels.
    pub fn offset_by(&self, dx: f32, dy: f32, image_width: u32, image_height: u32) -> Self {
        let mut lines = self.lines.clone();
        for line in &mut lines {
            line.offset_by(dx, dy);
        }
        Self {
            image_width,
            image_height,
            backend: self.backend,
            lines,
        }
    }
}

fn split_words_with_bounds(text: &str, line_bounds: Rect, confidence: f32) -> Vec<OcrWord> {
    let total_chars = text.chars().count();
    if total_chars == 0 {
        return Vec::new();
    }
    let mut words = Vec::new();
    let mut char_cursor = 0usize;
    let mut token = String::new();
    let mut token_start = 0usize;

    for ch in text.chars() {
        if ch.is_whitespace() {
            if !token.is_empty() {
                push_word(
                    &mut words,
                    &mut token,
                    token_start,
                    char_cursor,
                    total_chars,
                    line_bounds,
                    confidence,
                );
            }
            char_cursor += 1;
            token_start = char_cursor;
        } else {
            if token.is_empty() {
                token_start = char_cursor;
            }
            token.push(ch);
            char_cursor += 1;
        }
    }
    if !token.is_empty() {
        push_word(
            &mut words,
            &mut token,
            token_start,
            char_cursor,
            total_chars,
            line_bounds,
            confidence,
        );
    }
    words
}

fn push_word(
    out: &mut Vec<OcrWord>,
    token: &mut String,
    start: usize,
    end: usize,
    total_chars: usize,
    line_bounds: Rect,
    confidence: f32,
) {
    let x0 = line_bounds.x + line_bounds.width * (start as f32 / total_chars as f32);
    let x1 = line_bounds.x + line_bounds.width * (end as f32 / total_chars as f32);
    out.push(OcrWord {
        text: std::mem::take(token),
        bounds: Rect::new(x0, line_bounds.y, (x1 - x0).max(1.0), line_bounds.height),
        confidence,
    });
}

/// Sorts recognized text lines in natural top-to-bottom, left-to-right reading order
/// using strictly total-order comparators (`f32::total_cmp`) so it can never panic
/// on staggered, overlapping, or slightly slanted OCR bounding boxes.
pub fn sort_lines_reading_order(lines: &mut [OcrLine]) {
    if lines.len() <= 1 {
        return;
    }

    // 1. Strict total order by vertical center Y, tie-broken by left X.
    lines.sort_by(|a, b| {
        a.bounds
            .center()
            .y
            .total_cmp(&b.bounds.center().y)
            .then_with(|| a.bounds.x.total_cmp(&b.bounds.x))
    });

    // 2. Group consecutive lines belonging to the same visual row (anchored at the row's
    //    topmost line) and sort each row strictly left-to-right.
    let mut row_start = 0usize;
    while row_start < lines.len() {
        let anchor_cy = lines[row_start].bounds.center().y;
        let mut row_ref_h = lines[row_start].bounds.height.max(8.0);
        let mut row_end = row_start + 1;

        while row_end < lines.len() {
            let cand = &lines[row_end].bounds;
            let tol = row_ref_h.min(cand.height.max(8.0)) * 0.55;
            if (cand.center().y - anchor_cy).abs() <= tol {
                row_ref_h = row_ref_h.max(cand.height.max(8.0));
                row_end += 1;
            } else {
                break;
            }
        }

        if row_end - row_start > 1 {
            lines[row_start..row_end].sort_by(|a, b| {
                a.bounds
                    .x
                    .total_cmp(&b.bounds.x)
                    .then_with(|| a.bounds.center().y.total_cmp(&b.bounds.center().y))
            });
        }

        row_start = row_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_lines_reading_order_handles_staggered_non_transitive_boxes() {
        // Boxes that previously caused non-transitive threshold comparisons to panic in smallsort.
        let mut lines = vec![
            OcrLine::from_rect("r1-right", Rect::new(200.0, 90.0, 80.0, 20.0), 0.99),
            OcrLine::from_rect("r1-mid", Rect::new(100.0, 96.0, 80.0, 20.0), 0.99),
            OcrLine::from_rect("r1-left", Rect::new(20.0, 102.0, 60.0, 20.0), 0.99),
            OcrLine::from_rect("r2-right", Rect::new(180.0, 130.0, 70.0, 20.0), 0.99),
            OcrLine::from_rect("r2-left", Rect::new(15.0, 133.0, 70.0, 20.0), 0.99),
            OcrLine::from_rect("r0-top", Rect::new(50.0, 10.0, 120.0, 22.0), 0.99),
        ];
        // Add a larger staggered cascade of 30 boxes to stress-test driftsort / smallsort.
        for i in 0..30 {
            let x = ((30 - i) * 17) as f32;
            let y = 200.0 + (i as f32) * 5.0;
            lines.push(OcrLine::from_rect(
                format!("cascade-{i}"),
                Rect::new(x, y, 50.0, 20.0),
                0.95,
            ));
        }

        sort_lines_reading_order(&mut lines);
        assert_eq!(lines[0].text, "r0-top");
        assert_eq!(lines[1].text, "r1-mid");
        assert_eq!(lines[2].text, "r1-right");
        assert_eq!(lines[3].text, "r1-left");
        assert_eq!(lines[4].text, "r2-left");
        assert_eq!(lines[5].text, "r2-right");
    }
}
