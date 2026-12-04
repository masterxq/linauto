//! Names and contents of recorded messages.

use std::collections::BTreeMap;
use std::fmt::Debug;

use linauto_capture::format::{DIR_RX, Record};
use linauto_protocol::ids::{control, input, media, sensor};
use linauto_protocol::messages::*;

use crate::tlsrec::TlsStream;
use crate::wire::{self, Value};

const FLAG_CONTROL: u8 = 0x04;
const FLAG_ENCRYPTED: u8 = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Video,
    /// Audio sink with its stream type.
    Audio(i64),
    Microphone,
    Input,
    Sensors,
    Bluetooth,
    Other(&'static str),
}

impl Kind {
    pub fn label(&self) -> String {
        match self {
            Kind::Video => "video".into(),
            Kind::Audio(s) => format!(
                "audio-{}",
                match s {
                    1 => "guidance",
                    2 => "system",
                    3 => "media",
                    4 => "telephony",
                    _ => "?",
                }
            ),
            Kind::Microphone => "microphone".into(),
            Kind::Input => "input".into(),
            Kind::Sensors => "sensors".into(),
            Kind::Bluetooth => "bluetooth".into(),
            Kind::Other(n) => (*n).into(),
        }
    }

    fn media_sink(&self) -> bool {
        matches!(self, Kind::Video | Kind::Audio(_))
    }
}

fn sub(v: &[(u32, Value)], field: u32) -> Option<Vec<(u32, Value)>> {
    v.iter().find_map(|(f, x)| match x {
        Value::Bytes(b) if *f == field => wire::fields(b),
        _ => None,
    })
}

/// Channel kinds from the payload of a discovery response, read without
/// the schema so that unknown services are named by their field number.
pub fn channel_kinds(payload: &[u8]) -> BTreeMap<u8, Kind> {
    let mut out = BTreeMap::new();
    let Some(top) = wire::fields(payload) else { return out };
    for (f, v) in &top {
        let (1, Value::Bytes(entry)) = (f, v) else { continue };
        let Some(e) = wire::fields(entry) else { continue };
        let Some(id) = e.iter().find_map(|(f, v)| match v {
            Value::Varint(x) if *f == 1 => Some(*x as u8),
            _ => None,
        }) else {
            continue;
        };
        let field = e.iter().map(|(f, _)| *f).find(|f| *f != 1).unwrap_or(0);
        let kind = match field {
            2 => Kind::Sensors,
            3 => {
                let s = sub(&e, 3).unwrap_or_default();
                if s.iter().any(|(f, _)| *f == 4) {
                    Kind::Video
                } else {
                    let st = s.iter().find_map(|(f, v)| match v {
                        Value::Varint(x) if *f == 2 => Some(*x as i64),
                        _ => None,
                    });
                    Kind::Audio(st.unwrap_or(0))
                }
            }
            4 => Kind::Input,
            5 => Kind::Microphone,
            6 => Kind::Bluetooth,
            7 => Kind::Other("radio"),
            8 => Kind::Other("navigation-status"),
            9 => Kind::Other("playback-status"),
            10 => Kind::Other("phone-status"),
            11 => Kind::Other("media-browser"),
            12 => Kind::Other("vendor-extension"),
            13 => Kind::Other("notification"),
            14 => Kind::Other("wifi-projection"),
            _ => Kind::Other("unknown-service"),
        };
        out.insert(id, kind);
    }
    out
}

pub struct Described {
    pub lines: Vec<String>,
    /// Media data or an acknowledgement of it.
    pub media: bool,
}

pub struct Decoder {
    pub kinds: BTreeMap<u8, Kind>,
    pub tls: [TlsStream; 2],
}

/// Decodes with the schema; unknown fields are shown in wire form.
fn known<M: prost::Message + Default + Debug>(payload: &[u8], wire_all: bool) -> Option<String> {
    let m = M::decode(payload).ok()?;
    let mut s = format!("{m:?}");
    if wire_all || m.encoded_len() != payload.len() {
        s.push_str(&format!(" | wire: {}", wire::line(payload)));
    }
    Some(s)
}

