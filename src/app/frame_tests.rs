//! The whole app driven frame by frame, with the mouse, keys, fingers and the pen: what goes wrong
//! only when one part leaves while another is in the middle of something. The notebooks are the
//! sample ones, in memory; nothing is read or saved.

use super::*;
use egui::{Event, Modifiers, PointerButton, TouchDeviceId, TouchId, TouchPhase};

/// Touches with this id and above are the pen, those below are fingers.
pub(super) const PEN: u64 = 1 << 40;

thread_local! {
    static ANDROID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn playing_android() -> bool {
    ANDROID.with(|a| a.get())
}

pub(super) struct Rig {
    pub app: PenNotesApp,
    ctx: egui::Context,
    size: Vec2,
    pub t: f64,
}

impl Rig {
    pub fn computer() -> Rig {
        Self::new(false, vec2(1280.0, 800.0))
    }
    pub fn tablet() -> Rig {
        Self::new(true, vec2(1280.0, 800.0))
    }
    pub fn phone() -> Rig {
        Self::new(true, vec2(390.0, 800.0))
    }
    fn new(android: bool, size: Vec2) -> Rig {
        ANDROID.with(|a| a.set(android));
        let ctx = egui::Context::default();
        // (With a screenshot to take, the app opens the sample notebooks and saves nothing.)
        let mut app = PenNotesApp::new(&eframe::CreationContext::_new_kittest(ctx.clone()), Some("unused.png".into()));
        assert!(app.store.is_none());
        app.screenshot = None;
        app.lib.pen_only = android;
        app.lib.pen_auto_done = true;
        app.lib.layout = Layout::OnePage;
        let mut r = Rig { app, ctx, size, t: 1.0 };
        for _ in 0..4 {
            r.frame(vec![]);
        }
        r
    }
    pub fn frame(&mut self, events: Vec<Event>) {
        self.t += 1.0 / 60.0;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        let mut raw = egui::RawInput { screen_rect, time: Some(self.t), events, focused: true, ..Default::default() };
        let app = &mut self.app;
        if playing_android() {
            // As in `raw_input_hook`.
            let editor = matches!(app.screen, Screen::Editor);
            let mut pointer = std::mem::take(&mut app.touch_pointer);
            let on_page = |p: Pos2| editor && !app.strip.all_pages && !app.blocked_at(&self.ctx, app.last_view, p);
            let on_case = |p: Pos2| editor && (app.on_case(&self.ctx, p) || app.on_strip(&self.ctx, p));
            pointer.route(&mut raw.events, Modifiers::NONE, |id| id >= PEN, app.lib.pen_only, on_page, on_case);
            app.touch_pointer = pointer;
        }
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = self.ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
    }
    pub fn wait(&mut self, secs: f64) {
        self.t += secs;
        self.frame(vec![]);
        self.frame(vec![]);
    }
    fn tap(&mut self, id: u64, p: Pos2) {
        self.frame(vec![touch(id, TouchPhase::Start, p)]);
        self.frame(vec![]);
        self.frame(vec![touch(id, TouchPhase::End, p)]);
        self.frame(vec![]);
    }
    fn drag(&mut self, id: u64, a: Pos2, b: Pos2) {
        self.frame(vec![touch(id, TouchPhase::Start, a)]);
        for k in 1..=10 {
            self.frame(vec![touch(id, TouchPhase::Move, a.lerp(b, k as f32 / 10.0))]);
        }
        self.frame(vec![touch(id, TouchPhase::End, b)]);
    }
    pub fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![button(p, true)]);
        self.frame(vec![button(p, false)]);
        self.frame(vec![]);
    }
    /// The open notebook again, from the shelf.
    fn back_to_the_page(&mut self) {
        let (id, now) = (self.app.nb().id.clone(), self.t);
        self.app.open_notebook(&id, now);
        self.wait(1.0);
        assert!(matches!(self.app.screen, Screen::Editor));
    }
    /// Notebooks A and B, each with a text box, open in tabs, with A in front. Gives their ids.
    fn a_and_b(&mut self) -> (String, String) {
        let made = ["A", "B"].map(|name| {
            let mut n = Notebook::new(name);
            let text = Some(Box::new(TextCard::new(&format!("text of {name}"))));
            n.pages[0].pictures.push(Picture { id: new_id(), x: 50.0, y: 50.0, w: 300.0, h: 30.0, diagram: None, text, table: None });
            n
        });
        let ids = (made[0].id.clone(), made[1].id.clone());
        self.app.lib.notebooks = made.into();
        self.app.lib.current = 0;
        let now = self.t;
        self.app.open_notebook(&ids.1, now);
        self.app.open_notebook(&ids.0, now);
        self.app.notebooks_changed(now);
        self.frame(vec![]);
        ids
    }
    /// The other devices deleted this notebook, `ms` from now.
    fn deleted_elsewhere(&mut self, id: &str, ms: i64) {
        let doc = crate::sync::SyncDoc { deleted: vec![Deleted { id: id.into(), at: now_ms() + ms }], ..Default::default() };
        let now = self.t;
        self.app.take_synced(&doc, now);
        self.frame(vec![]);
    }
}

fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos, force: Some(0.5) }
}
fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}
fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}
fn line() -> Stroke {
    let at = |x| InkPoint { x, y: 100.0, w: 1.0 };
    Stroke { brush: Brush::Felt, color: PEN_COLORS[0], width: 2.0, points: vec![at(100.0), at(200.0)] }
}
fn text_of(n: &Notebook) -> &str {
    &n.pages[0].pictures[0].text.as_ref().unwrap().text
}

/// The button of the shelf, a slot of the case, the strip's first number and its `+`.
const SHELF: Pos2 = pos2(28.0, 23.0);
fn slot(i: usize) -> Pos2 {
    pos2(30.0, 46.0 + 48.0 * (i as f32 + 0.5))
}
const PAGE_1: Pos2 = pos2(1256.0, 65.0);
const PAGE_2: Pos2 = pos2(1256.0, 96.0);
const PLUS: Pos2 = pos2(1256.0, 776.0);

// ---------------------------------------------------------------- an untouched notebook's tab

/// A notebook made here and still blank, and what another device has got of it.
fn blank_notebook_on_two_devices(r: &mut Rig) -> (String, crate::sync::SyncDoc) {
    let now = r.t;
    r.app.new_notebook_at_once(None, now);
    (r.app.nb().id.clone(), crate::sync::SyncDoc::of(&r.app.lib))
}

#[test]
fn closing_a_blank_notebook_keeps_what_another_device_wrote_in_it() {
    let mut r = Rig::computer();
    let (id, mut other) = blank_notebook_on_two_devices(&mut r);
    let there = other.notebooks.iter_mut().find(|n| n.id == id).unwrap();
    there.pages[0].strokes.push(line());
    there.modified += 5;
    std::thread::sleep(std::time::Duration::from_millis(20));
    let now = r.t;
    r.app.close_tab(&id, now);
    r.app.take_synced(&other, now);
    assert!(r.app.lib.notebooks.iter().any(|n| n.id == id && n.pages[0].strokes.len() == 1));
}

#[test]
fn closing_a_blank_notebook_removes_the_blank_copies_too() {
    let mut r = Rig::computer();
    let (id, other) = blank_notebook_on_two_devices(&mut r);
    let now = r.t;
    r.app.close_tab(&id, now);
    r.app.take_synced(&other, now);
    assert!(r.app.lib.notebooks.iter().all(|n| n.id != id));
}

#[test]
fn a_blank_notebook_waiting_for_pages_stays() {
    let mut r = Rig::computer();
    let now = r.t;
    r.app.new_notebook_at_once(None, now);
    let id = r.app.nb().id.clone();
    let target = crate::pdf_import::Target::Insert { notebook: id.clone(), after: 0 };
    let (_tx, rx) = std::sync::mpsc::channel();
    r.app.sheet_job = Some(("table.csv".into(), target.clone(), rx));
    r.app.close_tab(&id, now);
    assert!(r.app.place_pages("table", vec![Page::default()], target, now));
}

// ---------------------------------------------------------------- leaving the page

#[test]
fn fingers_scroll_after_the_pen_opened_the_shelf() {
    let mut r = Rig::tablet();
    r.tap(PEN, SHELF);
    assert!(matches!(r.app.screen, Screen::Library));
    r.back_to_the_page();
    let y = r.app.scroll_y;
    r.drag(1, pos2(640.0, 600.0), pos2(640.0, 300.0));
    assert!(r.app.scroll_y - y > 50.0, "scrolled {}", r.app.scroll_y - y);
}

#[test]
fn a_finger_picks_a_page_after_the_pen_opened_all_the_pages() {
    let mut r = Rig::tablet();
    r.frame(vec![touch(PEN, TouchPhase::Start, PAGE_1)]);
    r.wait(0.7);
    r.frame(vec![touch(PEN, TouchPhase::End, PAGE_1)]);
    assert!(r.app.strip.all_pages);
    r.wait(1.0);
    r.tap(1, PAGE_2);
    assert!(!r.app.strip.all_pages);
}

