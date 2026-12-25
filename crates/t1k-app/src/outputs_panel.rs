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

/// Prism's headings are titles, not labels.
fn heading_in(ui: UiColors, label: &str) -> &'static str {
    match label {
        "PULL REQUESTS" if ui.prism => "Pull Requests",
        "DOCS + ARTIFACTS" if ui.prism => "Docs and Artifacts",
        _ => heading(label),
    }
}

/// A section heading's size and color: gray labels in Phosphor, titles in Prism (canvas board 3).
fn heading_style<E: Styled>(d: E, ui: UiColors, k: f32) -> E {
    if ui.prism {
        d.text_size(px(13. * k)).font_weight(FontWeight::BOLD).text_color(ui.text_primary)
    } else {
        d.text_size(px(12. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_secondary)
    }
}

/// Above a section's heading: the first one sits closer to the title row.
fn above(ui: UiColors, first: bool) -> f32 {
    match (ui.prism, first) {
        (true, true) => ui.z(12.),
        (true, false) => ui.h(20.),
        (_, true) => 6.,
        _ => 22.,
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
    /// Width in points as dragged by its left edge; 0 until it has been (see `panel_w`).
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
    /// PRs GitHub didn't return: how many times in a row, and when to ask again.
    pub(crate) misses: HashMap<String, (u32, Instant)>,
    /// Requests that failed outright (offline, rate limited, no gh): how many in a row, and
    /// when to ask again.
    pub(crate) gh_down: Option<(u32, Instant)>,
    pub(crate) scanned: Option<Instant>,
    /// Every PR, in place of the sections (canvas v3-bl).
    pub list: Option<crate::pr_list::PrList>,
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
/// A closed PR can be reopened; a merged one is never asked about again.
const CLOSED_TTL: Duration = Duration::from_secs(3600);
/// The refresh button does nothing again this soon after (GitHub's API is shared with gh).
const REFRESH_EVERY: Duration = Duration::from_secs(5);
/// PRs asked for in one request.
const BATCH: usize = 50;
/// The first request in a tab is small, so its newest PRs show their state sooner.
const FIRST_BATCH: usize = 10;

/// How long to wait after the `n`th failure in a row: doubling from `first`, up to `most`.
fn backoff(n: u32, first: Duration, most: Duration) -> Duration {
    first.saturating_mul(1 << n.saturating_sub(1).min(10)).min(most)
}

/// What a request found for each PR; None for one GitHub didn't return (deleted, no access).
type Found = Vec<(String, Option<PrInfo>)>;

/// One GraphQL query for `n` PRs: state, title, CI (counted by GitHub) and review.
fn batch_query(n: usize) -> String {
    let vars: Vec<String> = (0..n).map(|i| format!("$u{i}:URI!")).collect();
    let fields: Vec<String> = (0..n).map(|i| format!("p{i}:resource(url:$u{i}){{...F}}")).collect();
    format!(
        "query({}){{{}}} fragment F on PullRequest{{state isDraft title reviewDecision mergedAt closedAt \
         latestReviews(first:20){{nodes{{state author{{login}}}}}} \
         commits(last:1){{nodes{{commit{{statusCheckRollup{{contexts(first:1){{checkRunCountsByState{{state count}} statusContextCountsByState{{state count}}}}}}}}}}}}}}",
        vars.join(","),
        fields.join(" ")
    )
}

/// Ask GitHub about up to `BATCH` PRs in one `gh` call. Err when the request itself failed
/// (no gh, not signed in, offline, rate limited), which says nothing about the PRs.
fn fetch_prs(urls: &[String]) -> Result<Found, String> {
    let mut cmd = Command::new("gh");
    cmd.env("PATH", crate::platform::tool_path()).args(["api", "graphql", "--hostname", "github.com", "-f"]).arg(format!("query={}", batch_query(urls.len())));
    for (i, u) in urls.iter().enumerate() {
        cmd.arg("-f").arg(format!("u{i}={u}"));
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    // gh exits 1 when any PR has an error (no access), with the others' answers on stdout.
    if let Some(found) = parse_batch(&out.stdout, urls) {
        return Ok(found);
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    // GitHub gives up on a query that takes it too long: ask in halves.
    if urls.len() > FIRST_BATCH && ["HTTP 502", "HTTP 504"].iter().any(|c| err.contains(c)) {
        let (a, b) = urls.split_at(urls.len() / 2);
        let mut found = fetch_prs(a)?;
        found.extend(fetch_prs(b)?);
        return Ok(found);
    }
    Err(err)
}

/// The answer to `batch_query`, by url. None when it holds no data at all.
fn parse_batch(json: &[u8], urls: &[String]) -> Option<Found> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let data = v["data"].as_object()?;
    Some(urls.iter().enumerate().map(|(i, u)| (u.clone(), data.get(&format!("p{i}")).and_then(parse_pr))).collect())
}

/// One PR from the batch, as a `PrInfo`.
fn parse_pr(v: &serde_json::Value) -> Option<PrInfo> {
    // Null, or a URL that isn't a PR (an empty object).
    let state = v["state"].as_str()?.to_string();
    let mut checks = (0, 0, 0);
    let contexts = &v["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"];
    for c in ["checkRunCountsByState", "statusContextCountsByState"].iter().flat_map(|k| contexts[*k].as_array().into_iter().flatten()) {
        let n = c["count"].as_u64().unwrap_or(0) as u32;
        match c["state"].as_str().unwrap_or("") {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" | "STALE" | "COMPLETED" => checks.0 += n,
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => checks.1 += n,
            _ => checks.2 += n,
        }
    }
    let reviewers = |state: &str| -> Vec<String> {
        v["latestReviews"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["state"].as_str() == Some(state))
            .filter_map(|r| r["author"]["login"].as_str().map(str::to_string))
            .collect()
    };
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
        a.own_prs().into_iter().rev().find_map(|(n, url)| {
            let info = self.panel.prs.get(url)?.as_ref()?;
            (!info.finished() && !info.title.is_empty()).then(|| (*n, info.title.clone()))
        })
    }

    /// Outputs in scope, newest first, with the tab they came from. A PR counts as opened when
    /// its session opened it, or when that session doesn't say which ones it opened.
    pub fn outputs_in_scope(&self) -> Vec<(usize, Output)> {
        let active_group = self.tabs.get(self.active).map(|t| t.group.clone());
        let mut v: Vec<(usize, Output)> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for (i, t) in self.tabs.iter().enumerate() {
            let in_scope = match self.panel.scope {
                Scope::Tab => i == self.active,
                Scope::Project => Some(&t.group) == active_group.as_ref(),
                Scope::All => true,
            };
            if !in_scope {
                continue;
            }
            let Some(a) = t.agent.as_ref() else { continue };
            let splits = a.outputs.iter().any(|o| o.opened);
            for o in &a.outputs {
                let opened = o.kind == Kind::Pr && (o.opened || !splits);
                match at.get(o.target.as_str()) {
                    // Mentioned in one tab, opened in another: it belongs to the one that opened it.
                    Some(&ix) if opened && !v[ix].1.opened => {
                        v[ix].0 = i;
                        v[ix].1.opened = true;
                    }
                    Some(_) => {}
                    None => {
                        at.insert(&o.target, v.len());
                        v.push((i, Output { opened, ..o.clone() }));
                    }
                }
            }
        }
        v.sort_by(|a, b| b.1.at.cmp(&a.1.at));
        v
    }

    /// The PRs whose state is on screen, newest first: the session's own, and the ones it only
    /// mentioned while their list shows.
    fn prs_in_view(&self) -> Vec<String> {
        let mentioned = self.pr_list().is_some_and(|l| l.shows_mentioned());
        self.outputs_in_scope().into_iter().filter(|(_, o)| o.kind == Kind::Pr && (o.opened || mentioned)).map(|(_, o)| o.target).collect()
    }

    /// Ask GitHub about PRs in view (the panel's, or the active tab's for the session strip)
    /// that we don't know yet or whose state went stale: one request at a time.
    pub fn refresh_prs(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.panel.fake || self.panel.refreshing || !self.panel.inflight.is_empty() || self.panel.gh_down.is_some_and(|(_, at)| now < at) {
            return;
        }
        // This runs on every tick.
        if self.panel.scanned.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        self.panel.scanned = Some(now);
        let own = |a: &t1k_agent::AgentState| a.own_prs().into_iter().rev().map(|(_, u)| u.clone()).collect::<Vec<_>>();
        let mut urls = if self.panel.open { self.prs_in_view() } else { self.tabs.get(self.active).and_then(|t| t.agent.as_ref()).map(own).unwrap_or_default() };
        // ⌘P shows each tab's newest PR by title, so it needs every tab's, not just the active one's.
        if matches!(self.overlay, crate::overlay::Overlay::Switcher { .. }) {
            urls.extend(self.tabs.iter().filter_map(|t| t.agent.as_ref()?.own_prs().last().map(|(_, u)| u.clone())));
        }
        let size = if urls.iter().any(|u| self.panel.prs.contains_key(u)) { BATCH } else { FIRST_BATCH };
        let mut seen = HashSet::new();
        let stale: Vec<String> = urls.into_iter().filter(|u| self.panel.stale(u, now)).filter(|u| seen.insert(u.clone())).take(size).collect();
        if stale.is_empty() {
            return;
        }
        self.panel.inflight = stale.iter().cloned().collect();
        let task = cx.background_spawn(async move { fetch_prs(&stale) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |ws, cx| {
                ws.panel.inflight.clear();
                ws.panel.scanned = None;
                ws.panel.learn(res);
                cx.notify();
            });
        })
        .detach();
    }

    /// The PR section's refresh button: every PR in view that can still change, now.
    pub fn refresh_prs_now(&mut self, cx: &mut Context<Self>) {
        if self.panel.fake || self.panel.refreshing || self.panel.refreshed_at.is_some_and(|t| t.elapsed() < REFRESH_EVERY) {
            return;
        }
        let merged = |u: &String| self.panel.prs.get(u).is_some_and(|p| p.as_ref().is_some_and(|p| p.state == "MERGED"));
        let urls: Vec<String> = self.prs_in_view().into_iter().filter(|u| !merged(u)).collect();
        if urls.is_empty() {
            return;
        }
        self.panel.refreshing = true;
        self.panel.refreshed_at = Some(Instant::now());
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut found = Vec::new();
            for chunk in urls.chunks(BATCH) {
                match fetch_prs(chunk) {
                    Ok(f) => found.extend(f),
                    // The next one would fail too; keep what came back.
                    Err(e) => return (found, Some(e)),
                }
            }
            (found, None)
        });
        cx.spawn(async move |this, cx| {
            let (found, err) = task.await;
            let _ = this.update(cx, |ws, cx| {
                ws.panel.learn(Ok(found));
                if let Some(e) = err {
                    ws.panel.learn(Err(e));
                }
                ws.panel.refreshing = false;
                ws.panel.refreshed_at = Some(Instant::now());
                cx.notify();
            });
        })
        .detach();
    }
}

