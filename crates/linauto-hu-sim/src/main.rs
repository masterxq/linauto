//! linauto-hu-sim: a simulated head unit on TCP or USB.
//!
//! Waits for one phone connection (TCP), or switches a USB device to
//! accessory mode (USB, as a car does), runs the session, writes received video
//! (Annex B) and audio (raw PCM per channel) to files and plays a script of
//! input and sensor events.

use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_protocol::ids::{self, byebye, touch_action};
use linauto_protocol::messages::{BoolSample, IntSample, LightSample, SensorBatch, SpeedSample};
use linauto_protocol::sim::{HeadUnit, HeadUnitConfig, SimEvent};
use linauto_protocol::tls::{PeerVerify, TlsConfig};

mod cluster;
mod drive;
mod gesture;
mod usb;

enum Conn {
    Tcp(TcpStream),
    Usb(usb::Link),
}

impl Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Tcp(s) => match s.read(buf) {
                Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => Ok(n),
                // Interrupted: the process was stopped and continued.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(0),
                Err(e) => Err(e),
            },
            Conn::Usb(l) => l.read(buf, Duration::from_millis(5)),
        }
    }

    fn write_all(&mut self, d: &[u8]) -> std::io::Result<()> {
        match self {
            Conn::Tcp(s) => s.write_all(d),
            Conn::Usb(l) => l.write_all(d),
        }
    }
}

/// One scripted action: `SECONDS:ACTION[:ARG]`.
#[derive(Debug, Clone)]
enum Action {
    Tap(u32, u32),
    Gesture(gesture::Gesture),
    /// Steps of the rotary controller, negative to the left.
    Turn(i32),
    Key(u32),
    CallKey(i32),
    Night(bool),
    /// Position of the car: latitude and longitude in 1e-7 degrees.
    Position(i32, i32),
    Driving(i32),
    Focus(i32),
    /// The car shows its own screen (true) or the projection again.
    Native(bool),
    /// Charge or fuel level in percent and range in kilometres; the sensor is then offered.
    Fuel(i32, i32),
    /// Values of other sensors.
    Sensors(Box<SensorBatch>),
    /// The state of a sensor, see [`ids::sensor_error`].
    SensorError(i32, i32),
    /// The navigation of the car (true) or that of the phone guides.
    NavFocus(bool),
    /// The car wants navigation messages, or none for now.
    NavWanted(bool),
    /// The driver speaks: a WAV or raw file, 16 kHz mono 16 bit, into the
    /// microphone, once it is open.
    Say(PathBuf),
    ByeBye,
    /// The software of the head unit stops: nothing sent, nothing read,
    /// the USB device stays configured.
    Hang,
}

