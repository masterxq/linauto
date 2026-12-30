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
//! 4. the phone connects the hands-free service of the car.
//!
//! Connected is not the same as ready for calls: the link of a pairing
//! counts as connected as well, and the kernel ends it after some seconds
//! if no service uses it. So the hands-free service itself is connected and
//! asked for again from time to time. A car may be busy, refuse the link or
//! drop it; as long as the session lasts it is tried again, with growing
//! pauses.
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
//! the user allows it, and off again afterwards (see [`crate::btpower`]);
//! otherwise nothing is done while it is off. An adapter that was switched on does
//! not accept connections by itself on every system, so that is set too.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use linauto_protocol::ids::{pairing_method, status};
use tokio::sync::{mpsc, watch};
use zbus::{interface, proxy, Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::btpower::Power;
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
/// Service class of a hands-free unit.
const HANDS_FREE: &str = "0000111e-0000-1000-8000-00805f9b34fb";
/// Pairings that went wrong after they had begun: the car shows each of
/// them, so there are not many.
const MAX_PAIRINGS: u32 = 3;
/// After so many failures in a row the car is asked again whether it knows
/// the phone; some cars connect the hands-free unit only then.
const ASK_AGAIN: u32 = 2;
/// So many times a connection the phone itself ended is made again; then
/// somebody wants it that way.
const MAX_LOCAL: u32 = 3;

/// Pauses and limits; shorter in the tests.
#[derive(Clone)]
struct Times {
    /// Pauses between the tries; the last one stays.
    pauses: Vec<Duration>,
    /// BlueZ is still busy with the car.
    busy: Duration,
    /// Longest wait for the second answer of a car that is not ready yet.
    delayed: Duration,
    /// How often a connection is looked at.
    look: Duration,
    /// A connection that lasted so long was a good one.
    stable: Duration,
    /// Without the hands-free unit for so long: the user is told.
    missing: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            pauses: [2, 3, 5, 10, 15, 30, 60].map(Duration::from_secs).to_vec(),
            busy: Duration::from_secs(1),
            delayed: Duration::from_secs(10),
            look: Duration::from_secs(10),
            stable: Duration::from_secs(60),
            missing: Duration::from_secs(30),
        }
    }
}

/// Whether calls reach the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandsFree {
    /// Nothing to say: no car, Bluetooth off, or not wanted.
    #[default]
    Unknown,
    Connecting,
    Connected,
    /// Not connected for a while: calls stay on the phone.
    Missing,
}

impl HandsFree {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Missing => "missing",
        }
    }
}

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
    /// Whether calls reach the car has changed.
    HandsFree(HandsFree),
}

