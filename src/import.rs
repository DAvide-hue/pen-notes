//! Bringing notes over from other apps, for free: files are read on this device, nothing is sent
//! anywhere and no account is needed.
//!
//! What can be read, and what it becomes:
//! - PDF (what almost every note app can export): one notebook, each PDF page under the ink of a
//!   page, ready to write on.
//! - Pictures (PNG, JPEG): scanned or photographed pages, one per page, grouped by folder.
//! - Xournal++ (.xopp, .xoj) and InkML (.inkml): handwriting stays handwriting, every stroke can
//!   be erased, moved and recoloured.
//! - Evernote (.enex), Google Keep (Google Takeout), Word (.docx), OpenDocument (.odt), Markdown,
//!   plain text and HTML: typed text on pages, with pictures and PDFs attached to the notes.
//! - Spreadsheets (Excel .xlsx, OpenDocument .ods, CSV): every sheet as a table on its pages,
//!   ready to write on (see [`crate::sheet`]).
//! - Folders and ZIP archives of any of these: folders become Pen Notes folders.
//!
//! Files of apps that keep their format to themselves (GoodNotes, Notability, OneNote, Samsung
//! Notes…) are not taken apart: the report says how to export them as PDF from those apps.
//!
//! The work runs on a background thread. Notebooks are handed over one by one as they are ready
//! and pictures go straight to disk, so even a large export doesn't need much memory.

mod ink;
pub(crate) mod notes;
mod svg;
pub mod xml;

use crate::model::*;
use crate::zip;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Space around imported text.
pub const MARGIN: f32 = 56.0;
/// Biggest single file read (a PDF or an export).
const MAX_FILE: u64 = 1 << 30;

/// A notebook made from imported files.
pub struct NewNotebook {
    pub name: String,
    /// Folders (by name, outermost first) it goes in, inside the folder the import started in.
    pub folders: Vec<String>,
    pub pattern: Pattern,
    pub pages: Vec<Page>,
    /// Pictures not saved to disk yet (only when there is no picture folder), by id.
    pub pictures: Vec<(String, Vec<u8>)>,
}

impl NewNotebook {
    fn new(name: impl Into<String>, folders: &[String]) -> Self {
        let name = name.into();
        let name = if name.trim().is_empty() { "Imported notes".to_owned() } else { name.trim().to_owned() };
        Self { name, folders: folders.to_vec(), pattern: Pattern::Blank, pages: Vec::new(), pictures: Vec::new() }
    }
}

/// What happened to one file.
pub struct LogLine {
    pub file: String,
    /// What it became ("notebook “X”, 12 pages"), or why it was left out and what to do instead.
    pub result: Result<String, String>,
}

#[derive(Default)]
pub struct Progress {
    /// The file being read.
    pub current: String,
    pub done: usize,
    pub total: usize,
    /// (pages done, pages in all) of the PDF being drawn.
    pub pages: Option<(usize, usize)>,
    /// Notebooks ready to go into the library.
    pub ready: Vec<NewNotebook>,
    pub log: Vec<LogLine>,
    pub finished: bool,
}

pub struct Job {
    pub progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    /// Starts reading `inputs` (files, folders, ZIPs). Pictures are saved in `pictures_dir` as
    /// "<id>.png" (or kept in memory when there's none).
    pub fn start(inputs: Vec<PathBuf>, pictures_dir: Option<PathBuf>) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c) = (progress.clone(), cancel.clone());
        std::thread::spawn(move || {
            let mut imp = Importer { progress: p.clone(), cancel: c, pictures_dir, archives: Vec::new() };
            imp.run(&inputs);
            if let Ok(mut g) = p.lock() {
                g.finished = true;
            }
        });
        Self { progress, cancel }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Saving pictures: to the picture folder, or kept for the app to hold in memory.
pub struct Pics {
    dir: Option<PathBuf>,
    pub mem: Vec<(String, Vec<u8>)>,
}

impl Pics {
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self { dir: None, mem: Vec::new() }
    }

    /// Saves a PNG and returns its id.
    pub fn save(&mut self, png: Vec<u8>) -> String {
        let id = new_id();
        match &self.dir {
            Some(dir) => {
                let _ = std::fs::write(dir.join(format!("{id}.png")), &png);
            }
            None => self.mem.push((id.clone(), png)),
        }
        id
    }
}

#[derive(Clone)]
enum Src {
    Disk(PathBuf),
    /// (archive, entry)
    Zip(usize, usize),
}

/// A file found in what was chosen: the folders it sits in (below what was chosen) and its name.
#[derive(Clone)]
struct Item {
    dirs: Vec<String>,
    name: String,
    src: Src,
}

struct Importer {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    pictures_dir: Option<PathBuf>,
    archives: Vec<zip::Archive>,
}

pub fn extension(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn stem(name: &str) -> String {
    Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_owned())
}

