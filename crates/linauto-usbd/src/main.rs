//! linauto-usbd: USB side of the car connection.
//!
//! In the normal gadget of the system (USB network, serial console) a
//! FunctionFS function without endpoints receives the vendor requests of a
//! car asking for accessory mode. On the start request the service unbinds
//! the normal gadget and binds the accessory gadget (18d1:2d00, one vendor
//! interface with two bulk endpoints). When the car has opened that
//! interface, the endpoint files go to the session of the user over a Unix
//! socket. When the car leaves or the session ends, the normal gadget
//! returns.

mod aoa;
mod config;
mod ffs;
mod gadget;

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_ipc::update;
use linauto_ipc::usbd::{self as proto, CarStrings, FromUsbd, ToUsbd};

use config::{Config, Mode};
use gadget::{ACCESSORY_FUNCTION, Gadget, PROBE_FUNCTION};

enum Event {
    /// The car asked for accessory mode.
    Start(CarStrings),
    /// An accessory request was refused (no ready session).
    Refused,
    AccessoryEnabled,
    AccessoryDisabled,
    NewClient(OwnedFd, u32),
    Client(u64, ToUsbd),
    ClientGone(u64),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Normal,
    Accessory { attached: bool, deadline: Option<Instant> },
}

struct Client {
    id: u64,
    fd: Arc<OwnedFd>,
    /// Accessory interfaces handed to this session and the ends it
    /// reported. The session ends each handover once and in order; an end
    /// that arrives after a newer handover belongs to an older one.
    handed: u64,
    ended: u64,
}

/// Pipe whose read end becomes readable on `stop()`.
struct StopPipe {
    r: OwnedFd,
    w: OwnedFd,
}

impl StopPipe {
    fn new() -> Result<Self> {
        let mut p = [0; 2];
        if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(unsafe { StopPipe { r: OwnedFd::from_raw_fd(p[0]), w: OwnedFd::from_raw_fd(p[1]) } })
    }

    fn stop(&self) {
        unsafe { libc::write(self.w.as_raw_fd(), [1u8].as_ptr() as *const _, 1) };
    }
}

