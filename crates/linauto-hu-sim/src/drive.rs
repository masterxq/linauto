//! A simulated drive: round a block of streets, always to the right.
//!
//! The sensors belong together: position, speed, rotation and acceleration
//! come from the same movement, so that an application can be tested with
//! them.

use linauto_protocol::ids::{gear, head_light, sensor_type as st, turn_indicator};
use linauto_protocol::messages::*;

/// Length of a side of the block and radius of the turns in metres.
const SIDE: f64 = 250.0;
const RADIUS: f64 = 10.0;
/// Speeds in m/s and accelerations in m/s2.
const CRUISE: f64 = 13.9;
const TURNING: f64 = 5.0;
const ACCELERATION: f64 = 1.5;
const BRAKING: f64 = 2.0;
/// The car stands with the parking brake on for this long.
const PARKED: f64 = 3.0;
/// The indicator goes on this far before a turn.
const INDICATE: f64 = 60.0;
/// Part of every other side without satellites.
const TUNNEL: std::ops::Range<f64> = 80.0..180.0;
const STEP: f64 = 0.01;
const GRAVITY: f64 = 9.81;

/// What a car without anything special offers: position, speed, parking
/// brake, gear, night, driving status, acceleration, rotation, satellites.
pub const SENSORS: [i32; 9] = [
    st::LOCATION,
    st::SPEED,
    st::PARKING_BRAKE,
    st::GEAR,
    st::NIGHT_MODE,
    st::DRIVING_STATUS,
    st::ACCELEROMETER,
    st::GYROSCOPE,
    st::SATELLITES,
];

struct Timer {
    period: f64,
    next: f64,
}

impl Timer {
    fn new(hertz: f64) -> Self {
        Self { period: 1.0 / hertz, next: 0.0 }
    }

    fn due(&mut self, now: f64) -> bool {
        let due = now >= self.next;
        if due {
            self.next += self.period;
        }
        due
    }
}

pub struct Drive {
    start: (f64, f64),
    tunnel: bool,
    time: f64,
    /// Metres east and north of the start.
    at: (f64, f64),
    /// Radians from north, clockwise.
    course: f64,
    speed: f64,
    acceleration: f64,
    /// Radians per second, clockwise.
    turning: f64,
    /// Metres on the side of the block or in the turn.
    along: f64,
    in_turn: bool,
    sides: u32,
    slow: Timer,
    ten: Timer,
    fast: Timer,
    /// Gear, parking brake and indicator sent last.
    states: (Option<i32>, Option<bool>, Option<i32>),
}

fn e3(v: f64) -> i32 {
    (v * 1e3).round() as i32
}

impl Drive {
    pub fn new(start: (f64, f64), tunnel: bool, fast_hertz: f64) -> Self {
        Self {
            start,
            tunnel,
            time: 0.0,
            at: (0.0, 0.0),
            course: 0.0,
            speed: 0.0,
            acceleration: 0.0,
            turning: 0.0,
            along: 0.0,
            in_turn: false,
            sides: 0,
            slow: Timer::new(1.0),
            ten: Timer::new(10.0),
            fast: Timer::new(fast_hertz),
            states: (None, None, None),
        }
    }

    fn step(&mut self) {
        self.time += STEP;
        if self.time < PARKED {
            return;
        }
        let wanted = if self.in_turn {
            TURNING
        } else {
            // As fast as still allows to brake for the turn.
            (TURNING * TURNING + 2.0 * BRAKING * (SIDE - self.along).max(0.0)).sqrt().min(CRUISE)
        };
        self.acceleration = ((wanted - self.speed) / STEP).clamp(-BRAKING, ACCELERATION);
        self.speed += self.acceleration * STEP;
        self.turning = if self.in_turn { self.speed / RADIUS } else { 0.0 };
        self.course += self.turning * STEP;
        self.at.0 += self.speed * STEP * self.course.sin();
        self.at.1 += self.speed * STEP * self.course.cos();
        self.along += self.speed * STEP;
        let end = if self.in_turn { RADIUS * std::f64::consts::FRAC_PI_2 } else { SIDE };
        if self.along >= end {
            self.along = 0.0;
            if self.in_turn {
                self.sides += 1;
                self.course = f64::from(self.sides % 4) * std::f64::consts::FRAC_PI_2;
            }
            self.in_turn = !self.in_turn;
        }
    }

    /// Drives on to `time` (seconds since the start) and returns what the
    /// sensors in `wanted` report until then.
    pub fn advance(&mut self, time: f64, wanted: impl Fn(i32) -> bool) -> Vec<SensorBatch> {
        let mut out = Vec::new();
        while self.time < time {
            self.step();
            self.report(&wanted, &mut out);
        }
        out
    }

