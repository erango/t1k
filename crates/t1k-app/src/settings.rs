//! Settings (⌘,). Every control writes `config.toml` in place; the config watcher applies it,
//! so the file and the UI never disagree.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Hsla, SharedString, Window};
use t1k_themes::UiColors;

use crate::config;
use crate::overlay::Overlay;
use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Appearance,
    Interface,
    Tabs,
    Terminal,
    Agents,
    Keybindings,
    Quick,
    Triggers,
    Access,
    Advanced,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Appearance,
        Section::Interface,
        Section::Tabs,
        Section::Terminal,
        Section::Agents,
        Section::Keybindings,
        Section::Quick,
        Section::Triggers,
        Section::Access,
        Section::Advanced,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Interface => "Interface",
            Section::Tabs => "Tabs & Links",
            Section::Terminal => "Terminal",
            Section::Agents => "Agents",
            Section::Keybindings => "Keybindings",
            Section::Quick => "Quick terminal",
            Section::Triggers => "Triggers",
            Section::Access => "Notifications & access",
            Section::Advanced => "Advanced",
        }
    }
}

/// One setting: where it lives, what it's called (and what else people might search for),
/// its config key, and its control.
struct Entry {
    section: Section,
    group: &'static str,
    label: &'static str,
    desc: &'static str,
    key: &'static str,
    synonyms: &'static str,
    control: AnyElement,
}

impl Entry {
    fn matches(&self, q: &str) -> bool {
        let q = q.to_lowercase();
        q.split_whitespace().all(|w| {
            [self.label, self.desc, self.key, self.synonyms, self.section.label()].iter().any(|f| f.to_lowercase().contains(w))
        })
    }
}

fn set<V: Into<toml_edit::Value>>(keys: &'static [&'static str], v: V) {
    config::set_value(keys, v.into());
}

/// A setting row: label and description. The config key isn't shown (search still finds it).
fn row(ui: UiColors, e: Entry, n: usize) -> impl IntoElement {
    let gid = SharedString::from(format!("setting-{n}"));
    // Design's tiles name themselves.
    if e.label.is_empty() {
        return div().id(gid).p(px(18.)).child(e.control);
    }
    div()
        .id(gid.clone())
        .group(gid.clone())
        .min_h(px(48.))
        .px(px(14.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(16.))
        .border_b_1()
        .border_color(ui.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.)).text_color(ui.text_primary).child(e.label))
                .when(!e.desc.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(ui.text_tertiary).child(e.desc))),
        )
        .child(div().flex_none().child(e.control))
}

/// A card of rows under a small group label.
fn card(ui: UiColors, label: &str, rows: Vec<AnyElement>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .when(!label.is_empty(), |d| {
            d.child(if ui.prism {
                div().px(px(16.)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(label.to_string())
            } else {
                div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_tertiary).child(label.to_uppercase())
            })
        })
        .child(div().rounded(ui.r(9.)).bg(ui.bg_card).when(!ui.prism, |d| d.border_1().border_color(ui.border)).overflow_hidden().flex().flex_col().children({
            // The hover fill follows the card's rounded corners on its first and last rows:
            // clipping is square, so a square fill would poke out at the corners.
            let n = rows.len();
            let key = label.to_string();
            rows.into_iter().enumerate().map(move |(i, r)| {
                div()
                    .id(SharedString::from(format!("card-{key}-{i}")))
                    .when(i == 0, |d| d.rounded_t(ui.r(8.)))
                    .when(i + 1 == n, |d| d.rounded_b(ui.r(8.)))
                    // The card's own edge ends the last row: cover its hairline.
                    .when(ui.prism && i + 1 == n, |d| d.mb(px(-1.)))
                    .hover(move |d| d.bg(ui.bg_hover))
                    .child(r)
            })
        }))
}

pub(crate) fn pill(ui: UiColors, id: String, label: String, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .px(px(if ui.prism { 13. } else { 10. }))
        .h(px(26.))
        .rounded(ui.cap(6., 26.))
        .flex()
        .items_center()
        .text_size(px(12.))
        // The chosen one is filled with the accent, so it's clear at a glance which is on.
        .when(on, |d| d.bg(ui.accent).text_color(ui.on_accent).font_weight(FontWeight::MEDIUM))
        .when(!on, |d| d.bg(ui.bg_control).text_color(ui.text_secondary).hover(move |d| d.bg(ui.accent.opacity(0.18))))
        .child(label)
}

pub(crate) fn toggle(ui: UiColors, id: &'static str, on: bool, keys: &'static [&'static str], cx: &mut Context<Workspace>) -> impl IntoElement {
    switch(ui, id, on).on_click(cx.listener(move |_, _, _, _| set(keys, !on)))
}

/// The switch itself, for a click that does more than write one key.
pub(crate) fn switch(ui: UiColors, id: impl Into<gpui::ElementId>, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .map(|d| if ui.prism { d.w(px(38.)).h(px(22.)) } else { d.w(px(36.)).h(px(20.)) })
        .rounded_full()
        .p(px(2.))
        .flex()
        .cursor_pointer()
        .when(on, |d| d.justify_end())
        .bg(if on { ui.accent } else { ui.bg_control })
        .child(div().size(px(if ui.prism { 18. } else { 16. })).rounded_full().bg(gpui::white()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn stepper(
    ui: UiColors,
    id: &'static str,
    value: f64,
    step: f64,
    (min, max): (f64, f64),
    keys: &'static [&'static str],
    fmt: fn(f64) -> String,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let btn = |suffix: &str, label: &str, next: f64| {
        let next = (next.clamp(min, max) * 100.).round() / 100.;
        div()
            .id(SharedString::from(format!("{id}-{suffix}")))
            .size(px(26.))
            .rounded(ui.cap(6., 26.))
            .flex()
            .items_center()
            .justify_center()
            .bg(ui.bg_control)
            .text_color(ui.text_primary)
            .hover(move |d| d.bg(ui.accent.opacity(0.18)))
            .on_click(cx.listener(move |_, _, _, _| {
                // Keep integers as integers in the file.
                if next.fract() == 0. && step.fract() == 0. {
                    set(keys, next as i64);
                } else {
                    set(keys, next);
                }
            }))
            .child(label.to_string())
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(btn("dec", "−", value - step))
        .child(div().w(px(56.)).text_center().text_size(px(13.)).text_color(ui.text_primary).child(fmt(value)))
        .child(btn("inc", "+", value + step))
}

/// A theme drawn small in its own colors: prompt chevron, two text bars, the 8 ANSI colors.
fn theme_preview(t: &t1k_themes::Theme) -> gpui::Div {
    let c = |v: u32| -> Hsla { gpui::rgb(v).into() };
    // ANSI 0 is often the background itself; start at 1 then so every dot shows.
    let first = if t.ansi[0] == t.bg { 1 } else { 0 };
    div()
        .w(px(132.))
        .h(px(64.))
        .rounded(px(7.))
        .bg(c(t.bg))
        .border_1()
        .border_color(gpui::hsla(0., 0., 0.5, 0.28))
        .px(px(10.))
        .py(px(9.))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(div().text_size(px(9.)).line_height(px(9.)).font_weight(FontWeight::BOLD).text_color(c(t.ansi[2])).child("❯"))
                        .child(div().w(px(22.)).h(px(2.5)).rounded(px(1.25)).bg(c(t.fg))),
                )
                .child(div().w(px(30.)).h(px(2.5)).rounded(px(1.25)).bg(c(t.fg).opacity(0.45))),
        )
        .child(div().flex().gap(px(4.)).children((first..first + 8).map(|i| div().size(px(4.5)).rounded_full().bg(c(t.ansi[i])))))
}

/// Settings › Appearance › Themes (canvas v3-w, B): a preview tile per slot that opens the
/// theme picker for it. System mode shows both; Dark or Light shows only its own. The slot
/// showing now has an accent ring.
fn theme_tiles(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let slots: Vec<bool> = match ws.config.appearance.as_str() {
        "dark" => vec![true],
        "light" => vec![false],
        _ => vec![true, false],
    };
    let showing_dark = ws.theme.is_dark();
    let tile = |dark: bool| {
        let t = ws.theme_slot(dark);
        let now = dark == showing_dark;
        let slot = if dark { "Dark" } else { "Light" };
        let gid = SharedString::from(format!("theme-tile-{slot}"));
        div()
            .id(gid.clone())
            .group(gid.clone())
            .w(px(144.))
            .p(px(6.))
            .rounded(ui.r(10.))
            .flex()
            .flex_col()
            .gap(px(7.))
            .cursor_pointer()
            .hover(move |d| d.bg(ui.bg_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_theme_picker_for(dark, window, cx);
                this.settings_return = Some(Section::Appearance);
            }))
            .child(
                div()
                    .relative()
                    .child(theme_preview(t))
                    .when(now, |d| d.child(div().absolute().top(px(-3.5)).left(px(-3.5)).right(px(-3.5)).bottom(px(-3.5)).rounded(px(10.5)).border(px(1.5)).border_color(ui.accent))),
            )
            .child(
                div()
                    .px(px(2.))
                    .flex()
                    .items_end()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().text_size(px(11.)).text_color(ui.text_tertiary).child(if now { if ui.prism { format!("{slot}, now") } else { format!("{slot} · now") } } else { slot.to_string() }))
                            .child(div().truncate().text_size(px(12.5)).text_color(ui.text_primary).child(t.name.to_string())),
                    )
                    .child(if ui.prism { crate::icons::mark(ui, "›", ui.text_tertiary, 14.) } else { div().text_size(px(14.)).text_color(ui.text_tertiary).group_hover(gid, move |s| s.text_color(ui.text_primary)).child("›") }),
            )
    };
    div().flex().gap(px(8.)).children(slots.into_iter().map(tile)).into_any_element()
}