impl PanelState {
    /// Whether to ask GitHub about this PR (again).
    fn stale(&self, url: &str, now: Instant) -> bool {
        if self.misses.get(url).is_some_and(|(_, at)| now < *at) {
            return false;
        }
        match self.prs.get(url).and_then(|p| p.as_ref()) {
            None => true,
            Some(p) if p.state == "MERGED" => false,
            Some(p) => now.duration_since(p.fetched) > if p.finished() { CLOSED_TTL } else { PR_TTL },
        }
    }

    /// Take in a request's answer. A PR GitHub didn't return keeps what was known and is asked
    /// for again later; a request that failed pauses all of them.
    fn learn(&mut self, res: Result<Found, String>) {
        let now = Instant::now();
        let found = match res {
            Ok(f) => f,
            Err(e) => {
                let n = self.gh_down.map_or(0, |(n, _)| n) + 1;
                log::warn!("PR status: {}", e.lines().next().unwrap_or("gh gave no answer"));
                self.gh_down = Some((n, now + backoff(n, Duration::from_secs(60), Duration::from_secs(15 * 60))));
                return;
            }
        };
        self.gh_down = None;
        for (url, info) in found {
            if info.is_some() {
                self.misses.remove(&url);
                self.prs.insert(url, info);
            } else {
                let n = self.misses.get(&url).map_or(0, |(n, _)| *n) + 1;
                self.misses.insert(url.clone(), (n, now + backoff(n, PR_TTL, Duration::from_secs(3600))));
                self.prs.entry(url).or_insert(None);
            }
        }
    }

