//! Media players on the session bus (MPRIS).

use std::collections::HashMap;

use zbus::{proxy, Connection, OwnedVariant};

use crate::media::Action;

pub const PREFIX: &str = "org.mpris.MediaPlayer2.";
pub const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// A player that hangs does not hold up the others.
const READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

#[proxy(interface = "org.mpris.MediaPlayer2.Player", default_path = "/org/mpris/MediaPlayer2")]
trait Player {
    fn play(&self) -> zbus::Result<()>;
    fn pause(&self) -> zbus::Result<()>;
    fn next(&self) -> zbus::Result<()>;
    fn previous(&self) -> zbus::Result<()>;
    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;
}

/// Bus names of all players.
pub async fn players(conn: &Connection) -> Vec<String> {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else { return Vec::new() };
    let Ok(names) = dbus.list_names().await else { return Vec::new() };
    names.into_iter().map(|n| n.to_string()).filter(|n| n.starts_with(PREFIX)).collect()
}

async fn player<'a>(conn: &'a Connection, name: &'a str) -> Option<PlayerProxy<'a>> {
    PlayerProxy::builder(conn).destination(name).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()
}

/// Unique name and all properties of a player.
pub async fn read(conn: &Connection, name: &str) -> Option<(String, HashMap<String, OwnedVariant>)> {
    let read = async {
        let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
        let owner = dbus.get_name_owner(name.try_into().ok()?).await.ok()?.to_string();
        let mut all = HashMap::new();
        for iface in ["org.mpris.MediaPlayer2", PLAYER] {
            let r = conn.call_method(Some(name), PATH, Some("org.freedesktop.DBus.Properties"), "GetAll", &(iface,)).await.ok()?;
            all.extend(r.body().deserialize::<HashMap<String, OwnedVariant>>().ok()?);
        }
        Some((owner, all))
    };
    tokio::time::timeout(READ_LIMIT, read).await.ok().flatten()
}

/// Pauses every playing player; returns their bus names.
pub async fn pause_playing(conn: &Connection) -> Vec<String> {
    let mut paused = Vec::new();
    for name in players(conn).await {
        let Some(p) = player(conn, &name).await else { continue };
        if p.playback_status().await.is_ok_and(|s| s == "Playing") && p.pause().await.is_ok() {
            log::info!("paused {name}");
            paused.push(name);
        }
    }
    paused
}

/// Resumes the given players.
pub async fn resume(conn: &Connection, names: &[String]) {
    for name in names {
        if let Some(p) = player(conn, name).await {
            if p.play().await.is_ok() {
                log::info!("resumed {name}");
            }
        }
    }
}

/// Sends a command to a player, without waiting for its answer.
pub async fn send(conn: &Connection, name: &str, action: Action) {
    let method = match action {
        Action::PlayPause => "PlayPause",
        Action::Play => "Play",
        Action::Pause => "Pause",
        Action::Next => "Next",
        Action::Previous => "Previous",
    };
    let (conn, name) = (conn.clone(), name.to_string());
    tokio::spawn(async move {
        if let Err(e) = conn.call_method(Some(name.as_str()), PATH, Some(PLAYER), method, &()).await {
            log::warn!("{method} to {name}: {e}");
        }
    });
}