/// Setup's Look step: the design as two choices (its preview frame draws the chosen one).
pub(crate) fn design_seg(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let choice = |v: &'static str, label: &str| {
        pill(ui, format!("setup-design-{v}"), label.into(), ws.prism() == (v == "prism")).on_click(cx.listener(move |this, _, window, cx| this.set_design(v, window, cx)))
    };
    div().flex().child(seg_box(ui).child(choice("phosphor", "Phosphor")).child(choice("prism", "Prism"))).into_any_element()
}

/// Settings › Appearance › Design: both designs drawn small in the
/// current theme. A click switches at once (config.toml's watcher would take a moment).
fn design_tiles(ws: &Workspace, w: f32, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let current = ws.prism();
    let tile = |prism: bool, name: &'static str, desc: &'static str| {
        let on = prism == current;
        div()
            .id(name)
            .w(px(w + 10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.set_design(if prism { "prism" } else { "phosphor" }, window, cx)))
            .child(
                div()
                    .p(px(3.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(if on { ui.accent } else { gpui::transparent_black() })
                    .when(!on, |d| d.hover(move |d| d.border_color(ui.border)))
                    .child(design_preview(ws.theme, prism, w)),
            )
            .child(
                div()
                    .px(px(5.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(name))
                    .child(div().text_size(px(12.)).text_color(ui.text_tertiary).child(desc)),
            )
    };
    div()
        .flex()
        .gap(px(24.))
        .child(tile(false, "Phosphor", "Edge to edge, with the tab joined to its terminal"))
        .child(tile(true, "Prism", "A glass sidebar and toolbar over the terminal"))
        .into_any_element()
}

/// A window drawn small in a design: sidebar with rows, title, a few lines of terminal.
pub(crate) fn design_preview(t: &t1k_themes::Theme, prism: bool, w: f32) -> gpui::Div {
    let u = if prism { t.prism_ui() } else { t.ui() };
    let k = w / 290.;
    let s = |v: f32| px(v * k);
    let bar = |bw: f32, bh: f32, c: Hsla| div().flex_none().w(s(bw)).h(s(bh)).rounded(s(bh / 2.)).bg(c);
    let lights = || div().flex().gap(s(3.)).children([0xff5f57u32, 0xfebc2e, 0x28c840].map(|c| div().size(s(5.)).rounded_full().bg(gpui::rgb(c))));
    let row = |i: usize, title: f32, sub: f32, dot: Option<Hsla>| {
        let selected = i == 1;
        div()
            .h(s(17.))
            .flex_none()
            .flex()
            .items_center()
            .gap(s(5.))
            .pl(s(5.))
            .pr(s(6.))
            .map(|d| match (prism, selected) {
                (true, _) => d.mx(s(4.)).rounded(s(5.)),
                (false, true) => d.ml(s(9.)).rounded_l(s(3.)),
                (false, false) => d.ml(s(6.)).mr(s(4.)),
            })
            .when(selected, |d| d.bg(u.sidebar_selected))
            .child(div().size(s(9.)).flex_none().rounded(s(2.5)).bg(if i % 3 == 2 { u.link.opacity(0.7) } else { gpui::rgb(0xc96a4b).into() }))
            .child(div().flex_1().flex().flex_col().gap(s(2.5)).child(bar(title, 3., if selected && prism { u.accent } else { u.text_primary })).child(bar(sub, 2., u.text_tertiary.opacity(0.7))))
            .children(dot.map(|c| div().size(s(4.)).flex_none().rounded_full().bg(c)))
    };
    let side = div()
        .absolute()
        .flex()
        .flex_col()
        .gap(s(2.))
        .bg(u.bg_sidebar)
        .map(|d| {
            if prism {
                d.left(s(5.)).top(s(5.)).bottom(s(5.)).w(s(78.)).rounded(s(10.)).border_1().border_color(u.sidebar_edge).shadow_md()
            } else {
                d.left_0().top_0().bottom_0().w(s(80.)).rounded_l(s(7.))
            }
        })
        .child(div().pl(s(7.)).pt(s(if prism { 7. } else { 6. })).pb(s(4.)).child(lights()))
        .child(div().mx(s(6.)).mb(s(5.)).h(s(9.)).flex_none().rounded(s(if prism { 4.5 } else { 2.5 })).bg(if prism { u.sidebar_hover } else { u.bg_raised }))
        .child(div().pl(s(8.)).pb(s(1.)).child(bar(26., 2.5, u.text_secondary)))
        .child(row(0, 34., 24., Some(u.status_needs)))
        .child(row(1, 38., 28., None))
        .child(row(2, 30., 34., None))
        .child(div().pl(s(8.)).pt(s(5.)).pb(s(1.)).child(bar(20., 2.5, u.text_secondary)))
        .child(row(3, 36., 20., None))
        .child(row(4, 26., 30., Some(u.accent)));
    let pill = |pw: f32| div().w(s(pw)).h(s(11.)).flex_none().rounded(s(5.5)).bg(u.bg_sidebar).border_1().border_color(u.sidebar_edge);
    let head = div()
        .absolute()
        .right_0()
        .flex()
        .items_center()
        .gap(s(5.))
        .map(|d| if prism { d.left(s(90.)).top(s(8.)).pr(s(7.)) } else { d.left(s(80.)).top_0().h(s(17.)).pl(s(7.)).pr(s(7.)).border_b_1().border_color(u.border) })
        .when(prism, |d| d.child(pill(20.)))
        .child(div().flex_1().flex().flex_col().gap(s(2.5)).child(bar(54., 3., u.text_primary)).when(prism, |d| d.child(bar(34., 2., u.text_tertiary))))
        .when(prism, |d| d.child(pill(24.)).child(pill(38.)))
        .when(!prism, |d| d.child(bar(18., 3., u.text_tertiary)));
    let (fg, green): (Hsla, Hsla) = (gpui::rgb(t.fg).into(), gpui::rgb(t.ansi[2]).into());
    let lines = [(130., fg.opacity(0.5)), (0., fg), (150., fg), (112., fg), (0., fg), (86., green), (134., fg.opacity(0.5)), (0., fg), (96., green), (120., fg.opacity(0.5))];
    div()
        .relative()
        .w(px(w))
        .h(px((w * 0.6).round()))
        .rounded(px(8.))
        .overflow_hidden()
        .bg(gpui::rgb(t.bg))
        .border_1()
        .border_color(gpui::hsla(0., 0., 0.5, 0.28))
        .child(div().absolute().left(s(if prism { 92. } else { 88. })).top(s(if prism { 32. } else { 26. })).flex().flex_col().gap(s(6.)).children(lines.map(|(lw, c)| bar(lw, 3., c))))
        .child(head)
        .child(side)
}

/// The icon tiles; the chosen one has an accent ring.
fn icon_picker(ui: UiColors, current: &str, cx: &mut Context<Workspace>) -> AnyElement {
    use std::sync::{Arc, LazyLock};
    static ICONS: LazyLock<Vec<(&'static str, &'static str, Arc<gpui::Image>)>> = LazyLock::new(|| {
        let img = |b: &'static [u8]| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, b.to_vec()));
        vec![
            ("face", "Face", img(include_bytes!("../../../resources/icon-256.png"))),
            ("prism", "Prism", img(crate::platform::dock_icon_png("prism", false).unwrap())),
            ("prompt", "Prompt", img(crate::platform::dock_icon_png("prompt", false).unwrap())),
            ("wordmark", "Wordmark", img(crate::platform::dock_icon_png("wordmark", false).unwrap())),
        ]
    });
    let mut row = div().flex().gap(px(10.));
    for (v, label, image) in ICONS.iter() {
        let on = current == *v;
        let v: &'static str = v;
        row = row.child(
            div()
                .id(SharedString::from(format!("icon-{v}")))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, _| set(&["interface", "app_icon"], v)))
                .child(
                    div()
                        .p(px(3.))
                        // Follows the icon's corners, which are the same in both designs.
                        .rounded(px(12.))
                        .border_2()
                        .border_color(if on { ui.accent } else { gpui::transparent_black() })
                        .child(gpui::img(image.clone()).size(px(44.))),
                )
                .child(div().text_size(px(11.)).text_color(if on { ui.text_primary } else { ui.text_tertiary }).child(*label)),
        );
    }
    row.into_any_element()
}

/// What holds a row of choices: in Prism, one capsule.
fn seg_box(ui: UiColors) -> gpui::Div {
    div().flex().map(|d| if ui.prism { d.rounded(px(15.)).p(px(2.)).bg(ui.bg_control) } else { d.gap(px(4.)) })
}

pub(crate) fn seg(
    ui: UiColors,
    id: &'static str,
    current: &str,
    options: &[(&'static str, &'static str)],
    keys: &'static [&'static str],
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let mut seg = seg_box(ui);
    for &(v, label) in options {
        seg = seg.child(pill(ui, format!("{id}-{v}"), label.into(), current == v).on_click(cx.listener(move |_, _, _, _| set(keys, v))));
    }
    seg.into_any_element()
}

