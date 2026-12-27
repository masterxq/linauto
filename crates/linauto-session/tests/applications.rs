//! An application on the session bus, linauto-session and a simulated car
//! together. Needs `dbus-daemon`; without it the test does nothing.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use linauto_protocol::identity;
use linauto_protocol::ids::{call_state, cluster_key, ev_connector, fuel_type, maneuver, nav_focus, navigation_status, sensor_type};
use linauto_protocol::messages::{IntSample, LocationSample, SensorBatch, SpeedSample};
use linauto_protocol::sim::{HeadUnit, HeadUnitConfig, SimEvent};
use linauto_protocol::tls::{PeerVerify, TlsConfig};
use serde_json::{json, Value};

const NAME: &str = "org.linauto.Session";
const PATH: &str = "/org/linauto/Session";
const PATIENCE: Duration = Duration::from_secs(10);

/// Processes and files of the test; gone with it.
struct Setup {
    dir: PathBuf,
    children: Vec<Child>,
    port: u16,
}

impl Drop for Setup {
    fn drop(&mut self) {
        for c in &mut self.children {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A bus and a session of their own; the address of the bus.
fn setup() -> Option<(Setup, String)> {
    let dir = std::env::temp_dir().join(format!("linauto-applications-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut s = Setup { dir, children: Vec::new(), port };
    let bus = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut bus) = bus else {
        eprintln!("no dbus-daemon, nothing tested");
        return None;
    };
    let mut address = String::new();
    BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
    s.children.push(bus);
    let config = s.dir.join("session.toml");
    let text = format!(
        "[transport]\nkind = \"tcp-listen\"\naddress = \"127.0.0.1:{port}\"\n[video]\nsource = \"test-pattern\"\nencoder = \"software\"\nmax_fps = 1\n\
         [audio]\nenabled = false\n[bluetooth]\nenabled = false\n[vehicle]\nlocation = \"allow\"\n"
    );
    std::fs::write(&config, text).unwrap();
    let session = Command::new(env!("CARGO_BIN_EXE_linauto-session"))
        .arg("--config")
        .arg(&config)
        .env("HOME", &s.dir)
        .env("XDG_RUNTIME_DIR", &s.dir)
        .env("XDG_CONFIG_HOME", s.dir.join("config"))
        .env("XDG_DATA_HOME", s.dir.join("data"))
        .env("XDG_STATE_HOME", s.dir.join("state"))
        .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
        .env("DBUS_SYSTEM_BUS_ADDRESS", format!("unix:path={}", s.dir.join("no-bus").display()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    s.children.push(session);
    Some((s, address.trim().to_string()))
}

/// The car: runs in a thread until it leaves.
struct Car {
    unit: Arc<Mutex<HeadUnit>>,
    events: Arc<Mutex<Vec<SimEvent>>>,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Car {
    fn connect(port: u16) -> Self {
        let id = identity::create_self_signed("test car", 1).unwrap();
        let mut tls = TlsConfig::new(id.cert_pem.clone(), id.key_pem.clone());
        tls.verify = PeerVerify::None;
        let mut cfg = HeadUnitConfig::new(tls);
        cfg.sensors = vec![sensor_type::LOCATION, sensor_type::SPEED, sensor_type::GEAR, sensor_type::DRIVING_STATUS];
        cfg.fuel_types = vec![fuel_type::ELECTRIC];
        cfg.ev_connectors = vec![ev_connector::COMBO_2];
        let mut unit = HeadUnit::new(cfg).unwrap();
        unit.start().unwrap();
        let start = Instant::now();
        let mut stream = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(s) => break s,
                Err(e) if start.elapsed() > PATIENCE => panic!("session: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        stream.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let unit = Arc::new(Mutex::new(unit));
        let events = Arc::<Mutex<Vec<SimEvent>>>::default();
        let stop = Arc::<AtomicBool>::default();
        let (u, e, s) = (unit.clone(), events.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            while !s.load(Ordering::Relaxed) {
                let out = u.lock().unwrap().take_output();
                if stream.write_all(&out).is_err() {
                    return;
                }
                match stream.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        let new = u.lock().unwrap().feed(&buf[..n]).unwrap();
                        e.lock().unwrap().extend(new);
                    }
                    Err(_) => {}
                }
            }
        });
        Self { unit, events, stop, thread }
    }

    fn with(&self, f: impl FnOnce(&mut HeadUnit) -> Result<(), linauto_protocol::Error>) {
        f(&mut self.unit.lock().unwrap()).unwrap();
    }

    /// Waits for an event; removes it and what came before.
    fn wait<T>(&self, what: &str, f: impl Fn(&SimEvent) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            {
                let mut ev = self.events.lock().unwrap();
                let found = ev.iter().enumerate().find_map(|(i, e)| Some((i, f(e)?)));
                if let Some((i, v)) = found {
                    ev.drain(..=i);
                    return v;
                }
            }
            assert!(start.elapsed() < PATIENCE, "{what} did not come");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_for(&self, what: &str, f: impl Fn(&SimEvent) -> bool) {
        self.wait(what, |e| f(e).then_some(()))
    }

    fn leave(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().unwrap();
    }
}

/// The socket an application gets.
struct Lines(BufReader<UnixStream>);

impl Lines {
    fn new(reply: zbus::Message) -> Self {
        let fd: zbus::OwnedFd = reply.body().deserialize().unwrap();
        let s = UnixStream::from(std::os::fd::OwnedFd::from(fd));
        s.set_read_timeout(Some(PATIENCE)).unwrap();
        Self(BufReader::new(s))
    }

    fn next(&mut self) -> Option<Value> {
        let mut l = String::new();
        let n = self.0.read_line(&mut l).expect("nothing came");
        (n > 0).then(|| serde_json::from_str(&l).unwrap())
    }

    /// The next object with these values.
    fn until(&mut self, wanted: Value) -> Value {
        loop {
            let v = self.next().unwrap_or_else(|| panic!("closed before {wanted}"));
            if wanted.as_object().unwrap().iter().all(|(k, w)| v.get(k) == Some(w)) {
                return v;
            }
        }
    }

    fn say(&mut self, v: &Value) {
        self.0.get_mut().write_all(format!("{v}\n").as_bytes()).unwrap();
    }
}

#[test]
fn values_and_guidance_over_two_connections() {
    let Some((setup, address)) = setup() else { return };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let conn = rt.block_on(async { zbus::connection::Builder::address(address.as_str()).build().await }).unwrap();
    let subscribe = |sensors: &[(&str, u32)]| {
        let sensors: HashMap<&str, u32> = sensors.iter().copied().collect();
        rt.block_on(conn.call_method(Some(NAME), PATH, Some("org.linauto.Vehicle1"), "Subscribe", &(sensors,)))
    };
    let guide = || Lines::new(rt.block_on(conn.call_method(Some(NAME), PATH, Some("org.linauto.Navigation1"), "Guide", &())).unwrap());
    let ping = || rt.block_on(conn.call_method(Some(NAME), PATH, Some("org.freedesktop.DBus.Peer"), "Ping", &()));
    let start = Instant::now();
    while ping().is_err() {
        assert!(start.elapsed() < PATIENCE, "the session did not start");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Before any car: the subscription waits for it.
    let mut values = Lines::new(subscribe(&[("location", 0), ("speed", 0), ("gear", 0), ("lights", 0)]).unwrap());
    assert_eq!(values.until(json!({ "event": "car" }))["connected"], false);
    values.until(json!({ "sensor": "speed", "status": "no_car" }));
    assert!(subscribe(&[]).is_err());

    let car = Car::connect(setup.port);
    let v = values.until(json!({ "event": "car", "connected": true }));
    assert_eq!((&v["fuel_types"], &v["connectors"]), (&json!(["electric"]), &json!(["ccs2"])));
    values.until(json!({ "sensor": "lights", "status": "absent" }));
    values.until(json!({ "sensor": "speed", "status": "waiting" }));
    car.wait_for("the request of the speed", |e| *e == SimEvent::SensorRequested(sensor_type::SPEED));
    let sensors: Vec<String> = rt.block_on(async { zbus::Proxy::new(&conn, NAME, PATH, "org.linauto.Vehicle1").await.unwrap().get_property("Sensors").await.unwrap() });
    assert_eq!(sensors, ["location", "speed", "gear", "driving_status"]);

    let here = LocationSample { latitude_e7: 5_000_000, longitude_e7: 5_000_000, accuracy_e3: Some(700), altitude_e2: None, speed_e3: None, bearing_e6: Some(90_000_000) };
    car.with(|c| c.send_sensors(&SensorBatch { location: vec![here], ..Default::default() }));
    let v = values.until(json!({ "event": "value", "sensor": "location" }));
    assert_eq!((&v["lat"], &v["lon"], &v["course"], &v["accuracy"]), (&json!(0.5), &json!(0.5), &json!(90.0), &json!(0.7)));
    assert!(v.get("speed").is_none());
    car.with(|c| c.send_sensors(&SensorBatch { speed: vec![SpeedSample { speed_e3: 13_900 }], ..Default::default() }));
    assert_eq!(values.until(json!({ "event": "value", "sensor": "speed" }))["speed"], 13.9);
    car.with(|c| c.send_sensors(&SensorBatch { gear: vec![IntSample { value: 100 }], ..Default::default() }));
    assert_eq!(values.until(json!({ "event": "value", "sensor": "gear" }))["gear"], "drive");

    // The user interface shows a call: so does the car. Nobody else may.
    let show_call = |call: HashMap<&str, zbus::Variant<'_>>| {
        rt.block_on(conn.call_method(Some(NAME), PATH, Some("org.linauto.Session1"), "ShowCall", &(call,))).map(|_| ())
    };
    let told = |what: &str| car.wait(what, |e| if let SimEvent::PhoneStatus(s) = e { Some(s.calls.clone()) } else { None });
    let ringing = || HashMap::from([("state", "ringing".into()), ("name", "Ann".into()), ("number", "".into())]);
    assert!(show_call(ringing()).is_err());
    rt.block_on(conn.request_name("org.linauto.Host")).unwrap();
    show_call(ringing()).unwrap();
    let calls = told("the call");
    assert_eq!((calls[0].state, calls[0].name.as_deref(), &calls[0].number), (Some(call_state::INCOMING), Some("Ann"), &None));
    car.with(|c| c.send_call_key(cluster_key::ENTER));
    show_call(HashMap::from([("state", "active".into()), ("name", "Ann".into()), ("since", 0i64.into())])).unwrap();
    assert_eq!(told("the answered call")[0].state, Some(call_state::IN_CALL));
    show_call(HashMap::new()).unwrap();
    while !told("the end of the call").is_empty() {}

    // An application guides.
    let turn = json!({ "cmd": "guidance", "maneuver": { "type": "turn_left", "road": "Mill Lane" }, "to_next_m": 420, "remaining_m": 5000, "remaining_s": 500 });
    let mut first = guide();
    assert_eq!(first.until(json!({ "event": "car" }))["cluster"], true);
    car.wait_for("the request to guide", |e| *e == SimEvent::NavFocusRequested(nav_focus::PROJECTED));
    first.say(&turn);
    car.wait_for("the status", |e| *e == SimEvent::NavStatus(navigation_status::ACTIVE));
    let state = car.wait("the turn", |e| if let SimEvent::NavState(s) = e { Some(s.clone()) } else { None });
    assert_eq!(state.steps[0].maneuver.as_ref().unwrap().kind, Some(maneuver::TURN_LEFT));
    let old = car.wait("the turn in the older form", |e| if let SimEvent::NavTurn(t) = e { Some(t.clone()) } else { None });
    assert_eq!(old.road, "Mill Lane");

    // Many updates: the car gets the newest, not more often than it wants.
    let since = Instant::now();
    for m in (0..=400).rev() {
        let mut t = turn.clone();
        t["to_next_m"] = json!(m);
        first.say(&t);
    }
    let mut distances = Vec::new();
    while distances.last() != Some(&0) {
        distances.push(car.wait("the distance", |e| if let SimEvent::NavTurnDistance(d) = e { Some(d.meters) } else { None }));
    }
    assert!(distances.len() <= 2 + since.elapsed().as_millis() as usize / 500, "{distances:?}");

    // Another one takes over, and the car asks for everything again.
    let mut second = guide();
    assert_eq!(first.until(json!({ "event": "stopped" }))["reason"], "replaced");
    assert_eq!(first.next(), None);
    second.say(&turn);
    car.wait_for("the turn of the second one", |e| matches!(e, SimEvent::NavState(_) | SimEvent::NavPosition(_)));
    car.with(|c| c.send_navigation_wanted(false));
    car.with(|c| c.send_navigation_wanted(true));
    car.wait_for("the status again", |e| *e == SimEvent::NavStatus(navigation_status::ACTIVE));

    // The car goes and comes back: both go on by themselves.
    car.leave();
    values.until(json!({ "event": "car", "connected": false }));
    values.until(json!({ "sensor": "speed", "status": "no_car" }));
    assert_eq!(second.until(json!({ "event": "car", "connected": false }))["cluster"], false);
    let car = Car::connect(setup.port);
    values.until(json!({ "sensor": "speed", "status": "waiting" }));
    car.wait_for("the request of the speed", |e| *e == SimEvent::SensorRequested(sensor_type::SPEED));
    car.wait_for("the turn after the return", |e| matches!(e, SimEvent::NavState(_)));

    // The driver starts the navigation of the car.
    car.with(|c| c.send_nav_focus(nav_focus::NATIVE));
    assert_eq!(second.until(json!({ "event": "stopped" }))["reason"], "car");
    car.wait_for("the end", |e| *e == SimEvent::NavStatus(navigation_status::INACTIVE));
    let guide: String = rt.block_on(async { zbus::Proxy::new(&conn, NAME, PATH, "org.linauto.Navigation1").await.unwrap().get_property("ActiveGuide").await.unwrap() });
    assert_eq!(guide, "");
    car.leave();
}
