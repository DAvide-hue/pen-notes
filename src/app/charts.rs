//! Inserting editable charts on a page and the window that edits them.

use super::*;
use crate::diagram::{self, Curve, Diagram, Kind, Trajectory};

/// The chart being edited: which picture, and the page as it was (for Cancel and Undo).
pub(super) struct ChartEditor {
    pub page: usize,
    pub pic: usize,
    pub before: Page,
    pub is_new: bool,
    /// The trajectory start being dragged in the preview.
    pub drag: Option<usize>,
}

/// Colours a chart line can have.
const CHART_COLORS: [[u8; 4]; 8] = PEN_COLORS;

impl PenNotesApp {
    /// The chart drawn for this size (worked out once, then reused while nothing changes).
    pub(super) fn drawing_for(&mut self, d: &Diagram, w: f32, h: f32) -> Arc<crate::diagram::Drawing> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(d).unwrap_or_default().hash(&mut hasher);
        w.to_bits().hash(&mut hasher);
        h.to_bits().hash(&mut hasher);
        let key = hasher.finish();
        if let Some(dr) = self.diagram_cache.get(&key) {
            return dr.clone();
        }
        if self.diagram_cache.len() > 96 {
            self.diagram_cache.clear();
        }
        let dr = Arc::new(diagram::render(d, w, h));
        self.diagram_cache.insert(key, dr.clone());
        dr
    }

    /// A spreadsheet's table drawn for its box (worked out once, then reused: imported tables
    /// don't change).
    pub(super) fn table_drawing(&mut self, pic: &Picture) -> Option<Arc<crate::diagram::Drawing>> {
        use std::hash::{Hash, Hasher};
        let t = pic.table.as_deref()?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        ("table", &pic.id, &t.title, t.rows.len(), t.cols.len()).hash(&mut hasher);
        pic.w.to_bits().hash(&mut hasher);
        pic.h.to_bits().hash(&mut hasher);
        let key = hasher.finish();
        if let Some(dr) = self.diagram_cache.get(&key) {
            return Some(dr.clone());
        }
        if self.diagram_cache.len() > 96 {
            self.diagram_cache.clear();
        }
        let dr = Arc::new(crate::sheet::render(t, pic.w, pic.h));
        self.diagram_cache.insert(key, dr.clone());
        Some(dr)
    }

    /// Put a new chart in the middle of the page in view and open its editor.
    pub(super) fn insert_chart(&mut self, kind: Kind, now: f64) {
        let view = self.last_view;
        let page = self.current_page(view).min(self.nb().pages.len() - 1);
        let xf = self.page_xf(view, page);
        let (w, h) = kind.default_size();
        let c = xf.to_page(view.center());
        let x = (c.x - w / 2.0).clamp(10.0, (PAGE_W - w - 10.0).max(10.0));
        let y = (c.y - h / 2.0).clamp(10.0, (PAGE_H - h - 10.0).max(10.0));
        let before = self.nb().pages[page].clone();
        let pic = Picture { id: new_id(), x, y, w, h, diagram: Some(Box::new(Diagram::new(kind))), text: None, table: None };
        self.nb_mut().pages[page].pictures.push(pic);
        let idx = self.nb().pages[page].pictures.len() - 1;
        self.selection = Some(Selection { page, strokes: vec![], pictures: vec![idx], joined: false });
        self.switch_to(Tool::Lasso);
        self.chart_editor = Some(ChartEditor { page, pic: idx, before, is_new: true, drag: None });
        self.touch(now);
    }

    pub(super) fn open_chart_editor(&mut self, page: usize, pic: usize) {
        let Some(p) = self.nb().pages.get(page).and_then(|pg| pg.pictures.get(pic)) else { return };
        if p.diagram.is_none() {
            return;
        }
        let before = self.nb().pages[page].clone();
        self.selection = Some(Selection { page, strokes: vec![], pictures: vec![pic], joined: false });
        self.chart_editor = Some(ChartEditor { page, pic, before, is_new: false, drag: None });
    }

    /// The single chart selected with the lasso, if that's what is selected.
    pub(super) fn selected_chart(&self) -> Option<(usize, usize)> {
        let sel = self.selection.as_ref()?;
        if !sel.strokes.is_empty() || sel.pictures.len() != 1 {
            return None;
        }
        let pic = self.nb().pages.get(sel.page)?.pictures.get(sel.pictures[0])?;
        pic.diagram.is_some().then_some((sel.page, sel.pictures[0]))
    }

    /// The chart stays as it was edited: one undo step.
    pub(super) fn keep_chart(&mut self, ed: ChartEditor, now: f64) {
        if self.nb().pages.get(ed.page).is_some_and(|p| *p != ed.before) {
            self.push_undo(ed.page, ed.before);
            self.touch(now);
        }
    }

    pub(super) fn chart_editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.chart_editor.take() else { return };
        let now = ctx.input(|i| i.time);
        let Some(pic) = self.nb().pages.get(ed.page).and_then(|pg| pg.pictures.get(ed.pic)).cloned() else { return };
        let Some(original) = pic.diagram.clone() else { return };
        let mut d: Diagram = (*original).clone();
        let (mut w, mut h) = (pic.w, pic.h);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let page_bg = display_color(self.nb().page_color, dark);
        let screen = ctx.content_rect();
        let wide = screen.width() >= 820.0;
        let win_w = (screen.width() - 40.0).min(if wide { 960.0 } else { 560.0 });
        let mut close: Option<bool> = None; // Some(true) = keep the changes, Some(false) = cancel

        modal(ctx, "chart-editor").show(ctx, |ui| {
            ui.set_width(win_w);
            ui.horizontal(|ui| {
                ui.heading(if ed.is_new { format!("New {}", d.kind.name().to_lowercase()) } else { d.kind.name().to_owned() });
            });
            if d.kind.is_system() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Show as").color(t.dim));
                    for k in Kind::SYSTEM {
                        if ui.selectable_label(d.kind == k, k.short()).clicked() && d.kind != k {
                            d.kind = k;
                            let (nw, nh) = k.default_size();
                            // Bode needs more height for its two plots.
                            if k == Kind::Bode && h < nh * 0.9 {
                                h = (w * nh / nw).max(h);
                            }
                        }
                    }
                });
            }
            ui.add_space(6.0);

            let preview_max = if wide { vec2(win_w - 430.0, 440.0) } else { vec2(win_w, 300.0) };
            let drawing = self.drawing_for(&d, w, h);
            let (pw, ph) = (w, h);
            let mut preview = |ui: &mut Ui, d: &mut Diagram| {
                let k = (preview_max.x / pw).min(preview_max.y / ph);
                let size = vec2(pw * k, ph * k);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                ui.painter().rect_filled(rect.expand(6.0), 0.0, if dark { Color32::from_gray(20) } else { Color32::from_gray(225) });
                crate::diagram::paint(ui.painter(), &drawing, rect.min, k, vec2(pw, ph), Some(page_bg), dark);
                if d.kind == Kind::Phase {
                    if let Some(f) = drawing.frame {
                        let local = |p: Pos2| [(p.x - rect.min.x) / k, (p.y - rect.min.y) / k];
                        let near = |p: Pos2, d: &Diagram| {
                            d.trajectories.iter().position(|tr| {
                                let s = f.to_local(tr.x, tr.y);
                                (pos2(rect.min.x + s[0] * k, rect.min.y + s[1] * k) - p).length() < 14.0
                            })
                        };
                        if resp.drag_started() {
                            ed.drag = resp.interact_pointer_pos().and_then(|p| near(p, d));
                        }
                        if let (Some(i), Some(p)) = (ed.drag, resp.interact_pointer_pos()) {
                            if resp.dragged() && f.contains(local(p)) {
                                let (x, y) = f.to_data(local(p));
                                if let Some(tr) = d.trajectories.get_mut(i) {
                                    tr.x = round_to(x, f.ax.max - f.ax.min);
                                    tr.y = round_to(y, f.ay.max - f.ay.min);
                                }
                            }
                        }
                        if resp.drag_stopped() {
                            ed.drag = None;
                        }
                        if resp.clicked() {
                            if let Some(p) = resp.interact_pointer_pos().filter(|p| f.contains(local(*p))) {
                                if near(p, d).is_none() {
                                    let (x, y) = f.to_data(local(p));
                                    let color = diagram::CYCLE[d.trajectories.len() % diagram::CYCLE.len()];
                                    d.trajectories.push(Trajectory { x: round_to(x, f.ax.max - f.ax.min), y: round_to(y, f.ay.max - f.ay.min), color });
                                }
                            }
                        }
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                        }
                    }
                }
                for e in &drawing.errors {
                    ui.colored_label(t.red, e);
                }
                if d.kind == Kind::Phase {
                    ui.label(egui::RichText::new("Tap the chart to start a trajectory there; drag a dot to move it.").small().color(t.dim));
                }
            };
            let controls_h = if wide { 440.0 } else { (screen.height() - 300.0 - 230.0).max(180.0) };
            if wide {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(400.0);
                        egui::ScrollArea::vertical().max_height(controls_h).show(ui, |ui| chart_controls(ui, &mut d, &mut w, &mut h, dark));
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| preview(ui, &mut d));
                });
            } else {
                preview(ui, &mut d);
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(controls_h).show(ui, |ui| chart_controls(ui, &mut d, &mut w, &mut h, dark));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary_button(ui, "Done").clicked() {
                    close = Some(true);
                }
                if ui.button(if ed.is_new { "Don't add" } else { "Cancel" }).clicked() {
                    close = Some(false);
                }
            });
        });

        // Show the changes on the page straight away.
        if d != *original || w != pic.w || h != pic.h {
            ctx.request_repaint();
            if let Some(p) = self.nb_mut().pages.get_mut(ed.page).and_then(|pg| pg.pictures.get_mut(ed.pic)) {
                p.diagram = Some(Box::new(d));
                p.w = w;
                p.h = h;
            }
        }
        match close {
            None => self.chart_editor = Some(ed),
            Some(true) => {
                self.keep_chart(ed, now);
                self.show_toast("Select the chart with the lasso to move or resize it; tap it twice to edit it again.", now);
            }
            Some(false) => {
                self.nb_mut().pages[ed.page] = ed.before;
                if ed.is_new {
                    self.selection = None;
                }
                self.touch(now);
            }
        }
    }
}

