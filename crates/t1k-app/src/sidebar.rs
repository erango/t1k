//! Calm sidebar: project groups with one-line tab rows. Rows never change size: resting on a
//! row shows a floating detail card beside it, and holding ⌥ swaps titles for status lines.
//! Sizes and colors follow `docs/design.md` (v2: calm sidebar).

use std::time::Instant;

use gpui::{anchored, deferred, div, prelude::*, px, AnyElement, Context, Div, FontWeight, MouseButton, SharedString};
use t1k_agent::Status;
use t1k_themes::UiColors;

use crate::workspace::Tab;

use crate::workspace::Workspace;

const CARD_W: f32 = 380.;
/// Between rows, and between groups. Prism's rows touch (their fills are rounded) and its
/// taller headings carry the space.
fn row_gap(ui: UiColors) -> f32 {
    if ui.prism { 0. } else { 2. }
}

fn list_gap(ui: UiColors) -> f32 {
    if ui.prism { ui.h(4.) } else { 14. }
}

/// A group heading's height.
fn head_h(ui: UiColors) -> f32 {
    if ui.prism { ui.h(30.) } else { 26. }
}

/// From the sidebar's edges to its rows.
fn inset(ui: UiColors) -> f32 {
    if ui.prism { ui.z(10.) } else { INSET }
}

/// From a row's edge to what's in it.
fn pad(ui: UiColors) -> f32 {
    if ui.prism { ui.z(8.) } else { 10. }
}

/// Where Needs You's text starts, inside its rows: Prism's follows its icon.
fn needs_text_x(ui: UiColors) -> f32 {
    if ui.prism { pad(ui) + ui.z(16.) + ui.z(9.) } else { 27. }
}

/// What "quiet" means, shown on hover of the quiet labels.
const QUIET_HELP: &str = "Quiet tabs have nothing running and nothing new: idle shells and finished sessions you've already seen. Click to show them.";
const INSET: f32 = 8.;
/// Rows start here (design v3-y c): the group line runs at x 8 in the gutter left of them.
const ROW_LEFT: f32 = 14.;
/// Group line x (design v3-y c), where the rows' left edge used to be.
const LINE_X: f32 = 8.;
/// The selected row starts in line with the group name (the header's inset plus its padding),
/// leaving room between it and the group line.
const SELECTED_LEFT: f32 = INSET + 16.;

pub fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    // Before layout, so this frame draws the list (and its sticky header) where the glide is now.
    step_glide(ws);
    let groups = ws.sidebar_groups();
    let pins = ws.sidebar_pins();
    let filtering = ws.config.sidebar.active_only;
    let dragging = ws.dragging_tab.is_some() && cx.has_active_drag();

    // Groups are separated by space alone (v3: no hairlines).
    let mut list = div()
        .id("sidebar-list")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&ws.sidebar_scroll)
        // The sticky header is worked out in render from the scroll offset, and scrolling alone
        // doesn't re-render the workspace: without this it lagged behind the list, drawing the
        // wrong group's header (or one half over the real one) until something else repainted.
        // Scrolling by hand takes over from a glide toward the selected row.
        .on_scroll_wheel(cx.listener(|this, _, _, cx| {
            this.sidebar_glide.set(None);
            cx.notify()
        }))
        // Dragging a tab or group near the top or bottom edge scrolls the list.
        .on_drag_move::<TabDrag>(cx.listener(|this, e: &gpui::DragMoveEvent<TabDrag>, _, cx| {
            this.drag_near_edge(f32::from(e.event.position.y), f32::from(e.bounds.top()), f32::from(e.bounds.bottom()), cx)
        }))
        .on_drag_move::<GroupDrag>(cx.listener(|this, e: &gpui::DragMoveEvent<GroupDrag>, _, cx| {
            this.drag_near_edge(f32::from(e.event.position.y), f32::from(e.bounds.top()), f32::from(e.bounds.bottom()), cx)
        }))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(list_gap(ui)));

    // Sticky header: the group whose header has scrolled off while its tabs still show keeps a
    // copy pinned at the top, pushed up by the next group's header. Bounds are last frame's.
    let sticky = {
        let sh = &ws.sidebar_scroll;
        let (off, top) = (sh.offset().y, sh.bounds().top());
        let h = px(head_h(ui));
        // The pinned block, when there is one, is the list's first child.
        let skip = usize::from(!pins.is_empty());
        groups.iter().enumerate().find_map(|(i, (key, tabs))| {
            let b = sh.bounds_for_item(i + skip)?;
            let (y, bottom) = (b.top() + off, b.bottom() + off);
            (y < top && bottom > top + px(8.)).then(|| (key.clone(), tabs.clone(), (bottom - top - h).min(px(0.))))
        })
    };

    // Pinned tabs (canvas v3-bk): above every group while Active only is on, whatever their
    // state. Headed like a group, without its color line or fold.
    // The groups shown, so rows (and groups) switching off know where they were.
    let side = crate::power::Side::Full;
    let blocks: Vec<String> = pins.first().map(|_| String::new()).into_iter().chain(groups.iter().map(|(k, _)| k.display().to_string())).collect();
    list = list.children(ws.power.gone_blocks(side, None, &blocks, list_gap(ui)));
    if !pins.is_empty() {
        let none = std::path::Path::new("");
        let ids: Vec<&str> = pins.iter().map(|&i| ws.tabs[i].id.as_str()).collect();
        let mut gaps = ws.power.gaps(side, none, &ids);
        let mut block = div().flex().flex_col().child(crate::power::part(ws, side, none, 0.,
            div()
                .h(px(head_h(ui)))
                .mx(px(inset(ui)))
                .pl(px(if ui.prism { pad(ui) } else { 16. }))
                .flex()
                .items_center()
                .gap(px(if ui.prism { ui.z(6.) } else { 9. }))
                .text_size(px(if ui.prism { 11. } else { 12. } * k))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ui.text_secondary)
                // In the group icon's slot, so "Pinned" lines up with the group names.
                .child(div().when(!ui.prism, |d| d.w(px(ws.config.interface.icon_size(false)))).flex_none().flex().justify_center().child(crate::icons::pin(ui.text_tertiary, ui.z(12.))))
                .child("Pinned"),
        ));
        block = block.children(gaps.take(None));
        for &ix in &pins {
            block = block.child(row(ws, none, ix, cx)).children(gaps.take(Some(&ws.tabs[ix].id)));
        }
        list = list.child(block).children(ws.power.gone_blocks(side, Some(none), &blocks, list_gap(ui)));
    }

    for (key, tabs) in groups {
        let tally = Tally::of(ws, &tabs);
        let has_active = tabs.contains(&ws.active);
        let all_quiet = !has_active && tabs.iter().all(|&i| ws.is_quiet(i));
        let folded = ws.collapsed.contains(&key) || (all_quiet && !ws.show_quiet.contains(&key));
        let _ = &tally;
        let mut group = div().relative().flex().flex_col();
        // Design v3-y c: a 2 px line in the group's color down its rows, in its own gutter at
        // x 8 (off the window edge), from just under the header to the last row. A plain guide:
        // it ignores selection, since the selected fill joining the terminal already says it.
        // Prism has no guide lines: the group's name and the gap say it.
        if let Some(c) = ws.group_color(&key).filter(|_| !folded && !ui.prism) {
            let a = if ws.theme.is_dark() { 0.5 } else { 0.55 };
            group = group.child(div().absolute().left(px(LINE_X)).top(px(28.)).bottom_0().w(px(2.)).rounded(px(1.)).bg(c.opacity(a)));
        }
        group = group.child(crate::power::part(ws, side, &key, 0., group_header(ws, &key, &tabs, false, cx)));
        let quiet: Vec<usize> = if folded { Vec::new() } else { tabs.iter().copied().filter(|&i| ws.is_quiet(i)).collect() };
        // Mixed groups fold their quiet tabs into one "+N quiet" row.
        let fold = !folded && !all_quiet && !ws.show_quiet.contains(&key) && quiet.len() >= 2;
        let rows: Vec<&str> = tabs
            .iter()
            .filter(|&&i| if folded { i == ws.active } else { !(fold && quiet.contains(&i)) })
            .map(|&i| ws.tabs[i].id.as_str())
            .collect();
        let mut gaps = ws.power.gaps(side, &key, &rows);
        group = group.children(gaps.take(None));
        // A folded group still shows the tab you're on (say, picked from ⌘P), on its own under
        // the header: the selected tab is never hidden, and the group stays folded.
        if folded && has_active {
            group = group.child(row(ws, &key, ws.active, cx)).children(gaps.take(Some(&ws.tabs[ws.active].id)));
        }
        if !folded {
            for &ix in &tabs {
                if fold && quiet.contains(&ix) {
                    continue;
                }
                group = group.child(row(ws, &key, ix, cx)).children(gaps.take(Some(&ws.tabs[ix].id)));
            }
            if fold {
                let gk = key.clone();
                group = group.child(crate::power::part(ws, side, &key, row_gap(ui),
                    quiet_row(ui, k, title_x(ws), format!("quiet-{}", key.display()))
                        .tooltip(crate::tooltip::text(ui, QUIET_HELP))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_quiet.insert(gk.clone());
                            cx.notify();
                        }))
                        .child(div().flex_none().child(format!("+{} quiet", quiet.len())))
                        .when(!ui.prism, |d| d.child(div().flex_none().text_color(ui.text_disabled).child("·")))
                        .child(
                            div().flex_1().min_w_0().truncate().text_color(ui.text_disabled).child(
                                quiet.iter().map(|&i| ws.tabs[i].title()).collect::<Vec<_>>().join(", "),
                            ),
                        ),
                ));
            }
            // Recent: Claude sessions from closed tabs, folded into one quiet row.
            let recent = if filtering { Vec::new() } else { ws.recent_for(&key) };
            if !recent.is_empty() {
                let open = ws.recent_open.contains(&key);
                let rk = key.clone();
                group = group.child(crate::power::recent(ws, side, &key, ui.h(26.) + row_gap(ui), row_gap(ui),
                    quiet_row(ui, k, title_x(ws), format!("recent-{}", key.display()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.recent_open.remove(&rk) {
                                this.recent_open.insert(rk.clone());
                            }
                            cx.notify();
                        }))
                        .child(format!("Recently closed {}", recent.len()))
                        // The drawn caret (as on group headers): text glyphs sit off the line.
                        .child(crate::icons::caret_in(ui, ui.text_disabled, open)),
                ));
                if open {
                    for r in recent {
                        let sid = r.session_id.clone();
                        group = group.child(crate::power::part(ws, side, &key, row_gap(ui),
                            quiet_row(ui, k, title_x(ws), format!("recent-{sid}"))
                                .h(px(ui.h(28.)))
                                .hover(move |d| d.bg(ui.sidebar_hover).text_color(ui.text_primary))
                                .on_click(cx.listener(move |this, _, window, cx| this.reopen_recent(&sid, window, cx)))
                                .child(div().flex_1().min_w_0().truncate().child(r.title.clone()))
                                .child(div().flex_none().text_size(px(11. * k)).child(format!("↺ {}", ago(r.ended_at)))),
                        ));
                    }
                }
            }
        }
        list = list.child(group).children(ws.power.gone_blocks(side, Some(&key), &blocks, list_gap(ui)));
    }
    // Active only: one quiet line for what it hides, with a way back.
    if filtering {
        let shown: usize = ws.sidebar_groups().iter().map(|(_, t)| t.len()).sum::<usize>() + ws.sidebar_pins().len();
        let hidden = ws.tabs.len().saturating_sub(shown);
        if hidden > 0 {
            list = list.child(
                div()
                    .h(px(ui.h(30.)))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(ui.z(18.)))
                    .text_size(px(12. * k))
                    .text_color(ui.text_disabled)
                    .child(format!("{hidden} quiet {} hidden", if hidden == 1 { "tab" } else { "tabs" }))
                    .child("·")
                    .child(
                        div()
                            .id("show-all-tabs")
                            .text_color(ui.text_tertiary)
                            .underline()
                            .hover(move |d| d.text_color(ui.text_secondary))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_active_only(cx)))
                            .child("Show all"),
                    ),
            );
        }
    }

    let field = |id: &'static str| {
        div()
            .id(id)
            .h(px(ui.z(30.)))
            .rounded(ui.cap(7., ui.z(30.)))
            .map(|d| if ui.prism { d.bg(ui.sidebar_hover) } else { d.bg(ui.bg_raised).border_1().border_color(ui.border) })
            .flex()
            .items_center()
            .hover(move |d| d.bg(if ui.prism { ui.sidebar_selected } else { ui.sidebar_hover }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };

    let width = match ws.sidebar_shown() {
        crate::rail::Shown::Full(w) => w,
        _ => ws.config.sidebar.width.clamp(crate::rail::MIN_W, crate::rail::MAX_W),
    };
    div()
        .id("sidebar")
        // In a background window the chrome dims; pointing at the sidebar lifts it, so you can
        // read the tabs to pick one before clicking.
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.sidebar_hovered(*hovered, cx)))
        .group("sidebar")
        .flex()
        .flex_col()
        .map(|d| if ui.prism { crate::prism::float(d, ws, width, false) } else { d.relative().w(px(width)).flex_none().h_full() })
        .when(!ws.translucent(), |d| d.bg(ui.bg_sidebar))
        // The edge hairline is drawn first and under everything, so the selected row (and its
        // curves) can paint over it where it joins the terminal; a border can't be covered.
        .when(!ws.translucent() && !ui.prism, |d| d.child(div().absolute().top_0().bottom_0().right_0().w(px(1.)).bg(ui.sidebar_edge)))
        // See-through, layers would add up: the sidebar paints around the selected row instead.
        .when(ws.translucent() && !ui.prism, |d| d.child(backdrop(ws)))
        // Title-bar strip: traffic lights, then back / forward; drags the window. 44 tall like
        // the title bar, so lights, icons and the title share one center (22).
        .child(
            div()
                // Prism: its middle is the window buttons'.
                .h(px(if ui.prism { crate::prism::HEAD_H } else { 44. }))
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .children(crate::restore::progress_bar(ws))
                // Clear of the traffic lights: on a narrow sidebar the usage label shrinks first.
                .pl(px(74.))
                // Prism: the fold button's icon ends where the rows' own right end does.
                .pr(px(if ui.prism { inset(ui) + pad(ui) } else { 10. }))
                .gap(px(2.))
                .on_mouse_down(MouseButton::Left, crate::prism::drag_window)
                .children(crate::update_ui::pill(ws, cx))
                // v3-f B: window-level actions as plain icons beside ‹ ›.
                // Prism keeps its title row to the window buttons and the fold button: these show
                // while the pointer is on the sidebar, or when they have something to say.
                .when(ui.prism, |d| {
                    let at_rest = |d: Div, on: bool| if on { d } else { d.invisible().group_hover("sidebar", |s| s.visible()) };
                    d.children(crate::secure_input::indicator(ws, "secure-sidebar", cx))
                        .children(crate::usage::meter(ws, "usage-meter", cx).map(|m| at_rest(div().min_w_0().flex_shrink().child(m), crate::usage::high(ws))))
                        .child(at_rest(div().flex_none().child(view_button(ws, cx)), crate::access_ui::needs_fixing()))
                })
                .when(!ui.prism, |d| d.child(view_button(ws, cx)))
                // Prism has these three in its toolbar.
                .when(!ui.prism, |d| d.child(
                    ghost("new-tab", ui)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let cwd = this.tabs.get(this.active).and_then(|t| t.cwd.clone());
                            let anchor = (!this.tabs.is_empty()).then_some(this.active);
                            this.open_tab(cwd, None, window, cx);
                            this.place_new_tab(this.active, anchor);
                        }))
                        .tooltip(crate::tooltip::text(ui, "New tab  ⌘T"))
                        .child(crate::icons::plus_at(ui.text_secondary, 16.)),
                ))
                .when(!ui.prism, |d| d.child(div().w(px(1.)).h(px(16.)).mx(px(3.)).bg(ui.border)))
                .when(!ui.prism, |d| d.children(crate::secure_input::indicator(ws, "secure-sidebar", cx)).children(crate::usage::meter(ws, "usage-meter", cx)))
                .map(|d| {
                    if ui.prism && !ws.peek {
                        let tip = format!("Hide sidebar  {}", crate::keymap::display_for(&crate::actions::ToggleSidebar, &ws.config.keys));
                        d.child(
                            ghost("hide-sidebar", ui)
                                .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleSidebar), cx))
                                .tooltip(crate::tooltip::text(ui, tip))
                                .child(crate::icons::window_split(ui.text_secondary, 5.8)),
                        )
                    } else if ui.prism {
                        d
                    } else {
                        d.child(nav_button(ws, true, cx)).child(nav_button(ws, false, cx))
                    }
                })
                .children(crate::restore::progress_label(ws)),
        )
        // Find owns its row.
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(6.))
                .px(px(ui.z(10.)))
                // Canvas v3-x A: the field's top border sits on the title bar's hairline (y 43),
                // so the two read as one line.
                .mt(px(if ui.prism { 0. } else { -1. }))
                .pb(px(ui.z(10.)))
                .child(
                    field("find")
                        .flex_1()
                        .px(px(if ui.prism { ui.z(11.) } else { 10. }))
                        .gap(px(ui.z(8.)))
                        .text_size(px(if ui.prism { 13. } else { 12.5 } * k))
                        .text_color(if ui.prism { ui.text_secondary } else { ui.text_tertiary })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_overlay(crate::overlay::Overlay::Switcher { query: String::new(), selected: 0 }, window, cx)
                        }))
                        .map(|d| if ui.prism { d.child(crate::round_icons::draw("search", ui.text_secondary, ui.z(14.))) } else { d.child(crate::icons::search(ui.text_tertiary)) })
                        .child(div().flex_1().child(if ui.prism { "Find" } else { "Find tab" }))
                        // Only while it's on: view options and its shortcut turn it on.
                        .when(ui.prism && filtering, |d| d.child(active_only(ws, cx)))
                        .child(div().text_size(px(if ui.prism { 12. * k } else { 11. })).font_family(crate::prism::num_font(ui)).text_color(if ui.prism { ui.text_secondary } else { ui.text_disabled }).child("⌘P")),
                )
                .when(!ui.prism, |d| d.child(active_only(ws, cx))),
        )
        .when(ui.prism, |d| d.child(overview_row(ws, cx)))
        .children(attention(ws, cx))
        // Peeking from the rail, the edge isn't draggable (the rail's is).
        .when(!ws.peek, |d| d.child(crate::rail::edge(ws, cx)))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                // Rows scroll out above the glass's round corners.
                .when(ui.prism, |d| d.mb(px(6.)))
                .child(list)
                // The selected row's outline, under the sticky header (and the toasts after it).
                .children(crate::outline::render(ws, ws.sidebar_shown(), ws.window_inactive, crate::outline::Part::Sidebar))
                .children(crate::power::overlay(ws, side))
                .children(sticky.map(|(key, tabs, dy)| {
                div()
                    .absolute()
                    .top(dy)
                    .left_0()
                    .right_0()
                    .pb(px(4.))
                    .bg(ui.bg_sidebar)
                    .map(|d| if ui.prism { d.border_b_1().border_color(ui.border) } else { d.border_r_1().border_color(ui.sidebar_edge).shadow_sm() })
                    .child(group_header(ws, &key, &tabs, true, cx))
            })),
        )
        .children(crate::broadcast::pick_bar(ws, cx))
        .when(!dragging, |d| {
            d.children(crate::close::toast(ws, cx)).children(crate::import_ui::notice(ws, cx)).children(crate::import_ui::offer(ws, cx)).children(crate::match_ui::offer(ws, cx)).children({
                // Missing notifications come first (canvas v3-bc); the quick-terminal hint waits.
                let card = crate::access_ui::card(ws, cx);
                card.or_else(|| crate::design_note::card(ws, cx)).or_else(|| crate::quick::offer(ws, cx))
            })
        })
        // While a tab is dragged: a place at the bottom to drop it out of its group, back into
        // its folder's project group (made if there isn't one).
        .when(dragging, |d| {
            d.child(
                div()
                    .id("pop-out")
                    .absolute()
                    .left(px(10.))
                    .right(px(10.))
                    .bottom(px(10.))
                    .h(px(44.))
                    .rounded(ui.r(8.))
                    .bg(ui.bg_sidebar)
                    .border_1()
                    .border_dashed()
                    .border_color(ui.text_disabled)
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(ui.text_secondary)
                    .drag_over::<TabDrag>(move |s, _, _, _| s.bg(ui.accent.opacity(0.18)).border_color(ui.accent))
                    .on_drop(cx.listener(|this, d: &TabDrag, _, cx| this.pop_out_undoable(&d.0, cx)))
                    .child("Drop here to move it to its own project"),
            )
        })
        .into_any_element()
}