    /// What GitHub said about a PR, if it has.
    pub fn pr(&self, url: &str) -> Option<&PrInfo> {
        self.prs.get(url)?.as_ref()
    }

    /// Why a PR has no state yet, in a few words.
    pub fn unknown(&self, url: &str) -> &'static str {
        if self.inflight.contains(url) || self.refreshing {
            "checking…"
        } else if self.gh_down.is_some() || self.misses.contains_key(url) {
            "couldn’t check"
        } else {
            "not checked yet"
        }
    }

    /// When the PRs that can still change were last checked, for the PR heading.
    pub fn checked(&self, urls: &mut dyn Iterator<Item = &str>) -> String {
        if self.refreshing {
            return "refreshing…".into();
        }
        let (mut any, mut unknown, mut oldest) = (false, false, None::<Instant>);
        for u in urls {
            match self.pr(u) {
                Some(p) => {
                    any = true;
                    if !p.finished() {
                        oldest = Some(oldest.map_or(p.fetched, |t| t.min(p.fetched)));
                    }
                }
                None => unknown = true,
            }
        }
        match oldest {
            Some(t) if t.elapsed().as_secs() < 60 => "just now".into(),
            Some(t) => format!("{} ago", crate::usage::span(t.elapsed().as_secs() as i64)),
            None if self.gh_down.is_some() && unknown => "couldn’t check".into(),
            None if !any && unknown => "not checked yet".into(),
            // Only merged and closed ones: nothing left to check.
            None => String::new(),
        }
    }
}

/// Short text that identifies an output in terminal output: what Claude most likely printed.
pub fn needle(o: &Output) -> String {
    let path = o.target.split(['?', '#']).next().unwrap_or(&o.target);
    match o.kind {
        // ".../pull/12" matches full URLs; Claude often prints just the URL.
        Kind::Pr => path.rsplit_once("/pull/").map(|(_, n)| format!("pull/{n}")).unwrap_or_else(|| o.label.clone()),
        Kind::File | Kind::Ticket => o.label.clone(),
        _ => path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string(),
    }
}

pub fn age(t: SystemTime) -> String {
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
            .child(mark(ui, "check", "✓", ui.status_done))
            .child(div().text_color(ui.text_secondary).child(if n == 1 { "1 check".to_string() } else { format!("{n} checks") })),
        Checks::Running => row.child(div().size(px(10.)).flex_none().child(crate::sidebar::spinner(ui.status_working, started))).child(div().text_color(ui.text_secondary).child("Checks running")),
        // Failing CI needs the person, so it's the one colored check state.
        Checks::Failing(n) => row.child(mark(ui, "close", "✗", ui.status_error)).child(div().text_color(ui.status_error).child(format!("{n} failing"))),
    })
}

/// The checks as a line of their own, in words and in their color (Prism's PR card).
fn card_checks(ui: UiColors, info: &PrInfo, started: Instant) -> Option<Div> {
    let row = div().flex().items_center().gap(px(ui.z(6.)));
    let plural = |n: u32| if n == 1 { "" } else { "s" };
    Some(match info.ci() {
        Checks::None => return None,
        Checks::Passing(_) => row.text_color(ui.status_done).child(crate::round_icons::draw("check", ui.status_done, ui.z(11.))).child("All checks passed"),
        Checks::Running => row.text_color(ui.text_secondary).child(div().size(px(11.)).flex_none().child(crate::sidebar::spinner_sized(ui.status_working, started, 4.25))).child("Checks running"),
        Checks::Failing(n) => row.text_color(ui.status_error).child(crate::round_icons::draw("close", ui.status_error, ui.z(11.))).child(format!("{n} check{} failed", plural(n))),
    })
}

/// A file's folder: the last two parts, enough to tell same-named files apart.
fn folder_of(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    dirs[dirs.len().saturating_sub(2)..].join("/")
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or_default().trim_start_matches("www.").to_string()
}

/// The right-hand pane's title row in Prism: a place to drag the window by, clear of the
/// capsule over its right end. Its middle is the toolbar's.
pub fn title_row(ws: &Workspace) -> Div {
    div()
        .h(px(ws.panel_bar_h()))
        .flex_none()
        // A button there has 8 of its own, so its text starts where the rows' does.
        .pl(px(2. * ws.ui.z(10.) - 8.))
        .pr(px(ws.panel_bar_end()))
        .pb(px(crate::prism::BAR_H - 2. * crate::prism::CAPSULE_TOP - crate::prism::CAPSULE_H))
        .flex()
        .items_center()
        .gap(px(4.))
        .on_mouse_down(MouseButton::Left, crate::prism::drag_window)
}