fn parse_args() -> Result<(Option<PathBuf>, bool)> {
    let mut config = None;
    let mut cleanup = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-c" | "--config" => config = Some(args.next().context("--config needs a path")?.into()),
            "--cleanup" => cleanup = true,
            "-h" | "--help" => {
                println!("usage: linauto-usbd [--config FILE] [--cleanup]");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    Ok((config, cleanup))
}

fn main() -> ExitCode {
    linauto_capture::logtee::init("info");
    let r = parse_args().and_then(|(path, cleanup)| {
        let cfg = Config::load(path.as_deref())?;
        if cleanup {
            cleanup_all(&cfg).map(|_| ExitCode::SUCCESS)
        } else {
            start_capture(&cfg);
            return run(cfg);
        }
    });
    match r {
        Ok(code) => code,
        Err(e) => {
            log::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Records every log line down to debug level, including each control
/// request of the car, in a text log below `capture.dir`.
fn start_capture(cfg: &Config) {
    use linauto_capture::store;
    let c = &cfg.capture;
    if !c.enabled {
        return;
    }
    if let Err(e) = store::ensure_root(&c.dir) {
        log::warn!("recording directory {}: {e}", c.dir.display());
        return;
    }
    store::prune(&c.dir, c.max_total_mb << 20, &[]);
    let p = store::new_path(&c.dir, "usbd", ".log");
    match store::create_new(&p, 0o600) {
        Ok(f) => {
            linauto_capture::logtee::record_to(f);
            log::info!("recording in {}", p.display());
        }
        Err(e) => log::warn!("recording not possible: {}: {e}", p.display()),
    }
}

fn state_file(cfg: &Config) -> PathBuf {
    cfg.run_dir.join("usbd.state")
}

fn probe_mount(cfg: &Config) -> PathBuf {
    cfg.run_dir.join("ffs/probe")
}

fn accessory_mount(cfg: &Config) -> PathBuf {
    cfg.run_dir.join("ffs/accessory")
}

/// Removes everything this service added and binds the normal gadget
/// again. Also runs after an unclean exit (the state file names the gadget).
fn cleanup_all(cfg: &Config) -> Result<()> {
    let acc = Gadget::new(&cfg.accessory_gadget);
    let state = gadget::State::load(&state_file(cfg));
    let freed = acc.udc();
    let _ = acc.unbind();
    if let Some(st) = &state {
        let g = Gadget::new(&st.gadget);
        if g.exists() {
            if g.is_linked(PROBE_FUNCTION) {
                g.unbind()?;
                g.unlink(PROBE_FUNCTION)?;
            }
            gadget::unmount(&probe_mount(cfg));
            gadget::remove_function(&g, PROBE_FUNCTION);
        }
    }
    gadget::unmount(&accessory_mount(cfg));
    gadget::remove_accessory(&acc);
    let _ = std::fs::remove_dir(cfg.run_dir.join("ffs"));
    if let Some(st) = state {
        let g = Gadget::new(&st.gadget);
        let udc = freed.unwrap_or(st.udc);
        if g.exists() && g.udc().is_none() && !udc.is_empty() {
            if let Err(e) = g.bind(&udc) {
                log::warn!("{e:#}");
            }
        }
        let _ = std::fs::remove_file(state_file(cfg));
    }
    Ok(())
}

/// User of the active session on seat0, from the data logind publishes for
/// sd-login (`/run/systemd/seats/seat0`).
fn active_seat_user() -> Option<u32> {
    let s = std::fs::read_to_string("/run/systemd/seats/seat0").ok()?;
    s.lines().find_map(|l| l.strip_prefix("ACTIVE_UID=")).and_then(|v| v.trim().parse().ok())
}

fn allowed(cfg: &Config, uid: u32) -> bool {
    if cfg.allowed_uids.is_empty() { active_seat_user() == Some(uid) } else { cfg.allowed_uids.contains(&uid) }
}

fn listen(path: &Path) -> Result<OwnedFd> {
    let _ = std::fs::remove_file(path);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as _;
    let b = path.as_os_str().as_encoded_bytes();
    anyhow::ensure!(b.len() < addr.sun_path.len(), "socket path too long");
    for (d, s) in addr.sun_path.iter_mut().zip(b) {
        *d = *s as _;
    }
    let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    if unsafe { libc::bind(fd.as_raw_fd(), &addr as *const _ as *const _, len) } != 0
        || unsafe { libc::listen(fd.as_raw_fd(), 4) } != 0
    {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("listening on {}", path.display()));
    }
    // Access is checked per connection (peer credentials).
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o666))?;
    Ok(fd)
}

fn accept_loop(listener: OwnedFd, tx: Sender<Event>) {
    loop {
        let c = unsafe { libc::accept4(listener.as_raw_fd(), std::ptr::null_mut(), std::ptr::null_mut(), libc::SOCK_CLOEXEC) };
        if c < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            log::error!("accept: {e}");
            return;
        }
        let c = unsafe { OwnedFd::from_raw_fd(c) };
        match proto::peer_credentials(&c) {
            Ok((uid, _)) => {
                if tx.send(Event::NewClient(c, uid)).is_err() {
                    return;
                }
            }
            Err(e) => log::warn!("peer credentials: {e}"),
        }
    }
}

fn client_reader(id: u64, fd: Arc<OwnedFd>, tx: Sender<Event>) {
    loop {
        match proto::recv(fd.as_raw_fd(), false) {
            Ok(Some((d, _))) => match ToUsbd::decode(&d) {
                Some(m) => {
                    if tx.send(Event::Client(id, m)).is_err() {
                        return;
                    }
                }
                None => log::warn!("client {id}: invalid message"),
            },
            Ok(None) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                log::warn!("client {id}: {e}");
                break;
            }
        }
    }
    let _ = tx.send(Event::ClientGone(id));
}