/// A group's header row. `sticky` draws the copy pinned to the top of the list.
fn group_header(ws: &Workspace, key: &std::path::Path, tabs: &[usize], sticky: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    let key = key.to_path_buf();
    let tally = Tally::of(ws, tabs);
    let has_active = tabs.contains(&ws.active);
    // v3: a group with nothing going on (all quiet, none selected) is one line until opened.
    let all_quiet = !has_active && tabs.iter().all(|&i| ws.is_quiet(i));
    let auto_folded = all_quiet && !ws.show_quiet.contains(&key);
    let folded = ws.collapsed.contains(&key) || auto_folded;
    let label = ws.group_label(&key);
    let renamed = ws.group_names.contains_key(&key) && !crate::groups::is_custom(&key);
    let folder = crate::groups::label(&key);
    let click_key = key.clone();
    let (drag_key, drop_key) = (key.clone(), key.clone());
    let ghost_label = label.clone();
    let drop_hint = header_drop_hint(ws, &key, tabs, folded, cx);
    div()
        .id(SharedString::from(format!("group-{}{}", if sticky { "s-" } else { "" }, key.display())))
        // Drag a header onto another group's header to move all its tabs there; onto the gap
        // above a header to reorder groups (a line shows where it will land). Tabs dropped on a
        // header join that group.
        .on_drag(GroupDrag(drag_key), move |_, _, _, cx| cx.new(|_| GroupGhost { label: ghost_label.clone().into(), ui }))
        .drag_over::<GroupDrag>(move |s, _, _, _| s.bg(ui.accent.opacity(0.18)).rounded(ui.r(6.)))
        // A dragged tab over the header: the header fills ("into this group") with a word on
        // what happens (canvas v3-bb); a folded group opens after a moment.
        .on_drag_move::<TabDrag>(cx.listener({
            let key = key.clone();
            move |this, e: &gpui::DragMoveEvent<TabDrag>, _, cx| this.drag_over_header(&key, e.bounds.contains(&e.event.position), folded, cx)
        }))
        .when(drop_hint.is_some(), |d| d.bg(ui.accent.opacity(0.14)))
        .on_drop(cx.listener({
            let to = drop_key.clone();
            move |this, d: &GroupDrag, _, cx| {
                if d.0 != to {
                    let ids: Vec<String> = this.tabs.iter().filter(|t| t.group == d.0).map(|t| t.id.clone()).collect();
                    this.move_tabs_undoable(&ids, &to, cx);
                }
            }
        }))
        .on_drop(cx.listener({
            let to = drop_key.clone();
            move |this, d: &TabDrag, _, cx| this.drop_tab_on_header(&d.0, &to, cx)
        }))
        .when(!sticky, |d| {
            let to = drop_key.clone();
            d.child(
                div()
                    .id(SharedString::from(format!("reorder-{}", key.display())))
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(-10.))
                    .h(px(9.))
                    .flex()
                    .items_center()
                    .drag_over::<GroupDrag>(move |s, _, _, _| s.border_b_2().border_color(ui.accent))
                    .on_drop(cx.listener(move |this, d: &GroupDrag, _, cx| this.reorder_group(&d.0, &to, cx))),
            )
        })
        // An image dropped on the header becomes the group's icon (canvas v3-ag).
        .map(|d| crate::icon_crop::header_drop(d, ws, &key, cx))
        .group(SharedString::from(format!("gh-{}", key.display())))
        .relative()
        .h(px(head_h(ui)))
        .flex_none()
        .mx(px(inset(ui)))
        // Label at x 24, lined up with the row icons.
        .pl(px(if ui.prism { pad(ui) } else { 16. }))
        .pr(px(pad(ui)))
        .rounded(ui.r(6.))
        .flex()
        .items_center()
        .gap(px(if ui.prism { ui.z(6.) } else { 9. }))
        .hover(move |d| d.bg(ui.sidebar_hover))
        .when(auto_folded, |d| d.tooltip(crate::tooltip::text(ui, QUIET_HELP)))
        .on_hover(cx.listener({
            let key = key.clone();
            move |this, over: &bool, _, cx| this.group_hovered(&key, *over, cx)
        }))
        .on_mouse_down(MouseButton::Right, cx.listener({
            let key = key.clone();
            move |this, ev: &gpui::MouseDownEvent, window, cx| {
                this.open_overlay(crate::overlay::Overlay::GroupMenu { key: key.clone(), at: ev.position }, window, cx);
            }
        }))
        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
            if ev.click_count() == 2 {
                let text = this.group_label(&click_key);
                this.open_overlay(crate::overlay::Overlay::RenameGroup { key: click_key.clone(), text }, window, cx);
                return;
            }
            // A quiet group opens by showing its quiet tabs; otherwise click collapses.
            if all_quiet && !this.collapsed.contains(&click_key) {
                if !this.show_quiet.remove(&click_key) {
                    this.show_quiet.insert(click_key.clone());
                }
                cx.notify();
            } else {
                this.toggle_group(click_key.clone(), cx);
            }
        }))
        .child(icon_slot(ws, &key, sticky, cx))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(if ui.prism { 11. } else { 12. } * k))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if folded || ui.prism { ui.text_secondary } else { ui.text_primary })
                .child(label),
        )
        // Optional tab count, a step quieter than the name.
        .when(ws.config.interface.group_counts, |d| {
            d.child(
                div()
                    .flex_none()
                    .ml(px(-5.))
                    .text_size(px(if ui.prism { 11. } else { 12. } * k))
                    .text_color(if folded { ui.text_tertiary } else { ui.text_secondary })
                    .child(format!("({})", tabs.len())),
            )
        })
        .when(renamed, |d| {
            // Renamed groups keep the real folder name visible.
            d.child(div().flex_none().text_size(px(10. * k)).font_family(crate::prism::num_font(ui)).text_color(ui.text_disabled).child(folder.clone()))
        })
        // A dim disclosure caret after the name (as in Claude desktop): ▾ open, ▸ folded.
        // Prism puts it at the right end.
        .when(!ui.prism, |d| d.child(crate::icons::caret(ui.text_tertiary, !folded)))
        .child(div().flex_1())
        .map(|d| {
            if let Some(hint) = drop_hint {
                d.child(div().flex_none().text_size(px(10.5 * k)).text_color(ui.text_tertiary).child(hint))
            } else if folded {
                // One line: loud part first in amber, then "N quiet ›".
                let (mut loud, mut quiet) = tally.summary();
                if ui.prism {
                    (loud, quiet) = (plain(ui, loud), plain(ui, quiet));
                }
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(4.))
                        .text_size(px(11.5 * k))
                        .when(!loud.is_empty(), |d| d.child(div().text_color(ui.status_needs).child(loud.clone())))
                        .when(!quiet.is_empty(), |d| d.child(div().text_color(ui.text_tertiary).child(quiet.clone()))),
                )
            } else if ui.prism {
                // The rows below carry their own marks, and Needs you lists the loud ones.
                d
            } else {
                let mut agg = div().flex_none().flex().items_center().gap(px(9.));
                for (glyph, n) in tally.loud_glyphs(ui) {
                    agg = agg.child(
                        div().flex().items_center().gap(px(4.)).child(glyph).child(
                            div().text_size(px(11. * k)).font_family(crate::prism::num_font(ui)).text_color(ui.text_quiet).child(n.to_string()),
                        ),
                    );
                }
                d.child(agg)
            }
        })
        .when(ui.prism, |d| d.child(crate::icons::caret_in(ui, ui.text_tertiary, !folded)))
        // v3-f D: on hover, + (new tab in this project) and ⋯ (group menu).
        .child({
            let gid = SharedString::from(format!("gh-{}", key.display()));
            let k1 = key.clone();
            let k2 = key.clone();
            let small = |id: String| {
                div()
                    .id(SharedString::from(id))
                    .size(px(20.))
                    .rounded(ui.r(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(move |d| d.bg(ui.bg_control))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            };
            // Floats over the right end (covering the counts) so it takes no space.
            div()
                .absolute()
                .right(px(4.))
                .top(px((head_h(ui) - 20.) / 2.))
                .pl(px(6.))
                .flex()
                .gap(px(2.))
                .rounded(ui.r(6.))
                .bg(ui.sidebar_hover)
                .invisible()
                .group_hover(gid, |s| s.visible())
                .child(
                    small(format!("gplus-{}", key.display()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            let cwd = k1.is_dir().then(|| k1.clone());
                            let anchor = (!this.tabs.is_empty()).then_some(this.active);
                            this.open_tab(cwd, None, window, cx);
                            this.place_new_tab(this.active, anchor);
                        }))
                        .tooltip(crate::tooltip::text(ui, "New tab in this project"))
                        .child(crate::icons::plus(ui.text_secondary)),
                )
                .child(
                    small(format!("gmore-{}", key.display()))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_overlay(crate::overlay::Overlay::GroupMenu { key: k2.clone(), at: ev.position() }, window, cx);
                        }))
                        .text_size(px(13.))
                        .text_color(ui.text_tertiary)
                        .map(|d| if ui.prism { d.child(crate::round_icons::draw("more", ui.text_secondary, 14.)) } else { d.child("⋯") }),
                )
        })
        .into_any_element()
}

