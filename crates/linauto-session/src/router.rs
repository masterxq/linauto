//! Audio towards the car: stream start/stop, audio focus and pausing of
//! local players; microphone open/close.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use linauto_protocol::ids::{audio_stream, focus_request, focus_state};
use linauto_protocol::phone::{CarServices, PhoneSession};
use zbus::Connection;

use crate::mpris;

/// A stream without new samples for this long is stopped.
const IDLE: Duration = Duration::from_millis(800);
/// Upper bound of audio queued for the car.
const MAX_QUEUE: Duration = Duration::from_millis(500);
/// Audio collected before the first samples of a stream go out. The car
/// then holds this much ahead of its playback, which covers the jitter of
/// capture and transport and a car that reads its buffer in large periods
/// (openauto: about 105 ms at once); a car that starts playing with the
/// first samples would otherwise run dry between two packets.
const LEAD: Duration = Duration::from_millis(200);
/// A stream that got no samples for this long sends what it collected
/// even if that is less than [`LEAD`].
const LEAD_FLUSH: Duration = Duration::from_millis(100);

/// Shortest time between two requests for the audio focus by the same
/// stream. A car that refuses it, for example while a phone rings, would
/// otherwise be asked again with every packet of samples.
const FOCUS_RETRY: Duration = Duration::from_millis(500);

struct Out {
    channel: u8,
    stream: i32,
    bytes_per_sec: usize,
    ready: bool,
    started: bool,
    /// The lead has been collected; samples go out as the car takes them.
    primed: bool,
    queue: VecDeque<Vec<u8>>,
    queued: usize,
    last_data: Option<Instant>,
    /// Focus was asked for then and not granted since.
    focus_asked: Option<Instant>,
    sent: u64,
}

pub struct Router {
    outs: Vec<Out>,
    /// Last focus state reported by the car.
    focus: i32,
    requested: Option<i32>,
    /// The car took the focus; playback waits until it returns it or the
    /// current playback ends.
    suppressed: bool,
    paused: Arc<Mutex<Vec<String>>>,
    bus: Option<Connection>,
    pause_players: bool,
    mic_channel: Option<u8>,
    mic_channel_open: bool,
    mic_wanted: bool,
    mic_open: bool,
}

fn has_focus(state: i32) -> bool {
    matches!(
        state,
        focus_state::GAIN | focus_state::GAIN_TRANSIENT | focus_state::GAIN_MEDIA_ONLY | focus_state::GAIN_TRANSIENT_GUIDANCE_ONLY
    )
}

impl Router {
    pub fn new(services: &CarServices, bus: Option<Connection>, pause_players: bool, microphone: bool) -> Self {
        let outs = services
            .audio
            .iter()
            .map(|a| Out {
                channel: a.channel,
                stream: a.stream,
                bytes_per_sec: (a.format.rate * a.format.channels * a.format.bits / 8) as usize,
                ready: false,
                started: false,
                primed: false,
                queue: VecDeque::new(),
                queued: 0,
                last_data: None,
                focus_asked: None,
                sent: 0,
            })
            .collect();
        Self {
            outs,
            focus: focus_state::LOSS,
            requested: None,
            suppressed: false,
            paused: Arc::default(),
            bus,
            pause_players,
            mic_channel: services.microphone.as_ref().filter(|_| microphone).map(|m| m.channel),
            mic_channel_open: false,
            mic_wanted: false,
            mic_open: false,
        }
    }

    pub fn is_audio(&self, channel: u8) -> bool {
        self.outs.iter().any(|o| o.channel == channel)
    }

