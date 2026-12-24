//! Closing a tab switches its row off like an old TV (canvas v3-bn C): the row squashes to a
//! bright line, the line shrinks to a dot, the dot goes out, and the rows below close up. Undo
//! plays it backwards.
//!
//! The tab itself is gone at once. What plays is a picture of its row (what the row painted in
//! the last frame, painted again squashed), in a gap in the list that then closes. So typing,
//! ⌘W and clicks never wait for it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, point, prelude::*, px, size, AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId, Pixels, Window};

use crate::workspace::Workspace;

/// The row is a line, and its picture is done.
const LINE: f32 = 120.;
/// The line is a dot.
const DOT: f32 = 230.;
/// The dot is out.
const OUT: f32 = 330.;
/// The rows below start closing up, and have settled.
const SHIFT: f32 = 190.;
const SETTLED: f32 = SHIFT + 560.;
/// Several tabs closed together switch off this far apart, at most `BURST` steps.
const STEP: Duration = Duration::from_millis(40);
const BURST: u32 = 4;
/// Undo: the gap opens, then the row switches on.
const ON_FROM: f32 = 40.;
const ON_DONE: f32 = ON_FROM + OUT;
/// With Reduce Motion the row only fades.
const FADE: f32 = 120.;
/// The "Closed" toast comes up as the dot goes out.
pub const TOAST_AFTER: f32 = DOT;
const TOAST_IN: f32 = 240.;
pub const TOAST_OUT: Duration = Duration::from_millis(180);

/// The full sidebar and the icon rail can both be on screen (peeking).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Full,
    Rail,
}

/// Something in the list as painted in the last frame.
#[derive(Clone)]
struct Entry {
    side: Side,
    /// Its group (a path; empty for the pinned tabs).
    block: String,
    /// A tab's id; None for the header and the low rows.
    row: Option<String>,
    /// The "Recently closed" row.
    recent: bool,
    bounds: Bounds<Pixels>,
    /// The part of the list that shows.
    view: Bounds<Pixels>,
    /// Space above it, part of its slot.
    gap: f32,
    painted: std::ops::Range<usize>,
}

/// A row that's switching off.
struct Ghost {
    side: Side,
    block: String,
    /// The rows above it in its group and the groups above that, nearest first: where its gap
    /// goes while other things come and go.
    after: Vec<String>,
    after_blocks: Vec<String>,
    y: f32,
    picture: gpui::Picture,
    from: Bounds<Pixels>,
    gap: f32,
    /// Its group already had a "Recently closed" row.
    recent: bool,
    start: Instant,
    /// Where its gap is this frame.
    at: Cell<Option<Bounds<Pixels>>>,
}

/// A window's rows switching off and on.
#[derive(Default)]
pub struct Power {
    entries: Rc<RefCell<Vec<Entry>>>,
    ghosts: RefCell<Vec<Rc<Ghost>>>,
    /// Tabs Undo brought back, switching on.
    on: Vec<(String, Instant)>,
    /// When the toast came up.
    toast: Option<Instant>,
    /// The pointer was on the closed row, so the row that slides under it gets the ×.
    rehover: Cell<bool>,
    /// A row given the hover that way, until the pointer moves.
    hovered: RefCell<Option<String>>,
}

/// Milliseconds since `t`. T1K_DEBUG_CLOSE=…,at:<ms> stops the clock there, for screenshots.
fn ms(t: Instant) -> f32 {
    static AT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    let at = AT.get_or_init(|| std::env::var("T1K_DEBUG_CLOSE").ok()?.split(',').find_map(|p| p.strip_prefix("at:")?.parse().ok()));
    let e = Instant::now().saturating_duration_since(t).as_secs_f32() * 1000.;
    at.map_or(e, |at| e.min(at))
}

