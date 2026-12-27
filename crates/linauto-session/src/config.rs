//! Configuration file (TOML).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub identity: Identity,
    pub peer: Peer,
    pub transport: Transport,
    pub video: Video,
    pub audio: Audio,
    pub input: Input,
    pub bluetooth: Bluetooth,
    pub wireless: Wireless,
    pub policy: Policy,
    pub vehicle: Vehicle,
    pub navigation: Navigation,
    pub calls: Calls,
    pub capture: Capture,
    pub history: History,
    pub device_name: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            identity: Identity::default(),
            peer: Peer::default(),
            transport: Transport::default(),
            video: Video::default(),
            audio: Audio::default(),
            input: Input::default(),
            bluetooth: Bluetooth::default(),
            wireless: Wireless::default(),
            policy: Policy::default(),
            vehicle: Vehicle::default(),
            navigation: Navigation::default(),
            calls: Calls::default(),
            capture: Capture::default(),
            history: History::default(),
            device_name: String::new(),
        }
    }
}

/// Certificate and key that identify the phone (PEM).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Identity {
    pub cert: PathBuf,
    pub key: PathBuf,
}

impl Default for Identity {
    fn default() -> Self {
        Self::in_dir(&data_dir().join("identity"))
    }
}

impl Identity {
    pub fn in_dir(base: &Path) -> Self {
        Self { cert: base.join("phone.crt"), key: base.join("phone.key") }
    }