fn nal_type(data: &[u8]) -> Option<u8> {
    let p = data.windows(4).position(|w| w == [0, 0, 0, 1]).map(|p| p + 4).or_else(|| data.windows(3).position(|w| w == [0, 0, 1]).map(|p| p + 3))?;
    data.get(p).map(|b| b & 0x1f)
}

impl Decoder {
    pub fn new(recs: &[Record]) -> Self {
        let kinds = recs
            .iter()
            .find_map(|r| match r {
                Record::Message { dir: DIR_RX, channel: 0, flags, body, .. }
                    if flags & FLAG_CONTROL == 0 && body.len() >= 2 && u16::from_be_bytes([body[0], body[1]]) == control::DISCOVERY_RESPONSE =>
                {
                    Some(channel_kinds(&body[2..]))
                }
                _ => None,
            })
            .unwrap_or_default();
        Decoder { kinds, tls: Default::default() }
    }

    pub fn describe(&mut self, dir: u8, channel: u8, flags: u8, len: u32, body: &[u8], wire_all: bool) -> Described {
        let kind = self.kinds.get(&channel).copied();
        let chan = match kind {
            Some(k) => format!("ch{channel}[{}]", k.label()),
            None => format!("ch{channel}"),
        };
        let clear = if flags & FLAG_ENCRYPTED == 0 { " (clear)" } else { "" };
        if body.len() < 2 {
            return Described { lines: vec![format!("{chan} message shorter than its id: {}", wire::hex(body, 16))], media: false };
        }
        let id = u16::from_be_bytes([body[0], body[1]]);
        let p = &body[2..];
        let mut media = false;
        let mut extra = Vec::new();
        let generic = |name: &str| format!("{name} {}", wire::line(p));
        let text = if flags & FLAG_CONTROL != 0 && channel != 0 {
            match id {
                control::CHANNEL_OPEN_REQUEST => format!("CHANNEL_OPEN_REQUEST {}", known::<ChannelOpenRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::CHANNEL_OPEN_RESPONSE => format!("CHANNEL_OPEN_RESPONSE {}", known::<StatusReply>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::CHANNEL_CLOSE => generic("CHANNEL_CLOSE"),
                _ => generic(&format!("channel control {id:#06x}")),
            }
        } else if channel == 0 {
            match id {
                control::VERSION_REQUEST | control::VERSION_RESPONSE if p.len() >= 4 => {
                    let (a, b) = (u16::from_be_bytes([p[0], p[1]]), u16::from_be_bytes([p[2], p[3]]));
                    let st = p.get(4..6).map(|s| format!(" status {}", i16::from_be_bytes([s[0], s[1]]))).unwrap_or_default();
                    let name = if id == control::VERSION_REQUEST { "VERSION_REQUEST" } else { "VERSION_RESPONSE" };
                    format!("{name} {a}.{b}{st}")
                }
                control::TLS_HANDSHAKE => {
                    extra = self.tls[(dir & 1) as usize].feed(p);
                    format!("TLS_HANDSHAKE {} bytes", p.len())
                }
                control::AUTH_COMPLETE => format!("AUTH_COMPLETE {}", known::<AuthComplete>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::DISCOVERY_REQUEST => format!("DISCOVERY_REQUEST {}", known::<DiscoveryRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::DISCOVERY_RESPONSE => {
                    if let Ok(m) = <DiscoveryResponse as prost::Message>::decode(p) {
                        extra.extend(format!("{m:#?}").lines().map(String::from));
                    }
                    extra.push("wire:".into());
                    let mut w = Vec::new();
                    wire::dump(p, 1, &mut w);
                    extra.extend(w);
                    format!("DISCOVERY_RESPONSE {} bytes", p.len())
                }
                control::PING_REQUEST => format!("PING_REQUEST {}", known::<PingRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::PING_RESPONSE => format!("PING_RESPONSE {}", known::<PingResponse>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::NAV_FOCUS_REQUEST => format!("NAV_FOCUS_REQUEST {}", known::<NavFocus>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::NAV_FOCUS_NOTIFICATION => format!("NAV_FOCUS_NOTIFICATION {}", known::<NavFocus>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::BYEBYE_REQUEST => format!("BYEBYE_REQUEST {}", known::<ByeByeRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::BYEBYE_RESPONSE => generic("BYEBYE_RESPONSE"),
                control::VOICE_SESSION => generic("VOICE_SESSION"),
                control::AUDIO_FOCUS_REQUEST => format!("AUDIO_FOCUS_REQUEST {}", known::<AudioFocusRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                control::AUDIO_FOCUS_NOTIFICATION => {
                    format!("AUDIO_FOCUS_NOTIFICATION {}", known::<AudioFocusNotification>(p, wire_all).unwrap_or_else(|| wire::line(p)))
                }
                control::BATTERY_STATUS => generic("BATTERY_STATUS"),
                control::CALL_AVAILABILITY => generic("CALL_AVAILABILITY"),
                _ => generic(&format!("UNKNOWN control {id:#06x}")),
            }
        } else {
            match kind {
                Some(k) if k.media_sink() || k == Kind::Microphone => match id {
                    media::DATA => {
                        media = true;
                        let ts = p.get(..8).map(|t| u64::from_be_bytes(t.try_into().unwrap())).unwrap_or(0);
                        let nal = if k == Kind::Video { nal_type(&p[8.min(p.len())..]).map(|n| format!(" nal {n}")).unwrap_or_default() } else { String::new() };
                        format!("DATA ts={ts} len={}{nal}", (len as usize).saturating_sub(10))
                    }
                    media::CODEC_CONFIG => format!("CODEC_CONFIG {} bytes: {}", p.len(), wire::hex(p, 48)),
                    media::SETUP => format!("SETUP {}", known::<MediaSetup>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::START => format!("START {}", known::<MediaStart>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::STOP => generic("STOP"),
                    media::CONFIG => format!("CONFIG {}", known::<MediaConfig>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::ACK => {
                        media = true;
                        format!("ACK {}", known::<MediaAck>(p, wire_all).unwrap_or_else(|| wire::line(p)))
                    }
                    media::MIC_REQUEST if dir == DIR_RX => format!("MIC_RESPONSE(as 0x8005) {}", known::<MicResponse>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::MIC_REQUEST => format!("MIC_REQUEST {}", known::<MicRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::MIC_RESPONSE => format!("MIC_RESPONSE {}", known::<MicResponse>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::VIDEO_FOCUS_REQUEST => format!("VIDEO_FOCUS_REQUEST {}", known::<VideoFocusRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    media::VIDEO_FOCUS_NOTIFICATION => {
                        format!("VIDEO_FOCUS_NOTIFICATION {}", known::<VideoFocusNotification>(p, wire_all).unwrap_or_else(|| wire::line(p)))
                    }
                    media::UI_CONFIG_REQUEST => generic("UI_CONFIG_REQUEST"),
                    media::UI_CONFIG_REPLY => generic("UI_CONFIG_REPLY"),
                    media::AUDIO_UNDERFLOW => generic("AUDIO_UNDERFLOW"),
                    _ => generic(&format!("UNKNOWN media {id:#06x}")),
                },
                Some(Kind::Input) => match id {
                    input::REPORT => format!("INPUT {}", known::<InputReport>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    input::KEY_BINDING_REQUEST => format!("KEY_BINDING_REQUEST {}", known::<KeyBindingRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    input::KEY_BINDING_RESPONSE => format!("KEY_BINDING_RESPONSE {}", known::<StatusReply>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    input::FEEDBACK => generic("INPUT_FEEDBACK"),
                    _ => generic(&format!("UNKNOWN input {id:#06x}")),
                },
                Some(Kind::Sensors) => match id {
                    sensor::REQUEST => format!("SENSOR_REQUEST {}", known::<SensorRequest>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    sensor::RESPONSE => format!("SENSOR_RESPONSE {}", known::<StatusReply>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    sensor::BATCH => format!("SENSOR_BATCH {}", known::<SensorBatch>(p, wire_all).unwrap_or_else(|| wire::line(p))),
                    sensor::ERROR => generic("SENSOR_ERROR"),
                    _ => generic(&format!("UNKNOWN sensor {id:#06x}")),
                },
                _ => generic(&format!("message {id:#06x}")),
            }
        };
        let mut lines = vec![format!("{chan} {text}{clear}")];
        lines.extend(extra);
        Described { lines, media }
    }
}
