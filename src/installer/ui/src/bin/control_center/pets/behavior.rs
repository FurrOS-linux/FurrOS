//! Shared behavior for X11 and Wayland. Only the clip mapping depends on the FurrFX layout.
use super::*;
use gestures::{Gesture, Gestures};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Right,
    Left,
    Idle,
    Speaking,
    Held,
    Falling,
    Jumping,
    Floating,
    FlyRight,
    FlyLeft,
}
impl State {
    fn slot(self) -> usize {
        match self {
            Self::Right => 0,
            Self::Left => 1,
            Self::Idle => 2,
            Self::Floating => 6,
            Self::FlyRight => 7,
            Self::FlyLeft => 8,
            Self::Speaking | Self::Jumping => 3,
            Self::Held => 4,
            Self::Falling => 5,
        }
    }
}

pub(super) struct Motion {
    clips: Clips,
    action: State,
    talk: dialog::Talk,
    pub(super) x: f32,
    right: bool,
    speed: f32,
    pub(super) size: i32,
    tick: Instant,
    start: Instant,
    jump: Option<Instant>,
    pub(super) stop: bool,
    pub(super) drag: Option<(f32, f32)>,
    pub(super) height: f32,
    moved: bool,
    velocity: f32,
    walking: f32,
    resting: f32,
    gestures: Gestures,
    last_touch: Instant,
    prefs: Preferences,
    wander: flight::Wander,
    pub(super) displayed: Option<(i32, i32)>,
    ceiling: i32,
}
impl Motion {
    pub(super) fn new(clips: Clips, dir: &Path, speed: u32, size: u32, prefs: Preferences) -> Self {
        let now = Instant::now();
        Self {
            clips,
            action: State::Right,
            talk: dialog::Talk::load(dir),
            x: 24.,
            right: true,
            speed: speed.clamp(10, 400) as f32,
            size: size as i32,
            tick: now,
            start: now,
            jump: None,
            stop: false,
            drag: None,
            height: if prefs.float { size as f32 } else { 0. },
            moved: false,
            velocity: 0.,
            walking: 4.,
            resting: 0.,
            gestures: Gestures::new(now),
            last_touch: now,
            prefs,
            wander: Default::default(),
            displayed: None,
            ceiling: 0,
        }
    }

    pub(super) fn press(&mut self, x: f32, y: f32) {
        let now = Instant::now();
        if let Some((left, bottom)) = self.displayed {
            self.x = left as f32;
            self.height = bottom as f32;
        }
        self.wander.pause(now);
        self.last_touch = now;
        self.gestures.clear();
        self.gestures
            .start_grab(((self.x + x) as i32, (y - self.height) as i32), now);
        self.drag = Some((x, y));
        self.jump = None;
        self.velocity = 0.;
        self.moved = false;
    }
    // Pointer coordinates are relative to a fixed output, never to the last drag update.
    // The vertical origin is the top of a sprite resting on the bottom edge.
    pub(super) fn pointer(&mut self, x: f32, y: f32) {
        let now = Instant::now();
        if let Some((u, v)) = self.drag {
            if (x - u - self.x).abs() + (v - y - self.height).abs() > 3. || self.moved {
                self.gestures.shake_motion((x as i32, y as i32), now);
                self.x = x - u;
                self.height = (v - y).max(0.);
                self.talk.hide();
                self.moved = true;
            }
        } else {
            let (left, bottom) = self.displayed.unwrap_or_default();
            if self.jump.is_none()
                && self.gestures.stroke(
                    (32. * (x - left as f32) / self.size as f32) as i32,
                    (32. * (y + bottom as f32) / self.size as f32) as i32,
                    now,
                )
            {
                self.last_touch = now;
                self.wander.pause(now);
            }
        }
    }
    pub(super) fn leave(&mut self) {
        self.gestures.stop_stroke();
    }
    // A changed origin or work area must not move the sprite under a held pointer.
    pub(super) fn rebase_grab(&mut self, dx: i32, floor_delta: i32) {
        if self.drag.is_some() {
            self.x -= dx as f32;
            self.height += floor_delta as f32;
        }
    }

    pub(super) fn cross_output(&mut self) {
        // A transfer is a drag even when the new surface has the same local
        // coordinates. The jump in origins isn't a shake gesture.
        self.moved = true;
        self.gestures.clear();
    }

    pub(super) fn cancel_grab(&mut self) {
        if self.drag.take().is_some() {
            self.wander = Default::default();
            self.gestures.clear();
            self.tick = Instant::now();
        }
    }

