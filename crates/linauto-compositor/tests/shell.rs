//! Supervision of the shell: restarts, safe mode, responsiveness check.
//!
//! Each test starts the compositor with a test shell that writes one line
//! per start ("full" or "safe") into a log file, and plays the session over
//! the IPC socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use linauto_ipc::ToCompositor;

/// The test shells need sh and python3.
fn shells_available() -> bool {
    let ok = Command::new("python3").arg("-c").arg("").status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("python3 missing: test skipped");
    }
    ok
}

struct Compositor {
    child: Child,
    ipc: UnixStream,
    dir: PathBuf,
    stderr: Arc<Mutex<String>>,
}

impl Compositor {
    fn start(name: &str, shell: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("linauto-shell-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let script = dir.join("shell");
        std::fs::write(&script, shell).unwrap();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let fd = theirs.as_raw_fd();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_linauto-compositor"));
        cmd.args(["--renderer", "pixman", "--shell", &format!("sh {}", script.display())])
            .env("XDG_RUNTIME_DIR", &dir)
            .env("LOG", dir.join("log"))
            .env("LINAUTO_IPC_FD", fd.to_string())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .env("RUST_LOG", "info")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // SAFETY: only fcntl between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                libc::fcntl(fd, libc::F_SETFD, 0);
                Ok(())
            });
        }
        let mut child = cmd.spawn().unwrap();
        drop(theirs);
        let stderr = Arc::new(Mutex::new(String::new()));
        let err = child.stderr.take().unwrap();
        let sink = stderr.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let mut s = sink.lock().unwrap();
                s.push_str(&line);
                s.push('\n');
            }
        });
        // Drain whatever the compositor sends.
        let mut reader = ours.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
        });
        Compositor { child, ipc: ours, dir, stderr }
    }

    fn send(&mut self, m: ToCompositor) {
        self.ipc.write_all(&m.encode()).unwrap();
    }

    fn connect_car(&mut self) {
        self.send(ToCompositor::Configure {
            width: 800,
            height: 480,
            margin_w: 0,
            margin_h: 0,
            fps: 30,
            density: 160,
            encoder: "software".into(),
            converter: "cpu".into(),
        });
    }

    fn starts(&self) -> Vec<(String, Instant)> {
        read_log(&self.dir.join("log"))
    }

    /// Waits until the log has `n` starts.
    fn wait_starts(&self, n: usize, limit: Duration) -> Vec<(String, Instant)> {
        let end = Instant::now() + limit;
        loop {
            let s = self.starts();
            if s.len() >= n || Instant::now() > end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn kinds(&self) -> Vec<String> {
        self.starts().into_iter().map(|(k, _)| k).collect()
    }

    fn log_text(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Lines "<kind> <monotonic ns>" of the test shells, with the time of each.
fn read_log(path: &Path) -> Vec<(String, Instant)> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let now = Instant::now();
    let now_ns = monotonic_ns();
    text.lines()
        .filter_map(|l| {
            let (k, t) = l.split_once(' ')?;
            let ns: u64 = t.trim().parse().ok()?;
            Some((k.to_string(), now - Duration::from_nanos(now_ns.saturating_sub(ns))))
        })
        .collect()
}

fn monotonic_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills a local timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Shell prologue: logs "full" or "safe" with the monotonic time.
const LOG_START: &str = r#"
ulimit -c 0
kind=full; [ "$LINAUTO_UI_SAFE_MODE" = 1 ] && kind=safe
echo "$kind $(python3 -c 'import time; print(time.clock_gettime_ns(time.CLOCK_MONOTONIC))')" >> "$LOG"
"#;

#[test]
fn crash_loop_falls_back_to_safe_mode() {
    if !shells_available() {
        return;
    }
    let shell = format!("{LOG_START}\n[ $kind = full ] && kill -SEGV $$\nexec sleep 1000\n");
    let mut c = Compositor::start("crash", &shell);
    std::thread::sleep(Duration::from_millis(300));
    assert!(c.starts().is_empty(), "no shell before the first car");
    c.connect_car();
    let s = c.wait_starts(4, Duration::from_secs(10));
    let kinds: Vec<&str> = s.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["full", "full", "full", "safe"], "{}", c.log_text());
    let gap = |i: usize| s[i].1 - s[i - 1].1;
    assert!(gap(1) >= Duration::from_millis(400), "first restart after a pause: {:?}", gap(1));
    assert!(gap(2) >= Duration::from_millis(1800), "second restart after a longer pause: {:?}", gap(2));
    assert!(gap(3) < Duration::from_millis(1500), "safe mode at once: {:?}", gap(3));
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(c.kinds().len(), 4, "safe mode stays");
    // A new car tries the full shell once more, then safe mode again.
    c.send(ToCompositor::Release);
    c.connect_car();
    let s = c.wait_starts(6, Duration::from_secs(10));
    let kinds: Vec<&str> = s.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["full", "full", "full", "safe", "full", "safe"], "{}", c.log_text());
    assert!(c.log_text().contains("signal 11"), "{}", c.log_text());
}

