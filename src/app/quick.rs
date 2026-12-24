//! The quick menu at the pen: a tap with the pen's side button held (or a right-click) brings the
//! pens of the case, Undo, Paste and Select all to where the hand already is. Dragging with the
//! button held erases.

use super::*;
use crate::desk::Picked;

const COLUMNS: usize = 3;
const CELL: Vec2 = vec2(case::CASE_W, 46.0);
const WORDS_H: f32 = 42.0;

/// Whether the pen, its side button held, has gone far enough from where it came down to be
/// erasing instead of tapping (screen points).
fn button_drag(at: Pos2, now_at: Pos2) -> bool {
    (now_at - at).length() > 16.0
}

/// Where a menu of this size goes for a pen at `p`: above it (the hand is below), else under it,
/// else beside it; always inside the view.
fn place(view: Rect, p: Pos2, size: Vec2) -> Rect {
    const GAP: f32 = 14.0;
    let v = view.shrink(6.0);
    let left = (p.x - size.x / 2.0).clamp(v.left(), (v.right() - size.x).max(v.left()));
    let top = if p.y - GAP - size.y >= v.top() {
        p.y - GAP - size.y
    } else if p.y + GAP + size.y <= v.bottom() {
        p.y + GAP
    } else {
        let side = if p.x - GAP - size.x >= v.left() { p.x - GAP - size.x } else { (p.x + GAP).min(v.right() - size.x).max(v.left()) };
        return Rect::from_min_size(pos2(side, (p.y - size.y / 2.0).clamp(v.top(), (v.bottom() - size.y).max(v.top()))), size);
    };
    Rect::from_min_size(pos2(left, top), size)
}

impl PenNotesApp {
    /// The pen moves with its side button held: once it's no tap, it erases all it went over.
    pub(super) fn drag_button(&mut self, p: Pos2, view: Rect, now: f64, dt: f32) {
        let Some(Active::ButtonDown { page, at, path }) = &mut self.active else { return };
        path.push(p);
        if !button_drag(*at, p) {
            return;
        }
        let (page, path) = (*page, std::mem::take(path));
        self.hold.stroke_began();
        self.selection = None;
        self.take_eraser();
        let q = self.page_xf(view, page).to_page(path[0]);
        self.active = Some(Active::Erase { page, last: q, before: self.nb().pages[page].clone() });
        self.erase(page, q, q);
        for p in &path[1..] {
            self.drag_to(*p, view, now, dt, None);
        }
    }

    pub(super) fn right_click(&mut self, view: Rect, p: Pos2) {
        let Some(page) = self.page_at(view, p) else { return };
        let q = self.page_xf(view, page).to_page(p);
        if !self.in_selection(page, q) {
            self.open_quick_menu(page, q);
        }
    }

    /// Opens at `q` (page points), leaving a selection only if it's there.
    pub(super) fn open_quick_menu(&mut self, page: usize, q: Pos2) {
        if !self.in_selection(page, q) {
            self.selection = None;
        }
        self.close_menus();
        self.case.card = None;
        self.quick_menu = Some((page, q));
    }

    fn in_selection(&self, page: usize, q: Pos2) -> bool {
        self.selection.as_ref().is_some_and(|s| s.page == page && self.nb().pages.get(page).and_then(|pg| selection_bounds(pg, s)).is_some_and(|b| b.contains(q)))
    }

