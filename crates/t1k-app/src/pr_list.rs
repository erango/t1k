//! Every PR in the outputs panel's scope (canvas v3-bl): opened by the session or only
//! mentioned, grouped by repo, with a search. It takes the place of the panel's sections;
//! ‹ or Esc goes back to them.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{div, prelude::*, px, uniform_list, AnyElement, ClipboardItem, Context, FontWeight, KeyDownEvent, MouseButton, SharedString, UniformListScrollHandle, Window};
use t1k_agent::outputs::{Kind, Output};

use crate::input::{self, Key};
use crate::outputs_panel::{age, needle, PanelState, Scope};
use crate::workspace::Workspace;

pub struct PrList {
    pub query: String,
    /// The Mentioned tab, instead of Opened here.
    pub mentioned: bool,
    /// The tab it was opened for: with the panel on This tab, another tab shows its sections.
    pub tab: String,
    /// Keys go to the search field.
    pub typing: bool,
    /// Repos folded to their heading.
    pub folded: HashSet<String>,
    pub scroll: UniformListScrollHandle,
}

impl PrList {
    /// Mentioned PRs are on screen, or a search needs their titles.
    pub fn shows_mentioned(&self) -> bool {
        self.mentioned || !self.query.trim().is_empty()
    }
}

/// "owner/repo" of a PR's URL.
fn repo_of(url: &str) -> &str {
    let path = url.trim_start_matches("https://github.com/");
    path.split_once("/pull/").map_or(path, |(r, _)| r)
}

/// Every word of the search is in the PR's number, title or repo.
fn matches(query: &str, o: &Output, title: &str) -> bool {
    let hay = format!("#{} {} {title}", o.target.rsplit('/').next().unwrap_or(""), repo_of(&o.target)).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

#[derive(Debug, PartialEq)]
enum Line {
    Repo { key: String, n: usize, folded: bool },
    Pr { tab: usize, url: String, text: String, state: String, needle: String },
}

/// The list's lines: repos by their newest PR, each with its open PRs first. `prs` is newest first.
fn lines(prs: &[&(usize, Output)], panel: &PanelState, folded: &HashSet<String>) -> Vec<Line> {
    let mut repos: Vec<(&str, Vec<&(usize, Output)>)> = Vec::new();
    for x in prs {
        let r = repo_of(&x.1.target);
        match repos.iter_mut().find(|(k, _)| *k == r) {
            Some((_, v)) => v.push(x),
            None => repos.push((r, vec![x])),
        }
    }
    let mut out = Vec::new();
    for (r, mut v) in repos {
        let shut = folded.contains(r);
        out.push(Line::Repo { key: r.to_string(), n: v.len(), folded: shut });
        if shut {
            continue;
        }
        v.sort_by_key(|x| panel.pr(&x.1.target).is_none_or(|p| p.finished()));
        out.extend(v.into_iter().map(|(tab, o)| {
            let num = o.target.rsplit('/').next().unwrap_or("");
            let info = panel.pr(&o.target);
            let title = info.map(|p| p.title.as_str()).unwrap_or("");
            let state = match info {
                None => panel.unknown(&o.target).to_string(),
                Some(p) if !p.finished() => if p.draft { "draft" } else { "open" }.to_string(),
                Some(p) => {
                    let verb = if p.state == "MERGED" { "merged" } else { "closed" };
                    p.ended.map_or(verb.to_string(), |t| format!("{verb} {}", age(t)))
                }
            };
            Line::Pr { tab: *tab, url: o.target.clone(), text: format!("#{num} {title}").trim_end().to_string(), state, needle: needle(o) }
        }));
    }
    out
}

impl Workspace {
    /// The open list, if it belongs to what the panel shows now.
    pub fn pr_list(&self) -> Option<&PrList> {
        let l = self.panel.list.as_ref()?;
        (self.panel.open && (self.panel.scope != Scope::Tab || self.tabs.get(self.active).is_some_and(|t| t.id == l.tab))).then_some(l)
    }

    pub fn open_pr_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active).map(|t| t.id.clone()) else { return };
        self.panel.list = Some(PrList { query: String::new(), mentioned: false, tab, typing: true, folded: HashSet::new(), scroll: UniformListScrollHandle::new() });
        self.panel.menu = None;
        window.focus(&self.panel_focus);
        cx.notify();
    }

    fn close_pr_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel.list = None;
        self.refocus_terminal(window, cx);
        cx.notify();
    }

    fn pr_list_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.panel.list.as_mut() else { return };
        let edited = if ev.keystroke.modifiers.platform && ev.keystroke.key == "v" {
            let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
            l.query.push_str(text.lines().next().unwrap_or_default());
            true
        } else {
            match input::handle(&mut l.query, ev) {
                Key::Cancel => {
                    cx.stop_propagation();
                    return self.close_pr_list(window, cx);
                }
                Key::Edited => true,
                _ => return,
            }
        };
        if edited {
            l.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        }
        cx.stop_propagation();
        cx.notify();
    }
}

