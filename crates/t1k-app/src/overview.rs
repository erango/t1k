//! ⌘O overview (canvas v3-bj): tabs in lanes by what you need to do with them, cards as big
//! as they are urgent. Read-only: answering an agent always happens in its tab.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Hsla, SharedString};
use t1k_agent::Status;

use crate::workspace::{Tab, Workspace};

/// Needs you, To review, Working, Quiet.
pub const LANES: usize = 4;
const NEEDS: usize = 0;
const REVIEW: usize = 1;
const WORKING: usize = 2;
const QUIET: usize = 3;
/// More working tabs than this turn into dense rows.
const DENSE_AFTER: usize = 6;

/// The lane a tab belongs in.
pub fn lane_of(t: &Tab) -> usize {
    if t.needs_you() {
        NEEDS
    } else if t.unread {
        REVIEW
    } else if t.status() == Some(&Status::Working) || t.watching().is_some() {
        WORKING
    } else {
        QUIET
    }
}

fn since(t: &Tab) -> Option<Instant> {
    t.agent.as_ref().map(|a| a.since)
}

/// Tab indices per lane, in the order shown: the longest waiting first, the newest result
/// first, the longest running first, then the sidebar's order.
pub fn lanes(ws: &Workspace) -> [Vec<usize>; LANES] {
    let mut out: [Vec<usize>; LANES] = Default::default();
    for i in ws.visual_order() {
        out[lane_of(&ws.tabs[i])].push(i);
    }
    let now = Instant::now();
    let at = |i: &usize| since(&ws.tabs[*i]).unwrap_or(now);
    out[NEEDS].sort_by_key(at);
    out[REVIEW].sort_by_key(|i| std::cmp::Reverse(at(i)));
    out[WORKING].sort_by_key(at);
    out
}

/// The lanes as one list, for the selection.
pub fn flat(l: &[Vec<usize>; LANES]) -> Vec<usize> {
    l.iter().flatten().copied().collect()
}

/// (lane, position in it) of a flat selection.
pub fn locate(l: &[Vec<usize>; LANES], selected: usize) -> Option<(usize, usize)> {
    let mut n = 0;
    for (k, v) in l.iter().enumerate() {
        if selected < n + v.len() {
            return Some((k, selected - n));
        }
        n += v.len();
    }
    None
}

fn start_of(l: &[Vec<usize>; LANES], lane: usize) -> usize {
    l[..lane].iter().map(Vec::len).sum()
}

/// Where ← → ↑ ↓ take the selection. Up and down walk the lanes in order; left and right jump
/// to the next lane that has tabs, keeping the row (in Quiet, a row of chips, they step along).
pub fn step(l: &[Vec<usize>; LANES], selected: usize, key: &str) -> usize {
    let total: usize = l.iter().map(Vec::len).sum();
    if total == 0 {
        return 0;
    }
    let Some((lane, pos)) = locate(l, selected.min(total - 1)) else { return 0 };
    let sel = selected.min(total - 1);
    let jump = |to: usize| start_of(l, to) + pos.min(l[to].len() - 1);
    match key {
        "up" if lane == QUIET => (0..QUIET).rev().find(|&k| !l[k].is_empty()).map(|k| start_of(l, k)).unwrap_or(sel),
        "up" => sel.saturating_sub(1),
        "down" if lane == QUIET => sel,
        "down" => (sel + 1).min(total - 1),
        "left" if lane == QUIET => sel.saturating_sub(1).max(start_of(l, QUIET)),
        "right" if lane == QUIET => (sel + 1).min(total - 1),
        "left" => (0..lane).rev().find(|&k| !l[k].is_empty() && k != QUIET).map(jump).unwrap_or(sel),
        "right" => (lane + 1..QUIET).find(|&k| !l[k].is_empty()).map(jump).unwrap_or(sel),
        _ => sel,
    }
}

/// Each tab's lane when ⌘O opened, so the next opening can mark what moved since.
pub fn snapshot(ws: &Workspace) -> HashMap<String, usize> {
    ws.tabs.iter().map(|t| (t.id.clone(), lane_of(t))).collect()
}

fn changed(ws: &Workspace, t: &Tab) -> bool {
    // The first opening has nothing to compare with: nothing is new.
    !ws.overview_prev.is_empty() && ws.overview_prev.get(&t.id) != Some(&lane_of(t))
}