/// What dropping the dragged tab on group `key`'s header does, while it's over it: None when
/// nothing would happen (its own group, sorting itself), and no fill then.
fn header_drop_hint(ws: &Workspace, key: &std::path::Path, tabs: &[usize], folded: bool, cx: &gpui::App) -> Option<&'static str> {
    ws.header_drop.as_ref().filter(|(k, _)| k == key && cx.has_active_drag())?;
    let id = ws.dragging_tab.as_deref()?;
    let own = tabs.iter().any(|&i| ws.tabs[i].id == id);
    if folded {
        return Some("opens in 0.7s");
    }
    match ws.group_sort.get(key).copied().unwrap_or_default() {
        crate::session::GroupSort::Manual => (tabs.last().is_none_or(|&i| ws.tabs[i].id != id)).then_some("to the end"),
        _ if own => None,
        crate::session::GroupSort::Updated => Some("sorted by last update"),
        crate::session::GroupSort::Attention => Some("sorted by urgency"),
        crate::session::GroupSort::Activity => Some("sorted by recent use"),
    }
}

/// Where a dragged tab will land: a ring and a 2 px line in the gap above (or below) a row.
/// `shift` lines it up with the other rows when this one is the selected, further-in row.
fn insert_line(ui: UiColors, after: bool, shift: f32) -> Div {
    let y = px(-(row_gap(ui) / 2.) - 4.);
    div()
        .absolute()
        .left(px(shift + 4.))
        .right_0()
        .h(px(8.))
        .map(|d| if after { d.bottom(y) } else { d.top(y) })
        .flex()
        .items_center()
        .child(div().size(px(8.)).flex_none().rounded(ui.r(4.)).border_2().border_color(ui.accent).bg(ui.bg_sidebar))
        .child(div().flex_1().h(px(2.)).rounded(px(1.)).bg(ui.accent))
}

/// Where a row starts, from the sidebar's edge. Phosphor leaves a gutter for the group line and
/// sets the selected row further in; Prism has neither.
fn row_left(ui: UiColors, selected: bool) -> f32 {
    match (ui.prism, selected) {
        (true, _) => inset(ui),
        (_, true) => SELECTED_LEFT,
        _ => ROW_LEFT,
    }
}

/// A boxless 24 px icon button for the title strip.
fn ghost(id: &'static str, ui: UiColors) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(24.))
        .rounded(ui.r(6.))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |d| d.bg(ui.sidebar_hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Active only (canvas v3-bh): pressed, it takes the field's raised fill and border. In Prism it's
/// a mark inside Find, there only while it's on.
fn active_only(ws: &Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let (ui, filtering) = (ws.ui, ws.config.sidebar.active_only);
    let keys = crate::keymap::display_for(&crate::actions::ToggleActiveOnly, &ws.config.keys);
    let tip = if filtering { format!("Show all tabs  {keys}") } else { format!("Show active tabs only  {keys}") };
    let side = if ui.prism { 24. } else { 30. };
    div()
        .id("active-only")
        .size(px(side))
        .flex_none()
        .rounded(ui.cap(7., side))
        .flex()
        .items_center()
        .justify_center()
        .when(filtering && !ui.prism, |d| d.bg(ui.bg_raised).border_1().border_color(ui.border))
        .when(!filtering || ui.prism, |d| d.hover(move |d| d.bg(ui.sidebar_hover)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _, cx| {
            // Not a click on the field around it.
            cx.stop_propagation();
            this.toggle_active_only(cx)
        }))
        .tooltip(crate::tooltip::text(ui, tip))
        .child(crate::icons::fewer_rows_at(if filtering && ui.prism { ui.accent } else if filtering { ui.text_primary } else { ui.text_tertiary }, 16.))
}

/// Opens the sidebar's view options.
fn view_button(ws: &Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
                    ghost("sidebar-view", ui)
                        .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                            let p = ev.position();
                            let at = gpui::point(p.x - px(30.), p.y + px(18.));
                            this.open_overlay(crate::overlay::Overlay::SidebarView { at }, window, cx);
                        }))
                        .tooltip(crate::tooltip::text(ui, "View options"))
                        .relative()
                        .child(crate::icons::sliders_at(ui.text_secondary, 16.))
                        // Notifications need fixing: a dot until they work (canvas v3-bc).
                        .when(crate::access_ui::needs_fixing(), |d| d.child(div().absolute().top(px(3.)).right(px(3.)).child(crate::access_ui::dot(ui))))
}

/// A low row inside a group (quiet fold, Recent).
/// Where a row's title starts, from the row's left edge: its padding, the icon (or status
/// glyph) and the gap after it. Low rows ("+3 quiet", Recently closed) start their text here,
/// so they line up with the titles above whatever the density or second line.
fn title_x(ws: &Workspace) -> f32 {
    let two = ws.config.sidebar.second_line != "none";
    let (icon, gap) = if ws.config.sidebar.app_icons {
        (ws.config.interface.icon_size(two), if two && !ws.prism() { 11. } else if two { ws.ui.z(10.) } else { 9. })
    } else {
        (12., 9.)
    };
    pad(ws.ui) + icon + gap
}

fn quiet_row(ui: UiColors, k: f32, indent: f32, id: String) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .h(px(ui.h(26.)))
        .flex_none()
        .mt(px(row_gap(ui)))
        .ml(px(row_left(ui, false)))
        .mr(px(inset(ui)))
        .pl(px(indent))
        .pr(px(12.))
        .rounded(ui.r(6.))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12. * k))
        .text_color(ui.text_tertiary)
        .hover(move |d| d.bg(ui.sidebar_hover).text_color(ui.text_secondary))
}

