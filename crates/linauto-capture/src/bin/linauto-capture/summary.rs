//! Short summary of one car connection.

use std::collections::BTreeMap;
use std::path::Path;

use linauto_capture::format::{DIR_RX, DIR_TX, Record};
use linauto_protocol::ids::{control, input, media, sensor};
use linauto_protocol::messages::*;
use prost::Message as _;

use crate::Clock;
use crate::decode::{Decoder, Kind};
use crate::tlsrec::{alert_name, cipher_name};

const FLAG_CONTROL: u8 = 0x04;

const STAGES: &[&str] = &[
    "connected",
    "version",
    "tls-client-hello",
    "tls-established",
    "authenticated",
    "services",
    "channels-open",
    "video-ready",
    "video-sent",
    "video-acknowledged",
    "car-input",
];

#[derive(Default)]
struct Media {
    sent: u64,
    acks: u64,
    first: Option<u64>,
    last: Option<u64>,
    ready: Option<String>,
}

fn opt<T: std::fmt::Display>(v: &Option<T>) -> String {
    v.as_ref().map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

pub fn summarize(path: &Path, recs: &[Record], tail: Option<&str>) -> Vec<String> {
    let clock = Clock::new(recs);
    let mut dec = Decoder::new(recs);
    let mut stage = 0usize;
    let mut reach = |s: &str| {
        if let Some(i) = STAGES.iter().position(|x| *x == s) {
            stage = stage.max(i + 1);
        }
    };
    let mut out = Vec::new();
    let mut meta = Vec::new();
    let mut version = String::new();
    let mut discovery: Option<DiscoveryResponse> = None;
    let mut discovery_raw = false;
    let mut opened: Vec<String> = Vec::new();
    let mut media_st: BTreeMap<u8, Media> = BTreeMap::new();
    let (mut touches, mut keys, mut relative) = (0u64, 0u64, 0u64);
    let mut sensors: BTreeMap<&str, u64> = BTreeMap::new();
    let mut focus: Vec<String> = Vec::new();
    let mut bye: Vec<String> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut tls_line = None;
    let mut auth = None;
    let mut unknown: BTreeMap<String, u64> = BTreeMap::new();
    let mut tls_text = Vec::new();

    for r in recs {
        match r {
            Record::Meta { text, .. } if !text.starts_with("clock ") => meta.push(text.clone()),
            Record::Log { text, .. } => {
                if text.contains(" TLS ") && text.contains("car certificate") {
                    tls_line = Some(text.split_once(": ").map(|x| x.1).unwrap_or(text).to_string());
                    reach("tls-established");
                }
                if text.starts_with("WARN") || text.starts_with("ERROR") {
                    problems.push(format!("+{:.3} {text}", clock.rel(r.time())));
                }
            }
            Record::Raw { .. } => reach("connected"),
            Record::BadFrame { t, channel, flags, error, .. } => bad.push(format!("+{:.3} ch{channel} flags {flags:#04x}: {error}", clock.rel(*t))),
            Record::Message { t, dir, channel, flags, len, body } => {
                reach("connected");
                let d = dec.describe(*dir, *channel, *flags, *len, body, false);
                if body.len() < 2 {
                    continue;
                }
                let id = u16::from_be_bytes([body[0], body[1]]);
                let p = &body[2..];
                let rel = clock.rel(*t);
                if d.lines[0].contains("UNKNOWN") || d.lines[0].contains(" message 0x") {
                    *unknown.entry(format!("{} {}", if *dir == DIR_RX { "RX" } else { "TX" }, d.lines[0].split_whitespace().take(3).collect::<Vec<_>>().join(" "))).or_default() += 1;
                }
                if *channel == 0 && flags & FLAG_CONTROL == 0 {
                    match (id, *dir) {
                        (control::VERSION_REQUEST, DIR_RX) => {
                            reach("version");
                            version.push_str(&format!("car {} ", d.lines[0].split_whitespace().nth(2).unwrap_or("?")));
                        }
                        (control::VERSION_RESPONSE, DIR_TX) => {
                            version.push_str(&format!("phone {}", d.lines[0].split_once("VERSION_RESPONSE ").map(|x| x.1).unwrap_or("?")))
                        }
                        (control::TLS_HANDSHAKE, _) => {
                            if *dir == DIR_RX && !dec.tls[0].cipher_suites.is_empty() {
                                reach("tls-client-hello");
                            }
                            tls_text.extend(d.lines[1..].iter().map(|l| format!("    {} {l}", if *dir == DIR_RX { "car:" } else { "phone:" })));
                        }
                        (control::AUTH_COMPLETE, DIR_RX) => {
                            let st = AuthComplete::decode(p).map(|a| a.status).ok();
                            auth = Some(format!("+{rel:.3} status {}", opt(&st)));
                            if st == Some(0) {
                                reach("tls-established");
                                reach("authenticated");
                            }
                        }
                        (control::DISCOVERY_RESPONSE, DIR_RX) => {
                            reach("services");
                            discovery_raw = true;
                            discovery = DiscoveryResponse::decode(p).ok();
                        }
                        (control::BYEBYE_REQUEST, _) => bye.push(format!(
                            "+{rel:.3} {} reason {}",
                            if *dir == DIR_RX { "car ends the session," } else { "phone ends the session," },
                            opt(&ByeByeRequest::decode(p).map(|b| b.reason).ok())
                        )),
                        (control::BYEBYE_RESPONSE, _) => bye.push(format!("+{rel:.3} {} confirms the end", if *dir == DIR_RX { "car" } else { "phone" })),
                        (control::AUDIO_FOCUS_NOTIFICATION | control::AUDIO_FOCUS_REQUEST | control::NAV_FOCUS_NOTIFICATION, _) => {
                            focus.push(format!("+{rel:.3} {}", d.lines[0].split_once(' ').map(|x| x.1).unwrap_or("")))
                        }
                        _ => {}
                    }
                    continue;
                }
                if flags & FLAG_CONTROL != 0 {
                    if id == control::CHANNEL_OPEN_RESPONSE && *dir == DIR_RX {
                        let st = StatusReply::decode(p).map(|s| s.status).ok();
                        if st == Some(0) {
                            reach("channels-open");
                        }
                        opened.push(format!("{channel}:{}", opt(&st)));
                    }
                    continue;
                }
                let kind = dec.kinds.get(channel).copied();
                match kind {
                    Some(Kind::Video) | Some(Kind::Audio(_)) => {
                        let m = media_st.entry(*channel).or_default();
                        match (id, *dir) {
                            (media::CONFIG, DIR_RX) => {
                                let c = MediaConfig::decode(p).ok();
                                if c.as_ref().is_some_and(|c| c.status == MEDIA_CONFIG_READY) && kind == Some(Kind::Video) {
                                    reach("video-ready");
                                }
                                m.ready = Some(format!("{:?}", c));
                            }
                            (media::DATA, DIR_TX) => {
                                m.sent += 1;
                                m.first.get_or_insert(*t);
                                m.last = Some(*t);
                                if kind == Some(Kind::Video) {
                                    reach("video-sent");
                                }
                            }
                            (media::ACK, DIR_RX) => {
                                m.acks += 1;
                                if kind == Some(Kind::Video) {
                                    reach("video-acknowledged");
                                }
                            }
                            (media::VIDEO_FOCUS_REQUEST | media::VIDEO_FOCUS_NOTIFICATION, _) => {
                                focus.push(format!("+{rel:.3} {} {}", if *dir == DIR_RX { "car" } else { "phone" }, d.lines[0].split_once(' ').map(|x| x.1).unwrap_or("")))
                            }
                            _ => {}
                        }
                    }
                    Some(Kind::Input) if id == input::REPORT && *dir == DIR_RX => {
                        reach("car-input");
                        if let Ok(rep) = InputReport::decode(p) {
                            touches += rep.touch.is_some() as u64;
                            keys += rep.keys.map(|k| k.keys.len() as u64).unwrap_or(0);
                            relative += rep.relative.is_some() as u64;
                        }
                    }
                    Some(Kind::Sensors) if id == sensor::BATCH && *dir == DIR_RX => {
                        if let Ok(b) = SensorBatch::decode(p) {
                            for (n, c) in [
                                ("location", b.location.len()),
                                ("speed", b.speed.len()),
                                ("parking-brake", b.parking_brake.len()),
                                ("gear", b.gear.len()),
                                ("night-mode", b.night_mode.len()),
                                ("driving-status", b.driving_status.len()),
                                ("fuel", b.fuel.len()),
                                ("light", b.light.len()),
                                ("accelerometer", b.accelerometer.len()),
                                ("gyroscope", b.gyroscope.len()),
                                ("compass", b.compass.len()),
                                ("dead-reckoning", b.dead_reckoning.len()),
                                ("satellites", b.satellites.len()),
                                ("odometer", b.odometer.len()),
                                ("environment", b.environment.len()),
                            ] {
                                if c > 0 {
                                    *sensors.entry(n).or_default() += c as u64;
                                }
                            }
                        } else {
                            *sensors.entry("other").or_default() += 1;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (first, last) = (recs.first().map(|r| r.time()).unwrap_or(0), recs.last().map(|r| r.time()).unwrap_or(0));
    out.push(format!(
        "connection {name}: start {}, {:.1} s, {} records{}",
        clock.local(first),
        (last - first) as f64 / 1e9,
        recs.len(),
        tail.map(|t| format!(", end of file: {t}")).unwrap_or_default()
    ));
    out.push(format!(
        "  reached: {} ({} of {})",
        if stage == 0 { "nothing" } else { STAGES[stage - 1] },
        stage,
        STAGES.len()
    ));
    for m in &meta {
        out.push(format!("  meta: {m}"));
    }
    if !version.is_empty() {
        out.push(format!("  protocol version: {version}"));
    }
    let t = &dec.tls;
    if !t[0].cipher_suites.is_empty() {
        out.push(format!(
            "  tls offered by the car ({}): {}",
            t[0].cipher_suites.len(),
            t[0].cipher_suites.iter().map(|c| cipher_name(*c)).collect::<Vec<_>>().join(" ")
        ));
    }
    if let Some((v, c)) = t[1].chosen {
        out.push(format!("  tls chosen by the phone: {v:#06x} {}", cipher_name(c)));
    }
    if let Some(l) = &tls_line {
        out.push(format!("  tls: {l}"));
    }
    for (i, c) in t[0].certificates.iter().enumerate() {
        out.push(format!("  car certificate [{i}]: {}", c.join("; ")));
    }
    for (who, s) in [("car", &t[0]), ("phone", &t[1])] {
        for (lvl, d) in &s.alerts {
            out.push(format!("  tls alert from the {who}: {} {} ({d})", if *lvl == 2 { "fatal" } else { "warning" }, alert_name(*d)));
        }
    }
    if let Some(a) = &auth {
        out.push(format!("  auth complete: {a}"));
    }
    match &discovery {
        Some(d) => {
            let v = d.vehicle.clone().unwrap_or_default();
            let pick = |a: &Option<String>, b: &Option<String>| a.clone().or(b.clone()).unwrap_or_default();
            out.push(format!(
                "  car: make {:?} model {:?} year {:?} | head unit: make {:?} model {:?} build {:?} version {:?} | display name {:?} | driver position {}",
                pick(&v.make, &d.make),
                pick(&v.model, &d.model),
                pick(&v.year, &d.year),
                pick(&v.unit_make, &d.unit_make),
                pick(&v.unit_model, &d.unit_model),
                pick(&v.unit_build, &d.unit_build),
                pick(&v.unit_version, &d.unit_version),
                d.display_name.clone().unwrap_or_default(),
                opt(&d.driver_position)
            ));
            for s in &d.services {
                let what = if let Some(m) = &s.media_sink {
                    if !m.video_modes.is_empty() {
                        let modes: Vec<String> = m
                            .video_modes
                            .iter()
                            .map(|vm| {
                                let (w, h) = vm.resolution.and_then(linauto_protocol::ids::resolution::size).unwrap_or((0, 0));
                                format!(
                                    "{w}x{h}@{} dpi {} margins {}x{} codec {}",
                                    linauto_protocol::ids::frame_rate::fps(vm.frame_rate.unwrap_or(2)),
                                    opt(&vm.density),
                                    vm.width_margin.unwrap_or(0),
                                    vm.height_margin.unwrap_or(0),
                                    opt(&vm.codec.or(m.codec))
                                )
                            })
                            .collect();
                        format!("video {}", modes.join(", "))
                    } else {
                        let f: Vec<String> = m.audio_formats.iter().map(|f| format!("{}/{}/{}", f.sample_rate, f.bits, f.channels)).collect();
                        format!("audio stream {} codec {} {}", opt(&m.audio_stream), opt(&m.codec), f.join(","))
                    }
                } else if let Some(i) = &s.input {
                    format!("input touch {:?} touchpads {} keys {:?}", i.touchscreens.iter().map(|t| (t.width, t.height)).collect::<Vec<_>>(), i.touchpads.len(), i.keycodes)
                } else if let Some(m) = &s.media_source {
                    format!("microphone {:?}", m.audio_format.as_ref().map(|f| (f.sample_rate, f.bits, f.channels)))
                } else if let Some(se) = &s.sensors {
                    format!("sensors {:?}", se.sensors.iter().map(|x| x.sensor_type).collect::<Vec<_>>())
                } else if s.bluetooth.is_some() {
                    "bluetooth".into()
                } else {
                    dec.kinds.get(&(s.id as u8)).map(|k| k.label()).unwrap_or_else(|| "?".into())
                };
                out.push(format!("  service ch{}: {what}", s.id));
            }
        }
        None if discovery_raw => {
            out.push("  services (response not decodable with the schema, see dump):".into());
            for (c, k) in &dec.kinds {
                out.push(format!("  service ch{c}: {}", k.label()));
            }
        }
        None => {}
    }
    if !opened.is_empty() {
        out.push(format!("  channels opened (channel:status): {}", opened.join(" ")));
    }
    for (c, m) in &media_st {
        let label = dec.kinds.get(c).map(|k| k.label()).unwrap_or_default();
        let span = match (m.first, m.last) {
            (Some(a), Some(b)) => format!(" over {:.1} s from +{:.3}", (b - a) as f64 / 1e9, clock.rel(a)),
            _ => String::new(),
        };
        out.push(format!("  ch{c} {label}: config {}, sent {}{span}, acknowledged {}", m.ready.as_deref().unwrap_or("-"), m.sent, m.acks));
    }
    if touches + keys + relative > 0 {
        out.push(format!("  car input: {touches} touch reports, {keys} keys, {relative} relative"));
    }
    if !sensors.is_empty() {
        out.push(format!("  sensor samples: {}", sensors.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")));
    }
    for f in focus.iter().take(12) {
        out.push(format!("  focus: {f}"));
    }
    if focus.len() > 12 {
        out.push(format!("  focus: ... {} more", focus.len() - 12));
    }
    for (k, v) in &unknown {
        out.push(format!("  not interpreted: {k} x{v}"));
    }
    for b in &bye {
        out.push(format!("  end: {b}"));
    }
    for b in &bad {
        out.push(format!("  bad frame: {b}"));
    }
    let skip = problems.len().saturating_sub(8);
    for p in &problems[skip..] {
        out.push(format!("  problem: {p}"));
    }
    if !tls_text.is_empty() && stage < 5 {
        out.push("  tls handshake:".into());
        out.extend(tls_text);
    }
    out
}
