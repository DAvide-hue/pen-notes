//! Which touch drives the pointer (taps on buttons, menus and dialogs) on a touch screen.
//!
//! The window code makes the first touch on the screen the pointer and ignores every other touch
//! until that one lifts: a hand resting on the screen held the pointer, and the pen's taps on
//! buttons went nowhere. Here the pointer is worked out again from each frame's touches:
//! - the pen takes the pointer from anything;
//! - a touch on a button, menu or dialog takes it from a finger that came down on the page,
//!   whatever the screen says the touch is (a resting hand, or a pen reported as a finger);
//! - in "pen only" mode a touch on the page leaves it alone: the page reads the touches itself,
//!   and a press there would count as a tap on whatever the touch makes (a text box it opens
//!   would lose its keyboard at once);
//! - a touch on the pen case leaves it alone: a pen can be held there while another one writes;
//! - a touch that Android cancels (a palm, a system gesture) lets go without counting as a tap;
//!   if it was a finger, what it drew should go ([`TouchPointer::take_dropped`]), and so should
//!   what a finger on the page drew when the pen comes down beside it (a resting hand). A pen's
//!   line always stays: the pen is never a palm.
//!
//! Otherwise the touch that has the pointer keeps it: a second finger in a list, or a hand
//! landing while the pen draws.

use egui::{Event, Modifiers, PointerButton, Pos2, TouchPhase, pos2};

/// Where the pointer goes to let go of a press without it counting as a tap (well past the
/// distance a tap may move). Code that follows the pointer skips this place.
pub const AWAY: Pos2 = pos2(-100_000.0, -100_000.0);

/// Is `p` the [`AWAY`] place?
pub fn is_away(p: Pos2) -> bool {
    p.x <= AWAY.x + 1.0 && p.y <= AWAY.y + 1.0
}

/// How far (in points) a tap may slide and still be a tap. Some pens touch the screen a
/// moment before the tip lands and after it lifts, so their taps slide a little: past the
/// window code's 6 points they were drags, and a button took several taps.
pub const TAP_SLOP: f32 = 16.0;

/// The touch that drives the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Owner {
    id: u64,
    pen: bool,
    /// It came down on the page.
    on_page: bool,
}

/// The touch that drives the pointer, from one frame to the next.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct TouchPointer {
    owner: Option<Owner>,
    /// The touch that had the pointer wasn't meant (see [`Self::take_dropped`]).
    dropped: bool,
}

impl TouchPointer {
    /// Makes the pointer events of a frame again from its touch events: the pointer events the
    /// window code makes from the first touch (they come right after it) are dropped; a mouse's
    /// own pass through. `is_pen(id)` says whether a touch is a pen, `on_page(pos)` whether a
    /// place is on the page (not on a button, menu or dialog); `pen_only` is "pen only" mode.
    /// `on_case(pos)`: on a pen of the pen case, which reads its own touches.
    pub fn route(&mut self, events: &mut Vec<Event>, modifiers: Modifiers, is_pen: impl Fn(u64) -> bool, pen_only: bool, on_page: impl Fn(Pos2) -> bool, on_case: impl Fn(Pos2) -> bool) {
        let old = std::mem::take(events);
        events.reserve(old.len() + 4);
        let mut after_touch = false;
        for e in old {
            match e {
                Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone if after_touch => {}
                Event::Touch { id, phase, pos, .. } => {
                    events.push(e);
                    self.touch(events, id.0, phase, pos, is_pen(id.0), pen_only, &on_page, &on_case, modifiers);
                    after_touch = true;
                }
                Event::WindowFocused(false) => {
                    // The app went to the background: no touch is down any more.
                    if self.owner.take().is_some() {
                        let_go(events, modifiers);
                    }
                    events.push(e);
                    after_touch = false;
                }
                other => {
                    events.push(other);
                    after_touch = false;
                }
            }
        }
    }

    /// Whether the finger that had the pointer turned out not to be meant since the last call:
    /// Android cancelled it (a palm), or the pen came down while it was on the page (a resting
    /// hand). What it was drawing should go, not stay.
    pub fn take_dropped(&mut self) -> bool {
        std::mem::take(&mut self.dropped)
    }

    /// The touch that has the pointer now, if any.
    pub fn owner(&self) -> Option<u64> {
        self.owner.map(|o| o.id)
    }