/// Round a value picked with a tap to something readable for the range shown.
fn round_to(v: f64, span: f64) -> f64 {
    let step = 10f64.powf((span / 200.0).log10().floor());
    (v / step).round() * step
}

fn section(ui: &mut Ui, text: &str, dark: bool) {
    ui.add_space(6.0);
    ui.label(theme::section(text, dim_color(dark)));
}

/// A round colour button that opens the list of colours.
fn color_button(ui: &mut Ui, color: &mut [u8; 4], dark: bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    ui.painter().circle_filled(r.center(), 9.0, display_color(*color, dark));
    ui.painter().circle_stroke(r.center(), 9.0, egui::Stroke::new(1.0, Color32::from_gray(130)));
    egui::Popup::menu(&resp).show(|ui| {
        ui.horizontal(|ui| {
            for (c, name) in CHART_COLORS.iter().zip(PEN_COLOR_NAMES) {
                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                ui.painter().circle_filled(r.center(), 10.0, display_color(*c, dark));
                if *c == *color {
                    ui.painter().circle_stroke(r.center(), 12.5, egui::Stroke::new(2.0, accent()));
                }
                if resp.on_hover_text(name).clicked() {
                    *color = *c;
                    ui.close();
                }
            }
        });
    });
}

fn number(ui: &mut Ui, v: &mut f64, speed: f64) {
    ui.add(egui::DragValue::new(v).speed(speed).max_decimals(4));
}

