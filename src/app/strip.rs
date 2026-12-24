//! The page numbers down the edge by the writing hand, the menu of a page, and all the pages as
//! small pictures.

use super::*;
use crate::resting::{LiftTap, Lifted};
use case::Card;
use icons::{Icon, draw_icon};

pub(super) const STRIP_W: f32 = 48.0;
const ROW: f32 = 31.0;
const END: f32 = 48.0;

/// The strip as it is on the screen.
#[derive(Default)]
pub(super) struct Strip {
    rect: Option<Rect>,
    /// The page numbers, between the flag (while only flagged pages show) and `+`.
    numbers: Option<Rect>,
    scroll: f32,
    /// What it last scrolled to: the slot in view, how many there are, the height.
    seen: Option<(usize, usize, f32)>,
    lift: LiftTap,
    /// A finger's tap that Android cancelled: it counts at this time, unless the pen comes first
    /// (then it was the writing hand).
    pub doubtful: Option<(Pos2, f64)>,
    /// The page button is pressed by the hand that writes.
    hand_on_button: bool,
    /// The small pictures of all the pages cover the page.
    pub all_pages: bool,
    all_pages_new: bool,
    /// Where the menu of a page opens.
    pub menu_at: Option<(Align2, Pos2)>,
}

impl Strip {
    /// Another notebook, or all the numbers changed: find the page in view again.
    pub fn scroll_to_view(&mut self) {
        self.seen = None;
    }

    /// A narrow window has no strip (see `page_button`).
    pub fn hide(&mut self) {
        (self.rect, self.numbers) = (None, None);
    }
}

/// How long a doubtful tap waits for the pen.
const DOUBTFUL_SECS: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Page(usize, Rect),
    AllAgain,
    Plus,
}

impl PenNotesApp {
    /// The slots in view: one page, or two side by side.
    fn slots_in_view(&self) -> std::ops::Range<usize> {
        if !self.last_view.is_positive() {
            return 0..self.cols();
        }
        let slot = self.slot_of(self.current_page(self.last_view)).unwrap_or(0);
        slot..slot + self.cols()
    }