/// Group marker: filled with the group's color, else an outline ring.
/// The group's icon (an emoji you chose), or an empty slot the width of a tab's app icon so
/// group names line up with tab titles. Hovering the header shows a dashed placeholder;
/// clicking it opens the icon picker (design v3-n2).
fn icon_slot(ws: &Workspace, key: &std::path::Path, sticky: bool, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let size = ws.config.interface.icon_size(false);
    let k = key.to_path_buf();
    let icon = ws.group_icons.get(key).cloned();
    // No icon: no room at rest, so names line up with icons on the left; hovering the
    // header slides a dashed placeholder in (design follow-up to v3-n2).
    let t = if icon.is_some() { 1. } else { ws.group_hover_progress(key) };
    let base = div()
        .id(SharedString::from(format!("gicon-{}{}", if sticky { "s-" } else { "" }, key.display())))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(crate::tooltip::text(ui, if icon.is_some() { "Change icon" } else { "Choose an icon" }))
        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            this.open_icon_picker(crate::group_icons::IconFor::Group(k.clone()), ev.position(), window, cx);
        }));
    match icon {
        // Prism: small, at the rows' left edge, as part of the heading.
        Some(i) if ui.prism => base.size(px(ui.z(14.))).child(crate::custom_icon::mark(&i, ui, ui.z(14.), ui.z(12.))),
        Some(i) => base.size(px(size)).child(crate::custom_icon::mark(&i, ui, size.min(18.), size.min(18.) - 3.)),
        None => base
            .h(px(16.))
            .w(px(16. * t))
            // Cancel the header's gap while the slot is closed.
            .mr(px(if ui.prism { -ui.z(6.) } else { -9. } * (1. - t)))
            .overflow_hidden()
            .opacity(t)
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .rounded(ui.r(4.))
                    .border_1()
                    .border_dashed()
                    .border_color(ui.text_disabled)
                    .flex()
                    .items_center()
                    .justify_center()
                    // A drawn plus: the text glyph sat low in the box.
                    .child(crate::icons::plus(ui.text_tertiary)),
            ),
    }
}

