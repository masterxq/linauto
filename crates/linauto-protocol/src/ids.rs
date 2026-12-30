//! Message identifiers. Every message body starts with a big endian u16 id.

/// Control channel (channel 0) and the channel control messages that are
/// sent with [`crate::frame::FLAG_CONTROL`] on service channels.
pub mod control {
    pub const VERSION_REQUEST: u16 = 1;
    pub const VERSION_RESPONSE: u16 = 2;
    pub const TLS_HANDSHAKE: u16 = 3;
    pub const AUTH_COMPLETE: u16 = 4;
    pub const DISCOVERY_REQUEST: u16 = 5;
    pub const DISCOVERY_RESPONSE: u16 = 6;
    pub const CHANNEL_OPEN_REQUEST: u16 = 7;
    pub const CHANNEL_OPEN_RESPONSE: u16 = 8;
    pub const CHANNEL_CLOSE: u16 = 9;
    pub const PING_REQUEST: u16 = 11;
    pub const PING_RESPONSE: u16 = 12;
    pub const NAV_FOCUS_REQUEST: u16 = 13;
    pub const NAV_FOCUS_NOTIFICATION: u16 = 14;
    pub const BYEBYE_REQUEST: u16 = 15;
    pub const BYEBYE_RESPONSE: u16 = 16;
    pub const VOICE_SESSION: u16 = 17;
    pub const AUDIO_FOCUS_REQUEST: u16 = 18;
    pub const AUDIO_FOCUS_NOTIFICATION: u16 = 19;
    pub const BATTERY_STATUS: u16 = 23;
    pub const CALL_AVAILABILITY: u16 = 24;
}

/// Media channels (video and audio sinks of the car, microphone source).
pub mod media {
    pub const DATA: u16 = 0x0000;
    pub const CODEC_CONFIG: u16 = 0x0001;
    pub const SETUP: u16 = 0x8000;
    pub const START: u16 = 0x8001;
    pub const STOP: u16 = 0x8002;
    pub const CONFIG: u16 = 0x8003;
    pub const ACK: u16 = 0x8004;
    pub const MIC_REQUEST: u16 = 0x8005;
    pub const MIC_RESPONSE: u16 = 0x8006;
    pub const VIDEO_FOCUS_REQUEST: u16 = 0x8007;
    pub const VIDEO_FOCUS_NOTIFICATION: u16 = 0x8008;
    pub const UI_CONFIG_REQUEST: u16 = 0x8009;
    pub const UI_CONFIG_REPLY: u16 = 0x800a;
    pub const AUDIO_UNDERFLOW: u16 = 0x800b;
}

/// Input channel of the car.
pub mod input {
    pub const REPORT: u16 = 0x8001;
    pub const KEY_BINDING_REQUEST: u16 = 0x8002;
    pub const KEY_BINDING_RESPONSE: u16 = 0x8003;
    pub const FEEDBACK: u16 = 0x8004;
}

/// Sensor channel of the car.
pub mod sensor {
    pub const REQUEST: u16 = 0x8001;
    pub const RESPONSE: u16 = 0x8002;
    pub const BATCH: u16 = 0x8003;
    pub const ERROR: u16 = 0x8004;
}

/// Phone status channel (calls on displays of the car).
pub mod phone_status {
    pub const STATUS: u16 = 0x8001;
    /// Car to phone: a key for the call shown.
    pub const INPUT: u16 = 0x8002;
}

/// State of a call of [`crate::messages::PhoneCall`].
pub mod call_state {
    pub const IN_CALL: i32 = 1;
    pub const ON_HOLD: i32 = 2;
    pub const INCOMING: i32 = 4;
}

/// Keys of [`phone_status::INPUT`].
pub mod cluster_key {
    pub const ENTER: i32 = 5;
    pub const BACK: i32 = 6;
    pub const CALL: i32 = 7;
}

/// Navigation status channel (instrument cluster of the car).
pub mod navigation {
    /// Car to phone: send what is known (again), or nothing for now.
    pub const START: u16 = 0x8001;
    pub const STOP: u16 = 0x8002;
    pub const STATUS: u16 = 0x8003;
    /// Older form: one turn and the distance to it.
    pub const TURN: u16 = 0x8004;
    pub const DISTANCE: u16 = 0x8005;
    /// Newer form: steps with lanes, distances and the time of arrival.
    pub const STATE: u16 = 0x8006;
    pub const POSITION: u16 = 0x8007;
}

