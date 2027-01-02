//! The window: the app's state, the notebook's pages and the pen on them, saving and syncing.

use crate::ink::*;
use crate::model::*;
use egui::{Align2, Color32, CornerRadius, FontId, Key, Painter, Pos2, Rect, Sense, Shape, Ui, Vec2, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod case;
mod charts;
#[cfg(test)]
mod frame_tests;
mod colors;
mod home;
mod icons;
mod motion;
mod quick;
mod shelf;
use motion::{icon_button_ex, shown, thickness_row};
mod ink_cache;
mod strip;
mod symbols;
mod tabs;
use tabs::{UndoEntry, UndoStore};
mod template_picker;
mod text_cards;
mod import_ui;
mod guide;
mod theme;
use colors::color_choice;
use theme::*;
mod editing;
use editing::{FingerDown, Grip};
use template_picker::PickerMode;
use crate::resting::RESTING_HAND_SECS;

/// Gap between pages, in page points.
const PAGE_GAP: f32 = 24.0;
/// Margin around the pages on screen, in pixels.
const VIEW_MARGIN: f32 = 28.0;
/// E-ink: how long the pen stays off the screen before what was written gets a clean refresh.
const EINK_CLEANUP_SECS: f64 = 1.5;
/// E-ink: how far around the pen's path the clean refresh reaches (points).
const EINK_DIRTY_MARGIN: f32 = 40.0;

/// Can this screen refresh a part of itself cleanly (an e-ink tablet that has the call)?
fn eink_can_refresh_area() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android_eink::can_refresh_area()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}
/// How often to look for changes made on other devices while the app is open (seconds). Cheap:
/// one small request when nothing changed.
const SYNC_EVERY: f64 = 45.0;
/// Page turn glide time (seconds).
const PAGE_TURN_TIME: f64 = 0.25;
const MAX_UNDO: usize = 200;
/// How long the "pen found" message stays.
const PEN_BANNER_SECS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Hand,
    Pen,
    Highlighter,
    Eraser,
    Lasso,
    /// Typing with the keyboard, right on the page.
    Text,
    Laser,
    Ruler,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EraserMode {
    /// Erase whole strokes.
    Stroke,
    /// Erase only the ink under the eraser.
    Precise,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LassoMode {
    Freehand,
    Rectangle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LaserMode {
    Dot,
    Trail,
}

/// A sketch that just became a clean shape: drawn morphing from `from` to `to` for a moment.
struct Snap {
    from: Vec<Pos2>,
    to: Vec<Pos2>,
    at: f64,
    /// Keeping the pen down pulls the shape into another size or form.
    pull: crate::shapes::Pull,
    kind: crate::shapes::ShapeKind,
    size: Option<Vec2>,
    /// The pen has moved since the shape snapped.
    pulled: bool,
    /// The clean shapes already on the page, and how near (page points) a line's end must come
    /// to one to join it.
    anchors: crate::shapes::Anchors,
    reach: f32,
}

/// How long the pen must stay still, and how long the sketch takes to settle into the shape.
const HOLD_TO_SNAP: f64 = 0.45;
const SNAP_MORPH: f64 = 0.12;
/// How long scribbled-out ink takes to fade away.
const SCRIBBLE_FADE: f64 = 0.2;
/// How long the ink of a page being tidied takes to glide into place.
const TIDY_GLIDE: f64 = 0.25;

/// The smoothed line trails the pen a little: carry it on to where the pen is, so the ink ends
/// right under the pen's tip, not short of it.
fn ink_on_to_pen(stroke: &mut Stroke, last: Pos2, pen: Pos2, w: f32) {
    let gap = (pen - last).length();
    if gap < 0.05 {
        return;
    }
    let steps = (gap / 1.5).ceil().clamp(1.0, 6.0) as usize;
    for k in 1..=steps {
        let q = last.lerp(pen, k as f32 / steps as f32);
        stroke.points.push(InkPoint { x: q.x, y: q.y, w });
    }
}

enum Active {
    /// `still_t`/`still_at`: when and where the pen last moved; holding it still turns the sketch
    /// into a clean shape (`snap`), once per pause (`tried`). `last` is the end of the smoothed
    /// line, `pen` where the pen really is: the ink is always drawn on to the pen.
    Ink { page: usize, stroke: Stroke, last: Pos2, pen: Pos2, last_t: f64, smooth_w: f32, still_t: f64, still_at: Pos2, tried: bool, snap: Option<Box<Snap>> },
    Ruler { page: usize, start: Pos2, end: Pos2 },
    Erase { page: usize, last: Pos2, before: Page },
    /// The pen came down at `at` (screen) with its side button held: lifted there it's a tap (the
    /// quick menu), dragged on it erases all along `path`.
    ButtonDown { page: usize, at: Pos2, path: Vec<Pos2> },
    Lasso { page: usize, start: Pos2, pts: Vec<Pos2> },
    /// Dragging the selection. `start` and `at`: where (page points) and when it was pressed;
    /// `moved`: it went further than a tap does (a tap picks one thing out of the selection).
    Move { page: usize, last: Pos2, before: Page, start: Pos2, at: f64, moved: bool },
    /// Pulling a handle of the selection: the page before, the box the handle belongs to and the
    /// ink and pictures as they were, so the new shape is always worked out from the start.
    /// `start`: where the handle was taken (page points); `turn`: how far it's turned now (the
    /// turning handle).
    Reshape { page: usize, before: Page, grip: Grip, bounds: Rect, strokes: Vec<(usize, Stroke)>, pictures: Vec<(usize, Picture)>, start: Pos2, turn: Option<f32> },
    /// Scrolling with the hand tool. `from`/`at`: where (screen) and when it was pressed; a tap
    /// that doesn't move selects what's there.
    Pan { from: Pos2, at: f64, moved: bool },
}

#[derive(Clone, Default)]
struct Selection {
    page: usize,
    strokes: Vec<usize>,
    pictures: Vec<usize>,
    /// Shapes that meet, picked together with a tap: reshaped where they meet and by their
    /// sides, so they stay joined.
    joined: bool,
}

/// The window "Save as PDF".
struct Exporting {
    opts: crate::pdf::PdfOptions,
    /// One file for each of these.
    notebooks: Vec<String>,
    /// Just this page.
    page: Option<usize>,
    /// The page that was in view.
    current: usize,
}

enum Screen {
    Library,
    Editor,
}

/// The list of PDFs (or spreadsheets) found on the device, to choose one to import.
struct PdfPicker {
    target: crate::pdf_import::Target,
    files: Vec<(PathBuf, std::time::SystemTime)>,
    has_access: bool,
    checked_at: f64,
    /// Android couldn't open its settings page: show how to get there by hand.
    settings_failed: bool,
    /// Spreadsheets instead of PDFs.
    sheets: bool,
}

/// A spreadsheet being read on a background thread: its name, where its pages go, and what
/// comes back (the pages, whether it was cut short, how many sheets).
type SheetJob = (String, crate::pdf_import::Target, std::sync::mpsc::Receiver<Result<(Vec<Page>, bool, usize), String>>);

enum Confirm {
    DeleteFolder(String),
    DeletePage(usize),
    ClearPage(usize),
    DeleteNotebooks(Vec<String>),
}

pub struct PenNotesApp {
    /// The welcome tour, while it's open.
    guide: Option<guide::Guide>,
    /// Android's on-screen keyboard, kept in step with the text box being typed in.
    keyboard: crate::keyboard::Keyboard,
    lib: Library,
    /// What this device remembers: open notebooks, places, the pen case.
    desk: crate::desk::Desk,
    /// The desk as last looked at, and when it last changed (None: saved).
    desk_seen: crate::desk::Desk,
    desk_changed: Option<f64>,
    /// The notebook just opened goes back here once the page area's size is known.
    go_back_to: Option<crate::desk::Place>,
    /// The place it went back to, and the scroll and zoom that gave. While nothing has moved
    /// since, a page area that changes size (Android settles it over the first frames) goes back
    /// to that same place.
    went_back: Option<(crate::desk::Place, Option<(Vec2, f32)>)>,
    /// The pen of the case used last.
    last_pen: usize,
    store: Option<Store>,
    dirty: bool,
    last_change: f64,
    screen: Screen,
    strip: strip::Strip,
    /// The insert menu shows the kinds of chart.
    insert_charts: bool,
    /// The window "Paper for every page".
    paper_open: bool,
    shelf: shelf::Shelf,
    /// Only the flagged pages are shown, in this notebook (its id).
    flagged_only: Option<String>,
    /// Pages side by side right now: two pages only when the screen is wider than tall.
    cols_now: usize,
    /// The page area, pages side by side and filter of the last frame, to keep the place when
    /// one of them changes.
    place: Option<(Rect, usize, bool)>,
    /// Fingers on the screen in "pen only" mode: where and when each one came down (a tap selects,
    /// touching and holding opens the menu, a tap on a page's ribbon flags it).
    finger_down: HashMap<u64, FingerDown>,
    /// The finger moving or reshaping the selection (it doesn't scroll).
    finger_edit: Option<u64>,
    /// Where the page was touched and held with nothing there (page, page points): the Paste /
    /// Select all menu shows there.
    paste_menu: Option<(usize, Pos2)>,
    /// The quick menu, open at this spot of a page (page points).
    quick_menu: Option<(usize, Pos2)>,
    /// The colours for the selection are open instead of its menu; `true` with the whole palette.
    selection_colors: Option<bool>,
    /// Where a shape's end being drawn or dragged has just joined another shape (page, page
    /// points): a ring shows there.
    join_mark: Option<(usize, Pos2)>,
    /// Where the menus next to the selection are on screen (the pen doesn't write there).
    menu_rects: Vec<Rect>,
    /// Which touch drives the pointer (buttons, menus): the pen always can, even with a hand on
    /// the screen. Only Android tells the pen and fingers apart.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    touch_pointer: crate::touch_pointer::TouchPointer,
    /// Two or three fingers tapping together: undo, redo.
    multi_tap: crate::multi_tap::MultiTap,
    /// How much of the window Android's bars cover (pixels), and the window and time that was for.
    #[cfg(target_os = "android")]
    bars: Option<(Vec2, f64, [i32; 4])>,
    /// The pen is erasing with its eraser end or a side button: the tool to go back to after.
    button_eraser: Option<Tool>,
    /// The ink of the pages in view, kept as triangles from one frame to the next.
    ink_cache: ink_cache::InkCache,
    /// When the e-ink screen was last given a clean refresh.
    eink_refreshed: f64,

    tool: Tool,
    pen_brush: Brush,
    pen_color: [u8; 4],
    hl_color: [u8; 4],
    pen_step: usize,
    hl_step: usize,
    eraser_step: usize,
    eraser_mode: EraserMode,
    lasso_mode: LassoMode,
    laser_mode: LaserMode,

    active: Option<Active>,
    last_pointer: Option<Pos2>,
    /// Pen-only mode: the touch id of the pen while it is down, and the fingers on the screen.
    pen_touch: Option<u64>,
    /// When the pen last touched the screen (any frame it was down).
    pen_on_t: f64,
    /// Fingers of a hand resting on the screen while writing: they came down while the pen was
    /// on the screen or just after, or were there when it came down. Until they lift they
    /// neither scroll, zoom nor tap.
    resting: HashSet<u64>,
    /// E-ink: the part of the screen written on since its last clean refresh (points), and
    /// when it last grew.
    ink_dirty: Option<(Rect, f64)>,
    fingers: HashMap<u64, Pos2>,
    pen_hint_shown: bool,
    selection: Option<Selection>,
    /// Ink copied with Copy or Cut (page coordinates), and how many times it was pasted.
    ink_clipboard: Option<(Vec<Stroke>, Vec<Picture>)>,
    paste_count: f32,
    /// The page that ink was copied from (Ctrl/Cmd+V pastes it back there while it's in view).
    clip_page: Option<usize>,
    laser: Vec<(usize, Pos2, f64)>,
    undo: UndoStore,

    /// Vertical position in page points (top of the view).
    scroll_y: f32,
    scroll_x: f32,
    zoom: f32,
    glide: Option<(f32, f32, f64)>,
    fling: f32,
    last_frame_t: f64,

    textures: HashMap<String, egui::TextureHandle>,
    pictures_mem: HashMap<String, egui::ColorImage>,
    toast: Option<(String, f64)>,
    /// Something the person has to know before going on; it stays until they say so.
    notice: Option<String>,
    confirm: Option<Confirm>,
    /// The notebook (its id) getting another name.
    renaming: Option<(String, String)>,
    renaming_folder: Option<(String, String)>,
    updates: crate::updates::Updates,
    sync: Option<crate::sync::Sync>,
    sync_dialog: bool,
    sync_key_edit: (String, String),
    /// The sign-in code already copied (and Google's page opened for), and when to open it.
    sync_code_seen: Option<String>,
    sync_open_at: Option<(f64, String)>,
    /// A key file from Google found in Downloads, and when the folders were last looked at.
    key_file: Option<(PathBuf, String, String)>,
    key_file_checked: f64,
    /// Whether the window had the focus last frame (sync when coming back, and when leaving).
    was_focused: bool,
    /// Something changed since the last sync started.
    sync_dirty: bool,
    last_sync_try: f64,
    exporting: Option<Exporting>,
    /// The export sheet's "File name".
    export_name: String,
    /// The last PDF saved, so it can be opened again from the notebook's menu.
    last_pdf: Option<PathBuf>,
    open_after_export: bool,

    /// A PDF being imported, and the list of PDFs to pick from (Android and other systems
    /// without the Mac's "Open" window).
    pdf_job: Option<crate::pdf_import::Job>,
    pdf_picker: Option<PdfPicker>,
    sheet_job: Option<SheetJob>,
    /// The page area of the last frame (for finishing a drag).
    last_view: Rect,
    /// Imported PDF pages with their brightness inverted, for dark mode.
    textures_dark: HashMap<String, egui::TextureHandle>,
    /// When each texture was last drawn (frame number), to free the ones not in view.
    tex_used: HashMap<String, u64>,
    frame_no: u64,

    /// Charts worked out for drawing (by settings and size).
    diagram_cache: HashMap<u64, Arc<crate::diagram::Drawing>>,
    /// Page templates, drawn once.
    template_cache: HashMap<crate::templates::Template, Arc<crate::diagram::Drawing>>,
    chart_editor: Option<charts::ChartEditor>,
    /// "My symbols" list shown next to the page.
    symbols_open: bool,
    /// The Settings window (from the shelf, or the notebook's menu).
    settings_open: bool,
    symbol_pad: Option<symbols::SymbolPad>,
    symbol_prompt: Option<symbols::SymbolPrompt>,
    /// Choosing a page layout (new notebook, added pages, one page).
    template_picker: Option<template_picker::TemplatePicker>,
    /// Typing in a text box, and the size new text boxes get.
    text_editor: Option<text_cards::TextEditor>,
    text_size: f32,
    /// Where the text being typed and its bar are on screen (the pen doesn't write there).
    text_rects: Vec<Rect>,
    /// "Import notes": choosing files from other apps.
    import_dialog: Option<import_ui::ImportDialog>,
    /// An import being read in the background.
    import_run: Option<import_ui::ImportRun>,
    /// What an import made and what it left out.
    import_report: Option<import_ui::ImportReport>,
    /// Where the symbols list is on screen (the pen doesn't write there).
    symbols_rect: Option<Rect>,
    /// The colour palette popover, while open (the pen must not draw under it).
    /// How high the bar over the text being typed was, and whether its palette is open.
    text_bar_h: f32,
    text_palette: bool,
    case: case::Case,
    hold: crate::hold::Hold,
    edge_touches: crate::resting::EdgeTouches,
    /// Picked while the pen was down: it counts from the next stroke.
    next_pick: Option<crate::desk::Picked>,
    /// Ink just scribbled out, fading away (page, strokes, when).
    fades: Vec<(usize, Vec<Stroke>, f64)>,
    /// Pages written on (notebook id, page) since they were last tidied or left.
    edited: Vec<(String, usize)>,
    /// A page just tidied: its ink glides from where it was (notebook id, page, before, when).
    tidy_anim: Option<(String, usize, Page, f64)>,
    /// Which screen was shown last frame (true: a notebook).
    screen_was: Option<bool>,
    /// Screenshot test: a pretend pen is still pressed down.
    test_holding: bool,
    /// The page before the selection was recoloured, until the pointer lets go (one undo step).
    color_before: Option<(usize, Page)>,
    /// The symbol just inserted (page, box, where the row of symbols started), so the next one
    /// goes after it.
    last_symbol: Option<(usize, Rect, f32)>,
    /// Last lasso press (time, place), to notice a double tap on a chart.
    last_press: (f64, Pos2),

    screenshot: Option<PathBuf>,
    frames: u32,
    shot_done: Arc<AtomicBool>,
}

impl PenNotesApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        let store = if screenshot.is_some() { None } else { default_data_dir().map(Store::new) };
        let mut desk = store.as_ref().and_then(|s| s.load_desk()).unwrap_or_default();
        let (lib, notice) = match &store {
            Some(s) => open_library(s, &mut desk),
            None => (Library::sample(), None),
        };
        // Nothing remembered: the first start of this version, or a file that can't be read.
        let first_start = desk.current.is_none() && desk.places.is_empty();
        let mut app = Self {
            guide: None,
            keyboard: Default::default(),
            lib,
            desk_seen: desk.clone(),
            desk,
            desk_changed: None,
            go_back_to: None,
            went_back: None,
            last_pen: 0,
            store,
            dirty: false,
            last_change: 0.0,
            screen: Screen::Editor,
            strip: Default::default(),
            insert_charts: false,
            paper_open: false,
            shelf: Default::default(),
            flagged_only: None,
            cols_now: 0,
            place: None,
            finger_down: HashMap::new(),
            finger_edit: None,
            paste_menu: None,
            quick_menu: None,
            selection_colors: None,
            join_mark: None,
            menu_rects: Vec::new(),
            touch_pointer: Default::default(),
            multi_tap: Default::default(),
            #[cfg(target_os = "android")]
            bars: None,
            button_eraser: None,
            ink_cache: Default::default(),
            eink_refreshed: f64::MIN,
            tool: Tool::Pen,
            pen_brush: Brush::Felt,
            pen_color: PEN_COLORS[0],
            hl_color: HIGHLIGHTER_COLORS[0],
            pen_step: DEFAULT_THICKNESS_STEP,
            hl_step: DEFAULT_THICKNESS_STEP,
            eraser_step: DEFAULT_THICKNESS_STEP,
            eraser_mode: EraserMode::Precise,
            lasso_mode: LassoMode::Freehand,
            laser_mode: LaserMode::Trail,
            active: None,
            last_pointer: None,
            pen_touch: None,
            pen_on_t: f64::MIN,
            resting: HashSet::new(),
            ink_dirty: None,
            fingers: HashMap::new(),
            pen_hint_shown: false,
            selection: None,
            ink_clipboard: None,
            paste_count: 0.0,
            clip_page: None,
            laser: Vec::new(),
            undo: Default::default(),
            scroll_y: 0.0,
            scroll_x: 0.0,
            zoom: 1.0,
            glide: None,
            fling: 0.0,
            last_frame_t: 0.0,
            textures: HashMap::new(),
            pictures_mem: HashMap::new(),
            toast: None,
            notice,
            confirm: None,
            renaming: None,
            renaming_folder: None,
            updates: Default::default(),
            sync: None,
            sync_dialog: false,
            sync_key_edit: (String::new(), String::new()),
            sync_code_seen: None,
            sync_open_at: None,
            key_file: None,
            key_file_checked: -100.0,
            was_focused: true,
            sync_dirty: false,
            last_sync_try: -1000.0,
            exporting: None,
            export_name: String::new(),
            last_pdf: None,
            open_after_export: true,
            pdf_job: None,
            pdf_picker: None,
            sheet_job: None,
            last_view: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            textures_dark: HashMap::new(),
            tex_used: HashMap::new(),
            frame_no: 0,
            diagram_cache: HashMap::new(),
            template_cache: HashMap::new(),
            chart_editor: None,
            symbols_open: false,
            settings_open: false,
            symbol_pad: None,
            symbol_prompt: None,
            template_picker: None,
            text_editor: None,
            text_size: TextCard::default_size(),
            text_rects: Vec::new(),
            import_dialog: None,
            import_run: None,
            import_report: None,
            symbols_rect: None,
            text_bar_h: 48.0,
            text_palette: false,
            case: Default::default(),
            hold: Default::default(),
            edge_touches: Default::default(),
            next_pick: None,
            test_holding: false,
            fades: Vec::new(),
            edited: Vec::new(),
            tidy_anim: None,
            screen_was: None,
            color_before: None,
            last_symbol: None,
            last_press: (-10.0, Pos2::ZERO),
            screenshot,
            frames: 0,
            shot_done: Arc::new(AtomicBool::new(false)),
        };
        if app.lib.notebooks.is_empty() {
            app.lib.notebooks.push(Notebook::new("Quick notes"));
        }
        app.lib.current = app.lib.current.min(app.lib.notebooks.len() - 1);
        // The current tab, where it was left; the shelf, if its notebook is gone.
        app.desk.prune(&app.lib.notebooks.iter().map(|n| n.id.clone()).collect());
        if first_start {
            let id = app.nb().id.clone();
            app.desk.open_tab(&id);
            app.desk_seen.current = None;
        }
        match app.desk_seen.current.clone().or(app.desk.current.clone()).and_then(|id| app.lib.notebooks.iter().position(|n| n.id == id)) {
            Some(i) => {
                app.lib.current = i;
                app.go_back_to = app.desk.places.get(&app.nb().id).copied();
            }
            None => app.screen = Screen::Library,
        }
        // The pens as they were left.
        let picked = app.desk.picked;
        app.pick_tool(Tool::Pen);
        app.pick(picked);
        if app.screenshot.is_some() {
            // A sample picture so the screenshot shows dropped pictures too.
            let img = sample_picture();
            app.pictures_mem.insert("sample".into(), img);
            app.lib.notebooks[0].pages[1].pictures.push(Picture { id: "sample".into(), x: 330.0, y: 600.0, w: 200.0, h: 150.0, diagram: None, text: None, table: None });
        }
        // Screenshot test: import a PDF after page 1 of the first notebook.
        if app.screenshot.is_some() {
            if let Ok(path) = std::env::var("PEN_NOTES_PDF") {
                if let Ok(bytes) = std::fs::read(&path) {
                    let target = crate::pdf_import::Target::Insert { notebook: app.lib.notebooks[0].id.clone(), after: 0 };
                    app.pdf_job = Some(crate::pdf_import::Job::start("test".into(), bytes, target));
                }
            }
        }
        // Screenshot test: the Settings window over the shelf.
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_SETTINGS").is_ok() {
            app.settings_open = true;
        }
        // Screenshot test: a notebook with every kind of chart, some symbols, an editor open.
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_CHARTS").is_ok() {
            use crate::diagram::{Diagram, Kind};
            let mut nb = Notebook::new("Charts");
            nb.pattern = Pattern::Grid;
            nb.pages = vec![Page::default(), Page::default()];
            let chart = |k: Kind, x: f32, y: f32, w: f32, h: f32| Picture { id: new_id(), x, y, w, h, diagram: Some(Box::new(Diagram::new(k))), text: None, table: None };
            nb.pages[0].pictures = vec![
                chart(Kind::Function, 20.0, 20.0, 270.0, 210.0),
                chart(Kind::PoleZero, 305.0, 20.0, 270.0, 210.0),
                chart(Kind::Bode, 20.0, 250.0, 555.0, 330.0),
                chart(Kind::RootLocus, 20.0, 600.0, 270.0, 220.0),
                chart(Kind::Step, 305.0, 600.0, 270.0, 220.0),
            ];
            let mut two = Diagram::new(Kind::Function);
            two.curves.push(crate::diagram::Curve { expr: "exp(-0.3x) cos(2x)".into(), color: crate::diagram::RED });
            if let Some(d) = nb.pages[0].pictures[0].diagram.as_mut() {
                **d = two;
            }
            let mut ph = Diagram::new(Kind::Phase);
            ph.nullclines = true;
            nb.pages[1].pictures = vec![Picture { id: new_id(), x: 20.0, y: 20.0, w: 555.0, h: 380.0, diagram: Some(Box::new(ph)), text: None, table: None }, chart(Kind::Nyquist, 20.0, 420.0, 290.0, 260.0)];
            app.lib.notebooks.insert(0, nb);
            app.lib.current = 0;
            // Two symbols drawn as ink: Σ and a little integral sign.
            let line = |pts: &[(f32, f32)]| Stroke { brush: Brush::Felt, color: PEN_COLORS[0], width: 1.6, points: pts.iter().map(|&(x, y)| InkPoint { x, y, w: 1.0 }).collect() };
            let sigma = vec![line(&[(20.0, 4.0), (20.0, 0.0), (0.0, 0.0), (11.0, 13.0), (0.0, 26.0), (20.0, 26.0), (20.0, 22.0)])];
            let integral: Vec<(f32, f32)> = (0..=30).map(|i| {
                let t = i as f32 / 30.0;
                (6.0 + 3.0 * (t * 3.14).sin() * if t < 0.5 { 1.0 } else { -1.0 } + (t - 0.5) * 6.0, t * 34.0)
            }).collect();
            app.lib.symbols = vec![Symbol::from_strokes("Sigma", &sigma).unwrap(), Symbol::from_strokes("Integral", &[line(&integral)]).unwrap()];
            if std::env::var("PEN_NOTES_TEST_SYMBOLS").is_ok() {
                app.symbols_open = true;
                app.pen_color = PEN_COLORS[2];
                app.insert_symbol(0, 0.0);
                app.insert_symbol(1, 0.0);
                app.insert_symbol(0, 0.0);
            }
            match std::env::var("PEN_NOTES_TEST_EDITOR").as_deref() {
                Ok("phase") => {
                    app.lib.layout = Layout::OnePage;
                    app.scroll_y = PAGE_H + PAGE_GAP;
                    app.open_chart_editor(1, 0);
                }
                Ok("bode") => app.open_chart_editor(0, 2),
                _ => {}
            }
        }
        // Screenshot test: rough sketches next to the shapes they snap to, faded colours, the palette.
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_INK").is_ok() {
            let mut nb = Notebook::new("Shapes and colours");
            nb.pattern = Pattern::Dots;
            nb.pages = vec![Page::default()];
            let mut seed = 7u32;
            let mut jit = move || {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                ((seed >> 16) & 0x7fff) as f32 / 32767.0 - 0.5
            };
            let mut wob = |pts: Vec<Pos2>, a: f32| -> Vec<Pos2> { pts.into_iter().map(|p| p + vec2(jit() * a, jit() * a)).collect() };
            let poly = |c: &[(f32, f32)], per: usize| -> Vec<Pos2> {
                let mut v = Vec::new();
                for i in 0..c.len() - 1 {
                    for k in 0..per {
                        let t = k as f32 / per as f32;
                        v.push(pos2(c[i].0 + (c[i + 1].0 - c[i].0) * t, c[i].1 + (c[i + 1].1 - c[i].1) * t));
                    }
                }
                v.push(pos2(c[c.len() - 1].0, c[c.len() - 1].1));
                v
            };
            let circle: Vec<Pos2> = (0..=60).map(|i| {
                let a = i as f32 / 60.0 * 6.4;
                pos2(110.0 + 55.0 * a.cos(), 120.0 + 48.0 * a.sin())
            }).collect();
            let sketches = vec![
                wob(circle, 4.0),
                wob(poly(&[(40.0, 240.0), (180.0, 236.0), (184.0, 330.0), (42.0, 334.0), (40.0, 246.0)], 14), 3.0),
                wob(poly(&[(110.0, 380.0), (185.0, 500.0), (35.0, 498.0), (108.0, 386.0)], 16), 3.0),
                wob(poly(&[(40.0, 560.0), (190.0, 568.0)], 30), 2.5),
            ];
            let colors = [colors::hsl(215.0, 0.78, 0.5), colors::hsl(0.0, 0.78, 0.5), colors::hsl(138.0, 0.78, 0.5), colors::hsl(265.0, 0.78, 0.5)];
            for (pts, c) in sketches.iter().zip(colors) {
                let mk = |pts: &[Pos2], color: [u8; 4]| Stroke { brush: Brush::Felt, color, width: 2.4, points: pts.iter().map(|p| InkPoint { x: p.x, y: p.y, w: 1.0 }).collect() };
                nb.pages[0].strokes.push(mk(pts, [c[0], c[1], c[2], 0x70]));
                if let Some((_, shape)) = crate::shapes::recognize(pts) {
                    let moved: Vec<Pos2> = shape.iter().map(|p| *p + vec2(260.0, 0.0)).collect();
                    nb.pages[0].strokes.push(mk(&moved, [c[0], c[1], c[2], 0xFF]));
                }
            }
            // Pale and faded ink.
            for (i, (h, a)) in [(52.0, 0xFF), (330.0, 0xB0), (172.0, 0x80), (22.0, 0x50)].into_iter().enumerate() {
                let c = colors::hsl(h, 0.7, 0.8);
                let y = 640.0 + i as f32 * 36.0;
                let pts: Vec<InkPoint> = (0..=40).map(|k| InkPoint { x: 40.0 + k as f32 * 12.0, y: y + 8.0 * (k as f32 * 0.5).sin(), w: 1.0 }).collect();
                nb.pages[0].strokes.push(Stroke { brush: Brush::Fountain, color: [c[0], c[1], c[2], a], width: 5.0, points: pts });
            }
            app.lib.notebooks.insert(0, nb);
            app.lib.current = 0;
            app.lib.recent_colors = vec![[0xF4, 0xA6, 0xB8, 0xFF], [0x7C, 0xC4, 0xFF, 0x80], [0x2E, 0x9E, 0x4F, 0xFF]];
            app.pen_color = [0x2D, 0x6C, 0xDF, 0xB0];
            if std::env::var("PEN_NOTES_TEST_INK").as_deref() == Ok("palette") {
                app.open_card(case::Card::Slot(0));
                app.case.palette = true;
            }
        }
        // Screenshot test: the case for a left-handed person, a card open, arranging the case.
        if app.screenshot.is_some() {
            app.desk.left_handed = std::env::var("PEN_NOTES_HAND").as_deref() == Ok("left");
            match std::env::var("PEN_NOTES_TEST_CARD").as_deref() {
                Ok("more") => app.open_card(case::Card::More),
                Ok("arrange") => app.case.arranging = true,
                Ok("quick") => app.quick_menu = Some((0, pos2(300.0, 330.0))),
                Ok("colour") => {
                    app.select_all(0);
                    app.selection_colors = Some(true);
                }
                Ok("page") => {
                    app.strip.menu_at = Some((Align2::RIGHT_TOP, pos2(1220.0, 120.0)));
                    app.open_card(case::Card::Page(0));
                }
                Ok("pages") => app.show_all_pages(),
                Ok(n) => {
                    let i = n.parse().unwrap_or(0);
                    app.pick(crate::desk::Picked::Slot(i));
                    app.open_card(case::Card::Slot(i));
                }
                Err(_) => {}
            }
        }
        // Screenshot test: a long notebook, and several open ones.
        if let Some(n) = std::env::var("PEN_NOTES_TEST_PAGES").ok().and_then(|n| n.parse().ok()).filter(|_| app.screenshot.is_some()) {
            let nb = app.nb_mut();
            while nb.pages.len() < n {
                nb.pages.push(Page { flagged: nb.pages.len() % 7 == 3, ..Default::default() });
            }
        }
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_TABS").is_ok() {
            for name in ["Physics", "Linear algebra and geometry", "To do", "Electronics lab", "Notes from the course on control"] {
                let nb = Notebook::new(name);
                app.desk.open_tab(&nb.id);
                app.lib.notebooks.push(nb);
            }
        }
        // Screenshot test: draw with a pretend pen (see `test_pen`).
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_PEN").is_ok() {
            let mut nb = Notebook::new("Pen test");
            nb.pattern = if matches!(std::env::var("PEN_NOTES_TEST_PEN").as_deref(), Ok("tidy" | "tidy-part" | "math")) { Pattern::Lines } else { Pattern::Dots };
            nb.pages = vec![Page::default(), Page::default()];
            app.lib.notebooks.insert(0, nb);
            app.lib.current = 0;
            app.tool = Tool::Pen;
        }
        // Screenshot test: a notebook of ready-made layouts, or the layout picker open.
        if app.screenshot.is_some() {
            if let Ok(mode) = std::env::var("PEN_NOTES_TEST_TEMPLATES") {
                use crate::templates::{Kind, Template};
                let mut nb = Notebook::new("Templates");
                let day = crate::templates::days(2026, 11, 26);
                let kinds = [(Kind::Cornell, 0), (Kind::Weekly, 1), (Kind::Todo, 2), (Kind::Daily, 4), (Kind::Meeting, 5), (Kind::Music, 0)];
                nb.pages = kinds
                    .iter()
                    .map(|&(kind, tint)| {
                        let date = kind.step().map(|_| crate::templates::align(kind, day));
                        Page { template: Some(Template { kind, tint, date }), ..Default::default() }
                    })
                    .collect();
                app.lib.notebooks.insert(0, nb);
                app.lib.current = 0;
                app.lib.layout = Layout::TwoPages;
                match mode.as_str() {
                    "picker" => app.open_template_picker(PickerMode::NewNotebook { folder: None }),
                    "page" => app.open_template_picker(PickerMode::ChangePage { page: 1 }),
                    _ => {}
                }
            }
        }
        // Screenshot test: the import window, or importing these files (separated by ":").
        if app.screenshot.is_some() {
            match std::env::var("PEN_NOTES_TEST_IMPORT").as_deref() {
                Ok("dialog") => app.open_import_dialog(),
                Ok(list) if !list.is_empty() => {
                    let paths = list.split(':').map(PathBuf::from).collect();
                    app.start_import(paths, None, 0.0);
                }
                _ => {}
            }
        }
        // Screenshot test: six pages, the second and fifth flagged ("only": just those shown).
        if app.screenshot.is_some() {
            if let Ok(mode) = std::env::var("PEN_NOTES_TEST_FLAGS") {
                let nb = &mut app.lib.notebooks[app.lib.current];
                while nb.pages.len() < 6 {
                    let k = nb.pages.len() % 3;
                    let copy = nb.pages[k].clone();
                    nb.pages.push(copy);
                }
                nb.pages[1].flagged = true;
                nb.pages[4].flagged = true;
                if mode == "only" {
                    app.flagged_only = Some(nb.id.clone());
                }
            }
        }
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_THEME").as_deref() == Ok("light") {
            app.lib.dark_mode = false;
        }
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_SCREEN").as_deref() == Ok("library") {
            app.screen = Screen::Library;
        }
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_NOTICE").is_ok() {
            app.notice = Some(unreadable_notice(Path::new("/home/someone/.local/share/Pen Notes/library-unreadable.json")));
        }
        // Screenshot test: a newer version is out.
        if let Some(v) = std::env::var("PEN_NOTES_TEST_UPDATE").ok().filter(|_| app.screenshot.is_some()) {
            app.desk.latest_version = v;
        }
        if let Some(what) = std::env::var("PEN_NOTES_TEST_SHELF").ok().filter(|_| app.screenshot.is_some()) {
            app.test_shelf(&what);
        }
        if app.screenshot.is_none() {
            app.sync = app.store.as_ref().map(|s| crate::sync::Sync::load(&s.dir));
        } else if std::env::var("PEN_NOTES_TEST_SYNC").is_ok() {
            // Screenshot test: the Google Drive window, with no key yet.
            let dir = std::env::temp_dir().join("pen-notes-sync-test");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::remove_file(dir.join("sync.json"));
            app.sync = Some(crate::sync::Sync::load(&dir));
            app.sync_dialog = true;
        }
        // The first time the app opens (on this device), the tour; what's new of it after an update.
        if app.store.is_some() {
            app.show_guide(guide::cards_for(app.lib.guide_done, app.desk.tour_seen), 0.0);
        }
        // Screenshot test: the e-ink look.
        if app.screenshot.is_some() && std::env::var("PEN_NOTES_TEST_EINK").is_ok() {
            app.lib.eink = true;
        }
        if app.screenshot.is_some() {
            // (The tests above put their own notebook first.)
            let id = app.nb().id.clone();
            app.desk.open_tab(&id);
        }
        // An e-ink tablet: no animations, crisp ink, and the screen redrawn only when something
        // changes. Looked at once; Settings turns it on or off.
        #[cfg(target_os = "android")]
        if !app.lib.eink_auto_done {
            app.lib.eink_auto_done = true;
            if crate::android_eink::is_eink() {
                app.lib.eink = true;
                app.show_toast_for("E-ink screen: animations off, crisp ink (Settings)", 0.0, 5.0);
            }
            app.touch_local(0.0);
        }
        crate::ink::set_eink(app.lib.eink);
        setup_fonts(&cc.egui_ctx);
        app.apply_look(&cc.egui_ctx);
        #[cfg(target_os = "android")]
        cc.egui_ctx.options_mut(|o| o.input_options.max_click_dist = crate::touch_pointer::TAP_SLOP);
        app
    }

    fn nb(&self) -> &Notebook {
        &self.lib.notebooks[self.lib.current]
    }
    fn nb_mut(&mut self) -> &mut Notebook {
        let i = self.lib.current;
        &mut self.lib.notebooks[i]
    }
    /// The open notebook's content changed: save it and sync it.
    fn touch(&mut self, now: f64) {
        self.dirty = true;
        self.last_change = now;
        self.sync_dirty = true;
        let ms = now_ms();
        if let Some(nb) = self.lib.notebooks.get_mut(self.lib.current) {
            nb.modified = ms;
        }
    }
    /// Only this device's settings changed (view, dark mode, which notebook is open).
    fn touch_local(&mut self, now: f64) {
        self.dirty = true;
        self.last_change = now;
    }
    fn push_undo(&mut self, page: usize, before: Page) {
        self.push_undo_pages(vec![(page, before)]);
    }
    fn push_undo_pages(&mut self, pages: Vec<(usize, Page)>) {
        let id = self.nb().id.clone();
        for (page, _) in &pages {
            if !self.edited.iter().any(|(n, p)| *n == id && p == page) {
                self.edited.push((id.clone(), *page));
            }
        }
        self.undo.push(UndoEntry { notebook: id, pages });
    }
    /// Undoes (or redoes) the last change to the notebook in use.
    fn undo_redo(&mut self, redo: bool, now: f64) {
        let id = self.nb().id.clone();
        let Some(e) = self.undo.take(&id, redo) else { return };
        if e.pages.iter().any(|(p, _)| *p >= self.nb().pages.len()) {
            return;
        }
        let mut back_pages = Vec::new();
        for (page, mut before) in e.pages {
            let current = &mut self.nb_mut().pages[page];
            // Flags are not part of the writing: undo leaves them as they are.
            before.flagged = current.flagged;
            back_pages.push((page, std::mem::replace(current, before)));
        }
        self.undo.put_back(UndoEntry { notebook: id, pages: back_pages }, !redo);
        self.selection = None;
        self.touch(now);
    }

    /// Pages side by side: "Two pages" shows two only while the screen is wider than tall (on a
    /// tablet held upright, one page fills the width instead of two small ones).
    fn wanted_cols(&self, screen: Rect) -> usize {
        match self.lib.layout {
            Layout::OnePage => 1,
            Layout::TwoPages if screen.width() >= screen.height() => 2,
            Layout::TwoPages => 1,
        }
    }
    fn cols(&self) -> usize {
        match (self.cols_now, self.lib.layout) {
            (0, Layout::OnePage) => 1,
            (0, Layout::TwoPages) => 2,
            (c, _) => c,
        }
    }
    /// Only the flagged pages are shown (the filter is on for this notebook and some page is flagged).
    fn filtering(&self) -> bool {
        self.flagged_only.as_deref() == Some(self.nb().id.as_str()) && self.nb().pages.iter().any(|p| p.flagged)
    }
    /// Where `page` is among the pages shown (None: hidden by the filter).
    fn slot_of(&self, page: usize) -> Option<usize> {
        let pages = &self.nb().pages;
        if !self.filtering() {
            return (page < pages.len()).then_some(page);
        }
        pages.get(page)?.flagged.then(|| pages[..page].iter().filter(|p| p.flagged).count())
    }
    /// The page shown at `slot`.
    fn page_in_slot(&self, slot: usize) -> Option<usize> {
        if !self.filtering() {
            return (slot < self.nb().pages.len()).then_some(slot);
        }
        self.nb().pages.iter().enumerate().filter(|(_, p)| p.flagged).nth(slot).map(|(i, _)| i)
    }
    /// How many pages are shown.
    fn slot_count(&self) -> usize {
        if self.filtering() { self.nb().pages.iter().filter(|p| p.flagged).count() } else { self.nb().pages.len() }
    }
    /// The page `rows` rows of pages after (or before) `page`, among the pages shown.
    fn page_rows_away(&self, page: usize, rows: isize) -> usize {
        let slot = self.slot_of(page).unwrap_or(0) as isize;
        let last = self.slot_count().saturating_sub(1) as isize;
        let to = (slot + rows * self.cols() as isize).clamp(0, last.max(0)) as usize;
        self.page_in_slot(to).unwrap_or(page)
    }
    fn rows(&self) -> usize {
        self.slot_count().div_ceil(self.cols())
    }
    fn stride(&self) -> f32 {
        PAGE_H + PAGE_GAP
    }
    fn scale_for(&self, view: Rect) -> f32 {
        scale_of(self.cols(), view, self.zoom)
    }
    fn max_scroll(&self) -> f32 {
        ((self.rows() as f32 - 1.0) * self.stride()).max(0.0) + PAGE_H * 0.5
    }
    fn page_xf(&self, view: Rect, page: usize) -> Xf {
        match self.slot_of(page) {
            Some(slot) => page_xf_free(self.cols(), self.scroll_y, self.scroll_x, self.zoom, view, slot),
            // Hidden by the filter: far away, so it is neither drawn nor touched.
            None => Xf { origin: pos2(-1.0e7, -1.0e7), scale: self.scale_for(view) },
        }
    }
    /// Page shown in the middle of the view.
    fn current_page(&self, view: Rect) -> usize {
        let scale = self.scale_for(view);
        let mid = self.scroll_y + (view.height() * 0.5 - VIEW_MARGIN) / scale;
        let row = (mid / self.stride()).floor().max(0.0) as usize;
        let slot = row.min(self.rows().saturating_sub(1)) * self.cols();
        self.page_in_slot(slot).unwrap_or(0)
    }
    fn page_at(&self, view: Rect, p: Pos2) -> Option<usize> {
        (0..self.nb().pages.len()).find(|&i| self.page_xf(view, i).page_rect().contains(p))
    }
    fn go_to_page(&mut self, page: usize, now: f64) {
        if self.slot_of(page).is_none() {
            // A page the filter hides: show all the pages again, and glide to it from here.
            self.flagged_only = None;
            self.place = self.place.map(|(v, c, _)| (v, c, false));
        }
        let row = self.slot_of(page).unwrap_or(page) / self.cols();
        let target = (row as f32 * self.stride()).clamp(0.0, self.max_scroll());
        self.glide = Some((self.scroll_y, target, now));
        self.fling = 0.0;
    }
    /// The page whose bookmark ribbon is at `p` (screen), big enough to tap with a finger.
    fn ribbon_at(&self, view: Rect, p: Pos2) -> Option<usize> {
        (0..self.nb().pages.len()).find(|&i| {
            let r = self.page_xf(view, i).rect_to_screen(ribbon_rect());
            let grow = vec2(((44.0 - r.width()) * 0.5).max(4.0), ((52.0 - r.height()) * 0.5).max(4.0));
            r.intersects(view) && r.expand2(grow).contains(p)
        })
    }

    /// Flags or unflags a page. Not an undo step: like a bookmark, it isn't part of the writing.
    fn toggle_flag(&mut self, page: usize, now: f64) {
        let was_filtering = self.filtering();
        let Some(pg) = self.nb_mut().pages.get_mut(page) else { return };
        pg.flagged = !pg.flagged;
        let on = pg.flagged;
        self.touch(now);
        if was_filtering && !self.filtering() {
            // The last flagged page: all pages are shown again, from this one.
            self.flagged_only = None;
            self.place = self.place.map(|(v, c, _)| (v, c, false));
            self.scroll_y = (page / self.cols()) as f32 * self.stride();
            self.glide = None;
        }
        let text = if on { format!("Page {} flagged", page + 1) } else { format!("Page {}: flag removed", page + 1) };
        self.show_toast_for(text, now, 1.4);
    }

    /// Shows only the flagged pages, or all of them again.
    fn set_flagged_only(&mut self, on: bool, now: f64) {
        if on && !self.nb().pages.iter().any(|p| p.flagged) {
            self.show_toast_for("No flagged pages yet: tap the ribbon at the top of a page to flag it", now, 2.6);
            return;
        }
        self.flagged_only = on.then(|| self.nb().id.clone());
        self.selection = None;
        // `canvas_input` keeps the place (or goes to the next flagged page).
    }

    /// The view's size or the number of pages side by side changed (the screen turned, the
    /// window was resized, a filter was set): the spot in the middle of the view (on the page
    /// the top bar names) stays in the middle, whatever the new size of the pages. When only the
    /// height changed, what was at the top stays at the top instead. While a text box is being
    /// typed in, the box stays in view, high enough for the on-screen keyboard not to cover it.
    fn keep_place(&mut self, old_view: Rect, old_cols: usize, old_filtering: bool, view: Rect) {
        let cols = self.cols();
        let same_width = (old_view.width() - view.width()).abs() < 0.5 && old_cols == cols;
        // How far down the view the spot is kept.
        let mut fy = if same_width { 0.0 } else { 0.5 };
        let (old_slot, mut within) = spot_at(old_cols, old_view, self.zoom, vec2(self.scroll_x, self.scroll_y), fy);
        let n = self.nb().pages.len();
        let page = if old_filtering {
            self.nb().pages.iter().enumerate().filter(|(_, p)| p.flagged).nth(old_slot).map(|(i, _)| i)
        } else {
            Some(old_slot.min(n.saturating_sub(1)))
        };
        let Some(mut page) = page.filter(|&p| p < n) else { return };
        let typing = self.text_editor.as_ref().and_then(|ed| Some((ed.page, self.nb().pages.get(ed.page)?.pictures.get(ed.pic)?.rect())));
        if let Some((p, r)) = typing.filter(|&(p, _)| self.slot_of(p).is_some()) {
            (page, within, fy) = (p, pos2(r.center().x, r.top()), 0.2);
        }
        // Hidden now (only flagged pages are shown): the next page shown, from its top.
        let shown = (page..n).find(|&i| self.slot_of(i).is_some()).or_else(|| (0..page).rev().find(|&i| self.slot_of(i).is_some()));
        let Some(to) = shown else { return };
        let slot = self.slot_of(to).unwrap_or(0);
        if to != page {
            self.scroll_y = (slot / cols) as f32 * self.stride();
        } else {
            // (The clamping in `canvas_input` keeps the pages in view.)
            let scroll = scroll_to_spot(cols, view, self.zoom, slot, within, fy);
            self.scroll_y = scroll.y.clamp(self.scroll_y.min(0.0), self.max_scroll().max(0.0));
            self.scroll_x = scroll.x;
        }
        self.glide = None;
        self.fling = 0.0;
    }

    fn save_if_needed(&mut self, now: f64, force: bool) {
        if self.dirty && (force || now - self.last_change > 1.0) {
            if let Some(store) = &self.store {
                store.save(&self.lib);
            }
            self.dirty = false;
        }
    }

    fn texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        self.tex_used.insert(id.to_owned(), self.frame_no);
        if let Some(t) = self.textures.get(id) {
            return Some(t.clone());
        }
        let img = if let Some(img) = self.pictures_mem.get(id) {
            img.clone()
        } else {
            let path = self.store.as_ref()?.picture_path(id);
            let bytes = std::fs::read(path).ok()?;
            decode_png(&bytes)?
        };
        let tex = ctx.load_texture(format!("pic-{id}"), img, egui::TextureOptions::LINEAR);
        self.textures.insert(id.to_owned(), tex.clone());
        Some(tex)
    }

    /// An imported PDF page as shown: as it is, or with its brightness inverted in dark mode so it
    /// matches the dark pages and light ink.
    fn background_texture(&mut self, ctx: &egui::Context, id: &str, dark: bool) -> Option<egui::TextureHandle> {
        if !dark {
            return self.texture(ctx, id);
        }
        let key = format!("{id}#dark");
        self.tex_used.insert(key.clone(), self.frame_no);
        if let Some(t) = self.textures_dark.get(&key) {
            return Some(t.clone());
        }
        let mut img = if let Some(img) = self.pictures_mem.get(id) {
            img.clone()
        } else {
            decode_png(&std::fs::read(self.store.as_ref()?.picture_path(id)).ok()?)?
        };
        for c in img.pixels.iter_mut() {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            *c = display_color([r, g, b, a], true);
        }
        let tex = ctx.load_texture(format!("pic-{key}"), img, egui::TextureOptions::LINEAR);
        self.textures_dark.insert(key, tex.clone());
        Some(tex)
    }

    /// Let go of picture textures that haven't been drawn for a while (imported PDFs can have many
    /// large pages).
    fn free_unused_textures(&mut self) {
        self.frame_no += 1;
        if self.textures.len() + self.textures_dark.len() <= 24 || self.frame_no % 30 != 0 {
            return;
        }
        let now = self.frame_no;
        let used = &self.tex_used;
        let fresh = |k: &String| used.get(k).is_some_and(|&f| now - f < 90);
        self.textures.retain(|k, _| fresh(k));
        self.textures_dark.retain(|k, _| fresh(k));
        let keep: std::collections::HashSet<String> = self.textures.keys().chain(self.textures_dark.keys()).cloned().collect();
        self.tex_used.retain(|k, _| keep.contains(k));
    }

    fn show_toast(&mut self, text: impl Into<String>, now: f64) {
        self.toast = Some((text.into(), now));
    }

    /// E-ink: one clean refresh of the whole screen, a moment after this frame is shown, which
    /// wipes away the shadows earlier pictures leave (the screen flashes once, as an e-reader's
    /// does when it turns a page). Not twice in a row.
    fn eink_refresh(&mut self, now: f64) {
        if !self.lib.eink || now - self.eink_refreshed < 0.8 {
            return;
        }
        self.eink_refreshed = now;
        self.ink_dirty = None;
        #[cfg(target_os = "android")]
        crate::android_eink::refresh(250);
    }

    /// E-ink: the pen (or a finger) writing, erasing or drawing a lasso or ruler line at `p` (a
    /// place on the screen): that part of the screen gets a clean refresh once it stops.
    fn note_written(&mut self, p: Pos2, now: f64) {
        if !self.lib.eink || !matches!(self.active, Some(Active::Ink { .. } | Active::Erase { .. } | Active::Lasso { .. } | Active::Ruler { .. })) {
            return;
        }
        // Room for the widest pen, the eraser's circle and the line's ends.
        let r = Rect::from_center_size(p, Vec2::splat(2.0 * EINK_DIRTY_MARGIN));
        self.ink_dirty = Some((self.ink_dirty.map_or(r, |(d, _)| d.union(r)), now));
    }

    /// E-ink: once the pen has stayed off the screen a moment after writing, the part written
    /// on gets one clean refresh. Ink drawn in a fast refresh mode (the one that keeps up with the
    /// pen) is ragged and leaves shadows; tablets' own note apps clean it up the same way, a
    /// moment after the pen lifts. Only where the screen can refresh a part of itself.
    fn eink_cleanup(&mut self, ctx: &egui::Context, now: f64) {
        let Some((area, t)) = self.ink_dirty else { return };
        if !self.lib.eink || !self.lib.eink_cleanup || !eink_can_refresh_area() {
            self.ink_dirty = None;
            return;
        }
        if self.active.is_some() || self.pen_touch.is_some() {
            return;
        }
        let wait = EINK_CLEANUP_SECS - (now - t.max(self.pen_on_t));
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        self.ink_dirty = None;
        let ppp = ctx.pixels_per_point();
        let px = area.intersect(ctx.content_rect());
        if px.is_positive() {
            #[cfg(target_os = "android")]
            crate::android_eink::refresh_area(
                (px.min.x * ppp).floor() as i32,
                (px.min.y * ppp).floor() as i32,
                (px.width() * ppp).ceil() as i32,
                (px.height() * ppp).ceil() as i32,
                250,
            );
        }
        let _ = ppp;
    }
    /// A message that stays `secs` seconds (toasts normally last 3 s).
    fn show_toast_for(&mut self, text: impl Into<String>, now: f64, secs: f64) {
        self.toast = Some((text.into(), now + (secs - 3.0)));
    }

    // ------------------------------------------------------------------ importing PDFs

    /// "Import PDF…": the computer's own Open window (Mac, Windows); elsewhere a list of the PDFs
    /// on the device.
    fn choose_pdf(&mut self, target: crate::pdf_import::Target, now: f64) {
        if self.pdf_job.is_some() {
            self.show_toast("A PDF is already being imported. Wait for it to finish.", now);
            return;
        }
        #[cfg(file_dialogs)]
        {
            let start = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            if let Some(path) = rfd::FileDialog::new().set_title("Import a PDF").add_filter("PDF", &["pdf", "PDF"]).set_directory(start).pick_file() {
                self.import_pdf_file(&path, target, now);
            }
        }
        #[cfg(not(file_dialogs))]
        {
            self.pdf_picker = Some(PdfPicker { target, files: Vec::new(), has_access: false, checked_at: -100.0, settings_failed: false, sheets: false });
        }
    }

    fn import_pdf_file(&mut self, path: &std::path::Path, target: crate::pdf_import::Target, now: f64) {
        match std::fs::read(path) {
            Ok(bytes) => self.import_pdf_bytes(crate::pdf_import::notebook_name(path), bytes, target, now),
            Err(e) => self.show_toast(format!("The PDF couldn't be opened ({e})."), now),
        }
    }

    fn import_pdf_bytes(&mut self, name: String, bytes: Vec<u8>, target: crate::pdf_import::Target, now: f64) {
        if self.pdf_job.is_some() {
            self.show_toast("A PDF is already being imported. Wait for it to finish.", now);
            return;
        }
        self.pdf_job = Some(crate::pdf_import::Job::start(name, bytes, target));
    }

    /// Turn finished PDF pages into notebook pages.
    fn poll_pdf_job(&mut self, ctx: &egui::Context, now: f64) {
        let Some(job) = &self.pdf_job else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        let Some(result) = job.take_result() else { return };
        let job = self.pdf_job.take().unwrap();
        let rendered = match result {
            Ok(r) => r,
            Err(e) => {
                self.show_toast_for(e, now, 5.0);
                return;
            }
        };
        let mut pages = Vec::with_capacity(rendered.len());
        for rp in rendered {
            let id = new_id();
            if let Some(store) = &self.store {
                store.save_picture(&id, &rp.png);
            } else if let Some(img) = decode_png(&rp.png) {
                self.pictures_mem.insert(id.clone(), img);
            }
            // Fit the PDF page inside the A4 page, centred.
            let k = (PAGE_W / rp.w).min(PAGE_H / rp.h);
            let (w, h) = (rp.w * k, rp.h * k);
            let bg = Picture { id, x: (PAGE_W - w) / 2.0, y: (PAGE_H - h) / 2.0, w, h, diagram: None, text: None, table: None };
            pages.push(Page { background: Some(bg), ..Default::default() });
        }
        let n = pages.len();
        if self.place_pages(&job.name, pages, job.target, now) {
            self.show_toast(format!("Imported {n} page{} from \u{201c}{}\u{201d}", if n == 1 { "" } else { "s" }, job.name), now);
        }
    }

    /// Imported pages put where they go: a new notebook (opened), or into a notebook after a
    /// page. False when that notebook is gone.
    fn place_pages(&mut self, name: &str, pages: Vec<Page>, target: crate::pdf_import::Target, now: f64) -> bool {
        match target {
            crate::pdf_import::Target::NewNotebook { folder } => {
                let mut nb = Notebook::new(name);
                nb.folder = folder;
                nb.pages = pages;
                let id = nb.id.clone();
                self.lib.notebooks.push(nb);
                self.open_notebook(&id, now);
                self.touch(now);
            }
            crate::pdf_import::Target::Insert { notebook, after } => {
                let Some(idx) = self.lib.notebooks.iter().position(|nb| nb.id == notebook) else {
                    self.show_toast("The notebook was deleted before the pages were ready.", now);
                    return false;
                };
                let at = (after + 1).min(self.lib.notebooks[idx].pages.len());
                self.lib.notebooks[idx].pages.splice(at..at, pages);
                self.undo.forget(&notebook);
                if self.lib.current == idx {
                    self.selection = None;
                    self.touch(now);
                    self.go_to_page(at, now);
                } else {
                    self.lib.notebooks[idx].modified = now_ms();
                    self.sync_dirty = true;
                    self.touch_local(now);
                }
            }
        }
        true
    }

    // ------------------------------------------------------------------ spreadsheets

    /// "Insert spreadsheet…": the computer's own Open window (Mac, Windows); elsewhere a list of
    /// the spreadsheets on the device.
    fn choose_spreadsheet(&mut self, target: crate::pdf_import::Target, now: f64) {
        if self.sheet_job.is_some() {
            self.show_toast("A spreadsheet is already being read. Wait for it to finish.", now);
            return;
        }
        #[cfg(file_dialogs)]
        {
            let start = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            let exts = ["xlsx", "xlsm", "ods", "csv", "tsv", "XLSX", "XLSM", "ODS", "CSV", "TSV"];
            if let Some(path) = rfd::FileDialog::new().set_title("Insert a spreadsheet").add_filter("Spreadsheets", &exts).set_directory(start).pick_file() {
                self.read_spreadsheet_file(&path, target, now);
            }
        }
        #[cfg(not(file_dialogs))]
        {
            self.pdf_picker = Some(PdfPicker { target, files: Vec::new(), has_access: false, checked_at: -100.0, settings_failed: false, sheets: true });
        }
    }

    fn read_spreadsheet_file(&mut self, path: &std::path::Path, target: crate::pdf_import::Target, now: f64) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(path) {
            Ok(bytes) => self.read_spreadsheet(name, bytes, target, now),
            Err(e) => self.show_toast(format!("The spreadsheet couldn't be opened ({e})."), now),
        }
    }

    /// Reads a spreadsheet's sheets into pages on a background thread.
    fn read_spreadsheet(&mut self, name: String, bytes: Vec<u8>, target: crate::pdf_import::Target, now: f64) {
        if self.sheet_job.is_some() {
            self.show_toast("A spreadsheet is already being read. Wait for it to finish.", now);
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let file = name.clone();
        std::thread::spawn(move || {
            let r = crate::sheet::read(&file, bytes).map(|sheets| {
                let (pages, cut) = crate::sheet::pages(&sheets);
                (pages, cut || sheets.iter().any(|s| s.cut), sheets.len())
            });
            let _ = tx.send(r);
        });
        self.sheet_job = Some((name, target, rx));
    }

    /// A spreadsheet's pages, once they're ready, go where they were meant to.
    fn poll_sheet_job(&mut self, ctx: &egui::Context, now: f64) {
        let Some((_, _, rx)) = &self.sheet_job else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("The spreadsheet couldn't be read.".to_owned()),
        };
        let Some((name, target, _)) = self.sheet_job.take() else { return };
        match r {
            Ok((pages, cut, sheets)) => {
                let n = pages.len();
                let title = crate::import::stem(&name);
                if self.place_pages(&title, pages, target, now) {
                    let from = if sheets > 1 { format!(" ({sheets} sheets)") } else { String::new() };
                    let more = if cut { " \u{2014} it's very big, so only the beginning" } else { "" };
                    self.show_toast_for(format!("Added {n} page{} from \u{201c}{title}\u{201d}{from}{more}", if n == 1 { "" } else { "s" }), now, if cut { 4.0 } else { 2.4 });
                }
            }
            Err(e) => self.show_toast_for(format!("\u{201c}{name}\u{201d}: {e}"), now, 4.0),
        }
    }

    /// A pill at the bottom of the window while a PDF is being imported.
    fn paint_pdf_progress(&self, ctx: &egui::Context) {
        let Some(job) = &self.pdf_job else { return };
        let (done, total) = job.counts();
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("pdf-progress")));
        let text = if total == 0 { format!("Opening \u{201c}{}\u{201d}…", job.name) } else { format!("Importing \u{201c}{}\u{201d}  ·  page {} of {}", job.name, (done + 1).min(total), total) };
        let galley = painter.layout_no_wrap(text, ui_font(14.0), Color32::WHITE);
        let w = galley.size().x.max(220.0) + 40.0;
        let r = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 52.0), vec2(w, 50.0));
        let t = Theme::of(self.lib.dark_mode);
        painter.rect_filled(r, 0.0, t.bubble);
        painter.galley(pos2(r.center().x - galley.size().x / 2.0, r.top() + 9.0), galley, Color32::WHITE);
        let bar = Rect::from_min_size(pos2(r.left() + 20.0, r.bottom() - 13.0), vec2(r.width() - 40.0, 4.0));
        painter.rect_filled(bar, 0.0, Color32::from_white_alpha(40));
        let f = if total == 0 { 0.05 } else { done as f32 / total as f32 };
        painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f.max(0.03), bar.height())), 0.0, t.bubble_accent);
    }

    /// The list of PDFs on the device (where there is no "Open" window to use).
    fn pdf_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.pdf_picker.take() else { return };
        let now = ctx.input(|i| i.time);
        // Look again every couple of seconds: the person may have just allowed access in Android's
        // settings and come back.
        if now - picker.checked_at > 2.0 {
            picker.checked_at = now;
            #[cfg(target_os = "android")]
            {
                picker.has_access = crate::android_files::has_access();
                if picker.has_access {
                    picker.files = if picker.sheets { find_spreadsheets(&crate::android_files::pdf_folders()) } else { crate::pdf_import::find_pdfs(&crate::android_files::pdf_folders()) };
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                picker.has_access = true;
                let roots: Vec<PathBuf> = [dirs::download_dir(), dirs::document_dir(), dirs::desktop_dir()].into_iter().flatten().collect();
                picker.files = if picker.sheets { find_spreadsheets(&roots) } else { crate::pdf_import::find_pdfs(&roots) };
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let mut keep = true;
        let mut chosen: Option<PathBuf> = None;
        #[allow(unused_mut)]
        let mut settings_failed = false;
        let modal = modal(ctx, "pdf-picker").show(ctx, |ui| {
            ui.set_width(460.0_f32.min(ctx.content_rect().width() - 60.0));
            ui.heading(if picker.sheets { "Insert a spreadsheet" } else { "Import a PDF" });
            ui.add_space(2.0);
            ui.label(egui::RichText::new(match (&picker.target, picker.sheets) {
                (_, true) => "Every sheet becomes a table on pages after the page you're on, ready to write on. Excel (.xlsx), OpenDocument (.ods) and CSV files.",
                (crate::pdf_import::Target::NewNotebook { .. }, false) => "The PDF becomes a new notebook; you can write on every page.",
                (crate::pdf_import::Target::Insert { .. }, false) => "The PDF's pages are added after the page you're on.",
            }).color(t.dim));
            ui.add_space(10.0);
            if !picker.has_access {
                ui.label(if picker.sheets { "To list the spreadsheets on this tablet, Pen Notes needs permission to read your files." } else { "To list the PDFs on this tablet, Pen Notes needs permission to read your files." });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("In the window that opens, turn on \u{201c}Allow access to manage all files\u{201d} for Pen Notes, then come back here.").color(t.dim));
                ui.add_space(10.0);
                if primary_button(ui, "Allow access to files").clicked() {
                    #[cfg(target_os = "android")]
                    if !crate::android_files::open_settings() {
                        settings_failed = true;
                    }
                    picker.checked_at = now;
                }
                if picker.settings_failed || settings_failed {
                    picker.settings_failed = true;
                    ui.add_space(8.0);
                    ui.colored_label(
                        t.red,
                        "Android didn't open the settings page. Open it yourself: Settings \u{203a} Apps \u{203a} Pen Notes \u{203a} Permissions \u{203a} Files (or \u{201c}Special app access \u{203a} All files access\u{201d}) and allow it, then come back here.",
                    );
                }
            } else if picker.files.is_empty() {
                ui.label(if picker.sheets { "No spreadsheets found in Download, Documents or Books." } else { "No PDF files found in Download, Documents or Books." });
                ui.add_space(4.0);
                ui.label(egui::RichText::new(if picker.sheets { "Save or download the file there first (for example from Drive, Gmail or the browser)." } else { "Save or download the PDF there first (for example from Drive, Gmail or the browser)." }).color(t.dim));
            } else {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (path, modified) in &picker.files {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let folder = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let ms = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
                        if resp.hovered() || resp.is_pointer_button_down_on() {
                            ui.painter().rect_filled(r, 0.0, t.hover);
                        }
                        let icon = Rect::from_min_size(r.min + vec2(10.0, 10.0), vec2(24.0, 32.0));
                        let (tag, color) = if picker.sheets { ("XLS", Color32::from_rgb(0x1D, 0x7A, 0x46)) } else { ("PDF", Color32::from_rgb(0xD6, 0x45, 0x3D)) };
                        ui.painter().rect_filled(icon, 0.0, color);
                        ui.painter().text(icon.center(), Align2::CENTER_CENTER, tag, ui_font(8.5), Color32::WHITE);
                        let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(icon.right() + 12.0, r.top()), pos2(r.right() - 8.0, r.bottom())));
                        clip.text(pos2(icon.right() + 12.0, r.top() + 17.0), Align2::LEFT_CENTER, &name, ui_font(14.5), t.fg);
                        clip.text(pos2(icon.right() + 12.0, r.top() + 36.0), Align2::LEFT_CENTER, format!("{folder}  ·  {}", ago(ms)), ui_font(12.0), t.dim);
                        if resp.clicked() {
                            chosen = Some(path.clone());
                        }
                    }
                });
            }
            ui.add_space(12.0);
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(path) = chosen {
            if picker.sheets {
                self.read_spreadsheet_file(&path, picker.target.clone(), now);
            } else {
                self.import_pdf_file(&path, picker.target.clone(), now);
            }
            keep = false;
        }
        if keep {
            self.pdf_picker = Some(picker);
        }
    }

    /// PDFs dropped on the library become new notebooks.
    /// Files and folders dropped on the library are imported (PDFs, exports of other apps, ZIPs…).
    fn handle_library_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() || self.take_key_drop(ctx) {
            return;
        }
        let now = ctx.input(|i| i.time);
        let paths: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_absolute() && p.exists()).collect();
        if !paths.is_empty() {
            self.start_import(paths, self.shelf.folder(), now);
            return;
        }
        // No path (dropped from somewhere that only hands over the contents): a PDF still works.
        for file in dropped {
            let path = file.path().to_path_buf();
            let Ok(bytes) = file.bytes() else { continue };
            if crate::pdf_import::is_pdf(&path, &bytes) {
                let target = crate::pdf_import::Target::NewNotebook { folder: self.shelf.folder() };
                self.import_pdf_bytes(crate::pdf_import::notebook_name(&path), bytes.to_vec(), target, now);
                return;
            }
        }
        self.show_toast("Pen Notes couldn't read what was dropped.", now);
    }

    // ------------------------------------------------------------------ dropping pictures

    fn handle_drops(&mut self, ctx: &egui::Context, view: Rect) {
        let (dropped, pointer) = ctx.input(|i| (i.raw.dropped_files.clone(), i.pointer.latest_pos()));
        if dropped.is_empty() || self.take_key_drop(ctx) {
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut added = 0;
        let mut refused = 0;
        // Exports of other apps (and folders): imported as notebooks next to this one.
        let mut others: Vec<PathBuf> = Vec::new();
        for (n, file) in dropped.iter().enumerate() {
            let path = file.path().to_path_buf();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let kind = crate::import::kind_of(&name);
            if kind == crate::import::FileKind::Spreadsheet {
                // A spreadsheet's sheets go after the page it's dropped on.
                let Ok(bytes) = file.bytes() else {
                    refused += 1;
                    continue;
                };
                let after = pointer
                    .and_then(|p| self.page_at(view, p))
                    .unwrap_or_else(|| self.current_page(view).min(self.nb().pages.len() - 1));
                let target = crate::pdf_import::Target::Insert { notebook: self.nb().id.clone(), after };
                self.read_spreadsheet(name.clone(), bytes.to_vec(), target, now);
                continue;
            }
            if path.is_dir() || !matches!(kind, crate::import::FileKind::Pdf | crate::import::FileKind::Picture | crate::import::FileKind::Unknown | crate::import::FileKind::Quiet) {
                if path.is_absolute() && path.exists() {
                    others.push(path);
                } else {
                    refused += 1;
                }
                continue;
            }
            let Ok(bytes) = file.bytes() else {
                refused += 1;
                continue;
            };
            if crate::pdf_import::is_pdf(&path, &bytes) {
                let after = pointer
                    .and_then(|p| self.page_at(view, p))
                    .unwrap_or_else(|| self.current_page(view).min(self.nb().pages.len() - 1));
                let target = crate::pdf_import::Target::Insert { notebook: self.nb().id.clone(), after };
                self.import_pdf_bytes(crate::pdf_import::notebook_name(&path), bytes.to_vec(), target, now);
                continue;
            }
            // JPEG photos are kept as PNG, like every picture.
            let png = if is_png(&path, &bytes) { Some(bytes.to_vec()) } else { crate::import::to_png(&bytes).ok().map(|(p, _, _)| p) };
            let Some(bytes) = png else {
                refused += 1;
                continue;
            };
            let Some(img) = decode_png(&bytes) else {
                refused += 1;
                continue;
            };
            let page = pointer
                .and_then(|p| self.page_at(view, p))
                .unwrap_or_else(|| self.current_page(view).min(self.nb().pages.len() - 1));
            let xf = self.page_xf(view, page);
            let at = pointer
                .filter(|p| xf.page_rect().contains(*p))
                .map(|p| xf.to_page(p))
                .unwrap_or(pos2(PAGE_W / 2.0, PAGE_H / 2.0));
            let [iw, ih] = img.size;
            // One image pixel = half a point (a 2x screen), but never wider than 60 % of the page.
            let mut w = iw as f32 * 0.5;
            let mut h = ih as f32 * 0.5;
            let max_w = PAGE_W * PICTURE_MAX_WIDTH;
            let max_h = PAGE_H * PICTURE_MAX_WIDTH;
            let k = (max_w / w).min(max_h / h).min(1.0);
            w *= k;
            h *= k;
            let off = n as f32 * 16.0;
            let x = (at.x - w / 2.0 + off).clamp(0.0, (PAGE_W - w).max(0.0));
            let y = (at.y - h / 2.0 + off).clamp(0.0, (PAGE_H - h).max(0.0));
            let id = new_id();
            self.lib.next_picture += 1;
            if let Some(store) = &self.store {
                store.save_picture(&id, &bytes);
            }
            self.pictures_mem.insert(id.clone(), img);
            let before = self.nb().pages[page].clone();
            self.nb_mut().pages[page].pictures.push(Picture { id, x, y, w, h, diagram: None, text: None, table: None });
            self.push_undo(page, before);
            let idx = self.nb().pages[page].pictures.len() - 1;
            self.selection = Some(Selection { page, strokes: vec![], pictures: vec![idx], joined: false });
            self.switch_to(Tool::Lasso);
            added += 1;
        }
        if added > 0 {
            self.touch(now);
            let msg = if added == 1 {
                "Picture added. Drag it to move it, pull the corner to resize.".to_owned()
            } else {
                format!("{added} pictures added")
            };
            self.show_toast(msg, now);
        }
        if !others.is_empty() {
            let folder = self.nb().folder.clone();
            self.start_import(others, folder, now);
        }
        if refused > 0 {
            self.show_toast("Pictures (PNG, JPEG) and PDF files can be dropped onto a page; other notes go to the library.", now);
        }
    }

    // ------------------------------------------------------------------ editor input

    /// Holding the pen still at the end of a sketch turns it into the shape it looks like,
    /// joined to the shapes it starts or ends at.
    fn check_hold(&mut self, ctx: &egui::Context, now: f64) {
        let Some(Active::Ink { page, stroke, still_t, tried, snap, .. }) = self.active.as_ref() else { return };
        if snap.is_some() || *tried {
            return;
        }
        let held = now - *still_t;
        if held < HOLD_TO_SNAP {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(HOLD_TO_SNAP - held + 0.01));
            return;
        }
        let page = *page;
        let raw: Vec<Pos2> = stroke.points.iter().map(|p| pos2(p.x, p.y)).collect();
        let anchors = self.nb().pages.get(page).map(|pg| editing::anchors_except(pg, &[])).unwrap_or_default();
        let reach = editing::JOIN_REACH / self.scale_for(self.last_view).max(0.1);
        let Some(Active::Ink { stroke, still_at, tried, snap, .. }) = self.active.as_mut() else { return };
        *tried = true;
        let len: f32 = raw.windows(2).map(|w| (w[1] - w[0]).length()).sum();
        if len < 20.0 {
            return;
        }
        let Some((kind, shape)) = crate::shapes::recognize(&raw) else { return };
        let shape = crate::shapes::join_shape(kind, &shape, &anchors, reach);
        let n = 64;
        let from = crate::shapes::resample(&raw, n);
        let to = crate::shapes::resample(&shape, n);
        if from.len() != to.len() {
            return;
        }
        stroke.points = shape.iter().map(|q| InkPoint { x: q.x, y: q.y, w: 1.0 }).collect();
        let pull = crate::shapes::Pull::new(kind, shape, *still_at);
        *snap = Some(Box::new(Snap { from, to, at: now, pull, kind, size: None, pulled: false, anchors, reach }));
        ctx.request_repaint();
        self.show_toast_for(kind.name(), now, 1.2);
    }

    /// The presses and keys of this frame, for the case and the page strip.
    fn edge_events(&mut self, ctx: &egui::Context) -> Vec<egui::Event> {
        let mut events: Vec<egui::Event> = ctx.input(|i| {
            let ours = |e: &&egui::Event| matches!(e, egui::Event::Touch { .. } | egui::Event::PointerButton { .. } | egui::Event::Key { .. } | egui::Event::WindowFocused(false));
            i.events.iter().filter(ours).cloned().collect()
        });
        let width = ctx.viewport_rect().width();
        for e in &mut events {
            if let egui::Event::Touch { id, phase, pos, .. } = e {
                *phase = self.edge_touches.phase(id.0, !touch_is_finger(id.0), *phase, *pos, width);
            }
        }
        events
    }

    /// A window or a text box is open: the keys are its own.
    fn typing_elsewhere(&self) -> bool {
        self.renaming.is_some()
            || self.confirm.is_some()
            || self.exporting.is_some()
            || self.renaming_folder.is_some()
            || self.sync_dialog
            || self.pdf_picker.is_some()
            || self.chart_editor.is_some()
            || self.symbol_pad.is_some()
            || self.symbol_prompt.is_some()
            || self.template_picker.is_some()
            || self.text_editor.is_some()
            || self.import_dialog.is_some()
            || self.import_report.is_some()
            || self.notice.is_some()
            || self.case.arranging
            || self.paper_open
    }

    fn canvas_input(&mut self, ui: &mut Ui, view: Rect) {
        self.last_view = view;
        let ctx = ui.ctx().clone();
        // The screen turned or the window changed size, the layout or the filter changed: the
        // page in view stays in view.
        let cols = self.wanted_cols(ctx.content_rect());
        let filtering = self.filtering();
        match self.place {
            Some((old_view, old_cols, old_filter)) if (old_view.size() - view.size()).length() > 0.5 || old_cols != cols || old_filter != filtering => {
                self.cols_now = cols;
                match self.went_back {
                    Some((place, Some(was))) if was == (vec2(self.scroll_x, self.scroll_y), self.zoom) => self.go_back_to = Some(place),
                    _ => self.keep_place(old_view, old_cols, old_filter, view),
                }
            }
            _ => self.cols_now = cols,
        }
        self.restore_place(view);
        self.place = Some((view, cols, filtering));
        let resp = ui.interact(view, ui.id().with("canvas"), Sense::click_and_drag());
        let (now, dt) = {
            let t = ctx.input(|i| i.time);
            let dt = (t - self.last_frame_t).clamp(0.0, 0.1) as f32;
            self.last_frame_t = t;
            (t, dt)
        };
        // A finger holding a pen of the case is no part of a pinch.
        let multi = ctx.multi_touch().filter(|_| !self.hold.by_touch());
        let no_pinch = self.hold.by_touch() && ctx.multi_touch().is_some();
        let (scroll, zoom_delta, ptr, down, pressed, force, modifiers) = ctx.input(|i| {
            let force = i.events.iter().rev().find_map(|e| match e {
                egui::Event::Touch { force, .. } => *force,
                _ => None,
            });
            (
                i.smooth_scroll_delta(),
                i.zoom_delta(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                force,
                i.modifiers,
            )
        });
        let scale = self.scale_for(view);
        let over_canvas = ptr.map(|p| view.contains(p)).unwrap_or(false);
        // A menu or window over the pages (a menu, Settings, a dialog), or the pointer on
        // one: scrolling it or touching it must not scroll, zoom or write on the page underneath.
        let covered = input_covered(&ctx);
        if covered {
            self.fingers.clear();
            self.finger_down.clear();
            self.resting.clear();
            self.fling = 0.0;
        }

        // Zoom (pinch / ctrl + scroll), keeping the point between the fingers (or under the
        // pointer) still. In "pen only" mode a pinch on the page is read from the fingers
        // themselves (see `pen_only_input`), so egui's is left out there: it would count twice.
        let zoom_at = multi.as_ref().map(|m| m.center_pos).or(ptr).filter(|p| !crate::touch_pointer::is_away(*p));
        let zoom_here = zoom_at.is_some_and(|p| view.contains(p));
        let pen_only_pinch = self.lib.pen_only && on_android() && multi.is_some();
        if (zoom_delta - 1.0).abs() > 1e-4 && !no_pinch && zoom_here && !covered && !pen_only_pinch && !(self.lib.pen_only && (self.pen_touch.is_some() || self.finger_edit.is_some())) {
            self.zoom_by(view, zoom_delta, zoom_at);
        }

        // Pen only: the pen writes, fingers scroll. Touches are read one by one, so a hand resting on
        // the screen neither writes nor stops the pen.
        // The first time an active pen touches the screen, pen-only turns on
        // by itself and a banner says so for 4.0 s. Only once, so turning it off again sticks.
        if !self.lib.pen_auto_done && !self.lib.pen_only && pen_ever_seen() {
            self.lib.pen_auto_done = true;
            self.lib.pen_only = true;
            self.active = None;
            self.touch_local(now);
            self.show_toast_for("Pen found: from now on only the pen writes, and fingers scroll.", now, PEN_BANNER_SECS);
        }
        let pen_only = self.lib.pen_only && on_android();
        self.finger_taps(&ctx, view, now, covered);
        if pen_only {
            self.pen_only_input(&ctx, view, now, dt, scale);
        }

        // Two fingers on a touch screen: scroll the pages.
        let two_fingers = multi.as_ref().map(|m| m.num_touches >= 2).unwrap_or(false) && !pen_only;
        if let Some(mt) = multi.as_ref().filter(|_| !pen_only && !covered) {
            if mt.num_touches >= 2 {
                if matches!(self.active, Some(Active::Ink { .. }) | Some(Active::Ruler { .. }) | Some(Active::Lasso { .. })) {
                    self.active = None;
                }
                self.scroll_y -= mt.translation_delta.y / scale;
                self.scroll_x -= mt.translation_delta.x / scale;
                self.fling = -mt.translation_delta.y / scale / dt.max(1e-3);
                self.glide = None;
            }
        }

        // Trackpad / mouse wheel scrolling glides through the pages.
        if over_canvas && !covered && (scroll.x != 0.0 || scroll.y != 0.0) && !modifiers.ctrl && !modifiers.command {
            self.scroll_y -= scroll.y / scale;
            self.scroll_x -= scroll.x / scale;
            self.glide = None;
            self.fling = 0.0;
        }

        // A finger that wasn't meant (a palm Android cancelled, a hand the pen came down beside):
        // the line it was drawing goes.
        if self.touch_pointer.take_dropped() && !pen_only && matches!(self.active, Some(Active::Ink { .. })) {
            self.active = None;
            self.last_pointer = None;
        }
        // Typing in a text box: a press anywhere else on the page ends it, and does nothing else.
        let ptr = ptr.filter(|p| !crate::touch_pointer::is_away(*p));
        if covered {
            // A press that closes a menu does only that.
        } else if pressed && resp.hovered() && self.text_editor.is_some() && !pen_only {
            self.finish_text(now, false);
        } else if pressed && resp.hovered() && !two_fingers && !pen_only {
            if let Some(p) = ptr {
                // A new press while something is still going on (its release was lost, or the
                // pen took over from a hand on the screen): that ends first.
                if self.active.is_some() && !self.test_holding {
                    self.finish(now);
                }
                if self.active.is_none() {
                    self.last_pointer = Some(p);
                    self.press(self.touch_pointer.owner(), p, view, now);
                    self.note_written(p, now);
                }
            }
        }
        // A right click: the quick menu. (A selection has its own menu already.)
        if resp.secondary_clicked() && !covered && self.active.is_none() {
            if let Some(p) = ptr {
                // (egui also calls a long touch a right click.)
                if resp.long_touched() {
                    self.long_press(view, p);
                } else {
                    self.right_click(view, p);
                }
            }
        }

        // Pointer moves while pressed: every position reported this frame, not only the last one
        // (a pen reports more often than the screen is drawn), each at its own moment.
        if down && !two_fingers && self.active.is_some() && !pen_only {
            let mut moves: Vec<Pos2> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).filter(|p| !crate::touch_pointer::is_away(*p)).collect());
            if moves.is_empty() {
                moves.extend(ptr);
            }
            let n = moves.len();
            for (k, p) in moves.into_iter().enumerate() {
                let t = now - dt as f64 * (n - 1 - k) as f64 / n as f64;
                self.drag_to(p, view, t, dt / n as f32, force);
            }
        }

        // Release.
        if !down && self.active.is_some() && !pen_only && !self.test_holding {
            if let Some(p) = ptr {
                self.pen_lifted_at(p, view);
            }
            self.finish(now);
        }
        if !down && self.active.is_none() && self.pen_touch.is_none() {
            // Back from the pen's eraser, also when it erased nothing (a tap on a page's ribbon).
            if let Some(t) = self.button_eraser.take() {
                self.tool = t;
            }
            self.pick_waiting();
        }

        // Laser pointer follows the pointer while it is down.
        if self.tool == Tool::Laser && down && over_canvas && self.active.is_none() {
            if let Some(p) = ptr {
                if let Some(page) = self.page_at(view, p) {
                    let xf = self.page_xf(view, page);
                    self.laser.push((page, xf.to_page(p), now));
                }
            }
        }
        let life = if self.laser_mode == LaserMode::Trail { 0.7 } else { 0.05 };
        self.laser.retain(|(_, _, t)| now - t < life);

        // Inertia after a hand / touch fling, and page glides. On an e-ink screen neither: the
        // page stops where the finger leaves it, and a page turn jumps straight to the page (then
        // the screen gets one clean refresh, as an e-reader's does).
        let panning = matches!(self.active, Some(Active::Pan { .. }));
        let eink = self.lib.eink;
        if !panning && !two_fingers && self.fingers.is_empty() {
            if self.fling.abs() > 5.0 && !eink {
                self.scroll_y += self.fling * dt;
                self.fling *= (-dt * 4.0).exp();
            } else {
                self.fling = 0.0;
            }
        }
        if let Some((from, to, t0)) = self.glide {
            let t = if eink { 1.0 } else { ((now - t0) / PAGE_TURN_TIME).clamp(0.0, 1.0) as f32 };
            let e = 1.0 - (1.0 - t).powi(3);
            self.scroll_y = from + (to - from) * e;
            if t >= 1.0 {
                self.glide = None;
                if eink && (to - from).abs() > self.stride() * 0.5 {
                    self.eink_refresh(now);
                }
            }
        }

        // Keep the pages in view.
        let scale = self.scale_for(view);
        let max = self.max_scroll();
        let min = -(view.height() / scale * 0.25);
        self.scroll_y = self.scroll_y.clamp(min, max);
        let total_w = row_width(self.cols());
        let spare = ((total_w * scale - view.width() + 2.0 * VIEW_MARGIN) / scale / 2.0).max(0.0);
        self.scroll_x = self.scroll_x.clamp(-spare, spare);

        // Keyboard.
        if !self.typing_elsewhere() {
            let (next, prev, del, esc, undo, redo) = ctx.input(|i| {
                (
                    i.key_pressed(Key::PageDown) || i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight),
                    i.key_pressed(Key::PageUp) || i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft),
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                    i.key_pressed(Key::Escape),
                    i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::Z),
                    // Cmd+Shift+Z, and Ctrl+Y as on Windows and Linux.
                    i.modifiers.command && (i.modifiers.shift && i.key_pressed(Key::Z) || i.key_pressed(Key::Y)),
                )
            });
            // Cmd/Ctrl+A selects everything on the page in view, Cmd/Ctrl+D duplicates.
            let (all, dup) = ctx.input(|i| (i.modifiers.command && i.key_pressed(Key::A), i.modifiers.command && i.key_pressed(Key::D)));
            if all && !ctx.egui_wants_keyboard_input() {
                let page = self.current_page(view);
                self.select_all(page);
            }
            if dup && !ctx.egui_wants_keyboard_input() {
                self.duplicate_selection(now);
            }
            let cur = self.current_page(view);
            if next {
                let to = self.page_rows_away(cur, 1);
                self.go_to_page(to, now);
            }
            if prev {
                let to = self.page_rows_away(cur, -1);
                self.go_to_page(to, now);
            }
            if del {
                self.delete_selection(now);
            }
            if esc {
                self.selection = None;
                self.close_menus();
            }
            // One-key tool shortcuts, when no text field is being typed in.
            if !ctx.egui_wants_keyboard_input() {
                let pick = ctx.input(|i| {
                    if i.modifiers.any() {
                        return None;
                    }
                    [(Key::V, Tool::Hand), (Key::P, Tool::Pen), (Key::H, Tool::Highlighter), (Key::E, Tool::Eraser), (Key::L, Tool::Lasso), (Key::T, Tool::Text), (Key::R, Tool::Ruler), (Key::K, Tool::Laser)]
                        .into_iter()
                        .find(|(k, _)| i.key_pressed(*k))
                        .map(|(_, t)| t)
                });
                if let Some(t) = pick {
                    self.pick_tool(t);
                }
            }
            if undo {
                self.undo_redo(false, now);
            }
            if redo {
                self.undo_redo(true, now);
            }
            // Copy, cut and paste (Cmd+C / Cmd+X / Cmd+V arrive as these events).
            if !ctx.egui_wants_keyboard_input() {
                let events: Vec<egui::Event> = ctx.input(|i| {
                    i.events
                        .iter()
                        .filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) | egui::Event::PasteImage(_)))
                        .cloned()
                        .collect()
                });
                for e in events {
                    match e {
                        egui::Event::Copy => self.copy_selection(&ctx, false, now),
                        egui::Event::Cut => self.copy_selection(&ctx, true, now),
                        egui::Event::Paste(text) => self.paste_text(&ctx, view, &text, now),
                        egui::Event::PasteImage(img) => {
                            let bytes = png_bytes(&img);
                            self.paste_picture(&ctx, view, &bytes, (*img).clone(), now);
                        }
                        _ => {}
                    }
                }
            }
        }
        self.check_hold(&ctx, now);

        // Cursor.
        if resp.hovered() {
            let icon = match self.tool {
                Tool::Hand => {
                    if down {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    }
                }
                Tool::Eraser | Tool::Laser => egui::CursorIcon::None,
                Tool::Text => egui::CursorIcon::Text,
                _ => egui::CursorIcon::Crosshair,
            };
            ctx.set_cursor_icon(icon);
        }
    }

    /// "Pen only": the pen writes, fingers scroll, select and move things. Touches are read one by
    /// one, so a hand resting on the screen neither writes nor stops the pen. Every move and lift
    /// is read, even over a menu (a lost lift kept the next tap of the pen from writing): only
    /// where a touch comes down decides what it does.
    /// Zooms by `factor`, keeping the page under `at` (a place on the screen) where it is.
    fn zoom_by(&mut self, view: Rect, factor: f32, at: Option<Pos2>) {
        let scale = self.scale_for(view);
        self.zoom = (self.zoom * factor).clamp(0.5, 4.0);
        if let Some(p) = at {
            let new_scale = self.scale_for(view);
            self.scroll_y += (p.y - view.top() - VIEW_MARGIN) * (1.0 / scale - 1.0 / new_scale);
            self.scroll_x += (p.x - view.center().x) * (1.0 / scale - 1.0 / new_scale);
        }
        self.glide = None;
    }

    fn pen_only_input(&mut self, ctx: &egui::Context, view: Rect, now: f64, dt: f32, scale: f32) {
        // Where the fingers on the page were before this frame's touches, for pinching.
        let before = self.fingers.clone();
        let touches: Vec<(u64, egui::TouchPhase, Pos2, Option<f32>)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch { id, phase, pos, force, .. } => Some((id.0, *phase, *pos, *force)),
                    _ => None,
                })
                .collect()
        });
        let moves = touches.iter().filter(|t| t.1 == egui::TouchPhase::Move && Some(t.0) == self.pen_touch).count().max(1);
        let mut move_no = 0;
        let mut pan = Vec2::ZERO;
        for (id, phase, pos, force) in touches {
            if !touch_is_finger(id) {
                match phase {
                    egui::TouchPhase::Start => {
                        // A new touch of the pen: whatever was going on ends first (the last
                        // lift may have been lost; a finger dragging the selection lets go).
                        if self.active.is_some() {
                            self.finish(now);
                        }
                        self.finger_edit = None;
                        self.pen_touch = Some(id);
                        // Fingers on the screen as the pen comes down are the writing hand:
                        // they stop scrolling, and lifting them is no tap.
                        self.resting.extend(self.fingers.drain().map(|(f, _)| f));
                        for d in self.finger_down.values_mut() {
                            d.moved = true;
                            d.held = true;
                        }
                        if self.blocked_at(ctx, view, pos) {
                            // A button, menu or dialog: the pointer takes it (see touch_pointer).
                            continue;
                        }
                        if self.text_editor.is_some() {
                            // The pen anywhere else on the page ends the typing; with the text
                            // tool that's all it does.
                            self.finish_text(now, false);
                            if self.tool == Tool::Text {
                                continue;
                            }
                        }
                        self.last_pointer = Some(pos);
                        self.press(Some(id), pos, view, now);
                        self.note_written(pos, now);
                    }
                    egui::TouchPhase::Move => {
                        if self.pen_touch == Some(id) && self.active.is_some() {
                            // Each of this frame's pen positions at its own moment.
                            move_no += 1;
                            let t = now - dt as f64 * (moves - move_no.min(moves)) as f64 / moves as f64;
                            self.drag_to(pos, view, t, dt / moves as f32, force);
                        }
                    }
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                        if self.pen_touch == Some(id) {
                            self.pen_touch = None;
                            if phase == egui::TouchPhase::Cancel && matches!(self.active, Some(Active::ButtonDown { .. })) {
                                self.active = None;
                            }
                            if phase == egui::TouchPhase::End && self.active.is_some() {
                                self.pen_lifted_at(pos, view);
                            }
                            self.finish(now);
                        }
                    }
                }
                continue;
            }
            // A finger.
            match phase {
                egui::TouchPhase::Start => {
                    if self.blocked_at(ctx, view, pos) {
                        continue;
                    }
                    if self.pen_touch.is_some() || now - self.pen_on_t < RESTING_HAND_SECS {
                        // A hand resting on the screen while writing.
                        self.resting.insert(id);
                        self.finger_down.insert(id, FingerDown { at: pos, t: now, moved: true, held: true });
                        continue;
                    }
                    let first = self.finger_down.is_empty() && self.fingers.is_empty();
                    if !first {
                        // Two fingers: scrolling or zooming, not a tap or a hold.
                        for d in self.finger_down.values_mut() {
                            d.moved = true;
                        }
                    }
                    self.finger_down.insert(id, FingerDown { at: pos, t: now, moved: !first, held: false });
                    // One finger on the selection (a handle, or inside it) reshapes or moves it.
                    if first && self.pen_touch.is_none() && self.active.is_none() && self.grab_selection(pos, view, true, now) {
                        self.finger_edit = Some(id);
                        self.last_pointer = Some(pos);
                        continue;
                    }
                    self.fingers.insert(id, pos);
                    if !pen_ever_seen() && !self.pen_hint_shown && self.tool != Tool::Hand {
                        self.pen_hint_shown = true;
                        self.show_toast("Only the pen writes: fingers scroll, and a tap selects. To write with a finger, turn off \"Pen only\" in Settings.", now);
                    }
                }
                egui::TouchPhase::Move => {
                    if self.resting.contains(&id) {
                        continue;
                    }
                    if let Some(d) = self.finger_down.get_mut(&id) {
                        d.moved |= (pos - d.at).length() > editing::TAP_SLOP;
                    }
                    if self.finger_edit == Some(id) {
                        if self.active.is_some() {
                            self.drag_to(pos, view, now, dt, None);
                        }
                    } else if let Some(last) = self.fingers.get_mut(&id) {
                        // One finger scrolls; with two, they move the page together (half each).
                        pan += pos - *last;
                        *last = pos;
                    }
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    let down = self.finger_down.remove(&id);
                    self.fingers.remove(&id);
                    self.resting.remove(&id);
                    if self.finger_edit == Some(id) {
                        self.finger_edit = None;
                        if self.active.is_some() {
                            self.finish(now);
                        }
                        continue;
                    }
                    let Some(d) = down else { continue };
                    if phase == egui::TouchPhase::End && !d.moved && !d.held && now - d.t < editing::LONG_PRESS && self.pen_touch.is_none() {
                        // A tap: on a page's ribbon it flags the page, elsewhere it selects
                        // what's there (or nothing).
                        match self.ribbon_at(view, d.at) {
                            Some(page) => self.toggle_flag(page, now),
                            None => self.tap_at(view, d.at),
                        }
                    }
                }
            }
        }
        if pan != Vec2::ZERO && self.pen_touch.is_none() {
            let n = self.fingers.len().max(1) as f32;
            let pan = pan / n;
            self.scroll_y -= pan.y / scale;
            self.scroll_x -= pan.x / scale;
            self.fling = -pan.y / scale / dt.max(1e-3);
            self.glide = None;
            self.close_menus();
        }
        // Two fingers (or more) moving apart or together zoom, around the point between them.
        // egui only follows a pinch whose fingers drive the pointer, and here fingers on the
        // page leave the pointer alone, so the pinch is worked out from the fingers themselves.
        if self.pen_touch.is_none() && self.finger_edit.is_none() && !input_covered(ctx) {
            if let Some((factor, at)) = pinch(&before, &self.fingers) {
                if view.contains(at) {
                    self.zoom_by(view, factor, Some(at));
                    // Letting go after a pinch doesn't send the pages gliding on.
                    self.fling = 0.0;
                }
            }
        }
        // One finger held still: what's there gets selected and follows the finger, as on a
        // tablet; on an empty spot, a menu to paste or select everything.
        if self.pen_touch.is_none() && self.finger_edit.is_none() && self.active.is_none() && self.finger_down.len() == 1 {
            if let Some((&id, d)) = self.finger_down.iter().next().filter(|(_, d)| !d.moved && !d.held) {
                let left = editing::LONG_PRESS - (now - d.t);
                let at = d.at;
                if left <= 0.0 {
                    if let Some(d) = self.finger_down.get_mut(&id) {
                        d.held = true;
                    }
                    self.long_press(view, at);
                    if self.selection.is_some() && self.grab_selection(at, view, true, now) {
                        self.finger_edit = Some(id);
                        self.fingers.remove(&id);
                        self.last_pointer = Some(at);
                        // Lifting it now is not a tap on the selection.
                        if let Some(Active::Move { moved, .. }) = self.active.as_mut() {
                            *moved = true;
                        }
                    }
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.01)));
                }
            }
        }
        if self.fingers.is_empty() && self.pen_touch.is_none() && matches!(self.active, Some(Active::Pan { .. })) {
            self.active = None;
        }
    }

    /// Where a touch coming down must leave the page alone: off the pages, a menu or dialog open,
    /// or a button, menu or text box right there.
    fn blocked_at(&self, ctx: &egui::Context, view: Rect, p: Pos2) -> bool {
        !view.contains(p) || self.overlay_blocks(p) || ui_open(ctx) || ui_at(ctx, p)
    }

    /// A dialog is open, or `pos` is on the symbols list: the pen shouldn't write on the page.
    fn overlay_blocks(&self, pos: Pos2) -> bool {
        self.chart_editor.is_some()
            || self.symbol_pad.is_some()
            || self.symbol_prompt.is_some()
            || self.template_picker.is_some()
            || self.text_rects.iter().any(|r| r.contains(pos))
            || self.import_dialog.is_some()
            || self.import_report.is_some()
            || self.notice.is_some()
            || self.pdf_picker.is_some()
            || self.exporting.is_some()
            || self.confirm.is_some()
            || self.symbols_rect.is_some_and(|r| r.contains(pos))
            || self.on_card(pos)
            || self.case.arranging
            || self.menu_rects.iter().any(|r| r.contains(pos))
    }

    fn begin(&mut self, p: Pos2, view: Rect, now: f64) {
        let tool = self.tool;
        self.close_menus();
        // The bookmark ribbon at the top of a page flags it, whatever the tool.
        if let Some(page) = self.ribbon_at(view, p) {
            self.toggle_flag(page, now);
            return;
        }
        self.hold.stroke_began();
        // The selection's handles reshape it, whatever the tool; with the lasso or the hand,
        // pressing inside it moves it.
        if tool != Tool::Laser && self.grab_selection(p, view, false, now) {
            return;
        }
        if tool == Tool::Hand {
            self.active = Some(Active::Pan { from: p, at: now, moved: false });
            self.glide = None;
            self.fling = 0.0;
            return;
        }
        if tool == Tool::Laser {
            return;
        }
        let Some(page) = self.page_at(view, p) else {
            if tool == Tool::Lasso {
                self.selection = None;
            }
            return;
        };
        let xf = self.page_xf(view, page);
        let q = xf.to_page(p);
        match tool {
            Tool::Pen | Tool::Highlighter => {
                self.selection = None;
                let (brush, color, width) = if tool == Tool::Pen {
                    (self.pen_brush, self.pen_color, pen_width(self.pen_step))
                } else {
                    (Brush::Highlighter, self.hl_color, pen_width(self.hl_step) * HIGHLIGHTER_WIDTH_FACTOR)
                };
                let stroke = Stroke { brush, color, width, points: vec![InkPoint { x: q.x, y: q.y, w: 1.0 }] };
                self.active = Some(Active::Ink { page, stroke, last: q, pen: q, last_t: now, smooth_w: 1.0, still_t: now, still_at: q, tried: false, snap: None });
            }
            Tool::Ruler => {
                self.selection = None;
                self.active = Some(Active::Ruler { page, start: q, end: q });
            }
            Tool::Eraser => {
                self.selection = None;
                let before = self.nb().pages[page].clone();
                self.active = Some(Active::Erase { page, last: q, before });
                self.erase(page, q, q);
            }
            Tool::Lasso => {
                // Two quick taps on a chart open its editor.
                let double = now - self.last_press.0 < 0.45 && (p - self.last_press.1).length() < 24.0;
                self.last_press = (now, p);
                if double {
                    if let Some(i) = self.nb().pages[page].pictures.iter().rposition(|pic| pic.diagram.is_some() && pic.rect().contains(q)) {
                        self.open_chart_editor(page, i);
                        return;
                    }
                    if let Some(i) = self.nb().pages[page].pictures.iter().rposition(|pic| pic.text.is_some() && pic.rect().contains(q)) {
                        self.open_text_editor(page, i);
                        return;
                    }
                }
                // Pressing on a picture selects it and drags it at once.
                let pg = &self.nb().pages[page];
                if let Some(i) = pg.pictures.iter().rposition(|pic| pic.rect().contains(q)) {
                    let before = pg.clone();
                    self.selection = Some(Selection { page, strokes: vec![], pictures: vec![i], joined: false });
                    self.active = Some(Active::Move { page, last: q, before, start: q, at: now, moved: true });
                    return;
                }
                // Anything else draws a lasso (a tap, a lasso too small to hold anything, picks
                // what's under it).
                self.selection = None;
                self.active = Some(Active::Lasso { page, start: q, pts: vec![q] });
            }
            Tool::Text => {
                self.selection = None;
                // A text box writes in it; anywhere else starts a new one there.
                match self.nb().pages[page].pictures.iter().rposition(|pic| pic.text.is_some() && pic.rect().expand(4.0).contains(q)) {
                    Some(i) => self.open_text_editor(page, i),
                    None => self.new_text_at(page, q),
                }
            }
            Tool::Hand | Tool::Laser => {}
        }
    }

    fn drag_to(&mut self, p: Pos2, view: Rect, now: f64, dt: f32, force: Option<f32>) {
        self.note_written(p, now);
        if matches!(self.active, Some(Active::ButtonDown { .. })) {
            return self.drag_button(p, view, now, dt);
        }
        let pressure = self.desk.pressure;
        let delta = self.last_pointer.map(|l| p - l).unwrap_or(Vec2::ZERO);
        self.last_pointer = Some(p);
        let (cols, sy, sx, zoom) = (self.cols(), self.scroll_y, self.scroll_x, self.zoom);
        let lasso_mode = self.lasso_mode;
        let filter = self.filtering();
        let mut k = 0;
        let slots: Vec<Option<usize>> = self
            .nb()
            .pages
            .iter()
            .map(|p| {
                (!filter || p.flagged).then(|| {
                    k += 1;
                    k - 1
                })
            })
            .collect();
        let xf_of = |page: usize| match slots.get(page).copied().flatten() {
            Some(slot) => page_xf_free(cols, sy, sx, zoom, view, slot),
            None => Xf { origin: pos2(-1.0e7, -1.0e7), scale: 1.0 },
        };
        let mut erase_seg: Option<(usize, Pos2, Pos2)> = None;
        let mut move_by: Option<(usize, Vec2)> = None;
        let mut reshape_to: Option<(usize, Pos2)> = None;
        let mut first_pull: Option<usize> = None;
        let mut ink_join: Option<Option<(usize, Pos2)>> = None;
        let Some(active) = self.active.as_mut() else { return };
        match active {
            Active::ButtonDown { .. } => {}
            Active::Pan { from, moved, .. } => {
                *moved |= (p - *from).length() > editing::TAP_SLOP;
            }
            Active::Ink { page, stroke, last, pen, last_t, smooth_w, still_t, still_at, tried, snap } => {
                let xf = xf_of(*page);
                let q = xf.to_page(p);
                if let Some(sn) = snap.as_mut() {
                    // Already a clean shape: moving the pen now pulls it into another size or form.
                    if !sn.pulled && (q - *still_at).length() * xf.scale < 3.0 {
                        return;
                    }
                    if !sn.pulled {
                        first_pull = Some(*page);
                    }
                    sn.pulled = true;
                    sn.at = f64::NEG_INFINITY; // done settling
                    let (kind, pts, mut size) = sn.pull.at(q);
                    // A line's end joins a shape it comes near.
                    let joined = crate::shapes::join_end(kind, &pts, &sn.anchors, sn.reach);
                    let end = joined.last().copied().filter(|e| pts.last().is_some_and(|p| (*p - *e).length() > 1e-4));
                    if let (Some(_), crate::shapes::ShapeKind::Line) = (end, kind) {
                        size = Some(vec2((joined[1] - joined[0]).length(), 0.0));
                    }
                    ink_join = Some(end.map(|e| (*page, e)));
                    (sn.kind, sn.size) = (kind, size);
                    stroke.points = joined.iter().map(|q| InkPoint { x: q.x, y: q.y, w: 1.0 }).collect();
                } else {
                    *pen = q;
                    if (q - *still_at).length() * xf.scale > 4.0 {
                        *still_t = now;
                        *still_at = q;
                        *tried = false;
                    }
                    let d = (q - *last).length();
                    if d * xf.scale < 0.7 {
                        return;
                    }
                    // Smooth the hand a little.
                    let prev = *last;
                    let sq = prev + (q - prev) * 0.6;
                    let elapsed = (now - *last_t).max(1e-3) as f32;
                    let speed = d / elapsed; // points per second
                    let target_w = match (stroke.brush, force) {
                        (Brush::Felt | Brush::Highlighter, _) => 1.0,
                        (_, Some(f)) if pressure && f > 0.0 => (0.35 + f * 1.1).clamp(0.3, 1.5),
                        (_, _) if pressure => (1.45 - speed / 900.0).clamp(0.45, 1.45),
                        _ => 1.0,
                    };
                    if stroke.points.len() == 1 {
                        // The pen's first reading also sets where the line starts from.
                        *smooth_w = target_w;
                        stroke.points[0].w = target_w;
                    } else {
                        *smooth_w += (target_w - *smooth_w) * 0.3;
                    }
                    stroke.points.push(InkPoint { x: sq.x, y: sq.y, w: *smooth_w });
                    *last = sq;
                    *last_t = now;
                }
            }
            Active::Ruler { page, end, start } => {
                let xf = xf_of(*page);
                let mut q = xf.to_page(p);
                // Snap to horizontal / vertical when close.
                let d = q - *start;
                if d.y.abs() < d.x.abs() * 0.07 {
                    q.y = start.y;
                } else if d.x.abs() < d.y.abs() * 0.07 {
                    q.x = start.x;
                }
                *end = q;
            }
            Active::Erase { page, last, .. } => {
                let q = xf_of(*page).to_page(p);
                erase_seg = Some((*page, *last, q));
                *last = q;
            }
            Active::Lasso { page, start, pts } => {
                let xf = xf_of(*page);
                let q = xf.to_page(p);
                match lasso_mode {
                    LassoMode::Freehand => {
                        if (q - *pts.last().unwrap()).length() * xf.scale > 2.0 {
                            pts.push(q);
                        }
                    }
                    LassoMode::Rectangle => {
                        let s = *start;
                        *pts = vec![s, pos2(q.x, s.y), q, pos2(s.x, q.y)];
                    }
                }
            }
            Active::Move { page, last, start, moved, .. } => {
                // Nothing moves until it's clearly a drag (a tap doesn't nudge it).
                let xf = xf_of(*page);
                let q = xf.to_page(p);
                *moved |= (q - *start).length() * xf.scale > editing::TAP_SLOP;
                if *moved {
                    move_by = Some((*page, q - *last));
                    *last = q;
                }
            }
            Active::Reshape { page, .. } => {
                reshape_to = Some((*page, xf_of(*page).to_page(p)));
            }
        }
        if first_pull.is_some() {
            // The shape's name and size now show next to the pen instead.
            self.toast = None;
        }
        if let Some(j) = ink_join {
            self.join_mark = j;
        }
        if let Some((page, a, b)) = erase_seg {
            self.erase(page, a, b);
        }
        if let (Some((page, d)), Some(sel)) = (move_by, self.selection.clone()) {
            let pg = &mut self.nb_mut().pages[page];
            for &i in &sel.strokes {
                if let Some(s) = pg.strokes.get_mut(i) {
                    for pt in &mut s.points {
                        pt.x += d.x;
                        pt.y += d.y;
                    }
                }
            }
            for &i in &sel.pictures {
                if let Some(pic) = pg.pictures.get_mut(i) {
                    pic.x += d.x;
                    pic.y += d.y;
                }
            }
        }
        if let Some((page, q)) = reshape_to {
            self.reshape_selection(page, q);
        }
        if let Some(Active::Pan { .. }) = self.active {
            let scale = self.scale_for(view);
            self.scroll_y -= delta.y / scale;
            self.scroll_x -= delta.x / scale;
            if dt > 0.0 {
                self.fling = self.fling * 0.6 + (-delta.y / scale / dt) * 0.4;
            }
        }
    }

    /// Ends what the pen, a finger or the mouse was doing, and goes back from the pen's eraser to
    /// the tool before.
    fn finish(&mut self, now: f64) {
        self.finish_active(now);
        if let Some(t) = self.button_eraser.take() {
            self.tool = t;
        }
        self.pick_waiting();
    }

    /// The pen, a finger or the mouse comes down on the page. With the pen's side button held
    /// (TCL's T-Pen, Boox, Samsung's S Pen) see [`Active::ButtonDown`]; with its eraser end it
    /// erases until it lifts, then the tool goes back.
    fn press(&mut self, touch: Option<u64>, p: Pos2, view: Rect, now: f64) {
        if touch.is_some_and(touch_is_side_button) {
            self.close_menus();
            self.active = self.page_at(view, p).map(|page| Active::ButtonDown { page, at: p, path: vec![p] });
            return;
        }
        if touch.is_some_and(touch_is_eraser) {
            self.take_eraser();
        }
        self.begin(p, view, now);
    }

    /// The eraser, until the pen lifts.
    fn take_eraser(&mut self) {
        if self.tool != Tool::Eraser {
            self.button_eraser = Some(self.tool);
            self.tool = Tool::Eraser;
        }
    }

    /// The small menus next to the selection and at the pen go away.
    fn close_menus(&mut self) {
        self.paste_menu = None;
        self.quick_menu = None;
        self.selection_colors = None;
    }

    /// Two fingers tapping the page together undo, three redo.
    fn finger_taps(&mut self, ctx: &egui::Context, view: Rect, now: f64, covered: bool) {
        let touches: Vec<(u64, egui::TouchPhase, Pos2)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch { id, phase, pos, .. } => Some((id.0, *phase, *pos)),
                    _ => None,
                })
                .collect()
        });
        for (id, phase, pos) in touches {
            // Only Android tells a pen from a finger: elsewhere every touch is a finger.
            if on_android() && !touch_is_finger(id) {
                self.multi_tap.spoil();
                self.pen_on_t = now;
                continue;
            }
            // A hand landing as the pen writes, or just after, isn't a two-finger tap: it would
            // undo what was just written.
            let resting = self.pen_touch.is_some() || now - self.pen_on_t < RESTING_HAND_SECS;
            let on_ui = phase == egui::TouchPhase::Start && (covered || resting || self.blocked_at(ctx, view, pos));
            let Some(g) = self.multi_tap.touch(id, phase, pos, now, on_ui) else { continue };
            let redo = g == crate::multi_tap::Gesture::Redo;
            let done = self.undo.has(&self.nb().id, redo);
            // Whatever the fingers began (a scroll, a dot) is no change of its own.
            if matches!(self.active, Some(Active::Pan { .. }) | Some(Active::Ink { .. })) && self.pen_touch.is_none() {
                self.active = None;
            }
            self.undo_redo(redo, now);
            let text = match (redo, done) {
                (false, true) => "Undone",
                (true, true) => "Redone",
                (false, false) => "Nothing to undo",
                (true, false) => "Nothing to redo",
            };
            self.show_toast_for(text, now, 1.2);
        }
    }

    fn finish_active(&mut self, now: f64) {
        let Some(active) = self.active.take() else { return };
        self.last_pointer = None;
        self.join_mark = None;
        match active {
            Active::ButtonDown { page, at, .. } => {
                let q = self.page_xf(self.last_view, page).to_page(at);
                self.open_quick_menu(page, q);
            }
            Active::Pan { from, at, moved } => {
                if !moved && now - at < editing::LONG_PRESS {
                    // A tap with the hand selects what's there.
                    self.fling = 0.0;
                    self.tap_at(self.last_view, from);
                    return;
                }
                // Let it glide; if slow and close to a page edge, settle on it.
                if self.fling.abs() < 200.0 {
                    let stride = self.stride();
                    let nearest = (self.scroll_y / stride).round() * stride;
                    if (nearest - self.scroll_y).abs() < 60.0 {
                        self.glide = Some((self.scroll_y, nearest, now));
                    }
                    self.fling = 0.0;
                }
            }
            Active::Ink { page, mut stroke, last, pen, smooth_w, snap, .. } => {
                let before = self.nb().pages[page].clone();
                if snap.is_none() {
                    ink_on_to_pen(&mut stroke, last, pen, smooth_w);
                    if self.lib.scribble_erase {
                        if let Some(hit) = crate::scribble::scratched_out(&stroke, &before.strokes) {
                            let pg = &mut self.nb_mut().pages[page];
                            let mut gone: Vec<Stroke> = hit.iter().rev().map(|&i| pg.strokes.remove(i)).collect();
                            gone.push(stroke);
                            self.fades.push((page, gone, now));
                            self.push_undo(page, before);
                            self.touch(now);
                            self.show_toast_for("Scribbled out \u{00b7} Undo brings it back", now, 2.2);
                            return;
                        }
                    }
                }
                self.nb_mut().pages[page].strokes.push(stroke);
                self.push_undo(page, before);
                self.touch(now);
            }
            Active::Ruler { page, start, end } => {
                let before = self.nb().pages[page].clone();
                let stroke = Stroke {
                    brush: Brush::Felt,
                    color: self.pen_color,
                    width: pen_width(self.pen_step),
                    points: vec![InkPoint { x: start.x, y: start.y, w: 1.0 }, InkPoint { x: end.x, y: end.y, w: 1.0 }],
                };
                self.nb_mut().pages[page].strokes.push(stroke);
                self.push_undo(page, before);
                self.touch(now);
            }
            Active::Erase { page, before, .. } => {
                if self.nb().pages[page] != before {
                    self.push_undo(page, before);
                    self.touch(now);
                }
            }
            Active::Lasso { page, start, pts } => {
                let view = self.last_view;
                let xf = self.page_xf(view, page);
                let size = crate::shapes::bounds(&pts).size() * xf.scale;
                if pts.len() < 3 || size.x.max(size.y) < 10.0 {
                    // A tap, not a loop: pick what's under it.
                    self.tap_at(view, xf.to_screen(start.x, start.y));
                    return;
                }
                // Anything the lasso touches is taken whole: ink with any part inside or
                // crossing it, pictures it overlaps. A lasso drawn inside a picture with nothing
                // else in it takes the picture.
                let pg = &self.nb().pages[page];
                let strokes: Vec<usize> = (0..pg.strokes.len()).filter(|&i| stroke_in_polygon(&pg.strokes[i], &pts)).collect();
                let mut pictures: Vec<usize> = (0..pg.pictures.len()).filter(|&i| rect_crosses_polygon(pg.pictures[i].rect(), &pts)).collect();
                if strokes.is_empty() && pictures.is_empty() {
                    pictures = (0..pg.pictures.len()).filter(|&i| rect_in_polygon(pg.pictures[i].rect(), &pts)).collect();
                }
                if !strokes.is_empty() || !pictures.is_empty() {
                    self.selection = Some(Selection { page, strokes, pictures, joined: false });
                }
            }
            Active::Move { page, before, start, at, moved, .. } => {
                if !moved {
                    // A tap on the selection: pick out the one thing under it (the next one
                    // down when it's already picked); on an empty spot inside it, nothing changes.
                    if now - at < editing::LONG_PRESS {
                        let view = self.last_view;
                        let xf = self.page_xf(view, page);
                        if !self.things_at(page, start, 12.0 / xf.scale.max(0.1)).is_empty() {
                            self.tap_select(page, start, xf.scale);
                        }
                    }
                    return;
                }
                let elsewhere = self.move_selection_to_other_page(page, &before, now);
                // A box of typed text let go close to a rule goes on it.
                if let Some((page, pic)) = self.selected_text() {
                    self.text_to_rule(page, pic, 0.3 * crate::model::LINE_SPACING);
                }
                if !elsewhere && self.nb().pages[page] != before {
                    self.push_undo(page, before);
                    self.touch(now);
                }
            }
            Active::Reshape { page, before, .. } => {
                if self.nb().pages[page] != before {
                    self.push_undo(page, before);
                    self.touch(now);
                }
            }
        }
    }

    /// The selection, while it is being dragged.
    fn moving_selection(&self) -> Option<Selection> {
        match self.active {
            Some(Active::Move { .. }) => self.selection.clone(),
            _ => None,
        }
    }

    /// After a drag: if the middle of the selection is now over another page, move the ink and
    /// pictures onto that page (same place on screen). Returns true when it did.
    fn move_selection_to_other_page(&mut self, page: usize, before: &Page, now: f64) -> bool {
        let Some(sel) = self.selection.clone() else { return false };
        let view = self.last_view;
        let Some(b) = selection_bounds(&self.nb().pages[page], &sel) else { return false };
        let src = self.page_xf(view, page);
        let center = src.to_screen(b.center().x, b.center().y);
        let Some(target) = self.page_at(view, center).filter(|&t| t != page) else { return false };
        let dst = self.page_xf(view, target);
        let shift = (src.origin - dst.origin) / src.scale;
        let target_before = self.nb().pages[target].clone();
        let pg = &mut self.nb_mut().pages[page];
        let mut si = sel.strokes.clone();
        si.sort_unstable();
        si.dedup();
        si.retain(|&i| i < pg.strokes.len());
        let mut strokes: Vec<Stroke> = si.iter().rev().map(|&i| pg.strokes.remove(i)).collect();
        strokes.reverse();
        let mut pi = sel.pictures.clone();
        pi.sort_unstable();
        pi.dedup();
        pi.retain(|&i| i < pg.pictures.len());
        let mut pictures: Vec<Picture> = pi.iter().rev().map(|&i| pg.pictures.remove(i)).collect();
        pictures.reverse();
        for s in &mut strokes {
            for p in &mut s.points {
                p.x += shift.x;
                p.y += shift.y;
            }
        }
        for p in &mut pictures {
            p.x += shift.x;
            p.y += shift.y;
        }
        let tp = &mut self.nb_mut().pages[target];
        let (s0, p0) = (tp.strokes.len(), tp.pictures.len());
        let (ns, np) = (strokes.len(), pictures.len());
        tp.strokes.extend(strokes);
        tp.pictures.extend(pictures);
        self.selection = Some(Selection { page: target, strokes: (s0..s0 + ns).collect(), pictures: (p0..p0 + np).collect(), joined: false });
        self.push_undo_pages(vec![(page, before.clone()), (target, target_before)]);
        self.touch(now);
        self.show_toast(format!("Moved to page {}", target + 1), now);
        true
    }

    fn erase(&mut self, page: usize, a: Pos2, b: Pos2) {
        let r = pen_width(self.eraser_step) * ERASER_RADIUS_FACTOR + ERASER_RADIUS_EXTRA;
        let mode = self.eraser_mode;
        let pg = &mut self.nb_mut().pages[page];
        let mut out = Vec::with_capacity(pg.strokes.len());
        for s in pg.strokes.drain(..) {
            if !stroke_touched(&s, a, b, r) {
                out.push(s);
                continue;
            }
            match mode {
                EraserMode::Stroke => {}
                EraserMode::Precise => match erase_precise(&s, a, b, r) {
                    Some(parts) => out.extend(parts),
                    None => out.push(s),
                },
            }
        }
        pg.strokes = out;
    }

    fn delete_selection(&mut self, now: f64) {
        let Some(sel) = self.selection.take() else { return };
        if sel.page >= self.nb().pages.len() {
            return;
        }
        let before = self.nb().pages[sel.page].clone();
        let pg = &mut self.nb_mut().pages[sel.page];
        let mut i = 0;
        pg.strokes.retain(|_| {
            let keep = !sel.strokes.contains(&i);
            i += 1;
            keep
        });
        let mut j = 0;
        pg.pictures.retain(|_| {
            let keep = !sel.pictures.contains(&j);
            j += 1;
            keep
        });
        self.push_undo(sel.page, before);
        self.touch(now);
    }

    /// Copy (or cut) the lasso selection. The ink stays in the app; the computer's clipboard gets
    /// a short note so pasting it back here is recognised.
    fn copy_selection(&mut self, ctx: &egui::Context, cut: bool, now: f64) {
        let Some(sel) = self.selection.clone() else {
            self.show_toast("Select something first (tap it, or circle it with the lasso), then copy it.", now);
            return;
        };
        let pg = &self.nb().pages[sel.page];
        let strokes: Vec<Stroke> = sel.strokes.iter().filter_map(|&i| pg.strokes.get(i).cloned()).collect();
        let pictures: Vec<Picture> = sel.pictures.iter().filter_map(|&i| pg.pictures.get(i).cloned()).collect();
        if strokes.is_empty() && pictures.is_empty() {
            return;
        }
        // A single picture also goes to the clipboard as a picture, for other apps.
        let mut sent_picture = false;
        if strokes.is_empty() && pictures.len() == 1 {
            if let Some(img) = self.pictures_mem.get(&pictures[0].id) {
                ctx.copy_image(img.clone());
                sent_picture = true;
            }
        }
        if !sent_picture {
            ctx.copy_text(INK_CLIPBOARD_NOTE.to_owned());
        }
        self.ink_clipboard = Some((strokes, pictures));
        self.clip_page = Some(sel.page);
        self.paste_count = 0.0;
        if cut {
            self.delete_selection(now);
        }
        let done = if cut { "Cut" } else { "Copied" };
        self.show_toast(format!("{done}. {}", PASTE_HINT), now);
    }

    /// Paste the copied ink with the keyboard, a little lower each time: on the page it was
    /// copied from while that page is in view (with two pages side by side, the right one too),
    /// else on the page in view.
    fn paste_ink(&mut self, view: Rect, now: f64) {
        let n = self.nb().pages.len();
        let page = self.clip_page.filter(|&p| p < n && self.page_xf(view, p).page_rect().intersects(view)).unwrap_or_else(|| self.current_page(view).min(n - 1));
        self.paste_ink_at(page, None, now);
    }

    /// Paste the copied ink on `page`: centred on `at` (page points: where the page was touched
    /// and held), or else where it was copied from, a little lower each time.
    fn paste_ink_at(&mut self, page: usize, at: Option<Pos2>, now: f64) {
        let Some((strokes, pictures)) = self.ink_clipboard.clone() else {
            self.show_toast("Nothing to paste yet: select something and copy it first.", now);
            return;
        };
        if page >= self.nb().pages.len() {
            return;
        }
        let shift = match at {
            Some(q) => {
                let b = strokes.iter().map(|s| s.bounds()).chain(pictures.iter().map(|p| p.rect())).fold(Rect::NOTHING, |a, b| a.union(b));
                if b.is_finite() && b.width() >= 0.0 { q - b.center() } else { Vec2::ZERO }
            }
            None => {
                self.paste_count += 1.0;
                Vec2::splat(PASTE_OFFSET * self.paste_count)
            }
        };
        let before = self.nb().pages[page].clone();
        let pg = &mut self.nb_mut().pages[page];
        let mut sel = Selection { page, ..Default::default() };
        for mut s in strokes {
            for p in &mut s.points {
                p.x += shift.x;
                p.y += shift.y;
            }
            pg.strokes.push(s);
            sel.strokes.push(pg.strokes.len() - 1);
        }
        for mut p in pictures {
            p.x += shift.x;
            p.y += shift.y;
            pg.pictures.push(p);
            sel.pictures.push(pg.pictures.len() - 1);
        }
        self.selection = Some(sel);
        self.after_paste();
        self.push_undo(page, before);
        self.touch(now);
    }

    /// What was just pasted is selected, ready to be moved: with a mouse that takes the lasso
    /// (the pen tool would draw instead); in "pen only" mode fingers move it, so the tool stays.
    fn after_paste(&mut self) {
        if !(self.lib.pen_only && on_android()) {
            self.switch_to(Tool::Lasso);
        }
    }

    /// Text on the clipboard: our own note means copied ink; a path to a PNG file (a file
    /// copied in Finder) is added as a picture.
    fn paste_text(&mut self, ctx: &egui::Context, view: Rect, text: &str, now: f64) {
        let t = text.trim();
        if t == INK_CLIPBOARD_NOTE {
            self.paste_ink(view, now);
            return;
        }
        let path = std::path::Path::new(t.strip_prefix("file://").unwrap_or(t));
        if path.is_file() {
            if let Ok(bytes) = std::fs::read(path) {
                if is_png(path, &bytes) {
                    if let Some(img) = decode_png(&bytes) {
                        self.paste_picture(ctx, view, &bytes, img, now);
                        return;
                    }
                }
            }
        }
        if self.ink_clipboard.is_some() {
            self.paste_ink(view, now);
        } else {
            self.show_toast("Only ink and pictures can be pasted onto a page.", now);
        }
    }

    /// A picture from the clipboard goes in the middle of the page in view (or under the pointer).
    fn paste_picture(&mut self, ctx: &egui::Context, view: Rect, bytes: &[u8], img: egui::ColorImage, now: f64) {
        if bytes.is_empty() {
            return;
        }
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let page = pointer
            .and_then(|p| self.page_at(view, p))
            .unwrap_or_else(|| self.current_page(view).min(self.nb().pages.len() - 1));
        let xf = self.page_xf(view, page);
        let at = pointer
            .filter(|p| xf.page_rect().contains(*p))
            .map(|p| xf.to_page(p))
            .unwrap_or(pos2(PAGE_W / 2.0, PAGE_H / 2.0));
        let [iw, ih] = img.size;
        let mut w = iw as f32 * 0.5;
        let mut h = ih as f32 * 0.5;
        let k = (PAGE_W * PICTURE_MAX_WIDTH / w).min(PAGE_H * PICTURE_MAX_WIDTH / h).min(1.0);
        w *= k;
        h *= k;
        let x = (at.x - w / 2.0).clamp(0.0, (PAGE_W - w).max(0.0));
        let y = (at.y - h / 2.0).clamp(0.0, (PAGE_H - h).max(0.0));
        let id = new_id();
        self.lib.next_picture += 1;
        if let Some(store) = &self.store {
            store.save_picture(&id, bytes);
        }
        self.pictures_mem.insert(id.clone(), img);
        let before = self.nb().pages[page].clone();
        self.nb_mut().pages[page].pictures.push(Picture { id, x, y, w, h, diagram: None, text: None, table: None });
        self.push_undo(page, before);
        let idx = self.nb().pages[page].pictures.len() - 1;
        self.selection = Some(Selection { page, strokes: vec![], pictures: vec![idx], joined: false });
        self.after_paste();
        self.touch(now);
        self.show_toast("Picture pasted. Drag it to move it, pull a corner to resize it.", now);
    }

    fn duplicate_selection(&mut self, now: f64) {
        let Some(sel) = self.selection.clone() else { return };
        let before = self.nb().pages[sel.page].clone();
        let pg = &mut self.nb_mut().pages[sel.page];
        let mut new_sel = Selection { page: sel.page, ..Default::default() };
        for &i in &sel.strokes {
            let mut s = pg.strokes[i].clone();
            for p in &mut s.points {
                p.x += 20.0;
                p.y += 20.0;
            }
            pg.strokes.push(s);
            new_sel.strokes.push(pg.strokes.len() - 1);
        }
        for &i in &sel.pictures {
            let mut p = pg.pictures[i].clone();
            p.x += 20.0;
            p.y += 20.0;
            pg.pictures.push(p);
            new_sel.pictures.push(pg.pictures.len() - 1);
        }
        self.selection = Some(new_sel);
        self.push_undo(sel.page, before);
        self.touch(now);
    }

    // ------------------------------------------------------------------ painting the pages

    fn paint_pages(&mut self, ui: &mut Ui, view: Rect) {
        let ctx = ui.ctx().clone();
        let dark = self.lib.dark_mode;
        let painter = ui.painter_at(view);
        painter.rect_filled(view, 0.0, desk_color(dark));
        let n = self.nb().pages.len();
        for i in 0..n {
            let xf = self.page_xf(view, i);
            let rect = xf.page_rect();
            if !rect.intersects(view) {
                continue;
            }
            // A thin edge around the sheet.
            painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Theme::of(dark).line), egui::StrokeKind::Outside);
            let pp = painter.with_clip_rect(rect.intersect(view));
            self.paint_page_content(&ctx, &pp, &xf, i, false);
            if dark {
                pp.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, Color32::from_gray(52)), egui::StrokeKind::Inside);
            }
        }
        // Bookmark ribbons: red on flagged pages, a faint outline to tap on the others.
        let hover = ctx.pointer_hover_pos().and_then(|p| self.ribbon_at(view, p));
        for i in 0..n {
            let xf = self.page_xf(view, i);
            let r = xf.rect_to_screen(ribbon_rect());
            if !r.intersects(view) {
                continue;
            }
            let hovered = hover == Some(i);
            if self.nb().pages[i].flagged {
                draw_ribbon(&painter, r, Some(FLAG_COLOR), egui::Stroke::new(if hovered { 1.5 } else { 0.0 }, FLAG_COLOR.gamma_multiply(0.7)));
            } else {
                let c = if hovered { FLAG_COLOR } else if dark { Color32::from_gray(96) } else { Color32::from_gray(190) };
                draw_ribbon(&painter, r, None, egui::Stroke::new(if hovered { 1.6 } else { 1.1 }, c));
            }
        }
        if hover.is_some() && self.active.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // A selection being dragged: on top of every page, so it can travel to another page.
        if let Some(sel) = self.moving_selection() {
            if sel.page < n {
                let xf = self.page_xf(view, sel.page);
                let pics: Vec<Picture> = sel.pictures.iter().filter_map(|&i| self.nb().pages[sel.page].pictures.get(i).cloned()).collect();
                let page_bg = display_color(self.nb().page_color, dark);
                for pic in &pics {
                    let r = xf.rect_to_screen(pic.rect());
                    if let Some(d) = pic.diagram.as_deref() {
                        let dr = self.drawing_for(d, pic.w, pic.h);
                        crate::diagram::paint(&painter, &dr, r.min, xf.scale, vec2(pic.w, pic.h), Some(page_bg), dark);
                        continue;
                    }
                    if let Some(card) = pic.text.as_deref() {
                        self.paint_text_card(&painter, card, r, pic.w, xf.scale, dark);
                        continue;
                    }
                    if let Some(tex) = self.texture(&ctx, &pic.id) {
                        painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(0.92));
                    }
                }
                let pg = &self.nb().pages[sel.page];
                let highlights: Vec<(&Stroke, bool)> = sel.strokes.iter().filter_map(|&i| pg.strokes.get(i)).filter(|s| s.brush == Brush::Highlighter).map(|s| (s, true)).collect();
                crate::see_through::paint_highlighter(&painter, &xf, dark, &highlights);
                for &i in &sel.strokes {
                    if let Some(s) = pg.strokes.get(i).filter(|s| s.brush != Brush::Highlighter) {
                        paint_stroke(&painter, s, &xf, dark);
                    }
                }
                // Show which page it will land on.
                if let Some(b) = selection_bounds(pg, &sel) {
                    let c = xf.to_screen(b.center().x, b.center().y);
                    if let Some(t) = self.page_at(view, c).filter(|&t| t != sel.page) {
                        let r = self.page_xf(view, t).page_rect();
                        painter.rect_stroke(r.expand(2.0), 0.0, egui::Stroke::new(2.5, accent()), egui::StrokeKind::Outside);
                    }
                }
            }
        }

        // Ink being drawn (a highlighter is drawn with its page, under the ink).
        let now = ctx.input(|i| i.time);
        // Ink just scribbled out fades away (on an e-ink screen it's just gone).
        if self.lib.eink {
            self.fades.clear();
        }
        self.fades.retain(|(_, _, at)| now - at < SCRIBBLE_FADE);
        if !self.fades.is_empty() {
            for (page, strokes, at) in &self.fades {
                if *page >= self.nb().pages.len() {
                    continue;
                }
                let k = (1.0 - ((now - at) / SCRIBBLE_FADE).clamp(0.0, 1.0) as f32).powi(2);
                let xf = self.page_xf(view, *page);
                let pp = painter.with_clip_rect(xf.page_rect().intersect(view));
                for s in strokes {
                    let mut s = s.clone();
                    s.color[3] = (s.color[3] as f32 * k) as u8;
                    paint_live_stroke(&pp, &s, &xf, dark);
                }
            }
            ctx.request_repaint();
        }
        if let Some((page, s, settling)) = self.live_stroke(now) {
            if s.brush != Brush::Highlighter {
                let xf = self.page_xf(view, page);
                let pp = painter.with_clip_rect(xf.page_rect().intersect(view));
                paint_live_stroke(&pp, &s, &xf, dark);
            }
            if settling {
                ctx.request_repaint();
            }
        }
        // A shape being pulled: what it is and how big, next to the pen.
        if let (Some(Active::Ink { snap: Some(sn), .. }), Some(pen)) = (&self.active, self.last_pointer) {
            if sn.pulled {
                let cm = |pt: f32| pt / 72.0 * 2.54;
                use crate::shapes::ShapeKind;
                let text = match (sn.kind, sn.size) {
                    (ShapeKind::Line, Some(s)) => format!("Line \u{00b7} {:.1} cm", cm(s.x)),
                    (ShapeKind::Circle, Some(s)) => format!("Circle \u{00b7} {:.1} cm across", cm(s.x)),
                    (k, Some(s)) => format!("{} \u{00b7} {:.1} \u{00d7} {:.1} cm", k.name(), cm(s.x), cm(s.y)),
                    (k, None) => k.name().to_owned(),
                };
                let font = ui_font(13.5);
                let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
                let size = galley.size() + vec2(20.0, 10.0);
                let mut r = Rect::from_center_size(pen - vec2(0.0, 52.0), size);
                r = r.translate(vec2((view.min.x + 6.0 - r.min.x).max(0.0) + (view.max.x - 6.0 - r.max.x).min(0.0), (view.min.y + 6.0 - r.min.y).max(0.0)));
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(28, 28, 36, 215));
                painter.galley(r.center() - galley.size() * 0.5, galley, Color32::WHITE);
            }
        }
        match &self.active {
            Some(Active::Ruler { page, start, end }) => {
                let xf = self.page_xf(view, *page);
                let pp = painter.with_clip_rect(xf.page_rect().intersect(view));
                let s = Stroke {
                    brush: Brush::Felt,
                    color: self.pen_color,
                    width: pen_width(self.pen_step),
                    points: vec![InkPoint { x: start.x, y: start.y, w: 1.0 }, InkPoint { x: end.x, y: end.y, w: 1.0 }],
                };
                // The ruler itself.
                let a = xf.to_screen(start.x, start.y);
                let b = xf.to_screen(end.x, end.y);
                if (b - a).length() > 4.0 {
                    let dir = (b - a).normalized();
                    let nrm = vec2(-dir.y, dir.x);
                    let ext = 60.0;
                    let p0 = a - dir * ext;
                    let p1 = b + dir * ext;
                    let w = 38.0;
                    let quad = vec![p0, p1, p1 + nrm * w, p0 + nrm * w];
                    painter.add(Shape::convex_polygon(quad, Color32::from_rgba_unmultiplied(120, 120, 128, 70), egui::Stroke::new(1.0, Color32::from_gray(150))));
                    let len_pt = (*end - *start).length();
                    painter.text(b + nrm * 52.0, Align2::CENTER_CENTER, format!("{:.1} cm", len_pt / 72.0 * 2.54), ui_font(13.0), Color32::from_gray(200));
                }
                paint_stroke(&pp, &s, &xf, dark);
            }
            Some(Active::Lasso { page, pts, .. }) => {
                let xf = self.page_xf(view, *page);
                let spts: Vec<Pos2> = pts.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
                dashed_polyline(&painter, &spts, true, egui::Stroke::new(1.5, accent()));
            }
            _ => {}
        }

        // The selection: its outline and handles.
        self.paint_selection(&painter, view);
        self.paint_join_mark(&painter, view);

        // Laser pointer.
        if self.laser_mode == LaserMode::Trail {
            let trail: Vec<(Pos2, f32)> = self
                .laser
                .iter()
                .map(|(page, p, t)| {
                    let xf = self.page_xf(view, *page);
                    (xf.to_screen(p.x, p.y), (1.0 - ((now - t) / 0.7) as f32).clamp(0.0, 1.0))
                })
                .collect();
            for w in trail.windows(2) {
                let a = (w[1].1 * 220.0) as u8;
                painter.line_segment([w[0].0, w[1].0], egui::Stroke::new(5.0 * w[1].1 + 1.0, Color32::from_rgba_unmultiplied(255, 40, 40, a)));
            }
        }
        if self.tool == Tool::Laser {
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| view.contains(*p)) {
                painter.circle_filled(p, 11.0, Color32::from_rgba_unmultiplied(255, 40, 40, 60));
                painter.circle_filled(p, 5.0, Color32::from_rgb(255, 50, 50));
            }
        }
        if !self.laser.is_empty() {
            ctx.request_repaint();
        }

        // Eraser outline.
        if self.tool == Tool::Eraser {
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| view.contains(*p)) {
                let r = (pen_width(self.eraser_step) * ERASER_RADIUS_FACTOR + ERASER_RADIUS_EXTRA) * self.scale_for(view);
                painter.circle_stroke(p, r, egui::Stroke::new(1.2, if dark { Color32::from_gray(220) } else { Color32::from_gray(60) }));
            }
        }

        // The pen held just above the page: where its ink will land.
        if matches!(self.tool, Tool::Pen | Tool::Highlighter) && self.active.is_none() && pen_hovering() {
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| view.contains(*p)) {
                let (c, w) = if self.tool == Tool::Pen {
                    (self.pen_color, pen_width(self.pen_step))
                } else {
                    (self.hl_color, pen_width(self.hl_step) * HIGHLIGHTER_WIDTH_FACTOR)
                };
                let r = (w * self.scale_for(view) / 2.0).max(2.5);
                painter.circle_filled(p, r, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 150));
                painter.circle_stroke(p, r + 1.5, egui::Stroke::new(1.0, if dark { Color32::from_gray(220) } else { Color32::from_gray(60) }));
            }
        }

        // Dropping files: show where they go.
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let target = ctx
                .input(|i| i.pointer.latest_pos())
                .and_then(|p| self.page_at(view, p))
                .unwrap_or(self.current_page(view));
            let r = self.page_xf(view, target).page_rect();
            painter.rect_filled(r, 0.0, accent().gamma_multiply(0.12));
            painter.rect_stroke(r.expand(3.0), 0.0, egui::Stroke::new(3.0, accent()), egui::StrokeKind::Outside);
            let c = r.intersect(view).center();
            let box_r = Rect::from_center_size(c, vec2(300.0, 46.0));
            painter.rect_filled(box_r, 0.0, accent());
            painter.text(c, Align2::CENTER_CENTER, format!("Drop on page {}", target + 1), ui_font(16.0), on_accent());
        }
    }

    fn template_drawing(&mut self, t: &crate::templates::Template) -> Arc<crate::diagram::Drawing> {
        if let Some(d) = self.template_cache.get(t) {
            return d.clone();
        }
        if self.template_cache.len() > 64 {
            self.template_cache.clear();
        }
        let d = Arc::new(crate::templates::render(t));
        self.template_cache.insert(*t, d.clone());
        d
    }

    fn paint_page_content(&mut self, ctx: &egui::Context, painter: &Painter, xf: &Xf, page: usize, thumbnail: bool) {
        let now = ctx.input(|i| i.time);
        match if thumbnail { None } else { self.tidy_frame(page, now) } {
            Some(mid) => {
                // Drawn from the in-between page, then the real one is put back.
                let nb = self.lib.current;
                let real = std::mem::replace(&mut self.lib.notebooks[nb].pages[page], mid);
                self.paint_page_content_now(ctx, painter, xf, page, thumbnail);
                self.lib.notebooks[nb].pages[page] = real;
                ctx.request_repaint();
            }
            None => self.paint_page_content_now(ctx, painter, xf, page, thumbnail),
        }
    }

    /// The page half way through its tidying glide, while it lasts.
    fn tidy_frame(&mut self, page: usize, now: f64) -> Option<Page> {
        if self.lib.eink {
            // No glide on e-ink: the writing is simply in its new place.
            self.tidy_anim = None;
            return None;
        }
        let (id, p, from, at) = self.tidy_anim.as_ref()?;
        if *p != page || *id != self.nb().id {
            return None;
        }
        let t = ((now - at) / TIDY_GLIDE).clamp(0.0, 1.0) as f32;
        let to = self.nb().pages.get(page)?;
        let same_shape = from.strokes.len() == to.strokes.len()
            && from.pictures.len() == to.pictures.len()
            && from.strokes.iter().zip(&to.strokes).all(|(a, b)| a.points.len() == b.points.len());
        if t >= 1.0 || !same_shape {
            self.tidy_anim = None;
            return None;
        }
        let e = 1.0 - (1.0 - t).powi(3);
        let mut mid = to.clone();
        for (m, f) in mid.strokes.iter_mut().zip(&from.strokes) {
            for (q, a) in m.points.iter_mut().zip(&f.points) {
                q.x = a.x + (q.x - a.x) * e;
                q.y = a.y + (q.y - a.y) * e;
            }
        }
        for (m, f) in mid.pictures.iter_mut().zip(&from.pictures) {
            m.x = f.x + (m.x - f.x) * e;
            m.y = f.y + (m.y - f.y) * e;
        }
        Some(mid)
    }

    /// "Tidy pages when turning": pages written on are tidied once they are completely out of
    /// view (or the notebook is closed). Nothing happens while the pen is down.
    fn watch_page_turns(&mut self, view: Option<Rect>, now: f64) {
        if self.active.is_some() || self.edited.is_empty() {
            return;
        }
        let id = self.nb().id.clone();
        // Pages still partly in view don't count as left.
        let shown: Vec<usize> = match view {
            Some(v) => (0..self.nb().pages.len()).filter(|&i| self.page_xf(v, i).page_rect().intersects(v)).collect(),
            None => Vec::new(),
        };
        let left: Vec<(String, usize)> = self.edited.iter().filter(|(n, p)| !(*n == id && shown.contains(p))).cloned().collect();
        if left.is_empty() {
            return;
        }
        self.edited.retain(|e| !left.contains(e));
        if !self.lib.tidy_on_turn {
            return;
        }
        let mut done = Vec::new();
        for (n, page) in left {
            if let Some(nb) = self.lib.notebooks.iter().position(|x| x.id == n) {
                if self.tidy_page(nb, page, now) {
                    done.push(page + 1);
                }
            }
        }
        if view.is_some() && !done.is_empty() {
            let which = done.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
            let pages = if done.len() == 1 { "Page" } else { "Pages" };
            self.show_toast_for(format!("{pages} {which} tidied \u{00b7} Undo puts it back"), now, 2.4);
        }
    }

    /// Levels, lines up and spaces the writing of a page (see `tidy`). False when there was
    /// nothing to do.
    fn tidy_page(&mut self, nb: usize, page: usize, now: f64) -> bool {
        let Some(before) = self.lib.notebooks.get(nb).and_then(|n| n.pages.get(page)).cloned() else { return false };
        let Some(after) = crate::tidy::tidy(&before, self.lib.notebooks[nb].pattern) else { return false };
        self.put_tidied(nb, page, before, after, now);
        true
    }

    /// Whether the selection has something to tidy: writing, or typed text that can go on the
    /// rules. A clean shape has not.
    fn can_tidy_selection(&self) -> bool {
        let Some(sel) = &self.selection else { return false };
        let Some(pg) = self.nb().pages.get(sel.page) else { return false };
        let shape = |s: &Stroke| crate::shapes::editable(&s.points.iter().map(|p| pos2(p.x, p.y)).collect::<Vec<_>>()).is_some();
        let ruled = self.nb().pattern != Pattern::Blank && pg.background.is_none() && pg.template.is_none();
        sel.strokes.iter().filter_map(|&i| pg.strokes.get(i)).any(|s| !shape(s))
            || ruled && sel.pictures.iter().filter_map(|&i| pg.pictures.get(i)).any(|p| p.text.is_some())
    }

    /// Tidies only what is selected; it stays selected.
    fn tidy_selection(&mut self, now: f64) {
        let Some(sel) = self.selection.clone() else { return };
        let Some(before) = self.nb().pages.get(sel.page).cloned() else { return };
        match crate::tidy::tidy_part(&before, self.nb().pattern, &sel.strokes, &sel.pictures) {
            Some(after) => {
                self.put_tidied(self.lib.current, sel.page, before, after, now);
                self.show_toast_for("Tidied \u{00b7} Undo puts it back", now, 2.4);
            }
            None => self.show_toast_for("Nothing to tidy here", now, 1.6),
        }
    }

    fn put_tidied(&mut self, nb: usize, page: usize, before: Page, after: Page, now: f64) {
        self.lib.notebooks[nb].pages[page] = after;
        self.tidy_anim = Some((self.lib.notebooks[nb].id.clone(), page, before.clone(), now));
        let id = self.lib.notebooks[nb].id.clone();
        self.undo.push(UndoEntry { notebook: id, pages: vec![(page, before)] });
        self.dirty = true;
        self.last_change = now;
        self.sync_dirty = true;
        self.lib.notebooks[nb].modified = now_ms();
    }

    fn paint_page_content_now(&mut self, ctx: &egui::Context, painter: &Painter, xf: &Xf, page: usize, thumbnail: bool) {
        let dark = self.lib.dark_mode;
        let nb_idx = self.lib.current;
        let has_pdf = self.lib.notebooks[nb_idx].pages[page].background.is_some();
        if has_pdf {
            // An imported PDF page: plain paper around it, no lines or grid.
            painter.rect_filled(xf.page_rect(), 0.0, display_color(self.lib.notebooks[nb_idx].page_color, dark));
        } else if let Some(t) = self.lib.notebooks[nb_idx].pages[page].template {
            painter.rect_filled(xf.page_rect(), 0.0, display_color(self.lib.notebooks[nb_idx].page_color, dark));
            let d = self.template_drawing(&t);
            crate::diagram::paint(painter, &d, xf.page_rect().min, xf.scale, vec2(PAGE_W, PAGE_H), None, dark);
        } else {
            paint_page_background(painter, xf, &self.lib.notebooks[nb_idx], dark, thumbnail, self.desk.margin);
        }
        if let Some(bg) = self.lib.notebooks[nb_idx].pages[page].background.clone() {
            let r = xf.rect_to_screen(bg.rect());
            if let Some(dr) = self.table_drawing(&bg) {
                // A spreadsheet's table, drawn from its cells.
                crate::diagram::paint(painter, &dr, r.min, xf.scale, vec2(bg.w, bg.h), None, dark);
            } else if let Some(tex) = self.background_texture(ctx, &bg.id, dark) {
                painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        // While the selection is being dragged it is drawn on top of all pages instead.
        let moving = if thumbnail || nb_idx != self.lib.current { None } else { self.moving_selection().filter(|s| s.page == page) };
        let pics: Vec<Picture> = self.lib.notebooks[nb_idx].pages[page]
            .pictures
            .iter()
            .enumerate()
            .filter(|(i, _)| !moving.as_ref().is_some_and(|m| m.pictures.contains(i)))
            .filter(|(i, _)| thumbnail || !self.text_editor.as_ref().is_some_and(|e| e.page == page && e.pic == *i))
            .map(|(_, p)| p.clone())
            .collect();
        let page_bg = display_color(self.lib.notebooks[nb_idx].page_color, dark);
        for pic in &pics {
            let r = xf.rect_to_screen(pic.rect());
            if !painter.clip_rect().intersects(r) {
                continue;
            }
            if let Some(dr) = self.table_drawing(pic) {
                crate::diagram::paint(painter, &dr, r.min, xf.scale, vec2(pic.w, pic.h), Some(page_bg), dark);
                continue;
            }
            if let Some(d) = pic.diagram.as_deref() {
                let dr = self.drawing_for(d, pic.w, pic.h);
                crate::diagram::paint(painter, &dr, r.min, xf.scale, vec2(pic.w, pic.h), Some(page_bg), dark);
                continue;
            }
            if let Some(card) = pic.text.as_deref() {
                self.paint_text_card(painter, card, r, pic.w, xf.scale, dark);
                continue;
            }
            if let Some(tex) = self.texture(ctx, &pic.id) {
                painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                painter.rect_filled(r, 0.0, Color32::from_gray(128));
            }
        }
        // A highlighter being drawn here goes with the page's other highlights.
        let live = if thumbnail { None } else { self.live_stroke(ctx.input(|i| i.time)).filter(|(p, s, _)| *p == page && s.brush == Brush::Highlighter) };
        let pg = &self.lib.notebooks[nb_idx].pages[page];
        let clip = painter.clip_rect();
        let moved = |si: usize| moving.as_ref().is_some_and(|m| m.strokes.contains(&si));
        // Highlighter under the ink, each colour as one layer so overlaps don't darken.
        let mut highlights: Vec<(&Stroke, bool)> = pg.strokes.iter().enumerate().filter(|(si, s)| s.brush == Brush::Highlighter && !moved(*si)).map(|(_, s)| (s, true)).collect();
        if let Some((_, s, _)) = &live {
            highlights.push((s, false));
        }
        crate::see_through::paint_highlighter(painter, xf, dark, &highlights);
        // The small page pictures draw long strokes with a third of their points.
        let solid = |s: &Stroke, xf: &Xf, out: &mut Vec<Shape>| {
            if thumbnail && s.points.len() > 12 {
                let pts: Vec<Pos2> = s.points.iter().step_by(3).chain(s.points.last()).map(|p| xf.to_screen(p.x, p.y)).collect();
                out.push(Shape::line(pts, egui::Stroke::new((s.width * xf.scale).max(0.6), display_color(s.color, dark))));
            } else {
                solid_stroke_shapes(s, xf, dark, out);
            }
        };
        // The rest of the ink, in the order it was drawn: solid ink from the triangles kept from
        // the last frame (see `ink_cache`), see-through ink (faded colours) in between.
        let see_through: Vec<usize> = pg.strokes.iter().enumerate().filter(|(si, s)| s.brush != Brush::Highlighter && !moved(*si) && is_see_through(s)).map(|(si, _)| si).collect();
        let ppp = ctx.pixels_per_point();
        let left_out = |si: usize| {
            if moved(si) {
                1
            } else if is_see_through(&pg.strokes[si]) {
                2
            } else {
                0
            }
        };
        let content = ink_cache::content_key(&pg.strokes, left_out, dark, crate::ink::eink(), thumbnail, ppp);
        let key = (ink_cache::notebook_key(&self.lib.notebooks[nb_idx].id), page, thumbnail);
        let options = ctx.tessellation_options(|o| *o);
        let kept = self.ink_cache.page_ink(key, content, xf, clip, ppp, options, |covers, xf| {
            let mut runs: Vec<Vec<Shape>> = vec![Vec::new()];
            for (si, s) in pg.strokes.iter().enumerate() {
                if s.brush == Brush::Highlighter || moved(si) {
                    continue;
                }
                if is_see_through(s) {
                    runs.push(Vec::new());
                    continue;
                }
                if covers.intersects(s.bounds()) {
                    solid(s, xf, runs.last_mut().expect("a run"));
                }
            }
            runs
        });
        match kept {
            Some(runs) => {
                for (i, run) in runs.into_iter().enumerate() {
                    if !run.is_empty() {
                        painter.add(Shape::Mesh(run));
                    }
                    if let Some(s) = see_through.get(i).and_then(|&si| pg.strokes.get(si)) {
                        if clip.intersects(xf.rect_to_screen(s.bounds())) {
                            paint_stroke(painter, s, xf, dark);
                        }
                    }
                }
            }
            // The zoom is changing: each stroke in view, as it is now.
            None => {
                for (si, s) in pg.strokes.iter().enumerate() {
                    if s.brush == Brush::Highlighter || moved(si) || !clip.intersects(xf.rect_to_screen(s.bounds())) {
                        continue;
                    }
                    if is_see_through(s) {
                        paint_stroke(painter, s, xf, dark);
                    } else {
                        let mut shapes = Vec::new();
                        solid(s, xf, &mut shapes);
                        painter.extend(shapes);
                    }
                }
            }
        }
    }

    /// The ink being drawn as it looks now, and whether it is still settling from the sketch into
    /// a clean shape (just after a hold).
    fn live_stroke(&self, now: f64) -> Option<(usize, Stroke, bool)> {
        let Some(Active::Ink { page, stroke, snap, last, pen, smooth_w, .. }) = &self.active else { return None };
        if let Some(s) = snap {
            let t = if crate::ink::eink() { 1.0 } else { ((now - s.at) / SNAP_MORPH).clamp(0.0, 1.0) as f32 };
            if t < 1.0 {
                let e = 1.0 - (1.0 - t).powi(3);
                let points = s.from.iter().zip(&s.to).map(|(a, b)| {
                    let q = a.lerp(*b, e);
                    InkPoint { x: q.x, y: q.y, w: 1.0 }
                }).collect();
                return Some((*page, Stroke { brush: stroke.brush, color: stroke.color, width: stroke.width, points }, true));
            }
            return Some((*page, stroke.clone(), false));
        }
        let mut s = stroke.clone();
        ink_on_to_pen(&mut s, *last, *pen, *smooth_w);
        Some((*page, s, false))
    }

    /// The pen left the page at `p` (screen): the ink being drawn ends there.
    fn pen_lifted_at(&mut self, p: Pos2, view: Rect) {
        let Some(Active::Ink { page, snap: None, .. }) = &self.active else { return };
        let q = self.page_xf(view, *page).to_page(p);
        if let Some(Active::Ink { pen, .. }) = self.active.as_mut() {
            *pen = q;
        }
    }

    // ------------------------------------------------------------------ bars

    fn add_page(&mut self, view: Option<Rect>, now: f64) {
        let cur = view.map(|v| self.current_page(v)).unwrap_or(0);
        let at = (cur + 1).min(self.nb().pages.len());
        // A page after a planner page shows the next day, week or month; other layouts repeat.
        let template = self.nb().pages.get(cur).and_then(|p| p.template).map(|t| t.next());
        self.nb_mut().pages.insert(at, Page { template, ..Default::default() });
        let id = self.nb().id.clone();
        self.undo.forget(&id);
        self.selection = None;
        self.touch(now);
        self.go_to_page(at, now);
        self.show_toast(format!("Page {} added", at + 1), now);
    }

    fn set_tool(&mut self, tool: Tool) {
        if tool != Tool::Lasso {
            self.selection = None;
        }
        let now = self.last_frame_t;
        self.finish_text(now, false);
        self.tool = tool;
    }

    // ------------------------------------------------------------------ Google Drive sync

    fn sync_label(&self) -> (String, Color32) {
        let Some(sync) = &self.sync else { return (String::new(), accent()) };
        let (busy, err) = sync.shared.lock().map(|s| (s.busy, s.error.is_some())).unwrap_or((false, false));
        if !sync.connected() {
            if busy {
                return ("Connecting…".into(), accent());
            }
            return ("Sync…".into(), accent());
        }
        if busy {
            ("Syncing…".into(), accent())
        } else if err {
            ("Sync problem".into(), Theme::of(self.lib.dark_mode).red)
        } else {
            ("Synced".into(), Theme::of(self.lib.dark_mode).ok)
        }
    }

    fn start_sync(&mut self, now: f64) {
        let Some(sync) = &self.sync else { return };
        let Some(store) = &self.store else { return };
        if !sync.connected() || sync.busy() {
            return;
        }
        store.save(&self.lib);
        self.dirty = false;
        sync.sync(crate::sync::SyncDoc::of(&self.lib), store.pictures_dir(), self.sync_dirty);
        self.sync_dirty = false;
        self.last_sync_try = now;
    }

    /// What the other devices did, put into the notebooks here.
    fn take_synced(&mut self, doc: &crate::sync::SyncDoc, now: f64) {
        // Text or a chart being edited is a change made now, though it's not finished yet.
        let editing = self.text_editor.as_ref().map(|e| (e.page, &e.before)).or(self.chart_editor.as_ref().map(|e| (e.page, &e.before)));
        if editing.is_some_and(|(page, before)| self.nb().pages.get(page).is_some_and(|p| p != before)) {
            self.nb_mut().modified = now_ms();
        }
        let open = (self.nb().id.clone(), self.nb().modified);
        let before: HashMap<String, i64> = self.lib.notebooks.iter().map(|n| (n.id.clone(), n.modified)).collect();
        let changed = crate::sync::merge_into(&mut self.lib, doc);
        self.undo.forget_changed(&before, &self.lib.notebooks);
        if changed {
            self.selection = None;
            self.active = None;
        }
        if !self.lib.notebooks.iter().any(|n| n.id == open.0 && n.modified == open.1) {
            // It's gone, or its pages are others now: nothing goes on by the old page numbers.
            self.text_editor = None;
            self.chart_editor = None;
            self.color_before = None;
            self.selection = None;
            self.active = None;
            self.drop_page_windows();
        }
        self.notebooks_changed(now);
        self.dirty = true;
        self.last_change = now - 2.0;
    }

    /// Once a day, whether there is a newer version; said once, then it stays in Settings.
    fn updates_tick(&mut self, ctx: &egui::Context, now: f64) {
        let answer = self.updates.take();
        if !self.desk.check_updates {
            return;
        }
        let time = now_ms();
        match answer {
            Some(Some(version)) => self.desk.latest_version = version,
            Some(None) => self.desk.updates_checked = time - crate::updates::EVERY + crate::updates::RETRY,
            None => {}
        }
        // Not before the tour is over (the first time the app opens), and never in the tests.
        if self.store.is_some() && self.lib.guide_done && crate::updates::is_due(self.desk.updates_checked, time) {
            self.desk.updates_checked = time;
            let ctx = ctx.clone();
            self.updates.start(move || ctx.request_repaint());
        }
        let Some(version) = self.new_version().map(str::to_owned) else { return };
        // Not in the middle of a stroke, nor over another message.
        if self.desk.told_version != version && self.toast.is_none() && self.active.is_none() {
            self.show_toast_for(format!("Pen Notes {version} is out: get it from Settings"), now, 6.0);
            self.desk.told_version = version;
            ctx.request_repaint();
        }
    }

    /// A version newer than this one, if GitHub told of it.
    fn new_version(&self) -> Option<&str> {
        let v = self.desk.latest_version.as_str();
        (self.desk.check_updates && crate::updates::is_newer(v, crate::updates::THIS)).then_some(v)
    }

    fn sync_tick(&mut self, ctx: &egui::Context, now: f64) {
        let Some(sync) = &mut self.sync else { return };
        let taken = sync.take();
        let connected = sync.connected();
        let busy = sync.busy();
        if let Some(doc) = taken.result {
            self.take_synced(&doc, now);
        }
        if taken.just_connected {
            self.last_sync_try = -1000.0;
            // Back from the browser.
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if taken.lost_access {
            self.show_toast_for("Google Drive sync stopped: connect again from the shelf", now, 5.0);
        }
        // Coming back to the app: fetch what the other devices did. Leaving it: send what was
        // done here.
        let focused = ctx.input(|i| i.focused);
        let came_back = focused && !self.was_focused;
        let leaving = !focused && self.was_focused;
        self.was_focused = focused;
        if leaving {
            // Android may close the app while it's in the background: save now.
            self.save_if_needed(now, true);
            self.save_desk_if_needed(now, true);
        }
        if connected && !busy {
            let settled = self.sync_dirty && now - self.last_change > 4.0 && now - self.last_sync_try > 15.0;
            let due = now - self.last_sync_try > if focused { SYNC_EVERY } else { SYNC_EVERY * 4.0 };
            if settled || due || (came_back && now - self.last_sync_try > 5.0) || (leaving && self.sync_dirty) {
                self.start_sync(now);
            }
        }
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if connected {
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
    }

    /// The sync window. When the app has a sign-in key and isn't connected, connecting starts
    /// straight away: Google's page opens and only asks which account.
    fn open_sync(&mut self) {
        self.sync_dialog = true;
        if let Some(sync) = &self.sync {
            if !sync.connected() && sync.has_key() && !sync.busy() {
                sync.sign_in();
            }
        }
    }

    fn sync_window(&mut self, ctx: &egui::Context) {
        if !self.sync_dialog {
            return;
        }
        let now = ctx.input(|i| i.time);
        let Some(sync) = &mut self.sync else {
            self.sync_dialog = false;
            return;
        };
        let (busy, status, error, code, browser) = match sync.shared.lock() {
            Ok(s) => (s.busy, s.status.clone(), s.error.clone(), s.code.clone(), s.browser.clone()),
            Err(_) => (false, String::new(), None, None, None),
        };
        let connected = sync.connected();
        // A new sign-in code: copy it, and open Google's page a moment later (so there's time to
        // read what's happening).
        if let Some((c, url)) = &code {
            if self.sync_code_seen.as_deref() != Some(c.as_str()) {
                self.sync_code_seen = Some(c.clone());
                ctx.copy_text(c.clone());
                self.sync_open_at = Some((now + 1.5, url.clone()));
            }
        } else if let Some(url) = &browser {
            // Signing in in the browser: open Google's page straight away.
            if self.sync_code_seen.as_deref() != Some(url.as_str()) {
                self.sync_code_seen = Some(url.clone());
                self.sync_open_at = Some((now + 0.2, url.clone()));
            }
        } else {
            self.sync_open_at = None;
        }
        if let Some((at, url)) = self.sync_open_at.clone() {
            if now >= at {
                crate::pdf::open_link(&url);
                self.sync_open_at = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
            }
        }
        // No key yet: look for the file Google gives (in Downloads), now and every few seconds.
        if !sync.has_key() && now - self.key_file_checked > 3.0 {
            self.key_file_checked = now;
            self.key_file = crate::sync::find_key_file();
        }
        if !sync.has_key() {
            ctx.request_repaint_after(std::time::Duration::from_secs(3));
        }
        let key_file = self.key_file.clone();
        let mut close = false;
        let mut sync_now = false;
        let key_edit = &mut self.sync_key_edit;
        let link = |ui: &mut Ui, text: &str, url: &str| {
            if ui.link(text).on_hover_text(url).clicked() {
                crate::pdf::open_link(url);
            }
        };
        let modal = modal(ctx, "sync").show(ctx, |ui| {
            ui.set_width(fit(ui.ctx(), 460.0));
            ui.heading("Sync with Google Drive");
            ui.add_space(4.0);
            if connected {
                ui.label("Connected. Your notebooks, folders and pictures are kept the same on every device connected to the same Google account (for example this computer and your tablet).");
                ui.add_space(6.0);
                let last = sync.cfg.last_sync;
                let when = if last == 0 {
                    "Not synced yet.".to_owned()
                } else {
                    match (now_ms() - last) / 60_000 {
                        0 => "In step with Google Drive.".to_owned(),
                        1 => "Last synced 1 minute ago.".to_owned(),
                        m if m < 120 => format!("Last synced {m} minutes ago."),
                        m => format!("Last synced {} hours ago.", m / 60),
                    }
                };
                ui.label(if busy { status.clone() } else { when });
                ui.small("It syncs by itself: a few seconds after you write, when you come back to the app, and every minute or so while it's open.");
            } else if let Some((c, url)) = &code {
                ui.label("Google's page opens in your browser and the code is already copied: paste it there, choose your Google account and allow access. Then come back here.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(c).size(34.0).strong().monospace());
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(c.clone());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(url).color(accent()));
                    if ui.button("Open the page again").clicked() {
                        ui.ctx().copy_text(c.clone());
                        crate::pdf::open_link(url);
                    }
                });
                ui.small("You can also type the code on another phone or computer, at the same address.");
                ui.add_space(2.0);
                ui.small(&status);
            } else if let Some(url) = &browser {
                ui.label("Google's page is open in your browser: choose your Google account and allow access. Pen Notes connects by itself, then you can come back here.");
                ui.add_space(6.0);
                if ui.button("Open Google's page again").clicked() {
                    crate::pdf::open_link(url);
                }
                ui.add_space(4.0);
                ui.small("Your notes will be kept in a \"Pen Notes\" folder in your Google Drive. The app can only see the files it makes itself.");
                ui.small(&status);
            } else if busy {
                ui.label(&status);
            } else if sync.has_key() {
                ui.label("Connect your Google account to keep the same notes on this device and your others. The notes are kept in a \"Pen Notes\" folder in your Google Drive; the app can only see the files it made itself.");
            } else {
                ui.label("To talk to Google Drive, the app needs a sign-in key: free, made once in Google Cloud (about 10 minutes), then used on all your devices.");
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("1.");
                    link(ui, "Turn on the Google Drive API", "https://console.cloud.google.com/apis/library/drive.googleapis.com");
                    ui.label("(make a project when asked).");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("2.");
                    link(ui, "Set up the sign-in screen", "https://console.cloud.google.com/apis/credentials/consent");
                    ui.label("(External, with your Gmail address as a test user). Then, under Audience, press \"Publish app\", or Google signs you out every 7 days.");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("3.");
                    link(ui, "Create an OAuth client ID", "https://console.cloud.google.com/apis/credentials/oauthclient");
                    ui.label("of type \"Desktop app\", and download its JSON file.");
                });
                ui.add_space(6.0);
                match &key_file {
                    Some((path, _, _)) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        ui.label(egui::RichText::new(format!("\u{2714} Found the key file: {name}")).color(Theme::of(ui.visuals().dark_mode).ok));
                    }
                    None => {
                        ui.small(if cfg!(target_os = "android") {
                            "Pen Notes finds that file by itself in Download (or send it to this tablet). Or paste the two values:"
                        } else {
                            "Pen Notes finds that file by itself in Downloads, or drop it on this window. Or paste the two values:"
                        });
                        #[cfg(target_os = "android")]
                        if !crate::android_files::has_access() && ui.small_button("Allow Pen Notes to look in Download").clicked() {
                            crate::android_files::open_settings();
                        }
                        ui.horizontal(|ui| {
                            ui.label("Client ID");
                            text_field(ui, &mut key_edit.0, 320.0, false);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Client secret");
                            text_field(ui, &mut key_edit.1, 300.0, true);
                        });
                    }
                }
            }
            if let Some(e) = &error {
                ui.add_space(4.0);
                ui.colored_label(Theme::of(ui.visuals().dark_mode).red, e);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
                if connected {
                    if ui.add_enabled(!busy, egui::Button::new("Sync now")).clicked() {
                        sync_now = true;
                    }
                    if ui.add_enabled(!busy, egui::Button::new("Disconnect")).clicked() {
                        sync.disconnect();
                    }
                } else if code.is_some() || browser.is_some() {
                    if ui.button("Cancel").clicked() {
                        sync.cancel_sign_in();
                    }
                } else if !busy {
                    let typed = !key_edit.0.trim().is_empty() && !key_edit.1.trim().is_empty();
                    let can = sync.has_key() || typed || key_file.is_some();
                    let label = if !sync.has_key() && key_file.is_some() { "Use this key and connect" } else { "Connect Google Drive" };
                    if ui.add_enabled(can, egui::Button::new(egui::RichText::new(label).color(accent()))).clicked() {
                        if !sync.has_key() {
                            match &key_file {
                                Some((_, id, secret)) if !typed => sync.set_key(id, secret),
                                _ => sync.set_key(&key_edit.0, &key_edit.1),
                            }
                        }
                        sync.sign_in();
                    }
                    if sync.has_key() && crate::sync::built_in_client().is_none() && ui.small_button("Change key").clicked() {
                        *key_edit = (String::new(), String::new());
                        sync.set_key("", "");
                    }
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if close {
            self.sync_dialog = false;
        }
        if sync_now {
            self.start_sync(now);
        }
    }

    /// A key file from Google dropped on the window: use it and start connecting.
    fn take_key_drop(&mut self, ctx: &egui::Context) -> bool {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let key = dropped.iter().filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))).find_map(|f| {
            let text = match f.bytes() {
                Ok(b) => String::from_utf8(b.to_vec()).ok(),
                Err(_) => std::fs::read_to_string(f.path()).ok(),
            }?;
            crate::sync::parse_key(&text)
        });
        let Some((id, secret)) = key else { return false };
        let Some(sync) = &mut self.sync else { return false };
        if !sync.connected() {
            sync.set_key(&id, &secret);
            sync.sign_in();
        }
        self.sync_dialog = true;
        true
    }

    fn export_pdf(&mut self, nb: &Notebook, pages: &[usize], opts: crate::pdf::PdfOptions, base: &str) -> std::io::Result<(PathBuf, bool)> {
        let dirs = crate::pdf::export_dirs();
        let store = self.store.clone();
        let mem = &self.pictures_mem;
        let bytes = crate::pdf::notebook_pdf(nb, pages, opts, |id| {
            let img = match mem.get(id) {
                Some(i) => i.clone(),
                None => decode_png(&std::fs::read(store.as_ref()?.picture_path(id)).ok()?)?,
            };
            let rgba = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            Some(crate::pdf::Pixels { w: img.size[0], h: img.size[1], rgba })
        });
        let base = if base.trim().is_empty() { nb.name.as_str() } else { base.trim() };
        let name = if pages.len() == 1 && nb.pages.len() > 1 { format!("{} - page {}", base, pages[0] + 1) } else { base.to_owned() };
        // The first folder that takes the file (on Android, Download needs a permission).
        let mut failed = std::io::Error::other("no folder to save it in");
        for (k, dir) in dirs.iter().enumerate() {
            let path = crate::pdf::free_path(dir, &name);
            match std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, &bytes)) {
                Ok(()) => return Ok((path, k > 0)),
                Err(e) if k == 0 => failed = e,
                Err(_) => {}
            }
        }
        Err(failed)
    }

    /// Saves what the window "Save as PDF" asked for, and says where it is.
    fn export_all(&mut self, notebooks: &[String], pages: Option<Vec<usize>>, opts: crate::pdf::PdfOptions, now: f64) {
        let base = if notebooks.len() == 1 { self.export_name.clone() } else { String::new() };
        let (mut saved, mut n_pages, mut failed) = (Vec::new(), 0, Vec::new());
        for id in notebooks {
            let Some(nb) = self.lib.notebooks.iter().find(|n| n.id == *id).cloned() else { continue };
            let pages = pages.clone().unwrap_or_else(|| (0..nb.pages.len()).collect());
            n_pages += pages.len();
            match self.export_pdf(&nb, &pages, opts, &base) {
                Ok(done) => saved.push(done),
                Err(e) => failed.push(format!("\u{201c}{}\u{201d} as PDF: {e}", nb.name)),
            }
        }
        let Some((path, fallback)) = saved.last().cloned() else {
            if let Some(why) = failed.first() {
                self.show_toast_for(format!("Couldn't save {why}"), now, 5.0);
            }
            return;
        };
        let folder = path.parent().map(crate::pdf::folder_name).unwrap_or_default();
        let hint = if fallback { " (allow file access in the Save as PDF window to save in Download)" } else { "" };
        let what = if notebooks.len() > 1 {
            let n = saved.len();
            let lost = if failed.is_empty() { String::new() } else { format!(". {} couldn't be saved: {}", failed.len(), failed[0]) };
            format!("{n} notebook{} saved as PDF in {folder}{lost}", if n == 1 { "" } else { "s" })
        } else {
            let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            format!("Exported {n_pages} page{} to {folder}: {file}", if n_pages == 1 { "" } else { "s" })
        };
        self.show_toast_for(format!("{what}{hint}"), now, if fallback { 6.0 } else { 3.0 });
        #[cfg(not(target_os = "android"))]
        if self.open_after_export && saved.len() == 1 {
            crate::pdf::open_on_computer(&path, false);
        }
        self.last_pdf = Some(path);
    }

    /// Opens the window "Save as PDF" for these notebooks, or for one page of the one in use.
    fn save_as_pdf(&mut self, notebooks: Vec<String>, page: Option<usize>) {
        let now = self.last_frame_t;
        self.finish_text(now, false);
        let name = notebooks.first().and_then(|id| self.lib.notebooks.iter().find(|n| n.id == *id)).map(|n| n.name.clone());
        let Some(name) = name else { return };
        self.export_name = name;
        let here = matches!(self.screen, Screen::Editor) && notebooks == [self.nb().id.clone()];
        let current = if here { self.current_page(self.last_view) } else { 0 };
        let opts = crate::pdf::PdfOptions { background_color: true, background_pattern: true, margin: self.desk.margin };
        self.exporting = Some(Exporting { opts, notebooks, page, current });
    }

    /// Only its button or Escape close it: a tap beside it doesn't, so it isn't missed.
    fn notice_window(&mut self, ctx: &egui::Context) {
        let Some(text) = &self.notice else { return };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        modal(ctx, "notice").show(ctx, |ui| {
            ui.set_width(fit(ui.ctx(), 420.0));
            ui.heading("Your notebooks couldn't be opened");
            ui.add_space(4.0);
            ui.add(egui::Label::new(text).wrap().selectable(true));
            ui.add_space(12.0);
            close |= primary_button(ui, "OK").clicked();
        });
        if close {
            self.notice = None;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(mut ex) = self.exporting.take() {
            let several = ex.notebooks.len() > 1;
            let pages: Vec<bool> = self.lib.notebooks.iter().find(|n| n.id == ex.notebooks[0]).map(|n| n.pages.iter().map(|p| p.flagged).collect()).unwrap_or_default();
            let total = pages.len();
            let cur = ex.page.unwrap_or(ex.current).min(total.saturating_sub(1));
            let mut keep = true;
            // The pages to save (`Some(None)`: all of them).
            let mut go: Option<Option<Vec<usize>>> = None;
            let modal = modal(ctx, "export").show(ctx, |ui| {
                ui.set_width(fit(ui.ctx(), 340.0));
                ui.heading(match ex.page {
                    Some(p) => format!("Save page {} as PDF", p + 1),
                    None if several => format!("Save {} notebooks as PDF", ex.notebooks.len()),
                    None => "Save as PDF".into(),
                });
                ui.add_space(6.0);
                if several {
                    ui.small("One file for each notebook.");
                } else {
                    ui.horizontal(|ui| {
                        ui.label("File name");
                        text_field(ui, &mut self.export_name, 240.0, false);
                    });
                }
                ui.add_space(4.0);
                tick(ui, &mut ex.opts.background_color, "Keep the page colour");
                tick(ui, &mut ex.opts.background_pattern, "Keep lines, grids and layouts");
                #[cfg(not(target_os = "android"))]
                tick(ui, &mut self.open_after_export, "Open the PDF when it's saved");
                #[cfg(target_os = "android")]
                {
                    ui.add_space(4.0);
                    if crate::android_files::has_access() {
                        ui.small("Saved in Download \u{203a} Pen Notes.");
                    } else {
                        ui.small("To save in Download \u{203a} Pen Notes, Pen Notes needs\n\"All files access\" (otherwise: Android \u{203a} data).");
                        if ui.small_button("Allow\u{2026}").clicked() {
                            crate::android_files::open_settings();
                        }
                    }
                }
                ui.add_space(8.0);
                let flagged: Vec<usize> = (0..total).filter(|&i| pages[i]).collect();
                if ex.page.is_none() && !several && !flagged.is_empty() && flagged.len() < total {
                    let text = if flagged.len() == 1 { format!("Only the flagged page ({})", flagged[0] + 1) } else { format!("Only the {} flagged pages", flagged.len()) };
                    if ui.button(text).clicked() {
                        go = Some(Some(flagged));
                    }
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                    if ex.page.is_some() {
                        if primary_button(ui, "Save").clicked() {
                            go = Some(Some(vec![cur]));
                        }
                        return;
                    }
                    if !several && total > 1 && ui.button(format!("Only page {}", cur + 1)).clicked() {
                        go = Some(Some(vec![cur]));
                    }
                    let all = if several { "Save".to_owned() } else if total == 1 { "Save the page".to_owned() } else { format!("All {total} pages") };
                    if primary_button(ui, &all).clicked() {
                        go = Some(None);
                    }
                });
            });
            if modal.should_close() {
                keep = false;
            }
            if let Some(pages) = go {
                self.export_all(&ex.notebooks, pages, ex.opts, now);
                keep = false;
            }
            if keep {
                self.exporting = Some(ex);
            }
        }
        if let Some((id, mut name)) = self.renaming.take() {
            let mut keep = true;
            let modal = modal(ctx, "rename").show(ctx, |ui| {
                ui.set_width(fit(ui.ctx(), 300.0));
                ui.heading("Notebook name");
                let r = ui.text_edit_singleline(&mut name);
                crate::keyboard::note(ui.ctx(), &r, &name, crate::keyboard::Kind::Line);
                text_menu(&r, &mut name, false, true);
                focus_once(ui, &r);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.button("Save").clicked() || enter {
                        if let Some(nb) = self.lib.notebooks.iter_mut().find(|n| n.id == id && !name.trim().is_empty()) {
                            nb.name = name.trim().to_owned();
                            nb.modified = now_ms();
                            self.sync_dirty = true;
                            self.dirty = true;
                            self.last_change = now;
                        }
                        keep = false;
                    }
                });
            });
            if modal.should_close() {
                keep = false;
            }
            if keep {
                self.renaming = Some((id, name));
            }
        }
        if let Some((id, mut name)) = self.renaming_folder.take() {
            let mut keep = true;
            let modal = modal(ctx, "rename-folder").show(ctx, |ui| {
                ui.set_width(fit(ui.ctx(), 300.0));
                ui.heading("Rename folder");
                let r = ui.text_edit_singleline(&mut name);
                crate::keyboard::note(ui.ctx(), &r, &name, crate::keyboard::Kind::Line);
                text_menu(&r, &mut name, false, true);
                focus_once(ui, &r);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.button("Save").clicked() || enter {
                        if let Some(f) = self.lib.folders.iter_mut().find(|f| f.id == id) {
                            if !name.trim().is_empty() {
                                f.name = name.trim().to_owned();
                                f.modified = now_ms();
                                self.dirty = true;
                                self.sync_dirty = true;
                                self.last_change = now;
                            }
                        }
                        keep = false;
                    }
                });
            });
            if modal.should_close() {
                keep = false;
            }
            if keep {
                self.renaming_folder = Some((id, name));
            }
        }
        self.sync_window(ctx);
        self.settings_window(ctx);
        if let Some(c) = self.confirm.take() {
            let (title, text) = match &c {
                Confirm::DeleteFolder(id) => (
                    format!("Delete the folder \u{201c}{}\u{201d}?", self.lib.folder(id).map(|f| f.name.as_str()).unwrap_or("")),
                    "The notebooks and folders inside it are kept: they move up one level.",
                ),
                Confirm::DeletePage(i) => (format!("Delete page {}?", i + 1), "It will be permanently deleted."),
                Confirm::ClearPage(i) => (format!("Clear page {}?", i + 1), "All ink and pictures on this page will be removed. You can undo this."),
                Confirm::DeleteNotebooks(ids) => match ids.as_slice() {
                    [id] => (
                        format!("Delete \u{201c}{}\u{201d}?", self.lib.notebooks.iter().find(|n| n.id == *id).map(|n| n.name.as_str()).unwrap_or("")),
                        "It will be permanently deleted.",
                    ),
                    _ => (format!("Delete {} notebooks?", ids.len()), "They will be permanently deleted."),
                },
            };
            let yes = if matches!(c, Confirm::ClearPage(_)) { "Clear" } else { "Delete" };
            let mut answer: Option<bool> = None;
            let modal = modal(ctx, "confirm").show(ctx, |ui| {
                ui.set_width(fit(ui.ctx(), 300.0));
                ui.heading(title);
                ui.label(text);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                    if ui.button(egui::RichText::new(yes).color(Theme::of(ui.visuals().dark_mode).red)).clicked() {
                        answer = Some(true);
                    }
                });
            });
            if modal.should_close() && answer.is_none() {
                answer = Some(false);
            }
            match answer {
                None => self.confirm = Some(c),
                Some(false) => {}
                Some(true) => match c {
                    Confirm::DeleteFolder(id) => {
                        let parent = self.lib.folder(&id).and_then(|f| f.parent.clone());
                        let ms = now_ms();
                        for nb in &mut self.lib.notebooks {
                            if nb.folder.as_deref() == Some(id.as_str()) {
                                nb.folder = parent.clone();
                                nb.modified = ms;
                            }
                        }
                        for f in &mut self.lib.folders {
                            if f.parent.as_deref() == Some(id.as_str()) {
                                f.parent = parent.clone();
                                f.modified = ms;
                            }
                        }
                        self.lib.folders.retain(|f| f.id != id);
                        self.lib.forget(&id);
                        if self.shelf.folder().as_deref() == Some(id.as_str()) {
                            self.shelf.at = parent.map_or(shelf::Where::All, shelf::Where::Folder);
                        }
                        self.touch_local(now);
                        self.sync_dirty = true;
                    }
                    Confirm::DeletePage(i) => {
                        let nb = self.nb_mut();
                        if i < nb.pages.len() {
                            nb.pages.remove(i);
                            if nb.pages.is_empty() {
                                nb.pages.push(Page::default());
                            }
                        }
                        let id = self.nb().id.clone();
                        self.undo.forget(&id);
                        self.selection = None;
                        self.touch(now);
                    }
                    Confirm::ClearPage(i) => {
                        if i < self.nb().pages.len() {
                            let before = self.nb().pages[i].clone();
                            let pg = &mut self.nb_mut().pages[i];
                            pg.strokes.clear();
                            pg.pictures.clear();
                            self.push_undo(i, before);
                            self.selection = None;
                            self.touch(now);
                        }
                    }
                    Confirm::DeleteNotebooks(ids) => {
                        shelf::delete_books(&mut self.lib, &ids);
                        for id in &ids {
                            self.undo.forget(id);
                        }
                        self.shelf.leave();
                        self.sync_dirty = true;
                        self.notebooks_changed(now);
                        self.touch_local(now);
                    }
                },
            }
        }
    }

    fn paint_toast(&mut self, ui: &mut Ui, view: Rect, now: f64) {
        let Some((text, t)) = self.toast.clone() else { return };
        let age = now - t;
        if age > 3.0 {
            self.toast = None;
            return;
        }
        // It shows, stays still and goes when its time is up: no sliding or fading (and no
        // frames drawn meanwhile but the one that takes it away).
        let wrap = (view.width() - 100.0).max(160.0);
        let galley = ui.painter().layout(text, ui_font(14.0), Color32::WHITE, wrap);
        let r = Rect::from_center_size(pos2(view.center().x, view.bottom() - 35.0 - galley.size().y / 2.0), galley.size() + vec2(40.0, 18.0));
        let look = Theme::of(self.lib.dark_mode);
        ui.painter().rect_filled(r, 0.0, look.bubble);
        ui.painter().circle_filled(pos2(r.left() + 16.0, r.top() + 9.0 + 8.5), 3.5, look.bubble_accent);
        ui.painter().galley(r.min + vec2(28.0, 9.0), galley, Color32::WHITE);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((3.0 - age).max(0.0) + 0.02));
    }

    /// Screenshot test: gestures made with a pretend pen (page points).
    fn test_pen(&mut self, ctx: &egui::Context, what: &str) {
        let wobble = |pts: Vec<Pos2>, k: f32| -> Vec<Pos2> { pts.into_iter().enumerate().map(|(i, p)| p + vec2((i as f32 * 1.7).sin() * k, (i as f32 * 2.3).cos() * k)).collect() };
        let lerp = |a: Pos2, b: Pos2, n: usize| -> Vec<Pos2> { (0..=n).map(|k| a.lerp(b, k as f32 / n as f32)).collect() };
        let path = |c: &[Pos2], per: usize| -> Vec<Pos2> {
            let mut v = Vec::new();
            for w in c.windows(2) {
                v.extend(lerp(w[0], w[1], per).into_iter().take(per));
            }
            v.push(c[c.len() - 1]);
            v
        };
        if what == "pull" {
            // A rectangle pulled out by its corner, a line pulled down, and a circle still held.
            let rect = wobble(path(&[pos2(70.0, 90.0), pos2(250.0, 94.0), pos2(248.0, 190.0), pos2(72.0, 188.0), pos2(70.0, 96.0)], 20), 1.5);
            let end = *rect.last().unwrap();
            self.test_gesture(ctx, 0, &rect, &lerp(end, end + vec2(-30.0, -36.0), 12), true);
            let line = wobble(lerp(pos2(310.0, 110.0), pos2(520.0, 116.0), 40), 1.2);
            let end = *line.last().unwrap();
            self.test_gesture(ctx, 0, &line, &lerp(end, end + vec2(20.0, 84.0), 12), true);
            let ring: Vec<Pos2> = (0..=64).map(|i| {
                let a = -0.8 + i as f32 / 64.0 * 6.45;
                pos2(170.0 + 70.0 * a.cos(), 420.0 + 62.0 * a.sin())
            }).collect();
            let ring = wobble(ring, 2.0);
            let end = *ring.last().unwrap();
            self.test_gesture(ctx, 0, &ring, &lerp(end, end + vec2(60.0, -10.0), 12), false);
        }
        if what == "tidy" {
            // The same untidy notes on both pages; then the left one is tidied.
            let lines: [(f32, f32, f32, &[usize]); 6] = [
                (62.0, 104.0, -3.0, &[5, 3, 6]),
                (67.0, 133.0, 0.0, &[4, 6, 2]),
                (57.0, 160.0, 2.2, &[3, 5, 4]),
                (96.0, 197.0, 0.0, &[4, 3]),
                (93.0, 221.0, -1.5, &[2, 5, 3]),
                (61.0, 262.0, -2.5, &[6, 2, 4]),
            ];
            for page in 0..2 {
                for (x, y, deg, words) in lines {
                    let (s, c) = (deg as f32).to_radians().sin_cos();
                    let mut cx = x;
                    for &n in words {
                        let w: Vec<Pos2> = Self::test_word(cx, y, n, 14.0)
                            .into_iter()
                            .map(|p| {
                                let d = p - pos2(x, y);
                                pos2(x + d.x * c - d.y * s, y + d.x * s + d.y * c)
                            })
                            .collect();
                        self.test_gesture(ctx, page, &wobble(w, 0.3), &[], true);
                        cx += n as f32 * std::f32::consts::TAU * 0.18 * 14.0 + 11.0;
                    }
                }
                // A box with a word in it, and a line under it.
                let frame = wobble(path(&[pos2(300.0, 300.0), pos2(470.0, 303.0), pos2(468.0, 392.0), pos2(302.0, 390.0), pos2(300.0, 302.0)], 24), 0.8);
                self.test_gesture(ctx, page, &frame, &[], true);
                self.test_gesture(ctx, page, &wobble(Self::test_word(350.0, 352.0, 4, 14.0), 0.3), &[], true);
                for (x, n) in [(58.0, 5), (150.0, 4)] {
                    self.test_gesture(ctx, page, &wobble(Self::test_word(x, 437.0, n, 14.0), 0.3), &[], true);
                }
            }
            let now = ctx.input(|i| i.time);
            let nb = self.lib.current;
            if self.tidy_page(nb, 0, now) {
                self.show_toast_for("Page tidied \u{00b7} Undo puts it back", now, 2.4);
            }
            // The screenshot shows where everything ended up, not the glide.
            self.tidy_anim = None;
        }
        if what == "tidy-part" {
            // The same crooked lines and typed text on both pages; on the left the second line and
            // the text are tidied, on the right they are only selected.
            for page in 0..2 {
                for (y, slope) in [(110.0, 0.05), (175.0, -0.06), (300.0, 0.04)] {
                    for (k, n) in [5, 4, 6].into_iter().enumerate() {
                        let x = 70.0 + 95.0 * k as f32;
                        let w = Self::test_word(x, y, n, 14.0).into_iter().map(|p| pos2(p.x, p.y + slope * (p.x - 70.0))).collect();
                        self.test_gesture(ctx, page, &wobble(w, 0.3), &[], true);
                    }
                }
                let card = TextCard::new("Typed: bring the book\nand the pen");
                let h = crate::text::height(&card, 200.0);
                self.nb_mut().pages[page].pictures.push(Picture { id: new_id(), x: 70.0, y: 215.0, w: 200.0, h, diagram: None, text: Some(Box::new(card)), table: None });
                self.selection = Some(Selection { page, strokes: vec![3, 4, 5], pictures: vec![0], joined: false });
                if page == 0 {
                    self.tidy_selection(ctx.input(|i| i.time));
                    self.tidy_anim = None;
                }
            }
        }
        if what == "math" {
            // The same formulas on both pages, a little off the rules: a fraction written one over
            // the other, an exponent that doesn't reach the letters, a sum with its limits. Then the
            // left page is tidied.
            for page in 0..2 {
                let mut put = |app: &mut Self, pts: Vec<Pos2>| app.test_gesture(ctx, page, &wobble(pts, 0.3), &[], true);
                put(self, Self::test_word(62.0, 101.0, 5, 14.0));
                put(self, Self::test_word(160.0, 101.0, 3, 14.0));
                // y = (ab)/(cd) + x
                put(self, Self::test_word(62.0, 150.0, 1, 14.0));
                put(self, lerp(pos2(86.0, 147.0), pos2(98.0, 147.0), 8));
                put(self, lerp(pos2(86.0, 153.0), pos2(98.0, 153.0), 8));
                put(self, Self::test_word(110.0, 135.0, 2, 12.0));
                put(self, lerp(pos2(105.0, 149.0), pos2(147.0, 150.0), 20));
                put(self, Self::test_word(110.0, 163.0, 2, 12.0));
                put(self, lerp(pos2(155.0, 150.0), pos2(167.0, 150.0), 8));
                put(self, lerp(pos2(161.0, 144.0), pos2(161.0, 156.0), 8));
                put(self, Self::test_word(175.0, 150.0, 1, 14.0));
                // E = mc², the 2 clear of the letters
                put(self, Self::test_word(62.0, 205.0, 1, 14.0));
                put(self, lerp(pos2(86.0, 202.0), pos2(98.0, 202.0), 8));
                put(self, lerp(pos2(86.0, 208.0), pos2(98.0, 208.0), 8));
                put(self, Self::test_word(108.0, 205.0, 2, 14.0));
                put(self, Self::test_word(143.0, 193.0, 1, 8.0));
                // A sum, its limits over and under it, and what is summed
                put(self, path(&[pos2(78.0, 251.0), pos2(62.0, 251.0), pos2(71.0, 262.0), pos2(62.0, 273.0), pos2(78.0, 273.0)], 10));
                put(self, Self::test_word(66.0, 243.0, 1, 8.0));
                put(self, Self::test_word(62.0, 281.0, 2, 7.0));
                put(self, Self::test_word(86.0, 262.0, 3, 14.0));
                put(self, Self::test_word(62.0, 318.0, 4, 14.0));
                put(self, Self::test_word(145.0, 318.0, 5, 14.0));
            }
            let now = ctx.input(|i| i.time);
            let nb = self.lib.current;
            if self.tidy_page(nb, 0, now) {
                self.show_toast_for("Page tidied \u{00b7} Undo puts it back", now, 2.4);
            }
            self.tidy_anim = None;
        }
        if what == "math-scribble" {
            // Left: formulas scribbled out (a fraction back and forth, an equation up and down),
            // an "m" written on a fraction bar, and a wave drawn across an axis through points.
            // Right: the same before the scribbles.
            for page in [1, 0] {
                let mut put = |app: &mut Self, pts: Vec<Pos2>| app.test_gesture(ctx, page, &wobble(pts, 0.3), &[], true);
                put(self, Self::test_word(80.0, 95.0, 2, 12.0));
                put(self, lerp(pos2(75.0, 109.0), pos2(117.0, 110.0), 20));
                put(self, Self::test_word(80.0, 123.0, 2, 12.0));
                put(self, Self::test_word(70.0, 190.0, 1, 14.0));
                put(self, lerp(pos2(92.0, 190.0), pos2(104.0, 190.0), 8));
                put(self, lerp(pos2(114.0, 182.0), pos2(113.0, 197.0), 10));
                put(self, lerp(pos2(124.0, 186.0), pos2(136.0, 186.0), 8));
                put(self, lerp(pos2(124.0, 193.0), pos2(136.0, 193.0), 8));
                put(self, Self::test_word(144.0, 190.0, 1, 14.0));
                put(self, lerp(pos2(300.0, 120.0), pos2(331.0, 120.0), 16));
                put(self, lerp(pos2(300.0, 220.0), pos2(520.0, 220.0), 60));
                for x in [340.0, 380.0, 420.0, 460.0] {
                    put(self, vec![pos2(x - 0.6, 219.6), pos2(x + 0.6, 220.4)]);
                }
                if page == 0 {
                    let zig: Vec<Pos2> = (0..=12).map(|k| pos2(if k % 2 == 0 { 70.0 } else { 123.0 }, 85.0 + k as f32 * 4.0)).collect();
                    put(self, path(&zig, 12));
                    let updown: Vec<Pos2> = (0..=22).map(|k| pos2(64.0 + k as f32 * 4.6, if k % 2 == 0 { 177.0 } else { 204.0 })).collect();
                    put(self, path(&updown, 8));
                }
                // The m, its feet through the bar.
                put(self, path(&[pos2(302.0, 108.0), pos2(302.0, 123.0), pos2(302.0, 112.0), pos2(309.0, 105.0), pos2(316.0, 112.0), pos2(316.0, 123.0), pos2(316.0, 112.0), pos2(323.0, 105.0), pos2(330.0, 112.0), pos2(330.0, 123.0)], 8));
                let wave: Vec<Pos2> = (0..=180).map(|i| {
                    let x = 310.0 + i as f32;
                    pos2(x, 220.0 - 26.0 * ((x - 340.0) / 80.0 * std::f32::consts::TAU).sin())
                }).collect();
                put(self, wave);
            }
        }
        if what == "text" {
            // A finished text box under some handwriting, and a second one being typed.
            self.pick_tool(Tool::Text);
            let now = ctx.input(|i| i.time);
            self.test_gesture(ctx, 0, &wobble(Self::test_word(72.0, 92.0, 7, 15.0), 0.3), &[], true);
            self.new_text_at(0, pos2(70.0, 128.0));
            if let Some(ed) = self.text_editor.as_mut() {
                ed.text = "# Lecture 4\nTyped notes sit right on the page, next to the handwriting.\n- tap the page with the T tool and type\n- tap the text again to change it\n[ ] read chapter 5\n[x] hand in the lab report".into();
            }
            self.finish_text(now, false);
            self.pen_color = PEN_COLORS[2];
            self.new_text_at(0, pos2(70.0, 330.0));
            if let Some(ed) = self.text_editor.as_mut() {
                ed.text = "Questions for Friday".into();
            }
        }
        if what == "lift" {
            // Quick strokes; a small red dot marks where the pen left the page each time.
            for k in 0..6 {
                let y = 110.0 + k as f32 * 34.0;
                let pts: Vec<Pos2> = (0..=18).map(|i| {
                    let t = i as f32 / 18.0;
                    pos2(80.0 + t * 200.0, y + (t * 9.0).sin() * 9.0 * (1.0 - t * 0.5))
                }).collect();
                self.pen_brush = if k % 2 == 0 { Brush::Felt } else { Brush::Fountain };
                self.test_gesture(ctx, 0, &pts, &[], true);
                let end = *pts.last().unwrap();
                self.nb_mut().pages[0].strokes.push(Stroke { brush: Brush::Felt, color: [220, 40, 40, 255], width: 2.2, points: vec![InkPoint { x: end.x, y: end.y, w: 1.0 }] });
            }
        }
        if what == "scribble" {
            // Two lines of pretend writing; a word on the first is scribbled out, one on the
            // second is circled twice (and stays).
            let (y1, y2) = (119.0, 119.0 + 2.0 * crate::model::LINE_SPACING);
            let words = [(70.0, y1, 5), (160.0, y1, 4), (236.0, y1, 6), (70.0, y2, 3), (124.0, y2, 5), (214.0, y2, 4)];
            for (x, y, n) in words {
                self.test_gesture(ctx, 0, &wobble(Self::test_word(x, y, n, 15.0), 0.35), &[], true);
            }
            let mut zig = Vec::new();
            for k in 0..=9 {
                let x = if k % 2 == 0 { 154.0 } else { 222.0 };
                zig.push(pos2(x + k as f32 * 0.8, y1 - 12.0 + k as f32 * 2.7));
            }
            self.test_gesture(ctx, 0, &wobble(path(&zig, 10), 0.8), &[], true);
            let ring: Vec<Pos2> = (0..=120).map(|i| {
                let a = 0.4 + i as f32 / 120.0 * std::f32::consts::TAU * 1.9;
                pos2(150.0 + 46.0 * a.cos(), y2 + 15.0 * a.sin())
            }).collect();
            self.test_gesture(ctx, 0, &wobble(ring, 0.8), &[], true);
        }
    }

    /// Pretend handwriting: a word as one looping stroke, `loops` letters `h` tall from (x, y).
    fn test_word(x: f32, y: f32, loops: usize, h: f32) -> Vec<Pos2> {
        let b = h * 0.5;
        let a = b * 0.36;
        (0..=loops * 18)
            .map(|i| {
                let th = i as f32 / 18.0 * std::f32::consts::TAU + std::f32::consts::PI;
                let ty = y - b * th.cos();
                pos2(x + a * (th - std::f32::consts::PI) - b * th.sin() + (y - ty) * 0.22, ty)
            })
            .collect()
    }

    /// One pretend pen stroke: `sketch`, then (if any) a hold and the pen moving along `pull`.
    fn test_gesture(&mut self, ctx: &egui::Context, page: usize, sketch: &[Pos2], pull: &[Pos2], lift: bool) {
        let view = self.last_view;
        let xf = self.page_xf(view, page);
        let mut t = ctx.input(|i| i.time);
        self.begin(xf.to_screen(sketch[0].x, sketch[0].y), view, t);
        for p in &sketch[1..] {
            t += 0.01;
            self.drag_to(xf.to_screen(p.x, p.y), view, t, 0.01, None);
        }
        if !pull.is_empty() {
            t += 0.6;
            self.check_hold(ctx, t);
            for p in pull {
                t += 0.01;
                self.drag_to(xf.to_screen(p.x, p.y), view, t, 0.01, None);
            }
        }
        if lift {
            // Finished on the real clock, so what follows (fades, notes) happens on screen.
            self.finish(ctx.input(|i| i.time));
        } else {
            self.test_holding = true;
        }
    }

    fn take_screenshot_when_ready(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        // Screenshot test: drag the strokes of the graph on page 1 over to page 2 and let go.
        if self.frames == 60 && std::env::var("PEN_NOTES_TEST_MOVE").is_ok() && self.nb().pages.len() > 1 {
            let page = 0;
            let strokes: Vec<usize> = (0..self.nb().pages[0].strokes.len()).filter(|&i| self.nb().pages[0].strokes[i].bounds().top() > 420.0).collect();
            let before = self.nb().pages[0].clone();
            self.selection = Some(Selection { page, strokes: strokes.clone(), pictures: vec![], joined: false });
            let view = self.last_view;
            let d = (self.page_xf(view, 1).origin - self.page_xf(view, 0).origin) / self.page_xf(view, 0).scale;
            for &i in &strokes {
                for pt in &mut self.nb_mut().pages[0].strokes[i].points {
                    pt.x += d.x;
                    pt.y += d.y - 300.0;
                }
            }
            self.active = Some(Active::Move { page, last: Pos2::ZERO, before, start: Pos2::ZERO, at: 0.0, moved: true });
            self.finish(1.0);
        }
        // Screenshot test: start further down the notebook (page points from the top).
        if self.frames == 5 {
            if let Some(y) = std::env::var("PEN_NOTES_TEST_SCROLL").ok().and_then(|s| s.parse::<f32>().ok()) {
                self.scroll_y = y;
            }
        }
        // Screenshot test: the window changes size (like a tablet turned upright), e.g. "800x1180".
        if self.frames == 40 {
            if let Some((w, h)) = std::env::var("PEN_NOTES_TEST_RESIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
            }
        }
        // Screenshot test: the welcome tour at a given card.
        if self.frames == 2 {
            if let Some(page) = std::env::var("PEN_NOTES_TEST_GUIDE").ok().and_then(|s| s.parse().ok()) {
                self.show_guide(guide::cards_for(false, 0), 0.0);
                if let Some(g) = &mut self.guide {
                    g.page = page;
                }
            }
        }
        if self.frames == 60 {
            if let Ok(what) = std::env::var("PEN_NOTES_TEST_PEN") {
                self.test_pen(ctx, &what);
            }
        }
        // Screenshot test: open an imported notebook by name.
        if self.frames == 100 {
            if let Ok(name) = std::env::var("PEN_NOTES_TEST_OPEN") {
                if let Some(id) = self.lib.notebooks.iter().find(|n| n.name == name).map(|n| n.id.clone()) {
                    self.import_report = None;
                    self.open_notebook(&id, 0.0);
                }
            }
        }
        ctx.request_repaint();
        if self.frames == 120 {
            let done = self.shot_done.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.size;
                let mut bytes = Vec::with_capacity(w * h * 4);
                for c in &img.pixels {
                    bytes.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
                }
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    if let Err(e) = buf.save(&path) {
                        eprintln!("could not save screenshot: {e}");
                    }
                }
                done.store(true, Ordering::SeqCst);
            })));
        }
        if self.shot_done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.frames > 900 {
            std::process::exit(1);
        }
    }
}

