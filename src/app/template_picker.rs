//! Choosing what pages look like: plain paper or a ready-made layout (Cornell notes, planners,
//! meeting notes…), for a new notebook, for pages added to a notebook, or for one page.

use super::*;
use crate::templates::{Category, Kind, Step, Template, TINTS};

pub(super) enum PickerMode {
    NewNotebook { folder: Option<String> },
    /// Pages added to the open notebook after this page.
    AddPages { after: usize },
    /// The layout of one page of the open notebook.
    ChangePage { page: usize },
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Choice {
    /// A new notebook's own paper: blank, lines, grid or dots.
    Paper(Pattern),
    /// A page with the notebook's own paper (no layout).
    Plain,
    Layout(Kind),
}

pub(super) struct TemplatePicker {
    pub mode: PickerMode,
    pub filter: Option<Category>,
    pub choice: Choice,
    pub tint: u8,
    /// The day dated layouts start from (lined up to its week or month when used).
    pub day: i32,
    pub count: u32,
    pub name: String,
    /// The name follows the chosen layout until the person types one.
    pub name_auto: bool,
    /// The chosen card has been scrolled into view once.
    pub shown: bool,
}

impl TemplatePicker {
    pub fn new(mode: PickerMode, current: Option<Template>, next_number: usize) -> Self {
        let choice = match (&mode, current) {
            (PickerMode::NewNotebook { .. }, _) => Choice::Paper(Pattern::Grid),
            (_, Some(t)) if t.kind != Kind::Unknown => Choice::Layout(t.kind),
            _ => Choice::Plain,
        };
        let day = match (&mode, current.and_then(|t| t.date)) {
            // Adding pages after a dated page: carry on from the page after it.
            (PickerMode::AddPages { .. }, Some(_)) => current.map(|t| t.next().date.unwrap_or(0)).unwrap_or(0),
            (_, Some(d)) => d,
            _ => crate::templates::today(),
        };
        Self {
            mode,
            filter: None,
            choice,
            tint: current.map(|t| t.tint).unwrap_or(0),
            day,
            count: 1,
            name: format!("Notebook {next_number}"),
            name_auto: true,
            shown: false,
        }
    }

    fn template(&self) -> Option<Template> {
        match self.choice {
            Choice::Layout(kind) => Some(Template { kind, tint: self.tint, date: kind.step().map(|_| crate::templates::align(kind, self.day)) }),
            _ => None,
        }
    }

    fn max_count(&self) -> u32 {
        match self.choice {
            Choice::Layout(k) => match k.step() {
                Some(Step::Day) => 62,
                Some(Step::Week) => 53,
                Some(Step::Month) => 24,
                None => 50,
            },
            _ => 50,
        }
    }
}

const CARD_W: f32 = 112.0;

impl PenNotesApp {
    pub(super) fn open_template_picker(&mut self, mode: PickerMode) {
        let current = match &mode {
            PickerMode::NewNotebook { .. } => None,
            PickerMode::AddPages { after } => self.nb().pages.get(*after).and_then(|p| p.template),
            PickerMode::ChangePage { page } => self.nb().pages.get(*page).and_then(|p| p.template),
        };
        let n = self.lib.notebooks.len() + 1;
        self.template_picker = Some(TemplatePicker::new(mode, current, n));
    }

