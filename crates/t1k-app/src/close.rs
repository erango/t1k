//! Closing tabs from the sidebar (canvas v3-r, option a′): an × on hover, a gentle close for
//! running programs, an undo toast, and ⌘⇧T to reopen what you closed.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Window};
use t1k_agent::Status;

use crate::workspace::Workspace;

pub(crate) const SHELLS: &[&str] = &["zsh", "bash", "fish", "sh", "login", "nu", "xonsh"];
pub(crate) const TOAST: Duration = Duration::from_secs(6);
const KEEP: usize = 20;

/// Enough of a closed tab to bring it back.
#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub cwd: Option<PathBuf>,
    pub manual_title: Option<String>,
    pub title: String,
    pub pinned_group: Option<PathBuf>,
    pub icon: Option<crate::custom_icon::Icon>,
    pub session: Option<String>,
    /// Its scrollback, replayed when it reopens (no banner).
    pub scrollback: Vec<u8>,
    /// Tabs closed together (a whole group) share a batch and come back together. 0 = alone.
    pub batch: u64,
    /// Its card in tab history, dropped again if Undo brings it back.
    pub history: Option<String>,
}

impl Workspace {
    pub(crate) fn foreground_program(&self, ix: usize, cx: &gpui::App) -> Option<String> {
        let n = self.tabs.get(ix)?.view.read(cx).terminal.foreground_name()?;
        (!SHELLS.contains(&n.trim_start_matches('-'))).then_some(n)
    }

    /// The × (and middle-click, and the menu's Close tab): a running program asks first, in
    /// the row (a Claude session only while it's working or waiting on you); an idle Claude
    /// session ends cleanly and can come back from Recent. Undo works either way.
    pub fn request_close(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(ix) else { return };
        let id = t.id.clone();
        if self.foreground_program(ix, cx).is_none() {
            self.close_with_undo(ix, window, cx);
            return;
        }
        let claude = self.claude_tab(ix);
        // Watching counts: closing the tab stops what it watches.
        let busy = matches!(t.status(), Some(Status::Working) | Some(Status::NeedsInput { .. })) || t.watching().is_some();
        if claude && !busy {
            self.close_claude_gently(id, 0, None, window, cx);
        } else {
            self.confirm_close = Some(id);
            cx.notify();
        }
    }

    pub fn claude_tab(&self, ix: usize) -> bool {
        self.tabs[ix].agent.as_ref().is_some_and(|a| a.kind == t1k_agent::agents::AgentKind::Claude && !a.session_id.is_empty())
    }

    /// Stop in the row's confirm: Claude exits cleanly first; anything else just closes
    /// (closing the tab hangs it up, as closing a terminal window does).
    pub fn confirm_stop(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close = None;
        if self.claude_tab(ix) {
            let id = self.tabs[ix].id.clone();
            self.close_claude_gently(id, 0, None, window, cx);
        } else {
            self.close_with_undo(ix, window, cx);
        }
    }

    /// Tabs in a group still running something (an idle Claude session doesn't count: it
    /// ends cleanly and comes back with Undo).
    pub fn running_in_group(&self, key: &std::path::Path, cx: &gpui::App) -> usize {
        (0..self.tabs.len())
            .filter(|&i| self.tabs[i].group == key && self.foreground_program(i, cx).is_some())
            .filter(|&i| !self.claude_tab(i) || matches!(self.tabs[i].status(), Some(Status::Working) | Some(Status::NeedsInput { .. })))
            .count()
    }

