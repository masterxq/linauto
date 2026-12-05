//! Input from the car: touch screen, keys and rotary controller.

use linauto_ipc::TouchAction;
use smithay::backend::input::{KeyState, TouchSlot};
use smithay::input::keyboard::{FilterResult, Keycode};
use smithay::input::touch::{DownEvent, MotionEvent, UpEvent};
use smithay::utils::{Logical, Point, SERIAL_COUNTER};

use crate::state::{surface_under, State};

// Android key codes.
const AKEY_HOME: u32 = 3;
const AKEY_BACK: u32 = 4;
const AKEY_DPAD_UP: u32 = 19;
const AKEY_DPAD_DOWN: u32 = 20;
const AKEY_DPAD_LEFT: u32 = 21;
const AKEY_DPAD_RIGHT: u32 = 22;
const AKEY_DPAD_CENTER: u32 = 23;
const AKEY_ENTER: u32 = 66;
const AKEY_ROTARY: u32 = 65536;

// Linux input event codes.
const KEY_ESC: u32 = 1;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_LEFTSHIFT: u32 = 42;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

fn time(state: &State) -> u32 {
    state.start.elapsed().as_millis() as u32
}

/// The car reports touches in the coordinates of its touch screen, which
/// covers the visible part of the picture (without the margins), whatever
/// the video resolution.
fn to_logical(state: &State, x: f32, y: f32) -> Option<Point<f64, Logical>> {
    let g = &state.render.target.as_ref()?.geometry;
    let (cw, ch) = g.content();
    let px = (x as f64 * cw as f64).clamp(0.0, cw as f64 - 1.0);
    let py = (y as f64 * ch as f64).clamp(0.0, ch as f64 - 1.0);
    Some((px / g.scale, py / g.scale).into())
}

pub fn touch(state: &mut State, action: TouchAction, id: u32, x: f32, y: f32) {
    let Some(touch) = state.seat.get_touch() else { return };
    let slot = TouchSlot::from(Some(id));
    let t = time(state);
    match action {
        TouchAction::Down => {
            let Some(pos) = to_logical(state, x, y) else { return };
            let focus = surface_under(state, pos);
            log::debug!("touch down {id} at {pos:?} on {:?}", focus.as_ref().map(|f| f.0.clone()));
            touch.down(state, focus, &DownEvent { slot, location: pos, serial: SERIAL_COUNTER.next_serial(), time: t });
            state.touch_slots.retain(|s| s.0 != id);
            state.touch_slots.push((id, pos));
        }
        TouchAction::Motion => {
            let Some(pos) = to_logical(state, x, y) else { return };
            if !state.touch_slots.iter().any(|s| s.0 == id) {
                return;
            }
            let focus = surface_under(state, pos);
            touch.motion(state, focus, &MotionEvent { slot, location: pos, time: t });
        }
        TouchAction::Up => {
            if !state.touch_slots.iter().any(|s| s.0 == id) {
                return;
            }
            touch.up(state, &UpEvent { slot, serial: SERIAL_COUNTER.next_serial(), time: t });
            state.touch_slots.retain(|s| s.0 != id);
        }
        TouchAction::Cancel => {
            touch.cancel(state);
            state.touch_slots.clear();
        }
    }
    touch.frame(state);
}

fn press(state: &mut State, evdev: u32, down: bool) {
    let Some(kb) = state.seat.get_keyboard() else { return };
    let ks = if down { KeyState::Pressed } else { KeyState::Released };
    let t = time(state);
    kb.input::<(), _>(state, Keycode::new(evdev + 8), ks, SERIAL_COUNTER.next_serial(), t, |_, _, _| FilterResult::Forward);
}

fn tap(state: &mut State, evdev: u32) {
    press(state, evdev, true);
    press(state, evdev, false);
}

pub fn key(state: &mut State, code: u32, down: bool) {
    let evdev = match code {
        AKEY_HOME => {
            if down {
                if state.active_surface().is_none() {
                    state.bus.home_requested();
                }
                state.show_home();
            }
            return;
        }
        AKEY_BACK => {
            if down {
                back(state);
            }
            return;
        }
        AKEY_DPAD_UP => KEY_UP,
        AKEY_DPAD_DOWN => KEY_DOWN,
        AKEY_DPAD_LEFT => KEY_LEFT,
        AKEY_DPAD_RIGHT => KEY_RIGHT,
        AKEY_DPAD_CENTER | AKEY_ENTER => KEY_ENTER,
        other => {
            log::debug!("key {other} for the user interface");
            if down {
                state.bus.key(other);
            }
            return;
        }
    };
    press(state, evdev, down);
}

/// Rotary controller: moves the keyboard focus.
pub fn relative(state: &mut State, code: u32, delta: i32) {
    if code != AKEY_ROTARY {
        return;
    }
    for _ in 0..delta.unsigned_abs() {
        if delta < 0 {
            press(state, KEY_LEFTSHIFT, true);
            tap(state, KEY_TAB);
            press(state, KEY_LEFTSHIFT, false);
        } else {
            tap(state, KEY_TAB);
        }
    }
}

/// "Back" for the active application: the protocol event if the
/// application reports where back has an effect (the home screen where it
/// has none), else the Escape key.
pub fn back(state: &mut State) {
    // Without an application window, the user interface has the keyboard
    // focus and takes Escape as back.
    let Some(surface) = state.active_surface() else { return tap(state, KEY_ESC) };
    match state.back_effect(&surface) {
        Some(true) => {
            #[cfg(feature = "tuxling")]
            crate::backnav::send_back(&surface);
        }
        Some(false) => state.show_home(),
        None => tap(state, KEY_ESC),
    }
}