pub fn render(ws: &Workspace, l: &PrList, all: &[(usize, Output)], cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let k = ws.config.interface.text_scale();
    let prs: Vec<&(usize, Output)> = all.iter().filter(|(_, o)| o.kind == Kind::Pr).collect();
    let hits: Vec<&(usize, Output)> = prs.iter().copied().filter(|(_, o)| matches(&l.query, o, ws.panel.pr(&o.target).map_or("", |p| &p.title))).collect();
    let searching = !l.query.trim().is_empty();
    let count = if searching { format!("{} of {}", hits.len(), prs.len()) } else { prs.len().to_string() };
    let (opened, mentioned): (Vec<_>, Vec<_>) = hits.into_iter().partition(|(_, o)| o.opened);
    // Sessions that don't say which PRs they opened have nothing to split.
    let split = prs.iter().any(|(_, o)| !o.opened);
    let counts = (opened.len(), mentioned.len());
    let on_mentioned = split && l.mentioned;
    let shown = if on_mentioned { mentioned } else { opened };
    let checked = ws.panel.checked(&mut shown.iter().map(|x| x.1.target.as_str()));

    let header = div()
        .h(px(ws.panel_bar_h()))
        .flex_none()
        .pl(px(8.))
        .pr(px(14.))
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .id("prs-back")
                .size(px(24.))
                .flex_none()
                .rounded(ui.r(5.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |d| d.bg(ui.bg_hover))
                .tooltip(crate::tooltip::text(ui, "Back to outputs  esc"))
                .on_click(cx.listener(|this, _, window, cx| this.close_pr_list(window, cx)))
                .child(crate::icons::chevron_at(ui.text_tertiary, true, 14.)),
        )
        .child(div().text_size(px(13. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child("Pull requests"))
        .child(div().text_size(px(12. * k)).text_color(ui.text_disabled).child(count))
        .child(div().flex_1())
        .child(div().text_size(px(11.5 * k)).text_color(ui.text_disabled).child(checked));

    let header = if ui.prism {
        crate::outputs_panel::title_row(ws)
            .child(crate::outputs_panel::back_button("prs-back", ui, "Back to outputs  esc").on_click(cx.listener(|this, _, window, cx| this.close_pr_list(window, cx))))
            .child(div().flex_none().text_size(px(13. * k)).font_weight(FontWeight::BOLD).text_color(ui.text_primary).child("Pull Requests"))
    } else {
        header
    };

    let caret = if l.typing { "▏" } else { "" };
    let field = div()
        .mx(px(if ui.prism { 2. * ui.z(10.) } else { 10. }))
        .mt(px(2.))
        .mb(px(6.))
        .h(px(ui.z(30.)))
        .flex_none()
        .px(px(10.))
        .rounded(ui.r(7.))
        .bg(ui.bg_raised)
        .border_1()
        .border_color(if l.typing { ui.accent } else { ui.border })
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5 * k))
        .cursor_text()
        .child(crate::icons::search(ui.text_tertiary))
        .child(if l.query.is_empty() {
            div().flex_1().min_w_0().truncate().text_color(ui.text_tertiary).child(format!("{caret}Find a PR, title or repo"))
        } else {
            div().flex_1().min_w_0().truncate().text_color(ui.text_primary).child(format!("{}{caret}", l.query))
        });

    let tab = |id: &'static str, text: &'static str, n: usize, to: bool| {
        let on = on_mentioned == to;
        div()
            .id(id)
            .h(px(ui.z(26.)))
            .px(px(6.))
            .rounded(ui.r(5.))
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .hover(move |d| d.bg(ui.bg_hover))
            .text_size(px(12. * k))
            .text_color(if on { ui.text_primary } else { ui.text_tertiary })
            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(l) = this.panel.list.as_mut() {
                    l.mentioned = to;
                    l.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                cx.notify();
            }))
            .child(text)
            .child(div().font_weight(FontWeight::NORMAL).text_color(ui.text_disabled).child(n.to_string()))
    };
    let tabs = split.then(|| {
        div().flex_none().px(px(if ui.prism { 2. * ui.z(10.) - 6. } else { 10. })).pb(px(4.)).flex().gap(px(6.)).child(tab("prs-opened", "Opened here", counts.0, false)).child(tab("prs-mentioned", "Mentioned", counts.1, true))
    });

    let rows = Rc::new(lines(&shown, &ws.panel, &l.folded));
    let body = if rows.is_empty() {
        // A match under the other tab isn't missed.
        let (here, there, other) = if on_mentioned { ("mentioned", counts.0, "Opened here") } else { ("opened here", counts.1, "Mentioned") };
        let hint = match (searching, split && there > 0) {
            (true, true) => format!("No PR {here} matches. {there} under {other}."),
            (true, false) => "No PRs match.".to_string(),
            _ => "No PRs here.".to_string(),
        };
        div().flex_1().px(px(16.)).py(px(10.)).text_size(px(12. * k)).text_color(ui.text_tertiary).child(hint).into_any_element()
    } else {
        let entity = cx.entity();
        let list = uniform_list("prs-lines", rows.len(), move |range, _, _| range.map(|i| line(&rows[i], i, ui, k, &entity)).collect::<Vec<_>>())
            .track_scroll(l.scroll.clone())
            .size_full()
            .px(px(if ui.prism { 2. * ui.z(10.) - 8. } else { 6. }));
        let base = l.scroll.0.borrow().base_handle.clone();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            // Scrolling alone doesn't re-render the workspace, and the scrollbar is drawn by it.
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
            .child(list)
            .child(crate::scroll_bar::overlay(&base, &ws.outputs_bar, ui.text_tertiary, ui.prism))
            .into_any_element()
    };

    div()
        .id("prs-list")
        .track_focus(&ws.panel_focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.pr_list_key(ev, window, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Some(l) = this.panel.list.as_mut() {
                    l.typing = true;
                }
                cx.notify();
            }),
        )
        // A click in the list keeps the keys here; the workspace would hand them back to the
        // terminal. The end of a drag still has to reach it.
        .on_mouse_up(MouseButton::Left, |_, _, cx| {
            if !cx.has_active_drag() {
                cx.stop_propagation();
            }
        })
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(field)
        .children(tabs)
        .child(body)
        .into_any_element()
}