impl eframe::App for PenNotesApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.keyboard.before(&ctx);
        self.ink_cache.new_frame();
        crate::ink::set_eink(self.lib.eink);
        let dark = self.lib.dark_mode;
        let now = ctx.input(|i| i.time);
        self.take_screenshot_when_ready(&ctx);

        let theme = Theme::of(dark);
        // Everything stays clear of Android's own bars.
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme.desk);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(ctx.content_rect()));

        self.tab_keys(&ctx, now);
        egui::Panel::top("top").exact_size(tabs::BAR_H).frame(egui::Frame::new().fill(theme.bar)).show(ui, |ui| self.top_strip(ui));
        match self.screen {
            Screen::Library => {
                self.leave_page(now);
                self.watch_page_turns(None, now);
                // The next notebook opened starts at its own place.
                self.place = None;
                self.handle_library_drops(&ctx);
                self.shelf(ui, now);
            }
            Screen::Editor => {
                // The case and the page strip read their presses first: where they are is known
                // from the last frame.
                let typing = self.typing_elsewhere() || ctx.egui_wants_keyboard_input();
                let events = self.edge_events(&ctx);
                self.case_input(&ctx, !typing, &events);
                self.strip_input(&ctx, now, &events);
                let (case, strip) = if self.desk.left_handed { (egui::Panel::right("case"), egui::Panel::left("strip")) } else { (egui::Panel::left("case"), egui::Panel::right("strip")) };
                case.exact_size(case::case_w(&ctx))
                    .resizable(false)
                    .frame(egui::Frame::new().fill(theme.desk))
                    .show(ui, |ui| self.case_panel(ui));
                if case::narrow(&ctx) {
                    self.strip.hide();
                } else {
                    strip
                        .exact_size(strip::STRIP_W)
                        .resizable(false)
                        .frame(egui::Frame::new().fill(theme.desk))
                        .show(ui, |ui| self.strip_panel(ui));
                }
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    let view = ui.max_rect();
                    if self.strip.all_pages {
                        self.last_frame_t = now;
                        self.pick_waiting();
                        self.all_pages(ui, now);
                        self.keep_slot();
                        self.case_card(&ctx);
                        self.paint_toast(ui, view, now);
                        return;
                    }
                    self.handle_drops(&ctx, view);
                    self.canvas_input(ui, view);
                    self.watch_page_turns(Some(view), now);
                    self.paint_pages(ui, view);
                    self.keep_slot();
                    self.case_card(&ctx);
                    self.remember_place(view);
                    self.text_overlay(ui, view, now);
                    self.edit_menus(&ctx, view, now);
                    if case::narrow(&ctx) {
                        self.page_button(&ctx, view, now);
                    }
                    // While the pen is down, frames keep coming (on an e-ink screen only when the
                    // pen moves: each frame there is a slow redraw of the screen).
                    if self.glide.is_some() || self.fling.abs() > 1.0 || (self.active.is_some() && !self.lib.eink) {
                        ctx.request_repaint();
                    }
                    self.paint_toast(ui, view, now);
                });
            }
        }
        self.dialogs(&ctx);
        self.arrange_window(&ctx);
        self.paper_window(&ctx, now);
        if self.notice.is_some() {
            self.notice_window(&ctx);
        } else {
            self.guide_window(&ctx, now);
        }
        self.symbols_palette(&ctx);
        self.chart_editor_window(&ctx);
        self.symbol_pad_window(&ctx);
        self.symbol_prompt_window(&ctx);
        self.pdf_picker_window(&ctx);
        self.template_picker_window(&ctx);
        self.import_window(&ctx);
        self.import_report_window(&ctx);
        self.poll_import(&ctx, now);
        self.paint_import_progress(&ctx);
        self.poll_pdf_job(&ctx, now);
        self.poll_sheet_job(&ctx, now);
        self.eink_cleanup(&ctx, now);
        self.paint_pdf_progress(&ctx);
        self.watch_screen_change(now);
        self.free_unused_textures();
        self.sync_tick(&ctx, now);
        self.updates_tick(&ctx, now);
        // Leaving the app (another app, the home screen, the screen turned off): save at once. On
        // Android the app may be closed while in the background without another frame.
        let away = ctx.input(|i| i.viewport().focused == Some(false));
        self.save_if_needed(now, away);
        self.save_desk_if_needed(now, away);
        if self.dirty || self.desk_changed.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(1100));
        }
        self.keyboard.after(&ctx);
        // Android: egui has no clipboard there, so text copied this frame goes to Android's own.
        #[cfg(target_os = "android")]
        {
            let copied: Vec<String> = ctx.output(|o| {
                o.commands
                    .iter()
                    .filter_map(|c| match c {
                        egui::OutputCommand::CopyText(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect()
            });
            if let Some(t) = copied.last() {
                crate::android_clipboard::set_text(t);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_if_needed(f64::MAX, true);
        self.save_desk_if_needed(f64::MAX, true);
    }

    /// Before each frame sees the screen's touches: which touch drives the pointer (so a hand on
    /// the screen no longer swallows taps on buttons, see `touch_pointer`), and Ctrl+V on a
    /// keyboard pastes from Android's clipboard.
    #[allow(unused_variables)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(target_os = "android")]
        {
            if winit::platform::android::take_paste_keys() > 0 {
                raw_input.events.retain(|e| !matches!(e, egui::Event::Paste(_)));
                if let Some(t) = crate::android_clipboard::get_text().filter(|t| !t.is_empty()) {
                    raw_input.events.push(egui::Event::Paste(t.replace("\r\n", "\n")));
                }
            }
            // Android's own bars (the taskbar of a tablet) cover the edges of the window.
            if let Some(screen) = raw_input.screen_rect {
                let now = raw_input.time.unwrap_or(0.0);
                if self.bars.is_none_or(|(size, at, _)| size != screen.size() || !(0.0..0.5).contains(&(now - at))) {
                    self.bars = Some((screen.size(), now, crate::android_bars::insets().unwrap_or_default()));
                }
                raw_input.safe_area_insets = self.bars.map(|(_, _, px)| safe_area(px, screen.size(), ctx.pixels_per_point()));
            }
            // A pen held above the screen moves the pointer, except on e-ink (every move would
            // redraw the screen).
            winit::platform::android::set_pen_hover(!crate::ink::eink());
            let editor = matches!(self.screen, Screen::Editor);
            let mut tp = std::mem::take(&mut self.touch_pointer);
            let modifiers = ctx.input(|i| i.modifiers);
            let on_page = |p: Pos2| editor && !self.strip.all_pages && !self.blocked_at(ctx, self.last_view, p);
            let on_case = |p: Pos2| editor && (self.on_case(ctx, p) || self.on_strip(ctx, p));
            tp.route(&mut raw_input.events, modifiers, winit::platform::android::touch_is_pen, self.lib.pen_only, on_page, on_case);
            self.touch_pointer = tp;
        }
    }
}

// ---------------------------------------------------------------------- helpers

/// How much of the window's edges Android's bars cover (points; `px`: left, top, right, bottom in
/// pixels). Never so much that no room is left.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn safe_area(px: [i32; 4], window: Vec2, ppp: f32) -> egui::SafeAreaInsets {
    let side = |px: i32, len: f32| (px as f32 / ppp).clamp(0.0, len * 0.2);
    egui::SafeAreaInsets(egui::epaint::MarginF32 { left: side(px[0], window.x), top: side(px[1], window.y), right: side(px[2], window.x), bottom: side(px[3], window.y) })
}

/// The colour of the bookmark ribbon of a flagged page.
const FLAG_COLOR: Color32 = Color32::from_rgb(0xE0, 0x4B, 0x4B);

/// The bookmark ribbon at the top right of a page (page points), sticking out above it a little.
fn ribbon_rect() -> Rect {
    Rect::from_min_max(pos2(PAGE_W - 50.0, -7.0), pos2(PAGE_W - 32.0, 26.0))
}

/// A bookmark ribbon with a V cut at the bottom: filled when the page is flagged, else outlined.
fn draw_ribbon(p: &Painter, r: Rect, fill: Option<Color32>, outline: egui::Stroke) {
    let notch = pos2(r.center().x, r.bottom() - r.width() * 0.45);
    let pts = vec![r.left_top(), r.right_top(), r.right_bottom(), notch, r.left_bottom()];
    match fill {
        // Drawn as a fan from the top-left corner, which sees every corner of the V.
        Some(c) => {
            p.add(Shape::convex_polygon(pts, c, outline));
        }
        None => {
            p.add(Shape::closed_line(pts, outline));
        }
    }
}

/// Where the page in `slot` (its place among the pages shown) is on screen.
/// How wide a row of `cols` pages side by side is (page points).
fn row_width(cols: usize) -> f32 {
    let c = cols.max(1) as f32;
    c * PAGE_W + (c - 1.0) * PAGE_GAP
}

/// Screen points per page point, with `cols` pages side by side filling the view's width.
fn scale_of(cols: usize, view: Rect, zoom: f32) -> f32 {
    ((view.width() - 2.0 * VIEW_MARGIN) / row_width(cols)).max(0.05) * zoom
}

/// The spot in the middle of the view, `fy` of the way down it (0: the top, 0.5: the middle),
/// with the view scrolled by `scroll` (page points: across from the middle, down from the
/// top): the slot of the page it's on, and where it is on that page.
fn spot_at(cols: usize, view: Rect, zoom: f32, scroll: Vec2, fy: f32) -> (usize, Pos2) {
    let cols = cols.max(1);
    let (stride_x, stride_y) = (PAGE_W + PAGE_GAP, PAGE_H + PAGE_GAP);
    let spot = pos2(row_width(cols) / 2.0 + scroll.x, scroll.y + (view.height() * fy - VIEW_MARGIN) / scale_of(cols, view, zoom));
    let row = (spot.y / stride_y).floor().max(0.0);
    let col = (spot.x / stride_x).floor().clamp(0.0, (cols - 1) as f32);
    // (It may be in the gap after the page.)
    let within = pos2(spot.x - col * stride_x, spot.y - row * stride_y);
    (row as usize * cols + col as usize, within)
}

/// The scroll that puts the spot `within` the page in `slot` in the middle of the view, `fy` of
/// the way down it: the other way round from `spot_at`.
fn scroll_to_spot(cols: usize, view: Rect, zoom: f32, slot: usize, within: Pos2, fy: f32) -> Vec2 {
    let cols = cols.max(1);
    let (row, col) = ((slot / cols) as f32, (slot % cols) as f32);
    vec2(
        col * (PAGE_W + PAGE_GAP) + within.x - row_width(cols) / 2.0,
        row * (PAGE_H + PAGE_GAP) + within.y - (view.height() * fy - VIEW_MARGIN) / scale_of(cols, view, zoom),
    )
}

fn page_xf_free(cols: usize, scroll_y: f32, scroll_x: f32, zoom: f32, view: Rect, slot: usize) -> Xf {
    let cols = cols.max(1);
    let total_w = row_width(cols);
    let scale = scale_of(cols, view, zoom);
    let (row, col) = (slot / cols, slot % cols);
    let left = view.center().x - total_w * scale / 2.0 - scroll_x * scale;
    let x = left + col as f32 * (PAGE_W + PAGE_GAP) * scale;
    let y = view.top() + VIEW_MARGIN + (row as f32 * (PAGE_H + PAGE_GAP) - scroll_y) * scale;
    Xf { origin: pos2(x, y), scale }
}

/// Spreadsheets in the usual places on this device, newest first.
fn find_spreadsheets(roots: &[PathBuf]) -> Vec<(PathBuf, std::time::SystemTime)> {
    crate::import::find_importable(roots).into_iter().filter(|(p, _)| p.is_file() && crate::sheet::is_spreadsheet(&p.to_string_lossy())).collect()
}

fn selection_bounds(pg: &Page, sel: &Selection) -> Option<Rect> {
    let mut r = Rect::NOTHING;
    for &i in &sel.strokes {
        if let Some(s) = pg.strokes.get(i) {
            r = r.union(s.bounds());
        }
    }
    for &i in &sel.pictures {
        if let Some(p) = pg.pictures.get(i) {
            r = r.union(p.rect());
        }
    }
    if r.is_positive() { Some(r) } else { None }
}

/// A one-line text box, with the menu to cut, copy and paste (see [`text_menu`]).
fn text_field(ui: &mut Ui, text: &mut String, width: f32, secret: bool) {
    let r = ui.add(egui::TextEdit::singleline(text).align(egui::Align2::LEFT_CENTER).desired_width(width).password(secret));
    crate::keyboard::note(ui.ctx(), &r, text, if secret { crate::keyboard::Kind::Secret } else { crate::keyboard::Kind::Line });
    text_menu(&r, text, secret, true);
}

/// Touch and hold a text box (or right-click it): Cut, Copy, Paste and Select all, as in
/// other apps. A keyboard's Ctrl+X, C, V and A work in it too. Secret text can't be cut or
/// copied; a one-line box takes pasted text as one line.
pub(crate) fn text_menu(r: &egui::Response, text: &mut String, secret: bool, one_line: bool) {
    use egui::text::CCursor;
    use egui::text_selection::CCursorRange;
    let ctx = r.ctx.clone();
    let id = r.id;
    r.context_menu(|ui| {
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        let n = text.chars().count();
        let (a, b) = state.cursor.char_range().map(|c| c.as_sorted_char_range()).map(|r| (r.start.0.min(n), r.end.0.min(n))).unwrap_or((n, n));
        let byte = |t: &str, ci: usize| t.char_indices().nth(ci).map(|(i, _)| i).unwrap_or(t.len());
        let (ba, bb) = (byte(text, a), byte(text, b));
        let put_cursor = |state: &mut egui::text_edit::TextEditState, from: usize, to: usize| {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(to))));
        };
        let mut done = false;
        if !secret && a < b {
            if ui.button("Cut").clicked() {
                ctx.copy_text(text[ba..bb].to_owned());
                text.replace_range(ba..bb, "");
                put_cursor(&mut state, a, a);
                done = true;
            }
            if ui.button("Copy").clicked() {
                ctx.copy_text(text[ba..bb].to_owned());
                done = true;
            }
        }
        if ui.button("Paste").clicked() {
            #[cfg(target_os = "android")]
            {
                // Android's clipboard, read here (egui has none there).
                if let Some(t) = crate::android_clipboard::get_text() {
                    let t = if one_line { t.trim().replace(['\n', '\r'], " ") } else { t.replace("\r\n", "\n") };
                    text.replace_range(ba..bb, &t);
                    let end = a + t.chars().count();
                    put_cursor(&mut state, end, end);
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                // The system's clipboard comes as a paste into the box (which keeps a one-line
                // box on one line itself).
                let _ = one_line;
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            done = true;
        }
        if n > 0 && ui.button("Select all").clicked() {
            put_cursor(&mut state, 0, n);
            done = true;
        }
        if done {
            state.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
            ui.close();
        }
    });
}

