//! Notebooks, pages, strokes and pictures, plus saving them to disk.
//! Sizes and colours are Pen Notes' own choices.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Page size in points (A4 portrait).
pub const PAGE_W: f32 = 595.0;
pub const PAGE_H: f32 = 842.0;

/// Six pen widths in points, from fine-liner to marker.
pub const PEN_WIDTHS: [f32; 6] = [0.8, 1.3, 2.0, 2.9, 4.2, 6.0];
pub const DEFAULT_THICKNESS_STEP: usize = 2;
/// Highlighter width = this × the pen width of the same step.
pub const HIGHLIGHTER_WIDTH_FACTOR: f32 = 4.5;
/// Eraser radius = this × the pen width of the same step + `ERASER_RADIUS_EXTRA` points.
pub const ERASER_RADIUS_FACTOR: f32 = 2.5;
pub const ERASER_RADIUS_EXTRA: f32 = 3.0;
/// Ruled lines every 1 cm.
pub const LINE_SPACING: f32 = 28.35;
/// Grid and dots every 5 mm.
pub const GRID_SPACING: f32 = 14.17;
/// Dropped pictures are at most this share of the page width / height.
pub const PICTURE_MAX_WIDTH: f32 = 0.6;

pub fn pen_width(step: usize) -> f32 {
    PEN_WIDTHS[step.min(PEN_WIDTHS.len() - 1)]
}

/// Pen palette. In dark mode each colour is shown with its brightness inverted, so ink stays
/// readable on dark pages (Ink shows almost white).
pub const PEN_COLORS: [[u8; 4]; 8] = [
    [0x14, 0x14, 0x14, 0xFF], // ink
    [0x6E, 0x6E, 0x76, 0xFF], // graphite
    [0x2D, 0x6C, 0xDF, 0xFF], // blue
    [0x0F, 0x9A, 0xA8, 0xFF], // teal
    [0x2E, 0x9E, 0x4F, 0xFF], // green
    [0xE3, 0x9A, 0x12, 0xFF], // amber
    [0xD6, 0x45, 0x3D, 0xFF], // red
    [0xD6, 0x4A, 0x8E, 0xFF], // pink
];
pub const PEN_COLOR_NAMES: [&str; 8] = ["Ink", "Graphite", "Blue", "Teal", "Green", "Amber", "Red", "Pink"];

/// Highlighter palette, see-through so the ink underneath stays readable.
pub const HIGHLIGHTER_COLORS: [[u8; 4]; 5] = [
    [0xFF, 0xE1, 0x4D, 0x5C], // yellow
    [0x6E, 0xE7, 0xA8, 0x5C], // mint
    [0x7C, 0xC4, 0xFF, 0x5C], // sky
    [0xFF, 0x8F, 0xB3, 0x5C], // rose
    [0xFF, 0xB0, 0x66, 0x5C], // peach
];
pub const HIGHLIGHTER_COLOR_NAMES: [&str; 5] = ["Yellow", "Mint", "Sky", "Rose", "Peach"];

/// Page colours (white is the default; it shows near-black in dark mode).
pub const PAGE_COLORS: [([u8; 4], &str); 4] = [
    ([0xFF, 0xFF, 0xFF, 0xFF], "White"),
    ([0xFA, 0xF5, 0xE8, 0xFF], "Paper"),
    ([0xF1, 0xF1, 0xF3, 0xFF], "Mist"),
    ([0xE8, 0xF0, 0xFB, 0xFF], "Sky"),
];