/// Every setting, in page order.
fn entries(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Entry> {
    let ui = ws.ui;
    let c = &ws.config;
    let n = &c.notify;
    let e = |section, group, label, desc, key, synonyms, control: AnyElement| Entry { section, group, label, desc, key, synonyms, control };
    // One row per agent: installed, or an Install button (backs up the agent's config first).
    let agent_rows: Vec<Entry> = t1k_agent::agents::AgentKind::ALL
        .into_iter()
        .map(|kind| {
            let (found, done) = agent_status(kind);
            let control = if done {
                div().text_size(px(12.)).text_color(ui.status_done).child("✓ Connected").into_any_element()
            } else if found {
                pill(ui, format!("hooks-{}", kind.id()), "Install hooks".into(), true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        forget_agent_status();
                        if let Err(e) = crate::agent_setup::install(kind) {
                            log::error!("install {} hooks: {e}", kind.label());
                        }
                        this.hooks_installed = claude_hooks_installed();
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div().text_size(px(12.)).text_color(ui.text_disabled).child("Not found").into_any_element()
            };
            let desc: &'static str = match (kind, done) {
                (_, true) => "Live status, titles and needs-you",
                (t1k_agent::agents::AgentKind::Gemini, false) => "Retired by Google (June 2026); Antigravity CLI replaces it",
                _ => "Hooks report status to T1K; they do nothing in other terminals",
            };
            let key: &'static str = match kind {
                t1k_agent::agents::AgentKind::Claude => "~/.claude/settings.json",
                t1k_agent::agents::AgentKind::Codex => "~/.codex/hooks.json",
                t1k_agent::agents::AgentKind::Gemini => "~/.gemini/settings.json",
                t1k_agent::agents::AgentKind::Antigravity => "~/.gemini/config/hooks.json",
                t1k_agent::agents::AgentKind::Grok => "~/.grok/hooks/t1k.json",
            };
            Entry { section: Section::Agents, group: "Coding agents", label: kind.label(), desc, key, synonyms: "hooks setup install connect claude codex gemini antigravity agy grok", control }
        })
        .collect();
    let open_cfg = pill(ui, "open-cfg".into(), "Open config.toml".into(), false)
        .on_click(cx.listener(|_, _, _, cx| {
            if let Some(p) = config::path() {
                cx.open_with_system(&p);
            }
        }))
        .into_any_element();
    let themes_dir = pill(ui, "open-themes".into(), "Show themes folder".into(), false)
        .on_click(cx.listener(|_, _, _, cx| {
            if let Some(p) = config::themes_dir() {
                let _ = std::fs::create_dir_all(&p);
                cx.reveal_path(&p);
            }
        }))
        .into_any_element();
    let fonts = crate::fonts_ui::family_control(ws, window, cx);
    let text = |v: &str| div().max_w(px(260.)).truncate().text_size(px(12.)).font_family("JetBrains Mono").text_color(ui.text_secondary).child(if v.is_empty() { "auto".to_string() } else { v.to_string() }).into_any_element();
    use Section::*;
    let mut out = vec![
        e(Appearance, "Design", "", "", "interface.design", "design look style prism phosphor glass floating rounded sidebar toolbar",
            design_tiles(ws, 290., cx)),
        e(Appearance, "Theme", "Mode", "System follows macOS; ⌘⇧L flips dark and light", "appearance", "dark light system theme",
            seg(ui, "mode", &c.appearance, &[("system", "System"), ("dark", "Dark"), ("light", "Light")], &["appearance"], cx)),
        e(Appearance, "Theme", "Themes", "Opens every theme with a live preview", "theme.dark", "theme dark light colors themes",
            theme_tiles(ws, cx)),
        e(Appearance, "Window", "Background opacity", "How much of the desktop shows through; menus stay solid", "window.background_opacity", "opacity transparent translucent see-through glass alpha",
            stepper(ui, "opacity", c.window.background_opacity.clamp(0.7, 1.) as f64, 0.05, (0.7, 1.), &["window", "background_opacity"], |v| format!("{:.0}%", v * 100.), cx).into_any_element()),
        e(Appearance, "Window", "Blur behind", "While see-through, blur what's behind the window", "window.background_blur", "blur vibrancy frosted",
            toggle(ui, "blur", c.window.background_blur, &["window", "background_blur"], cx).into_any_element()),
        e(Appearance, "Window", "See-through program colors", "Colors programs paint behind text show through too", "window.background_opacity_cells", "cells background colors opacity",
            toggle(ui, "opacitycells", c.window.background_opacity_cells, &["window", "background_opacity_cells"], cx).into_any_element()),
        e(Appearance, "App", "App icon", "In the Dock; it turns red while a tab needs you", "interface.app_icon", "icon dock logo face prism glass prompt wordmark",
            icon_picker(ui, &c.interface.app_icon, cx)),
        e(Interface, "Sidebar", "Density", "Row height: 28 / 34 / 40", "interface.density", "compact spacious rows",
            seg(ui, "density", &c.interface.density, &[("compact", "Compact"), ("comfortable", "Comfortable"), ("spacious", "Spacious")], &["interface", "density"], cx)),
        e(Interface, "Sidebar", "Outline selected tab", if ui.prism { "Phosphor only: draws the group's color around the selected tab and its terminal" } else { "Draws the group's color around the selected tab and the terminal it opens" }, "interface.selected_outline", "funnel border highlight selection active",
            toggle(ui, "seloutline", c.interface.selected_outline, &["interface", "selected_outline"], cx).into_any_element()),
        e(Interface, "Sidebar", "Show active tabs only", "Hides tabs with nothing going on: only working, needs you, error and unread stay, plus the one you're on. ⌘P still finds every tab.", "sidebar.active_only", "filter active hide quiet idle working fewer",
            toggle(ui, "activeonly", c.sidebar.active_only, &["sidebar", "active_only"], cx).into_any_element()),
        e(Interface, "Sidebar", "Tab counts on groups", "Each group's name is followed by its number of tabs, like \"t1k (5)\"", "interface.group_counts", "number count tabs group header",
            toggle(ui, "groupcounts", c.interface.group_counts, &["interface", "group_counts"], cx).into_any_element()),
        e(Interface, "Outputs panel", "Items per section", "Newest first; the rest fold into \"+N more\". Open PRs always show.", "interface.outputs_section_limit", "outputs fold limit more clutter",
            stepper(ui, "outlimit", c.interface.outputs_section_limit as f64, 1., (1., 50.), &["interface", "outputs_section_limit"], |v| format!("{v:.0}"), cx).into_any_element()),
        e(Interface, "Sidebar", "UI text size", "Sidebar and panels; the terminal has its own size", "interface.text_size", "font size scale",
            stepper(ui, "uits", c.interface.text_size as f64, 1., (10., 18.), &["interface", "text_size"], |v| format!("{v:.0} px"), cx).into_any_element()),
        e(Interface, "Sidebar", "Width", "", "sidebar.width", "",
            stepper(ui, "sw", c.sidebar.width as f64, 20., (220., 460.), &["sidebar", "width"], |v| format!("{v:.0} px"), cx).into_any_element()),
        e(Interface, "Sidebar", "Program icons", "Claude, shell, vim… on each tab, with status on the corner", "sidebar.app_icons", "badge",
            toggle(ui, "appicons", c.sidebar.app_icons, &["sidebar", "app_icons"], cx).into_any_element()),
        e(Interface, "Hover", "Show details on hover", "A card beside the row; the list never moves", "sidebar.hover_card", "card tooltip",
            toggle(ui, "hovercard", c.sidebar.hover_card, &["sidebar", "hover_card"], cx).into_any_element()),
        e(Interface, "Hover", "Hover delay", "How long the pointer rests before the card opens", "sidebar.hover_intent_ms", "delay",
            stepper(ui, "hover", c.sidebar.hover_intent_ms as f64, 50., (0., 1000.), &["sidebar", "hover_intent_ms"], |v| format!("{v:.0} ms"), cx).into_any_element()),
        e(Tabs, "Titles", "Title as", "A manual rename always wins", "sidebar.title", "name",
            seg(ui, "title", &c.sidebar.title, &[("auto", "Auto"), ("command", "Command"), ("folder", "Folder"), ("branch", "Branch")], &["sidebar", "title"], cx)),
        e(Tabs, "Titles", "Second line", "Always on for every row, so nothing moves", "sidebar.second_line", "subtitle detail",
            seg(ui, "second", &c.sidebar.second_line, &[("none", "None"), ("status", "Status"), ("branch", "Branch"), ("folder", "Folder")], &["sidebar", "second_line"], cx)),
        e(Tabs, "Titles", "Session color", "How a Claude session's /color shows on its tab", "sidebar.session_color", "color agent claude color tint swatch",
            seg(ui, "sesscolor", &c.sidebar.session_color, &[("swatch", "Swatch"), ("corner", "Corner"), ("tint", "Tint"), ("line", "Line"), ("off", "Off")], &["sidebar", "session_color"], cx)),
        e(Tabs, "Opening and closing", "New tab goes", "Where ⌘T and + put it in its group", "tabs.new_tab", "new tab position insert order place",
            seg(ui, "newtab", &c.tabs.new_tab, &[("after", "After current"), ("before", "Before current"), ("end", "End of group")], &["tabs", "new_tab"], cx)),
        e(Tabs, "Opening and closing", "After closing a tab, go to", "The tab next to it in the sidebar", "tabs.after_close", "close next previous focus",
            seg(ui, "afterclose", &c.tabs.after_close, &[("below", "Tab below"), ("above", "Tab above")], &["tabs", "after_close"], cx)),
        e(Tabs, "Opening and closing", "Stay in the group", "While the closed tab's group has tabs left, go to the nearest one there", "tabs.close_stays_in_group", "close group focus",
            toggle(ui, "close-group", c.tabs.close_stays_in_group, &["tabs", "close_stays_in_group"], cx).into_any_element()),
        e(Tabs, "Links", "Open links with a plain click", "Off: ⌘-click opens a link, and a plain click selects text. Dragging always selects", "links.click", "link click cmd command open url file navigate",
            toggle(ui, "links-click", c.links.click, &["links", "click"], cx).into_any_element()),
        e(Tabs, "Links", "Editor for file links", "Opens file paths; empty picks Zed, Cursor or VS Code", "links.editor", "open file code",
            text(&c.links.editor)),
        e(Tabs, "Links", "Ticket links", "Where keys like ENG-42 open; empty learns it from sessions", "links.tickets", "jira linear tracker",
            text(&c.links.tickets)),
        e(Terminal, "Font", "Family", "Any monospace font on this Mac, or get one", "terminal.font.family", "font typeface monospace install download get more nerd icons", fonts),
        e(Terminal, "Font", "Size on the Mac's screen", "⌘+ / ⌘− / ⌘0 change the size for the screen the window is on", "terminal.font.size", "font size zoom builtin laptop retina display",
            stepper(ui, "size", c.terminal.font.size as f64, 1., (8., 32.), &["terminal", "font", "size"], |v| format!("{v:.0} px"), cx).into_any_element()),
        e(Terminal, "Font", "Size on other displays", "External monitors", "terminal.font.external_size", "font size zoom external monitor display screen",
            stepper(ui, "size-ext", c.terminal.font.external_size as f64, 1., (8., 32.), &["terminal", "font", "external_size"], |v| format!("{v:.0} px"), cx).into_any_element()),
        e(Terminal, "Font", "Line height", "", "terminal.font.line_height", "spacing",
            stepper(ui, "lh", c.terminal.font.line_height as f64, 0.05, (1., 2.), &["terminal", "font", "line_height"], |v| format!("{v:.2}"), cx).into_any_element()),
        e(Terminal, "Behavior", "Padding", "Above and below; the sides get about 1.4×", "terminal.padding", "margin",
            stepper(ui, "pad", c.terminal.padding as f64, 2., (0., 40.), &["terminal", "padding"], |v| format!("{v:.0} px"), cx).into_any_element()),
        e(Terminal, "Behavior", "Option sends Meta", "Option+key sends Esc+key (for shells and Emacs)", "terminal.option_as_meta", "alt",
            toggle(ui, "meta", c.terminal.option_as_meta, &["terminal", "option_as_meta"], cx).into_any_element()),
        e(Terminal, "Behavior", "Copy on select", "", "terminal.copy_on_select", "clipboard",
            toggle(ui, "cos", c.terminal.copy_on_select, &["terminal", "copy_on_select"], cx).into_any_element()),
        e(Terminal, "Behavior", "Keep scrollback across restarts", "Each tab's output comes back after quitting or updating", "terminal.restore_scrollback", "history restore save warp",
            toggle(ui, "rsb", c.terminal.restore_scrollback, &["terminal", "restore_scrollback"], cx).into_any_element()),
        e(Terminal, "Behavior", "Resume Claude sessions", "Sessions still running at quit continue in their tabs", "terminal.resume_agents", "restart update claude resume",
            toggle(ui, "rag", c.terminal.resume_agents, &["terminal", "resume_agents"], cx).into_any_element()),
        e(Terminal, "Behavior", "Prompt position", "Where a new tab's first prompt appears", "terminal.prompt_gravity", "gravity bottom top start",
            seg(ui, "gravity", &c.terminal.prompt_gravity, &[("bottom", "Bottom"), ("top", "Top")], &["terminal", "prompt_gravity"], cx)),
        e(Terminal, "Behavior", "Kitty keyboard protocol", "Programs that ask can tell ⇧↵ from ↵ and get key releases (new tabs)", "terminal.kitty_keyboard", "keys shift enter csi u neovim helix",
            toggle(ui, "kitty", c.terminal.kitty_keyboard, &["terminal", "kitty_keyboard"], cx).into_any_element()),
        e(Terminal, "Behavior", "Shell integration", "zsh prompt marks for ⌘↑ / ⌘↓ (new tabs)", "terminal.shell_integration", "zsh prompt",
            toggle(ui, "shellint", c.terminal.shell_integration, &["terminal", "shell_integration"], cx).into_any_element()),
        e(Agents, "Notifications", "When a tab needs you", "", "notify.needs_input", "banner alert",
            toggle(ui, "n-needs", n.needs_input, &["notify", "needs_input"], cx).into_any_element()),
        e(Agents, "Notifications", "When a session errors", "", "notify.error", "banner alert",
            toggle(ui, "n-err", n.error, &["notify", "error"], cx).into_any_element()),
        e(Agents, "Notifications", "When a reminder fires", "", "notify.reminder", "banner alert",
            toggle(ui, "n-rem", n.reminder, &["notify", "reminder"], cx).into_any_element()),
        e(Agents, "Notifications", "When a session finishes", "", "notify.done", "banner alert",
            toggle(ui, "n-done", n.done, &["notify", "done"], cx).into_any_element()),
        e(Agents, "Notifications", "When a program asks", "Banners from programs in your tabs (OSC 9, OSC 777)", "notify.programs", "banner alert osc build script",
            toggle(ui, "n-prog", n.programs, &["notify", "programs"], cx).into_any_element()),
        e(Agents, "Notifications", "Dock badge", "Count of tabs that need you", "notify.dock_badge", "badge count icon",
            toggle(ui, "n-badge", n.dock_badge, &["notify", "dock_badge"], cx).into_any_element()),
        e(Interface, "Sidebar", "When collapsed", "What ⌘\\ and dragging the edge to the window's side do. The strip still shows what needs you.", "sidebar.collapsed", "rail strip hide collapse sliver narrow",
            seg(ui, "collapsed", &c.sidebar.collapsed, &[("rail", "Strip of icons"), ("hidden", "Hide")], &["sidebar", "collapsed"], cx)),
        e(Interface, "Sidebar", "Group colors", "A line down each group's tabs and along the top of the title bar", "sidebar.group_colors", "color project group hue line",
            seg(ui, "gcolors", &c.sidebar.group_colors, &[("auto", "Automatic"), ("manual", "Only when I pick")], &["sidebar", "group_colors"], cx)),
        e(Agents, "Helper", "Cheap-model helper", "Titles, recaps and ⌘↵ search for agents that don't write their own, through a CLI you already use", "helper.backend", "llm haiku gemini flash summary recap title search ai model cheap",
            {
                let mut opts: Vec<(&'static str, &'static str)> = vec![("off", "Off")];
                for b in t1k_agent::helper::Backend::ALL {
                    if b.find().is_some() || c.helper.backend == b.id() {
                        opts.push((b.id(), b.label()));
                    }
                }
                seg(ui, "helper", &c.helper.backend, &opts, &["helper", "backend"], cx)
            }),
        e(Agents, "Helper", "Name untitled sessions", "From the first prompt; Claude Code names its own", "helper.titles", "llm title name",
            toggle(ui, "h-titles", c.helper.titles, &["helper", "titles"], cx).into_any_element()),
        e(Agents, "Helper", "Recap each turn", "Sends the end of that tab's screen to the CLI's provider", "helper.recaps", "llm recap summary privacy",
            toggle(ui, "h-recaps", c.helper.recaps, &["helper", "recaps"], cx).into_any_element()),
        e(Agents, "Helper", "Search by meaning", "⌘↵ in Find tab (⌘P) ranks tabs by what they're about", "helper.search", "llm search switcher semantic",
            toggle(ui, "h-search", c.helper.search, &["helper", "search"], cx).into_any_element()),
        e(Agents, "Helper", "Last 7 days", "Time, tokens and cost of every helper call, measured", "helper.stats", "llm cost tokens usage benchmark",
            div().flex().items_center().gap(px(10.))
                .child(div().max_w(px(360.)).text_size(px(12.)).text_color(ui.text_tertiary).child(crate::helper::week().line()))
                .child(pill(ui, "h-bench".into(), "Run benchmark".into(), false).on_click(cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    this.open_tab(None, Some("Helper benchmark".into()), window, cx);
                    let ix = this.tabs.len() - 1;
                    let bin = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "t1k".into());
                    this.tabs[ix].view.read(cx).terminal.write(format!("'{bin}' helper bench\r").into_bytes());
                })))
                .into_any_element()),
        // Quick terminal (canvas v3-ay).
        e(Quick, "Quick terminal", "Quick terminal", "A panel over whatever app you're in, on a shortcut that works everywhere", "quick.enabled", "quick terminal hotkey global drop down panel visor",
            toggle(ui, "quick-on", c.quick.enabled, &["quick", "enabled"], cx).into_any_element()),
        e(Quick, "Quick terminal", "Shortcut", crate::quick::shortcut_note(ws, cx), "quick.shortcut", "quick terminal hotkey shortcut global key",
            crate::quick::recorder(ws, cx)),
        e(Quick, "Quick terminal", "Shows", "The tab that has waited longest for you (a quick shell when none does), or always the quick shell", "quick.shows", "quick terminal needs you shell",
            seg(ui, "quick-shows", &c.quick.shows, &[("needs", "The tab that needs you"), ("shell", "Quick shell only")], &["quick", "shows"], cx)),
        e(Quick, "Where", "Position", "A panel under the menu bar, or along an edge of the screen", "quick.position", "quick terminal position edge top bottom left right drop down",
            seg(ui, "quick-pos", &c.quick.position, &[("panel", "Panel"), ("top", "Top"), ("bottom", "Bottom"), ("left", "Left"), ("right", "Right")], &["quick", "position"], cx)),
        e(Quick, "Where", "Size", "", "quick.size", "quick terminal size small medium large",
            seg(ui, "quick-size", &c.quick.size, &[("s", "S"), ("m", "M"), ("l", "L")], &["quick", "size"], cx)),
        e(Quick, "Where", "Screen", "", "quick.screen", "quick terminal screen display monitor pointer",
            seg(ui, "quick-screen", &c.quick.screen, &[("pointer", "With the pointer"), ("main", "Main")], &["quick", "screen"], cx)),
        e(Quick, "Where", "Hide when it loses focus", "Clicking another app puts it away; Keep open in the panel overrides this", "quick.hide_on_blur", "quick terminal hide focus click outside pin",
            toggle(ui, "quick-blur", c.quick.hide_on_blur, &["quick", "hide_on_blur"], cx).into_any_element()),
        e(Advanced, "Security", "Secure Keyboard Entry", "While T1K is in front, other apps can't read what you type", "terminal.secure_input", "secure keyboard input password keylogger privacy",
            toggle(ui, "secure", c.terminal.secure_input, &["terminal", "secure_input"], cx).into_any_element()),
        e(Advanced, "Security", "Secure entry at password prompts", "Turns Secure Keyboard Entry on by itself while a terminal asks for a password", "terminal.secure_input_passwords", "secure keyboard input password sudo ssh automatic",
            toggle(ui, "secure-pw", c.terminal.secure_input_passwords, &["terminal", "secure_input_passwords"], cx).into_any_element()),
        e(Advanced, "Setup", "Set up T1K", "Walks through the settings people miss. Starts from your current settings.", "setup", "setup wizard onboarding start tour walkthrough",
            pill(ui, "run-setup".into(), "Run setup…".into(), false).on_click(cx.listener(|this, _, window, cx| this.open_setup(0, window, cx))).into_any_element()),
        e(Advanced, "Updates", "Check for updates automatically", "Once a day, in the background. Nothing interrupts you.", "updates.check", "update version sparkle auto",
            toggle(ui, "u-check", c.updates.check, &["updates", "check"], cx).into_any_element()),
        e(Advanced, "Updates", "Download updates automatically", "Have the update ready; you still choose when to restart", "updates.download", "update version sparkle",
            toggle(ui, "u-download", c.updates.download, &["updates", "download"], cx).into_any_element()),
        e(Advanced, "Updates", "Channel", "Beta gets new features first, with rougher edges", "updates.channel", "update version beta stable sparkle",
            seg(ui, "u-channel", &c.updates.channel, &[("stable", "Stable"), ("beta", "Beta")], &["updates", "channel"], cx)),
        e(Advanced, "Updates", concat!("Version ", env!("CARGO_PKG_VERSION")), "Check for Updates… is also in the T1K menu", "updates", "update version sparkle check",
            div().flex().items_center().gap(px(10.))
                .child(div().text_size(px(12.)).text_color(ui.text_tertiary).child(crate::update_ui::status_words(&crate::updater::snapshot())))
                .child(pill(ui, "u-now".into(), "Check now".into(), false).on_click(cx.listener(|this, _, window, cx| this.check_for_updates(window, cx))))
                .into_any_element()),
        e(Advanced, "Privacy", "Send crash reports", if crate::telemetry::available() { "Crashes, errors and an anonymous launch count, never terminal contents; applies at next launch" } else { "This build has no crash reporting" }, "privacy.crash_reports", "sentry telemetry crash error report privacy",
            toggle(ui, "crash", c.privacy.crash_reports, &["privacy", "crash_reports"], cx).into_any_element()),
        e(Advanced, "Privacy", "Remember closed tabs", "⌘P finds tabs you closed, by name or what they were about; reopening one resumes it. Stays on this Mac; off clears it", "privacy.remember_closed_tabs", "history closed tabs archive search reopen resume privacy",
            toggle(ui, "remember-closed", c.privacy.remember_closed_tabs, &["privacy", "remember_closed_tabs"], cx).into_any_element()),
        e(Advanced, "Privacy", "Closed tab history", "Up to 2,000 tabs and 180 days; output for the newest 100 within 30 days", "history", "history closed tabs archive clear forget delete privacy",
            {
                let n = crate::history::len();
                let label = if ws.confirm_clear_history { format!("Clear {n}?") } else { "Clear…".to_string() };
                div().flex().items_center().gap(px(10.))
                    .child(div().text_size(px(12.)).text_color(ui.text_tertiary).child(format!("{n} tab{}", if n == 1 { "" } else { "s" })))
                    .when(n > 0, |d| d.child(pill(ui, "clear-history".into(), label, false).on_click(cx.listener(|this, _, _, cx| {
                        if this.confirm_clear_history {
                            crate::history::clear();
                            this.confirm_clear_history = false;
                        } else {
                            this.confirm_clear_history = true;
                        }
                        cx.notify();
                    }))))
                    .into_any_element()
            }),
        e(Advanced, "Other terminals", "Import tabs from other terminals", "Reads open tabs in iTerm2, Terminal, Ghostty, Warp, WezTerm, kitty, Alacritty and tmux", "import", "import migrate iterm warp ghostty tabs move",
            div().flex().items_center().gap(px(10.))
                .children(ws.import_last.map(|(n, at)| div().text_size(px(12.)).text_color(ui.text_tertiary).child(format!("Last: {n} tabs, {}", crate::usage::clock(at)))))
                .child(pill(ui, "import-now".into(), "Import…".into(), false).on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx))))
                .into_any_element()),
        e(Advanced, "Other terminals", "Match your terminal", "Use the font, size, line height and colors from Warp, iTerm2, Ghostty, kitty or Alacritty", "match", "import font theme colors look warp iterm ghostty match settings",
            pill(ui, "match-now".into(), "Match…".into(), false).on_click(cx.listener(|this, _, window, cx| this.open_match(window, cx))).into_any_element()),
        e(Advanced, "Other terminals", "Offer to import at launch", "Only when new tabs are found since the last import", "terminal.offer_import", "import launch offer",
            toggle(ui, "offer-import", c.terminal.offer_import, &["terminal", "offer_import"], cx).into_any_element()),
        e(Advanced, "Files", "Settings file", "~/.config/t1k/config.toml; edits apply live", "config.toml", "config", open_cfg),
        e(Advanced, "Files", "Imported themes", "~/.config/t1k/themes/", "themes_dir", "import", themes_dir),
    ];
    // Agents first on their page.
    let at = out.iter().position(|e| e.section == Agents).unwrap_or(out.len());
    for (i, r) in agent_rows.into_iter().enumerate() {
        out.insert(at + i, r);
    }
    out
}