    /// The group menu's Close group: every tab in it, Claude sessions ending cleanly, under one
    /// Undo that brings the whole group back. Closing the last group leaves a fresh tab.
    pub fn close_group(&mut self, key: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close_group = None;
        let ids: Vec<String> = self.visual_order().into_iter().filter(|&i| self.tabs[i].group == key).map(|i| self.tabs[i].id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        if ids.len() == self.tabs.len() {
            self.open_tab(None, None, window, cx);
        }
        self.close_batch += 1;
        let batch = self.close_batch;
        let n = ids.len();
        let toast = format!("{} · {n} tab{}", self.group_label(&key), if n == 1 { "" } else { "s" });
        for id in ids {
            let Some(ix) = self.tabs.iter().position(|t| t.id == id) else { continue };
            if self.claude_tab(ix) && self.foreground_program(ix, cx).is_some() {
                self.close_claude_gently(id, batch, Some(toast.clone()), window, cx);
            } else {
                self.close_with_undo_in(ix, batch, Some(toast.clone()), window, cx);
            }
        }
    }

    /// Claude asks for a second Ctrl-C to exit; then close, so its session is saved for Recent.
    fn close_claude_gently(&mut self, id: String, batch: u64, toast: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // Pick where to land now, in the order you see: once the session ends the tab sorts
        // to the bottom of its group, and its neighbors then would be the wrong ones.
        if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
            self.land_after_close = self.after_close_target(self.active).map(|i| (id.clone(), self.tabs[i].id.clone()));
        }
        if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
            t.view.read(cx).terminal.write(b"\x03".to_vec());
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let _ = this.update(cx, |ws, cx| {
                if let Some(t) = ws.tabs.iter().find(|t| t.id == id) {
                    t.view.read(cx).terminal.write(b"\x03".to_vec());
                }
            });
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update_in(cx, |ws, window, cx| {
                if let Some(ix) = ws.tabs.iter().position(|t| t.id == id) {
                    ws.close_with_undo_in(ix, batch, toast, window, cx);
                }
            });
        })
        .detach();
    }

    /// Close and remember the tab so Undo / ⌘⇧T can bring it back.
    pub fn close_with_undo(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_with_undo_in(ix, 0, None, window, cx);
    }

    /// `close_with_undo` as part of a batch, with the toast's text (default: the tab's title).
    fn close_with_undo_in(&mut self, ix: usize, batch: u64, toast: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(ix) else { return };
        let closed = ClosedTab {
            cwd: t.view.read(cx).terminal.cwd().or_else(|| t.cwd.clone()),
            manual_title: t.manual_title.clone(),
            title: t.title(),
            pinned_group: t.pinned_group.clone(),
            icon: t.icon.clone(),
            session: t.agent.as_ref().map(|a| a.session_id.clone()).filter(|s| !s.is_empty()).or_else(|| t.last_session.clone()),
            scrollback: t.view.read(cx).terminal.snapshot(5_000),
            batch,
            history: None,
        };
        if self.confirm_close.as_deref() == Some(t.id.as_str()) {
            self.confirm_close = None;
        }
        self.closed.push(closed.clone());
        if self.closed.len() > KEEP {
            self.closed.remove(0);
        }
        self.close_tab_at(ix, window, cx);
        if let Some(c) = self.closed.last_mut() {
            c.history = self.last_archived.take();
        }
        self.toast_rises();
        self.close_toast = Some((toast.unwrap_or(closed.title), Instant::now()));
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            // It slides away at the end, which needs a frame to start from.
            cx.background_executor().timer(TOAST - crate::power::TOAST_OUT).await;
            let _ = this.update(cx, |_, cx| cx.notify());
            cx.background_executor().timer(crate::power::TOAST_OUT).await;
            let _ = this.update(cx, |ws, cx| {
                if ws.close_toast.as_ref().is_some_and(|(_, at)| at.elapsed() >= TOAST) {
                    ws.close_toast = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Undo / ⌘⇧T: reopen the last closed tab in its folder and group, with its scrollback;
    /// a Claude tab resumes its session. A program that was stopped isn't run again.
    pub fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.closed.pop() else { return };
        self.close_toast = None;
        // A closed group comes back whole, in its order.
        let mut all = vec![last];
        while all[0].batch != 0 && self.closed.last().is_some_and(|c| c.batch == all[0].batch) {
            all.insert(0, self.closed.pop().unwrap());
        }
        let mut ids = Vec::new();
        for c in all {
            self.reopen_one(c, window, cx);
            ids.extend(self.tabs.last().map(|t| t.id.clone()));
        }
        self.power_on(ids);
        self.save();
        cx.notify();
    }

    fn reopen_one(&mut self, c: ClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = &c.history {
            crate::history::forget(h);
        }
        let cwd = c.cwd.filter(|p| p.is_dir());
        // Its output comes back; the shell starts fresh (its history file still has what
        // you typed, so ↑ finds it), with nothing typed in.
        self.restore_next = Some(c.scrollback);
        self.open_tab(cwd, c.manual_title, window, cx);
        let ix = self.tabs.len() - 1;
        self.tabs[ix].icon = c.icon;
        if let Some(g) = c.pinned_group {
            self.move_tab(ix, Some(g), cx);
        }
        if let Some(sid) = c.session {
            self.attach_session(ix, &sid);
            self.tabs[ix].view.read(cx).terminal.write(format!("claude --resume {sid}\r").into_bytes());
            self.recent.retain(|r| r.session_id != sid);
        }
        self.save();
        cx.notify();
    }
}

/// The × at a row's right end, shown while the row is hovered.
pub fn close_button(ws: &Workspace, ix: usize, _row_group: gpui::SharedString, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let shown = ws.tabs.get(ix).is_some_and(|t| ws.hover_row.as_deref() == Some(t.id.as_str()));
    let keys = crate::keymap::display_for(&crate::actions::CloseTab, &ws.config.keys);
    div()
        .id(gpui::SharedString::from(format!("close-{ix}")))
        // No width at rest, so titles keep their room; on hover it takes 20 px and the
        // right-end content (wait time, spinner) shifts left instead of being covered.
        // (Drawn from the workspace's hovered row: a group-hover style never showed it.)
        .w(px(if shown { 20. } else { 0. }))
        .h(px(20.))
        .flex_none()
        .overflow_hidden()
        .rounded(ui.r(5.))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |d| d.bg(ui.bg_selected))
        .tooltip(crate::tooltip::text(ui, format!("Close tab  {keys}")))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.request_close(ix, window, cx);
        }))
        .child(crate::icons::close(ui.text_secondary))
}

