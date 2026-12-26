//! Which application may read where and how the car drives.
//!
//! The application is known by the systemd unit its process runs in, which
//! every launcher of a desktop names after the desktop entry. The user is
//! asked once per application, with a notification on the phone; the answer
//! is kept in a file.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use zbus::{proxy, Connection, Variant};

/// The user has this long for the answer; after that the next request of the
/// application asks again.
const QUESTION: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    Denied,
    /// The user has not answered yet.
    Asking,
}

/// Decisions of the user: a table `[location]` of application ids with
/// "allow" or "deny".
fn parse(text: &str) -> BTreeMap<String, bool> {
    let table: BTreeMap<String, BTreeMap<String, String>> = toml::from_str(text).unwrap_or_default();
    let entries = table.get("location").cloned().unwrap_or_default();
    entries.into_iter().filter_map(|(app, v)| Some((app, match v.as_str() { "allow" => true, "deny" => false, _ => return None }))).collect()
}

fn file() -> PathBuf {
    crate::config::config_home().join("linauto/vehicle-access.toml")
}

/// What the user decided for an application, if anything.
pub fn decision(app: &str) -> Option<bool> {
    parse(&std::fs::read_to_string(file()).unwrap_or_default()).get(app).copied()
}

fn remember(app: &str, allow: bool) -> std::io::Result<()> {
    let file = file();
    let mut all = parse(&std::fs::read_to_string(&file).unwrap_or_default());
    all.insert(app.to_string(), allow);
    let word = |allow: bool| if allow { "allow" } else { "deny" };
    let entries: BTreeMap<_, _> = all.into_iter().map(|(app, allow)| (app, word(allow))).collect();
    let text = toml::to_string(&BTreeMap::from([("location", entries)])).map_err(std::io::Error::other)?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let new = file.with_extension("toml.new");
    std::fs::write(&new, format!("# Applications that may read position and movement of the car: allow or deny.\n{text}"))?;
    std::fs::rename(new, file)
}