/// Who guides: the navigation of the car or that of the phone.
pub mod nav_focus {
    pub const NATIVE: i32 = 1;
    pub const PROJECTED: i32 = 2;
}

pub mod navigation_status {
    pub const UNAVAILABLE: i32 = 0;
    pub const ACTIVE: i32 = 1;
    pub const INACTIVE: i32 = 2;
    pub const REROUTING: i32 = 3;
}

/// What an instrument cluster shows of a turn.
pub mod cluster_type {
    /// Pictures the phone draws.
    pub const IMAGE: i32 = 1;
    /// Pictures of its own, chosen by the kind of the turn.
    pub const ENUM: i32 = 2;
}

/// Manoeuvres of the newer navigation messages.
pub mod maneuver {
    pub const UNKNOWN: i32 = 0;
    pub const DEPART: i32 = 1;
    pub const NAME_CHANGE: i32 = 2;
    pub const KEEP_LEFT: i32 = 3;
    pub const KEEP_RIGHT: i32 = 4;
    pub const SLIGHT_LEFT: i32 = 5;
    pub const SLIGHT_RIGHT: i32 = 6;
    pub const TURN_LEFT: i32 = 7;
    pub const TURN_RIGHT: i32 = 8;
    pub const SHARP_LEFT: i32 = 9;
    pub const SHARP_RIGHT: i32 = 10;
    pub const U_TURN_LEFT: i32 = 11;
    pub const U_TURN_RIGHT: i32 = 12;
    pub const ON_RAMP_LEFT: i32 = 15;
    pub const ON_RAMP_RIGHT: i32 = 16;
    pub const OFF_RAMP_LEFT: i32 = 23;
    pub const OFF_RAMP_RIGHT: i32 = 24;
    pub const FORK_LEFT: i32 = 25;
    pub const FORK_RIGHT: i32 = 26;
    pub const MERGE_LEFT: i32 = 27;
    pub const MERGE_RIGHT: i32 = 28;
    pub const MERGE: i32 = 29;
    pub const ROUNDABOUT_ENTER: i32 = 30;
    pub const ROUNDABOUT_EXIT: i32 = 31;
    pub const ROUNDABOUT_CLOCKWISE: i32 = 32;
    pub const ROUNDABOUT_CLOCKWISE_ANGLE: i32 = 33;
    pub const ROUNDABOUT_COUNTERCLOCKWISE: i32 = 34;
    pub const ROUNDABOUT_COUNTERCLOCKWISE_ANGLE: i32 = 35;
    pub const STRAIGHT: i32 = 36;
    pub const FERRY: i32 = 37;
    pub const FERRY_TRAIN: i32 = 38;
    pub const DESTINATION: i32 = 39;
    pub const DESTINATION_LEFT: i32 = 41;
    pub const DESTINATION_RIGHT: i32 = 42;
}

/// Kinds of turns of the older navigation messages; the side is sent
/// separately.
pub mod turn_event {
    pub const UNKNOWN: i32 = 0;
    pub const DEPART: i32 = 1;
    pub const NAME_CHANGE: i32 = 2;
    pub const SLIGHT_TURN: i32 = 3;
    pub const TURN: i32 = 4;
    pub const SHARP_TURN: i32 = 5;
    pub const U_TURN: i32 = 6;
    pub const ON_RAMP: i32 = 7;
    pub const OFF_RAMP: i32 = 8;
    pub const FORK: i32 = 9;
    pub const MERGE: i32 = 10;
    pub const ROUNDABOUT_ENTER: i32 = 11;
    pub const ROUNDABOUT_EXIT: i32 = 12;
    pub const ROUNDABOUT: i32 = 13;
    pub const STRAIGHT: i32 = 14;
    pub const FERRY: i32 = 16;
    pub const FERRY_TRAIN: i32 = 17;
    pub const DESTINATION: i32 = 19;
}

pub mod turn_side {
    pub const LEFT: i32 = 1;
    pub const RIGHT: i32 = 2;
    pub const UNSPECIFIED: i32 = 3;
}