/// "page 2" before "page 10".
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    m.push(d);
                    y.next();
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then(n.cmp(m));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// What a file is, by its name.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileKind {
    Pdf,
    Picture,
    /// SVG drawings (MyScript Notes / Nebo, reMarkable, Inkscape…).
    Svg,
    Xournal,
    InkMl,
    Evernote,
    Json,
    Text,
    Markdown,
    Html,
    Word,
    OpenDocument,
    /// Excel (.xlsx, .xlsm), OpenDocument (.ods), CSV and tab-separated text.
    Spreadsheet,
    Zip,
    /// Left out without a word (system files, styles of exported web pages).
    Quiet,
    /// The file of an app that keeps its format to itself: (app, how to export it).
    Closed(&'static str, &'static str),
    Unknown,
}

pub fn kind_of(name: &str) -> FileKind {
    let lower = name.to_lowercase();
    if lower == ".ds_store" || lower == "thumbs.db" || lower == "desktop.ini" || lower == "archive_browser.html" || lower.starts_with("._") {
        return FileKind::Quiet;
    }
    match extension(name).as_str() {
        "pdf" => FileKind::Pdf,
        "png" | "jpg" | "jpeg" => FileKind::Picture,
        "svg" | "svgz" => FileKind::Svg,
        "xopp" | "xoj" => FileKind::Xournal,
        "inkml" => FileKind::InkMl,
        "enex" => FileKind::Evernote,
        "json" => FileKind::Json,
        "txt" | "text" => FileKind::Text,
        "md" | "markdown" => FileKind::Markdown,
        "html" | "htm" | "xhtml" => FileKind::Html,
        "docx" => FileKind::Word,
        "odt" => FileKind::OpenDocument,
        "xlsx" | "xlsm" | "ods" | "csv" | "tsv" => FileKind::Spreadsheet,
        "zip" => FileKind::Zip,
        "css" | "js" | "map" | "ini" | "db" | "plist" | "woff" | "woff2" | "ttf" | "otf" | "ico" | "lnk" | "url" | "webloc" => FileKind::Quiet,
        "goodnotes" | "gnote" => FileKind::Closed("GoodNotes", "In GoodNotes, open it and choose Share \u{203a} Export \u{203a} PDF, then import the PDF."),
        "note" => FileKind::Closed("Notability or Supernote", "Export the note as PDF from the app that made it, then import the PDF."),
        "nebo" | "nbn" => FileKind::Closed(
            "MyScript Notes (Nebo)",
            "MyScript doesn't publish how .nebo files are made, so they can't be read directly. In MyScript Notes, open the note, tap the three dots at the top right \u{203a} Export \u{203a} Format: SVG keeps the ink sharp, PDF keeps every page as it looks, Word keeps typed text editable. Then import that file.",
        ),
        "nebobackup" => FileKind::Closed(
            "MyScript Notes (a backup)",
            "Restore the backup in MyScript Notes, then export the notes as SVG, PDF or Word and import those.",
        ),
        "one" | "onepkg" | "onetoc2" => FileKind::Closed("OneNote", "In OneNote, export the page, section or notebook as PDF (or Word), then import that."),
        "sdoc" | "sdocx" | "spd" | "snb" => FileKind::Closed("Samsung Notes", "In Samsung Notes, open the note and save or share it as a PDF file, then import the PDF."),
        "rnote" => FileKind::Closed("Rnote", "In Rnote, export the document as Xournal++ (.xopp) to keep the strokes editable, or as PDF."),
        "pages" | "key" | "numbers" => FileKind::Closed("Apple Pages, Keynote or Numbers", "Export it as PDF (or Pages as Word), then import that."),
        "doc" | "rtf" | "wpd" => FileKind::Closed("an older word processor", "Save it as Word (.docx) or PDF, then import that."),
        "xls" | "xlsb" => FileKind::Closed("an older Excel file", "In Excel, choose File \u{203a} Save As \u{203a} Excel Workbook (.xlsx), then import that. (LibreOffice and Google Sheets can save it as .xlsx too.)"),
        "ppt" | "pptx" | "odp" => FileKind::Closed("a presentation", "Save or export it as PDF, then import the PDF."),
        "heic" | "heif" | "webp" | "gif" | "bmp" | "tif" | "tiff" => FileKind::Closed("a picture format Pen Notes doesn't read", "Save or export it as PNG, JPEG or PDF, then import that."),
        _ => FileKind::Unknown,
    }
}

impl Importer {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn set(&self, f: impl FnOnce(&mut Progress)) {
        if let Ok(mut g) = self.progress.lock() {
            f(&mut g);
        }
    }

    fn log(&self, file: &str, result: Result<String, String>) {
        let file = file.to_owned();
        self.set(|g| g.log.push(LogLine { file, result }));
    }

    fn emit(&self, nb: NewNotebook) {
        self.set(|g| g.ready.push(nb));
    }

    fn pics(&self) -> Pics {
        Pics { dir: self.pictures_dir.clone(), mem: Vec::new() }
    }

    fn run(&mut self, inputs: &[PathBuf]) {
        let mut items = Vec::new();
        for p in inputs {
            self.expand(p, &mut items);
        }
        self.set(|g| g.total = items.len());
        let mut groups: BTreeMap<Vec<String>, Vec<Item>> = BTreeMap::new();
        for it in items {
            groups.entry(it.dirs.clone()).or_default().push(it);
        }
        for (dirs, mut group) in groups {
            if self.cancelled() {
                break;
            }
            group.sort_by(|a, b| natural_cmp(&a.name, &b.name));
            self.folder(&dirs, &group);
        }
    }

