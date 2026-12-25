//! The selected-tab outline (canvas v3-as, on by default): one stroke in the group's color
//! around the selected row, up and down the sidebar's edge, and around the
//! terminal to the window's right edge. The row is the neck, the terminal the mouth.

use gpui::{canvas, point, px, AnyElement, Bounds, ContentMask, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled};

use crate::rail::Shown;
use crate::workspace::Workspace;

/// As thick as the group line, so it holds up on a 2K monitor.
const STROKE: f32 = 2.;
/// The selected row's concave fillets in the sidebar.
const R: f32 = 8.;
/// Gap between the window's own edge and the stroke: macOS draws a hairline border and masks
/// the corners right there, and on a 1x display the line melted into them.
const EDGE: f32 = 1.;
/// macOS window corner radius; square in full screen.
const WINDOW_R: f32 = 16.;

/// Which half of the outline: the terminal side draws over everything (it runs along the
/// terminal's edges); the sidebar side, around the selected row, is drawn inside the sidebar
/// under its sticky group header and toasts, so it never crosses a group name or a notice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Terminal,
    Sidebar,
}

pub fn render(ws: &Workspace, shown: Shown, inactive: bool, part: Part) -> Option<AnyElement> {
    // Prism marks the selected tab with a fill; nothing joins it to the terminal.
    if !ws.config.interface.selected_outline || ws.prism() || ws.tabs.is_empty() {
        return None;
    }
    // Hidden sidebar: one terminal, nothing to point at. The rail has no row join to flow into,
    // so it gets the terminal edge alone.
    let (s, neck) = match shown {
        Shown::Full(w) => (w, true),
        Shown::Rail => (crate::rail::RAIL_W, false),
        Shown::Hidden => return None,
    };
    if part == Part::Sidebar && !neck {
        return None;
    }
    let tab = ws.tabs.get(ws.active)?;
    let base = ws.group_color(&tab.group).unwrap_or(ws.ui.accent);
    let mut a = if ws.theme.is_dark() { 0.8 } else { 0.9 };
    if inactive {
        a /= 2.;
    }
    let color = Hsla { a: base.a * a, ..base };
    // Outside the outline's left corners: the sidebar's surface, not the terminal's.
    let side = if ws.translucent() { ws.side_bg() } else { ws.ui.bg_sidebar };
    let row = ws.selected_row.clone();
    let viewport = ws.sidebar_scroll.clone();
    Some(
        canvas(
            |_, _, _| (),
            move |here, _, window, _| {
                // Drawn in window points: the workspace fills the window from its origin.
                let bounds = Bounds { origin: Point::default(), size: window.viewport_size() };
                let rw = if window.is_fullscreen() { 0. } else { WINDOW_R };
                // The row reports itself during prepaint, so this frame's position is known.
                let row = row.get().filter(|r| neck && half_visible(*r, viewport.bounds()));
                let rows = row.map(|r| {
                    (f32::from(r.left() - bounds.left()), f32::from(r.top() - bounds.top()), f32::from(r.bottom() - bounds.top()))
                });
                // The sidebar side: inside the sidebar's list, left of its edge.
                // The terminal side: from the sidebar's edge rightwards.
                let clip = match part {
                    Part::Sidebar => Bounds::from_corners(here.origin, point(bounds.left() + px(s), here.bottom())),
                    Part::Terminal => Bounds::from_corners(point(bounds.left() + px(s), bounds.top()), bounds.bottom_right()),
                };
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    if part == Part::Terminal {
                        for p in pockets(bounds, s, rows) {
                            if let Ok(path) = p.build() {
                                window.paint_path(path, side);
                            }
                        }
                    }
                    for p in paths(bounds, s, rows, rw) {
                        if let Ok(path) = p.build() {
                            window.paint_path(path, color);
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

/// At least half the row is inside the sidebar's scrolling list.
fn half_visible(row: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    if view.size.height <= px(0.) {
        return true;
    }
    let top = row.top().max(view.top());
    let bottom = row.bottom().min(view.bottom());
    f32::from(bottom - top) * 2. >= f32::from(row.size.height)
}

/// The corners the outline rounds at the sidebar's edge, top and bottom: the bit between the
/// curve and the window's edge, filled up to the stroke's center line so the stroke covers the
/// seam. Same radii as `paths`.
fn pockets(b: Bounds<Pixels>, s: f32, row: Option<(f32, f32, f32)>) -> Vec<PathBuilder> {
    let c = STROKE / 2.;
    let e = c + EDGE;
    let h = f32::from(b.size.height);
    let at = |x: f32, y: f32| -> Point<Pixels> { b.origin + point(px(x), px(y)) };
    let (rt, rb) = match row {
        Some((_, y0, y1)) => (R.min(((y0 - e) / 2.).max(0.)), R.min(((h - y1 - e) / 2.).max(0.))),
        None => (R, R),
    };
    let x = s + c;
    let mut out = Vec::new();
    if rt > 0. {
        let mut p = PathBuilder::fill();
        p.move_to(at(s, 0.));
        p.line_to(at(x + rt, 0.));
        p.line_to(at(x + rt, e));
        p.arc_to(point(px(rt), px(rt)), px(0.), false, false, at(x, e + rt));
        p.line_to(at(s, e + rt));
        p.close();
        out.push(p);
    }
    if rb > 0. {
        let mut p = PathBuilder::fill();
        p.move_to(at(s, h));
        p.line_to(at(x + rb, h));
        p.line_to(at(x + rb, h - e));
        p.arc_to(point(px(rb), px(rb)), px(0.), false, true, at(x, h - e - rb));
        p.line_to(at(s, h - e - rb));
        p.close();
        out.push(p);
    }
    out
}

/// The strokes, in window points relative to `b`: around the row and out to the window's right
/// edge when `row` is `(left, top, bottom)`, else the terminal's left edge alone.
fn paths(b: Bounds<Pixels>, s: f32, row: Option<(f32, f32, f32)>, rw: f32) -> Vec<PathBuilder> {
    let c = STROKE / 2.;
    // Where the stroke's center runs along the window's edges.
    let e = c + EDGE;
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let at = |x: f32, y: f32| -> Point<Pixels> { b.origin + point(px(x), px(y)) };
    let arc = |p: &mut PathBuilder, r: f32, sweep: bool, x: f32, y: f32| {
        p.arc_to(point(px(r), px(r)), px(0.), false, sweep, at(x, y));
    };
    // The window's top-right and bottom-right corners, from the top edge's end.
    let top_right = |p: &mut PathBuilder| {
        p.line_to(at(w - rw, e));
        if rw > 0. {
            arc(p, rw - e, true, w - e, rw);
        } else {
            p.line_to(at(w - e, e));
        }
    };
    let bottom_right = |p: &mut PathBuilder| {
        p.line_to(at(w - rw, h - e));
        if rw > 0. {
            arc(p, rw - e, false, w - e, h - rw);
        } else {
            p.line_to(at(w - e, h - e));
        }
    };
    let new = || PathBuilder::stroke(px(STROKE));
    match row {
        Some((x0, y0, y1)) => {
            // The row's left end, following its own rounding, so the outline closes around it.
            let neck_x = x0 + R;
            // Near the window's edge the corners shrink so the line still fits.
            let rt = R.min(((y0 - e) / 2.).max(0.));
            let rb = R.min(((h - y1 - e) / 2.).max(0.));
            let mut left = new();
            left.move_to(at(neck_x, y0 + c));
            arc(&mut left, R - c, false, x0 + c, y0 + R);
            left.line_to(at(x0 + c, y1 - R));
            arc(&mut left, R - c, false, neck_x, y1 - c);
            let mut top = new();
            top.move_to(at(neck_x, y0 + c));
            top.line_to(at(s - rt, y0 + c));
            arc(&mut top, rt + c, false, s + c, y0 - rt);
            top.line_to(at(s + c, e + rt));
            arc(&mut top, rt, true, s + c + rt, e);
            top_right(&mut top);
            // Down the window's right edge, closing the mouth.
            top.line_to(at(w - e, h - rw.max(e)));
            let mut bottom = new();
            bottom.move_to(at(neck_x, y1 - c));
            bottom.line_to(at(s - rb, y1 - c));
            arc(&mut bottom, rb + c, true, s + c, y1 + rb);
            bottom.line_to(at(s + c, h - e - rb));
            arc(&mut bottom, rb, false, s + c + rb, h - e);
            bottom_right(&mut bottom);
            vec![left, top, bottom]
        }
        None => {
            let mut p = new();
            p.move_to(at(w - e, rw.max(e)));
            if rw > 0. {
                arc(&mut p, rw - e, false, w - rw, e);
            }
            p.line_to(at(s + c + R, e));
            arc(&mut p, R, false, s + c, e + R);
            p.line_to(at(s + c, h - e - R));
            arc(&mut p, R, false, s + c + R, h - e);
            bottom_right(&mut p);
            p.line_to(at(w - e, rw.max(e)));
            vec![p]
        }
    }
}