#[test]
fn safe_mode_exit_asks_for_the_full_shell() {
    if !shells_available() {
        return;
    }
    // The safe-mode shell ends by itself after 3 s (the user asked to try
    // again); the full shell crashes at once.
    let shell = format!("{LOG_START}\n[ $kind = full ] && kill -SEGV $$\nsleep 3\nexit 0\n");
    let mut c = Compositor::start("retry", &shell);
    c.connect_car();
    let s = c.wait_starts(6, Duration::from_secs(15));
    let kinds: Vec<&str> = s.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["full", "full", "full", "safe", "full", "safe"], "{}", c.log_text());
}

#[test]
fn quick_safe_mode_exits_back_off() {
    if !shells_available() {
        return;
    }
    // A safe-mode shell that ends at once counts as failed: its next start
    // waits.
    let shell = format!("{LOG_START}\n[ $kind = full ] && kill -SEGV $$\nexit 0\n");
    let mut c = Compositor::start("safe-loop", &shell);
    c.connect_car();
    let s = c.wait_starts(6, Duration::from_secs(15));
    let kinds: Vec<&str> = s.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["full", "full", "full", "safe", "safe", "safe"], "{}", c.log_text());
    assert!(s[5].1 - s[4].1 >= Duration::from_millis(4500), "{:?}", s[5].1 - s[4].1);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(c.kinds().len(), 6, "third safe start waits 30 s");
}

const PY_SHELL: &str = r#"
import os, socket, sys, time
kind = "safe" if os.environ.get("LINAUTO_UI_SAFE_MODE") == "1" else "full"
with open(os.environ["LOG"], "a") as f:
    f.write(f"{kind} {time.clock_gettime_ns(time.CLOCK_MONOTONIC)}\n")
s = socket.socket(fileno=int(os.environ["LINAUTO_SHELL_FD"]))
s.send(b"h")
if sys.argv[1] == "answer":
    while True:
        if s.recv(16) == b"":
            break
        s.send(b"p")
else:
    time.sleep(1000)
"#;

fn py_shell(mode: &str) -> String {
    format!("exec python3 - {mode} <<'EOF'\n{PY_SHELL}\nEOF\n")
}

#[test]
fn hanging_shell_is_restarted_answering_shell_stays() {
    if !shells_available() {
        return;
    }
    let mut hung = Compositor::start("hang", &py_shell("hang"));
    let mut fine = Compositor::start("answer", &py_shell("answer"));
    hung.connect_car();
    fine.connect_car();
    // Checks every 5 s, killed after 20 s without an answer.
    let s = hung.wait_starts(2, Duration::from_secs(40));
    assert_eq!(s.len(), 2, "{}", hung.log_text());
    let gap = s[1].1 - s[0].1;
    assert!(gap >= Duration::from_secs(20) && gap < Duration::from_secs(32), "{gap:?}");
    assert!(hung.log_text().contains("killed: no answer"), "{}", hung.log_text());
    assert_eq!(fine.kinds(), ["full"], "{}", fine.log_text());
}

#[test]
fn no_checks_without_a_car() {
    if !shells_available() {
        return;
    }
    let mut hung = Compositor::start("hang-released", &py_shell("hang"));
    hung.connect_car();
    hung.wait_starts(1, Duration::from_secs(5));
    hung.send(ToCompositor::Release);
    std::thread::sleep(Duration::from_secs(30));
    assert_eq!(hung.kinds(), ["full"], "{}", hung.log_text());
}