    #[allow(clippy::too_many_arguments)]
    fn touch(&mut self, events: &mut Vec<Event>, id: u64, phase: TouchPhase, pos: Pos2, pen: bool, pen_only: bool, on_page: &impl Fn(Pos2) -> bool, on_case: &impl Fn(Pos2) -> bool, modifiers: Modifiers) {
        let mine = self.owner.is_some_and(|o| o.id == id);
        match phase {
            TouchPhase::Start => {
                if mine {
                    // The same touch again: its lift got lost.
                    self.owner = None;
                    let_go(events, modifiers);
                }
                let page = on_page(pos);
                let takes = !(pen_only && page)
                    && !on_case(pos)
                    && match self.owner {
                        None => true,
                        Some(o) => pen || (!o.pen && o.on_page && !page),
                    };
                if takes {
                    if let Some(o) = self.owner {
                        self.dropped |= pen && !o.pen && o.on_page;
                        let_go(events, modifiers);
                    }
                    self.owner = Some(Owner { id, pen, on_page: page });
                    events.push(Event::PointerMoved(pos));
                    events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers });
                }
            }
            TouchPhase::Move => {
                if mine {
                    events.push(Event::PointerMoved(pos));
                }
            }
            TouchPhase::End => {
                if mine {
                    self.owner = None;
                    events.push(Event::PointerMoved(pos));
                    events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers });
                    events.push(Event::PointerGone);
                }
            }
            TouchPhase::Cancel => {
                if let Some(o) = self.owner.filter(|o| o.id == id) {
                    self.owner = None;
                    self.dropped |= !o.pen;
                    let_go(events, modifiers);
                }
            }
        }
    }
}

