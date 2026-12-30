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

/// Loudness of the music below an announcement (about -12 dB). Done here and
/// not left to the car: some mix both streams without lowering either.
const DUCKED: f32 = 0.25;
/// Time the music takes from one loudness to the other.
const DUCK_RAMP: Duration = Duration::from_millis(150);

struct Out {
    channel: u8,
    stream: i32,
    bytes_per_sec: usize,
    channels: usize,
    bits: u32,
    /// Loudness of the last sample sent.
    gain: f32,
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
    /// The focus was asked for an announcement while music plays.
    over_music: bool,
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

/// Moves the loudness of 16 bit samples from `gain` towards `target`, by
/// `step` for each frame.
fn fade(data: &mut [u8], channels: usize, gain: &mut f32, target: f32, step: f32) {
    for frame in data.chunks_mut(2 * channels.max(1)) {
        *gain = if *gain < target { (*gain + step).min(target) } else { (*gain - step).max(target) };
        for s in frame.chunks_exact_mut(2) {
            let v = f32::from(i16::from_le_bytes([s[0], s[1]])) * *gain;
            s.copy_from_slice(&(v as i16).to_le_bytes());
        }
    }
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
                channels: a.format.channels as usize,
                bits: a.format.bits,
                gain: 1.0,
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
            over_music: false,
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

    /// An announcement is being played.
    fn announcing(&self) -> bool {
        self.outs.iter().any(|o| o.started && o.stream == audio_stream::GUIDANCE)
    }

    /// Music is played, or waits for the focus.
    fn music(&self) -> bool {
        self.outs.iter().any(|o| o.stream == audio_stream::MEDIA && (o.started || o.last_data.is_some_and(|t| t.elapsed() <= IDLE)))
    }

    pub fn on_pcm(&mut self, phone: &mut PhoneSession, channel: u8, data: Vec<u8>) -> Result<()> {
        let (announcing, music) = (self.announcing(), self.music());
        let Some(o) = self.outs.iter_mut().find(|o| o.channel == channel) else { return Ok(()) };
        if !o.ready {
            return Ok(());
        }
        // While music plays, PipeWire keeps the sink of the announcements
        // running and fills it with silence: that is no announcement.
        let silent = o.stream == audio_stream::GUIDANCE && data.iter().all(|b| *b == 0);
        if silent && !o.started {
            return Ok(());
        }
        if !silent {
            o.last_data = Some(Instant::now());
        }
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
            // The car has given the focus to the announcement alone: the music
            // asks again when that is over.
            if announcing && o.stream == audio_stream::MEDIA && !has_focus(self.focus) {
                return Ok(());
            }
            match Self::focus_for(o.stream) {
                // The focus of the music does not tell the car to lower it.
                Some(req) if has_focus(self.focus) && music && o.stream == audio_stream::GUIDANCE => {
                    log::info!("requesting audio focus {req} for channel {channel} above the music");
                    phone.request_audio_focus(req)?;
                    self.requested = Some(req);
                    self.over_music = true;
                    self.start(phone, channel)?;
                }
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
        let announced = o.started && o.stream == audio_stream::GUIDANCE;
        if o.started {
            phone.media_stop(channel)?;
            o.started = false;
            log::info!("audio channel {channel} stopped after {} bytes", o.sent);
        }
        o.queue.clear();
        o.queued = 0;
        // Back to the music. Not when the car has taken the focus for itself.
        let asked = announced && std::mem::take(&mut self.over_music);
        if announced && (asked || self.focus != focus_state::GAIN) && self.focus != focus_state::LOSS_TRANSIENT && !self.suppressed && self.music() {
            log::info!("requesting audio focus {} for the music again", focus_request::GAIN);
            phone.request_audio_focus(focus_request::GAIN)?;
            self.requested = Some(focus_request::GAIN);
        }
        Ok(())
    }

    /// Sends queued samples while the car accepts them.
    pub fn pump(&mut self, phone: &mut PhoneSession) -> Result<()> {
        let announcing = self.announcing();
        for o in self.outs.iter_mut().filter(|o| o.started) {
            let target = if announcing && o.stream == audio_stream::MEDIA { DUCKED } else { 1.0 };
            let frames = o.bytes_per_sec as f32 / (2 * o.channels.max(1)) as f32 * DUCK_RAMP.as_secs_f32();
            let step = (1.0 - DUCKED) / frames.max(1.0);
            if !o.primed {
                let lead = o.bytes_per_sec * LEAD.as_millis() as usize / 1000;
                let stalled = o.last_data.is_none_or(|t| t.elapsed() >= LEAD_FLUSH);
                if o.queued < lead && !stalled {
                    continue;
                }
                o.primed = true;
            }
            while phone.media_can_send(o.channel) {
                let Some(mut d) = o.queue.pop_front() else { break };
                o.queued -= d.len();
                if o.bits == 16 && (o.gain != 1.0 || target != 1.0) {
                    fade(&mut d, o.channels, &mut o.gain, target, step);
                }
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
        if !needs_focus && has_focus(self.focus) && self.requested != Some(focus_request::RELEASE) {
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
            // Silence behind an announcement may keep the queue filled.
            .filter(|o| o.started && o.last_data.is_none_or(|t| t.elapsed() > if o.queue.is_empty() { IDLE } else { IDLE + MAX_QUEUE }))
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
    use linauto_protocol::sim::{HeadUnit, HeadUnitConfig, SimEvent, CH_GUIDANCE_AUDIO, CH_MEDIA_AUDIO};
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

    fn connected(cfg: impl Fn(&mut HeadUnitConfig)) -> (PhoneSession, HeadUnit, Router) {
        let tls = |name: &str| {
            let id = identity::create_self_signed(name, 1).unwrap();
            let mut t = TlsConfig::new(id.cert_pem, id.key_pem);
            t.verify = PeerVerify::None;
            t
        };
        let mut phone = PhoneSession::new(PhoneConfig::new(tls("phone"))).unwrap();
        let mut c = HeadUnitConfig::wide(tls("car"));
        cfg(&mut c);
        let mut car = HeadUnit::new(c).unwrap();
        car.start().unwrap();
        pump(&mut phone, &mut car, None);
        let mut r = Router::new(phone.services(), None, false, false);
        for channel in [CH_MEDIA_AUDIO, CH_GUIDANCE_AUDIO] {
            phone.open_channel(channel).unwrap();
            pump(&mut phone, &mut car, None);
            phone.media_setup(channel).unwrap();
            pump(&mut phone, &mut car, None);
            r.on_ready(channel);
        }
        (phone, car, r)
    }

    /// What the car got: focus requests, the loudest sample of the music, and
    /// which streams were started or stopped.
    #[derive(Default)]
    struct Heard {
        focus: Vec<i32>,
        music: i16,
        started: Vec<u8>,
        stopped: Vec<u8>,
    }

    fn hear(phone: &mut PhoneSession, car: &mut HeadUnit, r: &mut Router, heard: &mut Heard) {
        loop {
            let (to_phone, to_car) = (car.take_output(), phone.take_output());
            if to_phone.is_empty() && to_car.is_empty() {
                return;
            }
            for e in if to_car.is_empty() { Vec::new() } else { car.feed(&to_car).unwrap() } {
                match e {
                    SimEvent::AudioFocusRequested(f) => heard.focus.push(f),
                    SimEvent::MediaStarted { channel, .. } => heard.started.push(channel),
                    SimEvent::MediaStopped { channel } => heard.stopped.push(channel),
                    SimEvent::MediaData { channel: CH_MEDIA_AUDIO, data, .. } => {
                        heard.music = data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).max().unwrap_or(0)
                    }
                    _ => {}
                }
            }
            for e in if to_phone.is_empty() { Vec::new() } else { phone.feed(&to_phone).unwrap() } {
                if let Event::AudioFocus { state, unsolicited } = e {
                    r.on_focus(phone, state, unsolicited).unwrap();
                }
            }
        }
    }

    /// Music and the sink of the announcements for `n` packets of 10 ms.
    fn play(phone: &mut PhoneSession, car: &mut HeadUnit, r: &mut Router, n: usize, voice: i16) -> Heard {
        let mut heard = Heard::default();
        for _ in 0..n {
            r.on_pcm(phone, CH_MEDIA_AUDIO, 10_000i16.to_le_bytes().repeat(960)).unwrap();
            r.on_pcm(phone, CH_GUIDANCE_AUDIO, voice.to_le_bytes().repeat(160)).unwrap();
            r.tick(phone).unwrap();
            hear(phone, car, r, &mut heard);
            std::thread::sleep(Duration::from_millis(10));
        }
        heard
    }

    #[test]
    fn an_announcement_lowers_the_music_and_ends_although_its_sink_runs_on() {
        let (mut phone, mut car, mut r) = connected(|_| ());
        let before = play(&mut phone, &mut car, &mut r, 40, 0);
        assert_eq!((before.focus, before.started, before.music), (vec![focus_request::GAIN], vec![CH_MEDIA_AUDIO], 10_000));
        let during = play(&mut phone, &mut car, &mut r, 40, 5_000);
        assert_eq!((during.focus, during.started), (vec![focus_request::GAIN_TRANSIENT_MAY_DUCK], vec![CH_GUIDANCE_AUDIO]));
        assert_eq!(during.music, 2_500);
        // Silence only: the announcement is over, the music goes on as before.
        let after = play(&mut phone, &mut car, &mut r, 160, 0);
        assert_eq!((after.focus, after.stopped), (vec![focus_request::GAIN], vec![CH_GUIDANCE_AUDIO]));
        assert!(after.music >= 9_999);
        // And once more.
        assert_eq!(play(&mut phone, &mut car, &mut r, 5, 5_000).focus, [focus_request::GAIN_TRANSIENT_MAY_DUCK]);
    }

    #[test]
    fn without_music_an_announcement_gives_the_focus_back() {
        let (mut phone, mut car, mut r) = connected(|_| ());
        let mut heard = Heard::default();
        for _ in 0..3 {
            r.on_pcm(&mut phone, CH_GUIDANCE_AUDIO, 5_000i16.to_le_bytes().repeat(160)).unwrap();
            hear(&mut phone, &mut car, &mut r, &mut heard);
        }
        std::thread::sleep(IDLE + Duration::from_millis(20));
        // The first sends what was too short for the lead.
        for _ in 0..4 {
            r.tick(&mut phone).unwrap();
            hear(&mut phone, &mut car, &mut r, &mut heard);
        }
        assert_eq!(heard.focus, [focus_request::GAIN_TRANSIENT_MAY_DUCK, focus_request::RELEASE]);
        assert_eq!(heard.stopped, [CH_GUIDANCE_AUDIO]);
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
