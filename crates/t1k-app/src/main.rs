//! T1K: agent-first terminal.

mod actions;
mod history;
mod daemon_start;
mod tab_search;
mod demo;
mod design_note;
mod watchdog;
mod spin;
mod import;
mod import_ui;
mod match_term;
mod drop;
mod restore;
mod round_icons;
mod session_color;
mod match_ui;
mod fonts;
mod fonts_ui;
mod agent_setup;
mod app_icon;
mod brand;
mod bug_report;
mod cli;
mod broadcast;
mod config;
mod context_ui;
mod input;
mod links;
mod markdown;
mod menus;
mod outputs_panel;
mod pr_list;
mod overlay;
mod overview;
mod palette;
mod platform;
mod quick;
mod triggers;
mod trigger_ui;
mod groups;
mod helper;
mod helper_cli;
mod close;
mod power;
mod prism;
mod github;
mod group_icons;
mod custom_icon;
mod icon_crop;
mod quit;
mod icons;
mod outline;
mod rail;
mod secure_input;
mod scroll_bar;
mod reminders;
mod usage;
mod session;
mod settings;
mod setup;
mod shell;
mod split;
mod strip;
mod sidebar;
mod sound;
mod permissions;
mod access_ui;
mod title;
mod keymap;
mod telemetry;
mod theme_picker;
mod tooltip;
mod update_ui;
mod updater;
mod viewer;
mod windows;
mod workspace;

use gpui::{App, Application};

use actions::*;
use workspace::Workspace;

/// Hold `app.lock` in the support folder for as long as this process runs (the system drops
/// it when the process ends, however it ends). False when another T1K holds it.
fn single_instance() -> bool {
    use std::os::fd::AsRawFd;
    let Some(dir) = session::support_dir() else { return true };
    let _ = std::fs::create_dir_all(&dir);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("app.lock")) else { return true };
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return std::io::Error::last_os_error().raw_os_error() != Some(libc::EWOULDBLOCK);
    }
    // Who holds it, so a second launch can bring this one forward.
    let _ = f.set_len(0);
    let _ = std::io::Write::write_all(&mut &f, std::process::id().to_string().as_bytes());
    std::mem::forget(f);
    true
}