fn dur(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m", s / 60)
    } else if s < 86400 {
        format!("{}h", s / 3600)
    } else {
        format!("{}d", s / 86400)
    }
}

fn mono() -> Div {
    div().font_family("JetBrains Mono").text_size(px(11.)).flex_none()
}

fn lane_head(ws: &Workspace, name: &str, n: usize, color: Hsla, note: &str) -> Div {
    let ui = ws.ui;
    div()
        .h(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(name.to_string())
        .child(mono().text_size(px(10.5)).font_weight(FontWeight::NORMAL).child(n.to_string()))
        .child(div().flex_1())
        .child(div().font_weight(FontWeight::NORMAL).text_color(ui.text_quiet).child(note.to_string()))
}

fn new_tag(ws: &Workspace) -> Div {
    let ui = ws.ui;
    div()
        .flex_none()
        .px(px(4.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(ui.r(4.))
        .border_1()
        .border_color(ui.text_tertiary.opacity(0.5))
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ui.text_secondary)
        .child("NEW")
}

fn chip(ws: &Workspace, text: String, dot: Option<Hsla>) -> Div {
    let ui = ws.ui;
    div()
        .flex_none()
        .h(px(20.))
        .px(px(7.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(ui.r(5.))
        .border_1()
        .border_color(ui.border)
        .text_size(px(11.))
        .text_color(ui.text_secondary)
        .when_some(dot, |d, c| d.child(div().size(px(6.)).rounded(ui.r(3.)).bg(c)))
        .child(text)
}

/// The PRs and files a finished tab left, as chips.
fn outputs(ws: &Workspace, t: &Tab) -> Vec<Div> {
    let ui = ws.ui;
    let mut v = Vec::new();
    let Some(a) = &t.agent else { return v };
    for (n, url) in a.own_prs().into_iter().rev().take(2) {
        let info = ws.panel.prs.get(url).cloned().flatten();
        let (dot, ci) = match info.as_ref().map(|p| (p.finished(), p.ci())) {
            Some((true, _)) => (None, info.as_ref().map(|p| p.state.to_lowercase()).unwrap_or_default()),
            Some((_, crate::outputs_panel::Checks::Failing(k))) => (Some(ui.status_error), format!("{k} check{} failed", if k == 1 { "" } else { "s" })),
            Some((_, crate::outputs_panel::Checks::Running)) => (Some(ui.text_tertiary), "checks running".into()),
            Some((_, crate::outputs_panel::Checks::Passing(_))) => (Some(ui.status_done), "checks pass".into()),
            _ => (None, String::new()),
        };
        let review = match info.as_ref().map(|p| p.review()) {
            Some(crate::outputs_panel::Review::Approved(s)) | Some(crate::outputs_panel::Review::Changes(s)) => format!(" · {s}"),
            _ => String::new(),
        };
        let text = if ci.is_empty() { format!("#{n}") } else { format!("#{n} {ci}{review}") };
        v.push(chip(ws, text, dot));
    }
    let files = a.outputs.iter().filter(|o| !o.target.starts_with("http")).count();
    if files > 0 {
        v.push(chip(ws, format!("{files} file{}", if files == 1 { "" } else { "s" }), None));
    }
    v
}

fn frame(ws: &Workspace, id: String, selected: bool, rim: Option<Hsla>, tab: usize, cx: &mut Context<Workspace>) -> gpui::Stateful<Div> {
    let ui = ws.ui;
    let border = if selected { ui.accent } else { rim.map(|c| c.opacity(0.35)).unwrap_or(ui.border) };
    div()
        .id(SharedString::from(id))
        .flex_none()
        .rounded(ui.r(10.))
        .bg(ui.bg_raised)
        .border_1()
        .border_color(border)
        .when(selected, |d| d.shadow_md())
        .hover(move |d| d.bg(ui.bg_hover))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.close_overlay(window, cx);
            this.activate(tab, window, cx);
        }))
}

fn head_row(ws: &Workspace, i: usize, right: String, right_color: Hsla, cx: &Context<Workspace>) -> Div {
    let ui = ws.ui;
    let t = &ws.tabs[i];
    let _ = cx;
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .child(crate::sidebar::glyph(t, ui, ws.started, t.program.is_some(), 1.))
        .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(ui.text_primary).child(t.title()))
        .child(div().flex_none().text_size(px(12.)).text_color(ui.text_tertiary).child(ws.group_label(&t.group)))
        .when(changed(ws, t), |d| d.child(new_tag(ws)))
        .child(div().flex_1())
        .child(mono().text_color(right_color).child(right))
}

