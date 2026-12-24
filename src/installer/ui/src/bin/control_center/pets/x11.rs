use super::*;
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, Event},
    wrapper::ConnectionExt as _,
};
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
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON1_MOTION,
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
    let mut last = String::new();
    while !m.stop && !stopped(socket) {
        while let Some(e) = c.poll_for_event()? {
            match e {
                Event::ButtonPress(e) if e.detail == 3 => m.stop = true,
                Event::ButtonPress(e) if e.detail == 1 => {
                    m.press(e.event_x.into(), e.event_y.into())
                }
                Event::MotionNotify(e) => {
                    if m.drag.is_some() {
                        m.motion(
                            e.root_x as f32 - m.x,
                            e.root_y as f32
                                - (screen.height_in_pixels as f32 - m.size as f32 - 48. - m.height),
                        );
                    }
                }
                Event::ButtonRelease(e) if e.detail == 1 => m.release(),
                Event::Error(e) => return Err(format!("{e:?}").into()),
                _ => {}
            }
        }
        let (x, y, i) = m.step(screen.width_in_pixels.into());
        c.configure_window(
            win,
            &ConfigureWindowAux::new()
                .x(x)
                .y(i32::from(screen.height_in_pixels) - m.size - 48 - y)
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
        let text = m.talk.text();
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
                c.configure_window(
                    popup,
                    &ConfigureWindowAux::new()
                        .x((x + (m.size - W) / 2)
                            .clamp(0, (screen.width_in_pixels as i32 - W).max(0)))
                        .y((screen.height_in_pixels as i32 - m.size - 52 - y - H).max(0))
                        .stack_mode(StackMode::ABOVE),
                )?;
                c.clear_area(false, popup, 0, 0, 0, 0)?;
                c.map_window(popup)?;
            }
            last = text.into();
        }
        c.flush()?;
        std::thread::sleep(Duration::from_millis(32));
    }
    Ok(())
}
