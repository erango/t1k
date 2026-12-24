//! Terminal model: owns the pty, the alacritty `Term` grid, and the reader thread.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event as AlacEvent, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{test::TermSize, Config, Term, TermMode};
use alacritty_terminal::tty;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

/// Forwards alacritty events from the pty thread to the UI thread.
#[derive(Clone)]
pub struct Listener(UnboundedSender<AlacEvent>);

impl EventListener for Listener {
    fn send_event(&self, event: AlacEvent) {
        let _ = self.0.unbounded_send(event);
    }
}

/// Grid geometry in cells plus cell size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub cols: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl GridSize {
    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.rows as u16,
            num_cols: self.cols as u16,
            cell_width: self.cell_width as u16,
            cell_height: self.cell_height as u16,
        }
    }
}

pub struct SpawnOptions {
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
    pub tab_id: String,
    /// Start with the cursor on the bottom row, so the first prompt sits at the bottom of the
    /// pane ("prompt gravity: bottom").
    pub start_at_bottom: bool,
    /// Scrollback saved from the last run (`Terminal::snapshot`), replayed before the shell
    /// prints anything.
    pub restore: Option<Vec<u8>>,
    /// Run this (program, then arguments) instead of the login shell. Demo mode runs a silent
    /// placeholder, so the screen holds only what it feeds in.
    pub command: Option<Vec<String>>,
    /// Answer the kitty keyboard protocol's query and honor its modes.
    pub kitty_keyboard: bool,
    /// Run the shell in the session daemon, so it outlives this app. None runs it here.
    pub daemon: Option<Arc<crate::remote::Daemon>>,
}

pub struct Terminal {
    pub term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    pub size: GridSize,
    pub title: Option<String>,
    pub exited: bool,
    /// Picked up still running from the session daemon, rather than started now.
    pub resumed: bool,
    /// Master side of the pty (owned by the event loop, or `_master` for a daemon's tab).
    pty_fd: RawFd,
    _master: Option<std::os::fd::OwnedFd>,
    /// For a daemon's tab: set to leave it running when this terminal goes (`detach`).
    keep: Option<Arc<std::sync::atomic::AtomicBool>>,
    shell_pid: i32,
    /// Prompt gravity: bottom (blank rows under the cursor are hidden, see `gravity_shift`).
    pub bottom_gravity: bool,
    /// Rows the last frame was shifted down by, so mouse rows map to the same grid lines.
    pub shift: std::sync::atomic::AtomicUsize,
    /// Notifications programs asked for (OSC 9 / 777), waiting for the view to pass them on.
    notices: Arc<std::sync::Mutex<Vec<crate::notify_scan::Notice>>>,
    /// Exit statuses of commands that finished (shell integration's OSC 133;D).
    exits: Arc<std::sync::Mutex<Vec<i32>>>,
    /// New output lines, while triggers watch this terminal.
    tap: Arc<crate::notify_scan::LineTap>,
    started: std::time::Instant,
}

/// With prompt gravity at the bottom, blank rows under the cursor are hidden by showing that
/// many earlier lines at the top instead. A TUI that shrinks its live region (Claude Code after a
/// tall permission prompt is answered) erases lines and leaves the screen's bottom empty, which
/// otherwise stays empty until more output scrolls it. Only on the main screen, and never more
/// than the history there is. Scrolled back, the shift still applies (capped by the history
/// left above), so scrolling moves on from what was shown instead of first jumping to the
/// blank rows.
pub fn gravity_shift<T: EventListener>(term: &Term<T>) -> usize {
    use alacritty_terminal::grid::Dimensions;
    gravity_hidden(term).min(term.grid().history_size().saturating_sub(term.grid().display_offset()))
}

/// The blank rows under the cursor that gravity hides at the bottom (at most the history), so
/// the scrollbar can leave them out.
pub fn gravity_hidden<T: EventListener>(term: &Term<T>) -> usize {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return 0;
    }
    let grid = term.grid();
    let cursor = grid.cursor.point.line.0;
    let cols = term.columns();
    let mut blank = 0;
    let mut line = term.screen_lines() as i32 - 1;
    while line > cursor {
        let row = &grid[Line(line)];
        if (0..cols).any(|c| !matches!(row[Column(c)].c, ' ' | '\0')) {
            break;
        }
        blank += 1;
        line -= 1;
    }
    // A clear (Ctrl-L keeps scrollback) leaves the prompt at the top of an empty screen: leave
    // it be. A TUI that redrew a short screen from the top (Claude Code after compacting) has
    // its cursor further down, and gets the history shown above it like any other gap.
    if blank * 2 > term.screen_lines() && cursor < 3 {
        return 0;
    }
    blank.min(grid.history_size())
}