    pub(super) fn template_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut pk) = self.template_picker.take() else { return };
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let page_color = match pk.mode {
            PickerMode::NewNotebook { .. } => PAGE_COLORS[0].0,
            _ => self.nb().page_color,
        };
        let nb_pattern = match pk.mode {
            PickerMode::NewNotebook { .. } => Pattern::Grid,
            _ => self.nb().pattern,
        };
        let mut keep = true;
        let mut confirm = false;
        let screen = ctx.content_rect();
        let width = (screen.width() - 48.0).clamp(300.0, 880.0);
        let modal = egui::Modal::new(egui::Id::new("template-picker")).show(ctx, |ui| {
            ui.set_width(width);
            let title = match pk.mode {
                PickerMode::NewNotebook { .. } => "New notebook",
                PickerMode::AddPages { .. } => "Add pages",
                PickerMode::ChangePage { .. } => "Page layout",
            };
            ui.heading(title);
            ui.add_space(4.0);
            if let PickerMode::NewNotebook { .. } = pk.mode {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let r = ui.add(egui::TextEdit::singleline(&mut pk.name).desired_width(280.0));
                    crate::keyboard::note(ui.ctx(), &r, &pk.name, crate::keyboard::Kind::Line);
                    if r.changed() {
                        pk.name_auto = false;
                    }
                });
                ui.add_space(4.0);
            }
            // Categories.
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(pk.filter.is_none(), "All").clicked() {
                    pk.filter = None;
                }
                for c in Category::ALL {
                    if ui.selectable_label(pk.filter == Some(c), c.name()).clicked() {
                        pk.filter = Some(c);
                    }
                }
            });
            ui.add_space(6.0);

            // The cards.
            let mut cards: Vec<(Choice, &str, &str)> = Vec::new();
            if pk.filter.is_none() || pk.filter == Some(Category::Paper) {
                match pk.mode {
                    PickerMode::NewNotebook { .. } => {
                        for (p, n, b) in [
                            (Pattern::Blank, "Blank", "Plain paper"),
                            (Pattern::Lines, "Lines", "Ruled, 1 cm apart"),
                            (Pattern::Grid, "Grid", "5 mm squares"),
                            (Pattern::Dots, "Dots", "5 mm dot grid"),
                        ] {
                            cards.push((Choice::Paper(p), n, b));
                        }
                    }
                    _ => cards.push((Choice::Plain, "Notebook paper", "This notebook's own paper")),
                }
            }
            for k in Kind::ALL {
                if pk.filter.is_none_or(|f| f == k.category()) {
                    cards.push((Choice::Layout(k), k.name(), k.blurb()));
                }
            }
            let list_h = (screen.height() - 330.0).clamp(200.0, 560.0);
            egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                // Room for the outline of a chosen card and for hovered cards to lift.
                ui.add_space(8.0);
                let gap = 14.0;
                let per_row = (((ui.available_width() + gap) / (CARD_W + gap)).floor() as usize).max(1);
                let page_h = CARD_W * PAGE_H / PAGE_W;
                for row in cards.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (choice, name, blurb) in row {
                            let (r, resp) = ui.allocate_exact_size(vec2(CARD_W, page_h + 54.0), Sense::click());
                            let selected = pk.choice == *choice;
                            if selected && !pk.shown {
                                resp.scroll_to_me(Some(egui::Align::Center));
                                pk.shown = true;
                            }
                            let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), selected, 0.18);
                            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.14);
                            let page_r = Rect::from_min_size(r.min + vec2(0.0, -3.0 * hov), vec2(CARD_W, page_h));
                            let shadow = egui::epaint::Shadow {
                                offset: [0, (2.0 + 4.0 * hov) as i8],
                                blur: (8.0 + 8.0 * hov) as u8,
                                spread: 0,
                                color: Color32::from_black_alpha(if dark { 120 } else { 28 }),
                            };
                            ui.painter().add(shadow.as_shape(page_r, CornerRadius::same(4)));
                            let p = ui.painter_at(page_r);
                            let xf = Xf { origin: page_r.min, scale: CARD_W / PAGE_W };
                            match choice {
                                Choice::Paper(_) | Choice::Plain => {
                                    let mut nb = Notebook::new("");
                                    nb.pattern = if let Choice::Paper(pat) = choice { *pat } else { nb_pattern };
                                    nb.page_color = page_color;
                                    paint_page_background(&p, &xf, &nb, dark, true);
                                }
                                Choice::Layout(kind) => {
                                    p.rect_filled(page_r, 0.0, display_color(page_color, dark));
                                    let tpl = Template { kind: *kind, tint: pk.tint, date: kind.step().map(|_| crate::templates::align(*kind, pk.day)) };
                                    let d = self.template_drawing(&tpl);
                                    crate::diagram::paint(&p, &d, page_r.min, xf.scale, vec2(PAGE_W, PAGE_H), None, dark);
                                }
                            }
                            if sel > 0.0 {
                                ui.painter().rect_stroke(page_r.expand(1.0 + 2.0 * sel), 6.0, egui::Stroke::new(2.5, t.accent_text.gamma_multiply(sel)), egui::StrokeKind::Outside);
                            } else {
                                ui.painter().rect_stroke(page_r, 2.0, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
                            }
                            let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(r.left(), r.top() + page_h), pos2(r.right() + 4.0, r.bottom())));
                            let name_c = if selected { t.accent_text } else { t.fg };
                            clip.text(pos2(r.left() + 1.0, r.top() + page_h + 14.0), Align2::LEFT_CENTER, *name, FontId::proportional(12.5), name_c);
                            let g = ui.painter().layout(blurb.to_string(), FontId::proportional(10.5), t.dim, CARD_W);
                            clip.galley(pos2(r.left() + 1.0, r.top() + page_h + 23.0), g, t.dim);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                pk.choice = *choice;
                                pk.count = pk.count.min(pk.max_count());
                                if pk.name_auto {
                                    pk.name = match choice {
                                        Choice::Layout(k) => k.name().to_string(),
                                        _ => format!("Notebook {}", self.lib.notebooks.len() + 1),
                                    };
                                }
                            }
                        }
                    });
                    ui.add_space(10.0);
                }
            });
            ui.add_space(8.0);

            // Options for the chosen layout.
            if let Choice::Layout(kind) = pk.choice {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Colour").color(t.dim));
                    for (i, (name, c)) in TINTS.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        let col = display_color([c[0], c[1], c[2], 0xFF], dark);
                        let s = ui.ctx().animate_bool_with_time(resp.id.with("s"), pk.tint as usize == i, 0.15);
                        ui.painter().circle_filled(r.center(), 9.0 + s, col);
                        if s > 0.0 {
                            ui.painter().circle_stroke(r.center(), 12.0, egui::Stroke::new(2.0, t.accent_text.gamma_multiply(s)));
                        }
                        if resp.on_hover_text(*name).clicked() {
                            pk.tint = i as u8;
                        }
                    }
                    if kind.step().is_some() {
                        ui.add_space(14.0);
                        ui.label(egui::RichText::new("Starts").color(t.dim));
                        let tpl = pk.template().unwrap();
                        if ui.button("\u{2039}").on_hover_text("Earlier").clicked() {
                            pk.day = tpl.previous().date.unwrap_or(pk.day);
                        }
                        ui.label(egui::RichText::new(tpl.date_label().unwrap_or_default()).strong());
                        if ui.button("\u{203a}").on_hover_text("Later").clicked() {
                            pk.day = tpl.next().date.unwrap_or(pk.day);
                        }
                        if ui.small_button("Today").clicked() {
                            pk.day = crate::templates::today();
                        }
                    }
                });
            }
            if !matches!(pk.mode, PickerMode::ChangePage { .. }) {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Pages").color(t.dim));
                    if ui.button("\u{2212}").clicked() && pk.count > 1 {
                        pk.count -= 1;
                    }
                    ui.label(egui::RichText::new(pk.count.to_string()).strong());
                    if ui.button("+").clicked() && pk.count < pk.max_count() {
                        pk.count += 1;
                    }
                    let quick: &[u32] = match pk.choice {
                        Choice::Layout(k) => match k.step() {
                            Some(Step::Day) => &[7, 31],
                            Some(Step::Week) => &[4, 13, 52],
                            Some(Step::Month) => &[3, 6, 12],
                            None => &[5, 10],
                        },
                        _ => &[5, 10],
                    };
                    for &q in quick {
                        if ui.selectable_label(pk.count == q, q.to_string()).clicked() {
                            pk.count = q.min(pk.max_count());
                        }
                    }
                    if let Some(tpl) = pk.template().filter(|t| t.date.is_some() && pk.count > 1) {
                        let mut last = tpl;
                        for _ in 1..pk.count {
                            last = last.next();
                        }
                        ui.label(egui::RichText::new(format!("until {}", last.date_label().unwrap_or_default())).color(t.dim));
                    }
                });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = match pk.mode {
                    PickerMode::NewNotebook { .. } => "Create notebook".to_string(),
                    PickerMode::AddPages { .. } => format!("Add {} page{}", pk.count, if pk.count == 1 { "" } else { "s" }),
                    PickerMode::ChangePage { .. } => "Use on this page".to_string(),
                };
                if primary_button(ui, &label).clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if confirm {
            self.apply_template_choice(&pk, now);
            keep = false;
        }
        if keep {
            self.template_picker = Some(pk);
        }
    }

    fn apply_template_choice(&mut self, pk: &TemplatePicker, now: f64) {
        // The pages, in order: planner pages move on day by day, week by week…
        let pages = |count: u32| -> Vec<Page> {
            let mut out = Vec::new();
            let mut tpl = pk.template();
            for _ in 0..count.max(1) {
                out.push(Page { template: tpl, ..Default::default() });
                tpl = tpl.map(|t| t.next());
            }
            out
        };
        match &pk.mode {
            PickerMode::NewNotebook { folder } => {
                let name = if pk.name.trim().is_empty() { format!("Notebook {}", self.lib.notebooks.len() + 1) } else { pk.name.trim().to_string() };
                let mut nb = Notebook::new(&name);
                nb.folder = folder.clone();
                if let Choice::Paper(p) = pk.choice {
                    nb.pattern = p;
                }
                nb.pages = pages(pk.count);
                self.lib.notebooks.push(nb);
                self.lib.current = self.lib.notebooks.len() - 1;
                self.screen = Screen::Editor;
                self.scroll_y = 0.0;
                self.scroll_x = 0.0;
                self.zoom = 1.0;
                self.selection = None;
                self.undo.clear();
                self.redo.clear();
                self.touch(now);
                self.sync_dirty = true;
            }
            PickerMode::AddPages { after } => {
                let at = (after + 1).min(self.nb().pages.len());
                let new = pages(pk.count);
                let n = new.len();
                self.nb_mut().pages.splice(at..at, new);
                self.undo.clear();
                self.redo.clear();
                self.selection = None;
                self.touch(now);
                self.go_to_page(at, now);
                self.pop(at, Rect::from_min_size(Pos2::ZERO, vec2(PAGE_W, PAGE_H)), now);
                self.show_toast(format!("{n} page{} added", if n == 1 { "" } else { "s" }), now);
            }
            PickerMode::ChangePage { page } => {
                let page = *page;
                if page >= self.nb().pages.len() {
                    return;
                }
                let before = self.nb().pages[page].clone();
                self.nb_mut().pages[page].template = pk.template();
                if before != self.nb().pages[page] {
                    self.push_undo(page, before);
                    self.touch(now);
                    self.pop(page, Rect::from_min_size(Pos2::ZERO, vec2(PAGE_W, PAGE_H)), now);
                }
            }
        }
    }
}