/// Cards for a list of entries, grouped by their `group`, in order.
fn cards(ui: UiColors, entries: Vec<Entry>, start: usize) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let mut current: Option<&'static str> = None;
    let mut rows: Vec<AnyElement> = Vec::new();
    for (i, e) in entries.into_iter().enumerate() {
        if current != Some(e.group) {
            if let Some(g) = current {
                out.push(card(ui, g, std::mem::take(&mut rows)).into_any_element());
            }
            current = Some(e.group);
        }
        rows.push(row(ui, e, start + i).into_any_element());
    }
    if let Some(g) = current {
        out.push(card(ui, g, rows).into_any_element());
    }
    out
}

fn page(ws: &Workspace, section: Section, query: &str, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let all = entries(ws, window, cx);
    let title = |t: String, sub: Option<String>| {
        div()
            .flex()
            .items_baseline()
            .gap(px(10.))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(t))
            .children(sub.map(|s| div().text_size(px(12.)).text_color(ui.text_tertiary).child(s)))
    };
    let mut body = div().w_full().min_w_0().flex().flex_col().gap(px(16.));
    if !query.trim().is_empty() {
        // Search: matching settings from every page, as real controls, under section labels.
        let hits: Vec<Entry> = all.into_iter().filter(|e| e.matches(query)).collect();
        let sections: Vec<Section> = Section::ALL.into_iter().filter(|s| hits.iter().any(|e| e.section == *s)).collect();
        body = body.child(title(
            format!("{} result{}", hits.len(), if hits.len() == 1 { "" } else { "s" }),
            Some(format!("in {} section{} · esc clears", sections.len(), if sections.len() == 1 { "" } else { "s" })),
        ));
        let mut start = 0;
        let mut hits = hits;
        for sec in sections {
            let (mine, rest): (Vec<Entry>, Vec<Entry>) = hits.into_iter().partition(|e| e.section == sec);
            hits = rest;
            let n = mine.len();
            let rows: Vec<AnyElement> = mine.into_iter().enumerate().map(|(i, e)| row(ui, e, start + i).into_any_element()).collect();
            body = body.child(card(ui, sec.label(), rows));
            start += n;
        }
        return body.into_any_element();
    }
    let sub = (section == Section::Access && crate::access_ui::all_set()).then(|| "All set".to_string());
    body = body.child(title(section.label().to_string(), sub));
    let mine: Vec<Entry> = all.into_iter().filter(|e| e.section == section).collect();
    body = body.children(cards(ui, mine, 0));
    match section {
        Section::Triggers => body = body.child(crate::trigger_ui::section(ws, cx)),
        Section::Access => body = body.child(crate::access_ui::section(ws, cx)),
        Section::Appearance => {
            body = body
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(ui.text_tertiary)
                        .child("Import more: drop a Ghostty, iTerm2, Alacritty, Windows Terminal or base16 file on the window, or run `t1k theme import <file>`."),
                );
        }
        Section::Keybindings => {
            body = body.child(
                div().text_size(px(12.)).text_color(ui.text_tertiary).child(
                    "Click a shortcut, then press the new keys. ⌫ removes it, esc cancels. A shortcut taken from another action leaves that one.",
                ),
            );
            for group in ["Tabs", "Agents", "Window", "Terminal"] {
                let rows: Vec<AnyElement> =
                    crate::keymap::ALL.iter().filter(|b| b.group == group).map(|b| key_row(ws, b, cx)).collect();
                body = body.child(card(ui, group, rows));
            }
        }
        _ => {}
    }
    body.into_any_element()
}