/// ‹ at the start of that row.
pub fn back_button(id: &'static str, ui: UiColors, tip: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex_none()
        .rounded(ui.r(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |d| d.bg(ui.bg_hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(crate::tooltip::text(ui, tip))
        .child(crate::icons::chevron_at(ui.text_secondary, true, 14.))
}

/// Who's working here and where, and how full its context is (canvas board 3). Prism's title bar
/// leaves these to the pane. A Claude session's context row opens the breakdown.
fn session_section(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let (ui, k) = (ws.ui, ws.config.interface.text_scale());
    let tab = ws.tabs.get(ws.active)?;
    let agent = tab.agent.as_ref();
    let row = |name: &'static str| div().h(px(ui.h(25.))).px(px(ui.z(10.))).flex().items_center().text_size(px(12. * k)).text_color(ui.text_primary).child(div().w(px(ui.z(76.))).flex_none().text_color(ui.text_secondary).child(name));
    let value = |s: String| div().flex_1().min_w_0().truncate().child(s);
    let context = agent.filter(|a| a.status != t1k_agent::Status::Ended).and_then(crate::context_ui::fill).map(|(p, ..)| {
        let c = if p >= 90 { ui.status_error } else if p >= 70 { ui.status_needs } else { ui.text_secondary };
        let details = agent.is_some_and(crate::context_ui::has_details);
        row("Context")
            .id("session-context")
            .rounded(ui.r(6.))
            .when(details, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .tooltip(crate::tooltip::text(ui, "What's in the context"))
                    .on_click(cx.listener(|this, _, _, cx| this.show_context_tab(cx)))
            })
            .child(
                div().flex_1().h(px(5.)).rounded(px(2.5)).bg(ui.text_primary.opacity(0.14)).child(div().h_full().w(gpui::relative(p.min(100) as f32 / 100.)).rounded(px(2.5)).bg(c)),
            )
            .child(div().w(px(ui.z(38.))).flex_none().flex().justify_end().child(format!("{p}%")))
    });
    Some(
        div()
            .flex_none()
            .flex()
            .flex_col()
            .mt(px(above(ui, false)))
            .child(heading_style(div().h(px(ui.z(28.))).mb(px(ui.z(2.))).px(px(ui.z(10.))).flex().items_center(), ui, k).child("Session"))
            .children(agent.map(|a| row("Agent").child(value(a.kind.label().to_string()))))
            .children(tab.branch().map(|b| row("Branch").child(value(b.to_string()))))
            .children(tab.cwd.as_deref().map(|c| row("Folder").child(value(crate::groups::tilde(c)))))
            .children(context)
            .into_any_element(),
    )
}

/// Review in a few words, from the decision and the latest reviews. None when no review is
/// required and nobody has reviewed.
pub fn review_part(ui: UiColors, info: &PrInfo) -> Option<Div> {
    let row = div().min_w_0().flex().items_center().gap(px(5.));
    let words = |s: String, c: Hsla| div().min_w_0().truncate().text_color(c).child(s);
    Some(match info.review() {
        Review::None => return None,
        Review::Approved(s) => row.child(mark(ui, "check", "✓", ui.status_done)).child(words(s, ui.text_secondary)),
        Review::Changes(s) => row.child(diamond(ui.status_needs)).child(words(s, ui.status_needs)),
        Review::Needed => row.child(mark(ui, "ring", "○", ui.text_tertiary)).child(words("Review needed".into(), ui.text_tertiary)),
    })
}

/// A small mark: drawn in Prism, a glyph in Phosphor.
fn mark(ui: UiColors, name: &str, glyph: &'static str, color: Hsla) -> Div {
    let d = div().flex_none().text_color(color);
    if ui.prism { d.child(crate::round_icons::draw(name, color, ui.z(11.))) } else { d.child(glyph) }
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
            .rounded(ui.r(8.))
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
            .rounded(ui.r(6.))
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
        .h(px(ws.panel_bar_h()))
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
                .rounded(ui.r(5.))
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
                    .child(crate::icons::caret_in(ui, ui.text_tertiary, true)),
            )
        });
    // Prism: the toolbar's last capsule floats over this row's right end, so what's left says
    // only where the outputs come from (and holds the kinds too). Context has its way back.
    let header = if !ui.prism {
        header
    } else if on_context {
        title_row(ws).child(
            back_button("context-back", ui, "Back to outputs").on_click(cx.listener(|this, _, _, cx| {
                this.panel.tab = crate::context_ui::PanelTab::Outputs;
                this.save();
                cx.notify();
            })),
        )
        .child(heading_style(div(), ui, k).child("Context"))
    } else {
        title_row(ws).child(
            menu_btn("outputs-scope", PanelMenu::Scope)
                .text_size(px(12. * k))
                .text_color(ui.text_secondary)
                .tooltip(crate::tooltip::text(ui, "Which outputs to show"))
                .child(match ws.panel.filter {
                    Some(f) => format!("{scope_label}, {}", f.label()),
                    None => scope_label.to_string(),
                })
                .child(crate::icons::caret_in(ui, ui.text_tertiary, true)),
        )
    };
    if on_context {
        return div()
            .id("outputs-panel")
            .relative()
            .map(|d| crate::prism::side_panel(d, ws, ws.panel_w()))
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex_1().min_h_0().relative().child(crate::context_ui::pane(ws, cx)))
            .child(edge(ws, cx))
            .into_any_element();
    }

    if let Some(l) = ws.pr_list() {
        return div()
            .id("outputs-panel")
            .relative()
            .map(|d| crate::prism::side_panel(d, ws, ws.panel_w()))
            .flex()
            .flex_col()
            .child(crate::pr_list::render(ws, l, &all, cx))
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
                .rounded(ui.r(5.))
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
            .map(|d| if ui.prism { d.top(px(46.)).left(px(2. * ui.z(10.) - 8.)) } else { d.top(px(ws.panel_bar_h() - 4.)).right(px(10.)) })
            .w(px(220.))
            .p(px(5.))
            .rounded(ui.r(9.))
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
            PanelMenu::Filter => {}
        }
        // Prism has both in one menu.
        if which == PanelMenu::Filter || ui.prism {
            if ui.prism {
                m = m.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(ui.border));
            }
            {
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
        .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify())).px(px(if ui.prism { ui.z(10.) } else { 6. })).pb(px(12.)).flex().flex_col();
    // Sections by kind (design): PRs as cards first, then docs/artifacts, tickets, deploys, files.
    let mut sections: [(&str, &[Kind]); 5] = [
        ("PULL REQUESTS", &[Kind::Pr]),
        ("DOCS + ARTIFACTS", &[Kind::Doc, Kind::Artifact]),
        ("TICKETS", &[Kind::Ticket]),
        ("DEPLOYS", &[Kind::Deploy]),
        ("FILES", &[Kind::File]),
    ];
    if ui.prism {
        // Canvas board 3: files right after the PRs.
        sections[1..].rotate_right(1);
    }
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
        // Canvas v3-bl: the PRs the session opened; the ones it only mentioned are behind a line.
        let is_pr = label == "PULL REQUESTS";
        let all_prs = in_section.len();
        let in_section: Vec<Item> = in_section.into_iter().filter(|x| !is_pr || x.1.opened).collect();
        let mentioned = all_prs - in_section.len();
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
        // The newest few per section, then "+N more". Open PRs always show, first; merged,
        // closed and unchecked ones fill the slots left. One past the limit shows (a "+1" row
        // saves nothing).
        let limit = ws.config.interface.outputs_section_limit.max(1);
        let expanded = !is_pr && ws.panel.expanded.contains(label);
        let is_open = |o: &Output| o.kind == Kind::Pr && ws.panel.pr(&o.target).is_some_and(|p| !p.finished());
        let checked = if is_pr { ws.panel.checked(&mut in_section.iter().map(|x| x.1.target.as_str())) } else { String::new() };
        let (pinned, mut rest): (Vec<_>, Vec<_>) = in_section.into_iter().partition(|x| is_open(&x.1));
        if is_pr {
            // Latest merged or closed first; unchecked ones by when they came up.
            rest.sort_by_key(|x: &Item| std::cmp::Reverse(ws.panel.pr(&x.1.target).and_then(|p| p.ended).unwrap_or(x.1.at)));
        }
        // Folded (canvas v3-bd): the heading alone; PRs say how many are open and done.
        let folded = ws.panel.folded.contains(label);
        let pr_summary = (folded && is_pr).then(|| {
            let done = rest.iter().filter(|x| ws.panel.pr(&x.1.target).is_some()).count();
            match (pinned.len(), done) {
                (0, 0) => checked.clone(),
                (o, 0) => format!("{o} open"),
                (0, m) => format!("{m} merged"),
                (o, m) => format!("{o} open · {m} merged"),
            }
        });
        let room = limit.saturating_sub(pinned.len());
        // With a line below anyway (the mentioned ones), the one past the limit goes there too.
        let folds = rest.len() > room + usize::from(mentioned == 0);
        let hidden = if folds && !expanded { rest.len() - room } else { 0 };
        let shown = rest.len() - hidden;
        let mut rows: Vec<Row> = pinned.into_iter().chain(rest.into_iter().take(shown)).map(|x| Row::Out(x, false)).collect();
        if is_pr && (hidden > 0 || mentioned > 0) {
            rows.push(Row::AllPrs(if mentioned > 0 { format!("See all, and {mentioned} mentioned") } else { format!("See all {total}") }));
        }
        let fold = (folds && !is_pr).then(|| (expanded, if expanded { "Show fewer".to_string() } else { format!("{hidden} more") }));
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
        let pr_head = is_pr.then(|| {
            let refreshing = ws.panel.refreshing;
            let waiting = ws.panel.refreshed_at.is_some_and(|t| t.elapsed() < REFRESH_EVERY);
            let when = pr_summary.clone().unwrap_or_else(|| checked.clone());
            let quiet = ui.prism && !folded;
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.))
                .child(
                    div()
                        .when(quiet, |d| d.invisible().group_hover(SharedString::from(format!("sec-{label}")), |s| s.visible()))
                        .text_size(px(11.5 * k))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ui.text_disabled)
                        .child(when),
                )
                .child(
                    div()
                        .id("pr-refresh")
                        // Shows while the heading is hovered.
                        .invisible()
                        .group_hover(SharedString::from(format!("sec-{label}")), |s| s.visible())
                        .size(px(20.))
                        .rounded(ui.r(4.))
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
                        .map(|d| if ui.prism { d.child(crate::round_icons::draw("refresh", ui.text_secondary, 14.)) } else { d.child("↻") }),
                )
        });
        let only = section_kind(label).filter(|_| filter.is_none());
        let group = SharedString::from(format!("sec-{label}"));
        list = list.child(
            div()
                .id(SharedString::from(format!("section-{label}")))
                .group(group.clone())
                .flex_none()
                .h(px(ui.z(28.)))
                .mt(px(above(ui, first_section)))
                .when(ui.prism, |d| d.mb(px(ui.z(4.))))
                .px(px(ui.z(10.)))
                .rounded(ui.r(6.))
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
                .map(|d| heading_style(d, ui, k))
                .child(heading_in(ui, label))
                .child(
                    // Prism: the name alone, until you point at it or fold it.
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(ui.prism && !folded, |d| d.invisible().group_hover(group.clone(), |s| s.visible()))
                        .text_size(px(12. * k))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ui.text_disabled)
                        .child(total.to_string())
                        .child(crate::icons::caret_in(ui, ui.text_disabled, !folded)),
                )
                .child(div().flex_1())
                // "Show only" this kind, while the heading is hovered (the filter menu has them all).
                .children(only.map(|kd| {
                    div()
                        .id(SharedString::from(format!("only-{label}")))
                        .invisible()
                        .group_hover(group.clone(), |s| s.visible())
                        .h(px(20.))
                        .px(px(6.))
                        .rounded(ui.r(4.))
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
                Row::AllPrs(text) => {
                    list = list.child(fold_row(ui, k, "all-prs".into(), text, false).on_click(cx.listener(|this, _, window, cx| {
                        // Focus goes to the list's search, not back to the terminal.
                        cx.stop_propagation();
                        this.open_pr_list(window, cx);
                    })));
                    continue;
                }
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
                        div().id(id).px(px(4.)).rounded(ui.r(4.)).cursor_pointer().hover(move |d| d.text_color(ui.text_primary)).child(t)
                    };
                    list = list.child(
                        div()
                            .h(px(ui.h(28.)))
                            .flex_none()
                            .pl(px(if ui.prism { ui.z(10.) + ui.z(18.) + ui.z(10.) - 4. } else { 38. }))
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
                            .rounded(ui.r(5.))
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
                            .rounded(ui.r(5.))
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
            if o.kind == Kind::Pr && !is_open(o) {
                // Canvas v3-at A: merged and closed PRs are history, one quiet line each. So is
                // one with no answer from GitHub yet: it isn't known to need anything.
                let pr = ws.panel.prs.get(&o.target).cloned().flatten();
                let merged = pr.as_ref().is_some_and(|p| p.state == "MERGED");
                let title = pr.as_ref().map(|p| p.title.clone()).unwrap_or_default();
                let when = match (&pr, pr.as_ref().and_then(|p| p.ended)) {
                    (None, _) => ws.panel.unknown(&o.target).to_string(),
                    (_, Some(t)) => format!("{} {}", if merged { "merged" } else { "closed" }, ago(t)),
                    _ => age(o.at),
                };
                let (mark, mark_color) = match &pr {
                    None => ("pr-open", ui.text_disabled),
                    Some(_) if merged => ("merge", crate::github::merged()),
                    Some(_) => ("pr-closed", crate::github::closed()),
                };
                // Which tab it came from, when the panel shows more than one.
                let from = if scope == Scope::Tab { String::new() } else { format!(" \u{b7} {tab_title}") };
                let from = crate::sidebar::plain(ui, from);
                let sub = if title.is_empty() { format!("{when}{from}") } else { crate::sidebar::plain(ui, format!("{} \u{b7} {when}{from}", o.label)) };
                list = list.child(
                    div()
                        .id(row_id.clone())
                        .group(row_id.clone())
                        .h(px(if ui.prism { ui.h(40.) } else { 46. }))
                        .when(ui.prism, |d| d.mb(px(ui.z(4.))))
                        .flex_none()
                        .relative()
                        .px(px(ui.z(10.)))
                        .rounded(ui.r(6.))
                        .flex()
                        .items_center()
                        .gap(px(if ui.prism { ui.z(10.) } else { 12. }))
                        .hover(move |d| d.bg(ui.bg_hover))
                        .on_click(open)
                        // The state's color stays (open, merged, closed at a glance).
                        .child(div().w(px(if ui.prism { ui.z(18.) } else { 20. })).h(px(ui.z(20.))).flex_none().flex().items_center().justify_center().child(crate::icons::artifact(mark, mark_color, ui.z(16.))))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .map(|d| if ui.prism { d.line_height(gpui::relative(1.25)) } else { d.gap(px(2.)) })
                                .child(div().truncate().text_size(px(if ui.prism { 13. } else { 12.5 } * k)).text_color(ui.text_primary).child(if title.is_empty() { o.label.clone() } else { title }))
                                .child(div().truncate().text_size(px(if ui.prism { 11. } else { 11.5 } * k)).text_color(if ui.prism { ui.text_secondary } else { ui.text_tertiary }).child(sub)),
                        )
                        .child(hover_buttons.absolute().right(px(6.)).top_0().bottom_0().items_center().pl(px(8.)).bg(ui.bg_hover)),
                );
                continue;
            }
            if o.kind == Kind::Pr {
                // PR card (v3-aj A), for open ones: number, state and age; title; checks ·
                // review; the tab it came from when the panel shows more than one.
                let Some(p) = ws.panel.pr(&o.target).cloned() else { continue };
                let (state, state_color) = crate::github::pr_state(&p.state, p.draft);
                let ink = ui.text_primary;
                let title = Some(p.title.clone()).filter(|t| !t.is_empty());
                let status = status_line(ui, &p, ws.started);
                let from = (scope != Scope::Tab).then(|| format!("from {tab_title}"));
                let rid = row_id.clone();
                if ui.prism {
                    // Canvas board 3: its title, where it is, and what stands between it and
                    // merging. The state shows only when it isn't plainly open.
                    let (repo, number) = o.label.rsplit_once('#').unwrap_or(("", o.label.as_str()));
                    let mut place = if repo.is_empty() { format!("#{number}") } else { format!("#{number} in {repo}") };
                    if state != "Open" {
                        place = format!("{place}, {}", state.to_lowercase());
                    }
                    if let Some(f) = &from {
                        place = format!("{place}, {f}");
                    }
                    list = list.child(
                        div()
                            .id(row_id.clone())
                            .group(row_id.clone())
                            .relative()
                            .flex_none()
                            .mx(px(ui.z(10.)))
                            .mb(px(ui.z(8.)))
                            .p(px(ui.z(14.)))
                            .rounded(px(12.))
                            .bg(ui.text_primary.opacity(0.08))
                            .hover(move |d| d.bg(ui.text_primary.opacity(0.12)))
                            .on_click(open)
                            .flex()
                            .flex_col()
                            .gap(px(ui.z(5.)))
                            .child(
                                div()
                                    .id(SharedString::from(format!("title-{n}")))
                                    .line_clamp(2)
                                    .text_size(px(13. * k))
                                    .line_height(px(17. * k))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ink)
                                    .child(title.unwrap_or_else(|| o.label.clone())),
                            )
                            .child(div().truncate().text_size(px(12. * k)).line_height(px(16. * k)).text_color(ui.text_secondary).child(place))
                            .children(card_checks(ui, &p, ws.started).map(|d| d.text_size(px(12. * k)).line_height(px(16. * k))))
                            .children(review_part(ui, &p).map(|d| d.gap(px(ui.z(6.))).text_size(px(12. * k)).line_height(px(16. * k))))
                            .child(hover_buttons.absolute().right(px(8.)).bottom(px(8.)).rounded(px(6.)).bg(ui.bg_hover)),
                    );
                    continue;
                }
                list = list.child(
                    div()
                        .id(row_id.clone())
                        .group(row_id.clone())
                        .mx(px(4.))
                        .mb(px(6.))
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(ui.r(8.))
                        .bg(ui.bg_raised)
                        .border_1()
                        .border_color(ui.border)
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
                                .child(crate::icons::artifact("pr-open", state_color, 15.))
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
                        .children(from.map(|f| div().truncate().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(f))),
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
            // Prism has a second line for where it is and when.
            let under = ui.prism.then(|| {
                let when = if gone { "deleted".to_string() } else { ago(o.at) };
                let place = match o.kind {
                    Kind::File => folder_of(&o.target),
                    Kind::Artifact => o.detail.clone().unwrap_or_else(|| "Artifact".into()),
                    Kind::Doc => t1k_agent::outputs::doc_kind(&o.target).1.to_string(),
                    _ => host_of(&o.target),
                };
                match (o.kind, place.is_empty()) {
                    (Kind::Artifact, false) => place,
                    (_, false) => format!("{place}, {when}"),
                    _ => when,
                }
            });
            list = list.child(
                div()
                    .id(row_id.clone())
                    .group(row_id.clone())
                    .h(px(if ui.prism { ui.h(40.) } else { 30. }))
                    .when(ui.prism, |d| d.mb(px(ui.z(4.))))
                    .flex_none()
                    .relative()
                    .px(px(ui.z(10.)))
                    .rounded(ui.r(6.))
                    .flex()
                    .items_center()
                    .gap(px(if ui.prism { ui.z(10.) } else { 12. }))
                    .hover(move |d| d.bg(ui.bg_hover))
                    .tooltip(crate::tooltip::text(ui, tip))
                    // A deleted file: nothing to open, only its path to copy.
                    .when(!gone, |d| d.on_click(open))
                    .when(gone, |d| d.opacity(0.6))
                    // The kind's icon, gray, in a 20 pt slot so every title lines up.
                    .child(
                        div().w(px(if ui.prism { ui.z(18.) } else { 20. })).h(px(ui.z(20.))).flex_none().flex().items_center().justify_center().map(|d| match glyph {
                            Some(g) if ui.prism => d.child(crate::icons::artifact(g, if gone { ui.text_disabled } else { ui.accent }, ui.z(16.))),
                            None if ui.prism => d.child(crate::round_icons::draw("deploy", ui.accent, ui.z(16.))),
                            Some(g) => d.child(crate::icons::artifact(g, if gone { ui.text_disabled } else { tone }, if o.kind == Kind::Ticket { 14. } else { 16. })),
                            None => d.text_size(px(12. * k)).text_color(tone).child(icon(o.kind)),
                        }),
                    )
                    .map(|d| match under {
                        Some(u) => d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .line_height(gpui::relative(1.25))
                                .child(div().truncate().text_size(px(13. * k)).text_color(ui.text_primary).child(o.label.clone()))
                                .child(div().truncate().text_size(px(11. * k)).text_color(ui.text_secondary).child(u)),
                        ),
                        None => d
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5 * k)).text_color(ui.text_primary).child(o.label.clone()))
                            .child(div().flex_none().text_size(px(11.5 * k)).text_color(ui.text_disabled).child(when)),
                    })
                    // Over the text on hover instead of beside it, so names and descriptions get the
                    // full width the rest of the time.
                    .child(hover_buttons.absolute().right(px(6.)).top_0().bottom_0().items_center().pl(px(8.)).bg(ui.bg_hover)),
            );
        }
        if links >= 2 {
            list = list.child(
                div()
                    .id(SharedString::from(format!("links-{label}")))
                    .h(px(ui.h(28.)))
                    .px(px(ui.z(10.)))
                    .rounded(ui.r(6.))
                    .flex()
                    .items_center()
                    .gap(px(if ui.prism { ui.z(10.) } else { 8. }))
                    .cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel.links_open = !this.panel.links_open;
                        cx.notify();
                    }))
                    .child(div().w(px(if ui.prism { ui.z(18.) } else { 20. })).h(px(ui.z(20.))).flex_none().flex().items_center().justify_center().child(crate::icons::artifact("link", ui.text_tertiary, ui.z(16.))))
                    .child(div().flex_1().text_size(px(12.5 * k)).text_color(ui.text_secondary).child(if links_open { "Hide artifact links".to_string() } else { format!("{links} more links") }))
                    .child(crate::icons::caret_in(ui, ui.text_tertiary, links_open)),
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
            div().h(px(ui.z(28.))).mt(px(above(ui, hue_n == 0))).px(px(ui.z(10.))).flex().items_center().gap(px(6.)).map(|d| heading_style(d, ui, k)).child("Triggers").child(div().text_size(px(12. * k)).font_weight(FontWeight::NORMAL).text_color(ui.text_disabled).child(fired.len().to_string())),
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
                Some(_) => div().text_size(px(11.)).text_color(ui.text_tertiary).map(|d| if ui.prism { d.child(crate::round_icons::draw("check", ui.text_tertiary, 11.)) } else { d.child("✓") }).into_any_element(),
                None if ui.prism => crate::round_icons::draw("bolt", ui.accent, 15.),
                None => div().text_size(px(11. * k)).text_color(tone).child("⚡").into_any_element(),
            };
            let group = SharedString::from(format!("fired-{id}"));
            list = list.child(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .relative()
                    .h(px(ui.h(28.)))
                    .flex_none()
                    .px(px(ui.z(10.)))
                    .rounded(ui.r(6.))
                    .flex()
                    .items_center()
                    .gap(px(ui.z(8.)))
                    .cursor_pointer()
                    .hover(move |d| d.bg(ui.bg_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trig.open = if this.trig.open == Some(id) { None } else { Some(id) };
                        cx.notify();
                    }))
                    .child(div().size(px(ui.z(20.))).flex_none().flex().items_center().justify_center().child(mark))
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
                    .child(div().flex_none().font_family(crate::prism::num_font(ui)).text_size(px(10.5 * k)).text_color(ui.text_tertiary).group_hover(group.clone(), |d| d.invisible()).child(age(f.at)))
                    .child(div().absolute().right(px(28.)).invisible().group_hover(group.clone(), |d| d.visible()).font_family(crate::prism::num_font(ui)).text_size(px(10.5 * k)).text_color(ui.text_secondary).child(clock(f.at)))
                    .child(div().flex_none().text_size(px(11.)).text_color(ui.text_tertiary).map(|d| if ui.prism { d.child(crate::icons::caret_in(ui, ui.text_tertiary, open)) } else { d.child(if open { "⌄" } else { "›" }) })),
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
                let mut d = div().ml(px(ui.z(38.))).mr(px(ui.z(10.))).mb(px(6.)).flex().flex_col().gap(px(4.));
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
                                .rounded(ui.r(6.))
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
                                    .rounded(ui.r(5.))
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
    // What the canvas shows last: the session itself.
    if ui.prism && scope == Scope::Tab && filter.is_none() && !items.is_empty() {
        list = list.children(session_section(ws, cx));
    }
    if items.is_empty() {
        let hint = match scope {
            Scope::Tab => "Nothing from this tab yet. PRs, artifacts, docs, tickets and edited files from its Claude session show up here.",
            Scope::Project => "Nothing from this project's tabs yet.",
            Scope::All => "No session outputs yet.",
        };
        list = list.child(div().p(px(if ui.prism { ui.z(10.) } else { 14. })).text_size(px(12. * k)).text_color(ui.text_tertiary).child(hint));
        if ui.prism && scope == Scope::Tab {
            list = list.children(session_section(ws, cx));
        }
    }

    div()
        .id("outputs-panel")
        .relative()
        .map(|d| crate::prism::side_panel(d, ws, ws.panel_w()))
        .flex()
        .flex_col()
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(list)
                .child(crate::scroll_bar::overlay(&ws.outputs_scroll, &ws.outputs_bar, ui.text_tertiary, ui.prism)),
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

