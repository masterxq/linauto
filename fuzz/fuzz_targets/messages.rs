#![no_main]
//! Decoding of every message body the phone accepts from a car.

use libfuzzer_sys::fuzz_target;
use linauto_protocol::messages::*;
use prost::Message;

fuzz_target!(|data: &[u8]| {
    let _ = DiscoveryResponse::decode(data);
    let _ = InputReport::decode(data);
    let _ = SensorBatch::decode(data);
    let _ = MediaConfig::decode(data);
    let _ = MediaAck::decode(data);
    let _ = AudioFocusNotification::decode(data);
    let _ = VideoFocusNotification::decode(data);
    let _ = MicResponse::decode(data);
    let _ = PingRequest::decode(data);
});
