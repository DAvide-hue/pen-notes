//! The person's own symbols: draw Σ, α, ∫… once, then put them on any page with a tap.

use super::*;

/// Size of the drawing square for a new symbol, in points. The two guide lines in it are one
/// line of writing apart, so a symbol drawn between them comes out the size of handwriting.
const PAD_PT: f32 = 60.0;
const PAD_TOP_LINE: f32 = 16.0;
const PAD_BASE_LINE: f32 = 44.0;

/// Drawing a new symbol (or drawing one again).
pub(super) struct SymbolPad {
    pub strokes: Vec<Stroke>,
    pub current: Option<Stroke>,
    pub name: String,
    /// Drawing an existing symbol again: its id.
    pub replace: Option<String>,
}

/// Naming a symbol: from the lasso selection, or renaming one.
pub(super) struct SymbolPrompt {
    pub strokes: Vec<Stroke>,
    pub name: String,
    pub rename: Option<String>,
}

impl PenNotesApp {
    /// Put symbol `idx` on the page: right after the symbol put there just before (like typing),
    /// otherwise in the middle of the view. It comes selected, so it can be dragged into place.
    pub(super) fn insert_symbol(&mut self, idx: usize, now: f64) {
        let Some(sym) = self.lib.symbols.get(idx).cloned() else { return };
        let view = self.last_view;
        let page = self.current_page(view).min(self.nb().pages.len() - 1);
        let chain = match (&self.last_symbol, &self.selection) {
            (Some((p, r, start)), Some(sel)) if sel.page == *p && *p < self.nb().pages.len() => {
                selection_bounds(&self.nb().pages[*p], sel).filter(|b| b == r).map(|b| (*p, b, *start))
            }
            _ => None,
        };
        let half_w = sym.strokes.iter().map(|s| s.width).fold(0.0, f32::max) * 0.5;
        let (page, x, y) = match chain {
            // At the right edge of the page: go on below, like a new line.
            Some((p, r, start)) if r.max.x + 2.0 + sym.w > PAGE_W - 4.0 => (p, start, (r.max.y + LINE_SPACING * 0.4).min(PAGE_H - sym.h - 4.0)),
            Some((p, r, _)) => (p, r.max.x + 2.0, r.max.y - 1.0 - sym.h - half_w),
            None => {
                let c = self.page_xf(view, page).to_page(view.center());
                (page, (c.x - sym.w / 2.0).clamp(4.0, (PAGE_W - sym.w - 4.0).max(4.0)), (c.y - sym.h / 2.0).clamp(4.0, (PAGE_H - sym.h - 4.0).max(4.0)))
            }
        };
        let recolor = sym.single_color();
        let pen = self.pen_color;
        let before = self.nb().pages[page].clone();
        let pg = &mut self.nb_mut().pages[page];
        let first = pg.strokes.len();
        for s in &sym.strokes {
            let mut s = s.clone();
            for p in &mut s.points {
                p.x += x;
                p.y += y;
            }
            if recolor && s.brush != Brush::Highlighter {
                s.color = pen;
            }
            pg.strokes.push(s);
        }
        let sel = Selection { page, strokes: (first..pg.strokes.len()).collect(), pictures: vec![] };
        let start = chain.map(|c| c.2).unwrap_or(x);
        self.last_symbol = selection_bounds(&self.nb().pages[page], &sel).map(|b| (page, b, start));
        self.selection = Some(sel);
        self.pop_selection(now);
        self.tool = Tool::Lasso;
        self.push_undo(page, before);
        self.touch(now);
    }

    fn symbols_changed(&mut self, now: f64) {
        self.touch_local(now);
        self.sync_dirty = true;
    }

    /// The ink of the lasso selection, ready to become a symbol.
    pub(super) fn selection_strokes(&self) -> Vec<Stroke> {
        let Some(sel) = &self.selection else { return Vec::new() };
        let Some(pg) = self.nb().pages.get(sel.page) else { return Vec::new() };
        sel.strokes.iter().filter_map(|&i| pg.strokes.get(i).cloned()).collect()
    }

    pub(super) fn save_selection_as_symbol(&mut self, now: f64) {
        let strokes = self.selection_strokes();
        if strokes.is_empty() {
            self.show_toast("Select some ink with the lasso first.", now);
            return;
        }
        let name = format!("Symbol {}", self.lib.symbols.len() + 1);
        self.symbol_prompt = Some(SymbolPrompt { strokes, name, rename: None });
    }

