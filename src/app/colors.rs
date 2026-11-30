//! Colours: the quick swatches in the toolbar and the full palette behind the rainbow button,
//! with deep, vivid, soft and pale tones, an opacity slider, recent colours and a free picker.

use super::*;

/// Hues of the palette columns, in degrees.
const HUES: [(f32, &str); 13] = [
    (0.0, "Red"),
    (22.0, "Orange"),
    (38.0, "Amber"),
    (52.0, "Yellow"),
    (85.0, "Lime"),
    (138.0, "Green"),
    (172.0, "Teal"),
    (195.0, "Cyan"),
    (215.0, "Blue"),
    (238.0, "Indigo"),
    (265.0, "Violet"),
    (292.0, "Purple"),
    (330.0, "Pink"),
];

/// Rows of the palette: (saturation, lightness, name).
const TONES: [(f32, f32, &str); 4] = [(0.72, 0.30, "deep"), (0.78, 0.50, ""), (0.62, 0.70, "soft"), (0.70, 0.86, "pale")];

/// Greys and browns, the last row.
const NEUTRALS: [([u8; 3], &str); 13] = [
    ([0x14, 0x14, 0x14], "Ink"),
    ([0x33, 0x33, 0x38], "Charcoal"),
    ([0x55, 0x55, 0x5C], "Slate"),
    ([0x6E, 0x6E, 0x76], "Graphite"),
    ([0x92, 0x92, 0x99], "Grey"),
    ([0xB8, 0xB8, 0xBE], "Silver"),
    ([0xDC, 0xDC, 0xE0], "Mist"),
    ([0xFF, 0xFF, 0xFF], "White"),
    ([0x5A, 0x3A, 0x22], "Coffee"),
    ([0x8A, 0x5A, 0x34], "Brown"),
    ([0xB8, 0x86, 0x5B], "Caramel"),
    ([0xD9, 0xBE, 0x96], "Sand"),
    ([0xF0, 0xE4, 0xCC], "Cream"),
];

const MAX_RECENT: usize = 13;
const CELL: f32 = 24.0;

pub(super) fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h / 60.0).rem_euclid(6.0);
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let u = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [u(r), u(g), u(b)]
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

/// A small checkerboard, so see-through colours show as see-through.
fn checker(p: &Painter, r: Rect, radius: f32, dark: bool) {
    let (a, b) = if dark { (Color32::from_gray(70), Color32::from_gray(40)) } else { (Color32::WHITE, Color32::from_gray(214)) };
    p.rect_filled(r, radius, a);
    let s = 5.0;
    let clip = p.with_clip_rect(r.shrink(radius * 0.3));
    let (nx, ny) = ((r.width() / s).ceil() as i32, (r.height() / s).ceil() as i32);
    for j in 0..ny {
        for i in 0..nx {
            if (i + j) % 2 == 0 {
                let q = Rect::from_min_size(r.min + vec2(i as f32 * s, j as f32 * s), vec2(s, s));
                clip.rect_filled(q, 0.0, b);
            }
        }
    }
}

/// The rainbow ring of the "more colours" button, with the current colour in the middle.
fn draw_rainbow(p: &Painter, c: Pos2, radius: f32, inner: Color32) {
    let n = 24;
    for i in 0..n {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU + 0.02;
        let [r, g, b] = hsl(i as f32 * 360.0 / n as f32, 0.8, 0.58);
        let col = Color32::from_rgb(r, g, b);
        let pts = vec![
            c + vec2(a0.cos(), a0.sin()) * radius,
            c + vec2(a1.cos(), a1.sin()) * radius,
            c + vec2(a1.cos(), a1.sin()) * (radius - 3.2),
            c + vec2(a0.cos(), a0.sin()) * (radius - 3.2),
        ];
        p.add(Shape::convex_polygon(pts, col, egui::Stroke::NONE));
    }
    p.circle_filled(c, radius - 4.6, inner);
}

impl PenNotesApp {
    fn current_color(&self) -> [u8; 4] {
        if self.tool == Tool::Highlighter { self.hl_color } else { self.pen_color }
    }

    /// Use colour `c` (with its opacity) for the current tool, and for the selected ink.
    pub(super) fn pick_color(&mut self, c: [u8; 4], now: f64) {
        if self.tool == Tool::Highlighter {
            self.hl_color = c;
            return;
        }
        self.pen_color = c;
        if let Some(ed) = self.text_editor.as_mut() {
            // The text being typed takes the colour.
            let (page, pic) = (ed.page, ed.pic);
            ed.focus = true;
            if let Some(card) = self.nb_mut().pages.get_mut(page).and_then(|p| p.pictures.get_mut(pic)).and_then(|p| p.text.as_deref_mut()) {
                card.color = c;
            }
            return;
        }
        if !self.recolor_selection(c, now) && !matches!(self.tool, Tool::Pen | Tool::Ruler | Tool::Lasso | Tool::Text) {
            self.tool = Tool::Pen;
        }
    }