    pub(super) fn show_quick_menu(&mut self, ctx: &egui::Context, view: Rect, now: f64) {
        let Some((page, q)) = self.quick_menu.filter(|(page, _)| *page < self.nb().pages.len()) else {
            self.quick_menu = None;
            return;
        };
        let p = self.page_xf(view, page).to_screen(q.x, q.y);
        if !view.contains(p) {
            self.quick_menu = None;
            return;
        }
        #[derive(Clone, Copy)]
        enum Do {
            Pick(usize),
            Undo,
            Paste,
            SelectAll,
        }
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let slots = self.desk.case.len();
        let rows = slots.div_ceil(COLUMNS) as f32;
        let r = place(view, p, vec2(COLUMNS as f32 * CELL.x + 2.0, rows * CELL.y + WORDS_H + 2.0));
        let mut words = vec![(Do::Undo, "Undo", self.undo.has(&self.nb().id, false))];
        if self.ink_clipboard.is_some() {
            words.push((Do::Paste, "Paste", true));
        }
        words.push((Do::SelectAll, "Select all", true));
        let mut chosen = None;
        egui::Area::new(egui::Id::unique("quick-menu")).order(egui::Order::Foreground).fixed_pos(r.min).constrain(false).show(ctx, |ui| {
            ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().rect(r, 0.0, t.desk, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            let inside = r.shrink(1.0);
            for (i, s) in self.desk.case.iter().enumerate() {
                let cell = Rect::from_min_size(inside.min + vec2((i % COLUMNS) as f32 * CELL.x, (i / COLUMNS) as f32 * CELL.y), CELL);
                let resp = ui.interact(cell, ui.scope_id().with(("slot", i)), Sense::click()).on_hover_text(case::slot_name(s));
                let picked = self.desk.picked == Picked::Slot(i);
                if picked {
                    paint_picked(ui.painter(), cell.shrink(2.0), &t);
                } else if resp.hovered() || resp.is_pointer_button_down_on() {
                    ui.painter().rect_filled(cell.shrink(2.0), 0.0, t.hover);
                }
                case::draw_slot(&ui.painter_at(cell.shrink(3.0)), cell.translate(vec2(8.0, 0.0)), s, false, false, dark);
                if resp.clicked() {
                    chosen = Some(Do::Pick(i));
                }
            }
            let y = inside.bottom() - WORDS_H;
            ui.painter().hline(inside.x_range(), y, egui::Stroke::new(1.0, t.line));
            let w = inside.width() / words.len() as f32;
            for (k, (what, text, on)) in words.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(inside.left() + k as f32 * w, y), vec2(w, WORDS_H));
                let resp = ui.interact(cell, ui.scope_id().with(("word", k)), if *on { Sense::click() } else { Sense::hover() });
                if *on && (resp.hovered() || resp.is_pointer_button_down_on()) {
                    ui.painter().rect_filled(cell.shrink(2.0), 0.0, t.hover);
                }
                ui.painter().text(cell.center(), Align2::CENTER_CENTER, *text, ui_font(14.0), if *on { t.on_desk } else { t.on_desk.gamma_multiply(0.45) });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, *on, *text));
                if resp.clicked() {
                    chosen = Some(*what);
                }
            }
        });
        self.menu_rects.push(r);
        let Some(what) = chosen else { return };
        self.close_menus();
        match what {
            Do::Pick(i) => self.pick(Picked::Slot(i)),
            Do::Undo => self.undo_redo(false, now),
            Do::Paste => self.paste_ink_at(page, Some(q), now),
            Do::SelectAll => self.select_all(page),
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_button_tap_that_slides_a_little_is_still_a_tap() {
        let at = pos2(300.0, 200.0);
        assert!(!button_drag(at, at + vec2(10.0, 0.0)));
        assert!(!button_drag(at, at + vec2(-7.0, 7.0)));
        assert!(button_drag(at, at + vec2(0.0, 17.0)));
    }

    #[test]
    fn the_menu_stays_in_view_and_off_the_pen() {
        let view = Rect::from_min_max(pos2(76.0, 46.0), pos2(1200.0, 700.0));
        let size = vec2(260.0, 200.0);
        for p in [pos2(80.0, 50.0), pos2(1198.0, 698.0), pos2(600.0, 400.0), pos2(1198.0, 50.0), pos2(80.0, 698.0)] {
            let r = place(view, p, size);
            assert!(view.contains_rect(r), "{r:?} for {p:?}");
            assert!(!r.contains(p), "under the pen: {r:?} for {p:?}");
        }
    }
}
