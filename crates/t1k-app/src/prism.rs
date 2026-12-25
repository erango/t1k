//! The Prism design (`interface.design = "prism"`, canvas "T1K in Apple's design language"):
//! the terminal fills the window, and the sidebar and toolbar float over it as glass. Only the
//! window's frame differs from Phosphor; everything inside is shared and takes its corners and
//! colors from `UiColors` (`r`, `cap`, `prism_ui`).
//!
//! The toolbar keeps a band of its own above the terminal, in the terminal's color: glass over
//! the first rows would hide what a full-screen program draws there.

use gpui::{div, prelude::*, px, Context, Div, FontWeight, MouseButton, Stateful};
use t1k_themes::UiColors;

use crate::rail::{Shown, RAIL_W};
use crate::workspace::Workspace;

/// Between the glass and the window's edges.
pub const INSET: f32 = 8.;
/// The sidebar's corners: the window's own, less the inset, would be too tight for its size.
pub const RADIUS: f32 = 18.;
/// The band the toolbar floats in.
pub const BAR_H: f32 = 60.;
/// The toolbar's capsules.
pub const CAPSULE_H: f32 = 36.;
/// From the window's top to the capsules.
pub const CAPSULE_TOP: f32 = 10.;
/// The sidebar's title row, inside its glass: its middle is the window buttons'.
pub const HEAD_H: f32 = 48.;
/// The right-hand pane: what it opens at (with 13 pt text), and its narrowest.
pub const PANE_W: f32 = 300.;
pub const PANE_MIN: f32 = 280.;
/// Where the rail starts: under the window buttons, which are wider than it is.
const RAIL_TOP: f32 = 54.;
/// Where things beside the window buttons start.
const LIGHTS_END: f32 = 88.;

impl Workspace {
    pub fn prism(&self) -> bool {
        self.config.interface.prism()
    }

    /// The theme's interface colors, in the chosen design.
    pub(crate) fn ui_for(&self, t: &t1k_themes::Theme) -> UiColors {
        crate::round_icons::set(self.prism());
        if !self.prism() {
            return t.ui();
        }
        let c = &self.config.interface;
        UiColors { zoom: c.zoom(), air: c.air(), ..t.prism_ui() }
    }

    /// From the window's left edge to the sidebar's.
    pub fn sidebar_x(&self) -> f32 {
        if self.prism() { INSET } else { 0. }
    }

    /// Where the terminal starts.
    pub fn content_x(&self) -> f32 {
        match self.sidebar_shown() {
            Shown::Full(w) => self.sidebar_x() + w,
            Shown::Rail => self.sidebar_x() + RAIL_W,
            Shown::Hidden => 0.,
        }
    }

    /// The window buttons' place in the chosen design.
    pub fn lights_at(&self) -> gpui::Point<gpui::Pixels> {
        if self.prism() { gpui::point(px(24.), px(25.)) } else { gpui::point(px(12.), px(15.)) }
    }

    /// Height of the right-hand panel's title row. In Prism the toolbar's last capsule floats
    /// over its right end.
    pub fn panel_bar_h(&self) -> f32 {
        self.bar_h()
    }

    /// Room the panel's title row leaves for that capsule.
    pub fn panel_bar_end(&self) -> f32 {
        if self.prism() { TRAILING_W + 12. + 8. } else { 10. }
    }

    /// Height of the band at the top of the terminal side.
    pub fn bar_h(&self) -> f32 {
        if self.prism() { BAR_H } else { 44. }
    }
}

/// Times and counts beside interface text: the system font in Prism, as the canvas has them.
pub fn num_font(ui: UiColors) -> &'static str {
    if ui.prism { ".SystemUIFont" } else { "JetBrains Mono" }
}

