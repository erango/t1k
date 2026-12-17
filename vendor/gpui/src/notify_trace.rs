//! T1K debug aid: count what marks windows dirty (entity notifies, refreshes, animation
//! frames) by call site, and how many frames are drawn.
//!
//! With `T1K_PROFILE=notify` the busiest sites are logged every 3 seconds. T1K's watchdog also
//! turns counting on for a few seconds when the app has been busy for a while (`capture`),
//! then reads the tally (`take`). Off, each call is one relaxed atomic load.

use std::collections::HashMap;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static CAPTURE: AtomicBool = AtomicBool::new(false);

fn env_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("T1K_PROFILE").as_deref() == Ok("notify"))
}

fn on() -> bool {
    CAPTURE.load(Ordering::Relaxed) || env_on()
}

struct Counts {
    since: Instant,
    by: HashMap<(&'static str, &'static str, u32), u32>,
    draws: u32,
}

fn counts() -> &'static Mutex<Counts> {
    static C: OnceLock<Mutex<Counts>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Counts { since: Instant::now(), by: HashMap::new(), draws: 0 }))
}

/// One notify / refresh / animation frame from `loc`.
pub fn record(what: &'static str, loc: &'static Location<'static>) {
    if !on() {
        return;
    }
    let mut c = counts().lock().unwrap();
    *c.by.entry((what, loc.file(), loc.line())).or_default() += 1;
}

/// One window draw. With `T1K_PROFILE=notify`, logs the tally every 3 seconds.
pub fn drew() {
    if !on() {
        return;
    }
    let mut c = counts().lock().unwrap();
    c.draws += 1;
    if !env_on() || c.since.elapsed().as_secs_f32() < 3. {
        return;
    }
    let (draws, top) = drain(&mut c);
    drop(c);
    eprintln!("[notify] {draws:.1} draws/s");
    for (site, n) in top {
        eprintln!("[notify]   {n:7.1}/s {site}");
    }
}

fn drain(c: &mut Counts) -> (f32, Vec<(String, f32)>) {
    let secs = c.since.elapsed().as_secs_f32().max(0.001);
    let mut v: Vec<_> = c.by.drain().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    let top = v.into_iter().take(15).map(|((what, file, line), n)| (format!("{what} {file}:{line}"), n as f32 / secs)).collect();
    let draws = c.draws as f32 / secs;
    c.draws = 0;
    c.since = Instant::now();
    (draws, top)
}

/// Start counting from now (for the watchdog's busy report).
pub fn capture() {
    let mut c = counts().lock().unwrap();
    drain(&mut c);
    CAPTURE.store(true, Ordering::Relaxed);
}

/// Stop counting and return (draws per second, busiest call sites with their rate per second).
pub fn take() -> (f32, Vec<(String, f32)>) {
    CAPTURE.store(false, Ordering::Relaxed);
    let mut c = counts().lock().unwrap();
    drain(&mut c)
}
