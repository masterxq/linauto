//! D-Bus interface `org.linauto.Car1` for the car shell.

use smithay::reexports::calloop::channel::{self, Sender};
use tokio::sync::{oneshot, watch};
use zbus::interface;

pub const BUS_NAME: &str = "org.linauto.Car";
pub const OBJECT_PATH: &str = "/org/linauto/Car";

pub enum Command {
    ShowHome,
    Back,
    Activate(String, oneshot::Sender<bool>),
}

#[derive(Clone, Default, PartialEq)]
struct Windows {
    active: String,
    all: Vec<String>,
    back: bool,
}

/// Publishes the window list; cheap to call from the compositor loop.
pub struct Publisher {
    tx: Option<watch::Sender<Windows>>,
}

impl Publisher {
    pub fn publish(&self, active: String, all: Vec<String>, back: bool) {
        if let Some(tx) = &self.tx {
            tx.send_if_modified(|w| {
                let new = Windows { active: active.clone(), all: all.clone(), back };
                let changed = *w != new;
                *w = new;
                changed
            });
        }
    }
}

struct CarIface {
    commands: Sender<Command>,
    windows: Windows,
}

#[interface(name = "org.linauto.Car1")]
impl CarIface {
    /// Hides all application windows.
    fn show_home(&self) {
        let _ = self.commands.send(Command::ShowHome);
    }

    /// Sends "back" to the active application.
    fn back(&self) {
        let _ = self.commands.send(Command::Back);
    }

    /// Shows the window of `app_id`; false if the application has none.
    async fn activate(&self, app_id: String) -> bool {
        let (tx, rx) = oneshot::channel();
        if self.commands.send(Command::Activate(app_id, tx)).is_err() {
            return false;
        }
        rx.await.unwrap_or(false)
    }

    #[zbus(property)]
    fn active_app(&self) -> String {
        self.windows.active.clone()
    }

    #[zbus(property)]
    fn apps(&self) -> Vec<String> {
        self.windows.all.clone()
    }

    /// Back has an effect in the active application (applications that
    /// do not report it get a key and count as true).
    #[zbus(property)]
    fn back_available(&self) -> bool {
        self.windows.back
    }
}

/// Starts the D-Bus service in its own thread. Commands arrive on the
/// returned calloop channel.
pub fn start() -> (Publisher, channel::Channel<Command>) {
    let (cmd_tx, cmd_rx) = channel::channel();
    let (win_tx, mut win_rx) = watch::channel(Windows::default());
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => return log::warn!("D-Bus thread: {e}"),
        };
        rt.block_on(async move {
            let iface = CarIface { commands: cmd_tx, windows: Windows::default() };
            let conn = match zbus::connection::Builder::session().name(BUS_NAME).serve_at(OBJECT_PATH, iface).build().await {
                Ok(c) => c,
                Err(e) => return log::warn!("session bus not available: {e}"),
            };
            log::info!("{BUS_NAME} registered on the session bus");
            let Ok(iref) = conn.object_server().interface::<_, CarIface>(OBJECT_PATH).await else { return };
            while win_rx.changed().await.is_ok() {
                let new = win_rx.borrow_and_update().clone();
                let old = std::mem::replace(&mut iref.get_mut().await.windows, new.clone());
                let i = iref.get().await;
                if old.active != new.active {
                    let _ = i.active_app_changed(iref.signal_emitter()).await;
                }
                if old.all != new.all {
                    let _ = i.apps_changed(iref.signal_emitter()).await;
                }
                if old.back != new.back {
                    let _ = i.back_available_changed(iref.signal_emitter()).await;
                }
            }
        });
    });
    (Publisher { tx: Some(win_tx) }, cmd_rx)
}
