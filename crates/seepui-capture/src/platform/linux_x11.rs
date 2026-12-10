//! Linux X11 nested child-window hierarchy hit-testing via pure-Rust `x11rb`.
//!
//! Supplements the cross-platform `visual_select` pixel-level webpage/UI block detector with
//! X11 sub-window bounds when running under X11 (gracefully returns empty on pure Wayland).

use seepui_core::Rect;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, MapState, Window};

use crate::backend::ElementTarget;

const MIN_ELEMENT_W: f32 = 80.0;
const MIN_ELEMENT_H: f32 = 44.0;
const MIN_ELEMENT_AREA: f32 = 6400.0;
const MAX_DEPTH: usize = 10;

fn rects_nearly_equal(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 14.0
        && (a.y - b.y).abs() <= 14.0
        && (a.width - b.width).abs() <= 16.0
        && (a.height - b.height).abs() <= 16.0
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

/// Walks mapped X11 child windows under `(global_x, global_y)` and returns `[innermost .. outer]`
/// sub-regions inside `window_bounds`.
pub fn hit_test_element_chain(
    _owner_pid: i32,
    _app_name: &str,
    global_x: f64,
    global_y: f64,
    window_bounds: Rect,
) -> Vec<ElementTarget> {
    if std::env::var_os("DISPLAY").is_none() || !global_x.is_finite() || !global_y.is_finite() {
        return Vec::new();
    }
    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return Vec::new();
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return Vec::new();
    };
    let root = screen.root;
    let px = global_x as f32;
    let py = global_y as f32;

    let mut chain_outer_to_inner: Vec<ElementTarget> = Vec::new();
    let mut parent: Window = root;

    for _ in 0..MAX_DEPTH {
        let Ok(tree_cookie) = conn.query_tree(parent) else {
            break;
        };
        let Ok(tree) = tree_cookie.reply() else {
            break;
        };

        // Topmost child is last in X11 stacking order.
        let mut next_child: Option<Window> = None;
        for &child in tree.children.iter().rev() {
            let Some(attr) = conn
                .get_window_attributes(child)
                .ok()
                .and_then(|c| c.reply().ok())
            else {
                continue;
            };
            if attr.map_state != MapState::VIEWABLE {
                continue;
            }
            let Some(geom) = conn.get_geometry(child).ok().and_then(|c| c.reply().ok()) else {
                continue;
            };
            let Some(pos) = conn
                .translate_coordinates(child, root, 0, 0)
                .ok()
                .and_then(|c| c.reply().ok())
            else {
                continue;
            };
            let rect = Rect::new(
                f32::from(pos.dst_x),
                f32::from(pos.dst_y),
                f32::from(geom.width),
                f32::from(geom.height),
            );
            if px >= rect.x && px <= rect.right() && py >= rect.y && py <= rect.bottom() {
                if let Some(clipped) = clip_to_window(rect, window_bounds) {
                    let nearly_full = rects_nearly_equal(clipped, window_bounds);
                    let dup = chain_outer_to_inner
                        .last()
                        .is_some_and(|p| rects_nearly_equal(p.bounds, clipped));
                    if !nearly_full && !dup {
                        chain_outer_to_inner.push(ElementTarget {
                            bounds: clipped,
                            label: "Panel".into(),
                        });
                    }
                }
                next_child = Some(child);
                break;
            }
        }

        match next_child {
            Some(c) => parent = c,
            None => break,
        }
    }

    chain_outer_to_inner.reverse();
    chain_outer_to_inner
}
