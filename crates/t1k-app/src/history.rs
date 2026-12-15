//! Tab history (canvas v3-bi): every closed tab keeps a small search card, so ⌘P still finds
//! it days later, and the newest ones keep their output so reopening looks like a restart.
//!
//! Two stores under `history/` in the support folder: `cards.jsonl` (one card per line,
//! newest first) and `<id>.gz` beside it (the tab's last output, gzipped). Limits keep both
//! small and search fast: see the constants below.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Cards kept, newest first; older ones go.
pub const KEEP_CARDS: usize = 2_000;
/// Nothing older than this many days.
pub const KEEP_DAYS: u64 = 180;
/// Output is kept for this many of the newest cards...
pub const KEEP_OUTPUTS: usize = 100;
/// ...while they're at most this many days old.
pub const OUTPUT_DAYS: u64 = 30;
/// Lines of output saved per tab.
pub const OUTPUT_LINES: usize = 2_000;
/// Largest output file kept (gzipped); bigger ones keep only their last part.
const OUTPUT_MAX: usize = 256 * 1024;

/// Enough of a closed tab to find it and bring it back.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: String,
    /// Unix seconds.
    pub closed_at: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_title: Option<String>,
    /// The group (project folder) it sat in, and that group's name then.
    pub group: PathBuf,
    #[serde(default)]
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_group: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<crate::custom_icon::Icon>,
    /// The program its badge showed ("claude", "codex", "npm"...); None: a shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Agent kind id ("claude", "codex"...) and its session, for resuming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prs: Vec<(u64, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// What it was last doing: the agent's last activity or prompt, or a shell's last lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// `<id>.gz` holds its output.
    #[serde(default)]
    pub output: bool,
}

impl Card {
    /// Cap every field, so a card stays under ~1.5 KB however long the prompt was.
    pub fn trimmed(mut self) -> Self {
        fn cap(s: &mut Option<String>, n: usize) {
            if let Some(v) = s {
                let t = clip(v, n);
                if t.trim().is_empty() {
                    *s = None;
                } else {
                    *v = t;
                }
            }
        }
        self.title = clip(&self.title, 120);
        cap(&mut self.manual_title, 120);
        cap(&mut self.branch, 80);
        cap(&mut self.first_prompt, 400);
        cap(&mut self.recap, 300);
        cap(&mut self.goal, 200);
        cap(&mut self.last, 300);
        self.prs.truncate(5);
        for (_, t) in &mut self.prs {
            *t = clip(t, 100);
        }
        self
    }

    /// One searchable line, in the order open tabs are searched.
    pub fn haystack(&self) -> String {
        let mut s = format!("{} {}", self.title, self.project);
        for x in [&self.branch, &self.first_prompt, &self.recap, &self.goal, &self.last].into_iter().flatten() {
            s.push(' ');
            s.push_str(x);
        }
        for (n, t) in &self.prs {
            s.push_str(&format!(" #{n} PR{n} {t}"));
        }
        if let Some(c) = &self.cwd {
            s.push(' ');
            s.push_str(&crate::groups::tilde(c));
        }
        s
    }

    /// Which field a query matched best, for the row's tag.
    pub fn matched_field(&self, query: &str) -> Option<&'static str> {
        if query.trim().is_empty() {
            return None;
        }
        let f = |x: &Option<String>| x.clone().unwrap_or_default();
        let fields: [(&'static str, String); 8] = [
            ("title", self.title.clone()),
            ("project", self.project.clone()),
            ("branch", f(&self.branch)),
            ("PR", self.prs.iter().map(|(n, t)| format!("#{n} PR{n} {t}")).collect::<Vec<_>>().join(" ")),
            ("recap", format!("{} {}", f(&self.recap), f(&self.goal))),
            ("prompt", f(&self.first_prompt)),
            ("output", f(&self.last)),
            ("path", self.cwd.as_deref().map(crate::groups::tilde).unwrap_or_default()),
        ];
        let hays: Vec<String> = fields.iter().map(|(_, v)| v.clone()).collect();
        crate::overlay::fuzzy(query, &hays).into_iter().max_by_key(|&(score, _)| score).map(|(_, k)| fields[k].0)
    }

