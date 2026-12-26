//! Compositor state and Wayland protocol handlers.

use std::time::Instant;

use smithay::backend::allocator::Buffer as _;
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::renderer::ImportDma;
use smithay::delegate_compositor;
use smithay::delegate_dmabuf;
use smithay::delegate_layer_shell;
use smithay::delegate_output;
use smithay::delegate_seat;
use smithay::delegate_shm;
use smithay::delegate_xdg_decoration;
use smithay::delegate_xdg_shell;
use smithay::delegate_fractional_scale;
use smithay::delegate_viewporter;
use smithay::wayland::fractional_scale::{FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale};
use smithay::wayland::viewporter::ViewporterState;
use smithay::desktop::{
    layer_map_for_output, LayerSurface, PopupKind, PopupManager, Space, Window, WindowSurfaceType,
};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::{wl_buffer, wl_output, wl_seat, wl_surface::WlSurface};
use smithay::reexports::calloop::{Interest, LoopHandle};
use smithay::reexports::wayland_server::{Client, DisplayHandle, Resource};
use smithay::utils::{Logical, Point, Rectangle, Serial};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    add_blocker, add_pre_commit_hook, get_parent, is_sync_subsurface, with_states, BufferAssignment, CompositorClientState,
    CompositorHandler, CompositorState, SurfaceAttributes,
};
use smithay::wayland::dmabuf::{get_dmabuf, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::wayland::output::{OutputHandler, OutputManagerState};
use smithay::wayland::shell::wlr_layer::{
    Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler, WlrLayerShellState,
};
use smithay::wayland::shell::xdg::decoration::{XdgDecorationHandler, XdgDecorationState};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState, XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};

use crate::render::Renderer;

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    /// Program and process of the client, from the socket credentials.
    pub name: String,
    pub pid: Option<i32>,
    /// Let in to draw the map, see [`crate::map`].
    pub map: bool,
}

impl ClientState {
    pub fn for_stream(stream: &std::os::unix::net::UnixStream) -> Self {
        let pid = peer_pid(stream);
        let name = match pid {
            Some(pid) => {
                let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
                format!("{} (pid {pid})", comm.trim())
            }
            None => "client".into(),
        };
        Self { compositor_state: CompositorClientState::default(), name, pid, map: false }
    }
}

fn peer_pid(stream: &std::os::unix::net::UnixStream) -> Option<i32> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED fills a ucred of the given length.
    let r = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len)
    };
    (r == 0 && cred.pid > 0).then_some(cred.pid)
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {
        log::info!("{} connected", self.name);
    }

    fn disconnected(&self, _client_id: ClientId, reason: DisconnectReason) {
        match reason {
            // The connection also ends when the client does not read its
            // events and the buffer for it is full.
            DisconnectReason::ConnectionClosed if self.pid.is_some_and(|p| std::path::Path::new(&format!("/proc/{p}")).exists()) => {
                log::warn!("{} disconnected while its process runs", self.name)
            }
            DisconnectReason::ConnectionClosed => log::info!("{} disconnected", self.name),
            DisconnectReason::ProtocolError(e) => log::warn!("{} disconnected after a protocol error: {e}", self.name),
        }
    }
}

pub struct State {
    pub start: Instant,
    pub loop_handle: LoopHandle<'static, State>,
    pub display: DisplayHandle,
    pub socket_name: String,
    pub space: Space<Window>,
    /// Application windows that are not shown (home screen visible).
    pub hidden: Vec<Window>,
    pub map: crate::map::Map,
    pub popups: PopupManager,
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    #[allow(dead_code, reason = "owns the global")]
    pub xdg_decoration_state: XdgDecorationState,
    pub layer_shell_state: WlrLayerShellState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    /// linux-dmabuf, offered while the GPU renders.
    pub dmabuf_global: Option<DmabufGlobal>,
    #[allow(dead_code, reason = "owns the global")]
    pub output_manager_state: OutputManagerState,
    #[allow(dead_code, reason = "owns the global")]
    pub fractional_scale_state: FractionalScaleManagerState,
    #[allow(dead_code, reason = "owns the global")]
    pub viewporter_state: ViewporterState,
    pub scale_option: Option<f64>,
    #[cfg(feature = "tuxling")]
    #[allow(dead_code, reason = "owns the global")]
    pub back_navigation_state: crate::backnav::BackNavigationState,
    pub seat_state: SeatState<State>,
    pub seat: Seat<State>,
    pub output: Option<Output>,
    pub render: Renderer,
    /// The picture clock, while pictures are wanted.
    pub clock: Option<smithay::reexports::calloop::RegistrationToken>,
    /// A frame is queued to run once the event loop is idle.
    pub frame_scheduled: bool,
    pub shell: crate::shell::Shell,
    pub touch_slots: Vec<(u32, Point<f64, Logical>)>,
    pub bus: crate::carbus::Publisher,
    pub to_session: std::sync::mpsc::Sender<linauto_ipc::ToSession>,
}

