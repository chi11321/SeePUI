use seepui_core::{Point, Rect};

use crate::backend::WindowTarget;

/// Result of smart selection hit-testing under the cursor.
#[derive(Debug, Clone)]
pub struct SelectionCandidate {
    pub bounds: Rect,
    pub label: String,
    pub source_window_id: Option<u64>,
    pub owner_pid: i32,
}

/// Resolves hovered window/element rectangles for smart region selection.
#[derive(Debug, Default)]
pub struct SmartSelector {
    targets: Vec<WindowTarget>,
    monitor_bounds: Rect,
}

impl SmartSelector {
    pub fn new(monitor_bounds: Rect, mut targets: Vec<WindowTarget>) -> Self {
        targets.sort_by_key(|t| t.z_order);
        Self {
            targets,
            monitor_bounds,
        }
    }

    /// Returns the front-most window target containing `cursor` (unclipped target metadata).
    pub fn hit_test_window(&self, cursor: Point) -> Option<&WindowTarget> {
        self.targets.iter().find(|t| t.bounds.contains(cursor))
    }

    /// Picks the front-most window containing `cursor`, clamped to the active monitor bounds.
    /// Falls back to the full monitor rectangle if no window matches.
    pub fn hit_test(&self, cursor: Point) -> SelectionCandidate {
        for target in &self.targets {
            if target.bounds.contains(cursor) {
                let clipped = target.bounds.clamp_to(self.monitor_bounds);
                if !clipped.is_empty() {
                    let label = if target.title.is_empty() {
                        target.app_name.clone()
                    } else {
                        format!("{} — {}", target.app_name, target.title)
                    };
                    return SelectionCandidate {
                        bounds: clipped,
                        label,
                        source_window_id: Some(target.id),
                        owner_pid: target.owner_pid,
                    };
                }
            }
        }
        SelectionCandidate {
            bounds: self.monitor_bounds,
            label: "Full Screen".into(),
            source_window_id: None,
            owner_pid: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_frontmost_window_under_cursor() {
        let selector = SmartSelector::new(
            Rect::new(0.0, 0.0, 1920.0, 1080.0),
            vec![
                WindowTarget {
                    id: 1,
                    owner_pid: 100,
                    title: "Back".into(),
                    app_name: "Browser".into(),
                    bounds: Rect::new(100.0, 100.0, 800.0, 600.0),
                    z_order: 2,
                },
                WindowTarget {
                    id: 2,
                    owner_pid: 200,
                    title: "Front".into(),
                    app_name: "Editor".into(),
                    bounds: Rect::new(200.0, 200.0, 400.0, 300.0),
                    z_order: 1,
                },
            ],
        );
        let hit = selector.hit_test(Point::new(250.0, 250.0));
        assert_eq!(hit.source_window_id, Some(2));
        assert_eq!(hit.owner_pid, 200);
        assert_eq!(hit.bounds, Rect::new(200.0, 200.0, 400.0, 300.0));
    }
}
