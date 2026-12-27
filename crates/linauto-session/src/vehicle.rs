//! What the car measures, for applications (`org.linauto.Vehicle1`).
//!
//! An application subscribes to sensors over D-Bus and gets a socket with
//! one JSON object per line; see docs/navigation-apps/. The car is asked for
//! a sensor when the first application wants it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use linauto_protocol::ids::{self, ev_connector, fuel_type, gear, head_light, location_source, sensor_error, sensor_type, turn_indicator};
use linauto_protocol::messages::AxesSample;
use linauto_protocol::phone::{SensorEvent, SensorInfo};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, watch};
use zbus::{interface, Connection};

use crate::access;
use crate::config::LocationAccess;
use crate::lines::Lines;

/// Without a value for this long a sensor that sends all the time is silent.
const SILENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Values all the time.
    Stream,
    /// A state; only changes are passed on.
    State,
}

struct Sensor {
    name: &'static str,
    kind: Kind,
    /// Tells where the car is or lets a program work out its way.
    private: bool,
    code: i32,
}

const fn sensor(name: &'static str, kind: Kind, private: bool, code: i32) -> Sensor {
    Sensor { name, kind, private, code }
}

static SENSORS: &[Sensor] = &[
    sensor("location", Kind::Stream, true, sensor_type::LOCATION),
    sensor("speed", Kind::Stream, true, sensor_type::SPEED),
    sensor("acceleration", Kind::Stream, true, sensor_type::ACCELEROMETER),
    sensor("rotation", Kind::Stream, true, sensor_type::GYROSCOPE),
    sensor("compass", Kind::Stream, true, sensor_type::COMPASS),
    sensor("wheels", Kind::Stream, true, sensor_type::DEAD_RECKONING),
    sensor("satellites", Kind::Stream, true, sensor_type::SATELLITES),
    sensor("odometer", Kind::State, true, sensor_type::ODOMETER),
    sensor("gear", Kind::State, false, sensor_type::GEAR),
    sensor("parking_brake", Kind::State, false, sensor_type::PARKING_BRAKE),
    sensor("lights", Kind::State, false, sensor_type::LIGHT),
    sensor("night", Kind::State, false, sensor_type::NIGHT_MODE),
    sensor("driving_status", Kind::State, false, sensor_type::DRIVING_STATUS),
    sensor("fuel", Kind::State, false, sensor_type::FUEL),
    sensor("temperature", Kind::State, false, sensor_type::ENVIRONMENT),
];

fn by_name(name: &str) -> Option<&'static Sensor> {
    SENSORS.iter().find(|s| s.name == name)
}

/// When data of the car arrived. No car says when it measured.
#[derive(Debug, Clone, Copy)]
pub struct Arrival {
    at: Instant,
    unix_ms: u64,
    monotonic_us: u64,
}

impl Arrival {
    pub fn now() -> Self {
        // SAFETY: fills a local struct.
        let mut t: libc::timespec = unsafe { std::mem::zeroed() };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        Self {
            at: Instant::now(),
            unix_ms: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
            monotonic_us: t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000,
        }
    }
}

fn scaled(v: i32, scale: f64) -> Value {
    json!(v as f64 / scale)
}

fn axes(a: &AxesSample) -> Vec<(&'static str, Option<Value>)> {
    vec![("x", a.x_e3.map(|v| scaled(v, 1e3))), ("y", a.y_e3.map(|v| scaled(v, 1e3))), ("z", a.z_e3.map(|v| scaled(v, 1e3)))]
}