pub mod lane_shape {
    pub const UNKNOWN: i32 = 0;
    pub const STRAIGHT: i32 = 1;
    pub const SLIGHT_LEFT: i32 = 2;
    pub const SLIGHT_RIGHT: i32 = 3;
    pub const LEFT: i32 = 4;
    pub const RIGHT: i32 = 5;
    pub const SHARP_LEFT: i32 = 6;
    pub const SHARP_RIGHT: i32 = 7;
    pub const U_TURN_LEFT: i32 = 8;
    pub const U_TURN_RIGHT: i32 = 9;
}

/// Units of a displayed distance; `_P1`: with one decimal.
pub mod distance_unit {
    pub const METERS: i32 = 1;
    pub const KILOMETERS: i32 = 2;
    pub const KILOMETERS_P1: i32 = 3;
    pub const MILES: i32 = 4;
    pub const MILES_P1: i32 = 5;
    pub const FEET: i32 = 6;
}

pub mod bluetooth {
    pub const PAIRING_REQUEST: u16 = 0x8001;
    pub const PAIRING_RESPONSE: u16 = 0x8002;
    pub const AUTH_DATA: u16 = 0x8003;
    pub const AUTH_RESULT: u16 = 0x8004;
}

pub mod pairing_method {
    pub const OUT_OF_BAND: i32 = 1;
    pub const NUMERIC_COMPARISON: i32 = 2;
    pub const PASSKEY_ENTRY: i32 = 3;
    pub const PIN: i32 = 4;
}

/// Media codec identifiers.
pub mod codec {
    pub const AUDIO_PCM: i32 = 1;
    pub const AUDIO_AAC_LC: i32 = 2;
    pub const VIDEO_H264_BP: i32 = 3;
    pub const AUDIO_AAC_LC_ADTS: i32 = 4;
    pub const VIDEO_VP9: i32 = 5;
    pub const VIDEO_AV1: i32 = 6;
    pub const VIDEO_H265: i32 = 7;
}

/// Status codes used in responses.
pub mod status {
    pub const SUCCESS: i32 = 0;
    pub const NO_COMPATIBLE_VERSION: i32 = -1;
    pub const INVALID_SERVICE: i32 = -4;
    pub const INVALID_CHANNEL: i32 = -5;
    pub const INTERNAL_ERROR: i32 = -7;
    pub const INVALID_SENSOR: i32 = -9;
    /// The car is busy; it is asked again later.
    pub const BLUETOOTH_PAIRING_DELAYED: i32 = -10;
    pub const BLUETOOTH_UNAVAILABLE: i32 = -11;
    pub const BLUETOOTH_INVALID_ADDRESS: i32 = -12;
    pub const BLUETOOTH_INVALID_PAIRING_METHOD: i32 = -13;
    pub const BLUETOOTH_INVALID_AUTH_DATA: i32 = -14;
    pub const BLUETOOTH_AUTH_DATA_MISMATCH: i32 = -15;
    pub const BLUETOOTH_HFP_ANOTHER_CONNECTION: i32 = -16;
    pub const BLUETOOTH_HFP_CONNECTION_FAILURE: i32 = -17;
    pub const KEYCODE_NOT_BOUND: i32 = -18;

    /// An answer of the Bluetooth service in words, for the log.
    pub fn bluetooth_name(status: i32) -> String {
        let name = match status {
            BLUETOOTH_PAIRING_DELAYED => "pairing delayed",
            BLUETOOTH_UNAVAILABLE => "Bluetooth is not available",
            BLUETOOTH_INVALID_ADDRESS => "invalid address",
            BLUETOOTH_INVALID_PAIRING_METHOD => "invalid pairing method",
            BLUETOOTH_INVALID_AUTH_DATA => "invalid authentication data",
            BLUETOOTH_AUTH_DATA_MISMATCH => "authentication data differs",
            BLUETOOTH_HFP_ANOTHER_CONNECTION => "hands-free is connected to another phone",
            BLUETOOTH_HFP_CONNECTION_FAILURE => "hands-free connection failed",
            _ => "unknown reason",
        };
        format!("{name} ({status})")
    }
}