/// How to paste, after a Copy or Cut.
const PASTE_HINT: &str = if cfg!(target_os = "android") {
    "Touch and hold the page to paste (or Ctrl+V)."
} else if cfg!(target_os = "macos") {
    "Press Cmd+V, or right-click the page, to paste."
} else {
    "Press Ctrl+V, or right-click the page, to paste."
};

/// What the computer's clipboard holds after copying ink, so pasting it here is recognised.
const INK_CLIPBOARD_NOTE: &str = "Pen Notes ink";
/// Each paste of the same ink lands this many points lower and to the right (as Duplicate).
const PASTE_OFFSET: f32 = 20.0;

/// A clipboard picture as PNG bytes, to keep it with the notebook.
fn png_bytes(img: &egui::ColorImage) -> Vec<u8> {
    let [w, h] = img.size;
    let raw: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) else { return Vec::new() };
    let mut out = std::io::Cursor::new(Vec::new());
    if buf.write_to(&mut out, image::ImageFormat::Png).is_err() {
        return Vec::new();
    }
    out.into_inner()
}

pub fn decode_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    // Keep textures a sensible size.
    let img = if w.max(h) > 2048 {
        let k = 2048.0 / w.max(h) as f32;
        image::imageops::resize(&img, (w as f32 * k) as u32, (h as f32 * k) as u32, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (w, h) = img.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw()))
}