/// Sensor and fields of a value of the car; `None` for one without content.
/// What the car leaves out is left out.
fn fields(ev: &SensorEvent) -> Option<(i32, Map<String, Value>)> {
    let (code, fields) = match ev {
        SensorEvent::Location { latitude_e7, longitude_e7, accuracy_e3, altitude_e2, speed_e3, bearing_e6 } => {
            // A receiver without a position sends zeros.
            let valid = (*latitude_e7, *longitude_e7) != (0, 0) && latitude_e7.unsigned_abs() <= 900_000_000 && longitude_e7.unsigned_abs() <= 1_800_000_000;
            if !valid {
                return None;
            }
            (
                sensor_type::LOCATION,
                vec![
                    ("lat", Some(scaled(*latitude_e7, 1e7))),
                    ("lon", Some(scaled(*longitude_e7, 1e7))),
                    ("accuracy", accuracy_e3.map(|v| json!(v as f64 / 1e3))),
                    ("altitude", altitude_e2.map(|v| scaled(v, 1e2))),
                    ("speed", speed_e3.map(|v| scaled(v, 1e3))),
                    ("course", bearing_e6.map(|v| scaled(v.rem_euclid(360_000_000), 1e6))),
                ],
            )
        }
        SensorEvent::Speed { speed_e3 } => (sensor_type::SPEED, vec![("speed", Some(scaled(*speed_e3, 1e3)))]),
        SensorEvent::Acceleration(a) => (sensor_type::ACCELEROMETER, axes(a)),
        SensorEvent::Rotation(a) => (sensor_type::GYROSCOPE, axes(a)),
        SensorEvent::Compass { bearing_e6, pitch_e6, roll_e6 } => (
            sensor_type::COMPASS,
            vec![
                ("course", Some(scaled(bearing_e6.rem_euclid(360_000_000), 1e6))),
                ("pitch", pitch_e6.map(|v| scaled(v, 1e6))),
                ("roll", roll_e6.map(|v| scaled(v, 1e6))),
            ],
        ),
        SensorEvent::DeadReckoning { steering_angle_e1, wheel_speed_e3 } => (
            sensor_type::DEAD_RECKONING,
            vec![
                ("steering_angle", steering_angle_e1.map(|v| scaled(v, 10.0))),
                ("speeds", (!wheel_speed_e3.is_empty()).then(|| wheel_speed_e3.iter().map(|v| scaled(*v, 1e3)).collect())),
            ],
        ),
        SensorEvent::Satellites { in_use, in_view } => (sensor_type::SATELLITES, vec![("in_use", Some(json!(in_use))), ("in_view", in_view.map(|v| json!(v)))]),
        SensorEvent::Odometer { total_e1, trip_e1 } => {
            (sensor_type::ODOMETER, vec![("total_km", Some(scaled(*total_e1, 10.0))), ("trip_km", trip_e1.map(|v| scaled(v, 10.0)))])
        }
        SensorEvent::Gear(g) => {
            let name = match *g {
                gear::PARK => json!("park"),
                gear::REVERSE => json!("reverse"),
                gear::NEUTRAL => json!("neutral"),
                gear::DRIVE => json!("drive"),
                n @ 1..=10 => json!(n.to_string()),
                _ => return None,
            };
            (sensor_type::GEAR, vec![("gear", Some(name))])
        }
        SensorEvent::ParkingBrake(on) => (sensor_type::PARKING_BRAKE, vec![("on", Some(json!(on)))]),
        SensorEvent::Light { head_light: h, turn_indicator: t, hazard } => {
            let head = h.and_then(|h| match h {
                head_light::OFF => Some("off"),
                head_light::ON => Some("on"),
                head_light::HIGH => Some("high"),
                _ => None,
            });
            let turn = t.and_then(|t| match t {
                turn_indicator::NONE => Some("none"),
                turn_indicator::LEFT => Some("left"),
                turn_indicator::RIGHT => Some("right"),
                _ => None,
            });
            (sensor_type::LIGHT, vec![("head", head.map(Value::from)), ("indicator", turn.map(Value::from)), ("hazard", hazard.map(Value::from))])
        }
        SensorEvent::NightMode(on) => (sensor_type::NIGHT_MODE, vec![("on", Some(json!(on)))]),
        SensorEvent::DrivingStatus(d) => {
            use ids::driving_status::*;
            let names = [(NO_VIDEO, "video"), (NO_KEYBOARD_INPUT, "keyboard"), (NO_VOICE_INPUT, "voice"), (NO_CONFIG, "settings"), (LIMIT_MESSAGE_LEN, "long_messages")];
            let forbidden: Value = names.iter().filter(|(bit, _)| d & bit != 0).map(|(_, n)| *n).collect();
            (sensor_type::DRIVING_STATUS, vec![("forbidden", Some(forbidden))])
        }
        SensorEvent::Fuel { level, range, low } => {
            (sensor_type::FUEL, vec![("level_percent", level.map(|v| json!(v))), ("range_km", range.map(|v| json!(v))), ("low", low.map(|v| json!(v)))])
        }
        SensorEvent::Temperature { celsius_e3 } => (sensor_type::ENVIRONMENT, vec![("celsius", Some(scaled(*celsius_e3, 1e3)))]),
    };
    let fields: Map<String, Value> = fields.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect();
    (!fields.is_empty()).then_some((code, fields))
}

