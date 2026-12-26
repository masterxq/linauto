//! The way of the pictures with and without a map, with clients that draw
//! into DMA-BUFs: the map is taken as one, a map below the user interface is
//! composed, and what alone makes the picture still goes to the encoder as
//! it is. Needs a render node; without one there is nothing to test.

use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use linauto_ipc::ToCompositor;
use smithay::backend::allocator::Buffer;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{EventLoop, Interest, Mode, PostAction, channel};
use smithay::reexports::wayland_server::Display;
use wayland_client::protocol::{wl_buffer, wl_compositor, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer};

use crate::gpu::{Gpu, Picture};
use crate::state::{ClientState, State};
use crate::{Options, RendererChoice, carbus, handle_command, new_state};

const W: u32 = 800;
const H: u32 = 480;
const XRGB: u32 = 0x3432_5258;
const ARGB: u32 = 0x3432_5241;

type Job = Box<dyn FnOnce(&mut State) + Send>;

/// The compositor in a thread of its own.
struct Server(channel::Sender<Job>);

impl Server {
    fn start() -> Self {
        let (tx, rx) = channel::channel::<Job>();
        std::thread::spawn(move || {
            let mut event_loop: EventLoop<State> = EventLoop::try_new().unwrap();
            let display: Display<State> = Display::new().unwrap();
            let dh = display.handle();
            let handle = event_loop.handle();
            handle
                .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
                    // SAFETY: the display is not dropped while the source exists.
                    unsafe { display.get_mut().dispatch_clients(state).unwrap() };
                    Ok(PostAction::Continue)
                })
                .unwrap();
            handle
                .insert_source(rx, |job, _, state| {
                    if let channel::Event::Msg(job) = job {
                        job(state);
                    }
                })
                .unwrap();
            let opts = Options { shell: Vec::new(), socket: None, scale: Some(1.0), renderer: RendererChoice::Gles, render_node: None };
            let gpu = Gpu::open(None).unwrap();
            let mut state = new_state(handle, dh, Some(gpu), carbus::Publisher::detached(), mpsc::channel().0, &opts, "test".into()).unwrap();
            event_loop.run(None, &mut state, |state| { let _ = state.display.flush_clients(); }).unwrap();
        });
        let s = Self(tx);
        s.run(|state| {
            let configure = ToCompositor::Configure {
                width: W, height: H, margin_w: 0, margin_h: 0, fps: 30, density: 160,
                encoder: "software".into(), converter: "cpu".into(),
            };
            handle_command(state, configure);
        });
        s
    }

    fn run<T: Send + 'static>(&self, job: impl FnOnce(&mut State) -> T + Send + 'static) -> T {
        let (tx, rx) = mpsc::channel();
        self.0.send(Box::new(move |state| { let _ = tx.send(job(state)); })).unwrap();
        rx.recv_timeout(Duration::from_secs(10)).expect("the compositor does not answer")
    }

    fn connect(&self) -> UnixStream {
        self.run(|state| {
            let (ours, theirs) = UnixStream::pair().unwrap();
            state.display.insert_client(ours, Arc::new(ClientState::for_stream(&theirs))).unwrap();
            theirs
        })
    }

    /// Whether the picture goes to the encoder as a client drew it.
    fn passes_on(&self) -> bool {
        self.run(|state| {
            let (output, map) = (state.output.clone().unwrap(), state.visible_map().cloned());
            state.render.passes_on(&output, &state.space, map.as_ref())
        })
    }
}

