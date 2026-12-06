//! Right-hand panel listing what sessions produced: PRs (with live state), artifacts, docs,
//! tickets, deploys and edited files. Scope: this tab, its project, or everything.

use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, Div, FontWeight, Hsla, KeyDownEvent, MouseButton, SharedString, Window};
use t1k_agent::outputs::{Kind, Output};
use t1k_themes::UiColors;

use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    #[default]
    Tab,
    Project,
    All,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrInfo {
    pub state: String,
    pub draft: bool,
    pub title: String,
    /// (passed, failed, pending)
    pub checks: (u32, u32, u32),
    /// `reviewDecision`: APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED, or empty when the
    /// repo requires no review.
    pub decision: String,
    /// Logins whose latest review approved / requested changes. Comment-only reviews say
    /// nothing about where the PR stands, so they're left out.
    pub approvers: Vec<String>,
    pub changes: Vec<String>,
    /// When it merged (or closed unmerged); None while open or when gh didn't say.
    pub ended: Option<SystemTime>,
    pub fetched: Instant,
}

/// Where CI stands, worst first: a failing check is what needs a person.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Checks {
    None,
    Failing(u32),
    Running,
    Passing(u32),
}

/// Where review stands, in the card's words.
#[derive(Clone, Debug, PartialEq)]
pub enum Review {
    None,
    Approved(String),
    Changes(String),
    Needed,
}

impl PrInfo {
    /// Merged or closed: nothing left to check or review.
    pub fn finished(&self) -> bool {
        matches!(self.state.as_str(), "MERGED" | "CLOSED")
    }

    pub fn ci(&self) -> Checks {
        match self.checks {
            (_, bad, _) if bad > 0 => Checks::Failing(bad),
            (_, _, wait) if wait > 0 => Checks::Running,
            (ok, _, _) if ok > 0 => Checks::Passing(ok),
            _ => Checks::None,
        }
    }

    pub fn review(&self) -> Review {
        let by = |who: &[String], one: &str, many: String| match who {
            [] => one.to_string(),
            [a] => format!("{one} by {a}"),
            _ => many,
        };
        if self.decision == "CHANGES_REQUESTED" || !self.changes.is_empty() {
            return Review::Changes(by(&self.changes, "Changes requested", format!("Changes requested by {} people", self.changes.len())));
        }
        // Without a required review the decision stays empty, but an approval still says something.
        if self.decision == "APPROVED" || (self.decision.is_empty() && !self.approvers.is_empty()) {
            return Review::Approved(by(&self.approvers, "Approved", format!("{} approvals", self.approvers.len())));
        }
        if self.decision == "REVIEW_REQUIRED" {
            return Review::Needed;
        }
        Review::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelMenu {
    Scope,
    Filter,
}

/// A section heading as shown (canvas v3-bg A: sentence case); its key stays the label.
fn heading(label: &str) -> &'static str {
    match label {
        "PULL REQUESTS" => "Pull requests",
        "DOCS + ARTIFACTS" => "Docs and artifacts",
        "TICKETS" => "Tickets",
        "DEPLOYS" => "Deploys",
        _ => "Files",
    }
}

/// The kinds a section holds, for "Show only" on its heading.
fn section_kind(label: &str) -> Option<Kind> {
    match label {
        "PULL REQUESTS" => Some(Kind::Pr),
        "TICKETS" => Some(Kind::Ticket),
        "DEPLOYS" => Some(Kind::Deploy),
        "FILES" => Some(Kind::File),
        _ => None,
    }
}

#[derive(Default)]
pub struct PanelState {
    pub open: bool,
    /// Width in points: at least `MIN_W`, wider if dragged (its left edge).
    pub width: f32,
    /// Its left edge is being dragged.
    pub(crate) resizing: bool,
    /// Outputs, or Context for a Claude tab (canvas v3-au).
    pub tab: crate::context_ui::PanelTab,
    pub scope: Scope,
    pub filter: Option<Kind>,
    /// The header's open menu: where outputs come from, or which kinds show (canvas v3-bg A).
    pub menu: Option<PanelMenu>,
    /// The folded "N artifact links" row is open.
    pub links_open: bool,
    /// Sections showing everything, past the limit (by section label).
    pub expanded: HashSet<&'static str>,
    /// Sections folded to their heading (canvas v3-bd), by label; kept across launches.
    pub folded: HashSet<String>,
    /// The section heading the arrow keys act on, while the panel has keyboard focus.
    pub cursor: Option<&'static str>,
    /// Section headings in the order last drawn (for ↑↓).
    pub(crate) shown_sections: std::cell::RefCell<Vec<&'static str>>,
    /// FILES lists the files that are gone from disk (canvas v3-at A).
    pub show_deleted: bool,
    pub prs: HashMap<String, Option<PrInfo>>,
    pub(crate) inflight: HashSet<String>,
    /// The PR section's refresh: when it last ran (debounce), and whether it's running.
    pub(crate) refreshed_at: Option<Instant>,
    pub(crate) refreshing: bool,
    /// PR info faked by `T1K_DEBUG_PRS`: gh is never asked, so it isn't overwritten.
    pub(crate) fake: bool,
}

impl Workspace {
    pub fn toggle_section(&mut self, label: &'static str, cx: &mut Context<Self>) {
        if !self.panel.folded.remove(label) {
            self.panel.folded.insert(label.to_string());
        }
        self.save();
        cx.notify();
    }