    // ------------------------------------------------------------------ finding the files

    fn expand(&mut self, path: &Path, items: &mut Vec<Item>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if path.is_dir() {
            self.walk_dir(path, vec![name], items, 0);
        } else if kind_of(&name) == FileKind::Zip {
            match std::fs::File::open(path).map_err(|e| format!("It couldn't be opened ({e}).")).and_then(|f| zip::Archive::open(Box::new(f))) {
                Ok(a) => self.add_archive(a, Vec::new(), &stem(&name), items, 0),
                Err(e) => self.log(&name, Err(e)),
            }
        } else {
            items.push(Item { dirs: Vec::new(), name, src: Src::Disk(path.to_path_buf()) });
        }
    }

    fn walk_dir(&mut self, dir: &Path, dirs: Vec<String>, items: &mut Vec<Item>, depth: usize) {
        if depth > 10 || items.len() > 50_000 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                let mut d = dirs.clone();
                d.push(name);
                self.walk_dir(&p, d, items, depth + 1);
            } else if kind_of(&name) == FileKind::Zip {
                match std::fs::File::open(&p).map_err(|e| format!("It couldn't be opened ({e}).")).and_then(|f| zip::Archive::open(Box::new(f))) {
                    Ok(a) => self.add_archive(a, dirs.clone(), &stem(&name), items, depth + 1),
                    Err(e) => self.log(&name, Err(e)),
                }
            } else {
                items.push(Item { dirs: dirs.clone(), name, src: Src::Disk(p) });
            }
        }
    }

    /// The files in a ZIP archive. They go in a folder named after the archive (or after the one
    /// folder everything in it is in); a ZIP of a single file needs no folder.
    fn add_archive(&mut self, a: zip::Archive, base: Vec<String>, stem_name: &str, items: &mut Vec<Item>, depth: usize) {
        let idx = self.archives.len();
        let files: Vec<(usize, Vec<String>)> = a
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_dir())
            .map(|(i, e)| (i, e.name.split('/').filter(|c| !c.is_empty() && *c != "." && *c != "..").map(str::to_owned).collect::<Vec<_>>()))
            .filter(|(_, c)| !c.is_empty() && !c.iter().any(|p| p.starts_with('.') || p == "__MACOSX"))
            .collect();
        self.archives.push(a);
        let one_top = !files.is_empty() && files.iter().all(|(_, c)| c.len() > 1 && c[0] == files[0].1[0]);
        let several = files.len() > 1;
        let mut nested = Vec::new();
        for (i, comps) in files {
            let mut dirs = base.clone();
            if several && !one_top {
                dirs.push(stem_name.to_owned());
            }
            dirs.extend(comps[..comps.len() - 1].iter().cloned());
            let name = comps.last().cloned().unwrap_or_default();
            if kind_of(&name) == FileKind::Zip {
                nested.push((i, dirs, name));
            } else {
                items.push(Item { dirs, name, src: Src::Zip(idx, i) });
            }
        }
        for (i, dirs, name) in nested {
            if depth >= 3 {
                self.log(&name, Err("ZIP files inside ZIP files inside ZIP files aren't opened.".into()));
                continue;
            }
            match self.archives[idx].read(i).and_then(zip::Archive::from_bytes) {
                Ok(a) => self.add_archive(a, dirs, &stem(&name), items, depth + 1),
                Err(e) => self.log(&name, Err(e)),
            }
        }
    }

    fn read(&mut self, item: &Item) -> Result<Vec<u8>, String> {
        match &item.src {
            Src::Disk(p) => {
                let len = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                if len > MAX_FILE {
                    return Err("It is too big to import (over 1 GB).".into());
                }
                std::fs::read(p).map_err(|e| format!("It couldn't be read ({e})."))
            }
            Src::Zip(a, i) => self.archives[*a].read(*i),
        }
    }

    /// Another file of the same folder, by name (case doesn't matter).
    fn sibling(&mut self, group: &[Item], name: &str) -> Option<Vec<u8>> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let item = group.iter().find(|i| i.name.eq_ignore_ascii_case(base))?.clone();
        self.read(&item).ok()
    }

    // ------------------------------------------------------------------ one folder

    fn folder(&mut self, dirs: &[String], group: &[Item]) {
        // Pictures and drawings are pages. Those in a folder make one notebook named after it; loose
        // ones make one notebook per series ("Signals 1.svg", "Signals 2.svg" → "Signals").
        let mut sheets: BTreeMap<String, Sheets> = BTreeMap::new();
        let mut sheet = |name: &str| -> String {
            let key = if dirs.is_empty() { series(name).to_lowercase() } else { String::new() };
            sheets.entry(key.clone()).or_insert_with(|| {
                let title = match dirs.last() {
                    Some(d) => d.clone(),
                    None => {
                        let s = series(name);
                        if s.chars().filter(|c| c.is_alphabetic()).count() >= 4 { s } else { "Pictures".into() }
                    }
                };
                Sheets { nb: NewNotebook::new(title, &dirs[..dirs.len().saturating_sub(1)]), files: Vec::new(), drawings: 0 }
            });
            key
        };
        let mut found: Vec<(String, Vec<Page>, Vec<(String, Vec<u8>)>, bool, String)> = Vec::new();
        let mut keep: Vec<notes::KeepNote> = Vec::new();
        let json_stems: std::collections::HashSet<String> =
            group.iter().filter(|i| kind_of(&i.name) == FileKind::Json).map(|i| stem(&i.name).to_lowercase()).collect();
        for item in group {
            if self.cancelled() {
                return;
            }
            let name = item.name.clone();
            self.set(|g| {
                g.current = name.clone();
                g.pages = None;
            });
            let kind = kind_of(&item.name);
            match kind {
                FileKind::Quiet => {}
                // Google Keep exports every note twice, as .json and as .html: the JSON is enough.
                FileKind::Html if json_stems.contains(&stem(&item.name).to_lowercase()) => {}
                FileKind::Closed(app, how) => self.log(&item.name, Err(format!("A file of {app}, which keeps its format to itself. {how}"))),
                FileKind::Unknown => self.log(&item.name, Err("Pen Notes doesn't know this kind of file.".into())),
                FileKind::Zip => {}
                FileKind::Picture => match self.read(item).and_then(|b| picture_pages(&b)) {
                    Ok(parts) => {
                        let mut pics = self.pics();
                        let pages = parts.into_iter().map(|(png, w, h)| background_page(pics.save(png), w as f32, h as f32)).collect();
                        found.push((sheet(&item.name), pages, pics.mem, false, item.name.clone()));
                    }
                    Err(e) => self.log(&item.name, Err(e)),
                },
                FileKind::Svg => {
                    let mut pics = self.pics();
                    match self.read(item).and_then(|b| svg::svg_pages(&b, &mut pics)) {
                        Ok(pages) => found.push((sheet(&item.name), pages, pics.mem, true, item.name.clone())),
                        Err(e) => self.log(&item.name, Err(e)),
                    }
                }
                FileKind::Json => match self.read(item) {
                    Ok(bytes) => match notes::keep_note(&bytes) {
                        Some(n) if n.trashed => {}
                        Some(n) => keep.push(n),
                        None => self.log(&item.name, Err("A JSON file that isn't a Google Keep note.".into())),
                    },
                    Err(e) => self.log(&item.name, Err(e)),
                },
                _ => {
                    let r = self.read(item).and_then(|bytes| self.file(kind, item, bytes, dirs, group));
                    self.log(&item.name, r);
                }
            }
            self.set(|g| g.done += 1);
        }
        drop(sheet);
        for (key, pages, mem, drawing, file) in found {
            let sh = sheets.get_mut(&key).unwrap();
            sh.nb.pages.extend(pages);
            sh.nb.pictures.extend(mem);
            sh.files.push(file);
            sh.drawings += drawing as usize;
        }
        for (_, mut sh) in sheets {
            if sh.nb.pages.is_empty() {
                continue;
            }
            if dirs.is_empty() && sh.files.len() == 1 {
                sh.nb.name = stem(&sh.files[0]);
            }
            let n = sh.nb.pages.len();
            let name = sh.nb.name.clone();
            self.emit(sh.nb);
            let photos = sh.files.len() - sh.drawings;
            let label = match (sh.drawings, photos) {
                _ if sh.files.len() == 1 => sh.files[0].clone(),
                (0, p) => plural(p, "picture"),
                (d, 0) => plural(d, "drawing"),
                (d, p) => format!("{} and {}", plural(d, "drawing"), plural(p, "picture")),
            };
            self.log(&label, Ok(format!("notebook \u{201c}{name}\u{201d}, {}", plural(n, "page"))));
        }
        if !keep.is_empty() {
            self.keep_notebooks(dirs, group, keep);
        }
    }

    /// One file that becomes one notebook (or a folder of them, for Evernote).
    fn file(&mut self, kind: FileKind, item: &Item, bytes: Vec<u8>, dirs: &[String], group: &[Item]) -> Result<String, String> {
        let title = stem(&item.name);
        let mut nb = NewNotebook::new(title.clone(), dirs);
        match kind {
            FileKind::Pdf => {
                let mut pics = self.pics();
                nb.pages = self.pdf_pages(bytes, &mut pics)?;
                nb.pictures = pics.mem;
            }
            FileKind::Xournal => {
                let doc = ink::open_xournal(&bytes)?;
                // A PDF or picture the pages are drawn on, found next to the file.
                let mut files = HashMap::new();
                for f in ink::xournal_files(&doc) {
                    if let Some(b) = self.sibling(group, &f) {
                        files.insert(f, b);
                    } else if let Src::Disk(p) = &item.src {
                        if let Some(b) = p.parent().and_then(|d| std::fs::read(d.join(Path::new(&f).file_name()?)).ok()) {
                            files.insert(f, b);
                        }
                    }
                }
                let mut pics = self.pics();
                let progress = self.progress.clone();
                let r = ink::xournal(&doc, &files, &mut pics, &mut |done, total| {
                    if let Ok(mut g) = progress.lock() {
                        g.pages = Some((done, total));
                    }
                })?;
                nb.pages = r.pages;
                nb.pattern = r.pattern;
                nb.pictures = pics.mem;
                if !r.missing.is_empty() {
                    let n = nb.pages.len();
                    let name = nb.name.clone();
                    self.emit(nb);
                    return Ok(format!(
                        "notebook \u{201c}{name}\u{201d}, {n} page{} \u{2014} the strokes are there, but {} wasn't found next to it, so the pages are drawn without it",
                        if n == 1 { "" } else { "s" },
                        r.missing.join(", ")
                    ));
                }
            }
            FileKind::InkMl => {
                nb.pages = ink::inkml(&bytes)?;
            }
            FileKind::Evernote => return self.evernote(&bytes, &title, dirs),
            FileKind::Text | FileKind::Markdown => {
                let text = notes::decode_text(&bytes);
                let text = if kind == FileKind::Markdown { notes::markdown(&text) } else { xml::tidy_text(&text) };
                if text.trim().is_empty() {
                    return Err("The file is empty.".into());
                }
                nb.pages = text_pages(&text);
            }
            FileKind::Html => {
                let (heading, text) = notes::html(&bytes);
                if let Some(h) = heading.filter(|h| !h.trim().is_empty()) {
                    nb.name = h.trim().to_owned();
                }
                if text.trim().is_empty() {
                    return Err("There is no text in this page.".into());
                }
                nb.pages = text_pages(&text);
            }
            FileKind::Word | FileKind::OpenDocument => {
                let (text, images) = if kind == FileKind::Word { notes::docx(bytes)? } else { notes::odt(bytes)? };
                nb.pages = if text.trim().is_empty() { Vec::new() } else { text_pages(&text) };
                let mut pics = self.pics();
                for img in images {
                    if let Ok((png, w, h)) = to_png(&img) {
                        let id = pics.save(png);
                        nb.pages.push(background_page(id, w as f32, h as f32));
                    }
                }
                nb.pictures = pics.mem;
                if nb.pages.is_empty() {
                    return Err("The document is empty.".into());
                }
            }
            FileKind::Spreadsheet => {
                let sheets = crate::sheet::read(&item.name, bytes)?;
                let (pages, cut) = crate::sheet::pages(&sheets);
                nb.pages = pages;
                let cut = cut || sheets.iter().any(|s| s.cut);
                if !nb.pages.is_empty() && (sheets.len() > 1 || cut) {
                    let (n, name, k) = (nb.pages.len(), nb.name.clone(), sheets.len());
                    self.emit(nb);
                    return Ok(format!(
                        "notebook \u{201c}{name}\u{201d}, {}, from {}{}",
                        plural(n, "page"),
                        plural(k, "sheet"),
                        if cut { " \u{2014} it's very big, so only the beginning was imported" } else { "" }
                    ));
                }
            }
            _ => return Err("Pen Notes doesn't know this kind of file.".into()),
        }
        if nb.pages.is_empty() {
            return Err("Nothing in it could be imported.".into());
        }
        let n = nb.pages.len();
        let name = nb.name.clone();
        self.emit(nb);
        Ok(format!("notebook \u{201c}{name}\u{201d}, {n} page{}", if n == 1 { "" } else { "s" }))
    }

    /// The pages of a PDF, each drawn under the ink of a page.
    fn pdf_pages(&self, bytes: Vec<u8>, pics: &mut Pics) -> Result<Vec<Page>, String> {
        let mut pages = Vec::new();
        let cancel = self.cancel.clone();
        crate::pdf_import::render_each(bytes, |rp, done, total| {
            let id = pics.save(rp.png);
            pages.push(background_page(id, rp.w, rp.h));
            self.set(|g| g.pages = Some((done, total)));
            !cancel.load(Ordering::Relaxed)
        })?;
        Ok(pages)
    }

    /// An Evernote export: a folder named after it, a notebook for each note.
    fn evernote(&mut self, bytes: &[u8], title: &str, dirs: &[String]) -> Result<String, String> {
        let notes = notes::enex(bytes)?;
        let mut folders = dirs.to_vec();
        folders.push(title.to_owned());
        let (mut made, mut skipped) = (0, Vec::new());
        for note in notes {
            if self.cancelled() {
                break;
            }
            let mut nb = NewNotebook::new(note.title.clone(), &folders);
            let mut pics = self.pics();
            let body = if note.title.trim().is_empty() { note.text.clone() } else { format!("# {}\n\n{}", note.title.trim(), note.text) };
            nb.pages = text_pages(&body);
            for (name, mime, data) in note.attachments {
                if mime == "application/pdf" || extension(&name) == "pdf" {
                    match self.pdf_pages(data, &mut pics) {
                        Ok(p) => nb.pages.extend(p),
                        Err(e) => skipped.push(format!("{name} ({e})")),
                    }
                } else if mime.starts_with("image/") {
                    match to_png(&data) {
                        Ok((png, w, h)) => {
                            let id = pics.save(png);
                            nb.pages.push(background_page(id, w as f32, h as f32));
                        }
                        Err(_) => skipped.push(format!("{name} ({mime})")),
                    }
                } else {
                    skipped.push(if name.is_empty() { mime.clone() } else { name.clone() });
                }
            }
            nb.pictures = pics.mem;
            if nb.pages.is_empty() {
                continue;
            }
            made += 1;
            self.emit(nb);
        }
        if made == 0 {
            return Err("There are no notes in this export.".into());
        }
        let mut s = format!("folder \u{201c}{title}\u{201d}, {made} note{}", if made == 1 { "" } else { "s" });
        if !skipped.is_empty() {
            s.push_str(&format!(" \u{2014} attachments left out: {}", skipped.join(", ")));
        }
        Ok(s)
    }

    /// Google Keep notes of one folder: a notebook for each label (notes without one go in
    /// "Google Keep"), a page (or more) for each note, newest first.
    fn keep_notebooks(&mut self, dirs: &[String], group: &[Item], mut notes: Vec<notes::KeepNote>) {
        notes.sort_by(|a, b| b.edited.cmp(&a.edited));
        let mut by_label: BTreeMap<String, Vec<notes::KeepNote>> = BTreeMap::new();
        for n in notes {
            let label = n.labels.first().cloned().unwrap_or_else(|| "Google Keep".to_owned());
            by_label.entry(label).or_default().push(n);
        }
        // Keep's export folder is called "Keep": its notebooks go straight in it.
        for (label, notes) in by_label {
            let mut nb = NewNotebook::new(label.clone(), dirs);
            let mut pics = self.pics();
            let count = notes.len();
            for n in notes {
                nb.pages.extend(text_pages(&n.as_text()));
                for file in &n.attachments {
                    let data = self.sibling(group, file).or_else(|| {
                        // Keep sometimes names the file ".jpg" when it is ".jpeg", or the other way round.
                        let s = stem(file);
                        ["jpg", "jpeg", "png"].iter().find_map(|e| self.sibling(group, &format!("{s}.{e}")))
                    });
                    if let Some((png, w, h)) = data.and_then(|d| to_png(&d).ok()) {
                        let id = pics.save(png);
                        nb.pages.push(background_page(id, w as f32, h as f32));
                    }
                }
            }
            nb.pictures = pics.mem;
            let pages = nb.pages.len();
            self.emit(nb);
            self.log(
                &format!("Google Keep \u{2014} {label}"),
                Ok(format!("notebook \u{201c}{label}\u{201d}, {count} note{}, {pages} page{}", if count == 1 { "" } else { "s" }, if pages == 1 { "" } else { "s" })),
            );
        }
    }
}