    pub(super) fn release(&mut self) {
        if self.drag.take().is_none() {
            return;
        }
        self.last_touch = Instant::now();
        if self.moved {
            self.wander = Default::default();
            self.tick = self.last_touch;
        }
        if !self.moved && !self.talk.click() {
            self.jump = Some(self.last_touch);
        }
    }
    pub(super) fn text(&self) -> &str {
        let now = Instant::now();
        if !self.talk.text().is_empty() {
            return self.talk.text();
        }
        match self.gestures.active(now) {
            Some(Gesture::Pet) => tr("Мур-р-р!"),
            Some(Gesture::Shake) => tr("Голова кружится!"),
            None => "",
        }
    }
    pub(super) fn delay(&self) -> Duration {
        Duration::from_millis(if self.drag.is_some() { 8 } else { 24 })
    }
    pub(super) fn bounded_step(&mut self, width: i32, height: i32) -> (i32, i32, usize) {
        let limit = (height - self.size).max(0);
        self.ceiling = limit;
        self.height = self.height.clamp(0., limit as f32);
        let (x, y, frame) = self.step(width);
        let xy = (x.clamp(0, (width - self.size).max(0)), y.clamp(0, limit));
        self.displayed = Some(xy);
        (xy.0, xy.1, frame)
    }
    fn clip(&self, action: State) -> (usize, usize) {
        let own = self.clips[action.slot()];
        if own.1 != 0 {
            return own;
        }
        let hover = self.clips[State::Floating.slot()];
        if hover.1 != 0 {
            return hover;
        }
        let idle = self.clips[State::Idle.slot()];
        if action == State::Floating && idle.1 > 1 {
            return idle;
        }
        let right = action == State::FlyRight || (action == State::Floating && self.right);
        let flight = self.clips[if right { 7 } else { 8 }];
        if flight.1 > 0 {
            return flight;
        }
        idle
    }
    fn step(&mut self, width: i32) -> (i32, i32, usize) {
        let now = Instant::now();
        let dt = now.duration_since(self.tick).as_secs_f32().min(0.1);
        self.tick = now;
        let edge = (width - self.size).max(0) as f32;
        self.x = self.x.clamp(0., edge);
        let (action, offset) = self.pose(now, dt, edge);
        if self.action != action {
            self.action = action;
            self.start = now;
        }
        let (base, n) = self.clip(action);
        let frame = if action == State::Idle {
            base
        } else {
            let cadence = if action == State::Floating {
                self.talk.frame_ms * 3 / 2
            } else {
                self.talk.frame_ms
            };
            base + (now.duration_since(self.start).as_millis() / cadence % n as u128) as usize
        };
        (self.x as i32, (self.height + offset).round() as i32, frame)
    }
    fn pose(&mut self, now: Instant, dt: f32, edge: f32) -> (State, f32) {
        if self.drag.is_some() {
            return (if self.moved { State::Held } else { State::Idle }, 0.);
        }
        if !self.prefs.float && self.height > 0. {
            self.velocity += 1250. * dt;
            self.height = (self.height - self.velocity * dt).max(0.);
            return (State::Falling, 0.);
        }
        if let Some(t) = self.jump {
            let u = now.duration_since(t).as_secs_f32() / 0.72;
            if u < 1. {
                return (State::Jumping, 4. * u * (1. - u) * 110.);
            }
            self.jump = None;
        }
        self.talk.tick(dt);
        if !self.talk.text().is_empty() {
            self.wander.pause(now);
            return (State::Speaking, 0.);
        }
        if self.gestures.active(now).is_some() {
            return (State::Idle, 0.);
        }
        if self.prefs.float {
            if self.prefs.roam {
                let (x, y) = self.wander.step(
                    now,
                    (self.x as i32, self.height as i32),
                    (edge as i32, self.ceiling),
                    self.speed,
                );
                if x != self.x as i32 {
                    self.right = x > self.x as i32;
                }
                self.x = x as f32;
                self.height = y as f32;
            }
            if self.height <= 0. {
                return (State::Idle, 0.);
            }
            let phase = now.duration_since(self.last_touch).as_secs_f32() * 2.2;
            return (
                if self.prefs.roam && self.wander.traveling(now) {
                    if self.right {
                        State::FlyRight
                    } else {
                        State::FlyLeft
                    }
                } else {
                    State::Floating
                },
                (1. - phase.cos()) * self.size as f32 * 0.035,
            );
        }
        if self.resting > 0. {
            self.resting -= dt;
            return (State::Idle, 0.);
        }
        self.walking -= dt;
        if self.walking <= 0. {
            self.resting = 2. + 4. * dialog::random();
            self.walking = 2. + 5. * dialog::random();
            if dialog::random() < 0.5 {
                self.right = !self.right;
            }
            return (State::Idle, 0.);
        }
        self.x = (self.x + dt * self.speed * if self.right { 1. } else { -1. }).clamp(0., edge);
        if self.x >= edge {
            self.right = false;
        } else if self.x <= 0. {
            self.right = true;
        }
        (
            if self.right {
                State::Right
            } else {
                State::Left
            },
            0.,
        )
    }
}
#[test]
fn companion_inputs_and_small_displays() {
    let mut m = test_motion();
    assert_eq!(m.step(50).0, 0);
    m.height = 3000.;
    assert_eq!(m.bounded_step(50, 50).1, 0);
    m.height = 0.;
    m.press(5., 6.);
    m.pointer(30., -60.);
    assert_eq!(m.step(800), (25, 66, 10));
    m.release();
    assert_eq!(m.step(800).2, 11);
    for _ in 0..8 {
        m.tick = Instant::now() - Duration::from_millis(100);
        m.step(800);
    }
    assert_eq!(m.height, 0.);
    m.press(1., 1.);
    m.release();
    assert_eq!(m.step(800).2, 9);
    let all = frames(Path::new("@kitten"), 64).unwrap();
    assert_eq!(all.len(), 12);
    assert_eq!(pixels(&all[0]).len(), 64 * 64 * 4);
}

