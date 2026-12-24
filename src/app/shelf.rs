//! The shelf: every notebook as an exercise-book cover, the folders as index tabs at the edge.

use super::icons::{Icon, draw_icon};
use super::template_picker::PickerMode;
use super::*;
use std::collections::BTreeSet;

/// How wide the index tabs are (the open folder's sticks out).
const TABS_W: f32 = 172.0;
const TAB_W: f32 = 142.0;
const TAB_OPEN_W: f32 = 166.0;
const TAB_H: f32 = 42.0;
/// The covers: at least this wide, stretched to fill the row.
const COVER_W: f32 = 150.0;
const COVER_GAP: f32 = 18.0;
/// How many notebooks "Recent" shows.
const RECENT: usize = 24;
/// How far a mouse goes with the button down before it carries a cover.
const MOUSE_SLOP: f32 = 8.0;

/// Which notebooks the shelf shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Where {
    Recent,
    #[default]
    All,
    Folder(String),
}

/// Something found by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Folder(String),
    Notebook(String),
}

/// What a press comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hand {
    Mouse,
    Pen,
    Finger,
}

/// What a press on a cover has become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pull {
    Pressed,
    /// Held still long enough: let go it opens the menu, moved it carries the cover.
    Held,
    Carried,
    Scrolls,
}

/// A press on a cover.
struct Grab {
    book: String,
    hand: Hand,
    at: Pos2,
    t: f64,
    pull: Pull,
}

/// The menu that is open on the shelf.
#[derive(Clone, PartialEq, Eq)]
enum Menu {
    Notebook(String),
    Folder(String),
    MoveNotebooks(Vec<String>),
    MoveFolder(String),
    /// Narrow windows: the folders, instead of the index tabs.
    Folders,
}

/// What the shelf shows, and what is going on there.
#[derive(Default)]
pub(super) struct Shelf {
    pub at: Where,
    pub search: String,
    /// The search field gets the keyboard at the next frame.
    pub focus_search: bool,
    /// The notebooks ticked, while selecting.
    picked: Option<BTreeSet<String>>,
    menu: Option<(Menu, Pos2)>,
    grab: Option<Grab>,
    /// Where the index tabs were drawn last.
    tabs: Vec<(Where, Rect)>,
}

impl Shelf {
    /// The folder being looked at.
    pub fn folder(&self) -> Option<String> {
        match &self.at {
            Where::Folder(id) => Some(id.clone()),
            _ => None,
        }
    }

    /// A notebook opened, or another folder: what was typed or ticked here goes.
    pub fn leave(&mut self) {
        self.search.clear();
        self.picked = None;
        self.menu = None;
        self.grab = None;
    }

    /// Shows another folder. What was ticked in this one can't be seen there: it goes.
    fn go(&mut self, to: Where) {
        self.search.clear();
        if self.at != to {
            self.picked = None;
        }
        self.at = to;
    }

    /// Where a cover let go at `p` goes: a folder, or out of all of them (on "All").
    fn drop_at(&self, p: Pos2) -> Option<&Where> {
        self.tabs.iter().find(|(w, r)| *w != Where::Recent && r.contains(p)).map(|(w, _)| w)
    }
}

/// Lower case, with the accents of Latin letters off; other letters as they are.
pub(super) fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        let plain = match c {
            '\u{300}'..='\u{36F}' => "",
            'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ð' | 'ď' | 'đ' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(plain);
    }
    out
}

/// The order of names on the shelf: numbers in them count as numbers ("Maths 2", "Maths 10").
fn name_order(name: &str) -> String {
    let (mut out, mut digits) = (String::new(), String::new());
    for c in fold(name).chars().chain([' ']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{digits:0>12}"));
            digits.clear();
        }
        out.push(c);
    }
    out
}

