//! Bluetooth of the car: pairing over the car connection and connecting.
//!
//! Phone calls do not travel over the car connection; the car takes them
//! as a Bluetooth hands-free unit. A car that offers the Bluetooth service
//! tells its address, and the phone asks it to pair:
//!
//! 1. the phone sends its own address and a pairing method,
//! 2. the car answers whether it knows the phone already,
//! 3. if a pairing is needed the phone starts it through BlueZ; the car
//!    sends what it shows (the number to compare, the passkey or the PIN)
//!    over the car connection, so that nobody has to confirm on the phone,
//! 4. the phone connects the car.
//!
//! The pairing is confirmed here only for the address the car gave and,
//! unless configured otherwise, only if the number BlueZ reports equals the
//! one the car sent. While a pairing may happen, the agent of the session
//! is the default agent of BlueZ, so that it is asked whichever side
//! starts; pairing requests of other devices are refused for that time.
//!
//! A pairing the phone has but the car denies is tested with its key: if
//! the key works (or the car renews the pairing in answer) it is kept,
//! otherwise it is removed and made again.
//! Bluetooth that is switched off is switched on for a car on the cable if
//! the user allows it, and off again when the connection ends; otherwise
//! nothing is done while it is off. An adapter that was switched on does
//! not accept connections by itself on every system, so that is set too.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use linauto_protocol::ids::pairing_method;
use tokio::sync::{mpsc, watch};
use zbus::{interface, proxy, Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::config::Pairing;

const AGENT_PATH: &str = "/org/linauto/BluetoothAgent";
/// Longest wait for the answer of the car to the pairing request.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait for the number of the car once BlueZ asks.
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);
const PAIR_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest wait for a link authenticated with the stored key; a new
/// pairing may happen within.
const PROBE_TIMEOUT: Duration = Duration::from_secs(40);
/// Longest wait for the first contact with a car BlueZ has not seen yet.
const CONTACT_TIMEOUT: Duration = Duration::from_secs(10);

/// From the session to the Bluetooth task.
#[derive(Debug)]
pub enum Reply {
    Pairing { status: i32, already_paired: bool },
}

/// From the Bluetooth task to the session.
#[derive(Debug)]
pub enum Request {
    /// Send the pairing request with the address of the phone.
    Pair { address: String, method: i32 },
    /// Tell the car how the comparison of its number ended on the phone.
    AuthResult { status: i32 },
}

pub struct Bluetooth {
    replies: mpsc::UnboundedSender<Reply>,
    auth: watch::Sender<Option<String>>,
    task: tokio::task::JoinHandle<()>,
    switched: Switched,
}

/// The adapter this session switched on, and whether the radio switch was
/// released for it.
type Switched = std::sync::Arc<std::sync::Mutex<Option<(OwnedObjectPath, bool)>>>;

impl Bluetooth {
    /// Starts the work for a car with the Bluetooth address `car` once its
    /// channel is open.
    pub fn start(car: String, methods: Vec<i32>, pairing: Pairing, switch_on: bool, requests: mpsc::UnboundedSender<Request>) -> Self {
        let switched = Switched::default();
        let sw = switched.clone();
        let (replies, reply_rx) = mpsc::unbounded_channel();
        let (auth, auth_rx) = watch::channel(None);
        let task = tokio::spawn(async move {
            match run(&car, &methods, pairing, switch_on.then_some(sw), requests, reply_rx, auth_rx).await {
                Ok(()) => {}
                Err(e) => log::warn!("bluetooth: {e:#}"),
            }
        });
        Self { replies, auth, task, switched }
    }

    pub fn on_pairing_response(&self, status: i32, already_paired: bool) {
        let _ = self.replies.send(Reply::Pairing { status, already_paired });
    }

    pub fn on_auth_data(&self, data: String) {
        self.auth.send_replace(Some(data));
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        // Ends a pairing in progress: BlueZ cancels it when the caller
        // leaves the bus, and drops the agent.
        self.task.abort();
        if let Some((adapter, released)) = self.switched.lock().ok().and_then(|mut s| s.take()) {
            tokio::spawn(async move {
                let r = async {
                    let conn = Connection::system().await?;
                    AdapterProxy::builder(&conn).path(&adapter).build().await?.set_powered(false).await
                }
                .await;
                if released {
                    radio_switch(true);
                }
                match r {
                    Ok(()) => log::info!("bluetooth: switched off again"),
                    Err(e) => log::warn!("bluetooth: switching off again: {e}"),
                }
            });
        }
    }
}