/// The library of somebody new. Its notebook counts as untouched until it's written on.
/// The notebooks saved on this device, or a first one to write in; and what to tell the person if
/// theirs couldn't be read.
fn open_library(store: &Store, desk: &mut crate::desk::Desk) -> (Library, Option<String>) {
    match store.load() {
        Opened::New => (first_library(desk), None),
        Opened::Read(lib) => (lib, None),
        Opened::Unreadable(Some(kept)) => {
            (first_library(desk), Some(unreadable_notice(&kept)))
        }
        Opened::Unreadable(None) => {
            let text = format!(
                "The file with your notebooks can't be read, and it can't be renamed to keep it. Nothing you write is saved until it can: close Pen Notes and make a copy of this file.\n\n{}",
                store.library_path().display()
            );
            (first_library(desk), Some(text))
        }
    }
}

fn unreadable_notice(kept: &Path) -> String {
    format!("The file with your notebooks can't be read, so Pen Notes starts from an empty one and keeps the old file here:\n\n{}", kept.display())
}

fn first_library(desk: &mut crate::desk::Desk) -> Library {
    let lib = Library::first();
    let nb = &lib.notebooks[0];
    desk.fresh.insert(nb.id.clone(), nb.name.clone());
    lib
}

fn sample_picture() -> egui::ColorImage {
    let (w, h) = (200usize, 150usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let t = y as f32 / h as f32;
            let sky = Color32::from_rgb((40.0 + 120.0 * t) as u8, (90.0 + 80.0 * t) as u8, (190.0 + 40.0 * t) as u8);
            let hill = ((x as f32 / w as f32 * 6.0).sin() * 14.0 + 105.0) as usize;
            let sun = ((x as f32 - 150.0).powi(2) + (y as f32 - 40.0).powi(2)).sqrt() < 18.0;
            px.push(if sun {
                Color32::from_rgb(255, 214, 90)
            } else if y > hill {
                Color32::from_rgb(60, (150 - (y - hill).min(70)) as u8, 80)
            } else {
                sky
            });
        }
    }
    egui::ColorImage::new([w, h], px)
}