fn parse_action(s: &str) -> Result<(f64, Action)> {
    let mut it = s.splitn(3, ':');
    let t: f64 = it.next().context("time")?.parse()?;
    let what = it.next().context("action")?;
    let arg = it.next().unwrap_or("");
    let a = match what {
        "tap" => {
            let (x, y) = arg.split_once(',').context("tap needs x,y")?;
            Action::Tap(x.parse()?, y.parse()?)
        }
        "drag" | "hold" | "pinch" => Action::Gesture(gesture::Gesture::parse(what, arg)?),
        "turn" => Action::Turn(arg.parse()?),
        "key" => Action::Key(arg.parse()?),
        "call-key" => Action::CallKey(match arg {
            "answer" => ids::cluster_key::CALL,
            "back" => ids::cluster_key::BACK,
            _ => anyhow::bail!("call-key needs answer or back"),
        }),
        "night" => Action::Night(arg == "1" || arg == "on"),
        "position" => {
            let (lat, lon) = arg.split_once(',').context("position needs LATITUDE,LONGITUDE")?;
            Action::Position((lat.parse::<f64>()? * 1e7) as i32, (lon.parse::<f64>()? * 1e7) as i32)
        }
        "fuel" => {
            let (level, range) = arg.split_once(',').context("fuel needs PERCENT,KM")?;
            Action::Fuel(level.parse()?, range.parse()?)
        }
        "speed" => Action::Sensors(Box::new(SensorBatch { speed: vec![SpeedSample { speed_e3: (arg.parse::<f64>()? * 1e3) as i32 }], ..Default::default() })),
        "gear" => Action::Sensors(Box::new(SensorBatch { gear: vec![IntSample { value: arg.parse()? }], ..Default::default() })),
        "brake" => Action::Sensors(Box::new(SensorBatch { parking_brake: vec![BoolSample { value: arg == "on" }], ..Default::default() })),
        "indicator" => {
            use ids::turn_indicator::*;
            let turn = match arg {
                "none" => NONE,
                "left" => LEFT,
                "right" => RIGHT,
                _ => anyhow::bail!("indicator needs none, left or right"),
            };
            Action::Sensors(Box::new(SensorBatch { light: vec![LightSample { head_light: None, turn_indicator: Some(turn), hazard: None }], ..Default::default() }))
        }
        "sensor-error" => {
            let (sensor, state) = arg.split_once(',').context("sensor-error needs TYPE,STATE")?;
            Action::SensorError(sensor.parse()?, state.parse()?)
        }
        "nav-focus" => Action::NavFocus(arg == "car"),
        "nav-wanted" => Action::NavWanted(arg == "1" || arg == "on"),
        "driving" => Action::Driving(arg.parse()?),
        "focus" => Action::Focus(arg.parse()?),
        "native" => Action::Native(arg == "1" || arg == "on"),
        "say" => Action::Say(arg.into()),
        "bye" => Action::ByeBye,
        "hang" => Action::Hang,
        _ => anyhow::bail!("unknown action {what}"),
    };
    Ok((t, a))
}