type Props = HashMap<String, OwnedVariant>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

#[proxy(interface = "org.freedesktop.DBus.ObjectManager", default_service = "org.bluez", default_path = "/")]
trait ObjectManager {
    fn get_managed_objects(&self) -> zbus::Result<Objects>;
}

#[proxy(interface = "org.bluez.Device1", default_service = "org.bluez")]
trait Device {
    fn pair(&self) -> zbus::Result<()>;
    fn connect(&self) -> zbus::Result<()>;
    #[zbus(property)]
    fn paired(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn connected(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_trusted(&self, trusted: bool) -> zbus::Result<()>;
}

#[proxy(interface = "org.bluez.Adapter1", default_service = "org.bluez")]
trait Adapter {
    fn remove_device(&self, device: &ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn powered(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_powered(&self, powered: bool) -> zbus::Result<()>;
    #[zbus(property)]
    fn connectable(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_connectable(&self, connectable: bool) -> zbus::Result<()>;
}

/// Blocks or releases the radio switch of Bluetooth (the kernel's rfkill),
/// which a desktop sets when the user switches Bluetooth off.
fn radio_switch(block: bool) -> bool {
    use std::io::Write;
    const TYPE_BLUETOOTH: u8 = 2;
    const OP_CHANGE_ALL: u8 = 3;
    // struct rfkill_event { u32 idx; u8 type; u8 op; u8 soft; u8 hard; }
    let event = [0, 0, 0, 0, TYPE_BLUETOOTH, OP_CHANGE_ALL, block as u8, 0];
    std::fs::OpenOptions::new().write(true).open("/dev/rfkill").and_then(|mut f| f.write_all(&event)).is_ok()
}

/// Makes a powered adapter accept connections: the car connects the phone,
/// not the other way round. Not every system sets this when Bluetooth is
/// switched on.
pub(crate) async fn accept_connections(conn: &Connection, adapter: &OwnedObjectPath) {
    let r = async {
        let a = AdapterProxy::builder(conn).path(adapter).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
        if a.powered().await? && !a.connectable().await? {
            a.set_connectable(true).await?;
            log::info!("bluetooth: the adapter accepts connections now");
        }
        Ok::<_, zbus::Error>(())
    }
    .await;
    if let Err(e) = r {
        log::debug!("bluetooth: making the adapter accept connections: {e}");
    }
}

/// Switches on the first adapter and notes it in `switched`.
async fn switch_on(conn: &Connection, switched: &Switched) -> Result<()> {
    let objects = ObjectManagerProxy::new(conn).await?.get_managed_objects().await.context("asking BlueZ for its objects")?;
    let mut adapters: Vec<&OwnedObjectPath> = objects.iter().filter(|(_, i)| i.contains_key("org.bluez.Adapter1")).map(|(p, _)| p).collect();
    adapters.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let Some(path) = adapters.into_iter().next().cloned() else { bail!("no Bluetooth adapter") };
    let adapter = AdapterProxy::builder(conn).path(&path).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
    let mut released = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        if adapter.powered().await.unwrap_or(false) {
            break;
        }
        if let Err(e) = adapter.set_powered(true).await {
            // Blocked by the radio switch: release it once, BlueZ follows.
            if !released && radio_switch(false) {
                released = true;
            } else if tokio::time::Instant::now() > deadline {
                bail!("switching Bluetooth on: {e}");
            }
        }
        if tokio::time::Instant::now() > deadline {
            bail!("Bluetooth did not come on");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    log::info!("bluetooth: switched on for the car");
    if let Ok(mut s) = switched.lock() {
        *s = Some((path, released));
    }
    Ok(())
}

#[proxy(interface = "org.bluez.AgentManager1", default_service = "org.bluez", default_path = "/org/bluez")]
trait AgentManager {
    fn register_agent(&self, agent: &ObjectPath<'_>, capability: &str) -> zbus::Result<()>;
    fn unregister_agent(&self, agent: &ObjectPath<'_>) -> zbus::Result<()>;
    fn request_default_agent(&self, agent: &ObjectPath<'_>) -> zbus::Result<()>;
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
}

/// Answers the questions of BlueZ during the pairing with the car.
struct Agent {
    /// Last element of the object path BlueZ gives the car.
    device: String,
    pairing: Pairing,
    auth: watch::Receiver<Option<String>>,
    requests: mpsc::UnboundedSender<Request>,
}

impl Agent {
    fn check_device(&self, device: &ObjectPath<'_>) -> Result<(), AgentError> {
        if device.as_str().rsplit('/').next() == Some(self.device.as_str()) {
            Ok(())
        } else {
            Err(AgentError::Rejected("not the car".into()))
        }
    }

    /// What the car shows, waiting for it if it has not arrived yet.
    async fn car_data(&self) -> Option<String> {
        let mut rx = self.auth.clone();
        let wait = async {
            loop {
                if let Some(d) = rx.borrow_and_update().clone() {
                    return Some(d);
                }
                if rx.changed().await.is_err() {
                    return None;
                }
            }
        };
        tokio::time::timeout(AUTH_TIMEOUT, wait).await.ok().flatten()
    }
}

/// The digits of a number the car sent as text.
fn digits(data: &str) -> Option<u32> {
    let d: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    if d.is_empty() || d.len() > 6 || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    d.parse().ok()
}

#[interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn request_confirmation(&self, device: ObjectPath<'_>, passkey: u32) -> Result<(), AgentError> {
        self.check_device(&device)?;
        match self.car_data().await {
            Some(d) if digits(&d) == Some(passkey) => {
                log::info!("bluetooth: the number of the pairing equals the one of the car, confirmed");
                // The car waits for the result before it confirms its side.
                let _ = self.requests.send(Request::AuthResult { status: 0 });
                Ok(())
            }
            Some(_) => {
                log::warn!("bluetooth: the number of the pairing differs from the one of the car, refused");
                Err(AgentError::Rejected("number differs".into()))
            }
            None if self.pairing == Pairing::Accept => {
                log::info!("bluetooth: the car sent no number, pairing confirmed as configured");
                Ok(())
            }
            None => {
                log::warn!("bluetooth: the car sent no number to compare, pairing refused (pair by hand or set bluetooth.pairing)");
                Err(AgentError::Rejected("no number from the car".into()))
            }
        }
    }

    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, AgentError> {
        self.check_device(&device)?;
        self.car_data().await.as_deref().and_then(digits).ok_or_else(|| AgentError::Rejected("no passkey from the car".into()))
    }

    async fn request_pin_code(&self, device: ObjectPath<'_>) -> Result<String, AgentError> {
        self.check_device(&device)?;
        self.car_data().await.ok_or_else(|| AgentError::Rejected("no PIN from the car".into()))
    }

    fn display_passkey(&self, _device: ObjectPath<'_>, _passkey: u32, _entered: u16) {}

    fn display_pin_code(&self, device: ObjectPath<'_>, _pincode: &str) -> Result<(), AgentError> {
        self.check_device(&device)
    }

    /// Pairing without a number (the other side cannot show one).
    fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), AgentError> {
        self.check_device(&device)?;
        if self.pairing == Pairing::Accept {
            Ok(())
        } else {
            Err(AgentError::Rejected("pairing without a number".into()))
        }
    }

    fn authorize_service(&self, device: ObjectPath<'_>, _uuid: &str) -> Result<(), AgentError> {
        self.check_device(&device)
    }

    fn cancel(&self) {}

    fn release(&self) {}
}

fn prop<'a, T: TryFrom<&'a Variant<'a>>>(props: &'a Props, name: &str) -> Option<T> {
    props.get(name).and_then(|v| T::try_from(&**v).ok())
}

struct Found {
    adapter: OwnedObjectPath,
    address: String,
    device: Option<OwnedObjectPath>,
}

/// The first powered adapter and the device object of the car on it.
async fn find(conn: &Connection, car: &str) -> Result<Option<Found>> {
    let objects = ObjectManagerProxy::new(conn).await?.get_managed_objects().await.context("asking BlueZ for its objects")?;
    let mut adapters: Vec<(&OwnedObjectPath, &Props)> =
        objects.iter().filter_map(|(p, i)| i.get("org.bluez.Adapter1").map(|a| (p, a))).collect();
    adapters.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    let Some((adapter, props)) = adapters.into_iter().find(|(_, a)| prop::<bool>(a, "Powered") == Some(true)) else {
        return Ok(None);
    };
    let address = prop::<&str>(props, "Address").ok_or_else(|| anyhow!("adapter without address"))?.to_string();
    let device = objects
        .iter()
        .find(|(p, i)| {
            p.as_str().starts_with(adapter.as_str())
                && i.get("org.bluez.Device1").and_then(|d| prop::<&str>(d, "Address")).is_some_and(|a| a.eq_ignore_ascii_case(car))
        })
        .map(|(p, _)| p.clone());
    Ok(Some(Found { adapter: adapter.clone(), address, device }))
}

pub(crate) fn parse_address(text: &str) -> Option<[u8; 6]> {
    let mut out = [0u8; 6];
    let mut parts = text.split(':');
    for b in out.iter_mut() {
        let p = parts.next()?;
        if p.len() != 2 {
            return None;
        }
        *b = u8::from_str_radix(p, 16).ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Opens a connection to the service discovery of the car. BlueZ creates
/// the device object of an address it has not seen with the first
/// connection, and a pairing needs that object. For a car that also
/// answers on Bluetooth Low Energy, the open connection makes BlueZ pair
/// over the classic link, the one of the hands-free unit; left to itself it
/// may wait for a Low Energy connection that never comes.
///
/// With `secure` the link is authenticated with the stored key of the
/// pairing first: that fails with `EACCES` if the car has lost the key.
pub(crate) fn contact(address: [u8; 6], timeout: Duration, secure: bool) -> std::io::Result<OwnedFd> {
    const BTPROTO_L2CAP: libc::c_int = 0;
    const PSM_SDP: u16 = 1;
    #[repr(C)]
    struct SockaddrL2 {
        family: libc::sa_family_t,
        psm: u16,
        bdaddr: [u8; 6],
        cid: u16,
        bdaddr_type: u8,
    }
    // SAFETY: plain socket calls on a descriptor owned here; the address
    // structure lives on the stack for the duration of the call.
    unsafe {
        let fd = libc::socket(libc::AF_BLUETOOTH, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, BTPROTO_L2CAP);
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let tv = libc::timeval { tv_sec: timeout.as_secs() as libc::time_t, tv_usec: 0 };
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_SNDTIMEO, &tv as *const _ as *const libc::c_void, std::mem::size_of_val(&tv) as libc::socklen_t);
        let fd = OwnedFd::from_raw_fd(fd);
        if secure {
            const SOL_BLUETOOTH: libc::c_int = 274;
            const BT_SECURITY: libc::c_int = 4;
            const BT_SECURITY_MEDIUM: u8 = 2;
            // struct bt_security { level, key_size }
            let sec = [BT_SECURITY_MEDIUM, 0u8];
            if libc::setsockopt(fd.as_raw_fd(), SOL_BLUETOOTH, BT_SECURITY, sec.as_ptr() as *const libc::c_void, 2) < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        let mut bdaddr = address;
        bdaddr.reverse();
        let sa = SockaddrL2 { family: libc::AF_BLUETOOTH as libc::sa_family_t, psm: PSM_SDP.to_le(), bdaddr, cid: 0, bdaddr_type: 0 };
        let r = libc::connect(fd.as_raw_fd(), &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<SockaddrL2>() as libc::socklen_t);
        if r < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(fd)
    }
}

/// The device object of the car and an open connection to it (see
/// [`contact`]); the connection is to be kept until the pairing is over.
async fn reach(conn: &Connection, car: &str) -> Result<(OwnedObjectPath, OwnedFd)> {
    let address = parse_address(car).ok_or_else(|| anyhow!("the car gave no usable Bluetooth address"))?;
    // A link that is just going down (after a refused key) takes the new
    // connection with it: try again shortly.
    let mut tries = 0;
    let link = loop {
        match tokio::task::spawn_blocking(move || contact(address, CONTACT_TIMEOUT, false)).await? {
            Ok(link) => break link,
            Err(e) if tries < 4 && matches!(e.raw_os_error(), Some(libc::ECONNABORTED | libc::ECONNRESET | libc::EBUSY)) => {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(e) => bail!("the car is not reachable over Bluetooth: {e}"),
        }
    };
    for _ in 0..10 {
        if let Some(Found { device: Some(d), .. }) = find(conn, car).await? {
            return Ok((d, link));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    bail!("BlueZ does not show the car after a connection")
}

fn choose_method(offered: &[i32]) -> i32 {
    [pairing_method::NUMERIC_COMPARISON, pairing_method::PASSKEY_ENTRY, pairing_method::PIN]
        .into_iter()
        .find(|m| offered.contains(m))
        .unwrap_or(pairing_method::NUMERIC_COMPARISON)
}

/// Our agent answers for the car while the pairing may happen. It is the
/// default agent for that time, so that it is also asked when the car
/// starts the pairing or BlueZ renews a lost key by itself; requests for
/// other devices are refused meanwhile. BlueZ returns to the agent of the
/// desktop when ours leaves.
async fn register_agent(
    conn: &Connection,
    car: &str,
    pairing: Pairing,
    auth: watch::Receiver<Option<String>>,
    requests: mpsc::UnboundedSender<Request>,
) -> Result<()> {
    let device = format!("dev_{}", car.to_ascii_uppercase().replace(':', "_"));
    conn.object_server().at(AGENT_PATH, Agent { device, pairing, auth, requests }).await?;
    let path = ObjectPath::try_from(AGENT_PATH)?;
    let manager = AgentManagerProxy::new(conn).await?;
    manager.register_agent(&path, "DisplayYesNo").await.context("registering the pairing agent")?;
    manager.request_default_agent(&path).await.context("becoming the pairing agent")?;
    Ok(())
}

async fn unregister_agent(conn: &Connection) {
    if let (Ok(path), Ok(manager)) = (ObjectPath::try_from(AGENT_PATH), AgentManagerProxy::new(conn).await) {
        let _ = manager.unregister_agent(&path).await;
    }
    let _ = conn.object_server().remove::<Agent, _>(AGENT_PATH).await;
}

async fn pair(conn: &Connection, device: &OwnedObjectPath) -> Result<()> {
    let dev = DeviceProxy::builder(conn).path(device).build().await?;
    match tokio::time::timeout(PAIR_TIMEOUT, dev.pair()).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => bail!("pairing with the car failed: {e}"),
        Err(_) => bail!("pairing with the car took longer than {} s", PAIR_TIMEOUT.as_secs()),
    }
    log::info!("bluetooth: paired with the car");
    Ok(())
}

/// The car connects by itself from now on without a question.
async fn trust(conn: &Connection, device: &OwnedObjectPath) {
    let r = async { DeviceProxy::builder(conn).path(device).build().await?.set_trusted(true).await }.await;
    if let Err(e) = r {
        log::warn!("bluetooth: marking the car as trusted: {e}");
    }
}

/// Connects the profiles of the car that are not connected yet.
async fn connect(conn: &Connection, device: &OwnedObjectPath) {
    let dev = match DeviceProxy::builder(conn).path(device).build().await {
        Ok(d) => d,
        Err(e) => return log::warn!("bluetooth: {e}"),
    };
    // A car that is connected already brings up the rest by itself; asking
    // BlueZ to connect on top of that can stay unanswered and then blocks
    // every later request for this device.
    if dev.connected().await.unwrap_or(false) {
        return log::info!("bluetooth: car connected already");
    }
    // An adapter that was switched on a moment ago refuses the first
    // try; a call that stays unanswered is not repeated (see above).
    for last in [false, false, true] {
        match tokio::time::timeout(CONNECT_TIMEOUT, dev.connect()).await {
            Ok(Ok(())) => return log::info!("bluetooth: car connected"),
            Ok(Err(e)) if e.to_string().contains("AlreadyConnected") => return log::info!("bluetooth: car connected already"),
            // BlueZ and the car connect by themselves as well; ours may collide.
            Ok(Err(e)) => log::info!("bluetooth: connecting the car: {e}"),
            Err(_) => return log::info!("bluetooth: connecting the car: no answer"),
        }
        if last {
            return;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        if dev.connected().await.unwrap_or(false) {
            return log::info!("bluetooth: car connected by itself");
        }
    }
}

async fn run(
    car: &str,
    methods: &[i32],
    pairing: Pairing,
    switch: Option<Switched>,
    requests: mpsc::UnboundedSender<Request>,
    mut replies: mpsc::UnboundedReceiver<Reply>,
    auth: watch::Receiver<Option<String>>,
) -> Result<()> {
    let conn = Connection::system().await.context("system bus")?;
    let mut found = find(&conn, car).await?;
    if let (None, Some(switched)) = (&found, &switch) {
        switch_on(&conn, switched).await?;
        found = find(&conn, car).await?;
    }
    let Some(found) = found else {
        log::info!("bluetooth: switched off, the car is not paired or connected");
        return Ok(());
    };
    accept_connections(&conn, &found.adapter).await;
    let ours = match &found.device {
        Some(d) => DeviceProxy::builder(&conn).path(d).build().await?.paired().await.unwrap_or(false),
        None => false,
    };
    requests.send(Request::Pair { address: found.address.clone(), method: choose_method(methods) }).map_err(|_| anyhow!("session ended"))?;
    let reply = tokio::time::timeout(RESPONSE_TIMEOUT, replies.recv()).await;
    let theirs = match reply {
        Ok(Some(Reply::Pairing { status: 0, already_paired })) => already_paired,
        Ok(Some(Reply::Pairing { status, .. })) => bail!("the car refused the pairing request with status {status}"),
        Ok(None) => return Ok(()),
        Err(_) => bail!("the car did not answer the pairing request"),
    };
    log::info!("bluetooth: paired on the phone: {ours}, in the car: {theirs}");

    if ours && (theirs || pairing == Pairing::Off) {
        connect(&conn, found.device.as_ref().expect("paired device has an object")).await;
        return Ok(());
    }
    if pairing == Pairing::Off {
        log::info!("bluetooth: the car is not paired; pairing over the car connection is switched off");
        return Ok(());
    }
    register_agent(&conn, car, pairing, auth, requests.clone()).await?;
    let result = renew(&conn, car, &found, ours).await;
    unregister_agent(&conn).await;
    result
}

/// Makes the pairing with the car, or makes sure the one we have works.
async fn renew(conn: &Connection, car: &str, found: &Found, ours: bool) -> Result<()> {
    let address = parse_address(car).ok_or_else(|| anyhow!("the car gave no usable Bluetooth address"))?;
    if ours {
        // The car says it does not know the phone. The pairing is good all
        // the same if its key works; if the car asks for a new pairing in
        // answer, our agent confirms it.
        let d = found.device.clone().expect("paired device has an object");
        let probe = tokio::task::spawn_blocking(move || contact(address, PROBE_TIMEOUT - Duration::from_secs(5), true));
        match tokio::time::timeout(PROBE_TIMEOUT, probe).await {
            Ok(link) => match link? {
                Ok(link) => {
                    log::info!("bluetooth: the key of the pairing works");
                    trust(conn, &d).await;
                    connect(conn, &d).await;
                    drop(link);
                    return Ok(());
                }
                Err(e) if e.raw_os_error() == Some(libc::EACCES) => {}
                Err(e) => bail!("the car is not reachable over Bluetooth: {e}"),
            },
            Err(_) => bail!("the car did not answer over Bluetooth"),
        }
        // The old pairing is of no use any more and is in the way of a new
        // one.
        log::info!("bluetooth: the car has lost the pairing, pairing again");
        AdapterProxy::builder(conn).path(&found.adapter).build().await?.remove_device(&ObjectPath::from(&*d)).await?;
    }
    let (device, link) = reach(conn, car).await?;
    let paired = pair(conn, &device).await;
    drop(link);
    paired?;
    trust(conn, &device).await;
    connect(conn, &device).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_the_car() {
        assert_eq!(digits("123456"), Some(123456));
        assert_eq!(digits("012 345"), Some(12345));
        assert_eq!(digits(""), None);
        assert_eq!(digits("12a456"), None);
        assert_eq!(digits("1234567"), None);
    }

    #[test]
    fn addresses() {
        assert_eq!(parse_address("00:1A:2b:3C:4d:5E"), Some([0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]));
        assert_eq!(parse_address("00:1A:2b:3C:4d"), None);
        assert_eq!(parse_address("00:1A:2b:3C:4d:5E:6F"), None);
        assert_eq!(parse_address(""), None);
    }

    #[test]
    fn method_preference() {
        assert_eq!(choose_method(&[4, 2]), pairing_method::NUMERIC_COMPARISON);
        assert_eq!(choose_method(&[4]), pairing_method::PIN);
        assert_eq!(choose_method(&[]), pairing_method::NUMERIC_COMPARISON);
    }
}