#[cfg(test)]
fn test_motion() -> Motion {
    Motion::new(
        [
            (0, 4),
            (4, 4),
            (8, 1),
            (9, 1),
            (10, 1),
            (11, 1),
            (0, 0),
            (0, 0),
            (0, 0),
        ],
        Path::new("@kitten"),
        70,
        96,
        Preferences::default(),
    )
}
#[test]
fn grab_preserves_offset_and_does_not_accumulate_events() {
    let mut m = test_motion();
    m.prefs.float = true;
    m.bounded_step(800, 600);
    m.press(20., 32.);
    for _ in 0..100 {
        m.pointer(317., -130.);
    }
    assert_eq!(m.bounded_step(800, 600), (297, 162, 10));
    m.pointer(400., -90.);
    assert_eq!(m.bounded_step(800, 600), (380, 122, 10));
    m.release();
    assert_eq!(m.bounded_step(800, 600), (380, 122, 8));
}
#[test]
fn rotate_resize_and_unplug_during_a_grab() {
    let mut m = test_motion();
    m.bounded_step(800, 600);
    m.press(20., 32.);
    m.pointer(420., -108.);
    assert_eq!(m.bounded_step(800, 600), (400, 140, 10));
    m.rebase_grab(120, 200);
    assert_eq!(m.bounded_step(600, 800), (280, 340, 10));
    m.pointer(300., -308.);
    assert_eq!(m.bounded_step(600, 800), (280, 340, 10));
    m.pointer(-90., -1500.);
    assert_eq!(m.bounded_step(600, 768), (0, 672, 10));
    m.pointer(700., 900.);
    assert_eq!(m.bounded_step(600, 768), (504, 0, 10));
    m.cancel_grab();
    assert!(m.drag.is_none());
    m.press(20., 32.);
    m.cancel_grab();
    m.release();
    assert!(m.jump.is_none());
}

#[test]
fn petting_responds_without_triggering_a_click() {
    let mut m = test_motion();
    m.bounded_step(800, 600);
    for x in [36., 80., 36., 80.] {
        m.pointer(x, 22.);
    }
    assert_eq!(m.text(), tr("Мур-р-р!"));
    assert!(m.jump.is_none());
}
#[test]
fn shake_cooldown() {
    let now = Instant::now();
    let mut g = Gestures::new(now);
    g.start_grab((0, 0), now);
    let mut count = 0;
    for x in [40, 0, 40, 0, 40, 0, 40, 0] {
        if g.shake_motion((x, 0), now) {
            count += 1;
        }
    }
    assert_eq!(count, 1);
    assert_eq!(g.active(now), Some(Gesture::Shake));
    assert_eq!(g.active(now + Duration::from_secs(2)), None);
}

#[test]
fn airborne_never_uses_walking_clips() {
    let mut m = test_motion();
    m.prefs.float = true;
    for action in [State::FlyLeft, State::FlyRight, State::Floating] {
        assert_eq!(m.clip(action), (8, 1));
    }
    m.clips[6] = (12, 4);
    m.height = 100.;
    assert_eq!(m.step(800).2, 12);
    m.start = Instant::now() - Duration::from_millis(300);
    assert_eq!(m.step(800).2, 13);
    m.clips[7] = (16, 4);
    assert_eq!(m.clip(State::FlyRight), (16, 4));
    assert_eq!(m.clip(State::FlyLeft), (12, 4));
    m.height = 0.;
    assert_eq!(m.step(800).2, 8);
    assert_eq!(m.action, State::Idle);
}
