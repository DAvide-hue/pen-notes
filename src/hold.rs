//! Holding a pen of the case while writing: it's in use until it's let go, then the one before is
//! back. A tap picks it for good. One thing is held at a time: a second finger changes nothing.

use crate::desk::Picked;

/// What holds a pen: a touch (or the mouse), or a number key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Touch(u64),
    Key(u8),
}

/// What letting go does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    Nothing,
    /// A tap: it stays picked.
    Stay,
    /// A tap on the one that was picked already.
    OpenCard,
    /// It was used while held: back to the one before.
    Back(Picked),
}

#[derive(Clone, Copy, Debug)]
struct Held {
    by: By,
    slot: Picked,
    was: Picked,
    used: bool,
}

/// What is held now, if anything.
#[derive(Default, Debug)]
pub struct Hold {
    held: Option<Held>,
}

impl Hold {
    /// `slot` is pressed while `picked` is in use: gives what to pick now, or nothing when
    /// something is held already (or a key repeats).
    pub fn down(&mut self, by: By, slot: Picked, picked: Picked) -> Option<Picked> {
        match self.held {
            Some(h) if h.by != by || matches!(by, By::Key(_)) => None,
            _ => {
                self.held = Some(Held { by, slot, was: picked, used: false });
                Some(slot)
            }
        }
    }

    /// The page is being written on, erased or selected.
    pub fn stroke_began(&mut self) {
        if let Some(h) = &mut self.held {
            h.used = true;
        }
    }

    pub fn up(&mut self, by: By) -> Up {
        match self.held.take_if(|h| h.by == by) {
            None => Up::Nothing,
            Some(h) if h.used => Up::Back(h.was),
            Some(h) if h.slot == h.was => Up::OpenCard,
            Some(_) => Up::Stay,
        }
    }

    /// Android took the touch away, or the app is no longer in front: gives what to go back to.
    pub fn cancel(&mut self) -> Option<Picked> {
        self.held.take().map(|h| h.was)
    }

    /// Whether this is what holds it.
    pub fn is_by(&self, by: By) -> bool {
        self.held.is_some_and(|h| h.by == by)
    }

    /// Whether a touch holds it.
    pub fn by_touch(&self) -> bool {
        self.held.is_some_and(|h| matches!(h.by, By::Touch(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEN: Picked = Picked::Slot(0);
    const MARKER: Picked = Picked::Slot(3);
    const FINGER: By = By::Touch(1);

    #[test]
    fn holding_and_writing_goes_back() {
        let mut h = Hold::default();
        assert_eq!(h.down(FINGER, MARKER, PEN), Some(MARKER));
        h.stroke_began();
        assert_eq!(h.up(FINGER), Up::Back(PEN));
        assert_eq!(h.up(FINGER), Up::Nothing);
    }

    #[test]
    fn a_tap_stays() {
        let mut h = Hold::default();
        h.down(FINGER, MARKER, PEN);
        assert_eq!(h.up(FINGER), Up::Stay);
        // What is written later has nothing to do with it.
        h.stroke_began();
        assert_eq!(h.up(FINGER), Up::Nothing);
    }

    #[test]
    fn a_tap_on_the_picked_one_opens_its_card() {
        let mut h = Hold::default();
        assert_eq!(h.down(FINGER, PEN, PEN), Some(PEN));
        assert_eq!(h.up(FINGER), Up::OpenCard);
    }

    #[test]
    fn holding_the_picked_one_and_writing_opens_nothing() {
        let mut h = Hold::default();
        h.down(FINGER, PEN, PEN);
        h.stroke_began();
        assert_eq!(h.up(FINGER), Up::Back(PEN));
    }

    #[test]
    fn a_second_finger_changes_nothing() {
        let mut h = Hold::default();
        h.down(FINGER, MARKER, PEN);
        assert_eq!(h.down(By::Touch(2), Picked::Slot(4), MARKER), None);
        assert_eq!(h.up(By::Touch(2)), Up::Nothing);
        h.stroke_began();
        assert_eq!(h.up(FINGER), Up::Back(PEN));
    }

    #[test]
    fn a_cancelled_hold_goes_back() {
        let mut h = Hold::default();
        h.down(FINGER, MARKER, PEN);
        assert_eq!(h.cancel(), Some(PEN));
        h.down(FINGER, MARKER, PEN);
        h.stroke_began();
        assert_eq!(h.cancel(), Some(PEN));
        assert_eq!(h.cancel(), None);
        assert_eq!(h.up(FINGER), Up::Nothing);
    }

    #[test]
    fn a_repeated_key_is_one_press() {
        let mut h = Hold::default();
        assert_eq!(h.down(By::Key(4), MARKER, PEN), Some(MARKER));
        assert_eq!(h.down(By::Key(4), MARKER, MARKER), None);
        assert_eq!(h.up(By::Key(4)), Up::Stay);
    }

    /// The same touch coming down again: its lift got lost, it isn't held any more.
    #[test]
    fn a_lost_lift_does_not_lock_the_case() {
        let mut h = Hold::default();
        h.down(FINGER, MARKER, PEN);
        assert_eq!(h.down(FINGER, PEN, MARKER), Some(PEN));
        assert_eq!(h.up(FINGER), Up::Stay);
    }
}
