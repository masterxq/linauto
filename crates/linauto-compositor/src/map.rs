//! The map of a navigation application, below the car user interface.
//!
//! The user interface asks for a connection (`Car1.MapConnection`) and
//! hands it to the application. Whatever window that client opens is the
//! map: it gets the size of the output, lies below everything else and
//! never counts as an application window. The user interface leaves its
//! picture transparent and its input region open where the map is to be
//! seen and touched (nothing of it is drawn there), and says when that is the case (`Car1.ShowMap`). While
//! the map is not shown it gets no frame callbacks and draws nothing.

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use smithay::backend::renderer::utils::with_renderer_surface_state;
use smithay::desktop::{Window, WindowSurfaceType};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, Resource};
use smithay::utils::{Logical, Point};
use smithay::wayland::dmabuf::get_dmabuf;
use smithay::wayland::shell::xdg::ToplevelSurface;

use crate::state::{ClientState, State};

#[derive(Default)]
pub struct Map {
    client: Option<Client>,
    window: Option<Window>,
    /// The user interface leaves room for it.
    shown: bool,
    /// It has drawn something.
    ready: bool,
    /// Its picture is a DMA-BUF.
    pub dmabuf: Option<bool>,
}

/// Whether the client of a surface was let in as the map.
fn from_map_client(surface: &WlSurface) -> bool {
    surface.client().and_then(|c| c.get_data::<ClientState>().map(|d| d.map)).unwrap_or(false)
}

impl State {
    /// A new connection for the map; the one before ends.
    pub fn map_connection(&mut self) -> anyhow::Result<OwnedFd> {
        self.end_map();
        let (ours, theirs) = UnixStream::pair()?;
        let data = Arc::new(ClientState { name: "map".into(), map: true, ..ClientState::default() });
        self.map.client = Some(self.display.insert_client(ours, data)?);
        Ok(theirs.into())
    }

    fn end_map(&mut self) {
        if let Some(c) = self.map.client.take() {
            c.kill(&self.display, smithay::reexports::wayland_server::backend::protocol::ProtocolError {
                code: 0,
                object_id: 1,
                object_interface: "wl_display".into(),
                message: "another map took over".into(),
            });
        }
        self.map.window = None;
        self.set_map_ready(false);
    }

    /// Takes the window of the map client; false for any other.
    pub fn take_map_window(&mut self, surface: &ToplevelSurface) -> bool {
        if !from_map_client(surface.wl_surface()) {
            return false;
        }
        self.map.window = Some(Window::new_wayland_window(surface.clone()));
        self.arrange_map();
        true
    }

    /// The map window went; false for any other.
    pub fn drop_map_window(&mut self, surface: &ToplevelSurface) -> bool {
        if self.map.window.as_ref().and_then(|w| w.toplevel()) == Some(surface) {
            self.map.window = None;
            self.set_map_ready(false);
            return true;
        }
        // A window of a client that was replaced.
        from_map_client(surface.wl_surface())
    }

    pub fn arrange_map(&self) {
        let (Some(t), Some(o)) = (self.map.window.as_ref().and_then(|w| w.toplevel()), self.output()) else { return };
        let scale = o.current_scale().fractional_scale();
        let size = o.current_mode().map(|m| m.size.to_f64().to_logical(scale).to_i32_ceil());
        t.with_pending_state(|s| {
            s.size = size;
            s.states.set(xdg_toplevel::State::Fullscreen);
            s.states.set(xdg_toplevel::State::Activated);
        });
        if t.is_initial_configure_sent() {
            t.send_pending_configure();
        }
    }

    pub fn map_window(&self) -> Option<&Window> {
        self.map.window.as_ref()
    }

    /// The map as part of the picture: application windows cover it.
    pub fn visible_map(&self) -> Option<&Window> {
        self.map.window.as_ref().filter(|_| self.map.shown && self.map.ready && self.space.elements().next().is_none())
    }

    pub fn show_map(&mut self, shown: bool) {
        if self.map.shown != shown {
            log::debug!("map {}", if shown { "shown" } else { "hidden" });
            self.map.shown = shown;
            self.schedule_frame();
        }
    }

    /// After a commit of its surface.
    pub fn map_committed(&mut self) {
        let dmabuf = self
            .map
            .window
            .as_ref()
            .and_then(|w| w.toplevel())
            .and_then(|t| with_renderer_surface_state(t.wl_surface(), |s| s.buffer().map(|b| get_dmabuf(b).is_ok())))
            .flatten();
        if let Some(dmabuf) = dmabuf.filter(|d| self.map.dmabuf != Some(*d)) {
            // A map drawn into shared memory costs a copy per picture.
            log::info!("map in {}", if dmabuf { "DMA-BUFs" } else { "shared memory" });
        }
        self.map.dmabuf = dmabuf;
        self.set_map_ready(dmabuf.is_some());
    }

    fn set_map_ready(&mut self, ready: bool) {
        if self.map.ready != ready {
            log::info!("map {}", if ready { "drawn" } else { "gone" });
            self.map.ready = ready;
            self.bus.map_ready(ready);
        }
    }

    pub fn map_under(&self, point: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.visible_map()?.surface_under(point, WindowSurfaceType::ALL).map(|(s, loc)| (s, loc.to_f64()))
    }
}
