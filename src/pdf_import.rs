//! Importing PDF files: every PDF page becomes a picture that sits under the ink of one notebook
//! page (the page's background), so you can write on top of slides, worksheets and papers.
//!
//! Pages are drawn with hayro, a PDF renderer written in Rust, so this works the same on the Mac
//! and on Android. The work runs on a background thread; the window shows its progress.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Width of a rendered page in pixels (about 150 dpi for an A4 page): sharp when zoomed in,
/// still small enough to keep many pages in memory and to sync.
const RENDER_WIDTH: f32 = 1240.0;

/// One PDF page drawn as a PNG, with the page's size in points.
pub struct RenderedPage {
    pub png: Vec<u8>,
    pub w: f32,
    pub h: f32,
}

/// Where the imported pages go.
#[derive(Clone)]
pub enum Target {
    /// A new notebook (in this folder of the library).
    NewNotebook { folder: Option<String> },
    /// Into an existing notebook (by id), after this page.
    Insert { notebook: String, after: usize },
}

#[derive(Default)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub result: Option<Result<Vec<RenderedPage>, String>>,
}

pub struct Job {
    pub name: String,
    pub target: Target,
    pub progress: Arc<Mutex<Progress>>,
}

impl Job {
    /// Start drawing the pages of `bytes` on a background thread.
    pub fn start(name: String, bytes: Vec<u8>, target: Target) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let p = progress.clone();
        std::thread::spawn(move || {
            let r = render_all(bytes, &p);
            if let Ok(mut g) = p.lock() {
                g.result = Some(r);
            }
        });
        Self { name, target, progress }
    }

    /// (pages done, pages in all).
    pub fn counts(&self) -> (usize, usize) {
        self.progress.lock().map(|g| (g.done, g.total)).unwrap_or((0, 0))
    }

    /// The finished pages (or what went wrong), once the work is over.
    pub fn take_result(&self) -> Option<Result<Vec<RenderedPage>, String>> {
        self.progress.lock().ok()?.result.take()
    }
}

fn render_all(bytes: Vec<u8>, progress: &Arc<Mutex<Progress>>) -> Result<Vec<RenderedPage>, String> {
    let mut out = Vec::new();
    render_each(bytes, |page, done, total| {
        out.push(page);
        if let Ok(mut g) = progress.lock() {
            g.total = total;
            g.done = done;
        }
        true
    })?;
    Ok(out)
}

/// Draws the pages of a PDF one by one, handing each to `f` with (pages done, pages in all);
/// `f` returns false to stop. Returns how many pages were drawn.
pub fn render_each(bytes: Vec<u8>, mut f: impl FnMut(RenderedPage, usize, usize) -> bool) -> Result<usize, String> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::{LoadPdfError, Pdf};
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

    let pdf = Pdf::new(bytes).map_err(|e| match e {
        LoadPdfError::Decryption(_) => "This PDF is locked with a password, so it can't be opened.".to_owned(),
        LoadPdfError::Invalid => "This file couldn't be read as a PDF.".to_owned(),
    })?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err("This PDF has no pages.".into());
    }
    let total = pages.len();
    let cache = RenderCache::new();
    let interpreter = InterpreterSettings::default();
    let settings = RenderSettings::default();
    let mut done = 0;
    for page in pages.iter() {
        let (w, h) = page.render_dimensions();
        let (w, h) = (w.max(1.0), h.max(1.0));
        // Keep the longer side of very large pages within what a texture can hold.
        let scale = (RENDER_WIDTH / w).min(2400.0 / h).min(4.0);
        let pixmap = render(page, &cache, &interpreter, &settings, &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE });
        let png = pixmap.into_png().map_err(|e| format!("A page couldn't be drawn ({e:?})."))?;
        done += 1;
        if !f(RenderedPage { png, w, h }, done, total) {
            break;
        }
    }
    Ok(done)
}

/// The file name without ".pdf", for naming a new notebook.
pub fn notebook_name(path: &std::path::Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if stem.trim().is_empty() { "Imported PDF".to_owned() } else { stem }
}

