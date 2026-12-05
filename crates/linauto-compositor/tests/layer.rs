//! Layer surfaces that a client hides and shows again, as Qt does with a
//! layer-shell window: destroy the layer surface, attach no buffer, commit;
//! later a new layer surface on the same wl_surface. The client must stay
//! connected.

use std::io::Read;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use linauto_ipc::ToCompositor;
use wayland_client::protocol::{wl_buffer, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer};

struct Compositor {
    child: Child,
    _ipc: UnixStream,
    dir: std::path::PathBuf,
}

impl Compositor {
    fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("linauto-layer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let fd = theirs.as_raw_fd();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_linauto-compositor"));
        cmd.args(["--renderer", "pixman", "--no-shell", "--socket", "layer-test"])
            .env("XDG_RUNTIME_DIR", &dir)
            .env("LINAUTO_IPC_FD", fd.to_string())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: only fcntl between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                libc::fcntl(fd, libc::F_SETFD, 0);
                Ok(())
            });
        }
        let child = cmd.spawn().unwrap();
        drop(theirs);
        let mut reader = ours.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
        });
        let configure = ToCompositor::Configure {
            width: 800,
            height: 480,
            margin_w: 0,
            margin_h: 0,
            fps: 30,
            density: 160,
            encoder: "software".into(),
            converter: "cpu".into(),
        };
        std::io::Write::write_all(&mut ours, &configure.encode()).unwrap();
        let c = Compositor { child, _ipc: ours, dir };
        let end = Instant::now() + Duration::from_secs(10);
        while !c.dir.join("layer-test").exists() {
            assert!(Instant::now() < end, "no Wayland socket");
            std::thread::sleep(Duration::from_millis(20));
        }
        c
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Default)]
struct App {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    shell: Option<shell::ZwlrLayerShellV1>,
    /// Size of the last configure, after it was acknowledged.
    configured: Option<(u32, u32)>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, .. } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, 4, qh, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
                "zwlr_layer_shell_v1" => s.shell = Some(r.bind(name, 4, qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for App {
    fn event(s: &mut Self, l: &layer::ZwlrLayerSurfaceV1, e: layer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let layer::Event::Configure { serial, width, height } = e {
            l.ack_configure(serial);
            s.configured = Some((width, height));
        }
    }
}

delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
delegate_noop!(App: ignore wl_buffer::WlBuffer);
delegate_noop!(App: ignore shell::ZwlrLayerShellV1);

/// A layer surface anchored left, top and bottom with a fixed width and no
/// height, like the rail of the car user interface; mapped with a buffer of
/// the configured size.
fn map(app: &mut App, q: &mut wayland_client::EventQueue<App>, surface: &wl_surface::WlSurface) -> layer::ZwlrLayerSurfaceV1 {
    let qh = q.handle();
    let l = app.shell.as_ref().unwrap().get_layer_surface(surface, None, shell::Layer::Top, "rail".into(), &qh, ());
    l.set_size(80, 0);
    l.set_anchor(layer::Anchor::Left | layer::Anchor::Top | layer::Anchor::Bottom);
    l.set_exclusive_zone(80);
    app.configured = None;
    surface.commit();
    q.roundtrip(app).expect("initial commit");
    let (w, h) = app.configured.expect("configure");
    assert!(w == 80 && h > 0, "configured {w}x{h}");
    let len = (w * 4 * h) as usize;
    let memfd = rustix_memfd(len);
    let pool = app.shm.as_ref().unwrap().create_pool(memfd.as_fd(), len as i32, &qh, ());
    let buffer = pool.create_buffer(0, w as i32, h as i32, (w * 4) as i32, wl_shm::Format::Xrgb8888, &qh, ());
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    q.roundtrip(app).expect("mapping");
    l
}

fn rustix_memfd(len: usize) -> std::os::fd::OwnedFd {
    // SAFETY: plain memfd_create and ftruncate on the new descriptor.
    unsafe {
        let fd = libc::memfd_create(c"layer-test".as_ptr(), libc::MFD_CLOEXEC);
        assert!(fd >= 0);
        assert_eq!(libc::ftruncate(fd, len as libc::off_t), 0);
        std::os::fd::FromRawFd::from_raw_fd(fd)
    }
}

#[test]
fn hidden_layer_surface_keeps_the_client() {
    let c = Compositor::start();
    let conn = Connection::connect_to_env_with(&c.dir, "layer-test");
    let mut q = conn.new_event_queue();
    let qh = q.handle();
    conn.display().get_registry(&qh, ());
    let mut app = App::default();
    q.roundtrip(&mut app).unwrap();
    assert!(app.shell.is_some(), "no layer shell");
    let surface = app.compositor.as_ref().unwrap().create_surface(&qh, ());
    for round in 0..2 {
        let l = map(&mut app, &mut q, &surface);
        // Hide: the layer surface goes first, then the buffer.
        l.destroy();
        surface.attach(None, 0, 0);
        surface.commit();
        if let Err(e) = q.roundtrip(&mut app) {
            panic!("round {round}: disconnected after hiding the layer surface: {e}; {:?}", conn.protocol_error());
        }
    }
}

trait ConnectTo {
    fn connect_to_env_with(dir: &std::path::Path, name: &str) -> Connection;
}

impl ConnectTo for Connection {
    fn connect_to_env_with(dir: &std::path::Path, name: &str) -> Connection {
        let stream = UnixStream::connect(dir.join(name)).unwrap();
        Connection::from_socket(stream).unwrap()
    }
}