    pub fn on_ready(&mut self, channel: u8) {
        if let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) {
            o.ready = true;
        }
    }

    /// Focus request needed before a stream of this type may play.
    fn focus_for(stream: i32) -> Option<i32> {
        match stream {
            audio_stream::MEDIA => Some(focus_request::GAIN),
            audio_stream::GUIDANCE => Some(focus_request::GAIN_TRANSIENT_MAY_DUCK),
            audio_stream::TELEPHONY => Some(focus_request::GAIN_TRANSIENT),
            _ => None,
        }
    }

    pub fn on_pcm(&mut self, phone: &mut PhoneSession, channel: u8, data: Vec<u8>) -> Result<()> {
        let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) else { return Ok(()) };
        if !o.ready {
            return Ok(());
        }
        o.last_data = Some(Instant::now());
        o.queued += data.len();
        o.queue.push_back(data);
        let max = o.bytes_per_sec * MAX_QUEUE.as_millis() as usize / 1000;
        while o.queued > max {
            if let Some(d) = o.queue.pop_front() {
                o.queued -= d.len();
            }
        }
        if !o.started {
            if self.suppressed && Self::focus_for(o.stream).is_some() {
                o.queue.clear();
                o.queued = 0;
                return Ok(());
            }
            match Self::focus_for(o.stream) {
                Some(_) if has_focus(self.focus) => self.start(phone, channel)?,
                Some(req) => {
                    if self.requested.is_none() && o.focus_asked.is_none_or(|t| t.elapsed() >= FOCUS_RETRY) {
                        o.focus_asked = Some(Instant::now());
                        log::info!("requesting audio focus {req} for channel {channel}");
                        phone.request_audio_focus(req)?;
                        self.requested = Some(req);
                    }
                }
                None => self.start(phone, channel)?,
            }
        }
        self.pump(phone)
    }

    fn start(&mut self, phone: &mut PhoneSession, channel: u8) -> Result<()> {
        let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) else { return Ok(()) };
        phone.media_start(channel, 0)?;
        o.started = true;
        o.primed = false;
        o.sent = 0;
        log::info!("audio channel {channel} started");
        Ok(())
    }

    fn stop(&mut self, phone: &mut PhoneSession, channel: u8) -> Result<()> {
        let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) else { return Ok(()) };
        if o.started {
            phone.media_stop(channel)?;
            o.started = false;
            log::info!("audio channel {channel} stopped after {} bytes", o.sent);
        }
        o.queue.clear();
        o.queued = 0;
        Ok(())
    }

    /// Sends queued samples while the car accepts them.
    pub fn pump(&mut self, phone: &mut PhoneSession) -> Result<()> {
        for o in self.outs.iter_mut().filter(|o| o.started) {
            if !o.primed {
                let lead = o.bytes_per_sec * LEAD.as_millis() as usize / 1000;
                let stalled = o.last_data.is_none_or(|t| t.elapsed() >= LEAD_FLUSH);
                if o.queued < lead && !stalled {
                    continue;
                }
                o.primed = true;
            }
            while phone.media_can_send(o.channel) {
                let Some(d) = o.queue.pop_front() else { break };
                o.queued -= d.len();
                // Presentation time from the amount of audio sent so far.
                let ts = o.sent * 1_000_000 / o.bytes_per_sec.max(1) as u64;
                phone.media_send(o.channel, ts, &d)?;
                o.sent += d.len() as u64;
            }
        }
        Ok(())
    }

    pub fn on_sink_idle(&mut self, phone: &mut PhoneSession, channel: u8) -> Result<()> {
        self.suppressed = false;
        if let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) {
            o.last_data = None;
        }
        self.stop(phone, channel)?;
        self.release_if_unused(phone)
    }

    fn release_if_unused(&mut self, phone: &mut PhoneSession) -> Result<()> {
        let needs_focus = self.outs.iter().any(|o| o.started && Self::focus_for(o.stream).is_some());
        if !needs_focus && has_focus(self.focus) && self.requested.is_none() {
            log::info!("releasing audio focus");
            phone.request_audio_focus(focus_request::RELEASE)?;
            self.requested = Some(focus_request::RELEASE);
        }
        Ok(())
    }

    /// Stops streams that ran dry.
    pub fn tick(&mut self, phone: &mut PhoneSession) -> Result<()> {
        let idle: Vec<u8> = self
            .outs
            .iter()
            .filter(|o| o.started && o.queue.is_empty() && o.last_data.is_none_or(|t| t.elapsed() > IDLE))
            .map(|o| o.channel)
            .collect();
        for c in &idle {
            self.stop(phone, *c)?;
        }
        if !idle.is_empty() {
            self.release_if_unused(phone)?;
        }
        // Sends the rest of a stream that stopped before the lead was full.
        self.pump(phone)?;
        // A suppressed playback that ended allows new focus requests.
        if self.suppressed && self.outs.iter().all(|o| o.last_data.is_none_or(|t| t.elapsed() > IDLE)) {
            self.suppressed = false;
        }
        Ok(())
    }

    pub fn on_focus(&mut self, phone: &mut PhoneSession, state: i32, unsolicited: bool) -> Result<()> {
        let had = has_focus(self.focus);
        self.focus = state;
        if !unsolicited {
            self.requested = None;
        }
        if has_focus(state) {
            self.suppressed = false;
            self.outs.iter_mut().for_each(|o| o.focus_asked = None);
            // Start every stream that waited for the focus.
            let waiting: Vec<u8> = self.outs.iter().filter(|o| !o.started && o.ready && !o.queue.is_empty()).map(|o| o.channel).collect();
            for c in waiting {
                self.start(phone, c)?;
            }
            if unsolicited && !had {
                let names = std::mem::take(&mut *self.paused.lock().unwrap());
                if let (Some(bus), false) = (self.bus.clone(), names.is_empty()) {
                    tokio::spawn(async move { mpris::resume(&bus, &names).await });
                }
            }
            return self.pump(phone);
        }
        match state {
            focus_state::LOSS_TRANSIENT_CAN_DUCK => Ok(()),
            focus_state::LOSS | focus_state::LOSS_TRANSIENT => {
                let media: Vec<u8> = self.outs.iter().filter(|o| o.stream == audio_stream::MEDIA).map(|o| o.channel).collect();
                for c in media {
                    self.stop(phone, c)?;
                }
                if unsolicited {
                    self.suppressed = true;
                }
                if unsolicited && self.pause_players {
                    if let Some(bus) = self.bus.clone() {
                        let paused = self.paused.clone();
                        let transient = state == focus_state::LOSS_TRANSIENT;
                        tokio::spawn(async move {
                            let names = mpris::pause_playing(&bus).await;
                            // Only a transient loss is followed by a resume.
                            if transient {
                                paused.lock().unwrap().extend(names);
                            }
                        });
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn mic_open(&self) -> bool {
        self.mic_open
    }

    pub fn mic_channel(&self) -> Option<u8> {
        self.mic_channel
    }

    pub fn on_mic_channel_open(&mut self, phone: &mut PhoneSession) -> Result<()> {
        self.mic_channel_open = true;
        self.sync_mic(phone)
    }

    pub fn on_mic_wanted(&mut self, phone: &mut PhoneSession, wanted: bool) -> Result<()> {
        self.mic_wanted = wanted;
        self.sync_mic(phone)
    }

    fn sync_mic(&mut self, phone: &mut PhoneSession) -> Result<()> {
        if self.mic_channel_open && self.mic_wanted != self.mic_open {
            log::info!("{} car microphone", if self.mic_wanted { "opening" } else { "closing" });
            phone.microphone(self.mic_wanted)?;
            self.mic_open = self.mic_wanted;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use linauto_protocol::identity;
    use linauto_protocol::phone::{Event, PhoneConfig};
    use linauto_protocol::sim::{HeadUnit, HeadUnitConfig, SimEvent, CH_MEDIA_AUDIO};
    use linauto_protocol::tls::{PeerVerify, TlsConfig};

    /// Exchanges what is pending; returns the audio focus requests.
    fn pump(phone: &mut PhoneSession, car: &mut HeadUnit, router: Option<&mut Router>) -> usize {
        let (mut events, mut requests) = (Vec::new(), 0);
        loop {
            let (to_phone, to_car) = (car.take_output(), phone.take_output());
            if to_phone.is_empty() && to_car.is_empty() {
                break;
            }
            if !to_phone.is_empty() {
                events.extend(phone.feed(&to_phone).unwrap());
            }
            if !to_car.is_empty() {
                requests += car.feed(&to_car).unwrap().iter().filter(|e| matches!(e, SimEvent::AudioFocusRequested(_))).count();
            }
        }
        if let Some(r) = router {
            for e in events {
                if let Event::AudioFocus { state, unsolicited } = e {
                    r.on_focus(phone, state, unsolicited).unwrap();
                }
            }
        }
        requests
    }

    #[test]
    fn refused_focus_is_not_asked_for_with_every_packet() {
        let tls = |name: &str| {
            let id = identity::create_self_signed(name, 1).unwrap();
            let mut t = TlsConfig::new(id.cert_pem, id.key_pem);
            t.verify = PeerVerify::None;
            t
        };
        let mut phone = PhoneSession::new(PhoneConfig::new(tls("phone"))).unwrap();
        let mut cfg = HeadUnitConfig::wide(tls("car"));
        cfg.audio_refused = true;
        let mut car = HeadUnit::new(cfg).unwrap();
        car.start().unwrap();
        pump(&mut phone, &mut car, None);
        let mut r = Router::new(phone.services(), None, false, false);
        r.on_ready(CH_MEDIA_AUDIO);
        let mut packets = |n: usize| {
            (0..n)
                .map(|_| {
                    r.on_pcm(&mut phone, CH_MEDIA_AUDIO, vec![0; 1920]).unwrap();
                    pump(&mut phone, &mut car, Some(&mut r))
                })
                .sum::<usize>()
        };
        assert_eq!(packets(20), 1);
        std::thread::sleep(FOCUS_RETRY);
        assert_eq!(packets(20), 1);
    }
}