/// The red margin of ruled pages: how far in, and its colour.
pub const MARGIN_X: f32 = 2.0 * LINE_SPACING;
pub const MARGIN_COLOR: [u8; 4] = [0xE5, 0x8A, 0x83, 0xFF];
/// Colour of ruled lines, grid and dots.
pub const GUIDE_COLOR: [u8; 4] = [0xCC, 0xCC, 0xD3, 0xFF];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Brush {
    Felt,
    Fountain,
    Brush,
    Highlighter,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InkPoint {
    pub x: f32,
    pub y: f32,
    /// Width multiplier (pressure / speed).
    pub w: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub brush: Brush,
    pub color: [u8; 4],
    pub width: f32,
    pub points: Vec<InkPoint>,
}

impl Stroke {
    pub fn bounds(&self) -> egui::Rect {
        let mut r = egui::Rect::NOTHING;
        for p in &self.points {
            r.extend_with(egui::pos2(p.x, p.y));
        }
        r.expand(self.width * 0.5 + 1.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// An editable chart drawn from its settings, instead of a picture file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<Box<crate::diagram::Diagram>>,
    /// Typed text (notes brought over from other apps), instead of a picture file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Box<TextCard>>,
    /// Part of a spreadsheet (an imported Excel, OpenDocument or CSV sheet), drawn from its
    /// cells, instead of a picture file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<Box<crate::sheet::Table>>,
}

impl Picture {
    pub fn rect(&self) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(self.x, self.y), egui::vec2(self.w, self.h))
    }
    /// A picture file (not a chart or text drawn by Pen Notes).
    pub fn is_image(&self) -> bool {
        self.diagram.is_none() && self.text.is_none() && self.table.is_none()
    }
    pub fn image(id: String, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { id, x, y, w, h, diagram: None, text: None, table: None }
    }
}

/// Typed text on a page, wrapped to the width of its box. Lines starting with "# " are headings,
/// "- " bullets and "[ ] " / "[x] " checkboxes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextCard {
    pub text: String,
    /// Font size in points.
    #[serde(default = "TextCard::default_size")]
    pub size: f32,
    #[serde(default = "TextCard::default_color")]
    pub color: [u8; 4],
}

impl TextCard {
    pub fn default_size() -> f32 {
        11.0
    }
    pub fn default_color() -> [u8; 4] {
        [0x1C, 0x1C, 0x1F, 0xFF]
    }
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), size: Self::default_size(), color: Self::default_color() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub strokes: Vec<Stroke>,
    pub pictures: Vec<Picture>,
    /// An imported PDF page, drawn under everything else; it can't be selected or erased.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Picture>,
    /// A ready-made layout (Cornell notes, planner, staves…) printed on the page instead of the
    /// notebook's lines or grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<crate::templates::Template>,
    /// Marked with a bookmark ribbon, to find it again (and to show only the marked pages).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flagged: bool,
}

impl Page {
    /// The background (if any) followed by the pictures, bottom to top.
    pub fn all_pictures(&self) -> impl Iterator<Item = &Picture> {
        self.background.iter().chain(self.pictures.iter())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    Blank,
    Lines,
    Grid,
    Dots,
}

/// Milliseconds since 1970, used to tell which device changed something last.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// An id that is unique across devices (time + randomness).
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:x}{:08x}", now_ms(), h.finish() as u32)
}

/// A folder of notebooks; folders can sit inside other folders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub modified: i64,
}

/// Something deleted, remembered so the deletion reaches the other devices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deleted {
    pub id: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notebook {
    #[serde(default)]
    pub id: String,
    /// The folder it is in (None = top level).
    #[serde(default)]
    pub folder: Option<String>,
    /// When it was last changed (ms since 1970).
    #[serde(default)]
    pub modified: i64,
    pub name: String,
    pub pattern: Pattern,
    pub page_color: [u8; 4],
    pub pages: Vec<Page>,
}