/// The user's shell as a login session, without the "Last login" banner.
///
/// Mirrors alacritty's macOS default (`login -flp user zsh -fc 'exec -a -<shell> <shell>'`) but
/// always passes `-q`, as Ghostty and Terminal.app do. `-q` also hides the `tty??` that `login`
/// prints when the pty isn't in utmp.
pub(crate) fn login_shell() -> Option<tty::Shell> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let user = std::env::var("USER").ok()?;
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let name = shell.rsplit('/').next().unwrap_or("zsh").to_string();
    let exec = format!("exec -a -{name} {shell}");
    Some(tty::Shell::new(
        "/usr/bin/login".into(),
        vec!["-qflp".into(), user, "/bin/zsh".into(), "-fc".into(), exec],
    ))
}

/// What a new grid starts with: blank lines for prompt gravity at the bottom, and the
/// scrollback saved from the last run.
fn start<T: EventListener>(term: &mut Term<T>, at_bottom: bool, restore: Option<&[u8]>) {
    if at_bottom {
        // Feed blank lines before the shell prints anything: the cursor reaches the last row
        // and the rest scroll into history, so when the pane grows to its real height the
        // resize pulls those blanks back down and the cursor stays on the bottom row.
        use alacritty_terminal::vte::ansi::Handler;
        for _ in 0..400 {
            term.linefeed();
        }
    }
    if let Some(bytes) = restore {
        let mut p: alacritty_terminal::vte::ansi::Processor<alacritty_terminal::vte::ansi::StdSyncHandler> = Default::default();
        p.advance(term, bytes);
    }
}