    /// Resolve on every connection so a running session can keep its current pair.
    pub fn for_connection(&self, system: &Self) -> Self {
        if system.cert.is_file() && system.key.is_file() {
            system.clone()
        } else {
            self.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PeerVerify {
    /// Do not ask the car for a certificate.
    None,
    /// Ask for a certificate and log its fingerprint.
    #[default]
    Record,
    /// Require a certificate issued by `ca`.
    Ca,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Peer {
    pub verify: PeerVerify,
    pub ca: Option<PathBuf>,
    /// OpenSSL cipher list; AES-GCM suites only.
    pub ciphers: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Transport {
    /// Development transport: connect to a head unit listening on TCP.
    Tcp { address: String },
    /// Wait on a loopback address for a relay that holds the connection of
    /// the car, such as a program that joined the Wi-Fi of a wireless car.
    TcpListen { address: std::net::SocketAddr },
    /// USB accessory mode: the gadget service hands over the endpoints.
    Usb {
        #[serde(default = "default_usbd_socket")]
        socket: PathBuf,
    },
}

fn default_usbd_socket() -> PathBuf {
    linauto_ipc::usbd::SOCKET.into()
}

impl Default for Transport {
    fn default() -> Self {
        Transport::Usb { socket: default_usbd_socket() }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VideoSourceKind {
    /// The car compositor renders the user interface.
    #[default]
    Compositor,
    /// Built-in moving test picture.
    TestPattern,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Video {
    pub source: VideoSourceKind,
    pub max_width: u32,
    pub max_height: u32,
    pub max_fps: u32,
    /// Encoder selection, see `linauto_encode::create`.
    pub encoder: String,
    /// RGB -> NV12 conversion: auto | cpu | gpu | v4l2[:device] (compositor).
    pub converter: String,
    pub compositor: Vec<String>,
    /// The compositor and its clients keep running between cars.
    pub resident: bool,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            source: VideoSourceKind::Compositor,
            max_width: 1920,
            max_height: 1080,
            max_fps: 30,
            encoder: "auto".into(),
            converter: "auto".into(),
            compositor: vec!["linauto-compositor".into()],
            resident: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Audio {
    pub enabled: bool,
    pub microphone: bool,
    /// Pause MPRIS players when the car takes the audio focus.
    pub pause_players: bool,
    /// The car media output is the default output while a car is
    /// connected; the previous default returns afterwards.
    pub default_output: bool,
}

impl Default for Audio {
    fn default() -> Self {
        Self { enabled: true, microphone: true, pause_players: true, default_output: true }
    }
}

/// The coordinate range of the touches a car sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TouchArea {
    /// The touch screen the car announces, unless that is the whole
    /// picture of a video mode with margins: then the visible part.
    #[default]
    Auto,
    /// Always the announced touch screen.
    Announced,
    /// Always the visible part of the picture.
    Visible,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub touch_area: TouchArea,
}

/// Pairing with the Bluetooth of the car over the car connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pairing {
    /// Confirmed without a question if the number of the pairing equals
    /// the one the car sends over the car connection.
    Verified,
    /// Also confirmed if the car sends no number.
    Accept,
    /// Never paired from here; a car paired by hand is still connected.
    Off,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bluetooth {
    /// Pair and connect the Bluetooth of the car (phone calls use it).
    pub enabled: bool,
    pub pairing: Pairing,
    /// Bluetooth that is switched off is switched on while a car is
    /// connected over the cable, and off again afterwards.
    pub switch_on: bool,
}

impl Default for Bluetooth {
    fn default() -> Self {
        Self { enabled: true, pairing: Pairing::Verified, switch_on: true }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// Connect only after the phone was unlocked once since the connection
    /// appeared.
    pub require_unlock: bool,
    /// Keep projecting while the phone is locked.
    pub project_while_locked: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self { require_unlock: false, project_while_locked: true }
    }
}

/// Whether applications may read position and movement of the car, unless
/// the user chose in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocationAccess {
    /// "ask" is what older versions had.
    #[default]
    #[serde(alias = "ask")]
    Allow,
    Deny,
}

/// Values of the car for applications (`org.linauto.Vehicle1`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Vehicle {
    pub location: LocationAccess,
}

/// The messages a car gets for its instrument cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClusterMessages {
    #[default]
    Both,
    /// One turn and the distance to it (older cars).
    Turn,
    /// Steps with lanes, distances and the time of arrival.
    State,
}

/// Turns in the instrument cluster of the car (`org.linauto.Navigation1`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Navigation {
    pub enabled: bool,
    pub messages: ClusterMessages,
}

impl Default for Navigation {
    fn default() -> Self {
        Self { enabled: true, messages: ClusterMessages::Both }
    }
}

/// The call of the phone on the displays of the car.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Calls {
    pub enabled: bool,
}

impl Default for Calls {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Text file with the log lines from info level up, kept across restarts.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct History {
    pub enabled: bool,
    pub file: PathBuf,
    /// The file starts anew above this size; one predecessor is kept.
    pub max_kb: u64,
}

impl Default for History {
    fn default() -> Self {
        Self { enabled: true, file: state_dir().join("history.log"), max_kb: 4096 }
    }
}

/// Cars without a cable: the car connection over the Wi-Fi of the car.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wireless {
    pub enabled: bool,
    /// A cable to the car only charges while the car is served over its
    /// Wi-Fi; otherwise the cable takes over when it is plugged in.
    pub preferred: bool,
    /// Wi-Fi that is switched off is switched on for the car, and off again
    /// afterwards.
    pub switch_wifi_on: bool,
}

impl Default for Wireless {
    fn default() -> Self {
        Self { enabled: true, preferred: false, switch_wifi_on: true }
    }
}

/// What the user chose for the ways to the car. The settings page writes
/// it to its own file (`linauto/uirc`, group `Connection`); a key that is
/// missing there has the value of the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub wireless: bool,
    pub prefer_wireless: bool,
    pub wifi_on: bool,
    pub bluetooth_on: bool,
}

impl Choice {
    pub fn load(cfg: &Config) -> Self {
        let text = std::fs::read_to_string(config_home().join("linauto/uirc")).unwrap_or_default();
        Self::parse(cfg, &text)
    }

    fn parse(cfg: &Config, text: &str) -> Self {
        let mut c = Choice {
            wireless: cfg.wireless.enabled,
            prefer_wireless: cfg.wireless.preferred,
            wifi_on: cfg.wireless.switch_wifi_on,
            bluetooth_on: cfg.bluetooth.switch_on,
        };
        let mut ours = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                ours = line == "[Connection]";
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|_| ours) else { continue };
            let Ok(value) = value.trim().parse::<bool>() else { continue };
            match key.trim() {
                "Wireless" => c.wireless = value,
                "PreferWireless" => c.prefer_wireless = value,
                "SwitchWifiOn" => c.wifi_on = value,
                "SwitchBluetoothOn" => c.bluetooth_on = value,
                _ => {}
            }
        }
        // Without the wireless way there is nothing to prefer.
        c.prefer_wireless &= c.wireless;
        c
    }
}

/// What the user chose for the music (`linauto/uirc`, group `Media`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaChoice {
    /// Desktop entry of the music application of the car, or empty.
    pub player: String,
    /// What played last plays on when the car connects.
    pub resume: bool,
}

impl MediaChoice {
    pub fn load() -> Self {
        Self::parse(&std::fs::read_to_string(config_home().join("linauto/uirc")).unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        let mut c = MediaChoice::default();
        let mut ours = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                ours = line == "[Media]";
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|_| ours) else { continue };
            match key.trim() {
                "Player" => c.player = value.trim().to_string(),
                "ResumeInCar" => c.resume = value.trim() == "true",
                _ => {}
            }
        }
        c
    }
}

pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Recording of car connections for analysis (see `linauto-capture`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capture {
    pub enabled: bool,
    pub dir: PathBuf,
    /// Upper bound of the recording directory; the oldest recordings go.
    pub max_total_mb: u64,
    /// Upper bound of the message record of one connection.
    pub max_connection_mb: u64,
    /// Seconds of the video stream that are kept per connection.
    pub video_seconds: u32,
    /// Transport bytes kept per direction from the start of a connection.
    pub raw_kb: usize,
    /// Sensor types requested although the car does not list them; what the
    /// car answers goes to the log. For finding out what a car gives away.
    pub probe_sensors: Vec<i32>,
}

impl Default for Capture {
    fn default() -> Self {
        Self { enabled: false, dir: state_dir().join("capture"), max_total_mb: 300, max_connection_mb: 128, video_seconds: 10, raw_kb: 64, probe_sensors: Vec::new() }
    }
}

/// Replaces a leading `~/` with the home directory.
pub fn expand_home(p: &Path) -> PathBuf {
    match (p.strip_prefix("~"), std::env::var_os("HOME")) {
        (Ok(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => p.to_path_buf(),
    }
}

pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn data_dir() -> PathBuf {
    data_home().join("linauto")
}

pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("linauto")
}

pub fn default_config_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("linauto/session.toml")
}

impl Config {
    /// Reads the system file, then the user file; later files override.
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let paths: Vec<PathBuf> = match explicit {
            Some(p) => vec![p.to_path_buf()],
            None => vec![PathBuf::from("/etc/linauto/session.toml"), default_config_path()],
        };
        let mut merged = toml::Table::new();
        for p in paths {
            if !p.exists() {
                if explicit.is_some() {
                    anyhow::bail!("configuration {} not found", p.display());
                }
                continue;
            }
            let text = std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
            let table: toml::Table = text.parse().with_context(|| format!("parsing {}", p.display()))?;
            merge(&mut merged, table);
        }
        let mut c = Config::deserialize(toml::Value::Table(merged)).context("invalid configuration")?;
        if c.device_name.is_empty() {
            c.device_name = linauto_ipc::host_name();
        }
        for p in [&mut c.identity.cert, &mut c.identity.key] {
            *p = expand_home(p);
        }
        if let Some(ca) = c.peer.ca.as_mut() {
            *ca = expand_home(ca);
        }
        c.capture.dir = expand_home(&c.capture.dir);
        c.history.file = expand_home(&c.history.file);
        Ok(c)
    }
}

fn merge(base: &mut toml::Table, over: toml::Table) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_example() {
        let c: Config = toml::from_str(
            r#"
            device_name = "Test"
            [transport]
            kind = "usb"
            [peer]
            verify = "ca"
            ca = "/tmp/ca.pem"
            [video]
            source = "test-pattern"
            max_height = 720
            [policy]
            require_unlock = false
            [capture]
            enabled = true
            max_total_mb = 50
            "#,
        )
        .unwrap();
        assert!(matches!(&c.transport, Transport::Usb { socket } if socket.to_str() == Some(linauto_ipc::usbd::SOCKET)));
        assert_eq!(c.peer.verify, PeerVerify::Ca);
        assert_eq!(c.video.source, VideoSourceKind::TestPattern);
        assert_eq!(c.video.max_height, 720);
        assert!(!c.policy.require_unlock && c.policy.project_while_locked);
        assert!(c.capture.enabled && c.capture.max_total_mb == 50 && c.capture.video_seconds == 10);
    }

    #[test]
    fn choices_of_the_settings_page() {
        let cfg = Config::default();
        let d = Choice::parse(&cfg, "");
        assert_eq!(d, Choice { wireless: true, prefer_wireless: false, wifi_on: true, bluetooth_on: true });
        let c = Choice::parse(&cfg, "[Display]\nWireless=false\n[Connection]\nPreferWireless=true\nSwitchWifiOn = false\n[Other]\nSwitchBluetoothOn=false\n");
        assert_eq!(c, Choice { wireless: true, prefer_wireless: true, wifi_on: false, bluetooth_on: true });
        let off = Choice::parse(&cfg, "[Connection]\nWireless=false\nPreferWireless=true\n");
        assert!(!off.wireless && !off.prefer_wireless);
    }

    #[test]
    fn merge_tables() {
        let mut a: toml::Table = "[video]\nmax_fps = 30\nencoder = \"auto\"".parse().unwrap();
        merge(&mut a, "[video]\nmax_fps = 60".parse().unwrap());
        assert_eq!(a["video"]["max_fps"].as_integer(), Some(60));
        assert_eq!(a["video"]["encoder"].as_str(), Some("auto"));
    }

    #[test]
    fn media_choice() {
        let c = MediaChoice::parse("[Display]\nPlayer=x\n[Media]\nPlayer=org.example.Music\nResumeInCar=true\n");
        assert_eq!(c, MediaChoice { player: "org.example.Music".into(), resume: true });
        assert_eq!(MediaChoice::parse("[Media]\nResumeInCar=false\n"), MediaChoice::default());
    }
}