fn needs_card(ws: &Workspace, i: usize, selected: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let t = &ws.tabs[i];
    let error = matches!(t.status(), Some(Status::Error { .. }));
    let rim = if error { ui.status_error } else { ui.status_needs };
    let waited = since(t).map(|s| s.elapsed()).map(dur);
    let right = match (error, waited) {
        (true, Some(w)) => format!("stopped {w}"),
        (false, Some(w)) => format!("waiting {w}"),
        _ if t.reminder_due => "reminder".into(),
        _ => String::new(),
    };
    let ask = if t.reminder_due && !t.status().is_some_and(Status::needs_you) {
        "Your reminder went off.".to_string()
    } else {
        t.subtitle()
    };
    let lines = t.view.read(cx).terminal.last_output_lines(4);
    let n = lines.len();
    let screen = div()
        .flex_none()
        .rounded(ui.r(6.))
        .bg(ui.bg_terminal)
        .border_1()
        .border_color(ui.border)
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_col()
        .font_family("JetBrains Mono")
        .text_size(px(10.5))
        .children(lines.into_iter().enumerate().map(move |(j, l)| {
            div().h(px(16.)).truncate().text_color(if j + 1 == n { if error { ui.status_error } else { ui.text_primary } } else { ui.text_tertiary }).child(l)
        }));
    frame(ws, format!("ov-{}", t.id), selected, Some(rim), i, cx)
        .p(px(12.))
        .px(px(14.))
        .flex()
        .flex_col()
        .gap(px(9.))
        .child(head_row(ws, i, right, rim, cx))
        .child(div().text_size(px(13.)).line_height(px(18.)).text_color(ui.text_primary).line_clamp(3).child(ask))
        .when(n > 0, |d| d.child(screen))
        .into_any_element()
}

fn review_card(ws: &Workspace, i: usize, selected: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let t = &ws.tabs[i];
    let done = since(t).map(|s| format!("done {}", dur(s.elapsed()))).unwrap_or_default();
    let recap = t.agent.as_ref().and_then(|a| a.recap.clone()).unwrap_or_else(|| t.subtitle());
    let chips = outputs(ws, t);
    frame(ws, format!("ov-{}", t.id), selected, None, i, cx)
        .p(px(12.))
        .px(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head_row(ws, i, done, ui.text_tertiary, cx))
        .child(div().text_size(px(12.5)).line_height(px(18.)).text_color(ui.text_secondary).line_clamp(2).child(recap))
        .when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).children(chips)))
        .into_any_element()
}

fn working_row(ws: &Workspace, i: usize, selected: bool, dense: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let t = &ws.tabs[i];
    let elapsed = since(t).map(|s| dur(s.elapsed())).unwrap_or_default();
    let now = t.subtitle();
    let base = frame(ws, format!("ov-{}", t.id), selected, None, i, cx).flex().items_center().gap(px(10.)).px(px(12.));
    if dense {
        return base
            .h(px(32.))
            .rounded(ui.r(7.))
            .child(crate::sidebar::glyph(t, ui, ws.started, t.program.is_some(), 0.8))
            .child(div().flex_none().max_w(px(200.)).truncate().text_size(px(12.5)).text_color(ui.text_primary).child(t.title()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(ui.text_tertiary).child(now))
            .child(mono().text_color(ui.text_tertiary).child(elapsed))
            .into_any_element();
    }
    base.h(px(54.))
        .rounded(ui.r(8.))
        .child(crate::sidebar::glyph(t, ui, ws.started, t.program.is_some(), 1.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(div().min_w_0().truncate().text_size(px(13.)).text_color(ui.text_primary).child(t.title()))
                        .child(div().flex_none().text_size(px(11.5)).text_color(ui.text_tertiary).child(ws.group_label(&t.group)))
                        .when(changed(ws, t), |d| d.child(new_tag(ws))),
                )
                .child(div().truncate().text_size(px(11.5)).text_color(ui.text_tertiary).child(now)),
        )
        .child(mono().text_color(ui.text_tertiary).child(elapsed))
        .into_any_element()
}

fn quiet_chip(ws: &Workspace, i: usize, selected: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let t = &ws.tabs[i];
    frame(ws, format!("ov-{}", t.id), selected, None, i, cx)
        .h(px(28.))
        .rounded(ui.r(7.))
        .pl(px(6.))
        .pr(px(10.))
        .flex()
        .items_center()
        .gap(px(7.))
        .child(crate::sidebar::glyph(t, ui, ws.started, t.program.is_some(), 0.8))
        .child(div().max_w(px(260.)).truncate().text_size(px(12.)).text_color(ui.text_secondary).child(t.title()))
        .child(div().text_size(px(12.)).text_color(ui.text_quiet).child(ws.group_label(&t.group)))
        .into_any_element()
}

fn empty(ws: &Workspace, title: &str, text: String) -> AnyElement {
    let ui = ws.ui;
    div()
        .flex_none()
        .rounded(ui.r(10.))
        .border_1()
        .border_dashed()
        .border_color(ui.border)
        .px(px(16.))
        .py(px(14.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(13.5)).text_color(ui.text_primary).child(title.to_string()))
        .when(!text.is_empty(), |d| d.child(div().text_size(px(12.5)).line_height(px(18.)).text_color(ui.text_tertiary).child(text)))
        .into_any_element()
}

fn lane(id: &'static str, head: Div, items: Vec<AnyElement>, grow: f32) -> AnyElement {
    div()
        .flex_grow()
        .flex_basis(gpui::relative(grow))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(head)
        .child(div().id(id).flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(10.)).children(items))
        .into_any_element()
}

