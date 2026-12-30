//! linauto-session: connects the phone to a car head unit.

#[cfg(feature = "pipewire")]
mod audio;
#[cfg(all(not(feature = "pipewire"), feature = "pulseaudio"))]
#[path = "audio_pulse.rs"]
mod audio;
#[cfg(not(any(feature = "pipewire", feature = "pulseaudio")))]
#[path = "audio_none.rs"]
mod audio;
mod audio_api;
mod access;
mod bluetooth;
mod btpower;
mod bus;
mod calls;
mod capture;
mod config;
mod details;
#[cfg(feature = "pipewire")]
mod defaultsink;
mod daylight;
mod dnd;
mod lines;
mod media;
#[cfg(feature = "pipewire")]
mod micbuffer;
mod mpris;
mod navigation;
mod ping;
mod router;
mod stream;
mod transport;
mod vehicle;
mod video;
mod wireless;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_ipc::update;
use linauto_ipc::{ToCompositor, ToSession, TouchAction};
use linauto_protocol::ids::{self, keycode, touch_action, video_focus};
use linauto_protocol::phone::{Event, InputEvent, PhoneConfig, PhoneSession, SensorEvent, VideoModeInfo};
use linauto_protocol::tls::{self, TlsConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, watch};

use config::{Config, Transport, VideoSourceKind};

struct Options {
    config: Option<PathBuf>,
    /// End the session after this many seconds (development and tests).
    duration: Option<f64>,
}

