//! Two fingers tapping the screen together undo, three redo, as in most note apps.
//!
//! The fingers have to come down together, stay put and lift soon: a pinch, a scroll, a finger
//! held down or a touch on a button or menu is no tap.

use std::collections::HashMap;

use egui::{Pos2, TouchPhase};

/// The later fingers come down at most this long (seconds) after the first.
const TOGETHER: f64 = 0.25;
/// All of them are up again at most this long (seconds) after the first came down.
const QUICK: f64 = 0.45;
/// How far (points) a finger may move and still tap.
const STILL: f32 = crate::touch_pointer::TAP_SLOP;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Undo,
    Redo,
}

/// Follows the fingers' touches, one at a time.
#[derive(Debug, Default)]
pub struct MultiTap {
    /// The fingers down now, and where each came down.
    down: HashMap<u64, Pos2>,
    /// When the first came down.
    t0: f64,
    /// The most fingers down at once.
    most: usize,
    /// Not a tap any more.
    spoiled: bool,
}

impl MultiTap {
    /// A finger's touch. `on_ui`: it came down on a button, menu or dialog. Gives the gesture when
    /// the last finger of a tap lifts.
    pub fn touch(&mut self, id: u64, phase: TouchPhase, pos: Pos2, now: f64, on_ui: bool) -> Option<Gesture> {
        match phase {
            TouchPhase::Start => {
                if self.down.is_empty() {
                    *self = Self { t0: now, ..Self::default() };
                }
                self.spoiled |= on_ui || now - self.t0 > TOGETHER;
                self.down.insert(id, pos);
                self.most = self.most.max(self.down.len());
                None
            }
            TouchPhase::Move => {
                if self.down.get(&id).is_some_and(|at| (pos - *at).length() > STILL) {
                    self.spoiled = true;
                }
                None
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.spoiled |= phase == TouchPhase::Cancel;
                self.down.remove(&id)?;
                if !self.down.is_empty() || self.spoiled || now - self.t0 > QUICK {
                    return None;
                }
                match self.most {
                    2 => Some(Gesture::Undo),
                    3 => Some(Gesture::Redo),
                    _ => None,
                }
            }
        }
    }

    /// Something else touched the screen meanwhile (the pen): the fingers down now are no tap.
    pub fn spoil(&mut self) {
        self.spoiled = !self.down.is_empty() || self.spoiled;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn tap(fingers: u64, at: f64, len: f64) -> Option<Gesture> {
        let mut m = MultiTap::default();
        for f in 0..fingers {
            assert_eq!(m.touch(f, TouchPhase::Start, pos2(100.0 + 50.0 * f as f32, 100.0), at + 0.02 * f as f64, false), None);
        }
        let mut got = None;
        for f in 0..fingers {
            got = m.touch(f, TouchPhase::End, pos2(102.0 + 50.0 * f as f32, 101.0), at + len, false);
        }
        got
    }

    #[test]
    fn two_fingers_undo_three_redo() {
        assert_eq!(tap(2, 5.0, 0.15), Some(Gesture::Undo));
        assert_eq!(tap(3, 5.0, 0.2), Some(Gesture::Redo));
        assert_eq!(tap(1, 5.0, 0.1), None);
        assert_eq!(tap(4, 5.0, 0.1), None);
    }

    #[test]
    fn held_moved_or_late_fingers_are_no_tap() {
        // Held too long.
        assert_eq!(tap(2, 5.0, 0.8), None);
        // A pinch.
        let mut m = MultiTap::default();
        m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 1.0, false);
        m.touch(1, TouchPhase::Start, pos2(200.0, 100.0), 1.0, false);
        m.touch(1, TouchPhase::Move, pos2(260.0, 100.0), 1.1, false);
        m.touch(0, TouchPhase::End, pos2(100.0, 100.0), 1.2, false);
        assert_eq!(m.touch(1, TouchPhase::End, pos2(260.0, 100.0), 1.2, false), None);
        // The second finger long after the first (a finger resting, another tapping).
        let mut m = MultiTap::default();
        m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 1.0, false);
        m.touch(1, TouchPhase::Start, pos2(200.0, 100.0), 1.4, false);
        m.touch(1, TouchPhase::End, pos2(200.0, 100.0), 1.45, false);
        assert_eq!(m.touch(0, TouchPhase::End, pos2(100.0, 100.0), 1.5, false), None);
        // The next tap is a fresh one.
        assert_eq!(m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 2.0, false), None);
        m.touch(1, TouchPhase::Start, pos2(150.0, 100.0), 2.01, false);
        m.touch(0, TouchPhase::End, pos2(100.0, 100.0), 2.1, false);
        assert_eq!(m.touch(1, TouchPhase::End, pos2(150.0, 100.0), 2.1, false), Some(Gesture::Undo));
    }

    #[test]
    fn a_tap_on_a_button_or_with_the_pen_is_no_undo() {
        let mut m = MultiTap::default();
        m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 1.0, true);
        m.touch(1, TouchPhase::Start, pos2(150.0, 100.0), 1.0, false);
        m.touch(0, TouchPhase::End, pos2(100.0, 100.0), 1.1, false);
        assert_eq!(m.touch(1, TouchPhase::End, pos2(150.0, 100.0), 1.1, false), None);
        let mut m = MultiTap::default();
        m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 1.0, false);
        m.touch(1, TouchPhase::Start, pos2(150.0, 100.0), 1.0, false);
        m.spoil();
        m.touch(0, TouchPhase::End, pos2(100.0, 100.0), 1.1, false);
        assert_eq!(m.touch(1, TouchPhase::End, pos2(150.0, 100.0), 1.1, false), None);
        // A cancelled finger (a palm) spoils it too.
        let mut m = MultiTap::default();
        m.touch(0, TouchPhase::Start, pos2(100.0, 100.0), 1.0, false);
        m.touch(1, TouchPhase::Start, pos2(150.0, 100.0), 1.0, false);
        m.touch(0, TouchPhase::Cancel, pos2(100.0, 100.0), 1.1, false);
        assert_eq!(m.touch(1, TouchPhase::End, pos2(150.0, 100.0), 1.1, false), None);
    }
}
