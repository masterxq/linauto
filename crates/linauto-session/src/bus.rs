//! D-Bus: session state for the car user interface, login session lock state.

use anyhow::Result;
use tokio::sync::watch;
use zbus::object_server::SignalEmitter;
use zbus::{interface, proxy, Connection};

pub const BUS_NAME: &str = "org.linauto.Session";
pub const OBJECT_PATH: &str = "/org/linauto/Session";

/// State published on the session bus.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub connected: bool,
    pub car_name: String,
    /// Keys the car is recognised by, the most specific first (`car_keys`).
    pub car_keys: Vec<String>,
    /// Pixels per inch of the picture, as the car states them; 0 without a car.
    pub density: u32,
    pub night_mode: bool,
    pub driving_status: i32,
    pub audio_focus: i32,
    /// Charge or fuel level in percent, if the car reports it.
    pub charge: Option<i32>,
    /// Range in kilometres, if the car reports it.
    pub range: Option<i32>,
    /// "Do not disturb" of the phone is on: no messages, calls, contacts
    /// or notification sounds in the car.
    pub do_not_disturb: bool,
    /// Whether calls reach the car over Bluetooth.
    pub hands_free: crate::bluetooth::HandsFree,
}

/// FNV-1a: the keys end up in configuration files and must not change.
pub fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Keys a car is recognised by, the most specific first: the identifier
/// the car gives itself (as a hash: it may be a serial number), then make,
/// model, year and head unit, which survive a reset of the head unit.
pub fn car_keys(vehicle_id: &str, model: &[&str]) -> Vec<String> {
    let hash = fnv1a;
    let mut keys = Vec::new();
    if !vehicle_id.trim().is_empty() {
        keys.push(format!("id-{:016x}", hash(vehicle_id.trim())));
    }
    let model: Vec<&str> = model.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if !model.is_empty() {
        keys.push(format!("model-{:016x}", hash(&model.join("\n").to_lowercase())));
    }
    keys
}

pub enum Request {
    Disconnect,
}

struct SessionIface {
    state: State,
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    settings: watch::Sender<u64>,
    details: crate::details::Shared,
    vehicle: crate::vehicle::Vehicle,
    call: watch::Sender<Option<crate::calls::Call>>,
}

#[interface(name = "org.linauto.Session1")]
impl SessionIface {
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.state.connected
    }

    #[zbus(property)]
    fn car_name(&self) -> String {
        self.state.car_name.clone()
    }

    /// Keys to store settings of this car under, the most specific first:
    /// one of the car itself if it names itself, one of its model. Stable
    /// over sessions and pairings.
    #[zbus(property)]
    fn car_keys(&self) -> Vec<String> {
        self.state.car_keys.clone()
    }

    /// Pixels per inch of the car display, as the car states them for the
    /// picture it gets (0 without a car). 160 is the size the car wants
    /// drawn 1:1; the car user interface sizes itself by it.
    #[zbus(property)]
    fn density(&self) -> u32 {
        self.state.density
    }

    #[zbus(property)]
    fn night_mode(&self) -> bool {
        self.state.night_mode
    }

    /// Bit mask of driving restrictions reported by the car (0 = none).
    #[zbus(property)]
    fn driving_status(&self) -> i32 {
        self.state.driving_status
    }

    /// Charge or fuel level of the car in percent, -1 if it does not
    /// report it.
    #[zbus(property)]
    fn charge(&self) -> i32 {
        self.state.charge.unwrap_or(-1)
    }

    /// Range of the car in kilometres, -1 if it does not report it.
    #[zbus(property)]
    fn range(&self) -> i32 {
        self.state.range.unwrap_or(-1)
    }

    /// Technical details of the connection for display, empty without a
    /// car. The entries are not a stable interface.
    fn diagnostics(&self) -> std::collections::HashMap<String, zbus::OwnedVariant> {
        self.details.lock().unwrap().as_ref().map(|d| d.map()).unwrap_or_default()
    }

    /// "Do not disturb" of the phone; the car shows no messages, calls or
    /// contacts and plays no notification sounds while it is on.
    #[zbus(property)]
    fn do_not_disturb(&self) -> bool {
        self.state.do_not_disturb
    }

    /// Whether calls reach the hands-free unit of the car: `connecting`,
    /// `connected`, `missing` (not connected for a while, calls stay on the
    /// phone), or empty if there is nothing to say.
    #[zbus(property)]
    fn hands_free(&self) -> String {
        self.state.hands_free.name().into()
    }

    /// The call the car shows on its own displays as well, for the car user
    /// interface (the owner of `org.linauto.Host`) only: `state` (`ringing`,
    /// `waiting`, `active` or `held`), `name`, `number` and `since` (seconds
    /// since 1970); empty without a call.
    async fn show_call(
        &self,
        call: std::collections::HashMap<String, zbus::OwnedVariant>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> zbus::fdo::Result<()> {
        crate::access::user_interface_only(conn, &header).await?;
        self.call.send_replace(crate::calls::Call::from_map(&call));
        Ok(())
    }

    fn disconnect(&self) {
        let _ = self.requests.send(Request::Disconnect);
    }

    /// The settings page changed what the user chose for the ways to the
    /// car or the applications that read its position; it counts from now on.
    fn reload_settings(&self) {
        self.vehicle.reload();
        self.settings.send_modify(|n| *n += 1);
    }
}