impl Notebook {
    pub fn new(name: &str) -> Self {
        Self {
            id: new_id(),
            folder: None,
            modified: now_ms(),
            name: name.to_owned(),
            pattern: Pattern::Lines,
            page_color: PAGE_COLORS[0].0,
            pages: vec![Page::default()],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    OnePage,
    TwoPages,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub notebooks: Vec<Notebook>,
    pub current: usize,
    pub dark_mode: bool,
    pub layout: Layout,
    pub next_picture: u64,
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub deleted: Vec<Deleted>,
    /// Android: only the pen writes; fingers scroll and zoom (this device only, not synced).
    #[serde(default)]
    pub pen_only: bool,
    /// The first pen touch already switched pen-only on (or the person chose it themselves).
    #[serde(default)]
    pub pen_auto_done: bool,
    /// Symbols the person drew once to insert again and again (synced).
    #[serde(default)]
    pub symbols: Vec<Symbol>,
    /// Colours picked from the full palette, newest first (this device only).
    #[serde(default)]
    pub recent_colors: Vec<[u8; 4]>,
    /// Scribbling back and forth over writing erases it (this device only).
    #[serde(default = "yes")]
    pub scribble_erase: bool,
    /// Turning to another page lines up the writing and drawings of the page just left.
    #[serde(default)]
    pub tidy_on_turn: bool,
    /// The welcome tour has been shown (or skipped) on this device.
    #[serde(default)]
    pub guide_done: bool,
    /// E-ink screen: no animations, crisp ink, the screen redrawn only when something changes
    /// (this device only).
    #[serde(default)]
    pub eink: bool,
    /// The app already looked whether this device has an e-ink screen (or the person chose).
    #[serde(default)]
    pub eink_auto_done: bool,
    /// E-ink: a clean refresh of what was just written once the pen lifts (this device only).
    #[serde(default = "yes")]
    pub eink_cleanup: bool,
}

fn yes() -> bool {
    true
}

/// A symbol in the person's own handwriting (Σ, α, ∫, a logo…), inserted as ink wherever wanted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub id: String,
    pub name: String,
    /// The ink, with the top-left corner of the symbol at (0, 0), in points.
    pub strokes: Vec<Stroke>,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub modified: i64,
}

impl Symbol {
    /// Make a symbol from ink anywhere on a page: moved so it starts at (0, 0).
    pub fn from_strokes(name: &str, strokes: &[Stroke]) -> Option<Self> {
        let mut r = egui::Rect::NOTHING;
        for s in strokes {
            for p in &s.points {
                r.extend_with(egui::pos2(p.x, p.y));
            }
        }
        if strokes.is_empty() || !r.min.x.is_finite() || !r.max.x.is_finite() {
            return None;
        }
        let strokes: Vec<Stroke> = strokes
            .iter()
            .map(|s| Stroke { points: s.points.iter().map(|p| InkPoint { x: p.x - r.min.x, y: p.y - r.min.y, w: p.w }).collect(), ..s.clone() })
            .collect();
        Some(Self { id: new_id(), name: name.trim().to_owned(), strokes, w: r.width().max(1.0), h: r.height().max(1.0), modified: now_ms() })
    }

    /// One colour only: it takes the pen's colour when inserted.
    pub fn single_color(&self) -> bool {
        self.strokes.iter().filter(|s| s.brush != Brush::Highlighter).map(|s| s.color).collect::<std::collections::HashSet<_>>().len() <= 1
    }
}

impl Library {
    /// For somebody new: one notebook, its page ready to write on.
    pub fn first() -> Self {
        Self { notebooks: vec![Notebook::new("Notebook 1")], folders: Vec::new(), ..Self::sample() }
    }

    /// Some notebooks, for tests and screenshots.
    pub fn sample() -> Self {
        let mut nb = Notebook::new("Quick notes");
        nb.pages = vec![sample_page(0), sample_page(1), Page::default()];
        let school = Folder { id: new_id(), name: "School".into(), parent: None, modified: now_ms() };
        let mut sketches = Notebook::new("Sketches");
        sketches.folder = Some(school.id.clone());
        Self {
            notebooks: vec![nb, sketches],
            current: 0,
            dark_mode: true,
            layout: Layout::TwoPages,
            next_picture: 1,
            folders: vec![school],
            deleted: Vec::new(),
            pen_only: false,
            pen_auto_done: false,
            recent_colors: Vec::new(),
            symbols: Vec::new(),
            scribble_erase: true,
            tidy_on_turn: false,
            guide_done: false,
            eink: false,
            eink_auto_done: false,
            eink_cleanup: true,
        }
    }

    /// Give old notebooks ids and drop links to folders that no longer exist.
    pub fn tidy(&mut self) {
        for nb in &mut self.notebooks {
            if nb.id.is_empty() {
                nb.id = new_id();
            }
        }
        let ids: Vec<String> = self.folders.iter().map(|f| f.id.clone()).collect();
        for nb in &mut self.notebooks {
            if nb.folder.as_ref().is_some_and(|f| !ids.contains(f)) {
                nb.folder = None;
            }
        }
        for i in 0..self.folders.len() {
            let bad = match &self.folders[i].parent {
                Some(p) => !ids.contains(p) || self.is_inside(p, &self.folders[i].id.clone()),
                None => false,
            };
            if bad {
                self.folders[i].parent = None;
            }
        }
        if self.notebooks.is_empty() {
            self.notebooks.push(Notebook::new("My first notebook"));
        }
        self.current = self.current.min(self.notebooks.len() - 1);
    }