impl Terminal {
    /// Leave the shell running in the session daemon when this terminal goes (Restart T1K,
    /// updates). No-op for a shell this process runs itself.
    pub fn detach(&self) {
        if let Some(k) = &self.keep {
            k.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The shell runs in the session daemon.
    pub fn in_daemon(&self) -> bool {
        self.keep.is_some()
    }

    /// Spawn the user's login shell in a new pty. Returns the terminal and the event stream.
    pub fn spawn(opts: SpawnOptions) -> anyhow::Result<(Self, UnboundedReceiver<AlacEvent>)> {
        let size = GridSize { cols: 80, rows: 24, cell_width: 8.0, cell_height: 16.0 };
        let (tx, rx) = unbounded();
        let listener = Listener(tx);

        let mut env = opts.env;
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "t1k".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());
        let tab_id = opts.tab_id;
        env.insert("T1K_TAB_ID".into(), tab_id.clone());

        let config = Config { scrolling_history: 10_000, kitty_keyboard: opts.kitty_keyboard, ..Config::default() };
        let restore = opts.restore.filter(|b| !b.is_empty());

        // Programs' own notifications (OSC 9 / 777) arrive through the event channel, then a
        // Wakeup so the view looks at them now.
        let notices = Arc::new(std::sync::Mutex::new(Vec::new()));
        let exits = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink: Arc<dyn Fn(crate::notify_scan::Seen) + Send + Sync> = {
            let (notices, exits, listener) = (notices.clone(), exits.clone(), listener.clone());
            Arc::new(move |s| {
                match s {
                    crate::notify_scan::Seen::Notice(n) => notices.lock().unwrap().push(n),
                    crate::notify_scan::Seen::Exit(c) => exits.lock().unwrap().push(c),
                }
                listener.send_event(AlacEvent::Wakeup);
            })
        };
        let tap = Arc::new(crate::notify_scan::LineTap::default());
        let bottom_gravity = opts.start_at_bottom;

        if let Some(daemon) = opts.daemon.clone() {
            // The daemon has launchd's environment, not the app's, so the shell's comes along whole.
            let mut full: HashMap<String, String> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
            full.extend(env.clone());
            let spawn = crate::daemon::Spawn {
                cwd: opts.working_directory.clone(),
                env: full,
                command: opts.command.clone(),
                start_at_bottom: opts.start_at_bottom,
                restore: restore.as_ref().map(|r| String::from_utf8_lossy(r).into_owned()),
                kitty_keyboard: opts.kitty_keyboard,
            };
            let want = crate::daemon::Size { cols: size.cols as u16, rows: size.rows as u16, cell_width: size.cell_width as u16, cell_height: size.cell_height as u16 };
            // If the daemon can't take the tab (an older one with a smaller request limit, say),
            // run its shell in the app rather than failing to open it.
            match daemon.open(&tab_id, want, spawn) {
                Err(e) => log::warn!("session daemon couldn't open a tab ({e}); its shell runs in the app"),
                Ok((reply, master, stream)) => {
                    // A tab that was already running comes with its own size; the daemon's copy of it
                    // arrives first on the connection and needs a grid that size to land right.
                    let size = match reply.size.filter(|_| !reply.new) {
                        Some(s) => GridSize { cols: s.cols as usize, rows: s.rows as usize, cell_width: s.cell_width as f32, cell_height: s.cell_height as f32 },
                        None => size,
                    };
                    let mut term = Term::new(config, &TermSize::new(size.cols, size.rows), listener.clone());
                    if reply.new {
                        start(&mut term, opts.start_at_bottom, restore.as_deref());
                    }
                    let term = Arc::new(FairMutex::new(term));
                    let (pty, reader) = crate::remote::RemotePty::new(daemon, tab_id, stream)?;
                    let keep = pty.keep.clone();
                    let pty = crate::notify_scan::ScanPty::new(pty, Box::new(reader), sink, tap.clone())?;
                    let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
                    let notifier = Notifier(event_loop.channel());
                    event_loop.spawn();
                    let pty_fd = master.as_raw_fd();
                    return Ok((Self { term, notifier, size, title: None, exited: false, resumed: !reply.new, pty_fd, _master: Some(master), keep: Some(keep), shell_pid: reply.pid, bottom_gravity, shift: Default::default(), notices, exits, tap, started: std::time::Instant::now() }, rx));
                }
            }
        }

        let pty_opts = tty::Options {
            shell: match opts.command {
                Some(c) if !c.is_empty() => Some(tty::Shell::new(c[0].clone(), c[1..].to_vec())),
                _ => login_shell(),
            },
            working_directory: opts.working_directory,
            drain_on_exit: true,
            env,
        };
        let pty = tty::new(&pty_opts, size.window_size(), 0)?;
        let pty_fd = pty.file().as_raw_fd();
        let shell_pid = pty.child().id() as i32;

        // kitty_keyboard: answer CSI ? u and track the modes programs push (input.rs encodes).
        let mut term = Term::new(config, &TermSize::new(size.cols, size.rows), listener.clone());
        start(&mut term, opts.start_at_bottom, restore.as_deref());
        let term = Arc::new(FairMutex::new(term));

        let file = Box::new(pty.file().try_clone()?);
        let pty = crate::notify_scan::ScanPty::new(pty, file, sink, tap.clone())?;
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        Ok((Self { term, notifier, size, title: None, exited: false, resumed: false, pty_fd, _master: None, keep: None, shell_pid, bottom_gravity, shift: Default::default(), notices, exits, tap, started: std::time::Instant::now() }, rx))
    }

    /// Exit statuses of commands that finished since the last call.
    pub fn take_exits(&self) -> Vec<i32> {
        std::mem::take(&mut *self.exits.lock().unwrap())
    }

    /// Start or stop collecting new output lines (triggers).
    pub fn watch_lines(&self, on: bool) {
        if self.tap.wanted.swap(on, std::sync::atomic::Ordering::Relaxed) && !on {
            self.tap.lines.lock().unwrap().clear();
        }
    }

    /// A shell picked up still running first sends its whole history again. That isn't new
    /// output, and it takes a moment to arrive.
    pub fn replaying(&self) -> bool {
        self.resumed && self.started.elapsed() < std::time::Duration::from_secs(3)
    }

    /// Goes up whenever the program prints something.
    pub fn output_count(&self) -> u64 {
        self.tap.reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Output lines that arrived since the last call (plain text, oldest first).
    pub fn take_lines(&self) -> Vec<String> {
        self.tap.lines.lock().unwrap().drain(..).collect()
    }

    /// Notifications that arrived since the last call.
    pub fn take_notices(&self) -> Vec<crate::notify_scan::Notice> {
        std::mem::take(&mut *self.notices.lock().unwrap())
    }

    /// Process bytes as if the program had printed them (demo screens).
    pub fn feed(&self, bytes: &[u8]) {
        let mut p: alacritty_terminal::vte::ansi::Processor<alacritty_terminal::vte::ansi::StdSyncHandler> = Default::default();
        p.advance(&mut *self.term.lock(), bytes);
    }

    /// Hang up the foreground program, as closing a terminal window does (SIGHUP to its
    /// process group). Never the shell's own group.
    pub fn hangup_foreground(&self) {
        let pgid = unsafe { libc::tcgetpgrp(self.pty_fd) };
        if pgid > 0 && pgid != self.shell_pid && unsafe { libc::getpgid(self.shell_pid) } != pgid {
            unsafe { libc::killpg(pgid, libc::SIGHUP) };
        }
    }

    /// The foreground program's command line and when it started (quit dialog).
    pub fn foreground_command(&self) -> Option<(String, Option<std::time::SystemTime>)> {
        let pid = self.foreground_pid();
        Some((crate::process::command(pid)?, crate::process::started(pid)))
    }

    /// Force the foreground program to stop (SIGKILL to its process group), never the shell.
    pub fn kill_foreground(&self) {
        let pgid = unsafe { libc::tcgetpgrp(self.pty_fd) };
        if pgid > 0 && pgid != self.shell_pid && unsafe { libc::getpgid(self.shell_pid) } != pgid {
            unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
    }

    /// Pid of the foreground process (falls back to the shell).
    pub fn foreground_pid(&self) -> i32 {
        crate::process::foreground_pid(self.pty_fd).unwrap_or(self.shell_pid)
    }

    /// Working directory of the foreground process, else of the shell.
    pub fn cwd(&self) -> Option<PathBuf> {
        crate::process::cwd(self.foreground_pid()).or_else(|| crate::process::cwd(self.shell_pid))
    }

    /// Name of the foreground process ("zsh", "claude", "nvim").
    pub fn foreground_name(&self) -> Option<String> {
        if self.exited {
            return None;
        }
        crate::process::name(self.foreground_pid())
    }

    /// A password prompt: the line discipline still collects a line but echoes nothing
    /// (sudo, ssh, read -s). Full-screen programs turn both off and aren't one.
    pub fn password_prompt(&self) -> bool {
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(self.pty_fd, &mut t) } != 0 {
            return false;
        }
        t.c_lflag & libc::ICANON != 0 && t.c_lflag & libc::ECHO == 0
    }

    pub fn write(&self, bytes: impl Into<std::borrow::Cow<'static, [u8]>>) {
        self.notifier.notify(bytes);
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn resize(&mut self, size: GridSize) {
        if size == self.size || size.cols == 0 || size.rows == 0 {
            return;
        }
        self.size = size;
        self.term.lock().resize(TermSize::new(size.cols, size.rows));
        self.notifier.on_resize(size.window_size());
    }

    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_bottom(&self) {
        self.term.lock().scroll_display(Scroll::Bottom);
    }

    /// Paste text, honoring bracketed paste mode.
    pub fn paste(&self, text: &str) {
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        // Normalize newlines to carriage returns, as terminals expect.
        let body = text.replace("\r\n", "\r").replace('\n', "\r");
        let data = if bracketed {
            let clean = body.replace('\x1b', "");
            format!("\x1b[200~{clean}\x1b[201~")
        } else {
            body
        };
        self.scroll_to_bottom();
        self.write(data.into_bytes());
    }

    /// Report focus change to programs that asked for it (DECSET 1004).
    /// Claude Code uses this to know the user is away and to write `away_summary` recaps.
    pub fn set_focused(&self, focused: bool) {
        let mut term = self.term.lock();
        term.is_focused = focused;
        let wants = term.mode().contains(TermMode::FOCUS_IN_OUT);
        drop(term);
        if wants {
            self.write(if focused { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
        }
    }

    /// Convert a viewport cell (col, row) into a grid point accounting for scrollback.
    pub fn grid_point(&self, col: usize, row: usize) -> GridPoint {
        let term = self.term.lock();
        let offset = term.grid().display_offset() as i32 + self.shift.load(std::sync::atomic::Ordering::Relaxed) as i32;
        let col = col.min(term.columns().saturating_sub(1));
        GridPoint::new(Line(row as i32 - offset), Column(col))
    }

    pub fn start_selection(&self, col: usize, row: usize, side: Side, ty: SelectionType) {
        let point = self.grid_point(col, row);
        self.term.lock().selection = Some(Selection::new(ty, point, side));
    }

    /// Shift-arrow on a selection (as in macOS text): move its moving end from `head` by a
    /// character (`dx`), a line (`dy`), a word (`word`) or to the line's edge (`edge`).
    /// Returns the new head, or None when there's no selection.
    pub fn extend_selection(&self, head: GridPoint, dx: i32, dy: i32, word: bool, edge: bool) -> Option<GridPoint> {
        use alacritty_terminal::grid::Dimensions;
        let mut term = self.term.lock();
        term.selection.as_ref()?;
        let cols = term.columns() as i32;
        let (top, bottom) = (term.topmost_line().0, term.bottommost_line().0);
        let cell = |term: &Term<Listener>, l: i32, c: i32| term.grid()[Line(l)][Column(c as usize)].c;
        let (mut line, mut col) = (head.line.0, head.column.0 as i32);
        if dy != 0 {
            line = (line + dy).clamp(top, bottom);
        } else if edge {
            col = if dx < 0 { 0 } else { cols - 1 };
        } else if word {
            // Skip spaces, then the word, in the direction of travel.
            let step = |line: &mut i32, col: &mut i32| -> bool {
                *col += dx;
                if *col < 0 {
                    if *line == top { *col = 0; return false; }
                    *line -= 1;
                    *col = cols - 1;
                } else if *col >= cols {
                    if *line == bottom { *col = cols - 1; return false; }
                    *line += 1;
                    *col = 0;
                }
                true
            };
            while cell(&term, line, col).is_whitespace() && step(&mut line, &mut col) {}
            while !cell(&term, line, col).is_whitespace() && step(&mut line, &mut col) {}
        } else {
            col += dx;
            if col < 0 && line > top {
                line -= 1;
                col = cols - 1;
            } else if col >= cols && line < bottom {
                line += 1;
                col = 0;
            }
            col = col.clamp(0, cols - 1);
        }
        let point = GridPoint::new(Line(line), Column(col as usize));
        let side = if dx < 0 || dy < 0 { Side::Left } else { Side::Right };
        if let Some(sel) = term.selection.as_mut() {
            sel.update(point, side);
        }
        term.scroll_to_point(point);
        Some(point)
    }

    pub fn update_selection(&self, col: usize, row: usize, side: Side) {
        let point = self.grid_point(col, row);
        if let Some(sel) = self.term.lock().selection.as_mut() {
            sel.update(point, side);
        }
    }

    /// Select the whole scrollback and screen.
    pub fn select_all(&self) {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Point};
        let mut term = self.term.lock();
        let start = Point::new(term.topmost_line(), Column(0));
        let end = Point::new(term.bottommost_line(), term.last_column());
        let mut sel = Selection::new(SelectionType::Simple, start, Side::Left);
        sel.update(end, Side::Right);
        term.selection = Some(sel);
    }

    /// History and screen as text with colors (SGR), up to the cursor's line and at most
    /// `max_lines` lines, for saving across restarts. Wrapped lines stay joined so the text
    /// reflows to the next window's width. Empty when the screen is an alternate one (vim,
    /// htop), whose contents mean nothing once the program is gone.
    pub fn snapshot(&self, max_lines: usize) -> Vec<u8> {
        // At a shell prompt, stop before it: the next launch prints a fresh one, and saving
        // it would stack one more prompt per restart.
        let idle = self.foreground_name().is_none_or(|n| SHELLS.contains(&n.trim_start_matches('-')));
        let term = self.term.lock();
        let cut = idle.then(|| {
            let cursor = term.grid().cursor.point.line.0;
            crate::view::prompt_starts(&*term).into_iter().rfind(|&l| l <= cursor).unwrap_or(cursor)
        });
        snapshot_term(&term, max_lines, cut)
    }

    /// The last `n` lines of output, skipping an agent's input box and status line at the
    /// bottom (Claude Code, Codex and others draw a box between two full-width rules, with the
    /// status line under it). Without that, a preview showed only the status line.
    pub fn last_output_lines(&self, n: usize) -> Vec<String> {
        without_agent_chrome(self.last_lines(n + 24), n)
    }

    /// The last `n` non-blank lines of the screen (for previews), oldest first.
    pub fn last_lines(&self, n: usize) -> Vec<String> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line};
        let term = self.term.lock();
        let grid = term.grid();
        let cols = term.columns();
        let mut out = Vec::new();
        let mut line = term.bottommost_line().0;
        let top = term.topmost_line().0.max(-200);
        while line >= top && out.len() < n {
            let row = &grid[Line(line)];
            let text: String = (0..cols).map(|c| row[Column(c)].c).collect::<String>().replace('\0', " ");
            let text = text.trim_end().to_string();
            if !text.trim().is_empty() {
                out.push(text);
            }
            line -= 1;
        }
        out.reverse();
        out
    }

    /// Text typed but not sent: in Claude Code's input box (between its two ─ rules), or on
    /// the shell's command line (under T1K's command mark). None when nothing is typed, or
    /// only a placeholder shows (drawn dim).
    pub fn draft(&self) -> Option<String> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line};
        use alacritty_terminal::term::cell::Flags;
        let term = self.term.lock();
        let grid = term.grid();
        let cols = term.columns();
        let bottom = term.bottommost_line().0;
        let top = (bottom - term.screen_lines() as i32 + 1).max(term.topmost_line().0);
        let text_of = |l: i32| -> String { (0..cols).map(|c| grid[Line(l)][Column(c)].c).collect::<String>().replace('\0', " ").trim_end().to_string() };
        let rule = |l: i32| {
            let t = text_of(l);
            let t = t.trim();
            t.chars().count() >= 20 && t.chars().all(|c| c == '─')
        };
        // Claude's input: the lowest pair of rules on screen, with what's between them.
        let rules: Vec<i32> = (top..=bottom).rev().filter(|&l| rule(l)).take(2).collect();
        if let [low, high] = rules[..] {
            if low - high >= 2 && low - high <= 30 {
                let mut lines = Vec::new();
                let mut dim_only = true;
                for l in high + 1..low {
                    let row = &grid[Line(l)];
                    let mut line = text_of(l);
                    for p in ["> ", "❯ "] {
                        if l == high + 1 && line.trim_start().starts_with(p) {
                            line = line.trim_start()[p.len()..].to_string();
                        }
                    }
                    let line = line.strip_prefix("  ").map(str::to_string).unwrap_or(line);
                    for c in 0..cols {
                        let cell = &row[Column(c)];
                        if !cell.c.is_whitespace() && cell.c != '>' && cell.c != '❯' && cell.c != '\0' && !cell.flags.contains(Flags::DIM) {
                            dim_only = false;
                        }
                    }
                    lines.push(line);
                }
                let text = lines.join("\n").trim().to_string();
                return (!text.is_empty() && !dim_only).then_some(text);
            }
        }
        // A shell: what's under the command mark on the cursor's line.
        let cur = grid.cursor.point.line;
        let row = &grid[cur];
        let typed: String = (0..cols).filter(|&c| row[Column(c)].hyperlink().is_some_and(|h| h.uri() == "t1k://prompt/cmd")).map(|c| row[Column(c)].c).collect::<String>().replace('\0', " ");
        let typed = typed.trim().to_string();
        (!typed.is_empty()).then_some(typed)
    }