/// What is known about a sensor of the connected car.
#[derive(Default)]
struct Slot {
    /// The car lists it, but refused it or reports it broken.
    failed: bool,
    last: Option<(Instant, Map<String, Value>, String)>,
}

struct Car {
    info: SensorInfo,
    slots: HashMap<i32, Slot>,
}

impl Car {
    fn has(&self, code: i32) -> bool {
        self.info.types.contains(&code)
    }

    fn event(&self) -> Value {
        let mut event = json!({ "event": "car", "connected": true, "location_source": source_names(self.info.location_source) });
        for (key, names) in [("fuel_types", known_names(&self.info.fuel_types, fuel_name)), ("connectors", known_names(&self.info.ev_connectors, connector_name))] {
            if let Some(names) = names {
                event[key] = json!(names);
            }
        }
        event
    }
}

/// Names of what the car lists. A number without a name stays visible as
/// "unknown": with it left out, a hybrid could pass for an electric car.
/// `None` if there is no name at all, which tells as little as no list.
fn known_names(codes: &[i32], name: fn(i32) -> Option<&'static str>) -> Option<Vec<&'static str>> {
    let mut names = Vec::new();
    for n in codes.iter().map(|c| name(*c).unwrap_or("unknown")) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names.iter().any(|n| *n != "unknown").then_some(names)
}

fn fuel_name(code: i32) -> Option<&'static str> {
    Some(match code {
        fuel_type::UNLEADED => "unleaded",
        fuel_type::LEADED => "leaded",
        fuel_type::DIESEL_1 => "diesel_1",
        fuel_type::DIESEL_2 => "diesel_2",
        fuel_type::BIODIESEL => "biodiesel",
        fuel_type::E85 => "e85",
        fuel_type::LPG => "lpg",
        fuel_type::CNG => "cng",
        fuel_type::LNG => "lng",
        fuel_type::ELECTRIC => "electric",
        fuel_type::HYDROGEN => "hydrogen",
        fuel_type::OTHER => "other",
        _ => return None,
    })
}

fn connector_name(code: i32) -> Option<&'static str> {
    Some(match code {
        ev_connector::J1772 => "type1",
        ev_connector::MENNEKES => "type2",
        ev_connector::CHADEMO => "chademo",
        ev_connector::COMBO_1 => "ccs1",
        ev_connector::COMBO_2 => "ccs2",
        ev_connector::TESLA_ROADSTER => "tesla_roadster",
        ev_connector::TESLA_HPWC => "tesla_hpwc",
        ev_connector::TESLA_SUPERCHARGER => "tesla_supercharger",
        ev_connector::GBT => "gbt",
        ev_connector::NACS => "nacs",
        ev_connector::OTHER => "other",
        _ => return None,
    })
}

fn source_names(bits: u32) -> Vec<&'static str> {
    [
        (location_source::RAW, "satellites_only"),
        (location_source::DEAD_RECKONED, "dead_reckoned"),
        (location_source::PRIOR_LOCATIONS, "prior_locations"),
        (location_source::GYROSCOPE, "gyroscope"),
        (location_source::ACCELEROMETER, "accelerometer"),
        (location_source::COMPASS, "compass"),
        (location_source::WHEEL_SPEED, "wheel_speed"),
        (location_source::STEERING_ANGLE, "steering_angle"),
        (location_source::CAR_SPEED, "car_speed"),
    ]
    .into_iter()
    .filter_map(|(bit, name)| (bits & bit != 0).then_some(name))
    .collect()
}

