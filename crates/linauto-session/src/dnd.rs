//! "Do not disturb" of the phone.
//!
//! On: the notification inhibition of Plasma (`[DoNotDisturb] Until` in
//! `plasmanotifyrc` lies in the future; written by the Plasma Mobile quick
//! setting and the desktop notification applet), or the notification
//! server reports `Inhibited` (desktop Plasma, inhibitions by
//! applications). The file is followed with inotify, the server property
//! with its change signal; nothing is polled.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tokio::io::unix::AsyncFd;
use tokio::sync::watch;
use zbus::{proxy, Connection};

const FILE: &str = "plasmanotifyrc";
/// Longest wait for the notification server at start.
const SERVER_TIMEOUT: Duration = Duration::from_millis(500);

#[proxy(interface = "org.freedesktop.Notifications", default_service = "org.freedesktop.Notifications", default_path = "/org/freedesktop/Notifications")]
trait Notifications {
    #[zbus(property)]
    fn inhibited(&self) -> zbus::Result<bool>;
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `Until` of the `[DoNotDisturb]` group as written by KConfig for a
/// QDateTime in local time: `year,month,day,hour,minute,second[.fraction]`.
fn inhibited_until(text: &str) -> Option<SystemTime> {
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == "[DoNotDisturb]";
            continue;
        }
        if !in_group {
            continue;
        }
        let Some(v) = line.strip_prefix("Until=") else { continue };
        let f: Vec<f64> = v.split(',').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
        if f.len() < 6 {
            return None;
        }
        // SAFETY: plain C library time conversion on a local struct.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = f[0] as i32 - 1900;
        tm.tm_mon = f[1] as i32 - 1;
        tm.tm_mday = f[2] as i32;
        tm.tm_hour = f[3] as i32;
        tm.tm_min = f[4] as i32;
        tm.tm_sec = f[5] as i32;
        tm.tm_isdst = -1;
        let t = unsafe { libc::mktime(&mut tm) };
        if t < 0 {
            return None;
        }
        return Some(SystemTime::UNIX_EPOCH + Duration::from_secs(t as u64));
    }
    None
}

fn read_until(path: &Path) -> Option<SystemTime> {
    inhibited_until(&std::fs::read_to_string(path).ok()?)
}

fn inotify(dir: &Path) -> Option<AsyncFd<OwnedFd>> {
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // SAFETY: a new descriptor owned here.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let c = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()).ok()?;
    if unsafe { libc::inotify_add_watch(fd.as_raw_fd(), c.as_ptr(), libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_DELETE) } < 0 {
        return None;
    }
    // SAFETY: the descriptor stays open and unchanged inside the AsyncFd.
    unsafe { AsyncFd::register_with_interest(fd, tokio::io::Interest::READABLE) }.ok()
}

/// Waits for a change of `name` in the watched directory.
async fn file_changed(fd: &AsyncFd<OwnedFd>, name: &str) {
    let mut buf = [0u8; 4096];
    loop {
        let Ok(mut g) = fd.readable().await else { return std::future::pending().await };
        let n = match g.try_io(|f| {
            let r = unsafe { libc::read(f.as_raw_fd(), buf.as_mut_ptr() as *mut _, buf.len()) };
            if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(r as usize) }
        }) {
            Ok(Ok(n)) => n,
            Ok(Err(_)) => return std::future::pending().await,
            Err(_would_block) => continue,
        };
        let mut off = 0;
        let head = std::mem::size_of::<libc::inotify_event>();
        let mut hit = false;
        while off + head <= n {
            // SAFETY: the kernel writes whole events; read without alignment.
            let ev: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf[off..].as_ptr() as *const _) };
            let nm = &buf[off + head..(off + head + ev.len as usize).min(n)];
            let nm = nm.split(|&b| b == 0).next().unwrap_or(&[]);
            hit |= nm == name.as_bytes();
            off += head + ev.len as usize;
        }
        if hit {
            return;
        }
    }
}

/// Follows the state; the receiver holds `true` while "do not disturb" is on.
pub async fn watch(bus: Option<Connection>) -> watch::Receiver<bool> {
    let dir = config_dir();
    let path = dir.join(FILE);
    // Without caching: reading the properties at creation would start a
    // notification server through bus activation.
    let server = match &bus {
        Some(c) => NotificationsProxy::builder(c).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok(),
        None => None,
    };
    let running = match &bus {
        Some(c) => match zbus::fdo::DBusProxy::new(c).await {
            Ok(d) => d.name_has_owner("org.freedesktop.Notifications".try_into().unwrap()).await.unwrap_or(false),
            Err(_) => false,
        },
        None => false,
    };
    // The notification server of Plasma does not answer while its process
    // waits for the display (screen off): the start does not wait for it,
    // the change signal brings the state later.
    let server_on = match &server {
        Some(p) if running => match tokio::time::timeout(SERVER_TIMEOUT, p.inhibited()).await {
            Ok(r) => r.unwrap_or(false),
            Err(_) => {
                log::info!("notification server does not answer; its inhibition counts once it reports a change");
                false
            }
        },
        _ => false,
    };
    let until = read_until(&path);
    let file_on = until.is_some_and(|u| u > SystemTime::now());
    let (tx, rx) = watch::channel(file_on || server_on);
    log::info!("do not disturb {}", if file_on || server_on { "on" } else { "off" });
    tokio::spawn(async move {
        use futures_util::StreamExt;
        let notify = inotify(&dir);
        let mut changes = match &server {
            Some(p) => Some(p.receive_inhibited_changed().await),
            None => None,
        };
        let (mut until, mut server_on) = (until, server_on);
        loop {
            let now = SystemTime::now();
            let on = until.is_some_and(|u| u > now) || server_on;
            if *tx.borrow() != on {
                log::info!("do not disturb {}", if on { "on" } else { "off" });
                if tx.send(on).is_err() {
                    return;
                }
            }
            // Wake at the end of a timed inhibition (at most a day ahead,
            // then look again).
            let expiry = until.and_then(|u| u.duration_since(now).ok()).map(|d| d.min(Duration::from_secs(86400)) + Duration::from_secs(1));
            tokio::select! {
                _ = async { file_changed(notify.as_ref().unwrap(), FILE).await }, if notify.is_some() => {
                    until = read_until(&path);
                }
                Some(c) = async { changes.as_mut().unwrap().next().await }, if changes.is_some() => {
                    server_on = c.get().await.unwrap_or(false);
                }
                _ = tokio::time::sleep(expiry.unwrap_or(Duration::MAX)), if expiry.is_some() => {}
                else => std::future::pending::<()>().await,
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn until_entry() {
        let t = "[Applications][org.kde.kasts]\nSeen=true\n\n[DoNotDisturb]\nUntil=2099,12,4,19,40,12.5\n";
        assert!(inhibited_until(t).unwrap() > SystemTime::now());
        let past = "[DoNotDisturb]\nUntil=2001,1,1,0,0,0\n";
        assert!(inhibited_until(past).unwrap() < SystemTime::now());
        assert!(inhibited_until("[Other]\nUntil=2099,1,1,0,0,0\n").is_none());
        assert!(inhibited_until("[DoNotDisturb]\nUntil=\n").is_none());
    }
}
