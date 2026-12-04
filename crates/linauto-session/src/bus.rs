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
    pub night_mode: bool,
    pub driving_status: i32,
    pub audio_focus: i32,
    /// "Do not disturb" of the phone is on: no messages, calls, contacts
    /// or notification sounds in the car.
    pub do_not_disturb: bool,
}

pub enum Request {
    Disconnect,
}

struct SessionIface {
    state: State,
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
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

    #[zbus(property)]
    fn night_mode(&self) -> bool {
        self.state.night_mode
    }

    /// Bit mask of driving restrictions reported by the car (0 = none).
    #[zbus(property)]
    fn driving_status(&self) -> i32 {
        self.state.driving_status
    }

    /// "Do not disturb" of the phone; the car shows no messages, calls or
    /// contacts and plays no notification sounds while it is on.
    #[zbus(property)]
    fn do_not_disturb(&self) -> bool {
        self.state.do_not_disturb
    }

    fn disconnect(&self) {
        let _ = self.requests.send(Request::Disconnect);
    }
}

/// Publishes `org.linauto.Session` and mirrors every change of `state`.
pub async fn serve(
    mut state: watch::Receiver<State>,
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
) -> Result<Connection> {
    let iface = SessionIface { state: state.borrow().clone(), requests };
    let conn = zbus::connection::Builder::session().name(BUS_NAME).serve_at(OBJECT_PATH, iface).build().await?;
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
            if old.night_mode != new.night_mode {
                let _ = i.night_mode_changed(e).await;
            }
            if old.driving_status != new.driving_status {
                let _ = i.driving_status_changed(e).await;
            }
            if old.do_not_disturb != new.do_not_disturb {
                let _ = i.do_not_disturb_changed(e).await;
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
