//! Watches T1K for freezes and long busy spells, and keeps evidence when one happens.
//!
//! - A stall: the main thread stops answering for STALL or more. A thread here runs macOS's
//!   `sample` on this process for a few seconds and saves its output.
//! - Busy: T1K averages BUSY_CPU or more over BUSY_WINDOW. GPUI's notify counter runs for a few
//!   seconds to see what keeps redrawing the window, then `sample` runs too.
//!
//! Reports go to ~/Library/Logs/T1K (the newest KEEP), and a one-line summary goes through
//! `log::error!`, so it reaches Sentry (when on) and Report a bug's warning list. A report
//! holds stacks, thread names and numbers, never terminal contents. Symbols: the release's
//! dSYM in Sentry matches the installed binary by UUID (`atos -l <load address>`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const STALL: Duration = Duration::from_secs(4);
const SAMPLE_SECS: u32 = 3;
const BUSY_CPU: f64 = 0.40;
const BUSY_WINDOW: Duration = Duration::from_secs(5 * 60);

fn debug() -> Option<String> {
    std::env::var("T1K_DEBUG_HANG").ok()
}

/// BUSY_WINDOW, or 20 s with T1K_DEBUG_HANG=busy.
fn busy_window() -> Duration {
    if debug().as_deref() == Some("busy") { Duration::from_secs(20) } else { BUSY_WINDOW }
}
/// At most one busy report this often.
const BUSY_EVERY: Duration = Duration::from_secs(6 * 3600);
/// How long the notify counter runs for a busy report.
const TRACE: Duration = Duration::from_secs(10);
const KEEP: usize = 5;

/// Milliseconds since START at the main thread's last beat.
static BEAT: AtomicU64 = AtomicU64::new(0);

fn start_time() -> Instant {
    static S: OnceLock<Instant> = OnceLock::new();
    *S.get_or_init(Instant::now)
}

fn now_ms() -> u64 {
    start_time().elapsed().as_millis() as u64
}

/// Called on the main thread a few times a second.
pub fn beat() {
    BEAT.store(now_ms(), Ordering::Relaxed);
}

/// Start the beat on the main thread and the watching thread.
pub fn start(cx: &mut gpui::App) {
    if crate::demo::on() || std::env::var_os("T1K_NO_WATCHDOG").is_some() {
        return;
    }
    beat();
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_millis(250)).await;
        beat();
    })
    .detach();
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(watch);
    match debug().as_deref() {
        // Freeze the main thread for 7 s, 3 s after launch.
        Some("stall") => cx
            .spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                std::thread::sleep(Duration::from_secs(7));
            })
            .detach(),
        // Keep a core busy so the 20 s busy window trips.
        Some("busy") => {
            let _ = std::thread::Builder::new().name("busy".into()).spawn(|| loop {
                std::hint::black_box((0..10_000u64).sum::<u64>());
            });
        }
        _ => {}
    }
}

fn watch() {
    let mut stalled_since: Option<u64> = None;
    let mut reported = false;
    let mut cpu = CpuWindow::new();
    let mut last_busy: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = now_ms();
        let quiet = now.saturating_sub(BEAT.load(Ordering::Relaxed));
        if quiet >= STALL.as_millis() as u64 {
            let since = *stalled_since.get_or_insert(now - quiet);
            if !reported {
                reported = true;
                stall_report(now - since);
            }
            continue;
        }
        if let Some(since) = stalled_since.take() {
            if reported {
                log::warn!("main thread answering again after {:.1}s", (now - since) as f64 / 1000.);
            }
            reported = false;
        }
        if let Some(avg) = cpu.tick() {
            let due = last_busy.is_none_or(|t| t.elapsed() >= BUSY_EVERY);
            if avg >= BUSY_CPU && due {
                last_busy = Some(Instant::now());
                busy_report(avg);
                cpu = CpuWindow::new();
            }
        }
    }
}

fn stall_report(quiet_ms: u64) {
    let Some(path) = report_path("stall") else { return };
    let header = format!("T1K {} ({})\nmain thread not answering for {:.1}s when sampled\n\n", env!("CARGO_PKG_VERSION"), env!("T1K_COMMIT"), quiet_ms as f64 / 1000.);
    let Some(sample) = sample() else { return };
    // macOS throttles a hidden app's timers (App Nap): a main thread that's just waiting for
    // events is idle, not frozen.
    if main_thread_idle(&sample) > 0.5 {
        return;
    }
    if std::fs::write(&path, header + &sample).is_ok() {
        prune();
        log::error!("T1K stopped responding ({:.0}s without an answer); report in {}", quiet_ms as f64 / 1000., path.display());
    }
}

fn busy_report(avg: f64) {
    let Some(path) = report_path("busy") else { return };
    gpui::notify_trace::capture();
    std::thread::sleep(TRACE);
    let (draws, top) = gpui::notify_trace::take();
    let sites: Vec<String> = top.iter().take(5).map(|(site, n)| format!("{n:.0}/s {}", short(site))).collect();
    let sites = if sites.is_empty() { "nothing redrawing".to_string() } else { sites.join(", ") };
    let w = busy_window().as_secs();
    let window = if w >= 60 { format!("{} min", w / 60) } else { format!("{w} s") };
    let mut header = format!(
        "T1K {} ({})\n{:.0}% CPU over the last {window}; {draws:.1} window draws/s\n\nWhat marked the window dirty, per second:\n",
        env!("CARGO_PKG_VERSION"),
        env!("T1K_COMMIT"),
        avg * 100.,
    );
    for (site, n) in &top {
        header.push_str(&format!("  {n:8.1}  {site}\n"));
    }
    header.push('\n');
    let sample = sample().unwrap_or_default();
    if std::fs::write(&path, header + &sample).is_ok() {
        prune();
        log::error!("T1K busy: {:.0}% CPU for {window}, {draws:.0} draws/s; {sites}; report in {}", avg * 100., path.display());
    }
}

