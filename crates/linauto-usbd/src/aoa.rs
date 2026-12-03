//! Accessory mode requests of the car (vendor requests on ep0).
//!
//! The car asks for the protocol version (51), sends identification strings
//! (52, index 0-5) and asks the device to restart as accessory (53). Further
//! requests of later protocol versions (HID, audio) are refused.

use linauto_ipc::usbd::CarStrings;

use crate::ffs::Setup;

pub const GET_PROTOCOL: u8 = 51;
pub const SEND_STRING: u8 = 52;
pub const START: u8 = 53;

/// Protocol version announced to the car.
pub const PROTOCOL_VERSION: u16 = 2;

const VENDOR_DEVICE_IN: u8 = 0xc0;
const VENDOR_DEVICE_OUT: u8 = 0x40;

/// What to do with a control request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Reply(Vec<u8>),
    /// Receive the data stage and store it as string `index`.
    ReceiveString(u16),
    /// Complete the status stage, then switch to accessory mode.
    Start,
    /// Halt ep0. `refused` marks an accessory request that was turned down
    /// because no session is ready.
    Stall { refused: bool },
}

pub fn classify(s: &Setup, ready: bool) -> Action {
    let aoa = matches!(
        (s.request_type, s.request),
        (VENDOR_DEVICE_IN, GET_PROTOCOL) | (VENDOR_DEVICE_OUT, SEND_STRING) | (VENDOR_DEVICE_OUT, START)
    );
    if !aoa {
        return Action::Stall { refused: false };
    }
    if !ready {
        return Action::Stall { refused: true };
    }
    match s.request {
        GET_PROTOCOL if s.length >= 2 => Action::Reply(PROTOCOL_VERSION.to_le_bytes().to_vec()),
        SEND_STRING if s.length > 0 && s.index <= 5 => Action::ReceiveString(s.index),
        START if s.length == 0 => Action::Start,
        _ => Action::Stall { refused: false },
    }
}

/// Stores a received string: up to the first NUL, invalid UTF-8 replaced.
pub fn store_string(strings: &mut CarStrings, index: u16, data: &[u8]) {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    strings.set(index, String::from_utf8_lossy(&data[..end]).into_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(request_type: u8, request: u8, index: u16, length: u16) -> Setup {
        Setup { request_type, request, value: 0, index, length }
    }

    #[test]
    fn accessory_sequence() {
        assert_eq!(classify(&setup(0xc0, 51, 0, 2), true), Action::Reply(vec![2, 0]));
        assert_eq!(classify(&setup(0x40, 52, 1, 12), true), Action::ReceiveString(1));
        assert_eq!(classify(&setup(0x40, 53, 0, 0), true), Action::Start);
    }

    #[test]
    fn refused_without_session() {
        assert_eq!(classify(&setup(0xc0, 51, 0, 2), false), Action::Stall { refused: true });
        assert_eq!(classify(&setup(0x40, 53, 0, 0), false), Action::Stall { refused: true });
    }

    #[test]
    fn other_requests() {
        // audio mode, HID registration, class requests, malformed accessory requests
        assert_eq!(classify(&setup(0x40, 58, 0, 0), true), Action::Stall { refused: false });
        assert_eq!(classify(&setup(0x40, 54, 0, 0), true), Action::Stall { refused: false });
        assert_eq!(classify(&setup(0xa1, 51, 0, 2), true), Action::Stall { refused: false });
        assert_eq!(classify(&setup(0x40, 52, 6, 4), true), Action::Stall { refused: false });
        assert_eq!(classify(&setup(0xc0, 51, 0, 1), true), Action::Stall { refused: false });
    }

    #[test]
    fn strings() {
        let mut c = CarStrings::default();
        store_string(&mut c, 0, b"Maker\0junk");
        store_string(&mut c, 1, b"Model");
        assert_eq!((c.manufacturer.as_str(), c.model.as_str()), ("Maker", "Model"));
    }
}
