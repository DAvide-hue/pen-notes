//! What this device remembers, apart from the notebooks: the open tabs and where each notebook was
//! left, the pen case, the writing hand, the last paper. Kept in a file of its own (`desk.json`),
//! never synced, and never in the way of opening the notebooks.

use crate::model::{Brush, DEFAULT_THICKNESS_STEP, HIGHLIGHTER_COLORS, PAGE_COLORS, PEN_COLORS, PEN_WIDTHS, Pattern};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Notebooks open at the same time, at most.
pub const MAX_TABS: usize = 8;
/// Things in the pen case, at most (the `···` slot is not one of them).
pub const MAX_SLOTS: usize = 8;

/// One thing in the pen case, with its own settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Slot {
    Pen { brush: Brush, color: [u8; 4], step: usize },
    Highlighter { color: [u8; 4], step: usize },
    Eraser { precise: bool, step: usize },
    Lasso { rect: bool },
}

impl Slot {
    /// The case always has one of these, and only one.
    pub fn is_fixed(&self) -> bool {
        matches!(self, Slot::Eraser { .. } | Slot::Lasso { .. })
    }
}

/// The tools behind the `···` slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum More {
    Hand,
    Text,
    Ruler,
    Laser,
}

/// What is in use: something in the case, or a tool behind `···`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Picked {
    Slot(usize),
    More(More),
}

