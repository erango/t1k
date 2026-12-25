//! Save and restore the open tabs (and appearance choices until config.toml lands).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct SavedTab {
    /// The tab's id, so a relaunch finds its shell still running in the session daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub cwd: Option<PathBuf>,
    #[serde(default)]
    pub manual_title: Option<String>,
    /// Reminder time, unix seconds.
    #[serde(default)]
    pub reminder_at: Option<u64>,
    /// Last Claude session in this tab, for "Resume Claude session" after a restart.
    #[serde(default)]
    pub last_session: Option<String>,
    /// Group the user moved this tab to (it stays there whatever its folder).
    #[serde(default)]
    pub pinned_group: Option<PathBuf>,
    /// Pinned to the top of the Active only sidebar: when, as a sort key (canvas v3-bk).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<u64>,
    /// Split pane: its folder and whether it sits below the main pane.
    #[serde(default)]
    pub split: Option<(Option<PathBuf>, bool)>,
    /// Helper panes and their layout (canvas v3-ap); replaces `split`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panes: Option<crate::split::SavedPanes>,
    /// Name of this tab's saved scrollback in `scrollback/`, written at quit.
    #[serde(default)]
    pub scrollback: Option<String>,
    /// A Claude session was still running in this tab when T1K quit.
    #[serde(default)]
    pub agent_live: bool,
    /// Finished while you were elsewhere and not looked at yet.
    #[serde(default)]
    pub unread: bool,
    /// Icon chosen for this tab (a plain string in older sessions: an emoji).
    #[serde(default)]
    pub icon: Option<crate::custom_icon::Icon>,
    /// Where an imported tab came from ("Warp ttys004").
    #[serde(default)]
    pub origin: Option<String>,
    /// Typed in it but not sent when T1K quit; typed back once it's ready again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// When the tab's state last changed, unix seconds (for "Last updated" sorting).
    #[serde(default)]
    pub updated: Option<u64>,
}

/// A Claude session that no tab holds any more (tab closed, or replaced by a newer session).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Recent {
    pub group: PathBuf,
    pub cwd: PathBuf,
    pub session_id: String,
    pub title: String,
    /// Unix seconds.
    pub ended_at: u64,
    /// The tab's rename, so it comes back with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_title: Option<String>,
    /// Saved since renames were kept here; older entries only have `title`.
    #[serde(default)]
    pub named: bool,
}

/// Newest 6 per group, nothing older than 14 days, one entry per session.
pub fn prune_recent(v: &mut Vec<Recent>, now: u64) {
    v.sort_by(|a, b| b.ended_at.cmp(&a.ended_at));
    let mut seen = std::collections::HashSet::new();
    let mut per_group: std::collections::HashMap<PathBuf, usize> = std::collections::HashMap::new();
    v.retain(|r| {
        let n = per_group.entry(r.group.clone()).or_default();
        let keep = now.saturating_sub(r.ended_at) < 14 * 86400 && seen.insert(r.session_id.clone()) && *n < 6;
        if keep {
            *n += 1;
        }
        keep
    });
}

/// How many visited tabs ⌘[ remembers.
pub const NAV_LIMIT: usize = 100;

/// Visited tabs worth keeping across a restart: the ones still open, without repeats in a
/// row, the latest `NAV_LIMIT`.
pub fn nav_trail(visited: &[String], open: impl Fn(&str) -> bool) -> Vec<String> {
    let mut v: Vec<String> = visited.iter().filter(|id| open(id)).cloned().collect();
    v.dedup();
    v.split_off(v.len().saturating_sub(NAV_LIMIT))
}

