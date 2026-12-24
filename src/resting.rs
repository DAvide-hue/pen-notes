//! Touches where the writing hand rests (the page strip): they count only when the finger lifts, and
//! not at all when they can be the hand of someone writing.

use egui::{Pos2, TouchPhase};
use std::collections::HashMap;

/// How long after the pen lifts a finger can still be the writing hand's.
pub const RESTING_HAND_SECS: f64 = 0.4;
/// A finger that stays still this long is held (as on the page).
pub const LONG_PRESS: f64 = 0.5;
const SLOP: f32 = crate::touch_pointer::TAP_SLOP;

/// What a finger did, once it lifted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lifted {
    Nothing,
    Tap(Pos2),
    Held(Pos2),
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    at: Pos2,
    last: Pos2,
    since: f64,
    dragging: bool,
    /// It can't be a tap any more, nor scroll.
    hand: bool,
}

/// The fingers on the strip, followed until they lift.
#[derive(Default, Debug)]
pub struct LiftTap {
    fingers: HashMap<u64, Finger>,
}

impl LiftTap {
    /// A finger comes down. `pen_down`: the pen is on the screen; `pen_last`: when it last was.
    pub fn down(&mut self, id: u64, at: Pos2, now: f64, pen_down: bool, pen_last: f64) {
        self.fingers.remove(&id);
        let several = !self.fingers.is_empty();
        if several {
            self.pen_came_down();
        }
        let hand = several || pen_down || now - pen_last < RESTING_HAND_SECS;
        self.fingers.insert(id, Finger { at, last: at, since: now, dragging: false, hand });
    }

    /// How far to scroll for this move: nothing while it can still be a tap.
    pub fn moved(&mut self, id: u64, at: Pos2) -> f32 {
        let Some(f) = self.fingers.get_mut(&id).filter(|f| !f.hand) else { return 0.0 };
        if !f.dragging && (at - f.at).length() <= SLOP {
            return 0.0;
        }
        let from = if f.dragging { f.last.y } else { f.at.y + (at.y - f.at.y).clamp(-SLOP, SLOP) };
        f.dragging = true;
        f.last = at;
        at.y - from
    }

    /// The pen came down elsewhere: these fingers are the hand that holds it.
    pub fn pen_came_down(&mut self) {
        for f in self.fingers.values_mut() {
            f.hand = true;
        }
    }

    pub fn up(&mut self, id: u64, now: f64, cancelled: bool) -> Lifted {
        match self.fingers.remove(&id) {
            Some(f) if !f.hand && !f.dragging && !cancelled => {
                if now - f.since >= LONG_PRESS {
                    Lifted::Held(f.at)
                } else {
                    Lifted::Tap(f.at)
                }
            }
            _ => Lifted::Nothing,
        }
    }

    /// Whether a finger is on it.
    pub fn is_touched(&self) -> bool {
        !self.fingers.is_empty()
    }
}

/// How far from the screen's edge Android looks for its "back" gesture.
const EDGE: f32 = 40.0;

/// The case and the strip stand at the screen's edges, where Android takes a touch that slides
/// sideways for its "back" gesture and cancels it: a tap that slides a little is still a tap.
#[derive(Default)]
pub struct EdgeTouches {
    touches: HashMap<u64, (Pos2, Pos2)>,
    /// The last of them that Android cancelled and that counts as lifted all the same.
    saved: Option<u64>,
}

impl EdgeTouches {
    /// Whether this touch, now lifted, had been cancelled by Android. Where the writing hand rests
    /// it can be the hand after all, taken away because the pen is coming.
    pub fn was_cancelled(&self, id: u64) -> bool {
        self.saved == Some(id)
    }

    /// What really happens to this touch (a `pen`, or a finger), in a window `width` wide.
    pub fn phase(&mut self, id: u64, pen: bool, phase: TouchPhase, pos: Pos2, width: f32) -> TouchPhase {
        match phase {
            TouchPhase::Start => {
                self.saved = self.saved.filter(|s| *s != id);
                self.touches.insert(id, (pos, pos));
            }
            TouchPhase::Move => {
                if let Some(t) = self.touches.get_mut(&id) {
                    t.1 = pos;
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                let slid = self.touches.remove(&id);
                if let (TouchPhase::Cancel, Some((from, to))) = (phase, slid) {
                    let d = to - from;
                    let slid = d.x.abs() > 2.0 && d.x.abs() > d.y.abs();
                    if (from.x < EDGE || from.x > width - EDGE) && (pen || slid) && d.length() <= SLOP {
                        self.saved = Some(id);
                        return TouchPhase::End;
                    }
                }
            }
        }
        phase
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    const AT: Pos2 = pos2(20.0, 300.0);
    const NEVER: f64 = f64::NEG_INFINITY;

    #[test]
    fn a_tap_counts_on_lift() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        assert_eq!(l.moved(1, AT + egui::vec2(5.0, 5.0)), 0.0);
        assert_eq!(l.up(1, 10.2, false), Lifted::Tap(AT));
        assert_eq!(l.up(1, 10.3, false), Lifted::Nothing);
    }

    #[test]
    fn a_long_still_touch_is_held() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        assert_eq!(l.up(1, 10.0 + LONG_PRESS + 0.01, false), Lifted::Held(AT));
    }