/// Glass: a lit slab over the content. A hairline rim that's brighter along the top, a dark
/// line hugging it, and a wide soft shadow below (the canvas's 0 8 28; GPUI's blur is CSS's
/// halved). `radius` is for the highlight, which follows the corners.
pub fn lit<E: Styled + ParentElement>(d: E, ws: &Workspace, radius: f32) -> E {
    let (ui, dark) = (ws.ui, ws.theme.is_dark());
    let d = d.rounded(px(radius)).bg(ws.side_bg()).border_color(ui.sidebar_edge);
    if ws.theme.is_high_contrast() {
        return d.border_1();
    }
    let shadow = |y: f32, blur: f32, spread: f32, a: f32| gpui::BoxShadow {
        color: gpui::black().opacity(a),
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    };
    d.border(px(0.5))
        .shadow(vec![shadow(8., 14., 0., 0.2), shadow(0., 0., 0.5, if dark { 0.5 } else { 0.14 })])
        .child(div().absolute().inset_0().rounded(px(radius)).border_t_1().border_color(ui.sidebar_edge))
}

/// A capsule in the toolbar.
pub fn capsule(ws: &Workspace) -> Div {
    lit(div().relative(), ws, CAPSULE_H / 2.).flex_none().h(px(CAPSULE_H)).flex().items_center()
}

/// The last capsule: three buttons and its ends.
const TRAILING_W: f32 = 3. * 36. + 8.;

/// An icon button inside a capsule.
pub fn button(id: &'static str, ui: UiColors) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .relative()
        .min_w(px(36.))
        .h(px(28.))
        .rounded(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |d| d.bg(ui.sidebar_selected))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The floating rail or sidebar over the terminal's color. In the row it takes the glass's
/// width and the gap before it; the glass itself is drawn over everything, so its shadow
/// falls on the terminal.
pub fn placeholder(ws: &Workspace) -> impl IntoElement {
    div()
        .w(px(ws.content_x()))
        .h_full()
        .flex_none()
        .when(ws.translucent(), |d| d.bg(ws.term_bg()))
        .child(
            // Above the rail: the window buttons, and a place to drag the window by.
            div().h(px(BAR_H)).w_full().on_mouse_down(MouseButton::Left, drag_window),
        )
}

/// The right-hand panel's frame (outputs, context, PRs, the file viewer). In Prism it's content
/// like the terminal beside it: flush with the window's edges, no glass, one hairline.
pub fn side_panel(d: Stateful<Div>, ws: &Workspace, width: f32) -> Stateful<Div> {
    let d = d.w(px(width)).flex_none().h_full().bg(ws.ui.bg_panel.opacity(ws.config.window.alpha()));
    if !ws.prism() {
        return d;
    }
    d.border_l_1().border_color(ws.ui.text_primary.opacity(if ws.theme.is_high_contrast() { 0.7 } else { 0.14 }))
}

pub fn drag_window(ev: &gpui::MouseDownEvent, window: &mut gpui::Window, _: &mut gpui::App) {
    if ev.click_count == 2 {
        window.zoom_window();
    } else {
        window.start_window_move();
    }
}

/// Puts the sidebar or the rail in its place.
pub fn float(d: Stateful<Div>, ws: &Workspace, width: f32, rail: bool) -> Stateful<Div> {
    lit(d.absolute(), ws, RADIUS)
        .left(px(INSET))
        .top(px(if rail { RAIL_TOP } else { INSET }))
        .bottom(px(INSET))
        .w(px(width))
        .occlude()
}

/// The toolbar's left end: past the window buttons when they aren't on the sidebar.
pub fn bar_left(ws: &Workspace) -> f32 {
    match ws.sidebar_shown() {
        Shown::Full(_) => 12.,
        Shown::Rail => LIGHTS_END - RAIL_W - INSET,
        Shown::Hidden => LIGHTS_END,
    }
}

/// Back and forward, and with the sidebar folded away the button that brings it back, with how
/// many tabs need you.
pub fn leading(ws: &Workspace, cx: &mut Context<Workspace>) -> Vec<Div> {
    let ui = ws.ui;
    let mut out = Vec::new();
    if !matches!(ws.sidebar_shown(), Shown::Full(_)) {
        // The rail has the count on it already.
        let needs = if ws.sidebar_shown() == Shown::Hidden { ws.needs_queue().len() } else { 0 };
        out.push(
            capsule(ws)
                .child(
                    button("show-sidebar", ui)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleSidebar), cx))
                        .tooltip(crate::tooltip::text(ui, format!("Show sidebar  {}", crate::keymap::display_for(&crate::actions::ToggleSidebar, &ws.config.keys))))
                        .child(crate::icons::window_split(ui.text_primary, 5.8)),
                )
                .when(needs > 0, |d| {
                    d.child(
                        button("bar-needs", ui)
                            .min_w(px(28.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.status_needs)
                            .tooltip(crate::tooltip::text(ui, "Next tab that needs you  ⌘J"))
                            .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::actions::JumpToNeeds), cx))
                            .child(needs.to_string()),
                    )
                }),
        );
    }
    let nav = |back: bool, cx: &mut Context<Workspace>| {
        let enabled = ws.can_navigate(back);
        button(if back { "nav-back" } else { "nav-forward" }, ui)
            .when(enabled, |d| d.on_click(cx.listener(move |this, _, window, cx| this.navigate(back, window, cx))))
            .child(crate::icons::chevron_at(if enabled { ui.text_primary } else { ui.text_disabled }, back, 16.))
    };
    out.push(capsule(ws).child(nav(true, cx)).child(nav(false, cx)));
    out
}