    /// Recolour the selected ink; the undo step is recorded once the pointer lets go, so dragging
    /// the opacity slider is one undo.
    fn recolor_selection(&mut self, c: [u8; 4], now: f64) -> bool {
        let Some(sel) = self.selection.clone().filter(|s| !s.strokes.is_empty()) else { return false };
        if self.color_before.as_ref().is_none_or(|(p, _)| *p != sel.page) {
            self.commit_recolor();
            self.color_before = Some((sel.page, self.nb().pages[sel.page].clone()));
        }
        for &i in &sel.strokes {
            let s = &mut self.nb_mut().pages[sel.page].strokes[i];
            if s.brush != Brush::Highlighter {
                s.color = c;
            }
        }
        self.touch(now);
        true
    }

    fn commit_recolor(&mut self) {
        if let Some((page, before)) = self.color_before.take() {
            if before != self.nb().pages[page] {
                self.push_undo(page, before);
            }
        }
    }

    fn remember_color(&mut self, c: [u8; 4]) {
        let r = &mut self.lib.recent_colors;
        r.retain(|x| rgb(*x) != rgb(c));
        r.insert(0, c);
        r.truncate(MAX_RECENT);
    }

    /// The quick swatches, then the rainbow button that opens the whole palette.
    /// The colour swatches (at most `max`: on a narrow screen the first ones and the one in use)
    /// and the button for the palette.
    pub(super) fn color_row(&mut self, ui: &mut Ui, now: f64, max: usize) {
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let hl = self.tool == Tool::Highlighter;
        let colors: Vec<([u8; 4], &str)> = if hl {
            HIGHLIGHTER_COLORS.iter().copied().zip(HIGHLIGHTER_COLOR_NAMES).collect()
        } else {
            PEN_COLORS.iter().copied().zip(PEN_COLOR_NAMES).collect()
        };
        let cur = self.current_color();
        let max = max.max(1);
        let mut shown: Vec<usize> = (0..colors.len().min(max)).collect();
        if let Some(sel) = colors.iter().position(|(c, _)| rgb(*c) == rgb(cur)) {
            if sel >= max {
                shown[max - 1] = sel;
            }
        }
        let mut in_row = false;
        for (i, (c, name)) in colors.into_iter().enumerate().filter(|(i, _)| shown.contains(i)) {
            let selected = rgb(cur) == rgb(c);
            in_row |= selected;
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 32.0), Sense::click());
            let id = ui.id().with(("swatch", hl, i));
            let sel_t = anim(ui.ctx(), id.with("sel"), selected, 0.18);
            let hov_t = anim(ui.ctx(), id.with("hov"), resp.hovered(), 0.12);
            let press = if resp.is_pointer_button_down_on() { 0.9 } else { 1.0 };
            let shown = display_color([c[0], c[1], c[2], 0xFF], dark);
            let radius = (9.5 + hov_t * 1.0 - sel_t * 0.5) * press;
            if sel_t > 0.01 {
                let ring = egui::Stroke::new(2.0, t.accent_text.gamma_multiply(sel_t));
                ui.painter().circle_stroke(r.center(), 10.0 + 3.0 * sel_t, ring);
            }
            ui.painter().circle_filled(r.center(), radius, shown);
            ui.painter().circle_stroke(r.center(), radius, egui::Stroke::new(1.0, Color32::from_black_alpha(if dark { 0 } else { 30 })));
            if resp.on_hover_text(name).clicked() {
                // Keep the opacity chosen in the palette.
                self.pick_color([c[0], c[1], c[2], cur[3]], now);
            }
        }

        // The rainbow button.
        let (r, resp) = ui.allocate_exact_size(vec2(30.0, 32.0), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
        let hov_t = anim(ui.ctx(), ui.id().with("rainbow-hov"), resp.hovered() || open, 0.12);
        let inner = if in_row { t.raised } else { display_color([cur[0], cur[1], cur[2], 0xFF], dark) };
        draw_rainbow(ui.painter(), r.center(), 10.5 + hov_t, inner);
        if in_row {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(13.0), t.fg);
        }
        let resp = resp.on_hover_text("More colours and opacity");
        if std::mem::take(&mut self.test_palette) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        }
        self.colors_rect = None;
        let popup = egui::Popup::from_toggle_button_response(&resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .gap(10.0)
            .show(|ui| self.palette(ui, now));
        if let Some(p) = popup {
            self.colors_rect = Some(p.response.rect);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.commit_recolor();
        }
    }

    fn palette(&mut self, ui: &mut Ui, now: f64) {
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let hl = self.tool == Tool::Highlighter;
        let cur = self.current_color();
        ui.set_width(13.0 * CELL);
        ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
        ui.label(egui::RichText::new(if hl { "Highlighter colour" } else { "Pen colour" }).strong());

        let mut picked: Option<[u8; 3]> = None;
        let mut swatch = |ui: &mut Ui, c: [u8; 3], name: String| {
            let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
            let sel = c == rgb(cur);
            let hov = anim(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.1);
            let radius = 8.5 + hov * 1.5;
            let shown = display_color([c[0], c[1], c[2], 0xFF], dark);
            if sel {
                ui.painter().circle_stroke(r.center(), 11.0, egui::Stroke::new(2.0, t.accent_text));
            }
            ui.painter().circle_filled(r.center(), radius, shown);
            ui.painter().circle_stroke(r.center(), radius, egui::Stroke::new(1.0, Color32::from_black_alpha(if dark { 0 } else { 26 })));
            if resp.on_hover_text(name).clicked() {
                picked = Some(c);
            }
        };
        for (s, l, tone) in TONES {
            ui.horizontal(|ui| {
                for (h, name) in HUES {
                    let n = if tone.is_empty() { name.to_string() } else { format!("{name}, {tone}") };
                    swatch(ui, hsl(h, s, l), n);
                }
            });
        }
        ui.horizontal(|ui| {
            for (c, name) in NEUTRALS {
                swatch(ui, c, name.to_string());
            }
        });

        // Opacity: the colour over a checkerboard, then the slider.
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (r, _) = ui.allocate_exact_size(vec2(34.0, 22.0), Sense::hover());
            checker(ui.painter(), r, 6.0, dark);
            ui.painter().rect_filled(r, 6.0, display_color(cur, dark));
            let mut pct = (cur[3] as f32 / 255.0 * 100.0).round();
            ui.spacing_mut().slider_width = 13.0 * CELL - 34.0 - 8.0 - 70.0;
            let resp = ui.add(egui::Slider::new(&mut pct, 10.0..=100.0).suffix("%").step_by(1.0).fixed_decimals(0).show_value(true)).on_hover_text("Opacity: lower it for faded, see-through ink");
            if resp.changed() {
                let a = (pct / 100.0 * 255.0).round() as u8;
                self.pick_color([cur[0], cur[1], cur[2], a], now);
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(egui::RichText::new("Fade").small().color(t.dim));
            for (pct, label) in [(100, "100%"), (70, "70%"), (45, "45%"), (25, "25%")] {
                let a = (pct as f32 / 100.0 * 255.0).round() as u8;
                if ui.selectable_label(cur[3] == a, label).clicked() {
                    self.pick_color([cur[0], cur[1], cur[2], a], now);
                }
            }
        });

        if !self.lib.recent_colors.is_empty() {
            ui.label(egui::RichText::new("Recent").small().color(t.dim));
            let recent = self.lib.recent_colors.clone();
            ui.horizontal(|ui| {
                for c in recent {
                    let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                    checker(ui.painter(), Rect::from_center_size(r.center(), vec2(17.0, 17.0)), 8.5, dark);
                    ui.painter().circle_filled(r.center(), 8.5, display_color(c, dark));
                    if rgb(c) == rgb(cur) && c[3] == cur[3] {
                        ui.painter().circle_stroke(r.center(), 11.0, egui::Stroke::new(2.0, t.accent_text));
                    }
                    if resp.clicked() {
                        self.pick_color(c, now);
                    }
                }
            });
        }

        egui::CollapsingHeader::new("Custom colour").id_salt("custom-colour").show(ui, |ui| {
            let mut c = Color32::from_rgb(cur[0], cur[1], cur[2]);
            if egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque) {
                picked = Some([c.r(), c.g(), c.b()]);
            }
        });

        if let Some(c) = picked {
            let a = if hl && cur[3] == 0xFF { HIGHLIGHTER_COLORS[0][3] } else { cur[3] };
            let full = [c[0], c[1], c[2], a];
            self.pick_color(full, now);
            self.remember_color(full);
        }
    }
}