/// A list of formulas with a colour each: y = f(x) curves or G(s) systems.
fn curve_list(ui: &mut Ui, d: &mut Diagram, prefix: &str, add: &str, examples: &[(&str, &str)], dark: bool) {
    let mut remove = None;
    let n = d.curves.len();
    let field_w = (ui.available_width() - 150.0).max(120.0);
    for (i, c) in d.curves.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            color_button(ui, &mut c.color, dark);
            ui.label(prefix);
            text_field(ui, &mut c.expr, field_w, false);
            if n > 1 && ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        d.curves.remove(i);
    }
    ui.horizontal(|ui| {
        if d.curves.len() < 6 && ui.button(add).clicked() {
            let color = diagram::CYCLE[d.curves.len() % diagram::CYCLE.len()];
            let expr = d.curves.last().map(|c| c.expr.clone()).unwrap_or_default();
            d.curves.push(Curve { expr, color });
        }
        let ex = ui.button("Examples\u{2026}");
        egui::Popup::menu(&ex).show(|ui| {
            for (name, e) in examples {
                if ui.button(format!("{name}:  {e}")).clicked() {
                    if let Some(c) = d.curves.last_mut() {
                        c.expr = (*e).to_owned();
                    }
                    ui.close();
                }
            }
        });
    });
}