/// "t1k::workspace::Workspace crates/t1k-app/src/workspace.rs:1294" → "Workspace workspace.rs:1294"
fn short(site: &str) -> String {
    let (what, at) = site.rsplit_once(' ').unwrap_or((site, ""));
    let what = what.rsplit("::").next().unwrap_or(what);
    let at = at.rsplit('/').next().unwrap_or(at);
    format!("{what} {at}")
}

fn dir() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("HOME")?).join("Library/Logs/T1K");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn report_path(kind: &str) -> Option<PathBuf> {
    let stamp = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    };
    Some(dir()?.join(format!("{kind}-{stamp}.txt")))
}

/// Keep the newest KEEP reports.
fn prune() {
    let Some(d) = dir() else { return };
    let mut files: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    files.sort();
    let n = files.len().saturating_sub(KEEP);
    for f in files.into_iter().take(n) {
        let _ = std::fs::remove_file(f);
    }
}

/// Every thread's stacks for a few seconds, from macOS's `sample`.
fn sample() -> Option<String> {
    let out = std::env::temp_dir().join(format!("t1k-sample-{}.txt", std::process::id()));
    let ok = std::process::Command::new("/usr/bin/sample")
        .arg(std::process::id().to_string())
        .arg(SAMPLE_SECS.to_string())
        .arg("-file")
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let text = ok.then(|| std::fs::read_to_string(&out).ok()).flatten();
    let _ = std::fs::remove_file(&out);
    text
}

/// Share of the main thread's samples spent in the run loop waiting for the next event
/// (`__CFRunLoopServiceMachPort`). Only that is idle: a main thread blocked on a lock or a
/// sleep is frozen even though it uses no CPU.
pub fn main_thread_idle(sample: &str) -> f64 {
    let lines: Vec<&str> = sample.lines().collect();
    let Some(start) = lines.iter().position(|l| l.contains("com.apple.main-thread")) else { return 0. };
    let parse = |l: &str| -> Option<(usize, u64, String)> {
        let body = l.trim_start_matches([' ', '+', '!', ':', '|']);
        let depth = l.len() - body.len();
        let (n, rest) = body.split_once(' ')?;
        Some((depth, n.parse().ok()?, rest.to_string()))
    };
    let Some((d0, total, _)) = parse(lines[start]) else { return 0. };
    let mut idle = 0;
    // Depth of the waiting frame we're inside, so nested frames aren't counted twice.
    let mut inside: Option<usize> = None;
    for l in &lines[start + 1..] {
        let Some((d, n, s)) = parse(l) else { break };
        if d <= d0 {
            break;
        }
        if inside.is_some_and(|w| d <= w) {
            inside = None;
        }
        if inside.is_none() && s.contains("__CFRunLoopServiceMachPort") {
            idle += n;
            inside = Some(d);
        }
    }
    if total == 0 { 0. } else { idle as f64 / total as f64 }
}

/// This process's CPU use, averaged over BUSY_WINDOW once that much has passed.
struct CpuWindow {
    at: Instant,
    cpu: f64,
}

impl CpuWindow {
    fn new() -> Self {
        Self { at: Instant::now(), cpu: cpu_secs() }
    }

    /// The average (1.0 = one core) once a full window has passed; then a new window starts.
    fn tick(&mut self) -> Option<f64> {
        let wall = self.at.elapsed();
        if wall < busy_window() {
            return None;
        }
        let now = cpu_secs();
        let avg = (now - self.cpu) / wall.as_secs_f64();
        self.at = Instant::now();
        self.cpu = now;
        Some(avg)
    }
}

fn cpu_secs() -> f64 {
    unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut u);
        let t = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
        t(u.ru_utime) + t(u.ru_stime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_main_thread_is_told_apart_from_a_busy_one() {
        let idle = "Call graph:\n    100 Thread_1   DispatchQueue_1: com.apple.main-thread  (serial)\n    + 100 start\n    +   95 __CFRunLoopServiceMachPort\n    +   ! 95 mach_msg2_trap  (in libsystem_kernel.dylib)\n    +   5 gpui::window::Window::draw\n    100 Thread_2\n";
        assert!(main_thread_idle(idle) > 0.9);
        let busy = "    100 Thread_1   DispatchQueue_1: com.apple.main-thread  (serial)\n    + 100 start\n    +   90 gpui::window::Window::draw\n    +   ! 90 taffy::compute\n    +   10 mach_msg2_trap\n";
        assert!(main_thread_idle(busy) < 0.2);
        // Blocked on a lock: no CPU, but frozen.
        let locked = "    100 Thread_1   DispatchQueue_1: com.apple.main-thread  (serial)\n    + 100 start\n    +   100 std::sync::Mutex::lock\n    +   ! 100 __psynch_mutexwait\n";
        assert!(main_thread_idle(locked) < 0.01);
    }

    #[test]
    fn call_sites_are_shortened() {
        assert_eq!(short("t1k::workspace::Workspace crates/t1k-app/src/workspace.rs:1294"), "Workspace workspace.rs:1294");
    }
}