/// Audio stream types of car audio sinks.
pub mod audio_stream {
    pub const GUIDANCE: i32 = 1;
    pub const SYSTEM: i32 = 2;
    pub const MEDIA: i32 = 3;
    pub const TELEPHONY: i32 = 4;
}

/// Audio focus requests (phone to car).
pub mod focus_request {
    pub const GAIN: i32 = 1;
    pub const GAIN_TRANSIENT: i32 = 2;
    pub const GAIN_TRANSIENT_MAY_DUCK: i32 = 3;
    pub const RELEASE: i32 = 4;
}

/// Audio focus states (car to phone).
pub mod focus_state {
    pub const GAIN: i32 = 1;
    pub const GAIN_TRANSIENT: i32 = 2;
    pub const LOSS: i32 = 3;
    pub const LOSS_TRANSIENT_CAN_DUCK: i32 = 4;
    pub const LOSS_TRANSIENT: i32 = 5;
    pub const GAIN_MEDIA_ONLY: i32 = 6;
    pub const GAIN_TRANSIENT_GUIDANCE_ONLY: i32 = 7;
}

/// Video focus modes.
pub mod video_focus {
    pub const PROJECTED: i32 = 1;
    pub const NATIVE: i32 = 2;
    pub const NATIVE_TRANSIENT: i32 = 3;
    pub const PROJECTED_NO_INPUT: i32 = 4;
}

/// Sensor types.
pub mod sensor_type {
    pub const LOCATION: i32 = 1;
    pub const COMPASS: i32 = 2;
    pub const SPEED: i32 = 3;
    pub const RPM: i32 = 4;
    pub const ODOMETER: i32 = 5;
    pub const FUEL: i32 = 6;
    pub const PARKING_BRAKE: i32 = 7;
    pub const GEAR: i32 = 8;
    pub const NIGHT_MODE: i32 = 10;
    pub const ENVIRONMENT: i32 = 11;
    pub const DRIVING_STATUS: i32 = 13;
    pub const DEAD_RECKONING: i32 = 14;
    pub const LIGHT: i32 = 17;
    pub const ACCELEROMETER: i32 = 19;
    pub const GYROSCOPE: i32 = 20;
    pub const SATELLITES: i32 = 21;
}

/// State of a sensor in a sensor error message.
pub mod sensor_error {
    pub const OK: i32 = 1;
    pub const TRANSIENT: i32 = 2;
    pub const PERMANENT: i32 = 3;
}

/// Gears; 1 to 10 are the forward gears.
pub mod gear {
    pub const NEUTRAL: i32 = 0;
    pub const DRIVE: i32 = 100;
    pub const PARK: i32 = 101;
    pub const REVERSE: i32 = 102;
}

pub mod head_light {
    pub const OFF: i32 = 1;
    pub const ON: i32 = 2;
    pub const HIGH: i32 = 3;
}

pub mod turn_indicator {
    pub const NONE: i32 = 1;
    pub const LEFT: i32 = 2;
    pub const RIGHT: i32 = 3;
}

/// Bits that tell what the position of the car is made from.
pub mod location_source {
    pub const PRIOR_LOCATIONS: u32 = 1;
    pub const GYROSCOPE: u32 = 2;
    pub const ACCELEROMETER: u32 = 4;
    pub const COMPASS: u32 = 8;
    pub const WHEEL_SPEED: u32 = 16;
    pub const STEERING_ANGLE: u32 = 32;
    pub const CAR_SPEED: u32 = 64;
    pub const DEAD_RECKONED: u32 = 128;
    /// Satellites only.
    pub const RAW: u32 = 256;
}

/// What the car runs on, as listed with its sensors.
pub mod fuel_type {
    pub const UNKNOWN: i32 = 0;
    pub const UNLEADED: i32 = 1;
    pub const LEADED: i32 = 2;
    pub const DIESEL_1: i32 = 3;
    pub const DIESEL_2: i32 = 4;
    pub const BIODIESEL: i32 = 5;
    pub const E85: i32 = 6;
    pub const LPG: i32 = 7;
    pub const CNG: i32 = 8;
    pub const LNG: i32 = 9;
    pub const ELECTRIC: i32 = 10;
    pub const HYDROGEN: i32 = 11;
    pub const OTHER: i32 = 12;
}