/// Where a notebook was left: the page in view, the point of it at the top of the view, halfway across (page
/// points) and the zoom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Place {
    /// This place, if its page is one of those shown; else the top of the nearest one.
    pub fn within(self, shown: &[usize]) -> Place {
        match shown.iter().copied().min_by_key(|p| p.abs_diff(self.page)) {
            Some(p) if p != self.page => Place { page: p, y: 0.0, ..self },
            _ => self,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    /// The open notebooks (ids), in the order they were opened.
    pub tabs: Vec<String>,
    pub current: Option<String>,
    /// The open notebooks again, the one used last at the end.
    pub used: Vec<String>,
    pub places: HashMap<String, Place>,
    pub case: Vec<Slot>,
    pub picked: Picked,
    pub pressure: bool,
    pub left_handed: bool,
    /// The paper last chosen, for new notebooks.
    pub paper: (Pattern, [u8; 4]),
    /// A red margin on ruled pages.
    pub margin: bool,
    /// Notebooks made with one tap and the name they got: left untouched, they go away.
    pub fresh: HashMap<String, String>,
    /// How many times the tour changed for people who had already seen it (0: the old one).
    pub tour_seen: u8,
    /// Once a day, ask GitHub whether there is a newer version.
    pub check_updates: bool,
    /// When that was last done (milliseconds; 0: never).
    pub updates_checked: i64,
    /// The latest version GitHub told of, and the one the person was told about.
    pub latest_version: String,
    pub told_version: String,
}

impl Default for Desk {
    fn default() -> Self {
        let pen = |color, step| Slot::Pen { brush: Brush::Felt, color, step };
        Self {
            tabs: Vec::new(),
            current: None,
            used: Vec::new(),
            places: HashMap::new(),
            case: vec![
                pen(PEN_COLORS[0], DEFAULT_THICKNESS_STEP),
                pen(PEN_COLORS[2], DEFAULT_THICKNESS_STEP),
                pen(PEN_COLORS[6], DEFAULT_THICKNESS_STEP + 1),
                Slot::Highlighter { color: HIGHLIGHTER_COLORS[0], step: DEFAULT_THICKNESS_STEP },
                Slot::Eraser { precise: false, step: DEFAULT_THICKNESS_STEP },
                Slot::Lasso { rect: false },
            ],
            picked: Picked::Slot(0),
            pressure: true,
            left_handed: false,
            paper: (Pattern::Lines, PAGE_COLORS[0].0),
            margin: true,
            fresh: HashMap::new(),
            tour_seen: 0,
            check_updates: true,
            updates_checked: 0,
            latest_version: String::new(),
            told_version: String::new(),
        }
    }
}

impl Desk {
    /// From the file's text. Never fails: what can't be read becomes the usual desk.
    pub fn read(text: &str) -> Desk {
        let mut d: Desk = serde_json::from_str(text).unwrap_or_default();
        d.tidy();
        d
    }

    /// Puts right what a damaged or hand-edited file could have wrong.
    pub fn tidy(&mut self) {
        let usual = Desk::default();
        let (mut eraser, mut lasso) = (None, None);
        let mut rest = Vec::new();
        for s in self.case.drain(..) {
            let at = rest.len();
            match s {
                Slot::Eraser { .. } if eraser.is_none() => eraser = Some((at, s)),
                Slot::Lasso { .. } if lasso.is_none() => lasso = Some((at, s)),
                Slot::Eraser { .. } | Slot::Lasso { .. } => continue,
                _ => {}
            }
            rest.push(s);
        }
        // Too many: the last pens go, not the eraser or the lasso.
        let no_pen = !rest.iter().any(|s| matches!(s, Slot::Pen { .. }));
        let missing = eraser.is_none() as usize + lasso.is_none() as usize + no_pen as usize;
        while rest.len() + missing > MAX_SLOTS {
            match rest.iter().rposition(|s| !s.is_fixed()) {
                Some(i) => rest.remove(i),
                None => break,
            };
        }
        if no_pen {
            rest.insert(0, usual.case[0]);
        }
        if eraser.is_none() {
            rest.extend(usual.case.iter().filter(|s| matches!(s, Slot::Eraser { .. })));
        }
        if lasso.is_none() {
            rest.extend(usual.case.iter().filter(|s| matches!(s, Slot::Lasso { .. })));
        }
        for s in &mut rest {
            if let Slot::Pen { step, .. } | Slot::Highlighter { step, .. } | Slot::Eraser { step, .. } = s {
                *step = (*step).min(PEN_WIDTHS.len() - 1);
            }
        }
        self.case = rest;
        if matches!(self.picked, Picked::Slot(i) if i >= self.case.len()) {
            self.picked = Picked::Slot(0);
        }
        let mut seen = HashSet::new();
        self.tabs.retain(|t| seen.insert(t.clone()));
        self.tabs.truncate(MAX_TABS);
        let tabs = self.tabs.clone();
        self.used.retain(|t| tabs.contains(t));
    }

    /// Moves something to another place in the case; what is picked stays picked. Gives the new
    /// place of each.
    pub fn move_slot(&mut self, from: usize, to: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.case.len()).collect();
        if from < self.case.len() && to < self.case.len() {
            let s = self.case.remove(from);
            self.case.insert(to, s);
            let i = order.remove(from);
            order.insert(to, i);
        }
        let new: Vec<usize> = (0..order.len()).map(|old| order.iter().position(|o| *o == old).unwrap_or(old)).collect();
        if let Picked::Slot(i) = &mut self.picked {
            *i = new.get(*i).copied().unwrap_or(0);
        }
        new
    }

    /// The eraser, the lasso and the last pen stay in the case.
    pub fn can_remove(&self, i: usize) -> bool {
        let pens = self.case.iter().filter(|s| matches!(s, Slot::Pen { .. })).count();
        match self.case.get(i) {
            Some(Slot::Pen { .. }) => pens > 1,
            Some(s) => !s.is_fixed(),
            None => false,
        }
    }

    pub fn remove_slot(&mut self, i: usize) -> bool {
        if !self.can_remove(i) {
            return false;
        }
        self.case.remove(i);
        if let Picked::Slot(p) = self.picked {
            let pen = self.case.iter().position(|s| matches!(s, Slot::Pen { .. })).unwrap_or(0);
            self.picked = Picked::Slot(if p == i { pen } else { p - (p > i) as usize });
        }
        true
    }

    /// Puts another pen after the pens, or a highlighter after everything one writes with. Gives
    /// its place, if there was room.
    pub fn add_slot(&mut self, s: Slot) -> Option<usize> {
        if self.case.len() >= MAX_SLOTS {
            return None;
        }
        let pen = matches!(s, Slot::Pen { .. });
        let at = self.case.iter().rposition(|o| if pen { matches!(o, Slot::Pen { .. }) } else { !o.is_fixed() }).map_or(0, |i| i + 1);
        self.case.insert(at, s);
        if let Picked::Slot(p) = &mut self.picked {
            *p += (*p >= at) as usize;
        }
        Some(at)
    }

    /// Opens a notebook's tab (at the end, if it's a new one) and makes it the current one. Gives
    /// the tab closed to make room: the one unused for longest.
    pub fn open_tab(&mut self, id: &str) -> Option<String> {
        self.used.retain(|u| u != id);
        let mut closed = None;
        if !self.tabs.iter().any(|t| t == id) {
            if self.tabs.len() >= MAX_TABS {
                let oldest = self.tabs.iter().min_by_key(|t| self.used.iter().position(|u| u == *t).map_or(0, |i| i + 1)).cloned();
                if let Some(old) = &oldest {
                    self.tabs.retain(|t| t != old);
                    self.used.retain(|t| t != old);
                }
                closed = oldest;
            }
            self.tabs.push(id.to_owned());
        }
        self.used.push(id.to_owned());
        self.current = Some(id.to_owned());
        closed
    }

    /// Closes a tab. Gives the one to show: the current one, or, if that is the one closed, its
    /// neighbour on the right (else on the left).
    pub fn close_tab(&mut self, id: &str) -> Option<String> {
        let at = self.tabs.iter().position(|t| t == id);
        self.tabs.retain(|t| t != id);
        self.used.retain(|t| t != id);
        if self.current.as_deref() == Some(id) {
            self.current = at.and_then(|i| self.tabs.get(i).or_else(|| self.tabs.last())).cloned();
        }
        self.current.clone()
    }

    /// Forgets the notebooks that aren't `here` any more (deleted, here or on another device).
    pub fn prune(&mut self, here: &HashSet<String>) {
        let gone: Vec<String> = self.tabs.iter().chain(self.current.iter()).filter(|t| !here.contains(*t)).cloned().collect();
        for id in gone {
            self.close_tab(&id);
        }
        self.places.retain(|id, _| here.contains(id));
        self.fresh.retain(|id, _| here.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_tabs(ids: &[&str]) -> Desk {
        let mut d = Desk::default();
        for id in ids {
            assert_eq!(d.open_tab(id), None);
        }
        d
    }

    #[test]
    fn a_damaged_file_gives_the_usual_desk() {
        assert_eq!(Desk::read("{oops"), Desk::default());
        assert_eq!(Desk::read(r#"{"case":[{"Airbrush":{"size":3}}]}"#), Desk::default());
    }

    #[test]
    fn what_is_saved_is_read_back() {
        let mut d = with_tabs(&["a", "b"]);
        d.places.insert("a".into(), Place { page: 3, x: 1.0, y: 2.0, zoom: 1.5 });
        d.picked = Picked::More(More::Text);
        assert_eq!(Desk::read(&serde_json::to_string(&d).unwrap()), d);
    }

    #[test]
    fn an_older_file_gets_the_new_fields() {
        let d = Desk::read(r#"{"left_handed":true}"#);
        assert!(d.left_handed && d.pressure && d.margin);
        assert_eq!(d.case.len(), 6);
    }

    #[test]
    fn the_ninth_tab_closes_the_one_unused_longest() {
        let mut d = with_tabs(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        assert_eq!(d.open_tab("a"), None);
        assert_eq!(d.open_tab("i"), Some("b".into()));
        assert_eq!(d.tabs, ["a", "c", "d", "e", "f", "g", "h", "i"]);
        assert_eq!(d.current.as_deref(), Some("i"));
    }

    #[test]
    fn opening_an_open_tab_moves_nothing() {
        let mut d = with_tabs(&["a", "b", "c"]);
        d.open_tab("a");
        assert_eq!(d.tabs, ["a", "b", "c"]);
        assert_eq!(d.current.as_deref(), Some("a"));
    }

    #[test]
    fn closing_a_tab_shows_its_neighbour() {
        let mut d = with_tabs(&["a", "b", "c"]);
        d.open_tab("b");
        assert_eq!(d.close_tab("b"), Some("c".into()));
        assert_eq!(d.close_tab("c"), Some("a".into()));
        assert_eq!(d.close_tab("a"), None);
        assert_eq!(d.current, None);
    }

    #[test]
    fn closing_another_tab_stays_here() {
        let mut d = with_tabs(&["a", "b", "c"]);
        assert_eq!(d.close_tab("a"), Some("c".into()));
        assert_eq!(d.current.as_deref(), Some("c"));
    }

    #[test]
    fn notebooks_that_are_gone_leave() {
        let mut d = with_tabs(&["a", "b", "c"]);
        d.open_tab("b");
        for id in ["a", "b", "x"] {
            d.places.insert(id.into(), Place { page: 0, x: 0.0, y: 0.0, zoom: 1.0 });
            d.fresh.insert(id.into(), "Notebook 1".into());
        }
        d.prune(&["a", "c"].map(String::from).into());
        assert_eq!(d.tabs, ["a", "c"]);
        assert_eq!(d.current.as_deref(), Some("c"));
        assert_eq!(d.places.keys().collect::<Vec<_>>(), ["a"]);
        assert_eq!(d.fresh.keys().collect::<Vec<_>>(), ["a"]);
        assert!(!d.used.contains(&"b".to_string()));
    }

    #[test]
    fn the_case_always_has_an_eraser_and_a_lasso() {
        let pen = Slot::Pen { brush: Brush::Felt, color: PEN_COLORS[0], step: 99 };
        for case in [vec![], vec![pen; 12]] {
            let mut d = Desk { case, picked: Picked::Slot(11), ..Default::default() };
            d.tidy();
            assert!(d.case.len() <= MAX_SLOTS);
            assert_eq!(d.case.iter().filter(|s| matches!(s, Slot::Eraser { .. })).count(), 1);
            assert_eq!(d.case.iter().filter(|s| matches!(s, Slot::Lasso { .. })).count(), 1);
            assert!(matches!(d.picked, Picked::Slot(i) if i < d.case.len()));
            assert!(d.case.iter().all(|s| !matches!(s, Slot::Pen { step, .. } if *step >= PEN_WIDTHS.len())));
        }
    }

    #[test]
    fn a_place_past_the_end_goes_to_the_last_page() {
        let p = Place { page: 40, x: 5.0, y: 300.0, zoom: 2.0 };
        let all: Vec<usize> = (0..=9).collect();
        assert_eq!(p.within(&all), Place { page: 9, x: 5.0, y: 0.0, zoom: 2.0 });
    }

    #[test]
    fn a_hidden_page_gives_way_to_the_nearest_shown() {
        let p = Place { page: 5, x: 0.0, y: 300.0, zoom: 1.0 };
        assert_eq!(p.within(&[1, 4, 9]).page, 4);
        assert_eq!(p.within(&[1, 5, 9]), p);
        assert_eq!(p.within(&[]), p);
    }

    #[test]
    fn arranging_the_case_keeps_what_is_picked() {
        let mut d = Desk::default();
        let marker = d.case[3];
        d.picked = Picked::Slot(3);
        assert_eq!(d.move_slot(3, 0), [1, 2, 3, 0, 4, 5]);
        assert_eq!((d.case[0], d.picked), (marker, Picked::Slot(0)));
        // Another one moves across it.
        d.move_slot(4, 0);
        assert_eq!(d.picked, Picked::Slot(1));
        d.move_slot(9, 0);
        assert_eq!(d.case.len(), 6);
    }

    #[test]
    fn the_eraser_the_lasso_and_the_last_pen_stay_in_the_case() {
        let mut d = Desk::default();
        assert!(!d.can_remove(4) && !d.can_remove(5));
        d.picked = Picked::Slot(5);
        assert!(d.remove_slot(0));
        assert_eq!(d.picked, Picked::Slot(4));
        assert!(d.remove_slot(0));
        // One pen is left, then the highlighter, the eraser and the lasso.
        assert!(!d.remove_slot(0));
        assert!(d.remove_slot(1));
        assert_eq!(d.case.len(), 3);
        assert_eq!(d.picked, Picked::Slot(2));
        // Taking away what is picked picks the first pen.
        let mut d = Desk::default();
        d.picked = Picked::Slot(1);
        d.remove_slot(1);
        assert_eq!(d.picked, Picked::Slot(0));
    }

    #[test]
    fn a_new_pen_goes_after_the_pens() {
        let mut d = Desk::default();
        let pen = d.case[1];
        d.picked = Picked::Slot(4);
        assert_eq!(d.add_slot(pen), Some(3));
        assert_eq!((d.case[3], d.case.len(), d.picked), (pen, 7, Picked::Slot(5)));
        d.add_slot(pen);
        assert_eq!(d.add_slot(pen), None);
        assert_eq!(d.case.len(), MAX_SLOTS);
    }

    #[test]
    fn a_case_without_pens_gets_one() {
        let d = Desk::read(r#"{"case":[{"Lasso":{"rect":true}}]}"#);
        assert!(matches!(d.case[0], Slot::Pen { .. }));
        assert_eq!(d.case.len(), 3);
        let marker = r#"{"Highlighter":{"color":[1,2,3,255],"step":1}}"#;
        let d = Desk::read(&format!(r#"{{"case":[{}]}}"#, [marker; 9].join(",")));
        assert!(d.case.len() == MAX_SLOTS && matches!(d.case[0], Slot::Pen { .. }));
    }
}