    /// Is folder `id` the folder `ancestor` or somewhere inside it?
    pub fn is_inside(&self, id: &str, ancestor: &str) -> bool {
        let mut cur = Some(id.to_owned());
        let mut steps = 0;
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            steps += 1;
            if steps > 64 {
                return true;
            }
            cur = self.folders.iter().find(|f| f.id == c).and_then(|f| f.parent.clone());
        }
        false
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// "School / Maths" for a folder.
    pub fn folder_path(&self, id: &str) -> String {
        let mut names = Vec::new();
        let mut cur = Some(id.to_owned());
        while let Some(c) = cur {
            let Some(f) = self.folder(&c) else { break };
            names.push(f.name.clone());
            cur = f.parent.clone();
            if names.len() > 64 {
                break;
            }
        }
        names.reverse();
        names.join(" / ")
    }

    pub fn forget(&mut self, id: &str) {
        self.deleted.retain(|d| d.id != id);
        self.deleted.push(Deleted { id: id.to_owned(), at: now_ms() });
    }

    /// Like [`Self::forget`], but only for the notebook as it was at `modified`: if another
    /// device has written in it since, it stays.
    pub fn forget_as_it_was(&mut self, id: &str, modified: i64) {
        self.deleted.retain(|d| d.id != id);
        self.deleted.push(Deleted { id: id.to_owned(), at: modified });
    }
}

/// A few hand-like strokes so a new notebook isn't empty.
fn sample_page(n: usize) -> Page {
    let mut page = Page::default();
    let wave = |x0: f32, y0: f32, len: f32, amp: f32, freq: f32, brush: Brush, color: [u8; 4], width: f32| {
        let mut pts = Vec::new();
        let steps = (len / 2.0) as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = x0 + t * len;
            let y = y0 + (t * freq * std::f32::consts::TAU).sin() * amp;
            pts.push(InkPoint { x, y, w: 0.8 + 0.4 * (t * 9.0).sin().abs() });
        }
        Stroke { brush, color, width, points: pts }
    };
    // Loops that look like cursive writing.
    let cursive = |x0: f32, y0: f32, len: f32, color: [u8; 4], width: f32| {
        let mut pts = Vec::new();
        let steps = (len * 1.5) as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = t * len / 9.0;
            let x = x0 + t * len + 6.0 * a.cos();
            let y = y0 - 8.0 * a.sin().abs() - 3.0 * (a * 0.37).sin();
            pts.push(InkPoint { x, y, w: 1.0 });
        }
        Stroke { brush: Brush::Felt, color, width, points: pts }
    };
    let black = PEN_COLORS[0];
    let w = pen_width(DEFAULT_THICKNESS_STEP);
    if n == 0 {
        page.strokes.push(wave(70.0, 108.0, 210.0, 2.0, 0.5, Brush::Highlighter, HIGHLIGHTER_COLORS[0], pen_width(4) * HIGHLIGHTER_WIDTH_FACTOR));
        page.strokes.push(cursive(70.0, 112.0, 200.0, black, pen_width(3)));
        for (i, len) in [420.0, 380.0, 300.0, 440.0, 260.0].iter().enumerate() {
            page.strokes.push(cursive(70.0, 180.0 + i as f32 * 40.0, *len, black, w));
        }
        // An axis and a curve.
        let axis_y = 620.0;
        page.strokes.push(Stroke { brush: Brush::Felt, color: black, width: w, points: vec![InkPoint { x: 80.0, y: axis_y, w: 1.0 }, InkPoint { x: 500.0, y: axis_y, w: 1.0 }] });
        page.strokes.push(Stroke { brush: Brush::Felt, color: black, width: w, points: vec![InkPoint { x: 100.0, y: 760.0, w: 1.0 }, InkPoint { x: 100.0, y: 470.0, w: 1.0 }] });
        let mut curve = Vec::new();
        for i in 0..=120 {
            let t = i as f32 / 120.0;
            let x = 100.0 + t * 380.0;
            let d1 = (t - 0.33).abs() + 0.05;
            let d2 = (t - 0.75).abs() + 0.05;
            let y = axis_y - (8.0 / d1 + 6.0 / d2).min(140.0);
            curve.push(InkPoint { x, y, w: 1.0 });
        }
        page.strokes.push(Stroke { brush: Brush::Fountain, color: PEN_COLORS[2], width: pen_width(3), points: curve });
    } else {
        page.strokes.push(cursive(70.0, 110.0, 250.0, PEN_COLORS[6], pen_width(3)));
        for i in 0..8 {
            let len = 300.0 + ((i * 53) % 140) as f32;
            page.strokes.push(cursive(70.0, 180.0 + i as f32 * 40.0, len, black, w));
        }
        page.strokes.push(wave(80.0, 560.0, 400.0, 30.0, 2.0, Brush::Brush, PEN_COLORS[4], pen_width(4)));
    }
    page
}

