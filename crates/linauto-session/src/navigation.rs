//! Turns of a navigation application in the instrument cluster of the car
//! (`org.linauto.Navigation1`).
//!
//! [`Navigation`] knows who guides and what was said last; it outlives the
//! connections of the car. [`Cluster`] turns that into the messages of one
//! connection.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use linauto_protocol::ids::{distance_unit, lane_shape, maneuver, nav_focus, navigation, navigation_status, turn_event, turn_side};
use linauto_protocol::messages::*;
use linauto_protocol::phone::PhoneSession;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{watch, Notify};
use zbus::{interface, Connection};

use crate::config::ClusterMessages;
use crate::lines::Lines;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ramp {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub arrows: Option<Vec<String>>,
    #[serde(rename = "use")]
    pub usable: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Maneuver {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub text: Option<String>,
    pub road: Option<String>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    /// Destination on the sign.
    pub toward: Option<String>,
    /// Exit of a roundabout, counted from 1.
    pub exit: Option<u32>,
    /// Direction out of a roundabout in degrees.
    pub angle: Option<f64>,
    pub side: Option<Side>,
    pub ramp: Option<Ramp>,
    pub lanes: Option<Vec<Lane>>,
}

/// What an application says about the way ahead; everything but the
/// manoeuvre may be missing.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Guidance {
    pub maneuver: Option<Maneuver>,
    /// The manoeuvre after it, if it follows closely.
    pub then: Option<Maneuver>,
    pub to_next_m: Option<f64>,
    pub to_next_s: Option<f64>,
    pub remaining_m: Option<f64>,
    pub remaining_s: Option<f64>,
    /// The road the car is on.
    pub road: Option<String>,
    pub destination: Option<String>,
    pub off_route: Option<bool>,
    pub units: Option<Units>,
    /// Side of the road traffic drives on.
    pub traffic: Option<Side>,
}

struct Guide {
    id: u64,
    app: String,
    lines: Lines,
    guidance: Option<Guidance>,
    /// The same as the application sent it, for those who follow.
    said: Value,
}

struct Inner {
    /// Told what the guide says.
    followers: Vec<Lines>,
    guide: Option<Guide>,
    next_id: u64,
    /// A car is connected; whether it shows turns.
    car: Option<bool>,
    shown: watch::Sender<Shown>,
}

/// D-Bus properties.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub guide: String,
    pub cluster: bool,
}

impl Inner {
    fn publish(&self) {
        let shown = Shown { guide: self.guide.as_ref().map(|g| g.app.clone()).unwrap_or_default(), cluster: self.car == Some(true) };
        self.shown.send_if_modified(|s| std::mem::replace(s, shown.clone()) != shown);
    }

    /// Who guides and what was said last. A follower that is gone or does
    /// not read is forgotten.
    fn tell(&mut self) {
        if self.followers.is_empty() {
            return;
        }
        let event = self.said();
        self.followers.retain(|f| f.send(&event));
    }

    fn said(&self) -> Value {
        match &self.guide {
            Some(g) => json!({ "event": "guidance", "app": g.app, "guidance": g.said }),
            None => json!({ "event": "guidance", "app": "", "guidance": null }),
        }
    }

    fn car_event(&self) -> Value {
        json!({ "event": "car", "connected": self.car.is_some(), "cluster": self.car == Some(true) })
    }
}

/// Who guides and what was said last. Cheap to clone.
#[derive(Clone)]
pub struct Navigation {
    inner: Arc<Mutex<Inner>>,
    changed: Arc<Notify>,
}

impl Default for Navigation {
    fn default() -> Self {
        let inner = Inner { followers: Vec::new(), guide: None, next_id: 0, car: None, shown: watch::Sender::default() };
        Self { inner: Arc::new(Mutex::new(inner)), changed: Arc::default() }
    }
}

impl Navigation {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn shown(&self) -> watch::Receiver<Shown> {
        self.lock().shown.subscribe()
    }

    /// Returns when the guide or what it says changed.
    pub async fn changed(&self) {
        self.changed.notified().await
    }

    /// The car came (whether it shows turns) or went.
    pub fn car(&self, cluster: Option<bool>) {
        let mut i = self.lock();
        if i.car == cluster {
            return;
        }
        i.car = cluster;
        let event = i.car_event();
        if let Some(g) = &i.guide {
            g.lines.send(&event);
        }
        i.publish();
    }