/// A CSS cubic-bezier at `x`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let at = |a: f32, b: f32, t: f32| 3. * a * t * (1. - t) * (1. - t) + 3. * b * t * t * (1. - t) + t * t * t;
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..20 {
        let mid = (lo + hi) / 2.;
        if at(x1, x2, mid) < x { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.)
}

/// Starts slowly, ends fast.
fn ease_in(x: f32) -> f32 {
    bezier(0.5, 0., 0.9, 0.4, x)
}

/// 0 to 1 with a small overshoot, `t` ms in.
fn spring(t: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    if t >= SETTLED - SHIFT {
        return 1.;
    }
    let (z, w, t) = (0.62f32, 13f32, t / 1000.);
    let d = w * (1. - z * z).sqrt();
    1. - (-z * w * t).exp() * ((d * t).cos() + z * w / d * (d * t).sin())
}

/// What a row looks like `t` ms into switching off.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    /// The row's own height, as a fraction (0: gone).
    row: f32,
    /// The glow over it, in points, and how strong it is.
    w: f32,
    h: f32,
    glow: f32,
}

fn look(t: f32, w: f32, h: f32) -> Look {
    let mix = |a: f32, b: f32, x: f32| a + (b - a) * x;
    let (line, dot) = (2f32, (5f32, 3f32));
    if t <= 0. {
        Look { row: 1., w, h, glow: 0. }
    } else if t < LINE {
        let x = ease_in(t / LINE);
        Look { row: mix(1., 0.04, x), w, h: mix(h, line, x), glow: 0.95 * x }
    } else if t < DOT {
        let x = ease_in((t - LINE) / (DOT - LINE));
        Look { row: 0., w: mix(w, dot.0, x), h: mix(line, dot.1, x), glow: 1. }
    } else {
        let x = ((t - DOT) / (OUT - DOT)).min(1.);
        Look { row: 0., w: mix(dot.0, 2., x), h: mix(dot.1, 2., x), glow: 1. - x }
    }
}

/// The row's box squashed about its middle.
fn squash(b: Bounds<Pixels>, k: f32) -> Bounds<Pixels> {
    let h = b.size.height * k;
    Bounds::new(point(b.origin.x, b.center().y - h / 2.), size(b.size.width, h))
}

/// Paint the bright line or dot over a row at `b`. On a light theme it's dark, or it couldn't
/// be seen.
fn glow(b: Bounds<Pixels>, inset: f32, t: f32, color: Hsla, window: &mut Window) {
    let b = b.inset(px(inset.min(f32::from(b.size.width) / 8.)));
    let l = look(t, f32::from(b.size.width), f32::from(b.size.height));
    if l.glow <= 0. {
        return;
    }
    let c = b.center();
    let q = Bounds::new(point(c.x - px(l.w / 2.), c.y - px(l.h / 2.)), size(px(l.w), px(l.h)));
    window.paint_quad(gpui::fill(q, color.opacity(l.glow)).corner_radii(px((l.h / 2.).min(l.w / 2.).min(6.))));
}

impl Ghost {
    fn slot(&self) -> f32 {
        f32::from(self.from.size.height) + self.gap
    }

    /// How far its gap has closed (a touch past 1 on the way).
    fn closed(&self) -> f32 {
        if crate::platform::reduce_motion() { 0. } else { spring(ms(self.start) - SHIFT) }
    }

    fn done(&self) -> bool {
        ms(self.start) >= if crate::platform::reduce_motion() { FADE } else { SETTLED }
    }

    /// The gap in the list.
    fn gap(self: &Rc<Self>) -> AnyElement {
        let h = self.slot() * (1. - self.closed());
        let me = self.clone();
        div()
            .w_full()
            .flex_none()
            .h(px(h.max(0.)))
            // Past closed: the rows below come up a little too far, then settle.
            .mb(px(h.min(0.)))
            .child(gpui::canvas(move |b, _, _| me.at.set(Some(b)), |_, _, _, _| {}).size_full())
            .into_any_element()
    }