fn others(ws: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let ui = ws.ui;
    // Other windows (canvas v3-aq): their tabs as chips under this window's, needs-you first.
    let mut others_el = div().flex().flex_col().gap(px(10.));
    for o in crate::windows::others(ws.hub_id) {
        let Ok(e) = o.handle.entity(cx) else { continue };
        let ow = e.read(cx);
        let mut idx = ow.visual_order();
        idx.sort_by_key(|&i| lane_of(&ow.tabs[i]));
        let mut row = div().flex().flex_wrap().items_center().gap(px(8.)).child(
            div().mr(px(6.)).text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_tertiary).child(format!("WINDOW · {}", o.name.to_uppercase())),
        );
        for i in idx {
            let t = &ow.tabs[i];
            let id = t.id.clone();
            let w = o.handle;
            row = row.child(
                div()
                    .id(SharedString::from(format!("ov-other-{id}")))
                    .h(px(28.))
                    .pl(px(6.))
                    .pr(px(10.))
                    .rounded(ui.r(7.))
                    .bg(ui.bg_raised)
                    .border_1()
                    .border_color(ui.border)
                    .hover(move |d| d.bg(ui.bg_hover))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(crate::sidebar::glyph(t, ui, ow.started, t.program.is_some(), 0.8))
                    .child(div().max_w(px(260.)).truncate().text_size(px(12.)).text_color(ui.text_secondary).child(t.title()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_overlay(window, cx);
                        let id = id.clone();
                        cx.defer(move |cx| {
                            let _ = w.update(cx, |ws, window, cx| {
                                window.activate_window();
                                if let Some(ix) = ws.tabs.iter().position(|t| t.id == id) {
                                    ws.activate(ix, window, cx);
                                }
                            });
                        });
                    })),
            );
        }
        others_el = others_el.child(row);
    }
    others_el
}

impl Workspace {
    /// Prism shows the overview as a page in the terminal's place, not over everything.
    pub fn overview_page(&self) -> bool {
        self.prism() && matches!(self.overlay, crate::overlay::Overlay::Overview { .. }) && !self.setup_samples()
    }
}

/// "3 need you, 2 to review, 4 working": the page's line under its title.
pub fn counts(ws: &Workspace) -> String {
    let l = lanes(ws);
    let needs = match l[NEEDS].len() {
        0 => "Nothing needs you".to_string(),
        1 => "1 needs you".to_string(),
        n => format!("{n} need you"),
    };
    let mut parts = vec![needs];
    for (lane, word) in [(REVIEW, "to review"), (WORKING, "working"), (QUIET, "quiet")] {
        if !l[lane].is_empty() {
            parts.push(format!("{} {word}", l[lane].len()));
        }
    }
    parts.join(", ")
}

/// Between the page's cards.
const GAP: f32 = 14.;
/// From the terminal side's edges to the page's content.
const SIDE: f32 = 28.;

/// How many of each lane sit beside each other on the page.
pub fn columns(ws: &Workspace, window: &gpui::Window) -> [usize; LANES] {
    let w = f32::from(window.viewport_size().width) - ws.content_x() - 2. * SIDE;
    let cards = ((w + GAP) / (260. + GAP)).floor().clamp(1., 3.) as usize;
    let rows = if w >= 640. { 2 } else { 1 };
    [cards, 1, rows, rows]
}