/// ep0 of the probe function: answers accessory requests.
fn probe_loop(ep0: ffs::Ep0, stop: RawFd, ready: Arc<AtomicBool>, tx: Sender<Event>) {
    let mut strings = CarStrings::default();
    loop {
        match ep0.wait(stop) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                log::error!("probe ep0: {e}");
                return;
            }
        }
        let ev = match ep0.event() {
            Ok(ev) => ev,
            Err(e) => {
                log::warn!("probe ep0: {e}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let ffs::Event::Setup(s) = ev else {
            log::debug!("probe: {ev:?}");
            continue;
        };
        let action = aoa::classify(&s, ready.load(Ordering::SeqCst));
        log::debug!("probe: {s} -> {action:?}");
        let r = match action {
            aoa::Action::Reply(d) => {
                log::info!("car asks for the accessory protocol");
                strings = CarStrings::default();
                ep0.reply(&s, &d)
            }
            aoa::Action::ReceiveString(i) => ep0.receive(&s).map(|d| {
                log::debug!("probe: string {i}: {:?} ({} bytes)", String::from_utf8_lossy(&d), d.len());
                aoa::store_string(&mut strings, i, &d)
            }),
            aoa::Action::Start => ep0.ack().map(|_| {
                log::info!("car requests accessory mode ({} {})", strings.manufacturer, strings.model);
                log::debug!("probe: accessory strings {strings:?}");
                let _ = tx.send(Event::Start(std::mem::take(&mut strings)));
            }),
            aoa::Action::Stall { refused } => {
                if refused {
                    log::info!("accessory request refused: no session ready");
                    let _ = tx.send(Event::Refused);
                } else {
                    log::debug!("unsupported request {s:?}");
                }
                ep0.stall(&s);
                Ok(())
            }
        };
        if let Err(e) = r {
            log::warn!("control transfer {s:?}: {e}");
        }
    }
}