    fn paint(&self, color: Hsla, window: &mut Window) {
        let Some(at) = self.at.get() else { return };
        let to = Bounds::new(point(self.from.origin.x, at.origin.y + px(self.gap)), self.from.size);
        let t = ms(self.start);
        if crate::platform::reduce_motion() {
            window.paint_picture(&self.picture, self.from, to, 1. - (t / FADE).min(1.));
            return;
        }
        let k = look(t, 1., 1.).row;
        if k > 0. {
            window.paint_picture(&self.picture, self.from, squash(to, k), 1.);
        }
        glow(to, 2., t, color, window);
    }
}

fn glow_color(ws: &Workspace) -> Hsla {
    if ws.theme.is_dark() { gpui::rgb(0xF4F6F8).into() } else { ws.ui.text_primary }
}

/// Paints its child as it would be, and remembers what that was. A row Undo brought back is
/// painted switching on. Takes no part in layout.
pub struct Recorded {
    child: AnyElement,
    entry: Entry,
    store: Rc<RefCell<Vec<Entry>>>,
    on: Option<(f32, Hsla)>,
}

impl IntoElement for Recorded {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Recorded {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let from = window.painted();
        match self.on {
            Some((t, color)) => {
                // Backwards: the dot lights, stretches to a line, and the line opens.
                let t = OUT - (t - ON_FROM).max(0.);
                let k = look(t, 1., 1.).row;
                window.with_warp(b, squash(b, k), 1., |window| self.child.paint(window, cx));
                glow(b, 2., t, color, window);
            }
            None => self.child.paint(window, cx),
        }
        self.entry.bounds = b;
        self.entry.view = window.content_mask().bounds;
        self.entry.painted = from..window.painted();
        self.store.borrow_mut().push(self.entry.clone());
    }
}

fn recorded(ws: &Workspace, side: Side, block: &std::path::Path, row: Option<String>, gap: f32, child: AnyElement) -> Recorded {
    let entry = Entry { side, block: block.display().to_string(), row, recent: false, bounds: Bounds::default(), view: Bounds::default(), gap, painted: 0..0 };
    Recorded { child, entry, store: ws.power.entries.clone(), on: None }
}

/// A group's header or one of its low rows.
pub fn part(ws: &Workspace, side: Side, block: &std::path::Path, gap: f32, child: impl IntoElement) -> AnyElement {
    recorded(ws, side, block, None, gap, child.into_any_element()).into_any_element()
}

/// A group's "Recently closed" row, `h` tall with its gap. The first tab to close brings it
/// up, in step with the closed row's gap closing, so what's below moves once.
pub fn recent(ws: &Workspace, side: Side, block: &std::path::Path, h: f32, gap: f32, child: impl IntoElement) -> AnyElement {
    let mut r = recorded(ws, side, block, None, gap, child.into_any_element());
    r.entry.recent = true;
    let key = block.display().to_string();
    let shown = ws.power.ghosts.borrow().iter().filter(|g| g.side == side && g.block == key && !g.recent).map(|g| g.closed().clamp(0., 1.)).reduce(f32::min);
    match shown {
        Some(k) if k < 1. => div().w_full().flex_none().h(px(h * k)).opacity(k).overflow_hidden().child(r).into_any_element(),
        _ => r.into_any_element(),
    }
}

/// A tab's row, `h` tall plus the `gap` above it.
pub fn row(ws: &Workspace, side: Side, block: &std::path::Path, id: &str, h: f32, gap: f32, child: AnyElement) -> AnyElement {
    let mut r = recorded(ws, side, block, Some(id.to_string()), gap, child);
    let Some(t) = ws.power.on.iter().find(|(i, _)| i == id).map(|(_, at)| ms(*at)).filter(|t| *t < SETTLED - SHIFT) else {
        return r.into_any_element();
    };
    if t < ON_DONE {
        r.on = Some((t, glow_color(ws)));
    }
    div().w_full().flex_none().flex().flex_col().h(px((h + gap) * spring(t))).child(r).into_any_element()
}