/// Where ← → ↑ ↓ take the selection on the page: along a row, then row by row down through
/// the sections, keeping the column where there is one.
pub fn step_page(l: &[Vec<usize>; LANES], selected: usize, key: &str, cols: [usize; LANES]) -> usize {
    let total: usize = l.iter().map(Vec::len).sum();
    let sel = selected.min(total.saturating_sub(1));
    let Some((lane, pos)) = locate(l, sel) else { return 0 };
    let (c, n) = (cols[lane].max(1), l[lane].len());
    let col = pos % c;
    match key {
        "right" if col + 1 < c && pos + 1 < n => sel + 1,
        "left" if col > 0 => sel - 1,
        "down" if pos / c < (n - 1) / c => sel - pos + (pos + c).min(n - 1),
        "down" => (lane + 1..LANES).find(|&k| !l[k].is_empty()).map(|k| start_of(l, k) + col.min(cols[k].max(1) - 1).min(l[k].len() - 1)).unwrap_or(sel),
        "up" if pos >= c => sel - c,
        "up" => (0..lane)
            .rev()
            .find(|&k| !l[k].is_empty())
            .map(|k| {
                let (ck, nk) = (cols[k].max(1), l[k].len());
                start_of(l, k) + ((nk - 1) / ck * ck + col.min(ck - 1)).min(nk - 1)
            })
            .unwrap_or(sel),
        _ => sel,
    }
}

/// "5 min", "2 hr", "3 days".
fn words(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0 => "under a min".into(),
        1..=59 => format!("{m} min"),
        60..=1439 => format!("{} hr", m / 60),
        1440..=2879 => "1 day".into(),
        _ => format!("{} days", m / 1440),
    }
}

/// What the page says of a finished tab's newest PR, in its color: what stands in the way.
fn pr_word(ws: &Workspace, t: &Tab) -> Option<(String, Hsla)> {
    use crate::outputs_panel::{Checks, Review};
    let ui = ws.ui;
    let prs = t.agent.as_ref()?.own_prs();
    let (n, url) = prs.last()?;
    let Some(p) = ws.panel.prs.get(url).cloned().flatten() else { return Some((format!("#{n}"), ui.text_secondary)) };
    let (word, color) = match (p.finished(), p.ci(), p.review()) {
        (true, ..) => (p.state.to_lowercase(), ui.text_secondary),
        (_, Checks::Failing(k), _) => (format!("{k} check{} failed", if k == 1 { "" } else { "s" }), ui.status_error),
        (_, _, Review::Changes(_)) => ("Changes requested".into(), ui.status_needs),
        (_, Checks::Running, _) => ("Checks running".into(), ui.text_secondary),
        (_, _, Review::Approved(_)) => ("Approved".into(), ui.status_done),
        (_, Checks::Passing(_), _) => ("Checks passed".into(), ui.status_done),
        _ => ("Open".into(), ui.text_secondary),
    };
    Some((format!("#{n}: {word}"), color))
}

