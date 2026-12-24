//! Choosing a colour: the quick swatches and the full palette behind the rainbow button, with deep, vivid, soft and pale tones, an opacity slider, recent colours and a free picker.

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
    /// The colour of what's selected (see [`selected_color`]).
    pub(super) fn selection_color(&self) -> Option<([u8; 4], bool)> {
        let sel = self.selection.as_ref()?;
        selected_color(self.nb().pages.get(sel.page)?, sel)
    }

    /// Recolour what's selected; the undo step is recorded once the pointer lets go, so dragging
    /// the opacity slider is one undo.
    fn recolor_selection(&mut self, c: [u8; 4], now: f64) {
        let Some(sel) = self.selection.clone() else { return };
        if self.color_before.as_ref().is_none_or(|(p, _)| *p != sel.page) {
            self.commit_recolor();
            self.color_before = Some((sel.page, self.nb().pages[sel.page].clone()));
        }
        recolor(&mut self.nb_mut().pages[sel.page], &sel, c);
        self.touch(now);
    }

    /// The colours for what's selected, where its menu was.
    pub(super) fn show_selection_colors(&mut self, ctx: &egui::Context, view: Rect, now: f64) {
        let (Some(r), Some((mut color, hl)), Some(mut open)) = (self.selection_screen_rect(view), self.selection_color(), self.selection_colors) else {
            self.selection_colors = None;
            return;
        };
        let t = Theme::of(self.lib.dark_mode);
        let above = r.top() - view.top() > 80.0;
        let (pivot, at) = if above { (Align2::CENTER_BOTTOM, r.center_top() - vec2(0.0, 12.0)) } else { (Align2::CENTER_TOP, r.center_bottom() + vec2(0.0, 12.0)) };
        // (On a phone they need the room over the pen case too.)
        let room = if case::narrow(ctx) { ctx.content_rect() } else { view };
        let shown = egui::Area::new(egui::Id::unique("selection-colours")).order(egui::Order::Foreground).pivot(pivot).fixed_pos(at).constrain_to(room.shrink(6.0)).show(ctx, |ui| {
            egui::Frame::new().fill(t.sheet).stroke(egui::Stroke::new(1.0, t.line)).inner_margin(egui::Margin::same(10)).show(ui, |ui| color_choice(ui, &mut color, hl, &mut open, &mut self.lib.recent_colors)).inner
        });
        self.menu_rects.push(shown.response.rect);
        self.selection_colors = Some(open);
        if shown.inner {
            self.recolor_selection(color, now);
        }
    }

    pub(super) fn commit_recolor(&mut self) {
        if let Some((page, before)) = self.color_before.take() {
            if self.nb().pages.get(page).is_some_and(|now| *now != before) {
                self.push_undo(page, before);
            }
        }
    }
}

/// The colour of what's selected on a page, and whether it's only highlighter: that has its own
/// colours. Nothing when there's neither ink nor text (pictures, charts).
fn selected_color(pg: &Page, sel: &Selection) -> Option<([u8; 4], bool)> {
    let strokes = || sel.strokes.iter().filter_map(|&i| pg.strokes.get(i));
    let ink = strokes().find(|s| s.brush != Brush::Highlighter).map(|s| s.color);
    let text = || sel.pictures.iter().find_map(|&i| pg.pictures.get(i)?.text.as_ref()).map(|t| t.color);
    ink.or_else(text).map(|c| (c, false)).or_else(|| strokes().next().map(|s| (s.color, true)))
}

/// Gives what's selected the colour `c`. Highlights keep theirs, unless they're all there is.
fn recolor(pg: &mut Page, sel: &Selection, c: [u8; 4]) {
    let Some((_, only_highlights)) = selected_color(pg, sel) else { return };
    for &i in &sel.strokes {
        if let Some(s) = pg.strokes.get_mut(i).filter(|s| only_highlights || s.brush != Brush::Highlighter) {
            s.color = c;
        }
    }
    for &i in &sel.pictures {
        if let Some(t) = pg.pictures.get_mut(i).and_then(|p| p.text.as_deref_mut()) {
            t.color = c;
        }
    }
}