/// The gaps to put in a group: those after its header (None) or after a row.
pub struct Gaps(Vec<(Option<String>, Rc<Ghost>)>);

impl Gaps {
    pub fn take(&mut self, after: Option<&str>) -> Vec<AnyElement> {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.0).into_iter().partition(|(a, _)| a.as_deref() == after);
        self.0 = rest;
        mine.iter().map(|(_, g)| g.gap()).collect()
    }
}

impl Power {
    /// A new frame: what was painted before no longer counts, and finished rows are let go.
    pub fn begin_frame(&mut self) {
        self.entries.borrow_mut().clear();
        self.ghosts.get_mut().retain(|g| {
            g.at.set(None);
            !g.done()
        });
        self.on.retain(|(_, at)| ms(*at) < SETTLED - SHIFT);
    }

    /// Rows are still moving, so where they are now isn't where they'll be.
    pub fn moving(&self) -> bool {
        !self.ghosts.borrow().is_empty() || !self.on.is_empty()
    }

    /// Tab `id`'s row is still switching on: there's no row yet for the outline to go around.
    pub fn switching_on(&self, id: &str) -> bool {
        self.on.iter().any(|(i, at)| i == id && ms(*at) < ON_DONE)
    }

    fn sorted(&self, side: Side) -> Vec<Rc<Ghost>> {
        let mut v: Vec<_> = self.ghosts.borrow().iter().filter(|g| g.side == side).cloned().collect();
        v.sort_by(|a, b| a.y.total_cmp(&b.y));
        v
    }

    /// The gaps in a group that's still there, given the rows it shows.
    pub fn gaps(&self, side: Side, block: &std::path::Path, rows: &[&str]) -> Gaps {
        if self.ghosts.borrow().is_empty() {
            return Gaps(Vec::new());
        }
        let block = block.display().to_string();
        Gaps(
            self.sorted(side)
                .into_iter()
                .filter(|g| g.block == block)
                .map(|g| (g.after.iter().find(|a| rows.contains(&a.as_str())).cloned(), g))
                .collect(),
        )
    }

    /// Groups that went with their last tab, below group `after` (None: at the top of the
    /// list). `blocks` are the groups still there, `space` the list's gap between them.
    pub fn gone_blocks(&self, side: Side, after: Option<&std::path::Path>, blocks: &[String], space: f32) -> Option<AnyElement> {
        if self.ghosts.borrow().is_empty() {
            return None;
        }
        let after = after.map(|p| p.display().to_string());
        let mine: Vec<_> = self
            .sorted(side)
            .into_iter()
            .filter(|g| !blocks.contains(&g.block))
            .filter(|g| g.after_blocks.iter().find(|b| blocks.contains(b)) == after.as_ref())
            .collect();
        let last = mine.iter().map(|g| g.closed()).reduce(f32::min)?;
        // The space around it closes along with it.
        Some(div().w_full().flex_none().flex().flex_col().mb(px(-space * last)).children(mine.iter().map(|g| g.gap())).into_any_element())
    }