/// ep0 of the accessory function: reports when the car opens and closes it.
fn accessory_loop(ep0: ffs::Ep0, stop: RawFd, tx: Sender<Event>) {
    loop {
        match ep0.wait(stop) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                log::error!("accessory ep0: {e}");
                return;
            }
        }
        let ev = ep0.event();
        if let Ok(e) = &ev {
            if !matches!(e, ffs::Event::Setup(_)) {
                log::debug!("accessory: {e:?}");
            }
        }
        match ev {
            Ok(ffs::Event::Enable) => {
                let _ = tx.send(Event::AccessoryEnabled);
            }
            Ok(ffs::Event::Disable) | Ok(ffs::Event::Unbind) => {
                let _ = tx.send(Event::AccessoryDisabled);
            }
            Ok(ffs::Event::Setup(s)) => {
                log::debug!("accessory: {s} refused");
                ep0.stall(&s);
            }
            Ok(ev) => log::debug!("accessory: {ev:?}"),
            Err(e) => {
                log::warn!("accessory ep0: {e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn signal_thread(tx: Sender<Event>) {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        let mut sig = 0;
        libc::sigwait(&set, &mut sig);
    }
    let _ = tx.send(Event::Shutdown);
}

fn block_signals() {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

struct Service {
    cfg: Config,
    system: Gadget,
    udc: String,
    accessory: Gadget,
    ready: Arc<AtomicBool>,
    phase: Phase,
    /// An accessory request was refused since the normal gadget was bound.
    refused: bool,
    strings: CarStrings,
    client: Option<Client>,
    next_id: u64,
    tx: Sender<Event>,
}

impl Service {
    fn send(&mut self, m: &FromUsbd, fds: &[RawFd]) {
        if let Some(c) = &self.client {
            if let Err(e) = proto::send(c.fd.as_raw_fd(), &m.encode(), fds) {
                log::warn!("client {}: {e}", c.id);
            }
        }
    }

    fn to_accessory(&mut self, strings: CarStrings) -> Result<()> {
        if self.phase != Phase::Normal {
            return Ok(());
        }
        self.strings = strings;
        // Let the status stage of the start request reach the car.
        std::thread::sleep(Duration::from_millis(20));
        self.system.unbind()?;
        if let Err(e) = self.accessory.bind(&self.udc) {
            self.system.bind(&self.udc)?;
            return Err(e);
        }
        self.phase =
            Phase::Accessory { attached: false, deadline: Some(Instant::now() + Duration::from_secs(self.cfg.accessory_timeout)) };
        Ok(())
    }

    fn to_normal(&mut self) -> Result<()> {
        if let Phase::Accessory { attached: true, .. } = self.phase {
            self.send(&FromUsbd::Detached, &[]);
        }
        self.phase = Phase::Normal;
        self.refused = false;
        self.accessory.unbind()?;
        if self.system.udc().is_none() {
            self.system.bind(&self.udc)?;
        }
        Ok(())
    }

    fn attach(&mut self) -> Result<()> {
        let Phase::Accessory { attached: false, .. } = self.phase else { return Ok(()) };
        if self.client.is_none() {
            log::warn!("car opened the accessory interface, but no session is connected");
            return self.to_normal();
        }
        let m = accessory_mount(&self.cfg);
        // Non-blocking: once the car disables the interface, I/O on these
        // files fails instead of waiting for the next car.
        let ep_in = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(m.join("ep1"))
            .context("opening bulk IN endpoint")?;
        let ep_out = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(m.join("ep2"))
            .context("opening bulk OUT endpoint")?;
        ffs::enable_zlp(&ep_in);
        let strings = self.strings.clone();
        self.send(&FromUsbd::Attached(strings), &[ep_in.as_raw_fd(), ep_out.as_raw_fd()]);
        if let Some(c) = self.client.as_mut() {
            c.handed += 1;
        }
        log::info!("accessory interface handed to the session");
        self.phase = Phase::Accessory { attached: true, deadline: None };
        Ok(())
    }

    fn handle(&mut self, ev: Event) -> Result<bool> {
        match ev {
            Event::Start(s) => {
                if self.client.is_some() && self.ready.load(Ordering::SeqCst) {
                    self.to_accessory(s)?;
                }
            }
            Event::Refused => {
                self.refused = true;
                self.send(&FromUsbd::Asked, &[]);
            }
            Event::AccessoryEnabled => {
                log::info!("car opened the accessory interface");
                self.attach()?;
            }
            Event::AccessoryDisabled => {
                if let Phase::Accessory { attached, .. } = self.phase {
                    log::info!("car closed the accessory interface");
                    if attached {
                        self.send(&FromUsbd::Detached, &[]);
                    }
                    self.phase = Phase::Accessory {
                        attached: false,
                        deadline: Some(Instant::now() + Duration::from_secs(self.cfg.reattach_timeout)),
                    };
                }
            }
            Event::NewClient(fd, uid) => {
                let fd = Arc::new(fd);
                if !allowed(&self.cfg, uid) {
                    log::warn!("connection of user {uid} refused");
                    let _ = proto::send(fd.as_raw_fd(), &FromUsbd::Denied("user not allowed".into()).encode(), &[]);
                    return Ok(true);
                }
                if let Some(old) = self.client.take() {
                    let _ = proto::send(old.fd.as_raw_fd(), &FromUsbd::Denied("replaced by a new session".into()).encode(), &[]);
                    unsafe { libc::shutdown(old.fd.as_raw_fd(), libc::SHUT_RDWR) };
                    self.ready.store(false, Ordering::SeqCst);
                }
                self.next_id += 1;
                let id = self.next_id;
                log::info!("session of user {uid} connected");
                let tx = self.tx.clone();
                let f = fd.clone();
                std::thread::spawn(move || client_reader(id, f, tx));
                self.client = Some(Client { id, fd, handed: 0, ended: 0 });
            }
            Event::Client(id, m) => {
                if self.client.as_ref().map(|c| c.id) != Some(id) {
                    return Ok(true);
                }
                match m {
                    ToUsbd::Ready(r) => {
                        log::info!("session {}", if r { "ready" } else { "not ready" });
                        let was = self.ready.swap(r, Ordering::SeqCst);
                        if r && !was && self.refused && self.phase == Phase::Normal {
                            // The car gave up after the refusal; a new
                            // enumeration makes it ask again.
                            log::info!("re-enumerating so that the car asks again");
                            self.refused = false;
                            self.system.unbind()?;
                            std::thread::sleep(Duration::from_millis(200));
                            self.system.bind(&self.udc)?;
                        }
                    }
                    ToUsbd::Accessory => self.to_accessory(CarStrings::default())?,
                    ToUsbd::Ended => {
                        let c = self.client.as_mut().unwrap();
                        c.ended += 1;
                        if c.ended < c.handed {
                            log::info!("session ended an earlier connection; the current one stays");
                        } else if self.phase != Phase::Normal {
                            log::info!("session ended");
                            self.to_normal()?;
                        }
                    }
                }
            }
            Event::ClientGone(id) => {
                if self.client.as_ref().map(|c| c.id) == Some(id) {
                    log::info!("session disconnected");
                    self.client = None;
                    self.ready.store(false, Ordering::SeqCst);
                    if self.phase != Phase::Normal {
                        self.to_normal()?;
                    }
                }
            }
            Event::Shutdown => return Ok(false),
        }
        Ok(true)
    }

    fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Accessory { deadline, .. } => deadline,
            Phase::Normal => None,
        }
    }
}

