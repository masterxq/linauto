//! Supervision of the car user interface (the shell command).
//!
//! The shell is started with the first car and kept running: a shell that
//! ends is started again, also in the middle of a connection. A shell that
//! keeps ending soon after its start is started in safe mode
//! (`LINAUTO_UI_SAFE_MODE=1`: without data sources from other programs);
//! the full shell is tried again after growing pauses, with each new car and
//! when the safe-mode shell ends by itself (exit status 0, the user asked
//! for it). Each start of a
//! shell that keeps failing waits longer, so that a shell crashing in a loop
//! costs little.
//!
//! Responsiveness: the shell gets one end of a SOCK_SEQPACKET socket pair in
//! the descriptor named by `LINAUTO_SHELL_FD`. A shell that supports it
//! writes `h` once at start and answers every `p` with `p` from its main
//! loop. While a car is connected the compositor sends `p` every
//! [`PING_INTERVAL`]; a shell that said `h` and leaves a `p` unanswered for
//! [`HANG_TIMEOUT`] is killed and started again. Shells that never write
//! `h` are not checked.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{Interest, Mode, PostAction, RegistrationToken};

use crate::state::State;

/// Environment variable naming the descriptor of the responsiveness socket.
pub const FD_ENV: &str = "LINAUTO_SHELL_FD";
/// Environment variable set to 1 for a shell in safe mode.
pub const SAFE_MODE_ENV: &str = "LINAUTO_UI_SAFE_MODE";

/// A shell that ran this long counts as working again.
const STABLE: Duration = Duration::from_secs(60);
/// Pauses before the next start of the full shell after it ended early;
/// after the last one the safe mode follows.
const QUICK_DELAYS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];
/// Pauses, while a car is connected, before the full shell is tried again
/// in place of the safe-mode shell.
const RETRY_DELAYS: [Duration; 3] = [Duration::from_secs(120), Duration::from_secs(300), Duration::from_secs(600)];
/// Pauses before the next start of a safe-mode shell that ended early.
const SAFE_DELAYS: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(30), Duration::from_secs(300)];
/// Interval of the responsiveness check while a car is connected.
pub const PING_INTERVAL: Duration = Duration::from_secs(5);
/// A shell that leaves a check unanswered this long is killed.
pub const HANG_TIMEOUT: Duration = Duration::from_secs(20);
/// A safe-mode shell that ends by itself (exit status 0) after running at
/// least this long asks for the full shell; earlier it counts as failed.
const SAFE_EXIT_MIN: Duration = Duration::from_secs(2);
/// Time a shell gets to end after SIGTERM before SIGKILL.
const TERM_TIMEOUT: Duration = Duration::from_secs(3);

fn pick(delays: &[Duration], n: u32) -> Duration {
    delays[(n as usize).min(delays.len() - 1)]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Why {
    /// Did not answer the responsiveness check.
    Hung,
    /// Safe mode ends for another try of the full shell.
    Retry,
}

struct Running {
    child: Child,
    pid: u32,
    safe: bool,
    started: Instant,
    /// Readiness of the process descriptor (exit), or the poll timer.
    exit_source: Option<RegistrationToken>,
    socket: Option<OwnedFd>,
    socket_source: Option<RegistrationToken>,
    /// The shell answers the responsiveness check.
    checked: bool,
    /// Time of the unanswered `p`.
    ping_sent: Option<Instant>,
    /// Why the compositor ends it, once it does.
    ending: Option<Why>,
}

#[derive(Default)]
pub struct Shell {
    command: Vec<String>,
    running: Option<Running>,
    /// Early ends of the full shell in a row.
    failures: u32,
    /// Early ends of the safe-mode shell in a row.
    safe_failures: u32,
    /// Tries of the full shell in place of the safe mode during a connection.
    retries: u32,
    /// Pending start (after a pause).
    start_timer: Option<RegistrationToken>,
    /// The start the pending timer makes: safe mode or not.
    start_safe: bool,
    /// Pending try of the full shell while the safe mode runs.
    retry_timer: Option<RegistrationToken>,
    /// Responsiveness checks, while a car is connected.
    ping_timer: Option<RegistrationToken>,
    connected: bool,
    stopped: bool,
}

impl Shell {
    pub fn new(command: Vec<String>) -> Self {
        Self { command, ..Default::default() }
    }

    pub fn safe_mode(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.safe)
    }
}