    /// `None`: nobody guides. Otherwise a number of the guide and what it
    /// said last.
    pub fn current(&self) -> Option<(u64, Option<Guidance>)> {
        self.lock().guide.as_ref().map(|g| (g.id, g.guidance.clone()))
    }

    /// Ends the guidance; the application gets the reason.
    pub fn stop(&self, reason: &str) {
        let mut i = self.lock();
        if let Some(g) = i.guide.take() {
            log::info!("navigation: guidance by {} ended: {reason}", g.app);
            g.lines.send(&json!({ "event": "stopped", "reason": reason }));
            i.publish();
            i.tell();
            self.changed.notify_one();
        }
    }

    /// A socket that gets what the guide says, starting with the last.
    fn follow(&self) -> std::io::Result<std::os::fd::OwnedFd> {
        let (lines, fd) = Lines::open(|_| {})?;
        let mut i = self.lock();
        lines.send(&i.said());
        i.followers.push(lines);
        Ok(fd)
    }

    fn start(&self, app: String) -> std::io::Result<std::os::fd::OwnedFd> {
        self.stop("replaced");
        let mut i = self.lock();
        let id = i.next_id;
        i.next_id += 1;
        let hub = self.clone();
        let (lines, fd) = Lines::open(move |line| hub.received(id, line))?;
        log::info!("navigation: {app} guides");
        lines.send(&i.car_event());
        i.guide = Some(Guide { id, app, lines, guidance: None, said: Value::Null });
        i.publish();
        i.tell();
        self.changed.notify_one();
        Ok(fd)
    }

    fn received(&self, id: u64, line: Option<Result<Value, String>>) {
        let mut i = self.lock();
        let Some(g) = i.guide.as_mut().filter(|g| g.id == id) else { return };
        let fail = |g: &Guide, text: String| {
            g.lines.send(&json!({ "event": "error", "text": text }));
        };
        match line {
            Some(Ok(v)) => match v["cmd"].as_str() {
                Some("guidance") => match serde_json::from_value::<Guidance>(v.clone()) {
                    Ok(n) => (g.guidance, g.said) = (Some(n), v),
                    Err(e) => return fail(g, e.to_string()),
                },
                Some("stop") => {
                    log::info!("navigation: {} stopped guiding", g.app);
                    i.guide = None;
                }
                other => return fail(g, format!("unknown command {other:?}")),
            },
            Some(Err(e)) => return fail(g, e),
            None => {
                log::info!("navigation: {} is gone", g.app);
                i.guide = None;
            }
        }
        i.publish();
        i.tell();
        self.changed.notify_one();
    }
}

/// D-Bus side.
pub struct Iface(pub Navigation);

#[interface(name = "org.linauto.Navigation1")]
impl Iface {
    /// Grows when something is added.
    #[zbus(property(emits_changed_signal = "const"))]
    fn api_version(&self) -> u32 {
        2
    }

    /// Desktop entry of the application that guides, or empty.
    #[zbus(property)]
    pub fn active_guide(&self) -> String {
        self.0.lock().shown.borrow().guide.clone()
    }

    /// The connected car takes turns for its instrument cluster.
    #[zbus(property)]
    pub fn cluster(&self) -> bool {
        self.0.lock().shown.borrow().cluster
    }

    /// The caller guides from now on; an application that guided before is
    /// told and disconnected. Returns a stream socket for one JSON object
    /// per line in both directions; closing it ends the guidance. It lasts
    /// over several connections of the car.
    async fn guide(&self, #[zbus(header)] header: zbus::message::Header<'_>, #[zbus(connection)] conn: &Connection) -> zbus::fdo::Result<zbus::OwnedFd> {
        let app = crate::access::app_of_sender(conn, &header).await;
        let fd = self.0.start(app).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(fd.into())
    }