/// Window frame from the last run, in screen points.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// "windowed", "maximized" or "fullscreen".
    #[serde(default)]
    pub state: WindowState,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum WindowState {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    /// Tabs in other terminals already offered for import ("Warp ttys004").
    #[serde(default)]
    pub import_seen: Vec<String>,
    /// Last import: (tabs, unix time).
    #[serde(default)]
    pub import_last: Option<(usize, i64)>,
    /// "Look like Warp?" was answered (matched or Not now): it isn't offered again.
    #[serde(default)]
    pub match_offered: bool,
    /// "Set up T1K": the last step finished (0 once started, 7 when done or skipped). None:
    /// never opened.
    #[serde(default)]
    pub setup_step: Option<u8>,
    #[serde(default)]
    pub active: usize,
    /// Tabs visited before this one and, after going back, the ones ahead (⌘[ / ⌘]): tab ids,
    /// the next to go to last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nav_back: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nav_forward: Vec<String>,
    #[serde(default)]
    pub collapsed: Vec<PathBuf>,
    #[serde(default)]
    pub group_names: Vec<(PathBuf, String)>,
    #[serde(default)]
    pub sidebar_open: Option<bool>,
    #[serde(default)]
    pub outputs_open: bool,
    /// The right-hand panel's width, when widened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_width: Option<f32>,
    /// Outputs sections folded to their heading (canvas v3-bd), by section label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs_folded: Vec<String>,
    /// The quick terminal's first-run hint was answered (canvas v3-ay).
    #[serde(default)]
    pub quick_hint_done: bool,
    /// The "New design: Prism" card: 0 not answered, 1 trying Prism, 2 done.
    #[serde(default)]
    pub design_note: u8,
    /// The "Notifications are off" card (canvas v3-bc): snoozed until (unix secs), or never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notif_card_snooze: Option<u64>,
    #[serde(default)]
    pub notif_card_never: bool,
    /// A window opened to take a tab moved out of another: it starts with no tab of its own.
    #[serde(skip)]
    pub adopt: bool,
    /// The other windows (canvas v3-aq): this session is the first window's, and each of
    /// these is another window's own tabs, groups and frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<Session>,
    /// The panel is on its Context tab (canvas v3-au).
    #[serde(default)]
    pub panel_context: bool,
    /// Context sections flipped from their default open or closed state.
    #[serde(default)]
    pub context_toggled: Vec<String>,
    #[serde(default)]
    pub appearance: Option<String>,
    #[serde(default)]
    pub theme_dark: Option<String>,
    #[serde(default)]
    pub theme_light: Option<String>,
    #[serde(default)]
    pub recent: Vec<Recent>,
    #[serde(default)]
    pub window: Option<SavedWindow>,
    /// The first-launch welcome has been shown.
    #[serde(default)]
    pub welcomed: bool,
    /// Group color: index 1-6 into the theme's ANSI colors.
    #[serde(default)]
    pub group_colors: Vec<(PathBuf, u8)>,
    #[serde(default)]
    pub group_sort: Vec<(PathBuf, GroupSort)>,
    /// Sidebar order of groups (fixed; changed only by hand). Groups not listed go last.
    #[serde(default)]
    pub group_order: Vec<PathBuf>,
    #[serde(default)]
    pub group_icons: Vec<(PathBuf, crate::custom_icon::Icon)>,
    /// Icon suggestions per group, worked out ahead of time (helper or keywords).
    // Renamed from `icon_suggestions` when local suggestions improved, so they're redone.
    #[serde(default, rename = "icon_suggestions_v2")]
    pub icon_suggestions: Vec<(PathBuf, Vec<String>)>,
    /// Last reported plan usage limits per agent id, so the meter shows (as stale) after a restart.
    #[serde(default)]
    pub usage: Vec<(String, t1k_agent::statusline::Usage)>,
}

/// How tabs are ordered within a group.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum GroupSort {
    /// Most recently changed state first (a turn started or ended, it asked for you).
    #[default]
    Updated,
    /// Needs-you first, then unread, working, the rest.
    Attention,
    /// Most recently used first.
    Activity,
    /// Where you put them: in the order opened until you drag a row (saved as "opened"
    /// before rows could be dragged).
    #[serde(alias = "opened")]
    Manual,
}

pub fn support_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/t1k"))
}

fn path() -> Option<PathBuf> {
    Some(support_dir()?.join("session.json"))
}