/// ⌘O in Prism (canvas board 4): a page of its own, most urgent first. Same tabs, order and
/// keys as Phosphor's lanes.
pub fn page(ws: &Workspace, selected: usize, window: &gpui::Window, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let l = lanes(ws);
    let sel = flat(&l).get(selected).copied();
    let cols = columns(ws, window);
    let card = ui.text_primary.opacity(if ws.theme.is_dark() { 0.065 } else { 0.05 });
    let heading = |t: &'static str| div().h(px(27.)).flex_none().flex().items_center().text_size(px(17.)).font_weight(FontWeight::BOLD).text_color(ui.text_primary).child(t);
    let me = cx.entity();
    let open = |i: usize| {
        let me = me.clone();
        move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            me.update(cx, |this, cx| {
                this.close_overlay(window, cx);
                this.activate(i, window, cx);
            })
        }
    };
    // The selected one's ring, over its edge so nothing moves.
    let ring = |on: bool, r: f32| on.then(|| div().absolute().inset_0().rounded(px(r)).border_2().border_color(ui.accent));
    // Moved here since the overview was last open.
    let news = |t: &Tab| changed(ws, t).then(|| div().id("ov-new").flex_none().size(px(6.)).rounded_full().bg(ui.accent).tooltip(crate::tooltip::text(ui, "New here since you last looked")));
    let section = |t: &'static str, body: AnyElement| div().flex_none().flex().flex_col().gap(px(8.)).child(heading(t)).child(body);

    let mut list = div().id("overview-page").size_full().overflow_y_scroll().px(px(SIDE)).pt(px(14.)).pb(px(SIDE)).flex().flex_col().gap(px(24.));

    if l[NEEDS].is_empty() && l[REVIEW].is_empty() {
        list = list.child(section("Nothing Needs You", div().text_size(px(13.)).text_color(ui.text_secondary).child("Tabs that ask for you or finish show up here.").into_any_element()));
    }
    if !l[NEEDS].is_empty() {
        let mut grid = div().flex().flex_col().gap(px(GAP));
        for row in l[NEEDS].chunks(cols[NEEDS]) {
            let mut line = div().flex().gap(px(GAP));
            for &i in row {
                let t = &ws.tabs[i];
                let error = matches!(t.status(), Some(Status::Error { .. }));
                let asks = t.status().is_some_and(Status::needs_you);
                let waited = since(t).map(|s| words(s.elapsed()));
                let (when, tone) = match (error, waited) {
                    (true, Some(w)) => (format!("Stopped {w} ago"), ui.status_error),
                    (false, Some(w)) if asks => (format!("Waiting {w}"), ui.status_needs),
                    _ => ("Reminder".to_string(), ui.status_needs),
                };
                let ask = if asks || error { crate::sidebar::plain(ui, t.subtitle()) } else { "Your reminder went off".to_string() };
                let tail = t.view.read(cx).terminal.last_output_lines(4);
                line = line.child(
                    div()
                        .id(SharedString::from(format!("ov-{}", t.id)))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h(px(187.))
                        .p(px(16.))
                        .rounded(px(16.))
                        .bg(card)
                        .hover(move |d| d.bg(ui.text_primary.opacity(0.1)))
                        .on_click(open(i))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .child(div().flex_1().min_w_0().truncate().text_color(ui.text_secondary).child(ws.group_label(&t.group)))
                                .children(news(t))
                                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(tone).child(when)),
                        )
                        .child(div().mt(px(9.)).truncate().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(ask))
                        .child(div().mt(px(2.)).truncate().text_size(px(13.)).line_height(px(18.)).text_color(ui.text_secondary).child(t.title()))
                        .when(!tail.is_empty(), |d| {
                            d.child(
                                div()
                                    .mt(px(9.))
                                    .pt(px(10.))
                                    .border_t_1()
                                    .border_color(ui.text_primary.opacity(0.12))
                                    .flex()
                                    .flex_col()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.))
                                    .text_color(ui.text_secondary)
                                    .children(tail.into_iter().map(|s| div().h(px(18.)).line_height(px(18.)).truncate().child(s))),
                            )
                        })
                        .children(ring(sel == Some(i), 16.)),
                );
            }
            // A short row's cards stay as wide as the others.
            for _ in row.len()..cols[NEEDS] {
                line = line.child(div().flex_1());
            }
            grid = grid.child(line);
        }
        list = list.child(section("Needs You", grid.into_any_element()));
    }
    if !l[REVIEW].is_empty() {
        let mut group = div().rounded(px(16.)).bg(card).flex().flex_col();
        for (n, &i) in l[REVIEW].iter().enumerate() {
            let t = &ws.tabs[i];
            let recap = t.agent.as_ref().and_then(|a| a.recap.clone()).unwrap_or_else(|| crate::sidebar::plain(ui, t.subtitle()));
            let done = since(t).map(|s| format!("{} ago", words(s.elapsed()))).unwrap_or_default();
            group = group.child(
                div()
                    .id(SharedString::from(format!("ov-{}", t.id)))
                    .relative()
                    .h(px(56.))
                    .px(px(16.))
                    .rounded(px(16.))
                    .hover(move |d| d.bg(ui.text_primary.opacity(0.05)))
                    .on_click(open(i))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .when(n > 0, |d| d.child(div().absolute().top_0().left(px(16.)).right(px(16.)).h(px(1.)).bg(ui.text_primary.opacity(0.12))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .line_height(gpui::relative(1.35))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(t.title()))
                                    .children(news(t)),
                            )
                            .child(div().truncate().text_size(px(12.)).text_color(ui.text_secondary).child(recap)),
                    )
                    .children(pr_word(ws, t).map(|(w, c)| div().flex_none().text_size(px(12.)).text_color(c).child(w)))
                    .child(div().min_w(px(92.)).flex_none().flex().justify_end().text_size(px(12.)).text_color(ui.text_secondary).child(done))
                    .children(ring(sel == Some(i), 16.)),
            );
        }
        list = list.child(section("Ready to Review", group.into_any_element()));
    }
    for (lane, name) in [(WORKING, "Working"), (QUIET, "Quiet")] {
        if l[lane].is_empty() {
            continue;
        }
        let mut grid = div().flex().flex_col();
        for row in l[lane].chunks(cols[lane]) {
            let mut line = div().flex().gap(px(0.));
            for &i in row {
                let t = &ws.tabs[i];
                let mark = if lane == WORKING {
                    crate::sidebar::glyph(t, ui, ws.started, t.program.is_some(), 1.)
                } else {
                    div().size(px(16.)).flex_none().child(crate::app_icon::badge(t, ui, 16.).opacity(0.6))
                };
                let now = if lane == WORKING { crate::sidebar::plain(ui, t.subtitle()) } else { ws.group_label(&t.group) };
                let time = if lane == WORKING { since(t).map(|s| dur(s.elapsed())).unwrap_or_default() } else { String::new() };
                line = line.child(
                    div()
                        .id(SharedString::from(format!("ov-{}", t.id)))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .px(px(16.))
                        .rounded(px(12.))
                        .hover(move |d| d.bg(ui.text_primary.opacity(0.05)))
                        .on_click(open(i))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().absolute().bottom_0().left(px(16.)).right(px(16.)).h(px(1.)).bg(ui.text_primary.opacity(0.1)))
                        .child(mark)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .child(div().flex_shrink().min_w(px(60.)).truncate().text_color(if lane == WORKING { ui.text_primary } else { ui.text_secondary }).child(t.title()))
                                .child(div().flex_1().min_w_0().truncate().text_color(ui.text_secondary).child(now)),
                        )
                        .children(news(t))
                        .child(div().flex_none().text_size(px(12.)).text_color(ui.text_secondary).child(time))
                        .children(ring(sel == Some(i), 12.)),
                );
            }
            for _ in row.len()..cols[lane] {
                line = line.child(div().flex_1().min_w_0().px(px(16.)));
            }
            grid = grid.child(line);
        }
        list = list.child(section(name, grid.into_any_element()));
    }
    list = list.child(others(ws, cx));

    div()
        .id("overlay")
        .size_full()
        .bg(ws.term_bg())
        .track_focus(&ws.overlay_focus)
        .on_key_down(cx.listener(Workspace::overlay_key))
        .child(list)
        .into_any_element()
}