/// A car is connected (Configure). The first car starts the shell; a new
/// car starts a missing shell at once and tries the full shell again in
/// place of the safe mode.
pub fn car_connected(state: &mut State) {
    let new = !state.shell.connected;
    state.shell.connected = true;
    if state.shell.command.is_empty() {
        return;
    }
    if new {
        state.shell.retries = 0;
        start_ping_timer(state);
    }
    match &state.shell.running {
        None if new || state.shell.start_timer.is_none() => {
            cancel(state, Slot::Start);
            let safe = state.shell.start_safe && !new;
            start(state, safe);
        }
        Some(r) if r.safe && new => end_safe_mode(state),
        _ => {}
    }
}

/// The car is gone (Release): no checks and no tries of the full shell
/// until the next car; the shell keeps running.
pub fn car_released(state: &mut State) {
    state.shell.connected = false;
    cancel(state, Slot::Ping);
    cancel(state, Slot::Retry);
    if let Some(r) = state.shell.running.as_mut() {
        r.ping_sent = None;
    }
}

/// Ends the shell for good (compositor exit).
pub fn stop(state: &mut State) {
    state.shell.stopped = true;
    for t in [Slot::Start, Slot::Retry, Slot::Ping] {
        cancel(state, t);
    }
    if let Some(mut r) = state.shell.running.take() {
        let _ = r.child.kill();
        let _ = r.child.wait();
    }
}

#[derive(Clone, Copy)]
enum Slot {
    Start,
    Retry,
    Ping,
}

fn cancel(state: &mut State, which: Slot) {
    let slot = match which {
        Slot::Start => &mut state.shell.start_timer,
        Slot::Retry => &mut state.shell.retry_timer,
        Slot::Ping => &mut state.shell.ping_timer,
    };
    if let Some(t) = slot.take() {
        state.loop_handle.remove(t);
    }
}

fn socket_pair() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: fds has room for the two descriptors.
    let r = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0, fds.as_mut_ptr()) };
    if r != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just created and are owned here.
    let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    // SAFETY: plain fcntl calls on descriptors owned here.
    unsafe {
        let fl = libc::fcntl(ours.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(ours.as_raw_fd(), libc::F_SETFL, fl | libc::O_NONBLOCK);
        // The shell's end is inherited; nothing else starts processes
        // between here and the start of the shell.
        libc::fcntl(theirs.as_raw_fd(), libc::F_SETFD, 0);
    }
    Ok((ours, theirs))
}

fn pidfd_open(pid: u32) -> std::io::Result<OwnedFd> {
    // SAFETY: pidfd_open takes a pid and flags and returns a new descriptor.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just created and is owned here.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

fn start(state: &mut State, safe: bool) {
    let Some(prog) = state.shell.command.first().cloned() else { return };
    let mut cmd = state.client_command(&state.shell.command);
    if safe {
        cmd.env(SAFE_MODE_ENV, "1");
    }
    let pair = match socket_pair() {
        Ok(p) => Some(p),
        Err(e) => {
            log::warn!("responsiveness socket: {e}");
            None
        }
    };
    if let Some((_, theirs)) = &pair {
        cmd.env(FD_ENV, theirs.as_raw_fd().to_string());
    }
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            log::error!("starting {prog}: {e}");
            // Counts as an early end, so that a missing program is not
            // started in a tight loop.
            after_end(state, safe, Duration::ZERO, None);
            return;
        }
    };
    let pid = child.id();
    log::info!("started {prog} (pid {pid}){}", if safe { " in safe mode" } else { "" });
    let socket = pair.map(|(ours, _theirs)| ours);
    let mut r = Running {
        child,
        pid,
        safe,
        started: Instant::now(),
        exit_source: None,
        socket_source: None,
        socket,
        checked: false,
        ping_sent: None,
        ending: None,
    };
    r.exit_source = watch_exit(state, pid);
    if let Some(s) = &r.socket {
        r.socket_source = watch_socket(state, s, pid);
    }
    state.shell.running = Some(r);
}

/// Calls [`exited`] when the process ends: readiness of its process
/// descriptor, else a poll every second.
fn watch_exit(state: &mut State, pid: u32) -> Option<RegistrationToken> {
    let res = match pidfd_open(pid) {
        Ok(fd) => state
            .loop_handle
            .insert_source(Generic::new(fd, Interest::READ, Mode::Level), move |_, _, state| {
                Ok(if reap(state, pid) { PostAction::Remove } else { PostAction::Continue })
            })
            .map_err(|e| e.error.to_string()),
        Err(e) => {
            log::debug!("pidfd_open: {e}, polling");
            state
                .loop_handle
                .insert_source(Timer::from_duration(Duration::from_secs(1)), move |_, _, state| {
                    if reap(state, pid) {
                        TimeoutAction::Drop
                    } else {
                        TimeoutAction::ToDuration(Duration::from_secs(1))
                    }
                })
                .map_err(|e| e.error.to_string())
        }
    };
    match res {
        Ok(t) => Some(t),
        Err(e) => {
            log::error!("watching the shell: {e}");
            None
        }
    }
}