pub fn load() -> Session {
    path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(s: &Session) {
    let Some(p) = path() else { return };
    let Ok(json) = serde_json::to_vec_pretty(s) else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Write then rename, so a crash mid-write never leaves a truncated file.
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(tmp, p);
    }
}

/// Whether the last run ended without quitting (crash, force quit, power loss), read once at
/// launch from a marker that lives while T1K runs and goes away when it quits.
static UNCLEAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn marker() -> Option<PathBuf> {
    Some(support_dir()?.join("running"))
}

/// At launch: note whether the last run quit cleanly, then mark this one as running.
pub fn mark_running() {
    let Some(m) = marker() else { return };
    let _ = UNCLEAN.set(m.exists());
    let _ = std::fs::create_dir_all(m.parent().unwrap_or(&m));
    let _ = std::fs::write(&m, std::process::id().to_string());
}

/// T1K is quitting on purpose.
pub fn mark_quit() {
    if let Some(m) = marker() {
        let _ = std::fs::remove_file(m);
    }
}

pub fn last_run_crashed() -> bool {
    UNCLEAN.get().copied().unwrap_or(false)
}

/// Find a Claude session's transcript: ~/.claude/projects/<any>/<session_id>.jsonl.
pub fn find_transcript(session_id: &str) -> Option<PathBuf> {
    if session_id.is_empty() || session_id.contains('/') {
        return None;
    }
    let projects = PathBuf::from(std::env::var_os("HOME")?).join(".claude/projects");
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(projects).ok()?.flatten().map(|d| d.path().join(&name)).find(|p| p.is_file())
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    fn r(g: &str, id: &str, at: u64) -> Recent {
        Recent { group: g.into(), cwd: g.into(), session_id: id.into(), title: id.into(), ended_at: at, manual_title: None, named: true }
    }

    #[test]
    fn prune_keeps_newest_per_group() {
        let now = 100 * 86400;
        let mut v: Vec<Recent> = (0..8).map(|i| r("/a", &format!("s{i}"), now - i * 60)).collect();
        v.push(r("/b", "old", now - 15 * 86400));
        v.push(r("/b", "s0", now - 30)); // duplicate id
        prune_recent(&mut v, now);
        assert_eq!(v.iter().filter(|x| x.group == PathBuf::from("/a")).count(), 6);
        assert!(!v.iter().any(|x| x.session_id == "old"));
        assert_eq!(v.iter().filter(|x| x.session_id == "s0").count(), 1);
    }

    #[test]
    fn nav_trail_keeps_the_latest_open_tabs() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(nav_trail(&ids(&["a", "closed", "a", "b", "a"]), |id| id != "closed"), ids(&["a", "b", "a"]));
        let long: Vec<String> = (0..250).map(|n| n.to_string()).collect();
        let kept = nav_trail(&long, |_| true);
        assert_eq!((kept.len(), kept.last().unwrap().as_str()), (NAV_LIMIT, "249"));
        // Sessions from before this was saved.
        let s: Session = serde_json::from_str(r#"{"tabs":[]}"#).unwrap();
        assert!(s.nav_back.is_empty() && s.nav_forward.is_empty());
    }

    #[test]
    fn reads_old_emoji_icons_and_writes_tagged_ones() {
        use crate::custom_icon::Icon;
        let old = r#"{"tabs":[{"cwd":"/a","icon":"🦀"}],"group_icons":[["/a","🐳"]]}"#;
        let s: Session = serde_json::from_str(old).unwrap();
        assert_eq!(s.tabs[0].icon, Some(Icon::Emoji("🦀".into())));
        assert_eq!(s.group_icons[0].1, Icon::Emoji("🐳".into()));
        let mut s = s;
        s.tabs[0].icon = Some(Icon::App("com.figma.Desktop".into()));
        s.group_icons[0].1 = Icon::Image("0".repeat(64));
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""icon":{"kind":"app","value":"com.figma.Desktop"}"#));
        let back: Session = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs[0].icon, s.tabs[0].icon);
        assert_eq!(back.group_icons, s.group_icons);
    }
}
