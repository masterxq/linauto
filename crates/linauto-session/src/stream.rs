//! Flow control of the video stream towards the car.
//!
//! The car accepts a fixed number of unacknowledged units (codec
//! configuration and pictures). The compositor produces a picture only with
//! a credit from the session; units that do not fit yet wait in a short
//! queue here. Head units reset their decoder while they show their own
//! screen: on the way back the stream starts over with the codec
//! configuration and a keyframe, and a watchdog does the same when the car
//! stops acknowledging.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use linauto_ipc::ToCompositor;
use linauto_protocol::phone::PhoneSession;
use linauto_protocol::Error;

/// Without an acknowledgement for this long the stream starts over.
const ACK_TIMEOUT: Duration = Duration::from_secs(2);
/// Without any unit for this long (the compositor sends one per second at
/// least) the credit got lost: the stream starts over.
const SEND_TIMEOUT: Duration = Duration::from_secs(3);
/// Restarts without an acknowledgement in between before the channel is
/// set up anew.
const RESTARTS_BEFORE_SETUP: u32 = 3;
/// Restarts after which the compositor still delivered no picture, with
/// nothing in flight to the car, before it is replaced by a new one.
const QUIET_RESTARTS_BEFORE_NEW_SOURCE: u32 = 1;

enum Unit {
    Config(Vec<u8>),
    Picture { timestamp_us: u64, data: Vec<u8> },
}

/// What the watchdog asks for.
#[derive(Debug, PartialEq)]
pub enum Recovery {
    None,
    /// Send these to the compositor.
    Restart(Vec<ToCompositor>),
    /// The channel is being set up again; wait for its media
    /// configuration, then call [`VideoStream::on_started`].
    Setup,
    /// The compositor delivers no pictures: end it and start a new one,
    /// then call [`VideoStream::on_source_restarted`].
    NewSource,
}

pub struct VideoStream {
    pub channel: u8,
    queue: VecDeque<Unit>,
    /// Codec configuration (SPS/PPS) of the stream.
    config: Option<Vec<u8>>,
    started: bool,
    /// The car shows the projection.
    projected: bool,
    /// Pictures are held back (phone locked and projection not allowed).
    blocked: bool,
    /// Pictures up to the next keyframe are dropped.
    await_keyframe: bool,
    /// Start of the current wait for an acknowledgement.
    waiting_since: Instant,
    last_sent: Instant,
    restarts: u32,
    /// Restarts since the last picture of the compositor that went into
    /// the stream, each after a time without any unit in flight.
    quiet_restarts: u32,
    pub pictures: u64,
    pub dropped: u64,
}

fn has_parameter_sets(data: &[u8]) -> bool {
    linauto_encode::nal_units(data).iter().any(|n| linauto_encode::nal_type(n) == Some(7))
}

impl VideoStream {
    pub fn new(channel: u8) -> Self {
        let now = Instant::now();
        Self {
            channel,
            queue: VecDeque::new(),
            config: None,
            started: false,
            projected: true,
            blocked: false,
            await_keyframe: false,
            waiting_since: now,
            last_sent: now,
            restarts: 0,
            quiet_restarts: 0,
            pictures: 0,
            dropped: 0,
        }
    }

    /// The compositor should produce pictures.
    pub fn producing(&self) -> bool {
        self.started && self.projected && !self.blocked
    }

    fn run_command(&self) -> ToCompositor {
        if self.producing() { ToCompositor::Start } else { ToCompositor::Stop }
    }

    /// Sends queued units while the car has room for them.
    fn flush(&mut self, phone: &mut PhoneSession) -> Result<(), Error> {
        while !self.queue.is_empty() && phone.media_can_send(self.channel) {
            if phone.media_unacked(self.channel) == 0 {
                self.waiting_since = Instant::now();
            }
            match self.queue.pop_front().unwrap() {
                Unit::Config(c) => phone.media_codec_config(self.channel, &c)?,
                Unit::Picture { timestamp_us, data } => {
                    phone.media_send(self.channel, timestamp_us, &data)?;
                    self.pictures += 1;
                }
            }
            self.last_sent = Instant::now();
        }
        Ok(())
    }