fn run(cfg: Config) -> Result<ExitCode> {
    if cfg.mode == Mode::Off {
        log::info!("disabled in the configuration");
        return Ok(ExitCode::SUCCESS);
    }
    block_signals();
    let (tx, rx) = mpsc::channel();
    {
        let tx = tx.clone();
        std::thread::spawn(move || signal_thread(tx));
    }

    // Wait for the system to set up its gadget.
    let mut announced = false;
    let (system, udc) = loop {
        if let Some(f) = gadget::find_system_gadget(&cfg.gadget, &cfg.udc, &cfg.accessory_gadget) {
            break f;
        }
        if !announced {
            log::info!("waiting for the USB gadget of the system");
            announced = true;
        }
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Event::Shutdown) => return Ok(ExitCode::SUCCESS),
            _ => continue,
        }
    };
    log::info!("normal gadget {} on {udc}", system.name());
    std::fs::create_dir_all(&cfg.run_dir)?;
    gadget::State { gadget: system.name(), udc: udc.clone() }.save(&state_file(&cfg))?;

    let stop = StopPipe::new()?;
    let ready = Arc::new(AtomicBool::new(false));
    let mut threads: Vec<JoinHandle<()>> = Vec::new();
    // The product name the normal gadget had before it was given ours.
    let mut system_product: Option<String> = None;
    let result = (|| -> Result<ExitCode> {
        let mut code = ExitCode::SUCCESS;
        // Accessory gadget, ready but unbound.
        let accessory = Gadget::new(&cfg.accessory_gadget);
        let serial = if cfg.accessory.serial.is_empty() { gadget::serial(&system).unwrap_or_default() } else { cfg.accessory.serial.clone() };
        let product = if cfg.accessory.product.is_empty() { linauto_ipc::host_name() } else { cfg.accessory.product.clone() };
        gadget::create_accessory(
            &accessory,
            &gadget::AccessoryIds { manufacturer: &cfg.accessory.manufacturer, product: &product, serial: &serial },
        )?;
        gadget::mount_functionfs(ACCESSORY_FUNCTION, &accessory_mount(&cfg))?;
        let iface = ffs::Interface { class: 0xff, subclass: 0xff, protocol: 0, bulk: true };
        let acc_ep0 = ffs::Ep0::open(&accessory_mount(&cfg), &ffs::descriptors(&iface, 0), &ffs::strings("accessory"))
            .context("accessory FunctionFS")?;
        accessory.link(ACCESSORY_FUNCTION)?;
        {
            let (tx, s) = (tx.clone(), stop.r.as_raw_fd());
            threads.push(std::thread::spawn(move || accessory_loop(acc_ep0, s, tx)));
        }

        if cfg.mode == Mode::Probe {
            std::fs::create_dir_all(system.function_dir(PROBE_FUNCTION))
                .with_context(|| format!("creating the probe function in {}", system.name()))?;
            gadget::mount_functionfs(PROBE_FUNCTION, &probe_mount(&cfg))?;
            let iface = ffs::Interface { class: 0xff, subclass: 0, protocol: 0, bulk: false };
            let probe_ep0 = ffs::Ep0::open(
                &probe_mount(&cfg),
                &ffs::descriptors(&iface, ffs::ALL_CTRL_RECIP | ffs::CONFIG0_SETUP),
                &ffs::strings("accessory probe"),
            )
            .context("probe FunctionFS")?;
            {
                let (tx, s, r) = (tx.clone(), stop.r.as_raw_fd(), ready.clone());
                threads.push(std::thread::spawn(move || probe_loop(probe_ep0, s, r, tx)));
            }
            if !system.is_linked(PROBE_FUNCTION) {
                system.unbind()?;
                system.link(PROBE_FUNCTION)?;
                if cfg.name_gadget {
                    system_product = gadget::product(&system).filter(|p| *p != product);
                    if system_product.is_some() {
                        match gadget::set_product(&system, &product) {
                            Ok(()) => log::info!("normal gadget named {product:?}"),
                            Err(e) => {
                                log::warn!("naming the normal gadget: {e:#}");
                                system_product = None;
                            }
                        }
                    }
                }
            }
            if system.udc().is_none() {
                system.bind(&udc)?;
            }
        }

        let listener = listen(&cfg.socket)?;
        {
            let tx = tx.clone();
            std::thread::spawn(move || accept_loop(listener, tx));
        }
        log::info!("ready ({:?} mode), socket {}", cfg.mode, cfg.socket.display());

        let mut svc = Service {
            cfg: cfg.clone(),
            system: system.clone(),
            udc: udc.clone(),
            accessory,
            ready: ready.clone(),
            phase: Phase::Normal,
            refused: false,
            strings: CarStrings::default(),
            client: None,
            next_id: 0,
            tx: tx.clone(),
        };
        loop {
            let ev = match svc.deadline() {
                Some(d) => match rx.recv_timeout(d.saturating_duration_since(Instant::now())) {
                    Ok(ev) => ev,
                    Err(RecvTimeoutError::Timeout) => {
                        log::info!("car did not open the accessory interface in time");
                        svc.to_normal()?;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match rx.recv_timeout(update::EVERY) {
                    Ok(ev) => ev,
                    Err(RecvTimeoutError::Timeout) => {
                        if svc.phase == Phase::Normal && update::installed() {
                            log::info!("a new version is installed, restarting");
                            code = ExitCode::from(update::RESTART);
                            break;
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            };
            let r = svc.handle(ev);
            linauto_capture::logtee::sync();
            match r {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    log::error!("{e:#}");
                    let _ = svc.to_normal();
                }
            }
        }
        log::info!("stopping");
        let _ = svc.accessory.unbind();
        if cfg.mode == Mode::Probe {
            // The probe function goes before ep0 closes: closing it would
            // unbind the normal gadget.
            system.unbind()?;
            system.unlink(PROBE_FUNCTION)?;
            if let Some(p) = &system_product {
                let _ = gadget::set_product(&system, p);
            }
        }
        Ok(code)
    })();
    stop.stop();
    for t in threads {
        let _ = t.join();
    }
    let _ = std::fs::remove_file(&cfg.socket);
    let c = cleanup_all(&cfg);
    if let Err(e) = &result {
        log::error!("{e:#}");
    }
    c.and(result)
}