/// Where notebooks and pictures are saved. `None` = nothing is saved (screenshot mode).
#[derive(Clone)]
pub struct Store {
    pub dir: PathBuf,
    /// The library file here couldn't be read and is still in its place: it's set aside before
    /// anything is saved there.
    unread: Arc<AtomicBool>,
}

/// What `Store::load` found.
pub enum Opened {
    /// No library yet: the first start on this device.
    New,
    Read(Library),
    /// There is one, but it can't be read. It's kept here (None: it couldn't be set aside, and is
    /// where it was).
    Unreadable(Option<PathBuf>),
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(dir.join("pictures"));
        Self { dir, unread: Default::default() }
    }

    pub fn library_path(&self) -> PathBuf {
        self.dir.join("library.json")
    }

    pub fn picture_path(&self, id: &str) -> PathBuf {
        self.dir.join("pictures").join(format!("{id}.png"))
    }

    pub fn load(&self) -> Opened {
        self.load_after(set_aside)
    }

    fn load_after(&self, set_aside: fn(&Path) -> Option<PathBuf>) -> Opened {
        let read = match std::fs::read(self.library_path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Opened::New,
            Err(_) => None,
            Ok(bytes) => serde_json::from_slice::<Library>(&bytes).ok(),
        };
        let Some(mut lib) = read else {
            let kept = set_aside(&self.library_path());
            self.unread.store(kept.is_none(), Ordering::Relaxed);
            return Opened::Unreadable(kept);
        };
        lib.tidy();
        Opened::Read(lib)
    }

    pub fn save(&self, lib: &Library) {
        self.save_after(lib, set_aside);
    }

    fn save_after(&self, lib: &Library, set_aside: fn(&Path) -> Option<PathBuf>) {
        if self.unread.load(Ordering::Relaxed) {
            if set_aside(&self.library_path()).is_none() {
                return;
            }
            self.unread.store(false, Ordering::Relaxed);
        }
        if let Ok(text) = serde_json::to_string(lib) {
            let tmp = self.dir.join("library.json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, self.library_path());
            }
        }
    }

    /// What this device remembers apart from the notebooks (None: nothing saved yet).
    pub fn load_desk(&self) -> Option<crate::desk::Desk> {
        std::fs::read(self.dir.join("desk.json")).ok().map(|b| crate::desk::Desk::read(&String::from_utf8_lossy(&b)))
    }

    pub fn save_desk(&self, desk: &crate::desk::Desk) {
        if let Ok(text) = serde_json::to_string(desk) {
            let tmp = self.dir.join("desk.json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, self.dir.join("desk.json"));
            }
        }
    }

    pub fn pictures_dir(&self) -> PathBuf {
        self.dir.join("pictures")
    }

    pub fn save_picture(&self, id: &str, bytes: &[u8]) {
        let _ = std::fs::write(self.picture_path(id), bytes);
    }
}