// ------------------------------------------------------------------ pages

/// A page with a picture (a scan, a slide, a PDF page) under the ink, as large as fits.
pub fn background_page(id: String, w: f32, h: f32) -> Page {
    let k = (PAGE_W / w.max(1.0)).min(PAGE_H / h.max(1.0));
    let (pw, ph) = (w * k, h * k);
    Page { background: Some(Picture::image(id, (PAGE_W - pw) / 2.0, (PAGE_H - ph) / 2.0, pw, ph)), ..Default::default() }
}

/// Typed text on as many pages as it needs.
pub fn text_pages(text: &str) -> Vec<Page> {
    let w = PAGE_W - 2.0 * MARGIN;
    let max_h = PAGE_H - 2.0 * MARGIN;
    crate::text::paginate(text, TextCard::default_size(), w, max_h)
        .into_iter()
        .map(|t| {
            let card = TextCard::new(t);
            let h = crate::text::height(&card, w);
            Page { pictures: vec![Picture { id: new_id(), x: MARGIN, y: MARGIN, w, h, diagram: None, text: Some(Box::new(card)), table: None }], ..Default::default() }
        })
        .collect()
}

/// Longest side of an imported picture, in pixels.
const MAX_PICTURE: u32 = 2000;

/// Pictures or drawings becoming one notebook.
struct Sheets {
    nb: NewNotebook,
    files: Vec<String>,
    drawings: usize,
}