struct Want {
    name: String,
    /// `None`: this version does not know the sensor.
    sensor: Option<&'static Sensor>,
    interval: Duration,
    status: &'static str,
    sent: Option<Instant>,
    /// The value being passed on went out with the status.
    fresh: bool,
}

struct Client {
    id: u64,
    app: String,
    /// May read position and movement.
    allowed: bool,
    wants: Vec<Want>,
    lines: Lines,
}

impl Client {
    fn may(&self, s: &Sensor) -> bool {
        !s.private || self.allowed
    }
}

struct Inner {
    car: Option<Car>,
    clients: Vec<Client>,
    next_id: u64,
    demand: mpsc::UnboundedSender<i32>,
    offered: watch::Sender<Vec<String>>,
}

impl Inner {
    fn status(&self, c: &Client, w: &Want, now: Instant) -> &'static str {
        let Some(s) = w.sensor else { return "unknown" };
        if !c.may(s) {
            return "denied";
        }
        let Some(car) = &self.car else { return "no_car" };
        let slot = car.slots.get(&s.code);
        if !car.has(s.code) || slot.is_some_and(|s| s.failed) {
            return "absent";
        }
        match slot.and_then(|s| s.last.as_ref()) {
            None => "waiting",
            Some((t, ..)) if s.kind == Kind::Stream && now.duration_since(*t) > SILENCE => "silent",
            Some(_) => "ok",
        }
    }

    /// Tells every client what changed in the status of its sensors; one
    /// that becomes "ok" gets the last value along.
    fn refresh(&mut self, now: Instant) {
        let mut clients = std::mem::take(&mut self.clients);
        clients.retain_mut(|c| {
            for i in 0..c.wants.len() {
                let status = self.status(c, &c.wants[i], now);
                let w = &mut c.wants[i];
                if w.status == status {
                    continue;
                }
                w.status = status;
                let mut ok = c.lines.send(&json!({ "event": "status", "sensor": w.name, "status": status }));
                if status == "ok" {
                    let last = w.sensor.and_then(|s| self.car.as_ref()?.slots.get(&s.code)?.last.as_ref());
                    if let Some((_, _, line)) = last {
                        (w.sent, w.fresh) = (Some(now), true);
                        ok &= c.lines.send_line(line.clone());
                    }
                }
                if !ok {
                    log::warn!("vehicle: {} does not read, disconnected", c.app);
                    return false;
                }
            }
            true
        });
        self.clients = clients;
    }

    /// Asks the car for what the clients want.
    fn ask_car(&self) {
        let Some(car) = &self.car else { return };
        for s in SENSORS {
            let wanted = self.clients.iter().any(|c| c.may(s) && c.wants.iter().any(|w| w.sensor.is_some_and(|x| x.code == s.code)));
            if wanted && car.has(s.code) {
                let _ = self.demand.send(s.code);
            }
        }
    }

    fn tell_car(&mut self) {
        let event = self.car.as_ref().map_or_else(|| json!({ "event": "car", "connected": false }), Car::event);
        self.clients.retain(|c| c.lines.send(&event));
        let offered = self.car.iter().flat_map(|car| SENSORS.iter().filter(|s| car.has(s.code))).map(|s| s.name.to_string()).collect();
        self.offered.send_replace(offered);
    }
}

/// The values of the car and those who read them. Cheap to clone.
#[derive(Clone)]
pub struct Vehicle {
    inner: Arc<Mutex<Inner>>,
    policy: LocationAccess,
}

