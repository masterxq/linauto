//! Media players on the session bus (MPRIS).

use zbus::{proxy, Connection};

const PREFIX: &str = "org.mpris.MediaPlayer2.";

#[proxy(interface = "org.mpris.MediaPlayer2.Player", default_path = "/org/mpris/MediaPlayer2")]
trait Player {
    fn play(&self) -> zbus::Result<()>;
    fn pause(&self) -> zbus::Result<()>;
    fn play_pause(&self) -> zbus::Result<()>;
    fn next(&self) -> zbus::Result<()>;
    fn previous(&self) -> zbus::Result<()>;
    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;
}

async fn players(conn: &Connection) -> Vec<String> {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else { return Vec::new() };
    let Ok(names) = dbus.list_names().await else { return Vec::new() };
    names.into_iter().map(|n| n.to_string()).filter(|n| n.starts_with(PREFIX)).collect()
}

async fn player<'a>(conn: &'a Connection, name: &'a str) -> Option<PlayerProxy<'a>> {
    PlayerProxy::builder(conn).destination(name).cache_properties(zbus::proxy::CacheProperties::No).build().await.ok()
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

pub enum Action {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
}

/// Sends a media key to the playing player, otherwise to the first one.
pub async fn media_key(conn: &Connection, action: Action) {
    let names = players(conn).await;
    let mut target = None;
    for name in &names {
        if let Some(p) = player(conn, name).await {
            if p.playback_status().await.is_ok_and(|s| s == "Playing") {
                target = Some(p);
                break;
            }
        }
    }
    if target.is_none() {
        if let Some(n) = names.first() {
            target = player(conn, n).await;
        }
    }
    let Some(p) = target else { return };
    let r = match action {
        Action::PlayPause => p.play_pause().await,
        Action::Play => p.play().await,
        Action::Pause => p.pause().await,
        Action::Next => p.next().await,
        Action::Previous => p.previous().await,
    };
    if let Err(e) = r {
        log::warn!("media key: {e}");
    }
}
