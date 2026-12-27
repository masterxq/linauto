//! Which application may read where and how the car drives.
//!
//! Applications may unless the user switched one of them, or all, off. This
//! is an overview and a switch, not a protection: a program of the same user
//! can change the file and take the name of another application.
//!
//! The application is known by the systemd unit its process runs in, which
//! every launcher of a desktop names after the desktop entry. Those that read
//! are noted in a file; the settings page shows and changes it through
//! `linauto-session --vehicle-access`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use zbus::Connection;

/// Page of the settings module with the applications.
const SETTINGS: &str = "systemsettings://kcm_linauto/vehicle";

/// The file: what the user chose for all applications, if anything, and the
/// applications that read or were switched, with whether they may.
#[derive(Debug, Default, PartialEq)]
pub struct Choices {
    all: Option<bool>,
    apps: BTreeMap<String, bool>,
}

impl Choices {
    /// Tables `[all]` and `[location]`, the latter by application id, with
    /// "allow" or "deny".
    fn parse(text: &str) -> Self {
        let mut tables: BTreeMap<String, BTreeMap<String, String>> = toml::from_str(text).unwrap_or_default();
        let mut table = |name: &str| -> BTreeMap<String, bool> {
            let entries = tables.remove(name).unwrap_or_default();
            entries.into_iter().filter_map(|(k, v)| Some((k, match v.as_str() { "allow" => true, "deny" => false, _ => return None }))).collect()
        };
        Self { all: table("all").remove("location"), apps: table("location") }
    }

    pub fn load() -> Self {
        Self::parse(&std::fs::read_to_string(file()).unwrap_or_default())
    }

    fn text(&self) -> String {
        let word = |allow: bool| if allow { "allow" } else { "deny" };
        let mut tables = BTreeMap::new();
        if let Some(all) = self.all {
            tables.insert("all", BTreeMap::from([("location", word(all))]));
        }
        tables.insert("location", self.apps.iter().map(|(app, allow)| (app.as_str(), word(*allow))).collect());
        format!("# Applications that read position and movement of the car: allow or deny.\n{}", toml::to_string(&tables).unwrap_or_default())
    }

    fn save(&self) -> std::io::Result<()> {
        let file = file();
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        // The session and the settings page may both write.
        let new = file.with_extension(format!("toml.{}", std::process::id()));
        std::fs::write(&new, self.text())?;
        std::fs::rename(new, file)
    }

    /// Whether an application may read; `default` counts while the user
    /// chose nothing for all.
    pub fn allows(&self, app: &str, default: bool) -> bool {
        self.all.unwrap_or(default) && self.apps.get(app).copied().unwrap_or(true)
    }
}

fn file() -> PathBuf {
    crate::config::config_home().join("linauto/vehicle-access.toml")
}

/// An application wants to read: the settings page lists it from now on.
pub fn note(app: &str) {
    let mut c = Choices::load();
    if !c.apps.contains_key(app) {
        c.apps.insert(app.to_string(), true);
        if let Err(e) = c.save() {
            log::warn!("vehicle: {app} is not noted: {e}");
        }
    }
}

/// `linauto-session --vehicle-access …`: the choices for the settings page
/// as JSON, or a change of them, which counts at once.
pub async fn command(args: &[String], default: bool) -> anyhow::Result<()> {
    let mut c = Choices::load();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["list"] => {
            let apps: Vec<_> = c.apps.iter().map(|(app, allow)| serde_json::json!({ "app": app, "allowed": allow })).collect();
            println!("{}", serde_json::json!({ "allowed": c.all.unwrap_or(default), "apps": apps }));
            return Ok(());
        }
        [word @ ("allow" | "deny"), "--all"] => c.all = Some(word == "allow"),
        [word @ ("allow" | "deny"), app] => {
            c.apps.insert(app.to_string(), word == "allow");
        }
        _ => anyhow::bail!("usage: linauto-session --vehicle-access list | allow APP | deny APP | allow --all | deny --all"),
    }
    c.save()?;
    // Without a running session the file is enough.
    if let Ok(conn) = Connection::session().await {
        let _ = conn.call_method(Some(crate::bus::BUS_NAME), crate::bus::OBJECT_PATH, Some("org.linauto.Session1"), "ReloadSettings", &()).await;
    }
    Ok(())
}

/// Opens the settings page with the applications.
pub fn show_settings(token: &str) -> std::io::Result<()> {
    let mut c = std::process::Command::new("plasma-open-settings");
    c.arg(SETTINGS).stdin(std::process::Stdio::null());
    if !token.is_empty() {
        c.env("XDG_ACTIVATION_TOKEN", token);
    }
    // It starts the settings in a unit of their own and ends.
    let mut child = c.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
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

/// The application of a process. One that does not run as an application,
/// such as a command in a login session, goes by the name of its program.
fn app_of_process(pid: u32) -> Option<String> {
    let cgroups = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let unit = cgroups.lines().find_map(|l| l.strip_prefix("0::")).and_then(|path| path.rsplit('/').find(|p| p.ends_with(".service") || p.ends_with(".scope")));
    unit.and_then(|u| app_of_unit(u, |app| desktop_entry(app).is_some())).or_else(|| {
        let program = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        Some(program.file_name()?.to_string_lossy().into_owned())
    })
}

/// The application that sent a message on the session bus.
pub async fn app_of_sender(conn: &Connection, header: &zbus::message::Header<'_>) -> String {
    sender(conn, header).await.unwrap_or_else(|| "unknown".into())
}

async fn sender(conn: &Connection, header: &zbus::message::Header<'_>) -> Option<String> {
    let sender = header.sender()?.to_owned();
    let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
    let pid = dbus.get_connection_unix_process_id(sender.into()).await.ok()?;
    app_of_process(pid)
}

/// Refuses callers other than the car user interface (the owner of
/// `org.linauto.Host`).
pub async fn user_interface_only(conn: &zbus::Connection, header: &zbus::message::Header<'_>) -> zbus::fdo::Result<()> {
    let host = zbus::names::BusName::try_from("org.linauto.Host").map_err(zbus::Error::from)?;
    let owner = zbus::fdo::DBusProxy::new(conn).await?.get_name_owner(host).await?;
    if header.sender().is_none_or(|s| *s != *owner) {
        return Err(zbus::fdo::Error::AccessDenied("for the car user interface only".into()));
    }
    Ok(())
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
    fn choices() {
        // As versions that asked wrote it.
        let mut c = Choices::parse("[location]\n\"org.example.Maps\" = \"allow\"\n\"org.example.Game\" = \"deny\"\nx = \"maybe\"\n");
        assert_eq!(c.apps.len(), 2);
        assert!(c.allows("org.example.Maps", true) && c.allows("org.example.New", true) && !c.allows("org.example.Game", true));
        assert!(!c.allows("org.example.Maps", false));
        c.all = Some(true);
        assert!(c.allows("org.example.Maps", false) && !c.allows("org.example.Game", false));
        c.all = Some(false);
        assert!(!c.allows("org.example.Maps", true));
        assert_eq!(Choices::parse(&c.text()), c);
        assert_eq!(Choices::parse("broken"), Choices::default());
    }
}