/// Bring forward the T1K that holds `app.lock` (that process only, never another copy).
fn activate_running() {
    use objc::{class, msg_send, sel, sel_impl};
    let Some(pid) = session::support_dir().and_then(|d| std::fs::read_to_string(d.join("app.lock")).ok()).and_then(|s| s.trim().parse::<i32>().ok()) else { return };
    unsafe {
        let app: cocoa::base::id = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
        if app != cocoa::base::nil {
            // NSApplicationActivateAllWindows
            let _: bool = msg_send![app, activateWithOptions: 1u64];
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if cli::run(&args) {
        return;
    }
    if args.iter().skip(1).any(|a| matches!(a.as_str(), "--version" | "-v" | "-V" | "version")) {
        println!("T1K {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // One T1K per profile. A second one would attach to the same shells in the session daemon,
    // which hands each shell to the newest app; the first then saw every shell end and closed
    // all its tabs. Bring the running one forward instead.
    if !demo::on() && !single_instance() {
        eprintln!("T1K is already running.");
        activate_running();
        return;
    }
    // Crash reports: only builds with a DSN, and only while privacy.crash_reports is on.
    let _sentry = telemetry::init(config::load().privacy.crash_reports);
    // Debug aid: T1K_DEBUG_CRASH=error sends a test error report, =panic crashes on purpose.
    match std::env::var("T1K_DEBUG_CRASH").as_deref() {
        Ok("error") => log::error!("test error report from {}", std::env::var("HOME").unwrap_or_default()),
        Ok("panic") => panic!("test panic in `private text`"),
        _ => {}
    }
    session::mark_running();
    let app = Application::new().with_assets(round_icons::Assets);
    // Clicking the Dock icon brings forward the window holding the tab that has waited longest
    // (canvas v3-aq); macOS has already brought the app forward.
    app.on_reopen(|cx| {
        if let Some((_, window, wait)) = windows::queue().into_iter().next() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |ws, window, cx| {
                    window.activate_window();
                    if let Some(ix) = ws.tabs.iter().position(|t| t.id == wait.tab) {
                        ws.jump_to_pane(ix, wait.pane, window, cx);
                    }
                });
            });
        }
    });
    app.run(|cx: &mut App| {
        keymap::install(cx, &if demo::on() { Default::default() } else { config::load().keys });
        // Deferred: ⌘Q from the keyboard dispatches while GPUI has the window checked out for
        // the key event, so updating it here fails and the app used to quit without asking.
        cx.on_action(|_: &Quit, cx| cx.defer(quit_or_ask));
        fn quit_or_ask(cx: &mut App) {
            let front = cx.active_window().or_else(|| cx.windows().first().copied()).and_then(|w| w.downcast::<Workspace>());
            // With an update waiting, ⌘Q asks once (it installs as T1K quits).
            if Workspace::should_confirm_quit() {
                if let Some(w) = front {
                    if w.update(cx, |ws, window, cx| ws.open_overlay(overlay::Overlay::QuitUpdate, window, cx)).is_ok() {
                        return;
                    }
                }
            }
            // Programs still running: each window asks first, then closes them gently.
            windows::quit_cancelled();
            windows::quit_next(None, cx);
        }
        cx.on_action(|_: &OpenRepo, cx| cx.open_url(brand::REPO));
        cx.on_action(|_: &RestartApp, cx| cx.defer(windows::restart));
        // Remove this process's hook socket on the way out.
        cx.on_app_quit(|_| async {
            if let Some(d) = session::support_dir() {
                let _ = std::fs::remove_file(t1k_agent::server::socket_path(&d));
            }
            secure_input::release();
        })
        .detach();
        // Before the menu is built, so its Secure Keyboard Entry item reads right.
        secure_input::apply(config::load().terminal.secure_input, false);
        menus::install(cx);
        platform::init_notifications();
        permissions::refresh();
        platform::guard_terminate();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                crate::platform::quit(cx);
            }
        })
        .detach();

        // Quick terminal: its shortcut works in every app. A Carbon hot key only sets a flag,
        // so a light loop turns presses into toggles.
        quick::configure(&config::load().quick, cx);
        // Freezes and long busy spells leave a report in ~/Library/Logs/T1K.
        watchdog::start(cx);
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
            if platform::take_hotkey() && cx.update(quick::toggle).is_err() {
                break;
            }
        })
        .detach();
        if let Ok(spec) = std::env::var("T1K_DEBUG_QUICK") {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(2500)).await;
                let _ = cx.update(|cx| quick::debug_show(&spec, cx));
            })
            .detach();
        }
        // Screenshots while you keep working: open behind other windows, without taking focus.
        let background = std::env::var_os("T1K_DEBUG_BACKGROUND").is_some();
        // One window per saved window (canvas v3-aq); the first holds the rest.
        let mut first = if demo::on() { session::Session::default() } else { session::load() };
        let rest = std::mem::take(&mut first.windows);
        for saved in std::iter::once(first).chain(rest) {
            windows::open(saved, None, !background, cx);
        }
        if cx.windows().is_empty() {
            panic!("open window");
        }
        if !background {
            cx.activate(true);
        }
        // Debug aid: T1K_DEBUG_RESTART=restart|quit runs Restart T1K / ⌘Q 4 s after launch.
        if let Ok(what) = std::env::var("T1K_DEBUG_RESTART") {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                let _ = cx.update(|cx| match what.as_str() {
                    "quit" => cx.dispatch_action(&Quit),
                    _ => windows::restart(cx),
                });
            })
            .detach();
        }
        // Once every window has its tabs, the daemon ends shells no tab claims any more.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
            let _ = cx.update(windows::prune_daemon);
        })
        .detach();
    });
}