fn icon_button(ui: &mut Ui, selected: bool, tip: &str, fg: Color32, draw: impl FnOnce(&Painter, Rect, Color32)) -> egui::Response {
    icon_button_ex(ui, selected, tip, fg, draw)
}

/// "just now", "5 min ago", "3 h ago", "yesterday", "4 days ago", or the date.
fn ago(ms: i64) -> String {
    let secs = ((now_ms() - ms) / 1000).max(0);
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ if secs < 30 * 86_400 => format!("{} days ago", secs / 86_400),
        _ => {
            // Days since 1970 → year-month-day (civil calendar).
            let days = ms.div_euclid(86_400_000);
            let z = days + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let d = doy - (153 * mp + 2) / 5 + 1;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{} {} {}", d, MONTHS[(m - 1) as usize], y)
        }
    }
}

/// Put the text cursor in a field when its dialog opens, without asking again every frame
/// (on Android each request closes and reopens the keyboard).
fn focus_once(ui: &Ui, r: &egui::Response) {
    if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
}

/// How much two or more fingers pinched between two frames (where each finger was, then where
/// it is), and the point between them now. None unless the same fingers (two or more) are down
/// in both: a finger landing or lifting makes the middle jump.
fn pinch(before: &HashMap<u64, Pos2>, after: &HashMap<u64, Pos2>) -> Option<(f32, Pos2)> {
    if after.len() < 2 || after.len() != before.len() || !after.keys().all(|id| before.contains_key(id)) {
        return None;
    }
    let spread = |m: &HashMap<u64, Pos2>| {
        let n = m.len() as f32;
        let c = m.values().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / n;
        let d = m.values().map(|p| (p.to_vec2() - c).length()).sum::<f32>() / n;
        (c.to_pos2(), d)
    };
    let (_, d0) = spread(before);
    let (c1, d1) = spread(after);
    // Fingers almost on one spot: no telling how far apart they move.
    if d0 < 4.0 || d1 < 4.0 {
        return None;
    }
    let factor = d1 / d0;
    ((factor - 1.0).abs() > 1e-4).then_some((factor, c1))
}