impl Workspace {
    /// The panel's width: as dragged, or where the design starts it (0: never dragged).
    pub fn panel_w(&self) -> f32 {
        match (self.prism(), self.panel.width) {
            (true, w) if w <= 0. => (crate::prism::PANE_W * self.config.interface.zoom()).round(),
            (_, w) => w.max(self.panel_min()),
        }
    }

    fn panel_min(&self) -> f32 {
        if self.prism() { crate::prism::PANE_MIN } else { MIN_W }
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
                this.panel.width = 0.;
                this.save();
                cx.notify();
            }
        }))
        // A hairline that lights up on hover and while dragging.
        .child(div().absolute().top_0().bottom_0().left(px(3.5)).w(px(1.)).when(on, |d| d.bg(ui.accent)).group_hover("outputs-edge", |d| d.bg(ui.accent.opacity(0.6))))
}

impl Workspace {
    /// The pointer at `x` (window coordinates) while the panel's edge is dragged. It stays
    /// at least `panel_min` wide and leaves the terminal at least 360 pt.
    pub fn panel_drag_move(&mut self, x: gpui::Pixels, window: &gpui::Window, cx: &mut Context<Self>) {
        let total = f32::from(window.viewport_size().width);
        let max = (total - self.content_x() - 360.).max(self.panel_min());
        let w = (total - f32::from(x)).clamp(self.panel_min(), max).round();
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
        parse_pr(&serde_json::from_str(json).unwrap()).expect("parses")
    }