impl State {
    pub fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }

    /// Area for application windows (output minus exclusive layer zones).
    pub fn app_area(&self) -> Rectangle<i32, Logical> {
        match self.output() {
            Some(o) => layer_map_for_output(o).non_exclusive_zone(),
            None => Rectangle::default(),
        }
    }

    pub fn app_id(window: &Window) -> String {
        window
            .toplevel()
            .map(|t| {
                with_states(t.wl_surface(), |s| {
                    s.data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|d| d.lock().unwrap().app_id.clone())
                        .unwrap_or_default()
                })
            })
            .unwrap_or_default()
    }

    /// Sizes all application windows to the application area.
    pub fn arrange_windows(&mut self) {
        self.arrange_map();
        let area = self.app_area();
        let windows: Vec<Window> = self.space.elements().cloned().chain(self.hidden.iter().cloned()).collect();
        for w in &windows {
            if let Some(t) = w.toplevel() {
                t.with_pending_state(|s| {
                    s.size = Some(area.size);
                    s.states.set(xdg_toplevel::State::Maximized);
                    s.states.set(xdg_toplevel::State::TiledLeft);
                    s.states.set(xdg_toplevel::State::TiledRight);
                    s.states.set(xdg_toplevel::State::TiledTop);
                    s.states.set(xdg_toplevel::State::TiledBottom);
                });
                if t.is_initial_configure_sent() {
                    t.send_pending_configure();
                }
            }
        }
        for w in self.space.elements().cloned().collect::<Vec<_>>() {
            self.space.map_element(w, area.loc, false);
        }
    }

    /// Shows `window` as the only visible application window.
    pub fn activate(&mut self, window: Window) {
        log::debug!("activating window of '{}'", Self::app_id(&window));
        let area = self.app_area();
        for w in self.space.elements().cloned().collect::<Vec<_>>() {
            if w != window {
                self.space.unmap_elem(&w);
                self.hidden.push(w);
            }
        }
        self.hidden.retain(|w| w != &window);
        self.space.map_element(window.clone(), area.loc, true);
        for w in self.space.elements() {
            w.set_activated(w == &window);
            if let Some(t) = w.toplevel() {
                t.send_pending_configure();
            }
        }
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        if let Some(k) = self.seat.get_keyboard() {
            k.set_focus(self, surface, Serial::from(0u32));
        }
        self.publish_windows();
    }

    /// Hides all application windows, revealing the home screen.
    pub fn show_home(&mut self) {
        log::debug!("home: {} shown, {} hidden windows", self.space.elements().count(), self.hidden.len());
        for w in self.space.elements().cloned().collect::<Vec<_>>() {
            self.space.unmap_elem(&w);
            w.set_activated(false);
            if let Some(t) = w.toplevel() {
                t.send_pending_configure();
            }
            self.hidden.push(w);
        }
        self.focus_ui();
        self.publish_windows();
    }

    /// Gives the keyboard focus to the layer surface that takes keyboard
    /// input (the car user interface), if no application window is shown.
    pub fn focus_ui(&mut self) {
        if self.space.elements().next().is_some() {
            return;
        }
        let ui = self.output().and_then(|o| {
            layer_map_for_output(o).layers().find(|l| l.can_receive_keyboard_focus()).map(|l| l.wl_surface().clone())
        });
        if let Some(k) = self.seat.get_keyboard() {
            if k.current_focus() != ui {
                k.set_focus(self, ui, Serial::from(0u32));
            }
        }
    }

    /// Activates the window of `app_id`; false if there is none.
    pub fn activate_app(&mut self, app_id: &str) -> bool {
        let found = self.space.elements().chain(self.hidden.iter()).find(|w| Self::app_id(w) == app_id).cloned();
        match found {
            Some(w) => {
                self.activate(w);
                true
            }
            None => false,
        }
    }

    pub fn publish_windows(&self) {
        let active = self.space.elements().next_back().map(Self::app_id).unwrap_or_default();
        let mut all: Vec<String> = self.space.elements().chain(self.hidden.iter()).map(Self::app_id).collect();
        all.sort();
        let back = match self.active_surface() {
            None => false,
            Some(s) => self.back_effect(&s).unwrap_or(true),
        };
        self.bus.publish(active, all, back);
    }

    /// Surface of the visible application window.
    pub fn active_surface(&self) -> Option<WlSurface> {
        self.space.elements().next_back()?.toplevel().map(|t| t.wl_surface().clone())
    }

    /// Whether back has an effect in the window of `surface`, if the
    /// application reports it.
    #[cfg(feature = "tuxling")]
    pub fn back_effect(&self, surface: &WlSurface) -> Option<bool> {
        crate::backnav::reported(surface)
    }

    #[cfg(not(feature = "tuxling"))]
    pub fn back_effect(&self, _surface: &WlSurface) -> Option<bool> {
        None
    }

    /// Produces a frame as soon as the event loop is idle if a picture may
    /// be sent now; otherwise the picture clock takes the change.
    pub fn schedule_frame(&mut self) {
        let r = &self.render;
        if self.frame_scheduled || !r.running || r.credit == 0 || r.since_last_frame() < r.period() {
            return;
        }
        self.queue_frame();
    }

    /// Produces a frame once everything that waits is taken in.
    pub fn queue_frame(&mut self) {
        if self.frame_scheduled {
            return;
        }
        self.frame_scheduled = true;
        self.loop_handle.insert_idle(|state| {
            state.frame_scheduled = false;
            state.produce_frame();
        });
    }

    /// Withdraws linux-dmabuf once rendering fell back to Pixman.
    pub fn check_dmabuf_global(&mut self) {
        if self.render.gpu.is_none() {
            if let Some(g) = self.dmabuf_global.take() {
                log::info!("linux-dmabuf withdrawn");
                self.dmabuf_state.disable_global::<State>(&self.display, &g);
            }
        }
    }

    /// Renders and, if due, encodes a picture for the session.
    pub fn produce_frame(&mut self) {
        let Some(output) = self.output.clone() else { return };
        let rendering = self.render.running && self.render.credit > 0;
        // Clients draw their next frame while this one is encoded: the
        // callbacks go out as soon as their buffers are rendered. After the
        // encoder they would come late by its time, and clients take a
        // window without a callback for 100 ms as hidden (Qt then repaints
        // all of it, which a slow encoder answers with the next delay).
        let map = self.visible_map().cloned();
        let (space, now) = (&self.space, self.start.elapsed());
        let mut display = self.display.clone();
        let mut sent = false;
        let mut rendered = || {
            crate::render::send_frames(&output, space, map.as_ref(), now);
            // The event loop writes to the clients only after this frame.
            let _ = display.flush_clients();
            sent = true;
        };
        match self.render.frame(&output, space, map.as_ref(), &mut rendered) {
            Ok(msgs) => {
                for m in msgs {
                    let _ = self.to_session.send(m);
                }
            }
            Err(e) => log::error!("{e:#}"),
        }
        self.check_dmabuf_global();
        self.follow_pace();
        if rendering && !sent {
            crate::render::send_frames(&output, &self.space, map.as_ref(), self.start.elapsed());
        }
    }

    /// Clients pace their animations by the refresh rate of the output: it
    /// is the rate at which pictures are made at the moment.
    fn follow_pace(&mut self) {
        let Some(o) = &self.output else { return };
        let refresh = (1000.0 / self.render.period().as_secs_f64()).round() as i32;
        if let Some(mode) = o.current_mode().filter(|m| self.render.target.is_some() && (m.refresh - refresh).abs() > 100) {
            let new = smithay::output::Mode { refresh, ..mode };
            o.change_current_state(Some(new), None, None, None);
            o.set_preferred(new);
            o.delete_mode(mode);
        }
    }

    /// Command for a client of this compositor.
    pub fn client_command(&self, argv: &[String]) -> std::process::Command {
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .env("QT_QPA_PLATFORM", "wayland")
            .env("XDG_SESSION_TYPE", "wayland")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove(linauto_ipc::FD_ENV)
            .env_remove(linauto_capture::logtee::HISTORY_ENV)
            .env_remove(crate::shell::FD_ENV)
            .env_remove(crate::shell::SAFE_MODE_ENV);
        // Without the GPU the compositor offers shared memory buffers only:
        // clients render in software.
        if self.render.gpu.is_none() {
            for (k, v) in [("QT_QUICK_BACKEND", "software"), ("GSK_RENDERER", "cairo"), ("LIBGL_ALWAYS_SOFTWARE", "1")] {
                if std::env::var_os(k).is_none() {
                    cmd.env(k, v);
                }
            }
        }
        cmd
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    /// A new DMA-BUF takes effect once the client's rendering into it has
    /// finished: devices reading it later do not wait for its fences.
    fn new_surface(&mut self, surface: &WlSurface) {
        add_pre_commit_hook::<Self, _>(surface, |state, _dh, surface| {
            let dmabuf = with_states(surface, |s| {
                match s.cached_state.get::<SurfaceAttributes>().pending().buffer.as_ref() {
                    Some(BufferAssignment::NewBuffer(b)) => get_dmabuf(b).ok().cloned(),
                    _ => None,
                }
            });
            let Some(dmabuf) = dmabuf else { return };
            let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ) else { return };
            let Some(client) = surface.client() else { return };
            log::trace!("commit waits for the client's rendering");
            let res = state.loop_handle.insert_source(source, move |_, _, state| {
                log::trace!("client rendering finished");
                let dh = state.display.clone();
                state.client_compositor_state(&client).blocker_cleared(state, &dh);
                Ok(())
            });
            if res.is_ok() {
                add_blocker(surface, blocker);
            }
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        log::trace!("commit");
        smithay::backend::renderer::utils::on_commit_buffer_handler::<Self>(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) =
                self.space.elements().chain(self.hidden.iter()).chain(self.map_window()).find(|w| w.toplevel().unwrap().wl_surface() == &root)
            {
                window.on_commit();
            }
            if self.map_window().is_some_and(|w| w.toplevel().unwrap().wl_surface() == &root) {
                self.map_committed();
            }
        }
        self.popups.commit(surface);

        // Initial configure of toplevels.
        if let Some(window) =
            self.space.elements().chain(self.hidden.iter()).chain(self.map_window()).find(|w| w.toplevel().unwrap().wl_surface() == surface).cloned()
        {
            let t = window.toplevel().unwrap();
            if !t.is_initial_configure_sent() {
                t.send_configure();
            }
        }
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let _ = popup.send_configure();
            }
        }

        // Layer surfaces: rearrange, send the initial configure.
        if let Some(output) = self.output.clone() {
            let mut map = layer_map_for_output(&output);
            if map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL).is_some() {
                let initial_sent = with_states(surface, |s| {
                    s.data_map.get::<LayerSurfaceData>().map(|d| d.lock().unwrap().initial_configure_sent).unwrap_or(true)
                });
                let changed = map.arrange();
                if !initial_sent {
                    if let Some(l) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL) {
                        l.layer_surface().send_configure();
                    }
                }
                drop(map);
                if changed {
                    self.arrange_windows();
                }
                self.focus_ui();
            }
        }
        self.schedule_frame();
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        let res = match self.render.gpu.as_mut() {
            Some(gpu) => gpu.renderer.import_dmabuf(&dmabuf, None).map(|_| ()).map_err(|e| format!("{e:?}")),
            None => self.render.pixman_mut().import_dmabuf(&dmabuf, None).map(|_| ()).map_err(|e| format!("{e:?}")),
        };
        match res {
            Ok(()) => {
                let _ = notifier.successful::<State>();
            }
            Err(e) => {
                log::warn!("client buffer {:?} not importable: {e}", dmabuf.format());
                notifier.failed();
            }
        }
    }
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<State> {
        &mut self.seat_state
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        if self.take_map_window(&surface) {
            return;
        }
        let area = self.app_area();
        surface.with_pending_state(|s| {
            s.size = Some(area.size);
            s.states.set(xdg_toplevel::State::Maximized);
            s.states.set(xdg_toplevel::State::Activated);
        });
        let window = Window::new_wayland_window(surface);
        self.activate(window);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if self.drop_map_window(&surface) {
            return;
        }
        let gone: Vec<Window> = self
            .space
            .elements()
            .chain(self.hidden.iter())
            .filter(|w| w.toplevel().is_some_and(|t| t == &surface))
            .cloned()
            .collect();
        for w in gone {
            self.space.unmap_elem(&w);
            self.hidden.retain(|h| h != &w);
        }
        // Show the most recent remaining window, otherwise the home screen.
        if self.space.elements().next().is_none() {
            if let Some(w) = self.hidden.pop() {
                self.activate(w);
                return;
            }
        }
        self.focus_ui();
        self.publish_windows();
    }

    fn app_id_changed(&mut self, _surface: ToplevelSurface) {
        self.publish_windows();
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|s| s.geometry = positioner.get_geometry());
        if let Err(e) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            log::warn!("popup: {e:?}");
        }
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|s| {
            s.geometry = positioner.get_geometry();
            s.positioner = positioner;
        });
        surface.send_repositioned(token);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}
}

impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        toplevel.with_pending_state(|s| s.decoration_mode = Some(DecorationMode::ServerSide));
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        toplevel.with_pending_state(|s| s.decoration_mode = Some(DecorationMode::ServerSide));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, DecorationMode::ServerSide);
    }
}

impl WlrLayerShellHandler for State {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(&mut self, surface: WlrLayerSurface, _output: Option<wl_output::WlOutput>, _layer: Layer, namespace: String) {
        let Some(output) = self.output.clone() else {
            log::warn!("layer surface {namespace} before an output exists");
            return;
        };
        let mut map = layer_map_for_output(&output);
        if let Err(e) = map.map_layer(&LayerSurface::new(surface, namespace)) {
            log::warn!("mapping layer surface: {e:?}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        if let Some(output) = self.output.clone() {
            let mut map = layer_map_for_output(&output);
            let layer = map.layers().find(|l| l.layer_surface() == &surface).cloned();
            if let Some(l) = layer {
                map.unmap_layer(&l);
            }
            drop(map);
            self.arrange_windows();
        }
    }
}

impl OutputHandler for State {
    fn output_bound(&mut self, _output: Output, _wl_output: wl_output::WlOutput) {}
}

delegate_compositor!(State);
delegate_dmabuf!(State);
delegate_shm!(State);
delegate_seat!(State);
delegate_xdg_shell!(State);
delegate_xdg_decoration!(State);
delegate_layer_shell!(State);
delegate_output!(State);
delegate_fractional_scale!(State);
delegate_viewporter!(State);

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self.output.as_ref().map(|o| o.current_scale().fractional_scale()).unwrap_or(1.0);
        smithay::wayland::compositor::with_states(&surface, |states| {
            with_fractional_scale(states, |f| f.set_preferred_scale(scale));
        });
    }
}

/// Finds the surface under `point` and the global position of its origin.
pub fn surface_under(state: &State, point: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
    let output = state.output()?;
    let map = layer_map_for_output(output);
    let from_layer = |layer: Layer| {
        let l = map.layer_under(layer, point)?;
        let geo = map.layer_geometry(l)?;
        l.surface_under(point - geo.loc.to_f64(), WindowSurfaceType::ALL)
            .map(|(s, loc)| (s, (loc + geo.loc).to_f64()))
    };
    if let Some(r) = from_layer(Layer::Overlay).or_else(|| from_layer(Layer::Top)) {
        return Some(r);
    }
    if let Some((w, loc)) = state.space.element_under(point) {
        if let Some((s, sloc)) = w.surface_under(point - loc.to_f64(), WindowSurfaceType::ALL) {
            return Some((s, (sloc + loc).to_f64()));
        }
    }
    from_layer(Layer::Bottom).or_else(|| from_layer(Layer::Background)).or_else(|| state.map_under(point))
}