pub fn render(ws: &Workspace, selected: usize, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let l = lanes(ws);
    let sel = flat(&l).get(selected).copied();
    let is = |i: usize| sel == Some(i);

    let needs: Vec<AnyElement> = if l[NEEDS].is_empty() {
        let longest = l[WORKING].first().map(|&i| {
            let t = &ws.tabs[i];
            format!("Longest running: {}, {}.", t.title(), since(t).map(|s| dur(s.elapsed())).unwrap_or_default())
        });
        vec![empty(ws, "Nothing needs you", longest.unwrap_or_default())]
    } else {
        l[NEEDS].iter().map(|&i| needs_card(ws, i, is(i), cx)).collect()
    };
    let review: Vec<AnyElement> = if l[REVIEW].is_empty() {
        vec![empty(ws, "Nothing new to look at", String::new())]
    } else {
        l[REVIEW].iter().map(|&i| review_card(ws, i, is(i), cx)).collect()
    };
    let dense = l[WORKING].len() > DENSE_AFTER;
    let working: Vec<AnyElement> = if l[WORKING].is_empty() {
        vec![empty(ws, "Nothing running", String::new())]
    } else {
        l[WORKING].iter().map(|&i| working_row(ws, i, is(i), dense, cx)).collect()
    };

    let quiet = div()
        .flex_none()
        .pt(px(14.))
        .border_t_1()
        .border_color(ui.border)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(lane_head(ws, "QUIET", l[QUIET].len(), ui.text_tertiary, "").mr(px(6.)))
        .children(l[QUIET].iter().map(|&i| quiet_chip(ws, i, is(i), cx)));

    let others_el = others(ws, cx);

    let new = ws.tabs.iter().filter(|t| changed(ws, t)).count();
    let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut counts = div().flex().gap(px(12.)).font_family("JetBrains Mono").text_size(px(11.5));
    counts = if l[NEEDS].is_empty() {
        counts.child(div().text_color(ui.text_secondary).child("Nothing needs you"))
    } else {
        counts.child(div().text_color(ui.status_needs).child(count(l[NEEDS].len(), "needs you", "need you")))
    };
    counts = counts
        .child(div().text_color(ui.text_secondary).child(format!("{} to review", l[REVIEW].len())))
        .child(div().text_color(ui.text_tertiary).child(format!("{} working · {} quiet", l[WORKING].len(), l[QUIET].len())))
        .when(new > 0, |d| d.child(div().text_color(ui.text_quiet).child(format!("· {new} changed since you last looked"))));
    let key = |k: &str, label: &str| {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .text_color(ui.text_tertiary)
            .child(crate::overlay::shortcut(ui, k))
            .child(label.to_string())
    };

    crate::overlay::scrim(ws, false, cx)
        .bg(ui.bg_chrome.opacity(0.97))
        .flex()
        .flex_col()
        .p(px(32.))
        .pt(px(44.))
        .gap(px(18.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child("Overview"))
                .child(counts)
                .child(div().flex_1())
                .child(div().flex().gap(px(14.)).child(key("↑↓←→", "move")).child(key("↵", "open")).child(key("⌫", "seen")).child(key("esc", "close"))),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(18.))
                .child(lane("ov-needs", lane_head(ws, "NEEDS YOU", l[NEEDS].len(), if l[NEEDS].is_empty() { ui.text_tertiary } else { ui.status_needs }, ""), needs, 1.3))
                .child(lane("ov-review", lane_head(ws, "TO REVIEW", l[REVIEW].len(), ui.text_tertiary, ""), review, 1.0))
                .child(lane("ov-working", lane_head(ws, "WORKING", l[WORKING].len(), ui.text_tertiary, ""), working, 0.9)),
        )
        .child(quiet)
        .child(others_el)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_walk_the_page() {
        // needs: 4 in rows of 3 · review: 2 rows · working: 3 in two columns · quiet: 1
        let l: [Vec<usize>; LANES] = [vec![1, 2, 3, 4], vec![5, 6], vec![7, 8, 9], vec![10]];
        let c = [3, 1, 2, 2];
        let go = |from, key| step_page(&l, from, key, c);
        assert_eq!(go(0, "right"), 1);
        assert_eq!(go(2, "right"), 2, "the row ends there");
        assert_eq!(go(0, "down"), 3);
        assert_eq!(go(1, "down"), 3, "a short last row still catches it");
        assert_eq!(go(3, "down"), 4, "on to the next section");
        assert_eq!(go(5, "down"), 6);
        assert_eq!(go(6, "right"), 7);
        assert_eq!(go(7, "up"), 5);
        assert_eq!(go(8, "down"), 9);
        assert_eq!(go(9, "down"), 9);
        assert_eq!(go(4, "up"), 3);
        assert_eq!(go(0, "up"), 0);
    }

    #[test]
    fn keys_walk_lanes() {
        // needs: 10, 11 · review: 20 · working: 30, 31, 32 · quiet: 40, 41
        let l: [Vec<usize>; LANES] = [vec![10, 11], vec![20], vec![30, 31, 32], vec![40, 41]];
        assert_eq!(locate(&l, 3), Some((WORKING, 0)));
        assert_eq!(step(&l, 0, "down"), 1);
        assert_eq!(step(&l, 1, "down"), 2, "down crosses into the next lane");
        assert_eq!(step(&l, 1, "right"), 2, "row kept where the lane is shorter");
        assert_eq!(step(&l, 2, "right"), 3);
        assert_eq!(step(&l, 4, "right"), 4, "no lane right of Working but Quiet");
        assert_eq!(step(&l, 4, "left"), 2);
        assert_eq!(step(&l, 6, "right"), 7, "Quiet steps along its chips");
        assert_eq!(step(&l, 6, "left"), 6);
        assert_eq!(step(&l, 7, "up"), 3, "up from Quiet goes to Working");
        assert_eq!(step(&l, 7, "down"), 7);
        let empty: [Vec<usize>; LANES] = [vec![], vec![20], vec![], vec![40]];
        assert_eq!(step(&empty, 0, "right"), 0, "skips empty lanes, never into Quiet");
        assert_eq!(step(&empty, 1, "up"), 0);
    }
}
