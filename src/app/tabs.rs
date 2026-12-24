//! The open notebooks: opening one, and coming back to the place where it was left.

use super::*;
use crate::desk::Place;
use icons::{Icon, draw_icon};

pub(super) const BAR_H: f32 = 46.0;
/// The widest a tab gets; longer names are cut.
const TAB_MAX: f32 = 160.0;

/// One change to a notebook: each changed page as it was before (several when ink moved from one
/// page to another).
pub(super) struct UndoEntry {
    pub notebook: String,
    pub pages: Vec<(usize, Page)>,
}

/// What can be undone and redone, for each open notebook.
#[derive(Default)]
pub(super) struct UndoStore {
    undo: HashMap<String, Vec<UndoEntry>>,
    redo: HashMap<String, Vec<UndoEntry>>,
}

impl UndoStore {
    /// A new change: what was undone in that notebook can't be redone any more.
    pub fn push(&mut self, e: UndoEntry) {
        self.redo.remove(&e.notebook);
        self.put_back(e, false);
    }
    pub fn take(&mut self, id: &str, redo: bool) -> Option<UndoEntry> {
        if redo { &mut self.redo } else { &mut self.undo }.get_mut(id)?.pop()
    }
    /// The other way round of an entry just taken.
    pub fn put_back(&mut self, e: UndoEntry, redo: bool) {
        let list = if redo { &mut self.redo } else { &mut self.undo }.entry(e.notebook.clone()).or_default();
        list.push(e);
        if list.len() > MAX_UNDO {
            list.remove(0);
        }
    }
    pub fn has(&self, id: &str, redo: bool) -> bool {
        if redo { &self.redo } else { &self.undo }.get(id).is_some_and(|l| !l.is_empty())
    }
    /// Notebooks changed on another device (`before`: when each was last changed) or gone.
    pub fn forget_changed(&mut self, before: &HashMap<String, i64>, now: &[Notebook]) {
        let same: HashSet<&str> = now.iter().filter(|n| before.get(&n.id) == Some(&n.modified)).map(|n| n.id.as_str()).collect();
        self.undo.retain(|id, _| same.contains(id.as_str()));
        self.redo.retain(|id, _| same.contains(id.as_str()));
    }
    /// Its pages are no longer the ones the changes were made to (or it's closed).
    pub fn forget(&mut self, id: &str) {
        self.undo.remove(id);
        self.redo.remove(id);
    }
}

/// The tabs that show, in order, in `room`: all of them, or the first ones and the current one,
/// with `more` left for the list of the others.
fn tab_layout(widths: &[f32], current: usize, room: f32, more: f32) -> Vec<usize> {
    if widths.iter().sum::<f32>() <= room {
        return (0..widths.len()).collect();
    }
    let mut left = room - more - widths.get(current).copied().unwrap_or(0.0);
    let mut shown: Vec<usize> = (current < widths.len()).then_some(current).into_iter().collect();
    for (i, w) in widths.iter().enumerate().filter(|(i, _)| *i != current) {
        left -= w;
        if left < 0.0 {
            break;
        }
        shown.push(i);
    }
    shown.sort_unstable();
    shown
}

/// A notebook as it was made: one page with nothing on it, and the name it got.
fn is_untouched(nb: &Notebook, first_name: &str) -> bool {
    nb.name == first_name && matches!(nb.pages.as_slice(), [p] if p.strokes.is_empty() && p.pictures.is_empty() && p.background.is_none() && p.template.is_none() && !p.flagged)
}

/// "Notebook N", the first one free.
pub(super) fn free_name(notebooks: &[Notebook]) -> String {
    let names: HashSet<&str> = notebooks.iter().map(|n| n.name.as_str()).collect();
    (1..).map(|i| format!("Notebook {i}")).find(|n| !names.contains(n.as_str())).unwrap_or_default()
}