fn numbers(s: &str) -> Result<Vec<i32>> {
    Ok(s.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>()?)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).format_timestamp_millis().init();
    let mut listen = "127.0.0.1:5000".to_string();
    let mut usb_target: Option<String> = None;
    let (mut cert, mut key, mut ca): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) = (None, None, None);
    let mut video_out: Option<PathBuf> = None;
    let mut video_times: Option<PathBuf> = None;
    let mut audio_dir: Option<PathBuf> = None;
    let mut script = Vec::new();
    let mut tone = true;
    let mut profile = String::from("small");
    let mut mute = false;
    let mut reset_at: Option<f64> = None;
    let mut version: Option<(u16, u16)> = None;
    let mut video_focus: Option<linauto_protocol::sim::SimVideoFocus> = None;
    let mut decoder_bound = false;
    let mut bluetooth: Option<String> = None;
    let mut bt_paired = false;
    let mut night_silent = false;
    let mut bt_auth_file: Option<PathBuf> = None;
    let mut sensors: Option<Vec<i32>> = None;
    let mut driving = false;
    let mut start = (0.5, 0.5);
    let mut tunnel = false;
    let mut imu_rate = 25.0;
    let mut with_cluster = true;
    let mut dead_reckoned = false;
    let (mut fuel_types, mut ev_connectors) = (Vec::new(), Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut v = || args.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--listen" => listen = v()?,
            "--usb" => usb_target = Some(v()?),
            "--cert" => cert = Some(v()?.into()),
            "--key" => key = Some(v()?.into()),
            "--ca" => ca = Some(v()?.into()),
            "--video-out" => video_out = Some(v()?.into()),
            "--video-times" => video_times = Some(v()?.into()),
            "--audio-dir" => audio_dir = Some(v()?.into()),
            "--no-tone" => tone = false,
            "--profile" => profile = v()?,
            "--at" => script.push(parse_action(&v()?)?),
            "--mute" => mute = true,
            "--reset-at" => reset_at = Some(v()?.parse()?),
            "--video-focus" => {
                use linauto_protocol::sim::SimVideoFocus;
                video_focus = Some(match v()?.as_str() {
                    "setup" => SimVideoFocus::AfterSetup,
                    "start" => SimVideoFocus::AfterStart,
                    "request" => SimVideoFocus::OnRequest,
                    other => anyhow::bail!("unknown video focus mode {other}"),
                })
            }
            "--decoder-bound" => decoder_bound = true,
            "--bluetooth" => bluetooth = Some(v()?),
            "--bt-paired" => bt_paired = true,
            "--night-silent" => night_silent = true,
            "--sensors" => sensors = Some(numbers(&v()?).context("--sensors takes numbers")?),
            "--fuel-types" => fuel_types = numbers(&v()?).context("--fuel-types takes numbers")?,
            "--connectors" => ev_connectors = numbers(&v()?).context("--connectors takes numbers")?,
            "--drive" => driving = true,
            "--drive-start" => {
                let s = v()?;
                let (lat, lon) = s.split_once(',').context("--drive-start takes LATITUDE,LONGITUDE")?;
                start = (lat.parse()?, lon.parse()?);
            }
            "--tunnel" => tunnel = true,
            "--imu-rate" => {
                imu_rate = v()?.parse()?;
                anyhow::ensure!((1.0..=100.0).contains(&imu_rate), "--imu-rate takes 1 to 100");
            }
            "--dead-reckoned" => dead_reckoned = true,
            "--no-cluster" => with_cluster = false,
            "--bt-auth-file" => bt_auth_file = Some(v()?.into()),
            "--version" => {
                let s = v()?;
                let (a, b) = s.split_once('.').context("--version takes MAJOR.MINOR")?;
                version = Some((a.parse()?, b.parse()?));
            }
            "-h" | "--help" => {
                println!(
                    "usage: linauto-hu-sim --cert PEM --key PEM [--ca PEM] [--listen ADDR | --usb auto|VID:PID|port:PATH]\n\
                     \x20      [--video-out FILE] [--video-times FILE] [--profile small|wide|padded]\
                     \x20      [--audio-dir DIR] [--no-tone] [--at SECONDS:ACTION[:ARG]]... [--mute] [--reset-at SECONDS]\n\
                     \x20      [--version MAJOR.MINOR] [--video-focus setup|start|request] [--decoder-bound]\n\
                     \x20      [--bluetooth ADDRESS [--bt-paired] [--bt-auth-file FILE]]\n\
                     \x20      [--sensors TYPE,...] [--drive [--drive-start LAT,LON] [--tunnel] [--imu-rate HERTZ]]\n\
                     \x20      [--dead-reckoned] [--no-cluster] [--fuel-types TYPE,...] [--connectors TYPE,...]\n\
                     profiles: small 800x480 (default), wide 1920x1080/1280x720/800x480 with margins,\n\
                     \x20         padded 1280x720 only, 1024x552 visible, touch announced as 1280x720\n\
                     actions: tap:X,Y drag:X,Y,X2,Y2,MS hold:X,Y,MS pinch:X,Y,FROM,TO,DEGREES,MS (two fingers, distances in pixels)\n\
                     \x20        turn:STEPS (rotary controller) key:CODE night:on|off position:LAT,LON fuel:PERCENT,KM driving:BITS focus:STATE native:on|off bye\n\
                     \x20        say:FILE (16 kHz mono 16 bit WAV into the open microphone, which is silent otherwise)\n\
                     \x20        hang (the head unit software stops; USB stays configured)\n\
                     \x20        speed:M/S gear:CODE brake:on|off indicator:none|left|right sensor-error:TYPE,STATE\n\
                     \x20        nav-focus:car|phone (who guides) nav-wanted:on|off call-key:answer|back\n\
                     --video-times: arrival, time stamp (seconds) and size of every picture\n\
                     --sensors: sensor types the car offers; others are refused. Sensors the phone does not ask for are not sent\n\
                     --drive: drives round a block, starting at sea unless --drive-start is given; offers 1,3,7,8,10,13,19,20,21\n\
                     \x20 unless --sensors is given (17: lights with the turn indicator); --tunnel: no position on a part of the way\n\
                     --dead-reckoned: the car says that its position goes on without satellites\n\
                     --fuel-types: what the car runs on (1 unleaded, 3 diesel, 10 electric); not said unless given\n\
                     --connectors: its charging inlets (1 type 1, 2 type 2, 3 CHAdeMO, 4 CCS1, 5 CCS2, 14 NACS); likewise\n\
                     --no-cluster: the car does not take turns for an instrument cluster\n\
                     --mute: USB only, open the accessory interface and stay silent (a hung head unit)\n\
                     --reset-at: USB only, reset the port at this time if still connected, then end\n\
                     --night-silent: night mode is offered but only reported by night: actions\n\
                     --video-focus: projected focus with the setup reply (default), after the start, or only on request\n\
                     --decoder-bound: video of a stream started without projected focus is acknowledged, not shown\n\
                     --bluetooth: offer the Bluetooth service with this address of the head unit (numeric comparison, PIN);\n\
                     \x20 --bt-paired: answer pairing requests with \"already paired\"; --bt-auth-file: once the file has\n\
                     \x20 content after a pairing request, send it as the number the head unit shows"
                );
                return Ok(());
            }
            _ => anyhow::bail!("unknown argument {a}"),
        }
    }
    let mut tls = TlsConfig::new(
        std::fs::read(cert.context("--cert missing")?)?,
        std::fs::read(key.context("--key missing")?)?,
    );
    match ca {
        Some(p) => tls = tls.with_peer_ca(std::fs::read(p)?),
        None => tls.verify = PeerVerify::None,
    }
    script.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut sock = match &usb_target {
        Some(t) => {
            usb::switch(t, &["linauto", "hu-sim", "simulated head unit", "1.0", "", "0"])?;
            let l = usb::Link::open(Duration::from_secs(15))?;
            log::info!("phone connected over USB (endpoints {:02x?})", l.endpoints());
            Conn::Usb(l)
        }
        None => {
            let listener = TcpListener::bind(&listen)?;
            log::info!("waiting for a phone on {listen}");
            let (sock, peer) = listener.accept()?;
            log::info!("phone connected from {peer}");
            sock.set_nodelay(true)?;
            sock.set_read_timeout(Some(Duration::from_millis(5)))?;
            Conn::Tcp(sock)
        }
    };

    if mute || script.iter().any(|a| matches!(a.1, Action::Hang)) {
        anyhow::ensure!(matches!(sock, Conn::Usb(_)), "--mute and hang need --usb");
    }
    let t0 = Instant::now();
    if mute {
        log::info!("silent: nothing sent, nothing read");
        return hung(&sock, t0, reset_at);
    }
    let mut hc = match profile.as_str() {
        "small" => HeadUnitConfig::new(tls),
        "wide" => HeadUnitConfig::wide(tls),
        "padded" => HeadUnitConfig::padded(tls),
        other => anyhow::bail!("unknown profile {other}"),
    };
    if let Some(v) = version {
        hc.version = v;
    }
    if let Some(f) = video_focus {
        hc.video_focus = f;
    }
    hc.decoder_bound_at_start = decoder_bound;
    hc.bluetooth = bluetooth.map(|a| (a, vec![ids::pairing_method::NUMERIC_COMPARISON, ids::pairing_method::PIN]));
    hc.bluetooth_paired = bt_paired;
    hc.night_silent = night_silent;
    if let Some(s) = sensors {
        hc.sensors = s;
    } else if driving {
        hc.sensors = drive::SENSORS.to_vec();
    }
    if dead_reckoned {
        hc.location_source = ids::location_source::DEAD_RECKONED;
    }
    hc.fuel_types = fuel_types;
    hc.ev_connectors = ev_connectors;
    if !with_cluster {
        hc.navigation = None;
    }
    if script.iter().any(|(_, a)| matches!(a, Action::Fuel(..))) {
        hc.sensors.push(ids::sensor_type::FUEL);
    }
    let mut drive = driving.then(|| drive::Drive::new(start, tunnel, imu_rate));
    let mut cluster = cluster::Cluster::default();
    let mut cluster_text = (String::new(), String::new());
    let mut bt_auth_wanted = false;
    let mut hu = HeadUnit::new(hc)?;
    hu.start()?;
    let mut video = video_out.map(File::create).transpose()?;
    let mut video_times = video_times.map(File::create).transpose()?;
    let mut audio: HashMap<u8, File> = HashMap::new();
    let mut counts: HashMap<u8, (u64, u64)> = HashMap::new();
    let mut next_action = 0;
    let mut gestures: Vec<(Instant, gesture::Gesture)> = Vec::new();
    // With something to say the microphone is silent otherwise, without the
    // tone.
    let talks = script.iter().any(|a| matches!(a.1, Action::Say(_)));
    let mut speech: std::collections::VecDeque<u8> = Default::default();
    let mut mic_on = false;
    let mut mic_sample = 0u64;
    let mut mic_next = Instant::now();
    let mut buf = vec![0u8; 256 * 1024];
    let mut last_report = Instant::now();
    loop {
        let out = hu.take_output();
        if !out.is_empty() {
            sock.write_all(&out)?;
        }
        let n = match sock.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                log::info!("phone closed the connection ({e})");
                break;
            }
        };
        let mut done = false;
        if n > 0 {
            for ev in hu.feed(&buf[..n])? {
                match &ev {
                    SimEvent::MediaData { channel, timestamp, data } => {
                        let c = counts.entry(*channel).or_default();
                        c.0 += 1;
                        c.1 += data.len() as u64;
                        if *channel == linauto_protocol::sim::CH_VIDEO {
                            if let Some(f) = video.as_mut() {
                                f.write_all(data)?;
                            }
                            if let Some(f) = video_times.as_mut() {
                                writeln!(f, "{:.4} {:.4} {}", t0.elapsed().as_secs_f64(), *timestamp as f64 / 1e6, data.len())?;
                            }
                        } else if let Some(dir) = &audio_dir {
                            let f = match audio.entry(*channel) {
                                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                                std::collections::hash_map::Entry::Vacant(v) => {
                                    v.insert(File::create(dir.join(format!("channel-{channel}.pcm")))?)
                                }
                            };
                            f.write_all(data)?;
                        }
                    }
                    SimEvent::CodecConfig { channel, data } => {
                        log::info!("codec configuration on channel {channel}: {} bytes", data.len());
                        if *channel == linauto_protocol::sim::CH_VIDEO {
                            if let Some(f) = video.as_mut() {
                                f.write_all(data)?;
                            }
                        }
                    }
                    SimEvent::MicrophoneRequested(open) => {
                        log::info!("microphone open={open}");
                        mic_on = *open && (tone || talks);
                        mic_next = Instant::now();
                    }
                    SimEvent::Closed | SimEvent::ByeBye { .. } => {
                        log::info!("{ev:?}");
                        done = true;
                    }
                    SimEvent::MicAcked => {}
                    SimEvent::VideoDiscarded { .. } => {
                        counts.entry(255).or_default().0 += 1;
                    }
                    SimEvent::VideoHidden { .. } => {
                        counts.entry(254).or_default().0 += 1;
                    }
                    SimEvent::BluetoothPairingRequested { method, .. } => {
                        // The address of the phone is not logged.
                        log::info!("Bluetooth pairing requested, method {method}; answered paired={bt_paired}");
                        bt_auth_wanted = !bt_paired;
                    }
                    nav if cluster.take(nav) => {}
                    other => log::info!("{other:?}"),
                }
            }
        }
        let text = (cluster.text(), cluster.old_text());
        if n > 0 && text != cluster_text && !(cluster_text.0.is_empty() && text.0 == "no guidance") {
            log::info!("cluster: {}", text.0);
            if !text.1.is_empty() && text.1 != cluster_text.1 {
                log::info!("cluster (older messages): {}", text.1);
            }
            cluster_text = text;
        }
        if let Some(d) = drive.as_mut() {
            for batch in d.advance(t0.elapsed().as_secs_f64(), |s| hu.sensor_requested(s)) {
                hu.send_sensors(&batch)?;
            }
        }
        // 20 ms at 16 kHz mono while the microphone is open: a 440 Hz tone,
        // or what the driver says.
        if mic_on && Instant::now() >= mic_next {
            let mut pcm = Vec::with_capacity(640);
            for _ in 0..320 {
                if talks {
                    pcm.extend_from_slice(&[speech.pop_front().unwrap_or(0), speech.pop_front().unwrap_or(0)]);
                } else {
                    let s = (2.0 * std::f64::consts::PI * 440.0 * mic_sample as f64 / 16000.0).sin() * 8000.0;
                    pcm.extend_from_slice(&(s as i16).to_le_bytes());
                }
                mic_sample += 1;
            }
            hu.send_microphone(mic_sample * 1_000_000 / 16000, &pcm)?;
            mic_next += Duration::from_millis(20);
        }
        if bt_auth_wanted {
            if let Some(data) = bt_auth_file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).filter(|d| !d.trim().is_empty()) {
                log::info!("sending the number of the Bluetooth pairing");
                hu.send_bluetooth_auth(data.trim())?;
                bt_auth_wanted = false;
            }
        }
        while next_action < script.len() && t0.elapsed().as_secs_f64() >= script[next_action].0 {
            let a = script[next_action].1.clone();
            next_action += 1;
            log::info!("script: {a:?}");
            match a {
                Action::Tap(x, y) => {
                    hu.send_touch(touch_action::DOWN, x, y)?;
                    hu.send_touch(touch_action::UP, x, y)?;
                }
                Action::Gesture(g) => gestures.push((Instant::now(), g)),
                Action::Turn(steps) => hu.send_relative(steps)?,
                Action::Key(k) => {
                    hu.send_key(k, true)?;
                    hu.send_key(k, false)?;
                }
                Action::CallKey(k) => hu.send_call_key(k)?,
                Action::Night(n) => hu.send_night_mode(n)?,
                Action::Position(lat, lon) => hu.send_position(lat, lon)?,
                Action::Fuel(p, km) => hu.send_fuel(p, km)?,
                Action::Sensors(b) => hu.send_sensors(&b)?,
                Action::SensorError(s, e) => hu.send_sensor_error(s, e)?,
                Action::NavFocus(car) => hu.send_nav_focus(if car { ids::nav_focus::NATIVE } else { ids::nav_focus::PROJECTED })?,
                Action::NavWanted(w) => hu.send_navigation_wanted(w)?,
                Action::Driving(d) => hu.send_driving_status(d)?,
                Action::Focus(f) => hu.send_audio_focus(f)?,
                Action::Native(n) => hu.send_video_focus(n)?,
                Action::Say(f) => {
                    let d = std::fs::read(&f).with_context(|| f.display().to_string())?;
                    speech.extend(if d.starts_with(b"RIFF") { &d[44.min(d.len())..] } else { &d[..] });
                }
                Action::ByeBye => hu.bye_bye(byebye::USER_SELECTION)?,
                Action::Hang => return hung(&sock, t0, reset_at),
            }
        }
        for (since, g) in &mut gestures {
            for (action, index, fingers) in g.advance(since.elapsed()) {
                hu.send_touches(action, index, &fingers)?;
            }
        }
        gestures.retain(|(_, g)| !g.done());
        if last_report.elapsed() >= Duration::from_secs(5) {
            let mut v: Vec<_> = counts.iter().collect();
            v.sort();
            log::info!("received units per channel (count, bytes): {v:?}");
            last_report = Instant::now();
        }
        if done {
            let out = hu.take_output();
            if !out.is_empty() {
                sock.write_all(&out)?;
            }
            std::thread::sleep(Duration::from_millis(200));
            break;
        }
    }
    let mut v: Vec<_> = counts.iter().collect();
    v.sort();
    log::info!("total units per channel (count, bytes): {v:?}");
    Ok(())
}

/// A head unit whose software stopped: holds the USB device without
/// reading or sending until the phone leaves (or the port is reset).
fn hung(sock: &Conn, t0: Instant, reset_at: Option<f64>) -> Result<()> {
    let Conn::Usb(l) = sock else { unreachable!() };
    l.set_reading(false);
    let hung_at = t0.elapsed().as_secs_f64();
    loop {
        if !l.present() {
            log::info!("phone left after {:.1} s without data", t0.elapsed().as_secs_f64() - hung_at);
            return Ok(());
        }
        if reset_at.is_some_and(|r| t0.elapsed().as_secs_f64() >= r) {
            log::info!("still connected after {:.1} s; resetting the port", t0.elapsed().as_secs_f64());
            l.reset().context("resetting the port")?;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
