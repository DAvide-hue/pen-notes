//! The home screen's side menu: Home, Recent, and every folder as a tree that opens and closes,
//! with Settings, light / dark mode and Google Drive sync at the bottom; and the Settings window.

use super::*;

/// Soft colours for folders, chosen from the folder's id so each keeps its own.
const FOLDER_HUES: [f32; 8] = [238.0, 200.0, 160.0, 120.0, 40.0, 18.0, 340.0, 285.0];

pub(super) fn folder_color(id: &str, dark: bool) -> Color32 {
    let h = id.bytes().fold(5381u32, |a, b| a.wrapping_mul(33) ^ b as u32);
    let hue = FOLDER_HUES[(h % FOLDER_HUES.len() as u32) as usize];
    let [r, g, b] = colors::hsl(hue, if dark { 0.45 } else { 0.62 }, if dark { 0.58 } else { 0.66 });
    Color32::from_rgb(r, g, b)
}

fn draw_folder_icon(p: &Painter, r: Rect, color: Color32, open: bool) {
    let w = r.width();
    let h = w * 0.78;
    let top = r.center().y - h / 2.0;
    let tab = Rect::from_min_size(pos2(r.left(), top), vec2(w * 0.45, h * 0.3));
    p.rect_filled(tab, 2.0, color.gamma_multiply(0.85));
    let body = Rect::from_min_max(pos2(r.left(), top + h * 0.18), pos2(r.right(), top + h));
    p.rect_filled(body, 3.0, color);
    if open {
        let flap = Rect::from_min_max(pos2(r.left() + w * 0.08, top + h * 0.42), pos2(r.right(), top + h));
        p.rect_filled(flap, 3.0, color.lerp_to_gamma(Color32::WHITE, 0.25));
    }
}

fn draw_home_icon(p: &Painter, r: Rect, c: Color32) {
    let s = egui::Stroke::new(1.7, c);
    let (l, rt, t, b) = (r.left() + 2.0, r.right() - 2.0, r.top() + 2.0, r.bottom() - 1.0);
    let mid = r.center().x;
    p.line_segment([pos2(l - 1.0, t + 7.0), pos2(mid, t)], s);
    p.line_segment([pos2(mid, t), pos2(rt + 1.0, t + 7.0)], s);
    p.add(Shape::line(vec![pos2(l + 1.5, t + 5.5), pos2(l + 1.5, b), pos2(rt - 1.5, b), pos2(rt - 1.5, t + 5.5)], s));
}

fn draw_clock_icon(p: &Painter, r: Rect, c: Color32) {
    let s = egui::Stroke::new(1.7, c);
    let rad = r.width() * 0.45;
    p.circle_stroke(r.center(), rad, s);
    p.line_segment([r.center(), r.center() + vec2(0.0, -rad * 0.6)], s);
    p.line_segment([r.center(), r.center() + vec2(rad * 0.45, rad * 0.3)], s);
}

/// A signpost: the welcome tour.
fn draw_tour_icon(p: &Painter, r: Rect, c: Color32) {
    let s = r.height() / 18.0;
    let o = r.center();
    let st = egui::Stroke::new(1.5 * s, c);
    p.line_segment([o + vec2(0.0, -7.5) * s, o + vec2(0.0, 8.0) * s], st);
    let sign = |y: f32, left: bool| {
        let (a, b) = if left { (-6.5, 3.0) } else { (-3.0, 6.5) };
        let tip = if left { a - 2.5 } else { b + 2.5 };
        let pts = vec![o + vec2(a, y - 2.4) * s, o + vec2(b, y - 2.4) * s, o + vec2(if left { b } else { tip }, y) * s, o + vec2(b, y + 2.4) * s, o + vec2(a, y + 2.4) * s, o + vec2(if left { tip } else { a }, y) * s];
        p.add(Shape::closed_line(pts, st));
    };
    sign(-3.5, false);
    sign(2.5, true);
}

/// A cog: Settings.
fn draw_gear_icon(p: &Painter, r: Rect, c: Color32) {
    let o = r.center();
    let rad = r.width() * 0.3;
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([o + d * rad, o + d * r.width() * 0.46], egui::Stroke::new(2.6, c));
    }
    p.circle_filled(o, rad + 0.6, c);
    p.circle_filled(o, rad * 0.45, Theme::of(c.r() > 128).bar);
}