    /// Keys while a section heading has focus: ↑↓ move between headings, ← folds, → unfolds,
    /// space or ↵ toggles, esc goes back to the terminal.
    fn section_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.panel.shown_sections.borrow().clone();
        let Some(cur) = self.panel.cursor.filter(|c| shown.contains(c)).or_else(|| shown.first().copied()) else { return };
        let at = shown.iter().position(|s| *s == cur).unwrap_or(0);
        let m = &ev.keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return;
        }
        match ev.keystroke.key.as_str() {
            "up" => self.panel.cursor = Some(shown[at.saturating_sub(1)]),
            "down" => self.panel.cursor = Some(shown[(at + 1).min(shown.len() - 1)]),
            "left" if !self.panel.folded.contains(cur) => self.toggle_section(cur, cx),
            "right" if self.panel.folded.contains(cur) => self.toggle_section(cur, cx),
            "space" | "enter" => self.toggle_section(cur, cx),
            "escape" => {
                self.panel.cursor = None;
                self.refocus_terminal(window, cx);
            }
            "left" | "right" => {}
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

const PR_TTL: Duration = Duration::from_secs(300);
/// The refresh button does nothing again this soon after (GitHub's API is shared with gh).
const REFRESH_EVERY: Duration = Duration::from_secs(5);
/// gh calls a refresh runs at once.
const REFRESH_PARALLEL: usize = 6;

/// `gh pr view` → state, title, CI and review. None if gh is missing or the PR isn't
/// reachable. Still one request per PR.
fn fetch_pr(url: &str) -> Option<PrInfo> {
    let out = Command::new("gh")
        .env("PATH", crate::platform::tool_path())
        .args(["pr", "view", url, "--json", "state,isDraft,statusCheckRollup,title,reviewDecision,latestReviews,mergedAt,closedAt"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    parse_pr(&out.stdout)
}

/// The JSON `fetch_pr` asks gh for, as a `PrInfo`.
fn parse_pr(json: &[u8]) -> Option<PrInfo> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let mut checks = (0, 0, 0);
    for c in v["statusCheckRollup"].as_array().into_iter().flatten() {
        // Check runs report "" as the conclusion while they run; status contexts use `state`.
        let concl = c["conclusion"].as_str().filter(|s| !s.is_empty()).or(c["state"].as_str()).unwrap_or("");
        match concl {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => checks.0 += 1,
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" => checks.1 += 1,
            _ => checks.2 += 1,
        }
    }
    let reviewers = |state: &str| -> Vec<String> {
        v["latestReviews"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["state"].as_str() == Some(state))
            .filter_map(|r| r["author"]["login"].as_str().map(str::to_string))
            .collect()
    };
    let state = v["state"].as_str().unwrap_or("").to_string();
    let ended = match state.as_str() {
        "MERGED" => v["mergedAt"].as_str().and_then(parse_time),
        "CLOSED" => v["closedAt"].as_str().and_then(parse_time),
        _ => None,
    };
    Some(PrInfo {
        state,
        draft: v["isDraft"].as_bool().unwrap_or(false),
        title: v["title"].as_str().unwrap_or("").trim().to_string(),
        checks,
        decision: v["reviewDecision"].as_str().unwrap_or("").to_string(),
        approvers: reviewers("APPROVED"),
        changes: reviewers("CHANGES_REQUESTED"),
        ended,
        fetched: Instant::now(),
    })
}

/// GitHub's UTC timestamps ("2026-11-08T09:30:00Z"), without pulling in a date crate.
fn parse_time(s: &str) -> Option<SystemTime> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((mo + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let secs = (era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + sec;
    u64::try_from(secs).ok().map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s))
}

impl Workspace {
    /// A tab's newest PR that's still open, with its title, for ⌘P. Merged and closed PRs
    /// are history there, and one gh hasn't answered for yet has no title to show.
    pub fn open_pr(&self, tab: usize) -> Option<(u64, String)> {
        let a = self.tabs.get(tab)?.agent.as_ref()?;
        a.prs.iter().rev().find_map(|(n, url)| {
            let info = self.panel.prs.get(url)?.as_ref()?;
            (!info.finished() && !info.title.is_empty()).then(|| (*n, info.title.clone()))
        })
    }

    /// Outputs in scope, newest first, with the tab they came from.
    pub fn outputs_in_scope(&self) -> Vec<(usize, Output)> {
        let active_group = self.tabs.get(self.active).map(|t| t.group.clone());
        let mut v: Vec<(usize, Output)> = Vec::new();
        for (i, t) in self.tabs.iter().enumerate() {
            let in_scope = match self.panel.scope {
                Scope::Tab => i == self.active,
                Scope::Project => Some(&t.group) == active_group.as_ref(),
                Scope::All => true,
            };
            if !in_scope {
                continue;
            }
            for o in t.agent.iter().flat_map(|a| a.outputs.iter()) {
                if !v.iter().any(|(_, x)| x.target == o.target) {
                    v.push((i, o.clone()));
                }
            }
        }
        v.sort_by(|a, b| b.1.at.cmp(&a.1.at));
        v
    }

    /// Fetch PR state for PRs in view (the panel's scope, or the active tab for the session
    /// strip) that we don't know yet or that went stale.
    pub fn refresh_prs(&mut self, cx: &mut Context<Self>) {
        if self.panel.fake {
            return;
        }
        let mut candidates: Vec<(usize, Output)> = if self.panel.open {
            self.outputs_in_scope()
        } else {
            let active = self.active;
            self.tabs
                .get(active)
                .and_then(|t| t.agent.as_ref())
                .map(|a| a.outputs.iter().filter(|o| o.kind == Kind::Pr).map(|o| (active, o.clone())).collect())
                .unwrap_or_default()
        };
        // ⌘P shows each tab's newest PR by title, so it needs every tab's, not just the active one's.
        if matches!(self.overlay, crate::overlay::Overlay::Switcher { .. }) {
            for (i, t) in self.tabs.iter().enumerate() {
                if let Some(o) = t.agent.iter().flat_map(|a| a.outputs.iter()).rev().find(|o| o.kind == Kind::Pr) {
                    candidates.push((i, o.clone()));
                }
            }
        }
        let stale: Vec<String> = candidates
            .into_iter()
            .filter(|(_, o)| o.kind == Kind::Pr)
            .map(|(_, o)| o.target)
            .filter(|u| !self.panel.inflight.contains(u))
            .filter({
                let mut seen = HashSet::new();
                move |u| seen.insert(u.clone())
            })
            .filter(|u| match self.panel.prs.get(u) {
                None => true,
                Some(Some(info)) => info.fetched.elapsed() > PR_TTL,
                // Failed lookups aren't retried until restart.
                Some(None) => false,
            })
            .take(6)
            .collect();
        for url in stale {
            self.panel.inflight.insert(url.clone());
            let task = cx.background_spawn({
                let url = url.clone();
                async move { fetch_pr(&url) }
            });
            cx.spawn(async move |this, cx| {
                let info = task.await;
                let _ = this.update(cx, |ws, cx| {
                    ws.panel.inflight.remove(&url);
                    ws.panel.prs.insert(url, info);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

impl Workspace {
    /// The PR section's refresh button: every PR in view, fetched together (several gh calls
    /// at once on one background job) and shown when all are back.
    pub fn refresh_prs_now(&mut self, cx: &mut Context<Self>) {
        if self.panel.fake || self.panel.refreshing || self.panel.refreshed_at.is_some_and(|t| t.elapsed() < REFRESH_EVERY) {
            return;
        }
        let mut urls: Vec<String> = self.outputs_in_scope().into_iter().filter(|(_, o)| o.kind == Kind::Pr).map(|(_, o)| o.target).collect();
        urls.sort();
        urls.dedup();
        if urls.is_empty() {
            return;
        }
        self.panel.refreshing = true;
        self.panel.refreshed_at = Some(Instant::now());
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut out = Vec::new();
            for chunk in urls.chunks(REFRESH_PARALLEL) {
                let handles: Vec<_> = chunk.iter().map(|u| {
                    let u = u.clone();
                    std::thread::spawn(move || {
                        let info = fetch_pr(&u);
                        (u, info)
                    })
                }).collect();
                out.extend(handles.into_iter().filter_map(|h| h.join().ok()));
            }
            out
        });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |ws, cx| {
                for (url, info) in results {
                    // A failed lookup keeps what was known.
                    if info.is_some() || !ws.panel.prs.contains_key(&url) {
                        ws.panel.prs.insert(url, info);
                    }
                }
                ws.panel.refreshing = false;
                ws.panel.refreshed_at = Some(Instant::now());
                cx.notify();
            });
        })
        .detach();
    }
}

/// Short text that identifies an output in terminal output: what Claude most likely printed.
fn needle(o: &Output) -> String {
    let path = o.target.split(['?', '#']).next().unwrap_or(&o.target);
    match o.kind {
        // ".../pull/12" matches full URLs; Claude often prints just the URL.
        Kind::Pr => path.rsplit_once("/pull/").map(|(_, n)| format!("pull/{n}")).unwrap_or_else(|| o.label.clone()),
        Kind::File | Kind::Ticket => o.label.clone(),
        _ => path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string(),
    }
}

fn age(t: SystemTime) -> String {
    let s = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", s / 60),
        3600..=86399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Pr => "⇄",
        Kind::Artifact => "◫",
        Kind::Doc => "≡",
        Kind::Ticket => "#",
        Kind::Deploy => "▲",
        Kind::File => "✎",
    }
}

/// "3h ago", or "just now".
fn ago(t: SystemTime) -> String {
    match age(t).as_str() {
        "now" => "just now".into(),
        a => format!("{a} ago"),
    }
}

/// GitHub's solid state pill, white on the state color, in every theme.
/// The line box matches the pill (an inherited taller line height sat the text low).
pub fn state_pill(label: &'static str, color: Hsla) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(9.))
        .bg(color)
        .text_size(px(10.5))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .child(label)
}

/// The amber diamond for changes requested: 7 pt square turned 45°.
fn diamond(color: Hsla) -> Div {
    div().size(px(10.)).flex_none().child(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let c = bounds.center();
                let r = px(4.95);
                let mut p = gpui::PathBuilder::fill();
                p.move_to(gpui::point(c.x, c.y - r));
                p.line_to(gpui::point(c.x + r, c.y));
                p.line_to(gpui::point(c.x, c.y + r));
                p.line_to(gpui::point(c.x - r, c.y));
                p.close();
                if let Ok(path) = p.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .size_full(),
    )
}

/// CI in a few words: ✓ 6 checks, the working ring and Checks running, ✗ 1 failing.
/// None without checks.
pub fn checks_part(ui: UiColors, info: &PrInfo, started: Instant) -> Option<Div> {
    let row = div().flex_none().flex().items_center().gap(px(5.));
    Some(match info.ci() {
        Checks::None => return None,
        Checks::Passing(n) => row
            .child(div().text_color(ui.status_done).child("✓"))
            .child(div().text_color(ui.text_secondary).child(if n == 1 { "1 check".to_string() } else { format!("{n} checks") })),
        Checks::Running => row.child(div().size(px(10.)).flex_none().child(crate::sidebar::spinner(ui.status_working, started))).child(div().text_color(ui.text_secondary).child("Checks running")),
        // Failing CI needs the person, so it's the one colored check state.
        Checks::Failing(n) => row.child(div().text_color(ui.status_error).child("✗")).child(div().text_color(ui.status_error).child(format!("{n} failing"))),
    })
}

/// Review in a few words, from the decision and the latest reviews. None when no review is
/// required and nobody has reviewed.
pub fn review_part(ui: UiColors, info: &PrInfo) -> Option<Div> {
    let row = div().min_w_0().flex().items_center().gap(px(5.));
    let words = |s: String, c: Hsla| div().min_w_0().truncate().text_color(c).child(s);
    Some(match info.review() {
        Review::None => return None,
        Review::Approved(s) => row.child(div().flex_none().text_color(ui.status_done).child("✓")).child(words(s, ui.text_secondary)),
        Review::Changes(s) => row.child(diamond(ui.status_needs)).child(words(s, ui.status_needs)),
        Review::Needed => row.child(div().flex_none().text_color(ui.text_tertiary).child("○")).child(words("Review needed".into(), ui.text_tertiary)),
    })
}

/// Checks, a quiet dot, then review; the dot only when both are there.
fn status_line(ui: UiColors, info: &PrInfo, started: Instant) -> Option<Div> {
    let checks = checks_part(ui, info, started);
    let review = review_part(ui, info);
    if checks.is_none() && review.is_none() {
        return None;
    }
    let dot = (checks.is_some() && review.is_some()).then(|| div().flex_none().text_color(ui.text_disabled).child("·"));
    Some(div().min_w_0().flex().items_center().gap(px(6.)).children(checks).children(dot).children(review))
}

/// The title-bar PR chip's hover card: number and title, the state with checks, review.
pub struct PrTip {
    pub ui: UiColors,
    pub number: u64,
    pub info: PrInfo,
    pub started: Instant,
}

impl Render for PrTip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let ui = self.ui;
        let info = &self.info;
        let (state, color) = crate::github::pr_state(&info.state, info.draft);
        let number = format!("#{}", self.number);
        let head = if info.title.is_empty() { number.clone() } else { format!("{number} · {}", info.title) };
        let font = |family: &'static str| gpui::Font { weight: FontWeight::SEMIBOLD, ..gpui::font(family) };
        let run = |len: usize, family: &'static str| gpui::TextRun { len, font: font(family), color: ui.text_primary, background_color: None, underline: None, strikethrough: None };
        let mut runs = vec![run(number.len(), "JetBrains Mono")];
        if head.len() > number.len() {
            runs.push(run(head.len() - number.len(), ".SystemUIFont"));
        }
        let live = !info.finished();
        div()
            .w(px(300.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(ui.bg_raised)
            .border_1()
            .border_color(ui.border)
            .shadow_md()
            .font_family(".SystemUIFont")
            .text_size(px(12.))
            .line_height(px(17.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(12.5)).child(gpui::StyledText::new(head).with_runs(runs)))
            .child(div().flex().items_center().gap(px(8.)).child(state_pill(state, color)).children(live.then(|| checks_part(ui, info, self.started)).flatten()))
            .children(live.then(|| review_part(ui, info)).flatten())
            .child(div().text_size(px(11.)).text_color(ui.text_tertiary).child("Click to open on GitHub"))
    }
}

pub fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    let all = ws.outputs_in_scope();
    let items: Vec<&(usize, Output)> = all.iter().filter(|(_, o)| ws.panel.filter.is_none_or(|k| o.kind == k)).collect();

    let scope = ws.panel.scope;
    // Claude tabs get a Context tab beside Outputs (canvas v3-au); others only Outputs.
    let ctx_tab = ws.ctx_debug.is_some() || ws.tabs.get(ws.active).and_then(|t| t.agent.as_ref()).is_some_and(crate::context_ui::has_details);
    let on_context = ctx_tab && ws.panel.tab == crate::context_ui::PanelTab::Context;
    let title = if ctx_tab {
        div().flex_1().ml(px(4.)).child(crate::context_ui::switch(ws, cx))
    } else {
        div().flex_1().ml(px(4.)).text_size(px(13. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child("Outputs")
    };
    // One line of controls (canvas v3-bg A): where outputs come from is a menu, and so are
    // the kinds shown.
    let menu_btn = |id: &'static str, which: PanelMenu| {
        let open = ws.panel.menu == Some(which);
        div()
            .id(id)
            .h(px(26.))
            .px(px(8.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .when(open, |d| d.bg(ui.bg_hover))
            .hover(move |d| d.bg(ui.bg_hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.panel.menu = if this.panel.menu == Some(which) { None } else { Some(which) };
                cx.notify();
            }))
    };
    let scope_label = match scope {
        Scope::Tab => "This tab",
        Scope::Project => "This project",
        Scope::All => "All tabs",
    };
    let filtering = ws.panel.filter.is_some();
    let header = div()
        .h(px(44.))
        .flex_none()
        .pl(px(8.))
        .pr(px(10.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .id("outputs-hide")
                .size(px(24.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(move |d| d.bg(ui.bg_hover))
                .tooltip(crate::tooltip::text(ui, format!("Hide outputs  {}", crate::keymap::display_for(&crate::actions::ToggleOutputs, &ws.config.keys))))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_outputs(cx)))
                .child(crate::icons::collapse_right(ui.text_tertiary)),
        )
        .child(title)
        .when(!on_context, |d| {
            d.child(
                menu_btn("outputs-filter", PanelMenu::Filter)
                    .tooltip(crate::tooltip::text(ui, "Show only one kind".to_string()))
                    .when(filtering, |d| d.bg(ui.bg_control))
                    .child(crate::icons::sliders_at(if filtering { ui.text_primary } else { ui.text_tertiary }, 14.))
                    .when_some(ws.panel.filter, |d, f| d.child(div().text_size(px(12. * k)).text_color(ui.text_primary).child(f.label()))),
            )
            .child(
                menu_btn("outputs-scope", PanelMenu::Scope)
                    .child(div().text_size(px(12. * k)).text_color(ui.text_secondary).child(scope_label))
                    .child(crate::icons::caret(ui.text_tertiary, true)),
            )
        });
    if on_context {
        return div()
            .id("outputs-panel")
            .relative()
            .w(px(ws.panel.width()))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(ui.bg_sidebar.opacity(ws.config.window.alpha()))
            .child(header)
            .child(div().flex_1().min_h_0().relative().child(crate::context_ui::pane(ws, cx)))
            .child(edge(ws, cx))
            .into_any_element();
    }

    let filter = ws.panel.filter;
    // The open header menu, under the header on the right.
    let menu = ws.panel.menu.filter(|_| !on_context).map(|which| {
        let item = |id: SharedString, text: String, n: Option<usize>, on: bool| {
            div()
                .id(id)
                .h(px(28.))
                .px(px(8.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .hover(move |d| d.bg(ui.bg_selected))
                .text_size(px(12.5 * k))
                .text_color(ui.text_primary)
                .child(div().w(px(12.)).flex_none().text_color(ui.text_secondary).child(if on { "\u{2713}" } else { "" }))
                .child(div().flex_1().child(text))
                .children(n.map(|n| div().text_color(ui.text_tertiary).child(n.to_string())))
        };
        let mut m = div()
            .id("outputs-menu")
            .absolute()
            .top(px(40.))
            .right(px(10.))
            .w(px(220.))
            .p(px(5.))
            .rounded(px(9.))
            .bg(ui.bg_raised)
            .border_1()
            .border_color(ui.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        match which {
            PanelMenu::Scope => {
                for (sc, text) in [(Scope::Tab, "This tab"), (Scope::Project, "This project"), (Scope::All, "All tabs")] {
                    m = m.child(item(SharedString::from(format!("scope-{text}")), text.into(), None, scope == sc).on_click(cx.listener(move |this, _, _, cx| {
                        this.panel.scope = sc;
                        this.panel.menu = None;
                        this.refresh_prs(cx);
                        cx.notify();
                    })));
                }
            }
            PanelMenu::Filter => {
                m = m.child(item("k-all".into(), "Everything".into(), Some(all.len()), filter.is_none()).on_click(cx.listener(|this, _, _, cx| {
                    this.panel.filter = None;
                    this.panel.menu = None;
                    cx.notify();
                })));
                m = m.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(ui.border));
                for kd in Kind::ALL {
                    let n = all.iter().filter(|(_, o)| o.kind == kd).count();
                    if n == 0 {
                        continue;
                    }
                    m = m.child(item(SharedString::from(format!("k-{}", kd.label())), kd.label().into(), Some(n), filter == Some(kd)).on_click(cx.listener(move |this, _, _, cx| {
                        this.panel.filter = Some(kd);
                        this.panel.menu = None;
                        cx.notify();
                    })));
                }
            }
        }
        m
    });

    let mut list = div()
        .id("outputs-list")
        .track_focus(&ws.panel_focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.section_key(ev, window, cx)))
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&ws.outputs_scroll)
        // Scrolling alone doesn't re-render the workspace, and the scrollbar is drawn by it.
        .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify())).px(px(6.)).pb(px(12.)).flex().flex_col();
    // Sections by kind (design): PRs as cards first, then docs/artifacts, tickets, deploys, files.
    let sections: [(&str, &[Kind]); 5] = [
        ("PULL REQUESTS", &[Kind::Pr]),
        ("DOCS + ARTIFACTS", &[Kind::Doc, Kind::Artifact]),
        ("TICKETS", &[Kind::Ticket]),
        ("DEPLOYS", &[Kind::Deploy]),
        ("FILES", &[Kind::File]),
    ];
    // The demo's files are made up: they'd all read as deleted.
    let demo = crate::demo::on();
    let mut n = 0usize;
    // Sections drawn so far (the first sits closer to the header).
    let mut hue_n = 0u8;
    ws.panel.shown_sections.borrow_mut().clear();
    for (label, kinds) in sections {
        let in_section: Vec<&&(usize, Output)> = items.iter().filter(|(_, o)| kinds.contains(&o.kind)).collect();
        if in_section.is_empty() {
            continue;
        }
        // Canvas v3-at A: files gone from disk (temp handover notes) leave the list and its
        // count, behind a quiet "N deleted" row at the end.
        let (in_section, deleted): (Vec<Item>, Vec<Item>) =
            in_section.into_iter().partition(|x| x.1.kind != Kind::File || demo || std::path::Path::new(&x.1.target).exists());
        // Artifacts only seen as links (not published in the session: canvases it read, types,
        // links in pasted text) say nothing on their own, so they fold into one row at the end.
        let total = in_section.len();
        let link_only = |o: &Output| o.kind == Kind::Artifact && o.icon.is_none();
        let links = in_section.iter().filter(|x| link_only(&x.1)).count();
        let links_open = ws.panel.links_open;
        let in_section: Vec<&&(usize, Output)> = {
            let (mut main, rest): (Vec<_>, Vec<_>) = in_section.into_iter().partition(|x| !link_only(&x.1));
            if links_open || links < 2 {
                main.extend(rest);
            }
            main
        };
        // The newest few per section, then "+N more". Open PRs always show, first; merged and
        // closed ones fill the slots left. One past the limit shows (a "+1" row saves nothing).
        let limit = ws.config.interface.outputs_section_limit.max(1);
        let expanded = ws.panel.expanded.contains(label);
        let is_finished = |o: &Output| o.kind == Kind::Pr && ws.panel.prs.get(&o.target).is_some_and(|p| p.as_ref().is_some_and(|p| p.finished()));
        // For the PR heading: the oldest status fetch among them.
        let oldest_fetch = in_section.iter().filter_map(|x| ws.panel.prs.get(&x.1.target).and_then(|i| i.as_ref()).map(|i| i.fetched)).min();
        let (pinned, rest): (Vec<_>, Vec<_>) = in_section.into_iter().partition(|x| x.1.kind == Kind::Pr && !is_finished(&x.1));
        // Folded (canvas v3-bd): the heading alone; PRs say how many are open and done.
        let folded = ws.panel.folded.contains(label);
        let pr_summary = (folded && label == "PULL REQUESTS").then(|| match (pinned.len(), rest.len()) {
            (o, 0) => format!("{o} open"),
            (0, m) => format!("{m} merged"),
            (o, m) => format!("{o} open · {m} merged"),
        });
        let room = limit.saturating_sub(pinned.len());
        let folds = rest.len() > room + 1;
        let hidden = if folds && !expanded { rest.len() - room } else { 0 };
        let shown = rest.len() - hidden;
        let mut rows: Vec<Row> = pinned.into_iter().chain(rest.into_iter().take(shown)).map(|x| Row::Out(x, false)).collect();
        let fold = folds.then(|| {
            let more = if label == "PULL REQUESTS" { format!("{hidden} merged or closed") } else { format!("{hidden} more") };
            (expanded, if expanded { "Show fewer".to_string() } else { more })
        });
        let del = (!deleted.is_empty()).then_some((deleted.len(), ws.panel.show_deleted));
        // "N more" and "N deleted" share one quiet line (canvas v3-bg A).
        match (fold, del) {
            (Some((open, text)), Some((n, dopen))) => rows.push(Row::Both { open, text, n, dopen }),
            (Some((open, text)), None) => rows.push(Row::Fold { open, text }),
            (None, Some((n, open))) => rows.push(Row::Deleted { n, open }),
            (None, None) => {}
        }
        if folded {
            rows.clear();
        } else if ws.panel.show_deleted {
            rows.extend(deleted.into_iter().map(|x| Row::Out(x, true)));
        }
        hue_n += 1;
        ws.panel.shown_sections.borrow_mut().push(label);
        // Gray (canvas v3-bg A): spacing tells sections apart; color is for PR states.
        let tone = ui.text_tertiary;
        let at_cursor = ws.panel.cursor == Some(label);
        let first_section = hue_n == 1;
        // PRs: when their status was fetched, and a refresh for all of them.
        let pr_head = (label == "PULL REQUESTS").then(|| {
            let oldest = oldest_fetch;
            let refreshing = ws.panel.refreshing;
            let waiting = ws.panel.refreshed_at.is_some_and(|t| t.elapsed() < REFRESH_EVERY);
            let when = if let Some(s) = pr_summary.clone() { s } else { match (refreshing, oldest) {
                (true, _) => "refreshing…".to_string(),
                (_, Some(t)) if t.elapsed().as_secs() < 60 => "just now".to_string(),
                (_, Some(t)) => format!("{} ago", crate::usage::span(t.elapsed().as_secs() as i64)),
                (_, None) => "not fetched yet".to_string(),
            } };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.))
                .child(div().text_size(px(11.5 * k)).font_weight(FontWeight::NORMAL).text_color(ui.text_disabled).child(when))
                .child(
                    div()
                        .id("pr-refresh")
                        // Shows while the heading is hovered.
                        .invisible()
                        .group_hover(SharedString::from(format!("sec-{label}")), |s| s.visible())
                        .size(px(20.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(ui.text_tertiary)
                        .when(refreshing || waiting, |d| d.opacity(0.4))
                        .when(!(refreshing || waiting), |d| d.cursor_pointer().hover(move |d| d.bg(ui.bg_hover).text_color(ui.text_primary)))
                        .tooltip(crate::tooltip::text(ui, "Refresh every PR's status"))
                        // Refreshes only: the heading around it folds.
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.refresh_prs_now(cx);
                        }))
                        .child("↻"),
                )
        });
        let only = section_kind(label).filter(|_| filter.is_none());
        let group = SharedString::from(format!("sec-{label}"));
        list = list.child(
            div()
                .id(SharedString::from(format!("section-{label}")))
                .group(group.clone())
                .flex_none()
                .h(px(28.))
                .mt(px(if first_section { 6. } else { 22. }))
                .px(px(10.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .hover(move |d| d.bg(ui.bg_hover))
                .when(at_cursor, |d| d.bg(ui.bg_selected))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Keep focus here for ←→ (the workspace would hand it back to the terminal).
                    cx.stop_propagation();
                    this.toggle_section(label, cx);
                    this.panel.cursor = Some(label);
                    window.focus(&this.panel_focus);
                }))
                .text_size(px(12. * k))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ui.text_secondary)
                .child(heading(label))
                .child(div().font_weight(FontWeight::NORMAL).text_color(ui.text_disabled).child(total.to_string()))
                .child(crate::icons::caret(ui.text_disabled, !folded))
                .child(div().flex_1())
                // "Show only" this kind, while the heading is hovered (the filter menu has them all).
                .children(only.map(|kd| {
                    div()
                        .id(SharedString::from(format!("only-{label}")))
                        .invisible()
                        .group_hover(group.clone(), |s| s.visible())
                        .h(px(20.))
                        .px(px(6.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .text_size(px(11.5 * k))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ui.text_tertiary)
                        .hover(move |d| d.text_color(ui.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.panel.filter = Some(kd);
                            cx.notify();
                        }))
                        .child("Show only")
                }))
                .children(pr_head),
        );
        for row in rows {
            let (x, gone) = match row {
                Row::Out(x, gone) => (x, gone),
                Row::Fold { open, text } => {
                    list = list.child(fold_row(ui, k, SharedString::from(format!("fold-{label}")), text, open).on_click(cx.listener(move |this, _, _, cx| {
                        if !this.panel.expanded.remove(label) {
                            this.panel.expanded.insert(label);
                        }
                        cx.notify();
                    })));
                    continue;
                }
                Row::Both { open, text, n, dopen } => {
                    let part = |id: SharedString, t: String| {
                        div().id(id).px(px(4.)).rounded(px(4.)).cursor_pointer().hover(move |d| d.text_color(ui.text_primary)).child(t)
                    };
                    list = list.child(
                        div()
                            .h(px(28.))
                            .flex_none()
                            .pl(px(38.))
                            .flex()
                            .items_center()
                            .text_size(px(12. * k))
                            .text_color(ui.text_tertiary)
                            .child(part(SharedString::from(format!("fold-{label}")), text).on_click(cx.listener(move |this, _, _, cx| {
                                if !this.panel.expanded.remove(label) {
                                    this.panel.expanded.insert(label);
                                }
                                cx.notify();
                            })))
                            .child(div().text_color(ui.text_disabled).child("\u{b7}"))
                            .child(part("deleted-files".into(), if dopen { "Hide deleted".to_string() } else { format!("{n} deleted") }).on_click(cx.listener(|this, _, _, cx| {
                                this.panel.show_deleted = !this.panel.show_deleted;
                                cx.notify();
                            }))),
                    );
                    let _ = open;
                    continue;
                }
                Row::Deleted { n, open } => {
                    let text = if open { "Hide deleted".to_string() } else { format!("{n} deleted") };
                    list = list.child(fold_row(ui, k, "deleted-files".into(), text, open).on_click(cx.listener(|this, _, _, cx| {
                        this.panel.show_deleted = !this.panel.show_deleted;
                        cx.notify();
                    })));
                    continue;
                }
            };
            let (tab, o) = (x.0, &x.1);
            n += 1;
            let target = o.target.clone();
            let copy_target = o.target.clone();
            let is_file = o.kind == Kind::File;
            let tab_title = ws.tabs.get(tab).map(|t| t.title()).unwrap_or_default();
            let row_id = SharedString::from(format!("out-{n}"));
            let open = cx.listener(move |this, _, _, cx| {
                if is_file {
                    // Text files open in the viewer, as ⌘-clicked paths do (links.text_files);
                    // closing it comes back here.
                    let path = std::path::Path::new(&target);
                    if this.config.links.text_files != "editor" && this.view_file(path, None, cx) {
                        if let Some(v) = this.viewer.as_mut() {
                            v.from_outputs = true;
                        }
                        return;
                    }
                    cx.open_with_system(path);
                } else {
                    cx.open_url(&target);
                }
            });
            let hover_buttons = {
                let q = needle(o);
                let tab_ix = tab;
                let rid = row_id.clone();
                div()
                    .flex()
                    .gap(px(2.))
                    .invisible()
                    .group_hover(rid, |s| s.visible())
                    .when(!gone, |d| d.child(
                        div()
                            .id(SharedString::from(format!("show-{n}")))
                            .px(px(6.))
                            .h(px(22.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .text_size(px(11. * k))
                            .text_color(ui.text_tertiary)
                            // Over the row's own hover fill: a fill that stands out, bright text.
                            .hover(move |d| d.bg(ui.text_primary.opacity(0.12)).text_color(ui.text_primary))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.activate(tab_ix, window, cx);
                                let view = this.tabs[tab_ix].view.clone();
                                view.update(cx, |v, cx| v.find_text(&q, cx));
                            }))
                            .child("Show"),
                    ))
                    // A link icon copies the URL; a folder, a file's path.
                    .child(
                        div()
                            .id(SharedString::from(format!("copy-{n}")))
                            .size(px(22.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .relative()
                            .group(SharedString::from(format!("copy-{n}")))
                            .hover(move |d| d.bg(ui.text_primary.opacity(0.12)))
                            .tooltip(crate::tooltip::text(ui, if is_file { "Copy path" } else { "Copy URL" }.to_string()))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_target.clone()));
                            }))
                            // The icon brightens on hover: drawn twice, one shown at a time.
                            .child(div().group_hover(SharedString::from(format!("copy-{n}")), |s| s.invisible()).child(crate::icons::artifact(if is_file { "folder" } else { "chain" }, ui.text_tertiary, 14.)))
                            .child(
                                div()
                                    .absolute()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover(SharedString::from(format!("copy-{n}")), |s| s.visible())
                                    .child(crate::icons::artifact(if is_file { "folder" } else { "chain" }, ui.text_primary, 14.)),
                            ),
                    )
            };
            if o.kind == Kind::Pr && is_finished(o) {
                // Canvas v3-at A: merged and closed PRs are history, one quiet line each.
                let pr = ws.panel.prs.get(&o.target).cloned().flatten();
                let merged = pr.as_ref().is_some_and(|p| p.state == "MERGED");
                let title = pr.as_ref().map(|p| p.title.clone()).unwrap_or_default();
                let when = match pr.as_ref().and_then(|p| p.ended) {
                    Some(t) => format!("{} {}", if merged { "merged" } else { "closed" }, ago(t)),
                    None => age(o.at),
                };
                let num = format!("#{}", o.label.rsplit('#').next().unwrap_or(&o.label));
                list = list.child(
                    div()
                        .id(row_id.clone())
                        .group(row_id.clone())
                        .h(px(46.))
                        .flex_none()
                        .relative()
                        .px(px(10.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .hover(move |d| d.bg(ui.bg_hover))
                        .on_click(open)
                        // The state's color stays (open, merged, closed at a glance).
                        .child(div().size(px(20.)).flex_none().flex().items_center().justify_center().child(crate::icons::artifact(if merged { "merge" } else { "pr-closed" }, if merged { crate::github::merged() } else { crate::github::closed() }, 16.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().truncate().text_size(px(12.5 * k)).text_color(ui.text_primary).child(if title.is_empty() { num.clone() } else { title }))
                                .child(div().truncate().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(format!("{num} \u{b7} {when}"))),
                        )
                        .child(hover_buttons.absolute().right(px(6.)).top_0().bottom_0().items_center().pl(px(8.)).bg(ui.bg_hover)),
                );
                continue;
            }
            if o.kind == Kind::Pr {
                // PR card (v3-aj A): number, state and age; title; checks · review; where it
                // came from. Until gh answers (or without gh) it's the number and the tab.
                let pr = ws.panel.prs.get(&o.target).cloned().flatten();
                let (state, state_color) = match pr.as_ref() {
                    Some(p) => crate::github::pr_state(&p.state, p.draft),
                    None => ("…", ui.text_disabled),
                };
                let finished = pr.as_ref().is_some_and(|p| p.finished());
                let ink = if finished { ui.text_secondary } else { ui.text_primary };
                let title = pr.as_ref().map(|p| p.title.clone()).filter(|t| !t.is_empty());
                let status = pr.as_ref().filter(|_| !finished).and_then(|p| status_line(ui, p, ws.started));
                let from = match pr.as_ref().filter(|_| finished) {
                    Some(p) => {
                        let verb = if p.state == "MERGED" { "merged" } else { "closed" };
                        match p.ended {
                            Some(t) => format!("from {tab_title} · {verb} {}", ago(t)),
                            None => format!("from {tab_title} · {}", age(o.at)),
                        }
                    }
                    None => format!("from {tab_title}"),
                };
                let rid = row_id.clone();
                list = list.child(
                    div()
                        .id(row_id.clone())
                        .group(row_id.clone())
                        .mx(px(4.))
                        .mb(px(6.))
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(ui.bg_raised)
                        .border_1()
                        .border_color(ui.border)
                        .when(finished, |d| d.opacity(0.8))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .hover(move |d| d.border_color(ui.text_disabled))
                        .on_click(open)
                        .child(
                            // Fixed height: the age gives way to Show / Copy on hover without
                            // moving anything.
                            div()
                                .h(px(22.))
                                .relative()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                // GitHub's mark in its state's color, so open / merged / closed
                                // read at a glance.
                                .child(crate::icons::artifact(
                                    match pr.as_ref().map(|p| p.state.as_str()) {
                                        Some("MERGED") => "merge",
                                        Some("CLOSED") => "pr-closed",
                                        _ => "pr-open",
                                    },
                                    state_color,
                                    15.,
                                ))
                                .child(div().flex_none().text_size(px(12.5 * k)).font_family("JetBrains Mono").font_weight(FontWeight::SEMIBOLD).text_color(ink).child(o.label.clone()))
                                .child(state_pill(state, state_color))
                                .child(div().flex_1())
                                .child(div().flex_none().text_size(px(11.5 * k)).text_color(ui.text_tertiary).group_hover(rid, |s| s.invisible()).child(age(o.at)))
                                .child(hover_buttons.absolute().right(px(-6.)).top_0()),
                        )
                        .children(title.map(|t| {
                            div()
                                .id(SharedString::from(format!("title-{n}")))
                                .truncate()
                                .text_size(px(13. * k))
                                .line_height(px(18. * k))
                                .text_color(ink)
                                .tooltip(crate::tooltip::text(ui, t.clone()))
                                .child(t)
                        }))
                        .children(status.map(|s| s.text_size(px(12. * k)).line_height(px(18. * k))))
                        .child(div().truncate().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(from)),
                );
                continue;
            }
            // One line (everything but PRs): icon, title, how long ago. What the second line
            // used to say (the description, where it came from) is in the tooltip.
            let glyph = match o.kind {
                Kind::File => Some(t1k_agent::outputs::file_icon(&o.target)),
                Kind::Doc => Some(t1k_agent::outputs::doc_kind(&o.target).0),
                Kind::Artifact => Some(o.icon.as_deref().unwrap_or("link")),
                Kind::Ticket => Some(t1k_agent::outputs::ticket_icon(&o.target)),
                _ => None,
            };
            let tip = match (&o.kind, &o.detail, &o.icon) {
                (Kind::Artifact, Some(d), _) => format!("{} · {d}", o.label),
                // The link itself is all there is to tell these apart.
                (Kind::Artifact, None, None) => o.target.trim_start_matches("https://").to_string(),
                (Kind::Doc, ..) => format!("{} · {} · {tab_title}", o.label, t1k_agent::outputs::doc_kind(&o.target).1),
                _ if gone => format!("Deleted · was in {}", crate::groups::tilde(std::path::Path::new(&o.target).parent().unwrap_or(std::path::Path::new("/")))),
                (Kind::File, ..) => format!("{} · {tab_title}", crate::groups::tilde(std::path::Path::new(&o.target))),
                _ => format!("{} · {tab_title}", o.label),
            };
            let when = if gone { "deleted".to_string() } else { age(o.at) };
            list = list.child(
                div()
                    .id(row_id.clone())
                    .group(row_id.clone())
                    .h(px(30.))
                    .flex_none()
                    .relative()
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .hover(move |d| d.bg(ui.bg_hover))
                    .tooltip(crate::tooltip::text(ui, tip))
                    // A deleted file: nothing to open, only its path to copy.
                    .when(!gone, |d| d.on_click(open))
                    .when(gone, |d| d.opacity(0.6))
                    // The kind's icon, gray, in a 20 pt slot so every title lines up.
                    .child(
                        div().size(px(20.)).flex_none().flex().items_center().justify_center().map(|d| match glyph {
                            Some(g) => d.child(crate::icons::artifact(g, if gone { ui.text_disabled } else { tone }, if o.kind == Kind::Ticket { 14. } else { 16. })),
                            None => d.text_size(px(12. * k)).text_color(tone).child(icon(o.kind)),
                        }),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5 * k)).text_color(ui.text_primary).child(o.label.clone()))
                    .child(div().flex_none().text_size(px(11.5 * k)).text_color(ui.text_disabled).child(when))
                    // Over the text on hover instead of beside it, so names and descriptions get the
                    // full width the rest of the time.
                    .child(hover_buttons.absolute().right(px(6.)).top_0().bottom_0().items_center().pl(px(8.)).bg(ui.bg_hover)),
            );
        }
        if links >= 2 {
            list = list.child(
                div()
                    .id(SharedString::from(format!("links-{label}")))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel.links_open = !this.panel.links_open;
                        cx.notify();
                    }))
                    .child(div().size(px(20.)).flex_none().flex().items_center().justify_center().child(crate::icons::artifact("link", ui.text_tertiary, 16.)))
                    .child(div().flex_1().text_size(px(12.5 * k)).text_color(ui.text_secondary).child(if links_open { "Hide artifact links".to_string() } else { format!("{links} more links") }))
                    .child(crate::icons::caret(ui.text_tertiary, links_open)),
            );
        }
    }
    // What triggers did in this tab (canvas v3-az, v3-ba), newest first: a status mark, the
    // name and what it did, how long ago (the clock time on hover); a click opens the detail.
    let fired: Vec<crate::triggers::Fired> = ws.tabs.get(ws.active).and_then(|t| ws.trig.log.get(&t.id)).map(|l| l.iter().rev().take(12).cloned().collect()).unwrap_or_default();
    if !fired.is_empty() && scope == Scope::Tab {
        use crate::triggers::RunEnd;
        let tone = ui.text_tertiary;
        list = list.child(
            div().h(px(28.)).mt(px(if hue_n == 0 { 6. } else { 22. })).px(px(10.)).flex().items_center().gap(px(6.)).text_size(px(12. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_secondary).child("Triggers").child(div().font_weight(FontWeight::NORMAL).text_color(ui.text_disabled).child(fired.len().to_string())),
        );
        let clock = |t: SystemTime| crate::usage::clock(t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0));
        for f in fired {
            let id = f.id;
            let open = ws.trig.open == Some(id);
            let end = f.run.as_ref().map(|r| r.end.clone());
            let failed = end.as_ref().is_some_and(RunEnd::failed);
            let mark = match &end {
                Some(RunEnd::Running) => div().size(px(12.)).child(crate::sidebar::spinner_sized(ui.text_tertiary, ws.started, 4.5)).into_any_element(),
                Some(e) if e.failed() => div().size(px(12.)).rounded_full().bg(ui.status_error).flex().items_center().justify_center().text_size(px(8.)).text_color(t1k_themes::on_hsla(ui.status_error)).child("×").into_any_element(),
                Some(_) => div().text_size(px(11.)).text_color(ui.text_tertiary).child("✓").into_any_element(),
                None => div().text_size(px(11. * k)).text_color(tone).child("⚡").into_any_element(),
            };
            let group = SharedString::from(format!("fired-{id}"));
            list = list.child(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .relative()
                    .h(px(28.))
                    .flex_none()
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trig.open = if this.trig.open == Some(id) { None } else { Some(id) };
                        cx.notify();
                    }))
                    .child(div().size(px(20.)).flex_none().flex().items_center().justify_center().child(mark))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .gap(px(5.))
                            .text_size(px(12.5 * k))
                            .child(div().flex_none().text_color(ui.text_primary).child(f.name.clone()))
                            .child(div().min_w_0().truncate().text_color(if failed { ui.status_error } else { ui.text_tertiary }).child(format!("\u{b7} {}", f.what))),
                    )
                    // How long ago; the clock time while hovered.
                    .child(div().flex_none().font_family("JetBrains Mono").text_size(px(10.5 * k)).text_color(ui.text_tertiary).group_hover(group.clone(), |d| d.invisible()).child(age(f.at)))
                    .child(div().absolute().right(px(28.)).invisible().group_hover(group.clone(), |d| d.visible()).font_family("JetBrains Mono").text_size(px(10.5 * k)).text_color(ui.text_secondary).child(clock(f.at)))
                    .child(div().flex_none().text_size(px(11.)).text_color(ui.text_tertiary).child(if open { "⌄" } else { "›" })),
            );
            if open {
                let kv = |key: &'static str, val: String, mono: bool, color: gpui::Hsla| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(11.5 * k))
                        .child(div().w(px(64.)).flex_none().text_color(ui.text_tertiary).child(key))
                        .child(div().flex_1().min_w_0().when(mono, |d| d.font_family("JetBrains Mono")).text_color(color).child(val))
                };
                let mut d = div().ml(px(38.)).mr(px(10.)).mb(px(6.)).flex().flex_col().gap(px(4.));
                if !f.line.is_empty() {
                    d = d.child(kv("Matched", f.line.clone(), true, ui.text_secondary));
                }
                d = d.child(kv("Did", f.what.clone(), false, ui.text_secondary)).child(kv("Why", f.why.clone(), false, ui.text_secondary));
                if let Some(r) = &f.run {
                    let ended = match &r.end {
                        RunEnd::Running => "Running…".to_string(),
                        RunEnd::Exit(0) => "Succeeded \u{b7} exit 0".to_string(),
                        RunEnd::Exit(c) => format!("Failed \u{b7} exit {c}"),
                        RunEnd::Stopped(m) => format!("Stopped after {m}m"),
                        RunEnd::Killed => "Stopped by a signal".to_string(),
                    };
                    let took = r.took.map(|t| {
                        let s = t.as_secs_f32();
                        if s < 60. { format!("{s:.1}s") } else { crate::usage::span(s as i64) }
                    });
                    d = d
                        .child(kv("Command", r.command.clone(), true, ui.text_secondary))
                        .child(kv("Ended", ended, false, if r.end.failed() { ui.status_error } else { ui.text_secondary }))
                        .child(kv("Took", format!("{} \u{b7} started {}", took.unwrap_or_else(|| "\u{2026}".into()), clock(f.at)), false, ui.text_secondary));
                    if !r.output.is_empty() {
                        let text = r.output.join("\n");
                        d = d.child(
                            div()
                                .mt(px(2.))
                                .p(px(8.))
                                .rounded(px(6.))
                                .bg(ui.bg_terminal)
                                .border_1()
                                .border_color(ui.border)
                                .flex()
                                .flex_col()
                                .font_family("JetBrains Mono")
                                .text_size(px(11. * k))
                                .text_color(ui.text_secondary)
                                .children(r.output.iter().map(|l| div().truncate().child(l.clone()))),
                        )
                        .child(
                            div().flex().child(
                                div()
                                    .id(SharedString::from(format!("fired-copy-{id}")))
                                    .h(px(22.))
                                    .px(px(8.))
                                    .rounded(px(5.))
                                    .flex()
                                    .items_center()
                                    .bg(ui.bg_control)
                                    .text_size(px(11.5))
                                    .text_color(ui.text_secondary)
                                    .cursor_pointer()
                                    .hover(move |d| d.text_color(ui.text_primary))
                                    .on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone())))
                                    .child("Copy output"),
                            ),
                        );
                    }
                } else {
                    d = d.child(kv("At", clock(f.at), false, ui.text_secondary));
                }
                list = list.child(d);
            }
        }
    }
    if items.is_empty() {
        let hint = match scope {
            Scope::Tab => "Nothing from this tab yet. PRs, artifacts, docs, tickets and edited files from its Claude session show up here.",
            Scope::Project => "Nothing from this project's tabs yet.",
            Scope::All => "No session outputs yet.",
        };
        list = list.child(div().p(px(14.)).text_size(px(12. * k)).text_color(ui.text_tertiary).child(hint));
    }

    div()
        .id("outputs-panel")
        .relative()
        .w(px(ws.panel.width()))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .bg(ui.bg_sidebar.opacity(ws.config.window.alpha()))
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(list)
                .child(crate::scroll_bar::overlay(&ws.outputs_scroll, &ws.outputs_bar, ui.text_tertiary)),
        )
        .child(edge(ws, cx))
        // An open menu closes on a click anywhere else in the panel.
        .when(menu.is_some(), |d| {
            d.child(div().id("outputs-menu-away").absolute().inset_0().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.panel.menu = None;
                cx.notify();
            })))
        })
        .children(menu)
        .into_any_element()
}

