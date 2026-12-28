//! Wayland motion is relative to the surface that owns the implicit button grab.
//! Convert from that origin on *every* motion, even after moving the sprite.
use super::{wl_output, wl_registry, wl_surface, Connection, Dispatch, QueueHandle, State};
use wayland_client::{delegate_noop, globals::GlobalList, Proxy};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1 as manager, zxdg_output_v1 as xdg,
};

delegate_noop!(State:ignore manager::ZxdgOutputManagerV1);
delegate_noop!(State:ignore wl_output::WlOutput);

#[derive(Clone, Copy, Debug, Default)]
struct Rect {
    position: Option<(i32, i32)>,
    size: Option<(i32, i32)>,
}

impl Rect {
    fn local(self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (left, top) = self.position?;
        let (width, height) = self.size?;
        let x = x - left as f32;
        let y = y - top as f32;
        (x >= 0. && x < width as f32 && y >= 0. && y < height as f32).then_some((x, y))
    }
}

fn route(rects: &[Rect], origin: usize, x: f32, y: f32) -> (usize, f32, f32) {
    let source = rects[origin];
    let Some((left, top)) = source.position.filter(|_| source.size.is_some()) else {
        return (origin, x, y);
    };
    let global = (x + left as f32, y + top as f32);
    // A mirrored output must not steal a grab. Gaps keep the existing edge clamp.
    if source.local(global.0, global.1).is_none() {
        for (slot, &rect) in rects.iter().enumerate() {
            if let Some((u, v)) = rect.local(global.0, global.1) {
                return (slot, u, v);
            }
        }
    }
    (origin, x, y)
}

struct Output {
    name: u32,
    wl: wl_output::WlOutput,
    logical: xdg::ZxdgOutputV1,
}

#[derive(Default)]
pub(super) struct Layout {
    manager: Option<manager::ZxdgOutputManagerV1>,
    outputs: Vec<Option<Output>>,
    rects: Vec<Rect>,
    primary: Option<usize>,
}

impl Layout {
    pub(super) fn discover(globals: &GlobalList, q: &QueueHandle<State>) -> Self {
        // Compositors without logical output geometry keep one default surface.
        let mut layout = Layout {
            manager: globals.bind(q, 1..=3, ()).ok(),
            ..Layout::default()
        };
        for global in globals.contents().clone_list() {
            if global.interface == wl_output::WlOutput::interface().name {
                layout.add(globals.registry(), global.name, global.version, q);
            }
        }
        layout
    }

    pub(super) fn add(
        &mut self,
        registry: &wl_registry::WlRegistry,
        name: u32,
        version: u32,
        q: &QueueHandle<State>,
    ) {
        let Some(manager) = &self.manager else { return };
        if self.outputs.iter().flatten().any(|o| o.name == name) {
            return;
        }
        let index = self
            .outputs
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.outputs.len());
        let wl = registry.bind(name, version.min(3), q, ());
        let logical = manager.get_xdg_output(&wl, q, index);
        if index == self.outputs.len() {
            self.outputs.push(None);
            self.rects.push(Rect::default());
        }
        self.outputs[index] = Some(Output { name, wl, logical });
    }

    pub(super) fn remove(&mut self, name: u32) -> Option<usize> {
        let index = self
            .outputs
            .iter()
            .position(|o| o.as_ref().is_some_and(|o| o.name == name))?;
        let output = self.outputs[index].take()?;
        output.logical.destroy();
        if output.wl.version() >= 3 {
            output.wl.release();
        }
        self.rects[index] = Rect::default();
        if self.primary == Some(index) {
            self.primary = None;
            Some(0)
        } else {
            Some(index + 1)
        }
    }

    // Slot zero follows the compositor's initial output choice. Once wl_surface.enter
    // identifies it, route that output back to the same slot instead of duplicating it.
    fn index(&self, slot: usize) -> Option<usize> {
        if slot == 0 {
            self.primary
        } else {
            Some(slot - 1)
        }
    }

    pub(super) fn output(&self, slot: usize) -> Option<&wl_output::WlOutput> {
        Some(&self.outputs.get(self.index(slot)?)?.as_ref()?.wl)
    }

    pub(super) fn count(&self) -> usize {
        self.outputs.len() + 1
    }

    #[cfg(test)]
    pub(super) fn simulated(monitors: &[(i32, i32, i32, i32)]) -> Self {
        Self {
            rects: monitors
                .iter()
                .map(|&(x, y, w, h)| Rect {
                    position: Some((x, y)),
                    size: Some((w, h)),
                })
                .collect(),
            primary: Some(0),
            outputs: monitors.iter().map(|_| None).collect(),
            ..Self::default()
        }
    }

    // The default layer and wl_output that owns it are one logical screen.
    pub(super) fn screen(&self, slot: usize) -> Option<((i32, i32), (i32, i32))> {
        let i = self.index(slot)?;
        if slot != 0 && self.primary == Some(i) {
            return None;
        }
        let rect = self.rects.get(i)?;
        Some((rect.position?, rect.size?))
    }

    pub(super) fn target(&self, slot: usize, x: f32, y: f32) -> (usize, f32, f32) {
        let Some(index) = self.index(slot) else {
            return (slot, x, y);
        };
        let (next, x, y) = route(&self.rects, index, x, y);
        let target = if Some(next) == self.primary {
            0
        } else {
            next + 1
        };
        (target, x, y)
    }
}