fn row(ws: &Workspace, block: &std::path::Path, ix: usize, cx: &mut Context<Workspace>) -> AnyElement {
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    let tab = &ws.tabs[ix];
    // On Prism's overview page no tab is showing.
    let selected = ix == ws.active && !ws.overview_page();
    let plain_left = row_left(ui, false);
    let row_left = row_left(ui, selected);
    let running = tab.program.is_some();

    let glyph = glyph(tab, ui, ws.started, running, k);
    let waiting = match tab.status() {
        Some(Status::NeedsInput { .. }) | Some(Status::Error { .. }) => tab.shown_agent().map(|a| elapsed(a.since)),
        _ => None,
    };
    // A helper pane is the one asking (canvas v3-av): a neutral mark of which pane, and its
    // program's icon, before the wait. The badge stays on the tab's own icon.
    let asker = tab.asker().map(|h| {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(crate::split::pane_mark(&tab.panes.layout, h.id, ui.text_secondary))
            .child(crate::app_icon::program_badge(h.program.as_deref(), ui, 12.))
    });
    let asker_icon = tab.asker().map(|h| h.program.clone());
    // Ticking tabs for a broadcast: the checkbox takes the place of the wait and the spinner.
    let picking = ws.broadcast_picking.is_some();
    let waiting = waiting.filter(|_| !picking);
    let working = match tab.status() {
        Some(Status::Working) if !picking => tab.agent.as_ref().map(|a| elapsed(a.since)),
        _ => None,
    };
    // Prism: while the row is pointed at, the × stands where its time is.
    let under_close = ui.prism && ws.hover_row.as_deref() == Some(tab.id.as_str());
    // Watching: when it wakes ("in 4m"), else how long it has watched, then the dotted ring,
    // in the slot where working shows its spinner.
    let watching = tab.watching().filter(|_| !picking).map(|w| {
        let time = w.countdown().unwrap_or_else(|| elapsed(w.since));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .when(under_close, |d| d.invisible())
            .child(div().text_size(px(10.5 * k)).font_family(crate::prism::num_font(ui)).text_color(ui.text_tertiary).child(time))
            .child(div().size(px(13.)).flex_none().child(watch_ring(ui.text_tertiary, ws.started, 5.25)))
    });
    let unseen = tab.unread || tab.reminder_due;
    let pinned_in = (ws.config.sidebar.active_only && tab.pinned_at.is_some()).then(|| ws.group_label(&tab.group));
    // A pending reminder shows a quiet clock after the title.
    let pending = (tab.reminder_at.is_some() && !tab.reminder_due).then(|| {
        crate::icons::mark(ui, "◷", ui.text_tertiary, 11. * k)
    });

    // ⌥ shows what the row isn't already showing, in place, so nothing moves: on one-line rows
    // the title swaps for the status line; on two-line rows the title stays and the second line
    // swaps (status for the facts, or branch/folder for the status).
    let two_lines = ws.config.sidebar.second_line != "none";
    let alt = ws.alt_held && !two_lines;
    let alt_second = ws.alt_held && two_lines;
    let title = div()
        // Prism has the session's color as a dot right after it.
        .when(!ui.prism, |d| d.flex_1())
        .min_w_0()
        .truncate()
        .text_size(px(if alt { 12. } else if ws.config.sidebar.second_line != "none" && !ui.prism { 13.5 } else { 13. } * k))
        .when(!alt && (selected || unseen), |d| d.font_weight(FontWeight::SEMIBOLD))
        .text_color(title_color(tab, selected, alt, ui))
        .child(if alt { tab.subtitle() } else { tab.title_as(&ws.config.sidebar.title) });
    let carded = ws.config.sidebar.hover_card
        && ws.card.as_deref() == Some(tab.id.as_str())
        && !alt
        && matches!(ws.overlay, crate::overlay::Overlay::None);
    // Optional always-on second line: every row gets it, so heights stay equal and nothing moves.
    let icons = ws.config.sidebar.app_icons;
    let second = if alt_second {
        Some(if ws.config.sidebar.second_line == "status" { facts(ws, tab) } else { tab.subtitle() })
    } else {
        tab.second_line(&ws.config.sidebar.second_line)
    };
    let height = if two_lines { ws.config.interface.two_line_height() } else { ws.config.interface.row_height() } * k.max(1.);
    let icon_size = ws.config.interface.icon_size(two_lines);
    // What's at the row's right end: who asks and for how long, or a spinner and how long.
    let time = |w: String| div().flex_none().when(under_close, |d| d.invisible()).text_size(px(11. * k)).font_family(crate::prism::num_font(ui)).text_color(ui.text_tertiary).child(w);
    let mut side = Some(vec![
        asker.map(|a| a.into_any_element()),
        waiting.map(|w| time(w).into_any_element()),
        // Design v3-q d: working tabs show a 12 px spinner and how long they've been at it, in
        // the slot where needs-you shows its wait.
        working.map(|w| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(if ui.prism { 8. } else { 5. }))
                .child(div().size(px(12.)).flex_none().child(spinner_sized(ui.status_working, ws.started, 4.75)))
                .child(time(w))
                .into_any_element()
        }),
        watching.map(|w| w.into_any_element()),
    ])
    .map(|v: Vec<Option<AnyElement>>| v.into_iter().flatten().collect::<Vec<_>>());
    let hover_id = tab.id.clone();
    let row_group = SharedString::from(format!("row-{}", tab.id));
    let confirming = ws.confirm_close.as_deref() == Some(tab.id.as_str());

    let (drag_id, drag_label, onto) = (tab.id.clone(), tab.title(), tab.id.clone());
    let drop_line = ws.tab_drop.as_ref().filter(|(o, _)| *o == tab.id && ws.dragging_tab.is_some() && cx.has_active_drag()).map(|(_, after)| *after);
    // The session's /color, shown the way Settings says (canvas v3-ad).
    let scolor = tab.agent.as_ref().and_then(|a| a.color.as_deref()).and_then(|n| crate::session_color::color(n, ws.theme));
    let smode = ws.config.sidebar.session_color.as_str();
    let (file_id, file_drop_id) = (tab.id.clone(), tab.id.clone());
    let file_hover = ws.drop_hover.as_ref().filter(|h| h.target == crate::drop::DropTarget::Row(tab.id.clone())).map(|h| h.paths.clone());
    let ws_handle = cx.entity().downgrade();
    let mut el = div()
        .id(SharedString::from(tab.id.clone()))
        // Drag a tab onto another group (its header or any of its tabs) to move it there.
        .on_drag(TabDrag(drag_id), move |d: &TabDrag, _, _, cx| {
            // Remember what's being dragged, so the sidebar can offer the pop-out place.
            let id = d.0.clone();
            let _ = ws_handle.update(cx, |ws, cx| {
                ws.dragging_tab = Some(id);
                ws.tab_drop = None;
                ws.header_drop = None;
                cx.notify();
            });
            cx.new(|_| GroupGhost { label: drag_label.clone().into(), ui })
        })
        // A line between rows shows where the tab will land (canvas v3-bb): above this row from
        // its upper half, below it from its lower half. No fill, so nothing reads as "into".
        .on_drag_move::<TabDrag>(cx.listener({
            let onto = onto.clone();
            move |this, e: &gpui::DragMoveEvent<TabDrag>, _, cx| {
                // The gap between rows counts as both rows, so the line doesn't blink there.
                let (b, p) = (e.bounds, e.event.position);
                let inside = p.x >= b.left() && p.x <= b.right() && p.y >= b.top() - px(row_gap(ui)) && p.y <= b.bottom() + px(row_gap(ui));
                let after = p.y > b.center().y;
                this.drag_over_row(&onto, inside, after, cx);
            }
        }))
        .on_drop(cx.listener(move |this, d: &TabDrag, _, cx| this.drop_tab_on_row(&d.0, &onto, cx)))
        .when_some(drop_line, |d, after| d.child(insert_line(ui, after, plain_left - row_left)))
        // Files dropped on a row go to that tab (canvas v3-aa): accent fill and ring, "Insert path".
        .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(ui.accent.opacity(0.12)).border_1().border_color(ui.accent.opacity(0.55)).rounded(ui.r(6.)))
        .on_drag_move::<gpui::ExternalPaths>(cx.listener(move |this, e: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
            let inside = e.bounds.contains(&e.event.position);
            let paths = e.drag(cx).clone();
            this.drop_hover(crate::drop::DropTarget::Row(file_id.clone()), inside, &paths, cx);
        }))
        .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, window, cx| this.drop_on_row(&file_drop_id, paths, window, cx)))
        .when_some(file_hover, |d, paths| d.child(crate::drop::row_label(ui, &paths)))
        .group(row_group.clone())
        .relative()
        .flex_none()
        .h(px(height))
        .mt(px(row_gap(ui)))
        .ml(px(row_left))
        .pl(px(pad(ui)))
        .pr(px(if ui.prism { pad(ui) } else { 12. }))
        .flex()
        .items_center()
        .gap(px(if two_lines && !ui.prism { 11. } else if two_lines { ui.z(10.) } else { 9. }))
        // v3: the program icon carries status in its corner (and spans both lines when there's
        // a second one); without icons, the glyph slot sits on the title line.
        // Not back yet after a quit: the icon waits at 55% (canvas v3-ab).
        .when(icons, |d| {
            d.child(
                status_icon(tab, ui, ws.ui.bg_sidebar, selected, icon_size)
                    .when(ws.is_resuming(&tab.id), |d| d.opacity(0.55))
                    .when_some(scolor.filter(|_| smode == "corner"), |d, c| {
                        // Clipped to the icon's rounded corner.
                        d.child(div().absolute().top_0().left_0().size(px(icon_size)).rounded(px((icon_size * 0.24).round())).overflow_hidden().child(crate::session_color::corner(c, icon_size)))
                    }),
            )
        })
        // B: the row tinted; C: the group line beside it in the session's color.
        .when_some(scolor.filter(|_| smode == "tint"), |d, c| d.bg(c.opacity(0.10)))
        .when_some(scolor.filter(|_| smode == "line" && !ui.prism), |d, c| {
            d.child(div().absolute().left(px(LINE_X - row_left)).top(px(-(row_gap(ui) / 2.).floor())).bottom(px(-(row_gap(ui) / 2.).ceil())).w(px(2.)).bg(c))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                // Title and second line sit close, read as one item.
                .line_height(gpui::relative(1.25))
                .child(if confirming {
                    crate::close::confirm_row(ws, ix, k, cx)
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .when(!icons, |d| d.child(glyph))
                        .when_some(scolor.filter(|_| smode == "swatch" && !ui.prism), |d, c| d.child(crate::session_color::swatch(c)))
                        .child(title)
                        .when_some(scolor.filter(|_| ui.prism && matches!(smode, "swatch" | "line")), |d, c| d.child(div().ml(px(-3.)).size(px(6.)).flex_none().rounded_full().bg(c)))
                        // Still open in the terminal it came from (v3-v: neutral, not amber).
                        .children(tab.waiting.as_ref().map(|w| {
                            div().flex_none().text_size(px(11. * k)).text_color(ui.text_tertiary).child(format!("in {}", w.source.label()))
                        }))
                        .children(pending)
                        // A pinned row sits outside its group (canvas v3-bk): it names it.
                        .children(pinned_in.map(|g| {
                            div().flex_none().max_w(px(90.)).truncate().text_size(px(11.5 * k)).text_color(ui.text_disabled).child(g)
                        }))
                        .children(crate::restore::row_note(ws, &tab.id, ui))
                        .children(crate::broadcast::row_mark(ws, &tab.id, k))
                        .when(!ui.prism, |d| d.children(side.take().into_iter().flatten()).child(crate::close::close_button(ws, ix, row_group.clone(), cx)))
                        .into_any_element()
                })
                .when(two_lines, |d| {
                    // A helper pane's ask is led by that pane's program icon.
                    let ask_icon = asker_icon.filter(|_| second.as_deref() == Some(tab.subtitle().as_str()));
                    d.child(
                        div()
                            .when(!icons, |d| d.pl(px(21.)))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            // Clearly below the title: two points smaller and a tier dimmer.
                            .text_size(px(if ui.prism { 11. } else { 11.5 } * k))
                            .text_color(if selected || ui.prism { ui.text_quiet } else { ui.text_tertiary })
                            .children(ask_icon.map(|p| crate::app_icon::program_badge(p.as_deref(), ui, 11.)))
                            .child(div().min_w_0().truncate().child(plain(ui, second.unwrap_or_default()))),
                    )
                }),
        )
        // Prism: on the row's own middle, beside both lines. The × takes the time's place (kept,
        // but not drawn) while pointed at, so nothing moves.
        .when(ui.prism && !confirming, |d| {
            let fill = if selected { ui.sidebar_selected } else { ui.sidebar_hover };
            d.children(side.take().filter(|v| !v.is_empty()).map(|v| div().flex_none().flex().items_center().gap(px(8.)).children(v)))
                .when(under_close, |d| {
                    d.child(
                        div().absolute().right(px(5.)).top_0().bottom_0().flex().items_center().child(div().rounded(ui.r(5.)).bg(fill).child(crate::close::close_button(ws, ix, row_group.clone(), cx))),
                    )
                })
        })
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.row_hovered(hover_id.clone(), *hovered, cx)))
        .when(carded, |d| {
            // Card floats over the terminal, level with the row; drawn last so nothing clips it.
            let left = ws.config.sidebar.width.clamp(200., 480.) - row_left + 6.;
            d.child(
                div().absolute().top(px(-4.)).left(px(left)).child(
                    deferred(anchored().snap_to_window_with_margin(px(8.)).child(card(ws, ix, cx))).with_priority(1),
                ),
            )
        })
        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
            this.hide_card(cx);
            // Ticking tabs for a broadcast: a click ticks, it doesn't switch.
            let id = this.tabs.get(ix).map(|t| t.id.clone()).unwrap_or_default();
            if let Some(picked) = &mut this.broadcast_picking {
                if !picked.remove(&id) {
                    picked.insert(id);
                }
                cx.notify();
                return;
            }
            if ev.click_count() == 2 {
                this.start_rename(ix, window, cx);
            } else {
                this.activate(ix, window, cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
            this.hide_card(cx);
            this.open_overlay(crate::overlay::Overlay::Menu { tab: ix, at: ev.position }, window, cx);
        }))
        .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.request_close(ix, window, cx)));

    if selected {
        // Selected: filled with the terminal background, flush to the sidebar's right edge so the
        // row reads as part of the terminal; no accent bar (the join says it, and a bar would
        // compete with the group line). Design v3-o C1: the row and the terminal are one surface. It reaches over the edge
        // hairline, and 8 px concave curves above and below flare it into the terminal.
        let fillet = |top: bool| {
            div()
                .absolute()
                .right_0()
                .when(top, |d| d.top(px(-R)))
                .when(!top, |d| d.bottom(px(-R)))
                .w(px(R))
                .h(px(R))
                .bg(ui.bg_terminal)
                .child(div().size(px(R)).bg(ui.bg_sidebar).when(top, |d| d.rounded_br(px(R))).when(!top, |d| d.rounded_tr(px(R))))
        };
        const R: f32 = 8.;
        // Where the row is this frame, for the selected-tab outline (canvas v3-as).
        let at = ws.selected_row.clone();
        let (moving, coming) = (ws.power.moving(), ws.power.switching_on(&tab.id));
        let (reveal, scroll, glide) = (ws.reveal_row.clone(), ws.sidebar_scroll.clone(), ws.sidebar_glide.clone());
        el = el
            .child(
                gpui::canvas(
                    move |b, window, _| {
                        at.set((!coming).then_some(b));
                        // Rows still closing up would make it scroll for where the row was.
                        if !moving && reveal.take() {
                            reveal_row(&scroll, &glide, b, window);
                        }
                        // While gliding, draw the next frame too (render steps the offset).
                        if glide.get().is_some() {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        // See-through, the sidebar's backdrop leaves the row's shape for the terminal color.
        if ui.prism {
            el = el.mr(px(inset(ui))).rounded(px(10.)).bg(ui.sidebar_selected);
        } else {
            el = el.rounded_l(px(R));
        }
        if !ws.translucent() && !ui.prism {
            el = el.bg(ui.bg_terminal).child(fillet(true)).child(fillet(false));
        }
    } else {
        el = el.mr(px(inset(ui))).rounded(px(if ui.prism { 10. } else { 6. })).hover(move |d| d.bg(ui.sidebar_hover));
    }
    crate::power::row(ws, crate::power::Side::Full, block, &tab.id, height, row_gap(ui), el.into_any_element())
}

/// Scroll the sidebar's list so the selected row `b` (as laid out this frame) shows whole,
/// with a little room above and below. Going up, the room clears the sticky group header too,
/// or a row sorted to the top of its group lands under it. The list glides there
/// (`Glide`), or jumps with Reduce Motion on.
fn reveal_row(
    scroll: &gpui::ScrollHandle,
    glide: &std::rc::Rc<std::cell::Cell<Option<Glide>>>,
    b: gpui::Bounds<gpui::Pixels>,
    window: &mut gpui::Window,
) {
    const ROOM: f32 = 12.;
    const STICKY: f32 = 26.;
    let view = scroll.bounds();
    if view.size.height <= px(0.) {
        return;
    }
    let mut off = scroll.offset();
    let y = if b.top() < view.top() + px(STICKY) {
        off.y + (view.top() - b.top()) + px(STICKY + ROOM)
    } else if b.bottom() > view.bottom() {
        off.y - (b.bottom() - view.bottom()) - px(ROOM)
    } else {
        return;
    };
    let to = f32::from(y.min(px(0.)).max(-scroll.max_offset().height));
    let from = f32::from(off.y);
    if crate::platform::reduce_motion() || (to - from).abs() < 1. {
        glide.set(None);
        off.y = px(to);
        scroll.set_offset(off);
    } else {
        glide.set(Some(Glide::new(from, to)));
    }
    window.refresh();
}

/// The sidebar easing its scroll to a revealed row: a critically damped spring (no bounce),
/// so it starts gently, covers most of the way quickly and settles softly. Longer trips take
/// a little longer, up to 0.4 s.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    /// Seconds to (nearly) arrive.
    response: f32,
    /// The offset last set, to notice the list being scrolled some other way.
    last: f32,
    /// Frames drawn since arriving. The sticky header is worked out from the last frame's
    /// layout, so a couple more frames let it catch up (nothing else may redraw the sidebar).
    settled: u8,
}

impl Glide {
    fn new(from: f32, to: f32) -> Self {
        let response = (0.24 + (to - from).abs() * 0.00012).min(0.4);
        Glide { from, to, start: Instant::now(), response, last: from, settled: 0 }
    }

    /// Fraction of the way at `t` seconds; 1 once settled.
    fn progress(&self, t: f32) -> f32 {
        if t >= self.response * 1.4 {
            return 1.;
        }
        let w = std::f32::consts::TAU / self.response;
        1. - (1. + w * t) * (-w * t).exp()
    }
}

/// Move the sidebar's scroll one frame along its glide.
fn step_glide(ws: &Workspace) {
    let Some(mut g) = ws.sidebar_glide.get() else { return };
    let h = &ws.sidebar_scroll;
    let mut off = h.offset();
    // Scrolled some other way meanwhile (dragging the scrollbar, a drag near the edge): stop.
    if (f32::from(off.y) - g.last).abs() > 0.5 {
        ws.sidebar_glide.set(None);
        return;
    }
    if g.settled > 0 {
        g.settled += 1;
        ws.sidebar_glide.set((g.settled <= 3).then_some(g));
        return;
    }
    let p = g.progress(g.start.elapsed().as_secs_f32());
    let max = f32::from(h.max_offset().height).max(0.);
    let y = (g.from + (g.to - g.from) * p).clamp(-max, 0.);
    off.y = px(y);
    h.set_offset(off);
    g.last = y;
    if p >= 1. {
        g.settled = 1;
    }
    ws.sidebar_glide.set(Some(g));
}

/// The see-through sidebar's background (canvas v3-ar): the sidebar color with a notch where
/// the selected row joins the terminal, the notch in the terminal color, and the edge hairline
/// above and below it. Painted as shapes so no two translucent layers overlap.
fn backdrop(ws: &Workspace) -> AnyElement {
    use gpui::{point, Bounds, PathBuilder, Pixels};
    const R: f32 = 8.;
    let (side, term, edge) = (ws.side_bg(), ws.term_bg(), ws.ui.sidebar_edge);
    let row = ws.selected_row.clone();
    let view = ws.sidebar_scroll.clone();
    gpui::canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let at = |x: f32, y: f32| b.origin + point(px(x), px(y));
            let arc = |p: &mut PathBuilder, sweep: bool, x: f32, y: f32| p.arc_to(point(px(R), px(R)), px(0.), false, sweep, at(x, y));
            // The row as drawn: clipped to the list, with a fillet only where its edge shows.
            let notch = row.get().and_then(|r| {
                let v = view.bounds();
                let (top, bottom) = if v.size.height > px(0.) { (v.top(), v.bottom()) } else { (b.top(), b.bottom()) };
                let (y0, y1) = (r.top().max(top), r.bottom().min(bottom));
                (y1 > y0).then(|| {
                    let y = |p: Pixels| f32::from(p - b.top());
                    (f32::from(r.left() - b.left()), y(y0), y(y1), r.top() >= top, r.bottom() <= bottom)
                })
            });
            let Some((x0, y0, y1, ft, fb)) = notch else {
                window.paint_quad(gpui::fill(b, side));
                window.paint_quad(gpui::fill(Bounds::new(at(w - 1., 0.), gpui::size(px(1.), b.size.height)), edge));
                return;
            };
            // Top-right, down to the notch, around it, and back out to the bottom-right.
            let notch_edge = |p: &mut PathBuilder| {
                if ft {
                    p.line_to(at(w, y0 - R));
                    arc(p, true, w - R, y0);
                    p.line_to(at(x0 + R, y0));
                    arc(p, false, x0, y0 + R);
                } else {
                    p.line_to(at(w, y0));
                    p.line_to(at(x0, y0));
                }
                if fb {
                    p.line_to(at(x0, y1 - R));
                    arc(p, false, x0 + R, y1);
                    p.line_to(at(w - R, y1));
                    arc(p, true, w, y1 + R);
                } else {
                    p.line_to(at(x0, y1));
                    p.line_to(at(w, y1));
                }
            };
            let mut p = PathBuilder::fill();
            p.move_to(at(0., 0.));
            p.line_to(at(w, 0.));
            notch_edge(&mut p);
            p.line_to(at(w, h));
            p.line_to(at(0., h));
            p.close();
            if let Ok(p) = p.build() {
                window.paint_path(p, side);
            }
            let mut n = PathBuilder::fill();
            n.move_to(at(w, if ft { y0 - R } else { y0 }));
            notch_edge(&mut n);
            n.close();
            if let Ok(n) = n.build() {
                window.paint_path(n, term);
            }
            let top_end = if ft { y0 - R } else { y0 };
            let bottom_start = if fb { y1 + R } else { y1 };
            window.paint_quad(gpui::fill(Bounds::new(at(w - 1., 0.), gpui::size(px(1.), px(top_end.max(0.)))), edge));
            window.paint_quad(gpui::fill(Bounds::new(at(w - 1., bottom_start), gpui::size(px(1.), px((h - bottom_start).max(0.)))), edge));
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Floating detail card for a hovered row: full title, status, what it's doing or its recap,
/// and where it lives.
/// Hover card (v3): what this tab is doing and whether to go there, without switching.
/// Needs you quotes Claude's question from the screen; Working shows the last output lines;
/// Done shows the recap. Chips only when true. Actions: the one that fits, then split, remind.
pub(crate) fn card(ws: &Workspace, ix: usize, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let k = ws.config.interface.text_scale();
    let tab = &ws.tabs[ix];
    let agent = tab.agent.as_ref();
    let (status, color) = match tab.status() {
        Some(Status::NeedsInput { .. }) => ("Needs you", ui.status_needs),
        Some(Status::Error { .. }) => ("Error", ui.status_error),
        Some(Status::Working) => ("Working", ui.text_secondary),
        Some(Status::Done) if tab.unread => ("Done · unread", ui.accent),
        Some(Status::Done) => ("Done", ui.status_done),
        Some(Status::Idle) => ("Idle", ui.text_tertiary),
        Some(Status::Ended) => ("Session ended", ui.text_tertiary),
        None if tab.program.is_some() => ("Running", ui.text_secondary),
        None => ("Shell", ui.text_tertiary),
    };
    // A helper pane asking (canvas v3-av): say which pane.
    let asker_no = tab.asker().map(|h| crate::split::pane_number(tab, h.id));
    let status = match (asker_no, tab.status()) {
        (Some(n), Some(Status::Error { .. })) => format!("Error in pane {n}"),
        (Some(n), _) => format!("Needs you in pane {n}"),
        _ if tab.watching().is_some() => "Watching · carries on by itself".to_string(),
        _ => status.to_string(),
    };
    let color = if tab.watching().is_some() { ui.text_secondary } else { color };
    let watch_items = tab.watching().map(|w| w.items());
    let since = match tab.watching() {
        Some(w) => Some(elapsed(w.since)),
        None => tab.shown_agent().filter(|a| a.status != Status::Idle).map(|a| elapsed(a.since)),
    };
    let why = match tab.status() {
        Some(Status::NeedsInput { .. }) => Some(needs_reason(tab)),
        Some(Status::Working) => agent.and_then(|a| a.now.clone()),
        Some(Status::Error { message }) => Some(message.chars().take(60).collect()),
        _ => None,
    };
    // An agent error can go straight into a bug report, named in its title.
    let report = match (agent, tab.status()) {
        (Some(a), Some(Status::Error { message })) => Some(crate::bug_report::Prefill {
            title: format!("Error in {}: {message}", a.kind.label()),
            source: a.kind.id().into(),
            error: message.clone(),
        }),
        _ => None,
    };
    let needs = matches!(tab.status(), Some(Status::NeedsInput { .. }));
    let working =matches!(tab.status(), Some(Status::Working) | Some(Status::Error { .. }));
    // Screen excerpt: Claude's question while it waits, the last lines while it works.
    let screen = (needs || working).then(|| tab.view.read(cx).terminal.last_output_lines(if needs { 6 } else { 3 }));
    let recap = agent.and_then(|a| a.recap.clone()).filter(|_| !needs);
    let mut chips: Vec<(String, gpui::Hsla)> = Vec::new();
    if let Some(b) = tab.branch() {
        chips.push((format!("⎇ {b}"), ui.text_secondary));
    }
    if let Some(a) = agent {
        if let Some((n, url)) = a.own_prs().last() {
            let ci = ws.panel.prs.get(url).cloned().flatten().map(|i| {
                let (ok, bad, wait) = i.checks;
                if bad > 0 { format!(" ✗ {bad}") } else if wait > 0 { format!(" ● {wait}") } else if ok > 0 { format!(" ✓ {ok}") } else { String::new() }
            });
            chips.push((format!("#{n}{}", ci.unwrap_or_default()), ui.link));
        }
        if let Some(p) = a.context_percent().filter(|_| a.status != Status::Ended) {
            chips.push((format!("ctx {p}%"), if p >= 90 { ui.status_error } else if p >= 70 { ui.status_needs } else { ui.text_secondary }));
        }
        let files = a.files_edited();
        if files > 0 {
            chips.push((format!("{files} file{} edited", if files == 1 { "" } else { "s" }), ui.text_secondary));
        }
    }
    if tab.reminder_at.is_some() && !tab.reminder_due {
        chips.push(("◷ reminder set".into(), ui.text_tertiary));
    }
    let button = |id: &'static str, label: &'static str, primary: Option<gpui::Hsla>| {
        div()
            .id(id)
            .h(px(26.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(ui.r(6.))
            .text_size(px(12. * k))
            .map(|d| match primary {
                Some(c) => d.bg(c).text_color(ui.bg_sidebar).font_weight(FontWeight::MEDIUM),
                None => d.bg(ui.bg_control).text_color(ui.text_primary),
            })
            .hover(|d| d.opacity(0.9))
            .child(label)
    };
    let id = tab.id.clone();
    div()
        .id("tab-card")
        .w(px(CARD_W))
        .p(px(14.))
        .rounded(ui.r(10.))
        .bg(ui.bg_raised)
        .border_1()
        .border_color(ui.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(10.))
        // Moving onto the card keeps it open.
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.row_hovered(id.clone(), *hovered, cx)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().text_size(px(14. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).line_clamp(2).child(tab.title()))
                .child(div().flex_none().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(ws.group_label(&tab.group))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(px(12. * k))
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(div().flex_none().text_color(color).child(match &since {
                    Some(s) => format!("{status} · {s}"),
                    None => status.to_string(),
                }))
                .children(why.filter(|w| !w.is_empty()).map(|w| div().min_w_0().truncate().text_color(ui.text_tertiary).child(format!("· {w}")))),
        )
        .when_some(watch_items, |d, items| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .children(items.into_iter().map(|i| div().text_size(px(12. * k)).text_color(ui.text_secondary).child(i)))
                    .child(div().pt(px(3.)).text_size(px(11. * k)).text_color(ui.text_tertiary).child("Nothing for you to do. Closing the tab stops these.")),
            )
        })
        .when(tab.panes.multi(), |d| {
            // Panes (canvas v3-ap): how many, and each one's icon and title.
            let ids = tab.panes.layout.leaves();
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(px(11. * k)).text_color(ui.text_tertiary).child(format!("{} panes", ids.len())))
                    .children(ids.into_iter().map(|id| {
                        let (title, _) = crate::split::pane_label(tab, id);
                        // The asking pane says so; while one asks, the main pane says what it's at.
                        let st = if id == crate::split::MAIN { tab.main_status().filter(|_| asker_no.is_some()) } else { tab.panes.helper(id).and_then(|h| h.asking()).map(|a| &a.status) };
                        let note = st.and_then(|s| match s {
                            Status::NeedsInput { .. } => Some(("Needs you", ui.status_needs)),
                            Status::Error { .. } => Some(("Error", ui.status_error)),
                            Status::Working => Some(("Working", ui.text_tertiary)),
                            _ => None,
                        });
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(crate::split::pane_icon(ws, tab, id, 14.))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12. * k)).text_color(ui.text_secondary).child(title))
                            .children(note.map(|(l, c)| div().flex_none().text_size(px(11.5 * k)).text_color(c).child(l)))
                    })),
            )
        })
        .children(screen.filter(|l| !l.is_empty()).map(|lines| {
            let n = lines.len();
            div()
                .px(px(10.))
                .py(px(8.))
                .rounded(ui.r(6.))
                .bg(ui.bg_sidebar)
                .border_1()
                .border_color(ui.border)
                .flex()
                .flex_col()
                .font_family("JetBrains Mono")
                .text_size(px(11.5))
                .children(lines.into_iter().enumerate().map(move |(j, l)| {
                    div().truncate().text_color(if needs && j + 1 == n { ui.status_needs } else { ui.text_secondary }).child(l)
                }))
        }))
        .children(recap.map(|r| div().text_size(px(12.5 * k)).text_color(ui.text_secondary).child(format!("Recap: {r}"))))
        .when(!chips.is_empty(), |d| {
            d.child(div().flex().flex_wrap().gap(px(6.)).children(chips.into_iter().map(|(t, c)| {
                div().px(px(6.)).py(px(2.)).rounded(ui.r(4.)).bg(ui.bg_control).text_size(px(11.)).font_family("JetBrains Mono").text_color(c).child(t)
            })))
        })
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(if needs {
                    button("card-go", "Go to prompt ↵", Some(ui.status_needs)).on_click(cx.listener(move |this, _, window, cx| {
                        this.hide_card(cx);
                        this.activate(ix, window, cx);
                        this.go_to_prompt(window, cx);
                    }))
                } else {
                    button("card-open", "Open", None).on_click(cx.listener(move |this, _, window, cx| {
                        this.hide_card(cx);
                        this.activate(ix, window, cx);
                    }))
                })
                .child(button("card-split", "Open in split", None).on_click(cx.listener(move |this, _, window, cx| {
                    this.hide_card(cx);
                    this.activate(ix, window, cx);
                    this.open_split(ix, false, window, cx);
                })))
                .child(button("card-remind", "Remind me…", None).on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    this.hide_card(cx);
                    this.open_overlay(crate::overlay::Overlay::Menu { tab: ix, at: ev.position() }, window, cx);
                })))
                .children(report.map(|prefill| {
                    div()
                        .id("card-report")
                        .ml_auto()
                        .flex_none()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .text_size(px(12. * k))
                        .text_color(ui.accent)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.hide_card(cx);
                            this.open_report_bug(Some(prefill.clone()), window, cx);
                        }))
                        .child("Report this…")
                })),
        )
}

