//! The Prism design (`interface.design = "prism"`, canvas "T1K in Apple's design language"):
//! the terminal fills the window, and the sidebar and toolbar float over it as glass. Only the
//! window's frame differs from Phosphor; everything inside is shared and takes its corners and
//! colors from `UiColors` (`r`, `cap`, `prism_ui`).
//!
//! The toolbar keeps a band of its own above the terminal, in the terminal's color: glass over
//! the first rows would hide what a full-screen program draws there.

use gpui::{div, prelude::*, px, Context, Div, FontWeight, MouseButton, Stateful};
use t1k_themes::UiColors;

use crate::overlay::Overlay;
use crate::rail::{Shown, RAIL_W};
use crate::workspace::Workspace;

/// Between the glass and the window's edges.
pub const INSET: f32 = 8.;
/// The sidebar's corners: the window's own, less the inset, would be too tight for its size.
pub const RADIUS: f32 = 16.;
/// The band the toolbar floats in; its middle is the sidebar title row's and the window buttons'.
pub const BAR_H: f32 = 60.;
/// The toolbar's capsules.
pub const CAPSULE_H: f32 = 34.;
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
        if self.prism() { t.prism_ui() } else { t.ui() }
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
        if self.prism() { gpui::point(px(22.), px(23.)) } else { gpui::point(px(12.), px(15.)) }
    }

    /// Height of the title row inside the right-hand panel: in Prism its middle is the
    /// toolbar's, past the panel's inset and rim.
    pub fn panel_bar_h(&self) -> f32 {
        if self.prism() { BAR_H - 2. * (INSET + 1.) } else { 44. }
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

/// Glass: the lifted surface, its rim and the shadow it casts on what's under it.
pub fn glass(d: Div, ws: &Workspace) -> Div {
    let ui = ws.ui;
    d.bg(ws.side_bg()).border_1().border_color(ui.sidebar_edge).shadow(vec![gpui::BoxShadow {
        // Small enough to end inside the toolbar's band: the terminal below would cut it off.
        color: gpui::black().opacity(if ws.theme.is_dark() { 0.28 } else { 0.1 }),
        offset: gpui::point(px(0.), px(1.)),
        blur_radius: px(4.),
        spread_radius: px(0.),
    }])
}

/// A capsule in the toolbar.
pub fn capsule(ws: &Workspace) -> Div {
    glass(div(), ws).flex_none().h(px(CAPSULE_H)).rounded(px(CAPSULE_H / 2.)).flex().items_center().px(px(3.))
}

/// An icon button inside a capsule.
pub fn button(id: &'static str, ui: UiColors) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .min_w(px(32.))
        .h(px(26.))
        .px(px(6.))
        .rounded(px(13.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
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

/// The right-hand panel's frame (outputs, context, PRs, the file viewer), `width` from the
/// window's edge: in Prism it floats as the sidebar does.
pub fn side_panel(d: Stateful<Div>, ws: &Workspace, width: f32) -> Stateful<Div> {
    if ws.prism() {
        // What scrolls ends above the round corners.
        floating_glass(d, ws).w(px(width - INSET)).h_full().pb(px(6.))
    } else {
        d.w(px(width)).flex_none().h_full().bg(ws.ui.bg_panel.opacity(ws.config.window.alpha()))
    }
}

/// Holds the floating right-hand panel off the window's edges, on the terminal's color.
pub fn panel_place(ws: &Workspace, panel: gpui::AnyElement) -> gpui::AnyElement {
    if !ws.prism() {
        return panel;
    }
    div().flex_none().h_full().py(px(INSET)).pr(px(INSET)).when(ws.translucent(), |d| d.bg(ws.term_bg())).child(panel).into_any_element()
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
    floating_glass(d.absolute(), ws)
        .left(px(INSET))
        .top(px(if rail { RAIL_TOP } else { INSET }))
        .bottom(px(INSET))
        .w(px(width))
        .occlude()
}

/// The sidebar's and the right-hand panel's surface.
fn floating_glass(d: Stateful<Div>, ws: &Workspace) -> Stateful<Div> {
    d.rounded(px(RADIUS)).bg(ws.side_bg()).border_1().border_color(ws.ui.sidebar_edge).shadow(vec![gpui::BoxShadow {
        // The canvas's 0 8 28, lighter (GPUI's blur is CSS's halved): only 8 pt of it shows
        // beside the window's edge, where a strong one reads as a grey frame.
        color: gpui::black().opacity(if ws.theme.is_dark() { 0.28 } else { 0.07 }),
        offset: gpui::point(px(0.), px(4.)),
        blur_radius: px(12.),
        spread_radius: px(0.),
    }])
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
                            .min_w(px(24.))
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

/// New tab, split, the right-hand panel and the ⋯ menu.
pub fn trailing(ws: &Workspace, outputs: usize, fresh: bool, cx: &mut Context<Workspace>) -> Div {
    let ui = ws.ui;
    let open = ws.panel.open;
    let keys = &ws.config.keys;
    capsule(ws)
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
                .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::actions::SplitRight), cx))
                .tooltip(crate::tooltip::text(ui, format!("Split right  {}", crate::keymap::display_for(&crate::actions::SplitRight, keys))))
                .child(crate::icons::window_split(ui.text_primary, 8.3)),
        )
        .child(
            button("outputs-toggle", ui)
                .when(open, |d| d.bg(ui.sidebar_selected))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_outputs(cx)))
                .tooltip(crate::tooltip::text(ui, if outputs == 0 { "Outputs · none yet".to_string() } else { format!("Outputs · {outputs}") }))
                .child(crate::icons::tray(if open { ui.accent } else if outputs == 0 { ui.text_tertiary } else { ui.text_primary }))
                .when(outputs > 0, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(if fresh || open { ui.accent } else { ui.text_secondary })
                            .font_weight(if fresh { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .child(outputs.to_string()),
                    )
                }),
        )
        .child(
            button("more", ui)
                .text_size(px(16.))
                .text_color(ui.text_secondary)
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                    let p = ev.position();
                    this.open_overlay(Overlay::MoreMenu { at: gpui::point(p.x - px(220.), p.y + px(20.)) }, window, cx);
                }))
                .child("⋯"),
        )
}