    /// The line under its title: recap, else what it was doing, else its first prompt.
    pub fn detail(&self) -> String {
        if let Some(r) = &self.recap {
            return format!("Recap: {r}");
        }
        if let Some(l) = &self.last {
            return l.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        }
        if let Some(p) = &self.first_prompt {
            return format!("Prompt: {p}");
        }
        self.cwd.as_deref().map(crate::groups::tilde).unwrap_or_default()
    }

    /// The command that picks its agent session back up, if T1K knows one.
    pub fn resume_command(&self) -> Option<String> {
        let sid = self.session.as_deref().filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))?;
        match self.agent.as_deref().unwrap_or("claude") {
            "claude" => Some(format!("claude --resume {sid}")),
            "codex" => Some(format!("codex resume {sid}")),
            _ => None,
        }
    }
}

/// The first `n` characters (not bytes), on one line.
fn clip(s: &str, n: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n {
        one
    } else {
        let mut t: String = one.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// Terminal output as plain text: escape sequences out.
pub fn plain(bytes: &[u8]) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][A-Za-z0-9]|\x1b.|\r").unwrap()
    });
    re.replace_all(&String::from_utf8_lossy(bytes), "").into_owned()
}

/// A shell tab that never did anything: no rename, no agent, barely any output.
pub fn blank(card: &Card, text: &str) -> bool {
    card.manual_title.is_none() && card.session.is_none() && card.program.is_none() && text.lines().filter(|l| !l.trim().is_empty()).count() <= 3
}

/// The last few non-empty lines of output, for a shell's card.
pub fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

struct Store {
    dir: PathBuf,
    cards: Vec<Card>,
    hays: Vec<String>,
    /// The last search, so a render and a key press for the same query don't search twice.
    last: Option<(String, Vec<(u32, usize)>)>,
}