/// Status glyph in a 12×12 slot. Shape differs per state so it reads without color.
/// Loud: NeedsInput (amber dot + halo), Error (red diamond), unread (accent dot).
/// Quiet: Working (gray spinner). Seen Done / Idle: nothing. Ended: dash.
pub fn glyph(tab: &Tab, ui: UiColors, started: Instant, running: bool, k: f32) -> Div {
    let mark = match tab.status() {
        Some(Status::NeedsInput { .. }) => Mark::Needs,
        Some(Status::Error { .. }) => Mark::Error,
        _ if tab.reminder_due => Mark::Due,
        _ if tab.unread => Mark::Unread,
        Some(Status::Working) => Mark::Working,
        Some(Status::Ended) => Mark::Ended,
        Some(Status::Done) | Some(Status::Idle) => Mark::None,
        None if running => Mark::Running,
        None => Mark::None,
    };
    mark_glyph(mark, ui, started, k)
}

/// What a status glyph shows. Setup's sample tabs have a state but no `Tab`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Needs,
    Error,
    Due,
    Unread,
    Working,
    Ended,
    Running,
    None,
}

pub fn mark_glyph(mark: Mark, ui: UiColors, started: Instant, k: f32) -> Div {
    let slot = div().w(px(12.)).h(px(12.)).flex_none().flex().items_center().justify_center();
    match mark {
        Mark::Needs => slot.child(
            div().size(px(12.)).rounded_full().bg(ui.status_needs.opacity(0.22)).flex().items_center().justify_center()
                .child(div().size(px(7.)).rounded_full().bg(ui.status_needs)),
        ),
        Mark::Error => slot.child(div().text_size(px(10. * k)).text_color(ui.status_error).child("◆")),
        Mark::Due => slot.child(crate::icons::mark(ui, "◷", ui.accent, 11. * k)),
        Mark::Unread => slot.child(div().size(px(7.)).rounded_full().bg(ui.accent)),
        Mark::Working => slot.child(spinner(ui.status_working, started)),
        Mark::Ended => slot.child(div().w(px(7.)).h(px(1.5)).bg(ui.text_disabled)),
        Mark::Running => slot.child(div().size(px(5.)).rounded_full().bg(ui.status_working)),
        Mark::None => slot,
    }
}