/// One action in Settings › Keybindings: its label, its shortcuts (click to record), reset.
fn key_row(ws: &Workspace, b: &'static crate::keymap::Bind, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::keymap;
    let ui = ws.ui;
    let keys = keymap::keys_for(b, &ws.config.keys);
    let changed = ws.config.keys.contains_key(b.id);
    let recording = ws.key_recording == Some(b.id);
    let note = ws.key_note.as_ref().filter(|(id, _)| *id == b.id).map(|(_, n)| n.clone());
    let chip = |text: String, on: bool| {
        div()
            .h(px(22.))
            .px(px(7.))
            .flex()
            .items_center()
            .rounded(ui.r(5.))
            .bg(ui.bg_sidebar)
            .border_1()
            .border_color(if on { ui.accent } else { ui.border })
            .text_size(px(12.))
            .text_color(if on { ui.accent } else { ui.text_secondary })
            .child(text)
    };
    let id = b.id;
    let shortcuts = div()
        .id(SharedString::from(format!("keys-{id}")))
        .flex()
        .gap(px(4.))
        .rounded(ui.r(6.))
        .p(px(2.))
        .cursor_pointer()
        .hover(move |d| d.bg(ui.bg_hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.key_recording = if this.key_recording == Some(id) { None } else { Some(id) };
            this.key_note = None;
            cx.notify();
        }))
        .when(recording, |d| d.child(chip("Press keys…".into(), true)))
        .when(!recording && keys.is_empty(), |d| d.child(div().h(px(22.)).px(px(7.)).flex().items_center().text_size(px(12.)).text_color(ui.text_disabled).child("None")))
        .when(!recording, |d| d.children(keys.iter().map(|k| chip(keymap::display(k), false))));
    div()
        .min_h(px(36.))
        .px(px(14.))
        .py(px(4.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_b_1()
        .border_color(ui.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.)).text_color(ui.text_primary).child(b.label))
                .children(note.map(|n| div().text_size(px(11.5)).text_color(ui.text_tertiary).child(n))),
        )
        .when(changed && !recording, |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("reset-{id}")))
                    .text_size(px(12.))
                    .text_color(ui.text_tertiary)
                    .cursor_pointer()
                    .hover(move |d| d.text_color(ui.text_primary))
                    .on_click(cx.listener(move |this, _, _, cx| this.reset_key(id, cx)))
                    .child("Reset"),
            )
        })
        .child(shortcuts)
        .into_any_element()
}