    /// What the guiding application says, for the car user interface (the
    /// owner of `org.linauto.Host`) only. Returns a stream socket with one
    /// JSON object per line, the last guidance first.
    async fn follow(&self, #[zbus(header)] header: zbus::message::Header<'_>, #[zbus(connection)] conn: &Connection) -> zbus::fdo::Result<zbus::OwnedFd> {
        let host = zbus::names::BusName::try_from("org.linauto.Host").map_err(zbus::Error::from)?;
        let owner = zbus::fdo::DBusProxy::new(conn).await?.get_name_owner(host).await?;
        if header.sender().is_none_or(|s| *s != *owner) {
            return Err(zbus::fdo::Error::AccessDenied("for the car user interface only".into()));
        }
        let fd = self.0.follow().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(fd.into())
    }
}

// ------------------------------------------------------ messages to the car

/// Kind of the manoeuvre for the newer messages, kind and side for the older.
fn kinds(m: &Maneuver, traffic: Side) -> (i32, i32, i32) {
    use turn_side::{LEFT, RIGHT, UNSPECIFIED};
    let kind = m.kind.as_deref().unwrap_or_default();
    // The side of the road on which one turns round or leaves it.
    let near = m.side.unwrap_or(if traffic == Side::Right { Side::Left } else { Side::Right });
    let by_side = |left: i32, right: i32, event: i32, side: Side| match side {
        Side::Left => (left, event, LEFT),
        Side::Right => (right, event, RIGHT),
    };
    match kind {
        "depart" => (maneuver::DEPART, turn_event::DEPART, UNSPECIFIED),
        "arrive" => match m.side {
            Some(s) => by_side(maneuver::DESTINATION_LEFT, maneuver::DESTINATION_RIGHT, turn_event::DESTINATION, s),
            None => (maneuver::DESTINATION, turn_event::DESTINATION, UNSPECIFIED),
        },
        "name_change" => (maneuver::NAME_CHANGE, turn_event::NAME_CHANGE, UNSPECIFIED),
        "continue" | "straight" => (maneuver::STRAIGHT, turn_event::STRAIGHT, UNSPECIFIED),
        "turn_left" => (maneuver::TURN_LEFT, turn_event::TURN, LEFT),
        "turn_right" => (maneuver::TURN_RIGHT, turn_event::TURN, RIGHT),
        "slight_left" => (maneuver::SLIGHT_LEFT, turn_event::SLIGHT_TURN, LEFT),
        "slight_right" => (maneuver::SLIGHT_RIGHT, turn_event::SLIGHT_TURN, RIGHT),
        "sharp_left" => (maneuver::SHARP_LEFT, turn_event::SHARP_TURN, LEFT),
        "sharp_right" => (maneuver::SHARP_RIGHT, turn_event::SHARP_TURN, RIGHT),
        "uturn" => by_side(maneuver::U_TURN_LEFT, maneuver::U_TURN_RIGHT, turn_event::U_TURN, near),
        "merge" => match m.side {
            Some(s) => by_side(maneuver::MERGE_LEFT, maneuver::MERGE_RIGHT, turn_event::MERGE, s),
            None => (maneuver::MERGE, turn_event::MERGE, UNSPECIFIED),
        },
        "fork_left" => (maneuver::FORK_LEFT, turn_event::FORK, LEFT),
        "fork_right" => (maneuver::FORK_RIGHT, turn_event::FORK, RIGHT),
        // The older messages know no "keep"; a fork is what it looks like.
        "keep_left" => (maneuver::KEEP_LEFT, turn_event::FORK, LEFT),
        "keep_right" => (maneuver::KEEP_RIGHT, turn_event::FORK, RIGHT),
        "ramp_left" | "ramp_right" => {
            let side = if kind == "ramp_left" { Side::Left } else { Side::Right };
            match m.ramp {
                Some(Ramp::On) => by_side(maneuver::ON_RAMP_LEFT, maneuver::ON_RAMP_RIGHT, turn_event::ON_RAMP, side),
                _ => by_side(maneuver::OFF_RAMP_LEFT, maneuver::OFF_RAMP_RIGHT, turn_event::OFF_RAMP, side),
            }
        }
        "roundabout" => {
            let (counterclockwise, angle) = (traffic == Side::Right, m.angle.is_some());
            let kind = match (counterclockwise, m.exit.is_some(), angle) {
                (_, false, false) => maneuver::ROUNDABOUT_ENTER,
                (true, _, true) => maneuver::ROUNDABOUT_COUNTERCLOCKWISE_ANGLE,
                (true, _, false) => maneuver::ROUNDABOUT_COUNTERCLOCKWISE,
                (false, _, true) => maneuver::ROUNDABOUT_CLOCKWISE_ANGLE,
                (false, _, false) => maneuver::ROUNDABOUT_CLOCKWISE,
            };
            let event = if kind == maneuver::ROUNDABOUT_ENTER { turn_event::ROUNDABOUT_ENTER } else { turn_event::ROUNDABOUT };
            (kind, event, if counterclockwise { RIGHT } else { LEFT })
        }
        "exit_roundabout" => (maneuver::ROUNDABOUT_EXIT, turn_event::ROUNDABOUT_EXIT, if traffic == Side::Right { RIGHT } else { LEFT }),
        "ferry" => (maneuver::FERRY, turn_event::FERRY, UNSPECIFIED),
        "ferry_train" => (maneuver::FERRY_TRAIN, turn_event::FERRY_TRAIN, UNSPECIFIED),
        _ => (maneuver::UNKNOWN, turn_event::UNKNOWN, UNSPECIFIED),
    }
}