pub fn is_pdf(path: &std::path::Path, bytes: &[u8]) -> bool {
    bytes.starts_with(b"%PDF") || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// PDF files found in the usual places on this device, newest first (for the in-app list on
/// Android, where there is no "Open" window the app can use).
pub fn find_pdfs(roots: &[PathBuf]) -> Vec<(PathBuf, std::time::SystemTime)> {
    fn walk(dir: &std::path::Path, depth: usize, out: &mut Vec<(PathBuf, std::time::SystemTime)>) {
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
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")) {
                out.push((p, meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
            }
            if out.len() > 500 {
                return;
            }
        }
    }
    let mut out = Vec::new();
    for r in roots {
        walk(r, 0, &mut out);
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn exported_notebook_imports_back() {
        // A notebook PDF made by Pen Notes' own exporter, read back in.
        let mut nb = Notebook::new("Test");
        nb.pages = vec![Page::default(), Page::default()];
        nb.pages[0].strokes.push(Stroke {
            brush: Brush::Felt,
            color: PEN_COLORS[0],
            width: 4.0,
            points: vec![InkPoint { x: 100.0, y: 100.0, w: 1.0 }, InkPoint { x: 400.0, y: 300.0, w: 1.0 }],
        });
        let opts = crate::pdf::PdfOptions { background_color: true, background_pattern: true, margin: true };
        let bytes = crate::pdf::notebook_pdf(&nb, &[0, 1], opts, |_| None);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let pages = render_all(bytes, &progress).expect("renders");
        assert_eq!(pages.len(), 2);
        assert!((pages[0].w - PAGE_W).abs() < 1.0 && (pages[0].h - PAGE_H).abs() < 1.0);
        let img = image::load_from_memory(&pages[0].png).unwrap().to_rgba8();
        assert_eq!(img.width(), 1240);
        // The ink line is drawn: some dark pixels on page 1.
        assert!(img.pixels().any(|p| p.0[0] < 60 && p.0[1] < 60 && p.0[2] < 60));
        assert_eq!(progress.lock().unwrap().done, 2);
    }

    #[test]
    fn charts_export_as_vectors() {
        use crate::diagram::{Diagram, Kind};
        let mut nb = Notebook::new("Charts");
        nb.pages = vec![Page::default()];
        for (k, y) in [(Kind::Bode, 20.0), (Kind::Phase, 420.0)] {
            nb.pages[0].pictures.push(Picture { id: new_id(), x: 20.0, y, w: 555.0, h: 380.0, diagram: Some(Box::new(Diagram::new(k))), text: None, table: None });
        }
        let opts = crate::pdf::PdfOptions { background_color: true, background_pattern: true, margin: true };
        let bytes = crate::pdf::notebook_pdf(&nb, &[0], opts, |_| None);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let pages = render_all(bytes, &progress).expect("renders");
        if let Ok(out) = std::env::var("PEN_NOTES_PDF_OUT") {
            std::fs::write(out, &pages[0].png).unwrap();
        }
        let img = image::load_from_memory(&pages[0].png).unwrap().to_rgba8();
        // Blue curves are drawn.
        assert!(img.pixels().filter(|p| p.0[2] > 180 && p.0[0] < 90).count() > 500);
    }

    #[test]
    fn templates_export_as_vectors() {
        use crate::templates::{Kind, Template, days};
        let mut nb = Notebook::new("Templates");
        nb.pages = Kind::ALL
            .iter()
            .enumerate()
            .map(|(i, &kind)| Page {
                template: Some(Template { kind, tint: (i % 6) as u8, date: kind.step().map(|_| crate::templates::align(kind, days(2026, 11, 26))) }),
                ..Default::default()
            })
            .collect();
        let opts = crate::pdf::PdfOptions { background_color: true, background_pattern: true, margin: true };
        let all: Vec<usize> = (0..nb.pages.len()).collect();
        let bytes = crate::pdf::notebook_pdf(&nb, &all, opts, |_| None);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let pages = render_all(bytes, &progress).expect("renders");
        assert_eq!(pages.len(), Kind::ALL.len());
        for (i, p) in pages.iter().enumerate() {
            let img = image::load_from_memory(&p.png).unwrap().to_rgba8();
            // Every template prints something on the page.
            assert!(img.pixels().filter(|q| q.0[0] < 235 || q.0[2] < 235).count() > 2000, "{:?}", Kind::ALL[i]);
            if let Ok(dir) = std::env::var("PEN_NOTES_TEMPLATES_OUT") {
                std::fs::write(format!("{dir}/{i:02}.png"), &p.png).unwrap();
            }
        }
    }

    #[test]
    fn highlights_export_as_one_layer() {
        // Two yellow highlights that overlap, and a wavy one that runs over itself: in the PDF the
        // overlaps are no darker than the rest.
        let mut nb = Notebook::new("Highlights");
        nb.pages = vec![Page::default()];
        let hl = |pts: Vec<(f32, f32)>| Stroke { brush: Brush::Highlighter, color: HIGHLIGHTER_COLORS[0], width: 20.0, points: pts.into_iter().map(|(x, y)| InkPoint { x, y, w: 1.0 }).collect() };
        nb.pages[0].strokes.push(hl(vec![(100.0, 100.0), (300.0, 100.0)]));
        nb.pages[0].strokes.push(hl(vec![(200.0, 104.0), (400.0, 104.0)]));
        nb.pages[0].strokes.push(hl((0..300).map(|i| { let t = i as f32 * 0.05; (100.0 + t * 15.0 + (t * 2.6).sin() * 25.0, 300.0 + (t * 5.0).sin() * 4.0) }).collect()));
        let opts = crate::pdf::PdfOptions { background_color: true, background_pattern: false, margin: true };
        let bytes = crate::pdf::notebook_pdf(&nb, &[0], opts, |_| None);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let pages = render_all(bytes, &progress).expect("renders");
        let img = image::load_from_memory(&pages[0].png).unwrap().to_rgba8();
        let k = img.width() as f32 / PAGE_W;
        let at = |x: f32, y: f32| img.get_pixel((x * k) as u32, (y * k) as u32).0;
        let (one, both, other) = (at(150.0, 100.0), at(250.0, 102.0), at(350.0, 104.0));
        let close = |a: [u8; 4], b: [u8; 4]| (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= 3);
        assert!(one[2] < 200, "highlighted: {one:?}");
        assert!(close(one, both) && close(both, other), "{one:?} {both:?} {other:?}");
        // Along the wavy one, every spot has the same colour as a single pass.
        for x in [140.0, 180.0, 220.0, 260.0, 300.0] {
            assert!(close(at(x, 300.0), one), "{x}: {:?}", at(x, 300.0));
        }
    }

    #[test]
    fn not_a_pdf_is_refused() {
        let progress = Arc::new(Mutex::new(Progress::default()));
        assert!(render_all(b"hello".to_vec(), &progress).is_err());
    }
}
