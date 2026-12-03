//! Test client for kde_back_navigation_v1: maps an empty toplevel, reports
//! that back has an effect, and on the first back event reports that it
//! has none. Prints the events it gets.

use wayland_client::protocol::{wl_compositor, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

#[allow(non_upper_case_globals, non_camel_case_types, unused_imports, clippy::all)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;
    use wayland_protocols::xdg::shell::client::*;
    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols::xdg::shell::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/kde-back-navigation-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/kde-back-navigation-v1.xml");
}
use protocol::{kde_back_navigation_manager_v1 as mgr, kde_back_navigation_v1 as back};

#[derive(Default)]
struct App {
    compositor: Option<wl_compositor::WlCompositor>,
    wm: Option<xdg_wm_base::XdgWmBase>,
    manager: Option<mgr::KdeBackNavigationManagerV1>,
    backs: u32,
    done: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, .. } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, 4, qh, ())),
                "xdg_wm_base" => s.wm = Some(r.bind(name, 1, qh, ())),
                "kde_back_navigation_manager_v1" => s.manager = Some(r.bind(name, 1, qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for App {
    fn event(_: &mut Self, wm: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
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

impl Dispatch<back::KdeBackNavigationV1, ()> for App {
    fn event(s: &mut Self, b: &back::KdeBackNavigationV1, e: back::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let back::Event::Back = e;
        s.backs += 1;
        println!("back event {}", s.backs);
        b.set_state(back::State::Unavailable);
        println!("state unavailable");
    }
}

delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore xdg_toplevel::XdgToplevel);
delegate_noop!(App: ignore mgr::KdeBackNavigationManagerV1);

fn main() {
    let conn = Connection::connect_to_env().expect("wayland");
    let mut q = conn.new_event_queue();
    let qh = q.handle();
    conn.display().get_registry(&qh, ());
    let mut app = App::default();
    q.roundtrip(&mut app).unwrap();
    let Some(manager) = app.manager.clone() else {
        println!("no kde_back_navigation_manager_v1");
        return;
    };
    let surface = app.compositor.as_ref().unwrap().create_surface(&qh, ());
    let xs = app.wm.as_ref().unwrap().get_xdg_surface(&surface, &qh, ());
    let top = xs.get_toplevel(&qh, ());
    top.set_app_id("backnav-test".into());
    let b = manager.get_back_navigation(&top, &qh, ());
    surface.commit();
    q.roundtrip(&mut app).unwrap();
    b.set_state(back::State::Available);
    println!("state available");
    surface.commit();
    while !app.done {
        q.blocking_dispatch(&mut app).unwrap();
        if app.backs >= 1 {
            q.roundtrip(&mut app).unwrap();
        }
    }
}