/// ‹ / › in the sidebar's title strip: back and forward through visited tabs (⌘[ / ⌘]).
fn nav_button(ws: &Workspace, back: bool, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let enabled = ws.can_navigate(back);
    div()
        .id(if back { "nav-back" } else { "nav-forward" })
        .size(px(24.))
        .rounded(ui.r(5.))
        .flex()
        .items_center()
        .justify_center()
        // Don't drag the window from the buttons.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(enabled, |d| {
            d.hover(move |d| d.bg(ui.sidebar_hover))
                .on_click(cx.listener(move |this, _, window, cx| this.navigate(back, window, cx)))
        })
        .child(crate::icons::chevron_at(if enabled { ui.text_secondary } else { ui.text_disabled }, back, 16.))
}

/// Prism writes lists with commas, as the canvas does, where Phosphor has its dots.
pub(crate) fn plain(ui: UiColors, s: String) -> String {
    if ui.prism { s.replace(" · ", ", ") } else { s }
}

/// Title color: bright for selected / unread / due, one readable level for everything else.
/// State lives in the icon (badge, fade), not the title: with many settled tabs, graded title
/// fades turned the whole list gray and hard to scan.
fn title_color(tab: &Tab, selected: bool, alt: bool, ui: UiColors) -> gpui::Hsla {
    if alt {
        return ui.text_quiet;
    }
    if selected && ui.prism {
        return ui.accent;
    }
    // Prism: every name reads; weight says unread and the accent says selected.
    if ui.prism || selected || tab.unread || tab.reminder_due {
        return ui.text_primary;
    }
    ui.text_secondary
}

/// Program icon (18 px) with a status badge on its corner: turning ring while working,
/// amber when it needs you, red on error, mercury when unread or a reminder is due. Ended and
/// idle sessions fade the icon instead.
pub(crate) fn status_icon(tab: &Tab, ui: UiColors, sidebar_bg: gpui::Hsla, selected: bool, size: f32) -> Div {
    status_icon_for(tab, tab.status(), ui, sidebar_bg, selected, size)
}

/// The tab's icon badged for `status` (the tab's own, or just its main pane's).
pub(crate) fn status_icon_for(tab: &Tab, status: Option<&Status>, ui: UiColors, sidebar_bg: gpui::Hsla, selected: bool, size: f32) -> Div {
    let ring = if selected && sidebar_bg == ui.bg_sidebar { ui.sidebar_selected } else if selected { ui.bg_terminal } else { sidebar_bg };
    // The status dot scales with the icon (never below 9 px, so small icons still show it).
    let d = (size * 0.42).round().max(9.);
    let dot = |c: gpui::Hsla| Some(div().size(px(d)).rounded_full().bg(c).border_2().border_color(ring));
    let corner = match status {
        Some(Status::NeedsInput { .. }) => dot(ui.status_needs),
        Some(Status::Error { .. }) => dot(ui.status_error),
        _ if tab.trigger_ask => dot(ui.status_needs),
        _ if tab.reminder_due || tab.unread => dot(ui.accent),
        // Working shows at the row's right end instead (design v3-q d): a corner spinner
        // this small couldn't be seen.
        _ => None,
    };
    // Idle, ended, and plain shells with nothing running fade the icon; the title stays readable.
    let quiet = !tab.unread
        && (matches!(status, Some(Status::Ended) | Some(Status::Idle)) || (tab.program.is_none() && tab.agent.is_none()));
    let off = -(d / 3.).round();
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(crate::app_icon::badge(tab, ui, size).when(quiet || tab.waiting.is_some(), |d| d.opacity(if tab.waiting.is_some() { 0.5 } else { 0.45 })))
        .children(corner.map(|c| div().absolute().right(px(off)).bottom(px(off)).child(c)))
}

/// Per-group state counts for the header.
struct Tally {
    needs: usize,
    error: usize,
    unread: usize,
    due: usize,
    working: usize,
    quiet: usize,
}

impl Tally {
    fn of(ws: &Workspace, tabs: &[usize]) -> Self {
        let mut t = Tally { needs: 0, error: 0, unread: 0, due: 0, working: 0, quiet: 0 };
        for &i in tabs {
            let tab = &ws.tabs[i];
            match tab.status() {
                Some(Status::NeedsInput { .. }) => t.needs += 1,
                Some(Status::Error { .. }) => t.error += 1,
                _ if tab.reminder_due => t.due += 1,
                _ if tab.unread => t.unread += 1,
                Some(Status::Working) => t.working += 1,
                _ => t.quiet += 1,
            }
        }
        t
    }

    /// ("1 needs you", "3 working · 2 quiet") for a collapsed header.
    fn summary(&self) -> (String, String) {
        let mut loud = Vec::new();
        if self.needs > 0 {
            loud.push(format!("{} needs you", self.needs));
        }
        if self.error > 0 {
            loud.push(format!("{} error", self.error));
        }
        let mut quiet = Vec::new();
        if self.unread + self.due > 0 {
            quiet.push(format!("{} unread", self.unread + self.due));
        }
        if self.working > 0 {
            quiet.push(format!("{} working", self.working));
        }
        if self.quiet > 0 {
            quiet.push(format!("{} quiet", self.quiet));
        }
        (loud.join(" · "), quiet.join(" · "))
    }

    /// Glyph + count for each loud state present (open header, right side).
    fn loud_glyphs(&self, ui: UiColors) -> Vec<(Div, usize)> {
        let dot = |c: gpui::Hsla, size: f32| div().size(px(size)).rounded_full().bg(c);
        let mut v = Vec::new();
        if self.needs > 0 {
            v.push((dot(ui.status_needs, 7.), self.needs));
        }
        if self.error > 0 {
            v.push((div().text_size(px(9.)).text_color(ui.status_error).child("◆"), self.error));
        }
        if self.unread + self.due > 0 {
            v.push((dot(ui.accent, 6.), self.unread + self.due));
        }
        v
    }
}



/// Working: a gray ¾ ring turning once every 900 ms (design: quiet, motion says busy).
pub fn spinner(color: gpui::Hsla, started: Instant) -> impl IntoElement {
    spinner_sized(color, started, 4.25).size(px(10.))
}

/// The working ring at radius `r` (it fills its parent).
/// Watching (canvas v3-ax, sized by v3-ax′): a ring of 8 dots in no color, one brighter and
/// slightly bigger dot going round slowly (a step a second: it repaints with the poll, not an
/// animation loop). With Reduce Motion no dot is lit and all sit a little brighter.
pub fn watch_ring(color: gpui::Hsla, started: Instant, r: f32) -> gpui::Canvas<()> {
    let still = crate::platform::reduce_motion();
    let lit = if still { usize::MAX } else { (started.elapsed().as_secs() % 8) as usize };
    let unlit = if still { 0.55 } else { 0.4 };
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let c = bounds.center();
            for i in 0..8 {
                let a = i as f32 / 8. * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let d = if i == lit { 2.6 } else { 2.2 };
                let p = gpui::point(c.x + px(r * a.cos() - d / 2.), c.y + px(r * a.sin() - d / 2.));
                let q = gpui::Bounds::new(p, gpui::size(px(d), px(d)));
                window.paint_quad(gpui::fill(q, color.opacity(if i == lit { 1. } else { unlit })).corner_radii(px(d / 2.)));
            }
        },
    )
    .size_full()
}

pub fn spinner_sized(color: gpui::Hsla, started: Instant, r: f32) -> gpui::Canvas<gpui::Hitbox> {
    crate::spin::spinner(color, started, r)
}

/// "5m", "3h", "2d" since a unix time.
pub(crate) fn ago(unix: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(unix);
    let s = now.saturating_sub(unix);
    match s {
        0..=3599 => format!("{}m", (s / 60).max(1)),
        3600..=86399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

/// The facts line for ⌥ on two-line rows: branch, the latest PR and its checks, how full the
/// context is, and how long it's been in its state. Missing pieces are skipped.
fn facts(ws: &Workspace, tab: &crate::workspace::Tab) -> String {
    let mut parts: Vec<String> = Vec::new();
    match tab.branch() {
        Some(b) => parts.push(format!("⎇ {b}")),
        None => parts.extend(tab.cwd.as_deref().map(crate::groups::tilde)),
    }
    if let Some(a) = &tab.agent {
        if let Some((n, url)) = a.own_prs().last() {
            let checks = match ws.panel.prs.get(url).cloned().flatten().map(|i| i.checks) {
                Some((_, bad, _)) if bad > 0 => " ✗",
                Some((_, _, wait)) if wait > 0 => " ●",
                Some((ok, _, _)) if ok > 0 => " ✓",
                _ => "",
            };
            parts.push(format!("#{n}{checks}"));
        }
        if let Some(p) = a.context_percent() {
            parts.push(format!("{p}% context"));
        }
        if a.status != t1k_agent::Status::Ended {
            parts.push(elapsed(a.since));
        }
    }
    parts.join(" · ")
}

fn elapsed(since: Instant) -> String {
    let s = since.elapsed().as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h", s / 3600),
    }
}

/// Why a tab is in the Needs-you list, in a few words.
pub fn needs_reason(tab: &Tab) -> String {
    reason_for(tab.status(), tab.reminder_due)
}

/// What a waiting agent wants, in a few words ("Approve Bash", "Waiting for you", "Error").
pub fn reason_for(status: Option<&Status>, reminder_due: bool) -> String {
    match status {
        Some(Status::NeedsInput { reason }) => {
            if let Some(tool) = reason.split("permission to use ").nth(1) {
                format!("Approve {}", tool.trim().trim_end_matches('.'))
            } else if reason.contains("waiting for your input") {
                "Waiting for you".into()
            } else {
                reason.chars().take(32).collect()
            }
        }
        Some(Status::Error { .. }) => "Error".into(),
        _ if reminder_due => "Reminder".into(),
        _ => String::new(),
    }
}

/// Top-of-sidebar attention area (v3):
/// - hooks not installed: a one-line "Connect Claude Code" banner;
/// - something needs you: "Needs you N · ⌘J" with one row per tab (what it wants, how long);
/// - otherwise, if any agents exist: a quiet "All caught up" row in the same place, so the
///   layout doesn't jump when the last one is handled.
fn attention(ws: &Workspace, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    out.extend(connect_banner(ws, cx));
    out.extend(needs_area(ws, cx));
    // Tabs waiting in other windows (canvas v3-aq): "+1 in infra-terraform", click to go.
    let (k, ui) = (ws.config.interface.text_scale(), ws.ui);
    for o in crate::windows::others(ws.hub_id).into_iter().filter(|o| o.waiting > 0) {
        let handle = o.handle;
        out.push(
            div()
                .id(SharedString::from(format!("elsewhere-{}", o.id)))
                .h(px(ui.h(24.)))
                .flex_none()
                .mx(px(inset(ui)))
                .mb(px(6.))
                .pl(px(needs_text_x(ui)))
                .pr(px(10.))
                .rounded(ui.r(6.))
                .flex()
                .items_center()
                .text_size(px(11.5 * k))
                .text_color(ui.text_tertiary)
                .hover(move |d| d.bg(ui.sidebar_hover).text_color(ui.text_secondary))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |ws, window, cx| {
                            window.activate_window();
                            ws.jump_next_needs(window, cx);
                        });
                    });
                }))
                .child(format!("+{} in {}", o.waiting, o.name))
                .into_any_element(),
        );
    }
    out
}