impl Store {
    fn load(dir: PathBuf) -> Self {
        let mut cards: Vec<Card> = std::fs::read_to_string(dir.join("cards.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        cards.sort_by(|a, b| b.closed_at.cmp(&a.closed_at));
        let mut s = Store { dir, cards, hays: Vec::new(), last: None };
        if s.prune(now()) {
            s.write();
        }
        s.reindex();
        s
    }

    fn reindex(&mut self) {
        self.hays = self.cards.iter().map(Card::haystack).collect();
        self.last = None;
    }

    fn output_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.gz"))
    }

    /// Apply the limits. True when anything changed.
    fn prune(&mut self, now: u64) -> bool {
        let before = self.cards.len();
        let mut seen = std::collections::HashSet::new();
        self.cards.retain(|c| now.saturating_sub(c.closed_at) < KEEP_DAYS * 86400 && c.session.as_ref().is_none_or(|s| seen.insert(s.clone())));
        let mut changed = self.cards.len() != before;
        for c in self.cards.iter().skip(KEEP_CARDS) {
            if c.output {
                let _ = std::fs::remove_file(self.dir.join(format!("{}.gz", c.id)));
            }
        }
        if self.cards.len() > KEEP_CARDS {
            self.cards.truncate(KEEP_CARDS);
            changed = true;
        }
        for (i, c) in self.cards.iter_mut().enumerate() {
            if c.output && (i >= KEEP_OUTPUTS || now.saturating_sub(c.closed_at) >= OUTPUT_DAYS * 86400) {
                let _ = std::fs::remove_file(self.dir.join(format!("{}.gz", c.id)));
                c.output = false;
                changed = true;
            }
        }
        // Output files no card points at (a crash between writes, cards pruned above).
        let keep: std::collections::HashSet<String> = self.cards.iter().filter(|c| c.output).map(|c| format!("{}.gz", c.id)).collect();
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".gz") && !keep.contains(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        changed
    }

    fn write(&self) {
        let _ = std::fs::create_dir_all(&self.dir);
        let mut out = String::new();
        for c in &self.cards {
            if let Ok(l) = serde_json::to_string(c) {
                out.push_str(&l);
                out.push('\n');
            }
        }
        let p = self.dir.join("cards.jsonl");
        let tmp = p.with_extension("jsonl.tmp");
        if std::fs::write(&tmp, out).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }

    fn add(&mut self, mut card: Card, output: &[u8]) {
        // The same session closed again replaces its older card.
        if let Some(s) = &card.session {
            for c in self.cards.iter().filter(|c| c.session.as_ref() == Some(s) && c.output) {
                let _ = std::fs::remove_file(self.output_path(&c.id));
            }
            self.cards.retain(|c| c.session.as_ref() != Some(s));
        }
        card.output = !output.is_empty() && write_output(&self.output_path(&card.id), output);
        self.cards.insert(0, card.trimmed());
        self.prune(now());
        self.write();
        self.reindex();
    }

    fn take(&mut self, id: &str) -> Option<(Card, Option<Vec<u8>>)> {
        let i = self.cards.iter().position(|c| c.id == id)?;
        let c = self.cards.remove(i);
        let path = self.output_path(&c.id);
        let out = c.output.then(|| read_output(&path)).flatten();
        let _ = std::fs::remove_file(path);
        self.write();
        self.reindex();
        Some((c, out))
    }

    fn search(&mut self, query: &str) -> Vec<(u32, usize)> {
        if let Some((q, r)) = &self.last {
            if q == query {
                return r.clone();
            }
        }
        let r = crate::overlay::fuzzy(query, &self.hays);
        self.last = Some((query.to_string(), r.clone()));
        r
    }
}

/// Gzip `bytes` (their last part if big) into `path`.
fn write_output(path: &Path, bytes: &[u8]) -> bool {
    let mut data = bytes;
    loop {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        if gz.write_all(data).is_err() {
            return false;
        }
        let Ok(z) = gz.finish() else { return false };
        if z.len() <= OUTPUT_MAX || data.len() < 4096 {
            if let Some(d) = path.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            return std::fs::write(path, z).is_ok();
        }
        // Too big: keep the newer half, from a line start.
        let half = &data[data.len() / 2..];
        let start = half.iter().position(|&b| b == b'\n').map(|p| p + 1).unwrap_or(0);
        data = &half[start..];
    }
}

fn read_output(path: &Path) -> Option<Vec<u8>> {
    let f = std::fs::File::open(path).ok()?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(f).read_to_end(&mut out).ok()?;
    Some(out)
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Store) -> R) -> Option<R> {
    let mut g = STORE.lock().ok()?;
    if g.is_none() {
        *g = Some(Store::load(crate::session::support_dir()?.join("history")));
    }
    g.as_mut().map(f)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Remember a closed tab (with its output) and apply the limits.
pub fn add(card: Card, output: &[u8]) {
    with(|s| s.add(card, output));
}

/// Take a card out of history (reopening it), with its output if kept.
pub fn take(id: &str) -> Option<(Card, Option<Vec<u8>>)> {
    with(|s| s.take(id)).flatten()
}

/// Forget a card and its output.
pub fn forget(id: &str) {
    let _ = take(id);
}

/// Forget everything.
pub fn clear() {
    with(|s| {
        let _ = std::fs::remove_dir_all(&s.dir);
        s.cards.clear();
        s.reindex();
    });
}

pub fn len() -> usize {
    with(|s| s.cards.len()).unwrap_or(0)
}

/// Cards by index (newest first).
pub fn cards(ix: &[usize]) -> Vec<Card> {
    with(|s| ix.iter().filter_map(|&i| s.cards.get(i).cloned()).collect()).unwrap_or_default()
}

/// The card a session's tab left when it closed, if history still has it.
pub fn for_session(session: &str) -> Option<String> {
    with(|s| s.cards.iter().find(|c| c.session.as_deref() == Some(session)).map(|c| c.id.clone())).flatten()
}

/// Indices of cards passing `keep`, newest first.
pub fn newest(keep: impl Fn(&Card) -> bool) -> Vec<usize> {
    with(|s| (0..s.cards.len()).filter(|&i| keep(&s.cards[i])).collect()).unwrap_or_default()
}

/// Indices of cards matching `query` and passing `keep`: best score first, then newest.
pub fn search(query: &str, keep: impl Fn(&Card) -> bool) -> Vec<usize> {
    with(|s| {
        let mut r: Vec<(u32, usize)> = s.search(query).into_iter().filter(|&(_, i)| keep(&s.cards[i])).collect();
        r.sort_by_key(|&(score, i)| (std::cmp::Reverse(score), i));
        r.into_iter().map(|(_, i)| i).collect()
    })
    .unwrap_or_default()
}

/// Local calendar fields for unix seconds: (year, day of year, month 0-11, day, hour, minute).
fn local(unix: u64) -> (i32, i32, i32, i32, i32, i32) {
    unsafe {
        let t = unix as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_year, tm.tm_yday, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
}

/// "Dec 11, 18:42".
pub fn when(unix: u64) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, _, mon, day, h, m) = local(unix);
    format!("{} {day}, {h:02}:{m:02}", M[mon.clamp(0, 11) as usize])
}