/// The panel's narrowest (and default) width; dragging its left edge makes it wider.
pub const MIN_W: f32 = 380.;

impl PanelState {
    pub fn width(&self) -> f32 {
        self.width.max(MIN_W)
    }
}

/// Dragging the panel's left edge.
pub struct PanelEdgeDrag;

/// The left edge: drag to widen (never narrower than it starts), double-click to go back.
fn edge(ws: &Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let on = ws.panel.resizing;
    div()
        .id("outputs-edge")
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-4.))
        .w(px(8.))
        .cursor(gpui::CursorStyle::ResizeLeftRight)
        .group("outputs-edge")
        .on_drag(PanelEdgeDrag, |_, _, _, cx| cx.new(|_| crate::rail::NoGhost))
        .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
            if ev.click_count() == 2 {
                this.panel.width = MIN_W;
                this.save();
                cx.notify();
            }
        }))
        // A hairline that lights up on hover and while dragging.
        .child(div().absolute().top_0().bottom_0().left(px(3.5)).w(px(1.)).when(on, |d| d.bg(ui.accent)).group_hover("outputs-edge", |d| d.bg(ui.accent.opacity(0.6))))
}

impl Workspace {
    /// The pointer at `x` (window coordinates) while the panel's edge is dragged. It stays
    /// at least `MIN_W` wide and leaves the terminal at least 360 pt.
    pub fn panel_drag_move(&mut self, x: gpui::Pixels, window: &gpui::Window, cx: &mut Context<Self>) {
        let total = f32::from(window.viewport_size().width);
        let left = match self.sidebar_shown() {
            crate::rail::Shown::Full(w) => w,
            crate::rail::Shown::Rail => crate::rail::RAIL_W,
            crate::rail::Shown::Hidden => 0.,
        };
        let max = (total - left - 360.).max(MIN_W);
        let w = (total - f32::from(x)).clamp(MIN_W, max).round();
        if !self.panel.resizing || (w - self.panel.width).abs() >= 1. {
            self.panel.resizing = true;
            self.panel.width = w;
            cx.notify();
        }
    }

