//! Session strip (v3 title bar): what the selected tab is doing, only what's true right now.
//! Status and its time, title, project › branch, then the step text; context meter, Open prompt when needed,
//! Outputs, and a ⋯ menu for the rest.

use std::time::Instant;

use gpui::{div, prelude::*, px, Context, FontWeight, MouseButton};
use t1k_agent::outputs::Kind;
use t1k_agent::Status;

use crate::overlay::Overlay;
use crate::workspace::Workspace;

const UI_FONT: &str = ".SystemUIFont";
const MONO: &str = "JetBrains Mono";

fn ago(since: Instant) -> String {
    let s = since.elapsed().as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h", s / 3600),
    }
}

pub fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let tab = ws.tabs.get(ws.active);
    let title: String = tab.map(|t| t.title()).unwrap_or_default();
    let project = tab.map(|t| ws.group_label(&t.group)).unwrap_or_default();
    let branch = tab.and_then(|t| t.branch());
    let agent = tab.and_then(|t| t.agent.as_ref());
    // One baseline for the row's text. Each piece is centered in the strip, but GPUI centers
    // a line box and puts its baseline (ascent - descent) / 2 below the middle, which differs
    // with font and size: shift every piece by its difference from the title's.
    let rise = |family: &'static str, weight: FontWeight, size: f32| {
        let ts = cx.text_system();
        let id = ts.resolve_font(&gpui::Font { weight, ..gpui::font(family) });
        f32::from(ts.ascent(id, px(size)) - ts.descent(id, px(size))) / 2.
    };
    let title_rise = rise(UI_FONT, FontWeight::SEMIBOLD, 13.5);
    let nudge = |family: &'static str, weight: FontWeight, size: f32| px(title_rise - rise(family, weight, size));
    let (n_state, n_time, n_step) = (nudge(UI_FONT, FontWeight::MEDIUM, 12.5), nudge(MONO, FontWeight::NORMAL, 11.), nudge(UI_FONT, FontWeight::NORMAL, 12.5));
    let (n_project, n_branch) = (nudge(UI_FONT, FontWeight::NORMAL, 12.), nudge(MONO, FontWeight::NORMAL, 11.5));
    let mono = |s: String, c: gpui::Hsla| div().flex_none().text_size(px(11.)).font_family(crate::prism::num_font(ui)).text_color(c).child(s);

    // State chip: same vocabulary as the sidebar, in words.
    let chip = agent.map(|a| {
        let (state, tone, detail): (&str, gpui::Hsla, Option<String>) = match &a.status {
            Status::Working => ("Working", ui.text_secondary, a.now.clone()),
            Status::NeedsInput { .. } => ("Needs you", ui.status_needs, Some(crate::sidebar::needs_reason(tab.unwrap()))),
            Status::Error { message } => ("Error", ui.status_error, Some(message.chars().take(60).collect())),
            Status::Done => ("Done", ui.status_done, a.recap.clone()),
            Status::Idle => ("Idle", ui.text_quiet, a.recap.clone()),
            Status::Ended => ("Ended", ui.text_tertiary, None),
        };
        // Watching (canvas v3-ax): the ring and what it waits on, in no color.
        let watch = a.watching();
        let (state, tone, detail) = match watch {
            Some(w) => ("Watching", ui.text_secondary, Some(w.describe().trim_start_matches("Watching ").to_string())),
            None => (state, tone, detail),
        };
        let loud = matches!(a.status, Status::NeedsInput { .. } | Status::Error { .. });
        let marker = match a.status {
            _ if watch.is_some() => div().size(px(13.)).child(crate::sidebar::watch_ring(ui.text_tertiary, ws.started, 5.25)),
            Status::Working => div().size(px(10.)).child(crate::sidebar::spinner_sized(ui.status_working, ws.started, 3.6)),
            Status::Idle | Status::Ended => div().size(px(8.)).rounded_full().border_1().border_color(tone),
            // Loud states get a soft halo.
            _ if loud => div().size(px(14.)).rounded_full().bg(tone.opacity(0.22)).flex().items_center().justify_center()
                .child(div().size(px(8.)).rounded_full().bg(tone)),
            _ => div().size(px(8.)).rounded_full().bg(tone),
        }
        .flex_none();
        // Status, then the title : the state and its time keep a steady width,
        // so the title doesn't move as the agent's step text changes. The step text goes
        // after the project, where it can take the rest of the row.
        let time = watch.map(|w| ago(w.since)).unwrap_or_else(|| ago(a.since));
        let status = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.))
            .child(marker)
            .child(div().flex_none().relative().top(if ui.prism { px(0.) } else { n_state }).text_size(px(if ui.prism { 11.5 } else { 12.5 })).font_weight(FontWeight::MEDIUM).text_color(if loud { tone } else { ui.text_secondary }).child(state))
            // Room for "59s" / "59m", so the time ticking over doesn't nudge the title.
            .child(mono(time, if loud { tone } else { ui.text_tertiary }).when(!ui.prism, |d| d.min_w(px(20.)).relative().top(n_time)))
            .map(|d| if ui.prism { d.text_size(px(11.5)).child(div().flex_none().text_color(ui.text_disabled).child("·")) } else { d.child(div().flex_none().ml(px(5.)).w(px(1.)).h(px(16.)).bg(ui.border)) });
        // The step text is often cut off: resting on it shows the sidebar's card for this tab.
        let hover_id = format!("strip:{}", tab.map(|t| t.id.as_str()).unwrap_or(""));
        let carded = ws.card.as_deref() == Some(hover_id.as_str()) && matches!(ws.overlay, crate::overlay::Overlay::None);
        let step = detail.filter(|d| !d.is_empty()).map(|d| {
            div()
                .id("strip-step")
                .relative()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.row_hovered(hover_id.clone(), *hovered, cx)))
                .when(carded, |d| {
                    d.child(div().absolute().top(px(32.)).left(px(-8.)).child(
                        gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(8.)).child(crate::sidebar::card(ws, ws.active, cx))).with_priority(1),
                    ))
                })
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .when(!ui.prism, |d| d.child(div().flex_none().w(px(1.)).h(px(16.)).bg(ui.border)))
                .child(div().min_w_0().relative().top(if ui.prism { px(0.) } else { n_step }).truncate().text_size(px(if ui.prism { 11.5 } else { 12.5 })).text_color(ui.text_tertiary).child(d))
        });
        (status, step)
    });
    let (chip, step) = match chip {
        Some((c, s)) => (Some(c), s),
        None => (None, None),
    };
    // E: loud states tint the whole strip, with a 2 px top edge in their color.
    let alarm = agent.and_then(|a| match a.status {
        Status::NeedsInput { .. } => Some(ui.status_needs),
        Status::Error { .. } => Some(ui.status_error),
        _ => None,
    });

    // Context meter: gray, amber from 70%, red from 90%. A Claude tab's opens the context
    // popover (canvas v3-au).
    let details = agent.is_some_and(crate::context_ui::has_details);
    let ctx = agent.filter(|a| a.status != Status::Ended).and_then(crate::context_ui::fill).map(|(p, used, window)| {
        let c = if p >= 90 { ui.status_error } else if p >= 70 { ui.status_needs } else { ui.text_quiet };
        let k = |n: u64| if n >= 1_000_000 { format!("{}M", n / 1_000_000) } else { format!("{}k", n / 1000) };
        let tip = format!("Context window: {} of {} tokens used ({p}%)", k(used), k(window));
        let open = matches!(ws.overlay, Overlay::Context { .. });
        div()
            .id("context-meter")
            .tooltip(crate::tooltip::text(ui, tip))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .h(px(24.))
            .rounded(ui.r(5.))
            .when(open, |d| d.bg(ui.bg_selected))
            .when(details, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_selected))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                        let p = ev.position();
                        let at = gpui::point(p.x - px(160.), p.y + px(16.));
                        this.open_overlay(Overlay::Context { at }, window, cx);
                        this.context_tick(cx);
                    }))
            })
            .child(div().w(px(44.)).h(px(4.)).rounded(px(2.)).bg(ui.border).child(div().w(px(44. * p as f32 / 100.)).h(px(4.)).rounded(px(2.)).bg(c)))
            .child(mono(format!("{p}%"), if p >= 70 { c } else { ui.text_tertiary }))
    });

    let needs = matches!(agent.map(|a| &a.status), Some(Status::NeedsInput { .. }));
    let outputs = ws.tabs.get(ws.active).map(|t| t.outputs_count()).unwrap_or(0);
    let fresh = ws.outputs_new(ws.active);
    let top = agent.and_then(|a| top_output(ws, a));

    // Prism: the title over its project, and a word in color only when it needs you. What the
    // agent is doing is in its sidebar row; the branch and context are in the right-hand pane.
    let prism = ui.prism;
    let page = ws.overview_page();
    let title = if page { "Overview".to_string() } else { title };
    let agent = agent.filter(|_| !page);
    let (chip, step) = if prism { (None, None) } else { (chip, step) };
    let paned = prism && !page && (ws.panel.open || ws.viewer.is_some());
    let under = prism.then(|| {
        let loud = agent.and_then(|a| match &a.status {
            Status::NeedsInput { .. } => Some("Needs you"),
            Status::Error { .. } => Some("Error"),
            _ => None,
        });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.))
            .line_height(px(14.))
            .text_color(ui.text_secondary)
            .child(div().min_w_0().truncate().child(if page { crate::overview::counts(ws) } else { project.clone() }))
            .when_some(loud.zip(alarm), |d, (l, c)| d.child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c).child(l)))
    });
    let ctx = ctx.filter(|_| !prism || !page && agent.and_then(crate::context_ui::fill).is_some_and(|f| f.0 >= 70));
    let mut top = top;

    div()
        .id("titlebar")
        .h(px(ws.bar_h()))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(12.))
        // The capsules sit a little above the band's middle.
        .when(prism, |d| d.pb(px(crate::prism::BAR_H - 2. * crate::prism::CAPSULE_TOP - crate::prism::CAPSULE_H)))
        .pr(px(12.))
        .pl(px(match ws.sidebar_shown() {
            _ if prism => crate::prism::bar_left(ws),
            crate::rail::Shown::Full(_) => 18.,
            // The traffic lights straddle the rail and the strip.
            crate::rail::Shown::Rail => 84. - crate::rail::RAIL_W,
            crate::rail::Shown::Hidden => 84.,
        }))
        .relative()
        .bg(ws.term_bg())
        // Prism says it in the line under the title and with Open prompt.
        .when_some(alarm.filter(|_| !prism), |d, c| {
            d.bg(gpui::Hsla::blend(ui.bg_terminal, c.opacity(0.06)).opacity(ws.config.window.alpha()))
                .child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(c))
        })
        .when(!prism, |d| d.border_b_1().border_color(ui.border))
        .on_mouse_down(MouseButton::Left, crate::prism::drag_window)
        // Prism has no ⋯ button: its menu opens on a right-click.
        .when(prism, |d| {
            d.on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                this.open_overlay(Overlay::MoreMenu { at: ev.position }, window, cx);
            }))
        })
        .when(prism, |d| d.children(crate::prism::leading(ws, cx)))
        // Collapsed by dragging (maybe by mistake): an obvious way back, beside the traffic lights.
        .when(!prism && !matches!(ws.sidebar_shown(), crate::rail::Shown::Full(_)), |d| {
            d.child(
                div()
                    .id("show-sidebar")
                    .flex_none()
                    .size(px(26.))
                    .rounded(ui.r(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleSidebar), cx))
                    .tooltip(crate::tooltip::text(ui, format!("Show sidebar  {}", crate::keymap::display_for(&crate::actions::ToggleSidebar, &ws.config.keys))))
                    .child(crate::icons::sidebar(ui.text_secondary)),
            )
        })
        .children(chip)
        .when(agent.is_none(), |d| d.children(crate::import_ui::was_running(ws, cx)))
        .when_some(under, |d, under| {
            d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    // A narrow pane cuts the line short instead of running it under the buttons.
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_size(px(15.)).line_height(px(19.)).font_weight(FontWeight::BOLD).text_color(ui.text_primary).child(title.clone()))
                    .child(under),
            )
        })
        .when(!prism, |d| d.child(div().flex_none().max_w(px(360.)).truncate().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(title.clone()))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .text_color(ui.text_tertiary)
                .when(!project.eq_ignore_ascii_case(&title), |d| d.child(div().relative().top(n_project).child(project.clone())))
                .when_some(branch, |d, b| {
                    d.when(!project.eq_ignore_ascii_case(&title), |d| d.child(div().relative().top(n_project).text_color(ui.text_disabled).child("›")))
                        .child(div().relative().top(n_branch).text_size(px(11.5)).font_family(MONO).child(b))
                }),
        )
)
        .map(|d| match step {
            Some(step) => d.child(step),
            None if prism => d,
            None => d.child(div().flex_1()),
        })
        .children(tab.and_then(|t| t.panes.zoomed.map(|z| (z, t))).map(|(z, t)| {
            // Zoomed (canvas v3-ap): which pane, of how many, and the key back.
            let n = t.panes.layout.leaves();
            let pos = n.iter().position(|p| *p == z).unwrap_or(0) + 1;
            let key = crate::keymap::display_for(&crate::actions::ZoomPane, &ws.config.keys);
            div()
                .id("zoomed")
                .flex_none()
                .text_size(px(12.))
                .text_color(ui.text_tertiary)
                .cursor_pointer()
                .hover(move |d| d.text_color(ui.text_secondary))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| this.toggle_zoom(window, cx)))
                .child(format!("Zoomed · {pos} of {} panes · {key}", n.len()))
        }))
        .children(crate::broadcast::chip(ws, cx))
        .children(ctx)
        .when(needs && !page, |d| {
            d.child(
                div()
                    .id("open-prompt")
                    .flex_none()
                    .h(px(if prism { crate::prism::CAPSULE_H } else { 26. }))
                    .px(px(if prism { 14. } else { 10. }))
                    .flex()
                    .items_center()
                    .rounded(ui.cap(6., crate::prism::CAPSULE_H))
                    .bg(ui.status_needs)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if prism { t1k_themes::on_hsla(ui.status_needs) } else { ui.bg_sidebar })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| this.go_to_prompt(window, cx)))
                    .child("Open prompt"),
            )
        })
        // Triggers paused (canvas v3-az): a quiet reminder, click to resume.
        .when(ws.config.triggers_paused && !ws.config.triggers.is_empty(), |d| {
            d.child(
                div()
                    .id("triggers-paused")
                    .flex_none()
                    .h(px(22.))
                    .px(px(7.))
                    .rounded(ui.r(5.))
                    .flex()
                    .items_center()
                    .text_size(px(11.5))
                    .text_color(ui.text_tertiary)
                    .border_1()
                    .border_color(ui.border)
                    .cursor_pointer()
                    .hover(move |d| d.text_color(ui.text_primary))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_triggers_paused(cx)))
                    .child("Triggers paused"),
            )
        })
        // With more than one window, which one this is (canvas v3-aq).
        .when(crate::windows::count() > 1, |d| {
            d.child(div().flex_none().text_size(px(11.5)).text_color(ui.text_tertiary).child(ws.window_name()))
        })
        // With the sidebar hidden, the usage meter moves here.
        .children((!matches!(ws.sidebar_shown(), crate::rail::Shown::Full(_))).then(|| crate::secure_input::indicator(ws, "secure-strip", cx)).flatten())
        .children((!matches!(ws.sidebar_shown(), crate::rail::Shown::Full(_))).then(|| crate::usage::meter(ws, "usage-strip", cx)).flatten())
        .when_some(top.take_if(|_| prism).filter(|_| !paned && !page), |d, t| d.child(crate::prism::capsule(ws).child(top_half(ws, t, fresh, cx))))
        .when(prism && !paned, |d| d.child(crate::prism::trailing(ws, outputs, fresh, cx)))
        .when(!prism, |d| d.child(outputs_button(ws, outputs, fresh, top, cx))
        .child(
            div()
                .id("more")
                .flex_none()
                .w(px(28.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(ui.r(6.))
                .text_size(px(16.))
                .text_color(ui.text_quiet)
                .hover(move |d| d.bg(ui.bg_hover).text_color(ui.text_primary))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                    let p = ev.position();
                    this.open_overlay(Overlay::MoreMenu { at: gpui::point(p.x - px(220.), p.y + px(16.)) }, window, cx);
                }))
                .child("⋯"),
        ))
}

