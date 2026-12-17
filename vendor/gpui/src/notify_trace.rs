//! T1K debug aid: with `T1K_PROFILE=notify`, count what marks windows dirty (entity notifies,
//! refreshes, animation frames) by call site, and log the busiest every 3 seconds.

use std::collections::HashMap;
use std::panic::Location;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("T1K_PROFILE").as_deref() == Ok("notify"))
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

/// One window draw; logs the tally every 3 seconds.
pub fn drew() {
    if !on() {
        return;
    }
    let mut c = counts().lock().unwrap();
    c.draws += 1;
    let secs = c.since.elapsed().as_secs_f32();
    if secs < 3. {
        return;
    }
    let mut v: Vec<_> = c.by.drain().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    eprintln!("[notify] {:.1} draws/s", c.draws as f32 / secs);
    for ((what, file, line), n) in v.into_iter().take(15) {
        eprintln!("[notify]   {:7.1}/s {what} {file}:{line}", n as f32 / secs);
    }
    c.draws = 0;
    c.since = Instant::now();
}