/// The folders, then the notebooks, whose name has `query` in it: everywhere, the last changed
/// first.
pub(super) fn found(lib: &Library, query: &str) -> Vec<Item> {
    let q = fold(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut folders: Vec<&Folder> = lib.folders.iter().filter(|f| fold(&f.name).contains(&q)).collect();
    folders.sort_by_key(|f| std::cmp::Reverse(f.modified));
    let mut books: Vec<&Notebook> = lib.notebooks.iter().filter(|n| fold(&n.name).contains(&q)).collect();
    books.sort_by_key(|n| std::cmp::Reverse(n.modified));
    folders.iter().map(|f| Item::Folder(f.id.clone())).chain(books.iter().map(|n| Item::Notebook(n.id.clone()))).collect()
}

/// The notebooks shown there (indices), in order.
fn books_in(lib: &Library, at: &Where) -> Vec<usize> {
    let mut all: Vec<usize> = (0..lib.notebooks.len()).collect();
    match at {
        Where::Recent => {
            all.sort_by_key(|&i| std::cmp::Reverse(lib.notebooks[i].modified));
            all.truncate(RECENT);
            return all;
        }
        Where::All => {}
        Where::Folder(id) => all.retain(|&i| lib.notebooks[i].folder.as_deref() == Some(id)),
    }
    all.sort_by_cached_key(|&i| name_order(&lib.notebooks[i].name));
    all
}

/// The folders with an index tab, and how deep each is: those at the top, and inside the open one
/// and the ones around it.
fn folder_rows(lib: &Library, open: Option<&str>) -> Vec<(String, usize)> {
    let mut around: Vec<&str> = Vec::new();
    let mut cur = open;
    while let Some(id) = cur.filter(|id| !around.contains(id)) {
        around.push(id);
        cur = lib.folder(id).and_then(|f| f.parent.as_deref());
    }
    fn walk(lib: &Library, parent: Option<&str>, depth: usize, around: &[&str], out: &mut Vec<(String, usize)>) {
        let mut kids: Vec<&Folder> = lib.folders.iter().filter(|f| f.parent.as_deref() == parent).collect();
        kids.sort_by_cached_key(|f| name_order(&f.name));
        for f in kids {
            out.push((f.id.clone(), depth));
            if depth < 32 && around.contains(&f.id.as_str()) {
                walk(lib, Some(&f.id), depth + 1, around, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(lib, None, 0, &around, &mut out);
    out
}

/// What a press on a cover becomes, `moved` points from where it came down and `held` seconds
/// after: a finger scrolls unless it was held still first.
fn pull(was: Pull, hand: Hand, moved: f32, held: f64) -> Pull {
    let slop = if hand == Hand::Mouse { MOUSE_SLOP } else { crate::touch_pointer::TAP_SLOP };
    match was {
        Pull::Pressed if moved > slop => if hand == Hand::Finger { Pull::Scrolls } else { Pull::Carried },
        Pull::Pressed if hand != Hand::Mouse && held >= crate::resting::LONG_PRESS => Pull::Held,
        Pull::Held if moved > slop => Pull::Carried,
        _ => was,
    }
}

/// Takes these notebooks away for good (on the other devices too). There is always one left: a
/// new, empty one if need be.
pub(super) fn delete_books(lib: &mut Library, ids: &[String]) {
    let current = lib.notebooks.get(lib.current).map(|n| n.id.clone());
    for id in ids {
        if let Some(i) = lib.notebooks.iter().position(|n| n.id == *id) {
            lib.notebooks.remove(i);
            lib.forget(id);
        }
    }
    if lib.notebooks.is_empty() {
        lib.notebooks.push(Notebook::new(&tabs::free_name(&[])));
    }
    lib.current = current.and_then(|c| lib.notebooks.iter().position(|n| n.id == c)).unwrap_or(0);
}

/// Moves a folder into another one, or to the top. Not into itself or what's inside it.
fn move_folder(lib: &mut Library, id: &str, to: Option<String>) -> bool {
    if to.as_deref().is_some_and(|t| t == id || lib.is_inside(t, id)) {
        return false;
    }
    let Some(f) = lib.folders.iter_mut().find(|f| f.id == id) else { return false };
    f.parent = to;
    f.modified = now_ms();
    true
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl PenNotesApp {
    /// The whole shelf, under the bar along the top.
    pub(super) fn shelf(&mut self, ui: &mut Ui, now: f64) {
        let ctx = ui.ctx().clone();
        let t = Theme::of(self.lib.dark_mode);
        if self.shelf.folder().is_some_and(|f| self.lib.folder(&f).is_none()) {
            self.shelf.at = Where::All;
        }
        if let Some(picked) = &mut self.shelf.picked {
            picked.retain(|id| self.lib.notebooks.iter().any(|n| n.id == *id));
        }
        self.shelf_keys(&ctx, now);
        let edge = if self.desk.left_handed { egui::Panel::right("shelf-tabs") } else { egui::Panel::left("shelf-tabs") };
        let small = case::narrow(&ctx);
        if small {
            self.shelf.tabs.clear();
        } else {
            edge.exact_size(TABS_W).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(t.desk)).show(ui, |ui| self.index_tabs(ui, now));
        }
        egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(t.desk).inner_margin(egui::Margin { left: 14, right: 18, top: 14, bottom: 0 })).show(ui, |ui| {
            let view = ui.max_rect();
            self.shelf_row(ui);
            ui.add_space(14.0);
            self.covers(ui, now);
            self.paint_toast(ui, view, now);
        });
        self.follow_grab(&ctx, now);
        self.shelf_menu(&ctx, now);
    }

    fn shelf_keys(&mut self, ctx: &egui::Context, now: f64) {
        if self.typing_elsewhere() || self.settings_open || self.guide.is_some() || ui_open(ctx) {
            return;
        }
        let (esc, back, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::BrowserBack), i.key_pressed(Key::Enter)));
        if esc || back {
            if self.shelf.picked.take().is_some() {
            } else if !self.shelf.search.is_empty() {
                self.shelf.search.clear();
                // (On Android that would bring the keyboard back over the covers.)
                self.shelf.focus_search = esc && !cfg!(target_os = "android");
            } else if let Some(id) = self.desk.current.clone().filter(|_| esc) {
                self.open_notebook(&id, now);
            }
        }
        if enter {
            let first = found(&self.lib, &self.shelf.search).into_iter().find_map(|i| if let Item::Notebook(id) = i { Some(id) } else { None });
            if let Some(id) = first {
                self.open_notebook(&id, now);
            }
        }
    }

    // ------------------------------------------------------------------ the index tabs

    fn index_tabs(&mut self, ui: &mut Ui, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let area = ui.max_rect();
        self.shelf.tabs.clear();
        // Sync, Settings and the tour stay at the bottom.
        let rows = if self.sync.is_some() { 3.0 } else { 2.0 };
        let foot = rows * 38.0 + 10.0;
        let list = Rect::from_min_max(area.min + vec2(0.0, 14.0), pos2(area.right(), (area.bottom() - foot - 6.0).max(area.top() + 60.0)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical().id_salt("index-tabs").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.index_tab(ui, Where::Recent, "Recent", 0);
                self.index_tab(ui, Where::All, "All", 0);
                for (id, depth) in folder_rows(&self.lib, self.shelf.folder().as_deref()) {
                    let name = self.lib.folder(&id).map(|f| f.name.clone()).unwrap_or_default();
                    self.index_tab(ui, Where::Folder(id), &name, depth);
                }
                if self.edge_row(ui, "+ Folder", None).clicked() {
                    self.new_folder_in(None, now);
                }
            });
        });
        let foot = Rect::from_min_max(pos2(area.left(), area.bottom() - foot), area.max);
        ui.painter().hline(foot.x_range(), foot.top(), egui::Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot.with_min_y(foot.top() + 4.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.sync.is_some() {
                let (label, color) = self.sync_label();
                if self.edge_row(ui, &label, Some(color)).on_hover_text("Google Drive sync").clicked() {
                    self.open_sync();
                }
            }
            if self.edge_row(ui, "Settings", None).clicked() {
                self.settings_open = true;
            }
            if self.edge_row(ui, "Tour", None).clicked() {
                self.open_guide(now);
            }
        });
    }

    /// A row of plain text at the edge, with a dot of a colour before it.
    fn edge_row(&self, ui: &mut Ui, text: &str, dot: Option<Color32>) -> egui::Response {
        let t = Theme::of(self.lib.dark_mode);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), 0.0, t.on_desk.gamma_multiply(0.12));
        }
        let mut x = r.left() + 14.0;
        if let Some(c) = dot {
            ui.painter().circle(pos2(x + 4.0, r.center().y), 4.5, c, egui::Stroke::new(1.0, t.on_desk));
            x += 16.0;
        }
        ui.painter_at(r).text(pos2(x, r.center().y), Align2::LEFT_CENTER, text, ui_font(14.5), t.on_desk);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
        resp
    }

    fn index_tab(&mut self, ui: &mut Ui, to: Where, name: &str, depth: usize) {
        let t = Theme::of(self.lib.dark_mode);
        let eink = crate::ink::eink();
        let left = self.desk.left_handed;
        let open = self.shelf.at == to && self.shelf.search.trim().is_empty();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TAB_H), Sense::hover());
        let w = if open { TAB_OPEN_W } else { TAB_W };
        let r = if left { Rect::from_min_max(pos2(row.right() - w, row.top()), row.max) } else { Rect::from_min_size(row.min, vec2(w, TAB_H)) };
        let resp = ui.interact(r, ui.scope_id().with(("tab", &to)), Sense::click());
        let carried = self.shelf.grab.as_ref().is_some_and(|g| g.pull == Pull::Carried);
        let under = carried && to != Where::Recent && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| r.contains(p));
        let fill = if open && eink { t.fg } else if open { t.sheet } else { t.sheet.lerp_to_gamma(t.desk, 0.55) };
        let color = if open && eink { t.sheet } else { t.fg };
        // Stuck to the edge: the outline has no side there.
        let p = ui.painter().with_clip_rect(row.expand2(vec2(0.0, 3.0)).intersect(ui.clip_rect()));
        let mut body = r;
        if left { body.max.x += 4.0 } else { body.min.x -= 4.0 }
        p.rect(body, 0.0, fill, if under { egui::Stroke::new(3.0, t.red) } else { egui::Stroke::new(1.0, t.line) }, egui::StrokeKind::Inside);
        if !open && (resp.hovered() || resp.is_pointer_button_down_on()) {
            p.rect_filled(body.shrink(1.0), 0.0, t.hover);
        }
        let folder = if let Where::Folder(id) = &to { Some(id.clone()) } else { None };
        let more_w = if open && folder.is_some() { 38.0 } else { 0.0 };
        let x = r.left() + 14.0 + 14.0 * depth.min(4) as f32;
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), if open { ui_bold(15.0) } else { ui_font(15.0) }, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.right() - more_w - 8.0 - x).max(20.0));
        let g = ui.painter().layout_job(job);
        p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, color);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, open, name));
        self.shelf.tabs.push((to.clone(), r));
        if let Some(id) = folder {
            let mut menu = (resp.secondary_clicked() || resp.long_touched()).then(|| resp.interact_pointer_pos().unwrap_or(r.center()));
            if more_w > 0.0 {
                let dots = Rect::from_min_max(pos2(r.right() - more_w, r.top()), r.max);
                let more = ui.interact(dots, ui.scope_id().with(("tab-menu", &id)), Sense::click());
                draw_icon(&p, Rect::from_center_size(dots.center(), vec2(18.0, 18.0)), Icon::Dots, color);
                more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Folder menu"));
                if more.clicked() {
                    menu = Some(dots.left_bottom());
                }
            }
            if let Some(at) = menu {
                self.shelf.menu = Some((Menu::Folder(id), at));
                return;
            }
        }
        if resp.clicked() {
            self.shelf.go(to);
        }
    }

    pub(super) fn new_folder_in(&mut self, parent: Option<String>, now: f64) {
        let f = Folder { id: new_id(), name: "New folder".into(), parent, modified: now_ms() };
        self.renaming_folder = Some((f.id.clone(), f.name.clone()));
        self.shelf.search.clear();
        self.shelf.at = Where::Folder(f.id.clone());
        self.lib.folders.push(f);
        self.touch_local(now);
        self.sync_dirty = true;
    }

    // ------------------------------------------------------------------ search, and what's ticked

    /// The row along the top: search, Select, Import; or what to do with the ticked notebooks.
    fn shelf_row(&mut self, ui: &mut Ui) {
        let t = Theme::of(self.lib.dark_mode);
        let button = |ui: &mut Ui, text: &str, on: bool, color: Color32| {
            ui.add_enabled(on, egui::Button::new(egui::RichText::new(text).color(color)).fill(t.sheet).stroke(egui::Stroke::new(1.0, t.line)).min_size(vec2(0.0, 40.0)))
        };
        if let Some(picked) = &self.shelf.picked {
            let ids: Vec<String> = picked.iter().cloned().collect();
            let some = !ids.is_empty();
            let mut done = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                ui.add_sized(vec2(100.0, 40.0), egui::Label::new(egui::RichText::new(format!("{} selected", ids.len())).size(16.0).bold().color(t.on_desk)));
                if button(ui, "Save as PDF", some, t.fg).clicked() {
                    self.save_as_pdf(ids.clone(), None);
                }
                let to = button(ui, "Move to\u{2026}", some, t.fg);
                if to.clicked() {
                    self.shelf.menu = Some((Menu::MoveNotebooks(ids.clone()), to.rect.left_bottom()));
                }
                if button(ui, "Delete", some, t.red).clicked() {
                    self.confirm = Some(Confirm::DeleteNotebooks(ids.clone()));
                }
                done = button(ui, "Done", true, t.fg).clicked();
            });
            if done {
                self.shelf.picked = None;
            }
            return;
        }
        let small = case::narrow(ui.ctx());
        if small {
            // The search has a row of its own, over the folders and the buttons.
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            self.search_field(ui, r);
            ui.add_space(2.0);
        }
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if button(ui, "Import", true, t.fg).on_hover_text("PDFs, and notes from other apps").clicked() {
                self.open_import_dialog();
            }
            if button(ui, "Select", true, t.fg).clicked() {
                self.shelf.picked = Some(BTreeSet::new());
            }
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), if small { Sense::click() } else { Sense::hover() });
            if !small {
                return self.search_field(ui, r);
            }
            let name = match &self.shelf.at {
                Where::Recent => "Recent".to_owned(),
                Where::All => "All".to_owned(),
                Where::Folder(id) => self.lib.folder(id).map(|f| f.name.clone()).unwrap_or_default(),
            };
            ui.painter().rect(r, 0.0, t.sheet, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            draw_icon(ui.painter(), Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(16.0, 16.0)), Icon::Down, t.fg);
            let mut job = egui::text::LayoutJob::simple_singleline(name, ui_bold(15.0), t.fg);
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 44.0);
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, t.fg);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Folders"));
            if resp.clicked() {
                self.shelf.menu = Some((Menu::Folders, r.left_bottom()));
            }
        });
    }

    fn search_field(&mut self, ui: &mut Ui, r: Rect) {
        let t = Theme::of(self.lib.dark_mode);
        ui.painter().rect(r, 0.0, t.sheet, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
        draw_icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(17.0, 17.0)), Icon::Search, t.dim);
        let text = Rect::from_min_max(pos2(r.left() + 36.0, r.top() + 1.0), pos2(r.right() - 40.0, r.bottom() - 1.0));
        let field = egui::TextEdit::singleline(&mut self.shelf.search)
            .id(egui::Id::unique("shelf-search"))
            .hint_text(egui::RichText::new("Find a notebook").color(t.dim))
            .frame(egui::Frame::NONE)
            .font(ui_font(16.0))
            .align(Align2::LEFT_CENTER);
        let resp = ui.put(text, field);
        crate::keyboard::note(ui.ctx(), &resp, &self.shelf.search, crate::keyboard::Kind::Line);
        text_menu(&resp, &mut self.shelf.search, false, true);
        if std::mem::take(&mut self.shelf.focus_search) {
            resp.request_focus();
        }
        if !self.shelf.search.is_empty() {
            let x = Rect::from_min_max(pos2(r.right() - 40.0, r.top()), r.max);
            let clear = ui.interact(x, ui.scope_id().with("clear-search"), Sense::click());
            draw_icon(ui.painter(), Rect::from_center_size(x.center(), vec2(15.0, 15.0)), Icon::Close, t.fg);
            clear.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Clear the search"));
            if clear.clicked() {
                self.shelf.search.clear();
            }
        }
    }

    // ------------------------------------------------------------------ the covers

    fn covers(&mut self, ui: &mut Ui, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let searching = !self.shelf.search.trim().is_empty();
        let (mut folders, mut books) = (Vec::new(), Vec::new());
        if searching {
            for i in found(&self.lib, &self.shelf.search) {
                match i {
                    Item::Folder(id) => folders.push(id),
                    Item::Notebook(id) => books.extend(self.lib.notebooks.iter().position(|n| n.id == id)),
                }
            }
        } else {
            books = books_in(&self.lib, &self.shelf.at);
        }
        let new_card = !searching && self.shelf.picked.is_none();
        // A pen that comes down on a cover carries it: the covers stay where they are.
        let still = self.shelf.grab.as_ref().is_some_and(|g| g.pull != Pull::Scrolls && (g.hand != Hand::Finger || g.pull != Pull::Pressed));
        let mut scroll = egui::ScrollArea::vertical().id_salt("covers").auto_shrink([false, false]);
        if still {
            scroll = scroll.scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() });
        }
        scroll.show(ui, |ui| {
            if searching && folders.is_empty() && books.is_empty() {
                ui.add_space(30.0);
                ui.label(egui::RichText::new("Nothing found").size(17.0).color(t.on_desk));
                return;
            }
            if !folders.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for id in &folders {
                        let name = self.lib.folder_path(id);
                        if ui.add(egui::Button::new(egui::RichText::new(name).color(t.fg)).fill(t.sheet).stroke(egui::Stroke::new(1.0, t.line)).min_size(vec2(0.0, TAB_H))).clicked() {
                            self.shelf.go(Where::Folder(id.clone()));
                        }
                    }
                });
                ui.add_space(16.0);
            }
            let room = ui.available_width() - 2.0;
            let cols = (((room + COVER_GAP) / (COVER_W + COVER_GAP)).floor() as usize).max(1);
            let w = ((room + COVER_GAP) / cols as f32 - COVER_GAP).min(COVER_W * 1.5);
            let size = vec2(w, w * 1.28);
            let n = books.len() + new_card as usize;
            for row in 0..n.div_ceil(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = COVER_GAP;
                    for k in (row * cols..n).take(cols) {
                        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        match k.checked_sub(new_card as usize) {
                            None => self.new_card(ui, r, now),
                            Some(k) => self.cover(ui, r, books[k], now),
                        }
                    }
                });
                ui.add_space(COVER_GAP);
            }
        });
    }

    /// The first card: a new notebook at once, or from a layout.
    fn new_card(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let line = egui::Stroke::new(1.0, t.line);
        ui.painter().rect(r, 0.0, t.sheet.lerp_to_gamma(t.desk, 0.55), line, egui::StrokeKind::Inside);
        let split = r.bottom() - 46.0;
        let (top, foot) = r.split_top_bottom_at_y(split);
        ui.painter().hline(r.x_range(), split, line);
        let new = ui.interact(top, ui.scope_id().with("new-notebook"), Sense::click());
        let layout = ui.interact(foot, ui.scope_id().with("new-from-layout"), Sense::click());
        for (resp, r) in [(&new, top), (&layout, foot)] {
            if resp.hovered() || resp.is_pointer_button_down_on() {
                ui.painter().rect_filled(r.shrink(1.0), 0.0, t.hover);
            }
        }
        draw_icon(ui.painter(), Rect::from_center_size(top.center() - vec2(0.0, 14.0), vec2(30.0, 30.0)), Icon::Plus, t.fg);
        ui.painter().text(top.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, "New notebook", ui_bold(15.0), t.fg);
        ui.painter().text(foot.center(), Align2::CENTER_CENTER, "From a layout\u{2026}", ui_font(14.0), t.fg);
        new.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New notebook"));
        layout.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New notebook from a layout"));
        if new.clicked() {
            self.new_notebook_at_once(self.shelf.folder(), now);
        } else if layout.clicked() {
            self.open_template_picker(PickerMode::NewNotebook { folder: self.shelf.folder() });
        }
    }

    fn cover(&mut self, ui: &mut Ui, r: Rect, i: usize, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let nb = &self.lib.notebooks[i];
        let id = nb.id.clone();
        let resp = ui.interact(r, ui.scope_id().with(("cover", &id)), Sense::click());
        let ticked = self.shelf.picked.as_ref().map(|p| p.contains(&id));
        let held = self.shelf.grab.as_ref().is_some_and(|g| g.pull != Pull::Pressed && g.pull != Pull::Scrolls && (g.book == id || ticked == Some(true)));
        paint_cover(ui.painter(), r, nb, &t, self.lib.dark_mode);
        if held || ticked == Some(true) || resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(if held || ticked == Some(true) { 4.0 } else { 2.0 }, t.accent_text), egui::StrokeKind::Inside);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nb.name));
        let (pressed, at) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.latest_pos()));
        let busy = self.shelf.grab.as_ref().is_some_and(|g| matches!(g.pull, Pull::Held | Pull::Carried));
        // (A touch held is followed here, not by egui: it may go on to carry the cover.)
        let mut menu = (resp.secondary_clicked() && !resp.long_touched()).then(|| resp.interact_pointer_pos().unwrap_or(r.center()));
        let mut on_dots = false;
        match ticked {
            // The tick box, instead of the menu.
            Some(on) => {
                let b = Rect::from_center_size(r.right_bottom() - vec2(24.0, 24.0), vec2(24.0, 24.0));
                ui.painter().rect(b, 0.0, if on { t.accent } else { t.sheet }, egui::Stroke::new(1.5, if on { t.on_accent } else { t.line }), egui::StrokeKind::Inside);
                if on {
                    ui.painter().add(Shape::line(vec![b.min + vec2(5.5, 12.5), b.min + vec2(10.5, 17.0), b.min + vec2(18.5, 7.0)], egui::Stroke::new(2.4, t.on_accent)));
                }
            }
            None => {
                let dots = Rect::from_min_max(r.right_bottom() - vec2(46.0, 44.0), r.max);
                let more = ui.interact(dots, ui.scope_id().with(("cover-menu", &id)), Sense::click());
                on_dots = more.is_pointer_button_down_on();
                let cloth = cover_color(&id, self.lib.dark_mode).0;
                if more.hovered() || on_dots {
                    ui.painter().rect_filled(dots.shrink(4.0), 0.0, Color32::from_white_alpha(50));
                }
                draw_icon(ui.painter(), Rect::from_center_size(dots.center(), vec2(20.0, 20.0)), Icon::Dots, if cloth.r() > 128 { Color32::BLACK } else { Color32::WHITE });
                more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Notebook menu"));
                if more.clicked() {
                    menu = Some(dots.left_bottom());
                }
            }
        }
        if let Some(at) = menu.filter(|_| ticked.is_none()) {
            self.shelf.menu = Some((Menu::Notebook(id), at));
            return;
        }
        if resp.clicked() && !busy {
            match &mut self.shelf.picked {
                Some(p) => {
                    if !p.remove(&id) {
                        p.insert(id);
                    }
                }
                None => self.open_notebook(&id, now),
            }
        } else if pressed && resp.is_pointer_button_down_on() && !on_dots && self.shelf.grab.is_none() {
            let hand = match self.touch_pointer.owner() {
                None => Hand::Mouse,
                Some(id) if touch_is_finger(id) => Hand::Finger,
                Some(_) => Hand::Pen,
            };
            self.shelf.grab = at.map(|at| Grab { book: id, hand, at, t: now, pull: Pull::Pressed });
        }
    }

    /// A press on a cover: held it opens the menu, dragged it carries the notebook (with the
    /// others that are ticked) to a folder.
    fn follow_grab(&mut self, ctx: &egui::Context, now: f64) {
        let Some(g) = &mut self.shelf.grab else { return };
        let (down, at) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
        let at = at.filter(|p| !crate::touch_pointer::is_away(*p));
        if let (true, Some(p)) = (down, at) {
            g.pull = pull(g.pull, g.hand, p.distance(g.at), now - g.t);
            if g.pull == Pull::Carried && self.shelf.tabs.is_empty() {
                // Nowhere to carry it to: the folders are in a list.
                g.pull = Pull::Scrolls;
            }
            if g.pull == Pull::Pressed {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((crate::resting::LONG_PRESS - (now - g.t)).max(0.02)));
            }
            if g.pull == Pull::Carried {
                let ids = self.carried();
                self.paint_carried(ctx, p, &ids);
            }
            return;
        }
        let ids = self.carried();
        let Some(g) = self.shelf.grab.take() else { return };
        let Some(p) = at else { return };
        match g.pull {
            Pull::Carried => match self.shelf.drop_at(p).cloned() {
                Some(Where::Folder(f)) => self.move_books(&ids, Some(f), now),
                Some(_) => self.move_books(&ids, None, now),
                None => {}
            },
            Pull::Held if self.shelf.picked.is_none() => self.shelf.menu = Some((Menu::Notebook(g.book), p)),
            _ => {}
        }
        ctx.request_repaint();
    }

    fn carried(&self) -> Vec<String> {
        let Some(g) = &self.shelf.grab else { return Vec::new() };
        match &self.shelf.picked {
            Some(p) if p.contains(&g.book) => p.iter().cloned().collect(),
            _ => vec![g.book.clone()],
        }
    }

    /// What goes along with the pointer: a label with the notebook's name.
    fn paint_carried(&self, ctx: &egui::Context, p: Pos2, ids: &[String]) {
        let t = Theme::of(self.lib.dark_mode);
        let name = match ids {
            [id] => self.lib.notebooks.iter().find(|n| n.id == *id).map(|n| n.name.clone()).unwrap_or_default(),
            _ => count(ids.len(), "notebook"),
        };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried-cover")));
        let mut job = egui::text::LayoutJob::simple_singleline(name, ui_bold(14.5), t.fg);
        job.wrap = egui::text::TextWrapping::truncate_at_width(200.0);
        let g = painter.layout_job(job);
        // Above a finger, so it can be seen.
        let r = Rect::from_min_size(p + vec2(-20.0, -58.0), g.size() + vec2(24.0, 16.0));
        painter.rect(r, 0.0, t.sheet, egui::Stroke::new(2.0, t.line), egui::StrokeKind::Inside);
        painter.galley(r.min + vec2(12.0, 8.0), g, t.fg);
    }

    fn move_books(&mut self, ids: &[String], to: Option<String>, now: f64) {
        let ms = now_ms();
        let mut n = 0;
        for nb in self.lib.notebooks.iter_mut().filter(|n| ids.contains(&n.id) && n.folder != to) {
            nb.folder = to.clone();
            nb.modified = ms;
            n += 1;
        }
        self.shelf.picked = None;
        if n > 0 {
            let place = to.map(|t| self.lib.folder_path(&t));
            let what = if n == 1 { "Moved".to_owned() } else { format!("{n} notebooks moved") };
            self.show_toast(match place { Some(p) => format!("{what} to {p}"), None => format!("{what} out of the folder") }, now);
            self.touch_local(now);
            self.sync_dirty = true;
        }
    }

    // ------------------------------------------------------------------ menus

    fn shelf_menu(&mut self, ctx: &egui::Context, now: f64) {
        #[derive(Clone)]
        enum Do {
            Open,
            Pdf,
            Move,
            Rename,
            Duplicate,
            Delete,
            Inside,
            To(Option<String>),
            Go(Where),
            ThisFolder(String),
            NewFolder,
            Sync,
            Settings,
            Tour,
        }
        let Some((menu, at)) = self.shelf.menu.clone() else { return };
        let t = Theme::of(self.lib.dark_mode);
        let rows = match &menu {
            Menu::Notebook(_) => vec![item(Do::Open, "Open"), item(Do::Pdf, "Save as PDF\u{2026}"), item(Do::Move, "Move to\u{2026}"), item(Do::Rename, "Rename\u{2026}"), item(Do::Duplicate, "Duplicate"), Row::Line, Row::Danger(Do::Delete, "Delete".into())],
            Menu::Folder(_) => vec![item(Do::Inside, "New folder inside"), item(Do::Rename, "Rename\u{2026}"), item(Do::Move, "Move to\u{2026}"), Row::Line, Row::Danger(Do::Delete, "Delete".into())],
            Menu::MoveNotebooks(ids) => {
                // Where all of them are already isn't a place to go.
                let here = |to: &Option<String>| self.lib.notebooks.iter().filter(|n| ids.contains(&n.id)).all(|n| n.folder == *to);
                self.folder_targets().into_iter().filter(|(to, _)| !here(to)).map(|(to, name)| item(Do::To(to), name)).collect()
            }
            Menu::Folders => {
                let mut rows = vec![item(Do::Go(Where::Recent), "Recent"), item(Do::Go(Where::All), "All")];
                rows.extend(self.folder_targets().into_iter().filter_map(|(id, name)| Some(item(Do::Go(Where::Folder(id?)), name))));
                rows.push(Row::Line);
                if let Some((id, f)) = self.shelf.folder().and_then(|id| Some((id.clone(), self.lib.folder(&id)?))) {
                    rows.push(item(Do::ThisFolder(id), format!("\u{201c}{}\u{201d}\u{2026}", f.name)));
                }
                rows.push(item(Do::NewFolder, "+ Folder"));
                rows.push(Row::Line);
                if self.sync.is_some() {
                    rows.push(item(Do::Sync, self.sync_label().0));
                }
                rows.extend([item(Do::Settings, "Settings"), item(Do::Tour, "Tour")]);
                rows
            }
            Menu::MoveFolder(id) => {
                let parent = self.lib.folder(id).and_then(|f| f.parent.clone());
                let ok = |to: &Option<String>| *to != parent && to.as_deref().is_none_or(|t| t != id && !self.lib.is_inside(t, id));
                self.folder_targets().into_iter().filter(|(to, _)| ok(to)).map(|(to, name)| item(Do::To(to), name)).collect()
            }
        };
        let mut area = egui::Area::new(egui::Id::unique(("shelf-menu", std::mem::discriminant(&menu)))).kind(egui::UiKind::Menu).order(egui::Order::Foreground).fixed_pos(at).constrain_to(ctx.content_rect().shrink(6.0));
        if at.x > ctx.content_rect().right() - 280.0 {
            area = area.pivot(Align2::RIGHT_TOP);
        }
        let frame = egui::Frame::new().fill(t.sheet).stroke(egui::Stroke::new(1.0, t.line)).inner_margin(egui::Margin::same(6));
        let max_h = (ctx.content_rect().height() - 60.0).max(160.0);
        let shown = egui::Modal::new(egui::Id::unique("shelf-menu-modal")).area(area).backdrop_color(Color32::TRANSPARENT).frame(frame).show(ctx, |ui| {
            ui.set_width(250.0);
            if rows.is_empty() {
                ui.label(egui::RichText::new("No other folder yet").color(t.dim));
            }
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| menu_rows(ui, rows)).inner
        });
        if shown.should_close() || ctx.input(|i| i.key_pressed(Key::BrowserBack)) {
            self.shelf.menu = None;
        }
        let Some(what) = shown.inner else { return };
        self.shelf.menu = None;
        match (menu, what) {
            (Menu::Notebook(id), Do::Move) => self.shelf.menu = Some((Menu::MoveNotebooks(vec![id]), at)),
            (Menu::Folder(id), Do::Move) => self.shelf.menu = Some((Menu::MoveFolder(id), at)),
            (Menu::Notebook(id), Do::Open) => self.open_notebook(&id, now),
            (Menu::Notebook(id), Do::Pdf) => self.save_as_pdf(vec![id], None),
            (Menu::Notebook(id), Do::Delete) => self.confirm = Some(Confirm::DeleteNotebooks(vec![id])),
            (Menu::Notebook(id), what) => {
                let Some(i) = self.lib.notebooks.iter().position(|n| n.id == id) else { return };
                match what {
                    Do::Rename => self.renaming = Some((id, self.lib.notebooks[i].name.clone())),
                    Do::Duplicate => self.duplicate_book(i, now),
                    _ => {}
                }
            }
            (Menu::Folder(id), Do::Inside) => self.new_folder_in(Some(id), now),
            (Menu::Folder(id), Do::Rename) => self.renaming_folder = self.lib.folder(&id).map(|f| (f.id.clone(), f.name.clone())),
            (Menu::Folder(id), Do::Delete) => self.confirm = Some(Confirm::DeleteFolder(id)),
            (Menu::Folders, what) => match what {
                Do::Go(to) => self.shelf.go(to),
                Do::ThisFolder(id) => self.shelf.menu = Some((Menu::Folder(id), at)),
                Do::NewFolder => self.new_folder_in(None, now),
                Do::Sync => self.open_sync(),
                Do::Settings => self.settings_open = true,
                Do::Tour => self.open_guide(now),
                _ => {}
            },
            (Menu::MoveNotebooks(ids), Do::To(to)) => self.move_books(&ids, to, now),
            (Menu::MoveFolder(id), Do::To(to)) => {
                let place = to.as_ref().map(|t| self.lib.folder_path(t)).unwrap_or_else(|| "the top".into());
                if move_folder(&mut self.lib, &id, to) {
                    self.show_toast(format!("Moved to {place}"), now);
                    self.touch_local(now);
                    self.sync_dirty = true;
                }
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn duplicate_book(&mut self, i: usize, now: f64) {
        let mut copy = self.lib.notebooks[i].clone();
        copy.name = format!("{} copy", copy.name);
        copy.id = new_id();
        copy.modified = now_ms();
        self.lib.notebooks.insert(i + 1, copy);
        if self.lib.current > i {
            self.lib.current += 1;
        }
        self.touch_local(now);
        self.sync_dirty = true;
    }

    /// Every place a notebook or folder can be moved to, indented like a tree.
    fn folder_targets(&self) -> Vec<(Option<String>, String)> {
        let mut out = vec![(None, "No folder".to_owned())];
        fn walk(lib: &Library, parent: Option<&str>, depth: usize, out: &mut Vec<(Option<String>, String)>) {
            let mut kids: Vec<&Folder> = lib.folders.iter().filter(|f| f.parent.as_deref() == parent).collect();
            kids.sort_by_cached_key(|f| name_order(&f.name));
            for f in kids.into_iter().filter(|_| depth <= 32) {
                out.push((Some(f.id.clone()), format!("{}{}", "    ".repeat(depth), f.name)));
                walk(lib, Some(&f.id), depth + 1, out);
            }
        }
        walk(&self.lib, None, 0, &mut out);
        out
    }

    /// Screenshot test: a shelf with something on it.
    pub(super) fn test_shelf(&mut self, what: &str) {
        let folder = |id: &str, name: &str, parent: Option<&str>| Folder { id: id.into(), name: name.into(), parent: parent.map(str::to_owned), modified: 1 };
        self.lib.folders = vec![folder("s", "School", None), folder("w", "Work", None), folder("p", "Physics", Some("s")), folder("m", "Mathematics and more", Some("s")), folder("h", "Home", None)];
        for (k, (name, f)) in [("Controls", "s"), ("Physics 2", "p"), ("Physics 10", "p"), ("Ideas", "h"), ("Thesis: a rather long title for a notebook", "s"), ("Meetings", "w"), ("Maths", "m"), ("Perché no", "h"), ("Recipes", "h")].into_iter().enumerate() {
            let mut nb = Notebook::new(name);
            nb.id = format!("book-{k}-{name}");
            nb.folder = Some(f.into());
            nb.modified = now_ms() - 7_000_000 * (k * k) as i64;
            nb.pages = vec![Page::default(); 1 + k * 7 % 40];
            self.lib.notebooks.push(nb);
        }
        self.screen = Screen::Library;
        let ids: Vec<String> = self.lib.notebooks.iter().map(|n| n.id.clone()).collect();
        match what {
            "folder" => self.shelf.at = Where::Folder("s".into()),
            "search" => self.shelf.search = "phys".into(),
            "select" => self.shelf.picked = Some(ids[1..4].iter().cloned().collect()),
            "folders" => self.shelf.menu = Some((Menu::Folders, pos2(14.0, 154.0))),
            "menu" => self.shelf.menu = Some((Menu::Notebook(ids[2].clone()), pos2(560.0, 300.0))),
            "move" => self.shelf.menu = Some((Menu::MoveNotebooks(vec![ids[2].clone()]), pos2(560.0, 300.0))),
            _ => {}
        }
    }
}

/// An exercise book seen from the front: the cloth, its spine, and a label with its name.
fn paint_cover(p: &Painter, r: Rect, nb: &Notebook, t: &Theme, dark: bool) {
    let (cloth, spine) = cover_color(&nb.id, dark);
    let line = egui::Stroke::new(1.0, if crate::ink::eink() { t.fg } else { t.line });
    p.rect(r, 0.0, cloth, line, egui::StrokeKind::Inside);
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.left() + 14.0, r.bottom())), 0.0, spine);
    let label = Rect::from_min_max(r.min + vec2(26.0, 26.0), pos2(r.right() - 12.0, r.top() + 26.0 + 78.0));
    p.rect(label, 0.0, t.sheet, line, egui::StrokeKind::Inside);
    let w = label.width() - 16.0;
    // The name on up to two lines, then when it last changed.
    let mut job = egui::text::LayoutJob::simple(nb.name.clone(), ui_bold(15.0), t.fg, w);
    job.wrap = egui::text::TextWrapping { max_width: w, max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
    let name = p.layout_job(job);
    let on_cloth = if cloth.r() > 128 { Color32::BLACK } else { Color32::WHITE };
    p.text(pos2(r.left() + 26.0, r.bottom() - 22.0), Align2::LEFT_CENTER, count(nb.pages.len(), "page"), ui_font(12.5), on_cloth);
    let p = p.with_clip_rect(label.intersect(p.clip_rect()));
    p.galley(label.min + vec2(8.0, 4.0 + (46.0 - name.size().y) / 2.0), name, t.fg);
    let y = label.top() + 54.0;
    p.hline(label.left() + 8.0..=label.right() - 8.0, y, egui::Stroke::new(1.0, t.line.gamma_multiply(0.5)));
    let mut job = egui::text::LayoutJob::simple_singleline(ago(nb.modified), ui_font(12.5), t.dim);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
    let g = p.layout_job(job);
    p.galley(pos2(label.left() + 8.0, y + 3.0), g, t.dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(name: &str, folder: Option<&str>, modified: i64) -> Notebook {
        let mut nb = Notebook::new(name);
        nb.id = name.to_owned();
        nb.folder = folder.map(str::to_owned);
        nb.modified = modified;
        nb
    }

    fn folder(name: &str, parent: Option<&str>) -> Folder {
        Folder { id: name.to_owned(), name: name.to_owned(), parent: parent.map(str::to_owned), modified: 0 }
    }

    fn lib() -> Library {
        let mut lib = Library::sample();
        lib.folders = vec![folder("Università", None), folder("Archive", None), folder("Fisica", Some("Università")), folder("Lab", Some("Fisica"))];
        lib.notebooks = vec![book("Perché no", None, 5), book("Fisica 2", Some("Lab"), 9), book("Fisica 10", Some("Fisica"), 7), book("Σήματα", None, 1)];
        lib
    }

    fn names(lib: &Library, query: &str) -> Vec<String> {
        found(lib, query).into_iter().map(|i| match i { Item::Folder(id) => format!("[{id}]"), Item::Notebook(id) => id }).collect()
    }

    #[test]
    fn ticks_go_when_another_folder_opens() {
        let mut r = crate::app::frame_tests::Rig::computer();
        r.app.test_shelf("select");
        for _ in 0..4 {
            r.frame(vec![]);
        }
        assert!(r.app.shelf.picked.is_some());
        let home = r.app.shelf.tabs.iter().find(|(w, _)| matches!(w, Where::Folder(_))).unwrap().1;
        r.click(home.center());
        assert!(matches!(r.app.shelf.at, Where::Folder(_)));
        assert!(r.app.shelf.picked.is_none());
    }

    #[test]
    fn search_ignores_case_and_accents() {
        assert_eq!(names(&lib(), "perche"), ["Perché no"]);
        assert_eq!(names(&lib(), "  PERCHÉ "), ["Perché no"]);
        assert_eq!(names(&lib(), "universita"), ["[Università]"]);
        // Written as a letter and an accent of its own, as file names on a Mac are.
        assert_eq!(fold("Universita\u{300}"), "universita");
        assert_eq!(fold("Łódź Straße Œuvre"), "lodz strasse oeuvre");
    }

    #[test]
    fn search_looks_in_every_folder() {
        // Folders first, then notebooks, the last changed first.
        assert_eq!(names(&lib(), "FIS"), ["[Fisica]", "Fisica 2", "Fisica 10"]);
    }

    #[test]
    fn an_empty_search_finds_nothing() {
        assert!(names(&lib(), "").is_empty());
        assert!(names(&lib(), "   ").is_empty());
    }

    #[test]
    fn greek_names_are_found_as_written() {
        assert_eq!(names(&lib(), "σήμα"), ["Σήματα"]);
    }

    #[test]
    fn each_place_shows_its_notebooks() {
        let l = lib();
        let shown = |w: &Where| books_in(&l, w).into_iter().map(|i| l.notebooks[i].id.clone()).collect::<Vec<_>>();
        assert_eq!(shown(&Where::Recent), ["Fisica 2", "Fisica 10", "Perché no", "Σήματα"]);
        // By name, with numbers in their order.
        assert_eq!(shown(&Where::All), ["Fisica 2", "Fisica 10", "Perché no", "Σήματα"]);
        assert_eq!(shown(&Where::Folder("Fisica".into())), ["Fisica 10"]);
    }

    #[test]
    fn the_folders_inside_the_open_one_show() {
        let l = lib();
        let rows = |open: Option<&str>| folder_rows(&l, open);
        let row = |id: &str, depth: usize| (id.to_owned(), depth);
        assert_eq!(rows(None), [row("Archive", 0), row("Università", 0)]);
        assert_eq!(rows(Some("Università")), [row("Archive", 0), row("Università", 0), row("Fisica", 1)]);
        assert_eq!(rows(Some("Lab")), [row("Archive", 0), row("Università", 0), row("Fisica", 1), row("Lab", 2)]);
    }

    #[test]
    fn folders_inside_each_other_dont_hang_the_shelf() {
        let mut l = lib();
        l.folders = vec![folder("A", Some("B")), folder("B", Some("A")), folder("C", None)];
        assert_eq!(folder_rows(&l, Some("A")), [("C".to_owned(), 0)]);
    }

    #[test]
    fn a_finger_scrolls_unless_it_was_held_first() {
        use Hand::*;
        // A mouse or a pen carries the cover straight away.
        assert_eq!(pull(Pull::Pressed, Mouse, 20.0, 0.1), Pull::Carried);
        assert_eq!(pull(Pull::Pressed, Pen, 20.0, 0.1), Pull::Carried);
        assert_eq!(pull(Pull::Pressed, Pen, 12.0, 0.1), Pull::Pressed, "a pen's tap slides a little");
        assert_eq!(pull(Pull::Pressed, Finger, 20.0, 0.1), Pull::Scrolls);
        assert_eq!(pull(Pull::Scrolls, Finger, 90.0, 2.0), Pull::Scrolls);
        // Held still, then moved.
        assert_eq!(pull(Pull::Pressed, Finger, 3.0, 0.6), Pull::Held);
        assert_eq!(pull(Pull::Held, Finger, 5.0, 0.9), Pull::Held);
        assert_eq!(pull(Pull::Held, Finger, 20.0, 0.9), Pull::Carried);
        assert_eq!(pull(Pull::Pressed, Mouse, 0.0, 3.0), Pull::Pressed, "a slow click is a click");
    }

    #[test]
    fn deleting_every_notebook_leaves_a_new_one() {
        let mut l = lib();
        l.current = 2;
        delete_books(&mut l, &["Perché no".into(), "Fisica 2".into()]);
        assert_eq!(l.notebooks.len(), 2);
        assert_eq!(l.notebooks[l.current].id, "Fisica 10", "the one in use stays the one in use");
        assert!(l.deleted.iter().any(|d| d.id == "Fisica 2"));
        delete_books(&mut l, &["Fisica 10".into(), "Σήματα".into()]);
        assert_eq!(l.notebooks.len(), 1);
        assert_eq!((l.notebooks[0].name.as_str(), l.current), ("Notebook 1", 0));
    }

    #[test]
    fn a_folder_cant_go_inside_itself() {
        let mut l = lib();
        assert!(!move_folder(&mut l, "Università", Some("Lab".into())));
        assert!(!move_folder(&mut l, "Università", Some("Università".into())));
        assert!(move_folder(&mut l, "Lab", None));
        assert_eq!(l.folder("Lab").unwrap().parent, None);
    }
}