impl Vehicle {
    /// The receiver gets the sensor types to ask the car for.
    pub fn new(policy: LocationAccess) -> (Self, mpsc::UnboundedReceiver<i32>) {
        let (demand, rx) = mpsc::unbounded_channel();
        let inner = Inner { car: None, clients: Vec::new(), next_id: 0, demand, offered: watch::Sender::default() };
        (Self { inner: Arc::new(Mutex::new(inner)), policy }, rx)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn offered(&self) -> watch::Receiver<Vec<String>> {
        self.lock().offered.subscribe()
    }

    /// A car is connected; `None`: it has no sensors.
    pub fn connected(&self, info: Option<SensorInfo>) {
        let mut i = self.lock();
        let info = info.unwrap_or_default();
        i.car = Some(Car { info, slots: HashMap::new() });
        i.tell_car();
        i.refresh(Instant::now());
        i.ask_car();
    }

    pub fn disconnected(&self) {
        let mut i = self.lock();
        if i.car.take().is_some() {
            i.tell_car();
            i.refresh(Instant::now());
        }
    }

    /// The car answered the request of a sensor.
    pub fn answered(&self, code: i32, status: i32) {
        if status != ids::status::SUCCESS {
            self.failed(code, sensor_error::PERMANENT);
        }
    }

    pub fn failed(&self, code: i32, error: i32) {
        let mut i = self.lock();
        let Some(car) = &mut i.car else { return };
        let slot = car.slots.entry(code).or_default();
        slot.failed = error == sensor_error::PERMANENT;
        if error != sensor_error::OK {
            slot.last = None;
        }
        i.refresh(Instant::now());
    }

    pub fn sample(&self, ev: &SensorEvent, at: Arrival) {
        let Some((code, fields)) = fields(ev) else { return };
        let Some(s) = SENSORS.iter().find(|s| s.code == code) else { return };
        let mut i = self.lock();
        let Some(car) = &mut i.car else { return };
        let slot = car.slots.entry(code).or_default();
        // Cars may repeat a state many times a second.
        if s.kind == Kind::State && !slot.failed && slot.last.as_ref().is_some_and(|l| l.1 == fields) {
            return;
        }
        let mut v = Map::new();
        v.insert("event".into(), "value".into());
        v.insert("sensor".into(), s.name.into());
        v.insert("time_ms".into(), at.unix_ms.into());
        v.insert("monotonic_us".into(), at.monotonic_us.into());
        v.extend(fields.clone());
        let line = format!("{}\n", Value::Object(v));
        slot.failed = false;
        slot.last = Some((at.at, fields, line.clone()));
        i.clients.iter_mut().flat_map(|c| &mut c.wants).for_each(|w| w.fresh = false);
        // Sends the value to those whose status becomes "ok" by it.
        i.refresh(at.at);
        i.clients.retain_mut(|c| {
            let may = c.may(s);
            for w in c.wants.iter_mut().filter(|w| may && w.sensor.is_some_and(|x| x.code == code)) {
                // Intervals of cars vary; a value a little early counts.
                let due = w.sent.is_none_or(|t| s.kind == Kind::State || at.at.duration_since(t) >= w.interval.mul_f32(0.8));
                if due && !w.fresh {
                    w.sent = Some(at.at);
                    if !c.lines.send_line(line.clone()) {
                        log::warn!("vehicle: {} does not read, disconnected", c.app);
                        return false;
                    }
                }
            }
            true
        });
    }

    /// Notices sensors that fell silent.
    pub fn tick(&self) {
        self.lock().refresh(Instant::now());
    }

    fn subscribe(&self, app: String, allowed: bool, wants: HashMap<String, u32>) -> std::io::Result<std::os::fd::OwnedFd> {
        let mut i = self.lock();
        let id = i.next_id;
        i.next_id += 1;
        let hub = self.clone();
        let (lines, fd) = Lines::open(move |line| {
            if line.is_none() {
                hub.lock().clients.retain(|c| c.id != id);
            }
        })?;
        let mut wants: Vec<Want> = wants
            .into_iter()
            .map(|(name, ms)| Want { sensor: by_name(&name), name, interval: Duration::from_millis(ms.into()), status: "", sent: None, fresh: false })
            .collect();
        wants.sort_by(|a, b| a.name.cmp(&b.name));
        let private = if wants.iter().any(|w| w.sensor.is_some_and(|s| s.private)) { format!(" (position and movement: {})", if allowed { "allowed" } else { "denied" }) } else { String::new() };
        log::info!("vehicle: {app} reads {}{private}", wants.iter().map(|w| w.name.as_str()).collect::<Vec<_>>().join(", "));
        lines.send(&i.car.as_ref().map_or_else(|| json!({ "event": "car", "connected": false }), Car::event));
        i.clients.push(Client { id, app, allowed, wants, lines });
        i.refresh(Instant::now());
        i.ask_car();
        Ok(fd)
    }

    /// Whether an application may read position and movement.
    fn allows(&self, app: &str, choices: &access::Choices) -> bool {
        choices.allows(app, self.policy == LocationAccess::Allow)
    }

    /// The user changed the choices: they count at once, also for those who
    /// read already.
    pub fn reload(&self) {
        let choices = access::Choices::load();
        self.judge(|app| self.allows(app, &choices));
    }

    fn judge(&self, allows: impl Fn(&str) -> bool) {
        let mut i = self.lock();
        for c in &mut i.clients {
            let allowed = allows(&c.app);
            if c.allowed != allowed {
                log::info!("vehicle: {} {} read position and movement", c.app, if allowed { "may" } else { "may no longer" });
                c.allowed = allowed;
            }
        }
        i.refresh(Instant::now());
        i.ask_car();
    }
}

/// D-Bus side.
pub struct Iface(pub Vehicle);

#[interface(name = "org.linauto.Vehicle1")]
impl Iface {
    /// Grows when something is added.
    #[zbus(property(emits_changed_signal = "const"))]
    fn api_version(&self) -> u32 {
        3
    }

