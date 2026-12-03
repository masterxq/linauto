//! D-Bus: session state for the car shell, login session lock state.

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
        }
    });
    Ok(conn)
}

#[proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1/session/auto"
)]
trait LoginSession {
    #[zbus(property)]
    fn locked_hint(&self) -> zbus::Result<bool>;
}

/// Lock state of the login session, as a watch channel. `None` if logind
/// is not reachable.
pub async fn lock_state() -> Option<watch::Receiver<bool>> {
    let conn = Connection::system().await.ok()?;
    let proxy = LoginSessionProxy::new(&conn).await.ok()?;
    let locked = proxy.locked_hint().await.ok()?;
    let (tx, rx) = watch::channel(locked);
    tokio::spawn(async move {
        use futures_util::StreamExt;
        let mut changes = proxy.receive_locked_hint_changed().await;
        let _conn = conn;
        while let Some(c) = changes.next().await {
            if let Ok(v) = c.get().await {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    Some(rx)
}