/// Puts a colour chosen in the palette first among the recent ones.
fn remember(recent: &mut Vec<[u8; 4]>, c: [u8; 4]) {
    recent.retain(|x| rgb(*x) != rgb(c));
    recent.insert(0, c);
    recent.truncate(MAX_RECENT);
}

/// The swatches and, behind the last one, the whole palette under them (`open`). Says whether
/// `color` changed.
pub(super) fn color_choice(ui: &mut Ui, color: &mut [u8; 4], hl: bool, open: &mut bool, recent: &mut Vec<[u8; 4]>) -> bool {
    let row = ui.horizontal(|ui| color_row(ui, color, hl, open)).inner;
    row | (*open && palette(ui, color, hl, recent))
}

/// The quick swatches, then the rainbow button that opens the whole palette.
fn color_row(ui: &mut Ui, color: &mut [u8; 4], hl: bool, open: &mut bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let t = Theme::of(dark);
    let colors: Vec<([u8; 4], &str)> = if hl {
        HIGHLIGHTER_COLORS.iter().copied().zip(HIGHLIGHTER_COLOR_NAMES).collect()
    } else {
        PEN_COLORS.iter().copied().zip(PEN_COLOR_NAMES).collect()
    };
    let was = *color;
    ui.spacing_mut().item_spacing.x = 4.0;
    for (c, name) in &colors {
        // Always the same size: a ring marks the picked colour, a soft disc a press.
        let (r, resp) = ui.allocate_exact_size(vec2(30.0, 34.0), Sense::click());
        if rgb(was) == rgb(*c) {
            ui.painter().circle_stroke(r.center(), 13.5, egui::Stroke::new(2.0, t.accent_text));
        } else if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().circle_filled(r.center(), 13.5, t.hover);
        }
        ui.painter().circle(r.center(), 10.0, display_color([c[0], c[1], c[2], 0xFF], dark), egui::Stroke::new(1.0, t.dim));
        if resp.on_hover_text(*name).clicked() {
            // Keep the opacity chosen in the palette.
            *color = [c[0], c[1], c[2], was[3]];
        }
    }
    let in_row = colors.iter().any(|(c, _)| rgb(*c) == rgb(was));
    let (r, resp) = ui.allocate_exact_size(vec2(32.0, 34.0), Sense::click());
    if resp.hovered() || *open || resp.is_pointer_button_down_on() {
        ui.painter().circle_filled(r.center(), 14.5, t.hover);
    }
    let inner = if in_row { t.sheet } else { display_color([was[0], was[1], was[2], 0xFF], dark) };
    draw_rainbow(ui.painter(), r.center(), 11.0, inner);
    if in_row {
        icons::draw_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(11.0, 11.0)), icons::Icon::Plus, t.fg);
    }
    if resp.on_hover_text("More colours and opacity").clicked() {
        *open = !*open;
    }
    *color != was
}