    /// Starts over: forgets what is in flight, codec configuration first,
    /// then a keyframe. Returns the messages for the compositor.
    fn restart(&mut self, phone: &mut PhoneSession) -> Result<Vec<ToCompositor>, Error> {
        phone.media_reset_credit(self.channel)?;
        self.queue.clear();
        let max = phone.media_max_unacked(self.channel);
        let mut reserved = 0;
        if let Some(c) = &self.config {
            self.queue.push_back(Unit::Config(c.clone()));
            reserved = 1;
        }
        self.await_keyframe = self.config.is_some();
        let now = Instant::now();
        self.waiting_since = now;
        self.last_sent = now;
        self.flush(phone)?;
        // With a single unit in flight the picture waits for the
        // acknowledgement of the configuration.
        Ok(vec![ToCompositor::SetCredit(max.saturating_sub(reserved).max(1)), ToCompositor::Keyframe, self.run_command()])
    }

    /// The stream was started (media start sent after the car accepted the
    /// setup).
    pub fn on_started(&mut self, phone: &mut PhoneSession) -> Result<Vec<ToCompositor>, Error> {
        self.started = true;
        self.quiet_restarts = 0;
        self.restart(phone)
    }

    /// A new video source replaced one that ended; the car keeps what it
    /// has in flight.
    pub fn on_source_restarted(&mut self, phone: &PhoneSession) -> Vec<ToCompositor> {
        self.queue.retain(|u| matches!(u, Unit::Config(_)));
        self.await_keyframe = self.config.is_some();
        self.quiet_restarts = 0;
        let now = Instant::now();
        self.last_sent = now;
        self.waiting_since = now;
        let free = phone.media_max_unacked(self.channel).saturating_sub(phone.media_unacked(self.channel) + self.queue.len() as u32);
        if !self.started {
            return Vec::new();
        }
        vec![ToCompositor::SetCredit(free), ToCompositor::Keyframe, self.run_command()]
    }

    pub fn on_config(&mut self, phone: &mut PhoneSession, config: Vec<u8>) -> Result<(), Error> {
        self.config = Some(config.clone());
        if self.started {
            self.queue.push_back(Unit::Config(config));
            self.flush(phone)?;
        }
        Ok(())
    }

    /// A picture from the compositor; returns messages for it.
    pub fn on_picture(&mut self, phone: &mut PhoneSession, timestamp_us: u64, keyframe: bool, data: Vec<u8>) -> Result<Vec<ToCompositor>, Error> {
        if !self.producing() || (self.await_keyframe && !keyframe) {
            // Made before the car left the projection, or a picture that
            // refers to what the car's decoder no longer has.
            self.dropped += 1;
            return Ok(Vec::new());
        }
        let data = match (&self.config, keyframe) {
            // The parameter sets go in front of every keyframe: a decoder
            // that was reset in between can start from it.
            (Some(c), true) if !has_parameter_sets(&data) => {
                let mut d = Vec::with_capacity(c.len() + data.len());
                d.extend_from_slice(c);
                d.extend_from_slice(&data);
                d
            }
            _ => data,
        };
        if keyframe {
            self.await_keyframe = false;
        }
        self.quiet_restarts = 0;
        self.queue.push_back(Unit::Picture { timestamp_us, data });
        self.flush(phone)?;
        let mut out = Vec::new();
        let max = phone.media_max_unacked(self.channel) as usize;
        let pictures = self.queue.iter().filter(|u| matches!(u, Unit::Picture { .. })).count();
        if pictures > max.max(1) {
            // More than the car takes: the credits got out of step. Keep
            // the newest picture's place for a keyframe.
            log::warn!("video: {pictures} pictures waiting, dropping them");
            self.queue.retain(|u| matches!(u, Unit::Config(_)));
            self.dropped += pictures as u64;
            self.await_keyframe = true;
            out.push(ToCompositor::Keyframe);
        }
        Ok(out)
    }

    /// The car acknowledged a unit.
    pub fn on_ack(&mut self, phone: &mut PhoneSession) -> Result<Vec<ToCompositor>, Error> {
        self.restarts = 0;
        self.waiting_since = Instant::now();
        let had_queue = !self.queue.is_empty();
        self.flush(phone)?;
        // A unit that waited took the place; otherwise the compositor may
        // make the next picture.
        Ok(if had_queue { Vec::new() } else { vec![ToCompositor::Credit(1)] })
    }