impl Workspace {
    /// Needs you: focus the terminal at the bottom, where Claude's question is.
    pub fn go_to_prompt(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if let Some(t) = self.tabs.get(self.active) {
            let view = t.view.clone();
            view.update(cx, |v, cx| {
                v.terminal.scroll_to_bottom();
                cx.notify();
            });
            let h = gpui::Focusable::focus_handle(view.read(cx), cx);
            window.focus(&h);
        }
    }
}

/// The one output worth a direct link from the strip (design v3-l): an open PR with its
/// checks, then a merged PR, then an artifact or doc, then a ticket. Commits, files and
/// plain URLs never take the slot.
pub struct TopOutput {
    /// Small glyph before the label (CI state for PRs).
    glyph: Option<(&'static str, gpui::Hsla)>,
    kind: &'static str,
    label: String,
    url: String,
    tooltip: String,
    /// PRs: GitHub's color for the PR's state, on the "PR" label.
    state: Option<gpui::Hsla>,
    /// Artifacts: the icon kind shown before the title.
    artifact: Option<String>,
    /// PRs gh has told us about: number and info, for the hover card (v3-aj).
    pr: Option<(u64, crate::outputs_panel::PrInfo)>,
}

fn top_output(ws: &Workspace, a: &t1k_agent::AgentState) -> Option<TopOutput> {
    let ui = ws.ui;
    let pr = |merged_wanted: bool| {
        a.own_prs().into_iter().rev().find_map(|(n, url)| {
            let info = ws.panel.prs.get(url).cloned().flatten();
            let merged = info.as_ref().is_some_and(|i| i.state == "MERGED");
            let closed = info.as_ref().is_some_and(|i| i.state == "CLOSED");
            if closed || merged != merged_wanted {
                return None;
            }
            let gh = crate::github::pr_state(info.as_ref().map(|i| i.state.as_str()).unwrap_or("OPEN"), info.as_ref().is_some_and(|i| i.draft)).1;
            let (glyph, tip) = match info.as_ref().map(|i| i.checks) {
                _ if merged => (("✓", crate::github::merged()), "merged".to_string()),
                Some((_, bad, _)) if bad > 0 => (("✗", crate::github::closed()), format!("{bad} checks failing")),
                Some((_, _, wait)) if wait > 0 => (("●", crate::github::pending()), "checks running".into()),
                Some((ok, _, _)) if ok > 0 => (("✓", crate::github::open()), "checks passed".into()),
                _ => (("●", ui.text_disabled), "no checks yet".into()),
            };
            let card = info.map(|i| (*n, i));
            Some(TopOutput { glyph: Some(glyph), kind: "PR", label: format!("#{n}"), url: url.clone(), tooltip: format!("Open PR #{n} · {tip}"), state: Some(gh), artifact: None, pr: card })
        })
    };
    let other = |kinds: &[Kind], name: &'static str| {
        // A page the session published beats one it only mentioned.
        let published = a.outputs.iter().rev().find(|o| kinds.contains(&o.kind) && !(o.kind == Kind::Artifact && o.icon.is_none()));
        published.or_else(|| a.outputs.iter().rev().find(|o| kinds.contains(&o.kind))).map(|o| {
            // Artifacts (v3-ae): their type's icon and title; the id never shows.
            let artifact = (o.kind == Kind::Artifact).then(|| o.icon.clone().unwrap_or_else(|| "link".into()));
            let label: String = if artifact.is_some() { o.label.clone() } else { o.label.chars().take(22).collect() };
            let tooltip = match (&artifact, &o.detail) {
                (Some(_), Some(d)) => format!("{}\n{d}\nclaude.ai · click to open", o.label),
                (Some(_), None) if o.icon.is_none() => "Artifact\nOnly its link was mentioned; it wasn't seen being published.\nclaude.ai · click to open".to_string(),
                (Some(_), None) => format!("{}\nclaude.ai · click to open", o.label),
                _ => format!("Open {}", o.label),
            };
            TopOutput { glyph: None, kind: name, label, url: o.target.clone(), tooltip, state: None, artifact, pr: None }
        })
    };
    pr(false).or_else(|| pr(true)).or_else(|| other(&[Kind::Artifact, Kind::Doc], "")).or_else(|| other(&[Kind::Ticket], ""))
}