impl Dispatch<xdg::ZxdgOutputV1, usize> for State {
    fn event(
        s: &mut Self,
        logical: &xdg::ZxdgOutputV1,
        event: xdg::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // A reconnected display can reuse the same slot. Ignore events queued
        // for its predecessor before the registry removal was dispatched.
        if !s.layout.outputs[*index]
            .as_ref()
            .is_some_and(|o| &o.logical == logical)
        {
            return;
        }
        let rect = &mut s.layout.rects[*index];
        match event {
            xdg::Event::LogicalPosition { x, y } => rect.position = Some((x, y)),
            xdg::Event::LogicalSize { width, height } => {
                rect.size = (width > 0 && height > 0).then_some((width, height))
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_surface::WlSurface, usize> for State {
    fn event(
        s: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        slot: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if *slot == 0 && s.layout.primary.is_none() {
            if let wl_surface::Event::Enter { output } = event {
                s.layout.primary = s
                    .layout
                    .outputs
                    .iter()
                    .position(|o| o.as_ref().is_some_and(|o| o.wl == output));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect {
            position: Some((x, y)),
            size: Some((w, h)),
        }
    }

    #[test]
    fn cross_both_directions_at_mixed_scale() {
        let rects = [rect(0, 0, 1024, 768), rect(1024, 0, 800, 600)];
        assert_eq!(route(&rects, 1, -384., 300.), (0, 640., 300.));
        assert_eq!(route(&rects, 1, 0., 300.), (1, 0., 300.));
        assert_eq!(route(&rects, 0, 1024., 300.), (1, 0., 300.));
        assert_eq!(route(&rects, 0, 1200.5, 200.), (1, 176.5, 200.));
    }

    #[test]
    fn negative_origins_vertical_outputs_and_gaps() {
        let rects = [rect(-960, -30, 960, 540), rect(-600, -830, 600, 800)];
        assert_eq!(route(&rects, 0, 750., -30.), (1, 390., 770.));
        assert_eq!(route(&rects, 1, 100., 830.), (0, 460., 30.));
        assert_eq!(route(&rects, 0, 10., -50.), (0, 10., -50.));
    }

    #[test]
    fn unknown_and_mirrored_screens_do_not_steal_grabs() {
        let r = rect(0, 0, 800, 600);
        assert_eq!(route(&[r, r], 1, 42., 5.), (1, 42., 5.));
        assert_eq!(route(&[r, Rect::default()], 1, 20., 2.), (1, 20., 2.));
        let layout = Layout {
            rects: vec![r, rect(800, 0, 400, 900)],
            primary: Some(1),
            ..Layout::default()
        };
        assert_eq!(layout.target(0, -180., 240.), (1, 620., 240.));
        assert_eq!(layout.target(1, 1010., 250.), (0, 210., 250.));
    }
}