/// systemd escapes characters of the id in a unit name as \xNN.
fn unescape(s: &str) -> String {
    let mut out = Vec::new();
    let mut rest = s.as_bytes();
    while let Some((&c, tail)) = rest.split_first() {
        let hex = tail.strip_prefix(b"x").and_then(|t| t.get(..2)).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex.filter(|_| c == b'\\') {
            Some(b) => {
                out.push(b);
                rest = &tail[3..];
            }
            None => {
                out.push(c);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The application a unit belongs to: `app[-<launcher>]-<id>-<random>.scope`,
/// `app[-<launcher>]-<id>[@<random>].service`, for a program started by the
/// session bus `dbus-<connection>-<name>@<random>.service`, and otherwise the
/// name of a service. `installed` tells whether there is a desktop entry.
fn app_of_unit(unit: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let base = if let Some(b) = unit.strip_suffix(".service") {
        b.split('@').next().unwrap_or(b)
    } else {
        // Other scopes hold the whole session or the tab of a terminal.
        unit.strip_suffix(".scope").filter(|b| b.starts_with("app-"))?.rsplit_once('-')?.0
    };
    if base == "user" || base.is_empty() {
        return None;
    }
    let mut candidates = Vec::new();
    if let Some(b) = base.strip_prefix("dbus-:") {
        candidates.push(unescape(b.split_once('-')?.1));
    } else {
        let b = base.strip_prefix("app-").unwrap_or(base);
        candidates.push(unescape(b));
        // Without and with a launcher in front; ids with a dash that is not
        // escaped exist as well.
        candidates.extend(b.split_once('-').map(|(_, id)| unescape(id)));
        candidates.extend(b.rsplit_once('-').map(|(_, id)| unescape(id)));
    }
    let known = candidates.iter().find(|c| installed(c)).cloned();
    known.or_else(|| candidates.into_iter().next())
}

fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(crate::config::data_home()).chain(system.split(':').map(PathBuf::from)).collect()
}

fn desktop_entry(app: &str) -> Option<PathBuf> {
    if app.contains('/') {
        return None;
    }
    data_dirs().into_iter().map(|d| d.join("applications").join(format!("{app}.desktop"))).find(|p| p.exists())
}

/// Name to show for an application.
fn display_name(app: &str, entry: Option<&Path>) -> String {
    let text = entry.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let name = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix("Name="));
    name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(app).to_string()
}

/// The application of a process; `None` for one that does not run as an
/// application, such as a command in a login session.
fn app_of_process(pid: u32) -> Option<String> {
    let cgroups = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cgroups.lines().find_map(|l| l.strip_prefix("0::"))?;
    let unit = path.rsplit('/').find(|p| p.ends_with(".service") || p.ends_with(".scope"))?;
    app_of_unit(unit, |app| desktop_entry(app).is_some())
}

/// The application that sent a message on the session bus.
pub async fn app_of_sender(conn: &Connection, header: &zbus::message::Header<'_>) -> Option<String> {
    let sender = header.sender()?.to_owned();
    let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
    let pid = dbus.get_connection_unix_process_id(sender.into()).await.ok()?;
    app_of_process(pid)
}

#[proxy(interface = "org.freedesktop.Notifications", default_service = "org.freedesktop.Notifications", default_path = "/org/freedesktop/Notifications")]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: &str, replaces: u32, icon: &str, summary: &str, body: &str, actions: &[&str], hints: HashMap<&str, Variant<'_>>, timeout: i32) -> zbus::Result<u32>;
    fn close_notification(&self, id: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

/// Asks the user and keeps the answer; `None` without one.
pub async fn ask(conn: &Connection, app: &str) -> Option<bool> {
    match tokio::time::timeout(QUESTION, question(conn, app)).await {
        Ok(Ok(answer)) => {
            if let Some(allow) = answer {
                log::info!("vehicle: the user {} position and movement of the car for {app}", if allow { "allows" } else { "denies" });
                if let Err(e) = remember(app, allow) {
                    log::warn!("vehicle: the answer is not kept: {e}");
                }
            }
            answer
        }
        Ok(Err(e)) => {
            log::warn!("vehicle: the user cannot be asked: {e}");
            None
        }
        Err(_) => None,
    }
}

async fn question(conn: &Connection, app: &str) -> zbus::Result<Option<bool>> {
    use futures_util::StreamExt;
    let entry = desktop_entry(app);
    let name = display_name(app, entry.as_deref());
    let german = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty())).is_some_and(|l| l.starts_with("de"));
    let (summary, body, allow, deny) = if german {
        ("Position des Autos", format!("{name} möchte lesen, wo und wie das Auto fährt."), "Erlauben", "Ablehnen")
    } else {
        ("Position of the car", format!("{name} wants to read where and how the car drives."), "Allow", "Deny")
    };
    let n = NotificationsProxy::builder(conn).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
    // Before the question: an answer may come at once.
    let mut invoked = n.receive_action_invoked().await?;
    let mut closed = n.receive_notification_closed().await?;
    let hints = HashMap::from([("urgency", Variant::from(1u8)), ("resident", Variant::from(true))]);
    let id = n.notify("linauto", 0, "mark-location-symbolic", summary, &body, &["allow", allow, "deny", deny], hints, 0).await?;
    loop {
        tokio::select! {
            Some(s) = invoked.next() => {
                let a = s.args()?;
                if a.id == id && (a.action == "allow" || a.action == "deny") {
                    let allow = a.action == "allow";
                    let _ = n.close_notification(id).await;
                    return Ok(Some(allow));
                }
            }
            Some(s) = closed.next() => {
                if s.args()?.id == id {
                    return Ok(None);
                }
            }
            else => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_of_applications() {
        let installed = |a: &str| ["org.example.Maps", "my-maps"].contains(&a);
        let of = |u: &str| app_of_unit(u, installed);
        assert_eq!(of("app-org.example.Maps-1234.scope").as_deref(), Some("org.example.Maps"));
        assert_eq!(of("app-org.example.Maps@0af1.service").as_deref(), Some("org.example.Maps"));
        assert_eq!(of("app-gnome-org.example.Maps-1234.scope").as_deref(), Some("org.example.Maps"));
        assert_eq!(of("app-flatpak-org.example.Maps-1234.scope").as_deref(), Some("org.example.Maps"));
        assert_eq!(of("app-my\\x2dmaps-12.scope").as_deref(), Some("my-maps"));
        assert_eq!(of("app-my-maps-12.scope").as_deref(), Some("my-maps"));
        assert_eq!(of("dbus-:1.2-org.example.Maps@3.service").as_deref(), Some("org.example.Maps"));
        assert_eq!(of("navigator.service").as_deref(), Some("navigator"));
        assert_eq!(of("session-2.scope"), None);
        assert_eq!(of("user@1000.service"), None);
        assert_eq!(of("tab(12).scope"), None);
    }

    #[test]
    fn decisions() {
        let d = parse("[location]\n\"org.example.Maps\" = \"allow\"\n\"org.example.Game\" = \"deny\"\nx = \"maybe\"\n");
        assert_eq!(d.get("org.example.Maps"), Some(&true));
        assert_eq!(d.get("org.example.Game"), Some(&false));
        assert_eq!(d.len(), 2);
        assert!(parse("broken").is_empty());
    }
}