fn parse_args() -> Result<Options> {
    let mut o = Options { config: None, duration: None };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-c" | "--config" => o.config = Some(args.next().context("--config needs a path")?.into()),
            "--duration" => o.duration = Some(args.next().context("--duration needs seconds")?.parse()?),
            "-h" | "--help" => {
                println!("usage: linauto-session [--config FILE] [--duration SECONDS]\n       linauto-session --vehicle-access list | allow APP | deny APP | allow --all | deny --all");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--vehicle-access") {
        let default = Config::load(None).map_or(true, |c| c.vehicle.location == config::LocationAccess::Allow);
        return match rt.block_on(access::command(&args[1..], default)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    linauto_capture::logtee::init("info");
    match rt.block_on(async {
        let opts = parse_args()?;
        let cfg = Config::load(opts.config.as_deref())?;
        if cfg.history.enabled {
            if let Err(e) = linauto_capture::logtee::history(&cfg.history.file, cfg.history.max_kb << 10, "session") {
                log::warn!("history {}: {e}", cfg.history.file.display());
            }
        }
        log::info!("linauto-session {} started; {}", linauto_capture::version(), linauto_capture::system());
        log::info!(
            "video settings: source {:?}, encoder {}, converter {}, up to {}x{} at {} pictures per second; transport {:?}",
            cfg.video.source,
            cfg.video.encoder,
            cfg.video.converter,
            cfg.video.max_width,
            cfg.video.max_height,
            cfg.video.max_fps,
            cfg.transport
        );
        capture::start(&cfg.capture);
        ensure_identity(&cfg)?;
        run(cfg, opts).await
    }) {
        Ok(code) => code,
        Err(e) => {
            log::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Creates the identity on first use: a private CA and a phone certificate
/// signed by it, valid for ten years. Existing files stay untouched.
fn ensure_identity(cfg: &Config) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let (cert, key) = (&cfg.identity.cert, &cfg.identity.key);
    if cert.exists() || key.exists() {
        return Ok(());
    }
    let write = |p: &std::path::Path, data: &[u8], mode: u32| -> Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(p)?;
        f.write_all(data).with_context(|| format!("writing {}", p.display()))
    };
    let name = if cfg.device_name.is_empty() { "linauto phone" } else { cfg.device_name.as_str() };
    let ca = linauto_protocol::identity::create_ca(&format!("{name} CA"), 3650)?;
    let phone = linauto_protocol::identity::create_signed(name, 3650, &ca)?;
    write(key, &phone.key_pem, 0o600)?;
    let mut chain = phone.cert_pem.clone();
    chain.extend_from_slice(&ca.cert_pem);
    write(cert, &chain, 0o644)?;
    log::info!("identity created in {}", cert.parent().map(|p| p.display().to_string()).unwrap_or_default());
    Ok(())
}

fn tls_config(cfg: &Config) -> Result<TlsConfig> {
    let system = config::Identity::in_dir(std::path::Path::new("/usr/share/linauto/identity"));
    let id = cfg.identity.for_connection(&system);
    let cert = std::fs::read(&id.cert).with_context(|| format!("reading {}", id.cert.display()))?;
    let key = std::fs::read(&id.key).with_context(|| format!("reading {}", id.key.display()))?;
    let mut t = TlsConfig::new(cert, key);
    t.verify = match cfg.peer.verify {
        config::PeerVerify::None => tls::PeerVerify::None,
        config::PeerVerify::Record => tls::PeerVerify::Record,
        config::PeerVerify::Ca => {
            let p = cfg.peer.ca.as_ref().context("peer.verify = \"ca\" needs peer.ca")?;
            t.peer_ca_pem = Some(std::fs::read(p).with_context(|| format!("reading {}", p.display()))?);
            tls::PeerVerify::Ca
        }
    };
    if let Some(c) = &cfg.peer.ciphers {
        t.ciphers = c.clone();
    }
    Ok(t)
}

/// Picks the offered H.264 mode within the configured limits whose visible
/// area (picture without margins) comes closest to the car's touch screen,
/// which has the size of the car display: the car then shows the picture
/// without scaling. Among equal ones the smaller picture wins. Without a
/// touch screen: the largest. `hardware`: the largest picture the hardware
/// encoder takes; modes within it come first, so that a car with a large
/// display does not push a phone with a small encoder to the software
/// encoder.
fn choose_mode(modes: &[VideoModeInfo], cfg: &config::Video, display: Option<(u32, u32)>, hardware: Option<(u32, u32)>) -> Option<VideoModeInfo> {
    let usable: Vec<&VideoModeInfo> = modes
        .iter()
        .filter(|m| m.codec == ids::codec::VIDEO_H264_BP)
        .filter(|m| m.width.max(m.height) <= cfg.max_width.max(cfg.max_height) && m.width.min(m.height) <= cfg.max_width.min(cfg.max_height))
        .collect();
    let pick = |modes: &[&VideoModeInfo]| -> Option<VideoModeInfo> {
        match display.filter(|d| d.0 > 0 && d.1 > 0) {
            Some((dw, dh)) => modes
                .iter()
                .min_by_key(|m| {
                    let (vw, vh) = (m.width.saturating_sub(m.width_margin), m.height.saturating_sub(m.height_margin));
                    // Display pixels not covered by picture pixels (upscaling).
                    let missing = (dw as u64 * dh as u64).saturating_sub(vw as u64 * vh as u64);
                    (missing, m.width * m.height)
                })
                .map(|m| (*m).clone()),
            None => modes.iter().max_by_key(|m| (m.width * m.height, m.fps.min(cfg.max_fps))).map(|m| (*m).clone()),
        }
    };
    let all = pick(&usable);
    let Some((hw, hh)) = hardware else { return all };
    let within: Vec<&VideoModeInfo> =
        usable.iter().copied().filter(|m| m.width.max(m.height) <= hw.max(hh) && m.width.min(m.height) <= hw.min(hh)).collect();
    match (pick(&within), all) {
        (Some(w), Some(a)) => {
            if w.index != a.index {
                log::info!("video mode {}x{} left out: the hardware encoder takes up to {hw}x{hh}", a.width, a.height);
            }
            Some(w)
        }
        (None, Some(a)) => {
            log::warn!("no offered video mode fits the hardware encoder (up to {hw}x{hh}); {}x{} needs the software encoder", a.width, a.height);
            Some(a)
        }
        (_, None) => None,
    }
}

/// The largest picture of the hardware encoder the configuration allows.
fn hardware_limit(cfg: &config::Video) -> Option<(u32, u32)> {
    let limit = match cfg.encoder.as_str() {
        "software" => None,
        "auto" | "v4l2" => linauto_encode::v4l2::h264_size_limit(None),
        other => linauto_encode::v4l2::h264_size_limit(Some(std::path::Path::new(other.strip_prefix("v4l2:")?))),
    };
    if let Some((w, h)) = limit {
        log::info!("hardware encoder takes pictures up to {w}x{h}");
    }
    limit
}

/// The range of the touch coordinates of the car, which the visible part of
/// the picture covers.
///
/// Cars announce a touch screen of the size of their display and send
/// positions on it; the visible part of the picture fills the display.
/// Some head units announce the size of the whole picture instead and send
/// positions within its visible part. With a mode without margins both are
/// the same.
fn touch_area(setting: config::TouchArea, announced: Option<(u32, u32)>, mode: &VideoModeInfo) -> (u32, u32) {
    let visible = (mode.width.saturating_sub(mode.width_margin), mode.height.saturating_sub(mode.height_margin));
    let announced = announced.filter(|a| a.0 > 0 && a.1 > 0);
    match (setting, announced) {
        (config::TouchArea::Visible, _) | (_, None) => visible,
        (config::TouchArea::Announced, Some(a)) => a,
        (config::TouchArea::Auto, Some(a)) if a == (mode.width, mode.height) => visible,
        (config::TouchArea::Auto, Some(a)) => a,
    }
}

/// A compositor that ended is started again after this pause.
const SOURCE_RESTART: Duration = Duration::from_secs(2);

/// A car that stays silent this long goes away: the phone leaves accessory
/// mode, and the car enumerates it again.
const CAR_SILENCE: Duration = Duration::from_secs(10);
/// Longest wait for a car that asked over the cable while it was served
/// over Wi-Fi to connect over the cable.
const CABLE_TAKEOVER: Duration = Duration::from_secs(20);

/// Connections in a row that ended before the car described its services
/// (silent car, refused protocol version), after which the phone stops
/// leaving accessory mode.
const FAILED_CONNECTIONS: u32 = 2;

struct VideoState {
    mode: VideoModeInfo,
    source: Option<video::VideoSource>,
    /// Takes the compositor when the session ends, if it stays resident.
    park: Option<Parking>,
    stream: stream::VideoStream,
    source_since: Instant,
    last_report: Instant,
    reported: u64,
}

impl VideoState {
    fn send(&self, m: ToCompositor) {
        if let Some(s) = &self.source {
            s.send(m);
        }
    }

    fn send_all(&self, ms: Vec<ToCompositor>) {
        for m in ms {
            self.send(m);
        }
    }
}

/// Sends the media start of the video stream and starts the stream.
fn start_video(phone: &mut PhoneSession, v: &mut VideoState) -> Result<(), linauto_protocol::Error> {
    let channel = v.stream.channel;
    phone.media_start(channel, v.mode.index)?;
    let out = v.stream.on_started(phone)?;
    v.send_all(out);
    log::info!("video stream started (max {} unacknowledged)", phone.media_max_unacked(channel));
    Ok(())
}

/// Compositor kept between car sessions (`video.resident`).
type Parking = std::sync::Arc<std::sync::Mutex<Option<video::VideoSource>>>;

impl Drop for VideoState {
    fn drop(&mut self) {
        if let (Some(mut s), Some(park)) = (self.source.take(), self.park.as_ref()) {
            if s.reusable() {
                s.send(ToCompositor::Release);
                *park.lock().unwrap() = Some(s);
            }
        }
    }
}

/// The video source for a car: the resident compositor if one runs, else
/// a new one.
fn start_source(cfg: &Config, mode: &VideoModeInfo, park: Option<&Parking>) -> Result<video::VideoSource> {
    let parked = park.and_then(|p| p.lock().unwrap().take()).and_then(|mut s| s.reusable().then_some(s));
    let source = match (cfg.video.source, parked) {
        (VideoSourceKind::Compositor, Some(mut s)) => {
            log::info!("video: resident compositor");
            s.drain();
            s
        }
        (VideoSourceKind::Compositor, None) => video::spawn_compositor(&cfg.video.compositor, cfg.history.enabled.then_some((cfg.history.file.as_path(), cfg.history.max_kb << 10)))?,
        (VideoSourceKind::TestPattern, _) => video::test_pattern(),
    };
    source.send(ToCompositor::Configure {
        width: mode.width,
        height: mode.height,
        margin_w: mode.width_margin,
        margin_h: mode.height_margin,
        fps: mode.fps.min(cfg.video.max_fps),
        density: mode.density,
        encoder: cfg.video.encoder.clone(),
        converter: cfg.video.converter.clone(),
    });
    Ok(source)
}

/// State that outlives one session with a car.
struct Shared {
    state_tx: watch::Sender<bus::State>,
    req_rx: mpsc::UnboundedReceiver<bus::Request>,
    bus_conn: Option<zbus::Connection>,
    /// Media keys go here; `None` without a session bus.
    media: Option<mpsc::UnboundedSender<media::Command>>,
    lock: Option<watch::Receiver<bool>>,
    /// The phone was unlocked since the service started.
    unlocked_once: bool,
    /// "Do not disturb" is on.
    dnd: watch::Receiver<bool>,
    /// The resident compositor between cars.
    park: Parking,
    /// The car sent data in the current or last connection.
    car_spoke: bool,
    /// The car described its services in the current or last connection.
    car_discovered: bool,
    /// The last session ended to let the cable take over.
    to_cable: bool,
    /// Counts the changes of the settings page.
    settings: watch::Receiver<u64>,
    /// The car is connected over its Wi-Fi.
    over_wifi: bool,
    /// The car asked for the cable but did not come over it: it is left
    /// on Wi-Fi until the cable is unplugged.
    cable_failed: bool,
    /// Technical details of the connection for the user interface.
    details: details::Shared,
    drive: details::Drive,
    /// Values of the car for applications, and the sensors they want.
    vehicle: vehicle::Vehicle,
    sensors_wanted: mpsc::UnboundedReceiver<i32>,
    /// The application that guides.
    navigation: navigation::Navigation,
    /// The call the user interface shows.
    call: watch::Receiver<Option<calls::Call>>,
    /// Bluetooth that is on only for the car.
    bluetooth: btpower::Power,
}

impl Shared {
    fn gate_open(&self, cfg: &Config) -> bool {
        !cfg.policy.require_unlock || self.unlocked_once
    }

    fn note_lock_state(&mut self) {
        if self.lock.as_ref().is_some_and(|l| !*l.borrow()) {
            self.unlocked_once = true;
        }
    }
}

async fn run(cfg: Config, opts: Options) -> Result<ExitCode> {
    let (state_tx, state_rx) = watch::channel(bus::State::default());
    let (req_tx, req_rx) = mpsc::unbounded_channel();
    let (settings_tx, settings_rx) = watch::channel(0u64);
    let details = details::Shared::default();
    let (vehicle, sensors_wanted) = vehicle::Vehicle::new(cfg.vehicle.location);
    let navigation = navigation::Navigation::default();
    let (call_tx, call) = watch::channel(None);
    let bus_conn = match bus::serve(state_rx, req_tx, settings_tx, details.clone(), vehicle.clone(), navigation.clone(), call_tx).await {
        Ok(c) => Some(c),
        Err(e) => {
            log::warn!("session bus not available: {e}");
            None
        }
    };
    let media = bus_conn.clone().map(|c| media::start(c, state_tx.subscribe()));
    let lock = bus::lock_state().await;
    let dnd = dnd::watch(bus_conn.clone()).await;
    {
        let (mut dnd, tx) = (dnd.clone(), state_tx.clone());
        tx.send_modify(|s| s.do_not_disturb = *dnd.borrow());
        tokio::spawn(async move {
            while dnd.changed().await.is_ok() {
                let on = *dnd.borrow_and_update();
                tx.send_modify(|s| s.do_not_disturb = on);
            }
        });
    }
    if lock.is_none() && cfg.policy.require_unlock {
        log::warn!("lock state unknown; connecting without the unlock condition");
    }
    let mut sh = Shared { state_tx, req_rx, bus_conn, media, unlocked_once: lock.is_none(), lock, dnd, park: Parking::default(), car_spoke: false, car_discovered: false, to_cable: false, settings: settings_rx.clone(), over_wifi: false, cable_failed: false, details, drive: details::Drive::default(), vehicle, sensors_wanted, navigation, call, bluetooth: btpower::Power::new(config::state_dir().join("bluetooth-on")) };
    sh.note_lock_state();
    let r = serve(&cfg, &opts, &mut sh, settings_rx).await;
    sh.bluetooth.finish().await;
    r
}

/// Serves cars the configured way until the program is to end.
async fn serve(cfg: &Config, opts: &Options, sh: &mut Shared, settings: watch::Receiver<u64>) -> Result<ExitCode> {
    match &cfg.transport {
        Transport::Tcp { address } => {
            if !sh.gate_open(cfg) {
                log::info!("waiting until the phone is unlocked once");
                sh.lock.as_mut().unwrap().wait_for(|locked| !*locked).await?;
                sh.unlocked_once = true;
            }
            let (rd, wr) = transport::tcp(address).await?;
            session(cfg, opts, sh, rd, wr, None, None, false, format!("transport tcp {address}")).await.map(|_| ExitCode::SUCCESS)
        }
        Transport::TcpListen { address } => listen_service(cfg, opts, sh, *address).await,
        Transport::Usb { socket } => {
            let wireless = Some(wireless::start(cfg.clone(), settings));
            usb_service(cfg, opts, sh, socket, wireless).await
        }
    }
}

/// Serves cars that a relay connects to a loopback address, one after the
/// other. Other addresses are refused: the relay is a program on this
/// device, and the port would accept anybody on the network.
async fn listen_service(cfg: &Config, opts: &Options, sh: &mut Shared, address: std::net::SocketAddr) -> Result<ExitCode> {
    anyhow::ensure!(address.ip().is_loopback(), "tcp-listen: {address} is not a loopback address");
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let listener = tokio::net::TcpListener::bind(address).await.with_context(|| format!("listening on {address}"))?;
    log::info!("waiting for a car on {address}");
    loop {
        let (s, peer) = tokio::select! {
            r = listener.accept() => r?,
            _ = new_version() => return Ok(ExitCode::from(update::RESTART)),
            _ = sigterm.recv() => return Ok(ExitCode::SUCCESS),
            _ = sigint.recv() => return Ok(ExitCode::SUCCESS),
        };
        sh.note_lock_state();
        if !sh.gate_open(cfg) {
            log::info!("car refused: the phone was not unlocked yet");
            continue;
        }
        s.set_nodelay(true)?;
        log::info!("car connected through {peer}");
        let (rd, wr) = s.into_split();
        if let Err(e) = session(cfg, opts, sh, Box::new(rd), Box::new(wr), None, None, false, format!("transport tcp-listen {address}")).await {
            log::warn!("session ended: {e:#}");
        }
        if opts.duration.is_some() {
            return Ok(ExitCode::SUCCESS);
        }
        log::info!("waiting for a car on {address}");
    }
}

/// Returns when a new version of the program is installed. The service then
/// ends and is started again; only waited for while no car is connected.
async fn new_version() {
    while !update::installed() {
        tokio::time::sleep(update::EVERY).await;
    }
    log::info!("a new version is installed, restarting");
}

/// Next car that is connected over its Wi-Fi; never if that is off.
async fn next_wireless(wireless: &mut Option<wireless::Wireless>) -> wireless::Offer {
    loop {
        match wireless {
            Some(w) => match w.offers.recv().await {
                Some(offer) => return offer,
                None => *wireless = None,
            },
            None => std::future::pending().await,
        }
    }
}

/// One session with a car that is connected over its Wi-Fi. With the
/// gadget service given, a car that asks for the cable ends it if the user
/// wants the cable to take over (`Shared::to_cable`).
async fn wireless_session(cfg: &Config, opts: &Options, sh: &mut Shared, offer: wireless::Offer, usbd: Option<&transport::Usbd>) {
    let wireless::Offer { rd, wr, origin, guard } = offer;
    sh.to_cable = false;
    sh.note_lock_state();
    if !config::Choice::load(cfg).wireless {
        log::info!("car refused: the wireless way is switched off");
        return;
    }
    if !sh.gate_open(cfg) {
        log::info!("car refused: the phone was not unlocked yet");
        return;
    }
    log::info!("car connected over Wi-Fi");
    sh.settings.borrow_and_update();
    sh.over_wifi = true;
    let r = session(cfg, opts, sh, rd, wr, None, usbd, false, origin).await;
    sh.over_wifi = false;
    if let Err(e) = r {
        log::warn!("session ended: {e:#}");
    }
    drop(guard);
}

/// Whether a USB host is on the cable.
fn cable_attached() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/udc") else { return false };
    dir.flatten().any(|e| std::fs::read_to_string(e.path().join("state")).is_ok_and(|s| s.trim() != "not attached"))
}

/// Serves cars that the gadget service hands over or that are connected
/// over their Wi-Fi, one after the other.
async fn usb_service(
    cfg: &Config,
    opts: &Options,
    sh: &mut Shared,
    socket: &std::path::Path,
    mut wireless: Option<wireless::Wireless>,
) -> Result<ExitCode> {
    use linauto_ipc::usbd::{FromUsbd, ToUsbd};
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let mut warned = false;
    // Connections in a row that ended before the car described its
    // services.
    let mut failed = 0u32;
    loop {
        let usbd = match transport::Usbd::connect(socket).await {
            Ok(u) => u,
            Err(e) => {
                if !warned {
                    log::warn!("{e:#}; retrying");
                    warned = true;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {
                        if update::installed() {
                            log::info!("a new version is installed, restarting");
                            return Ok(ExitCode::from(update::RESTART));
                        }
                        continue;
                    }
                    offer = next_wireless(&mut wireless) => {
                        wireless_session(cfg, opts, sh, offer, None).await;
                        if opts.duration.is_some() {
                            return Ok(ExitCode::SUCCESS);
                        }
                        continue;
                    }
                    _ = sigterm.recv() => return Ok(ExitCode::SUCCESS),
                    _ = sigint.recv() => return Ok(ExitCode::SUCCESS),
                }
            }
        };
        warned = false;
        log::info!("connected to the gadget service");
        let mut ready = sh.gate_open(cfg);
        usbd.send(&ToUsbd::Ready(ready))?;
        // A cable was used for the car and is still plugged in: the
        // wireless way stays closed until it is gone, so that the two do
        // not take turns. Counts the looks that found the cable gone.
        let mut cable_hold: Option<u32> = None;
        // Looks in a row that found no cable.
        let mut gone = 0u32;
        // Since when the cable is to take over from Wi-Fi.
        let mut takeover: Option<Instant> = None;
        if !ready {
            log::info!("cars are accepted after the phone was unlocked once");
        }
        loop {
            tokio::select! {
                m = usbd.recv() => match m? {
                    None => {
                        log::warn!("gadget service closed the connection");
                        // Nothing tells about the cable any more.
                        if let Some(w) = &wireless {
                            let _ = w.cable.send(false);
                        }
                        break;
                    }
                    Some((FromUsbd::Attached(car), fds)) => {
                        let mut fds = fds.into_iter();
                        let (Some(ep_in), Some(ep_out)) = (fds.next(), fds.next()) else {
                            log::warn!("accessory handover without endpoints");
                            usbd.send(&ToUsbd::Ended)?;
                            continue;
                        };
                        log::info!("car connected over USB: {} {} {}", car.manufacturer, car.model, car.version);
                        if let Some(w) = &wireless {
                            let _ = w.cable.send(true);
                        }
                        takeover = None;
                        sh.cable_failed = false;
                        match transport::usb(ep_in, ep_out) {
                            Ok((rd, wr)) => {
                                let origin = format!(
                                    "transport usb; accessory strings: manufacturer {:?} model {:?} description {:?} version {:?} uri {:?} serial {:?}",
                                    car.manufacturer, car.model, car.description, car.version, car.uri, car.serial
                                );
                                // A head unit whose Android Auto software
                                // stopped still switches the phone to
                                // accessory mode and opens the interface
                                // after every enumeration, but sends
                                // nothing; one that the phone cannot serve
                                // (protocol version) asks again after every
                                // enumeration. Enumerating it again does
                                // not help; the phone then stays connected
                                // until the car closes the interface
                                // (restart of the head unit, unplugging).
                                let wait = failed >= FAILED_CONNECTIONS;
                                if wait {
                                    log::warn!(
                                        "{failed} connections in a row ended before the car described its services; \
                                         if this one does too, the phone stays connected until the car closes it"
                                    );
                                }
                                let r = session(cfg, opts, sh, rd, wr, Some(&usbd), None, wait, origin).await;
                                if let Err(e) = &r {
                                    log::warn!("session ended: {e:#}");
                                }
                                // Ended by the phone (not by the car closing
                                // the interface): hold the connection.
                                if wait && r.is_err() && !sh.car_discovered && opts.duration.is_none() {
                                    tokio::select! {
                                        _ = wait_detached(&usbd) => {}
                                        _ = sigterm.recv() => return Ok(ExitCode::SUCCESS),
                                        _ = sigint.recv() => return Ok(ExitCode::SUCCESS),
                                    }
                                }
                            }
                            Err(e) => log::warn!("session ended: {e:#}"),
                        }
                        failed = if sh.car_discovered { 0 } else { failed.saturating_add(1) };
                        let _ = usbd.send(&ToUsbd::Ended);
                        cable_hold = Some(0);
                        if opts.duration.is_some() {
                            return Ok(ExitCode::SUCCESS);
                        }
                    }
                    Some((FromUsbd::Detached | FromUsbd::Asked, _)) => {}
                    Some((FromUsbd::Denied(reason), _)) => {
                        log::warn!("gadget service refused the connection: {reason}");
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        break;
                    }
                },
                offer = next_wireless(&mut wireless) => {
                    // While the car is served over its Wi-Fi, accessory
                    // requests are not answered: a phone that answered would
                    // be a second device to the car, which then asks whether
                    // to switch and drops the connection. If the cable is to
                    // take over, the session ends first and the gadget
                    // service makes the car ask again.
                    if ready {
                        usbd.send(&ToUsbd::Ready(false))?;
                    }
                    wireless_session(cfg, opts, sh, offer, Some(&usbd)).await;
                    if opts.duration.is_some() {
                        return Ok(ExitCode::SUCCESS);
                    }
                    if sh.to_cable {
                        if let Some(w) = &wireless {
                            let _ = w.cable.send(true);
                        }
                        cable_hold = Some(0);
                        takeover = Some(Instant::now());
                    }
                    ready = sh.gate_open(cfg);
                    usbd.send(&ToUsbd::Ready(ready))?;
                }
                _ = tokio::time::sleep(Duration::from_secs(2)), if cable_hold.is_some() || sh.cable_failed => {
                    // Twice in a row: the gadget is unbound for a moment
                    // when it changes.
                    gone = if cable_attached() { 0 } else { gone + 1 };
                    if gone >= 2 {
                        gone = 0;
                        takeover = None;
                        sh.cable_failed = false;
                        if cable_hold.take().is_some() {
                            log::info!("cable unplugged");
                            if let Some(w) = &wireless {
                                let _ = w.cable.send(false);
                            }
                        }
                    } else if takeover.is_some_and(|t| t.elapsed() > CABLE_TAKEOVER) {
                        // Without this a car that asks over the cable and
                        // then does not use it would be served over
                        // neither way.
                        log::warn!("the car did not come over the cable within {} s: it is served over Wi-Fi until the cable is unplugged", CABLE_TAKEOVER.as_secs());
                        takeover = None;
                        cable_hold = None;
                        sh.cable_failed = true;
                        if let Some(w) = &wireless {
                            let _ = w.cable.send(false);
                        }
                    }
                }
                // Not while a cable used for the car is still plugged in:
                // what is known about it would be lost.
                _ = new_version(), if cable_hold.is_none() && !sh.cable_failed => return Ok(ExitCode::from(update::RESTART)),
                _ = async { sh.lock.as_mut().unwrap().changed().await }, if sh.lock.is_some() => {
                    sh.note_lock_state();
                    let r = sh.gate_open(cfg);
                    if r != ready {
                        ready = r;
                        usbd.send(&ToUsbd::Ready(r))?;
                    }
                }
                _ = sigterm.recv() => return Ok(ExitCode::SUCCESS),
                _ = sigint.recv() => return Ok(ExitCode::SUCCESS),
            }
        }
    }
}

/// Waits until the car leaves accessory mode or the gadget service goes.
async fn wait_detached(usbd: &transport::Usbd) {
    loop {
        match usbd.recv().await {
            Ok(Some((linauto_ipc::usbd::FromUsbd::Detached, _))) => {
                log::info!("car left accessory mode");
                return;
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return,
        }
    }
}

/// One session with a car over an established byte stream.
async fn session(
    cfg: &Config,
    opts: &Options,
    sh: &mut Shared,
    mut rd: transport::Reader,
    mut wr: transport::Writer,
    usbd: Option<&transport::Usbd>,
    cable_watch: Option<&transport::Usbd>,
    wait_for_car: bool,
    origin: String,
) -> Result<()> {
    let cap = capture::car(&cfg.capture, &origin, cfg);
    sh.car_spoke = false;
    sh.car_discovered = false;
    let _bluetooth = sh.bluetooth.hold();
    let r = session_inner(cfg, opts, sh, &mut rd, &mut wr, usbd, cable_watch, wait_for_car, cap.as_ref()).await;
    if let Some(c) = cap {
        capture::finish(&c, &r);
    }
    sh.vehicle.disconnected();
    sh.navigation.car(None);
    if sh.details.lock().unwrap().take().is_some() {
        sh.drive.ended(Instant::now());
    }
    let dnd = *sh.dnd.borrow();
    sh.state_tx.send_modify(|s| *s = bus::State { do_not_disturb: dnd, ..bus::State::default() });
    r
}

async fn session_inner(
    cfg: &Config,
    opts: &Options,
    sh: &mut Shared,
    rd: &mut transport::Reader,
    wr: &mut transport::Writer,
    usbd: Option<&transport::Usbd>,
    cable_watch: Option<&transport::Usbd>,
    wait_for_car: bool,
    cap: Option<&linauto_capture::CarCapture>,
) -> Result<()> {
    let state_tx = sh.state_tx.clone();
    let bus_conn = sh.bus_conn.clone();
    // A request to end that came while no car was connected is not meant
    // for this connection.
    while sh.req_rx.try_recv().is_ok() {}
    let mut pc = PhoneConfig::new(tls_config(cfg)?);
    pc.device_name = cfg.device_name.clone();
    pc.label = cfg.device_name.clone();
    pc.probe_sensors = cfg.capture.probe_sensors.clone();
    let mut phone = PhoneSession::new(pc)?;
    if let Some(c) = cap {
        phone.set_tap(Box::new(capture::Tap(c.clone())));
    }

    let mut video: Option<VideoState> = None;
    let mut touch_size: Option<(u32, u32)> = None;
    let mut buf = vec![0u8; 256 * 1024];
    let mut last_rx = Instant::now();
    let started = Instant::now();
    let mut closing_since: Option<Instant> = None;
    let mut cable_watch_over = false;
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let watch_lock = !cfg.policy.project_while_locked && sh.lock.is_some();
    let mut locked = sh.lock.as_ref().map(|l| *l.borrow()).unwrap_or(false);
    let (audio_tx, mut audio_rx) = mpsc::unbounded_channel();
    let mut audio: Option<audio::Audio> = None;
    let mut router: Option<router::Router> = None;
    let mut system_channels: Vec<u8> = Vec::new();
    let (bt_tx, mut bt_rx) = mpsc::unbounded_channel();
    let mut bt: Option<bluetooth::Bluetooth> = None;
    // The connection to the car breaks if the phone suspends; taken once
    // the car sends something.
    let mut inhibitor = None;
    let mut pinger: Option<ping::Pinger> = None;
    let mut daylight = daylight::Daylight::new(started);
    let mut cluster: Option<navigation::Cluster> = None;
    let mut call_shown = calls::Shown::default();
    while sh.sensors_wanted.try_recv().is_ok() {}
    let mut sent = 0u64;

    loop {
        if sh.car_spoke && inhibitor.is_none() {
            inhibitor = Some(bus::inhibit_sleep().await);
        }
        let mut events = Vec::new();
        let mut arrival = vehicle::Arrival::now();
        tokio::select! {
            r = rd.read(&mut buf) => {
                arrival = vehicle::Arrival::now();
                let n = r.context("reading from car")?;
                if n == 0 {
                    anyhow::ensure!(closing_since.is_some(), "car closed the connection");
                    log::info!("connection closed");
                    return Ok(());
                }
                last_rx = Instant::now();
                sh.car_spoke = true;
                if let Some(c) = cap {
                    c.raw(linauto_capture::format::DIR_RX, &buf[..n]);
                }
                events = phone.feed(&buf[..n])?;
            }
            m = async { video.as_mut().unwrap().source.as_mut().unwrap().output.recv().await }, if video.as_ref().is_some_and(|v| v.source.is_some()) => {
                let v = video.as_mut().unwrap();
                match m {
                    Some(ToSession::CodecConfig(c)) => v.stream.on_config(&mut phone, c)?,
                    Some(ToSession::Picture { timestamp_us, keyframe, data }) => {
                        let out = v.stream.on_picture(&mut phone, timestamp_us, keyframe, data)?;
                        v.send_all(out);
                    }
                    None => {
                        // The car keeps the session; the compositor is started again.
                        log::warn!("video source ended, starting it again");
                        v.source = None;
                    }
                }
            }
            Some(req) = bt_rx.recv() => {
                match req {
                    bluetooth::Request::Pair { address, method } => phone.bluetooth_pair(&address, method)?,
                    bluetooth::Request::AuthResult { status } => phone.bluetooth_auth_result(status)?,
                    bluetooth::Request::HandsFree(h) => {
                        state_tx.send_if_modified(|st| std::mem::replace(&mut st.hands_free, h) != h);
                    }
                }
            }
            Some(sensor) = sh.sensors_wanted.recv() => {
                if closing_since.is_none() {
                    phone.request_sensor(sensor)?;
                }
            }
            _ = sh.navigation.changed(), if cluster.is_some() => {
                if let Some(c) = cluster.as_mut().filter(|_| closing_since.is_none()) {
                    c.update(&mut phone, sh.navigation.current(), Instant::now())?;
                }
            }
            Ok(()) = sh.call.changed() => {
                if closing_since.is_none() {
                    let call = sh.call.borrow_and_update().clone();
                    call_shown.update(&mut phone, call.as_ref(), *sh.dnd.borrow())?;
                }
            }
            Some(ev) = audio_rx.recv() => {
                if let Some(r) = router.as_mut() {
                    match ev {
                        // No notification sounds in the car while "do not disturb" is on.
                        audio::AudioEvent::Pcm { channel, .. } if *sh.dnd.borrow() && system_channels.contains(&channel) => {}
                        audio::AudioEvent::Pcm { channel, data } => r.on_pcm(&mut phone, channel, data)?,
                        audio::AudioEvent::SinkIdle { channel } => r.on_sink_idle(&mut phone, channel)?,
                        audio::AudioEvent::MicWanted(w) => r.on_mic_wanted(&mut phone, w)?,
                    }
                }
            }
            Ok(()) = sh.settings.changed(), if sh.over_wifi => {
                if closing_since.is_none() && !config::Choice::load(cfg).wireless {
                    log::info!("the wireless way was switched off: ending the session over Wi-Fi");
                    phone.bye_bye(ids::byebye::USER_SELECTION)?;
                    closing_since = Some(Instant::now());
                }
            }
            Some(req) = sh.req_rx.recv() => match req {
                bus::Request::Disconnect => {
                    phone.bye_bye(ids::byebye::USER_SELECTION)?;
                    closing_since.get_or_insert_with(Instant::now);
                }
            },
            m = async { usbd.unwrap().recv().await }, if usbd.is_some() => match m? {
                Some((linauto_ipc::usbd::FromUsbd::Detached, _)) => {
                    log::info!("car left accessory mode");
                    return Ok(());
                }
                Some(_) => {}
                None => anyhow::bail!("gadget service closed the connection"),
            },
            m = async { cable_watch.unwrap().recv().await }, if cable_watch.is_some() && !cable_watch_over => match m {
                Ok(Some((linauto_ipc::usbd::FromUsbd::Asked, _))) => {
                    if closing_since.is_none() && !sh.cable_failed && !config::Choice::load(cfg).prefer_wireless {
                        log::info!("the car asks for the cable: ending the session over Wi-Fi");
                        sh.to_cable = true;
                        phone.bye_bye(ids::byebye::USER_SELECTION)?;
                        closing_since = Some(Instant::now());
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => cable_watch_over = true,
            },
            _ = async { sh.lock.as_mut().unwrap().changed().await }, if watch_lock => {
                locked = *sh.lock.as_mut().unwrap().borrow_and_update();
                if let Some(v) = video.as_mut() {
                    if let Some(m) = v.stream.set_blocked(locked) {
                        v.send(m);
                    }
                }
            }
            _ = sigterm.recv() => { phone.bye_bye(ids::byebye::USER_SELECTION)?; closing_since.get_or_insert_with(Instant::now); }
            _ = sigint.recv() => { phone.bye_bye(ids::byebye::USER_SELECTION)?; closing_since.get_or_insert_with(Instant::now); }
            _ = tick.tick() => {
                if let Some(c) = cap {
                    c.tick();
                }
                // The car pings every second. A silent car went away without
                // a USB reset (head unit asleep or its software ended); a car
                // that wakes up enumerates and connects again.
                if last_rx.elapsed() > CAR_SILENCE && (sh.car_spoke || !wait_for_car) {
                    anyhow::bail!("no data from the car for {} s", CAR_SILENCE.as_secs());
                }
                if let Some(d) = opts.duration {
                    if closing_since.is_none() && started.elapsed().as_secs_f64() > d {
                        log::info!("duration reached, ending session");
                        phone.bye_bye(ids::byebye::USER_SELECTION)?;
                        closing_since = Some(Instant::now());
                    }
                }
                if closing_since.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
                    anyhow::bail!("car did not confirm the end of the session");
                }
                if let Some(r) = router.as_mut() {
                    r.tick(&mut phone)?;
                }
                if let Some(p) = pinger.as_mut().filter(|_| closing_since.is_none()) {
                    p.tick(&mut phone)?;
                }
                sh.vehicle.tick();
                if closing_since.is_none() {
                    call_shown.update(&mut phone, sh.call.borrow().as_ref(), *sh.dnd.borrow())?;
                }
                if let Some(c) = cluster.as_mut().filter(|_| closing_since.is_none()) {
                    c.update(&mut phone, sh.navigation.current(), Instant::now())?;
                }
                if let Some(d) = sh.details.lock().unwrap().as_mut() {
                    d.sent = sent;
                    d.microphone_open = router.as_ref().is_some_and(|r| r.mic_open());
                    d.night_source = daylight.source();
                    if let Some(v) = video.as_ref() {
                        d.pictures = v.stream.pictures;
                        d.dropped = v.stream.dropped;
                        d.in_flight = phone.media_unacked(v.stream.channel);
                        d.picture = (v.mode.width, v.mode.height);
                        d.visible = (v.mode.width - v.mode.width_margin, v.mode.height - v.mode.height_margin);
                        d.fps = v.mode.fps.min(cfg.video.max_fps);
                    }
                }
                if let Some(v) = video.as_mut() {
                    if v.source.is_none() && v.source_since.elapsed() >= SOURCE_RESTART {
                        v.source_since = Instant::now();
                        match start_source(cfg, &v.mode, None) {
                            Ok(s) => {
                                v.source = Some(s);
                                let out = v.stream.on_source_restarted(&phone);
                                v.send_all(out);
                            }
                            Err(e) => log::warn!("starting the video source: {e:#}"),
                        }
                    }
                    if v.stream.start_wanted(Instant::now()) {
                        log::warn!("video: no projected focus {} ms after the setup, starting the stream anyway", stream::FOCUS_WAIT.as_millis());
                        start_video(&mut phone, v)?;
                    }
                    if v.source.is_some() && v.stream.source_silent(&phone, Instant::now()) {
                        // Ends the compositor; its clients reconnect or are
                        // started again, a new one follows after the pause.
                        log::warn!(
                            "video: no picture from the compositor for {} s although the car has room, starting a new one",
                            stream::SOURCE_SILENCE.as_secs()
                        );
                        v.source = None;
                        v.source_since = Instant::now();
                    }
                    let el = v.last_report.elapsed();
                    if el >= Duration::from_secs(5) {
                        let n = v.stream.pictures - v.reported;
                        log::info!("video: {} pictures sent, {:.1}/s, {} dropped", v.stream.pictures, n as f64 / el.as_secs_f64(), v.stream.dropped);
                        v.reported = v.stream.pictures;
                        v.last_report = Instant::now();
                    }
                }
            }
        }

        for ev in events {
            match ev {
                Event::Secure(info) => {
                    log::info!(
                        "TLS {} {}; car certificate {} ({})",
                        info.version,
                        info.cipher,
                        info.peer_subject.as_deref().unwrap_or("none"),
                        info.peer_fingerprint.as_deref().map(tls::fingerprint_hex).unwrap_or_default()
                    );
                    if let Some(c) = cap.filter(|_| !info.peer_chain_pem.is_empty()) {
                        c.save("car-chain.pem", &info.peer_chain_pem);
                    }
                }
                Event::Discovered { car, services, ping } => {
                    sh.car_discovered = true;
                    if let Some((interval, timeout)) = ping {
                        pinger = Some(ping::Pinger::new(interval, timeout));
                    }
                    log::info!("car: {} {} ({} {} {})", car.make, car.model, car.unit_make, car.unit_model, car.unit_version);
                    if let Some(v) = &services.video {
                        for m in &v.modes {
                            log::info!("  video channel {}: mode {} {}x{}@{} margins {}x{} dpi {} codec {}", v.channel, m.index, m.width, m.height, m.fps, m.width_margin, m.height_margin, m.density, m.codec);
                        }
                    }
                    for a in &services.audio {
                        log::info!("  audio channel {}: stream {} {} Hz {} bit {} ch", a.channel, a.stream, a.format.rate, a.format.bits, a.format.channels);
                    }
                    if let Some(m) = &services.microphone {
                        log::info!("  microphone channel {}: {} Hz {} ch", m.channel, m.format.rate, m.format.channels);
                    }
                    if let Some(i) = &services.input {
                        log::info!("  input channel {}: touch screen {:?}, {} keys", i.channel, i.touchscreen, i.keycodes.len());
                    }
                    if let Some(s) = &services.sensors {
                        log::info!("  sensor channel {}: {:?}", s.channel, s.types);
                    }
                    for (c, n) in &services.other {
                        log::info!("  channel {c}: {n} (not used)");
                    }
                    let name = if car.make.is_empty() { car.unit_make.clone() } else { format!("{} {}", car.make, car.model) };
                    let keys = bus::car_keys(&car.vehicle_id, &[&car.make, &car.model, &car.year, &car.unit_make, &car.unit_model]);
                    state_tx.send_modify(|s| {
                        s.connected = true;
                        s.car_name = name.trim().to_string();
                        s.car_keys = keys;
                    });
                    let transport = match (&cfg.transport, usbd.is_some(), sh.over_wifi) {
                        (_, true, _) => "usb",
                        (_, _, true) => "wifi",
                        _ => "tcp",
                    };
                    let reconnects = sh.drive.connected(Instant::now());
                    *sh.details.lock().unwrap() = Some(details::Details::new(transport, reconnects, &services));

                    if let (Some(vs), Some(c)) = (&services.video, cap) {
                        if cfg.capture.video_seconds > 0 {
                            c.set_video_channel(vs.channel);
                        }
                    }
                    if let Some(vs) = &services.video {
                        let display = services.input.as_ref().and_then(|i| i.touchscreen);
                        let mode = choose_mode(&vs.modes, &cfg.video, display, hardware_limit(&cfg.video)).context("no usable video mode")?;
                        log::info!(
                            "using video mode {}x{}@{} (visible {}x{})",
                            mode.width,
                            mode.height,
                            mode.fps.min(cfg.video.max_fps),
                            mode.width - mode.width_margin,
                            mode.height - mode.height_margin
                        );
                        state_tx.send_modify(|s| s.density = mode.density);
                        let park = cfg.video.resident.then(|| sh.park.clone());
                        let source = match start_source(cfg, &mode, park.as_ref()) {
                            Ok(s) => Some(s),
                            Err(e) => {
                                log::warn!("starting the video source: {e:#}");
                                None
                            }
                        };
                        touch_size = Some(touch_area(cfg.input.touch_area, display, &mode));
                        log::info!("touches of the car: within {:?} (announced {display:?})", touch_size.unwrap_or_default());
                        phone.open_channel(vs.channel)?;
                        let mut stream = stream::VideoStream::new(vs.channel);
                        stream.set_blocked(locked && !cfg.policy.project_while_locked);
                        video = Some(VideoState { mode, source, park, stream, source_since: Instant::now(), last_report: Instant::now(), reported: 0 });
                    }
                    if let Some(i) = &services.input {
                        phone.open_channel(i.channel)?;
                    }
                    if let Some(s) = &services.sensors {
                        phone.open_channel(s.channel)?;
                    }
                    sh.vehicle.connected(services.sensors.clone());
                    if let Some(n) = services.navigation.as_ref().filter(|_| cfg.navigation.enabled) {
                        log::info!("  navigation channel {}: cluster type {}, a message every {} ms", n.channel, n.cluster_type, n.min_interval_ms);
                        phone.open_channel(n.channel)?;
                        cluster = Some(navigation::Cluster::new(cfg.navigation.messages, n.min_interval_ms));
                    }
                    sh.navigation.car(Some(cluster.is_some()));
                    if let Some(channel) = services.phone_status.filter(|_| cfg.calls.enabled) {
                        log::info!("  phone status channel {channel}");
                        phone.open_channel(channel)?;
                    }
                    if let Some(b) = services.bluetooth.as_ref().filter(|b| cfg.bluetooth.enabled && !b.address.is_empty()) {
                        phone.open_channel(b.channel)?;
                    }
                    system_channels = services.audio.iter().filter(|a| a.stream == ids::audio_stream::SYSTEM).map(|a| a.channel).collect();
                    if cfg.audio.enabled {
                        let r = router::Router::new(&services, bus_conn.clone(), cfg.audio.pause_players, cfg.audio.microphone);
                        let sinks: Vec<audio::SinkSpec> = services
                            .audio
                            .iter()
                            .map(|a| audio::SinkSpec { channel: a.channel, stream: a.stream, format: a.format })
                            .collect();
                        let mic = r.mic_channel().and(services.microphone.as_ref().map(|m| m.format));
                        let default_state = cfg.audio.default_output.then(|| config::state_dir().join("default-output"));
                        match audio::Audio::start(sinks, mic, audio_tx.clone(), default_state) {
                            Ok(a) => {
                                for a in &services.audio {
                                    phone.open_channel(a.channel)?;
                                }
                                if let Some(m) = r.mic_channel() {
                                    phone.open_channel(m)?;
                                }
                                audio = Some(a);
                                router = Some(r);
                            }
                            Err(e) => log::warn!("audio not available: {e:#}"),
                        }
                    }
                }
                Event::ChannelOpened { channel, status } => {
                    log::debug!("channel {channel} opened, status {status}");
                    if let Some(b) = phone.services().bluetooth.as_ref().filter(|b| b.channel == channel && status == 0 && cfg.bluetooth.enabled) {
                        // Over the cable the car has no other way to the phone
                        // for calls: Bluetooth is switched on if the user
                        // allows it.
                        let power = (usbd.is_some() && config::Choice::load(cfg).bluetooth_on).then(|| sh.bluetooth.clone());
                        bt = Some(bluetooth::Bluetooth::start(b.address.clone(), b.pairing_methods.clone(), cfg.bluetooth.pairing, power, bt_tx.clone()));
                    }
                    if let Some(r) = router.as_mut().filter(|r| r.mic_channel() == Some(channel) && status == 0) {
                        r.on_mic_channel_open(&mut phone)?;
                    }
                }
                Event::MediaReady { channel, max_unacked, .. } => {
                    if let Some(r) = router.as_mut().filter(|r| r.is_audio(channel)) {
                        r.on_ready(channel);
                    }
                    if let Some(v) = video.as_mut().filter(|v| v.stream.channel == channel) {
                        if v.stream.on_ready(&mut phone, Instant::now())? {
                            start_video(&mut phone, v)?;
                        } else {
                            log::info!("video: setup accepted (max {max_unacked} unacknowledged), waiting for projected focus");
                        }
                    }
                }
                Event::MediaAcked { channel } => {
                    if let Some(r) = router.as_mut().filter(|r| r.is_audio(channel)) {
                        r.pump(&mut phone)?;
                    }
                    if let Some(v) = video.as_mut().filter(|v| v.stream.channel == channel) {
                        let out = v.stream.on_ack(&mut phone)?;
                        v.send_all(out);
                    }
                }
                Event::VideoFocus { mode, unsolicited, .. } => {
                    log::info!("video focus {mode} (unsolicited {unsolicited})");
                    if let Some(v) = video.as_mut() {
                        let native = mode == video_focus::NATIVE || mode == video_focus::NATIVE_TRANSIENT;
                        let out = v.stream.on_focus(&mut phone, native)?;
                        v.send_all(out);
                        if mode == video_focus::NATIVE && v.stream.started() {
                            // As Android phones: the media session ends with
                            // the projection, a new one starts on the return.
                            phone.media_stop(v.stream.channel)?;
                            let out = v.stream.on_stopped();
                            v.send_all(out);
                            log::info!("video stream stopped for the car's own screen");
                        } else if v.stream.start_wanted(Instant::now()) {
                            start_video(&mut phone, v)?;
                        }
                    }
                }
                Event::KeysBound { status } => log::info!("key binding status {status}"),
                Event::Input(InputEvent::Key { code, down: true, .. }) if media_action(code).is_some() => {
                    if let (Some(m), Some(action)) = (&sh.media, media_action(code)) {
                        let _ = m.send(media::Command::Key(action));
                    }
                }
                Event::Input(InputEvent::Key { code, down: false, .. }) if media_action(code).is_some() => {}
                Event::Input(i) => {
                    if let (InputEvent::Key { code: code @ (keycode::TEL | keycode::MEDIA | keycode::NAVIGATION), down: true, .. }, Some(v)) = (&i, video.as_mut()) {
                        if v.stream.on_page_key(&mut phone)? {
                            log::info!("key {code} on the car's own screen, asking for the display");
                        }
                    }
                    if let Some(src) = video.as_ref().and_then(|v| v.source.as_ref()) {
                        forward_input(i, touch_size, src);
                    }
                }
                Event::SensorAnswered { sensor_type, status } => sh.vehicle.answered(sensor_type, status),
                Event::SensorFailed { sensor_type, error } => sh.vehicle.failed(sensor_type, error),
                Event::NavigationWanted(wanted) => {
                    log::info!("navigation messages wanted by the car: {wanted}");
                    if let Some(c) = cluster.as_mut() {
                        c.wanted(wanted);
                        c.update(&mut phone, sh.navigation.current(), Instant::now())?;
                    }
                }
                Event::CallKey(action) => {
                    let key = call_shown.key(action);
                    log::info!("key {action} of the car for a call, passed on: {}", key.is_some());
                    if let (Some(code), Some(src)) = (key, video.as_ref().and_then(|v| v.source.as_ref())) {
                        src.send(ToCompositor::Key { code, down: true });
                        src.send(ToCompositor::Key { code, down: false });
                    }
                }
                Event::Sensor(s) => {
                    sh.vehicle.sample(&s, arrival);
                    match s {
                        SensorEvent::NightMode(n) => {
                            // Cars may repeat their sensors many times a second.
                            let first = daylight.report();
                            state_tx.send_if_modified(|st| {
                                let new = st.night_mode != n;
                                if new || first {
                                    log::info!("night mode {n}");
                                }
                                st.night_mode = n;
                                new
                            });
                        }
                        SensorEvent::DrivingStatus(d) => {
                            state_tx.send_if_modified(|st| {
                                let new = st.driving_status != d;
                                if new {
                                    log::info!("driving status {d}");
                                    st.driving_status = d;
                                }
                                new
                            });
                        }
                        SensorEvent::Location { latitude_e7, longitude_e7, .. } => {
                            if let Some(n) = daylight.position(latitude_e7, longitude_e7, Instant::now(), std::time::SystemTime::now()) {
                                state_tx.send_if_modified(|st| {
                                    let new = st.night_mode != n;
                                    if new {
                                        log::info!("night mode {n} (by the sun: the car has not reported it)");
                                        st.night_mode = n;
                                    }
                                    new
                                });
                            }
                        }
                        SensorEvent::Fuel { level, range, .. } => {
                            // Each value counts until the car sends another one.
                            let level = level.filter(|l| (0..=100).contains(l));
                            let range = range.filter(|r| *r >= 0);
                            state_tx.send_if_modified(|st| {
                                let new = (level.or(st.charge), range.or(st.range));
                                let changed = new != (st.charge, st.range);
                                if st.charge.is_none() && st.range.is_none() && changed {
                                    log::info!("the car reports its charge or fuel: {level:?} percent, range {range:?} km");
                                }
                                (st.charge, st.range) = new;
                                changed
                            });
                        }
                        _ => {}
                    }
                }
                Event::PingAnswered { timestamp } => {
                    if let Some(p) = pinger.as_mut() {
                        p.answered(timestamp);
                    }
                }
                Event::AudioFocus { state, unsolicited } => {
                    log::info!("audio focus {state} (unsolicited {unsolicited})");
                    state_tx.send_modify(|st| st.audio_focus = state);
                    if let Some(r) = router.as_mut() {
                        r.on_focus(&mut phone, state, unsolicited)?;
                    }
                }
                Event::NavFocus(f) => {
                    log::info!("navigation focus {f}");
                    if cluster.as_mut().is_some_and(|c| c.on_focus(f)) {
                        sh.navigation.stop("car");
                    }
                }
                Event::MicResponse { status } => log::info!("microphone response {status}"),
                Event::MicData { data, .. } => {
                    if let Some(a) = audio.as_ref() {
                        a.mic_data(data);
                    }
                }
                Event::BluetoothPairing { status, already_paired } => {
                    if let Some(b) = &bt {
                        b.on_pairing_response(status, already_paired);
                    }
                }
                Event::BluetoothAuthData(data) => {
                    if let Some(b) = &bt {
                        b.on_auth_data(data);
                    }
                }
                Event::CarClosed { reason } => {
                    log::info!("car ended the session (reason {reason})");
                    flush(&mut phone, wr, cap).await?;
                    return Ok(());
                }
                Event::Closed => {
                    log::info!("session closed");
                    return Ok(());
                }
            }
        }
        sent += flush(&mut phone, wr, cap).await?;
    }
}

fn media_action(code: u32) -> Option<media::Action> {
    Some(match code {
        keycode::MEDIA_PLAY_PAUSE => media::Action::PlayPause,
        keycode::MEDIA_PLAY => media::Action::Play,
        keycode::MEDIA_PAUSE | keycode::MEDIA_STOP => media::Action::Pause,
        keycode::MEDIA_NEXT => media::Action::Next,
        keycode::MEDIA_PREVIOUS => media::Action::Previous,
        _ => return None,
    })
}

async fn flush(phone: &mut PhoneSession, wr: &mut transport::Writer, cap: Option<&linauto_capture::CarCapture>) -> Result<u64> {
    let out = phone.take_output();
    if !out.is_empty() {
        if let Some(c) = cap {
            c.raw(linauto_capture::format::DIR_TX, &out);
        }
        wr.write_all(&out).await.context("writing to car")?;
        wr.flush().await?;
    }
    Ok(out.len() as u64)
}

fn forward_input(ev: InputEvent, touch: Option<(u32, u32)>, src: &video::VideoSource) {
    match ev {
        InputEvent::Touch { action, index, pointers } => {
            let Some((tw, th)) = touch.filter(|t| t.0 > 0 && t.1 > 0) else { return };
            let norm = |p: &linauto_protocol::phone::Pointer| (p.x as f32 / tw as f32, p.y as f32 / th as f32);
            match action {
                touch_action::DOWN | touch_action::POINTER_DOWN | touch_action::UP | touch_action::POINTER_UP => {
                    let Some(p) = pointers.get(index as usize).or(pointers.first()) else { return };
                    let (x, y) = norm(p);
                    let a = if action == touch_action::DOWN || action == touch_action::POINTER_DOWN { TouchAction::Down } else { TouchAction::Up };
                    src.send(ToCompositor::Touch { action: a, id: p.id, x, y });
                }
                touch_action::MOVED => {
                    for p in &pointers {
                        let (x, y) = norm(p);
                        src.send(ToCompositor::Touch { action: TouchAction::Motion, id: p.id, x, y });
                    }
                }
                _ => src.send(ToCompositor::Touch { action: TouchAction::Cancel, id: 0, x: 0.0, y: 0.0 }),
            }
        }
        InputEvent::Key { code, down, .. } => {
            log::debug!("key {code} down {down}");
            src.send(ToCompositor::Key { code, down });
        }
        InputEvent::Relative { code, delta } => {
            if code == keycode::ROTARY_CONTROLLER {
                src.send(ToCompositor::Relative { code, delta });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_identity_requires_a_complete_pair() {
        let dir = std::env::temp_dir().join(format!("linauto-id-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let fallback = config::Identity { cert: "local.crt".into(), key: "local.key".into() };
        let selected = || {
            let id = fallback.for_connection(&config::Identity::in_dir(&dir));
            (id.cert, id.key)
        };
        let local = (fallback.cert.clone(), fallback.key.clone());
        let cert = dir.join("phone.crt");
        let key = dir.join("phone.key");
        assert_eq!(selected(), local);
        std::fs::write(&cert, b"cert").unwrap();
        assert_eq!(selected(), local);
        std::fs::write(&key, b"key").unwrap();
        assert_eq!(selected(), (cert.clone(), key.clone()));
        std::fs::remove_file(cert).unwrap();
        assert_eq!(selected(), local);
        std::fs::remove_file(key).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(selected(), local);
    }

    fn mode(index: u32, width: u32, height: u32, height_margin: u32) -> VideoModeInfo {
        VideoModeInfo { index, width, height, fps: 60, width_margin: 0, height_margin, density: 160, codec: ids::codec::VIDEO_H264_BP }
    }

    #[test]
    fn local_identity_survives_system_changes_and_restarts() {
        let dir = std::env::temp_dir().join(format!("linauto-reuse-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let cfg = Config { identity: config::Identity::in_dir(&dir.join("user")), ..Config::default() };
        let system = config::Identity::in_dir(&dir);
        let selected = || {
            let id = cfg.identity.for_connection(&system);
            (std::fs::read(id.cert).unwrap(), std::fs::read(id.key).unwrap())
        };
        ensure_identity(&cfg).unwrap();
        let original = selected();
        for version in [1u8, 1, 2] {
            std::fs::write(&system.cert, [version]).unwrap();
            std::fs::write(&system.key, [version]).unwrap();
            ensure_identity(&cfg).unwrap();
            assert_eq!(selected(), (vec![version], vec![version]));
        }
        std::fs::remove_file(&system.key).unwrap();
        std::fs::remove_file(&system.cert).unwrap();
        ensure_identity(&cfg).unwrap();
        assert!(selected() == original);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mode_fits_the_display() {
        let offer = [mode(0, 1920, 1080, 360), mode(1, 1280, 720, 240), mode(2, 800, 480, 0)];
        let cfg = config::Video::default();
        assert_eq!(choose_mode(&offer, &cfg, Some((1920, 720)), None).unwrap().index, 0);
        assert_eq!(choose_mode(&offer, &cfg, Some((800, 480)), None).unwrap().index, 2);
        assert_eq!(choose_mode(&offer, &cfg, Some((1280, 480)), None).unwrap().index, 1);
        assert_eq!(choose_mode(&offer, &cfg, None, None).unwrap().index, 0);
        let small = config::Video { max_width: 1280, max_height: 720, ..config::Video::default() };
        assert_eq!(choose_mode(&offer, &small, Some((1920, 720)), None).unwrap().index, 1);
        // An encoder up to 1280x720 keeps the phone off the software encoder.
        assert_eq!(choose_mode(&offer, &cfg, Some((1920, 720)), Some((1280, 720))).unwrap().index, 1);
        assert_eq!(choose_mode(&offer, &cfg, Some((1920, 720)), Some((1920, 1088))).unwrap().index, 0);
        assert_eq!(choose_mode(&offer, &cfg, Some((1920, 720)), Some((320, 240))).unwrap().index, 0);
    }

    #[test]
    fn touch_range() {
        use config::TouchArea::*;
        // Display announced: positions on the display.
        assert_eq!(touch_area(Auto, Some((1920, 720)), &mode(0, 1920, 1080, 360)), (1920, 720));
        assert_eq!(touch_area(Auto, Some((1024, 600)), &mode(0, 800, 480, 0)), (1024, 600));
        // Whole picture announced: positions within the visible part.
        let padded = VideoModeInfo { width_margin: 256, ..mode(0, 1280, 720, 168) };
        assert_eq!(touch_area(Auto, Some((1280, 720)), &padded), (1024, 552));
        assert_eq!(touch_area(Announced, Some((1280, 720)), &padded), (1280, 720));
        assert_eq!(touch_area(Visible, Some((1920, 720)), &padded), (1024, 552));
        assert_eq!(touch_area(Auto, None, &padded), (1024, 552));
        assert_eq!(touch_area(Auto, Some((0, 0)), &mode(0, 800, 480, 0)), (800, 480));
    }
}
