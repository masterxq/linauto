//! Technical details of the connection for the page of the settings that
//! shows them (`Diagnostics` of `org.linauto.Session1`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use linauto_protocol::ids::audio_stream;
use linauto_protocol::phone::CarServices;
use zbus::{OwnedVariant, Variant};

/// A connection this soon after the last one counts as the same drive.
const SAME_DRIVE: Duration = Duration::from_secs(120);

/// `None` without a car.
pub type Shared = Arc<Mutex<Option<Details>>>;

#[derive(Debug, Clone)]
pub struct Details {
    pub transport: &'static str,
    pub since: Instant,
    /// Connections before this one during the same drive.
    pub reconnects: u32,
    /// Bytes sent to the car.
    pub sent: u64,
    /// Pictures sent, dropped, and on the way to the car.
    pub pictures: u64,
    pub dropped: u64,
    pub in_flight: u32,
    /// Encoded picture and its visible part.
    pub picture: (u32, u32),
    pub visible: (u32, u32),
    pub fps: u32,
    /// Sample rate and channels, by the audio stream; the microphone.
    pub audio: Vec<(i32, u32, u32)>,
    pub microphone: (u32, u32),
    pub microphone_open: bool,
    /// Sensors the car offers.
    pub sensors: Vec<i32>,
    /// Who says whether it is night: "car", "sun" or nobody.
    pub night_source: &'static str,
}

impl Details {
    pub fn new(transport: &'static str, reconnects: u32, services: &CarServices) -> Self {
        Self {
            transport,
            since: Instant::now(),
            reconnects,
            sent: 0,
            pictures: 0,
            dropped: 0,
            in_flight: 0,
            picture: (0, 0),
            visible: (0, 0),
            fps: 0,
            audio: services.audio.iter().map(|a| (a.stream, a.format.rate, a.format.channels)).collect(),
            microphone: services.microphone.as_ref().map_or((0, 0), |m| (m.format.rate, m.format.channels)),
            microphone_open: false,
            sensors: services.sensors.as_ref().map(|s| s.types.clone()).unwrap_or_default(),
            night_source: "",
        }
    }

    pub fn map(&self) -> HashMap<String, OwnedVariant> {
        let stream = |wanted: i32| self.audio.iter().find(|a| a.0 == wanted).map_or((0, 0), |a| (a.1, a.2));
        let mut m = HashMap::new();
        let mut put = |k: &str, v: Variant<'_>| {
            if let Ok(v) = v.try_to_owned() {
                m.insert(k.to_string(), v);
            }
        };
        put("Version", linauto_capture::version().into());
        put("Transport", self.transport.into());
        put("Seconds", self.since.elapsed().as_secs().into());
        put("Reconnects", self.reconnects.into());
        put("SentBytes", self.sent.into());
        put("Pictures", self.pictures.into());
        put("Dropped", self.dropped.into());
        put("InFlight", self.in_flight.into());
        put("Picture", self.picture.into());
        put("Visible", self.visible.into());
        put("PictureRate", self.fps.into());
        put("Media", stream(audio_stream::MEDIA).into());
        put("Guidance", stream(audio_stream::GUIDANCE).into());
        put("Microphone", self.microphone.into());
        put("MicrophoneOpen", self.microphone_open.into());
        put("Sensors", self.sensors.clone().into());
        put("NightSource", self.night_source.into());
        m
    }
}

/// Counts the connections of one drive.
#[derive(Default)]
pub struct Drive {
    ended: Option<Instant>,
    reconnects: u32,
}

impl Drive {
    /// A car connected; how often it did before during this drive.
    pub fn connected(&mut self, now: Instant) -> u32 {
        self.reconnects = match self.ended {
            Some(t) if now.duration_since(t) <= SAME_DRIVE => self.reconnects + 1,
            _ => 0,
        };
        self.reconnects
    }

    pub fn ended(&mut self, now: Instant) {
        self.ended = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnects_of_a_drive() {
        let t = Instant::now();
        let mut d = Drive::default();
        assert_eq!(d.connected(t), 0);
        d.ended(t);
        assert_eq!(d.connected(t + Duration::from_secs(5)), 1);
        d.ended(t + Duration::from_secs(60));
        assert_eq!(d.connected(t + Duration::from_secs(70)), 2);
        d.ended(t + Duration::from_secs(80));
        assert_eq!(d.connected(t + Duration::from_secs(1000)), 0);
    }
}
