//! Starting the session daemon where Force Quit can't reach it.
//!
//! Force Quit ends an app's whole coalition, and every launchd job registered from inside it,
//! so nothing T1K starts itself is safe. Instead it opens a second copy of its own bundle
//! (`T1K daemon-start <dir> <log>`), which macOS puts in a coalition of its own. That copy
//! registers the daemon as a launchd job and quits. The daemon is then nobody's child: no
//! Dock icon, not in the Force Quit list, and it runs T1K's own binary, so macOS still gives
//! it (and the shells in it) T1K's folder and privacy permissions.

use std::path::{Path, PathBuf};

/// The bundle an executable is in (Contents/MacOS/t1k → T1K.app).
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

fn label(dir: &Path) -> String {
    // FNV-1a: one job per support folder (tests use their own).
    let h = dir.as_os_str().as_encoded_bytes().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    format!("com.erango.t1k.sessions.{h:016x}")
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn job(label: &str, exe: &Path, dir: &Path, log: &Path) -> String {
    let [label, exe, dir, log] = [label.into(), exe.to_string_lossy(), dir.to_string_lossy(), log.to_string_lossy()].map(|s: std::borrow::Cow<str>| xml(&s));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>daemon</string><string>{dir}</string></array>
<key>RunAtLoad</key><true/>
<key>LaunchOnlyOnce</key><true/>
<key>AbandonProcessGroup</key><true/>
<key>ProcessType</key><string>Interactive</string>
<key>StandardErrorPath</key><string>{log}</string>
</dict></plist>
"#
    )
}

/// `t1k daemon-start <dir> <log>`: register the daemon for `dir` and return.
pub fn run(dir: &Path, log: &Path) {
    check_in();
    if std::os::unix::net::UnixStream::connect(t1k_terminal::daemon::socket_path(dir)).is_ok() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let label = label(dir);
    let plist = dir.join("t1k-daemon.plist");
    if let Err(e) = std::fs::write(&plist, job(&label, &exe, dir, log)) {
        eprintln!("daemon job: {e}");
        return;
    }
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let launchctl = |args: &[&str]| std::process::Command::new("/bin/launchctl").args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let path = plist.to_string_lossy();
    if !launchctl(&["bootstrap", &domain, &path]) {
        // One that ended is still registered: nothing answers its socket, so replace it.
        launchctl(&["bootout", &format!("{domain}/{label}")]);
        launchctl(&["bootstrap", &domain, &path]);
    }
}

/// Tell macOS this copy is a background process, so it never shows in the Dock and is
/// forgotten once it's gone.
#[cfg(target_os = "macos")]
fn check_in() {
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let app: cocoa::base::id = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy: 2i64]; // NSApplicationActivationPolicyProhibited
        let _: () = msg_send![app, finishLaunching];
    }
}
#[cfg(not(target_os = "macos"))]
fn check_in() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_is_a_valid_plist_whatever_the_path() {
        let dir = Path::new("/tmp/a & <b>/t1k");
        let text = job(&label(dir), Path::new("/Applications/T1K.app/Contents/MacOS/t1k"), dir, Path::new("/tmp/log"));
        let f = std::env::temp_dir().join(format!("t1k-job-{}.plist", std::process::id()));
        std::fs::write(&f, text).unwrap();
        let out = std::process::Command::new("/usr/bin/plutil").args(["-extract", "ProgramArguments.2", "raw", "-o", "-"]).arg(&f).output().unwrap();
        let _ = std::fs::remove_file(&f);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "/tmp/a & <b>/t1k");
        assert_ne!(label(dir), label(Path::new("/tmp/other")));
    }

    #[test]
    fn finds_the_bundle() {
        assert_eq!(bundle_of(Path::new("/Applications/T1K.app/Contents/MacOS/t1k")), Some(PathBuf::from("/Applications/T1K.app")));
        assert_eq!(bundle_of(Path::new("/x/target/debug/t1k")), None);
    }
}
