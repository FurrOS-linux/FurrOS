use super::*;
#[path = "wayland/layout.rs"]
mod layout;
#[path = "wayland/seam.rs"]
mod seam;
#[path = "wayland/view.rs"]
mod view;
use view::{Scene, View};
struct SpriteFrame<'a> {
    active: usize,
    index: usize,
    size: i32,
    text: &'a str,
}
use wayland_client::Proxy;
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Stop,
    Retry,
    Disconnected,
}

use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
delegate_noop!(State:ignore wp_viewport::WpViewport);
delegate_noop!(State:ignore wp_viewporter::WpViewporter);
use std::os::fd::AsFd;
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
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
    Press(usize, f32, f32),
    Move(usize, f32, f32),
    Release,
    Leave,
    Cancel,
}
#[derive(Default)]
struct State {
    layout: layout::Layout,
    sizes: Vec<(i32, i32)>,
    focus: usize,
    end: Option<End>,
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
        s: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == wl_output::WlOutput::interface().name => {
                s.layout.add(registry, name, version, q);
                s.sizes.resize(s.layout.count(), (0, 0));
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(slot) = s.layout.remove(name) {
                    if s.sizes[slot].0 > 0 && s.end != Some(End::Stop) {
                        s.end = Some(End::Disconnected);
                    }
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<layer::ZwlrLayerSurfaceV1, usize> for State {
    fn event(
        s: &mut Self,
        l: &layer::ZwlrLayerSurfaceV1,
        e: layer::Event,
        slot: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            layer::Event::Configure {
                serial,
                width,
                height,
                ..
            } => {
                l.ack_configure(serial);
                if width > 0 && height > 0 {
                    s.sizes[*slot] = (width as i32, height as i32);
                }
            }
            layer::Event::Closed if s.end.is_none() => s.end = Some(End::Retry),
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
            } else if !c.contains(wl_seat::Capability::Pointer) {
                if let Some(pointer) = s.pointer.take() {
                    if pointer.version() >= 3 {
                        pointer.release();
                    }
                    s.events.push(Input::Cancel);
                }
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
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                s.focus = surface.data::<usize>().copied().unwrap_or(0);
                s.motion(surface_x, surface_y);
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => s.motion(surface_x, surface_y),
            wl_pointer::Event::Leave { .. } => s.events.push(Input::Leave),
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } => {
                if state == wl_pointer::ButtonState::Pressed {
                    if button == 273 {
                        s.end = Some(End::Stop);
                    } else if button == 272 {
                        s.events
                            .push(Input::Press(s.focus, s.position.0, s.position.1))
                    }
                } else if button == 272 {
                    s.events.push(Input::Release)
                }
            }
            _ => {}
        }
    }
}
impl State {
    fn motion(&mut self, x: f64, y: f64) {
        self.position = (x as f32, y as f32);
        if matches!(self.events.last(), Some(Input::Move(..))) {
            self.events.pop();
        }
        self.events
            .push(Input::Move(self.focus, x as f32, y as f32));
    }
}

pub(super) fn show(socket: &UnixDatagram, m: &mut Motion, frames: &[Vec<u8>]) -> Result<()> {
    // A removed output closes its layer. Let the compositor choose a new one
    // without turning a right-click, Stop or a lost grab into a restart.
    let mut last_attempt = Instant::now();
    let mut retries = 0;
    while !stopped(socket, m) {
        let reason = show_layer(socket, m, frames)?;
        if reason == End::Stop {
            break;
        }
        m.cancel_grab();
        if reason == End::Disconnected || last_attempt.elapsed() > Duration::from_secs(5) {
            retries = 0;
        }
        if retries >= 3 {
            return Err("Wayland companion layer repeatedly closed".into());
        }
        last_attempt = Instant::now();
        if reason == End::Retry {
            retries += 1;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn show_layer(socket: &UnixDatagram, m: &mut Motion, frames: &[Vec<u8>]) -> Result<End> {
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
    state.layout = layout::Layout::discover(&globals, &q);
    state.sizes.resize(state.layout.count(), (0, 0));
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
    let scene = Scene {
        compositor,
        shm,
        shell,
        buffers,
        sub: globals.bind(&q, 1..=1, ())?,
        viewporter: globals.bind(&q, 1..=1, ()).ok(),
    };
    let mut views = std::collections::BTreeMap::new();
    let mut active = 0;
    let mut crossing = seam::Crossing::default();
    let activate = |views: &mut std::collections::BTreeMap<usize, View>,
                    target: usize,
                    state: &mut State,
                    queue: &mut wayland_client::EventQueue<State>,
                    m: &mut Motion|
     -> Result<bool> {
        views
            .entry(target)
            .or_insert_with(|| View::new(&scene, target, state, &q));
        let started = Instant::now();
        while state.sizes[target].0 == 0 && state.end.is_none() {
            if stopped(socket, m) {
                return Ok(false);
            }
            if started.elapsed() > Duration::from_secs(2) {
                state.end = Some(End::Retry);
                return Ok(false);
            }
            queue.roundtrip(state)?;
            if state.sizes[target].0 == 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        Ok(state.end.is_none())
    };
    if !activate(&mut views, active, &mut state, &mut queue, m)? {
        return Ok(state.end.unwrap_or(End::Stop));
    }
    while state.end.is_none() && !stopped(socket, m) {
        let old_height = views[&active].extent.1;
        if old_height > 0 && old_height != state.sizes[active].1 {
            m.rebase_grab(0, state.sizes[active].1 - old_height);
        }
        for event in std::mem::take(&mut state.events) {
            match event {
                Input::Press(source, x, y) if source == active => {
                    let floor = state.sizes[active].1 - m.size - 6;
                    let (left, bottom) = m.displayed.unwrap_or_default();
                    crossing = seam::Crossing::default();
                    m.press(x - left as f32, y - (floor - bottom) as f32);
                }
                Input::Move(source, x, y) if m.drag.is_some() || source == active => {
                    let (target, x, y) = if m.drag.is_some() {
                        state.layout.target(source, x, y)
                    } else {
                        (active, x, y)
                    };
                    if target != active {
                        if !activate(&mut views, target, &mut state, &mut queue, m)? {
                            return Ok(state.end.unwrap_or(End::Stop));
                        }
                        active = target;
                        m.cross_output();
                    }
                    let floor = state.sizes[active].1 - m.size - 6;
                    m.pointer(x, y - floor as f32);
                    if let Some(grip) = m.drag {
                        crossing.moved(x, y, grip);
                    }
                }
                Input::Press(..) | Input::Move(..) => {}
                Input::Release => m.release(),
                Input::Leave => m.leave(),
                Input::Cancel => m.cancel_grab(),
            }
        }
        let (width, height) = state.sizes[active];
        let (x, y, index) = m.bounded_step(width, height - 6);
        let at = (x, (height - m.size - 6 - y).max(0));
        let mut pieces = None;
        if scene.viewporter.is_some() {
            if let Some(parts) = crossing.parts(
                &state.layout,
                active,
                at,
                m.size,
                m.drag.is_some(),
                Instant::now(),
            ) {
                for part in &parts {
                    if !activate(&mut views, part.slot, &mut state, &mut queue, m)? {
                        return Ok(state.end.unwrap_or(End::Stop));
                    }
                }
                // Reserved panels can shift the layer without reporting its origin.
                // Keep the normal work-area bounds when that mapping is unknown.
                if parts.iter().all(|p| {
                    state
                        .layout
                        .screen(p.slot)
                        .is_some_and(|(_, extent)| extent == state.sizes[p.slot])
                }) {
                    pieces = Some(parts);
                } else {
                    crossing = seam::Crossing::default();
                }
            }
        }
        if m.drag.is_none() && pieces.is_none() && views.len() > 1 {
            views.retain(|slot, _| {
                if *slot == active {
                    return true;
                }
                state.sizes[*slot] = (0, 0);
                false
            });
        }
        let whole = [seam::Part::whole(active, at, m.size)];
        let parts = pieces.as_deref().unwrap_or(&whole);
        if let Some(part) = parts.iter().find(|p| p.slot == active) {
            m.displayed = Some((
                part.at.0 - part.source.0,
                height - m.size - 6 - (part.at.1 - part.source.1),
            ));
        }
        let frame = SpriteFrame {
            active,
            index,
            size: m.size,
            text: m.text(),
        };
        for (&slot, view) in &mut views {
            if let Some(part) = parts.iter().find(|p| p.slot == slot) {
                view.draw(&scene, &q, state.sizes[slot], *part, &frame)?;
            } else {
                view.hide(&scene, &q);
            }
        }
        queue.roundtrip(&mut state)?;
        std::thread::sleep(m.delay());
    }
    Ok(state.end.unwrap_or(End::Stop))
}