    /// Tab `id` is about to close: keep a picture of its row. `gone` says whether its group is
    /// going with it.
    fn switch_off(&self, id: &str, gone: impl Fn(&str) -> bool, window: &Window) {
        let entries = self.entries.borrow();
        let now = Instant::now();
        let mut ghosts = self.ghosts.borrow_mut();
        for side in [Side::Full, Side::Rail] {
            let on_side: Vec<&Entry> = entries.iter().filter(|e| e.side == side).collect();
            let Some(pos) = on_side.iter().position(|e| e.row.as_deref() == Some(id)) else { continue };
            let e = on_side[pos];
            // Closed together: one after another, not all at once.
            let start = ghosts
                .iter()
                .filter(|g| g.side == side)
                .map(|g| g.start)
                .max()
                .map(|s| (s + STEP).min(now + STEP * BURST))
                .filter(|s| *s > now)
                .unwrap_or(now);
            let mut after_blocks: Vec<String> = Vec::new();
            for b in on_side[..pos].iter().rev().map(|x| &x.block) {
                if b != &e.block && !after_blocks.contains(b) {
                    after_blocks.push(b.clone());
                }
            }
            let mut add = |at: usize| {
                let e = on_side[at];
                // Scrolled out of view: nothing to show, so nothing plays.
                if !e.view.intersects(&e.bounds) {
                    return;
                }
                ghosts.push(Rc::new(Ghost {
                    side,
                    block: e.block.clone(),
                    after: on_side[..at].iter().rev().filter(|x| x.block == e.block).filter_map(|x| x.row.clone()).collect(),
                    after_blocks: after_blocks.clone(),
                    y: f32::from(e.bounds.origin.y),
                    picture: window.picture(e.painted.clone()),
                    from: e.bounds,
                    gap: e.gap,
                    recent: on_side.iter().any(|x| x.block == e.block && x.recent),
                    start,
                    at: Cell::new(None),
                }));
            };
            if gone(&e.block) {
                // Its header and low rows go too.
                for (i, x) in on_side.iter().enumerate() {
                    if x.block == e.block && (i == pos || x.row.is_none()) {
                        add(i);
                    }
                }
            } else {
                add(pos);
            }
        }
    }

    /// The toast's opacity and how far below its place it is, or None while it waits for the
    /// row to go.
    pub fn toast_look(&self, shown: Instant, stays: Duration) -> Option<(f32, f32)> {
        if crate::platform::reduce_motion() {
            return Some((1., 0.));
        }
        let left = stays.saturating_sub(shown.elapsed()).as_secs_f32() * 1000.;
        let out = TOAST_OUT.as_secs_f32() * 1000.;
        if left < out {
            let x = 1. - left / out;
            return Some((1. - x, 8. * x));
        }
        let t = self.toast.map_or(f32::MAX, ms);
        if t < 0.1 {
            return None;
        }
        let x = bezier(0.2, 0.9, 0.3, 1.35, t / TOAST_IN);
        Some((x.min(1.), 14. * (1. - x)))
    }

    fn animating(&self, toast: Option<Instant>, stays: Duration) -> bool {
        if self.moving() {
            return true;
        }
        let Some(at) = toast else { return false };
        !crate::platform::reduce_motion() && (self.toast.is_some_and(|t| ms(t) < TOAST_IN) || at.elapsed() + TOAST_OUT >= stays)
    }
}

impl Workspace {
    /// Called just before the tab at `ix` goes, whatever closes it.
    pub(crate) fn power_off(&mut self, ix: usize, window: &Window) {
        let t = &self.tabs[ix];
        let id = t.id.clone();
        if self.hover_row.as_deref() == Some(id.as_str()) {
            self.power.rehover.set(true);
        }
        // The groups that will show once it's gone (the empty key is the pinned tabs).
        let mut left: Vec<String> = self.sidebar_groups().into_iter().filter(|(_, v)| v.iter().any(|&i| i != ix)).map(|(k, _)| k.display().to_string()).collect();
        if self.sidebar_pins().iter().any(|&i| i != ix) {
            left.push(String::new());
        }
        self.power.switch_off(&id, |b| !left.iter().any(|l| l == b), window);
    }

    /// Undo brought these tabs back: their rows switch on.
    pub(crate) fn power_on(&mut self, ids: Vec<String>) {
        if crate::platform::reduce_motion() {
            return;
        }
        self.power.ghosts.get_mut().clear();
        let now = Instant::now();
        self.power.on = ids.into_iter().enumerate().map(|(i, id)| (id, now + STEP * (i as u32).min(BURST))).collect();
    }