/// The name that pages exported one per file share: "Signals page 2.svg" → "Signals".
fn series(name: &str) -> String {
    let st = stem(name);
    // Trailing numbers, separators and a bracketed number: "Scan (3)", "Notes-12", "Page_04".
    let cut = |s: &str| -> String {
        let mut t = s;
        loop {
            let before = t;
            for (open, close) in [('(', ')'), ('[', ']')] {
                if let Some(inner) = t.strip_suffix(close) {
                    if let Some(at) = inner.rfind(open) {
                        let n = inner[at + 1..].trim();
                        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                            t = &inner[..at];
                        }
                    }
                }
            }
            t = t.trim_end_matches(|c: char| c.is_ascii_digit() || " -_.#".contains(c));
            if t == before {
                return t.to_owned();
            }
        }
    };
    let mut t = cut(&st);
    for word in ["page", "pagina", "pag", "pg", "seite", "sheet", "p"] {
        let n = t.len();
        if n >= word.len() && t.is_char_boundary(n - word.len()) && t[n - word.len()..].eq_ignore_ascii_case(word) && !t[..n - word.len()].chars().last().is_some_and(|c| c.is_alphanumeric()) {
            t = cut(&t[..n - word.len()]);
            break;
        }
    }
    if t.trim().is_empty() { st } else { t }
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// A picture as pages. One much taller than a page (a whole notebook exported as one long image,
/// or a long screenshot) is cut into pages where a row is empty, so no line of writing is cut in
/// half; anything else is one page.
pub fn picture_pages(bytes: &[u8]) -> Result<Vec<(Vec<u8>, u32, u32)>, String> {
    use image::ImageDecoder;
    let bad = |e: image::ImageError| format!("The picture couldn't be read ({e}).");
    let ratio = PAGE_H / PAGE_W;
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("The picture couldn't be read ({e})."))?.into_dimensions().map_err(bad)?;
    if (h as f32) <= w as f32 * ratio * 1.35 || w as u64 * h as u64 > 150_000_000 {
        return Ok(vec![to_png(bytes)?]);
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("The picture couldn't be read ({e})."))?;
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(bad)?;
    img.apply_orientation(orientation);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let page = (w as f32 * ratio) as u32;
    if h as f32 <= page as f32 * 1.35 || page == 0 {
        return Ok(vec![to_png(bytes)?]);
    }
    // How much ink each row has: pixels that differ from the paper (the top-left corner).
    let paper = *rgba.get_pixel(0, 0);
    let ink: Vec<u32> = (0..h)
        .map(|y| {
            (0..w)
                .filter(|&x| {
                    let p = rgba.get_pixel(x, y);
                    (0..3).any(|c| (p[c] as i32 - paper[c] as i32).abs() > 48) && p[3] > 32
                })
                .count() as u32
        })
        .collect();
    let mut parts = Vec::new();
    let mut top = 0u32;
    while top < h {
        let end = if h - top <= page + page / 50 {
            h
        } else {
            let target = top + page;
            let lo = top + page * 7 / 10;
            // The emptiest row near the page's end; the nearest of equally empty ones.
            (lo..=target).min_by_key(|&y| (ink[y as usize], target - y)).unwrap_or(target)
        };
        let slice = image::DynamicImage::ImageRgba8(image::imageops::crop_imm(&rgba, 0, top, w, end - top).to_image());
        let slice = if slice.width().max(slice.height()) > MAX_PICTURE { slice.resize(MAX_PICTURE, MAX_PICTURE, image::imageops::FilterType::Triangle) } else { slice };
        let mut out = Vec::new();
        slice.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(bad)?;
        parts.push((out, slice.width(), slice.height()));
        top = end;
    }
    Ok(parts)
}