impl PenNotesApp {
    /// Opens a notebook where it was left. The only way a notebook opens.
    pub(super) fn open_notebook(&mut self, id: &str, now: f64) {
        let Some(i) = self.lib.notebooks.iter().position(|n| n.id == id) else { return };
        self.end_page_work(now);
        self.drop_page_windows();
        self.lib.current = i;
        if let Some(closed) = self.desk.open_tab(id) {
            self.tab_closed(&closed);
        }
        self.screen = Screen::Editor;
        self.shelf.leave();
        self.scroll_y = 0.0;
        self.scroll_x = 0.0;
        self.zoom = 1.0;
        self.glide = None;
        self.fling = 0.0;
        self.place = None;
        self.go_back_to = self.desk.places.get(id).copied();
        self.went_back = None;
        self.active = None;
        self.selection = None;
        self.close_menus();
        self.strip.all_pages = false;
        self.strip.scroll_to_view();
        self.case.card = None;
        self.touch_local(now);
    }

    /// The open notebook is about to go from the screen: what was being done on its pages ends
    /// there, each as it would have ended by itself.
    pub(super) fn end_page_work(&mut self, now: f64) {
        self.finish_text(now, false);
        self.finish(now);
        self.commit_recolor();
        if let Some(ed) = self.chart_editor.take() {
            self.keep_chart(ed, now);
        }
    }

    /// The page isn't on the screen any more: nothing touches it, and no pen of the case is held.
    pub(super) fn leave_page(&mut self, now: f64) {
        self.end_page_work(now);
        self.no_touches();
        self.let_go_of_case();
    }

    /// Lifts won't be seen where the page isn't shown: no finger and no pen is on it.
    pub(super) fn no_touches(&mut self) {
        self.pen_touch = None;
        self.finger_edit = None;
        self.fingers.clear();
        self.finger_down.clear();
        self.resting.clear();
    }

    /// Questions and windows about a page of the open notebook go: they know it by its number,
    /// which means another page in another notebook.
    pub(super) fn drop_page_windows(&mut self) {
        if matches!(self.confirm, Some(Confirm::DeletePage(_) | Confirm::ClearPage(_))) {
            self.confirm = None;
        }
        if self.template_picker.as_ref().is_some_and(|p| !matches!(p.mode, PickerMode::NewNotebook { .. })) {
            self.template_picker = None;
        }
        self.close_menus();
        self.case.card = None;
        self.strip.doubtful = None;
    }

    /// Closes a tab; the one before it shows, or the shelf after the last one.
    pub(super) fn close_tab(&mut self, id: &str, now: f64) {
        self.end_page_work(now);
        let was_current = self.desk.current.as_deref() == Some(id);
        let next = self.desk.close_tab(id);
        self.tab_closed(id);
        match next.filter(|_| was_current) {
            Some(next) if matches!(self.screen, Screen::Editor) => self.open_notebook(&next, now),
            Some(next) => self.lib.current = self.lib.notebooks.iter().position(|n| n.id == next).unwrap_or(0),
            None if self.desk.tabs.is_empty() => {
                self.screen = Screen::Library;
                self.selection = None;
            }
            None => {}
        }
        self.touch_local(now);
    }

    /// Once a tab is closed: what could be undone there goes, and so does a notebook made with
    /// one tap and left as it was.
    fn tab_closed(&mut self, id: &str) {
        self.undo.forget(id);
        let Some(name) = self.desk.fresh.remove(id) else { return };
        let Some(i) = self.lib.notebooks.iter().position(|n| n.id == id) else { return };
        if is_untouched(&self.lib.notebooks[i], &name) && self.lib.notebooks.len() > 1 && !self.pages_coming_into(id) {
            let current = self.nb().id.clone();
            let blank = self.lib.notebooks.remove(i);
            // Nobody asked for this one to go: what another device wrote in it wins.
            self.lib.forget_as_it_was(id, blank.modified);
            self.desk.places.remove(id);
            self.lib.current = self.lib.notebooks.iter().position(|n| n.id == current).unwrap_or(0);
            self.dirty = true;
            self.sync_dirty = true;
        }
    }