    /// Sensors the connected car offers; empty without a car. A car may
    /// offer a sensor and never send a value.
    #[zbus(property)]
    pub fn sensors(&self) -> Vec<String> {
        self.0.lock().offered.borrow().clone()
    }

    /// Values of the given sensors, with the shortest time between two
    /// values in milliseconds (0: all the car sends). Returns a stream socket
    /// with one JSON object per line; closing it ends the subscription. It
    /// lasts over several connections of the car.
    async fn subscribe(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &Connection,
        sensors: HashMap<String, u32>,
    ) -> zbus::fdo::Result<zbus::OwnedFd> {
        if sensors.is_empty() || sensors.len() > 64 {
            return Err(zbus::fdo::Error::InvalidArgs("sensors: 1 to 64 names".into()));
        }
        let private = sensors.keys().any(|n| by_name(n).is_some_and(|s| s.private));
        let app = access::app_of_sender(conn, &header).await;
        if private {
            access::note(&app);
        }
        let allowed = self.0.allows(&app, &access::Choices::load());
        let fd = self.0.subscribe(app, allowed, sensors).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(fd.into())
    }

    /// Opens the page of the settings on the phone where the user switches
    /// which applications read position and movement. For a button of an
    /// application that is switched off; `activation_token` as in
    /// org.freedesktop.Application, or empty.
    async fn show_permission(&self, activation_token: String) -> zbus::fdo::Result<()> {
        access::show_settings(&activation_token).map_err(|e| zbus::fdo::Error::Failed(format!("the settings do not open: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    struct App(BufReader<std::os::unix::net::UnixStream>);

    impl App {
        fn new(v: &Vehicle, allowed: bool, wants: &[(&str, u32)]) -> Self {
            let fd = v.subscribe("org.example.Maps".into(), allowed, wants.iter().map(|(n, i)| (n.to_string(), *i)).collect()).unwrap();
            let s = std::os::unix::net::UnixStream::from(fd);
            s.set_nonblocking(true).unwrap();
            Self(BufReader::new(s))
        }

        /// Everything that arrives until nothing more comes.
        async fn lines(&mut self) -> Vec<Value> {
            let mut out = Vec::new();
            for _ in 0..20 {
                tokio::task::yield_now().await;
                tokio::time::sleep(Duration::from_millis(1)).await;
                let mut l = String::new();
                while self.0.read_line(&mut l).is_ok_and(|n| n > 0) {
                    out.push(serde_json::from_str(&std::mem::take(&mut l)).unwrap());
                }
            }
            out
        }
    }

    fn car(types: &[i32]) -> Option<SensorInfo> {
        Some(SensorInfo { channel: 1, types: types.to_vec(), location_source: location_source::DEAD_RECKONED, ..Default::default() })
    }

    fn statuses(l: &[Value]) -> Vec<(String, String)> {
        let text = |v: &Value, k: &str| v[k].as_str().unwrap().to_string();
        l.iter().filter(|v| v["event"] == "status").map(|v| (text(v, "sensor"), text(v, "status"))).collect()
    }

    fn drain(rx: &mut mpsc::UnboundedReceiver<i32>) -> Vec<i32> {
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    fn speed(mm: i32) -> SensorEvent {
        SensorEvent::Speed { speed_e3: mm }
    }

    #[tokio::test]
    async fn missing_and_silent_are_told_apart() {
        let (v, mut demand) = Vehicle::new(LocationAccess::Allow);
        let mut app = App::new(&v, true, &[("speed", 0), ("lights", 0), ("gear", 0), ("warp", 0)]);
        let l = app.lines().await;
        assert_eq!(l[0], json!({ "event": "car", "connected": false }));
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(statuses(&l), [s("gear", "no_car"), s("lights", "no_car"), s("speed", "no_car"), s("warp", "unknown")]);
        assert!(drain(&mut demand).is_empty());

        v.connected(car(&[sensor_type::SPEED, sensor_type::GEAR, sensor_type::LOCATION]));
        let l = app.lines().await;
        assert_eq!(l[0], json!({ "event": "car", "connected": true, "location_source": ["dead_reckoned"] }));
        assert_eq!(statuses(&l), [s("gear", "waiting"), s("lights", "absent"), s("speed", "waiting")]);
        // Only what somebody wants is asked for.
        assert_eq!(drain(&mut demand), [sensor_type::SPEED, sensor_type::GEAR]);

        v.sample(&speed(13_900), Arrival::now());
        v.answered(sensor_type::GEAR, ids::status::INVALID_SENSOR);
        let l = app.lines().await;
        assert_eq!(statuses(&l), [s("speed", "ok"), s("gear", "absent")]);
        let values: Vec<_> = l.iter().filter(|v| v["event"] == "value").collect();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0]["speed"], 13.9);
        assert!(values[0]["time_ms"].as_u64().unwrap() > 1_700_000_000_000);

        v.lock().refresh(Instant::now() + SILENCE + Duration::from_secs(1));
        assert_eq!(statuses(&app.lines().await), [s("speed", "silent")]);
        v.sample(&speed(0), Arrival::now());
        assert_eq!(statuses(&app.lines().await), [s("speed", "ok")]);

        // The subscription lasts over connections.
        v.disconnected();
        assert_eq!(statuses(&app.lines().await), [s("gear", "no_car"), s("lights", "no_car"), s("speed", "no_car")]);
        v.connected(car(&[sensor_type::SPEED]));
        assert_eq!(statuses(&app.lines().await), [s("gear", "absent"), s("lights", "absent"), s("speed", "waiting")]);
        assert_eq!(drain(&mut demand), [sensor_type::SPEED]);
    }

    #[tokio::test]
    async fn position_and_movement_can_be_switched_off() {
        let (v, mut demand) = Vehicle::new(LocationAccess::Allow);
        v.connected(car(&[sensor_type::LOCATION, sensor_type::PARKING_BRAKE]));
        let mut app = App::new(&v, false, &[("location", 0), ("parking_brake", 0)]);
        assert_eq!(drain(&mut demand), [sensor_type::PARKING_BRAKE]);
        let here = SensorEvent::Location { latitude_e7: 5_000_000, longitude_e7: 5_000_000, accuracy_e3: Some(4000), altitude_e2: None, speed_e3: None, bearing_e6: Some(-90_000_000) };
        v.sample(&here, Arrival::now());
        v.sample(&SensorEvent::ParkingBrake(true), Arrival::now());
        let l = app.lines().await;
        assert!(l.iter().all(|v| v.get("lat").is_none()));
        assert!(statuses(&l).contains(&("location".into(), "denied".into())));
        assert!(l.iter().any(|v| v["sensor"] == "parking_brake" && v["on"] == true));

        v.judge(|_| true);
        assert!(drain(&mut demand).contains(&sensor_type::LOCATION));
        let l = app.lines().await;
        let value = l.iter().find(|v| v["event"] == "value").unwrap();
        assert_eq!((&value["lat"], &value["accuracy"], &value["course"]), (&json!(0.5), &json!(4.0), &json!(270.0)));
        assert!(value.get("speed").is_none());

        v.judge(|_| false);
        v.sample(&here, Arrival::now());
        assert_eq!(app.lines().await, [json!({ "event": "status", "sensor": "location", "status": "denied" })]);
    }

    #[tokio::test]
    async fn rates_and_repeated_states() {
        let (v, _demand) = Vehicle::new(LocationAccess::Allow);
        v.connected(car(&[sensor_type::SPEED, sensor_type::GEAR]));
        let mut all = App::new(&v, true, &[("speed", 0), ("gear", 0)]);
        let mut slow = App::new(&v, true, &[("speed", 1000)]);
        let start = Arrival::now();
        for n in 0..30 {
            let at = Arrival { at: start.at + Duration::from_millis(100 * n), ..start };
            v.sample(&speed(n as i32), at);
            v.sample(&SensorEvent::Gear(gear::DRIVE), at);
        }
        let count = |l: &[Value], s: &str| l.iter().filter(|v| v["event"] == "value" && v["sensor"] == s).count();
        let l = all.lines().await;
        assert_eq!((count(&l, "speed"), count(&l, "gear")), (30, 1));
        assert_eq!(count(&slow.lines().await, "speed"), 4);
    }

    #[tokio::test]
    async fn an_application_that_leaves_or_does_not_read() {
        let (v, _demand) = Vehicle::new(LocationAccess::Allow);
        v.connected(car(&[sensor_type::SPEED]));
        let mut app = App::new(&v, true, &[("speed", 0)]);
        app.lines().await;
        drop(app);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(v.lock().clients.is_empty());

        let _hung = App::new(&v, true, &[("speed", 0)]);
        for n in 0..5000 {
            v.sample(&speed(n), Arrival::now());
            tokio::task::yield_now().await;
        }
        assert!(v.lock().clients.is_empty());
    }

    #[tokio::test]
    async fn what_the_car_runs_on() {
        let (v, _demand) = Vehicle::new(LocationAccess::Deny);
        let mut app = App::new(&v, false, &[("night", 0)]);
        app.lines().await;
        let mut event = async |fuel_types: &[i32], ev_connectors: &[i32]| {
            v.connected(Some(SensorInfo { fuel_types: fuel_types.to_vec(), ev_connectors: ev_connectors.to_vec(), ..Default::default() }));
            app.lines().await.into_iter().find(|v| v["event"] == "car").unwrap()
        };
        // No position in it: it comes without the permission for that.
        let car = |more: Value| {
            let mut e = json!({ "event": "car", "connected": true, "location_source": [] });
            e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            e
        };
        assert_eq!(event(&[10], &[2, 5]).await, car(json!({ "fuel_types": ["electric"], "connectors": ["type2", "ccs2"] })));
        assert_eq!(event(&[1, 10], &[]).await, car(json!({ "fuel_types": ["unleaded", "electric"] })));
        // Nothing said, or nothing that can be named.
        assert_eq!(event(&[], &[]).await, car(json!({})));
        assert_eq!(event(&[0], &[0, 77]).await, car(json!({})));
        // A number without a name does not disappear beside others.
        assert_eq!(event(&[10, 77, 78], &[5, 5, 11]).await, car(json!({ "fuel_types": ["electric", "unknown"], "connectors": ["ccs2", "unknown"] })));
    }

    #[test]
    fn values_without_content() {
        let at = |lat, lon| SensorEvent::Location { latitude_e7: lat, longitude_e7: lon, accuracy_e3: None, altitude_e2: None, speed_e3: None, bearing_e6: None };
        assert!(fields(&at(0, 0)).is_none());
        assert!(fields(&at(1_000_000_000, 0)).is_none());
        assert!(fields(&at(1, 1)).is_some());
        assert!(fields(&SensorEvent::Gear(77)).is_none());
        assert!(fields(&SensorEvent::Light { head_light: None, turn_indicator: None, hazard: None }).is_none());
        let l = SensorEvent::Light { head_light: Some(2), turn_indicator: Some(3), hazard: Some(false) };
        assert_eq!(Value::Object(fields(&l).unwrap().1), json!({ "head": "on", "indicator": "right", "hazard": false }));
        assert_eq!(Value::Object(fields(&SensorEvent::DrivingStatus(18)).unwrap().1), json!({ "forbidden": ["keyboard", "long_messages"] }));
    }
}