fn watch_socket(state: &mut State, socket: &OwnedFd, pid: u32) -> Option<RegistrationToken> {
    let fd = match socket.try_clone() {
        Ok(fd) => fd,
        Err(e) => {
            log::warn!("responsiveness socket: {e}");
            return None;
        }
    };
    let res = state.loop_handle.insert_source(Generic::new(fd, Interest::READ, Mode::Level), move |_, fd, state| {
        let mut buf = [0u8; 16];
        loop {
            // SAFETY: reads into a local buffer from a descriptor owned by
            // this source.
            let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    return Ok(PostAction::Continue);
                }
                return Ok(PostAction::Remove);
            }
            if n == 0 {
                // The shell closed its end or ended.
                return Ok(PostAction::Remove);
            }
            let Some(r) = state.shell.running.as_mut().filter(|r| r.pid == pid) else {
                return Ok(PostAction::Remove);
            };
            for &b in &buf[..n as usize] {
                match b {
                    b'h' => {
                        if !r.checked {
                            log::debug!("shell (pid {pid}) answers responsiveness checks");
                        }
                        r.checked = true;
                    }
                    b'p' => {
                        r.checked = true;
                        r.ping_sent = None;
                    }
                    _ => {}
                }
            }
        }
    });
    match res {
        Ok(t) => Some(t),
        Err(e) => {
            log::warn!("responsiveness socket: {}", e.error);
            None
        }
    }
}

/// Reaps the shell `pid` if it ended; true if it did (or is not ours).
fn reap(state: &mut State, pid: u32) -> bool {
    let Some(r) = state.shell.running.as_mut().filter(|r| r.pid == pid) else { return true };
    match r.child.try_wait() {
        Ok(None) => false,
        Ok(Some(status)) => {
            exited(state, status);
            true
        }
        Err(e) => {
            log::error!("waiting for the shell: {e}");
            false
        }
    }
}

fn describe(status: &ExitStatus) -> String {
    if let Some(sig) = status.signal() {
        // SAFETY: strsignal returns a static string or NULL.
        let name = unsafe {
            let p = libc::strsignal(sig);
            if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() }
        };
        format!("signal {sig} ({name}){}", if status.core_dumped() { ", core dumped" } else { "" })
    } else {
        format!("exit status {}", status.code().unwrap_or(-1))
    }
}

fn exited(state: &mut State, status: ExitStatus) {
    let Some(mut r) = state.shell.running.take() else { return };
    // The exit source removes itself.
    r.exit_source = None;
    if let Some(t) = r.socket_source.take() {
        state.loop_handle.remove(t);
    }
    if state.shell.stopped {
        return;
    }
    let ran = r.started.elapsed();
    let what = if r.safe { "shell in safe mode" } else { "shell" };
    match r.ending {
        Some(Why::Hung) => log::warn!("{what} (pid {}) killed: no answer for {} s", r.pid, HANG_TIMEOUT.as_secs()),
        Some(Why::Retry) => log::info!("{what} (pid {}) ended for another try of the full shell", r.pid),
        None => log::warn!("{what} (pid {}) ended after {:.1} s: {}", r.pid, ran.as_secs_f64(), describe(&status)),
    }
    after_end(state, r.safe, ran, Some((status, r.ending)));
}