// Settings is rebuilt every frame while it's open (scrolling, typing a search). Reading the
// agents' config files and listing every installed font each time made it stutter, so both
// are kept for a few seconds.
type Cached<T> = std::cell::RefCell<Option<(std::time::Instant, T)>>;

thread_local! {
    static AGENTS: Cached<Vec<(bool, bool)>> = const { std::cell::RefCell::new(None) };
    /// Every installed family, and the monospaced ones.
    static FONTS: Cached<(Vec<String>, Vec<String>)> = const { std::cell::RefCell::new(None) };
}

/// (found on this Mac, hooks installed) for an agent, re-read at most every 3 s.
fn agent_status(kind: t1k_agent::agents::AgentKind) -> (bool, bool) {
    AGENTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 3) {
            let all = t1k_agent::agents::AgentKind::ALL.iter().map(|&k| (crate::agent_setup::detected(k), crate::agent_setup::installed(k))).collect();
            *c = Some((std::time::Instant::now(), all));
        }
        let ix = t1k_agent::agents::AgentKind::ALL.iter().position(|&k| k == kind).unwrap_or(0);
        c.as_ref().and_then(|(_, v)| v.get(ix).copied()).unwrap_or((false, false))
    })
}

pub(crate) fn forget_agent_status() {
    AGENTS.with(|c| *c.borrow_mut() = None);
}

