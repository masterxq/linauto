//! linauto-compositor: headless Wayland compositor for the car display.
//!
//! Renders its clients (the car user interface and applications) into memory,
//! encodes the result and passes it to the session over the socket in
//! `LINAUTO_IPC_FD`. Input from the car arrives on the same socket.

#[cfg(feature = "tuxling")]
mod backnav;
mod carbus;
mod gpu;
mod gpuconv;
mod input;
mod map;
#[cfg(test)]
mod maptest;
mod pace;
mod render;
mod shell;
mod state;

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use linauto_ipc::{Decoder, ToCompositor, ToSession};
use smithay::desktop::{PopupManager, Space};
use smithay::input::SeatState;
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{EventLoop, Interest, LoopHandle, LoopSignal, Mode as CMode, PostAction};
use smithay::reexports::wayland_server::{Display, DisplayHandle};
use smithay::utils::Transform;
use smithay::wayland::compositor::CompositorState;
use smithay::wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState};
use smithay::wayland::fractional_scale::FractionalScaleManagerState;
use smithay::wayland::viewporter::ViewporterState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::shell::wlr_layer::WlrLayerShellState;
use smithay::wayland::shell::xdg::decoration::XdgDecorationState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::socket::ListeningSocketSource;

use state::{ClientState, State};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RendererChoice {
    /// GLES if a render node works, else Pixman.
    Auto,
    Gles,
    Pixman,
}

struct Options {
    shell: Vec<String>,
    socket: Option<String>,
    /// Output scale; `None`: from the display density of the car.
    scale: Option<f64>,
    renderer: RendererChoice,
    render_node: Option<std::path::PathBuf>,
}