    #[test]
    fn a_touch_while_the_pen_writes_is_nothing() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, true, NEVER);
        assert_eq!(l.moved(1, AT + egui::vec2(0.0, 90.0)), 0.0);
        assert_eq!(l.up(1, 10.2, false), Lifted::Nothing);
    }

    #[test]
    fn a_touch_just_after_the_pen_is_nothing() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.39, false, 10.0);
        assert_eq!(l.up(1, 10.5, false), Lifted::Nothing);
        l.down(1, AT, 10.41, false, 10.0);
        assert_eq!(l.up(1, 10.5, false), Lifted::Tap(AT));
    }

    #[test]
    fn the_hand_that_lands_before_the_pen_is_nothing() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        l.pen_came_down();
        assert_eq!(l.up(1, 11.0, false), Lifted::Nothing);
    }

    #[test]
    fn a_cancelled_touch_is_nothing() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        assert_eq!(l.up(1, 10.2, true), Lifted::Nothing);
    }

    #[test]
    fn a_drag_scrolls_and_is_no_tap() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        assert_eq!(l.moved(1, AT + egui::vec2(0.0, SLOP - 1.0)), 0.0);
        assert_eq!(l.moved(1, AT + egui::vec2(0.0, SLOP + 9.0)), 9.0);
        assert_eq!(l.moved(1, AT + egui::vec2(0.0, SLOP + 4.0)), -5.0);
        // Back where it began: still no tap.
        l.moved(1, AT);
        assert_eq!(l.up(1, 10.2, false), Lifted::Nothing);
    }

    #[test]
    fn two_fingers_are_nothing() {
        let mut l = LiftTap::default();
        l.down(1, AT, 10.0, false, NEVER);
        l.down(2, AT, 10.1, false, NEVER);
        assert_eq!(l.up(1, 10.2, false), Lifted::Nothing);
        assert_eq!(l.up(2, 10.2, false), Lifted::Nothing);
        l.down(3, AT, 10.3, false, NEVER);
        assert_eq!(l.up(3, 10.4, false), Lifted::Tap(AT));
    }

    /// Android takes a touch that slides sideways at the screen's edge for its "back" gesture.
    #[test]
    fn a_tap_that_android_took_for_a_back_gesture_is_still_a_tap() {
        use egui::TouchPhase::*;
        let run = |from: Pos2, to: Pos2| {
            let mut e = EdgeTouches::default();
            e.phase(1, false, Start, from, 1280.0);
            e.phase(1, false, Move, to, 1280.0);
            e.phase(1, false, Cancel, to, 1280.0)
        };
        assert_eq!(run(pos2(20.0, 260.0), pos2(27.0, 261.0)), End);
        assert_eq!(run(pos2(1262.0, 260.0), pos2(1253.0, 258.0)), End);
        // A hand that Android took away hasn't slid; a real swipe goes further.
        assert_eq!(run(pos2(20.0, 260.0), pos2(20.5, 260.0)), Cancel);
        assert_eq!(run(pos2(20.0, 260.0), pos2(20.0 + SLOP * 2.0, 260.0)), Cancel);
        assert_eq!(run(pos2(20.0, 260.0), pos2(22.0, 268.0)), Cancel);
        assert_eq!(run(pos2(600.0, 260.0), pos2(607.0, 260.0)), Cancel);
        // On a busy tablet the slide may never be told. No hand is a pen: its tap counts.
        let mut e = EdgeTouches::default();
        e.phase(1, true, Start, pos2(20.0, 260.0), 1280.0);
        assert_eq!(e.phase(1, true, Cancel, pos2(20.0, 260.0), 1280.0), End);
        e.phase(1, true, Start, pos2(600.0, 260.0), 1280.0);
        assert_eq!(e.phase(1, true, Cancel, pos2(600.0, 260.0), 1280.0), Cancel);
    }

    /// The pen's own touch isn't a hand: the caller says so.
    #[test]
    fn the_pen_can_tap_too() {
        let mut l = LiftTap::default();
        l.down(1 << 40, AT, 10.0, false, NEVER);
        assert_eq!(l.up(1 << 40, 10.1, false), Lifted::Tap(AT));
    }
}