    /// Whether a file is being read (or chosen) whose pages go into this notebook.
    fn pages_coming_into(&self, id: &str) -> bool {
        let targets = [self.pdf_job.as_ref().map(|j| &j.target), self.sheet_job.as_ref().map(|j| &j.1), self.pdf_picker.as_ref().map(|p| &p.target)];
        targets.into_iter().flatten().any(|t| matches!(t, crate::pdf_import::Target::Insert { notebook, .. } if notebook == id))
    }

    /// A new notebook, at once: the paper used last, the next free name.
    pub(super) fn new_notebook_at_once(&mut self, folder: Option<String>, now: f64) {
        let mut nb = Notebook::new(&free_name(&self.lib.notebooks));
        (nb.pattern, nb.page_color) = self.desk.paper;
        nb.folder = folder;
        let id = nb.id.clone();
        self.desk.fresh.insert(id.clone(), nb.name.clone());
        self.lib.notebooks.push(nb);
        self.open_notebook(&id, now);
        self.touch(now);
    }

    /// Where a new notebook goes: next to the open one, or in the folder being looked at.
    pub(super) fn folder_here(&self) -> Option<String> {
        if matches!(self.screen, Screen::Editor) { self.nb().folder.clone() } else { self.shelf.folder() }
    }

    /// Keys for the notebooks: Ctrl+Tab, Ctrl/Cmd+N, F, P.
    pub(super) fn tab_keys(&mut self, ctx: &egui::Context, now: f64) {
        if self.typing_elsewhere() || ctx.egui_wants_keyboard_input() || ui_open(ctx) {
            return;
        }
        let (next, before, new, find, pdf) = ctx.input(|i| {
            let tab = i.modifiers.ctrl && i.key_pressed(Key::Tab);
            let cmd = |k| i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(k);
            (tab && !i.modifiers.shift, tab && i.modifiers.shift, cmd(Key::N), cmd(Key::F), cmd(Key::P))
        });
        let n = self.desk.tabs.len();
        if (next || before) && n > 0 {
            let at = self.desk.current.as_ref().and_then(|c| self.desk.tabs.iter().position(|t| t == c)).unwrap_or(0);
            let id = self.desk.tabs[(at + if next { 1 } else { n - 1 }) % n].clone();
            self.open_notebook(&id, now);
        }
        if new {
            self.new_notebook_at_once(self.folder_here(), now);
        }
        if find {
            self.find_a_notebook();
        }
        if pdf && matches!(self.screen, Screen::Editor) {
            self.save_as_pdf(vec![self.nb().id.clone()], None);
        }
    }

    fn find_a_notebook(&mut self) {
        self.screen = Screen::Library;
        self.selection = None;
        self.shelf.leave();
        self.shelf.focus_search = true;
    }

    // ------------------------------------------------------------------ the bar along the top