fn parse_args() -> Result<Options> {
    let mut o = Options {
        shell: vec!["linauto-ui".into()],
        socket: None,
        scale: None,
        renderer: RendererChoice::Auto,
        render_node: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--shell" => o.shell = args.next().context("--shell needs a command")?.split_whitespace().map(String::from).collect(),
            "--no-shell" => o.shell.clear(),
            "--socket" => o.socket = Some(args.next().context("--socket needs a name")?),
            "--scale" => {
                let v = args.next().context("--scale needs a value")?;
                o.scale = if v == "auto" { None } else { Some(v.parse::<f64>()?.clamp(0.5, 4.0)) };
            }
            "--renderer" => {
                o.renderer = match args.next().context("--renderer needs a value")?.as_str() {
                    "auto" => RendererChoice::Auto,
                    "gles" => RendererChoice::Gles,
                    "pixman" => RendererChoice::Pixman,
                    v => anyhow::bail!("unknown renderer {v}"),
                }
            }
            "--render-node" => o.render_node = Some(args.next().context("--render-node needs a path")?.into()),
            "-h" | "--help" => {
                println!(
                    "usage: linauto-compositor [--shell COMMAND | --no-shell] [--socket NAME] [--scale auto|FACTOR]\n\
                     \x20                         [--renderer auto|gles|pixman] [--render-node PATH]"
                );
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    Ok(o)
}

/// Writes messages for the session from a separate thread so that a slow
/// reader never blocks the compositor. If writing fails, the socket is shut
/// down: the event loop reads its end and the compositor exits instead of
/// making pictures that go nowhere, and the session starts a new one.
fn session_writer(mut stream: UnixStream) -> std::sync::mpsc::Sender<ToSession> {
    let (tx, rx) = std::sync::mpsc::channel::<ToSession>();
    std::thread::spawn(move || {
        while let Ok(m) = rx.recv() {
            if let Err(e) = write_all_waiting(&mut stream, &m.encode()) {
                log::error!("writing to the session: {e}");
                let _ = stream.shutdown(std::net::Shutdown::Both);
                break;
            }
        }
    });
    tx
}

/// Writes all of `data`, waiting while the socket is full. The descriptor
/// shares its non-blocking flag with the one the event loop reads, and a
/// picture can be larger than the socket buffer.
fn write_all_waiting(stream: &mut UnixStream, mut data: &[u8]) -> std::io::Result<()> {
    while !data.is_empty() {
        match stream.write(data) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                let mut p = libc::pollfd { fd: stream.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                if unsafe { libc::poll(&mut p, 1, -1) } < 0 {
                    let e = std::io::Error::last_os_error();
                    if e.kind() != std::io::ErrorKind::Interrupted {
                        return Err(e);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The state with the globals the clients see.
fn new_state(
    loop_handle: LoopHandle<'static, State>,
    dh: DisplayHandle,
    gpu: Option<gpu::Gpu>,
    bus: carbus::Publisher,
    to_session: std::sync::mpsc::Sender<ToSession>,
    opts: &Options,
    socket_name: String,
) -> Result<State> {
    let mut seat_state = SeatState::new();
    let mut seat = seat_state.new_wl_seat(&dh, "car");
    seat.add_keyboard(Default::default(), 400, 40)?;
    seat.add_touch();
    let mut dmabuf_state = DmabufState::new();
    let dmabuf_global = match &gpu {
        Some(g) => {
            let feedback = DmabufFeedbackBuilder::new(g.node.dev_id(), g.formats.iter().copied()).build()?;
            Some(dmabuf_state.create_global_with_default_feedback::<State>(&dh, &feedback))
        }
        None => None,
    };

    Ok(State {
        start: std::time::Instant::now(),
        loop_handle,
        display: dh.clone(),
        socket_name,
        space: Space::default(),
        hidden: Vec::new(),
        map: map::Map::default(),
        popups: PopupManager::default(),
        compositor_state: CompositorState::new::<State>(&dh),
        xdg_shell_state: XdgShellState::new::<State>(&dh),
        xdg_decoration_state: XdgDecorationState::new::<State>(&dh),
        layer_shell_state: WlrLayerShellState::new::<State>(&dh),
        shm_state: ShmState::new::<State>(&dh, vec![]),
        dmabuf_state,
        dmabuf_global,
        output_manager_state: OutputManagerState::new_with_xdg_output::<State>(&dh),
        fractional_scale_state: FractionalScaleManagerState::new::<State>(&dh),
        viewporter_state: ViewporterState::new::<State>(&dh),
        scale_option: opts.scale,
        #[cfg(feature = "tuxling")]
        back_navigation_state: backnav::BackNavigationState::new(&dh),
        seat_state,
        seat,
        output: None,
        render: render::Renderer::new(gpu)?,
        clock: None,
        frame_scheduled: false,
        shell: shell::Shell::new(opts.shell.clone()),
        touch_slots: Vec::new(),
        bus,
        to_session,
    })
}

fn main() -> Result<()> {
    linauto_capture::logtee::init("info");
    linauto_capture::logtee::history_from_env("compositor");
    log::info!("linauto-compositor {} started", linauto_capture::version());
    let opts = parse_args()?;
    let fd: i32 = std::env::var(linauto_ipc::FD_ENV)
        .context("LINAUTO_IPC_FD not set; the compositor is started by linauto-session")?
        .parse()?;
    // SAFETY: the session passes us this descriptor and nothing else owns it.
    let ipc = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
    // Clients do not inherit the session socket.
    // SAFETY: plain fcntl on a descriptor owned here.
    unsafe { libc::fcntl(ipc.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    ipc.set_nonblocking(true)?;

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    let display: Display<State> = Display::new()?;
    let dh = display.handle();

    let socket = match &opts.socket {
        Some(n) => ListeningSocketSource::with_name(n)?,
        None => (0..32)
            .find_map(|i| ListeningSocketSource::with_name(&format!("linauto-{i}")).ok())
            .context("no free Wayland socket name")?,
    };
    let socket_name = socket.socket_name().to_string_lossy().into_owned();
    log::info!("Wayland socket {socket_name}");
    event_loop.handle().insert_source(socket, |client, _, state| {
        let data = Arc::new(ClientState::for_stream(&client));
        if let Err(e) = state.display.insert_client(client, data) {
            log::warn!("adding client: {e}");
        }
    })
    .map_err(|e| e.error)?;
    event_loop.handle().insert_source(Generic::new(display, Interest::READ, CMode::Level), |_, display, state| {
        // SAFETY: the display is not dropped while the source exists.
        unsafe {
            display.get_mut().dispatch_clients(state).unwrap();
        }
        Ok(PostAction::Continue)
    })
    .map_err(|e| e.error)?;

    let (bus, bus_rx) = carbus::start();
    event_loop.handle().insert_source(bus_rx, |ev, _, state| {
        if let smithay::reexports::calloop::channel::Event::Msg(cmd) = ev {
            match cmd {
                carbus::Command::ShowHome => {
                    log::debug!("home requested");
                    state.show_home()
                }
                carbus::Command::Back => input::back(state),
                carbus::Command::Activate(app, reply) => {
                    let ok = state.activate_app(&app);
                    let _ = reply.send(ok);
                }
                carbus::Command::ShowMap(shown) => state.show_map(shown),
                carbus::Command::MapConnection(reply) => {
                    let fd = state.map_connection().inspect_err(|e| log::error!("connection for the map: {e:#}")).ok();
                    let _ = reply.send(fd);
                }
                carbus::Command::Diagnostics(reply) => {
                    let _ = reply.send(state.render.details());
                }
            }
        }
    })
    .map_err(|e| e.error)?;

    let gpu = match opts.renderer {
        RendererChoice::Pixman => None,
        choice => match gpu::Gpu::open(opts.render_node.as_deref()) {
            Ok(g) => Some(g),
            Err(e) if choice == RendererChoice::Auto => {
                log::info!("no GPU rendering ({e:#}), rendering with Pixman");
                None
            }
            Err(e) => return Err(e),
        },
    };
    let mut st = new_state(event_loop.handle(), dh, gpu, bus, session_writer(ipc.try_clone()?), &opts, socket_name)?;

    let signal = event_loop.get_signal();
    let mut decoder = Decoder::<ToCompositor>::default();
    let mut ipc_read = ipc;
    event_loop.handle().insert_source(
        Generic::new(ipc_read.try_clone()?, Interest::READ, CMode::Level),
        move |_, _, state| {
            let mut buf = [0u8; 64 * 1024];
            loop {
                match ipc_read.read(&mut buf) {
                    Ok(0) => {
                        log::info!("session closed the connection");
                        return Ok(PostAction::Remove).inspect(|_| quit(state, &signal));
                    }
                    Ok(n) => decoder.push(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => {
                        log::error!("reading from session: {e}");
                        quit(state, &signal);
                        return Ok(PostAction::Remove);
                    }
                }
            }
            loop {
                match decoder.next() {
                    Ok(Some(m)) => handle_command(state, m),
                    Ok(None) => break,
                    Err(e) => {
                        log::error!("invalid message from session: {e}");
                        quit(state, &signal);
                        return Ok(PostAction::Remove);
                    }
                }
            }
            Ok(PostAction::Continue)
        },
    )
    .map_err(|e| e.error)?;

    event_loop.run(None, &mut st, |state| {
        state.space.refresh();
        state.popups.cleanup();
        let _ = state.display.flush_clients();
    })?;

    shell::stop(&mut st);
    st.render.summary();
    log::info!("{} pictures encoded, {} of them from client buffers", st.render.pictures, st.render.direct_pictures);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn density_scale() {
        assert_eq!(super::scale_for_density(140), 1.0);
        assert_eq!(super::scale_for_density(160), 1.0);
        assert_eq!(super::scale_for_density(213), 1.25);
        assert_eq!(super::scale_for_density(240), 1.5);
        assert_eq!(super::scale_for_density(320), 2.0);
    }
}

/// Tolerance of the picture clock against the time of the previous frame.
const CLOCK_SLACK: Duration = Duration::from_millis(2);

/// A deadline missed by more than this was missed because of a picture.
const LATE: Duration = Duration::from_millis(3);
/// Time for the clients then, with the fences of their buffers.
const BREATH: Duration = Duration::from_millis(5);

/// Starts the picture clock unless it runs. The period follows the
/// pace of the pictures ([`pace::Pace`]) and counts from the previous
/// deadline, so that the time a picture takes does not lower the rate; after
/// an overrun the next picture is due shortly, without catching up on the
/// missed ones. A commit may produce a frame between two deadlines
/// (State::schedule_frame); the clock then goes on from that one. What
/// clients drew until the deadline is taken in first. The clock ends while no
/// pictures are wanted.
fn start_clock(state: &mut State) {
    if state.clock.is_some() {
        return;
    }
    let token = state.loop_handle.insert_source(Timer::immediate(), |deadline, _, state| {
        if !state.render.running {
            state.clock = None;
            return TimeoutAction::Drop;
        }
        let period = state.render.period();
        let since = state.render.since_last_frame();
        let now = std::time::Instant::now();
        // Making the last picture took too long: what clients drew in the
        // meantime comes first, or this picture shows the old state again.
        if now > deadline + LATE {
            return TimeoutAction::ToInstant(now + BREATH);
        }
        if since.saturating_add(CLOCK_SLACK) < period {
            return TimeoutAction::ToInstant(now + period - since);
        }
        state.queue_frame();
        TimeoutAction::ToInstant(deadline + period)
    });
    match token {
        Ok(t) => state.clock = Some(t),
        Err(e) => log::error!("picture clock: {}", e.error),
    }
}

fn quit(_state: &mut State, signal: &LoopSignal) {
    signal.stop();
}

/// Output scale for a display density: 160 dpi is scale 1 (the Android
/// baseline density), in steps of a quarter, at least 1.
fn scale_for_density(density: u32) -> f64 {
    ((density as f64 / 160.0) * 4.0).round().max(4.0) / 4.0
}

fn handle_command(state: &mut State, m: ToCompositor) {
    match m {
        ToCompositor::Configure { width, height, margin_w, margin_h, fps, density, encoder, converter } => {
            let scale = state.scale_option.unwrap_or_else(|| scale_for_density(density));
            let g = render::Geometry { width, height, margin_w, margin_h, fps: fps.max(1), scale };
            let configured = state.render.configure(g.clone(), &encoder, &converter);
            state.check_dmabuf_global();
            if let Err(e) = configured {
                log::error!("configure: {e:#}");
                return;
            }
            let (cw, ch) = g.content();
            let mode = Mode { size: (cw as i32, ch as i32).into(), refresh: (fps * 1000) as i32 };
            let output = match state.output.clone() {
                Some(o) => o,
                None => {
                    // Physical size from the density reported by the car.
                    let mm = |px: u32| (px as f64 * 25.4 / density.max(1) as f64) as i32;
                    let o = Output::new(
                        "car".into(),
                        PhysicalProperties { size: (mm(cw), mm(ch)).into(), subpixel: Subpixel::Unknown, make: "linauto".into(), model: "car display".into() },
                    );
                    o.create_global::<State>(&state.display);
                    state.space.map_output(&o, (0, 0));
                    state.output = Some(o.clone());
                    o
                }
            };
            output.change_current_state(Some(mode), Some(Transform::Normal), Some(Scale::Fractional(scale)), Some((0, 0).into()));
            log::info!("output scale {scale}");
            output.set_preferred(mode);
            let (ox, oy) = g.offset();
            let logical = |px: u32| (px as f64 / scale).round() as i32;
            state.bus.margins((logical(oy), logical(width - cw - ox), logical(height - ch - oy), logical(ox)));
            smithay::desktop::layer_map_for_output(&output).arrange();
            state.arrange_windows();
            shell::car_connected(state);
        }
        ToCompositor::Start => {
            state.render.running = true;
            state.render.keyframe = true;
            start_clock(state);
        }
        ToCompositor::Release => {
            log::info!("car gone: encoder released, clients stay");
            state.render.release();
            shell::car_released(state);
        }
        ToCompositor::Stop => state.render.running = false,
        ToCompositor::Credit(n) => {
            state.render.credit += n;
            // Use the credit right away if the frame period has passed.
            if state.render.since_last_frame() >= state.render.period() {
                state.produce_frame();
            }
        }
        ToCompositor::SetCredit(n) => {
            state.render.credit = n;
            if n > 0 && state.render.since_last_frame() >= state.render.period() {
                state.produce_frame();
            }
        }
        ToCompositor::Keyframe => state.render.keyframe = true,
        ToCompositor::Touch { action, id, x, y } => {
            if action == linauto_ipc::TouchAction::Down {
                state.render.input();
            }
            input::touch(state, action, id, x, y)
        }
        ToCompositor::Key { code, down } => {
            if down {
                state.render.input();
            }
            input::key(state, code, down)
        }
        ToCompositor::Relative { code, delta } => input::relative(state, code, delta),
    }
}

#[cfg(test)]
mod ipc_tests {
    use super::*;

    /// A picture larger than the socket buffer reaches a reader that starts
    /// late, through a non-blocking socket.
    #[test]
    fn large_picture_through_a_full_socket() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let tx = session_writer(ours.try_clone().unwrap());
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7) as u8).collect();
        tx.send(ToSession::Picture { timestamp_us: 1, keyframe: true, data: data.clone() }).unwrap();
        tx.send(ToSession::Picture { timestamp_us: 2, keyframe: false, data: vec![1, 2, 3] }).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let mut dec = Decoder::<ToSession>::default();
        let mut got = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        theirs.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        while got.len() < 2 {
            let n = theirs.read(&mut buf).unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
            while let Some(m) = dec.next().unwrap() {
                got.push(m);
            }
        }
        match &got[0] {
            ToSession::Picture { timestamp_us: 1, data: d, .. } => assert!(d == &data),
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(&got[1], ToSession::Picture { timestamp_us: 2, .. }));
        drop(ours);
    }
}