/// Gives the file another name beside it, never one already taken. None: it couldn't be done.
fn set_aside(file: &Path) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_str()?;
    let kept = (1..)
        .map(|n| file.with_file_name(if n == 1 { format!("{stem}-unreadable.json") } else { format!("{stem}-unreadable-{n}.json") }))
        .find(|p| !p.exists())?;
    std::fs::rename(file, &kept).ok()?;
    Some(kept)
}

pub fn default_data_dir() -> Option<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        dirs::data_dir().map(|d| d.join("Pen Notes"))
    }
    #[cfg(target_os = "android")]
    {
        crate::ANDROID_DATA_DIR.get().cloned()
    }
}

pub fn is_png(path: &Path, bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G'])
        || path.extension().map(|e| e.eq_ignore_ascii_case("png")).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of its own for a test (never the real notebooks).
    fn scratch(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("pen-notes-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(dir)
    }

    /// The names of the files in the folder, in order (without `pictures`).
    fn files(s: &Store) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&s.dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n != "pictures").collect();
        v.sort();
        v
    }

    #[test]
    fn no_file_is_a_first_start() {
        let s = scratch("new");
        assert!(matches!(s.load(), Opened::New));
        s.save(&Library::first());
        assert_eq!(files(&s), ["library.json"]);
        assert!(matches!(s.load(), Opened::Read(l) if l.notebooks.len() == 1));
        assert_eq!(files(&s), ["library.json"]);
    }

    /// Cut short, not JSON, empty, not even text: kept as it is, whatever is saved afterwards.
    #[test]
    fn a_library_that_cant_be_read_is_kept() {
        let whole = serde_json::to_vec(&Library::sample()).unwrap();
        for (k, bytes) in [&whole[..whole.len() / 2], b"nonsense", b"", &[0xFF, 0xFE, 0, 7]].into_iter().enumerate() {
            let s = scratch(&format!("damaged-{k}"));
            std::fs::write(s.library_path(), bytes).unwrap();
            let Opened::Unreadable(Some(kept)) = s.load() else { panic!("{k}: not noticed") };
            assert_eq!(kept, s.dir.join("library-unreadable.json"));
            s.save(&Library::first());
            s.save(&Library::first());
            assert_eq!(std::fs::read(&kept).unwrap(), bytes, "{k}");
            assert!(matches!(s.load(), Opened::Read(_)));
            assert_eq!(files(&s), ["library-unreadable.json", "library.json"]);
        }
    }

    #[test]
    fn a_second_unreadable_library_leaves_the_first_copy_alone() {
        let s = scratch("twice");
        for text in ["one", "two", "three"] {
            std::fs::write(s.library_path(), text).unwrap();
            assert!(matches!(s.load(), Opened::Unreadable(Some(_))));
        }
        let kept = ["library-unreadable.json", "library-unreadable-2.json", "library-unreadable-3.json"].map(|n| std::fs::read_to_string(s.dir.join(n)).unwrap());
        assert_eq!(kept, ["one", "two", "three"]);
    }

    /// Another program may be holding the file at the start (Windows): nothing is saved over it,
    /// and it's set aside as soon as it can be.
    #[test]
    fn nothing_is_saved_over_a_library_that_couldnt_be_set_aside() {
        let s = scratch("held");
        std::fs::write(s.library_path(), "held").unwrap();
        assert!(matches!(s.load_after(|_| None), Opened::Unreadable(None)));
        s.clone().save_after(&Library::first(), |_| None);
        assert_eq!(std::fs::read_to_string(s.library_path()).unwrap(), "held");
        s.save(&Library::first());
        assert_eq!(std::fs::read_to_string(s.dir.join("library-unreadable.json")).unwrap(), "held");
        assert!(matches!(s.load(), Opened::Read(_)));
    }

    /// A library that still has a look the person chose (there were several once) opens with everything in it, whatever is written there.
    #[test]
    fn the_look_never_keeps_a_library_from_opening() {
        let lib = Library::sample();
        for look in [serde_json::json!({"style": "Mist", "accent": "Clay", "corners": "Round"}), serde_json::json!(null), serde_json::json!("nonsense")] {
            let mut v = serde_json::to_value(&lib).unwrap();
            v["look"] = look;
            assert_eq!(serde_json::from_value::<Library>(v).unwrap().notebooks.len(), lib.notebooks.len());
        }
    }
}
