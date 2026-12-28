//! A transparent layer anchors input to one output. Only the sprite accepts clicks.
//! Other outputs are mapped only as the sprite reaches them.
use super::*;

pub(super) struct Scene {
    pub compositor: wl_compositor::WlCompositor,
    pub sub: wl_subcompositor::WlSubcompositor,
    pub shm: wl_shm::WlShm,
    pub shell: shell::ZwlrLayerShellV1,
    pub viewporter: Option<wp_viewporter::WpViewporter>,
    pub buffers: Vec<wl_buffer::WlBuffer>,
}

pub(super) struct View {
    layer: layer::ZwlrLayerSurfaceV1,
    surface: wl_surface::WlSurface,
    viewport: Option<wp_viewport::WpViewport>,
    sprite: wl_surface::WlSurface,
    crop: Option<wp_viewport::WpViewport>,
    sprite_pos: wl_subsurface::WlSubsurface,
    popup: wl_surface::WlSurface,
    child: wl_subsurface::WlSubsurface,
    backing: Option<wl_buffer::WlBuffer>,
    previous: Option<wl_buffer::WlBuffer>,
    last: String,
    drawn: Option<(i32, i32, seam::Part, usize, bool)>,
    pub extent: (i32, i32),
}

impl View {
    pub fn new(scene: &Scene, slot: usize, state: &mut State, q: &QueueHandle<State>) -> Self {
        let surface = scene.compositor.create_surface(q, slot);
        let layer = scene.shell.get_layer_surface(
            &surface,
            state.layout.output(slot),
            shell::Layer::Overlay,
            "furros-companion".into(),
            q,
            slot,
        );
        layer.set_anchor(
            layer::Anchor::Bottom | layer::Anchor::Left | layer::Anchor::Right | layer::Anchor::Top,
        );
        layer.set_size(0, 0);
        let viewport = scene
            .viewporter
            .as_ref()
            .map(|manager| manager.get_viewport(&surface, q, ()));
        let sprite = scene.compositor.create_surface(q, ());
        let crop = scene
            .viewporter
            .as_ref()
            .map(|manager| manager.get_viewport(&sprite, q, ()));
        let sprite_pos = scene.sub.get_subsurface(&sprite, &surface, q, ());
        let popup = scene.compositor.create_surface(q, ());
        let region = scene.compositor.create_region(q, ());
        surface.set_input_region(Some(&region));
        popup.set_input_region(Some(&region));
        sprite.set_input_region(Some(&region));
        region.destroy();
        let child = scene.sub.get_subsurface(&popup, &surface, q, ());
        state.sizes[slot] = (0, 0);
        surface.commit();
        Self {
            layer,
            surface,
            viewport,
            sprite,
            crop,
            sprite_pos,
            popup,
            child,
            backing: None,
            previous: None,
            last: String::new(),
            drawn: None,
            extent: (0, 0),
        }
    }

    pub fn hide(&mut self, scene: &Scene, q: &QueueHandle<State>) {
        if self.drawn.is_none() {
            return;
        }
        // Keep the grab's parent mapped until button release. Unmapping the
        // parent now would drop pointer events from the original output.
        let empty = scene.compositor.create_region(q, ());
        self.surface.set_input_region(Some(&empty));
        empty.destroy();
        for part in [&self.sprite, &self.popup] {
            part.attach(None, 0, 0);
            part.commit();
        }
        self.surface.commit();
        if let Some(old) = self.previous.take() {
            old.destroy();
        }
        self.drawn = None;
        self.last.clear();
    }

    pub fn draw(
        &mut self,
        scene: &Scene,
        q: &QueueHandle<State>,
        (width, height): (i32, i32),
        part: seam::Part,
        frame: &SpriteFrame<'_>,
    ) -> Result<()> {
        use dialog::{H, W};
        let primary = frame.active == part.slot;
        let size = frame.size;
        let i = frame.index;
        let (x, top) = part.at;
        let key = (width, height, part, i, primary);
        let text = if primary { frame.text } else { "" };
        if self.drawn == Some(key) && text == self.last {
            return Ok(());
        }
        self.drawn = Some(key);
        let Self {
            surface,
            viewport,
            sprite,
            crop,
            sprite_pos,
            popup,
            child,
            backing,
            previous,
            last,
            extent,
            ..
        } = self;
        let Scene {
            compositor, shm, ..
        } = scene;
        if *extent != (width, height) {
            *extent = (width, height);
            let (w, h) = if let Some(v) = viewport.as_ref() {
                v.set_destination(extent.0, extent.1);
                (1, 1)
            } else {
                *extent
            };
            let bytes = w
                .checked_mul(h)
                .and_then(|n| n.checked_mul(4))
                .filter(|n| *n > 0 && *n <= 256 * 1024 * 1024)
                .ok_or("invalid output size")?;
            let blank = fs::File::from(rustix::fs::memfd_create(
                "furros-layer",
                rustix::fs::MemfdFlags::CLOEXEC,
            )?);
            blank.set_len(bytes as u64)?;
            let pool = shm.create_pool(blank.as_fd(), bytes, q, ());
            let buf = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, q, ());
            pool.destroy();
            surface.attach(Some(&buf), 0, 0);
            surface.damage(0, 0, extent.0, extent.1);
            if let Some(old) = backing.replace(buf) {
                old.destroy();
            }
        }
        let hit = compositor.create_region(q, ());
        if primary {
            hit.add(x, top, part.extent.0, part.extent.1);
        }
        surface.set_input_region(Some(&hit));
        hit.destroy();
        if let Some(viewport) = crop {
            viewport.set_source(
                part.source.0 as f64,
                part.source.1 as f64,
                part.extent.0 as f64,
                part.extent.1 as f64,
            );
        }
        sprite_pos.set_position(x, top);

        if !text.is_empty() {
            let (left, top) = dialog::position(size, width, height, x, top);
            child.set_position(left, top);
        }
        if text != last.as_str() {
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
                let pool = shm.create_pool(data.as_fd(), W * H * 4, q, ());
                let buf = pool.create_buffer(0, W, H, W * 4, wl_shm::Format::Argb8888, q, ());
                pool.destroy();
                popup.attach(Some(&buf), 0, 0);
                *previous = Some(buf);
            }
            popup.damage(0, 0, W, H);
            popup.commit();
            *last = text.into();
        }
        sprite.attach(Some(&scene.buffers[i]), 0, 0);
        sprite.damage(0, 0, size, size);
        sprite.commit();
        surface.commit();
        Ok(())
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.child.destroy();
        self.sprite_pos.destroy();
        self.popup.destroy();
        if let Some(crop) = &self.crop {
            crop.destroy();
        }
        self.sprite.destroy();
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.layer.destroy();
        self.surface.destroy();
        for buffer in [self.backing.take(), self.previous.take()]
            .into_iter()
            .flatten()
        {
            buffer.destroy();
        }
    }
}
