use super::*;
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, Event},
    wrapper::ConnectionExt as _,
};
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Area {
    fn floor(self) -> i32 {
        self.y + self.h
    }
    fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0 && h > 0).then_some(Self { x, y, w, h })
    }
}
fn workarea(c: &impl Connection, root: Window) -> Result<Area> {
    let geo = c.get_geometry(root)?.reply()?;
    let full = Area {
        x: 0,
        y: 0,
        w: geo.width.into(),
        h: geo.height.into(),
    };
    let get = |name: &[u8], offset, count| -> Result<Vec<u32>> {
        let atom = c.intern_atom(true, name)?.reply()?.atom;
        if atom == 0 {
            return Ok(vec![]);
        }
        let reply = c
            .get_property(false, root, atom, AtomEnum::CARDINAL, offset, count)?
            .reply()?;
        Ok(reply.value32().into_iter().flatten().collect())
    };
    let desktop = get(b"_NET_CURRENT_DESKTOP", 0, 1)?
        .first()
        .copied()
        .unwrap_or(0);
    let bounds = get(b"_NET_WORKAREA", desktop.saturating_mul(4), 4)?;
    let usable = match bounds.as_slice() {
        &[x, y, w, h] if w <= 65535 && h <= 65535 => {
            let rect = Area {
                x: x as i32,
                y: y as i32,
                w: w as i32,
                h: h as i32,
            };
            if rect.x.unsigned_abs() <= 65535 && rect.y.unsigned_abs() <= 65535 {
                full.intersect(rect).unwrap_or(full)
            } else {
                full
            }
        }
        _ => full,
    };
    if let Ok(cookie) = x11rb::protocol::randr::get_monitors(c, root, true) {
        if let Ok(reply) = cookie.reply() {
            if let Some(m) = reply
                .monitors
                .iter()
                .find(|m| m.primary)
                .or(reply.monitors.first())
            {
                let monitor = Area {
                    x: m.x.into(),
                    y: m.y.into(),
                    w: m.width.into(),
                    h: m.height.into(),
                };
                if let Some(visible) = full.intersect(monitor) {
                    // Workarea may lag behind the new monitor layout.
                    return Ok(visible.intersect(usable).unwrap_or(visible));
                }
            }
        }
    }
    Ok(usable)
}
#[test]
fn negative_monitor_and_panel() {
    let area = Area {
        x: -1080,
        y: 32,
        w: 3000,
        h: 1888,
    };
    let left = Area {
        x: -1080,
        y: 0,
        w: 1080,
        h: 1920,
    };
    assert_eq!(
        area.intersect(left),
        Some(Area {
            x: -1080,
            y: 32,
            w: 1080,
            h: 1888
        })
    );
    assert!(area.intersect(Area { x: 2000, ..left }).is_none());
}
pub(super) fn show(socket: &UnixDatagram, m: &mut super::Motion, frames: &[Vec<u8>]) -> Result<()> {
    let (c, index) = x11rb::connect(None)?;
    let screen = &c.setup().roots[index];
    let visual = screen
        .allowed_depths
        .iter()
        .filter(|d| d.depth == 32)
        .flat_map(|d| &d.visuals)
        .find(|v| v.class == VisualClass::TRUE_COLOR)
        .ok_or("X11 ARGB")?;
    let cmap = c.generate_id()?;
    let win = c.generate_id()?;
    let gc = c.generate_id()?;
    c.create_colormap(ColormapAlloc::NONE, cmap, screen.root, visual.visual_id)?;
    let size = m.size as u16;
    let opts = CreateWindowAux::new()
        .background_pixel(0)
        .border_pixel(0)
        .colormap(cmap)
        .override_redirect(1)
        .event_mask(
            EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW
                | EventMask::EXPOSURE,
        );
    c.create_window(
        32,
        win,
        screen.root,
        0,
        0,
        size,
        size,
        0,
        WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &opts,
    )?
    .check()?;
    c.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"FurrOS Companion",
    )?;
    c.create_gc(gc, win, &CreateGCAux::new())?;
    c.map_window(win)?;
    use dialog::{H, W};
    let popup = c.generate_id()?;
    c.create_window(
        32,
        popup,
        screen.root,
        0,
        0,
        W as _,
        H as _,
        0,
        WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(cmap)
            .override_redirect(1),
    )?
    .check()?;
    let mut drawn = None;
    let mut last = String::new();
    c.change_window_attributes(
        screen.root,
        &ChangeWindowAttributesAux::new()
            .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
    )?;
    use x11rb::protocol::randr::{select_input, NotifyMask};
    if let Ok(cookie) = select_input(
        &c,
        screen.root,
        NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE | NotifyMask::OUTPUT_CHANGE,
    ) {
        let _ = cookie.check();
    }
    let properties = [
        c.intern_atom(false, b"_NET_CURRENT_DESKTOP")?.reply()?.atom,
        c.intern_atom(false, b"_NET_WORKAREA")?.reply()?.atom,
    ];
    let mut area = workarea(&c, screen.root)?;
    let mut checked = Instant::now();
    while !m.stop && !stopped(socket, m) {
        let mut layout_changed = checked.elapsed() >= Duration::from_secs(5);
        while let Some(e) = c.poll_for_event()? {
            match e {
                Event::ButtonPress(e) if e.detail == 3 => m.stop = true,
                Event::ButtonPress(e) if e.detail == 1 => {
                    m.press(e.event_x.into(), e.event_y.into())
                }
                Event::Expose(_) => drawn = None,
                Event::RandrScreenChangeNotify(_)
                | Event::RandrNotify(_)
                | Event::ConfigureNotify(_) => layout_changed = true,
                Event::PropertyNotify(e) if properties.contains(&e.atom) => layout_changed = true,
                Event::LeaveNotify(_) => m.leave(),
                Event::MotionNotify(e) => m.pointer(
                    e.root_x as f32 - area.x as f32,
                    e.root_y as f32 - (area.y + area.h - m.size) as f32,
                ),
                Event::ButtonRelease(e) if e.detail == 1 => {
                    m.pointer(
                        e.root_x as f32 - area.x as f32,
                        e.root_y as f32 - (area.y + area.h - m.size) as f32,
                    );
                    m.release();
                }
                Event::Error(e) => return Err(format!("{e:?}").into()),
                _ => {}
            }
        }
        if layout_changed {
            let next = workarea(&c, screen.root)?;
            m.rebase_grab(next.x - area.x, next.floor() - area.floor());
            area = next;
            checked = Instant::now();
        }
        let (x, y, i) = m.bounded_step(area.w, area.h);
        let key = (area, x, y, i);
        if drawn == Some(key) && m.text() == last {
            std::thread::sleep(m.delay());
            continue;
        }
        drawn = Some(key);
        c.configure_window(
            win,
            &ConfigureWindowAux::new()
                .x(area.x + x)
                .y(area.y + (area.h - m.size - y).max(0))
                .stack_mode(StackMode::ABOVE),
        )?;
        c.put_image(
            ImageFormat::Z_PIXMAP,
            win,
            gc,
            size,
            size,
            0,
            0,
            0,
            32,
            &frames[i],
        )?;
        let text = m.text();
        if !text.is_empty() {
            let (left, top) = dialog::position(m.size, area.w, area.h, x, area.h - m.size - y);
            c.configure_window(
                popup,
                &ConfigureWindowAux::new()
                    .x(area.x + left)
                    .y(area.y + top)
                    .stack_mode(StackMode::ABOVE),
            )?;
        }
        if text != last {
            if text.is_empty() {
                c.unmap_window(popup)?;
            } else {
                let pix = c.generate_id()?;
                c.create_pixmap(32, pix, popup, W as _, H as _)?;
                c.put_image(
                    ImageFormat::Z_PIXMAP,
                    pix,
                    gc,
                    W as _,
                    H as _,
                    0,
                    0,
                    0,
                    32,
                    &dialog::bubble(text),
                )?;
                c.change_window_attributes(
                    popup,
                    &ChangeWindowAttributesAux::new().background_pixmap(pix),
                )?;
                c.free_pixmap(pix)?;
                c.clear_area(false, popup, 0, 0, 0, 0)?;
                c.map_window(popup)?;
            }
            last = text.into();
        }
        c.flush()?;
        std::thread::sleep(m.delay());
    }
    Ok(())
}