pub struct Bluetooth {
    replies: mpsc::UnboundedSender<Reply>,
    auth: Arc<watch::Sender<Option<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Bluetooth {
    /// Starts the work for a car with the Bluetooth address `car` once its
    /// channel is open. With `power` Bluetooth is switched on if it is off.
    pub fn start(car: String, methods: Vec<i32>, pairing: Pairing, power: Option<Power>, requests: mpsc::UnboundedSender<Request>) -> Self {
        let (replies, reply_rx) = mpsc::unbounded_channel();
        let auth = Arc::new(watch::channel(None).0);
        let numbers = auth.clone();
        let task = tokio::spawn(async move {
            let work = async {
                let conn = Connection::system().await.context("system bus")?;
                let contact: Contact = Arc::new(contact);
                Worker::new(conn, car, methods, pairing, requests, reply_rx, numbers, contact, Times::default(), power).run().await
            };
            match work.await {
                Ok(()) => {}
                Err(e) => log::warn!("bluetooth: {e:#}"),
            }
        });
        Self { replies, auth, task }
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
    fn connect_profile(&self, uuid: &str) -> zbus::Result<()>;
    /// Since BlueZ 5.82.
    #[zbus(signal)]
    fn disconnected(&self, name: &str, message: &str) -> zbus::Result<()>;
    #[zbus(property, name = "UUIDs")]
    fn uuids(&self) -> zbus::Result<Vec<String>>;
    #[zbus(property)]
    fn paired(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn connected(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_trusted(&self, trusted: bool) -> zbus::Result<()>;
}

#[proxy(interface = "org.bluez.Adapter1", default_service = "org.bluez")]
pub(crate) trait Adapter {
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

/// The adapters BlueZ knows, the first one first.
pub(crate) async fn adapters(conn: &Connection) -> Result<Vec<OwnedObjectPath>> {
    let objects = ObjectManagerProxy::new(conn).await?.get_managed_objects().await.context("asking BlueZ for its objects")?;
    let mut found: Vec<OwnedObjectPath> = objects.into_iter().filter(|(_, i)| i.contains_key("org.bluez.Adapter1")).map(|(p, _)| p).collect();
    found.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    Ok(found)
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

/// Opens a connection to the car, see [`contact`].
type Contact = Arc<dyn Fn([u8; 6], Duration, bool) -> std::io::Result<OwnedFd> + Send + Sync>;

/// How a try to reach the hands-free unit of the car ended.
enum Outcome {
    /// Calls reach the car. `sure`: BlueZ says so of the service itself.
    Up { device: OwnedObjectPath, sure: bool },
    /// Worth another try.
    Later(anyhow::Error),
    /// Further tries make no sense.
    Never(String),
    /// The user has switched Bluetooth off.
    Off,
    /// The session is over.
    Ended,
}

/// Answer of the car to the pairing request.
enum Answer {
    Known(bool),
    Outcome(Outcome),
}

struct Lost {
    why: String,
    /// The phone ended it.
    local: bool,
}

struct Worker {
    conn: Connection,
    car: String,
    methods: Vec<i32>,
    pairing: Pairing,
    requests: mpsc::UnboundedSender<Request>,
    replies: mpsc::UnboundedReceiver<Reply>,
    auth: Arc<watch::Sender<Option<String>>>,
    contact: Contact,
    times: Times,
    /// Bluetooth may be switched on.
    power: Option<Power>,
    /// Bluetooth was on in this connection.
    was_on: bool,
    /// The car said that it knows the phone.
    known: bool,
    pairings_failed: u32,
}

impl Worker {
    #[allow(clippy::too_many_arguments)]
    fn new(
        conn: Connection,
        car: String,
        methods: Vec<i32>,
        pairing: Pairing,
        requests: mpsc::UnboundedSender<Request>,
        replies: mpsc::UnboundedReceiver<Reply>,
        auth: Arc<watch::Sender<Option<String>>>,
        contact: Contact,
        times: Times,
        power: Option<Power>,
    ) -> Self {
        Self { conn, car, methods, pairing, requests, replies, auth, contact, times, power, was_on: false, known: false, pairings_failed: 0 }
    }

    /// Keeps the hands-free unit of the car connected until the session ends.
    async fn run(mut self) -> Result<()> {
        let (state, mut changes) = watch::channel(HandsFree::Unknown);
        let requests = self.requests.clone();
        let patience = self.times.missing;
        // Tells the session; a connection that is missing only shortly is
        // not worth a word.
        let tell = async move {
            loop {
                let now = *changes.borrow_and_update();
                let _ = requests.send(Request::HandsFree(now));
                let mut more = None;
                if now == HandsFree::Connecting {
                    more = tokio::time::timeout(patience, changes.changed()).await.ok();
                    // Still missing, or given up.
                    if !matches!(more, Some(Ok(()))) {
                        log::warn!("bluetooth: calls do not reach the car, they stay on the phone");
                        let _ = requests.send(Request::HandsFree(HandsFree::Missing));
                    }
                }
                let more = match more {
                    Some(r) => r,
                    None => changes.changed().await,
                };
                if more.is_err() {
                    return;
                }
            }
        };
        let ((), ()) = tokio::join!(self.keep(state), tell);
        Ok(())
    }

    async fn keep(&mut self, state: watch::Sender<HandsFree>) {
        let set = |s: HandsFree| {
            state.send_if_modified(|old| std::mem::replace(old, s) != s);
        };
        let mut failures = 0u32;
        let mut local = 0;
        let mut off = false;
        loop {
            // Asking helps some cars that know the phone but stay away.
            if failures > 0 && failures % ASK_AGAIN == 0 {
                self.known = false;
            }
            let outcome = self.attempt(&set).await.unwrap_or_else(Outcome::Later);
            if !matches!(outcome, Outcome::Off) {
                off = false;
            }
            match outcome {
                Outcome::Up { device, sure } => {
                    set(HandsFree::Connected);
                    if sure {
                        log::info!("bluetooth: the hands-free unit of the car is connected");
                    } else {
                        log::info!("bluetooth: car connected; it names no hands-free unit");
                    }
                    let since = Instant::now();
                    let lost = self.watch(&device, sure).await;
                    log::warn!("bluetooth: connection to the car lost after {} s: {}", since.elapsed().as_secs(), lost.why);
                    if since.elapsed() >= self.times.stable {
                        (failures, local) = (0, 0);
                    }
                    set(HandsFree::Connecting);
                    if lost.local {
                        local += 1;
                        if local >= MAX_LOCAL {
                            log::info!("bluetooth: the phone ended the connection {local} times, it stays that way");
                            // The rest of the session without calls in the car.
                            return;
                        }
                    }
                }
                Outcome::Later(e) => {
                    log::info!("bluetooth: try {}: {e:#}", failures + 1);
                }
                Outcome::Never(why) => {
                    log::warn!("bluetooth: {why}");
                    return;
                }
                Outcome::Off => {
                    set(HandsFree::Unknown);
                    if !off {
                        log::info!("bluetooth: switched off, the car is not connected");
                    }
                    off = true;
                    (failures, local) = (0, 0);
                    tokio::time::sleep(self.times.look).await;
                    continue;
                }
                Outcome::Ended => return,
            }
            let pause = self.times.pauses[(failures as usize).min(self.times.pauses.len() - 1)];
            failures += 1;
            tokio::time::sleep(pause).await;
        }
    }

    /// One try: pairs if needed and connects the hands-free unit.
    async fn attempt(&mut self, set: &impl Fn(HandsFree)) -> Result<Outcome> {
        let found = match find(&self.conn, &self.car).await? {
            Some(f) => f,
            None => {
                let Some(power) = &self.power else { return Ok(Outcome::Off) };
                if adapters(&self.conn).await?.is_empty() {
                    // Gone for a moment, for example while BlueZ starts.
                    bail!("no Bluetooth adapter");
                }
                if self.was_on {
                    power.refused(true);
                    return Ok(Outcome::Off);
                }
                set(HandsFree::Connecting);
                if !power.switch_on(&self.conn).await? {
                    return Ok(Outcome::Off);
                }
                find(&self.conn, &self.car).await?.ok_or_else(|| anyhow!("Bluetooth went off again"))?
            }
        };
        self.was_on = true;
        if let Some(p) = &self.power {
            p.refused(false);
        }
        accept_connections(&self.conn, &found.adapter).await;
        let paired = match &found.device {
            Some(d) => device(&self.conn, d).await?.paired().await.unwrap_or(false),
            None => false,
        };
        if paired || self.pairing != Pairing::Off {
            set(HandsFree::Connecting);
        }
        if !(paired && self.known) {
            match self.ask(&found.address).await {
                Answer::Known(theirs) => {
                    log::info!("bluetooth: paired on the phone: {paired}, in the car: {theirs}");
                    self.known = theirs;
                }
                Answer::Outcome(o) => return Ok(o),
            }
        }
        if let Some(d) = found.device.as_ref().filter(|_| paired && (self.known || self.pairing == Pairing::Off)) {
            return self.hands_free(d).await;
        }
        if self.pairing == Pairing::Off {
            set(HandsFree::Unknown);
            return Ok(Outcome::Never("the car is not paired; pairing over the car connection is switched off".into()));
        }
        if self.pairings_failed >= MAX_PAIRINGS {
            return Ok(Outcome::Never(format!("pairing failed {MAX_PAIRINGS} times, not tried again")));
        }
        register_agent(&self.conn, &self.car, self.pairing, self.auth.subscribe(), self.requests.clone()).await?;
        let result = self.renew(&found, paired).await;
        unregister_agent(&self.conn).await;
        // The link stays open until the hands-free unit uses it.
        let (d, _link) = result?;
        self.known = true;
        self.hands_free(&d).await
    }

    /// Tells the car the address of the phone and asks whether it is paired.
    async fn ask(&mut self, address: &str) -> Answer {
        // Nothing of an earlier try counts any more.
        while self.replies.try_recv().is_ok() {}
        self.auth.send_replace(None);
        if self.requests.send(Request::Pair { address: address.into(), method: choose_method(&self.methods) }).is_err() {
            return Answer::Outcome(Outcome::Ended);
        }
        let mut wait = RESPONSE_TIMEOUT;
        let mut delayed = false;
        loop {
            let (code, already_paired) = match tokio::time::timeout(wait, self.replies.recv()).await {
                Ok(Some(Reply::Pairing { status, already_paired })) => (status, already_paired),
                Ok(None) => return Answer::Outcome(Outcome::Ended),
                Err(_) if delayed => return Answer::Outcome(Outcome::Later(anyhow!("the car is not ready to pair yet"))),
                Err(_) => return Answer::Outcome(Outcome::Later(anyhow!("the car did not answer the pairing request"))),
            };
            return Answer::Outcome(match code {
                status::SUCCESS => return Answer::Known(already_paired),
                // It may answer again by itself once it is ready.
                status::BLUETOOTH_PAIRING_DELAYED => {
                    if !delayed {
                        log::info!("bluetooth: the car is not ready to pair yet");
                    }
                    delayed = true;
                    wait = self.times.delayed;
                    continue;
                }
                status::BLUETOOTH_INVALID_ADDRESS | status::BLUETOOTH_INVALID_PAIRING_METHOD => {
                    Outcome::Never(format!("the car refused the pairing request: {}", status::bluetooth_name(code)))
                }
                _ => Outcome::Later(anyhow!("the car refused the pairing request: {}", status::bluetooth_name(code))),
            });
        }
    }

    /// Connects the hands-free service of the car; only an answer of BlueZ
    /// about this service counts.
    async fn hands_free(&self, path: &OwnedObjectPath) -> Result<Outcome> {
        let dev = device(&self.conn, path).await?;
        let up = |sure| Ok(Outcome::Up { device: path.clone(), sure });
        for _ in 0..5 {
            let e = match tokio::time::timeout(CONNECT_TIMEOUT, dev.connect_profile(HANDS_FREE)).await {
                // Also if it was connected before.
                Ok(Ok(())) => return up(true),
                Ok(Err(e)) => e.to_string(),
                Err(_) => bail!("connecting the hands-free unit: no answer"),
            };
            if e.contains("InProgress") {
                // Looking for the services of the car, or the car connects.
                tokio::time::sleep(self.times.busy).await;
                continue;
            }
            if e.contains("AlreadyConnected") || e.contains("already-connected") {
                return up(true);
            }
            let named = dev.uuids().await.unwrap_or_default().iter().any(|u| u.eq_ignore_ascii_case(HANDS_FREE));
            if !named && (e.contains("NotAvailable") || e.contains("profile-unavailable")) {
                // Not a hands-free unit as far as BlueZ knows: whatever the
                // car offers is connected.
                match tokio::time::timeout(CONNECT_TIMEOUT, dev.connect()).await {
                    Ok(Ok(())) => return up(false),
                    Ok(Err(e)) => bail!("connecting the car: {e}"),
                    Err(_) => bail!("connecting the car: no answer"),
                }
            }
            bail!("connecting the hands-free unit: {e}");
        }
        bail!("connecting the hands-free unit: BlueZ is busy")
    }

    /// Returns once the car is no longer connected.
    async fn watch(&self, path: &OwnedObjectPath, sure: bool) -> Lost {
        let r = async {
            let dev = device(&self.conn, path).await?;
            let mut ends = dev.receive_disconnected().await?;
            let mut looks = 0u32;
            loop {
                // First look at once: it may have ended before the signals
                // were subscribed.
                if !dev.connected().await? {
                    // The reason is on its way.
                    let end = tokio::time::timeout(self.times.busy / 2, ends.next()).await.ok().flatten();
                    return Ok(lost(end));
                }
                // The car can also drop the hands-free service alone.
                looks += 1;
                if sure && looks % 3 == 0 {
                    if let Err(e) = self.hands_free(path).await {
                        return Ok(Lost { why: format!("{e:#}"), local: false });
                    }
                }
                tokio::select! {
                    end = ends.next() => return Ok(lost(end)),
                    _ = tokio::time::sleep(self.times.look) => {}
                }
            }
        };
        r.await.unwrap_or_else(|e: zbus::Error| Lost { why: format!("BlueZ: {e}"), local: false })
    }

    /// The device object of the car and an open connection to it (see
    /// [`contact`]); the connection is to be kept until the pairing is over.
    async fn reach(&self) -> Result<(OwnedObjectPath, OwnedFd)> {
        let address = self.address()?;
        // A link that is just going down (after a refused key) takes the new
        // connection with it: try again shortly.
        let mut tries = 0;
        let link = loop {
            let contact = self.contact.clone();
            match tokio::task::spawn_blocking(move || contact(address, CONTACT_TIMEOUT, false)).await? {
                Ok(link) => break link,
                Err(e) if tries < 4 && matches!(e.raw_os_error(), Some(libc::ECONNABORTED | libc::ECONNRESET | libc::EBUSY)) => {
                    tries += 1;
                    tokio::time::sleep(self.times.busy).await;
                }
                Err(e) => bail!("the car is not reachable over Bluetooth: {e}"),
            }
        };
        for _ in 0..10 {
            if let Some(Found { device: Some(d), .. }) = find(&self.conn, &self.car).await? {
                return Ok((d, link));
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        bail!("BlueZ does not show the car after a connection")
    }

    fn address(&self) -> Result<[u8; 6]> {
        parse_address(&self.car).ok_or_else(|| anyhow!("the car gave no usable Bluetooth address"))
    }

    /// Makes the pairing with the car, or makes sure the one we have works.
    async fn renew(&mut self, found: &Found, ours: bool) -> Result<(OwnedObjectPath, OwnedFd)> {
        if let Some(d) = found.device.as_ref().filter(|_| ours) {
            // The car says it does not know the phone. The pairing is good all
            // the same if its key works; if the car asks for a new pairing in
            // answer, our agent confirms it.
            let (contact, address) = (self.contact.clone(), self.address()?);
            let probe = tokio::task::spawn_blocking(move || contact(address, PROBE_TIMEOUT - Duration::from_secs(5), true));
            match tokio::time::timeout(PROBE_TIMEOUT, probe).await {
                Ok(link) => match link? {
                    Ok(link) => {
                        log::info!("bluetooth: the key of the pairing works");
                        trust(&self.conn, d).await;
                        return Ok((d.clone(), link));
                    }
                    Err(e) if e.raw_os_error() == Some(libc::EACCES) => {}
                    Err(e) => bail!("the car is not reachable over Bluetooth: {e}"),
                },
                Err(_) => bail!("the car did not answer over Bluetooth"),
            }
            // The old pairing is of no use any more and is in the way of a new
            // one.
            log::info!("bluetooth: the car has lost the pairing, pairing again");
            AdapterProxy::builder(&self.conn).path(&found.adapter).build().await?.remove_device(&ObjectPath::from(&**d)).await?;
        }
        let (d, link) = self.reach().await?;
        if let Err(e) = pair(&self.conn, &d).await {
            self.pairings_failed += 1;
            return Err(e);
        }
        trust(&self.conn, &d).await;
        Ok((d, link))
    }
}

/// The car as BlueZ knows it at the moment of asking.
async fn device<'a>(conn: &Connection, path: &'a OwnedObjectPath) -> zbus::Result<DeviceProxy<'a>> {
    DeviceProxy::builder(conn).path(path).cache_properties(zbus::proxy::CacheProperties::No).build().await
}

fn lost(end: Option<Disconnected>) -> Lost {
    match end.as_ref().and_then(|e| e.args().ok()) {
        Some(a) => Lost { why: a.message.to_string(), local: a.name == "org.bluez.Reason.Local" },
        None => Lost { why: "no reason given".into(), local: false },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::Mutex;
    use zbus::object_server::SignalEmitter;

    const CAR: &str = "00:11:22:33:44:55";
    const ADAPTER: &str = "/org/bluez/hci0";
    const DEVICE: &str = "/org/bluez/hci0/dev_00_11_22_33_44_55";

    /// A made up BlueZ with a car that has the faults of real ones.
    #[derive(Default)]
    struct Model {
        off: bool,
        /// The radio switch is set: the adapter cannot be switched on.
        blocked: bool,
        /// So many tries to switch the adapter fail first.
        fail_power: u32,
        no_adapter: bool,
        seen: bool,
        paired: bool,
        connected: bool,
        hands_free: bool,
        /// The hands-free service is missing in what the car offers.
        no_hands_free: bool,
        /// So many links and hands-free connections are refused first.
        refuse_links: u32,
        refuse_profile: u32,
        busy: u32,
        fail_pairings: u32,
        links: u32,
        pairings: u32,
        connects: u32,
    }
    type Shared = Arc<Mutex<Model>>;

    struct Root(Shared);
    #[interface(name = "org.freedesktop.DBus.ObjectManager")]
    impl Root {
        fn get_managed_objects(&self) -> Objects {
            let m = self.0.lock().unwrap();
            if m.no_adapter {
                return Objects::new();
            }
            let value = |v: Variant<'_>| v.try_to_owned().unwrap();
            let adapter = Props::from([("Powered".into(), value((!m.off).into())), ("Address".into(), value("AA:BB:CC:DD:EE:FF".into()))]);
            let mut all = Objects::from([(
                ObjectPath::try_from(ADAPTER).unwrap().into(),
                HashMap::from([("org.bluez.Adapter1".to_string(), adapter)]),
            )]);
            if m.seen {
                let car = Props::from([("Address".into(), value(CAR.into()))]);
                all.insert(ObjectPath::try_from(DEVICE).unwrap().into(), HashMap::from([("org.bluez.Device1".to_string(), car)]));
            }
            all
        }
    }

    struct FakeAdapter(Shared);
    #[interface(name = "org.bluez.Adapter1")]
    impl FakeAdapter {
        fn remove_device(&self, _device: ObjectPath<'_>) {
            let mut m = self.0.lock().unwrap();
            (m.seen, m.paired) = (false, false);
        }
        #[zbus(property)]
        fn powered(&self) -> bool {
            !self.0.lock().unwrap().off
        }
        #[zbus(property)]
        fn set_powered(&mut self, on: bool) -> zbus::fdo::Result<()> {
            let mut m = self.0.lock().unwrap();
            if m.fail_power > 0 || on && m.blocked {
                m.fail_power = m.fail_power.saturating_sub(1);
                return Err(zbus::fdo::Error::Failed("blocked".into()));
            }
            m.off = !on;
            if m.off {
                (m.connected, m.hands_free) = (false, false);
            }
            Ok(())
        }
        #[zbus(property)]
        fn connectable(&self) -> bool {
            true
        }
    }

    struct FakeAgents;
    #[interface(name = "org.bluez.AgentManager1")]
    impl FakeAgents {
        fn register_agent(&self, _agent: ObjectPath<'_>, _capability: &str) {}
        fn unregister_agent(&self, _agent: ObjectPath<'_>) {}
        fn request_default_agent(&self, _agent: ObjectPath<'_>) {}
    }

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.bluez.Error")]
    enum Fault {
        #[zbus(error)]
        ZBus(zbus::Error),
        Failed(String),
        InProgress(String),
        NotAvailable(String),
        AuthenticationFailed(String),
    }

    struct FakeDevice(Shared);
    #[interface(name = "org.bluez.Device1")]
    impl FakeDevice {
        /// Asks the agent of the caller for the number, as BlueZ does.
        async fn pair(&self, #[zbus(header)] h: zbus::message::Header<'_>, #[zbus(connection)] c: &Connection) -> Result<(), Fault> {
            {
                let mut m = self.0.lock().unwrap();
                m.pairings += 1;
                if m.fail_pairings > 0 {
                    m.fail_pairings -= 1;
                    return Err(Fault::AuthenticationFailed("refused".into()));
                }
            }
            let sender = h.sender().unwrap().to_string();
            let device = ObjectPath::try_from(DEVICE).unwrap();
            c.call_method(Some(sender.as_str()), AGENT_PATH, Some("org.bluez.Agent1"), "RequestConfirmation", &(device, 123456u32))
                .await
                .map_err(|e| Fault::AuthenticationFailed(e.to_string()))?;
            let mut m = self.0.lock().unwrap();
            // The link of the pairing counts as connected.
            (m.paired, m.connected) = (true, true);
            Ok(())
        }
        fn connect(&self) -> Result<(), Fault> {
            let mut m = self.0.lock().unwrap();
            m.connects += 1;
            m.connected = true;
            Ok(())
        }
        fn connect_profile(&self, uuid: &str) -> Result<(), Fault> {
            assert_eq!(uuid, HANDS_FREE);
            let mut m = self.0.lock().unwrap();
            if m.no_hands_free {
                return Err(Fault::NotAvailable("br-connection-profile-unavailable".into()));
            }
            if m.busy > 0 {
                m.busy -= 1;
                return Err(Fault::InProgress("br-connection-busy".into()));
            }
            if m.refuse_profile > 0 {
                m.refuse_profile -= 1;
                return Err(Fault::Failed("br-connection-refused".into()));
            }
            (m.connected, m.hands_free) = (true, true);
            Ok(())
        }
        #[zbus(signal)]
        async fn disconnected(e: &SignalEmitter<'_>, name: &str, message: &str) -> zbus::Result<()>;
        #[zbus(property)]
        fn paired(&self) -> bool {
            self.0.lock().unwrap().paired
        }
        #[zbus(property)]
        fn connected(&self) -> bool {
            self.0.lock().unwrap().connected
        }
        #[zbus(property, name = "UUIDs")]
        fn uuids(&self) -> Vec<String> {
            if self.0.lock().unwrap().no_hands_free { vec![] } else { vec![HANDS_FREE.into()] }
        }
        #[zbus(property)]
        fn trusted(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn set_trusted(&mut self, _trusted: bool) {}
    }

    /// The bus daemon and the state file of a test.
    struct Bus(Child, Option<std::path::PathBuf>);
    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
            if let Some(f) = &self.1 {
                let _ = std::fs::remove_file(f);
            }
        }
    }

    struct Rig {
        model: Shared,
        bluez: Connection,
        requests: mpsc::UnboundedReceiver<Request>,
        replies: mpsc::UnboundedSender<Reply>,
        auth: Arc<watch::Sender<Option<String>>>,
        /// Answers of the car to the pairing requests; then "not paired" or
        /// what the model says.
        answers: Vec<i32>,
        asked: u32,
        task: tokio::task::JoinHandle<Result<()>>,
        power: Option<Power>,
        hold: Option<crate::btpower::Hold>,
        conn: Connection,
        contact: Contact,
        times: Times,
        _bus: Bus,
    }

    impl Rig {
        async fn start(model: Model, pairing: Pairing) -> Option<Self> {
            Self::start_with(model, pairing, None).await
        }

        /// With a state file Bluetooth may be switched on.
        async fn start_with(model: Model, pairing: Pairing, file: Option<std::path::PathBuf>) -> Option<Self> {
            let bus = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            let Ok(mut bus) = bus else {
                eprintln!("no dbus-daemon, nothing tested");
                return None;
            };
            let mut address = String::new();
            BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
            let bus = Bus(bus, file.clone());
            let model = Arc::new(Mutex::new(model));
            let build = || zbus::connection::Builder::address(address.trim());
            let bluez = build()
                .name("org.bluez")
                .serve_at("/", Root(model.clone()))
                .serve_at("/org/bluez", FakeAgents)
                .serve_at(ADAPTER, FakeAdapter(model.clone()))
                .serve_at(DEVICE, FakeDevice(model.clone()))
                .build()
                .await
                .unwrap();
            let conn = build().build().await.unwrap();
            let m = model.clone();
            let contact: Contact = Arc::new(move |_, _, _| {
                let mut m = m.lock().unwrap();
                m.links += 1;
                if m.refuse_links > 0 {
                    m.refuse_links -= 1;
                    return Err(std::io::Error::from_raw_os_error(libc::ECONNREFUSED));
                }
                m.seen = true;
                Ok(std::fs::File::open("/dev/null").unwrap().into())
            });
            let ms = Duration::from_millis;
            let times = Times { pauses: vec![ms(20)], busy: ms(20), delayed: ms(100), look: ms(40), stable: ms(5000), missing: ms(400) };
            let (req_tx, requests) = mpsc::unbounded_channel();
            let (replies, reply_rx) = mpsc::unbounded_channel();
            let auth = Arc::new(watch::channel(None).0);
            let power = file.map(|f| {
                let m = model.clone();
                let radio = move |block| {
                    m.lock().unwrap().blocked = block;
                    true
                };
                Power::with(f, ms(300), Arc::new(radio), Some(conn.clone()))
            });
            let hold = power.as_ref().map(Power::hold);
            let worker = Worker::new(conn.clone(), CAR.into(), vec![2], pairing, req_tx, reply_rx, auth.clone(), contact.clone(), times.clone(), power.clone());
            let task = tokio::spawn(worker.run());
            Some(Self { model, bluez, requests, replies, auth, answers: vec![], asked: 0, task, power, hold, conn, contact, times, _bus: bus })
        }

        /// The connection to the car ends, and Bluetooth is left to `power`.
        fn leave(&mut self) {
            self.task.abort();
            self.hold = None;
        }

        /// The car is connected again.
        fn come_back(&mut self) {
            let (req_tx, requests) = mpsc::unbounded_channel();
            let (replies, reply_rx) = mpsc::unbounded_channel();
            (self.requests, self.replies) = (requests, replies);
            self.hold = self.power.as_ref().map(Power::hold);
            let worker = Worker::new(
                self.conn.clone(),
                CAR.into(),
                vec![2],
                Pairing::Verified,
                req_tx,
                reply_rx,
                self.auth.clone(),
                self.contact.clone(),
                self.times.clone(),
                self.power.clone(),
            );
            self.task = tokio::spawn(worker.run());
        }

        /// Waits until Bluetooth is on or off.
        async fn powered(&self, on: bool) {
            for _ in 0..500 {
                if self.model.lock().unwrap().off != on {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("Bluetooth is not {}", if on { "on" } else { "off" });
        }

        /// Plays the car until the state is reported; what was seen before.
        async fn until(&mut self, want: HandsFree) -> Vec<HandsFree> {
            let mut seen = Vec::new();
            loop {
                let r = tokio::time::timeout(Duration::from_secs(10), self.requests.recv()).await;
                match r.unwrap_or_else(|_| panic!("no {want:?} after {seen:?}")).expect("ended") {
                    Request::Pair { .. } => {
                        self.asked += 1;
                        let status = if self.answers.is_empty() { 0 } else { self.answers.remove(0) };
                        let already_paired = status == 0 && self.model.lock().unwrap().paired;
                        self.replies.send(Reply::Pairing { status, already_paired }).unwrap();
                        if status == 0 && !already_paired {
                            self.auth.send_replace(Some("123456".into()));
                        }
                    }
                    Request::AuthResult { status } => assert_eq!(status, 0),
                    Request::HandsFree(h) if h == want => return seen,
                    Request::HandsFree(h) => seen.push(h),
                }
            }
        }

        /// Plays the car on; false once the worker has ended.
        async fn until_ended(&mut self) -> bool {
            match self.requests.recv().await {
                Some(Request::Pair { .. }) => {
                    self.replies.send(Reply::Pairing { status: 0, already_paired: false }).unwrap();
                    true
                }
                Some(Request::HandsFree(h)) => {
                    assert_eq!(h, HandsFree::Unknown);
                    true
                }
                Some(_) => true,
                None => false,
            }
        }

        async fn disconnect(&self, reason: &str) {
            {
                let mut m = self.model.lock().unwrap();
                (m.connected, m.hands_free) = (false, false);
            }
            let e = SignalEmitter::new(&self.bluez, DEVICE).unwrap();
            FakeDevice::disconnected(&e, &format!("org.bluez.Reason.{reason}"), "test").await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_new_pairing_connects_the_hands_free_unit() {
        let Some(mut r) = Rig::start(Model::default(), Pairing::Verified).await else { return };
        let seen = r.until(HandsFree::Connected).await;
        assert!(!seen.contains(&HandsFree::Missing));
        let m = r.model.lock().unwrap();
        assert!(m.paired && m.hands_free, "connected is not enough");
        assert_eq!((m.pairings, m.connects), (1, 0));
    }

    #[tokio::test]
    async fn a_refused_link_is_tried_again() {
        let Some(mut r) = Rig::start(Model { refuse_links: 3, ..Model::default() }, Pairing::Verified).await else { return };
        r.until(HandsFree::Connected).await;
        {
            let m = r.model.lock().unwrap();
            assert_eq!((m.links, m.pairings), (4, 1));
        }
        assert_eq!(r.asked, 4, "the car is asked anew for each pairing");
    }

    #[tokio::test]
    async fn a_busy_car_is_asked_again() {
        let Some(mut r) = Rig::start(Model::default(), Pairing::Verified).await else { return };
        r.answers = vec![status::BLUETOOTH_PAIRING_DELAYED, status::BLUETOOTH_UNAVAILABLE];
        r.until(HandsFree::Connected).await;
        assert_eq!(r.asked, 3);
    }

    #[tokio::test]
    async fn a_wrong_address_is_not_repeated() {
        let Some(mut r) = Rig::start(Model::default(), Pairing::Verified).await else { return };
        r.answers = vec![status::BLUETOOTH_INVALID_ADDRESS];
        r.until(HandsFree::Missing).await;
        assert_eq!(r.asked, 1);
        assert!(r.task.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn a_known_car_that_refuses_and_is_busy() {
        let model = Model { seen: true, paired: true, connected: true, refuse_profile: 3, busy: 2, ..Model::default() };
        let Some(mut r) = Rig::start(model, Pairing::Verified).await else { return };
        r.until(HandsFree::Connected).await;
        assert_eq!(r.model.lock().unwrap().pairings, 0);
        assert_eq!(r.asked, 2, "asked again after two failures");
    }

    #[tokio::test]
    async fn a_lost_connection_is_made_again() {
        let model = Model { seen: true, paired: true, ..Model::default() };
        let Some(mut r) = Rig::start(model, Pairing::Verified).await else { return };
        r.until(HandsFree::Connected).await;
        r.disconnect("Remote").await;
        assert_eq!(r.until(HandsFree::Connected).await, [HandsFree::Connecting]);
        assert!(r.model.lock().unwrap().hands_free);
        // The hands-free service alone: noticed when it is looked at.
        r.model.lock().unwrap().hands_free = false;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(r.model.lock().unwrap().hands_free);
    }

    #[tokio::test]
    async fn a_connection_ended_on_the_phone_again_and_again_stays_so() {
        let model = Model { seen: true, paired: true, ..Model::default() };
        let Some(mut r) = Rig::start(model, Pairing::Verified).await else { return };
        for _ in 0..MAX_LOCAL {
            r.until(HandsFree::Connected).await;
            // The worker has to be watching.
            tokio::time::sleep(Duration::from_millis(60)).await;
            r.disconnect("Local").await;
        }
        r.until(HandsFree::Missing).await;
        assert!(!r.model.lock().unwrap().connected);
        assert!(r.task.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn the_user_hears_of_it_once_and_it_goes_on() {
        let Some(mut r) = Rig::start(Model { refuse_links: u32::MAX, ..Model::default() }, Pairing::Verified).await else { return };
        r.until(HandsFree::Missing).await;
        r.model.lock().unwrap().refuse_links = 0;
        assert_eq!(r.until(HandsFree::Connected).await, []);
    }

    #[tokio::test]
    async fn failed_pairings_have_an_end() {
        let Some(mut r) = Rig::start(Model { fail_pairings: u32::MAX, ..Model::default() }, Pairing::Verified).await else { return };
        r.until(HandsFree::Missing).await;
        assert!(r.task.await.unwrap().is_ok());
        assert_eq!(r.model.lock().unwrap().pairings, MAX_PAIRINGS);
    }

    #[tokio::test]
    async fn switched_off_by_the_user_is_no_fault() {
        let model = Model { off: true, seen: true, paired: true, ..Model::default() };
        let Some(mut r) = Rig::start(model, Pairing::Verified).await else { return };
        r.until(HandsFree::Unknown).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(r.requests.try_recv().is_err());
        r.model.lock().unwrap().off = false;
        assert_eq!(r.until(HandsFree::Connected).await, [HandsFree::Connecting]);
    }

    /// A state file of its own for a test; none is there yet.
    fn state_file(name: &str) -> Option<std::path::PathBuf> {
        let f = std::env::temp_dir().join(format!("linauto-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        Some(f)
    }

    fn off() -> Model {
        Model { off: true, seen: true, paired: true, ..Model::default() }
    }

    #[tokio::test]
    async fn bluetooth_is_on_for_the_car_and_off_again() {
        let file = state_file("on-off");
        let Some(mut r) = Rig::start_with(Model { blocked: true, ..off() }, Pairing::Verified, file.clone()).await else { return };
        r.until(HandsFree::Connected).await;
        assert!(file.as_ref().unwrap().exists());
        r.leave();
        r.powered(false).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(r.model.lock().unwrap().blocked, "the radio switch as well");
        assert!(!file.unwrap().exists());
    }

    #[tokio::test]
    async fn bluetooth_that_was_on_stays_on() {
        let model = Model { off: false, ..off() };
        let Some(mut r) = Rig::start_with(model, Pairing::Verified, state_file("was-on")).await else { return };
        r.until(HandsFree::Connected).await;
        r.leave();
        tokio::time::sleep(Duration::from_millis(600)).await;
        r.powered(true).await;
    }

    #[tokio::test]
    async fn a_loose_cable_leaves_bluetooth_on() {
        let Some(mut r) = Rig::start_with(off(), Pairing::Verified, state_file("loose")).await else { return };
        r.until(HandsFree::Connected).await;
        for _ in 0..3 {
            r.leave();
            tokio::time::sleep(Duration::from_millis(100)).await;
            r.come_back();
            r.until(HandsFree::Connected).await;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        r.powered(true).await;
        r.leave();
        r.powered(false).await;
        // And on again for the next drive.
        r.come_back();
        r.until(HandsFree::Connected).await;
    }

    #[tokio::test]
    async fn the_car_leaves_while_bluetooth_comes_on() {
        let file = state_file("early");
        let Some(mut r) = Rig::start_with(Model { fail_power: 2, ..off() }, Pairing::Verified, file.clone()).await else { return };
        while !file.as_ref().unwrap().exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        r.leave();
        tokio::time::timeout(Duration::from_secs(5), async {
            while file.as_ref().unwrap().exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        r.powered(false).await;
    }

    #[tokio::test]
    async fn after_a_crash_bluetooth_is_put_back() {
        let file = state_file("crash");
        std::fs::write(file.as_ref().unwrap(), "released\n").unwrap();
        let model = Model { off: false, ..off() };
        let Some(mut r) = Rig::start_with(model, Pairing::Verified, file.clone()).await else { return };
        r.until(HandsFree::Connected).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        r.powered(true).await;
        r.leave();
        r.powered(false).await;
    }

    #[tokio::test]
    async fn the_end_of_the_program_puts_bluetooth_back_at_once() {
        let Some(mut r) = Rig::start_with(off(), Pairing::Verified, state_file("finish")).await else { return };
        r.until(HandsFree::Connected).await;
        r.leave();
        r.power.as_ref().unwrap().finish().await;
        assert!(r.model.lock().unwrap().off);
    }

    #[tokio::test]
    async fn switched_off_on_the_drive_stays_off_until_the_next() {
        let Some(mut r) = Rig::start_with(off(), Pairing::Verified, state_file("refused")).await else { return };
        r.until(HandsFree::Connected).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        r.model.lock().unwrap().off = true;
        r.disconnect("Local").await;
        r.until(HandsFree::Unknown).await;
        // A loose cable is not a new drive.
        r.leave();
        r.come_back();
        tokio::time::sleep(Duration::from_millis(500)).await;
        r.powered(false).await;
        r.leave();
        tokio::time::sleep(Duration::from_millis(600)).await;
        r.come_back();
        r.until(HandsFree::Connected).await;
    }

    #[tokio::test]
    async fn an_adapter_that_comes_late_is_used() {
        let model = Model { no_adapter: true, ..off() };
        let Some(mut r) = Rig::start_with(model, Pairing::Verified, state_file("late")).await else { return };
        tokio::time::sleep(Duration::from_millis(200)).await;
        r.model.lock().unwrap().no_adapter = false;
        r.until(HandsFree::Connected).await;
    }

    #[tokio::test]
    async fn a_car_without_hands_free_is_connected_all_the_same() {
        let model = Model { seen: true, paired: true, no_hands_free: true, ..Model::default() };
        let Some(mut r) = Rig::start(model, Pairing::Verified).await else { return };
        r.until(HandsFree::Connected).await;
        assert_eq!(r.model.lock().unwrap().connects, 1);
    }

    #[tokio::test]
    async fn an_unpaired_car_is_left_alone_if_pairing_is_off() {
        let Some(mut r) = Rig::start(Model::default(), Pairing::Off).await else { return };
        r.until(HandsFree::Unknown).await;
        assert!(tokio::time::timeout(Duration::from_secs(5), async { while r.until_ended().await {} }).await.is_ok());
        assert_eq!(r.model.lock().unwrap().pairings, 0);
    }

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
