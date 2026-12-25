//! D-Bus interface `org.linauto.Car1` for the car user interface.

use smithay::reexports::calloop::channel::{self, Sender};
use tokio::sync::{mpsc, oneshot, watch};
use zbus::interface;
use zbus::object_server::SignalEmitter;

pub const BUS_NAME: &str = "org.linauto.Car";
pub const OBJECT_PATH: &str = "/org/linauto/Car";

/// Technical details of making the pictures, by name.
pub type Details = std::collections::HashMap<String, zbus::OwnedVariant>;

pub enum Command {
    ShowHome,
    Back,
    Activate(String, oneshot::Sender<bool>),
    Diagnostics(oneshot::Sender<Details>),
}

#[derive(Clone, Default, PartialEq)]
struct Windows {
    active: String,
    all: Vec<String>,
    back: bool,
    /// Parts of the encoded picture outside the output, in logical
    /// pixels: top, right, bottom, left.
    margins: (i32, i32, i32, i32),
}

/// Signals for the user interface.
enum Event {
    HomeRequested,
    Key(u32),
}

/// Publishes the window list and events; cheap to call from the
/// compositor loop.
pub struct Publisher {
    tx: watch::Sender<Windows>,
    events: mpsc::UnboundedSender<Event>,
}

impl Publisher {
    pub fn publish(&self, active: String, all: Vec<String>, back: bool) {
        self.tx.send_if_modified(|w| {
            let changed = w.active != active || w.all != all || w.back != back;
            w.active = active;
            w.all = all;
            w.back = back;
            changed
        });
    }

    pub fn margins(&self, margins: (i32, i32, i32, i32)) {
        self.tx.send_if_modified(|w| std::mem::replace(&mut w.margins, margins) != margins);
    }

    /// The car's home key while no application window is shown.
    pub fn home_requested(&self) {
        let _ = self.events.send(Event::HomeRequested);
    }

    /// A key of the car without a meaning in the compositor.
    pub fn key(&self, code: u32) {
        let _ = self.events.send(Event::Key(code));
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

    /// Technical details of how the pictures are made, for display. The
    /// entries are not a stable interface.
    async fn diagnostics(&self) -> Details {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Diagnostics(tx));
        rx.await.unwrap_or_default()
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

    /// Parts of the picture sent to the car that lie outside the output
    /// (top, right, bottom, left, logical pixels). The car does not show
    /// them; a surface that extends over them by negative layer margins
    /// covers the whole picture and can be encoded without composition.
    #[zbus(property)]
    fn picture_margins(&self) -> (i32, i32, i32, i32) {
        self.windows.margins
    }

    /// The car's home key was pressed while the user interface was shown.
    #[zbus(signal)]
    async fn home_requested(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    /// A key of the car that the compositor does not handle (Android key
    /// code), on press.
    #[zbus(signal)]
    async fn key(emitter: &SignalEmitter<'_>, code: u32) -> zbus::Result<()>;
}

/// Starts the D-Bus service in its own thread. Commands arrive on the
/// returned calloop channel.
pub fn start() -> (Publisher, channel::Channel<Command>) {
    let (cmd_tx, cmd_rx) = channel::channel();
    let (win_tx, mut win_rx) = watch::channel(Windows::default());
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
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
            loop {
                tokio::select! {
                    ev = ev_rx.recv() => {
                        let res = match ev {
                            Some(Event::HomeRequested) => CarIface::home_requested(iref.signal_emitter()).await,
                            Some(Event::Key(code)) => CarIface::key(iref.signal_emitter(), code).await,
                            None => break,
                        };
                        if let Err(e) = res {
                            log::debug!("signal: {e}");
                        }
                        continue;
                    }
                    changed = win_rx.changed() => if changed.is_err() { break },
                }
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
                if old.margins != new.margins {
                    let _ = i.picture_margins_changed(iref.signal_emitter()).await;
                }
            }
        });
    });
    (Publisher { tx: win_tx, events: ev_tx }, cmd_rx)
}
