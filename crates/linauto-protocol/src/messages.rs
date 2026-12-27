//! Protobuf message bodies (proto2 wire format).
//!
//! Only the fields this implementation reads or writes are declared; unknown
//! fields are skipped on decoding. Enumerations are carried as plain `i32`,
//! see [`crate::ids`] for the values.

use prost::Message;

/// A message without fields, also used to detect the presence of a
/// sub-message whose content is not interpreted.
#[derive(Clone, PartialEq, Message)]
pub struct Empty {}

// ---------------------------------------------------------------- control

#[derive(Clone, PartialEq, Message)]
pub struct AuthComplete {
    #[prost(int32, required, tag = "1")]
    pub status: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct DiscoveryRequest {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub icon_small: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub icon_medium: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub icon_large: Option<Vec<u8>>,
    #[prost(string, optional, tag = "4")]
    pub label: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub device_name: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct DiscoveryResponse {
    #[prost(message, repeated, tag = "1")]
    pub services: Vec<ServiceEntry>,
    #[prost(string, optional, tag = "2")]
    pub make: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub model: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub year: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub vehicle_id: Option<String>,
    #[prost(int32, optional, tag = "6")]
    pub driver_position: Option<i32>,
    #[prost(string, optional, tag = "7")]
    pub unit_make: Option<String>,
    #[prost(string, optional, tag = "8")]
    pub unit_model: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub unit_build: Option<String>,
    #[prost(string, optional, tag = "10")]
    pub unit_version: Option<String>,
    #[prost(int32, optional, tag = "13")]
    pub session_configuration: Option<i32>,
    #[prost(string, optional, tag = "14")]
    pub display_name: Option<String>,
    #[prost(message, optional, tag = "16")]
    pub connection: Option<ConnectionSettings>,
    #[prost(message, optional, tag = "17")]
    pub vehicle: Option<VehicleInfo>,
}

#[derive(Clone, PartialEq, Message)]
pub struct VehicleInfo {
    #[prost(string, optional, tag = "1")]
    pub make: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub model: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub year: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub vehicle_id: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub unit_make: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub unit_model: Option<String>,
    #[prost(string, optional, tag = "7")]
    pub unit_build: Option<String>,
    #[prost(string, optional, tag = "8")]
    pub unit_version: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ConnectionSettings {
    #[prost(message, optional, tag = "1")]
    pub ping: Option<PingSettings>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PingSettings {
    #[prost(uint32, optional, tag = "1")]
    pub timeout_ms: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub interval_ms: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub high_latency_ms: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    pub tracked_count: Option<u32>,
}

/// One service of the car. The channel used for the service is its id.
#[derive(Clone, PartialEq, Message)]
pub struct ServiceEntry {
    #[prost(int32, required, tag = "1")]
    pub id: i32,
    #[prost(message, optional, tag = "2")]
    pub sensors: Option<SensorService>,
    #[prost(message, optional, tag = "3")]
    pub media_sink: Option<MediaSinkService>,
    #[prost(message, optional, tag = "4")]
    pub input: Option<InputService>,
    #[prost(message, optional, tag = "5")]
    pub media_source: Option<MediaSourceService>,
    #[prost(message, optional, tag = "6")]
    pub bluetooth: Option<BluetoothService>,
    #[prost(message, optional, tag = "7")]
    pub radio: Option<Empty>,
    #[prost(message, optional, tag = "8")]
    pub navigation_status: Option<NavigationService>,
    #[prost(message, optional, tag = "9")]
    pub playback_status: Option<Empty>,
    #[prost(message, optional, tag = "10")]
    pub phone_status: Option<Empty>,
    #[prost(message, optional, tag = "11")]
    pub media_browser: Option<Empty>,
    #[prost(message, optional, tag = "12")]
    pub vendor_extension: Option<Empty>,
    #[prost(message, optional, tag = "13")]
    pub notification: Option<Empty>,
    #[prost(message, optional, tag = "14")]
    pub wifi_projection: Option<Empty>,
}

#[derive(Clone, PartialEq, Message)]
pub struct SensorService {
    #[prost(message, repeated, tag = "1")]
    pub sensors: Vec<SensorEntry>,
    /// See [`crate::ids::location_source`].
    #[prost(uint32, optional, tag = "2")]
    pub location_source: Option<u32>,
    /// What the car runs on, see [`crate::ids::fuel_type`]. Numbers rather
    /// than an enumeration: unknown ones are kept.
    #[prost(int32, repeated, packed = "false", tag = "3")]
    pub fuel_types: Vec<i32>,
    /// Charging inlets, see [`crate::ids::ev_connector`].
    #[prost(int32, repeated, packed = "false", tag = "4")]
    pub ev_connectors: Vec<i32>,
}

/// The calls of the phone, all of them each time; none: no call.
#[derive(Clone, PartialEq, Eq, Message)]
pub struct PhoneStatus {
    #[prost(message, repeated, tag = "1")]
    pub calls: Vec<PhoneCall>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct PhoneCall {
    /// See [`crate::ids::call_state`].
    #[prost(int32, optional, tag = "1")]
    pub state: Option<i32>,
    #[prost(uint32, optional, tag = "2")]
    pub seconds: Option<u32>,
    #[prost(string, optional, tag = "3")]
    pub number: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub name: Option<String>,
}

/// A key the driver pressed for the call shown.
#[derive(Clone, PartialEq, Message)]
pub struct PhoneInput {
    #[prost(message, optional, tag = "1")]
    pub input: Option<ClusterInput>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ClusterInput {
    /// See [`crate::ids::cluster_key`].
    #[prost(int32, optional, tag = "1")]
    pub action: Option<i32>,
}

/// The instrument cluster shows turns.
#[derive(Clone, PartialEq, Message)]
pub struct NavigationService {
    #[prost(int32, optional, tag = "1")]
    pub min_interval_ms: Option<i32>,
    /// See [`crate::ids::cluster_type`].
    #[prost(int32, optional, tag = "2")]
    pub cluster_type: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct SensorEntry {
    #[prost(int32, required, tag = "1")]
    pub sensor_type: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MediaSinkService {
    #[prost(int32, optional, tag = "1")]
    pub codec: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub audio_stream: Option<i32>,
    #[prost(message, repeated, tag = "3")]
    pub audio_formats: Vec<AudioFormat>,
    #[prost(message, repeated, tag = "4")]
    pub video_modes: Vec<VideoMode>,
    #[prost(bool, optional, tag = "5")]
    pub available_in_call: Option<bool>,
    #[prost(uint32, optional, tag = "6")]
    pub display_id: Option<u32>,
    #[prost(int32, optional, tag = "7")]
    pub display_type: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct AudioFormat {
    #[prost(uint32, required, tag = "1")]
    pub sample_rate: u32,
    #[prost(uint32, required, tag = "2")]
    pub bits: u32,
    #[prost(uint32, required, tag = "3")]
    pub channels: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct VideoMode {
    #[prost(int32, optional, tag = "1")]
    pub resolution: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub frame_rate: Option<i32>,
    #[prost(uint32, optional, tag = "3")]
    pub width_margin: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    pub height_margin: Option<u32>,
    #[prost(uint32, optional, tag = "5")]
    pub density: Option<u32>,
    #[prost(uint32, optional, tag = "6")]
    pub decoder_depth: Option<u32>,
    #[prost(uint32, optional, tag = "7")]
    pub viewing_distance: Option<u32>,
    #[prost(uint32, optional, tag = "8")]
    pub pixel_aspect_e4: Option<u32>,
    #[prost(uint32, optional, tag = "9")]
    pub real_density: Option<u32>,
    #[prost(int32, optional, tag = "10")]
    pub codec: Option<i32>,
    #[prost(message, optional, tag = "11")]
    pub ui: Option<UiSettings>,
}

#[derive(Clone, PartialEq, Message)]
pub struct UiSettings {
    #[prost(message, optional, tag = "1")]
    pub margins: Option<Insets>,
    #[prost(message, optional, tag = "2")]
    pub content_insets: Option<Insets>,
    #[prost(message, optional, tag = "3")]
    pub stable_insets: Option<Insets>,
    #[prost(int32, optional, tag = "4")]
    pub theme: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Message)]
pub struct Insets {
    #[prost(uint32, optional, tag = "1")]
    pub top: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub bottom: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub left: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    pub right: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct InputService {
    #[prost(int32, repeated, packed = "true", tag = "1")]
    pub keycodes: Vec<i32>,
    #[prost(message, repeated, tag = "2")]
    pub touchscreens: Vec<TouchSurface>,
    #[prost(message, repeated, tag = "3")]
    pub touchpads: Vec<TouchSurface>,
    #[prost(uint32, optional, tag = "5")]
    pub display_id: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct TouchSurface {
    #[prost(int32, required, tag = "1")]
    pub width: i32,
    #[prost(int32, required, tag = "2")]
    pub height: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MediaSourceService {
    #[prost(int32, optional, tag = "1")]
    pub codec: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub audio_format: Option<AudioFormat>,
    #[prost(bool, optional, tag = "3")]
    pub available_in_call: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BluetoothService {
    #[prost(string, optional, tag = "1")]
    pub car_address: Option<String>,
    #[prost(int32, repeated, packed = "true", tag = "2")]
    pub pairing_methods: Vec<i32>,
}

/// The phone asks the car to pair over Bluetooth.
#[derive(Clone, PartialEq, Message)]
pub struct BluetoothPairingRequest {
    #[prost(string, required, tag = "1")]
    pub phone_address: String,
    #[prost(int32, required, tag = "2")]
    pub method: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct BluetoothPairingResponse {
    #[prost(int32, optional, tag = "1")]
    pub status: Option<i32>,
    #[prost(bool, optional, tag = "2")]
    pub already_paired: Option<bool>,
}

/// What the car shows for the pairing: the number to compare, the passkey
/// or the PIN.
#[derive(Clone, PartialEq, Message)]
pub struct BluetoothAuthData {
    #[prost(string, optional, tag = "1")]
    pub auth_data: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ChannelOpenRequest {
    #[prost(sint32, required, tag = "1")]
    pub priority: i32,
    #[prost(int32, required, tag = "2")]
    pub service_id: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct StatusReply {
    #[prost(int32, required, tag = "1")]
    pub status: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct PingRequest {
    #[prost(int64, required, tag = "1")]
    pub timestamp: i64,
    #[prost(bool, optional, tag = "2")]
    pub bug_report: Option<bool>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub data: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PingResponse {
    #[prost(int64, required, tag = "1")]
    pub timestamp: i64,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub data: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ByeByeRequest {
    #[prost(int32, required, tag = "1")]
    pub reason: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct AudioFocusRequest {
    #[prost(int32, required, tag = "1")]
    pub request: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct AudioFocusNotification {
    #[prost(int32, required, tag = "1")]
    pub state: i32,
    #[prost(bool, optional, tag = "2")]
    pub unsolicited: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct NavFocus {
    #[prost(int32, optional, tag = "1")]
    pub focus: Option<i32>,
}

// ------------------------------------------------------------------ media

#[derive(Clone, PartialEq, Message)]
pub struct MediaSetup {
    #[prost(int32, required, tag = "1")]
    pub codec: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MediaStart {
    #[prost(int32, required, tag = "1")]
    pub session_id: i32,
    #[prost(uint32, required, tag = "2")]
    pub config_index: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct MediaConfig {
    /// 1 = wait, 2 = ready.
    #[prost(int32, required, tag = "1")]
    pub status: i32,
    #[prost(uint32, optional, tag = "2")]
    pub max_unacked: Option<u32>,
    #[prost(uint32, repeated, packed = "false", tag = "3")]
    pub config_indices: Vec<u32>,
}

pub const MEDIA_CONFIG_WAIT: i32 = 1;
pub const MEDIA_CONFIG_READY: i32 = 2;

#[derive(Clone, PartialEq, Message)]
pub struct MediaAck {
    #[prost(int32, required, tag = "1")]
    pub session_id: i32,
    #[prost(uint32, optional, tag = "2")]
    pub count: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct MicRequest {
    #[prost(bool, required, tag = "1")]
    pub open: bool,
    #[prost(bool, optional, tag = "2")]
    pub noise_cancel: Option<bool>,
    #[prost(bool, optional, tag = "3")]
    pub echo_cancel: Option<bool>,
    #[prost(int32, optional, tag = "4")]
    pub max_unacked: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct MicResponse {
    #[prost(int32, required, tag = "1")]
    pub status: i32,
    #[prost(int32, optional, tag = "2")]
    pub session_id: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct VideoFocusRequest {
    #[prost(int32, optional, tag = "2")]
    pub mode: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub reason: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct VideoFocusNotification {
    #[prost(int32, optional, tag = "1")]
    pub mode: Option<i32>,
    #[prost(bool, optional, tag = "2")]
    pub unsolicited: Option<bool>,
}

// ------------------------------------------------------------------ input

#[derive(Clone, PartialEq, Message)]
pub struct InputReport {
    #[prost(uint64, required, tag = "1")]
    pub timestamp: u64,
    #[prost(message, optional, tag = "3")]
    pub touch: Option<TouchReport>,
    #[prost(message, optional, tag = "4")]
    pub keys: Option<KeyReport>,
    #[prost(message, optional, tag = "6")]
    pub relative: Option<RelativeReport>,
    #[prost(message, optional, tag = "7")]
    pub touchpad: Option<TouchReport>,
}

#[derive(Clone, PartialEq, Message)]
pub struct TouchReport {
    #[prost(message, repeated, tag = "1")]
    pub pointers: Vec<TouchPointer>,
    #[prost(uint32, optional, tag = "2")]
    pub action_index: Option<u32>,
    #[prost(int32, optional, tag = "3")]
    pub action: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct TouchPointer {
    #[prost(uint32, required, tag = "1")]
    pub x: u32,
    #[prost(uint32, required, tag = "2")]
    pub y: u32,
    #[prost(uint32, required, tag = "3")]
    pub id: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct KeyReport {
    #[prost(message, repeated, tag = "1")]
    pub keys: Vec<KeyState>,
}

#[derive(Clone, PartialEq, Message)]
pub struct KeyState {
    #[prost(uint32, required, tag = "1")]
    pub code: u32,
    #[prost(bool, required, tag = "2")]
    pub down: bool,
    #[prost(uint32, required, tag = "3")]
    pub meta: u32,
    #[prost(bool, optional, tag = "4")]
    pub long_press: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct RelativeReport {
    #[prost(message, repeated, tag = "1")]
    pub deltas: Vec<RelativeDelta>,
}

#[derive(Clone, PartialEq, Message)]
pub struct RelativeDelta {
    #[prost(uint32, required, tag = "1")]
    pub code: u32,
    #[prost(int32, required, tag = "2")]
    pub delta: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct KeyBindingRequest {
    #[prost(int32, repeated, packed = "true", tag = "1")]
    pub keycodes: Vec<i32>,
}

// ----------------------------------------------------------------- sensor

#[derive(Clone, PartialEq, Message)]
pub struct SensorRequest {
    #[prost(int32, required, tag = "1")]
    pub sensor_type: i32,
    #[prost(int64, required, tag = "2")]
    pub min_period: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct SensorBatch {
    #[prost(message, repeated, tag = "1")]
    pub location: Vec<LocationSample>,
    #[prost(message, repeated, tag = "2")]
    pub compass: Vec<CompassSample>,
    #[prost(message, repeated, tag = "3")]
    pub speed: Vec<SpeedSample>,
    #[prost(message, repeated, tag = "5")]
    pub odometer: Vec<OdometerSample>,
    #[prost(message, repeated, tag = "6")]
    pub fuel: Vec<FuelSample>,
    #[prost(message, repeated, tag = "7")]
    pub parking_brake: Vec<BoolSample>,
    #[prost(message, repeated, tag = "8")]
    pub gear: Vec<IntSample>,
    #[prost(message, repeated, tag = "10")]
    pub night_mode: Vec<NightModeSample>,
    #[prost(message, repeated, tag = "11")]
    pub environment: Vec<EnvironmentSample>,
    #[prost(message, repeated, tag = "13")]
    pub driving_status: Vec<IntSample>,
    #[prost(message, repeated, tag = "14")]
    pub dead_reckoning: Vec<DeadReckoningSample>,
    #[prost(message, repeated, tag = "17")]
    pub light: Vec<LightSample>,
    #[prost(message, repeated, tag = "19")]
    pub accelerometer: Vec<AxesSample>,
    #[prost(message, repeated, tag = "20")]
    pub gyroscope: Vec<AxesSample>,
    #[prost(message, repeated, tag = "21")]
    pub satellites: Vec<SatellitesSample>,
}

#[derive(Clone, PartialEq, Message)]
pub struct SensorFailure {
    #[prost(int32, required, tag = "1")]
    pub sensor_type: i32,
    /// See [`crate::ids::sensor_error`].
    #[prost(int32, required, tag = "2")]
    pub error: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct LocationSample {
    #[prost(int32, required, tag = "2")]
    pub latitude_e7: i32,
    #[prost(int32, required, tag = "3")]
    pub longitude_e7: i32,
    #[prost(uint32, optional, tag = "4")]
    pub accuracy_e3: Option<u32>,
    #[prost(int32, optional, tag = "5")]
    pub altitude_e2: Option<i32>,
    #[prost(int32, optional, tag = "6")]
    pub speed_e3: Option<i32>,
    #[prost(int32, optional, tag = "7")]
    pub bearing_e6: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct SpeedSample {
    #[prost(int32, required, tag = "1")]
    pub speed_e3: i32,
}

/// Bearing, pitch and roll in 1e-6 degrees.
#[derive(Clone, PartialEq, Message)]
pub struct CompassSample {
    #[prost(int32, required, tag = "1")]
    pub bearing_e6: i32,
    #[prost(int32, optional, tag = "2")]
    pub pitch_e6: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub roll_e6: Option<i32>,
}

/// Distances in 0.1 km.
#[derive(Clone, PartialEq, Message)]
pub struct OdometerSample {
    #[prost(int32, required, tag = "1")]
    pub total_e1: i32,
    #[prost(int32, optional, tag = "2")]
    pub trip_e1: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct EnvironmentSample {
    #[prost(int32, optional, tag = "1")]
    pub temperature_e3: Option<i32>,
}

/// Steering angle in 0.1 degrees, wheel speeds in mm/s.
#[derive(Clone, PartialEq, Message)]
pub struct DeadReckoningSample {
    #[prost(int32, optional, tag = "1")]
    pub steering_angle_e1: Option<i32>,
    #[prost(int32, repeated, packed = "false", tag = "2")]
    pub wheel_speed_e3: Vec<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct LightSample {
    /// See [`crate::ids::head_light`].
    #[prost(int32, optional, tag = "1")]
    pub head_light: Option<i32>,
    /// See [`crate::ids::turn_indicator`].
    #[prost(int32, optional, tag = "2")]
    pub turn_indicator: Option<i32>,
    #[prost(bool, optional, tag = "3")]
    pub hazard: Option<bool>,
}

/// Acceleration in 1e-3 m/s2 or rotation in 1e-3 rad/s.
#[derive(Clone, Copy, PartialEq, Eq, Message)]
pub struct AxesSample {
    #[prost(int32, optional, tag = "1")]
    pub x_e3: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub y_e3: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub z_e3: Option<i32>,
}

/// Number of satellites; what the car tells about each is not read.
#[derive(Clone, PartialEq, Message)]
pub struct SatellitesSample {
    #[prost(int32, required, tag = "1")]
    pub in_use: i32,
    #[prost(int32, optional, tag = "2")]
    pub in_view: Option<i32>,
}

/// Fuel level, or the charge of an electric car.
#[derive(Clone, PartialEq, Message)]
pub struct FuelSample {
    /// Percent.
    #[prost(int32, optional, tag = "1")]
    pub level: Option<i32>,
    /// Kilometres.
    #[prost(int32, optional, tag = "2")]
    pub range: Option<i32>,
    #[prost(bool, optional, tag = "3")]
    pub low: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BoolSample {
    #[prost(bool, required, tag = "1")]
    pub value: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct IntSample {
    #[prost(int32, required, tag = "1")]
    pub value: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct NightModeSample {
    #[prost(bool, optional, tag = "1")]
    pub night: Option<bool>,
}

// ------------------------------------------------------------- navigation

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavStatus {
    /// See [`crate::ids::navigation_status`].
    #[prost(int32, required, tag = "1")]
    pub status: i32,
}

/// Older form of the next manoeuvre.
#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavTurn {
    #[prost(string, required, tag = "1")]
    pub road: String,
    /// See [`crate::ids::turn_side`].
    #[prost(int32, optional, tag = "2")]
    pub side: Option<i32>,
    /// See [`crate::ids::turn_event`].
    #[prost(int32, optional, tag = "3")]
    pub event: Option<i32>,
    /// Exit of a roundabout, counted from 1.
    #[prost(int32, optional, tag = "5")]
    pub exit_number: Option<i32>,
    #[prost(int32, optional, tag = "6")]
    pub exit_angle: Option<i32>,
}

/// Older form of the distance to the next manoeuvre.
#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavTurnDistance {
    #[prost(int32, required, tag = "1")]
    pub meters: i32,
    #[prost(int32, required, tag = "2")]
    pub seconds: i32,
    #[prost(int32, optional, tag = "3")]
    pub display_e3: Option<i32>,
    /// See [`crate::ids::distance_unit`].
    #[prost(int32, optional, tag = "4")]
    pub display_unit: Option<i32>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavState {
    #[prost(message, repeated, tag = "1")]
    pub steps: Vec<NavStep>,
    #[prost(message, repeated, tag = "2")]
    pub destinations: Vec<NavDestination>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavStep {
    #[prost(message, optional, tag = "1")]
    pub maneuver: Option<NavManeuver>,
    #[prost(message, optional, tag = "2")]
    pub road: Option<NavRoad>,
    #[prost(message, repeated, tag = "3")]
    pub lanes: Vec<NavLane>,
    #[prost(message, optional, tag = "4")]
    pub cue: Option<NavCue>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavManeuver {
    /// See [`crate::ids::maneuver`].
    #[prost(int32, optional, tag = "1")]
    pub kind: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub exit_number: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub exit_angle: Option<i32>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavRoad {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavLane {
    #[prost(message, repeated, tag = "1")]
    pub directions: Vec<NavLaneDirection>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavLaneDirection {
    /// See [`crate::ids::lane_shape`].
    #[prost(int32, optional, tag = "1")]
    pub shape: Option<i32>,
    #[prost(bool, optional, tag = "2")]
    pub highlighted: Option<bool>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavCue {
    #[prost(string, repeated, tag = "1")]
    pub texts: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavDestination {
    #[prost(string, optional, tag = "1")]
    pub address: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavPosition {
    #[prost(message, optional, tag = "1")]
    pub step: Option<NavStepDistance>,
    #[prost(message, repeated, tag = "2")]
    pub destinations: Vec<NavDestinationDistance>,
    #[prost(message, optional, tag = "3")]
    pub road: Option<NavRoad>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavStepDistance {
    #[prost(message, optional, tag = "1")]
    pub distance: Option<NavDistance>,
    #[prost(int64, optional, tag = "2")]
    pub seconds: Option<i64>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavDestinationDistance {
    #[prost(message, optional, tag = "1")]
    pub distance: Option<NavDistance>,
    /// Time of arrival as text.
    #[prost(string, optional, tag = "2")]
    pub arrival: Option<String>,
    #[prost(int64, optional, tag = "3")]
    pub seconds: Option<i64>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct NavDistance {
    #[prost(int32, optional, tag = "1")]
    pub meters: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub display: Option<String>,
    /// See [`crate::ids::distance_unit`].
    #[prost(int32, optional, tag = "3")]
    pub unit: Option<i32>,
}

/// Decodes a message body, mapping errors to [`crate::Error`].
pub fn decode<M: Message + Default>(body: &[u8]) -> Result<M, crate::Error> {
    M::decode(body).map_err(|e| crate::Error::Decode(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_fields_are_encoded() {
        assert_eq!(ServiceEntry { id: 0, ..Default::default() }.encode_to_vec(), vec![0x08, 0x00]);
        // sint32 uses zigzag encoding
        let open = ChannelOpenRequest { priority: -1, service_id: 3 };
        assert_eq!(open.encode_to_vec(), vec![0x08, 0x01, 0x10, 0x03]);
    }

    #[test]
    fn fuel_types_and_connectors_in_both_encodings() {
        let expected = SensorService { fuel_types: vec![10, 77], ev_connectors: vec![2, 5, 101], ..Default::default() };
        let single = [0x18, 10, 0x18, 77, 0x20, 2, 0x20, 5, 0x20, 101];
        let packed = [0x1a, 2, 10, 77, 0x22, 3, 2, 5, 101];
        assert_eq!(SensorService::decode(&single[..]).unwrap(), expected);
        assert_eq!(SensorService::decode(&packed[..]).unwrap(), expected);
        assert_eq!(expected.encode_to_vec(), single);
        assert_eq!(SensorService::decode(&[][..]).unwrap(), SensorService::default());
    }

    #[test]
    fn negative_status_roundtrip() {
        let r = StatusReply { status: -18 };
        assert_eq!(decode::<StatusReply>(&r.encode_to_vec()).unwrap().status, -18);
    }

    #[test]
    fn keycodes_packed() {
        let k = KeyBindingRequest { keycodes: vec![3, 4] };
        assert_eq!(k.encode_to_vec(), vec![0x0a, 0x02, 0x03, 0x04]);
    }
}