fn chart_controls(ui: &mut Ui, d: &mut Diagram, w: &mut f32, h: &mut f32, dark: bool) {
    ui.spacing_mut().item_spacing.y = 6.0;
    match d.kind {
        Kind::Function => {
            section(ui, "Curves", dark);
            curve_list(ui, d, "y =", "+ Add curve", diagram::function_examples(), dark);
            ui.label(egui::RichText::new("Use x, numbers, + \u{2212} * / ^ and sin, cos, exp, ln, sqrt, abs\u{2026}").small().color(dim_color(dark)));
            section(ui, "Range", dark);
            ui.horizontal(|ui| {
                ui.label("x from");
                number(ui, &mut d.x_min, 0.1);
                ui.label("to");
                number(ui, &mut d.x_max, 0.1);
            });
            tick(ui, &mut d.y_auto, "Fit y to the curves");
            if !d.y_auto {
                ui.horizontal(|ui| {
                    ui.label("y from");
                    number(ui, &mut d.y_min, 0.1);
                    ui.label("to");
                    number(ui, &mut d.y_max, 0.1);
                });
            }
        }
        Kind::Bode | Kind::Nyquist | Kind::Step | Kind::PoleZero | Kind::RootLocus => {
            section(ui, "Systems", dark);
            curve_list(ui, d, "G(s) =", "+ Add system", diagram::system_examples(), dark);
            ui.label(egui::RichText::new("Write G(s) with s, for example 10/(s^2+2s+10) or (s+1)/(s(s+10)).").small().color(dim_color(dark)));
            section(ui, "Options", dark);
            match d.kind {
                Kind::Bode => {
                    ui.horizontal(|ui| {
                        tick(ui, &mut d.show_mag, "Magnitude");
                        tick(ui, &mut d.show_phase, "Phase");
                    });
                    tick(ui, &mut d.margins, "Gain and phase margins");
                }
                Kind::Step => {
                    tick(ui, &mut d.impulse, "Impulse response instead of step");
                    if !d.impulse {
                        tick(ui, &mut d.final_value, "Line at the final value");
                    }
                    tick(ui, &mut d.t_auto, "Choose the duration for me");
                    if !d.t_auto {
                        ui.horizontal(|ui| {
                            ui.label("Up to");
                            number(ui, &mut d.t_end, 0.1);
                            ui.label("s");
                        });
                    }
                }
                Kind::RootLocus => {
                    ui.label(egui::RichText::new("Where the closed-loop poles go (1 + K\u{00b7}G(s) = 0) as K grows from 0: \u{00d7} poles, \u{25cb} zeros.").small().color(dim_color(dark)));
                }
                Kind::PoleZero => {
                    ui.label(egui::RichText::new("\u{00d7} poles, \u{25cb} zeros.").small().color(dim_color(dark)));
                }
                _ => {}
            }
            if matches!(d.kind, Kind::Bode | Kind::Nyquist) {
                tick(ui, &mut d.w_auto, "Choose the frequencies for me");
                if !d.w_auto {
                    ui.horizontal(|ui| {
                        ui.label("\u{03c9} from");
                        ui.add(egui::DragValue::new(&mut d.w_min).speed(0.01).range(1e-6..=1e8));
                        ui.label("to");
                        ui.add(egui::DragValue::new(&mut d.w_max).speed(1.0).range(1e-6..=1e9));
                        ui.label("rad/s");
                    });
                }
            }
        }
        Kind::Phase => {
            section(ui, "System", dark);
            let field_w = (ui.available_width() - 60.0).max(120.0);
            ui.horizontal(|ui| {
                ui.label("x' =");
                text_field(ui, &mut d.fx, field_w, false);
            });
            ui.horizontal(|ui| {
                ui.label("y' =");
                text_field(ui, &mut d.fy, field_w, false);
            });
            let ex = ui.button("Examples\u{2026}");
            egui::Popup::menu(&ex).show(|ui| {
                for (name, fx, fy, xr, yr) in diagram::phase_examples() {
                    if ui.button(*name).clicked() {
                        d.fx = (*fx).to_owned();
                        d.fy = (*fy).to_owned();
                        d.x_min = -xr;
                        d.x_max = *xr;
                        d.y_min = -yr;
                        d.y_max = *yr;
                        ui.close();
                    }
                }
            });
            section(ui, "Range", dark);
            ui.horizontal(|ui| {
                ui.label("x from");
                number(ui, &mut d.x_min, 0.1);
                ui.label("to");
                number(ui, &mut d.x_max, 0.1);
            });
            ui.horizontal(|ui| {
                ui.label("y from");
                number(ui, &mut d.y_min, 0.1);
                ui.label("to");
                number(ui, &mut d.y_max, 0.1);
            });
            section(ui, "Show", dark);
            ui.horizontal(|ui| {
                tick(ui, &mut d.field, "Direction arrows");
                if d.field {
                    color_button(ui, &mut d.field_color, dark);
                    ui.add(egui::Slider::new(&mut d.field_density, 6..=32).text("density"));
                }
            });
            tick(ui, &mut d.equilibria, "Equilibrium points (with their type)");
            tick(ui, &mut d.nullclines, "Nullclines (x' = 0 orange, y' = 0 pink)");
            section(ui, "Trajectories", dark);
            ui.horizontal(|ui| {
                ui.label("Follow for");
                ui.add(egui::DragValue::new(&mut d.t_max).speed(0.2).range(0.1..=1000.0));
                ui.label("s");
                tick(ui, &mut d.backward, "also backwards");
            });
            let mut remove = None;
            for (i, tr) in d.trajectories.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    color_button(ui, &mut tr.color, dark);
                    ui.label("start x");
                    number(ui, &mut tr.x, 0.05);
                    ui.label("y");
                    number(ui, &mut tr.y, 0.05);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                d.trajectories.remove(i);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("+ Add").clicked() {
                    let color = diagram::CYCLE[d.trajectories.len() % diagram::CYCLE.len()];
                    d.trajectories.push(Trajectory { x: (d.x_min + d.x_max) / 4.0, y: (d.y_min + d.y_max) / 4.0, color });
                }
                if ui.button("Ring of 8").clicked() {
                    let (cx, cy) = ((d.x_min + d.x_max) / 2.0, (d.y_min + d.y_max) / 2.0);
                    let (rx, ry) = ((d.x_max - d.x_min) * 0.35, (d.y_max - d.y_min) * 0.35);
                    for k in 0..8 {
                        let a = std::f64::consts::TAU * k as f64 / 8.0;
                        let color = diagram::CYCLE[k % diagram::CYCLE.len()];
                        d.trajectories.push(Trajectory { x: round_to(cx + rx * a.cos(), rx * 2.0), y: round_to(cy + ry * a.sin(), ry * 2.0), color });
                    }
                }
                if !d.trajectories.is_empty() && ui.button("Remove all").clicked() {
                    d.trajectories.clear();
                }
            });
        }
    }
    section(ui, "Look", dark);
    ui.horizontal(|ui| {
        ui.label("Title");
        let tw = (ui.available_width() - 10.0).max(120.0);
        text_field(ui, &mut d.title, tw, false);
    });
    ui.horizontal(|ui| {
        tick(ui, &mut d.grid, "Grid");
        ui.add(egui::Slider::new(&mut d.line_width, 0.5..=4.0).text("line width"));
    });
    ui.horizontal(|ui| {
        ui.label("Size on the page");
        ui.add(egui::DragValue::new(w).speed(1.0).range(120.0..=PAGE_W));
        ui.label("\u{00d7}");
        ui.add(egui::DragValue::new(h).speed(1.0).range(90.0..=PAGE_H));
        ui.label("pt");
    });
}