/// "B 3 Harbour Road": number and name of the road, each if it is known; a
/// road without a name is named by the sign.
fn road(m: &Maneuver) -> String {
    let of = |s: &Option<String>| s.as_deref().map(str::trim).unwrap_or_default().to_string();
    let reference = of(&m.reference);
    let name = Some(of(&m.road)).filter(|r| !r.is_empty() && *r != reference).unwrap_or_else(|| of(&m.toward));
    match (reference.is_empty(), name.is_empty()) {
        (_, true) => reference,
        (true, _) => name,
        _ if name.contains(&reference) => name,
        _ => format!("{reference} {name}"),
    }
}

fn shape(arrow: &str, turn_round: Side) -> i32 {
    match arrow {
        "straight" => lane_shape::STRAIGHT,
        "slight left" => lane_shape::SLIGHT_LEFT,
        "slight right" => lane_shape::SLIGHT_RIGHT,
        "left" => lane_shape::LEFT,
        "right" => lane_shape::RIGHT,
        "sharp left" => lane_shape::SHARP_LEFT,
        "sharp right" => lane_shape::SHARP_RIGHT,
        "uturn" if turn_round == Side::Left => lane_shape::U_TURN_LEFT,
        "uturn" => lane_shape::U_TURN_RIGHT,
        _ => lane_shape::UNKNOWN,
    }
}

/// Which way an arrow points, from sharp left to sharp right.
fn direction(shape: i32) -> i32 {
    match shape {
        lane_shape::U_TURN_LEFT => -4,
        lane_shape::SHARP_LEFT => -3,
        lane_shape::LEFT => -2,
        lane_shape::SLIGHT_LEFT => -1,
        lane_shape::SLIGHT_RIGHT => 1,
        lane_shape::RIGHT => 2,
        lane_shape::SHARP_RIGHT => 3,
        lane_shape::U_TURN_RIGHT => 4,
        _ => 0,
    }
}

/// The arrow of a lane to take is the one that points most like the
/// manoeuvre.
fn lanes(m: &Maneuver, traffic: Side) -> Vec<NavLane> {
    let turn_round = m.side.unwrap_or(if traffic == Side::Right { Side::Left } else { Side::Right });
    let kind = m.kind.as_deref().unwrap_or_default();
    let wanted = match kind {
        "uturn" if turn_round == Side::Left => -4,
        "uturn" => 4,
        "sharp_left" => -3,
        "turn_left" => -2,
        "sharp_right" => 3,
        "turn_right" => 2,
        k if k.ends_with("_left") => -1,
        k if k.ends_with("_right") => 1,
        _ => 0,
    };
    let lane = |l: &Lane| {
        let shapes: Vec<i32> = l.arrows.iter().flatten().map(|a| shape(a, turn_round)).collect();
        let shapes = if shapes.is_empty() { vec![lane_shape::UNKNOWN] } else { shapes };
        let best = shapes.iter().map(|s| (direction(*s) - wanted).abs()).min();
        let usable = l.usable == Some(true);
        NavLane {
            directions: shapes.iter().map(|s| NavLaneDirection { shape: Some(*s), highlighted: Some(usable && Some((direction(*s) - wanted).abs()) == best) }).collect(),
        }
    };
    m.lanes.iter().flatten().take(16).map(lane).collect()
}