    fn strip_spot(&self, p: Pos2) -> Option<Spot> {
        let (rect, numbers) = (self.strip.rect?, self.strip.numbers?);
        if !rect.contains(p) {
            return None;
        }
        if p.y >= numbers.bottom() {
            return Some(Spot::Plus);
        }
        if p.y < numbers.top() {
            return Some(Spot::AllAgain);
        }
        let slot = ((p.y - numbers.top() + self.strip.scroll) / ROW) as usize;
        let page = self.page_in_slot(slot)?;
        let top = numbers.top() + slot as f32 * ROW - self.strip.scroll;
        Some(Spot::Page(page, Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), ROW))))
    }

    /// The strip reads its touches itself: the pointer has nothing to do there.
    pub(super) fn on_strip(&self, ctx: &egui::Context, p: Pos2) -> bool {
        self.strip.rect.is_some_and(|r| r.contains(p)) && !self.overlay_blocks(p) && !ui_open(ctx) && !ui_at(ctx, p)
    }

    /// Android: fingers (and the pen) on the strip, one by one. The writing hand rests here, so
    /// a finger counts only when it lifts, and not while the pen writes.
    pub(super) fn strip_input(&mut self, ctx: &egui::Context, now: f64, events: &[egui::Event]) {
        if !on_android() {
            return;
        }
        // The pen coming down in this same frame counts too (on e-ink a frame can last long).
        let pen_lands = events.iter().any(|e| matches!(*e, egui::Event::Touch { id, phase: egui::TouchPhase::Start, pos, .. } if !touch_is_finger(id.0) && !self.on_strip(ctx, pos)));
        if pen_lands || self.pen_touch.is_some() || pen_hovering() {
            self.strip.doubtful = None;
        }
        if let Some((at, when)) = self.strip.doubtful {
            if now >= when {
                self.strip.doubtful = None;
                self.strip_tap(at, now);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(when - now));
            }
        }
        for e in events {
            let egui::Event::Touch { id: egui::TouchId(id), phase, pos, .. } = *e else { continue };
            let pen = !touch_is_finger(id);
            match phase {
                egui::TouchPhase::Start if self.on_strip(ctx, pos) => {
                    if pen {
                        self.strip.lift.down(id, pos, now, false, f64::NEG_INFINITY);
                    } else {
                        self.strip.lift.down(id, pos, now, pen_lands || self.pen_touch.is_some() || self.active.is_some(), self.pen_on_t);
                    }
                }
                egui::TouchPhase::Start => {
                    if pen {
                        self.strip.lift.pen_came_down();
                    }
                }
                egui::TouchPhase::Move => self.strip.scroll -= self.strip.lift.moved(id, pos),
                egui::TouchPhase::End | egui::TouchPhase::Cancel => match self.strip.lift.up(id, now, phase == egui::TouchPhase::Cancel) {
                    Lifted::Nothing => {}
                    Lifted::Tap(at) if !pen && self.edge_touches.was_cancelled(id) => {
                        self.strip.doubtful = Some((at, now + DOUBTFUL_SECS));
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(DOUBTFUL_SECS));
                    }
                    Lifted::Held(_) if !pen && self.edge_touches.was_cancelled(id) => {}
                    Lifted::Tap(at) => self.strip_tap(at, now),
                    Lifted::Held(at) => self.strip_held(at),
                },
            }
        }
    }

    fn strip_tap(&mut self, at: Pos2, now: f64) {
        match self.strip_spot(at) {
            Some(Spot::Page(page, r)) => {
                let in_view = self.slot_of(page).is_some_and(|s| self.slots_in_view().contains(&s));
                if in_view && !self.strip.all_pages {
                    self.open_page_menu(page, r);
                } else {
                    self.strip.all_pages = false;
                    self.go_to_page(page, now);
                }
            }
            Some(Spot::Plus) => {
                self.strip.all_pages = false;
                self.add_page(Some(self.last_view), now);
            }
            Some(Spot::AllAgain) => self.set_flagged_only(false, now),
            None => {}
        }
    }

    fn strip_held(&mut self, at: Pos2) {
        match self.strip_spot(at) {
            Some(Spot::Page(..)) => self.show_all_pages(),
            Some(Spot::Plus) => self.open_template_picker(PickerMode::AddPages { after: self.current_page(self.last_view) }),
            _ => {}
        }
    }

    pub(super) fn show_all_pages(&mut self) {
        let now = self.last_frame_t;
        self.end_page_work(now);
        self.no_touches();
        self.strip.all_pages = true;
        self.strip.all_pages_new = true;
    }

    fn open_page_menu(&mut self, page: usize, beside: Rect) {
        // (A tap that just closed it leaves it closed.)
        if self.case.just_closed != Some(Card::Page(page)) {
            self.strip.menu_at = Some(if self.desk.left_handed { (Align2::LEFT_TOP, beside.right_top() + vec2(4.0, 0.0)) } else { (Align2::RIGHT_TOP, beside.left_top() - vec2(4.0, 0.0)) });
            self.open_card(Card::Page(page));
        }
    }

    /// In a narrow window, instead of the strip: which page is in view, in the corner where the
    /// strip would end. It opens the pictures of all the pages.
    pub(super) fn page_button(&mut self, ctx: &egui::Context, view: Rect, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let n = self.slot_count();
        let text = format!("{} / {n}", (self.slots_in_view().start + 1).min(n));
        let (pivot, at) = if self.desk.left_handed { (Align2::LEFT_BOTTOM, view.left_bottom() + vec2(8.0, -8.0)) } else { (Align2::RIGHT_BOTTOM, view.right_bottom() - vec2(8.0, 8.0)) };
        egui::Area::new(egui::Id::unique("page-button")).order(egui::Order::Middle).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
            let g = ui.painter().layout_no_wrap(text.clone(), ui_bold(15.0), t.fg);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 28.0, 44.0), Sense::click());
            ui.painter().rect(r, 0.0, if resp.hovered() { t.sheet.lerp_to_gamma(t.desk, 0.5) } else { t.sheet }, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            ui.painter().galley(r.center() - g.size() / 2.0, g, t.fg);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Page {text}")));
            // The hand that writes may rest on it, and stay there after the pen has lifted.
            if ctx.input(|i| i.pointer.primary_pressed()) {
                self.strip.hand_on_button = self.pen_touch.is_some() || now - self.pen_on_t < RESTING_HAND_SECS;
            }
            if resp.clicked() && !self.strip.hand_on_button {
                self.show_all_pages();
            }
        });
    }

    /// The strip: the numbers of the pages shown, and a new page at the end.
    pub(super) fn strip_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let t = Theme::of(self.lib.dark_mode);
        let area = ui.max_rect();
        let edge = if self.desk.left_handed { area.right() } else { area.left() };
        ui.painter().line_segment([pos2(edge, area.top()), pos2(edge, area.bottom())], egui::Stroke::new(1.0, t.line));
        let filtering = self.filtering();
        let numbers = Rect::from_min_max(area.min + vec2(0.0, if filtering { END } else { 4.0 }), area.max - vec2(0.0, END));
        self.strip.rect = Some(area);
        self.strip.numbers = Some(numbers);

        // A mouse (or a computer's touch screen): an ordinary list.
        let resp = ui.interact(area, ui.scope_id().with("strip"), Sense::click_and_drag());
        if let Some(p) = resp.interact_pointer_pos() {
            if resp.clicked() {
                self.strip_tap(p, now);
            } else if resp.dragged() {
                self.strip.scroll -= resp.drag_delta().y;
            } else if resp.secondary_clicked() || resp.long_touched() {
                match self.strip_spot(p) {
                    Some(Spot::Page(page, r)) => self.open_page_menu(page, r),
                    _ => self.strip_held(p),
                }
            }
        }
        if resp.hovered() {
            self.strip.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
        }

        // It follows the page in view, unless a finger is on it.
        let n = self.slot_count();
        let view = self.slots_in_view();
        let seen = Some((view.start, n, numbers.height()));
        if self.strip.seen != seen && !self.strip.lift.is_touched() {
            self.strip.seen = seen;
            let (top, bottom) = (view.start as f32 * ROW, view.end.min(n) as f32 * ROW);
            self.strip.scroll = self.strip.scroll.clamp((bottom + ROW - numbers.height()).min(top), (top - ROW).max(0.0));
        }
        self.strip.scroll = self.strip.scroll.clamp(0.0, (n as f32 * ROW - numbers.height()).max(0.0));

        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| resp.hovered() && numbers.contains(*p)).and_then(|p| self.strip_spot(p));
        let p = ui.painter_at(numbers);
        let first = (self.strip.scroll / ROW) as usize;
        for slot in first..n.min(first + (numbers.height() / ROW) as usize + 2) {
            let Some(page) = self.page_in_slot(slot) else { break };
            let r = Rect::from_min_size(pos2(area.left(), numbers.top() + slot as f32 * ROW - self.strip.scroll), vec2(area.width(), ROW));
            let shown = view.contains(&slot);
            let (bg, fg) = match (shown, crate::ink::eink()) {
                (true, true) => (t.fg, t.sheet),
                (true, false) => (t.sheet, t.accent_text),
                _ => (t.desk, t.on_desk),
            };
            if shown {
                p.rect(r.shrink2(vec2(5.0, 1.5)), 0.0, bg, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            } else if hover == Some(Spot::Page(page, r)) {
                p.rect_filled(r.shrink2(vec2(5.0, 1.5)), 0.0, t.sheet.gamma_multiply(0.5));
            }
            let font = if shown { ui_bold(15.0) } else { ui_font(14.0) };
            p.text(r.center(), Align2::CENTER_CENTER, page + 1, font, fg);
            if self.nb().pages[page].flagged {
                draw_ribbon(&p, Rect::from_min_size(pos2(r.right() - 13.0, r.top() + 1.5), vec2(7.0, 13.0)), Some(if shown && crate::ink::eink() { t.sheet } else { t.red }), egui::Stroke::NONE);
            }
        }
        if filtering {
            let r = Rect::from_min_size(area.min, vec2(area.width(), END));
            draw_ribbon(ui.painter(), Rect::from_center_size(r.center(), vec2(13.0, 22.0)), Some(t.red), egui::Stroke::new(1.0, t.on_desk));
            ui.painter().hline(area.x_range(), r.bottom() - 2.0, egui::Stroke::new(1.0, t.line));
            ui.interact(r, ui.scope_id().with("all-again"), Sense::hover()).on_hover_text("Show all the pages again");
        }
        let plus = Rect::from_min_max(pos2(area.left(), area.bottom() - END), area.max);
        ui.painter().hline(area.x_range(), plus.top(), egui::Stroke::new(1.0, t.line));
        draw_icon(ui.painter(), Rect::from_center_size(plus.center(), vec2(22.0, 22.0)), Icon::Plus, t.on_desk);
        ui.interact(plus, ui.scope_id().with("plus"), Sense::hover()).on_hover_text("New page after this one");
    }

    /// The menu of a page.
    pub(super) fn page_menu(&mut self, ui: &mut Ui, page: usize, now: f64) {
        let Some(flagged) = self.nb().pages.get(page).map(|p| p.flagged) else {
            self.case.card = None;
            return;
        };
        let t = Theme::of(self.lib.dark_mode);
        #[derive(Clone, Copy)]
        enum Do {
            Flag,
            Filter,
            Tidy,
            Layout,
            Add,
            Pdf,
            Clear,
            Delete,
        }
        ui.set_width(236.0);
        ui.label(section(format!("Page {} of {}", page + 1, self.nb().pages.len()), t.dim));
        ui.add_space(4.0);
        let filtering = self.filtering();
        let rows = vec![
            item(Do::Flag, if flagged { "Remove the flag" } else { "Flag" }),
            item(Do::Filter, if filtering { "Show all the pages" } else { "Show only flagged pages" }),
            item(Do::Tidy, "Tidy this page"),
            item(Do::Layout, "Page layout\u{2026}"),
            item(Do::Add, "Add pages after\u{2026}"),
            item(Do::Pdf, "Save this page as PDF\u{2026}"),
            Row::Line,
            item(Do::Clear, "Clear page"),
            Row::Danger(Do::Delete, "Delete page".into()),
        ];
        let Some(what) = menu_rows(ui, rows) else { return };
        self.case.card = None;
        match what {
            Do::Flag => self.toggle_flag(page, now),
            Do::Filter if filtering || self.nb().pages.iter().any(|p| p.flagged) => self.set_flagged_only(!filtering, now),
            Do::Filter => self.show_toast_for("No page has a flag yet", now, 1.6),
            Do::Tidy => {
                if self.tidy_page(self.lib.current, page, now) {
                    self.show_toast_for("Page tidied \u{00b7} Undo puts it back", now, 2.4);
                } else {
                    self.show_toast_for("This page is already tidy", now, 1.6);
                }
            }
            Do::Layout => self.open_template_picker(PickerMode::ChangePage { page }),
            Do::Add => self.open_template_picker(PickerMode::AddPages { after: page }),
            Do::Pdf => self.save_as_pdf(vec![self.nb().id.clone()], Some(page)),
            Do::Clear => self.confirm = Some(Confirm::ClearPage(page)),
            Do::Delete => self.confirm = Some(Confirm::DeletePage(page)),
        }
    }

    /// Small pictures of all the pages, over the page: tap one to go there.
    pub(super) fn all_pages(&mut self, ui: &mut Ui, now: f64) {
        let ctx = ui.ctx().clone();
        let t = Theme::of(self.lib.dark_mode);
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, t.desk);
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::BrowserBack)) && self.case.card.is_none();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(egui::RichText::new(if self.filtering() { "Flagged pages" } else { "All pages" }).size(21.0).bold().color(t.on_desk));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                close |= icon_button(ui, false, "Close", t.on_desk, |p, r, c| draw_icon(p, r, Icon::Close, c)).clicked();
            });
        });
        ui.add_space(6.0);
        // At least two side by side.
        let gap = 18.0;
        let w = ((area.width() - 24.0 - gap) / 2.0).clamp(90.0, 150.0);
        let h = w * PAGE_H / PAGE_W;
        let shown: Vec<usize> = (0..self.slot_count()).filter_map(|s| self.page_in_slot(s)).collect();
        let view = self.slots_in_view();
        let new = std::mem::take(&mut self.strip.all_pages_new);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let room = ui.available_width() - 24.0;
            let per_row = (((room + gap) / (w + gap)) as usize).max(1);
            let left = ((ui.available_width() - per_row as f32 * (w + gap) + gap) / 2.0).max(8.0);
            // After the last page, a new one.
            let cells: Vec<Option<usize>> = shown.iter().copied().map(Some).chain([None]).collect();
            for (row, pages) in cells.chunks(per_row).enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 38.0), Sense::hover());
                if new && (row * per_row..(row + 1) * per_row).contains(&view.start) {
                    ui.scroll_to_rect(r, Some(egui::Align::Center));
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                for (k, &page) in pages.iter().enumerate() {
                    let cell = Rect::from_min_size(r.min + vec2(left + k as f32 * (w + gap), 4.0), vec2(w, h));
                    let Some(page) = page else {
                        let resp = ui.interact(cell, ui.scope_id().with("new-page"), Sense::click()).on_hover_text("New page");
                        ui.painter().rect(cell, 0.0, if resp.hovered() { t.hover } else { t.desk }, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
                        draw_icon(ui.painter(), Rect::from_center_size(cell.center(), vec2(28.0, 28.0)), Icon::Plus, t.on_desk);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New page"));
                        if resp.clicked() {
                            self.add_page(Some(self.last_view), now);
                            close = true;
                        }
                        continue;
                    };
                    let resp = ui.interact(cell.expand2(vec2(4.0, 0.0)), ui.scope_id().with(("page", page)), Sense::click());
                    let xf = Xf { origin: cell.min, scale: w / PAGE_W };
                    let p = ui.painter_at(cell);
                    self.paint_page_content(&ctx, &p, &xf, page, true);
                    let current = view.contains(&(row * per_row + k));
                    let line = if current { egui::Stroke::new(3.0, t.accent_text) } else { egui::Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, t.line) };
                    ui.painter().rect_stroke(cell, 0.0, line, egui::StrokeKind::Outside);
                    if self.nb().pages[page].flagged {
                        draw_ribbon(ui.painter(), Rect::from_min_size(pos2(cell.right() - 20.0, cell.top() - 3.0), vec2(11.0, 19.0)), Some(t.red), egui::Stroke::NONE);
                    }
                    let font = if current { ui_bold(14.0) } else { ui_font(14.0) };
                    ui.painter().text(pos2(cell.center().x, cell.bottom() + 14.0), Align2::CENTER_CENTER, page + 1, font, t.on_desk);
                    let menu = resp.secondary_clicked() || resp.long_touched() || resp.clicked() && current;
                    if menu && self.case.just_closed != Some(Card::Page(page)) {
                        self.strip.menu_at = Some((Align2::LEFT_TOP, cell.left_top() + vec2(20.0, 30.0)));
                        self.open_card(Card::Page(page));
                    } else if resp.clicked() && !current {
                        self.go_to_page(page, now);
                        close = true;
                    }
                }
            }
        });
        if close {
            self.strip.all_pages = false;
        }
    }
}