/// "Stop npm run dev?" in place of a row's title, with Stop and Cancel.
pub fn confirm_row(ws: &Workspace, ix: usize, k: f32, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let what = if ws.claude_tab(ix) {
        "this Claude session".to_string()
    } else {
        let c = ws.tabs[ix].view.read(cx).terminal.foreground_command().map(|(c, _)| c).unwrap_or_else(|| "this program".into());
        c.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
    };
    let small = |id: &'static str, label: &'static str, primary: bool| {
        div()
            .id(id)
            .h(px(22.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(ui.r(5.))
            .text_size(px(11.5 * k))
            .when(primary, |d| d.bg(ui.status_error).text_color(t1k_themes::on_hsla(ui.status_error)).font_weight(FontWeight::MEDIUM))
            .when(!primary, |d| d.bg(ui.bg_control).text_color(ui.text_primary))
            .hover(|d| d.opacity(0.85))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(label)
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5 * k)).text_color(ui.text_primary).child(format!("Stop {what}?")))
        .child(small("confirm-cancel", "Cancel", false).on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.confirm_close = None;
            cx.notify();
        })))
        .child(small("confirm-stop", "Stop", true).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.confirm_stop(ix, window, cx);
        })))
        .into_any_element()
}

/// "Closed <title> · Undo ⌘⇧T" at the bottom of the sidebar for a few seconds.
pub fn toast(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let ui = ws.ui;
    let (title, at) = ws.close_toast.as_ref()?;
    let (opacity, below) = ws.power.toast_look(*at, TOAST)?;
    let keys = crate::keymap::display_for(&crate::actions::ReopenClosedTab, &ws.config.keys);
    Some(
        div()
            .absolute()
            .left(px(10.))
            .right(px(10.))
            .bottom(px(10. - below))
            .opacity(opacity)
            .h(px(34.))
            .px(px(12.))
            .rounded(ui.r(8.))
            // Inverted (canvas v3-bf B): stands off the sidebar in any theme.
            .bg(ui.toast_bg)
            .shadow_lg()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .child(div().flex_1().min_w_0().truncate().text_color(ui.toast_text).child(format!("Closed {title}")))
            .child(
                div()
                    .id("undo-close")
                    .flex_none()
                    .flex()
                    .gap(px(6.))
                    .text_color(ui.toast_accent)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.reopen_closed(window, cx)))
                    .child("Undo")
                    .child(div().font_family("JetBrains Mono").text_size(px(11.)).text_color(ui.toast_muted).child(keys)),
            )
            .into_any_element(),
    )
}