/// Whether every finger and the pen are followed one by one, as Android tells them. (The tests can
/// play Android on a computer.)
fn on_android() -> bool {
    #[cfg(test)]
    if frame_tests::playing_android() {
        return true;
    }
    cfg!(target_os = "android")
}

/// Is this touch a finger? (Only Android tells.)
#[allow(unused_variables)]
fn touch_is_finger(id: u64) -> bool {
    #[cfg(test)]
    if frame_tests::playing_android() {
        return id < frame_tests::PEN;
    }
    #[cfg(target_os = "android")]
    {
        !winit::platform::android::touch_is_pen(id)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// Is this touch the pen come down with a side button held?
#[allow(unused_variables)]
fn touch_is_side_button(id: u64) -> bool {
    #[cfg(target_os = "android")]
    {
        winit::platform::android::touch_is_side_button(id)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// Is this touch the pen come down with its eraser end?
#[allow(unused_variables)]
fn touch_is_eraser(id: u64) -> bool {
    #[cfg(target_os = "android")]
    {
        winit::platform::android::touch_is_eraser(id)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// Is the pen held just above the screen (moving the pointer, as a mouse does)?
fn pen_hovering() -> bool {
    #[cfg(target_os = "android")]
    {
        winit::platform::android::pen_hovering()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

fn pen_ever_seen() -> bool {
    #[cfg(target_os = "android")]
    {
        winit::platform::android::pen_seen()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// Is something open over the pages, or is the pointer on something floating over them? Then the
/// page takes no scrolling, zooming or new strokes: a menu or Popup, a dialog (Modal), or an
/// area such as the symbols list or a text box's bar.
fn input_covered(ctx: &egui::Context) -> bool {
    ui_open(ctx) || ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| ui_at(ctx, p))
}

/// A menu (Popup) or a dialog (Modal) is open.
fn ui_open(ctx: &egui::Context) -> bool {
    egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some())
}

/// Something floats over the pages at `p` (screen): a window, a menu, a text box's bar.
fn ui_at(ctx: &egui::Context, p: Pos2) -> bool {
    ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background)
}

fn draw_brush_sample(p: &Painter, r: Rect, b: Brush, ink: Color32) {
    let mut pts = Vec::new();
    let mut widths = Vec::new();
    for k in 0..=24 {
        let t = k as f32 / 24.0;
        let x = r.left() + t * r.width();
        let y = r.center().y + (t * std::f32::consts::TAU).sin() * 5.0;
        pts.push(pos2(x, y));
        widths.push(match b {
            Brush::Felt => 2.6,
            Brush::Fountain => 1.0 + 2.6 * (1.0 - (t * 2.0 - 1.0).abs()),
            _ => 0.0,
        });
    }
    if b == Brush::Brush {
        for i in 0..pts.len() {
            let a = pts[i.saturating_sub(1)];
            let c = pts[(i + 1).min(pts.len() - 1)];
            let d = (c - a).normalized();
            widths[i] = 0.7 + 3.6 * (d.x * -0.707 - d.y * 0.707).abs();
        }
    }
    variable_width_line(p, &pts, &widths, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn androids_bars_take_their_space_from_the_window() {
        let sides = |px| {
            let m = safe_area(px, vec2(1280.0, 800.0), 2.0).0;
            [m.left, m.top, m.right, m.bottom]
        };
        assert_eq!(sides([0, 0, 0, 120]), [0.0, 0.0, 0.0, 60.0]);
        assert_eq!(sides([0, 48, 96, 0]), [0.0, 24.0, 48.0, 0.0]);
        assert_eq!(sides([-4, 0, 0, 1500]), [0.0, 0.0, 0.0, 160.0]);
    }

    #[test]
    fn fingers_moving_apart_zoom_in_around_the_point_between_them() {
        let at = |pts: &[(u64, f32, f32)]| pts.iter().map(|&(id, x, y)| (id, pos2(x, y))).collect::<HashMap<u64, Pos2>>();
        // Twice as far apart, around (300, 200).
        let (f, c) = pinch(&at(&[(1, 250.0, 200.0), (2, 350.0, 200.0)]), &at(&[(1, 200.0, 200.0), (2, 400.0, 200.0)])).unwrap();
        assert!((f - 2.0).abs() < 1e-4 && (c - pos2(300.0, 200.0)).length() < 1e-3);
        // Together: zooming out.
        let (f, _) = pinch(&at(&[(1, 200.0, 200.0), (2, 400.0, 200.0)]), &at(&[(1, 250.0, 200.0), (2, 350.0, 200.0)])).unwrap();
        assert!((f - 0.5).abs() < 1e-4);
        // Moving together, the same distance apart: only scrolling.
        assert!(pinch(&at(&[(1, 200.0, 200.0), (2, 400.0, 200.0)]), &at(&[(1, 210.0, 260.0), (2, 410.0, 260.0)])).is_none());
        // One finger, a finger landing or lifting, or a different finger: nothing.
        assert!(pinch(&at(&[(1, 200.0, 200.0)]), &at(&[(1, 300.0, 200.0)])).is_none());
        assert!(pinch(&at(&[(1, 200.0, 200.0)]), &at(&[(1, 200.0, 200.0), (2, 400.0, 200.0)])).is_none());
        assert!(pinch(&at(&[(1, 200.0, 200.0), (2, 400.0, 200.0), (3, 300.0, 300.0)]), &at(&[(1, 150.0, 200.0), (2, 450.0, 200.0)])).is_none());
        assert!(pinch(&at(&[(1, 200.0, 200.0), (2, 400.0, 200.0)]), &at(&[(1, 150.0, 200.0), (3, 450.0, 200.0)])).is_none());
    }

    /// The emulator's tablet held sideways, two pages side by side, and held upright, one page.
    fn sideways() -> Rect {
        Rect::from_min_size(pos2(168.0, 116.0), vec2(1112.0, 624.0))
    }
    fn upright() -> Rect {
        Rect::from_min_size(pos2(168.0, 168.0), vec2(632.0, 1052.0))
    }

    #[test]
    fn turning_the_tablet_keeps_the_pages_in_view_in_the_middle() {
        // Sideways, scrolled to pages 3 and 4, with the bottom of pages 1 and 2 still at the top.
        let scroll = vec2(0.0, PAGE_H + PAGE_GAP - 60.0);
        let (slot, within) = spot_at(2, sideways(), 1.0, scroll, 0.5);
        assert_eq!(slot, 2, "the middle of the view is on page 3");
        // Upright: page 3 is in the middle, at the same spot on it…
        let turned = scroll_to_spot(1, upright(), 1.0, slot, within, 0.5);
        let (slot_now, within_now) = spot_at(1, upright(), 1.0, turned, 0.5);
        assert_eq!(slot_now, 2);
        assert!((within_now - within).length() < 0.01);
        // …and turning back brings the same view back.
        let back = scroll_to_spot(2, sideways(), 1.0, slot_now, within_now, 0.5);
        assert!((back - scroll).length() < 0.01, "{back:?}");
    }

    #[test]
    fn turning_a_zoomed_in_view_keeps_the_right_hand_page() {
        // Zoomed in on the middle of page 4, the right-hand page of the second row.
        let scroll = vec2((PAGE_W + PAGE_GAP) / 2.0, PAGE_H + PAGE_GAP + 300.0);
        let (slot, within) = spot_at(2, sideways(), 2.0, scroll, 0.5);
        assert_eq!(slot, 3);
        assert!((within.x - PAGE_W / 2.0).abs() < 0.01);
        let turned = scroll_to_spot(1, upright(), 2.0, slot, within, 0.5);
        assert_eq!(spot_at(1, upright(), 2.0, turned, 0.5).0, 3);
        assert!(turned.x.abs() < 0.01, "the middle of page 4 is in the middle of the view");
    }

    #[test]
    fn the_top_of_the_view_stays_put_when_only_the_height_changes() {
        let scroll = vec2(0.0, 1234.0);
        let (slot, within) = spot_at(2, sideways(), 1.0, scroll, 0.0);
        let taller = Rect::from_min_size(sideways().min, vec2(1112.0, 900.0));
        let kept = scroll_to_spot(2, taller, 1.0, slot, within, 0.0);
        assert!((kept - scroll).length() < 0.01, "{kept:?}");
    }
}
