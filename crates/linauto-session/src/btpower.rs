//! Bluetooth that was off is on while a car is connected, and off again
//! afterwards.
//!
//! What was switched on is noted once for the whole program and in a state
//! file, not per connection: a car that comes back within a short time (a
//! loose cable, a restart of the head unit) finds Bluetooth still on, and
//! after a crash or a restart of the phone the file tells that it is to be
//! switched off.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use zbus::proxy::CacheProperties;
use zbus::{Connection, OwnedObjectPath};

use crate::bluetooth::{adapters, AdapterProxy};

/// Bluetooth stays on for so long after a car left.
const GRACE: Duration = Duration::from_secs(20);
/// Longest wait until the adapter is on or off.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(8);

/// Blocks (`true`) or releases the radio switch of Bluetooth.
type Radio = Arc<dyn Fn(bool) -> bool + Send + Sync>;

#[derive(Default)]
struct State {
    /// Switched on here, to be switched off again; with it whether the
    /// radio switch was released.
    on: Option<bool>,
    /// The user switched it off while a car was connected.
    refused: bool,
    /// Connections that want it on.
    users: u32,
    /// Counts the connections, so that an old timer does nothing.
    turn: u64,
}

struct Inner {
    state: Mutex<State>,
    /// Held while the adapter is switched, so that on and off do not cross.
    switching: tokio::sync::Mutex<()>,
    file: PathBuf,
    grace: Duration,
    radio: Radio,
    /// The system bus if not given.
    conn: Option<Connection>,
}

#[derive(Clone)]
pub struct Power(Arc<Inner>);

/// A connection to a car; Bluetooth is put back some time after the last.
pub struct Hold(Power);

impl Drop for Hold {
    fn drop(&mut self) {
        let last = {
            let mut s = self.0.state();
            s.users -= 1;
            s.users == 0
        };
        if last {
            self.0.put_back_later();
        }
    }
}

impl Power {
    /// Needs a runtime. What an earlier run left on is put back unless a
    /// car comes soon.
    pub fn new(file: PathBuf) -> Self {
        Self::with(file, GRACE, Arc::new(radio_switch), None)
    }

    pub(crate) fn with(file: PathBuf, grace: Duration, radio: Radio, conn: Option<Connection>) -> Self {
        let on = std::fs::read_to_string(&file).ok().map(|s| s.trim() == "released");
        let left = on.is_some();
        let state = Mutex::new(State { on, ..State::default() });
        let p = Self(Arc::new(Inner { state, switching: Default::default(), file, grace, radio, conn }));
        if left {
            log::info!("bluetooth: still on from an earlier run");
            p.put_back_later();
        }
        p
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn hold(&self) -> Hold {
        let mut s = self.state();
        s.users += 1;
        s.turn += 1;
        Hold(self.clone())
    }

    /// The user switched Bluetooth off with a car connected, or on again.
    pub fn refused(&self, refused: bool) {
        self.state().refused = refused;
    }

    /// Notes that Bluetooth is to be switched off again.
    fn note(&self, released: bool) {
        self.state().on = Some(released);
        let r = self.0.file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&self.0.file, if released { "released\n" } else { "on\n" }));
        if let Err(e) = r {
            log::warn!("bluetooth: writing {}: {e}", self.0.file.display());
        }
    }

    /// Switches Bluetooth on if it is off; false if the user wants it off.
    pub async fn switch_on(&self, conn: &Connection) -> Result<bool> {
        let _one = self.0.switching.lock().await;
        if self.state().refused {
            return Ok(false);
        }
        let adapter = first_adapter(conn).await?;
        if adapter.powered().await? {
            return Ok(true);
        }
        // Before it is on: the connection may end, or the program.
        let mut released = self.state().on.unwrap_or(false);
        self.note(released);
        let mut tried = false;
        let deadline = tokio::time::Instant::now() + SWITCH_TIMEOUT;
        loop {
            let r = adapter.set_powered(true).await;
            if adapter.powered().await.unwrap_or(false) {
                break;
            }
            if r.is_err() && !tried {
                // Blocked by the radio switch: release it once, BlueZ follows.
                tried = true;
                if (self.0.radio)(false) {
                    released = true;
                    self.note(released);
                }
            }
            if tokio::time::Instant::now() > deadline {
                match r {
                    Err(e) => bail!("switching Bluetooth on: {e}"),
                    Ok(()) => bail!("Bluetooth did not come on"),
                }
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        log::info!("bluetooth: switched on for the car");
        Ok(true)
    }

    fn put_back_later(&self) {
        let (p, turn) = (self.clone(), self.state().turn);
        tokio::spawn(async move {
            tokio::time::sleep(p.0.grace).await;
            p.put_back(Some(turn)).await;
        });
    }

    /// The program ends: puts Bluetooth back at once.
    pub async fn finish(&self) {
        if self.state().on.is_some() && tokio::time::timeout(SWITCH_TIMEOUT, self.put_back(None)).await.is_err() {
            log::warn!("bluetooth: switching off again took too long");
        }
    }

    /// With `turn` only if no car came since.
    async fn put_back(&self, turn: Option<u64>) {
        for _ in 0..5 {
            {
                let _one = self.0.switching.lock().await;
                let released = {
                    let mut s = self.state();
                    if turn.is_some_and(|t| s.turn != t) {
                        return;
                    }
                    s.refused = false;
                    let Some(released) = s.on else { return };
                    released
                };
                match self.switch_off(released).await {
                    Ok(()) => {
                        self.state().on = None;
                        let _ = std::fs::remove_file(&self.0.file);
                        log::info!("bluetooth: switched off again");
                        return;
                    }
                    Err(e) => log::warn!("bluetooth: switching off again: {e:#}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        // The file stays: tried again after the next car or start.
    }

    async fn switch_off(&self, released: bool) -> Result<()> {
        let conn = match &self.0.conn {
            Some(c) => c.clone(),
            None => Connection::system().await.context("system bus")?,
        };
        first_adapter(&conn).await?.set_powered(false).await?;
        if released {
            (self.0.radio)(true);
        }
        Ok(())
    }
}

async fn first_adapter(conn: &Connection) -> Result<AdapterProxy<'static>> {
    let Some(path): Option<OwnedObjectPath> = adapters(conn).await?.into_iter().next() else { bail!("no Bluetooth adapter") };
    Ok(AdapterProxy::builder(conn).path(path).cache_properties(CacheProperties::No).build().await?)
}

/// The kernel's rfkill, which a desktop sets when the user switches
/// Bluetooth off.
fn radio_switch(block: bool) -> bool {
    use std::io::Write;
    const TYPE_BLUETOOTH: u8 = 2;
    const OP_CHANGE_ALL: u8 = 3;
    // struct rfkill_event { u32 idx; u8 type; u8 op; u8 soft; u8 hard; }
    let event = [0, 0, 0, 0, TYPE_BLUETOOTH, OP_CHANGE_ALL, block as u8, 0];
    std::fs::OpenOptions::new().write(true).open("/dev/rfkill").and_then(|mut f| f.write_all(&event)).is_ok()
}