impl Workspace {
    /// Keep a closed tab's search card and output in tab history (canvas v3-bi). Called just
    /// before the tab goes; blank shells and demo tabs aren't kept.
    pub(crate) fn archive_tab(&mut self, ix: usize, cx: &gpui::App) {
        self.last_archived = None;
        if !self.config.privacy.remember_closed_tabs || crate::demo::on() {
            return;
        }
        let Some(t) = self.tabs.get(ix) else { return };
        let term = &t.view.read(cx).terminal;
        let output = term.snapshot(crate::history::OUTPUT_LINES);
        let text = crate::history::plain(&output);
        let a = t.agent.as_ref();
        let session = a.map(|a| a.session_id.clone()).filter(|s| !s.is_empty()).or_else(|| t.last_session.clone());
        let card = crate::history::Card {
            id: uuid::Uuid::new_v4().simple().to_string(),
            closed_at: crate::history::now(),
            title: t.title(),
            manual_title: t.manual_title.clone(),
            group: t.group.clone(),
            project: self.group_label(&t.group),
            pinned_group: t.pinned_group.clone(),
            cwd: term.cwd().or_else(|| t.cwd.clone()),
            icon: t.icon.clone(),
            program: a.map(|a| a.kind.program().to_string()).or_else(|| t.program.clone()),
            agent: a.map(|a| a.kind.id().to_string()).or_else(|| session.as_ref().map(|_| "claude".to_string())),
            session,
            branch: t.branch(),
            prs: a.map(|a| a.prs.clone()).unwrap_or_default(),
            first_prompt: a.and_then(|a| a.first_prompt.clone()),
            recap: a.and_then(|a| a.recap.clone()),
            goal: a.and_then(|a| a.goal.clone()),
            last: match a {
                Some(a) => a.now.clone().or_else(|| a.last_prompt.clone()),
                None => Some(crate::history::tail_lines(&text, 6)),
            },
            output: false,
        };
        if crate::history::blank(&card, &text) {
            return;
        }
        self.last_archived = Some(card.id.clone());
        crate::history::add(card, &output);
    }

    /// ⌘P on a closed tab: bring it back as a restart would. Its folder, group, name and
    /// icon; its saved output under a line saying when it closed; its agent session resumed
    /// (Claude with its transcript at once, others typed in for one Enter).
    pub fn reopen_history(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((card, output)) = crate::history::take(id) else { return };
        let mut bytes = output.clone().unwrap_or_default();
        bytes.extend(crate::history::banner(&card, output.is_some()));
        self.restore_next = Some(bytes);
        let cwd = card.cwd.clone().filter(|p| p.is_dir());
        self.open_tab(cwd, card.manual_title.clone(), window, cx);
        let ix = self.tabs.len() - 1;
        self.tabs[ix].icon = card.icon.clone();
        if let Some(g) = card.pinned_group.clone() {
            self.move_tab(ix, Some(g), cx);
        }
        if let (Some(cmd), Some(sid)) = (card.resume_command(), card.session.clone()) {
            let claude = card.agent.as_deref().unwrap_or("claude") == "claude";
            let transcript = claude.then(|| crate::session::find_transcript(&sid)).flatten();
            if claude {
                self.attach_session(ix, &sid);
            }
            let tab = &mut self.tabs[ix];
            if transcript.is_some() {
                tab.view.read(cx).terminal.write(format!("{cmd}\r").into_bytes());
            } else {
                tab.draft = Some((cmd, Instant::now(), None));
            }
            self.recent.retain(|r| r.session_id != sid);
        }
        self.save();
        cx.notify();
    }
}