    pub fn panel_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.panel.resizing {
            self.panel.resizing = false;
            self.save();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(json: &str) -> PrInfo {
        parse_pr(json.as_bytes()).expect("parses")
    }

    #[test]
    fn parses_title_checks_and_reviews() {
        let p = pr(r#"{
            "state": "OPEN", "isDraft": false, "title": "  Score coding outcomes per turn ",
            "reviewDecision": "APPROVED",
            "statusCheckRollup": [
                {"__typename": "CheckRun", "conclusion": "SUCCESS", "status": "COMPLETED"},
                {"__typename": "CheckRun", "conclusion": "", "status": "IN_PROGRESS"},
                {"__typename": "StatusContext", "state": "FAILURE"}
            ],
            "latestReviews": [
                {"author": {"login": "ana"}, "state": "APPROVED"},
                {"author": {"login": "bo"}, "state": "COMMENTED"},
                {"author": {"login": "cy"}, "state": "CHANGES_REQUESTED"}
            ]
        }"#);
        assert_eq!(p.title, "Score coding outcomes per turn");
        assert_eq!(p.checks, (1, 1, 1));
        assert_eq!(p.ci(), Checks::Failing(1));
        assert_eq!(p.decision, "APPROVED");
        assert_eq!(p.approvers, vec!["ana"]);
        assert_eq!(p.changes, vec!["cy"]);
        assert_eq!(p.ended, None);
    }

    #[test]
    fn missing_fields_are_empty() {
        let p = pr(r#"{"state": "OPEN", "isDraft": true, "reviewDecision": null, "latestReviews": [], "statusCheckRollup": []}"#);
        assert!(p.draft);
        assert_eq!(p.title, "");
        assert_eq!(p.ci(), Checks::None);
        assert_eq!(p.review(), Review::None);
        assert!(parse_pr(b"not json").is_none());
    }

    #[test]
    fn review_states() {
        let base = pr(r#"{"state": "OPEN"}"#);
        let with = |decision: &str, approvers: &[&str], changes: &[&str]| PrInfo {
            decision: decision.into(),
            approvers: approvers.iter().map(|s| s.to_string()).collect(),
            changes: changes.iter().map(|s| s.to_string()).collect(),
            ..base.clone()
        };
        assert_eq!(with("APPROVED", &["ana"], &[]).review(), Review::Approved("Approved by ana".into()));
        assert_eq!(with("APPROVED", &["ana", "bo"], &[]).review(), Review::Approved("2 approvals".into()));
        // No required review, but someone approved anyway.
        assert_eq!(with("", &["ana"], &[]).review(), Review::Approved("Approved by ana".into()));
        assert_eq!(with("CHANGES_REQUESTED", &["bo"], &["ana"]).review(), Review::Changes("Changes requested by ana".into()));
        assert_eq!(with("REVIEW_REQUIRED", &[], &[]).review(), Review::Needed);
        // Only comments: no state to show.
        let commented = pr(r#"{"state": "OPEN", "reviewDecision": "", "latestReviews": [{"author": {"login": "bo"}, "state": "COMMENTED"}]}"#);
        assert_eq!(commented.review(), Review::None);
    }

    #[test]
    fn merged_and_closed_times() {
        let merged = pr(r#"{"state": "MERGED", "mergedAt": "2026-11-08T09:30:00Z", "closedAt": "2026-11-08T09:30:00Z"}"#);
        assert!(merged.finished());
        let secs = merged.ended.unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(secs, 1_794_130_200);
        let closed = pr(r#"{"state": "CLOSED", "mergedAt": null, "closedAt": "1970-01-02T00:00:00Z"}"#);
        assert_eq!(closed.ended, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(86400)));
        let open = pr(r#"{"state": "OPEN", "closedAt": "2026-11-08T09:30:00Z"}"#);
        assert_eq!(open.ended, None);
        assert_eq!(parse_time("garbage"), None);
    }
}

/// An output in scope, with the tab it came from.
type Item<'a> = &'a &'a (usize, Output);

/// A row in a section: an output (and whether it's a file gone from disk), the "+N more" /
/// "Show fewer" fold, or the deleted files' toggle.
enum Row<'a> {
    Out(Item<'a>, bool),
    Fold { open: bool, text: String },
    Deleted { n: usize, open: bool },
    Both { open: bool, text: String, n: usize, dopen: bool },
}

/// A quiet 28 pt row that folds or unfolds part of a section (canvas v3-at A).
fn fold_row(ui: UiColors, k: f32, id: SharedString, text: String, open: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(28.))
        .flex_none()
        .px(px(10.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .gap(px(12.))
        .cursor_pointer()
        .hover(move |d| d.bg(ui.bg_hover))
        .child(div().w(px(20.)).flex_none())
        .child(div().flex_1().text_size(px(12. * k)).text_color(ui.text_tertiary).child(text))
        .child(crate::icons::caret(ui.text_tertiary, open))
}
