//! Typed text on a page: drawing it, and the window for writing or changing it.

use super::*;

pub(super) struct TextEditor {
    pub page: usize,
    pub pic: usize,
    pub text: String,
    pub size: f32,
    /// The page before editing (for undo, or to put back if a new box stays empty).
    pub before: Page,
    /// A new, empty box: left empty, it goes away again.
    pub is_new: bool,
    /// Put the text cursor in the box (when it opens, or after a button of its bar took it).
    pub focus: bool,
    /// Bring the box into view above the on-screen keyboard (touch screens).
    pub reveal: bool,
}

/// Text sizes offered for typed text: points, name, and the size of the "A" on its button.
pub(super) const TEXT_SIZES: [(f32, &str, f32); 4] = [(9.0, "Small text", 11.0), (11.0, "Medium text", 13.5), (14.0, "Large text", 16.5), (18.0, "Extra large text", 20.0)];

impl PenNotesApp {
    /// The text of a box as lines and shapes, worked out once per text and width.
    pub(super) fn text_drawing_for(&mut self, card: &TextCard, w: f32) -> Arc<crate::diagram::Drawing> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        "text".hash(&mut hasher);
        card.text.hash(&mut hasher);
        card.size.to_bits().hash(&mut hasher);
        card.color.hash(&mut hasher);
        w.to_bits().hash(&mut hasher);
        let key = hasher.finish();
        if let Some(dr) = self.diagram_cache.get(&key) {
            return dr.clone();
        }
        if self.diagram_cache.len() > 96 {
            self.diagram_cache.clear();
        }
        let dr = Arc::new(crate::text::drawing(card, w));
        self.diagram_cache.insert(key, dr.clone());
        dr
    }

    /// Draws a text box whose top-left corner is at `r.min` on screen.
    pub(super) fn paint_text_card(&mut self, painter: &Painter, card: &TextCard, r: Rect, w: f32, scale: f32, dark: bool) {
        let dr = self.text_drawing_for(card, w);
        crate::diagram::paint(painter, &dr, r.min, scale, vec2(w + 8.0, PAGE_H * 2.0), None, dark);
    }

    /// The single text box selected with the lasso, if that's what is selected.
    pub(super) fn selected_text(&self) -> Option<(usize, usize)> {
        let sel = self.selection.as_ref()?;
        if !sel.strokes.is_empty() || sel.pictures.len() != 1 {
            return None;
        }
        let pic = self.nb().pages.get(sel.page)?.pictures.get(sel.pictures[0])?;
        pic.text.is_some().then_some((sel.page, sel.pictures[0]))
    }

    /// Type in an existing text box, right on the page.
    pub(super) fn open_text_editor(&mut self, page: usize, pic: usize) {
        self.finish_text(0.0, false);
        let Some(p) = self.nb().pages.get(page).and_then(|pg| pg.pictures.get(pic)) else { return };
        let Some(card) = p.text.as_deref() else { return };
        let (text, size) = (card.text.clone(), card.size);
        let before = self.nb().pages[page].clone();
        self.selection = None;
        self.text_size = size;
        self.switch_to(Tool::Text);
        self.text_editor = Some(TextEditor { page, pic, text, size, before, is_new: false, focus: true, reveal: true });
    }

    /// A new, empty text box with its top-left corner near `q` (page points), ready to type into.
    pub(super) fn new_text_at(&mut self, page: usize, q: Pos2) {
        self.finish_text(0.0, false);
        if page >= self.nb().pages.len() {
            return;
        }
        let before = self.nb().pages[page].clone();
        let size = self.text_size;
        let card = TextCard { text: String::new(), size, color: self.pen_color };
        // From where it was tapped to the right margin (at least a few words wide).
        let x = q.x.clamp(8.0, PAGE_W - 36.0 - 120.0);
        let w = PAGE_W - 36.0 - x;
        let y = (q.y - size * 0.7).clamp(4.0, PAGE_H - size * 2.0);
        let h = crate::text::height(&card, w);
        let pic = Picture { id: new_id(), x, y, w, h, diagram: None, text: Some(Box::new(card)), table: None };
        self.nb_mut().pages[page].pictures.push(pic);
        let idx = self.nb().pages[page].pictures.len() - 1;
        self.text_to_rule(page, idx, f32::INFINITY);
        self.selection = None;
        self.text_editor = Some(TextEditor { page, pic: idx, text: String::new(), size, before, is_new: true, focus: true, reveal: true });
    }

    /// "Add a text box": a new box near the top of the page, below what is already there.
    pub(super) fn add_text_box(&mut self, page: usize) {
        if page >= self.nb().pages.len() {
            return;
        }
        let (x, w) = (56.0, PAGE_W - 112.0);
        let mut y: f32 = 56.0;
        // (On its way to the nearest rule it may go up by half the space between them.)
        let room = if self.nb().pattern == Pattern::Blank { 12.0 } else { 12.0 + crate::model::LINE_SPACING / 2.0 };
        for p in &self.nb().pages[page].pictures {
            if p.x < x + w && p.x + p.w > x && p.y < 300.0 {
                y = y.max(p.y + p.h + room);
            }
        }
        self.switch_to(Tool::Text);
        self.new_text_at(page, pos2(x, y.min(PAGE_H - 80.0) + self.text_size * 0.7));
    }

    /// Moves a box of typed text up or down so that its first line sits on the nearest rule, if
    /// that is no further than `reach` (page points).
    pub(super) fn text_to_rule(&mut self, page: usize, pic: usize, reach: f32) {
        let pattern = self.nb().pattern;
        let Some(pg) = self.nb_mut().pages.get_mut(page).filter(|p| p.background.is_none() && p.template.is_none()) else { return };
        let Some(p) = pg.pictures.get_mut(pic) else { return };
        let Some(base) = crate::tidy::text_base(p) else { return };
        if let Some(rule) = crate::tidy::rule_near(base, pattern).filter(|r| (r - base).abs() <= reach) {
            p.y += rule - base;
        }
    }

    /// The page's box gets the text typed so far (its height follows it).
    fn apply_text(&mut self, ed: &TextEditor) {
        let Some(p) = self.nb_mut().pages.get_mut(ed.page).and_then(|pg| pg.pictures.get_mut(ed.pic)) else { return };
        let Some(old) = p.text.as_deref() else { return };
        if old.text != ed.text || old.size != ed.size {
            let card = TextCard { text: ed.text.clone(), size: ed.size, color: old.color };
            p.h = crate::text::height(&card, p.w);
            p.text = Some(Box::new(card));
        }
    }

    /// Done typing: an empty box goes away, a changed one is one undo step.
    pub(super) fn finish_text(&mut self, now: f64, delete: bool) {
        let Some(ed) = self.text_editor.take() else { return };
        let page = ed.page;
        let alive = self.nb().pages.get(page).and_then(|p| p.pictures.get(ed.pic)).is_some_and(|p| p.text.is_some());
        if !alive {
            return;
        }
        self.apply_text(&ed);
        // A new box, or one that was on a rule: its first line may have become a heading.
        let on_rule = |p: &Picture, pattern| crate::tidy::text_base(p).is_some_and(|b| crate::tidy::rule_near(b, pattern).is_some_and(|r| (r - b).abs() < 0.5));
        if ed.is_new || ed.before.pictures.get(ed.pic).is_some_and(|p| on_rule(p, self.nb().pattern)) {
            self.text_to_rule(page, ed.pic, f32::INFINITY);
        }
        let empty = ed.text.trim().is_empty();
        if ed.is_new && (delete || empty) {
            self.nb_mut().pages[page] = ed.before;
            return;
        }
        if delete || empty {
            self.nb_mut().pages[page].pictures.remove(ed.pic);
            self.push_undo(page, ed.before);
            self.touch(now);
            return;
        }
        if self.nb().pages[page] != ed.before {
            self.push_undo(page, ed.before);
            self.touch(now);
        }
    }

    /// Typing in a text box: the text is written right where it goes on the page, with a small
    /// bar next to it (formatting hints, Delete, Done).
    pub(super) fn text_overlay(&mut self, ui: &mut Ui, view: Rect, now: f64) {
        self.text_rects.clear();
        let Some(mut ed) = self.text_editor.take() else { return };
        let ctx = ui.ctx().clone();
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        // The box may have gone (undo, another device).
        let Some(pic) = self.nb().pages.get(ed.page).and_then(|p| p.pictures.get(ed.pic)).filter(|p| p.text.is_some()).cloned() else { return };
        let mut color = pic.text.as_deref().map(|c| c.color).unwrap_or(TextCard::default_color());
        let xf = self.page_xf(view, ed.page);
        let r = xf.rect_to_screen(pic.rect());
        if ed.reveal {
            ed.reveal = false;
            // The on-screen keyboard covers the lower part of the screen: bring the box up.
            if cfg!(target_os = "android") && r.top() > view.top() + view.height() * 0.42 {
                let target = (self.scroll_y + (r.top() - view.top() - view.height() * 0.2) / xf.scale).clamp(0.0, self.max_scroll());
                self.glide = Some((self.scroll_y, target, now));
            }
        }
        ui.painter_at(view).rect_stroke(r.expand2(vec2(6.0, 4.0)), 0.0, egui::Stroke::new(1.5, accent().gamma_multiply(0.75)), egui::StrokeKind::Outside);
        let mut done = false;
        let mut delete = false;
        let px = (ed.size * xf.scale).max(5.0);
        let area = egui::Area::new(egui::Id::new("text-in-place")).order(egui::Order::Middle).fixed_pos(r.min).constrain(false).show(&ctx, |ui| {
            ui.set_clip_rect(view);
            let edit = egui::TextEdit::multiline(&mut ed.text)
                .id(egui::Id::new("text-in-place-edit"))
                .font(FontId::proportional(px))
                .text_color(display_color(color, dark))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_width(r.width())
                .desired_rows(1)
                .hint_text("Type here\u{2026}");
            let resp = ui.add(edit);
            crate::keyboard::note(ui.ctx(), &resp, &ed.text, crate::keyboard::Kind::Lines);
            text_menu(&resp, &mut ed.text, false, false);
            if ed.focus {
                resp.request_focus();
                ed.focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                done = true;
            }
        });
        // The bar above the box (below it when there's no room above).
        let bar_h = self.text_bar_h;
        let at = if r.top() - 14.0 - bar_h > view.top() { pos2(r.left(), r.top() - 12.0 - bar_h) } else { pos2(r.left(), r.bottom() + 12.0) };
        let bar = egui::Area::new(egui::Id::new("text-in-place-bar")).order(egui::Order::Foreground).fixed_pos(at).show(&ctx, |ui| {
            egui::Frame::new()
                .fill(t.sheet)
                .stroke(egui::Stroke::new(1.0, t.line))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    let small = case::narrow(ui.ctx());
                    ui.set_max_width(if small { fit(ui.ctx(), 700.0) } else { (view.width() - 40.0).min(700.0) });
                    ui.horizontal_wrapped(|ui| {
                        for (size, tip, px) in TEXT_SIZES {
                            let glyph = |p: &Painter, r: Rect, c: Color32| {
                                p.text(r.center() + vec2(0.0, 1.0), Align2::CENTER_CENTER, "A", ui_font(px), c);
                            };
                            if icon_button(ui, (ed.size - size).abs() < 0.1, tip, t.fg, glyph).clicked() {
                                ed.size = size;
                                ed.focus = true;
                                self.text_size = size;
                            }
                        }
                        if small {
                            ui.end_row();
                        }
                        if ui.vertical(|ui| color_choice(ui, &mut color, false, &mut self.text_palette, &mut self.lib.recent_colors)).inner {
                            ed.focus = true;
                        }
                        if small {
                            ui.end_row();
                        } else {
                            ui.add_space(6.0);
                        }
                        if ui.button(egui::RichText::new("Delete").color(t.red)).clicked() {
                            delete = true;
                        }
                        if primary_button(ui, "Done").clicked() {
                            done = true;
                        }
                    });
                });
        });
        self.text_rects = vec![area.response.rect.union(r.expand(6.0)), bar.response.rect];
        self.text_bar_h = bar.response.rect.height();
        if let Some(card) = self.nb_mut().pages.get_mut(ed.page).and_then(|p| p.pictures.get_mut(ed.pic)).and_then(|p| p.text.as_deref_mut()).filter(|c| c.color != color) {
            card.color = color;
            self.pen_color = color;
        }
        // The page keeps the text as it is typed.
        self.apply_text(&ed);
        self.text_editor = Some(ed);
        if done || delete {
            self.finish_text(now, delete);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_sit_where_the_layout_says() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            // (Big enough for whole pixels not to matter.)
            let galley = ui.painter().layout_no_wrap("x".into(), FontId::proportional(88.0), Color32::WHITE);
            assert!((galley.rows[0].glyphs[0].pos.y / 88.0 - crate::text::BASELINE).abs() < 0.01);
        });
        out.textures_delta.clear();
    }
}