    /// The cover cloth along the top, over the notebook and the shelf: the shelf, the open
    /// notebooks, a new one; then undo, redo, insert, search.
    pub(super) fn top_strip(&mut self, ui: &mut Ui) {
        let now = ui.ctx().input(|i| i.time);
        let t = Theme::of(self.lib.dark_mode);
        let editor = matches!(self.screen, Screen::Editor);
        let bar = ui.max_rect();
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0, t.line));
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_centered(|ui| {
            ui.add_space(6.0);
            if bar_button(ui, Icon::Shelf, "All notebooks", true, !editor).clicked() && editor {
                let now = self.last_frame_t;
                self.finish_text(now, false);
                self.screen = Screen::Library;
                self.selection = None;
            }
            ui.add_space(6.0);
            // A phone has no room for all: redo is in the menu of the notebook, search on the shelf.
            let small = case::narrow(ui.ctx());
            let right = match (editor, small) {
                (true, false) => 4.0 * 44.0,
                (true, true) => 2.0 * 44.0,
                (false, _) => 44.0,
            } + 6.0;
            let room = ui.available_width() - right - 44.0;
            self.tab_row(ui, room, now);
            let plus = bar_button(ui, Icon::Plus, "New notebook (hold for the layouts)", true, false);
            if plus.secondary_clicked() || plus.long_touched() {
                self.open_template_picker(PickerMode::NewNotebook { folder: self.folder_here() });
            } else if plus.clicked() {
                self.new_notebook_at_once(self.folder_here(), now);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if !(editor && small) && bar_button(ui, Icon::Search, "Find a notebook", true, false).clicked() {
                    self.find_a_notebook();
                }
                if !editor {
                    return;
                }
                let insert = bar_button(ui, Icon::Insert, "Insert", true, false);
                if insert.clicked() {
                    self.insert_charts = false;
                }
                egui::Popup::menu(&insert).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.insert_menu(ui, now));
                let id = self.nb().id.clone();
                if !small && bar_button(ui, Icon::Redo, "Redo (Ctrl/Cmd+Shift+Z)", self.undo.has(&id, true), false).clicked() {
                    self.undo_redo(true, now);
                }
                if bar_button(ui, Icon::Undo, "Undo (Ctrl/Cmd+Z)", self.undo.has(&id, false), false).clicked() {
                    self.undo_redo(false, now);
                }
            });
        });
    }

    fn tab_row(&mut self, ui: &mut Ui, room: f32, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let eink = crate::ink::eink();
        let editor = matches!(self.screen, Screen::Editor);
        let tabs: Vec<(String, String)> = self.desk.tabs.iter().filter_map(|id| self.lib.notebooks.iter().find(|n| n.id == *id).map(|n| (id.clone(), n.name.clone()))).collect();
        let current = tabs.iter().position(|(id, _)| editor && Some(id) == self.desk.current.as_ref()).unwrap_or(usize::MAX);
        let names: Vec<Arc<egui::Galley>> = tabs
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let on = i == current;
                let color = if on && eink { t.sheet } else if on { t.on_desk } else { t.on_bar };
                let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), if on { ui_bold(15.0) } else { ui_font(15.0) }, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width((room - 44.0).clamp(80.0, TAB_MAX) - if on { 44.0 } else { 24.0 });
                ui.painter().layout_job(job)
            })
            .collect();
        let widths: Vec<f32> = names.iter().enumerate().map(|(i, g)| g.size().x + if i == current { 44.0 } else { 24.0 }).collect();
        let shown = tab_layout(&widths, current, room, 44.0);
        let mut open = None;
        for &i in &shown {
            let on = i == current;
            let (r, resp) = ui.allocate_exact_size(vec2(widths[i], BAR_H), Sense::click());
            if on {
                // The tab in use is of one piece with the desk under it.
                let tab = Rect::from_min_max(pos2(r.left(), r.top() + 5.0), r.max);
                ui.painter().rect_filled(tab, 0.0, if eink { t.on_bar } else { t.desk });
                let line = egui::Stroke::new(1.0, t.line);
                ui.painter().line_segment([tab.left_top(), tab.right_top()], line);
                ui.painter().line_segment([tab.left_top(), tab.left_bottom()], line);
                ui.painter().line_segment([tab.right_top(), tab.right_bottom()], line);
                draw_icon(ui.painter(), Rect::from_center_size(pos2(r.right() - 17.0, r.center().y + 3.0), vec2(16.0, 16.0)), Icon::Down, if eink { t.sheet } else { t.on_desk });
            } else {
                if resp.hovered() || resp.is_pointer_button_down_on() {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 5.0)), 0.0, t.on_bar.gamma_multiply(0.15));
                }
                ui.painter().vline(r.right() - 0.5, r.top() + 13.0..=r.bottom() - 11.0, egui::Stroke::new(1.0, t.on_bar.gamma_multiply(0.5)));
            }
            let g = names[i].clone();
            let at = pos2(r.left() + 12.0, r.center().y + if on { 2.5 } else { 0.0 } - g.size().y / 2.0);
            ui.painter().galley(at, g, t.on_bar);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &tabs[i].1));
            if on {
                egui::Popup::menu(&resp).show(|ui| self.notebook_menu(ui, now));
            } else if resp.clicked() {
                open = Some(i);
            } else if resp.middle_clicked() {
                self.close_tab(&tabs[i].0, now);
            }
        }
        if shown.len() < tabs.len() {
            let more = bar_button(ui, Icon::Down, "The other open notebooks", true, false);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_width(260.0);
                let rows = (0..tabs.len()).filter(|i| !shown.contains(i)).map(|i| item(i, tabs[i].1.clone())).collect();
                if let Some(i) = menu_rows(ui, rows) {
                    open = Some(i);
                    ui.close();
                }
            });
        }
        if let Some(i) = open {
            self.open_notebook(&tabs[i].0, now);
        }
    }

    /// The menu of the open notebook, on its tab.
    fn notebook_menu(&mut self, ui: &mut Ui, now: f64) {
        #[derive(Clone, Copy)]
        enum Do {
            Pdf,
            Rename,
            Redo,
            Paper,
            AllPages,
            Zoom,
            #[cfg_attr(not(target_os = "android"), allow(dead_code))]
            Refresh,
            #[cfg_attr(target_os = "android", allow(dead_code))]
            LastPdf(bool),
            Settings,
            Close,
        }
        let t = Theme::of(self.lib.dark_mode);
        ui.set_width(270.0);
        if let Some(f) = self.nb().folder.clone() {
            ui.label(section(self.lib.folder_path(&f), t.dim));
        }
        // One page or two, side by side.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut layout = self.lib.layout;
            ui.selectable_value(&mut layout, Layout::OnePage, "One page");
            ui.selectable_value(&mut layout, Layout::TwoPages, "Two pages").on_hover_text("While the screen is wider than tall");
            if layout != self.lib.layout {
                // The page in view stays in view (see `keep_place`).
                self.lib.layout = layout;
                self.scroll_x = 0.0;
                self.glide = None;
                self.touch_local(now);
            }
        });
        let mut rows = Vec::new();
        if case::narrow(ui.ctx()) && self.undo.has(&self.nb().id, true) {
            rows.push(item(Do::Redo, "Redo"));
        }
        rows.extend([item(Do::AllPages, "All pages"), item(Do::Paper, "Paper for every page\u{2026}"), item(Do::Rename, "Rename\u{2026}"), item(Do::Pdf, "Save as PDF\u{2026}")]);
        #[cfg(not(target_os = "android"))]
        if self.last_pdf.is_some() {
            rows.push(item(Do::LastPdf(false), "Open the last PDF"));
            rows.push(item(Do::LastPdf(true), if cfg!(target_os = "macos") { "Show the last PDF in Finder" } else { "Show the last PDF in its folder" }));
        }
        rows.push(Row::Line);
        if (self.zoom - 1.0).abs() > 0.01 {
            rows.push(item(Do::Zoom, format!("Reset zoom ({:.0} %)", self.zoom * 100.0)));
        }
        #[cfg(target_os = "android")]
        if self.lib.eink && crate::android_eink::can_refresh() {
            rows.push(item(Do::Refresh, "Refresh the screen"));
        }
        rows.push(item(Do::Settings, "Settings\u{2026}"));
        rows.push(item(Do::Close, "Close this tab"));
        let max_h = (ui.ctx().content_rect().height() - 120.0).max(160.0);
        let hit = egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| menu_rows(ui, rows)).inner;
        let Some(what) = hit else { return };
        ui.close();
        match what {
            Do::Pdf => self.save_as_pdf(vec![self.nb().id.clone()], None),
            Do::Rename => self.renaming = Some((self.nb().id.clone(), self.nb().name.clone())),
            Do::Redo => self.undo_redo(true, now),
            Do::Paper => self.paper_open = true,
            Do::AllPages => self.show_all_pages(),
            Do::Zoom => {
                self.zoom = 1.0;
                self.scroll_x = 0.0;
            }
            Do::Refresh => {
                self.eink_refreshed = f64::MIN;
                self.eink_refresh(now);
            }
            Do::LastPdf(_folder) => {
                #[cfg(not(target_os = "android"))]
                if let Some(path) = self.last_pdf.clone() {
                    crate::pdf::open_on_computer(&path, _folder);
                }
            }
            Do::Settings => self.settings_open = true,
            Do::Close => {
                let id = self.nb().id.clone();
                self.close_tab(&id, now);
            }
        }
    }

    /// What can be put on the page.
    fn insert_menu(&mut self, ui: &mut Ui, now: f64) {
        ui.set_width(270.0);
        let page = self.current_page(self.last_view);
        if self.insert_charts {
            let rows = crate::diagram::Kind::ALL.into_iter().map(|k| item(k, k.name())).collect();
            if let Some(k) = menu_rows(ui, rows) {
                ui.close();
                self.insert_chart(k, now);
            }
            return;
        }
        let rows = vec![item(0, "Text box"), item(1, "Chart\u{2026}"), item(2, "My symbols\u{2026}"), Row::Line, item(3, "PDF pages\u{2026}"), item(4, "Spreadsheet\u{2026}")];
        let Some(what) = menu_rows(ui, rows) else { return };
        if what != 1 {
            ui.close();
        }
        self.strip.all_pages = false;
        let target = || crate::pdf_import::Target::Insert { notebook: self.nb().id.clone(), after: page };
        match what {
            0 => self.add_text_box(page),
            1 => self.insert_charts = true,
            2 => self.symbols_open = true,
            3 => self.choose_pdf(target(), now),
            _ => self.choose_spreadsheet(target(), now),
        }
    }

    /// "Paper for every page".
    pub(super) fn paper_window(&mut self, ctx: &egui::Context, now: f64) {
        if !self.paper_open {
            return;
        }
        let shown = modal(ctx, "paper").show(ctx, |ui| {
            ui.set_width(fit(ui.ctx(), 300.0));
            ui.label(egui::RichText::new("Paper for every page").size(21.0).bold());
            ui.add_space(8.0);
            self.paper_choice(ui, now);
            ui.add_space(12.0);
            primary_button(ui, "Done").clicked()
        });
        if shown.inner || shown.should_close() {
            self.paper_open = false;
        }
    }

    /// Notebooks were deleted, here or on another device: their tabs go, and the notebook shown is
    /// the current tab's (the shelf, when no tab is left).
    pub(super) fn notebooks_changed(&mut self, now: f64) {
        let was = self.desk.current.clone();
        self.desk.prune(&self.lib.notebooks.iter().map(|n| n.id.clone()).collect());
        if self.desk.current == was {
            return;
        }
        match self.desk.current.clone() {
            Some(id) if matches!(self.screen, Screen::Editor) => self.open_notebook(&id, now),
            Some(id) => self.lib.current = self.lib.notebooks.iter().position(|n| n.id == id).unwrap_or(0),
            None => self.screen = Screen::Library,
        }
    }

    /// Goes back to where the notebook was left, once the size of the page area is known.
    pub(super) fn restore_place(&mut self, view: Rect) {
        let Some(place) = self.go_back_to.take() else { return };
        let shown: Vec<usize> = (0..self.nb().pages.len()).filter(|&p| self.slot_of(p).is_some()).collect();
        let place = place.within(&shown);
        let Some(slot) = self.slot_of(place.page) else { return };
        self.zoom = if place.zoom.is_finite() { place.zoom.clamp(0.5, 4.0) } else { 1.0 };
        let scroll = scroll_to_spot(self.cols(), view, self.zoom, slot, pos2(place.x, place.y), 0.0);
        if scroll.x.is_finite() && scroll.y.is_finite() {
            // (The clamping in `canvas_input` keeps the pages in view.)
            self.scroll_x = scroll.x;
            self.scroll_y = scroll.y;
            self.went_back = Some((place, None));
        }
    }

    /// Keeps where the open notebook is now, for the next time it opens.
    pub(super) fn remember_place(&mut self, view: Rect) {
        if self.go_back_to.is_some() {
            return;
        }
        if let Some((_, at @ None)) = &mut self.went_back {
            *at = Some((vec2(self.scroll_x, self.scroll_y), self.zoom));
        }
        let (slot, at) = spot_at(self.cols(), view, self.zoom, vec2(self.scroll_x, self.scroll_y), 0.0);
        let Some(page) = self.page_in_slot(slot).or_else(|| self.page_in_slot(self.slot_count().saturating_sub(1))) else { return };
        let place = Place { page, x: at.x, y: at.y, zoom: self.zoom };
        let id = &self.nb().id;
        if self.desk.places.get(id) != Some(&place) {
            self.desk.places.insert(id.clone(), place);
        }
    }

    /// Saves what this device remembers, a moment after it last changed.
    pub(super) fn save_desk_if_needed(&mut self, now: f64, force: bool) {
        if self.desk != self.desk_seen {
            self.desk_seen = self.desk.clone();
            self.desk_changed = Some(now);
        }
        if self.desk_changed.is_some_and(|t| force || now - t > 1.0) {
            if let Some(store) = &self.store {
                store.save_desk(&self.desk);
            }
            self.desk_changed = None;
        }
    }

    /// The paper of the open notebook: lines, colour, the red margin. New notebooks get the same.
    pub(super) fn paper_choice(&mut self, ui: &mut Ui, now: f64) {
        let t = Theme::of(self.lib.dark_mode);
        let was = (self.nb().pattern, self.nb().page_color);
        let mut paper = was;
        ui.horizontal(|ui| {
            for (pat, name) in [(Pattern::Blank, "Blank"), (Pattern::Lines, "Lines"), (Pattern::Grid, "Grid"), (Pattern::Dots, "Dots")] {
                ui.selectable_value(&mut paper.0, pat, name);
            }
        });
        ui.horizontal(|ui| {
            for (c, name) in PAGE_COLORS {
                let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                let picked = paper.1 == c;
                ui.painter().rect_filled(r.shrink(4.0), 0.0, display_color(c, self.lib.dark_mode));
                let edge = if picked { egui::Stroke::new(2.5, t.accent_text) } else { egui::Stroke::new(1.0, t.dim) };
                ui.painter().rect_stroke(r.shrink(4.0), 0.0, edge, egui::StrokeKind::Outside);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, picked, name));
                if resp.on_hover_text(name).clicked() {
                    paper.1 = c;
                }
            }
        });
        if paper.0 == Pattern::Lines {
            tick(ui, &mut self.desk.margin, "Red margin");
        }
        if paper != was {
            (self.nb_mut().pattern, self.nb_mut().page_color) = paper;
            self.desk.paper = paper;
            self.touch(now);
        }
    }
}