/// Publishes `org.linauto.Session` and mirrors every change of `state`.
pub async fn serve(
    mut state: watch::Receiver<State>,
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    settings: watch::Sender<u64>,
    details: crate::details::Shared,
    vehicle: crate::vehicle::Vehicle,
    navigation: crate::navigation::Navigation,
    call: watch::Sender<Option<crate::calls::Call>>,
) -> Result<Connection> {
    let iface = SessionIface { state: state.borrow().clone(), requests, settings, details, vehicle: vehicle.clone(), call };
    let (mut offered, mut shown) = (vehicle.offered(), navigation.shown());
    let conn = zbus::connection::Builder::session()
        .name(BUS_NAME)
        .serve_at(OBJECT_PATH, iface)
        .serve_at(OBJECT_PATH, crate::vehicle::Iface(vehicle))
        .serve_at(OBJECT_PATH, crate::navigation::Iface(navigation))
        .build()
        .await?;
    let c = conn.clone();
    tokio::spawn(async move {
        let server = c.object_server();
        let Ok(v) = server.interface::<_, crate::vehicle::Iface>(OBJECT_PATH).await else { return };
        let Ok(n) = server.interface::<_, crate::navigation::Iface>(OBJECT_PATH).await else { return };
        let mut old = shown.borrow_and_update().clone();
        loop {
            tokio::select! {
                Ok(()) = offered.changed() => {
                    let _ = v.get().await.sensors_changed(v.signal_emitter()).await;
                }
                Ok(()) = shown.changed() => {
                    let new = shown.borrow_and_update().clone();
                    if old.guide != new.guide {
                        let _ = n.get().await.active_guide_changed(n.signal_emitter()).await;
                    }
                    if old.cluster != new.cluster {
                        let _ = n.get().await.cluster_changed(n.signal_emitter()).await;
                    }
                    old = new;
                }
                else => return,
            }
        }
    });
    let c = conn.clone();
    tokio::spawn(async move {
        let Ok(iref) = c.object_server().interface::<_, SessionIface>(OBJECT_PATH).await else { return };
        while state.changed().await.is_ok() {
            let new = state.borrow_and_update().clone();
            let old = std::mem::replace(&mut iref.get_mut().await.state, new.clone());
            let e: &SignalEmitter<'_> = iref.signal_emitter();
            let i = iref.get().await;
            if old.connected != new.connected {
                let _ = i.connected_changed(e).await;
            }
            if old.car_name != new.car_name {
                let _ = i.car_name_changed(e).await;
            }
            if old.car_keys != new.car_keys {
                let _ = i.car_keys_changed(e).await;
            }
            if old.density != new.density {
                let _ = i.density_changed(e).await;
            }
            if old.night_mode != new.night_mode {
                let _ = i.night_mode_changed(e).await;
            }
            if old.driving_status != new.driving_status {
                let _ = i.driving_status_changed(e).await;
            }
            if old.charge != new.charge {
                let _ = i.charge_changed(e).await;
            }
            if old.range != new.range {
                let _ = i.range_changed(e).await;
            }
            if old.do_not_disturb != new.do_not_disturb {
                let _ = i.do_not_disturb_changed(e).await;
            }
            if old.hands_free != new.hands_free {
                let _ = i.hands_free_changed(e).await;
            }
        }
    });
    Ok(conn)
}

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait LoginManager {
    fn get_session(&self, session_id: &str) -> zbus::Result<zbus::OwnedObjectPath>;
    fn get_user(&self, uid: u32) -> zbus::Result<zbus::OwnedObjectPath>;
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<zbus::OwnedFd>;
}