    /// The shell is at its prompt, ready for input (T1K's command mark is on the cursor's line).
    pub fn at_prompt(&self) -> bool {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::Column;
        let term = self.term.lock();
        let grid = term.grid();
        let row = &grid[grid.cursor.point.line];
        // An empty command line has no cells under the command mark yet; the prompt's do.
        (0..term.columns()).any(|c| row[Column(c)].hyperlink().is_some_and(|h| h.uri().starts_with("t1k://prompt")))
    }

    /// Claude Code's input box is drawn (its two ─ rules near the bottom): it's ready to type.
    pub fn input_box_shown(&self) -> bool {
        self.last_lines(12).iter().filter(|l| {
            let t = l.trim();
            t.chars().count() >= 20 && t.chars().all(|c| c == '─')
        }).count() >= 2
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    pub fn shutdown(&self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// See `Terminal::snapshot`.
/// The line put under restored scrollback; never saved again.
pub const RESTORED_BANNER: &str = "── restored from the last session ──";

const SHELLS: &[&str] = &["zsh", "bash", "fish", "sh", "login", "nu", "xonsh"];

fn plain(ansi: &str) -> String {
    let mut out = String::new();
    let mut esc = false;
    for c in ansi.chars() {
        match (esc, c) {
            (false, '\x1b') => esc = true,
            (true, c) if c.is_ascii_alphabetic() => esc = false,
            (true, _) => {}
            (false, c) => out.push(c),
        }
    }
    out
}

/// `cut`: a line to stop before (the shell's current prompt), if any.
pub fn snapshot_term<T>(term: &Term<T>, max_lines: usize, cut: Option<i32>) -> Vec<u8> {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::cell::Flags;
    use alacritty_terminal::term::TermMode;
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    use std::fmt::Write;
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return Vec::new();
    }
    let grid = term.grid();
    let cols = term.columns();
    // Down to the last line with text (a TUI's status line can sit below the cursor).
    let blank = |l: i32| (0..cols).all(|c| matches!(grid[Line(l)][Column(c)].c, ' ' | '\0'));
    let mut last = cut.map(|c| c - 1).unwrap_or(term.bottommost_line().0);
    if last < term.topmost_line().0 {
        return Vec::new();
    }
    while last > term.topmost_line().0 && blank(last) {
        last -= 1;
    }
    let first = term.topmost_line().0.max(last - max_lines as i32 + 1);
    let color = |c: Color, fg: bool| -> String {
        let base = if fg { 30 } else { 40 };
        match c {
            Color::Named(n) if (n as usize) < 8 => format!("{}", base + n as usize),
            Color::Named(n) if (n as usize) < 16 => format!("{}", base + 60 + n as usize - 8),
            Color::Named(_) => format!("{}", base + 9),
            Color::Indexed(i) => format!("{};5;{i}", base + 8),
            Color::Spec(rgb) => format!("{};2;{};{};{}", base + 8, rgb.r, rgb.g, rgb.b),
        }
    };
    let mut out = String::new();
    let mut started = false;
    let mut style = None;
    for line in first..=last {
        let row = &grid[Line(line)];
        // Skip blank lines before the first text (prompt gravity pads with them).
        let len = (0..cols).rposition(|c| {
            let cell = &row[Column(c)];
            cell.c != ' ' && cell.c != '\0' || !matches!(cell.bg, Color::Named(NamedColor::Background))
        });
        if !started && len.is_none() {
            continue;
        }
        started = true;
        let wrapped = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        let end = if wrapped { cols } else { len.map_or(0, |l| l + 1) };
        for c in 0..end {
            let cell = &row[Column(c)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let key = (cell.fg, cell.bg, cell.flags & (Flags::BOLD | Flags::ITALIC | Flags::UNDERLINE | Flags::DIM | Flags::INVERSE | Flags::STRIKEOUT));
            if style != Some(key) {
                let mut sgr = String::from("0");
                let f = key.2;
                for (flag, code) in [(Flags::BOLD, "1"), (Flags::DIM, "2"), (Flags::ITALIC, "3"), (Flags::UNDERLINE, "4"), (Flags::INVERSE, "7"), (Flags::STRIKEOUT, "9")] {
                    if f.contains(flag) {
                        sgr.push(';');
                        sgr.push_str(code);
                    }
                }
                if !matches!(cell.fg, Color::Named(NamedColor::Foreground)) {
                    let _ = write!(sgr, ";{}", color(cell.fg, true));
                }
                if !matches!(cell.bg, Color::Named(NamedColor::Background)) {
                    let _ = write!(sgr, ";{}", color(cell.bg, false));
                }
                let _ = write!(out, "\x1b[{sgr}m");
                style = Some(key);
            }
            out.push(if cell.c == '\0' { ' ' } else { cell.c });
            if let Some(extra) = cell.zerowidth() {
                out.extend(extra.iter());
            }
        }
        if !wrapped {
            out.push_str("\x1b[0m\r\n");
            style = None;
        }
    }
    // Drop banners from earlier restores, and the stale prompt saved just above each one
    // by older versions, so restarting never piles them up.
    let prompt = cut.map(|l| {
        let row = &grid[Line(l)];
        (0..cols).map(|c| row[Column(c)].c).collect::<String>().replace('\0', " ").trim().to_string()
    });
    let mut kept: Vec<&str> = Vec::new();
    for line in out.split_inclusive("\r\n") {
        let text = plain(line);
        if text.trim() == RESTORED_BANNER {
            if kept.last().is_some_and(|p| prompt.as_deref().is_some_and(|q| !q.is_empty() && plain(p).trim() == q)) {
                kept.pop();
            }
            continue;
        }
        kept.push(line);
    }
    // Leading blank lines left behind by what was dropped.
    while kept.first().is_some_and(|l| plain(l).trim().is_empty()) {
        kept.remove(0);
    }
    kept.concat().into_bytes()
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    fn term_with(bytes: &[u8], cols: usize) -> Term<VoidListener> {
        let mut t = Term::new(Config::default(), &TermSize::new(cols, 10), VoidListener);
        let mut p: Processor<StdSyncHandler> = Default::default();
        p.advance(&mut t, bytes);
        t
    }

    #[test]
    fn snapshot_round_trips_text_and_color() {
        let src = term_with(b"plain\r\n\x1b[31mred\x1b[0m and \x1b[1mbold\x1b[0m\r\n$ ", 40);
        let snap = snapshot_term(&src, 100, None);
        let text = String::from_utf8(snap.clone()).unwrap();
        assert!(text.contains("plain"));
        assert!(text.contains("\x1b[0;31mred"), "{text:?}");
        assert!(text.contains("\x1b[0;1mbold"), "{text:?}");
        // Replaying the snapshot shows the same lines.
        let again = term_with(&snap, 40);
        assert_eq!(String::from_utf8(snapshot_term(&again, 100, None)).unwrap(), text);
    }

    #[test]
    fn restarts_do_not_pile_up_prompts_and_banners() {
        // What an older version saved: output, the prompt, the banner, and again.
        let old = format!("ls\r\nfile.txt\r\n$ \r\n{RESTORED_BANNER}\r\n$ \r\n{RESTORED_BANNER}\r\n$ ");
        let src = term_with(old.as_bytes(), 40);
        let cursor = src.grid().cursor.point.line.0;
        let text = String::from_utf8(snapshot_term(&src, 100, Some(cursor))).unwrap();
        let p = plain(&text);
        assert!(p.contains("file.txt"), "{p:?}");
        assert!(!p.contains("restored"), "{p:?}");
        assert!(!p.contains('$'), "{p:?}");
    }

    #[test]
    fn wrapped_lines_stay_joined() {
        let long = "x".repeat(25);
        let src = term_with(format!("{long}\r\n").as_bytes(), 10);
        let text = String::from_utf8(snapshot_term(&src, 100, None)).unwrap();
        assert!(text.contains(&long), "{text:?}");
    }
}

/// Drop an agent's input box and what's under it (status line, hints), then keep the last `n`.
pub fn without_agent_chrome(mut lines: Vec<String>, n: usize) -> Vec<String> {
    let is_rule = |l: &str| {
        let t = l.trim();
        t.chars().count() >= 20 && t.chars().filter(|&c| matches!(c, '─' | '━' | '═' | '-' | '—')).count() * 10 >= t.chars().count() * 9
    };
    // The box's top rule is the second rule from the bottom, within the last few lines.
    let rules: Vec<usize> = lines.iter().enumerate().rev().take(12).filter(|(_, l)| is_rule(l)).map(|(i, _)| i).collect();
    if rules.len() >= 2 {
        lines.truncate(rules[1]);
    }
    lines.retain(|l| !is_rule(l));
    let skip = lines.len().saturating_sub(n);
    lines.split_off(skip)
}

#[cfg(test)]
mod chrome_tests {
    #[test]
    fn previews_skip_the_input_box_and_status_line() {
        let rule = "─".repeat(60);
        let l = |s: &str| s.to_string();
        let screen = vec![l("● Done: tests pass"), l("✻ Worked for 38s"), rule.clone(), l("❯ "), rule.clone(), l("  Opus 5.5  [██░░] 40% used"), l("  ▸▸ auto mode on")];
        assert_eq!(super::without_agent_chrome(screen, 3), vec![l("● Done: tests pass"), l("✻ Worked for 38s")]);
        let plain = vec![l("a"), l("b"), l("c"), l("d")];
        assert_eq!(super::without_agent_chrome(plain, 2), vec![l("c"), l("d")]);
    }
}

#[cfg(test)]
mod last_lines_timing {
    /// cargo test --release -p t1k-terminal last_lines_timing -- --ignored --nocapture
    #[test]
    #[ignore]
    fn all_tabs() {
        let terms: Vec<_> = (0..22)
            .map(|i| {
                let (t, _rx) = super::Terminal::spawn(super::SpawnOptions { command: Some(vec!["/bin/cat".into()]), working_directory: None, env: Default::default(), tab_id: format!("t{i}"), start_at_bottom: false, restore: None, kitty_keyboard: false, daemon: None }).unwrap();
                t.term.lock().resize(alacritty_terminal::term::test::TermSize::new(220, 60));
                for l in 0..3000 {
                    t.feed(format!("\x1b[32m{i} line {l} {}\x1b[0m\r\n", "word ".repeat(30)).as_bytes());
                }
                t
            })
            .collect();
        for _ in 0..3 {
            let at = std::time::Instant::now();
            let n: usize = terms.iter().map(|t| t.last_lines(80).len()).sum();
            println!("{n} lines in {:?}", at.elapsed());
        }
    }
}