/// Lets go of the pointer so that nothing counts it as a tap: it moves far away first.
fn let_go(events: &mut Vec<Event>, modifiers: Modifiers) {
    events.push(Event::PointerMoved(AWAY));
    events.push(Event::PointerButton { pos: AWAY, button: PointerButton::Primary, pressed: false, modifiers });
    events.push(Event::PointerGone);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{TouchDeviceId, TouchId};

    const PEN: u64 = 1 << 40;

    fn touch(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos: pos2(x, y), force: Some(0.5) }
    }

    /// What the window code sends for a touch that has its pointer: the touch, then the pointer.
    fn window_code(id: u64, phase: TouchPhase, x: f32, y: f32) -> Vec<Event> {
        let p = pos2(x, y);
        let mut v = vec![touch(id, phase, x, y)];
        match phase {
            TouchPhase::Start => {
                v.push(Event::PointerMoved(p));
                v.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            }
            TouchPhase::Move => v.push(Event::PointerMoved(p)),
            TouchPhase::End => {
                v.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
                v.push(Event::PointerGone);
            }
            TouchPhase::Cancel => v.push(Event::PointerGone),
        }
        v
    }

    fn is_pen(id: u64) -> bool {
        id & PEN != 0
    }

    /// The page is the right part of the screen (x > 100) in these tests.
    fn on_page(p: Pos2) -> bool {
        p.x > 100.0
    }

    /// The pen case is a strip along the bottom (y > 1000).
    fn on_case(p: Pos2) -> bool {
        p.y > 1000.0
    }

    fn presses(events: &[Event]) -> Vec<(Pos2, bool)> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton { pos, pressed, .. } => Some((*pos, *pressed)),
                _ => None,
            })
            .collect()
    }

    /// In "pen only" mode.
    fn run(tp: &mut TouchPointer, events: Vec<Event>) -> Vec<Event> {
        run_in(tp, events, true)
    }

    fn run_in(tp: &mut TouchPointer, mut events: Vec<Event>, pen_only: bool) -> Vec<Event> {
        tp.route(&mut events, Modifiers::NONE, is_pen, pen_only, on_page, on_case);
        events
    }

    #[test]
    fn a_pen_tap_on_a_button_is_a_press_and_a_release_there() {
        let mut tp = TouchPointer::default();
        let mut ev = window_code(PEN, TouchPhase::Start, 40.0, 20.0);
        ev.extend(window_code(PEN, TouchPhase::End, 41.0, 20.0));
        let out = run(&mut tp, ev);
        assert_eq!(presses(&out), vec![(pos2(40.0, 20.0), true), (pos2(41.0, 20.0), false)]);
        assert_eq!(tp.owner(), None);
        // The touches are still there, for the page.
        assert_eq!(out.iter().filter(|e| matches!(e, Event::Touch { .. })).count(), 2);
    }

    #[test]
    fn a_resting_hand_does_not_keep_the_pen_from_tapping_buttons() {
        let mut tp = TouchPointer::default();
        // The palm lands on the toolbar first (not the page): it takes the pointer, as before…
        let out = run(&mut tp, window_code(3, TouchPhase::Start, 50.0, 30.0));
        assert_eq!(presses(&out), vec![(pos2(50.0, 30.0), true)]);
        // …then the pen taps a button: the window code sends only the touch (the palm has the
        // pointer), and the pen takes the pointer anyway.
        let mut ev = vec![touch(PEN, TouchPhase::Start, 20.0, 20.0)];
        ev.push(touch(PEN, TouchPhase::End, 20.0, 20.0));
        let out = run(&mut tp, ev);
        let p = presses(&out);
        // The palm's press is let go far away (no tap), then the pen presses and lets go.
        assert_eq!(p, vec![(AWAY, false), (pos2(20.0, 20.0), true), (pos2(20.0, 20.0), false)]);
        // The palm moving and lifting later changes nothing.
        let mut ev = window_code(3, TouchPhase::Move, 55.0, 35.0);
        ev.extend(window_code(3, TouchPhase::End, 55.0, 35.0));
        let out = run(&mut tp, ev);
        assert!(presses(&out).is_empty());
        assert!(!out.iter().any(|e| matches!(e, Event::PointerMoved(_))));
    }

    #[test]
    fn in_pen_only_mode_a_finger_on_the_page_leaves_the_pointer_alone() {
        let mut tp = TouchPointer::default();
        let out = run(&mut tp, window_code(0, TouchPhase::Start, 400.0, 300.0));
        assert!(presses(&out).is_empty());
        assert_eq!(tp.owner(), None);
        // The pen can tap a button meanwhile.
        let mut ev = vec![touch(PEN | 1, TouchPhase::Start, 20.0, 20.0)];
        ev.extend(window_code(0, TouchPhase::Move, 410.0, 300.0));
        ev.push(touch(PEN | 1, TouchPhase::End, 20.0, 20.0));
        let out = run(&mut tp, ev);
        assert_eq!(presses(&out), vec![(pos2(20.0, 20.0), true), (pos2(20.0, 20.0), false)]);
        // A finger on the toolbar does take the pointer.
        let out = run(&mut tp, window_code(2, TouchPhase::Start, 30.0, 20.0));
        assert_eq!(presses(&out), vec![(pos2(30.0, 20.0), true)]);
    }

    #[test]
    fn in_pen_only_mode_the_pen_on_the_page_leaves_the_pointer_alone() {
        let mut tp = TouchPointer::default();
        // The pen writes (or opens a text box) on the page: only its touches, no press or
        // release that could count as a tap on what it opened.
        let mut ev = window_code(PEN, TouchPhase::Start, 400.0, 300.0);
        ev.extend(window_code(PEN, TouchPhase::Move, 420.0, 310.0));
        ev.extend(window_code(PEN, TouchPhase::End, 420.0, 310.0));
        let out = run(&mut tp, ev);
        assert!(presses(&out).is_empty());
        assert!(!out.iter().any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerGone)));
        assert_eq!(out.iter().filter(|e| matches!(e, Event::Touch { .. })).count(), 3);
        assert_eq!(tp.owner(), None);
        // A finger holding a button keeps it while the pen writes on the page.
        run(&mut tp, window_code(2, TouchPhase::Start, 30.0, 20.0));
        let out = run(&mut tp, window_code(PEN | 1, TouchPhase::Start, 400.0, 300.0));
        assert!(presses(&out).is_empty());
        assert_eq!(tp.owner(), Some(2));
    }

    #[test]
    fn a_cancelled_touch_lets_go_without_a_tap() {
        let mut tp = TouchPointer::default();
        run(&mut tp, window_code(0, TouchPhase::Start, 30.0, 30.0));
        let out = run(&mut tp, window_code(0, TouchPhase::Cancel, 30.0, 30.0));
        assert_eq!(presses(&out), vec![(AWAY, false)]);
        assert_eq!(tp.owner(), None);
        assert!(tp.take_dropped());
        assert!(!tp.take_dropped());
    }

    #[test]
    fn a_cancelled_pen_keeps_its_line() {
        let mut tp = TouchPointer::default();
        run_in(&mut tp, window_code(PEN, TouchPhase::Start, 400.0, 300.0), false);
        let out = run_in(&mut tp, window_code(PEN, TouchPhase::Cancel, 400.0, 300.0), false);
        assert_eq!(presses(&out), vec![(AWAY, false)]);
        assert!(!tp.take_dropped());
    }

    #[test]
    fn a_lost_end_does_not_keep_the_pointer() {
        let mut tp = TouchPointer::default();
        run(&mut tp, window_code(0, TouchPhase::Start, 30.0, 30.0));
        // The same id comes down again: a new press.
        let out = run(&mut tp, window_code(0, TouchPhase::Start, 60.0, 30.0));
        assert_eq!(presses(&out), vec![(AWAY, false), (pos2(60.0, 30.0), true)]);
        // Going to the background lets go too.
        let out = run(&mut tp, vec![Event::WindowFocused(false)]);
        assert_eq!(presses(&out), vec![(AWAY, false)]);
        assert_eq!(tp.owner(), None);
    }

    #[test]
    fn a_second_finger_does_not_take_the_pointer() {
        let mut tp = TouchPointer::default();
        run(&mut tp, window_code(0, TouchPhase::Start, 30.0, 30.0));
        let out = run(&mut tp, window_code(1, TouchPhase::Start, 60.0, 30.0));
        assert!(presses(&out).is_empty());
        assert_eq!(tp.owner(), Some(0));
        let out = run(&mut tp, window_code(0, TouchPhase::Move, 35.0, 30.0));
        assert!(out.iter().any(|e| *e == Event::PointerMoved(pos2(35.0, 30.0))));
    }

    #[test]
    fn a_tap_on_a_button_takes_the_pointer_from_a_hand_on_the_page_whatever_it_is() {
        // Not "pen only" mode (no pen seen yet, say): a hand lands on the page and draws…
        let mut tp = TouchPointer::default();
        let out = run_in(&mut tp, window_code(0, TouchPhase::Start, 400.0, 300.0), false);
        assert_eq!(presses(&out), vec![(pos2(400.0, 300.0), true)]);
        // …a second finger on the page leaves it be (the first one may be writing)…
        let out = run_in(&mut tp, window_code(1, TouchPhase::Start, 500.0, 300.0), false);
        assert!(presses(&out).is_empty());
        // …but a tap on a button takes the pointer, even by a pen the screen calls a finger.
        let mut ev = vec![touch(2, TouchPhase::Start, 20.0, 20.0)];
        ev.push(touch(2, TouchPhase::End, 22.0, 20.0));
        let out = run_in(&mut tp, ev, false);
        assert_eq!(presses(&out), vec![(AWAY, false), (pos2(20.0, 20.0), true), (pos2(22.0, 20.0), false)]);
        // The finger's line on the page stays (it may have been meant).
        assert!(!tp.take_dropped());
    }

    #[test]
    fn the_pen_keeps_the_pointer_while_it_writes() {
        let mut tp = TouchPointer::default();
        // The pen writes on the page (not "pen only" mode: through the pointer)…
        run_in(&mut tp, window_code(PEN, TouchPhase::Start, 400.0, 300.0), false);
        // …and the side of the hand brushes the toolbar: the line goes on.
        let out = run_in(&mut tp, window_code(3, TouchPhase::Start, 20.0, 20.0), false);
        assert!(presses(&out).is_empty());
        assert_eq!(tp.owner(), Some(PEN));
        // The pen also takes the pointer from a hand that came first, on the page too.
        let mut tp = TouchPointer::default();
        run_in(&mut tp, window_code(3, TouchPhase::Start, 500.0, 300.0), false);
        let out = run_in(&mut tp, window_code(PEN, TouchPhase::Start, 400.0, 300.0), false);
        assert_eq!(presses(&out), vec![(AWAY, false), (pos2(400.0, 300.0), true)]);
        // What the hand drew goes.
        assert!(tp.take_dropped());
    }

    #[test]
    fn other_events_pass_through_in_order() {
        let mut tp = TouchPointer::default();
        // A mouse's own pointer events aren't a touch's: they stay.
        let ev = vec![Event::Text("a".into()), Event::PointerMoved(pos2(1.0, 1.0)), Event::Copy];
        let out = run(&mut tp, ev.clone());
        assert_eq!(out, ev);
        // The ones made from a touch go, and come back from the touch itself.
        let mut ev = vec![Event::Text("b".into())];
        ev.extend(window_code(PEN, TouchPhase::Start, 5.0, 5.0));
        ev.push(Event::Copy);
        let out = run(&mut tp, ev);
        assert_eq!(out.first(), Some(&Event::Text("b".into())));
        assert_eq!(out.last(), Some(&Event::Copy));
        assert_eq!(presses(&out), vec![(pos2(5.0, 5.0), true)]);
    }

    #[test]
    fn a_finger_on_the_case_leaves_the_pointer_to_the_pen() {
        for pen_only in [true, false] {
            let mut tp = TouchPointer::default();
            assert!(presses(&run_in(&mut tp, window_code(1, TouchPhase::Start, 40.0, 1100.0), pen_only)).is_empty());
            assert_eq!(tp.owner(), None);
            // The pen taps a button meanwhile, and the finger lets go: nothing more.
            let mut ev = vec![touch(PEN, TouchPhase::Start, 20.0, 20.0), touch(PEN, TouchPhase::End, 20.0, 20.0)];
            ev.extend(window_code(1, TouchPhase::End, 40.0, 1100.0));
            assert_eq!(presses(&run_in(&mut tp, ev, pen_only)), vec![(pos2(20.0, 20.0), true), (pos2(20.0, 20.0), false)]);
            // The pen on the case is no pointer either, and doesn't take it from a finger.
            run_in(&mut tp, window_code(2, TouchPhase::Start, 50.0, 30.0), pen_only);
            assert!(presses(&run_in(&mut tp, vec![touch(PEN, TouchPhase::Start, 40.0, 1100.0)], pen_only)).is_empty());
            assert_eq!(tp.owner(), Some(2));
        }
    }
}