    /// Video focus from the car: `native` while it shows its own screen.
    pub fn on_focus(&mut self, phone: &mut PhoneSession, native: bool) -> Result<Vec<ToCompositor>, Error> {
        if native {
            self.projected = false;
            self.queue.retain(|u| matches!(u, Unit::Config(_)));
            return Ok(vec![ToCompositor::Stop]);
        }
        if !self.projected {
            self.projected = true;
            if self.started {
                return self.restart(phone);
            }
            return Ok(Vec::new());
        }
        Ok(vec![ToCompositor::Keyframe])
    }

    /// Phone lock state, if projection is not allowed while locked.
    pub fn set_blocked(&mut self, blocked: bool) -> Option<ToCompositor> {
        if self.blocked == blocked {
            return None;
        }
        self.blocked = blocked;
        self.started.then(|| self.run_command())
    }

    /// Called regularly.
    pub fn watchdog(&mut self, phone: &mut PhoneSession) -> Result<Recovery, Error> {
        self.watchdog_at(phone, Instant::now())
    }

    fn watchdog_at(&mut self, phone: &mut PhoneSession, now: Instant) -> Result<Recovery, Error> {
        if !self.producing() {
            return Ok(Recovery::None);
        }
        let unacked = phone.media_unacked(self.channel);
        let stalled = if unacked > 0 {
            now.duration_since(self.waiting_since) > ACK_TIMEOUT
        } else {
            now.duration_since(self.last_sent) > SEND_TIMEOUT
        };
        if !stalled {
            return Ok(Recovery::None);
        }
        if unacked == 0 && self.queue.iter().all(|u| matches!(u, Unit::Config(_))) {
            // Nothing in flight and nothing waiting: the compositor made no
            // picture although it has credit (the keepalive makes one per
            // second). Once starting over did not help, it is replaced.
            if self.quiet_restarts >= QUIET_RESTARTS_BEFORE_NEW_SOURCE {
                log::warn!("video: no picture from the compositor after starting over, replacing it");
                self.quiet_restarts = 0;
                self.restarts = 0;
                self.last_sent = now;
                self.waiting_since = now;
                return Ok(Recovery::NewSource);
            }
            self.quiet_restarts += 1;
        }
        self.restarts += 1;
        if self.restarts > RESTARTS_BEFORE_SETUP {
            log::warn!("video: no acknowledgement after {RESTARTS_BEFORE_SETUP} restarts, setting the channel up again");
            self.restarts = 0;
            self.started = false;
            self.queue.clear();
            phone.media_setup(self.channel)?;
            return Ok(Recovery::Setup);
        }
        log::warn!("video: stream stalled ({unacked} unacknowledged), starting over with codec configuration and keyframe");
        Ok(Recovery::Restart(self.restart(phone)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use linauto_protocol::identity;
    use linauto_protocol::phone::{Event, PhoneConfig};
    use linauto_protocol::sim::{HeadUnit, HeadUnitConfig, SimEvent, CH_VIDEO};
    use linauto_protocol::tls::{PeerVerify, TlsConfig};

    const SPS: &[u8] = b"\0\0\0\x01\x67\x42sps\0\0\0\x01\x68pps";
    const IDR: &[u8] = b"\0\0\0\x01\x65idr";
    const P: &[u8] = b"\0\0\0\x01\x41p";

    struct Pair {
        phone: PhoneSession,
        car: HeadUnit,
        phone_events: Vec<Event>,
        car_events: Vec<SimEvent>,
    }

    impl Pair {
        fn new() -> Self {
            let tls = |name: &str| {
                let id = identity::create_self_signed(name, 1).unwrap();
                let mut t = TlsConfig::new(id.cert_pem, id.key_pem);
                t.verify = PeerVerify::None;
                t
            };
            let phone = PhoneSession::new(PhoneConfig::new(tls("phone"))).unwrap();
            let mut car = HeadUnit::new(HeadUnitConfig::wide(tls("car"))).unwrap();
            car.start().unwrap();
            let mut p = Self { phone, car, phone_events: Vec::new(), car_events: Vec::new() };
            p.pump();
            p.phone.open_channel(CH_VIDEO).unwrap();
            p.pump();
            p
        }

        fn pump(&mut self) {
            for _ in 0..100 {
                let to_phone = self.car.take_output();
                let to_car = self.phone.take_output();
                if to_phone.is_empty() && to_car.is_empty() {
                    return;
                }
                if !to_phone.is_empty() {
                    self.phone_events.extend(self.phone.feed(&to_phone).unwrap());
                }
                if !to_car.is_empty() {
                    self.car_events.extend(self.car.feed(&to_car).unwrap());
                }
            }
            panic!("no quiescence");
        }

        /// Feeds the acknowledgements to the stream; returns the credit
        /// given to the compositor.
        fn acks(&mut self, s: &mut VideoStream) -> u32 {
            let n = self.phone_events.iter().filter(|e| matches!(e, Event::MediaAcked { channel: CH_VIDEO })).count();
            self.phone_events.retain(|e| !matches!(e, Event::MediaAcked { .. }));
            let mut credit = 0;
            for _ in 0..n {
                for m in s.on_ack(&mut self.phone).unwrap() {
                    if let ToCompositor::Credit(c) = m {
                        credit += c;
                    }
                }
            }
            credit
        }

        fn received(&mut self) -> Vec<Vec<u8>> {
            let r = self.car_events.iter().filter_map(|e| if let SimEvent::MediaData { channel: CH_VIDEO, data, .. } = e { Some(data.clone()) } else { None }).collect();
            self.car_events.clear();
            r
        }
    }

    fn set_credit(out: &[ToCompositor]) -> Option<u32> {
        out.iter().find_map(|m| if let ToCompositor::SetCredit(n) = m { Some(*n) } else { None })
    }

    #[test]
    fn credits_count_the_codec_configuration() {
        let mut p = Pair::new();
        p.phone.media_start(CH_VIDEO, 0).unwrap();
        let mut s = VideoStream::new(CH_VIDEO);
        let out = s.on_started(&mut p.phone).unwrap();
        assert_eq!(set_credit(&out), Some(4));
        // The compositor uses its four credits; with the configuration
        // that is one unit more than the car takes.
        s.on_config(&mut p.phone, SPS.to_vec()).unwrap();
        assert!(s.on_picture(&mut p.phone, 0, true, IDR.to_vec()).unwrap().is_empty());
        for i in 1..4 {
            assert!(s.on_picture(&mut p.phone, i, false, P.to_vec()).unwrap().is_empty());
        }
        assert_eq!(p.phone.media_unacked(CH_VIDEO), 4);
        p.pump();
        // Five acknowledgements: the first frees the place of the waiting
        // picture, the other four become credit.
        assert_eq!(p.acks(&mut s), 3);
        p.pump();
        assert_eq!(p.acks(&mut s), 1);
        assert_eq!(p.phone.media_unacked(CH_VIDEO), 0);
        assert_eq!(s.pictures, 4);
        assert_eq!(s.dropped, 0);
    }

    #[test]
    fn return_from_the_native_screen() {
        let mut p = Pair::new();
        p.phone.media_start(CH_VIDEO, 0).unwrap();
        let mut s = VideoStream::new(CH_VIDEO);
        s.on_started(&mut p.phone).unwrap();
        s.on_config(&mut p.phone, SPS.to_vec()).unwrap();
        s.on_picture(&mut p.phone, 0, true, IDR.to_vec()).unwrap();
        p.pump();
        p.acks(&mut s);
        p.received();

        p.car.send_video_focus(true).unwrap();
        p.pump();
        assert_eq!(s.on_focus(&mut p.phone, true).unwrap(), vec![ToCompositor::Stop]);
        // A picture made before the stop does not go out.
        s.on_picture(&mut p.phone, 1, false, P.to_vec()).unwrap();
        p.pump();
        assert!(p.received().is_empty());

        p.car.send_video_focus(false).unwrap();
        p.pump();
        let out = s.on_focus(&mut p.phone, false).unwrap();
        assert_eq!(set_credit(&out), Some(3));
        assert!(out.contains(&ToCompositor::Keyframe) && out.contains(&ToCompositor::Start));
        // A late P picture is dropped, the keyframe carries the parameter sets.
        s.on_picture(&mut p.phone, 2, false, P.to_vec()).unwrap();
        s.on_picture(&mut p.phone, 3, true, IDR.to_vec()).unwrap();
        s.on_picture(&mut p.phone, 4, false, P.to_vec()).unwrap();
        p.pump();
        assert!(p.car_events.iter().any(|e| matches!(e, SimEvent::CodecConfig { channel: CH_VIDEO, .. })));
        assert!(!p.car_events.iter().any(|e| matches!(e, SimEvent::VideoDiscarded { .. })));
        let got = p.received();
        assert_eq!(got.len(), 2);
        assert!(got[0].starts_with(SPS) && got[0].ends_with(IDR));
        assert_eq!(got[1], P);
        p.acks(&mut s);
        assert_eq!(p.phone.media_unacked(CH_VIDEO), 0);
    }

    #[test]
    fn watchdog_restarts_then_sets_up_again() {
        let mut p = Pair::new();
        p.phone.media_start(CH_VIDEO, 0).unwrap();
        let mut s = VideoStream::new(CH_VIDEO);
        s.on_started(&mut p.phone).unwrap();
        s.on_config(&mut p.phone, SPS.to_vec()).unwrap();
        p.car.set_ack_media(false);
        s.on_picture(&mut p.phone, 0, true, IDR.to_vec()).unwrap();
        p.pump();
        let t = Instant::now();
        assert_eq!(s.watchdog_at(&mut p.phone, t).unwrap(), Recovery::None);
        for _ in 0..RESTARTS_BEFORE_SETUP {
            let r = s.watchdog_at(&mut p.phone, Instant::now() + ACK_TIMEOUT + Duration::from_millis(100)).unwrap();
            assert!(matches!(&r, Recovery::Restart(out) if set_credit(out) == Some(3)), "{r:?}");
            p.pump();
        }
        let r = s.watchdog_at(&mut p.phone, Instant::now() + ACK_TIMEOUT + Duration::from_millis(100)).unwrap();
        assert_eq!(r, Recovery::Setup);
        p.pump();
        assert!(p.car_events.iter().filter(|e| matches!(e, SimEvent::MediaSetup { channel: CH_VIDEO, .. })).count() >= 2);
        assert!(p.phone_events.iter().filter(|e| matches!(e, Event::MediaReady { channel: CH_VIDEO, .. })).count() >= 2);
        assert!(!s.producing());
    }

    #[test]
    fn credit_lost_without_units() {
        let mut p = Pair::new();
        p.phone.media_start(CH_VIDEO, 0).unwrap();
        let mut s = VideoStream::new(CH_VIDEO);
        s.on_started(&mut p.phone).unwrap();
        let r = s.watchdog_at(&mut p.phone, Instant::now() + SEND_TIMEOUT + Duration::from_millis(100)).unwrap();
        assert!(matches!(r, Recovery::Restart(_)));
    }

    /// A compositor that stops delivering pictures (the car acknowledges
    /// everything, including the codec configuration of each restart) is
    /// replaced after starting over did not help; a picture in between
    /// shows that it works.
    #[test]
    fn silent_compositor_is_replaced() {
        let mut p = Pair::new();
        p.phone.media_start(CH_VIDEO, 0).unwrap();
        let mut s = VideoStream::new(CH_VIDEO);
        s.on_started(&mut p.phone).unwrap();
        s.on_config(&mut p.phone, SPS.to_vec()).unwrap();
        s.on_picture(&mut p.phone, 0, true, IDR.to_vec()).unwrap();
        p.pump();
        p.acks(&mut s);
        let late = || Instant::now() + SEND_TIMEOUT + Duration::from_millis(100);
        let r = s.watchdog_at(&mut p.phone, late()).unwrap();
        assert!(matches!(&r, Recovery::Restart(out) if out.contains(&ToCompositor::Keyframe)), "{r:?}");
        p.pump();
        p.acks(&mut s);
        // The keyframe after the restart arrives: the compositor works.
        s.on_picture(&mut p.phone, 1, true, IDR.to_vec()).unwrap();
        p.pump();
        p.acks(&mut s);
        let r = s.watchdog_at(&mut p.phone, late()).unwrap();
        assert!(matches!(r, Recovery::Restart(_)), "{r:?}");
        p.pump();
        p.acks(&mut s);
        // Nothing after this restart either: a new compositor.
        assert_eq!(s.watchdog_at(&mut p.phone, late()).unwrap(), Recovery::NewSource);
        let out = s.on_source_restarted(&p.phone);
        assert!(out.contains(&ToCompositor::Keyframe) && out.contains(&ToCompositor::Start));
        assert_eq!(s.watchdog_at(&mut p.phone, Instant::now()).unwrap(), Recovery::None);
        // The new compositor's keyframe goes out with the parameter sets.
        s.on_picture(&mut p.phone, 2, false, P.to_vec()).unwrap();
        s.on_picture(&mut p.phone, 3, true, IDR.to_vec()).unwrap();
        p.pump();
        let got = p.received();
        assert!(got.last().is_some_and(|d| d.starts_with(SPS) && d.ends_with(IDR)));
    }
}