    /// The floating list of symbols (next to the page, it doesn't block writing).
    pub(super) fn symbols_palette(&mut self, ctx: &egui::Context) {
        self.symbols_rect = None;
        if !self.symbols_open || !matches!(self.screen, Screen::Editor) {
            return;
        }
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let pen = self.pen_color;
        let mut insert = None;
        let mut delete = None;
        let mut rename = None;
        let mut redraw = None;
        let mut new_pad = false;
        let mut from_selection = false;
        let has_ink = !self.selection_strokes().is_empty();
        let area = egui::Area::new(egui::Id::new("symbols-palette"))
            .anchor(Align2::RIGHT_TOP, vec2(-14.0, 126.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(t.raised)
                    .stroke(egui::Stroke::new(1.0, t.line))
                    .corner_radius(14)
                    .shadow(soft_shadow(egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 30 }) }))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(232.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("My symbols").strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Close").clicked() {
                                    self.symbols_open = false;
                                }
                            });
                        });
                        if self.lib.symbols.is_empty() {
                            ui.label(egui::RichText::new("No symbols yet. Draw one, or select ink on the page with the lasso and save it.").small().color(t.dim));
                        } else {
                            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                let cols = 4;
                                for row in 0..self.lib.symbols.len().div_ceil(cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for i in row * cols..((row + 1) * cols).min(self.lib.symbols.len()) {
                                            let sym = &self.lib.symbols[i];
                                            let (r, resp) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::click());
                                            ui.painter().rect_filled(r, 10.0, if resp.hovered() { t.button_hover } else { t.hover });
                                            paint_symbol(ui.painter(), sym, r.shrink(8.0), dark, sym.single_color().then_some(pen));
                                            let resp = resp.on_hover_text(format!("{} (tap to insert; right-click or hold for more)", sym.name));
                                            if resp.clicked() {
                                                insert = Some(i);
                                            }
                                            let id = sym.id.clone();
                                            let name = sym.name.clone();
                                            resp.context_menu(|ui| {
                                                ui.label(egui::RichText::new(&name).strong());
                                                if ui.button("Rename\u{2026}").clicked() {
                                                    rename = Some((id.clone(), name.clone()));
                                                    ui.close();
                                                }
                                                if ui.button("Draw it again\u{2026}").clicked() {
                                                    redraw = Some((id.clone(), name.clone()));
                                                    ui.close();
                                                }
                                                if ui.button("Delete").clicked() {
                                                    delete = Some(id.clone());
                                                    ui.close();
                                                }
                                            });
                                        }
                                    });
                                }
                            });
                            ui.label(egui::RichText::new("Tap to insert. Symbols tapped one after another line up like letters.").small().color(t.dim));
                        }
                        ui.add_space(4.0);
                        if primary_button(ui, "Draw a new symbol").clicked() {
                            new_pad = true;
                        }
                        if ui.add_enabled(has_ink, egui::Button::new("Save selected ink as symbol")).on_disabled_hover_text("Select ink with the lasso first").clicked() {
                            from_selection = true;
                        }
                    });
            });
        self.symbols_rect = Some(area.response.rect);
        if let Some(i) = insert {
            self.insert_symbol(i, now);
        }
        if let Some(id) = delete {
            self.lib.symbols.retain(|s| s.id != id);
            self.lib.forget(&id);
            self.symbols_changed(now);
        }
        if let Some((id, name)) = rename {
            self.symbol_prompt = Some(SymbolPrompt { strokes: Vec::new(), name, rename: Some(id) });
        }
        if let Some((id, name)) = redraw {
            self.symbol_pad = Some(SymbolPad { strokes: Vec::new(), current: None, name, replace: Some(id) });
        }
        if new_pad {
            self.symbol_pad = Some(SymbolPad { strokes: Vec::new(), current: None, name: format!("Symbol {}", self.lib.symbols.len() + 1), replace: None });
        }
        if from_selection {
            self.save_selection_as_symbol(now);
        }
    }

    /// The square to draw a symbol in.
    pub(super) fn symbol_pad_window(&mut self, ctx: &egui::Context) {
        let Some(mut pad) = self.symbol_pad.take() else { return };
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let (brush, color, width) = (if self.pen_brush == Brush::Highlighter { Brush::Felt } else { self.pen_brush }, self.pen_color, pen_width(self.pen_step));
        let page_bg = display_color(self.nb().page_color, dark);
        let mut close: Option<bool> = None;
        let side = (ctx.content_rect().width() - 100.0).clamp(200.0, 320.0);
        egui::Modal::new(egui::Id::new("symbol-pad")).show(ctx, |ui| {
            ui.set_width(side + 20.0);
            ui.heading(if pad.replace.is_some() { "Draw the symbol again" } else { "New symbol" });
            ui.label(egui::RichText::new("Draw it between the two lines, the size you write. It uses your pen\u{2019}s colour when you insert it.").small().color(t.dim));
            ui.add_space(6.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::drag());
            let scale = side / PAD_PT;
            let xf = Xf { origin: rect.min, scale };
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 10.0, page_bg);
            p.rect_stroke(rect, 10.0, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            for y in [PAD_TOP_LINE, PAD_BASE_LINE] {
                let yy = rect.min.y + y * scale;
                dashed_polyline(&p, &[pos2(rect.min.x + 8.0, yy), pos2(rect.max.x - 8.0, yy)], false, egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(140, 140, 160, 110)));
            }
            if let Some(pos) = resp.interact_pointer_pos() {
                let q = xf.to_page(pos);
                if resp.drag_started() {
                    pad.current = Some(Stroke { brush, color, width, points: vec![InkPoint { x: q.x, y: q.y, w: 1.0 }] });
                } else if resp.dragged() {
                    if let Some(s) = &mut pad.current {
                        let last = s.points.last().copied().unwrap();
                        if ((q.x - last.x).powi(2) + (q.y - last.y).powi(2)).sqrt() * scale > 1.0 {
                            let sq = pos2(last.x + (q.x - last.x) * 0.6, last.y + (q.y - last.y) * 0.6);
                            s.points.push(InkPoint { x: sq.x, y: sq.y, w: 1.0 });
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                if let Some(s) = pad.current.take() {
                    pad.strokes.push(s);
                }
            }
            for s in pad.strokes.iter().chain(pad.current.iter()) {
                paint_stroke(&p, s, &xf, dark);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!pad.strokes.is_empty(), egui::Button::new("Undo")).clicked() {
                    pad.strokes.pop();
                }
                if ui.add_enabled(!pad.strokes.is_empty(), egui::Button::new("Clear")).clicked() {
                    pad.strokes.clear();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Name");
                text_field(ui, &mut pad.name, (side - 60.0).max(100.0), false);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!pad.strokes.is_empty(), egui::Button::new(egui::RichText::new("Save").color(Color32::WHITE).strong()).fill(ACCENT)).clicked() {
                    close = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    close = Some(false);
                }
            });
        });
        match close {
            None => self.symbol_pad = Some(pad),
            Some(false) => {}
            Some(true) => {
                let name = if pad.name.trim().is_empty() { "Symbol".to_owned() } else { pad.name.clone() };
                if let Some(mut sym) = Symbol::from_strokes(&name, &pad.strokes) {
                    match pad.replace.and_then(|id| self.lib.symbols.iter().position(|s| s.id == id)) {
                        Some(i) => {
                            sym.id = self.lib.symbols[i].id.clone();
                            self.lib.symbols[i] = sym;
                        }
                        None => self.lib.symbols.push(sym),
                    }
                    self.symbols_open = true;
                    self.symbols_changed(now);
                    self.show_toast(format!("\u{201c}{name}\u{201d} saved. Tap it in My symbols to insert it."), now);
                }
            }
        }
    }

    /// Name a symbol made from the selection, or rename one.
    pub(super) fn symbol_prompt_window(&mut self, ctx: &egui::Context) {
        let Some(mut pr) = self.symbol_prompt.take() else { return };
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let mut close: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("symbol-name")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading(if pr.rename.is_some() { "Rename symbol" } else { "Save as symbol" });
            if pr.rename.is_none() {
                let (r, _) = ui.allocate_exact_size(vec2(300.0, 80.0), Sense::hover());
                ui.painter().rect_filled(r, 10.0, display_color(self.nb().page_color, dark));
                if let Some(sym) = Symbol::from_strokes("", &pr.strokes) {
                    paint_symbol(ui.painter(), &sym, r.shrink(10.0), dark, None);
                }
                ui.label(egui::RichText::new("Only the ink is saved (not pictures). One-colour symbols take the pen\u{2019}s colour when inserted.").small().color(dim_color(dark)));
            }
            ui.horizontal(|ui| {
                ui.label("Name");
                text_field(ui, &mut pr.name, 220.0, false);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if primary_button(ui, "Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    close = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    close = Some(false);
                }
            });
        });
        if modal.should_close() && close.is_none() {
            close = Some(false);
        }
        match close {
            None => self.symbol_prompt = Some(pr),
            Some(false) => {}
            Some(true) => {
                let name = if pr.name.trim().is_empty() { "Symbol".to_owned() } else { pr.name.trim().to_owned() };
                match pr.rename {
                    Some(id) => {
                        if let Some(s) = self.lib.symbols.iter_mut().find(|s| s.id == id) {
                            s.name = name;
                            s.modified = now_ms();
                        }
                    }
                    None => {
                        if let Some(sym) = Symbol::from_strokes(&name, &pr.strokes) {
                            self.lib.symbols.push(sym);
                            self.symbols_open = true;
                            self.show_toast(format!("\u{201c}{name}\u{201d} saved to My symbols."), now);
                        }
                    }
                }
                self.symbols_changed(now);
            }
        }
    }
}

/// A symbol drawn to fit in `r` (single-colour ones in `color` when given).
pub(super) fn paint_symbol(p: &Painter, sym: &Symbol, r: Rect, dark: bool, color: Option<[u8; 4]>) {
    let k = (r.width() / sym.w.max(1.0)).min(r.height() / sym.h.max(1.0)).min(3.0);
    let origin = r.center() - vec2(sym.w, sym.h) * k / 2.0;
    let xf = Xf { origin, scale: k };
    for s in &sym.strokes {
        match color {
            Some(c) if s.brush != Brush::Highlighter => {
                let s = Stroke { color: c, ..s.clone() };
                paint_stroke(p, &s, &xf, dark);
            }
            _ => paint_stroke(p, s, &xf, dark),
        }
    }
}