    fn report(&mut self, wanted: &impl Fn(i32) -> bool, out: &mut Vec<SensorBatch>) {
        let now = self.time;
        let parked = now < PARKED;
        if self.slow.due(now) {
            let hidden = self.tunnel && self.sides % 2 == 1 && !self.in_turn && TUNNEL.contains(&self.along);
            if wanted(st::LOCATION) && !hidden {
                let metres = 111_320.0;
                let latitude = self.start.0 + self.at.1 / metres;
                let longitude = self.start.1 + self.at.0 / (metres * self.start.0.to_radians().cos());
                out.push(SensorBatch {
                    location: vec![LocationSample {
                        latitude_e7: (latitude * 1e7).round() as i32,
                        longitude_e7: (longitude * 1e7).round() as i32,
                        accuracy_e3: Some(3000),
                        altitude_e2: Some(5000),
                        speed_e3: Some(e3(self.speed)),
                        bearing_e6: Some((self.course.to_degrees().rem_euclid(360.0) * 1e6).round() as i32),
                    }],
                    ..Default::default()
                });
            }
            if wanted(st::SATELLITES) {
                let in_use = if hidden { 0 } else { 9 };
                out.push(SensorBatch { satellites: vec![SatellitesSample { in_use, in_view: Some(12) }], ..Default::default() });
            }
        }
        if self.ten.due(now) && wanted(st::SPEED) {
            out.push(SensorBatch { speed: vec![SpeedSample { speed_e3: e3(self.speed) }], ..Default::default() });
        }
        if self.fast.due(now) {
            if wanted(st::ACCELEROMETER) {
                // To the right, forward, up.
                let a = AxesSample { x_e3: Some(e3(self.speed * self.turning)), y_e3: Some(e3(self.acceleration)), z_e3: Some(e3(GRAVITY)) };
                out.push(SensorBatch { accelerometer: vec![a], ..Default::default() });
            }
            if wanted(st::GYROSCOPE) {
                // About the axis that points up: to the left counts positive.
                let r = AxesSample { x_e3: Some(0), y_e3: Some(0), z_e3: Some(-e3(self.turning)) };
                out.push(SensorBatch { gyroscope: vec![r], ..Default::default() });
            }
        }
        let g = if parked { gear::PARK } else { gear::DRIVE };
        if wanted(st::GEAR) && self.states.0 != Some(g) {
            self.states.0 = Some(g);
            out.push(SensorBatch { gear: vec![IntSample { value: g }], ..Default::default() });
        }
        if wanted(st::PARKING_BRAKE) && self.states.1 != Some(parked) {
            self.states.1 = Some(parked);
            out.push(SensorBatch { parking_brake: vec![BoolSample { value: parked }], ..Default::default() });
        }
        let indicator = if self.in_turn || self.along > SIDE - INDICATE { turn_indicator::RIGHT } else { turn_indicator::NONE };
        if wanted(st::LIGHT) && self.states.2 != Some(indicator) {
            self.states.2 = Some(indicator);
            let l = LightSample { head_light: Some(head_light::ON), turn_indicator: Some(indicator), hazard: Some(false) };
            out.push(SensorBatch { light: vec![l], ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensors_belong_together() {
        let mut d = Drive::new((0.5, 0.5), false, 25.0);
        let batches = d.advance(200.0, |_| true);
        // Round the block and past the start again.
        assert!(d.sides > 4);
        let turned: f64 = batches.iter().flat_map(|b| &b.gyroscope).map(|g| -f64::from(g.z_e3.unwrap()) / 1e3 / 25.0).sum();
        let expected = f64::from(d.sides) * std::f64::consts::FRAC_PI_2;
        assert!((turned - expected).abs() < 1.6 + 0.1 * expected, "{turned} {expected}");
        let driven: f64 = batches.iter().flat_map(|b| &b.speed).map(|s| f64::from(s.speed_e3) / 1e3 / 10.0).sum();
        let places: Vec<_> = batches.iter().flat_map(|b| &b.location).map(|l| (f64::from(l.latitude_e7) / 1e7 * 111_320.0, f64::from(l.longitude_e7) / 1e7 * 111_320.0)).collect();
        let moved: f64 = places.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).sum();
        assert!((driven - moved).abs() < 0.03 * driven, "{driven} {moved}");
        assert!(places.iter().all(|p| (p.0 - places[0].0).abs() < 300.0 && (p.1 - places[0].1).abs() < 300.0));
        assert!((199..=201).contains(&places.len()));
    }

    #[test]
    fn only_what_is_wanted_and_nothing_in_a_tunnel() {
        let mut d = Drive::new((0.5, 0.5), true, 25.0);
        let batches = d.advance(100.0, |s| s == st::LOCATION);
        assert!(batches.iter().all(|b| b.location.len() == 1));
        assert!(batches.len() < 95 && batches.len() > 80, "{}", batches.len());
    }
}
