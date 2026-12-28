//! Crop a single animation frame at shared output edges during a grab.
use super::{layout::Layout, Instant};

type Point = (i32, i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Part {
    pub slot: usize,
    pub at: Point,
    pub source: Point,
    pub extent: Point,
}

impl Part {
    pub fn whole(slot: usize, at: Point, size: i32) -> Self {
        Self {
            slot,
            at,
            source: (0, 0),
            extent: (size, size),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.source.0 < other.source.0 + other.extent.0
            && other.source.0 < self.source.0 + self.extent.0
            && self.source.1 < other.source.1 + other.extent.1
            && other.source.1 < self.source.1 + self.extent.1
    }
}

// Rectangles and the sprite use logical pixels. Let each output handle its
// own scale and rotation. A hole, mirror or missing geometry keeps the clamp.
fn crop(layout: &Layout, active: usize, (x, y): Point, size: i32) -> Option<Vec<Part>> {
    let ((ox, oy), (w, h)) = layout.screen(active)?;
    if x >= 0 && y >= 0 && x <= w - size && y <= h - size {
        return None;
    }
    let left = i64::from(ox) + i64::from(x);
    let top = i64::from(oy) + i64::from(y);
    let n = i64::from(size);
    let mut parts = Vec::new();
    let mut covered = 0;
    for slot in 0..layout.count() {
        let Some(((sx, sy), (w, h))) = layout.screen(slot) else {
            continue;
        };
        let dx = i64::from(sx) - left;
        let dy = i64::from(sy) - top;
        let width = n.min(dx + i64::from(w)) - dx.max(0);
        let height = n.min(dy + i64::from(h)) - dy.max(0);
        if width <= 0 || height <= 0 {
            continue;
        }
        let part = Part {
            slot,
            at: ((-dx).max(0) as i32, (-dy).max(0) as i32),
            source: (dx.max(0) as i32, dy.max(0) as i32),
            extent: (width as i32, height as i32),
        };
        if parts.iter().any(|other| part.overlaps(other)) {
            return None;
        }
        parts.push(part);
        covered += width * height;
    }
    (covered == n * n && parts.len() > 1 && parts.iter().any(|p| p.slot == active)).then_some(parts)
}

#[derive(Default)]
pub(super) struct Crossing {
    requested: Option<Point>,
    settle: Option<(Instant, Point)>,
}

impl Crossing {
    pub fn moved(&mut self, x: f32, y: f32, grip: (f32, f32)) {
        self.requested = Some(((x - grip.0).round() as i32, (y - grip.1).round() as i32));
    }

    pub fn parts(
        &mut self,
        layout: &Layout,
        active: usize,
        at: Point,
        size: i32,
        held: bool,
        now: Instant,
    ) -> Option<Vec<Part>> {
        let wanted = if held {
            self.settle = None;
            self.requested?
        } else {
            // Slide the last fragment onto the drop target while gravity resumes.
            self.requested = None;
            let (start, delta) = self.settle?;
            let factor = (1. - now.duration_since(start).as_secs_f32() / 0.15)
                .max(0.)
                .powi(2);
            (
                at.0 + (delta.0 as f32 * factor).round() as i32,
                at.1 + (delta.1 as f32 * factor).round() as i32,
            )
        };
        // At an outside corner, keep the clamp on just the uncovered axis.
        for point in [wanted, (wanted.0, at.1), (at.0, wanted.1)] {
            if let Some(parts) = crop(layout, active, point, size) {
                if held {
                    self.settle = Some((now, (point.0 - at.0, point.1 - at.1)));
                }
                return Some(parts);
            }
        }
        self.settle = None;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn horizontal() -> Layout {
        Layout::simulated(&[(-800, -5, 800, 600), (0, -5, 800, 600)])
    }

    #[test]
    fn both_sides_draw_disjoint_columns_at_the_same_position() {
        let layout = horizontal();
        // Keep the grab 37 pixels from the left edge, including the first
        // motion delivered with the pointer on the other screen.
        for center in -58..37 {
            let (active, local) = if center < 0 {
                (0, 800 + center)
            } else {
                (2, center)
            };
            let parts = crop(&layout, active, (local - 37, 100), 96).unwrap();
            assert_eq!(parts.len(), 2);
            let mut columns = [0; 96];
            for part in parts {
                let left = layout.screen(part.slot).unwrap().0 .0;
                let start = part.source.0;
                assert_eq!(part.extent.1, 96);
                assert_eq!(part.at.1, 100);
                assert_eq!(left + part.at.0 - start, center - 37);
                for i in start..start + part.extent.0 {
                    columns[i as usize] += 1;
                }
            }
            assert_eq!(columns, [1; 96]);
        }
    }

    #[test]
    fn diagonal_corner_and_vertical_transition_keep_every_pixel() {
        let layout =
            Layout::simulated(&[(0, 0, 640, 480), (640, 0, 800, 480), (0, 480, 1440, 600)]);
        let a = crop(&layout, 0, (600, 450), 96).unwrap();
        let b = crop(&layout, 3, (600, -30), 96).unwrap();
        assert_eq!(a, b);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].extent, (40, 30));
        assert_eq!(b[1].extent, (56, 30));
        assert_eq!(b[2].source, (0, 30));
        assert_eq!(b[2].extent, (96, 66));
    }

    #[test]
    fn holes_mirrors_and_external_edges_use_regular_bounds() {
        for offset in [799, 801, 0] {
            let layout = Layout::simulated(&[(0, 0, 800, 600), (offset, 0, 800, 600)]);
            assert!(crop(&layout, 0, (772, 280), 96).is_none());
        }
        let layout = horizontal();
        for at in [(800, 0), (-20, 80), (90, 511), (300, 90)] {
            assert!(crop(&layout, 0, at, 96).is_none());
        }
        assert!(crop(&Layout::default(), 0, (0, 0), 96).is_none());
    }

    #[test]
    fn release_settles_and_does_not_repeat_the_grab() {
        let layout = horizontal();
        let mut crossing = Crossing::default();
        let t = Instant::now();
        crossing.moved(789., 8., (48., 48.));
        let parts = crossing.parts(&layout, 0, (704, 0), 96, true, t).unwrap();
        assert_eq!(parts[0].at, (741, 0));
        assert_eq!(parts[1].extent, (37, 96));
        assert!(crossing
            .parts(
                &layout,
                0,
                (704, 3),
                96,
                false,
                t + Duration::from_millis(16)
            )
            .is_some());
        let t = t + Duration::from_secs(1);
        assert!(crossing.parts(&layout, 0, (704, 8), 96, false, t).is_none());
        assert!(crossing.parts(&layout, 0, (704, 8), 96, true, t).is_none());
    }
}