#[test]
fn a_number_key_let_go_on_the_shelf_lets_go_of_the_pen() {
    let mut r = Rig::computer();
    r.frame(vec![key(Key::Num4, true)]);
    assert_eq!(r.app.desk.picked, crate::desk::Picked::Slot(3));
    r.click(SHELF);
    r.frame(vec![key(Key::Num4, false)]);
    r.back_to_the_page();
    r.click(slot(1));
    assert_eq!(r.app.desk.picked, crate::desk::Picked::Slot(1));
}

#[test]
fn a_pen_held_while_leaving_for_the_shelf_goes_back() {
    let mut r = Rig::tablet();
    let was = r.app.desk.picked;
    r.frame(vec![touch(1, TouchPhase::Start, slot(3))]);
    r.frame(vec![]);
    r.drag(PEN, pos2(400.0, 300.0), pos2(600.0, 300.0));
    assert_eq!(r.app.desk.picked, crate::desk::Picked::Slot(3));
    r.tap(PEN, SHELF);
    r.frame(vec![touch(1, TouchPhase::End, slot(3))]);
    r.back_to_the_page();
    assert_eq!(r.app.desk.picked, was);
}

#[test]
fn what_was_erased_can_be_undone_after_changing_tab() {
    let mut r = Rig::tablet();
    let (a, b) = r.a_and_b();
    r.app.nb_mut().pages[0].strokes = vec![line()];
    r.app.pick_tool(Tool::Eraser);
    r.app.eraser_mode = EraserMode::Stroke;
    let p = r.app.page_xf(r.app.last_view, 0).to_screen(150.0, 100.0);
    r.frame(vec![touch(PEN, TouchPhase::Start, p)]);
    r.frame(vec![touch(PEN, TouchPhase::Move, p + vec2(5.0, 0.0))]);
    let now = r.t;
    r.app.open_notebook(&b, now);
    let nb = r.app.lib.notebooks.iter().find(|n| n.id == a).unwrap();
    assert!(nb.pages[0].strokes.is_empty(), "it was erased");
    assert!(r.app.undo.has(&a, false));
}

#[test]
fn recolouring_ends_in_its_own_notebook() {
    let mut r = Rig::computer();
    let (a, b) = r.a_and_b();
    r.app.lib.notebooks[0].pages = vec![Page::default(), Page { strokes: vec![line()], ..Default::default() }];
    // The opacity slider is being dragged on A's second page; B has only one.
    r.app.color_before = Some((1, r.app.nb().pages[1].clone()));
    r.app.nb_mut().pages[1].strokes[0].color = PEN_COLORS[6];
    let now = r.t;
    r.app.open_notebook(&b, now);
    r.frame(vec![]);
    r.frame(vec![]);
    assert!(r.app.undo.has(&a, false));
    assert!(!r.app.undo.has(&b, false));
}

// ---------------------------------------------------------------- the writing hand

#[test]
fn a_hand_landing_with_the_pen_adds_no_page() {
    let mut r = Rig::tablet();
    let n = r.app.nb().pages.len();
    let page = pos2(640.0, 400.0);
    r.frame(vec![touch(PEN, TouchPhase::Start, page), touch(1, TouchPhase::Start, PLUS)]);
    for k in 0..12 {
        r.frame(vec![touch(PEN, TouchPhase::Move, page + vec2(k as f32 * 8.0, 0.0))]);
    }
    r.frame(vec![touch(1, TouchPhase::End, PLUS)]);
    r.frame(vec![touch(PEN, TouchPhase::End, page + vec2(90.0, 0.0))]);
    r.wait(1.0);
    assert_eq!(r.app.nb().pages.len(), n);
}

/// A finger on `+` that slides a little sideways before Android takes it away.
fn cancelled_on_plus(r: &mut Rig) {
    r.frame(vec![touch(1, TouchPhase::Start, PLUS)]);
    for k in 0..15 {
        r.frame(vec![touch(1, TouchPhase::Move, PLUS - vec2(k as f32 * 0.4, 0.0))]);
    }
    r.frame(vec![touch(1, TouchPhase::Cancel, PLUS - vec2(5.6, 0.0))]);
}

