//! kde_back_navigation_v1: applications report per toplevel whether "back"
//! has an effect in it; "back" from the car then goes to the application
//! as the protocol event instead of a key.

#[allow(non_upper_case_globals, non_camel_case_types, unused_imports, missing_docs, clippy::all)]
pub mod protocol {
    use smithay::reexports::wayland_protocols::xdg::shell::server::*;
    use smithay::reexports::wayland_server;
    use smithay::reexports::wayland_server::protocol::*;

    pub mod __interfaces {
        use smithay::reexports::wayland_server::backend as wayland_backend;
        use smithay::reexports::wayland_protocols::xdg::shell::server::__interfaces::*;
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/kde-back-navigation-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("protocols/kde-back-navigation-v1.xml");
}

use std::sync::Mutex;

use protocol::kde_back_navigation_manager_v1::{self, KdeBackNavigationManagerV1};
use protocol::kde_back_navigation_v1::{self, KdeBackNavigationV1};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum, backend::GlobalId,
};
use smithay::wayland::compositor::with_states;

use crate::state::State;

/// Back object of a toplevel and whether back has an effect.
#[derive(Default)]
struct Slot(Mutex<Option<(KdeBackNavigationV1, bool)>>);

pub struct BackNavigationState {
    #[allow(dead_code, reason = "owns the global")]
    global: GlobalId,
}

impl BackNavigationState {
    pub fn new(dh: &DisplayHandle) -> Self {
        BackNavigationState { global: dh.create_global::<State, KdeBackNavigationManagerV1, ()>(1, ()) }
    }
}

fn with_slot<T>(surface: &WlSurface, f: impl FnOnce(&mut Option<(KdeBackNavigationV1, bool)>) -> T) -> T {
    with_states(surface, |s| {
        let slot = s.data_map.get_or_insert_threadsafe(Slot::default);
        f(&mut slot.0.lock().unwrap())
    })
}

/// Whether back has an effect in the window of `surface`; `None` if the
/// application does not report it.
pub fn reported(surface: &WlSurface) -> Option<bool> {
    with_slot(surface, |s| s.as_ref().map(|(_, a)| *a))
}

/// Sends back to the window of `surface` if it reported an effect.
pub fn send_back(surface: &WlSurface) -> bool {
    with_slot(surface, |s| match s {
        Some((obj, true)) => {
            obj.back();
            true
        }
        _ => false,
    })
}

impl GlobalDispatch<KdeBackNavigationManagerV1, ()> for State {
    fn bind(
        _state: &mut State,
        _dh: &DisplayHandle,
        _client: &Client,
        resource: New<KdeBackNavigationManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<KdeBackNavigationManagerV1, ()> for State {
    fn request(
        state: &mut State,
        _client: &Client,
        resource: &KdeBackNavigationManagerV1,
        request: kde_back_navigation_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        match request {
            kde_back_navigation_manager_v1::Request::GetBackNavigation { id, toplevel } => {
                let Some(t) = state.xdg_shell_state.get_toplevel(&toplevel) else {
                    resource.post_error(0u32, "invalid xdg_toplevel");
                    return;
                };
                let surface = t.wl_surface().clone();
                if with_slot(&surface, |s| s.is_some()) {
                    resource.post_error(
                        kde_back_navigation_manager_v1::Error::AlreadyConstructed,
                        "the xdg_toplevel already has a kde_back_navigation_v1",
                    );
                    return;
                }
                let obj = data_init.init(id, surface.clone());
                with_slot(&surface, |s| *s = Some((obj, false)));
            }
            kde_back_navigation_manager_v1::Request::Destroy => {}
        }
    }
}

impl Dispatch<KdeBackNavigationV1, WlSurface> for State {
    fn request(
        state: &mut State,
        _client: &Client,
        resource: &KdeBackNavigationV1,
        request: kde_back_navigation_v1::Request,
        surface: &WlSurface,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, State>,
    ) {
        match request {
            kde_back_navigation_v1::Request::SetState { state: s } => {
                let available = match s {
                    WEnum::Value(kde_back_navigation_v1::State::Available) => true,
                    WEnum::Value(kde_back_navigation_v1::State::Unavailable) => false,
                    _ => {
                        resource.post_error(kde_back_navigation_v1::Error::InvalidState, "invalid state");
                        return;
                    }
                };
                if surface.is_alive() {
                    with_slot(surface, |slot| {
                        if let Some((_, a)) = slot.as_mut() {
                            *a = available;
                        }
                    });
                }
                state.publish_windows();
            }
            kde_back_navigation_v1::Request::Destroy => {}
        }
    }

    fn destroyed(state: &mut State, _client: smithay::reexports::wayland_server::backend::ClientId, resource: &KdeBackNavigationV1, surface: &WlSurface) {
        if surface.is_alive() {
            with_slot(surface, |slot| {
                if slot.as_ref().is_some_and(|(o, _)| o == resource) {
                    *slot = None;
                }
            });
        }
        state.publish_windows();
    }
}