fn draw_moon_icon(p: &Painter, r: Rect, c: Color32, bg: Color32, dark: bool) {
    if dark {
        // A sun: switch to light mode.
        p.circle_filled(r.center(), r.width() * 0.2, c);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0;
            let d = vec2(a.cos(), a.sin());
            p.line_segment([r.center() + d * r.width() * 0.32, r.center() + d * r.width() * 0.46], egui::Stroke::new(1.5, c));
        }
    } else {
        p.circle_filled(r.center(), r.width() * 0.4, c);
        p.circle_filled(r.center() + vec2(r.width() * 0.2, -r.width() * 0.16), r.width() * 0.34, bg);
    }
}

/// A row of the side menu; returns the row and whether its arrow (if any) was tapped.
fn nav_row(ui: &mut Ui, depth: usize, selected: bool, kids: Option<bool>, label: &str, count: Option<usize>, icon: impl FnOnce(&Painter, Rect, Color32)) -> (egui::Response, bool) {
    let t = Theme::of(ui.visuals().dark_mode);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let sel = shown(selected);
    let hov = shown(resp.hovered() && !selected);
    let down = shown(resp.is_pointer_button_down_on());
    let row = r.shrink2(vec2(2.0 + down, 1.0 + down * 0.5));
    if hov > 0.0 {
        ui.painter().rect_filled(row, 9.0, t.hover.gamma_multiply(hov));
    }
    if sel > 0.0 {
        ui.painter().rect_filled(row, 9.0, t.accent_soft.gamma_multiply(sel));
        // A little bar on the left that grows in.
        let bar = Rect::from_center_size(pos2(row.left() + 2.0, row.center().y), vec2(3.0, 16.0 * sel));
        ui.painter().rect_filled(bar, 2.0, t.accent_text.gamma_multiply(sel));
    }
    let x0 = row.left() + 8.0 + depth as f32 * 16.0;
    let arrow = Rect::from_center_size(pos2(x0 + 7.0, row.center().y), vec2(18.0, 26.0));
    let mut arrow_hit = false;
    if let Some(open) = kids {
        let turn = shown(open);
        let a = turn * std::f32::consts::FRAC_PI_2;
        let (c, s) = (a.cos(), a.sin());
        let rot = |v: Vec2| vec2(v.x * c - v.y * s, v.x * s + v.y * c);
        let m = arrow.center();
        let pts = vec![m + rot(vec2(-2.0, -4.0)), m + rot(vec2(3.0, 0.0)), m + rot(vec2(-2.0, 4.0))];
        ui.painter().add(Shape::line(pts, egui::Stroke::new(1.6, t.dim)));
        arrow_hit = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| arrow.expand2(vec2(4.0, 0.0)).contains(p));
    }
    let icon_r = Rect::from_center_size(pos2(x0 + 26.0, row.center().y), vec2(18.0, 18.0));
    icon(ui.painter(), icon_r, t.fg.lerp_to_gamma(t.accent_text, sel));
    let text_x = icon_r.right() + 10.0;
    let right = row.right() - 10.0;
    let mut text_right = right;
    if let Some(n) = count {
        let g = ui.painter().layout_no_wrap(n.to_string(), FontId::proportional(12.0), t.dim);
        text_right = right - g.size().x - 8.0;
        ui.painter().galley(pos2(right - g.size().x, row.center().y - g.size().y / 2.0), g, t.dim);
    }
    let color = t.fg.lerp_to_gamma(t.accent_text, sel);
    let font = FontId::proportional(14.5);
    let g = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let clip = Rect::from_min_max(pos2(text_x, row.top()), pos2(text_right, row.bottom()));
    ui.painter().with_clip_rect(clip).galley(pos2(text_x, row.center().y - g.size().y / 2.0), g, color);
    (resp, arrow_hit)
}

impl PenNotesApp {
    /// Notebooks in this folder and every folder inside it.
    fn notebooks_under(&self, id: &str) -> usize {
        let mut n = 0;
        let mut stack = vec![id.to_owned()];
        let mut seen = 0;
        while let Some(f) = stack.pop() {
            seen += 1;
            if seen > 4096 {
                break;
            }
            n += self.lib.notebooks.iter().filter(|nb| nb.folder.as_deref() == Some(f.as_str())).count();
            stack.extend(self.lib.folders.iter().filter(|g| g.parent.as_deref() == Some(f.as_str())).map(|g| g.id.clone()));
        }
        n
    }

