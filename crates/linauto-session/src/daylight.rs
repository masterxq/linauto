//! Day or night when the car does not say it. Some cars offer the night
//! mode sensor and then send nothing in some connections; what they do send
//! all the time is their position, and that gives the height of the sun.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A car that reports the night mode does so at the start of the
/// connection: until then the sun is not asked.
const GRACE: Duration = Duration::from_secs(5);

/// How often the sun is asked: one wrong position must not make the
/// display flicker.
const EVERY: Duration = Duration::from_secs(60);

/// Height of the sun below which it is night (degrees): the middle of civil
/// twilight, about when the lights of cars go on.
const NIGHT_BELOW: f64 = -3.0;

/// Height of the sun over the horizon in degrees, to about a tenth of one.
fn sun_height(unix: f64, latitude: f64, longitude: f64) -> f64 {
    // Days since 2000-01-01 12:00 UTC
    let n = unix / 86400.0 - 10957.5;
    let mean_longitude = 280.460 + 0.985_647_4 * n;
    let anomaly = (357.528 + 0.985_600_3 * n).to_radians();
    let ecliptic = (mean_longitude + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = 23.439_f64.to_radians();
    let ascension = (tilt.cos() * ecliptic.sin()).atan2(ecliptic.cos());
    let declination = (tilt.sin() * ecliptic.sin()).asin();
    let sidereal = (15.0 * (18.697_374_558 + 24.065_709_824_419_08 * n) + longitude).to_radians();
    let latitude = latitude.to_radians();
    (latitude.sin() * declination.sin() + latitude.cos() * declination.cos() * (sidereal - ascension).cos()).asin().to_degrees()
}

/// Whether it is night at a position of the car; None without a real one.
fn is_night(latitude_e7: i32, longitude_e7: i32, now: SystemTime) -> Option<bool> {
    if latitude_e7 == 0 && longitude_e7 == 0 {
        return None;
    }
    let unix = now.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
    Some(sun_height(unix, latitude_e7 as f64 / 1e7, longitude_e7 as f64 / 1e7) < NIGHT_BELOW)
}

/// Night mode of one connection. What the car reports counts; once it has
/// reported anything the sun is not asked again, so the two cannot take
/// turns.
pub struct Daylight {
    next: Instant,
    reported: bool,
    /// The sun was asked.
    asked: bool,
}

impl Daylight {
    pub fn new(now: Instant) -> Self {
        Self { next: now + GRACE, reported: false, asked: false }
    }

    /// The car reported the night mode; true for the first time.
    pub fn report(&mut self) -> bool {
        !std::mem::replace(&mut self.reported, true)
    }

    /// Who says whether it is night: "car", "sun" or nobody yet.
    pub fn source(&self) -> &'static str {
        match (self.reported, self.asked) {
            (true, _) => "car",
            (_, true) => "sun",
            _ => "",
        }
    }

    /// Night by a position of the car, if it is time to ask.
    pub fn position(&mut self, latitude_e7: i32, longitude_e7: i32, now: Instant, clock: SystemTime) -> Option<bool> {
        if self.reported || now < self.next {
            return None;
        }
        let night = is_night(latitude_e7, longitude_e7, clock)?;
        self.next = now + EVERY;
        self.asked = true;
        Some(night)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 24 December 2026, 23:02, 12:06 and 15:55 local time; 21 June, 21:30
    const LATE: u64 = 1798149720;
    const NOON: u64 = 1798110360;
    const SUNSET: u64 = 1798124100;
    const JUNE: u64 = 1782070200;
    const LATITUDE: i32 = 525_200_000;
    const LONGITUDE: i32 = 134_050_000;

    fn at(unix: u64) -> Option<bool> {
        is_night(LATITUDE, LONGITUDE, UNIX_EPOCH + Duration::from_secs(unix))
    }

    #[test]
    fn sun_over_berlin() {
        // Noon and sunset (upper edge: -0.8 degrees) on 24 December 2026
        assert!((sun_height(NOON as f64, 52.52, 13.405) - 14.1).abs() < 0.3);
        assert!((sun_height(SUNSET as f64, 52.52, 13.405) + 0.8).abs() < 0.5);
    }

    #[test]
    fn the_car_and_the_sun_do_not_take_turns() {
        let start = Instant::now();
        let clock = UNIX_EPOCH + Duration::from_secs(LATE);
        let mut d = Daylight::new(start);
        let ask = |d: &mut Daylight, s: u64| d.position(LATITUDE, LONGITUDE, start + Duration::from_secs(s), clock);
        assert_eq!(ask(&mut d, 1), None);
        assert_eq!(ask(&mut d, 6), Some(true));
        assert_eq!(ask(&mut d, 7), None);
        assert_eq!(ask(&mut d, 66), Some(true));
        assert!(d.report());
        assert!(!d.report());
        assert_eq!(ask(&mut d, 200), None);
        assert_eq!(ask(&mut d, 20_000), None);
    }

    #[test]
    fn night_and_day() {
        assert_eq!(at(LATE), Some(true));
        assert_eq!(at(NOON), Some(false));
        assert_eq!(at(SUNSET), Some(false));
        // 21:30 local time in June: the sun is just down
        assert_eq!(at(JUNE), Some(false));
        assert_eq!(at(JUNE + 3600), Some(true));
        assert_eq!(is_night(0, 0, UNIX_EPOCH + Duration::from_secs(LATE)), None);
    }
}
