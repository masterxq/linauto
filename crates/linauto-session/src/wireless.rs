//! Cars without a cable: the car connection over the Wi-Fi of the car.
//!
//! A car that can do this offers a Bluetooth serial service. The phone
//! connects it whenever the car is connected over Bluetooth (it asks the
//! car for the channel and opens the link itself, so that connections
//! BlueZ is busy with do not matter), and the two talk in frames of a
//! length, a message number and a protobuf message:
//!
//! 1. the car asks for the version; the phone answers with its version and
//!    a name for itself, and from then on sends a ping every second (a car
//!    that hears nothing gives up),
//! 2. once the car wants the phone (by itself or when somebody chooses it on
//!    the screen) it sends the address and port it listens on,
//! 3. the phone asks for the Wi-Fi of the car and gets its name and key,
//! 4. the phone joins that network and connects the address; from there on
//!    the connection is the same as over USB.
//!
//! The network is joined through NetworkManager for the time of the
//! connection only: the profile is not saved, never carries the default
//! route and goes with the connection or with this service. A Wi-Fi device
//! that is not in use is preferred, so that a phone with a second interface
//! keeps its own network. Wi-Fi that is switched off is switched on for
//! that time if the user allows it.
//!
//! The car connects the phone over Bluetooth, not the other way round, so
//! the adapter is made to accept connections while a car that offers the
//! service is paired. A link that was there while the car was served over
//! the cable is of no use afterwards: it is left for that time and made
//! anew.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use zbus::{proxy, Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::config::{Choice, Config};
use crate::transport::{Reader, Writer};

/// The serial service of the car.
const SERVICE: &str = "4de17a00-52cb-11e6-bdf4-0800200c9a66";
/// Version of the exchange the phone speaks.
const VERSION: (u64, u64) = (4, 2);
const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Longest wait for each step of opening the serial service.
const LINK_TIMEOUT: Duration = Duration::from_secs(10);
const JOIN_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest wait for the network where the car said it is.
const HINT_TIMEOUT: Duration = Duration::from_secs(8);
const TCP_TIMEOUT: Duration = Duration::from_secs(10);
/// Wait before the serial service of a connected car is tried again: a
/// car refuses it for some seconds after the Bluetooth link came up.
const RETRY: Duration = Duration::from_secs(2);
const RETRIES: u32 = 20;

mod id {
    pub const START_REQUEST: u16 = 1;
    pub const INFO_REQUEST: u16 = 2;
    pub const INFO_RESPONSE: u16 = 3;
    pub const VERSION_REQUEST: u16 = 4;
    pub const VERSION_RESPONSE: u16 = 5;
    pub const CONNECT_STATUS: u16 = 6;
    pub const START_RESPONSE: u16 = 7;
    pub const PING_REQUEST: u16 = 8;
    pub const PING_RESPONSE: u16 = 9;
}

/// A car that is connected over its Wi-Fi.
pub struct Offer {
    pub rd: Reader,
    pub wr: Writer,
    pub origin: String,
    /// Dropped when the connection is over: the network of the car is left.
    pub guard: oneshot::Sender<()>,
}

/// The watch for cars without a cable.
pub struct Wireless {
    /// Cars arrive connected.
    pub offers: mpsc::Receiver<Offer>,
    /// A car is served over the cable. The serial service is left for that
    /// time and connected anew afterwards: a car does not start again
    /// through a link that was there while the cable was used.
    pub cable: watch::Sender<bool>,
}

/// `settings` changes when the user changed what is allowed.
pub fn start(cfg: Config, settings: watch::Receiver<u64>) -> Wireless {
    let (tx, offers) = mpsc::channel(1);
    let (cable, cable_rx) = watch::channel(false);
    tokio::spawn(async move {
        if let Err(e) = run(cfg, tx, cable_rx, settings).await {
            log::warn!("wireless: {e:#}");
        }
    });
    Wireless { offers, cable }
}

type Props = HashMap<String, OwnedVariant>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