/// A PNG or JPEG as a PNG no larger than 2000 pixels, turned the right way up (photos taken with a
/// phone say how it was held). Returns (PNG, width, height).
pub fn to_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    use image::ImageDecoder;
    let bad = |e: image::ImageError| format!("The picture couldn't be read ({e}).");
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("The picture couldn't be read ({e})."))?;
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(bad)?;
    img.apply_orientation(orientation);
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err("The picture is empty.".into());
    }
    if format == Some(image::ImageFormat::Png) && w.max(h) <= MAX_PICTURE && orientation == image::metadata::Orientation::NoTransforms {
        return Ok((bytes.to_vec(), w, h));
    }
    let img = if w.max(h) > MAX_PICTURE { img.resize(MAX_PICTURE, MAX_PICTURE, image::imageops::FilterType::Triangle) } else { img };
    let img = image::DynamicImage::ImageRgba8(img.to_rgba8());
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(bad)?;
    Ok((out, img.width(), img.height()))
}

/// Files and folders worth offering in the in-app list (where there's no "Open" window): what
/// Pen Notes reads, newest first.
pub fn find_importable(roots: &[PathBuf]) -> Vec<(PathBuf, std::time::SystemTime)> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, std::time::SystemTime)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if depth < 3 {
                    walk(&p, depth + 1, out);
                }
            } else if !matches!(kind_of(&name), FileKind::Quiet | FileKind::Unknown | FileKind::Json | FileKind::Closed(..)) {
                out.push((p, meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
            }
            if out.len() > 800 {
                return;
            }
        }
    }
    let mut out = Vec::new();
    for r in roots {
        walk(r, 0, &mut out);
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(paths: Vec<PathBuf>) -> Progress {
        let job = Job::start(paths, None);
        for _ in 0..2000 {
            if job.progress.lock().unwrap().finished {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut g = job.progress.lock().unwrap();
        std::mem::take(&mut *g)
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pen-notes-import-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn pages_saved_one_per_file_stay_together() {
        assert_eq!(series("Signals page 2.svg"), "Signals");
        assert_eq!(series("Notebook-12.png"), "Notebook");
        assert_eq!(series("Meeting (2 pages).svg"), "Meeting (2 pages)");
        assert_eq!(series("Recap.svg"), "Recap");
        assert_eq!(series("Scan (3).jpg"), "Scan");
        assert_eq!(series("Lecture p4.svg"), "Lecture");
        assert_eq!(series("12.png"), "12");
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["page 10.png", "page 2.png", "Page 1.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Page 1.png", "page 2.png", "page 10.png"]);
    }

    #[test]
    fn folders_zips_text_and_pictures() {
        let d = tmp("mixed");
        let notes = d.join("Uni");
        std::fs::create_dir_all(notes.join("Scans")).unwrap();
        std::fs::write(notes.join("Ideas.md"), "---\ntags: x\n---\n# Ideas\n\nSome **bold** text and a [link](https://example.com).\n\n- [ ] call Anna\n- [x] buy paper").unwrap();
        std::fs::write(notes.join("Scans").join("p2.png"), png(40, 60)).unwrap();
        std::fs::write(notes.join("Scans").join("p1.png"), png(60, 40)).unwrap();
        std::fs::write(notes.join("old.goodnotes"), b"whatever").unwrap();
        std::fs::write(notes.join(".DS_Store"), b"x").unwrap();
        let keep = |title: &str, label: &str, t: i64| {
            format!(
                r#"{{"color":"DEFAULT","isTrashed":false,"isPinned":false,"isArchived":false,"textContent":"Text of {title}","title":"{title}","userEditedTimestampUsec":{t},"labels":[{{"name":"{label}"}}]}}"#
            )
        };
        let z = crate::zip::write_zip(
            &[
                ("Takeout/Keep/A.json", keep("A", "Work", 1).as_bytes()),
                ("Takeout/Keep/A.html", b"<html><body>A</body></html>"),
                ("Takeout/Keep/B.json", keep("B", "Work", 2).as_bytes()),
                ("Takeout/Keep/C.json", br#"{"title":"C","textContent":"gone","isTrashed":true,"userEditedTimestampUsec":3}"#),
                ("Takeout/Keep/D.json", br#"{"title":"Groceries","listContent":[{"text":"milk","isChecked":true},{"text":"eggs","isChecked":false}],"isTrashed":false,"userEditedTimestampUsec":4}"#),
                ("Takeout/archive_browser.html", b"<html></html>"),
            ],
            false,
        );
        std::fs::write(d.join("takeout-2026.zip"), z).unwrap();
        let p = run(vec![notes.clone(), d.join("takeout-2026.zip")]);
        let names: Vec<(String, Vec<String>, usize)> = p.ready.iter().map(|n| (n.name.clone(), n.folders.clone(), n.pages.len())).collect();
        assert!(names.contains(&("Ideas".into(), vec!["Uni".into()], 1)), "{names:?}");
        assert!(names.contains(&("Scans".into(), vec!["Uni".into()], 2)), "{names:?}");
        assert!(names.contains(&("Work".into(), vec!["Takeout".into(), "Keep".into()], 2)), "{names:?}");
        assert!(names.contains(&("Google Keep".into(), vec!["Takeout".into(), "Keep".into()], 1)), "{names:?}");
        assert_eq!(p.ready.len(), 4, "{names:?}");
        // Pictures in name order: p1 (landscape) first.
        let scans = p.ready.iter().find(|n| n.name == "Scans").unwrap();
        let bg = scans.pages[0].background.as_ref().unwrap();
        assert!(bg.w > bg.h);
        assert_eq!(scans.pictures.len(), 2);
        // Markdown: front matter gone, emphasis gone, checkboxes kept.
        let ideas = p.ready.iter().find(|n| n.name == "Ideas").unwrap();
        let text = &ideas.pages[0].pictures[0].text.as_ref().unwrap().text;
        assert!(text.starts_with("# Ideas"), "{text}");
        assert!(text.contains("Some bold text and a link (https://example.com)."), "{text}");
        assert!(text.contains("[ ] call Anna") && text.contains("[x] buy paper"), "{text}");
        let groceries = p.ready.iter().find(|n| n.name == "Google Keep").unwrap();
        let text = &groceries.pages[0].pictures[0].text.as_ref().unwrap().text;
        assert!(text.contains("# Groceries") && text.contains("[x] milk") && text.contains("[ ] eggs"), "{text}");
        // Work: newest note first.
        let work = p.ready.iter().find(|n| n.name == "Work").unwrap();
        assert!(work.pages[0].pictures[0].text.as_ref().unwrap().text.contains("# B"));
        // The GoodNotes file is reported with what to do instead; system files are not mentioned.
        assert!(p.log.iter().any(|l| l.file == "old.goodnotes" && l.result.as_ref().is_err_and(|e| e.contains("PDF"))));
        assert!(!p.log.iter().any(|l| l.file.contains("DS_Store") || l.file.contains("archive_browser")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_long_picture_is_cut_into_pages_between_lines() {
        // Lines of "writing" 10 px tall every 20 px: rows 5–14 of every 20 are dark.
        let img = image::RgbaImage::from_fn(100, 600, |_, y| if (5..15).contains(&(y % 20)) { image::Rgba([20, 20, 20, 255]) } else { image::Rgba([255, 255, 255, 255]) });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let parts = picture_pages(&bytes).unwrap();
        assert!(parts.len() >= 4, "{}", parts.len());
        let mut at = 0;
        for (_, w, h) in &parts[..parts.len() - 1] {
            assert_eq!(*w, 100);
            at += h;
            assert!(!(5..15).contains(&(at % 20)), "cut through a line at row {at}");
        }
        assert_eq!(at + parts.last().unwrap().2, 600);
        // An ordinary picture stays whole.
        assert_eq!(picture_pages(&png(300, 400)).unwrap().len(), 1);
    }

    #[test]
    fn pictures_are_turned_and_shrunk() {
        let (png_bytes, w, h) = to_png(&png(3000, 1000)).unwrap();
        assert_eq!((w, h), (2000, 667));
        assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        let small = png(30, 20);
        let (same, _, _) = to_png(&small).unwrap();
        assert_eq!(same, small);
        assert!(to_png(b"nope").is_err());
    }
}