#[test]
fn a_hand_cancelled_as_the_pen_arrives_adds_no_page() {
    let mut r = Rig::tablet();
    let n = r.app.nb().pages.len();
    cancelled_on_plus(&mut r);
    r.wait(0.1);
    r.drag(PEN, pos2(400.0, 300.0), pos2(600.0, 300.0));
    r.wait(1.0);
    assert_eq!(r.app.nb().pages.len(), n);
}

#[test]
fn a_tap_taken_for_a_back_gesture_still_adds_a_page() {
    let mut r = Rig::tablet();
    let n = r.app.nb().pages.len();
    cancelled_on_plus(&mut r);
    r.wait(0.5);
    assert_eq!(r.app.nb().pages.len(), n + 1);
}

#[test]
fn a_doubtful_tap_stays_in_its_notebook() {
    let mut r = Rig::tablet();
    let (_, b) = r.a_and_b();
    cancelled_on_plus(&mut r);
    let now = r.t;
    r.app.open_notebook(&b, now);
    r.wait(0.5);
    assert_eq!(r.app.nb().pages.len(), 1);
}

#[test]
fn a_hand_resting_on_the_page_button_opens_nothing() {
    let corner = pos2(350.0, 770.0);
    let mut r = Rig::phone();
    r.tap(1, corner);
    assert!(r.app.strip.all_pages, "the button is there");
    let mut r = Rig::phone();
    let page = pos2(200.0, 300.0);
    r.frame(vec![touch(PEN, TouchPhase::Start, page)]);
    r.frame(vec![touch(1, TouchPhase::Start, corner)]);
    r.frame(vec![touch(PEN, TouchPhase::Move, page + vec2(30.0, 0.0))]);
    r.frame(vec![touch(PEN, TouchPhase::End, page + vec2(30.0, 0.0))]);
    r.wait(0.6);
    r.frame(vec![touch(1, TouchPhase::End, corner)]);
    r.wait(0.1);
    assert!(!r.app.strip.all_pages);
}

// ---------------------------------------------------------------- the notebook changes under a window

#[test]
fn typing_doesnt_go_into_another_notebook() {
    let mut r = Rig::computer();
    let (a, _) = r.a_and_b();
    r.app.open_text_editor(0, 0);
    r.app.text_editor.as_mut().unwrap().text = "typed in A".into();
    r.frame(vec![]);
    r.deleted_elsewhere(&a, 60_000);
    assert_eq!(r.app.nb().name, "B");
    assert_eq!(text_of(r.app.nb()), "text of B");
}

#[test]
fn a_notebook_being_typed_in_outlives_an_earlier_deletion() {
    let mut r = Rig::computer();
    let (a, _) = r.a_and_b();
    r.app.open_text_editor(0, 0);
    r.app.text_editor.as_mut().unwrap().text = "typed in A".into();
    r.frame(vec![]);
    r.app.nb_mut().modified = now_ms() - 5000;
    r.deleted_elsewhere(&a, -1000);
    assert_eq!(r.app.nb().id, a);
    assert!(r.app.text_editor.is_some(), "the typing goes on");
    assert_eq!(text_of(r.app.nb()), "typed in A");
}

#[test]
fn a_new_name_goes_to_its_own_notebook() {
    let mut r = Rig::computer();
    let (a, b) = r.a_and_b();
    r.app.lib.notebooks.push(Notebook::new("C"));
    let now = r.t;
    r.app.open_notebook(&b, now);
    r.app.renaming = Some((b, "New name of B".into()));
    r.frame(vec![]);
    r.deleted_elsewhere(&a, 60_000);
    r.frame(vec![key(Key::Enter, true)]);
    r.frame(vec![]);
    let names: Vec<&str> = r.app.lib.notebooks.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["New name of B", "C"]);
}

#[test]
fn a_question_about_a_page_goes_with_its_notebook() {
    let mut r = Rig::computer();
    let (a, _) = r.a_and_b();
    r.app.confirm = Some(Confirm::DeletePage(0));
    r.frame(vec![]);
    r.deleted_elsewhere(&a, 60_000);
    assert!(r.app.confirm.is_none());
    // Another one opens (a PDF has come in) while the question is there.
    r.app.confirm = Some(Confirm::DeletePage(0));
    let now = r.t;
    r.app.place_pages("PDF", vec![Page::default()], crate::pdf_import::Target::NewNotebook { folder: None }, now);
    assert!(r.app.confirm.is_none());
}

// ---------------------------------------------------------------- notebooks that can't be read