    pub(super) fn home_sidebar(&mut self, ui: &mut Ui, now: f64, wide: bool) {
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        // The folders around the one shown stay open.
        let mut cur = self.folder_view.clone();
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let parent = self.lib.folder(&c).and_then(|f| f.parent.clone());
            if let Some(p) = &parent {
                self.expanded.insert(p.clone());
            }
            cur = parent;
        }
        let mut chose = false;

        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            ui.painter().rect_filled(r, 9.0, ACCENT);
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let x = i as f32 / 16.0;
                pos2(r.left() + 7.0 + x * 16.0, r.center().y + 1.5 + (x * 6.0).sin() * 4.0 * (1.0 - x * 0.4))
            }).collect();
            ui.painter().add(Shape::line(pts, egui::Stroke::new(2.2, Color32::WHITE)));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Pen Notes").size(18.0).strong().color(t.fg));
        });
        ui.add_space(16.0);

        let total = self.lib.notebooks.len();
        let home_sel = self.folder_view.is_none() && !self.show_recent;
        if nav_row(ui, 0, home_sel, None, "Home", Some(total), draw_home_icon).0.clicked() {
            self.folder_view = None;
            self.show_recent = false;
            chose = true;
        }
        if nav_row(ui, 0, self.show_recent, None, "Recent", None, draw_clock_icon).0.clicked() {
            self.show_recent = true;
            chose = true;
        }

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(egui::RichText::new("FOLDERS").size(11.0).strong().color(t.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                let hov = shown(resp.hovered());
                ui.painter().circle_filled(r.center(), 11.0, t.hover.gamma_multiply(hov));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(17.0), t.dim.lerp_to_gamma(t.fg, hov));
                if resp.on_hover_text("New folder").clicked() {
                    self.new_folder_in(None, now);
                }
            });
        });
        ui.add_space(4.0);

        let bottom_h = if self.sync.is_some() { 130.0 } else { 90.0 };
        let tree_h = (ui.available_height() - bottom_h).max(60.0);
        egui::ScrollArea::vertical().id_salt("folder-tree").max_height(tree_h).auto_shrink([false, true]).show(ui, |ui| {
            let mut rows: Vec<(String, usize)> = Vec::new();
            fn walk(app: &PenNotesApp, parent: Option<&str>, depth: usize, out: &mut Vec<(String, usize)>) {
                if depth > 24 {
                    return;
                }
                let mut kids: Vec<&Folder> = app.lib.folders.iter().filter(|f| f.parent.as_deref() == parent).collect();
                kids.sort_by_key(|f| f.name.to_lowercase());
                for f in kids {
                    out.push((f.id.clone(), depth));
                    if app.expanded.contains(&f.id) {
                        walk(app, Some(&f.id), depth + 1, out);
                    }
                }
            }
            walk(self, None, 0, &mut rows);
            if rows.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(egui::RichText::new("No folders yet. Tap + to make one.").size(12.5).color(t.dim));
                });
            }
            for (id, depth) in rows {
                let Some(f) = self.lib.folder(&id).cloned() else { continue };
                let has_kids = self.lib.folders.iter().any(|g| g.parent.as_deref() == Some(id.as_str()));
                let open = self.expanded.contains(&id);
                let selected = self.folder_view.as_deref() == Some(id.as_str()) && !self.show_recent;
                let color = folder_color(&id, dark);
                let count = self.notebooks_under(&id);
                let (resp, arrow) = nav_row(ui, depth, selected, has_kids.then_some(open), &f.name, Some(count), |p, r, _| draw_folder_icon(p, r, color, selected));
                if arrow {
                    if open {
                        self.expanded.remove(&id);
                    } else {
                        self.expanded.insert(id.clone());
                    }
                } else if resp.clicked() {
                    self.folder_view = Some(id.clone());
                    self.show_recent = false;
                    if has_kids {
                        self.expanded.insert(id.clone());
                    }
                    chose = true;
                }
                resp.context_menu(|ui| {
                    if ui.button("Open").clicked() {
                        self.folder_view = Some(id.clone());
                        self.show_recent = false;
                        ui.close();
                    }
                    if ui.button("New folder inside").clicked() {
                        self.new_folder_in(Some(id.clone()), now);
                        ui.close();
                    }
                    if ui.button("Rename").clicked() {
                        self.renaming_folder = Some((id.clone(), f.name.clone()));
                        ui.close();
                    }
                    if ui.button("Delete").clicked() {
                        self.confirm = Some(Confirm::DeleteFolder(id.clone()));
                        ui.close();
                    }
                });
            }
        });

        // Bottom: light / dark mode and sync.
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(12.0);
            if self.sync.is_some() {
                let (label, color) = self.sync_label();
                let (resp, _) = nav_row(ui, 0, false, None, &label, None, |p, r, _| {
                    p.circle_filled(r.center(), 4.5, color);
                    p.circle_stroke(r.center(), 7.5, egui::Stroke::new(1.0, color.gamma_multiply(0.4)));
                });
                if resp.on_hover_text("Google Drive sync").clicked() {
                    self.open_sync();
                }
            }
            if nav_row(ui, 0, self.settings_open, None, "Settings", None, draw_gear_icon).0.clicked() {
                self.settings_open = true;
            }
            if nav_row(ui, 0, false, None, "Tour of the app", None, draw_tour_icon).0.clicked() {
                self.open_guide(now);
            }
            let label = if dark { "Light mode" } else { "Dark mode" };
            let bg = t.bar;
            if nav_row(ui, 0, false, None, label, None, |p, r, c| draw_moon_icon(p, r, c, bg, dark)).0.clicked() {
                self.lib.dark_mode = !dark;
                setup_style(ui.ctx(), !dark);
                self.eink_refresh(now);
                self.touch_local(now);
            }
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(r.shrink2(vec2(12.0, 0.0)), 0.0, t.line);
        });

        // On a phone the menu covers the notebooks: close it once something is chosen.
        if chose && !wide {
            self.lib_sidebar = Some(false);
        }
    }

    pub(super) fn new_folder_in(&mut self, parent: Option<String>, now: f64) {
        let f = Folder { id: new_id(), name: "New folder".into(), parent: parent.clone(), modified: now_ms() };
        if let Some(p) = parent {
            self.expanded.insert(p);
        }
        self.renaming_folder = Some((f.id.clone(), f.name.clone()));
        self.lib.folders.push(f);
        self.show_recent = false;
        self.touch_local(now);
        self.sync_dirty = true;
    }

    /// Settings for the whole app (every notebook): from the home screen, or Settings… in a
    /// notebook's ••• menu.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let now = ctx.input(|i| i.time);
        let dim = dim_color(self.lib.dark_mode);
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::new("settings")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading("Settings");
            let max_h = (ctx.content_rect().height() - 160.0).max(160.0);
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                let head = |ui: &mut Ui, text: &str| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(text).size(11.0).strong().color(dim));
                };
                head(ui, "SCREEN");
                let mut dark = self.lib.dark_mode;
                if ui.checkbox(&mut dark, "Dark mode").changed() {
                    self.lib.dark_mode = dark;
                    setup_style(ui.ctx(), dark);
                    self.eink_refresh(now);
                    self.touch_local(now);
                }
                let mut eink = self.lib.eink;
                if ui.checkbox(&mut eink, "E-ink screen").on_hover_text("No animations or shadows, crisp ink, and the screen redrawn only when something changes").changed() {
                    self.lib.eink = eink;
                    self.lib.eink_auto_done = true;
                    crate::ink::set_eink(eink);
                    setup_style(ui.ctx(), self.lib.dark_mode);
                    self.touch_local(now);
                }
                #[cfg(target_os = "android")]
                if self.lib.eink {
                    if crate::android_eink::can_refresh_area()
                        && ui
                            .checkbox(&mut self.lib.eink_cleanup, "Clean up ink after writing")
                            .on_hover_text("A moment after the pen lifts, the part just written on is redrawn cleanly (it flashes once): no ragged lines or shadows")
                            .changed()
                    {
                        self.touch_local(now);
                    }
                    ui.small("On a Boox, choose Fast or Ultrafast for Pen Notes\nin the E-Ink Center: the pen keeps up better, and\nthe ink is cleaned up once you lift it.");
                }
                head(ui, "PEN");
                ui.checkbox(&mut self.pressure, "Pressure sensitivity");
                if ui.checkbox(&mut self.lib.scribble_erase, "Scribble to erase").on_hover_text("Scratch back and forth over writing to erase it").changed() {
                    self.touch_local(now);
                }
                #[cfg(target_os = "android")]
                {
                    let mut pen_only = self.lib.pen_only;
                    if ui.checkbox(&mut pen_only, "Pen only").changed() {
                        self.lib.pen_only = pen_only;
                        self.lib.pen_auto_done = true;
                        self.active = None;
                        self.pen_touch = None;
                        self.fingers.clear();
                        self.resting.clear();
                        self.touch_local(now);
                    }
                    ui.small(if self.lib.pen_only {
                        "The pen writes; fingers scroll, zoom and tap buttons.\nA hand resting on the screen does nothing."
                    } else {
                        "Fingers write too."
                    });
                }
                head(ui, "PAGES");
                if ui.checkbox(&mut self.lib.tidy_on_turn, "Tidy pages when turning").on_hover_text("A page you wrote on is tidied when you go to another page").changed() {
                    self.touch_local(now);
                }
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if self.sync.is_some() && ui.button("Google Drive sync\u{2026}").clicked() {
                        keep = false;
                        self.open_sync();
                    }
                    if ui.button("Tour of the app").clicked() {
                        keep = false;
                        self.open_guide(now);
                    }
                });
            });
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                if ui.button("Done").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        self.settings_open = keep;
    }
}