/// (every installed family, the monospaced ones), re-read at most every 30 s or after a font
/// install.
pub fn font_lists(window: &Window) -> (Vec<String>, Vec<String>) {
    FONTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 30) {
            let mut all = window.text_system().all_font_names();
            all.sort();
            all.dedup();
            let mono = monospace(&all);
            *c = Some((std::time::Instant::now(), (all, mono)));
        }
        c.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
    })
}

pub fn forget_fonts() {
    FONTS.with(|c| *c.borrow_mut() = None);
}

/// Installed font families that look monospaced (by name).
fn monospace(all: &[String]) -> Vec<String> {
    const HINTS: [&str; 16] = [
        "mono", "menlo", "monaco", "courier", "code", "consolas", "iosevka", "hack", "fira", "meslo", "jetbrains", "sf mono", "monaspace",
        "monaspice", "caskaydia", "cascadia",
    ];
    let mut names: Vec<String> = all
        .iter()
        .filter(|n| !n.starts_with('.'))
        .filter(|n| {
            let l = n.to_lowercase();
            HINTS.iter().any(|h| l.contains(h)) && !l.contains("symbols") && !l.contains("nerd font propo")
        })
        .cloned()
        .collect();
    names.truncate(60);
    names
}

/// A few lines in the terminal font, pinned under the Terminal page so font changes show
/// while scrolling through the settings.
fn terminal_preview(ws: &Workspace) -> impl IntoElement {
    let ui = ws.ui;
    let c = &ws.config;
    div()
        .p(px(12.))
        .rounded(ui.r(8.))
        .bg(ui.bg_terminal)
        .border_1()
        .border_color(ui.border)
        .font_family(SharedString::from(c.terminal.font.family.clone()))
        .text_size(px(ws.font_size()))
        .line_height(gpui::relative(c.terminal.font.line_height))
        .text_color(ui.text_primary)
        .child("fn main() { println!(\"0O 1lI {} => != ->\"); }")
        .child("● Bash(cargo test)  ⎿ 212/388  ✳ ⏵⏵")
        .child(div().text_color(ui.link).child("https://github.com/erango/t1k/pull/12"))
}

