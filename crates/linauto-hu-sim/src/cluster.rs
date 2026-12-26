//! The instrument cluster of the simulated car, as a line of text.

use linauto_protocol::ids::{distance_unit as du, lane_shape as ls, maneuver as m, navigation_status as ns, turn_event as te, turn_side};
use linauto_protocol::messages::*;
use linauto_protocol::sim::SimEvent;

/// Shows what the phone told about the guidance.
#[derive(Default)]
pub struct Cluster {
    status: Option<i32>,
    state: Option<NavState>,
    position: Option<NavPosition>,
    turn: Option<NavTurn>,
    distance: Option<NavTurnDistance>,
}

fn maneuver(kind: i32) -> &'static str {
    match kind {
        m::DEPART => "depart",
        m::NAME_CHANGE => "road changes its name",
        m::KEEP_LEFT => "keep left",
        m::KEEP_RIGHT => "keep right",
        m::SLIGHT_LEFT => "slight left",
        m::SLIGHT_RIGHT => "slight right",
        m::TURN_LEFT => "turn left",
        m::TURN_RIGHT => "turn right",
        m::SHARP_LEFT => "sharp left",
        m::SHARP_RIGHT => "sharp right",
        m::U_TURN_LEFT => "u-turn left",
        m::U_TURN_RIGHT => "u-turn right",
        m::ON_RAMP_LEFT => "on-ramp left",
        m::ON_RAMP_RIGHT => "on-ramp right",
        m::OFF_RAMP_LEFT => "off-ramp left",
        m::OFF_RAMP_RIGHT => "off-ramp right",
        m::FORK_LEFT => "fork left",
        m::FORK_RIGHT => "fork right",
        m::MERGE_LEFT => "merge left",
        m::MERGE_RIGHT => "merge right",
        m::MERGE => "merge",
        m::ROUNDABOUT_ENTER => "enter roundabout",
        m::ROUNDABOUT_EXIT => "leave roundabout",
        m::ROUNDABOUT_CLOCKWISE | m::ROUNDABOUT_CLOCKWISE_ANGLE => "roundabout (clockwise)",
        m::ROUNDABOUT_COUNTERCLOCKWISE | m::ROUNDABOUT_COUNTERCLOCKWISE_ANGLE => "roundabout",
        m::STRAIGHT => "straight on",
        m::FERRY => "ferry",
        m::FERRY_TRAIN => "car train",
        m::DESTINATION => "destination",
        m::DESTINATION_LEFT => "destination on the left",
        m::DESTINATION_RIGHT => "destination on the right",
        _ => "?",
    }
}

fn turn(event: i32) -> &'static str {
    match event {
        te::DEPART => "depart",
        te::NAME_CHANGE => "name change",
        te::SLIGHT_TURN => "slight turn",
        te::TURN => "turn",
        te::SHARP_TURN => "sharp turn",
        te::U_TURN => "u-turn",
        te::ON_RAMP => "on-ramp",
        te::OFF_RAMP => "off-ramp",
        te::FORK => "fork",
        te::MERGE => "merge",
        te::ROUNDABOUT_ENTER => "enter roundabout",
        te::ROUNDABOUT_EXIT => "leave roundabout",
        te::ROUNDABOUT => "roundabout",
        te::STRAIGHT => "straight on",
        te::FERRY => "ferry",
        te::FERRY_TRAIN => "car train",
        te::DESTINATION => "destination",
        _ => "?",
    }
}

fn arrow(shape: i32) -> &'static str {
    match shape {
        ls::STRAIGHT => "↑",
        ls::SLIGHT_LEFT => "↖",
        ls::SLIGHT_RIGHT => "↗",
        ls::LEFT => "←",
        ls::RIGHT => "→",
        ls::SHARP_LEFT => "↙",
        ls::SHARP_RIGHT => "↘",
        ls::U_TURN_LEFT => "↶",
        ls::U_TURN_RIGHT => "↷",
        _ => "·",
    }
}