/// Every tone, the opacity, the recent colours and a free choice.
fn palette(ui: &mut Ui, color: &mut [u8; 4], hl: bool, recent: &mut Vec<[u8; 4]>) -> bool {
    let dark = ui.visuals().dark_mode;
    let t = Theme::of(dark);
    let cur = *color;
    ui.set_min_width(13.0 * CELL);
    ui.spacing_mut().item_spacing = vec2(0.0, 6.0);

    let mut picked: Option<[u8; 3]> = None;
    let mut swatch = |ui: &mut Ui, c: [u8; 3], name: String| {
        let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
        let sel = c == rgb(cur);
        let fill = display_color([c[0], c[1], c[2], 0xFF], dark);
        if sel {
            ui.painter().circle_stroke(r.center(), 11.0, egui::Stroke::new(2.0, t.accent_text));
        } else if resp.hovered() {
            ui.painter().circle_filled(r.center(), 11.0, t.hover);
        }
        ui.painter().circle_filled(r.center(), 8.5, fill);
        ui.painter().circle_stroke(r.center(), 8.5, egui::Stroke::new(1.0, Color32::from_black_alpha(if dark { 0 } else { 26 })));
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
        ui.painter().rect_filled(r, 0.0, display_color(cur, dark));
        let mut pct = (cur[3] as f32 / 255.0 * 100.0).round();
        ui.spacing_mut().slider_width = 13.0 * CELL - 34.0 - 8.0 - 70.0;
        let resp = ui.add(egui::Slider::new(&mut pct, 10.0..=100.0).suffix("%").step_by(1.0).fixed_decimals(0).show_value(true)).on_hover_text("Opacity: lower it for faded, see-through ink");
        if resp.changed() {
            let a = (pct / 100.0 * 255.0).round() as u8;
            *color = [cur[0], cur[1], cur[2], a];
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new("Fade").small().color(t.dim));
        for (pct, label) in [(100, "100%"), (70, "70%"), (45, "45%"), (25, "25%")] {
            let a = (pct as f32 / 100.0 * 255.0).round() as u8;
            if ui.selectable_label(cur[3] == a, label).clicked() {
                *color = [cur[0], cur[1], cur[2], a];
            }
        }
    });

    if !recent.is_empty() {
        ui.label(egui::RichText::new("Recent").small().color(t.dim));
        ui.horizontal(|ui| {
            for &c in recent.iter() {
                let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                checker(ui.painter(), Rect::from_center_size(r.center(), vec2(17.0, 17.0)), 8.5, dark);
                ui.painter().circle_filled(r.center(), 8.5, display_color(c, dark));
                if rgb(c) == rgb(cur) && c[3] == cur[3] {
                    ui.painter().circle_stroke(r.center(), 11.0, egui::Stroke::new(2.0, t.accent_text));
                }
                if resp.clicked() {
                    *color = c;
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
        *color = full;
        remember(recent, full);
    }
    *color != cur
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [200, 0, 0, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const YELLOW: [u8; 4] = [255, 225, 77, 92];

    fn page() -> Page {
        let ink = |brush, color| Stroke { brush, color, width: 2.0, points: vec![InkPoint { x: 1.0, y: 1.0, w: 1.0 }] };
        let mut pg = Page::default();
        pg.strokes = vec![ink(Brush::Felt, BLACK), ink(Brush::Highlighter, YELLOW), ink(Brush::Brush, BLACK)];
        let pic = |text| Picture { id: "p".into(), x: 0.0, y: 0.0, w: 9.0, h: 9.0, diagram: None, text, table: None };
        pg.pictures = vec![pic(Some(Box::new(TextCard { text: "Hi".into(), size: 11.0, color: BLACK }))), pic(None)];
        pg
    }

    fn sel(strokes: &[usize], pictures: &[usize]) -> Selection {
        Selection { page: 0, strokes: strokes.to_vec(), pictures: pictures.to_vec(), joined: false }
    }

    #[test]
    fn a_colour_goes_to_the_selected_ink_and_text_only() {
        let mut pg = page();
        recolor(&mut pg, &sel(&[0, 1], &[0, 1]), RED);
        assert_eq!(pg.strokes[0].color, RED);
        assert_eq!(pg.strokes[1].color, YELLOW, "a highlight under the words keeps its colour");
        assert_eq!(pg.strokes[2].color, BLACK, "not selected");
        assert_eq!(pg.pictures[0].text.as_ref().unwrap().color, RED);
    }

    #[test]
    fn highlights_alone_can_change_colour() {
        let mut pg = page();
        assert_eq!(selected_color(&pg, &sel(&[1], &[])), Some((YELLOW, true)));
        recolor(&mut pg, &sel(&[1], &[]), RED);
        assert_eq!(pg.strokes[1].color, RED);
    }

    #[test]
    fn only_ink_and_text_have_a_colour() {
        let pg = page();
        assert_eq!(selected_color(&pg, &sel(&[1, 2], &[])), Some((BLACK, false)));
        assert_eq!(selected_color(&pg, &sel(&[], &[0])), Some((BLACK, false)));
        assert_eq!(selected_color(&pg, &sel(&[], &[1])), None);
    }
}