/// The last capsule, over the right-hand pane when it's open.
pub fn over_pane(ws: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let outputs = ws.tabs.get(ws.active).map(|t| t.outputs_count()).unwrap_or(0);
    div().absolute().top(px(CAPSULE_TOP)).right(px(12.)).child(trailing(ws, outputs, ws.outputs_new(ws.active), cx))
}

/// New tab, split and the right-hand panel.
pub fn trailing(ws: &Workspace, outputs: usize, fresh: bool, cx: &mut Context<Workspace>) -> Div {
    let ui = ws.ui;
    let open = (ws.panel.open || ws.viewer.is_some()) && !ws.overview_page();
    let keys = &ws.config.keys;
    capsule(ws)
        .px(px(4.))
        .child(
            button("new-tab", ui)
                .on_click(cx.listener(|this, _, window, cx| {
                    let cwd = this.tabs.get(this.active).and_then(|t| t.cwd.clone());
                    let anchor = (!this.tabs.is_empty()).then_some(this.active);
                    this.open_tab(cwd, None, window, cx);
                    this.place_new_tab(this.active, anchor);
                }))
                .tooltip(crate::tooltip::text(ui, "New tab  ⌘T"))
                .child(crate::icons::plus_at(ui.text_primary, 16.)),
        )
        .child(
            button("split", ui)
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.overview_page() {
                        this.close_overlay(window, cx);
                    }
                    window.dispatch_action(Box::new(crate::actions::SplitRight), cx)
                }))
                .tooltip(crate::tooltip::text(ui, format!("Split right  {}", crate::keymap::display_for(&crate::actions::SplitRight, keys))))
                .child(crate::icons::window_split(ui.text_primary, 8.3)),
        )
        .child(
            button("outputs-toggle", ui)
                .when(open, |d| d.bg(ui.sidebar_selected))
                .on_click(cx.listener(|this, _, window, cx| {
                    // From the overview: back to the tab, with its pane.
                    if this.overview_page() {
                        this.close_overlay(window, cx);
                        if this.panel.open {
                            return;
                        }
                    }
                    this.toggle_outputs(cx)
                }))
                .tooltip(crate::tooltip::text(ui, if outputs == 0 { "Outputs, none yet".to_string() } else { format!("Outputs, {outputs}") }))
                .child(crate::round_icons::draw("inspector", if open { ui.accent } else { ui.text_primary }, 18.))
                // Something new in it; how many is in the tooltip.
                .when(fresh && !open, |d| d.child(div().absolute().top(px(3.)).right(px(5.)).size(px(6.)).rounded_full().bg(ui.accent))),
        )
}