fn unit(unit: i32) -> &'static str {
    match unit {
        du::METERS => "m",
        du::KILOMETERS | du::KILOMETERS_P1 => "km",
        du::MILES | du::MILES_P1 => "mi",
        du::FEET => "ft",
        _ => "?",
    }
}

fn distance(d: &NavDistance) -> String {
    format!("{} {}", d.display.as_deref().unwrap_or("?"), unit(d.unit.unwrap_or(0)))
}

fn step(s: &NavStep) -> String {
    let k = s.maneuver.clone().unwrap_or_default();
    let mut t = maneuver(k.kind.unwrap_or(0)).to_string();
    if let Some(e) = k.exit_number {
        t += &format!(", exit {e}");
    }
    if let Some(r) = s.road.as_ref().and_then(|r| r.name.as_deref()) {
        t += &format!(" into {r}");
    }
    for l in &s.lanes {
        // The arrow to follow stands in brackets.
        let arrows: String = l.directions.iter().map(|d| if d.highlighted == Some(true) { format!("[{}]", arrow(d.shape.unwrap_or(0))) } else { arrow(d.shape.unwrap_or(0)).into() }).collect();
        t += &format!(" |{arrows}");
    }
    if !s.lanes.is_empty() {
        t += "|";
    }
    t
}

impl Cluster {
    /// Takes a message; false if it is none for the cluster.
    pub fn take(&mut self, ev: &SimEvent) -> bool {
        match ev {
            SimEvent::NavStatus(s) => {
                if *s == ns::INACTIVE || *s == ns::UNAVAILABLE {
                    *self = Self::default();
                }
                self.status = Some(*s);
            }
            SimEvent::NavState(s) => self.state = Some(s.clone()),
            SimEvent::NavPosition(p) => self.position = Some(p.clone()),
            SimEvent::NavTurn(t) => self.turn = Some(t.clone()),
            SimEvent::NavTurnDistance(d) => self.distance = Some(d.clone()),
            _ => return false,
        }
        true
    }

    /// What a cluster shows that knows the newer messages.
    pub fn text(&self) -> String {
        match self.status {
            Some(ns::ACTIVE) => {}
            Some(ns::REROUTING) => return "new route".into(),
            _ => return "no guidance".into(),
        }
        let mut t = String::new();
        if let Some(s) = self.position.as_ref().and_then(|p| p.step.as_ref()) {
            t += &format!("in {}: ", s.distance.as_ref().map(distance).unwrap_or_default());
        }
        let steps = self.state.as_ref().map(|s| s.steps.as_slice()).unwrap_or_default();
        t += &steps.iter().map(step).collect::<Vec<_>>().join(", then ");
        if let Some(d) = self.position.as_ref().and_then(|p| p.destinations.first()) {
            t += &format!("; {} left, arrival {}", d.distance.as_ref().map(distance).unwrap_or_default(), d.arrival.as_deref().unwrap_or("?"));
        }
        if let Some(r) = self.position.as_ref().and_then(|p| p.road.as_ref()?.name.as_deref()) {
            t += &format!("; on {r}");
        }
        t
    }

    /// What a cluster shows that knows only the older messages.
    pub fn old_text(&self) -> String {
        let Some(t) = self.turn.as_ref().filter(|_| self.status == Some(ns::ACTIVE)) else { return String::new() };
        let side = match t.side {
            Some(turn_side::LEFT) => " left",
            Some(turn_side::RIGHT) => " right",
            _ => "",
        };
        let d = self.distance.as_ref().map(|d| format!("in {} {}: ", f64::from(d.display_e3.unwrap_or(0)) / 1e3, unit(d.display_unit.unwrap_or(0)))).unwrap_or_default();
        let road = if t.road.is_empty() { String::new() } else { format!(", {}", t.road) };
        format!("{d}{}{side}{road}", turn(t.event.unwrap_or(0)))
    }
}