/// A button on the bar along the top.
fn bar_button(ui: &mut Ui, icon: Icon, tip: &str, enabled: bool, on: bool) -> egui::Response {
    let t = Theme::of(ui.visuals().dark_mode);
    let (r, resp) = ui.allocate_exact_size(vec2(44.0, BAR_H), if enabled { Sense::click() } else { Sense::hover() });
    if on || enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        ui.painter().rect_filled(r.shrink(5.0), 0.0, t.on_bar.gamma_multiply(if on { 0.22 } else { 0.15 }));
    }
    draw_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(22.0, 22.0)), icon, if enabled { t.on_bar } else { t.on_bar.gamma_multiply(0.4) });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    resp.on_hover_text(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn somebody_new_gets_a_ready_page() {
        let mut desk = crate::desk::Desk::default();
        let lib = first_library(&mut desk);
        assert_eq!((lib.notebooks.len(), lib.folders.len(), lib.guide_done), (1, 0, false));
        let nb = &lib.notebooks[0];
        assert_eq!((nb.name.as_str(), nb.pattern, nb.pages.len()), ("Notebook 1", Pattern::Lines, 1));
        assert!(is_untouched(nb, &desk.fresh[&nb.id]));
    }

    #[test]
    fn tabs_that_fit_all_show() {
        assert_eq!(tab_layout(&[100.0; 3], 1, 300.0, 40.0), [0, 1, 2]);
        assert_eq!(tab_layout(&[], 0, 300.0, 40.0), [0usize; 0]);
    }

    #[test]
    fn the_current_tab_always_shows() {
        assert_eq!(tab_layout(&[100.0; 8], 7, 350.0, 40.0), [0, 1, 7]);
        assert_eq!(tab_layout(&[100.0; 8], 0, 350.0, 40.0), [0, 1, 2]);
        // Not even room for one: the current one all the same.
        assert_eq!(tab_layout(&[100.0; 8], 3, 50.0, 40.0), [3]);
        // On the shelf no tab is the current one.
        assert_eq!(tab_layout(&[100.0; 8], usize::MAX, 350.0, 40.0), [0, 1, 2]);
    }

    #[test]
    fn a_renamed_or_written_notebook_is_kept() {
        let nb = Notebook::new("Notebook 3");
        assert!(is_untouched(&nb, "Notebook 3"));
        let with = |change: fn(&mut Notebook)| {
            let mut n = nb.clone();
            change(&mut n);
            n
        };
        for (what, n) in [
            ("ink", with(|n| n.pages[0].strokes.push(Stroke { brush: Brush::Felt, color: PEN_COLORS[0], width: 1.0, points: vec![] }))),
            ("a picture", with(|n| n.pages[0].pictures.push(Picture::image("p".into(), 0.0, 0.0, 10.0, 10.0)))),
            ("an imported page", with(|n| n.pages[0].background = Some(Picture::image("p".into(), 0.0, 0.0, 10.0, 10.0)))),
            ("a second page", with(|n| n.pages.push(Page::default()))),
            ("a layout", with(|n| n.pages[0].template = Some(crate::templates::Template { kind: crate::templates::Kind::Todo, tint: 0, date: None }))),
            ("a flag", with(|n| n.pages[0].flagged = true)),
            ("another name", with(|n| n.name = "Physics".into())),
        ] {
            assert!(!is_untouched(&n, "Notebook 3"), "{what}");
        }
    }

    #[test]
    fn a_new_notebook_gets_a_free_name() {
        let named = |names: &[&str]| names.iter().map(|n| Notebook::new(n)).collect::<Vec<_>>();
        assert_eq!(free_name(&named(&[])), "Notebook 1");
        assert_eq!(free_name(&named(&["Notebook 1", "Physics", "Notebook 3"])), "Notebook 2");
    }

    fn entry(id: &str, page: usize) -> UndoEntry {
        UndoEntry { notebook: id.into(), pages: vec![(page, Page::default())] }
    }

    #[test]
    fn undo_stays_with_its_notebook() {
        let mut u = UndoStore::default();
        u.push(entry("a", 1));
        u.push(entry("a", 2));
        u.push(entry("b", 7));
        assert_eq!(u.take("a", false).unwrap().pages[0].0, 2);
        u.put_back(entry("a", 2), true);
        // Writing in B leaves what A can redo; forgetting B leaves all of A.
        u.push(entry("b", 8));
        u.forget("b");
        assert!(!u.has("b", false) && u.has("a", false) && u.has("a", true));
        assert_eq!(u.take("a", true).unwrap().pages[0].0, 2);
        // Writing in A ends what A could redo.
        u.put_back(entry("a", 2), true);
        u.push(entry("a", 3));
        assert!(u.take("a", true).is_none());
        for i in 0..MAX_UNDO + 5 {
            u.push(entry("a", i));
        }
        let mut n = 0;
        while u.take("a", false).is_some() {
            n += 1;
        }
        assert_eq!(n, MAX_UNDO);
    }

    #[test]
    fn a_change_from_another_device_clears_only_its_own_undo() {
        let mut nbs = vec![Notebook::new("a"), Notebook::new("b"), Notebook::new("c")];
        let before: HashMap<String, i64> = nbs.iter().map(|n| (n.id.clone(), n.modified)).collect();
        let ids: Vec<String> = nbs.iter().map(|n| n.id.clone()).collect();
        let mut u = UndoStore::default();
        for id in &ids {
            u.push(entry(id, 0));
        }
        nbs[1].modified += 5;
        nbs.remove(2);
        u.forget_changed(&before, &nbs);
        assert_eq!([u.has(&ids[0], false), u.has(&ids[1], false), u.has(&ids[2], false)], [true, false, false]);
    }
}