fn step(m: &Maneuver, traffic: Side) -> NavStep {
    let road = road(m);
    let text = m.text.clone().filter(|t| !t.is_empty());
    let roundabout = m.kind.as_deref() == Some("roundabout");
    NavStep {
        maneuver: Some(NavManeuver {
            kind: Some(kinds(m, traffic).0),
            exit_number: m.exit.filter(|_| roundabout).map(|e| e.min(99) as i32),
            exit_angle: m.angle.filter(|_| roundabout).map(|a| a.round() as i32),
        }),
        road: (!road.is_empty()).then_some(NavRoad { name: Some(road) }),
        lanes: lanes(m, traffic),
        cue: text.map(|t| NavCue { texts: vec![t] }),
    }
}

/// A distance as a driver reads it: value in thousandths and unit.
fn displayed(meters: f64, units: Units) -> (i32, i32) {
    let to = |v: f64, step: f64| ((v / step).round() * step * 1000.0).round() as i32;
    match units {
        Units::Metric if meters < 300.0 => (to(meters, 10.0), distance_unit::METERS),
        Units::Metric if meters < 975.0 => (to(meters, 50.0), distance_unit::METERS),
        Units::Metric if meters < 9950.0 => (to(meters / 1000.0, 0.1), distance_unit::KILOMETERS_P1),
        Units::Metric => (to(meters / 1000.0, 1.0), distance_unit::KILOMETERS),
        Units::Imperial => {
            let miles = meters / 1609.344;
            match miles {
                m if m < 0.1 => (to(meters / 0.3048, 50.0), distance_unit::FEET),
                m if m < 9.95 => (to(m, 0.1), distance_unit::MILES_P1),
                m => (to(m, 1.0), distance_unit::MILES),
            }
        }
    }
}

fn distance(meters: f64, units: Units) -> NavDistance {
    let (e3, unit) = displayed(meters, units);
    let decimal = unit == distance_unit::KILOMETERS_P1 || unit == distance_unit::MILES_P1;
    let display = if decimal { format!("{:.1}", e3 as f64 / 1e3) } else { (e3 / 1000).to_string() };
    NavDistance { meters: Some(whole(meters)), display: Some(display), unit: Some(unit) }
}

fn whole(v: f64) -> i32 {
    // Saturates, and is 0 for what is no number.
    v.max(0.0).round() as i32
}

/// Local time of day in `seconds` from now.
fn arrival(seconds: f64) -> Option<String> {
    let at = std::time::SystemTime::now().checked_add(Duration::try_from_secs_f64(seconds).ok()?)?;
    let t = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as libc::time_t;
    // SAFETY: fills a local struct.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    ok.then(|| format!("{:02}:{:02}", tm.tm_hour, tm.tm_min))
}

