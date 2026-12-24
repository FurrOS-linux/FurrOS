use super::*;
use std::os::fd::AsFd;
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer, wl_compositor, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool,
        wl_subcompositor, wl_subsurface, wl_surface,
    },
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};
delegate_noop!(State:ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(State:ignore wl_subsurface::WlSubsurface);
delegate_noop!(State:ignore wl_region::WlRegion);
enum Input {
    Press(f32, f32),
    Move(f32, f32),
    Release,
}
#[derive(Default)]
struct State {
    width: i32,
    closed: bool,
    position: (f32, f32),
    events: Vec<Input>,
    pointer: Option<wl_pointer::WlPointer>,
}
delegate_noop!(State:ignore wl_compositor::WlCompositor);
delegate_noop!(State:ignore wl_surface::WlSurface);
delegate_noop!(State:ignore wl_shm::WlShm);
delegate_noop!(State:ignore wl_shm_pool::WlShmPool);
delegate_noop!(State:ignore wl_buffer::WlBuffer);
delegate_noop!(State:ignore shell::ZwlrLayerShellV1);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        s: &mut Self,
        l: &layer::ZwlrLayerSurfaceV1,
        e: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            layer::Event::Configure { serial, width, .. } => {
                l.ack_configure(serial);
                if s.width == 0 {
                    s.width = width as i32
                }
            }
            layer::Event::Closed => s.closed = true,
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            if c.contains(wl_seat::Capability::Pointer) && s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(q, ()));
            }
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                s.position = (surface_x as f32, surface_y as f32);
                if matches!(s.events.last(), Some(Input::Move(..))) {
                    s.events.pop();
                }
                s.events.push(Input::Move(s.position.0, s.position.1));
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } => {
                if state == wl_pointer::ButtonState::Pressed {
                    if button == 273 {
                        s.closed = true
                    } else if button == 272 {
                        s.events.push(Input::Press(s.position.0, s.position.1))
                    }
                } else if button == 272 {
                    s.events.push(Input::Release)
                }
            }
            _ => {}
        }
    }
}
pub(super) fn show(socket: &UnixDatagram, m: &mut Motion, frames: &[Vec<u8>]) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let mut state = State::default();
    let compositor: wl_compositor::WlCompositor = globals.bind(&q, 1..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(&q, 1..=1, ())?;
    let _seat: wl_seat::WlSeat = globals.bind(&q, 1..=5, ())?;
    let shell: shell::ZwlrLayerShellV1 = globals
        .bind(&q, 1..=3, ())
        .map_err(|_| tr("Для чибиков нужен Wayland с layer-shell или X11."))?;
    let surface = compositor.create_surface(&q, ());
    let l = shell.get_layer_surface(
        &surface,
        None,
        shell::Layer::Overlay,
        "furros-companion".into(),
        &q,
        (),
    );
    let anchor = layer::Anchor::Bottom | layer::Anchor::Left;
    // Measure the usable output with an unmapped surface, then map only a sprite-sized window.
    l.set_anchor(anchor | layer::Anchor::Right);
    l.set_size(0, m.size as u32);
    surface.commit();
    while state.width == 0 && !state.closed {
        queue.blocking_dispatch(&mut state)?;
    }
    l.set_anchor(anchor);
    l.set_size(m.size as u32, m.size as u32);
    let mut file = fs::File::from(rustix::fs::memfd_create(
        "furros-companion",
        rustix::fs::MemfdFlags::CLOEXEC,
    )?);
    for frame in frames {
        file.write_all(frame)?;
    }
    let len = m.size * m.size * 4;
    let pool = shm.create_pool(file.as_fd(), len * frames.len() as i32, &q, ());
    let buffers: Vec<_> = (0..frames.len())
        .map(|i| {
            pool.create_buffer(
                i as i32 * len,
                m.size,
                m.size,
                m.size * 4,
                wl_shm::Format::Argb8888,
                &q,
                (),
            )
        })
        .collect();
    use dialog::{H, W};
    let sub: wl_subcompositor::WlSubcompositor = globals.bind(&q, 1..=1, ())?;
    let popup = compositor.create_surface(&q, ());
    let region = compositor.create_region(&q, ());
    popup.set_input_region(Some(&region));
    region.destroy();
    let child = sub.get_subsurface(&popup, &surface, &q, ());
    let mut last = String::new();
    let mut previous: Option<wl_buffer::WlBuffer> = None;
    while !state.closed && !stopped(socket) {
        for event in state.events.drain(..) {
            match event {
                Input::Press(x, y) => m.press(x, y),
                Input::Move(x, y) => m.motion(x, y),
                Input::Release => m.release(),
            }
        }
        let (x, y, i) = m.step(state.width);
        l.set_margin(0, 0, y + 6, x);
        let text = m.talk.text();
        if !text.is_empty() {
            child.set_position(
                ((m.size - W) / 2).clamp(-x, (state.width - W - x).max(-x)),
                -H - 4,
            );
        }
        if text != last {
            if let Some(b) = previous.take() {
                b.destroy()
            }
            if text.is_empty() {
                popup.attach(None, 0, 0)
            } else {
                let mut data = fs::File::from(rustix::fs::memfd_create(
                    "furros-dialog",
                    rustix::fs::MemfdFlags::CLOEXEC,
                )?);
                data.write_all(&dialog::bubble(text))?;
                let pool = shm.create_pool(data.as_fd(), W * H * 4, &q, ());
                let buf = pool.create_buffer(0, W, H, W * 4, wl_shm::Format::Argb8888, &q, ());
                pool.destroy();
                popup.attach(Some(&buf), 0, 0);
                previous = Some(buf);
            }
            popup.damage(0, 0, W, H);
            popup.commit();
            last = text.into();
        }
        surface.attach(Some(&buffers[i]), 0, 0);
        surface.damage(0, 0, m.size, m.size);
        surface.commit();
        queue.roundtrip(&mut state)?;
        std::thread::sleep(Duration::from_millis(32));
    }
    Ok(())
}
