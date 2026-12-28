//! Eased flight and homeward paths adapted from Thanatos Familiar, src/behavior.rs.
//! Copyright (c) 2026 Thanatos. MIT, see the accompanying license.
use super::*;
type Point = (i32, i32);
struct Flight {
    from: Point,
    to: Point,
    start: Instant,
    duration: Duration,
    homeward: bool,
}
impl Flight {
    fn new(from: Point, to: Point, start: Instant, homeward: bool, speed: f32) -> Self {
        let distance = ((to.0 - from.0) as f64).hypot((to.1 - from.1) as f64);
        Self {
            from,
            to,
            start,
            duration: Duration::from_secs_f64((distance / f64::from(speed.max(10.))).max(1.0)),
            homeward,
        }
    }
    fn position(&self, now: Instant) -> Point {
        let t = (now.saturating_duration_since(self.start).as_secs_f64()
            / self.duration.as_secs_f64())
        .min(1.);
        let ease = t * t * (3. - 2. * t);
        let axis = |a: i32, b: i32| a + ((b - a) as f64 * ease).round() as i32;
        (axis(self.from.0, self.to.0), axis(self.from.1, self.to.1))
    }
}

#[derive(Default)]
pub(super) struct Wander {
    home: Option<Point>,
    flight: Option<Flight>,
    next: Option<Instant>,
}
impl Wander {
    pub(super) fn traveling(&self, now: Instant) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.start <= now && now < f.start + f.duration)
    }
    pub(super) fn pause(&mut self, now: Instant) {
        self.flight = None;
        self.next = Some(now + Duration::from_secs(5));
    }
    pub(super) fn step(&mut self, now: Instant, pos: Point, bounds: Point, speed: f32) -> Point {
        let clamp = |p: Point| (p.0.clamp(0, bounds.0), p.1.clamp(0, bounds.1));
        let home = clamp(*self.home.get_or_insert(pos));
        if self.flight.is_none() {
            if now < *self.next.get_or_insert(now + Duration::from_secs(5)) {
                return clamp(pos);
            }
            let mut to = home;
            for _ in 0..8 {
                let angle = dialog::random() * std::f32::consts::TAU;
                let radius = 110. + 140. * dialog::random();
                let target = clamp((
                    home.0 + (radius * angle.cos()) as i32,
                    home.1 + (radius * angle.sin()) as i32,
                ));
                if (target.0 - pos.0).abs() + (target.1 - pos.1).abs() > 40 {
                    to = target;
                    break;
                }
            }
            self.flight = Some(Flight::new(pos, to, now, false, speed));
        }
        let flight = self.flight.as_ref().unwrap();
        let point = clamp(flight.position(now));
        if now >= flight.start + flight.duration {
            if !flight.homeward && point != home {
                self.flight = Some(Flight::new(
                    point,
                    home,
                    now + Duration::from_secs(3),
                    true,
                    speed,
                ));
            } else {
                self.flight = None;
                self.next = Some(now + Duration::from_secs_f32(8. + 12. * dialog::random()));
            }
        }
        point
    }
}
#[test]
fn flight_eases_and_returns_inside_resized_output() {
    let now = Instant::now();
    let f = Flight::new((0, 0), (200, 100), now, false, 100.);
    assert_eq!(f.position(now + f.duration / 2), (100, 50));
    assert!(f.position(now + f.duration / 4).0 < 50);
    let mut w = Wander {
        home: Some((0, 0)),
        flight: Some(f),
        next: None,
    };
    assert_eq!(
        w.step(now + Duration::from_secs(4), (0, 0), (140, 90), 100.),
        (140, 90)
    );
    assert_eq!(
        w.step(now + Duration::from_secs(12), (140, 90), (140, 90), 100.),
        (0, 0)
    );
}

// The bundled Wing pack has raised and lowered wings but no dedicated flight clip.
// Keep the head and feet still; the intermediate pose moves only the outer wing tips.
pub(super) fn wing_cycle(sprites: &mut Vec<RgbaImage>, clips: &mut Clips) {
    if clips[6..].iter().any(|&(_, n)| n > 0) || clips[4].1 != 1 || clips[5].1 != 1 {
        return;
    }
    let up = sprites[clips[4].0].clone();
    let mut down = sprites[clips[5].0].clone();
    let n = up.width();
    if n == 0 || up.height() != n || down.dimensions() != (n, n) {
        return;
    }
    for y in n / 5..n / 2 {
        for x in n / 4..3 * n / 4 {
            down.put_pixel(x, y, *up.get_pixel(x, y));
        }
    }
    let mut level = down.clone();
    for x in 0..n {
        let edge = x.min(n - 1 - x);
        if edge >= n / 5 {
            continue;
        }
        let rise = (n / 5 - edge) * 3 / 4;
        for y in n * 44 / 100..n * 72 / 100 {
            let from = (y + rise).min(n - 1);
            level.put_pixel(x, y, *down.get_pixel(x, from));
        }
    }
    clips[6] = (sprites.len(), 4);
    sprites.extend([up, level.clone(), down, level]);
}

pub(super) fn legacy_wings(
    dir: &Path,
    conf: &str,
    sprites: &mut Vec<RgbaImage>,
    clips: &mut Clips,
) {
    let winged = field(conf, "description").is_some_and(|s| {
        let text = s.to_lowercase();
        text.starts_with("крылат") || text.starts_with("winged ")
    });
    if winged
        && field(conf, "drag").is_some()
        && field(conf, "fall").is_some()
        && clips[6..].iter().all(|&(_, n)| n == 0)
    {
        if field(conf, "author") == Some("FurrFX Lab")
            && matches!(
                dir.file_name().and_then(|s| s.to_str()),
                Some("wing" | "wing-grid")
            )
        {
            wing_cycle(sprites, clips);
        } else if clips[4].1 == 1 && clips[5].1 == 1 && clips[5].0 == clips[4].0 + 1 {
            // Older winged packs already provide both phases in adjacent slots.
            clips[6] = (clips[4].0, 2);
        }
    }
}