    #[test]
    fn parses_title_checks_and_reviews() {
        let p = pr(r#"{
            "state": "OPEN", "isDraft": false, "title": "  Score coding outcomes per turn ",
            "reviewDecision": "APPROVED",
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {
                "checkRunCountsByState": [{"state": "SUCCESS", "count": 1}, {"state": "IN_PROGRESS", "count": 1}, {"state": "FAILURE", "count": 0}],
                "statusContextCountsByState": [{"state": "FAILURE", "count": 1}]
            }}}}]},
            "latestReviews": {"nodes": [
                {"author": {"login": "ana"}, "state": "APPROVED"},
                {"author": {"login": "bo"}, "state": "COMMENTED"},
                {"author": {"login": "cy"}, "state": "CHANGES_REQUESTED"}
            ]}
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
        let p = pr(r#"{"state": "OPEN", "isDraft": true, "reviewDecision": null, "latestReviews": {"nodes": []}, "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}}"#);
        assert!(p.draft);
        assert_eq!(p.title, "");
        assert_eq!(p.ci(), Checks::None);
        assert_eq!(p.review(), Review::None);
        assert!(parse_pr(&serde_json::Value::Null).is_none());
        assert!(parse_pr(&serde_json::json!({})).is_none());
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
        let commented = pr(r#"{"state": "OPEN", "reviewDecision": "", "latestReviews": {"nodes": [{"author": {"login": "bo"}, "state": "COMMENTED"}]}}"#);
        assert_eq!(commented.review(), Review::None);
    }

    #[test]
    fn a_batch_keeps_what_it_got() {
        let urls: Vec<String> = (1..=2).map(|n| format!("https://github.com/a/b/pull/{n}")).collect();
        let q = batch_query(2);
        assert!(q.starts_with("query($u0:URI!,$u1:URI!){p0:resource(url:$u0){...F} p1:resource(url:$u1){...F}}"), "{q}");
        assert_eq!(q.matches('{').count(), q.matches('}').count());
        // One PR we can't see: GitHub answers null for it, with an error beside the data.
        let found = parse_batch(br#"{"data":{"p0":{"state":"OPEN","title":"A"},"p1":null},"errors":[{"type":"FORBIDDEN"}]}"#, &urls).unwrap();
        assert_eq!(found[0].1.as_ref().unwrap().title, "A");
        assert!(found[1].1.is_none());
        // Rate limited, or no answer: not a word about the PRs.
        assert!(parse_batch(br#"{"errors":[{"type":"RATE_LIMITED"}]}"#, &urls).is_none());
        assert!(parse_batch(b"", &urls).is_none());

        let mut p = PanelState::default();
        let now = Instant::now();
        p.learn(Ok(found));
        assert!(!p.stale(&urls[0], now), "just fetched");
        assert!(p.stale(&urls[0], now + PR_TTL * 2));
        assert!(!p.stale(&urls[1], now), "a miss waits");
        assert!(p.stale(&urls[1], now + PR_TTL * 2), "then is asked for again");
        p.prs.get_mut(&urls[0]).unwrap().as_mut().unwrap().state = "MERGED".into();
        assert!(!p.stale(&urls[0], now + CLOSED_TTL * 100), "merged is final");
        // A failed request pauses everything and forgets nothing.
        p.learn(Err("offline".into()));
        p.learn(Err("offline".into()));
        assert_eq!(p.gh_down.unwrap().0, 2);
        assert!(p.pr(&urls[0]).is_some());
        p.learn(Ok(vec![]));
        assert!(p.gh_down.is_none());
    }

    /// Asks GitHub, through a signed-in gh: `cargo test -p t1k-app live_batch -- --ignored`.
    #[test]
    #[ignore]
    fn live_batch() {
        let urls: Vec<String> = ["cli/cli/pull/1", "cli/cli/pull/15412", "cli/no-such-repo/pull/1"].map(|p| format!("https://github.com/{p}")).to_vec();
        let found = fetch_prs(&urls).expect("gh answers");
        assert!(found[..2].iter().all(|(_, p)| p.as_ref().is_some_and(|p| !p.title.is_empty())), "{found:?}");
        assert!(found[2].1.is_none());
    }

    #[test]
    fn backoff_doubles_to_a_cap() {
        let s = Duration::from_secs;
        assert_eq!([1, 2, 3, 40].map(|n| backoff(n, s(60), s(900))), [s(60), s(120), s(240), s(900)]);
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
    /// The PR section's last line: opens the list of all of them.
    AllPrs(String),
    Deleted { n: usize, open: bool },
    Both { open: bool, text: String, n: usize, dopen: bool },
}

/// A quiet 28 pt row that folds or unfolds part of a section (canvas v3-at A).
fn fold_row(ui: UiColors, k: f32, id: SharedString, text: String, open: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(ui.h(28.)))
        .flex_none()
        .px(px(ui.z(10.)))
        .rounded(ui.r(6.))
        .flex()
        .items_center()
        .gap(px(if ui.prism { ui.z(10.) } else { 12. }))
        .cursor_pointer()
        .hover(move |d| d.bg(ui.bg_hover))
        .child(div().w(px(if ui.prism { ui.z(18.) } else { 20. })).flex_none())
        .child(div().flex_1().text_size(px(12. * k)).text_color(ui.text_tertiary).child(text))
        .child(crate::icons::caret_in(ui, ui.text_tertiary, open))
}
