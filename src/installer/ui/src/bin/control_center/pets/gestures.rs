//! Gesture recognition adapted from Thanatos Familiar, src/behavior.rs.
//! Copyright (c) 2026 Thanatos. MIT, see the accompanying license.
use super::*;

struct Stroke {
    anchor: (i32, i32),
    direction: (i32, i32),
    turns: u8,
    last: Instant,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Gesture {
    Pet,
    Shake,
}

pub(super) struct Gestures {
    stroke: Option<Stroke>,
    shake: Option<Stroke>,
    shake_started: Instant,
    shake_after: Instant,
    gesture: Option<(Gesture, Instant)>,
}
impl Gestures {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            stroke: None,
            shake: None,
            shake_started: now,
            shake_after: now,
            gesture: None,
        }
    }
    pub(super) fn active(&self, now: Instant) -> Option<Gesture> {
        let (g, start) = self.gesture?;
        (now.duration_since(start)
            < Duration::from_millis(if g == Gesture::Pet { 1500 } else { 1000 }))
        .then_some(g)
    }
    pub(super) fn clear(&mut self) {
        self.gesture = None;
        self.stop_stroke();
    }
    pub(super) fn stop_stroke(&mut self) {
        self.stroke = None;
    }
    pub(super) fn stroke(&mut self, x: i32, y: i32, now: Instant) -> bool {
        if !(0..=32).contains(&x) || !(0..=18).contains(&y) {
            self.stop_stroke();
            return false;
        }
        let stroke = self.stroke.get_or_insert(Stroke {
            anchor: (x, y),
            direction: (0, 0),
            turns: 0,
            last: now,
        });
        let delta = (x - stroke.anchor.0, y - stroke.anchor.1);
        if delta.0.abs().max(delta.1.abs()) < 4 {
            return false;
        }
        if now.duration_since(stroke.last) > Duration::from_millis(650) {
            stroke.turns = 0;
            stroke.direction = (0, 0);
        }
        let mut reacted = false;
        if delta.0 * stroke.direction.0 + delta.1 * stroke.direction.1 < 0 {
            stroke.turns += 1;
            if stroke.turns >= 2 {
                reacted = true;
                self.gesture = Some((Gesture::Pet, now));
                stroke.turns = 0;
            }
        }
        stroke.direction = delta;
        stroke.anchor = (x, y);
        stroke.last = now;
        reacted
    }
    // Logical pointer coordinates, independent of sprite position or output.
    pub(super) fn shake_motion(&mut self, point: (i32, i32), now: Instant) -> bool {
        let sample = self.shake.get_or_insert(Stroke {
            anchor: point,
            direction: (0, 0),
            turns: 0,
            last: now,
        });
        if now.duration_since(sample.last) > Duration::from_millis(180)
            || now.duration_since(self.shake_started) > Duration::from_millis(750)
        {
            *sample = Stroke {
                anchor: point,
                direction: (0, 0),
                turns: 0,
                last: now,
            };
            self.shake_started = now;
            return false;
        }
        let delta = (point.0 - sample.anchor.0, point.1 - sample.anchor.1);
        if delta.0.abs().max(delta.1.abs()) < 18 {
            return false;
        }
        let dot =
            delta.0 as i64 * sample.direction.0 as i64 + delta.1 as i64 * sample.direction.1 as i64;
        if dot < 0 {
            sample.turns = sample.turns.saturating_add(1);
        }
        sample.anchor = point;
        sample.direction = delta;
        sample.last = now;
        if sample.turns >= 3 && now >= self.shake_after {
            sample.turns = 0;
            self.shake_after = now + Duration::from_secs(12);
            self.gesture = Some((Gesture::Shake, now));
            return true;
        }
        false
    }
    pub(super) fn start_grab(&mut self, point: (i32, i32), now: Instant) {
        self.shake_started = now;
        self.shake = Some(Stroke {
            anchor: point,
            direction: (0, 0),
            turns: 0,
            last: now,
        });
    }
}
