//! Gestures with one or two fingers for the script.

use std::time::Duration;

use anyhow::{Context, Result};
use linauto_protocol::ids::touch_action::{DOWN, MOVED, POINTER_DOWN, POINTER_UP, UP};

/// A touch message: action, finger it is about, all fingers on the screen.
type Touch = (i32, u32, Vec<(u32, u32)>);

/// Touch screens report about this often.
const STEP: Duration = Duration::from_millis(16);

/// Fingers that go down together, move evenly and leave together.
#[derive(Debug, Clone)]
pub struct Gesture {
    /// Middle, distance of two fingers from it and their direction in
    /// degrees, at the start and at the end.
    from: [f64; 4],
    to: [f64; 4],
    fingers: u32,
    time: Duration,
    next: Duration,
    down: bool,
    done: bool,
}

impl Gesture {
    pub fn parse(what: &str, arg: &str) -> Result<Self> {
        let n: Vec<f64> = arg.split(',').map(|v| v.trim().parse::<f64>()).collect::<Result<_, _>>().with_context(|| format!("numbers of {what}"))?;
        let (from, to, fingers, ms) = match (what, &n[..]) {
            ("drag", &[x, y, x2, y2, ms]) => ([x, y, 0.0, 0.0], [x2, y2, 0.0, 0.0], 1, ms),
            ("hold", &[x, y, ms]) => ([x, y, 0.0, 0.0], [x, y, 0.0, 0.0], 1, ms),
            ("pinch", &[x, y, d, d2, turn, ms]) => ([x, y, d / 2.0, 0.0], [x, y, d2 / 2.0, turn], 2, ms),
            _ => anyhow::bail!("{what}: wrong number of values"),
        };
        Ok(Self { from, to, fingers, time: Duration::from_secs_f64(ms.max(0.0) / 1e3), next: Duration::ZERO, down: false, done: false })
    }

    pub fn done(&self) -> bool {
        self.done
    }

    fn at(&self, part: f64) -> Vec<(u32, u32)> {
        let v: Vec<f64> = self.from.iter().zip(self.to).map(|(a, b)| a + (b - a) * part).collect();
        let (s, c) = v[3].to_radians().sin_cos();
        let point = |side: f64| ((v[0] + side * v[2] * c).max(0.0).round() as u32, (v[1] + side * v[2] * s).max(0.0).round() as u32);
        if self.fingers == 1 { vec![point(0.0)] } else { vec![point(-1.0), point(1.0)] }
    }

    /// What is due this long after the start.
    pub fn advance(&mut self, since: Duration) -> Vec<Touch> {
        let mut out = Vec::new();
        if !self.down {
            self.down = true;
            let f = self.at(0.0);
            out.push((DOWN, 0, f[..1].to_vec()));
            if f.len() > 1 {
                out.push((POINTER_DOWN, 1, f));
            }
        } else if since >= self.time {
            let f = self.at(1.0);
            out.push((MOVED, 0, f.clone()));
            if f.len() > 1 {
                out.push((POINTER_UP, 1, f.clone()));
            }
            out.push((UP, 0, f[..1].to_vec()));
            self.done = true;
        } else if since >= self.next {
            self.next = since + STEP;
            out.push((MOVED, 0, self.at(since.as_secs_f64() / self.time.as_secs_f64())));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_with_a_quarter_turn() {
        let mut g = Gesture::parse("pinch", "500,300,100,400,90,200").unwrap();
        let start = g.advance(Duration::ZERO);
        assert_eq!(start, vec![(DOWN, 0, vec![(450, 300)]), (POINTER_DOWN, 1, vec![(450, 300), (550, 300)])]);
        assert_eq!(g.advance(Duration::from_millis(100)).len(), 1);
        let end = g.advance(Duration::from_millis(210));
        assert_eq!(end.last().unwrap().0, UP);
        assert_eq!(end[0].2, vec![(500, 100), (500, 500)]);
        assert!(g.done());
        assert!(Gesture::parse("drag", "1,2,3").is_err());
    }
}