/// Decides what follows the end of a shell that ran for `ran`.
fn after_end(state: &mut State, safe: bool, ran: Duration, how: Option<(ExitStatus, Option<Why>)>) {
    if safe {
        let by_itself = ran >= SAFE_EXIT_MIN && how.is_some_and(|(s, why)| why.is_none() && s.success());
        if by_itself || how.is_some_and(|(_, why)| why == Some(Why::Retry)) {
            // Asked for the full shell, or its retry is due.
            cancel(state, Slot::Retry);
            start(state, false);
            return;
        }
        let sh = &mut state.shell;
        sh.safe_failures = if ran >= STABLE { 0 } else { sh.safe_failures + 1 };
        let delay = pick(&SAFE_DELAYS, sh.safe_failures.saturating_sub(1));
        log::info!("safe mode starts again in {:.1} s", delay.as_secs_f64());
        schedule_start(state, true, delay);
        return;
    }
    let sh = &mut state.shell;
    if ran >= STABLE {
        sh.failures = 0;
        sh.retries = 0;
    }
    sh.failures += 1;
    if (sh.failures as usize) <= QUICK_DELAYS.len() {
        let delay = QUICK_DELAYS[sh.failures as usize - 1];
        log::info!("shell starts again in {:.1} s", delay.as_secs_f64());
        schedule_start(state, false, delay);
        return;
    }
    log::warn!("shell ended early {} times in a row: safe mode", sh.failures);
    sh.safe_failures = 0;
    cancel(state, Slot::Start);
    start(state, true);
    schedule_retry(state);
}

fn schedule_start(state: &mut State, safe: bool, delay: Duration) {
    cancel(state, Slot::Start);
    state.shell.start_safe = safe;
    let res = state.loop_handle.insert_source(Timer::from_duration(delay), move |_, _, state| {
        state.shell.start_timer = None;
        if state.shell.running.is_none() && !state.shell.stopped {
            start(state, safe);
        }
        TimeoutAction::Drop
    });
    match res {
        Ok(t) => state.shell.start_timer = Some(t),
        Err(e) => log::error!("shell start timer: {}", e.error),
    }
}

/// Plans the next try of the full shell while the safe mode runs and a car
/// is connected.
fn schedule_retry(state: &mut State) {
    cancel(state, Slot::Retry);
    if !state.shell.connected {
        return;
    }
    let delay = pick(&RETRY_DELAYS, state.shell.retries);
    state.shell.retries += 1;
    log::info!("full shell tried again in {} s", delay.as_secs());
    let res = state.loop_handle.insert_source(Timer::from_duration(delay), |_, _, state| {
        state.shell.retry_timer = None;
        if state.shell.safe_mode() {
            end_safe_mode(state);
        }
        TimeoutAction::Drop
    });
    match res {
        Ok(t) => state.shell.retry_timer = Some(t),
        Err(e) => log::error!("shell retry timer: {}", e.error),
    }
}

/// Ends the safe-mode shell; the full shell follows once it is gone.
fn end_safe_mode(state: &mut State) {
    cancel(state, Slot::Retry);
    let Some(r) = state.shell.running.as_mut() else { return };
    if r.ending.is_some() {
        return;
    }
    r.ending = Some(Why::Retry);
    terminate(state);
}

/// SIGTERM to the shell, SIGKILL if it is still there after TERM_TIMEOUT.
fn terminate(state: &mut State) {
    let Some(r) = state.shell.running.as_ref() else { return };
    let pid = r.pid;
    // SAFETY: the child is not reaped yet, so the pid is still ours.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    let _ = state.loop_handle.insert_source(Timer::from_duration(TERM_TIMEOUT), move |_, _, state| {
        if let Some(r) = state.shell.running.as_mut().filter(|r| r.pid == pid) {
            log::warn!("shell (pid {pid}) still there after SIGTERM: SIGKILL");
            let _ = r.child.kill();
        }
        TimeoutAction::Drop
    });
}

fn start_ping_timer(state: &mut State) {
    cancel(state, Slot::Ping);
    let res = state.loop_handle.insert_source(Timer::from_duration(PING_INTERVAL), |_, _, state| {
        check(state);
        TimeoutAction::ToDuration(PING_INTERVAL)
    });
    match res {
        Ok(t) => state.shell.ping_timer = Some(t),
        Err(e) => log::error!("shell check timer: {}", e.error),
    }
}

/// One responsiveness check: kill a shell that left the previous one
/// unanswered too long, else ask again.
fn check(state: &mut State) {
    let Some(r) = state.shell.running.as_mut() else { return };
    if !r.checked || r.ending.is_some() {
        return;
    }
    match r.ping_sent {
        Some(t) if t.elapsed() >= HANG_TIMEOUT => {
            r.ending = Some(Why::Hung);
            let _ = r.child.kill();
        }
        Some(_) => {}
        None => {
            let Some(s) = &r.socket else { return };
            // SAFETY: sends one byte from a static buffer.
            let n = unsafe { libc::send(s.as_raw_fd(), b"p".as_ptr().cast(), 1, libc::MSG_NOSIGNAL) };
            if n == 1 {
                r.ping_sent = Some(Instant::now());
            }
        }
    }
}