#[derive(Default)]
struct App {
    compositor: Option<wl_compositor::WlCompositor>,
    dmabuf: Option<dmabuf::ZwpLinuxDmabufV1>,
    layers: Option<shell::ZwlrLayerShellV1>,
    windows: Option<xdg_wm_base::XdgWmBase>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, .. } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, 4, qh, ())),
                "zwp_linux_dmabuf_v1" => s.dmabuf = Some(r.bind(name, 3, qh, ())),
                "zwlr_layer_shell_v1" => s.layers = Some(r.bind(name, 4, qh, ())),
                "xdg_wm_base" => s.windows = Some(r.bind(name, 1, qh, ())),
                _ => {}
            }
        }
    }
}
impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for App {
    fn event(_: &mut Self, l: &layer::ZwlrLayerSurfaceV1, e: layer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let layer::Event::Configure { serial, .. } = e {
            l.ack_configure(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for App {
    fn event(_: &mut Self, x: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            x.ack_configure(serial);
        }
    }
}
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_buffer::WlBuffer);
delegate_noop!(App: ignore dmabuf::ZwpLinuxDmabufV1);
delegate_noop!(App: ignore params::ZwpLinuxBufferParamsV1);
delegate_noop!(App: ignore shell::ZwlrLayerShellV1);
delegate_noop!(App: ignore xdg_wm_base::XdgWmBase);
delegate_noop!(App: ignore xdg_toplevel::XdgToplevel);

struct Client {
    q: EventQueue<App>,
    app: App,
    surface: wl_surface::WlSurface,
    _picture: Option<Picture>,
}

impl Client {
    fn new(stream: UnixStream) -> Self {
        let conn = Connection::from_socket(stream).unwrap();
        let mut q = conn.new_event_queue();
        conn.display().get_registry(&q.handle(), ());
        let mut app = App::default();
        q.roundtrip(&mut app).unwrap();
        let surface = app.compositor.as_ref().unwrap().create_surface(&q.handle(), ());
        Self { q, app, surface, _picture: None }
    }

    /// The user interface: a layer over the whole display.
    fn layer(mut self, gpu: &mut Gpu, format: u32) -> Self {
        let qh = self.q.handle();
        let l = self.app.layers.as_ref().unwrap().get_layer_surface(&self.surface, None, shell::Layer::Background, "ui".into(), &qh, ());
        l.set_anchor(layer::Anchor::all());
        l.set_exclusive_zone(-1);
        self.draw(gpu, format);
        self
    }

    fn window(mut self, gpu: &mut Gpu, format: u32) -> Self {
        let qh = self.q.handle();
        let x = self.app.windows.as_ref().unwrap().get_xdg_surface(&self.surface, &qh, ());
        x.get_toplevel(&qh, ());
        self.draw(gpu, format);
        self
    }

    fn draw(&mut self, gpu: &mut Gpu, format: u32) {
        self.surface.commit();
        self.q.roundtrip(&mut self.app).unwrap();
        let picture = gpu.allocate(W, H).unwrap();
        let qh = self.q.handle();
        let p = self.app.dmabuf.as_ref().unwrap().create_params(&qh, ());
        let d = &picture.dmabuf;
        p.add(d.handles().next().unwrap().as_fd(), 0, d.offsets().next().unwrap(), d.strides().next().unwrap(), 0, 0);
        let buffer = p.create_immed(d.width() as i32, d.height() as i32, format, params::Flags::empty(), &qh, ());
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage(0, 0, W as i32, H as i32);
        self.surface.commit();
        self.q.roundtrip(&mut self.app).unwrap();
        self._picture = Some(picture);
    }
}

#[test]
fn pictures_without_a_copy() {
    let Ok(mut gpu) = Gpu::open(None) else {
        eprintln!("no render node, not tested");
        return;
    };
    let server = Server::start();

    // The user interface alone, translucent as it is.
    let ui = Client::new(server.connect()).layer(&mut gpu, ARGB);
    assert!(server.passes_on(), "the user interface alone is composed");

    // The map arrives as a DMA-BUF and is no window.
    let fd = server.run(|state| state.map_connection().unwrap());
    let map = Client::new(fd.into()).window(&mut gpu, XRGB);
    assert_eq!(server.run(|state| state.map.dmabuf), Some(true), "the map is not a DMA-BUF");
    assert_eq!(server.run(|state| state.space.elements().count()), 0);
    assert!(server.run(|state| state.visible_map().is_none()), "a map nobody asked for");
    assert!(server.passes_on(), "a hidden map costs a composition");

    // Below the user interface it needs one composition.
    server.run(|state| state.show_map(true));
    assert!(server.run(|state| state.visible_map().is_some()));
    assert!(!server.passes_on(), "the map is missing in the picture");

    // An application over the whole display covers both.
    let app = Client::new(server.connect()).window(&mut gpu, XRGB);
    assert!(server.run(|state| state.visible_map().is_none()));
    assert!(server.passes_on(), "an application over the whole display is composed");
    drop(app);
    drop((ui, map));
}
