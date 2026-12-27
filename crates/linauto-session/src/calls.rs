//! The call of the phone on the displays of the car.
//!
//! The car user interface tells which call it shows itself (`ShowCall` of
//! `org.linauto.Session1`): "do not disturb" and the visibility of callers
//! are applied there, so the car gets nothing the projection would hide.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use linauto_protocol::ids::{call_state, cluster_key, keycode};
use linauto_protocol::messages::{PhoneCall, PhoneStatus};
use linauto_protocol::phone::PhoneSession;
use zbus::OwnedVariant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ringing,
    /// Rings during another call.
    Waiting,
    /// Going out or talking.
    Active,
    Held,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub state: State,
    pub name: Option<String>,
    pub number: Option<String>,
    /// Seconds since 1970 at which the call was answered.
    pub since: Option<i64>,
}

impl Call {
    /// From the arguments of `ShowCall`; `None`: no call to show.
    pub fn from_map(map: &HashMap<String, OwnedVariant>) -> Option<Self> {
        let text = |key: &str| map.get(key).and_then(|v| <&str>::try_from(v).ok()).filter(|s| !s.is_empty()).map(str::to_string);
        let state = match text("state")?.as_str() {
            "ringing" => State::Ringing,
            "waiting" => State::Waiting,
            "active" => State::Active,
            "held" => State::Held,
            _ => return None,
        };
        // A caller without a contact: the name is the number.
        let digits = |s: &String| s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || "+ ()/-".contains(c));
        let name = text("name");
        let number = text("number").or_else(|| name.clone().filter(digits));
        Some(Self { state, name, number, since: map.get("since").and_then(|v| i64::try_from(v).ok()) })
    }

    /// The user interface leaves out what "do not disturb" hides already;
    /// here for the moment until it has heard of the switch.
    fn allowed(&self, do_not_disturb: bool) -> bool {
        !do_not_disturb || !matches!(self.state, State::Ringing | State::Waiting)
    }

    fn message(&self, now: i64) -> PhoneCall {
        PhoneCall {
            state: Some(match self.state {
                State::Ringing | State::Waiting => call_state::INCOMING,
                State::Active => call_state::IN_CALL,
                State::Held => call_state::ON_HOLD,
            }),
            seconds: Some(self.since.map_or(0, |s| (now - s).clamp(0, i64::from(u32::MAX)) as u32)),
            number: self.number.clone(),
            name: self.name.clone(),
        }
    }
}

/// What the car was told.
#[derive(Default)]
pub struct Shown {
    sent: Option<PhoneCall>,
    /// The call shown rings and can be answered or refused.
    ringing: bool,
}

impl Shown {
    /// Tells the car the call if it changed; with its duration once a second.
    pub fn update(&mut self, phone: &mut PhoneSession, call: Option<&Call>, do_not_disturb: bool) -> Result<()> {
        let call = call.filter(|c| c.allowed(do_not_disturb));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let message = call.map(|c| c.message(now));
        if message != self.sent && phone.phone_status(&PhoneStatus { calls: message.iter().cloned().collect() })? {
            self.sent = message;
            self.ringing = call.is_some_and(|c| c.state == State::Ringing);
        }
        Ok(())
    }

    /// Key for the user interface to a key of the car for the call shown.
    /// Only for a ringing call: "back" must not end a conversation.
    pub fn key(&self, action: i32) -> Option<u32> {
        match action {
            cluster_key::ENTER | cluster_key::CALL if self.ringing => Some(keycode::CALL),
            cluster_key::BACK if self.ringing => Some(keycode::ENDCALL),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(state: State) -> Call {
        Call { state, name: Some("Ann".into()), number: None, since: Some(100) }
    }

    #[test]
    fn do_not_disturb_hides_incoming_calls() {
        for (state, hidden) in [(State::Ringing, true), (State::Waiting, true), (State::Active, false), (State::Held, false)] {
            assert!(call(state).allowed(false));
            assert_eq!(call(state).allowed(true), !hidden);
        }
    }

    #[test]
    fn number_of_a_caller_without_a_contact() {
        let number = |name: &str| {
            let map = [("state", "ringing"), ("name", name)].map(|(k, v)| (k.to_string(), zbus::Variant::from(v).try_to_owned().unwrap()));
            Call::from_map(&HashMap::from(map)).unwrap().number
        };
        assert_eq!(number("+49 (170) 123"), Some("+49 (170) 123".into()));
        assert_eq!(number("Ann 2"), None);
    }

    #[test]
    fn duration() {
        assert_eq!(call(State::Active).message(165).seconds, Some(65));
        // The clock was set back.
        assert_eq!(call(State::Active).message(90).seconds, Some(0));
    }

    #[test]
    fn keys_only_while_it_rings() {
        let ringing = Shown { ringing: true, ..Default::default() };
        assert_eq!(ringing.key(cluster_key::ENTER), Some(keycode::CALL));
        assert_eq!(ringing.key(cluster_key::CALL), Some(keycode::CALL));
        assert_eq!(ringing.key(cluster_key::BACK), Some(keycode::ENDCALL));
        assert_eq!(ringing.key(1), None);
        assert_eq!(Shown::default().key(cluster_key::BACK), None);
    }
}