fn line(row: &Line, i: usize, ui: t1k_themes::UiColors, k: f32, ws: &gpui::Entity<Workspace>) -> AnyElement {
    let id = SharedString::from(format!("prs-{i}"));
    let base = div().id(id.clone()).group(id.clone()).h(px(ui.h(30.))).w_full().px(px(8.)).rounded(ui.r(6.)).flex().items_center().gap(px(8.)).cursor_pointer().hover(move |d| d.bg(ui.bg_hover));
    match row {
        Line::Repo { key, n, folded } => {
            let (ws, repo) = (ws.clone(), key.clone());
            base.on_click(move |_, _, cx| {
                ws.update(cx, |this, cx| {
                    if let Some(l) = this.panel.list.as_mut() {
                        if !l.folded.remove(&repo) {
                            l.folded.insert(repo.clone());
                        }
                    }
                    cx.notify();
                })
            })
            .tooltip(crate::tooltip::text(ui, key.clone()))
            .child(crate::icons::caret_in(ui, ui.text_tertiary, !folded))
            .child(div().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(12. * k)).text_color(ui.text_primary).child(key.rsplit('/').next().unwrap_or(key).to_string()))
            .child(div().text_size(px(12. * k)).text_color(ui.text_disabled).child(n.to_string()))
            .into_any_element()
        }
        Line::Pr { tab, url, text, state, needle } => {
            let button = |name: &str| div().id(SharedString::from(format!("prs-{name}-{i}"))).h(px(22.)).px(px(6.)).rounded(ui.r(5.)).flex().items_center().text_size(px(11. * k)).text_color(ui.text_tertiary).hover(move |d| d.bg(ui.text_primary.opacity(0.12)).text_color(ui.text_primary));
            let (ws, tab, needle) = (ws.clone(), *tab, needle.clone());
            let (open, copy) = (url.clone(), url.clone());
            base.relative()
                .on_click(move |_, _, cx| cx.open_url(&open))
                .tooltip(crate::tooltip::text(ui, text.clone()))
                .child(div().w(px(12.)).flex_none())
                // Placed in a box of known width: a flex child's text is measured at full length
                // first, and then cut without its "…".
                .child(div().flex_1().h_full().relative().child(div().absolute().inset_0().flex().flex_col().justify_center().text_size(px(12.5 * k)).text_color(ui.text_primary).child(div().w_full().truncate().child(text.clone()))))
                .child(div().flex_none().text_size(px(11.5 * k)).text_color(ui.text_disabled).child(state.clone()))
                .child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .top_0()
                        .bottom_0()
                        .pl(px(8.))
                        .bg(ui.bg_hover)
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .invisible()
                        .group_hover(id, |s| s.visible())
                        .child(button("show").child("Show").on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            ws.update(cx, |this, cx| {
                                if tab < this.tabs.len() {
                                    this.activate(tab, window, cx);
                                    let view = this.tabs[tab].view.clone();
                                    view.update(cx, |v, cx| v.find_text(&needle, cx));
                                }
                            })
                        }))
                        .child(button("copy").child("Copy URL").on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        })),
                )
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs_panel::PrInfo;
    use std::time::{Instant, SystemTime};

    fn pr(repo: &str, n: u64) -> (usize, Output) {
        (0, Output { kind: Kind::Pr, target: format!("https://github.com/acme/{repo}/pull/{n}"), label: format!("{repo}#{n}"), at: SystemTime::now(), icon: None, detail: None, opened: true })
    }

    #[test]
    fn search_covers_number_title_and_repo() {
        let (_, o) = pr("signup", 1460);
        for q in ["", "1460", "#1460", "SIGNUP", "acme/signup flag", "clean flag"] {
            assert!(matches(q, &o, "Flag cleanup, part 2"), "{q}");
        }
        assert!(!matches("flag billing", &o, "Flag cleanup, part 2"));
    }

    #[test]
    fn groups_by_repo_with_open_prs_first() {
        let prs = [pr("web", 3), pr("api", 9), pr("web", 2), pr("web", 1)];
        let mut panel = PanelState::default();
        let info = |state: &str| PrInfo { state: state.into(), draft: false, title: "T".into(), checks: (0, 0, 0), decision: String::new(), approvers: vec![], changes: vec![], ended: None, fetched: Instant::now() };
        panel.prs.insert(prs[0].1.target.clone(), Some(info("MERGED")));
        panel.prs.insert(prs[2].1.target.clone(), Some(info("OPEN")));
        let text = |v: Vec<Line>| -> Vec<String> {
            v.into_iter().map(|l| match l { Line::Repo { key, n, .. } => format!("{key} {n}"), Line::Pr { text, state, .. } => format!("{text} | {state}") }).collect()
        };
        let all: Vec<&(usize, Output)> = prs.iter().collect();
        assert_eq!(text(lines(&all, &panel, &HashSet::new())), ["acme/web 3", "#2 T | open", "#3 T | merged", "#1 | not checked yet", "acme/api 1", "#9 | not checked yet"]);
        assert_eq!(text(lines(&all, &panel, &HashSet::from(["acme/web".to_string()]))).len(), 3);
    }
}
