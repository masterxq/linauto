//! Phone side of a connection, without I/O.
//!
//! Feed transport bytes with [`PhoneSession::feed`], write the bytes from
//! [`PhoneSession::take_output`] to the transport and react to the returned
//! [`Event`]s. Channel control, media setup, key binding and sensor
//! subscription are handled here; what to render, play or record is up to
//! the caller.

use prost::Message as _;

use crate::ids::{self, bluetooth, codec, control, input, media, navigation, phone_status, sensor, sensor_type};
use crate::link::{Link, LinkEvent, Message, Role, Tap};
use crate::messages::*;
use crate::tls::{TlsConfig, TlsInfo};
use crate::Error;

#[derive(Clone)]
pub struct PhoneConfig {
    pub tls: TlsConfig,
    pub device_name: String,
    pub label: String,
    /// Protocol version reported to the car.
    pub version: (u16, u16),
    /// Sensors requested when the sensor channel is open; others follow with
    /// [`PhoneSession::request_sensor`].
    pub sensors: Vec<i32>,
    /// Sensor types requested although the car does not list them, to find
    /// out what it answers. The answers and the data are logged.
    pub probe_sensors: Vec<i32>,
}

impl PhoneConfig {
    pub fn new(tls: TlsConfig) -> Self {
        Self {
            tls,
            device_name: "Linux phone".into(),
            label: "Linux phone".into(),
            version: (1, 7),
            sensors: vec![
                sensor_type::DRIVING_STATUS,
                sensor_type::NIGHT_MODE,
                sensor_type::LOCATION,
                sensor_type::FUEL,
            ],
            probe_sensors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    WaitVersion,
    Handshake,
    WaitAuth,
    WaitDiscovery,
    Running,
    Closing,
    Closed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarInfo {
    pub make: String,
    pub model: String,
    pub year: String,
    pub unit_make: String,
    pub unit_model: String,
    pub unit_version: String,
    pub display_name: String,
    /// Identifier the car gives itself; empty if it sends none.
    pub vehicle_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoModeInfo {
    /// Index used in the media start message.
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub width_margin: u32,
    pub height_margin: u32,
    pub density: u32,
    pub codec: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoService {
    pub channel: u8,
    pub modes: Vec<VideoModeInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub rate: u32,
    pub bits: u32,
    pub channels: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioService {
    pub channel: u8,
    /// See [`ids::audio_stream`].
    pub stream: i32,
    pub format: PcmFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicService {
    pub channel: u8,
    pub format: PcmFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputInfo {
    pub channel: u8,
    pub keycodes: Vec<i32>,
    pub touchscreen: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SensorInfo {
    pub channel: u8,
    pub types: Vec<i32>,
    /// What the position is made from, see [`ids::location_source`]; 0 if
    /// the car does not say.
    pub location_source: u32,
    /// What the car runs on, see [`ids::fuel_type`]; empty if it does not
    /// say. May contain numbers without a name.
    pub fuel_types: Vec<i32>,
    /// Charging inlets, see [`ids::ev_connector`]; the same holds.
    pub ev_connectors: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationInfo {
    pub channel: u8,
    /// Shortest time between two messages.
    pub min_interval_ms: u32,
    /// See [`ids::cluster_type`].
    pub cluster_type: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothInfo {
    pub channel: u8,
    pub address: String,
    pub pairing_methods: Vec<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarServices {
    pub video: Option<VideoService>,
    pub audio: Vec<AudioService>,
    pub microphone: Option<MicService>,
    pub input: Option<InputInfo>,
    pub sensors: Option<SensorInfo>,
    pub bluetooth: Option<BluetoothInfo>,
    pub navigation: Option<NavigationInfo>,
    /// Channel for the calls of the phone.
    pub phone_status: Option<u8>,
    /// Services that are not used, by channel and name.
    pub other: Vec<(u8, &'static str)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    pub id: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    /// `action` see [`ids::touch_action`]; `index` selects the pointer the
    /// action applies to for pointer down/up.
    Touch { action: i32, index: u32, pointers: Vec<Pointer> },
    Key { code: u32, down: bool, long_press: bool },
    Relative { code: u32, delta: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SensorEvent {
    NightMode(bool),
    DrivingStatus(i32),
    Location { latitude_e7: i32, longitude_e7: i32, accuracy_e3: Option<u32>, altitude_e2: Option<i32>, speed_e3: Option<i32>, bearing_e6: Option<i32> },
    Speed { speed_e3: i32 },
    Gear(i32),
    ParkingBrake(bool),
    /// Fuel or charge in percent and the range in kilometres.
    Fuel { level: Option<i32>, range: Option<i32>, low: Option<bool> },
    Compass { bearing_e6: i32, pitch_e6: Option<i32>, roll_e6: Option<i32> },
    /// Kilometres in tenths.
    Odometer { total_e1: i32, trip_e1: Option<i32> },
    /// Degrees Celsius in thousandths.
    Temperature { celsius_e3: i32 },
    /// Steering angle in 0.1 degrees, wheel speeds in mm/s.
    DeadReckoning { steering_angle_e1: Option<i32>, wheel_speed_e3: Vec<i32> },
    /// See [`ids::head_light`] and [`ids::turn_indicator`].
    Light { head_light: Option<i32>, turn_indicator: Option<i32>, hazard: Option<bool> },
    /// 1e-3 m/s2.
    Acceleration(AxesSample),
    /// 1e-3 rad/s.
    Rotation(AxesSample),
    Satellites { in_use: i32, in_view: Option<i32> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Secure(TlsInfo),
    Discovered { car: CarInfo, services: CarServices, ping: Option<(u32, u32)> },
    ChannelOpened { channel: u8, status: i32 },
    /// A media channel (video or audio sink) accepted the setup.
    MediaReady { channel: u8, max_unacked: u32, config_indices: Vec<u32> },
    MediaAcked { channel: u8 },
    VideoFocus { channel: u8, mode: i32, unsolicited: bool },
    AudioFocus { state: i32, unsolicited: bool },
    /// The car answered a ping of the phone (time stamp of the request).
    PingAnswered { timestamp: i64 },
    NavFocus(i32),
    KeysBound { status: i32 },
    MicResponse { status: i32 },
    MicData { timestamp: u64, data: Vec<u8> },
    Input(InputEvent),
    Sensor(SensorEvent),
    /// The car answered the request of a sensor.
    SensorAnswered { sensor_type: i32, status: i32 },
    /// The car reports the state of a sensor, see [`ids::sensor_error`].
    SensorFailed { sensor_type: i32, error: i32 },
    /// The car wants navigation messages (again), or none for now.
    NavigationWanted(bool),
    /// A key of the car for the call it shows, see [`ids::cluster_key`].
    CallKey(i32),
    /// Answer of the car to [`PhoneSession::bluetooth_pair`].
    BluetoothPairing { status: i32, already_paired: bool },
    /// Number, passkey or PIN the car shows for the pairing.
    BluetoothAuthData(String),
    /// The car ended the session; the response has been queued.
    CarClosed { reason: i32 },
    /// Our bye-bye request was answered.
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    Audio,
    Microphone,
    Input,
    Sensors,
    Bluetooth,
    Navigation,
    PhoneStatus,
    Other,
}

#[derive(Debug, Clone)]
struct MediaOut {
    codec: i32,
    ready: bool,
    max_unacked: u32,
    unacked: u32,
    session: i32,
    started: bool,
}

#[derive(Debug, Clone)]
struct Channel {
    kind: Kind,
    open: bool,
    media: Option<MediaOut>,
}

pub struct PhoneSession {
    cfg: PhoneConfig,
    link: Link,
    state: State,
    channels: Vec<Option<Channel>>,
    services: CarServices,
    next_session: i32,
    mic_session: i32,
    /// Sensor types of the requests the car has not answered yet, in order.
    sensor_requests: std::collections::VecDeque<i32>,
    /// Sensor types requested so far.
    sensors_requested: Vec<i32>,
    /// Logged batches of sensors the car does not list.
    probe_batches: u32,
}

impl PhoneSession {
    pub fn new(cfg: PhoneConfig) -> Result<Self, Error> {
        let link = Link::new(Role::Phone, &cfg.tls)?;
        Ok(Self {
            cfg,
            link,
            state: State::WaitVersion,
            channels: vec![None; 256],
            services: CarServices::default(),
            next_session: 1,
            mic_session: 0,
            sensor_requests: Default::default(),
            sensors_requested: Vec::new(),
            probe_batches: 0,
        })
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn services(&self) -> &CarServices {
        &self.services
    }

    pub fn take_output(&mut self) -> Vec<u8> {
        self.link.take_output()
    }

    /// Reports every message of the connection to `tap`, see [`Tap`].
    pub fn set_tap(&mut self, tap: Box<dyn Tap>) {
        self.link.set_tap(tap);
    }

    pub fn has_output(&self) -> bool {
        self.link.has_output()
    }

    pub fn feed(&mut self, data: &[u8]) -> Result<Vec<Event>, Error> {
        let mut events = Vec::new();
        for ev in self.link.feed(data)? {
            match ev {
                LinkEvent::Secure(info) => {
                    if self.state == State::Handshake {
                        self.state = State::WaitAuth;
                    }
                    events.push(Event::Secure(info));
                }
                LinkEvent::Message(m) => {
                    let (channel, id) = (m.channel, m.id);
                    match self.handle(m, &mut events) {
                        Ok(()) => {}
                        // A message that does not decode is dropped once the
                        // session runs; before that the session cannot go on.
                        Err(Error::Decode(e)) if self.state == State::Running => {
                            log::warn!("channel {channel}: message {id:#06x} dropped: {e}");
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        Ok(events)
    }

    fn send<M: prost::Message>(&mut self, channel: u8, id: u16, msg: &M) -> Result<(), Error> {
        self.link.send(channel, false, id, &msg.encode_to_vec())
    }

    fn handle(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        if m.channel == 0 {
            return self.handle_control(m, ev);
        }
        if m.control {
            if m.id == control::CHANNEL_OPEN_RESPONSE {
                let r: StatusReply = decode(&m.payload)?;
                self.on_channel_opened(m.channel, r.status, ev)?;
            } else if m.id == control::CHANNEL_CLOSE {
                if let Some(c) = self.channels[m.channel as usize].as_mut() {
                    c.open = false;
                }
            } else {
                log::debug!("channel {}: unhandled control message {:#06x}", m.channel, m.id);
            }
            return Ok(());
        }
        let Some(kind) = self.channels[m.channel as usize].as_ref().map(|c| c.kind) else {
            log::debug!("message {:#06x} on unknown channel {}", m.id, m.channel);
            return Ok(());
        };
        match kind {
            Kind::Video | Kind::Audio => self.handle_media_sink(m, ev),
            Kind::Microphone => self.handle_microphone(m, ev),
            Kind::Input => self.handle_input(m, ev),
            Kind::Sensors => self.handle_sensor(m, ev),
            Kind::Bluetooth => self.handle_bluetooth(m, ev),
            Kind::Navigation => self.handle_navigation(m, ev),
            Kind::PhoneStatus => self.handle_phone_status(m, ev),
            Kind::Other => {
                log::debug!("channel {}: unhandled message {:#06x} ({} bytes)", m.channel, m.id, m.payload.len());
                Ok(())
            }
        }
    }

    fn handle_control(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            control::VERSION_REQUEST => {
                if m.payload.len() < 4 {
                    return Err(Error::Decode("short version request".into()));
                }
                let major = u16::from_be_bytes([m.payload[0], m.payload[1]]);
                let minor = u16::from_be_bytes([m.payload[2], m.payload[3]]);
                // Phones answer a newer request with a version of the requested generation (a request for
                // 5.1 is answered with 6.1, for 1.6 with 1.7); the messages used here are the same in all of
                // them. Only an older major version than ours is refused.
                let (our_major, our_minor) = match self.cfg.version {
                    (ours, _) if major > ours => (major, minor),
                    v => v,
                };
                let status: i16 = if major == our_major { 0 } else { ids::status::NO_COMPATIBLE_VERSION as i16 };
                log::info!("car protocol version {major}.{minor}, answering {our_major}.{our_minor} status {status}");
                let mut body = Vec::with_capacity(6);
                body.extend_from_slice(&our_major.to_be_bytes());
                body.extend_from_slice(&our_minor.to_be_bytes());
                body.extend_from_slice(&status.to_be_bytes());
                self.link.send_clear(0, false, control::VERSION_RESPONSE, &body)?;
                if status != 0 {
                    return Err(Error::Protocol(format!("incompatible protocol version {major}.{minor}")));
                }
                self.state = State::Handshake;
            }
            control::AUTH_COMPLETE => {
                let r: AuthComplete = decode(&m.payload)?;
                if r.status != ids::status::SUCCESS {
                    return Err(Error::Protocol(format!("car reported authentication status {}", r.status)));
                }
                if !self.link.secure() {
                    return Err(Error::Protocol("auth complete before TLS".into()));
                }
                let req = DiscoveryRequest {
                    label: Some(self.cfg.label.clone()),
                    device_name: Some(self.cfg.device_name.clone()),
                    ..Default::default()
                };
                self.send(0, control::DISCOVERY_REQUEST, &req)?;
                self.state = State::WaitDiscovery;
            }
            control::DISCOVERY_RESPONSE => {
                let r: DiscoveryResponse = decode(&m.payload)?;
                let (car, services, ping) = self.parse_discovery(r);
                self.services = services.clone();
                self.state = State::Running;
                ev.push(Event::Discovered { car, services, ping });
            }
            control::PING_REQUEST => {
                let r: PingRequest = decode(&m.payload)?;
                self.send(0, control::PING_RESPONSE, &PingResponse { timestamp: r.timestamp, data: None })?;
            }
            control::PING_RESPONSE => {
                let r: PingResponse = decode(&m.payload)?;
                ev.push(Event::PingAnswered { timestamp: r.timestamp });
            }
            control::AUDIO_FOCUS_NOTIFICATION => {
                let r: AudioFocusNotification = decode(&m.payload)?;
                ev.push(Event::AudioFocus { state: r.state, unsolicited: r.unsolicited.unwrap_or(false) });
            }
            control::NAV_FOCUS_NOTIFICATION => {
                let r: NavFocus = decode(&m.payload)?;
                ev.push(Event::NavFocus(r.focus.unwrap_or(0)));
            }
            control::BYEBYE_REQUEST => {
                let r: ByeByeRequest = decode(&m.payload)?;
                self.send(0, control::BYEBYE_RESPONSE, &Empty {})?;
                self.state = State::Closed;
                ev.push(Event::CarClosed { reason: r.reason });
            }
            control::BYEBYE_RESPONSE => {
                self.state = State::Closed;
                ev.push(Event::Closed);
            }
            other => log::debug!("control: unhandled message {other} ({} bytes)", m.payload.len()),
        }
        Ok(())
    }

    fn parse_discovery(&mut self, r: DiscoveryResponse) -> (CarInfo, CarServices, Option<(u32, u32)>) {
        let v = r.vehicle.clone().unwrap_or_default();
        let pick = |a: Option<String>, b: Option<String>| a.or(b).unwrap_or_default();
        let car = CarInfo {
            make: pick(v.make, r.make),
            model: pick(v.model, r.model),
            year: pick(v.year, r.year),
            unit_make: pick(v.unit_make, r.unit_make),
            unit_model: pick(v.unit_model, r.unit_model),
            unit_version: pick(v.unit_version, r.unit_version),
            display_name: r.display_name.unwrap_or_default(),
            vehicle_id: pick(v.vehicle_id, r.vehicle_id),
        };
        let ping = r.connection.and_then(|c| c.ping).map(|p| (p.interval_ms.unwrap_or(1000), p.timeout_ms.unwrap_or(3000)));
        let mut s = CarServices::default();
        for e in r.services {
            let Ok(channel) = u8::try_from(e.id) else {
                log::warn!("service id {} out of range", e.id);
                continue;
            };
            if channel == 0 {
                continue;
            }
            let kind = if let Some(sink) = e.media_sink {
                if !sink.video_modes.is_empty() {
                    let modes = sink
                        .video_modes
                        .iter()
                        .enumerate()
                        .filter_map(|(i, vm)| {
                            let (w, h) = ids::resolution::size(vm.resolution?)?;
                            Some(VideoModeInfo {
                                index: i as u32,
                                width: w,
                                height: h,
                                fps: ids::frame_rate::fps(vm.frame_rate.unwrap_or(ids::frame_rate::FPS_30)),
                                width_margin: vm.width_margin.unwrap_or(0),
                                height_margin: vm.height_margin.unwrap_or(0),
                                density: vm.density.unwrap_or(160),
                                codec: vm.codec.or(sink.codec).unwrap_or(codec::VIDEO_H264_BP),
                            })
                        })
                        .collect();
                    if s.video.is_none() {
                        s.video = Some(VideoService { channel, modes });
                        Kind::Video
                    } else {
                        s.other.push((channel, "secondary video"));
                        Kind::Other
                    }
                } else if let Some(f) = sink.audio_formats.first() {
                    s.audio.push(AudioService {
                        channel,
                        stream: sink.audio_stream.unwrap_or(0),
                        format: PcmFormat { rate: f.sample_rate, bits: f.bits, channels: f.channels },
                    });
                    Kind::Audio
                } else {
                    s.other.push((channel, "media sink without configuration"));
                    Kind::Other
                }
            } else if let Some(src) = e.media_source {
                let f = src.audio_format.unwrap_or(AudioFormat { sample_rate: 16000, bits: 16, channels: 1 });
                s.microphone = Some(MicService { channel, format: PcmFormat { rate: f.sample_rate, bits: f.bits, channels: f.channels } });
                Kind::Microphone
            } else if let Some(inp) = e.input {
                let touchscreen = inp.touchscreens.first().map(|t| (t.width.max(0) as u32, t.height.max(0) as u32));
                s.input = Some(InputInfo { channel, keycodes: inp.keycodes, touchscreen });
                Kind::Input
            } else if let Some(sen) = e.sensors {
                s.sensors = Some(SensorInfo {
                    channel,
                    types: sen.sensors.iter().map(|x| x.sensor_type).collect(),
                    location_source: sen.location_source.unwrap_or(0),
                    fuel_types: sen.fuel_types,
                    ev_connectors: sen.ev_connectors,
                });
                Kind::Sensors
            } else if let Some(bt) = e.bluetooth {
                s.bluetooth = Some(BluetoothInfo {
                    channel,
                    address: bt.car_address.unwrap_or_default(),
                    pairing_methods: bt.pairing_methods,
                });
                Kind::Bluetooth
            } else if let Some(nav) = e.navigation_status {
                s.navigation = Some(NavigationInfo {
                    channel,
                    min_interval_ms: nav.min_interval_ms.unwrap_or(0).max(0) as u32,
                    cluster_type: nav.cluster_type.unwrap_or(ids::cluster_type::ENUM),
                });
                Kind::Navigation
            } else if e.phone_status.is_some() {
                s.phone_status = Some(channel);
                Kind::PhoneStatus
            } else {
                let name = if e.playback_status.is_some() {
                    "playback status"
                } else if e.media_browser.is_some() {
                    "media browser"
                } else if e.notification.is_some() {
                    "notification"
                } else if e.radio.is_some() {
                    "radio"
                } else if e.vendor_extension.is_some() {
                    "vendor extension"
                } else if e.wifi_projection.is_some() {
                    "wifi projection"
                } else {
                    "unknown"
                };
                s.other.push((channel, name));
                Kind::Other
            };
            let media = match kind {
                Kind::Video => Some(codec::VIDEO_H264_BP),
                Kind::Audio => Some(codec::AUDIO_PCM),
                _ => None,
            }
            .map(|codec| MediaOut { codec, ready: false, max_unacked: 1, unacked: 0, session: 0, started: false });
            self.channels[channel as usize] = Some(Channel { kind, open: false, media });
        }
        (car, s, ping)
    }

    /// Asks the car to open a service channel.
    pub fn open_channel(&mut self, channel: u8) -> Result<(), Error> {
        if self.channels[channel as usize].is_none() {
            return Err(Error::Protocol(format!("channel {channel} not offered")));
        }
        let req = ChannelOpenRequest { priority: 0, service_id: channel as i32 };
        self.link.send(channel, true, control::CHANNEL_OPEN_REQUEST, &req.encode_to_vec())
    }

    fn on_channel_opened(&mut self, channel: u8, status: i32, ev: &mut Vec<Event>) -> Result<(), Error> {
        ev.push(Event::ChannelOpened { channel, status });
        let Some(c) = self.channels[channel as usize].as_mut() else { return Ok(()) };
        if status != ids::status::SUCCESS {
            log::warn!("channel {channel}: open refused with status {status}");
            return Ok(());
        }
        c.open = true;
        match c.kind {
            Kind::Video | Kind::Audio => {
                let codec = c.media.as_ref().map(|m| m.codec).unwrap_or(codec::AUDIO_PCM);
                self.send(channel, media::SETUP, &MediaSetup { codec })?;
            }
            Kind::Input => {
                let keycodes = self.services.input.as_ref().map(|i| i.keycodes.clone()).unwrap_or_default();
                self.send(channel, input::KEY_BINDING_REQUEST, &KeyBindingRequest { keycodes })?;
            }
            Kind::Sensors => {
                let offered = self.services.sensors.as_ref().map(|s| s.types.clone()).unwrap_or_default();
                let mut wanted: Vec<i32> = self.cfg.sensors.iter().copied().filter(|t| offered.contains(t)).collect();
                wanted.extend(self.cfg.probe_sensors.iter().copied().filter(|t| !offered.contains(t)));
                for t in wanted {
                    self.send_sensor_request(channel, t)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn send_sensor_request(&mut self, channel: u8, sensor_type: i32) -> Result<(), Error> {
        if self.sensors_requested.contains(&sensor_type) {
            return Ok(());
        }
        self.sensors_requested.push(sensor_type);
        self.sensor_requests.push_back(sensor_type);
        self.send(channel, sensor::REQUEST, &SensorRequest { sensor_type, min_period: 0 })
    }

    /// Asks the car for a sensor it offers, once per connection; the
    /// protocol knows no way to end that again. False if the car does not
    /// offer the sensor. Before the sensor channel is open the request is
    /// kept until then.
    pub fn request_sensor(&mut self, sensor_type: i32) -> Result<bool, Error> {
        let Some(s) = self.services.sensors.as_ref().filter(|s| s.types.contains(&sensor_type)) else { return Ok(false) };
        let channel = s.channel;
        if self.channels[channel as usize].as_ref().is_some_and(|c| c.open) {
            self.send_sensor_request(channel, sensor_type)?;
        } else if !self.cfg.sensors.contains(&sensor_type) {
            self.cfg.sensors.push(sensor_type);
        }
        Ok(true)
    }

    fn media(&mut self, channel: u8) -> Result<&mut MediaOut, Error> {
        self.channels[channel as usize]
            .as_mut()
            .and_then(|c| c.media.as_mut())
            .ok_or_else(|| Error::Protocol(format!("channel {channel} is not a media channel")))
    }

    fn handle_media_sink(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            media::CONFIG => {
                let r: MediaConfig = decode(&m.payload)?;
                let st = self.media(m.channel)?;
                st.ready = r.status == MEDIA_CONFIG_READY;
                st.max_unacked = r.max_unacked.unwrap_or(1).max(1);
                if st.ready {
                    ev.push(Event::MediaReady { channel: m.channel, max_unacked: st.max_unacked, config_indices: r.config_indices });
                } else {
                    log::info!("channel {}: media config status {}", m.channel, r.status);
                }
            }
            media::ACK => {
                let r: MediaAck = decode(&m.payload)?;
                let st = self.media(m.channel)?;
                st.unacked = st.unacked.saturating_sub(r.count.unwrap_or(1).max(1));
                ev.push(Event::MediaAcked { channel: m.channel });
            }
            media::VIDEO_FOCUS_NOTIFICATION => {
                let r: VideoFocusNotification = decode(&m.payload)?;
                ev.push(Event::VideoFocus {
                    channel: m.channel,
                    mode: r.mode.unwrap_or(ids::video_focus::PROJECTED),
                    unsolicited: r.unsolicited.unwrap_or(false),
                });
            }
            media::VIDEO_FOCUS_REQUEST => {
                let r: VideoFocusRequest = decode(&m.payload)?;
                let mode = r.mode.unwrap_or(ids::video_focus::PROJECTED);
                // The car asks for focus; confirm it.
                let n = VideoFocusNotification { mode: Some(mode), unsolicited: Some(false) };
                self.send(m.channel, media::VIDEO_FOCUS_NOTIFICATION, &n)?;
                ev.push(Event::VideoFocus { channel: m.channel, mode, unsolicited: false });
            }
            media::AUDIO_UNDERFLOW => log::debug!("channel {}: audio underflow reported", m.channel),
            other => log::debug!("channel {}: unhandled media message {other:#06x}", m.channel),
        }
        Ok(())
    }

    /// Starts a media stream on a ready channel.
    pub fn media_start(&mut self, channel: u8, config_index: u32) -> Result<(), Error> {
        let session = self.next_session;
        self.next_session += 1;
        let st = self.media(channel)?;
        if !st.ready {
            return Err(Error::Protocol(format!("channel {channel} not ready")));
        }
        st.session = session;
        st.started = true;
        st.unacked = 0;
        self.send(channel, media::START, &MediaStart { session_id: session, config_index })
    }

    pub fn media_stop(&mut self, channel: u8) -> Result<(), Error> {
        let st = self.media(channel)?;
        if !st.started {
            return Ok(());
        }
        st.started = false;
        self.send(channel, media::STOP, &Empty {})
    }

    pub fn media_started(&self, channel: u8) -> bool {
        self.channels[channel as usize].as_ref().and_then(|c| c.media.as_ref()).is_some_and(|m| m.started)
    }

    /// Sends codec configuration data (e.g. H.264 SPS/PPS) without timestamp.
    /// Head units acknowledge it like a media unit, so it takes a credit.
    pub fn media_codec_config(&mut self, channel: u8, data: &[u8]) -> Result<(), Error> {
        let st = self.media(channel)?;
        if !st.started || st.unacked >= st.max_unacked {
            return Err(Error::NoCredit);
        }
        st.unacked += 1;
        self.link.send(channel, false, media::CODEC_CONFIG, data)
    }

    /// Media units sent on `channel` and not acknowledged yet.
    pub fn media_unacked(&self, channel: u8) -> u32 {
        self.channels[channel as usize].as_ref().and_then(|c| c.media.as_ref()).map_or(0, |m| m.unacked)
    }

    /// Largest number of unacknowledged units the car accepts on `channel`.
    pub fn media_max_unacked(&self, channel: u8) -> u32 {
        self.channels[channel as usize].as_ref().and_then(|c| c.media.as_ref()).map_or(0, |m| m.max_unacked)
    }

    /// Forgets the units in flight: a head unit does not acknowledge what
    /// it received before it showed its own screen.
    pub fn media_reset_credit(&mut self, channel: u8) -> Result<(), Error> {
        self.media(channel)?.unacked = 0;
        Ok(())
    }

    /// Sets the channel up again; [`Event::MediaReady`] follows when the
    /// car accepts, then the stream has to be started anew.
    pub fn media_setup(&mut self, channel: u8) -> Result<(), Error> {
        let st = self.media(channel)?;
        let codec = st.codec;
        st.ready = false;
        st.started = false;
        st.unacked = 0;
        self.send(channel, media::SETUP, &MediaSetup { codec })
    }

    /// True if the car accepts another unacknowledged media unit.
    pub fn media_can_send(&self, channel: u8) -> bool {
        self.channels[channel as usize]
            .as_ref()
            .and_then(|c| c.media.as_ref())
            .is_some_and(|m| m.started && m.unacked < m.max_unacked)
    }

    /// Sends one media unit with a timestamp in microseconds.
    pub fn media_send(&mut self, channel: u8, timestamp_us: u64, data: &[u8]) -> Result<(), Error> {
        let st = self.media(channel)?;
        if !st.started || st.unacked >= st.max_unacked {
            return Err(Error::NoCredit);
        }
        st.unacked += 1;
        let mut body = Vec::with_capacity(8 + data.len());
        body.extend_from_slice(&timestamp_us.to_be_bytes());
        body.extend_from_slice(data);
        self.link.send(channel, false, media::DATA, &body)
    }

    pub fn request_audio_focus(&mut self, request: i32) -> Result<(), Error> {
        self.send(0, control::AUDIO_FOCUS_REQUEST, &AudioFocusRequest { request })
    }

    pub fn request_nav_focus(&mut self, focus: i32) -> Result<(), Error> {
        self.send(0, control::NAV_FOCUS_REQUEST, &NavFocus { focus: Some(focus) })
    }

    /// Asks the car for video focus (e.g. after the user returned to the
    /// projection).
    pub fn request_video_focus(&mut self, channel: u8, mode: i32) -> Result<(), Error> {
        self.send(channel, media::VIDEO_FOCUS_REQUEST, &VideoFocusRequest { mode: Some(mode), reason: None })
    }

    fn handle_microphone(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            // Some head units answer with the id of the request.
            media::MIC_RESPONSE | media::MIC_REQUEST => {
                let r: MicResponse = decode(&m.payload)?;
                if let Some(s) = r.session_id {
                    self.mic_session = s;
                }
                ev.push(Event::MicResponse { status: r.status });
            }
            media::DATA => {
                if m.payload.len() < 8 {
                    return Err(Error::Decode("short microphone data".into()));
                }
                let ts = u64::from_be_bytes(m.payload[..8].try_into().unwrap());
                self.send(m.channel, media::ACK, &MediaAck { session_id: self.mic_session, count: Some(1) })?;
                ev.push(Event::MicData { timestamp: ts, data: m.payload[8..].to_vec() });
            }
            media::CONFIG => {
                // Reply to a setup on the source channel; nothing to configure.
            }
            other => log::debug!("microphone: unhandled message {other:#06x}"),
        }
        Ok(())
    }

    /// Opens or closes the car microphone.
    pub fn microphone(&mut self, open: bool) -> Result<(), Error> {
        let ch = self.services.microphone.as_ref().map(|m| m.channel).ok_or(Error::Protocol("no microphone".into()))?;
        let req = MicRequest { open, noise_cancel: Some(false), echo_cancel: Some(false), max_unacked: Some(1) };
        self.send(ch, media::MIC_REQUEST, &req)
    }

    fn handle_input(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            input::REPORT => {
                let r: InputReport = decode(&m.payload)?;
                if let Some(t) = r.touch {
                    ev.push(Event::Input(InputEvent::Touch {
                        action: t.action.unwrap_or(ids::touch_action::MOVED),
                        index: t.action_index.unwrap_or(0),
                        pointers: t.pointers.iter().map(|p| Pointer { id: p.id, x: p.x, y: p.y }).collect(),
                    }));
                }
                if let Some(k) = r.keys {
                    for key in k.keys {
                        ev.push(Event::Input(InputEvent::Key { code: key.code, down: key.down, long_press: key.long_press.unwrap_or(false) }));
                    }
                }
                if let Some(rel) = r.relative {
                    for d in rel.deltas {
                        ev.push(Event::Input(InputEvent::Relative { code: d.code, delta: d.delta }));
                    }
                }
            }
            input::KEY_BINDING_RESPONSE => {
                let r: StatusReply = decode(&m.payload)?;
                ev.push(Event::KeysBound { status: r.status });
            }
            other => log::debug!("input: unhandled message {other:#06x}"),
        }
        Ok(())
    }

    /// Asks the car to pair with the Bluetooth adapter of the phone
    /// (`address` as `AA:BB:CC:DD:EE:FF`); the channel must be open.
    pub fn bluetooth_pair(&mut self, address: &str, method: i32) -> Result<(), Error> {
        let Some(channel) = self.services.bluetooth.as_ref().map(|b| b.channel) else {
            return Err(Error::Protocol("no Bluetooth service".into()));
        };
        self.send(channel, bluetooth::PAIRING_REQUEST, &BluetoothPairingRequest { phone_address: address.into(), method })
    }

    /// Tells the car that the phone compared the number of the pairing
    /// (status 0: it is the same).
    pub fn bluetooth_auth_result(&mut self, status: i32) -> Result<(), Error> {
        let Some(channel) = self.services.bluetooth.as_ref().map(|b| b.channel) else {
            return Err(Error::Protocol("no Bluetooth service".into()));
        };
        self.send(channel, bluetooth::AUTH_RESULT, &StatusReply { status })
    }

    fn handle_bluetooth(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            bluetooth::PAIRING_RESPONSE => {
                let r: BluetoothPairingResponse = decode(&m.payload)?;
                ev.push(Event::BluetoothPairing { status: r.status.unwrap_or(0), already_paired: r.already_paired.unwrap_or(false) });
            }
            bluetooth::AUTH_DATA => {
                let r: BluetoothAuthData = decode(&m.payload)?;
                ev.push(Event::BluetoothAuthData(r.auth_data.unwrap_or_default()));
            }
            id => log::debug!("bluetooth: unhandled message {id:#06x} ({} bytes)", m.payload.len()),
        }
        Ok(())
    }

    /// Logs the fields of a sensor batch that belong to sensors the car does
    /// not list (the field number of a batch is the sensor type).
    fn log_unlisted(&mut self, batch: &[u8]) {
        const LIMIT: u32 = 200;
        let offered = self.services.sensors.as_ref().map(|s| s.types.clone()).unwrap_or_default();
        for (field, data) in top_level_fields(batch) {
            if offered.contains(&(field as i32)) || self.probe_batches >= LIMIT {
                continue;
            }
            self.probe_batches += 1;
            let hex: String = data.iter().take(256).map(|b| format!("{b:02x}")).collect();
            log::info!("sensor {field} (not listed): data, {} bytes: {hex}", data.len());
            if self.probe_batches == LIMIT {
                log::info!("sensors not listed: no further data is logged");
            }
        }
    }

    fn handle_sensor(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            sensor::RESPONSE => {
                let r: StatusReply = decode(&m.payload)?;
                let asked = self.sensor_requests.pop_front();
                let listed = |t: &i32| self.services.sensors.as_ref().is_some_and(|s| s.types.contains(t));
                let probed = asked.is_some_and(|t| self.cfg.probe_sensors.contains(&t) && !listed(&t));
                if probed || r.status != ids::status::SUCCESS {
                    let t = asked.map_or("?".to_string(), |t| t.to_string());
                    log::info!("sensor {t}{}: request answered with status {}", if probed { " (not listed)" } else { "" }, r.status);
                }
                if let Some(sensor_type) = asked {
                    ev.push(Event::SensorAnswered { sensor_type, status: r.status });
                }
            }
            sensor::BATCH => {
                if !self.cfg.probe_sensors.is_empty() {
                    self.log_unlisted(&m.payload);
                }
                let b: SensorBatch = decode(&m.payload)?;
                for n in b.night_mode {
                    ev.push(Event::Sensor(SensorEvent::NightMode(n.night.unwrap_or(false))));
                }
                for d in b.driving_status {
                    ev.push(Event::Sensor(SensorEvent::DrivingStatus(d.value)));
                }
                for l in b.location {
                    ev.push(Event::Sensor(SensorEvent::Location {
                        latitude_e7: l.latitude_e7,
                        longitude_e7: l.longitude_e7,
                        accuracy_e3: l.accuracy_e3,
                        altitude_e2: l.altitude_e2,
                        speed_e3: l.speed_e3,
                        bearing_e6: l.bearing_e6,
                    }));
                }
                for s in b.speed {
                    ev.push(Event::Sensor(SensorEvent::Speed { speed_e3: s.speed_e3 }));
                }
                for g in b.gear {
                    ev.push(Event::Sensor(SensorEvent::Gear(g.value)));
                }
                for f in b.fuel {
                    ev.push(Event::Sensor(SensorEvent::Fuel { level: f.level, range: f.range, low: f.low }));
                }
                for p in b.parking_brake {
                    ev.push(Event::Sensor(SensorEvent::ParkingBrake(p.value)));
                }
                for c in b.compass {
                    ev.push(Event::Sensor(SensorEvent::Compass { bearing_e6: c.bearing_e6, pitch_e6: c.pitch_e6, roll_e6: c.roll_e6 }));
                }
                for o in b.odometer {
                    ev.push(Event::Sensor(SensorEvent::Odometer { total_e1: o.total_e1, trip_e1: o.trip_e1 }));
                }
                for celsius_e3 in b.environment.into_iter().filter_map(|e| e.temperature_e3) {
                    ev.push(Event::Sensor(SensorEvent::Temperature { celsius_e3 }));
                }
                for d in b.dead_reckoning {
                    ev.push(Event::Sensor(SensorEvent::DeadReckoning { steering_angle_e1: d.steering_angle_e1, wheel_speed_e3: d.wheel_speed_e3 }));
                }
                for l in b.light {
                    ev.push(Event::Sensor(SensorEvent::Light { head_light: l.head_light, turn_indicator: l.turn_indicator, hazard: l.hazard }));
                }
                for a in b.accelerometer {
                    ev.push(Event::Sensor(SensorEvent::Acceleration(a)));
                }
                for g in b.gyroscope {
                    ev.push(Event::Sensor(SensorEvent::Rotation(g)));
                }
                for s in b.satellites {
                    ev.push(Event::Sensor(SensorEvent::Satellites { in_use: s.in_use, in_view: s.in_view }));
                }
            }
            sensor::ERROR => {
                let r: SensorFailure = decode(&m.payload)?;
                log::info!("sensor {}: the car reports state {}", r.sensor_type, r.error);
                ev.push(Event::SensorFailed { sensor_type: r.sensor_type, error: r.error });
            }
            other => log::debug!("sensor: unhandled message {other:#06x}"),
        }
        Ok(())
    }

    fn handle_navigation(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            navigation::START => ev.push(Event::NavigationWanted(true)),
            navigation::STOP => ev.push(Event::NavigationWanted(false)),
            id => log::debug!("navigation: unhandled message {id:#06x} ({} bytes)", m.payload.len()),
        }
        Ok(())
    }

    fn handle_phone_status(&mut self, m: Message, ev: &mut Vec<Event>) -> Result<(), Error> {
        match m.id {
            phone_status::INPUT => {
                let r: PhoneInput = decode(&m.payload)?;
                ev.extend(r.input.and_then(|i| i.action).map(Event::CallKey));
            }
            id => log::debug!("phone status: unhandled message {id:#06x} ({} bytes)", m.payload.len()),
        }
        Ok(())
    }

    /// Tells the car the calls of the phone; false if the channel is not open.
    pub fn phone_status(&mut self, status: &PhoneStatus) -> Result<bool, Error> {
        let Some(channel) = self.services.phone_status else { return Ok(false) };
        if !self.channels[channel as usize].as_ref().is_some_and(|c| c.open) {
            return Ok(false);
        }
        self.send(channel, phone_status::STATUS, status)?;
        Ok(true)
    }

    /// Sends a message of the navigation channel, `id` see
    /// [`ids::navigation`]; false if the channel is not open.
    pub fn navigation_send<M: prost::Message>(&mut self, id: u16, msg: &M) -> Result<bool, Error> {
        let Some(channel) = self.services.navigation.as_ref().map(|n| n.channel) else { return Ok(false) };
        if !self.channels[channel as usize].as_ref().is_some_and(|c| c.open) {
            return Ok(false);
        }
        self.send(channel, id, msg)?;
        Ok(true)
    }

    /// Sends a ping; the car answers with a ping response.
    pub fn ping(&mut self, timestamp_us: i64) -> Result<(), Error> {
        self.send(0, control::PING_REQUEST, &PingRequest { timestamp: timestamp_us, bug_report: None, data: None })
    }

    /// Ends the session; [`Event::Closed`] follows when the car confirms.
    pub fn bye_bye(&mut self, reason: i32) -> Result<(), Error> {
        if matches!(self.state, State::Closing | State::Closed) {
            return Ok(());
        }
        self.state = State::Closing;
        self.send(0, control::BYEBYE_REQUEST, &ByeByeRequest { reason })
    }
}

/// The top-level fields of a protobuf message as (number, content); stops
/// at the first thing it cannot read.
fn top_level_fields(mut b: &[u8]) -> Vec<(u32, &[u8])> {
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
    let mut out = Vec::new();
    while !b.is_empty() {
        let Some(key) = varint(&mut b) else { break };
        let start = b;
        let len = match key & 7 {
            0 => {
                if varint(&mut b).is_none() {
                    break;
                }
                start.len() - b.len()
            }
            1 => 8,
            5 => 4,
            2 => {
                let Some(n) = varint(&mut b) else { break };
                let Ok(n) = usize::try_from(n) else { break };
                if b.len() < n {
                    break;
                }
                out.push(((key >> 3) as u32, &b[..n]));
                b = &b[n..];
                continue;
            }
            _ => break,
        };
        if start.len() < len {
            break;
        }
        out.push(((key >> 3) as u32, &start[..len]));
        b = &start[len..];
    }
    out
}

#[cfg(test)]
mod field_tests {
    use super::top_level_fields;

    #[test]
    fn fields_of_a_batch() {
        // field 6 (bytes 08 2a), field 13 (bytes 08 00), field 3 varint 300, then a broken key
        let b = [0x32, 0x02, 0x08, 0x2a, 0x6a, 0x02, 0x08, 0x00, 0x18, 0xac, 0x02, 0xff];
        let f = top_level_fields(&b);
        assert_eq!(f, vec![(6, &b[2..4]), (13, &b[6..8]), (3, &b[9..11])]);
    }
}