/// Charging inlets of the car, as listed with its sensors. 10 and 11 exist
/// too; sources differ in what they mean.
pub mod ev_connector {
    pub const UNKNOWN: i32 = 0;
    /// Type 1.
    pub const J1772: i32 = 1;
    /// Type 2.
    pub const MENNEKES: i32 = 2;
    pub const CHADEMO: i32 = 3;
    /// CCS on the base of type 1.
    pub const COMBO_1: i32 = 4;
    /// CCS on the base of type 2.
    pub const COMBO_2: i32 = 5;
    pub const TESLA_ROADSTER: i32 = 6;
    pub const TESLA_HPWC: i32 = 7;
    pub const TESLA_SUPERCHARGER: i32 = 8;
    pub const GBT: i32 = 9;
    pub const NACS: i32 = 14;
    pub const OTHER: i32 = 101;
}

/// Bits of the driving status sensor.
pub mod driving_status {
    pub const UNRESTRICTED: i32 = 0;
    pub const NO_VIDEO: i32 = 1;
    pub const NO_KEYBOARD_INPUT: i32 = 2;
    pub const NO_VOICE_INPUT: i32 = 4;
    pub const NO_CONFIG: i32 = 8;
    pub const LIMIT_MESSAGE_LEN: i32 = 16;
}

/// Touch actions (Android MotionEvent action values).
pub mod touch_action {
    pub const DOWN: i32 = 0;
    pub const UP: i32 = 1;
    pub const MOVED: i32 = 2;
    pub const POINTER_DOWN: i32 = 5;
    pub const POINTER_UP: i32 = 6;
}

/// Reasons sent with a bye-bye request.
pub mod byebye {
    pub const USER_SELECTION: i32 = 1;
    pub const DEVICE_SWITCH: i32 = 2;
    pub const NOT_SUPPORTED: i32 = 3;
    pub const NOT_CURRENTLY_SUPPORTED: i32 = 4;
    pub const PROBE_SUPPORTED: i32 = 5;
}

/// Video resolutions offered by the car.
pub mod resolution {
    /// Returns width and height for a resolution code.
    pub fn size(code: i32) -> Option<(u32, u32)> {
        Some(match code {
            1 => (800, 480),
            2 => (1280, 720),
            3 => (1920, 1080),
            4 => (2560, 1440),
            5 => (3840, 2160),
            6 => (720, 1280),
            7 => (1080, 1920),
            8 => (1440, 2560),
            9 => (2160, 3840),
            _ => return None,
        })
    }
}

/// Frame rate codes.
pub mod frame_rate {
    pub const FPS_60: i32 = 1;
    pub const FPS_30: i32 = 2;

    pub fn fps(code: i32) -> u32 {
        if code == FPS_60 { 60 } else { 30 }
    }
}

/// Android key codes the car reports through the input channel.
pub mod keycode {
    pub const HOME: u32 = 3;
    pub const BACK: u32 = 4;
    pub const CALL: u32 = 5;
    pub const ENDCALL: u32 = 6;
    pub const DPAD_UP: u32 = 19;
    pub const DPAD_DOWN: u32 = 20;
    pub const DPAD_LEFT: u32 = 21;
    pub const DPAD_RIGHT: u32 = 22;
    pub const DPAD_CENTER: u32 = 23;
    pub const ENTER: u32 = 66;
    pub const SEARCH: u32 = 84;
    pub const MEDIA_PLAY_PAUSE: u32 = 85;
    pub const MEDIA_STOP: u32 = 86;
    pub const MEDIA_NEXT: u32 = 87;
    pub const MEDIA_PREVIOUS: u32 = 88;
    pub const MEDIA_PLAY: u32 = 126;
    pub const MEDIA_PAUSE: u32 = 127;
    pub const CONTACTS: u32 = 207;
    pub const MUSIC: u32 = 209;
    pub const VOICE_ASSIST: u32 = 231;
    pub const ROTARY_CONTROLLER: u32 = 65536;
    pub const MEDIA: u32 = 65537;
    pub const NAVIGATION: u32 = 65538;
    pub const RADIO: u32 = 65539;
    pub const TEL: u32 = 65540;
}