fn known(v: Option<f64>) -> Option<f64> {
    v.filter(|v| v.is_finite() && *v >= 0.0)
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Messages {
    status: i32,
    state: NavState,
    turn: Option<NavTurn>,
    position: NavPosition,
    distance: Option<NavTurnDistance>,
}

fn messages(g: &Guidance) -> Messages {
    let traffic = g.traffic.unwrap_or(Side::Right);
    let units = g.units.unwrap_or_default();
    let (to_next, remaining) = (known(g.to_next_m), known(g.remaining_m));
    let remaining_s = known(g.remaining_s);
    let to_next_s = known(g.to_next_s).or_else(|| Some(to_next? * remaining_s? / remaining.filter(|r| *r > 0.0)?));
    let seconds = |s: f64| s.round() as i64;
    let mut m = Messages { status: if g.off_route == Some(true) { navigation_status::REROUTING } else { navigation_status::ACTIVE }, ..Messages::default() };
    m.state.steps = g.maneuver.iter().chain(&g.then).map(|s| step(s, traffic)).collect();
    m.state.destinations = g.destination.iter().map(|d| NavDestination { address: Some(d.clone()) }).collect();
    m.position.step = to_next.map(|d| NavStepDistance { distance: Some(distance(d, units)), seconds: to_next_s.map(seconds) });
    if remaining.is_some() || remaining_s.is_some() {
        m.position.destinations = vec![NavDestinationDistance {
            distance: remaining.map(|d| distance(d, units)),
            arrival: remaining_s.and_then(arrival),
            seconds: remaining_s.map(seconds),
        }];
    }
    m.position.road = g.road.clone().filter(|r| !r.is_empty()).map(|r| NavRoad { name: Some(r) });
    if let Some(n) = &g.maneuver {
        let (_, event, side) = kinds(n, traffic);
        let roundabout = event == turn_event::ROUNDABOUT;
        // The older messages have no other place for the destination.
        let destination = g.destination.clone().filter(|_| event == turn_event::DESTINATION).unwrap_or_default();
        m.turn = Some(NavTurn {
            road: Some(road(n)).filter(|r| !r.is_empty()).unwrap_or(destination),
            side: Some(side),
            event: Some(event),
            exit_number: n.exit.filter(|_| roundabout).map(|e| e.min(99) as i32),
            exit_angle: n.angle.filter(|_| roundabout).map(|a| a.round() as i32),
        });
        m.distance = to_next.map(|d| {
            let (display_e3, unit) = displayed(d, units);
            NavTurnDistance { meters: whole(d), seconds: to_next_s.map_or(0, whole), display_e3: Some(display_e3), display_unit: Some(unit) }
        });
    }
    m
}

/// What the connected car was told.
pub struct Cluster {
    form: ClusterMessages,
    interval: Duration,
    /// The guide the car knows about.
    guide: Option<u64>,
    sent: Option<Messages>,
    last: Option<Instant>,
    /// The car wants no messages for now.
    paused: bool,
    /// The car left the guidance to the phone in this connection.
    granted: bool,
}

impl Cluster {
    pub fn new(form: ClusterMessages, min_interval_ms: u32) -> Self {
        let interval = Duration::from_millis(min_interval_ms.clamp(100, 10_000).into());
        Self { form, interval, guide: None, sent: None, last: None, paused: false, granted: false }
    }

    /// The car asks for everything (again), or for nothing.
    pub fn wanted(&mut self, wanted: bool) {
        self.paused = !wanted;
        self.sent = None;
    }

    /// Who guides from the view of the car. True: the navigation of the car
    /// took over from the phone. A car that says so without having left the
    /// guidance to the phone before only describes its state.
    pub fn on_focus(&mut self, focus: i32) -> bool {
        let taken = focus == nav_focus::NATIVE && self.granted && self.guide.is_some();
        self.granted = focus == nav_focus::PROJECTED;
        taken
    }

    /// Brings the car up to date; called on changes and regularly, because
    /// a car accepts only so many messages.
    pub fn update(&mut self, phone: &mut PhoneSession, current: Option<(u64, Option<Guidance>)>, now: Instant) -> Result<(), linauto_protocol::Error> {
        let guide = current.as_ref().map(|c| c.0);
        if guide != self.guide {
            if guide.is_some() {
                phone.request_nav_focus(nav_focus::PROJECTED)?;
            } else if self.sent.take().is_some() && !self.paused {
                phone.navigation_send(navigation::STATUS, &NavStatus { status: navigation_status::INACTIVE })?;
            }
            self.guide = guide;
        }
        let Some((_, Some(guidance))) = current else { return Ok(()) };
        if self.paused || self.last.is_some_and(|t| now.duration_since(t) < self.interval) {
            return Ok(());
        }
        let new = messages(&guidance);
        if self.sent.as_ref() == Some(&new) {
            return Ok(());
        }
        let old = self.sent.as_ref();
        let (state, turn) = (self.form != ClusterMessages::Turn, self.form != ClusterMessages::State);
        // Not open yet: tried again with the next call.
        if old.is_none_or(|o| o.status != new.status) && !phone.navigation_send(navigation::STATUS, &NavStatus { status: new.status })? {
            return Ok(());
        }
        if state && old.is_none_or(|o| o.state != new.state) {
            phone.navigation_send(navigation::STATE, &new.state)?;
        }
        if let Some(t) = new.turn.as_ref().filter(|t| turn && old.is_none_or(|o| o.turn.as_ref() != Some(t))) {
            phone.navigation_send(navigation::TURN, t)?;
        }
        if state && old.is_none_or(|o| o.position != new.position) {
            phone.navigation_send(navigation::POSITION, &new.position)?;
        }
        if let Some(d) = new.distance.as_ref().filter(|d| turn && old.is_none_or(|o| o.distance.as_ref() != Some(d))) {
            phone.navigation_send(navigation::DISTANCE, d)?;
        }
        self.sent = Some(new);
        self.last = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guidance(v: Value) -> Guidance {
        serde_json::from_value(v).unwrap()
    }

    fn kind(v: Value) -> (i32, i32, i32) {
        kinds(&serde_json::from_value(v).unwrap(), Side::Right)
    }

    #[test]
    fn every_kind_of_manoeuvre_is_known() {
        for k in "depart arrive continue straight turn_left turn_right slight_left slight_right sharp_left sharp_right uturn merge \
                  fork_left fork_right ramp_left ramp_right roundabout exit_roundabout keep_left keep_right name_change ferry ferry_train"
            .split_whitespace()
        {
            let (new, old, _) = kind(json!({ "type": k }));
            assert!(new != maneuver::UNKNOWN && old != turn_event::UNKNOWN, "{k}");
        }
        assert_eq!(kind(json!({ "type": "unknown" })), (0, 0, turn_side::UNSPECIFIED));
        assert_eq!(kind(json!({ "type": "something new" })).0, 0);
        assert_eq!(kind(json!({ "type": "uturn" })).0, maneuver::U_TURN_LEFT);
        assert_eq!(kind(json!({ "type": "ramp_right", "ramp": "on" })).0, maneuver::ON_RAMP_RIGHT);
        assert_eq!(kind(json!({ "type": "roundabout", "exit": 2 })).0, maneuver::ROUNDABOUT_COUNTERCLOCKWISE);
        let left = Maneuver { kind: Some("roundabout".into()), exit: Some(2), ..Maneuver::default() };
        assert_eq!(kinds(&left, Side::Left).0, maneuver::ROUNDABOUT_CLOCKWISE);
    }

    #[test]
    fn names_of_roads() {
        let name = |v: Value| road(&serde_json::from_value(v).unwrap());
        assert_eq!(name(json!({ "ref": "B 3", "road": "Harbour Road", "toward": "Port" })), "B 3 Harbour Road");
        assert_eq!(name(json!({ "ref": "A 1", "road": null, "toward": "North" })), "A 1 North");
        assert_eq!(name(json!({ "ref": "A 1", "road": "A 1", "toward": "North" })), "A 1 North");
        assert_eq!(name(json!({ "ref": "A 1" })), "A 1");
        assert_eq!(name(json!({ "toward": "North" })), "North");
        assert_eq!(name(json!({})), "");
    }

    #[test]
    fn distances_as_a_driver_reads_them() {
        let d = |m, u| {
            let d = distance(m, u);
            (d.display.unwrap(), d.unit.unwrap())
        };
        let text = |s: &str, u| (s.to_string(), u);
        assert_eq!(d(3.0, Units::Metric), text("0", distance_unit::METERS));
        assert_eq!(d(42.0, Units::Metric), text("40", distance_unit::METERS));
        assert_eq!(d(420.0, Units::Metric), text("400", distance_unit::METERS));
        assert_eq!(d(960.0, Units::Metric), text("950", distance_unit::METERS));
        assert_eq!(d(980.0, Units::Metric), text("1.0", distance_unit::KILOMETERS_P1));
        assert_eq!(d(9960.0, Units::Metric), text("10", distance_unit::KILOMETERS));
        assert_eq!(d(100.0, Units::Imperial), text("350", distance_unit::FEET));
        assert_eq!(d(800.0, Units::Imperial), text("0.5", distance_unit::MILES_P1));
        assert_eq!(d(80_467.0, Units::Imperial), text("50", distance_unit::MILES));
    }

    #[test]
    fn a_full_guidance() {
        let g = guidance(json!({
            "cmd": "guidance", "unknown": [1], "off_route": false, "road": "Main Street", "to_next_m": 420.0, "remaining_m": 12000.0, "remaining_s": 600,
            "maneuver": { "type": "turn_right", "text": "Turn right", "road": "Harbour Road", "ref": "B 3", "exit": null, "at_m": 1.0,
                          "lanes": [{ "arrows": ["left"], "use": false }, { "arrows": ["straight", "right"], "use": true }, { "arrows": [], "use": true }] },
            "then": { "type": "roundabout", "exit": 2, "angle": 181.4 },
        }));
        let m = messages(&g);
        assert_eq!(m.status, navigation_status::ACTIVE);
        assert_eq!(m.state.steps.len(), 2);
        let s = &m.state.steps[0];
        assert_eq!(s.road.as_ref().unwrap().name.as_deref(), Some("B 3 Harbour Road"));
        let marks: Vec<Vec<bool>> = s.lanes.iter().map(|l| l.directions.iter().map(|d| d.highlighted.unwrap()).collect()).collect();
        assert_eq!(marks, [vec![false], vec![false, true], vec![true]]);
        let r = m.state.steps[1].maneuver.as_ref().unwrap();
        assert_eq!((r.kind, r.exit_number, r.exit_angle), (Some(maneuver::ROUNDABOUT_COUNTERCLOCKWISE_ANGLE), Some(2), Some(181)));
        assert_eq!(m.position.step.as_ref().unwrap().seconds, Some(21));
        assert_eq!(m.distance, Some(NavTurnDistance { meters: 420, seconds: 21, display_e3: Some(400_000), display_unit: Some(distance_unit::METERS) }));
        let arrival = m.position.destinations[0].arrival.clone().unwrap();
        assert!(arrival.len() == 5 && arrival.as_bytes()[2] == b':');
    }

    #[test]
    fn nonsense_does_no_harm() {
        assert_eq!(messages(&Guidance::default()).turn, None);
        let m = messages(&guidance(json!({ "maneuver": {}, "to_next_m": -5, "remaining_m": 1e300, "remaining_s": 1e300 })));
        assert!(m.position.step.is_none() && m.position.destinations[0].arrival.is_none());
        assert_eq!(m.position.destinations[0].distance.as_ref().unwrap().meters, Some(i32::MAX));
        assert!(serde_json::from_value::<Guidance>(json!({ "to_next_m": "far" })).is_err());
    }

    #[tokio::test]
    async fn one_guides_at_a_time() {
        use std::io::{BufRead, BufReader, Write};
        let n = Navigation::default();
        let settle = || tokio::time::sleep(Duration::from_millis(20));
        let open = |app: &str| {
            let s = std::os::unix::net::UnixStream::from(n.start(app.into()).unwrap());
            s.set_nonblocking(true).unwrap();
            BufReader::new(s)
        };
        let read = |s: &mut BufReader<std::os::unix::net::UnixStream>| -> Vec<Value> {
            std::iter::from_fn(|| {
                let mut l = String::new();
                s.read_line(&mut l).ok().filter(|n| *n > 0).map(|_| serde_json::from_str(&l).unwrap())
            })
            .collect()
        };
        let mut first = open("org.example.First");
        first.get_mut().write_all(b"{\"cmd\":\"guidance\",\"to_next_m\":5}\nnot json\n{\"cmd\":\"dance\"}\n").unwrap();
        settle().await;
        assert_eq!(n.current().unwrap().1.unwrap().to_next_m, Some(5.0));
        n.car(Some(true));
        settle().await;
        let l = read(&mut first);
        assert_eq!(l[0], json!({ "event": "car", "connected": false, "cluster": false }));
        assert_eq!((&l[1]["event"], &l[2]["event"]), (&json!("error"), &json!("error")));
        assert_eq!(l[3], json!({ "event": "car", "connected": true, "cluster": true }));

        let second = open("org.example.Second");
        settle().await;
        assert_eq!(read(&mut first), [json!({ "event": "stopped", "reason": "replaced" })]);
        let mut follower = BufReader::new(std::os::unix::net::UnixStream::from(n.follow().unwrap()));
        follower.get_ref().set_nonblocking(true).unwrap();
        second.get_ref().write_all(b"{\"cmd\":\"guidance\",\"to_next_m\":7}\n").unwrap();
        // The first one leaving late changes nothing.
        drop(first);
        settle().await;
        assert_eq!(*n.shown().borrow(), Shown { guide: "org.example.Second".into(), cluster: true });
        drop(second);
        settle().await;
        assert!(n.current().is_none());
        let l = read(&mut follower);
        assert_eq!(l[0], json!({ "event": "guidance", "app": "org.example.Second", "guidance": null }));
        assert_eq!((&l[1]["guidance"]["to_next_m"], &l.last().unwrap()["app"]), (&json!(7), &json!("")));
    }
}