/// The Closed list's headings: TODAY, THIS WEEK, EARLIER.
pub fn period(unix: u64, now: u64) -> &'static str {
    let (y, d, ..) = local(unix);
    let (ny, nd, ..) = local(now);
    if y == ny && d == nd {
        "TODAY"
    } else if now.saturating_sub(unix) < 7 * 86400 {
        "THIS WEEK"
    } else {
        "EARLIER"
    }
}

/// The dim line written above a reopened tab's output.
pub fn banner(card: &Card, kept: bool) -> Vec<u8> {
    let what = if kept {
        "output from then".to_string()
    } else if now().saturating_sub(card.closed_at) >= OUTPUT_DAYS * 86400 {
        format!("output not kept (older than {OUTPUT_DAYS} days)")
    } else {
        "output not kept".to_string()
    };
    format!("\x1b[0m\x1b[2m── closed {} · {what} ──\x1b[0m\r\n", when(card.closed_at)).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("t1k-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn card(id: &str, at: u64) -> Card {
        Card { id: id.into(), closed_at: at, title: format!("tab {id}"), group: "/g".into(), project: "g".into(), ..Default::default() }
    }

    #[test]
    fn limits_hold() {
        let d = dir("limits");
        let mut s = Store { dir: d.clone(), cards: Vec::new(), hays: Vec::new(), last: None };
        let now = now();
        for i in 0..(KEEP_CARDS + 5) {
            s.cards.insert(0, card(&format!("c{i}"), now - (KEEP_CARDS + 5 - i) as u64));
        }
        s.cards.push(card("old", now - (KEEP_DAYS + 1) * 86400));
        s.add(card("new", now), b"some output\r\nmore\r\n");
        assert_eq!(s.cards.len(), KEEP_CARDS);
        assert_eq!(s.cards[0].id, "new");
        assert!(s.cards[0].output && d.join("new.gz").is_file());
        assert!(!s.cards.iter().any(|c| c.id == "old"));
        // Reloading reads the same cards back.
        let back = Store::load(d.clone());
        assert_eq!(back.cards.len(), KEEP_CARDS);
        assert_eq!(back.cards[0], s.cards[0]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn outputs_only_for_newest_and_recent() {
        let d = dir("outputs");
        let mut s = Store { dir: d.clone(), cards: Vec::new(), hays: Vec::new(), last: None };
        let now = now();
        s.add(card("month", now - (OUTPUT_DAYS + 1) * 86400), b"x\r\n");
        assert!(!s.cards[0].output, "output older than the limit isn't kept");
        for i in 0..(KEEP_OUTPUTS + 3) {
            s.add(card(&format!("c{i}"), now - 100 + i as u64), b"line\r\n");
        }
        assert_eq!(s.cards.iter().filter(|c| c.output).count(), KEEP_OUTPUTS);
        let files = std::fs::read_dir(&d).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "gz")).count();
        assert_eq!(files, KEEP_OUTPUTS);
        let (c, out) = s.take("c102").unwrap();
        assert_eq!(c.id, "c102");
        assert_eq!(out.as_deref(), Some(&b"line\r\n"[..]));
        assert!(!d.join("c102.gz").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn same_session_replaces_and_big_output_is_capped() {
        let d = dir("session");
        let mut s = Store { dir: d.clone(), cards: Vec::new(), hays: Vec::new(), last: None };
        let mut a = card("a", now() - 10);
        a.session = Some("s1".into());
        s.add(a, b"one\r\n");
        let mut b = card("b", now());
        b.session = Some("s1".into());
        s.add(b, b"two\r\n");
        assert_eq!(s.cards.len(), 1);
        assert!(!d.join("a.gz").exists());
        // Random bytes don't compress: the file keeps only the newest part.
        let mut big = Vec::new();
        let mut x: u64 = 7;
        for _ in 0..(OUTPUT_MAX * 3) {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            big.push(if (x >> 59) == 0 { b'\n' } else { (x >> 33) as u8 });
        }
        s.add(card("big", now()), &big);
        assert!(std::fs::metadata(d.join("big.gz")).unwrap().len() as usize <= OUTPUT_MAX);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cards_stay_small_and_search_is_fast() {
        let long = "word ".repeat(2000);
        let c = Card {
            first_prompt: Some(long.clone()),
            recap: Some(long.clone()),
            goal: Some(long.clone()),
            last: Some(long.clone()),
            branch: Some(long.clone()),
            prs: (0..20).map(|n| (n, long.clone())).collect(),
            ..card("x", 1)
        }
        .trimmed();
        assert!(serde_json::to_string(&c).unwrap().len() < 2600, "{}", serde_json::to_string(&c).unwrap().len());
        // A full history of realistic cards searches within a frame.
        let hays: Vec<String> = (0..KEEP_CARDS)
            .map(|i| {
                Card {
                    first_prompt: Some(format!("fix the flaky test in module {i} and open a PR with the change described in the ticket")),
                    recap: Some(format!("Recap: updated handler {i}, ran the suite, 3 files changed, waiting on review from the team")),
                    branch: Some(format!("fix/thing-{i}")),
                    ..card(&format!("c{i}"), 1)
                }
                .trimmed()
                .haystack()
            })
            .collect();
        let t = std::time::Instant::now();
        let r = crate::overlay::fuzzy("stripe webhook", &hays);
        let r2 = crate::overlay::fuzzy("flaky module 1999", &hays);
        let ms = t.elapsed().as_secs_f64() * 1000. / 2.;
        assert!(r.is_empty() && !r2.is_empty());
        eprintln!("search over {KEEP_CARDS} cards: {ms:.2} ms");
        // Debug builds are ~20x slower; the limit is for what ships.
        if !cfg!(debug_assertions) {
            assert!(ms < 15., "{ms} ms");
        }
    }

    #[test]
    fn plain_text_and_blank_shells() {
        let t = plain(b"\x1b[1;32m~/a\x1b[0m % ls\r\n\x1b]0;title\x07file\r\n");
        assert_eq!(t, "~/a % ls\nfile\n");
        assert!(blank(&card("x", 1), "~ %\n"));
        assert!(!blank(&card("x", 1), "a\nb\nc\nd\n"));
        assert_eq!(tail_lines("a\n\nb\nc\n", 2), "b\nc");
    }

    #[test]
    fn resume_commands() {
        let mut c = card("x", 1);
        assert_eq!(c.resume_command(), None);
        c.session = Some("abc".into());
        assert_eq!(c.resume_command().as_deref(), Some("claude --resume abc"));
        c.agent = Some("codex".into());
        assert_eq!(c.resume_command().as_deref(), Some("codex resume abc"));
        c.agent = Some("gemini".into());
        assert_eq!(c.resume_command(), None);
    }
}