/// Blocks system sleep while the returned descriptor is open (the screen
/// of the phone may still turn off). `None` if logind refuses or is
/// missing.
pub async fn inhibit_sleep() -> Option<zbus::OwnedFd> {
    let conn = Connection::system().await.ok()?;
    let m = LoginManagerProxy::new(&conn).await.ok()?;
    match m.inhibit("sleep", "linauto", "Projecting to the car", "block").await {
        Ok(fd) => Some(fd),
        Err(e) => {
            log::warn!("sleep inhibitor refused: {e}");
            None
        }
    }
}

#[proxy(interface = "org.freedesktop.login1.User", default_service = "org.freedesktop.login1")]
trait LoginUser {
    #[zbus(property)]
    fn display(&self) -> zbus::Result<(String, zbus::OwnedObjectPath)>;
}

#[proxy(interface = "org.freedesktop.login1.Session", default_service = "org.freedesktop.login1")]
trait LoginSession {
    #[zbus(property)]
    fn locked_hint(&self) -> zbus::Result<bool>;
}

/// Object path of the login session to follow: the caller's session, else
/// (a user service runs outside of it) the graphical session of the user.
/// Property change signals carry this path, not the "auto" alias.
async fn session_path(conn: &Connection) -> zbus::Result<zbus::OwnedObjectPath> {
    let m = LoginManagerProxy::new(conn).await?;
    match m.get_session("auto").await {
        Ok(p) => Ok(p),
        Err(e) => {
            log::debug!("login session of the caller: {e}");
            let user = m.get_user(unsafe { libc::getuid() }).await?;
            let (_, p) = LoginUserProxy::builder(conn).path(user).build().await?.display().await?;
            Ok(p)
        }
    }
}

/// Lock state of the login session, as a watch channel. `None` if logind
/// is not reachable.
pub async fn lock_state() -> Option<watch::Receiver<bool>> {
    let conn = match Connection::system().await {
        Ok(c) => c,
        Err(e) => {
            log::warn!("system bus: {e}");
            return None;
        }
    };
    let path = match session_path(&conn).await {
        Ok(p) => p,
        Err(e) => {
            log::warn!("login session not found: {e}");
            return None;
        }
    };
    log::info!("following the lock state of {}", path.as_str());
    let proxy = LoginSessionProxy::builder(&conn).path(path).build().await.ok()?;
    let locked = proxy.locked_hint().await.ok()?;
    let (tx, rx) = watch::channel(locked);
    tokio::spawn(async move {
        use futures_util::StreamExt;
        let mut changes = proxy.receive_locked_hint_changed().await;
        let _conn = conn;
        while let Some(c) = changes.next().await {
            if let Ok(v) = c.get().await {
                log::info!("phone {}", if v { "locked" } else { "unlocked" });
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    Some(rx)
}

#[cfg(test)]
mod tests {
    #[test]
    fn car_keys() {
        let k = super::car_keys(" abc ", &["Make", "Model", "", "Unit"]);
        assert_eq!(k.len(), 2);
        assert_eq!(k[0], super::car_keys("abc", &[])[0]);
        assert_eq!(k[1], super::car_keys("", &["make ", "model", "unit"])[0]);
        assert_eq!(super::car_keys("a", &[])[0], "id-af63dc4c8601ec8c");
        assert!(super::car_keys("", &["", " "]).is_empty());
    }
}