pub fn claude_hooks_installed() -> bool {
    let Some(home) = std::env::var_os("HOME") else { return false };
    std::fs::read_to_string(std::path::Path::new(&home).join(".claude/settings.json")).is_ok_and(|s| s.contains("T1K_BIN"))
}

pub fn render(ws: &Workspace, section: Section, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t0 = std::time::Instant::now();
    let out = render_inner(ws, section, window, cx);
    t1k_terminal::view::profile::record("settings", t0.elapsed());
    out
}

fn render_inner(ws: &Workspace, section: Section, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let query = ws.settings_query.clone();
    let searching = !query.trim().is_empty();
    // Match counts per section while searching.
    let counts: Vec<(Section, usize)> = if searching {
        let all = entries(ws, window, cx);
        Section::ALL.iter().map(|s| (*s, all.iter().filter(|e| e.section == *s && e.matches(&query)).count())).collect()
    } else {
        Vec::new()
    };
    let mut nav = div().w(px(220.)).flex_none().px(px(10.)).py(px(if ui.prism { 10. } else { 12. })).flex().flex_col().gap(px(2.)).bg(ui.bg_sidebar).map(|d| {
        if ui.prism {
            crate::prism::lit(d.relative().my(px(8.)).ml(px(8.)), ws, crate::prism::RADIUS)
        } else {
            d.rounded_l(ui.r(11.)).border_r_1().border_color(ui.border)
        }
    });
    // Typing goes to this field whenever the font picker isn't open, so it shows a caret and
    // an accent border like a focused field; clicking it takes the typing back from the picker.
    let focused = !ws.fonts.open;
    let caret = || div().w(px(1.5)).h(px(14.)).flex_none().bg(ui.accent);
    nav = nav.child(
        div()
            .id("settings-search")
            .h(px(30.))
            .mb(px(10.))
            .px(px(10.))
            .rounded(ui.cap(7., 30.))
            .map(|d| if ui.prism { d.bg(ui.sidebar_hover) } else { d.bg(ui.bg_raised).border_1().border_color(if focused { ui.accent } else { ui.border }) })
            .cursor_text()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.fonts.open {
                    this.fonts.close();
                    cx.notify();
                }
            }))
            .child(crate::icons::search(ui.text_tertiary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .when(searching, |d| d.child(div().truncate().text_color(ui.text_primary).child(query.clone())))
                    .when(focused, |d| d.child(caret()))
                    .when(!searching, |d| d.child(div().ml(px(1.)).truncate().text_color(ui.text_tertiary).child("Search settings"))),
            ),
    );
    for s in Section::ALL {
        let on = s == section && !searching;
        let count = counts.iter().find(|(x, _)| *x == s).map(|(_, n)| *n);
        let dim = searching && count == Some(0);
        nav = nav.child(
            div()
                .id(SharedString::from(format!("sec-{}", s.label())))
                .h(px(if ui.prism { 34. } else { 30. }))
                .px(px(if ui.prism { 12. } else { 10. }))
                .rounded(ui.r(if ui.prism { 7. } else { 6. }))
                .flex()
                .items_center()
                .text_size(px(13.))
                .text_color(if on && ui.prism { ui.accent } else if on { ui.text_primary } else if dim { ui.text_disabled } else if ui.prism { ui.text_primary } else { ui.text_secondary })
                .when(on, |d| d.bg(if ui.prism { ui.sidebar_selected } else { ui.bg_selected }).font_weight(if ui.prism { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }))
                .hover(move |d| d.bg(if !ui.prism { ui.bg_hover } else if on { ui.sidebar_selected } else { ui.sidebar_hover }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_query.clear();
                    this.fonts.close();
                    this.overlay = Overlay::Settings { section: s };
                    cx.notify();
                }))
                .child(div().flex_1().child(s.label()))
                // Notifications need fixing: a small amber dot (canvas v3-bc).
                .when(s == Section::Access && crate::access_ui::needs_fixing(), |d| d.child(crate::access_ui::dot(ui)))
                .children(count.filter(|n| *n > 0).map(|n| div().text_size(px(11.)).font_family("JetBrains Mono").text_color(ui.text_quiet).child(n.to_string()))),
        );
    }
    nav = nav.child(div().flex_1()).child(
        div().px(px(10.)).text_size(px(11.)).line_height(px(16.)).text_color(ui.text_disabled).child("Edits write to ~/.config/t1k/config.toml and apply live."),
    );
    let body = page(ws, section, &query, window, cx);
    // Design: 1100×740, shrunk to fit smaller windows.
    let vp = window.viewport_size();
    let w = (f32::from(vp.width) - 64.).clamp(560., 1100.);
    let h = (f32::from(vp.height) - 96.).clamp(400., 740.);
    div()
        .w(px(w))
        .h(px(h))
        .mt(px(48.))
        // Prism: the glass's corners, plus its inset.
        .rounded(if ui.prism { px(crate::prism::RADIUS + 8.) } else { ui.r(12.) })
        .overflow_hidden()
        .bg(if ui.prism { ui.bg_panel } else { ui.bg_raised })
        .border_1()
        .border_color(if ui.prism { ui.sidebar_edge } else { ui.border })
        .shadow_lg()
        .flex()
        .relative()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(nav)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().id("settings-body").flex_1().min_h_0().overflow_y_scroll().map(|d| if ui.prism { d.px(px(34.)) } else { d.px(px(28.)) }).py(px(22.)).child(body))
                // Sticky footer: the settings scroll under it; its shadow shows they do.
                .when(section == Section::Terminal && !searching, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(28.))
                            .pt(px(12.))
                            .pb(px(16.))
                            .bg(if ui.prism { ui.bg_panel } else { ui.bg_raised })
                            .rounded_br(ui.r(12.))
                            .border_t_1()
                            .border_color(ui.border)
                            .shadow(vec![gpui::BoxShadow {
                                color: gpui::black().opacity(0.28),
                                offset: gpui::point(px(0.), px(-6.)),
                                blur_radius: px(14.),
                                spread_radius: px(0.),
                            }])
                            .child(terminal_preview(ws)),
                    )
                }),
        )
        .child(
            div()
                .id("settings-close")
                .absolute()
                .map(|d| if ui.prism { d.top(px(20.)).right(px(26.)).size(px(28.)).rounded_full().bg(ui.text_primary.opacity(0.09)) } else { d.top(px(14.)).right(px(14.)).size(px(26.)).rounded(ui.r(6.)) })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |d| d.bg(ui.bg_hover))
                .tooltip(crate::tooltip::text(ui, "Close (esc)"))
                .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
                .child(crate::icons::close(ui.text_secondary)),
        )
        .into_any_element()
}
