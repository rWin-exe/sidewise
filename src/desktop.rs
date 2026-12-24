//! Chooses between the two window systems of the desktops of Linux and FreeBSD.
//!
//! Through Wayland the window library can't take dropped files, but it can
//! through X11, which Wayland desktops offer as well. Only on enlarged screens
//! would everything look blurred that way, so there the window stays with Wayland.
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use winit::raw_window_handle::RawWindowHandle;

#[derive(Default)]
struct Screens {
    largest_scale: i32,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Screens {
    fn event(_: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e
            && interface == "wl_output"
            && version >= 2
        {
            r.bind::<wl_output::WlOutput, _, _>(name, 2, q, ());
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Screens {
    fn event(s: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = e {
            s.largest_scale = s.largest_scale.max(factor);
        }
    }
}

fn largest_scale() -> Option<i32> {
    let c = Connection::connect_to_env().ok()?;
    let mut queue = c.new_event_queue();
    let _all = c.display().get_registry(&queue.handle(), ());
    let mut s = Screens::default();
    // The first answer lists the screens, the second one describes them.
    for _ in 0..2 {
        queue.roundtrip(&mut s).ok()?;
    }
    Some(s.largest_scale)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum System {
    /// Whatever the window library picks: there is only one.
    Only,
    X11,
    Wayland,
}

pub fn choose() -> System {
    let set = |v: &str| std::env::var_os(v).is_some_and(|v| !v.is_empty());
    match (set("WAYLAND_DISPLAY"), set("DISPLAY")) {
        (true, true) if largest_scale() == Some(1) => System::X11,
        (true, _) => System::Wayland,
        _ => System::Only,
    }
}

/// Tells the desktop that nobody asked for this window just now, so that it
/// doesn't take the keyboard away from what the person is doing.
pub fn stay_behind(window: RawWindowHandle) -> Option<()> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let id = match window {
        RawWindowHandle::Xlib(w) => w.window as u32,
        RawWindowHandle::Xcb(w) => w.window.get(),
        _ => return None,
    };
    let (c, _) = x11rb::connect(None).ok()?;
    let time = c.intern_atom(false, b"_NET_WM_USER_TIME").ok()?.reply().ok()?.atom;
    let sent = c.change_property32(PropMode::REPLACE, id, time, AtomEnum::CARDINAL, &[0]).ok()?;
    sent.check().ok()
}
