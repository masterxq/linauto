//! linauto-session: connects the phone to a car head unit.

mod audio;
mod bus;
mod capture;
mod config;
mod mpris;
mod router;
mod transport;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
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
                println!("usage: linauto-session [--config FILE] [--duration SECONDS]");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    linauto_capture::logtee::init("info");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    match rt.block_on(async {
        let opts = parse_args()?;
        let cfg = Config::load(opts.config.as_deref())?;
        capture::start(&cfg.capture);
        ensure_identity(&cfg)?;
        run(cfg, opts).await
    }) {
        Ok(()) => ExitCode::SUCCESS,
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
    let cert = std::fs::read(&cfg.identity.cert).with_context(|| format!("reading {}", cfg.identity.cert.display()))?;
    let key = std::fs::read(&cfg.identity.key).with_context(|| format!("reading {}", cfg.identity.key.display()))?;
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

/// Picks the largest offered H.264 mode within the configured limits.
fn choose_mode(modes: &[VideoModeInfo], cfg: &config::Video) -> Option<VideoModeInfo> {
    modes
        .iter()
        .filter(|m| m.codec == ids::codec::VIDEO_H264_BP)
        .filter(|m| m.width.max(m.height) <= cfg.max_width.max(cfg.max_height) && m.width.min(m.height) <= cfg.max_width.min(cfg.max_height))
        .max_by_key(|m| (m.width * m.height, m.fps.min(cfg.max_fps)))
        .cloned()
}

struct VideoState {
    channel: u8,
    mode: VideoModeInfo,
    source: video::VideoSource,
    started: bool,
    pictures: u64,
    last_report: Instant,
    reported: u64,
}

/// State that outlives one session with a car.
struct Shared {
    state_tx: watch::Sender<bus::State>,
    req_rx: mpsc::UnboundedReceiver<bus::Request>,
    bus_conn: Option<zbus::Connection>,
    lock: Option<watch::Receiver<bool>>,
    /// The phone was unlocked since the service started.
    unlocked_once: bool,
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

async fn run(cfg: Config, opts: Options) -> Result<()> {
    let (state_tx, state_rx) = watch::channel(bus::State::default());
    let (req_tx, req_rx) = mpsc::unbounded_channel();
    let bus_conn = match bus::serve(state_rx, req_tx).await {
        Ok(c) => Some(c),
        Err(e) => {
            log::warn!("session bus not available: {e}");
            None
        }
    };
    let lock = bus::lock_state().await;
    if lock.is_none() && cfg.policy.require_unlock {
        log::warn!("lock state unknown; connecting without the unlock condition");
    }
    let mut sh = Shared { state_tx, req_rx, bus_conn, unlocked_once: lock.is_none(), lock };
    sh.note_lock_state();
    match &cfg.transport {
        Transport::Tcp { address } => {
            if !sh.gate_open(&cfg) {
                log::info!("waiting until the phone is unlocked once");
                sh.lock.as_mut().unwrap().wait_for(|locked| !*locked).await?;
                sh.unlocked_once = true;
            }
            let (rd, wr) = transport::tcp(address).await?;
            session(&cfg, &opts, &mut sh, rd, wr, None, format!("transport tcp {address}")).await
        }
        Transport::Usb { socket } => usb_service(&cfg, &opts, &mut sh, socket).await,
    }
}

/// Serves cars that the gadget service hands over, one after the other.
async fn usb_service(cfg: &Config, opts: &Options, sh: &mut Shared, socket: &std::path::Path) -> Result<()> {
    use linauto_ipc::usbd::{FromUsbd, ToUsbd};
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let mut warned = false;
    loop {
        let usbd = match transport::Usbd::connect(socket).await {
            Ok(u) => u,
            Err(e) => {
                if !warned {
                    log::warn!("{e:#}; retrying");
                    warned = true;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => continue,
                    _ = sigterm.recv() => return Ok(()),
                    _ = sigint.recv() => return Ok(()),
                }
            }
        };
        warned = false;
        log::info!("connected to the gadget service");
        let mut ready = sh.gate_open(cfg);
        usbd.send(&ToUsbd::Ready(ready))?;
        if !ready {
            log::info!("cars are accepted after the phone was unlocked once");
        }
        loop {
            tokio::select! {
                m = usbd.recv() => match m? {
                    None => {
                        log::warn!("gadget service closed the connection");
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
                        let r = match transport::usb(ep_in, ep_out) {
                            Ok((rd, wr)) => {
                                let origin = format!(
                                    "transport usb; accessory strings: manufacturer {:?} model {:?} description {:?} version {:?} uri {:?} serial {:?}",
                                    car.manufacturer, car.model, car.description, car.version, car.uri, car.serial
                                );
                                session(cfg, opts, sh, rd, wr, Some(&usbd), origin).await
                            }
                            Err(e) => Err(e),
                        };
                        if let Err(e) = r {
                            log::warn!("session ended: {e:#}");
                        }
                        let _ = usbd.send(&ToUsbd::Ended);
                        if opts.duration.is_some() {
                            return Ok(());
                        }
                    }
                    Some((FromUsbd::Detached, _)) => {}
                    Some((FromUsbd::Denied(reason), _)) => {
                        log::warn!("gadget service refused the connection: {reason}");
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        break;
                    }
                },
                _ = async { sh.lock.as_mut().unwrap().changed().await }, if sh.lock.is_some() => {
                    sh.note_lock_state();
                    let r = sh.gate_open(cfg);
                    if r != ready {
                        ready = r;
                        usbd.send(&ToUsbd::Ready(r))?;
                    }
                }
                _ = sigterm.recv() => return Ok(()),
                _ = sigint.recv() => return Ok(()),
            }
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
    origin: String,
) -> Result<()> {
    let cap = capture::car(&cfg.capture, &origin, cfg);
    // The connection to the car breaks if the phone suspends.
    let inhibitor = bus::inhibit_sleep().await;
    let r = session_inner(cfg, opts, sh, &mut rd, &mut wr, usbd, cap.as_ref()).await;
    drop(inhibitor);
    if let Some(c) = cap {
        capture::finish(&c, &r);
    }
    sh.state_tx.send_modify(|s| *s = bus::State::default());
    r
}

async fn session_inner(
    cfg: &Config,
    opts: &Options,
    sh: &mut Shared,
    rd: &mut transport::Reader,
    wr: &mut transport::Writer,
    usbd: Option<&transport::Usbd>,
    cap: Option<&linauto_capture::CarCapture>,
) -> Result<()> {
    let state_tx = sh.state_tx.clone();
    let bus_conn = sh.bus_conn.clone();
    let mut pc = PhoneConfig::new(tls_config(cfg)?);
    pc.device_name = cfg.device_name.clone();
    pc.label = cfg.device_name.clone();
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
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let watch_lock = !cfg.policy.project_while_locked && sh.lock.is_some();
    let mut locked = sh.lock.as_ref().map(|l| *l.borrow()).unwrap_or(false);
    let (audio_tx, mut audio_rx) = mpsc::unbounded_channel();
    let mut audio: Option<audio::Audio> = None;
    let mut router: Option<router::Router> = None;

    loop {
        let mut events = Vec::new();
        tokio::select! {
            r = rd.read(&mut buf) => {
                let n = r.context("reading from car")?;
                if n == 0 {
                    anyhow::ensure!(closing_since.is_some(), "car closed the connection");
                    log::info!("connection closed");
                    return Ok(());
                }
                last_rx = Instant::now();
                if let Some(c) = cap {
                    c.raw(linauto_capture::format::DIR_RX, &buf[..n]);
                }
                events = phone.feed(&buf[..n])?;
            }
            m = async { video.as_mut().unwrap().source.output.recv().await }, if video.is_some() => {
                let v = video.as_mut().unwrap();
                match m {
                    Some(ToSession::CodecConfig(c)) => phone.media_codec_config(v.channel, &c)?,
                    Some(ToSession::Picture { timestamp_us, data, .. }) => {
                        if phone.media_can_send(v.channel) {
                            phone.media_send(v.channel, timestamp_us, &data)?;
                            v.pictures += 1;
                        } else {
                            log::warn!("picture without credit dropped");
                            v.source.send(ToCompositor::Keyframe);
                        }
                    }
                    None => anyhow::bail!("video source ended"),
                }
            }
            Some(ev) = audio_rx.recv() => {
                if let Some(r) = router.as_mut() {
                    match ev {
                        audio::AudioEvent::Pcm { channel, data } => r.on_pcm(&mut phone, channel, data)?,
                        audio::AudioEvent::SinkIdle { channel } => r.on_sink_idle(&mut phone, channel)?,
                        audio::AudioEvent::MicWanted(w) => r.on_mic_wanted(&mut phone, w)?,
                    }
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
            _ = async { sh.lock.as_mut().unwrap().changed().await }, if watch_lock => {
                locked = *sh.lock.as_mut().unwrap().borrow_and_update();
                if let Some(v) = video.as_mut().filter(|v| v.started) {
                    v.source.send(if locked { ToCompositor::Stop } else { ToCompositor::Start });
                }
            }
            _ = sigterm.recv() => { phone.bye_bye(ids::byebye::USER_SELECTION)?; closing_since.get_or_insert_with(Instant::now); }
            _ = sigint.recv() => { phone.bye_bye(ids::byebye::USER_SELECTION)?; closing_since.get_or_insert_with(Instant::now); }
            _ = tick.tick() => {
                if let Some(c) = cap {
                    c.tick();
                }
                if last_rx.elapsed() > Duration::from_secs(10) {
                    anyhow::bail!("no data from the car for 10 s");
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
                if let Some(v) = video.as_mut() {
                    let el = v.last_report.elapsed();
                    if el >= Duration::from_secs(5) {
                        let n = v.pictures - v.reported;
                        log::info!("video: {} pictures sent, {:.1}/s", v.pictures, n as f64 / el.as_secs_f64());
                        v.reported = v.pictures;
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
                Event::Discovered { car, services, .. } => {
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
                    state_tx.send_modify(|s| {
                        s.connected = true;
                        s.car_name = name.trim().to_string();
                    });

                    if let (Some(vs), Some(c)) = (&services.video, cap) {
                        if cfg.capture.video_seconds > 0 {
                            c.set_video_channel(vs.channel);
                        }
                    }
                    if let Some(vs) = &services.video {
                        let mode = choose_mode(&vs.modes, &cfg.video).context("no usable video mode")?;
                        log::info!("using video mode {}x{}@{}", mode.width, mode.height, mode.fps.min(cfg.video.max_fps));
                        let source = match cfg.video.source {
                            VideoSourceKind::Compositor => video::spawn_compositor(&cfg.video.compositor)?,
                            VideoSourceKind::TestPattern => video::test_pattern(),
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
                        touch_size = services.input.as_ref().and_then(|i| i.touchscreen).or(Some((mode.width, mode.height)));
                        phone.open_channel(vs.channel)?;
                        video = Some(VideoState { channel: vs.channel, mode, source, started: false, pictures: 0, last_report: Instant::now(), reported: 0 });
                    }
                    if let Some(i) = &services.input {
                        phone.open_channel(i.channel)?;
                    }
                    if let Some(s) = &services.sensors {
                        phone.open_channel(s.channel)?;
                    }
                    if cfg.audio.enabled {
                        let r = router::Router::new(&services, bus_conn.clone(), cfg.audio.pause_players, cfg.audio.microphone);
                        let sinks: Vec<audio::SinkSpec> = services
                            .audio
                            .iter()
                            .map(|a| audio::SinkSpec { channel: a.channel, stream: a.stream, format: a.format })
                            .collect();
                        let mic = r.mic_channel().and(services.microphone.as_ref().map(|m| m.format));
                        match audio::Audio::start(sinks, mic, audio_tx.clone()) {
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
                    if let Some(r) = router.as_mut().filter(|r| r.mic_channel() == Some(channel) && status == 0) {
                        r.on_mic_channel_open(&mut phone)?;
                    }
                }
                Event::MediaReady { channel, max_unacked, .. } => {
                    if let Some(r) = router.as_mut().filter(|r| r.is_audio(channel)) {
                        r.on_ready(channel);
                    }
                    if let Some(v) = video.as_mut().filter(|v| v.channel == channel) {
                        phone.media_start(channel, v.mode.index)?;
                        v.started = true;
                        if !locked || cfg.policy.project_while_locked {
                            v.source.send(ToCompositor::Start);
                        }
                        v.source.send(ToCompositor::Credit(max_unacked));
                        log::info!("video stream started (max {max_unacked} unacknowledged)");
                    }
                }
                Event::MediaAcked { channel } => {
                    if let Some(r) = router.as_mut().filter(|r| r.is_audio(channel)) {
                        r.pump(&mut phone)?;
                    }
                    if let Some(v) = video.as_ref().filter(|v| v.channel == channel) {
                        v.source.send(ToCompositor::Credit(1));
                    }
                }
                Event::VideoFocus { mode, unsolicited, .. } => {
                    log::info!("video focus {mode} (unsolicited {unsolicited})");
                    if let Some(v) = video.as_ref().filter(|v| v.started) {
                        if mode == video_focus::NATIVE || mode == video_focus::NATIVE_TRANSIENT {
                            v.source.send(ToCompositor::Stop);
                        } else {
                            v.source.send(ToCompositor::Start);
                            v.source.send(ToCompositor::Keyframe);
                        }
                    }
                }
                Event::KeysBound { status } => log::info!("key binding status {status}"),
                Event::Input(InputEvent::Key { code, down: true, .. }) if media_action(code).is_some() => {
                    if let (Some(bus), Some(action)) = (bus_conn.clone(), media_action(code)) {
                        tokio::spawn(async move { mpris::media_key(&bus, action).await });
                    }
                }
                Event::Input(InputEvent::Key { code, down: false, .. }) if media_action(code).is_some() => {}
                Event::Input(i) => {
                    if let Some(v) = video.as_ref() {
                        forward_input(i, touch_size, &v.source);
                    }
                }
                Event::Sensor(s) => match s {
                    SensorEvent::NightMode(n) => {
                        log::info!("night mode {n}");
                        state_tx.send_modify(|st| st.night_mode = n);
                    }
                    SensorEvent::DrivingStatus(d) => {
                        log::info!("driving status {d}");
                        state_tx.send_modify(|st| st.driving_status = d);
                    }
                    other => log::debug!("sensor {other:?}"),
                },
                Event::AudioFocus { state, unsolicited } => {
                    log::info!("audio focus {state} (unsolicited {unsolicited})");
                    state_tx.send_modify(|st| st.audio_focus = state);
                    if let Some(r) = router.as_mut() {
                        r.on_focus(&mut phone, state, unsolicited)?;
                    }
                }
                Event::NavFocus(f) => log::info!("navigation focus {f}"),
                Event::MicResponse { status } => log::info!("microphone response {status}"),
                Event::MicData { data, .. } => {
                    if let Some(a) = audio.as_ref() {
                        a.mic_data(data);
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
        flush(&mut phone, wr, cap).await?;
    }
}

fn media_action(code: u32) -> Option<mpris::Action> {
    Some(match code {
        keycode::MEDIA_PLAY_PAUSE => mpris::Action::PlayPause,
        keycode::MEDIA_PLAY => mpris::Action::Play,
        keycode::MEDIA_PAUSE | keycode::MEDIA_STOP => mpris::Action::Pause,
        keycode::MEDIA_NEXT => mpris::Action::Next,
        keycode::MEDIA_PREVIOUS => mpris::Action::Previous,
        _ => return None,
    })
}

async fn flush(phone: &mut PhoneSession, wr: &mut transport::Writer, cap: Option<&linauto_capture::CarCapture>) -> Result<()> {
    let out = phone.take_output();
    if !out.is_empty() {
        if let Some(c) = cap {
            c.raw(linauto_capture::format::DIR_TX, &out);
        }
        wr.write_all(&out).await.context("writing to car")?;
        wr.flush().await?;
    }
    Ok(())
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