#[proxy(interface = "org.freedesktop.DBus.ObjectManager", default_service = "org.bluez", default_path = "/")]
trait ObjectManager {
    fn get_managed_objects(&self) -> zbus::Result<Objects>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait NetworkManager {
    fn get_devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn add_and_activate_connection2(
        &self,
        connection: HashMap<&str, HashMap<&str, Variant<'_>>>,
        device: &ObjectPath<'_>,
        specific_object: &ObjectPath<'_>,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath, Props)>;
    fn deactivate_connection(&self, active: &ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn wireless_enabled(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_wireless_enabled(&self, enabled: bool) -> zbus::Result<()>;
}

#[proxy(interface = "org.freedesktop.NetworkManager.Device", default_service = "org.freedesktop.NetworkManager")]
trait NmDevice {
    #[zbus(property)]
    fn device_type(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn interface(&self) -> zbus::Result<String>;
}

#[proxy(interface = "org.freedesktop.NetworkManager.Connection.Active", default_service = "org.freedesktop.NetworkManager")]
trait NmActive {
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
}

/// Addresses of the connected Bluetooth devices that offer the serial
/// service. If a paired device offers it, the adapters are made to accept
/// connections.
async fn cars(conn: &Connection) -> Vec<[u8; 6]> {
    let Ok(om) = ObjectManagerProxy::new(conn).await else { return Vec::new() };
    let Ok(objects) = om.get_managed_objects().await else { return Vec::new() };
    let mut out = Vec::new();
    let mut known = false;
    for ifaces in objects.values() {
        let Some(p) = ifaces.get("org.bluez.Device1") else { continue };
        let connected = p.get("Connected").and_then(|v| bool::try_from(&**v).ok()).unwrap_or(false);
        let paired = p.get("Paired").and_then(|v| bool::try_from(&**v).ok()).unwrap_or(false);
        let offers = match p.get("UUIDs").map(|v| &**v) {
            Some(Variant::Array(a)) => a.iter().any(|u| matches!(u, Variant::Str(s) if s.as_str().eq_ignore_ascii_case(SERVICE))),
            _ => false,
        };
        let address = match p.get("Address").map(|v| &**v) {
            Some(Variant::Str(s)) => crate::bluetooth::parse_address(s.as_str()),
            _ => None,
        };
        known |= paired && offers;
        if let (true, true, Some(a)) = (connected, offers, address) {
            out.push(a);
        }
    }
    if known {
        for (path, ifaces) in &objects {
            if ifaces.contains_key("org.bluez.Adapter1") {
                crate::bluetooth::accept_connections(conn, path).await;
            }
        }
    }
    out
}

/// The request for the protocols of the serial service (service search
/// attribute request of the service discovery protocol).
fn channel_request() -> Vec<u8> {
    let mut uuid = Vec::new();
    for pair in SERVICE.replace('-', "").as_bytes().chunks(2) {
        uuid.push(u8::from_str_radix(std::str::from_utf8(pair).unwrap_or("0"), 16).unwrap_or(0));
    }
    let mut p = vec![0x35, 0x11, 0x1c];
    p.extend_from_slice(&uuid);
    p.extend_from_slice(&[0x04, 0x00]); // at most this many bytes of attributes
    p.extend_from_slice(&[0x35, 0x03, 0x09, 0x00, 0x04]); // the protocol descriptor list
    p.push(0); // no continuation
    let mut out = vec![0x06, 0x00, 0x01];
    out.extend_from_slice(&(p.len() as u16).to_be_bytes());
    out.extend_from_slice(&p);
    out
}

/// The channel in the answer to [`channel_request`]: the number that
/// follows the RFCOMM protocol in the descriptor list.
fn channel_of(answer: &[u8]) -> Option<u8> {
    if answer.first() != Some(&0x07) {
        return None;
    }
    answer.windows(5).find(|w| w[..4] == [0x19, 0x00, 0x03, 0x08]).map(|w| w[4])
}

/// Asks the car for the channel of the serial service and connects it.
fn open(address: [u8; 6]) -> std::io::Result<OwnedFd> {
    use std::io::{Error, ErrorKind};
    const BTPROTO_RFCOMM: libc::c_int = 3;
    #[repr(C)]
    struct SockaddrRc {
        family: libc::sa_family_t,
        bdaddr: [u8; 6],
        channel: u8,
    }
    let sdp = crate::bluetooth::contact(address, LINK_TIMEOUT, false)?;
    let tv = libc::timeval { tv_sec: LINK_TIMEOUT.as_secs() as libc::time_t, tv_usec: 0 };
    let request = channel_request();
    let mut answer = [0u8; 1024];
    // SAFETY: plain socket calls on descriptors owned here; the buffers
    // and address structures outlive the calls.
    unsafe {
        libc::setsockopt(sdp.as_raw_fd(), libc::SOL_SOCKET, libc::SO_RCVTIMEO, &tv as *const _ as *const libc::c_void, std::mem::size_of_val(&tv) as libc::socklen_t);
        if libc::send(sdp.as_raw_fd(), request.as_ptr() as *const libc::c_void, request.len(), 0) < 0 {
            return Err(Error::last_os_error());
        }
        let n = libc::recv(sdp.as_raw_fd(), answer.as_mut_ptr() as *mut libc::c_void, answer.len(), 0);
        if n < 0 {
            return Err(Error::last_os_error());
        }
        let channel = channel_of(&answer[..n as usize]).ok_or_else(|| Error::new(ErrorKind::NotFound, "the car names no channel for the service"))?;
        drop(sdp);
        let fd = libc::socket(libc::AF_BLUETOOTH, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, BTPROTO_RFCOMM);
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        let fd = OwnedFd::from_raw_fd(fd);
        libc::setsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDTIMEO, &tv as *const _ as *const libc::c_void, std::mem::size_of_val(&tv) as libc::socklen_t);
        let mut bdaddr = address;
        bdaddr.reverse();
        let sa = SockaddrRc { family: libc::AF_BLUETOOTH as libc::sa_family_t, bdaddr, channel };
        if libc::connect(fd.as_raw_fd(), &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<SockaddrRc>() as libc::socklen_t) < 0 {
            return Err(Error::last_os_error());
        }
        Ok(fd)
    }
}

/// The network of the car while the phone is in it.
struct Joined {
    net: Net,
    over: oneshot::Receiver<()>,
}

/// A network joined for the car.
struct Net {
    active: OwnedObjectPath,
    iface: String,
    /// Wi-Fi was switched on for it.
    switched_on: bool,
}

async fn leave(conn: &Connection, net: Net) {
    if let Ok(nm) = NetworkManagerProxy::new(conn).await {
        let _ = nm.deactivate_connection(&net.active).await;
        if net.switched_on {
            match nm.set_wireless_enabled(false).await {
                Ok(()) => log::info!("wireless: Wi-Fi switched off again"),
                Err(e) => log::warn!("wireless: switching Wi-Fi off again: {e}"),
            }
        }
    }
    log::info!("wireless: left the network of the car");
}

async fn run(cfg: Config, offers: mpsc::Sender<Offer>, mut cable: watch::Receiver<bool>, mut settings: watch::Receiver<u64>) -> Result<()> {
    let conn = Connection::system().await.context("connecting to the system bus")?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.bluez")
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .build()?;
    let mut changes = zbus::MessageStream::for_match_rule(rule, &conn, std::num::NonZero::new(32)).await?;
    let phone = Phone { name: cfg.device_name.clone(), instance: instance_id() };
    let mut joined: Option<Joined> = None;
    let mut retries = 0u32;
    let mut allowed = None;
    loop {
        let now = Choice::load(&cfg).wireless;
        if allowed != Some(now) {
            log::info!("wireless: {}", if now { "cars are served over their Wi-Fi" } else { "switched off" });
            allowed = Some(now);
        }
        settings.borrow_and_update();
        let cars = if *cable.borrow_and_update() || !now { Vec::new() } else { cars(&conn).await };
        for address in &cars {
            let address = *address;
            match tokio::task::spawn_blocking(move || open(address)).await? {
                Ok(fd) => {
                    retries = 0;
                    match serve(&conn, fd, &cfg, &phone, &offers, &mut joined, &mut cable, &mut settings).await {
                        Ok(()) => log::info!("wireless: the service of the car is closed"),
                        Err(e) => log::info!("wireless: service of the car ended: {e:#}"),
                    }
                    break;
                }
                Err(e) => log::info!("wireless: the service of the car is not reachable: {e}"),
            }
        }
        // Until a device comes or goes, something else changes, or the
        // time to try again.
        let again = tokio::time::Instant::now() + RETRY;
        loop {
            let over = async {
                match joined.as_mut() {
                    Some(j) => {
                        let _ = (&mut j.over).await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                m = changes.next() => {
                    let Some(Ok(m)) = m else { bail!("the system bus is gone") };
                    if device_change(&m) {
                        retries = 0;
                        break;
                    }
                }
                _ = tokio::time::sleep_until(again), if !cars.is_empty() && retries < RETRIES => {
                    retries += 1;
                    break;
                }
                r = cable.changed() => {
                    r?;
                    retries = 0;
                    break;
                }
                r = settings.changed() => {
                    r?;
                    retries = 0;
                    break;
                }
                _ = over => {
                    if let Some(j) = joined.take() {
                        leave(&conn, j.net).await;
                    }
                }
            }
        }
    }
}

/// Whether a property change says that a device came, went or has its
/// services known now, or that Bluetooth was switched.
fn device_change(m: &zbus::Message) -> bool {
    let body = m.body();
    let Ok((iface, changed, _)) = body.deserialize::<(String, Props, Vec<String>)>() else { return false };
    match iface.as_str() {
        "org.bluez.Device1" => ["Connected", "ServicesResolved", "UUIDs", "Paired"].iter().any(|k| changed.contains_key(*k)),
        // Switched on: it may have to be made to accept connections.
        "org.bluez.Adapter1" => changed.contains_key("Powered"),
        _ => false,
    }
}

struct Phone {
    name: String,
    instance: String,
}

/// A name for this phone that stays the same and tells nothing else: a
/// digest of the machine id.
fn instance_id() -> String {
    let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in machine.trim().bytes().chain(*b"linauto wireless") {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// What the car said about where and how to reach it.
#[derive(Default)]
struct Target {
    address: Option<(String, u16)>,
    /// Frequency in MHz the car named with its version, 0 if none.
    frequency: u64,
}

struct Network {
    ssid: Vec<u8>,
    key: String,
    bssid: Option<[u8; 6]>,
    security: u64,
    /// Frequency in MHz the network is expected on, 0 if not known.
    frequency: u64,
    /// Wi-Fi may be switched on for it.
    switch_on: bool,
}

/// Band and channel of a frequency in MHz, as NetworkManager names them.
fn channel(frequency: u64) -> Option<(&'static str, u32)> {
    match frequency {
        2412..=2472 => Some(("bg", ((frequency - 2407) / 5) as u32)),
        2484 => Some(("bg", 14)),
        5160..=5885 => Some(("a", ((frequency - 5000) / 5) as u32)),
        _ => None,
    }
}

/// Talks to the serial service of one car until it closes.
#[allow(clippy::too_many_arguments)]
async fn serve(
    conn: &Connection,
    fd: OwnedFd,
    cfg: &Config,
    phone: &Phone,
    offers: &mpsc::Sender<Offer>,
    joined: &mut Option<Joined>,
    cable: &mut watch::Receiver<bool>,
    settings: &mut watch::Receiver<u64>,
) -> Result<()> {
    // The link is a stream socket; the type of the standard library that
    // wraps one without asking for its family is the Unix stream.
    let s = std::os::unix::net::UnixStream::from(fd);
    s.set_nonblocking(true)?;
    let (mut rd, mut wr) = tokio::net::UnixStream::from_std(s)?.into_split();
    log::info!("wireless: connected to the service of the car");
    let (out, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            if wr.write_all(&frame).await.is_err() {
                break;
            }
        }
    });
    let (msg_tx, mut msgs) = mpsc::unbounded_channel::<(u16, Vec<u8>)>();
    let reader = tokio::spawn(async move {
        loop {
            let mut head = [0u8; 4];
            if rd.read_exact(&mut head).await.is_err() {
                break;
            }
            let mut body = vec![0u8; usize::from(u16::from_be_bytes([head[0], head[1]]))];
            if rd.read_exact(&mut body).await.is_err() || msg_tx.send((u16::from_be_bytes([head[2], head[3]]), body)).is_err() {
                break;
            }
        }
    });
    let (done_tx, mut done) = mpsc::channel::<Result<(tokio::net::TcpStream, Net, String)>>(1);
    let mut target = Target::default();
    let mut pinging = false;
    let mut joining = false;
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let r = loop {
        let over = async {
            match joined.as_mut() {
                Some(j) => {
                    let _ = (&mut j.over).await;
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            m = msgs.recv() => {
                let Some((kind, body)) = m else { break Ok(()) };
                let f = fields(&body);
                match kind {
                    id::VERSION_REQUEST => {
                        log::info!("wireless: the car speaks version {}.{}", int(&f, 1).unwrap_or(0), int(&f, 2).unwrap_or(0));
                        target.frequency = int(&f, 4).unwrap_or(0);
                        let mut info = Vec::new();
                        put_bytes(&mut info, 1, phone.instance.as_bytes());
                        put_bytes(&mut info, 2, phone.name.as_bytes());
                        let mut b = Vec::new();
                        put_int(&mut b, 1, VERSION.0);
                        put_int(&mut b, 2, VERSION.1);
                        put_bytes(&mut b, 3, phone.instance.as_bytes());
                        put_int(&mut b, 4, 0);
                        put_int(&mut b, 5, 0);
                        put_bytes(&mut b, 6, &info);
                        send(&out, id::VERSION_RESPONSE, &b);
                        pinging = true;
                    }
                    id::START_REQUEST => {
                        let (Some(ip), Some(port)) = (text(&f, 1), int(&f, 2).and_then(|p| u16::try_from(p).ok())) else {
                            log::warn!("wireless: start request without an address");
                            continue;
                        };
                        log::info!("wireless: the car waits on {ip}:{port}");
                        target.address = Some((ip, port));
                        let mut b = Vec::new();
                        put_int(&mut b, 3, 0);
                        send(&out, id::START_RESPONSE, &b);
                        send(&out, id::INFO_REQUEST, &[]);
                    }
                    id::INFO_RESPONSE => {
                        let Some((ip, port)) = target.address.clone() else { continue };
                        if joining || joined.is_some() {
                            log::info!("wireless: the car asks again while a connection is there or on its way");
                            continue;
                        }
                        let Some(ssid) = bytes(&f, 1) else {
                            log::warn!("wireless: the car named no network");
                            continue;
                        };
                        let net = Network {
                            ssid: ssid.to_vec(),
                            key: text(&f, 2).unwrap_or_default(),
                            bssid: text(&f, 3).and_then(|t| parse_bssid(&t)),
                            security: int(&f, 4).unwrap_or(0),
                            frequency: target.frequency,
                            switch_on: Choice::load(cfg).wifi_on,
                        };
                        joining = true;
                        let (conn, out, done_tx) = (conn.clone(), out.clone(), done_tx.clone());
                        tokio::spawn(async move {
                            let r = reach(&conn, &net, &ip, port, &out).await;
                            let _ = done_tx.send(r).await;
                        });
                    }
                    id::PING_REQUEST => send(&out, id::PING_RESPONSE, &body),
                    id::PING_RESPONSE => {}
                    other => log::debug!("wireless: message {other} of {} bytes ignored", body.len()),
                }
            }
            Some(r) = done.recv() => {
                joining = false;
                match r {
                    Ok((stream, net, origin)) => {
                        let (guard, over) = oneshot::channel();
                        let (rd, wr) = stream.into_split();
                        let offer = Offer { rd: Box::new(rd), wr: Box::new(wr), origin, guard };
                        match offers.try_send(offer) {
                            Ok(()) => *joined = Some(Joined { net, over }),
                            Err(_) => {
                                log::info!("wireless: the session is busy, connection dropped");
                                leave(conn, net).await;
                            }
                        }
                    }
                    Err(e) => log::warn!("wireless: {e:#}"),
                }
            }
            r = cable.changed() => {
                if r.is_err() || *cable.borrow() {
                    log::info!("wireless: the cable is used for the car");
                    break Ok(());
                }
            }
            r = settings.changed() => {
                if r.is_err() || !Choice::load(cfg).wireless {
                    break Ok(());
                }
            }
            _ = ping.tick(), if pinging => {
                let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                let mut b = Vec::new();
                put_int(&mut b, 1, ms);
                send(&out, id::PING_REQUEST, &b);
            }
            _ = over => {
                if let Some(j) = joined.take() {
                    leave(conn, j.net).await;
                }
            }
        }
    };
    reader.abort();
    writer.abort();
    r
}

fn send(out: &mpsc::UnboundedSender<Vec<u8>>, kind: u16, body: &[u8]) {
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u16).to_be_bytes());
    frame.extend_from_slice(&kind.to_be_bytes());
    frame.extend_from_slice(body);
    let _ = out.send(frame);
}

/// Joins the network of the car, tells the car and connects it.
async fn reach(conn: &Connection, net: &Network, ip: &str, port: u16, out: &mpsc::UnboundedSender<Vec<u8>>) -> Result<(tokio::net::TcpStream, Net, String)> {
    let joined = join(conn, net).await?;
    log::info!("wireless: joined the network of the car on {}", joined.iface);
    let mut b = Vec::new();
    put_int(&mut b, 1, 0);
    send(out, id::CONNECT_STATUS, &b);
    let connect = async {
        let address: std::net::SocketAddr = format!("{ip}:{port}").parse().context("address of the car")?;
        let socket = if address.is_ipv4() { tokio::net::TcpSocket::new_v4()? } else { tokio::net::TcpSocket::new_v6()? };
        if let Err(e) = socket.bind_device(Some(joined.iface.as_bytes())) {
            log::debug!("wireless: not bound to {}: {e}", joined.iface);
        }
        let s = tokio::time::timeout(TCP_TIMEOUT, socket.connect(address))
            .await
            .map_err(|_| anyhow!("the car did not accept the connection in time"))?
            .with_context(|| format!("connecting to {address}"))?;
        s.set_nodelay(true)?;
        Ok::<_, anyhow::Error>(s)
    };
    match connect.await {
        Ok(s) => {
            let origin = format!("transport wireless {ip}:{port} on {}", joined.iface);
            Ok((s, joined, origin))
        }
        Err(e) => {
            leave(conn, joined).await;
            Err(e)
        }
    }
}

/// Joins the network through NetworkManager: first where the car said it
/// is, which spares the search over all channels, then anywhere.
async fn join(conn: &Connection, net: &Network) -> Result<Net> {
    let nm = NetworkManagerProxy::new(conn).await?;
    let mut switched_on = false;
    if !nm.wireless_enabled().await.unwrap_or(true) {
        anyhow::ensure!(net.switch_on, "Wi-Fi is switched off");
        nm.set_wireless_enabled(true).await.context("switching Wi-Fi on")?;
        log::info!("wireless: Wi-Fi switched on for the car");
        switched_on = true;
    }
    let hint = channel(net.frequency);
    let mut last = anyhow!("the network of the car was not joined");
    let tries = match hint {
        Some(_) => vec![(hint, HINT_TIMEOUT), (None, JOIN_TIMEOUT)],
        None => vec![(None, JOIN_TIMEOUT)],
    };
    for (place, wait) in tries {
        if place.is_none() && hint.is_some() {
            log::info!("wireless: the network is not where the car said ({last:#}), searching");
        }
        match tokio::time::timeout(wait, join_at(conn, &nm, net, place)).await {
            Ok(Ok((active, iface))) => return Ok(Net { active, iface, switched_on }),
            Ok(Err(e)) => last = e,
            Err(_) => last = anyhow!("the network of the car was not joined in time"),
        }
    }
    if switched_on {
        let _ = nm.set_wireless_enabled(false).await;
    }
    Err(last)
}

/// One try to join; returns the active connection and the interface. A
/// try that is given up leaves nothing behind: the connection goes with
/// its activation.
async fn join_at(conn: &Connection, nm: &NetworkManagerProxy<'_>, net: &Network, place: Option<(&str, u32)>) -> Result<(OwnedObjectPath, String)> {
    // Wi-Fi devices NetworkManager can use (type 2, state "disconnected"
    // or beyond); one that is not connected first. After switching Wi-Fi
    // on they take a moment.
    let (device, iface) = loop {
        let mut devices = Vec::new();
        for path in nm.get_devices().await.context("asking NetworkManager for its devices")? {
            let dev = NmDeviceProxy::builder(conn).path(&path).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
            if dev.device_type().await.ok() != Some(2) {
                continue;
            }
            let state = dev.state().await.unwrap_or(0);
            if state >= 30 {
                devices.push((state != 30, path.clone(), dev.interface().await.unwrap_or_default()));
            }
        }
        devices.sort_by_key(|d| d.0);
        match devices.into_iter().next() {
            Some((_, device, iface)) => break (device, iface),
            None => tokio::time::sleep(Duration::from_millis(300)).await,
        }
    };

    let mut connection = HashMap::new();
    connection.insert("id", Variant::from("linauto car"));
    connection.insert("type", Variant::from("802-11-wireless"));
    connection.insert("autoconnect", Variant::from(false));
    let mut wifi = HashMap::new();
    wifi.insert("ssid", Variant::from(net.ssid.clone()));
    if let Some(b) = net.bssid {
        wifi.insert("bssid", Variant::from(b.to_vec()));
    }
    if let Some((band, channel)) = place {
        wifi.insert("band", Variant::from(band));
        wifi.insert("channel", Variant::from(channel));
    }
    let mut ipv4 = HashMap::new();
    ipv4.insert("method", Variant::from("auto"));
    ipv4.insert("never-default", Variant::from(true));
    let mut ipv6 = HashMap::new();
    ipv6.insert("method", Variant::from("disabled"));
    let mut settings = HashMap::new();
    settings.insert("connection", connection);
    settings.insert("802-11-wireless", wifi);
    settings.insert("ipv4", ipv4);
    settings.insert("ipv6", ipv6);
    // Security mode 1 is an open network; the others are served with a
    // key.
    if net.security != 1 && !net.key.is_empty() {
        let mut security = HashMap::new();
        security.insert("key-mgmt", Variant::from("wpa-psk"));
        security.insert("psk", Variant::from(net.key.as_str()));
        settings.insert("802-11-wireless-security", security);
    }
    let mut options = HashMap::new();
    options.insert("persist", Variant::from("volatile"));
    options.insert("bind-activation", Variant::from("dbus-client"));
    let (_, active, _) = nm
        .add_and_activate_connection2(settings, &device, &ObjectPath::try_from("/")?, options)
        .await
        .context("joining the network of the car")?;
    // Given up from outside: the activation must not stay behind.
    let guard = Deactivate { conn: conn.clone(), active: Some(active.clone()) };
    let state = NmActiveProxy::builder(conn).path(&active).cache_properties(zbus::proxy::CacheProperties::No).build().await?;
    loop {
        match state.state().await {
            Ok(2) => {
                guard.keep();
                return Ok((active, iface));
            }
            Ok(0 | 1) => {}
            _ => bail!("the network of the car refused the phone"),
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Ends an activation that is not kept.
struct Deactivate {
    conn: Connection,
    active: Option<OwnedObjectPath>,
}

impl Deactivate {
    fn keep(mut self) {
        self.active = None;
    }
}

impl Drop for Deactivate {
    fn drop(&mut self) {
        if let Some(active) = self.active.take() {
            let conn = self.conn.clone();
            tokio::spawn(async move {
                if let Ok(nm) = NetworkManagerProxy::new(&conn).await {
                    let _ = nm.deactivate_connection(&active).await;
                }
            });
        }
    }
}

fn parse_bssid(text: &str) -> Option<[u8; 6]> {
    let mut out = [0u8; 6];
    let mut parts = text.split(':');
    for o in &mut out {
        *o = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    parts.next().is_none().then_some(out)
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let x = *b.get(i)?;
        v |= u64::from(x & 0x7f) << (7 * i);
        if x & 0x80 == 0 {
            *b = &b[i + 1..];
            return Some(v);
        }
    }
    None
}

/// The top-level fields of a protobuf message; stops at the first thing it
/// cannot read.
fn fields(mut b: &[u8]) -> Vec<(u64, Field<'_>)> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let Some(key) = varint(&mut b) else { break };
        match key & 7 {
            0 => match varint(&mut b) {
                Some(v) => out.push((key >> 3, Field::Int(v))),
                None => break,
            },
            2 => {
                let Some(n) = varint(&mut b).and_then(|n| usize::try_from(n).ok()) else { break };
                if b.len() < n {
                    break;
                }
                out.push((key >> 3, Field::Bytes(&b[..n])));
                b = &b[n..];
            }
            1 if b.len() >= 8 => b = &b[8..],
            5 if b.len() >= 4 => b = &b[4..],
            _ => break,
        }
    }
    out
}

fn int(f: &[(u64, Field<'_>)], number: u64) -> Option<u64> {
    f.iter().find_map(|(n, v)| match v {
        Field::Int(v) if *n == number => Some(*v),
        _ => None,
    })
}

fn bytes<'a>(f: &[(u64, Field<'a>)], number: u64) -> Option<&'a [u8]> {
    f.iter().find_map(|(n, v)| match v {
        Field::Bytes(v) if *n == number => Some(*v),
        _ => None,
    })
}

fn text(f: &[(u64, Field<'_>)], number: u64) -> Option<String> {
    bytes(f, number).map(|b| String::from_utf8_lossy(b).into_owned())
}

fn put_varint(b: &mut Vec<u8>, mut v: u64) {
    loop {
        let x = (v & 0x7f) as u8;
        v >>= 7;
        b.push(if v == 0 { x } else { x | 0x80 });
        if v == 0 {
            return;
        }
    }
}

fn put_int(b: &mut Vec<u8>, number: u64, v: u64) {
    put_varint(b, number << 3);
    put_varint(b, v);
}

fn put_bytes(b: &mut Vec<u8>, number: u64, v: &[u8]) {
    put_varint(b, number << 3 | 2);
    put_varint(b, v.len() as u64);
    b.extend_from_slice(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let mut b = Vec::new();
        put_bytes(&mut b, 1, b"192.168.1.1");
        put_int(&mut b, 2, 5288);
        put_int(&mut b, 3, 0);
        let f = fields(&b);
        assert_eq!(text(&f, 1).as_deref(), Some("192.168.1.1"));
        assert_eq!(int(&f, 2), Some(5288));
        assert_eq!(int(&f, 3), Some(0));
        assert_eq!(int(&f, 1), None);
        assert!(fields(&[0x0a, 5, 1]).is_empty());
    }

    #[test]
    fn channels() {
        let r = channel_request();
        assert_eq!(r.len(), 5 + 27);
        assert_eq!(&r[5..10], &[0x35, 0x11, 0x1c, 0x4d, 0xe1]);
        let answer = [0x07, 0, 1, 0, 20, 0, 17, 0x35, 15, 0x35, 13, 0x09, 0, 4, 0x35, 8, 0x35, 3, 0x19, 1, 0, 0x35, 5, 0x19, 0, 3, 0x08, 6, 0];
        assert_eq!(channel_of(&answer), Some(6));
        assert_eq!(channel_of(&[0x01, 0, 1, 0, 2, 0, 2]), None);
    }

    #[test]
    fn channels_of_frequencies() {
        assert_eq!(channel(2412), Some(("bg", 1)));
        assert_eq!(channel(2484), Some(("bg", 14)));
        assert_eq!(channel(5745), Some(("a", 149)));
        assert_eq!(channel(5180), Some(("a", 36)));
        assert_eq!(channel(0), None);
    }

    #[test]
    fn frames() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        send(&tx, id::CONNECT_STATUS, &[8, 0]);
        assert_eq!(rx.try_recv().unwrap(), vec![0, 2, 0, 6, 8, 0]);
    }

    #[test]
    fn addresses_of_access_points() {
        assert_eq!(parse_bssid("0A:1b:22:33:44:ff"), Some([0x0a, 0x1b, 0x22, 0x33, 0x44, 0xff]));
        assert_eq!(parse_bssid("0A:1b:22:33:44"), None);
        assert_eq!(parse_bssid("0A:1b:22:33:44:ff:00"), None);
    }

    #[test]
    fn instance_is_stable() {
        assert_eq!(instance_id(), instance_id());
        assert_eq!(instance_id().len(), 16);
    }
}