#[test]
fn the_person_is_told_where_an_unreadable_library_is() {
    let dir = std::env::temp_dir().join(format!("pen-notes-told-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.clone());
    let mut desk = crate::desk::Desk::default();
    let (lib, notice) = open_library(&store, &mut desk);
    assert_eq!((lib.notebooks.len(), notice), (1, None), "a first start has nothing to tell");
    std::fs::write(store.library_path(), "damaged").unwrap();
    let (lib, notice) = open_library(&store, &mut desk);
    assert_eq!(lib.notebooks[0].pages.len(), 1, "a page ready to write on");
    let kept = dir.join("library-unreadable.json");
    assert!(notice.expect("nothing was said").contains(&kept.display().to_string()));
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "damaged");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_notice_stays_until_it_is_closed() {
    let mut r = Rig::tablet();
    r.app.notice = Some("Something to know.".into());
    r.wait(60.0);
    // Neither a tap beside it nor the pen takes it away or goes through it.
    let before = r.app.nb().pages[0].strokes.len();
    r.tap(1, pos2(640.0, 700.0));
    r.drag(PEN, pos2(500.0, 600.0), pos2(700.0, 700.0));
    r.wait(1.0);
    assert_eq!(r.app.nb().pages[0].strokes.len(), before);
    assert!(r.app.notice.is_some());
    r.frame(vec![key(Key::Escape, true)]);
    r.frame(vec![]);
    assert!(r.app.notice.is_none());
}

// ---------------------------------------------------------------- new versions

/// The message on the screen, if any.
fn told(r: &Rig) -> Option<&str> {
    r.app.toast.as_ref().map(|(text, _)| text.as_str())
}

#[test]
fn a_new_version_is_told_once_and_stays_in_settings() {
    let mut r = Rig::tablet();
    r.app.updates = crate::updates::Updates::answered(Some("999.0.0"));
    r.frame(vec![]);
    assert!(told(&r).is_some_and(|t| t.contains("999.0.0")));
    r.wait(10.0);
    assert_eq!(told(&r), None);
    // The next day, the same answer.
    r.app.updates = crate::updates::Updates::answered(Some("999.0.0"));
    r.wait(1.0);
    assert_eq!(told(&r), None);
    assert_eq!(r.app.new_version(), Some("999.0.0"));
}

#[test]
fn a_new_version_waits_for_the_pen_to_lift() {
    let mut r = Rig::tablet();
    r.frame(vec![touch(PEN, TouchPhase::Start, pos2(500.0, 400.0))]);
    r.frame(vec![touch(PEN, TouchPhase::Move, pos2(560.0, 430.0))]);
    assert!(r.app.active.is_some());
    r.app.updates = crate::updates::Updates::answered(Some("999.0.0"));
    r.frame(vec![touch(PEN, TouchPhase::Move, pos2(600.0, 440.0))]);
    assert_eq!(told(&r), None);
    r.frame(vec![touch(PEN, TouchPhase::End, pos2(600.0, 440.0))]);
    r.wait(1.0);
    assert!(told(&r).is_some_and(|t| t.contains("999.0.0")));
}

#[test]
fn this_version_and_older_ones_are_not_news() {
    for v in [crate::updates::THIS, "0.9.0"] {
        let mut r = Rig::computer();
        r.app.updates = crate::updates::Updates::answered(Some(v));
        r.wait(1.0);
        assert_eq!((told(&r), r.app.new_version()), (None, None), "{v}");
    }
}

#[test]
fn switched_off_nothing_is_told_of_new_versions() {
    let mut r = Rig::computer();
    r.app.desk.check_updates = false;
    r.app.updates = crate::updates::Updates::answered(Some("999.0.0"));
    r.wait(1.0);
    assert_eq!((told(&r), r.app.new_version()), (None, None));
    assert_eq!(r.app.desk.latest_version, "", "an answer on its way is thrown away");
}

#[test]
fn with_no_connection_it_tries_again_in_an_hour() {
    let mut r = Rig::computer();
    let before = now_ms();
    r.app.updates = crate::updates::Updates::answered(None);
    r.frame(vec![]);
    let checked = r.app.desk.updates_checked;
    assert!(!crate::updates::is_due(checked, before + crate::updates::RETRY - 1));
    assert!(crate::updates::is_due(checked, now_ms() + crate::updates::RETRY));
    assert_eq!(told(&r), None);
}

// ---------------------------------------------------------------- tidying a part; text on the rules

/// How far the first line of the open notebook's first text box is from a rule.
fn text_off_rule(r: &Rig) -> f32 {
    let base = crate::tidy::text_base(&r.app.nb().pages[0].pictures[0]).unwrap();
    (base - crate::tidy::rule_near(base, r.app.nb().pattern).unwrap()).abs()
}

#[test]
fn only_what_is_selected_is_tidied() {
    let mut r = Rig::computer();
    r.a_and_b();
    // Two crooked lines of words, each word a wavy stroke.
    let word = |x: f32, y: f32| Stroke { brush: Brush::Felt, color: PEN_COLORS[0], width: 2.0, points: (0..40).map(|i| InkPoint { x: x + i as f32, y: y + 0.1 * i as f32 + 5.0 * (i as f32 * 0.9).sin(), w: 1.0 }).collect() };
    let nb = r.app.nb_mut();
    nb.pattern = Pattern::Lines;
    nb.pages[0].pictures.clear();
    nb.pages[0].strokes = [200.0, 300.0].iter().flat_map(|&y| (0..4).map(move |k| word(100.0 + 50.0 * k as f32, y + 5.0 * k as f32))).collect();
    let before = r.app.nb().pages[0].clone();
    r.app.selection = Some(Selection { page: 0, strokes: vec![4, 5, 6, 7], pictures: vec![], joined: false });
    assert!(r.app.can_tidy_selection());
    let now = r.t;
    r.app.tidy_selection(now);
    r.wait(1.0);
    let after = r.app.nb().pages[0].clone();
    assert_eq!(after.strokes[..4], before.strokes[..4]);
    assert!((4..8).all(|i| after.strokes[i] != before.strokes[i]));
    assert_eq!(r.app.selection.as_ref().map(|s| s.strokes.len()), Some(4), "still selected");
    r.app.undo_redo(false, now);
    assert_eq!(r.app.nb().pages[0], before);
}

#[test]
fn a_clean_shape_has_nothing_to_tidy() {
    let mut r = Rig::computer();
    r.a_and_b();
    r.app.nb_mut().pages[0].strokes = vec![line()];
    r.app.selection = Some(Selection { page: 0, strokes: vec![0], pictures: vec![], joined: false });
    assert!(!r.app.can_tidy_selection());
}

#[test]
fn typed_text_starts_on_a_rule_and_stays_there_as_a_heading() {
    let mut r = Rig::computer();
    r.a_and_b();
    r.app.nb_mut().pattern = Pattern::Lines;
    r.app.nb_mut().pages[0].pictures.clear();
    for y in [150.0, 163.0, 171.0] {
        r.app.nb_mut().pages[0].pictures.clear();
        r.app.new_text_at(0, pos2(100.0, y));
        assert!(text_off_rule(&r) < 0.1);
        r.app.text_editor.as_mut().unwrap().text = "# Lecture 4\nThe pendulum".into();
        let now = r.t;
        r.app.finish_text(now, false);
        assert!(text_off_rule(&r) < 0.1);
    }
    // On blank paper it stays where it was put.
    r.app.nb_mut().pattern = Pattern::Blank;
    r.app.nb_mut().pages[0].pictures.clear();
    r.app.new_text_at(0, pos2(100.0, 150.0));
    let size = r.app.text_size;
    assert!((r.app.nb().pages[0].pictures[0].y - (150.0 - size * 0.7)).abs() < 1e-3);
}

#[test]
fn typed_text_let_go_near_a_rule_goes_on_it() {
    let mut r = Rig::computer();
    r.a_and_b();
    r.app.nb_mut().pattern = Pattern::Lines;
    let base = |r: &Rig| crate::tidy::text_base(&r.app.nb().pages[0].pictures[0]).unwrap();
    let rule = crate::tidy::rule_near(300.0, Pattern::Lines).unwrap();
    for (off, on_rule) in [(6.0, true), (-6.0, true), (13.0, false)] {
        let was = r.app.nb().pages[0].clone();
        r.app.selection = Some(Selection { page: 0, strokes: vec![], pictures: vec![0], joined: false });
        r.app.active = Some(Active::Move { page: 0, last: Pos2::ZERO, before: was.clone(), start: Pos2::ZERO, at: 0.0, moved: true });
        let d = rule + off - base(&r);
        r.app.nb_mut().pages[0].pictures[0].y += d;
        let now = r.t;
        r.app.finish_active(now);
        assert_eq!(text_off_rule(&r) < 0.1, on_rule, "{off}");
        r.app.undo_redo(false, now);
        assert_eq!(r.app.nb().pages[0], was, "one step to undo");
    }
}