    /// The toast is about to show: it rises once the row has gone, unless it's already up.
    pub(crate) fn toast_rises(&mut self) {
        if self.close_toast.is_none() {
            let wait = if self.power.ghosts.get_mut().is_empty() { 0. } else { TOAST_AFTER };
            self.power.toast = Some(Instant::now() + Duration::from_millis(wait as u64));
        }
    }
}

/// Over the list: the rows switching off, painted where their gaps are.
pub fn overlay(ws: &Workspace, side: Side) -> Option<AnyElement> {
    let ghosts = ws.power.sorted(side);
    if ghosts.is_empty() {
        return None;
    }
    let color = glow_color(ws);
    Some(
        gpui::canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                    for g in &ghosts {
                        g.paint(color, window);
                    }
                })
            },
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

/// Last in the window: asks for the next frame while something moves, and gives the × to the
/// row that slid under a pointer that hasn't moved, so it can keep clicking.
pub fn tick(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let p = &ws.power;
    let animating = p.animating(ws.close_toast.as_ref().map(|(_, at)| *at), crate::close::TOAST);
    let entries = p.entries.clone();
    // Once the rows are nearly in place.
    let settle = p.rehover.get() && p.ghosts.borrow().iter().all(|g| g.closed() > 0.9 || crate::platform::reduce_motion() && g.done());
    let given = p.hovered.borrow().clone();
    let me = cx.entity().downgrade();
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if animating {
                window.request_animation_frame();
            }
            let row_at = |entries: &[Entry], at: gpui::Point<Pixels>| {
                entries.iter().find(|e| e.side == Side::Full && e.row.is_some() && e.bounds.contains(&at) && e.view.contains(&at)).and_then(|e| e.row.clone())
            };
            if settle {
                let under = row_at(&entries.borrow(), window.mouse_position());
                let me = me.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = me.update(cx, |ws, cx| {
                        ws.power.rehover.set(false);
                        *ws.power.hovered.borrow_mut() = under.clone();
                        ws.hover_row = under;
                        cx.notify();
                    });
                });
            }
            if let Some(id) = given {
                // GPUI doesn't know that row is hovered, so it won't say when the pointer leaves.
                window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let away = row_at(&entries.borrow(), ev.position).as_ref() != Some(&id);
                    let _ = me.update(cx, |ws, cx| {
                        ws.power.hovered.borrow_mut().take();
                        if away && ws.hover_row.as_ref() == Some(&id) {
                            ws.hover_row = None;
                            cx.notify();
                        }
                    });
                });
            }
        },
    )
    .absolute()
    .size(px(0.))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_squashes_to_a_line_then_a_dot_then_nothing() {
        let l = look(0., 280., 44.);
        assert_eq!((l.row, l.glow), (1., 0.));
        let l = look(LINE, 280., 44.);
        assert_eq!((l.row, l.w, l.h, l.glow), (0., 280., 2., 1.));
        let l = look(DOT, 280., 44.);
        assert_eq!((l.w, l.h), (5., 3.));
        assert_eq!(look(OUT, 280., 44.).glow, 0.);
        assert_eq!(look(5000., 280., 44.).glow, 0.);
    }

    #[test]
    fn the_gap_closes_with_a_small_overshoot_and_settles() {
        assert_eq!(spring(-10.), 0.);
        assert_eq!(spring(SETTLED), 1.);
        let top = (0..56).map(|i| spring(i as f32 * 10.)).fold(0., f32::max);
        assert!(top > 1.02 && top < 1.12, "{top}");
        // No jump when it stops.
        assert!((spring(SETTLED - SHIFT - 1.) - 1.).abs() < 0.02);
    }

    #[test]
    fn eases_run_from_0_to_1() {
        assert!(ease_in(0.).abs() < 0.001 && (ease_in(1.) - 1.).abs() < 0.001);
        assert!(ease_in(0.5) < 0.3);
    }
}