/// Prism: the overview, as the sidebar's first place to go.
fn overview_row(ws: &Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let ui = ws.ui;
    let k = ws.config.interface.text_scale();
    let on = matches!(ws.overlay, crate::overlay::Overlay::Overview { .. });
    div()
        .id("overview-row")
        .h(px(ui.h(30.)))
        .flex_none()
        .mx(px(inset(ui)))
        .mb(px(ui.z(6.)))
        .px(px(pad(ui)))
        .rounded(px(10.))
        .flex()
        .items_center()
        .gap(px(ui.z(9.)))
        .text_size(px(13. * k))
        .text_color(ui.text_primary)
        .when(on, |d| d.bg(ui.sidebar_selected).text_color(ui.accent).font_weight(FontWeight::SEMIBOLD))
        .hover(move |d| d.bg(if on { ui.sidebar_selected } else { ui.sidebar_hover }))
        .tooltip(crate::tooltip::text(ui, format!("Overview  {}", crate::keymap::display_for(&crate::actions::ToggleOverview, &ws.config.keys))))
        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(crate::actions::ToggleOverview), cx)))
        .child(crate::icons::tiles(ui.accent, ui.z(16.)))
        .child("Overview")
}

fn connect_banner(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    let base = || div().flex_none().mx(px(10.)).mb(px(10.)).rounded(ui.r(8.)).overflow_hidden();
    if !ws.hooks_installed {
        return Some(
            base()
                .id("connect")
                .h(px(30.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .bg(ui.accent.opacity(0.08))
                .border_1()
                .border_color(ui.accent.opacity(0.25))
                .text_size(px(12. * k))
                .text_color(ui.text_secondary)
                .hover(move |d| d.bg(ui.accent.opacity(0.14)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_overlay(crate::overlay::Overlay::Settings { section: crate::settings::Section::Agents }, window, cx)
                }))
                .child(div().flex_1().truncate().child("Connect Claude Code for live status"))
                .child(div().text_color(ui.accent).child("Set up"))
                .into_any_element(),
        );
    }
    None
}

fn needs_area(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    // Design v3-m option F: a row styled like a group header, not a box, so nothing under
    // Find reads as a second field. When tabs need you they list under it like a group's
    // tabs; the header line itself never moves.
    let k = ws.config.interface.text_scale();
    let ui = ws.ui;
    let queue = ws.needs_queue();
    let agents = ws.tabs.iter().filter(|t| t.agent.is_some()).count();
    if queue.is_empty() && agents == 0 {
        return None;
    }
    // "All caught up" only right after the last one is handled: shown a few seconds, then it
    // fades and folds away (when nothing is going on, it's noise).
    let fade = ws.caught_up_at.map(|at| {
        let past = at.elapsed().as_secs_f32() - crate::workspace::CAUGHT_UP_SHOW.as_secs_f32();
        (past / crate::workspace::CAUGHT_UP_FADE).clamp(0., 1.)
    });
    if queue.is_empty() && fade.is_none_or(|f| f >= 1.) {
        return None;
    }
    let keep = 1. - fade.unwrap_or(0.);
    let header = || {
        div()
            .id("needs-you")
            .h(px(head_h(ui)))
            .flex_none()
            .mx(px(inset(ui)))
            .px(px(pad(ui)))
            .rounded(ui.r(6.))
            .flex()
            .items_center()
            .gap(px(7.))
            .hover(move |d| d.bg(ui.sidebar_hover))
    };
    let mut area = div().flex_none().mb(px(if ui.prism { list_gap(ui) } else { 8. })).flex().flex_col().gap(px(row_gap(ui)));
    if queue.is_empty() {
        // Fading: the row folds its height away as it goes, so the list rises smoothly.
        let e = keep * keep * (3. - 2. * keep);
        area = div().flex_none().mb(px(8. * e)).h(px(head_h(ui) * e)).overflow_hidden().opacity(e).flex().flex_col();
        let working = ws.tabs.iter().filter(|t| t.status() == Some(&Status::Working)).count();
        area = area.child(
            header()
                .tooltip(crate::tooltip::text(ui, "Nothing needs you. ⌘J jumps to the next tab that does."))
                .child(crate::icons::mark(ui, "✓", ui.status_done.opacity(0.75), 11. * k).w(px(11.)))
                .child(div().flex_1().text_size(px(12. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_secondary).child("All caught up"))
                .when(working > 0, |d| d.child(div().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(format!("{working} working")))),
        );
        return Some(area.into_any_element());
    }
    let n = queue.len();
    area = area.child(
        header()
            .on_click(cx.listener(|this, _, window, cx| this.jump_next_needs(window, cx)))
            .when(ui.prism, |d| {
                d.tooltip(crate::tooltip::text(ui, "Next tab that needs you  ⌘J"))
                    .child(div().flex_1().text_size(px(11. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_secondary).child("Needs You"))
                    .child(div().text_size(px(11. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.status_needs).child(n.to_string()))
            })
            .when(!ui.prism, |d| d.child(
                div().w(px(11.)).flex().justify_center().child(
                    div().size(px(13.)).flex().items_center().justify_center().rounded_full().bg(ui.status_needs.opacity(0.2))
                        .child(div().size(px(7.)).rounded_full().bg(ui.status_needs)),
                ),
            )
            .child(div().text_size(px(12. * k)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child("Needs you"))
            .child(div().text_size(px(11. * k)).font_family(crate::prism::num_font(ui)).font_weight(FontWeight::SEMIBOLD).text_color(ui.status_needs).child(format!("{n}")))
            .child(div().flex_1())
            .child(div().text_size(px(11. * k)).font_family(crate::prism::num_font(ui)).text_color(ui.text_tertiary).child("⌘J"))),
    );
    for &(i, pane) in queue.iter().take(4) {
        let t = &ws.tabs[i];
        // One entry per asking pane (canvas v3-av): a helper's shows its own ask and which pane.
        let helper = t.panes.helper(pane).filter(|_| pane != crate::split::MAIN);
        let (status, since) = match helper.and_then(|h| h.agent.as_ref()) {
            Some(a) => (Some(&a.status), Some(a.since)),
            None => (t.main_status(), t.agent.as_ref().map(|a| a.since)),
        };
        // A trigger asking here (canvas v3-az): its name, and the seconds left.
        let ask = ws.trig.asks.iter().find(|a| a.tab == t.id && helper.is_none()).filter(|_| !matches!(status, Some(Status::NeedsInput { .. }) | Some(Status::Error { .. })));
        let age = match status {
            Some(Status::NeedsInput { .. }) | Some(Status::Error { .. }) => since.map(elapsed).unwrap_or_default(),
            _ => ask.map(|_| crate::triggers::ask_left(ws, &t.id).unwrap_or_default()).unwrap_or_else(|| "due".into()),
        };
        let error = matches!(status, Some(Status::Error { .. }));
        let tone = if error { ui.status_error } else { ui.status_needs };
        let mark = helper.map(|h| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(crate::split::pane_mark(&t.panes.layout, h.id, ui.text_secondary))
                .child(div().text_size(px(10.5 * k)).text_color(ui.text_tertiary).child(format!("pane {}", crate::split::pane_number(t, h.id))))
        });
        let why = match ask {
            Some(a) => a.name.clone(),
            // Prism has a line for it: what went wrong, not only that something did.
            None => match status {
                Some(Status::Error { message }) if ui.prism && !message.trim().is_empty() => message.trim().to_string(),
                _ => reason_for(status, t.reminder_due && helper.is_none()),
            },
        };
        if ui.prism {
            // What it wants, then which tab: two lines, so neither is cut to fit the other.
            area = area.child(
                div()
                    .id(SharedString::from(format!("needs-{}-{pane}", t.id)))
                    .h(px(ui.h(42.)))
                    .flex_none()
                    .mx(px(inset(ui)))
                    .px(px(pad(ui)))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(ui.z(9.)))
                    .hover(move |d| d.bg(ui.sidebar_hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.jump_to_pane(i, pane, window, cx)))
                    .child(crate::icons::alert(tone, ui.bg_sidebar, error, ui.z(16.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .line_height(gpui::relative(1.25))
                            .child(div().truncate().text_size(px(13. * k)).font_weight(FontWeight::MEDIUM).text_color(ui.text_primary).child(plain(ui, why)))
                            .child(div().truncate().text_size(px(11. * k)).text_color(ui.text_quiet).child(t.title())),
                    )
                    .children(mark)
                    .child(div().flex_none().text_size(px(11. * k)).text_color(ui.text_quiet).child(age)),
            );
            continue;
        }
        area = area.child(
            div()
                .id(SharedString::from(format!("needs-{}-{pane}", t.id)))
                .h(px(28.))
                .flex_none()
                .mx(px(inset(ui)))
                .pl(px(27.))
                .pr(px(10.))
                .rounded(ui.r(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .hover(move |d| d.bg(ui.sidebar_hover))
                .on_click(cx.listener(move |this, _, window, cx| this.jump_to_pane(i, pane, window, cx)))
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.5 * k)).text_color(ui.text_primary).child(t.title()))
                .child(div().flex_none().text_size(px(11. * k)).text_color(tone).child(why))
                .children(mark)
                .child(div().w(px(28.)).flex_none().flex().justify_end().text_size(px(11. * k)).font_family(crate::prism::num_font(ui)).text_color(tone).child(age)),
        );
    }
    if n > 4 {
        area = area.child(
            div().h(px(ui.h(24.))).mx(px(inset(ui))).pl(px(needs_text_x(ui))).flex().items_center().text_size(px(11.5 * k)).text_color(ui.text_tertiary).child(format!("+{} more · ⌘J walks them", n - 4)),
        );
    }
    Some(area.into_any_element())
}

/// A group header being dragged to a new place.
#[derive(Clone)]
pub struct GroupDrag(pub std::path::PathBuf);

/// A tab being dragged to another group (by tab id).
#[derive(Clone)]
pub struct TabDrag(pub String);

/// What follows the pointer while dragging a group: its name, lifted.
pub struct GroupGhost {
    label: SharedString,
    ui: UiColors,
}

impl gpui::Render for GroupGhost {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let ui = self.ui;
        div()
            .h(px(26.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(ui.r(6.))
            .bg(ui.bg_raised)
            .border_1()
            .border_color(ui.border)
            .shadow_lg()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ui.text_primary)
            .child(self.label.clone())
            // A closed hand while a row or group is held, wherever the pointer goes.
            .child(gpui::canvas(|_, _, _| (), |_, _, window, _| window.set_window_cursor_style(gpui::CursorStyle::ClosedHand)).absolute().size_0())
    }
}