/// H2: [tray + count | top output]. The left half opens the panel, the right half the output.
fn outputs_button(ws: &Workspace, n: usize, fresh: bool, top: Option<TopOutput>, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let open = ws.panel.open;
    // Each half rounds its own outer corners: overflow clipping is rectangular, so a fill
    // would otherwise show square corners inside the rounded border.
    let split = top.is_some();
    let left = div()
        .id("outputs-toggle")
        .h_full()
        .px(px(7.))
        .map(|d| if split { d.rounded_l(ui.r(5.)) } else { d.rounded(ui.r(5.)) })
        .flex()
        .items_center()
        .gap(px(5.))
        .when(open, |d| d.bg(ui.bg_selected))
        .hover(move |d| d.bg(ui.bg_selected))
        .tooltip(crate::tooltip::text(ui, if n == 0 { "Outputs · none yet".to_string() } else { format!("Outputs · {n}") }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _, cx| this.toggle_outputs(cx)))
        .child(crate::icons::tray(if n == 0 { ui.text_disabled } else if open { ui.text_primary } else { ui.text_secondary }))
        .when(n > 0, |d| {
            d.child(
                div()
                    .text_color(if fresh { ui.accent } else { ui.text_secondary })
                    .font_weight(if fresh { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .child(n.to_string()),
            )
        });
    let framed = n > 0;
    div()
        .flex_none()
        .h(px(26.))
        .rounded(ui.r(6.))
        .overflow_hidden()
        .flex()
        .items_center()
        .text_size(px(12.))
        .line_height(px(14.))
        .when(framed, |d| d.border_1().border_color(ui.border))
        .child(left)
        .children(top.map(|t| div().flex().items_center().h_full().child(div().w(px(1.)).h(px(14.)).bg(ui.border)).child(top_half(ws, t, fresh, cx))))
}

/// The direct link to a tab's top output: its checks or icon, and its number or title.
fn top_half(ws: &Workspace, t: TopOutput, fresh: bool, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let ui = ws.ui;
    let _ = cx;
    if ui.prism {
        return prism_top(ws, t, fresh).into_any_element();
    }
    let url = t.url.clone();
                    div()
                        .id("top-output")
                        .map(|d| if ui.prism { d.h(px(26.)).rounded(px(13.)).text_size(px(12.5)) } else { d.h_full().rounded_r(px(5.)) })
                        .pl(px(if ui.prism { 10. } else { 7. }))
                        .pr(px(if ui.prism { 10. } else { 8. }))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_color(if fresh { ui.accent } else { ui.text_secondary })
                        .hover(move |d| d.bg(ui.bg_selected).text_color(ui.text_primary))
                        .map(|d| match t.pr {
                            Some((number, info)) => {
                                let started = ws.started;
                                d.tooltip(move |_, cx| cx.new(|_| crate::outputs_panel::PrTip { ui, number, info: info.clone(), started }).into())
                            }
                            None => d.tooltip(crate::tooltip::text(ui, t.tooltip)),
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .gap(px(6.))
                        .children(t.glyph.map(|(g, c)| div().text_size(px(10.)).text_color(c).child(g)))
                        .children(t.artifact.as_deref().map(|a| crate::icons::artifact(a, ui.text_secondary, 16.)))
                        .when(!t.kind.is_empty(), |d| d.child(div().when_some(t.state, |d, c| d.text_color(c).font_weight(FontWeight::SEMIBOLD)).child(t.kind)))
                        .child(div().max_w(px(180.)).truncate().font_family(if t.kind == "PR" { "JetBrains Mono" } else { ".SystemUIFont" }).when(t.kind == "PR", |d| d.text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD)).child(t.label))
                        .into_any_element()
}

/// Prism: the same link as one quiet label, with the check in color.
fn prism_top(ws: &Workspace, t: TopOutput, fresh: bool) -> impl IntoElement {
    let (ui, url, started) = (ws.ui, t.url.clone(), ws.started);
    let label = if t.kind.is_empty() { t.label } else { format!("{} {}", t.kind, t.label) };
    let mark = t.glyph.map(|(g, c)| match g {
        "✓" => crate::round_icons::draw("check", if t.state == Some(crate::github::merged()) { c } else { ui.status_done }, 12.),
        "✗" => crate::round_icons::draw("close", ui.status_error, 12.),
        _ => div().size(px(7.)).rounded_full().bg(c).into_any_element(),
    });
    div()
        .id("top-output")
        .h_full()
        .px(px(14.))
        .rounded(px(crate::prism::CAPSULE_H / 2.))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if fresh { ui.accent } else { ui.text_primary })
        .hover(move |d| d.bg(ui.sidebar_selected))
        .map(|d| match t.pr {
            Some((number, info)) => d.tooltip(move |_, cx| cx.new(|_| crate::outputs_panel::PrTip { ui, number, info: info.clone(), started }).into()),
            None => d.tooltip(crate::tooltip::text(ui, t.tooltip)),
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .children(mark)
        .children(t.artifact.as_deref().map(|a| crate::icons::artifact(a, ui.text_primary, 16.)))
        .child(div().max_w(px(180.)).truncate().child(label))
}
