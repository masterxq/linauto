//! How often pictures are made.

use std::time::Duration;

/// Refresh rate of the displays in cars, in Hz: pictures that each stay for
/// a whole number of its periods move evenly.
const DISPLAY: u32 = 60;
/// Share of the time between two pictures that making one may take, and the
/// share that must suffice at the next higher rate.
const FULL: f64 = 0.93;
const ROOM: f64 = 0.8;
/// Pictures that decide about a lower and a higher rate.
const SLOWER_AFTER: u32 = 8;
const FASTER_AFTER: u32 = 150;
const LONGEST: u32 = 6;

/// The time from picture to picture: the rate the car asked for, or, where
/// making the pictures takes longer than that, the next lower even one.
/// Evenly fewer pictures look better than as many as just fit.
#[derive(Debug)]
pub struct Pace {
    /// Periods of the display from picture to picture: at least, and now.
    shortest: u32,
    steps: u32,
    /// Mean time to make a picture, in seconds.
    cost: f64,
    /// Pictures in a row that speak for a change.
    slower: u32,
    faster: u32,
}

fn length(steps: u32) -> f64 {
    steps as f64 / DISPLAY as f64
}

impl Pace {
    pub fn new(fps: u32) -> Self {
        let shortest = (DISPLAY / fps.clamp(1, DISPLAY)).max(1);
        Self { shortest, steps: shortest, cost: 0.0, slower: 0, faster: 0 }
    }

    pub fn period(&self) -> Duration {
        Duration::from_secs_f64(length(self.steps))
    }

    /// Making a picture took this long.
    pub fn took(&mut self, time: Duration) {
        self.cost += 0.2 * (time.as_secs_f64() - self.cost);
        self.slower = if self.cost > FULL * length(self.steps) { self.slower + 1 } else { 0 };
        self.faster = if self.steps > self.shortest && self.cost < ROOM * length(self.steps - 1) { self.faster + 1 } else { 0 };
        let steps = if self.slower >= SLOWER_AFTER {
            (self.steps + 1).min(LONGEST.max(self.shortest))
        } else if self.faster >= FASTER_AFTER {
            self.steps - 1
        } else {
            return;
        };
        if steps != self.steps {
            log::info!("{:.0} pictures a second from now on, one takes {:.1} ms", 1.0 / length(steps), self.cost * 1e3);
        }
        self.steps = steps;
        (self.slower, self.faster) = (0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(p: &mut Pace, ms: f64, pictures: u32) -> f64 {
        for _ in 0..pictures {
            p.took(Duration::from_secs_f64(ms / 1e3));
        }
        1.0 / p.period().as_secs_f64()
    }

    #[test]
    fn even_rates() {
        let mut p = Pace::new(30);
        assert_eq!(after(&mut p, 10.0, 500).round(), 30.0);
        assert_eq!(after(&mut p, 35.0, 100).round(), 20.0);
        // Not back and forth: 35 ms never fit 30 a second.
        assert_eq!(after(&mut p, 35.0, 1000).round(), 20.0);
        assert_eq!(after(&mut p, 28.0, 1000).round(), 20.0);
        assert_eq!(after(&mut p, 60.0, 100).round(), 15.0);
        assert_eq!(after(&mut p, 12.0, 1000).round(), 30.0);
        assert_eq!(Pace::new(60).period(), Duration::from_secs_f64(1.0 / 60.0));
        // A single slow picture changes nothing.
        after(&mut p, 80.0, 1);
        assert_eq!(after(&mut p, 12.0, 100).round(), 30.0);
    }
}
