//! Export notebook pages to a PDF file (vector ink, pictures as images).
//! A4 pages in points map 1:1 onto PDF points, so no scaling is needed.
//! Options: include the page colour, include the page pattern.

use crate::ink::brush_factor;
use crate::model::*;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct PdfOptions {
    pub background_color: bool,
    pub background_pattern: bool,
    /// The red margin on ruled pages (this device's setting).
    pub margin: bool,
}

/// One picture's pixels, RGBA, row by row.
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

fn rgb(c: [u8; 4]) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

/// Page y goes down; PDF y goes up.
fn fy(y: f32) -> f32 {
    PAGE_H - y
}

fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

fn page_content(nb: &Notebook, page: &Page, opts: PdfOptions, pic_names: &[Option<String>], alpha_names: &mut Vec<u8>) -> String {
    let mut s = String::new();
    // Background colour.
    if opts.background_color && nb.page_color != [0xFF, 0xFF, 0xFF, 0xFF] {
        let _ = writeln!(s, "{} rg 0 0 {} {} re f", rgb(nb.page_color), PAGE_W, PAGE_H);
    }
    // A template replaces the notebook's pattern on its page.
    if let Some(t) = page.template.filter(|_| opts.background_pattern) {
        let bg = if opts.background_color { nb.page_color } else { [0xFF, 0xFF, 0xFF, 0xFF] };
        let drawing = crate::templates::render(&t);
        crate::diagram::pdf_ops(&mut s, &drawing, 0.0, 0.0, PAGE_W, PAGE_H, PAGE_H, Some(bg));
    } else if opts.background_pattern && nb.pattern != Pattern::Blank {
        let _ = writeln!(s, "q {} RG {} rg 0.6 w", rgb(GUIDE_COLOR), rgb(GUIDE_COLOR));
        match nb.pattern {
            Pattern::Blank => {}
            Pattern::Lines => {
                let mut y = LINE_SPACING * 3.0;
                while y < PAGE_H {
                    let _ = writeln!(s, "0 {:.2} m {} {:.2} l S", fy(y), PAGE_W, fy(y));
                    y += LINE_SPACING;
                }
                if opts.margin {
                    let _ = writeln!(s, "{} RG {MARGIN_X:.2} 0 m {MARGIN_X:.2} {PAGE_H} l S", rgb(MARGIN_COLOR));
                }
            }
            Pattern::Grid => {
                let mut x = 0.0;
                while x <= PAGE_W {
                    let _ = writeln!(s, "{:.2} 0 m {:.2} {} l S", x, x, PAGE_H);
                    x += GRID_SPACING;
                }
                let mut y = 0.0;
                while y <= PAGE_H {
                    let _ = writeln!(s, "0 {:.2} m {} {:.2} l S", fy(y), PAGE_W, fy(y));
                    y += GRID_SPACING;
                }
            }
            Pattern::Dots => {
                let mut y = GRID_SPACING;
                while y < PAGE_H {
                    let mut x = GRID_SPACING;
                    while x < PAGE_W {
                        circle(&mut s, x, y, 1.0);
                        x += GRID_SPACING;
                    }
                    y += GRID_SPACING;
                }
                s.push_str("f\n");
            }
        }
        s.push_str("Q\n");
    }
    // Pictures under the ink; charts as lines and text.
    let chart_bg = if opts.background_color { nb.page_color } else { [0xFF, 0xFF, 0xFF, 0xFF] };
    for (pic, name) in page.pictures.iter().zip(pic_names) {
        if let Some(t) = &pic.table {
            let drawing = crate::sheet::render(t, pic.w, pic.h);
            crate::diagram::pdf_ops(&mut s, &drawing, pic.x, pic.y, pic.w, pic.h, PAGE_H, None);
            continue;
        }
        if let Some(d) = &pic.diagram {
            let drawing = crate::diagram::render(d, pic.w, pic.h);
            crate::diagram::pdf_ops(&mut s, &drawing, pic.x, pic.y, pic.w, pic.h, PAGE_H, Some(chart_bg));
            continue;
        }
        if let Some(card) = &pic.text {
            let mut drawing = crate::text::drawing(card, pic.w);
            // Letters as low as on the screen, so they sit on the rules here too.
            for p in &mut drawing.prims {
                if let crate::diagram::Prim::Text { at, size, .. } = p {
                    at[1] += (crate::text::BASELINE - crate::diagram::PDF_BASELINE) * *size;
                }
            }
            let h = crate::text::height(card, pic.w).max(pic.h) + 4.0;
            crate::diagram::pdf_ops(&mut s, &drawing, pic.x, pic.y, pic.w + 8.0, h, PAGE_H, None);
            continue;
        }
        if let Some(name) = name {
            let _ = writeln!(s, "q {:.2} 0 0 {:.2} {:.2} {:.2} cm /{} Do Q", pic.w, pic.h, pic.x, fy(pic.y + pic.h), name);
        }
    }
    // Highlighter under the ink: each colour filled as one shape, so overlaps don't darken (the
    // same as on screen).
    let mut layers: Vec<[u8; 4]> = Vec::new();
    for st in page.strokes.iter().filter(|st| st.brush == Brush::Highlighter && !st.points.is_empty()) {
        if !layers.contains(&st.color) {
            layers.push(st.color);
        }
    }
    for c in layers {
        let a = c[3];
        s.push_str("q ");
        if a < 255 {
            if !alpha_names.contains(&a) {
                alpha_names.push(a);
            }
            let _ = write!(s, "/GA{a} gs ");
        }
        let _ = writeln!(s, "{} rg", rgb(c));
        for st in page.strokes.iter().filter(|st| st.brush == Brush::Highlighter && st.color == c && !st.points.is_empty()) {
            let (polys, _) = crate::see_through::outline(st, egui::Pos2::ZERO, 0.05);
            for poly in polys {
                for (k, q) in poly.iter().enumerate() {
                    let _ = write!(s, "{:.2} {:.2} {} ", q[0], fy(q[1]), if k == 0 { "m" } else { "l" });
                }
                s.push_str("h\n");
            }
        }
        s.push_str("f Q\n");
    }
    // Ink.
    for st in &page.strokes {
        if st.points.is_empty() || st.brush == Brush::Highlighter {
            continue;
        }
        let a = st.color[3];
        s.push_str("q ");
        if a < 255 {
            if !alpha_names.contains(&a) {
                alpha_names.push(a);
            }
            let _ = write!(s, "/GA{a} gs ");
        }
        let _ = writeln!(s, "{} RG {} rg 1 J 1 j", rgb(st.color), rgb(st.color));
        match st.brush {
            Brush::Felt | Brush::Highlighter => {
                let cap = if st.brush == Brush::Highlighter { "0 J 1 j" } else { "1 J 1 j" };
                let _ = writeln!(s, "{} {:.2} w", cap, st.width.max(0.3));
                let p0 = st.points[0];
                if st.points.len() == 1 {
                    let _ = writeln!(s, "{:.2} {:.2} m {:.2} {:.2} l S", p0.x, fy(p0.y), p0.x + 0.01, fy(p0.y));
                } else {
                    let _ = write!(s, "{:.2} {:.2} m", p0.x, fy(p0.y));
                    for p in &st.points[1..] {
                        let _ = write!(s, " {:.2} {:.2} l", p.x, fy(p.y));
                    }
                    s.push_str(" S\n");
                }
            }
            Brush::Fountain | Brush::Brush => variable_outline(&mut s, st),
        }
        s.push_str("Q\n");
    }
    s
}

/// A circle path (four Bézier arcs) at page coordinates.
fn circle(s: &mut String, x: f32, y: f32, r: f32) {
    let k = 0.5523 * r;
    let y = fy(y);
    let _ = write!(
        s,
        "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h ",
        x + r, y,
        x + r, y + k, x + k, y + r, x, y + r,
        x - k, y + r, x - r, y + k, x - r, y,
        x - r, y - k, x - k, y - r, x, y - r,
        x + k, y - r, x + r, y - k, x + r, y
    );
}

/// Fountain / brush ink: a filled outline whose width follows each point, plus round ends.
fn variable_outline(s: &mut String, st: &Stroke) {
    let n = st.points.len();
    let widths: Vec<f32> = (0..n)
        .map(|i| {
            let p = st.points[i];
            let f = if st.brush == Brush::Brush {
                let a = st.points[i.saturating_sub(1)];
                let b = st.points[(i + 1).min(n - 1)];
                brush_factor(egui::vec2(b.x - a.x, b.y - a.y))
            } else {
                1.0
            };
            (st.width * p.w * f).max(0.3)
        })
        .collect();
    if n == 1 {
        circle(s, st.points[0].x, st.points[0].y, widths[0] * 0.5);
        s.push_str("f\n");
        return;
    }
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let prev = st.points[i.saturating_sub(1)];
        let next = st.points[(i + 1).min(n - 1)];
        let (mut dx, mut dy) = (next.x - prev.x, next.y - prev.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            dx = 1.0;
            dy = 0.0;
        } else {
            dx /= len;
            dy /= len;
        }
        let hw = widths[i] * 0.5;
        let p = st.points[i];
        left.push((p.x - dy * hw, p.y + dx * hw));
        right.push((p.x + dy * hw, p.y - dx * hw));
    }
    let _ = write!(s, "{:.2} {:.2} m", left[0].0, fy(left[0].1));
    for (x, y) in &left[1..] {
        let _ = write!(s, " {:.2} {:.2} l", x, fy(*y));
    }
    for (x, y) in right.iter().rev() {
        let _ = write!(s, " {:.2} {:.2} l", x, fy(*y));
    }
    s.push_str(" h ");
    circle(s, st.points[0].x, st.points[0].y, widths[0] * 0.5);
    circle(s, st.points[n - 1].x, st.points[n - 1].y, widths[n - 1] * 0.5);
    s.push_str("f\n");
}

/// Build the PDF bytes for the given pages of a notebook.
pub fn notebook_pdf(nb: &Notebook, pages: &[usize], opts: PdfOptions, mut pixels: impl FnMut(&str) -> Option<Pixels>) -> Vec<u8> {
    // Objects are collected as (body bytes); object n+1 is objs[n].
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let mut add = |objs: &mut Vec<Vec<u8>>, body: Vec<u8>| -> usize {
        objs.push(body);
        objs.len()
    };
    let catalog = add(&mut objs, Vec::new());
    let pages_obj = add(&mut objs, Vec::new());
    let mut kids = Vec::new();
    let mut image_cache: std::collections::HashMap<String, Option<usize>> = Default::default();

    for &pi in pages {
        let Some(page) = nb.pages.get(pi) else { continue };
        // An imported PDF page goes in as the bottom picture.
        let flat;
        let page = if page.background.is_some() {
            flat = Page { strokes: page.strokes.clone(), pictures: page.all_pictures().cloned().collect(), background: None, template: page.template, flagged: false };
            &flat
        } else {
            page
        };
        // Pictures.
        let mut names = Vec::new();
        let mut xobjects = String::new();
        for (k, pic) in page.pictures.iter().enumerate() {
            if !pic.is_image() {
                names.push(None);
                continue;
            }
            let entry = image_cache.entry(pic.id.clone()).or_insert_with(|| None);
            if entry.is_none() {
                if let Some(px) = pixels(&pic.id) {
                    let mut rgb_data = Vec::with_capacity(px.w * px.h * 3);
                    let mut alpha = Vec::with_capacity(px.w * px.h);
                    for c in px.rgba.chunks_exact(4) {
                        rgb_data.extend_from_slice(&c[..3]);
                        alpha.push(c[3]);
                    }
                    let has_alpha = alpha.iter().any(|&a| a != 255);
                    let smask = if has_alpha {
                        let data = deflate(&alpha);
                        let mut body = format!(
                            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                            px.w, px.h, data.len()
                        )
                        .into_bytes();
                        body.extend_from_slice(&data);
                        body.extend_from_slice(b"\nendstream");
                        Some(add(&mut objs, body))
                    } else {
                        None
                    };
                    let data = deflate(&rgb_data);
                    let sm = smask.map(|n| format!(" /SMask {n} 0 R")).unwrap_or_default();
                    let mut body = format!(
                        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode{} /Length {} >>\nstream\n",
                        px.w, px.h, sm, data.len()
                    )
                    .into_bytes();
                    body.extend_from_slice(&data);
                    body.extend_from_slice(b"\nendstream");
                    *entry = Some(add(&mut objs, body));
                }
            }
            match *entry {
                Some(obj) => {
                    let name = format!("Im{k}");
                    let _ = write!(xobjects, "/{name} {obj} 0 R ");
                    names.push(Some(name));
                }
                None => names.push(None),
            }
        }
        let mut alphas = Vec::new();
        // No lines or grid over an imported PDF page.
        let opts_here = if nb.pages[pi].background.is_some() { PdfOptions { background_pattern: false, ..opts } } else { opts };
        let content = page_content(nb, page, opts_here, &names, &mut alphas);
        let data = deflate(content.as_bytes());
        let mut body = format!("<< /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\nendstream");
        let content_obj = add(&mut objs, body);
        let mut gs = String::new();
        for a in alphas {
            let f = a as f32 / 255.0;
            let _ = write!(gs, "/GA{a} << /Type /ExtGState /CA {f:.3} /ca {f:.3} >> ");
        }
        let page_obj = add(
            &mut objs,
            format!(
                "<< /Type /Page /Parent {pages_obj} 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents {content_obj} 0 R /Resources << /XObject << {xobjects}>> /ExtGState << {gs}>> /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >> >>"
            )
            .into_bytes(),
        );
        kids.push(page_obj);
    }
    let kid_refs: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
    objs[pages_obj - 1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kid_refs.join(" "), kids.len()).into_bytes();
    objs[catalog - 1] = format!("<< /Type /Catalog /Pages {pages_obj} 0 R >>").into_bytes();
    let title: String = nb.name.chars().filter(|c| !matches!(c, '(' | ')' | '\\')).collect();
    let info = add(&mut objs, format!("<< /Title ({title}) /Producer (Pen Notes) >>").into_bytes());

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes(),
    );
    out
}

/// Where exported PDFs go, best first: the first that can be written is used. On a computer:
/// Downloads (or Documents, or home). On Android: Download/Pen Notes, which every file manager
/// and a computer over USB can see (it needs "All files access"); otherwise the app's folder in
/// shared storage (Android/data/…, reachable over USB); last the app's private folder.
pub fn export_dirs() -> Vec<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        dirs::download_dir().or_else(dirs::document_dir).or_else(dirs::home_dir).into_iter().collect()
    }
    #[cfg(target_os = "android")]
    {
        let mut out = vec![PathBuf::from(ANDROID_DOWNLOAD).join("Pen Notes")];
        out.extend(crate::ANDROID_EXTERNAL_DIR.get().map(|d| d.join("exports")));
        out.extend(crate::ANDROID_DATA_DIR.get().map(|d| d.join("exports")));
        out
    }
}

/// The tablet's Download folder.
#[cfg(target_os = "android")]
pub const ANDROID_DOWNLOAD: &str = "/storage/emulated/0/Download";

/// How to tell someone where a saved file is: "Download › Pen Notes" rather than a long path.
pub fn folder_name(dir: &Path) -> String {
    #[cfg(target_os = "android")]
    {
        if let Ok(rest) = dir.strip_prefix(ANDROID_DOWNLOAD) {
            return std::iter::once("Download".to_owned()).chain(rest.iter().map(|c| c.to_string_lossy().into_owned())).collect::<Vec<_>>().join(" \u{203a} ");
        }
        if let Ok(rest) = dir.strip_prefix("/storage/emulated/0") {
            return rest.iter().map(|c| c.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" \u{203a} ");
        }
    }
    dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Open a file (or a folder, `reveal` selects the file in it) with the computer's own apps.
#[cfg(not(target_os = "android"))]
pub fn open_on_computer(path: &Path, reveal: bool) -> bool {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let r = if reveal { Command::new("open").arg("-R").arg(path).spawn() } else { Command::new("open").arg(path).spawn() };
    #[cfg(target_os = "windows")]
    let r = if reveal {
        Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()
    } else {
        Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(if reveal { path.parent().unwrap_or(path) } else { path }).spawn();
    r.is_ok()
}

/// Open a web address in the browser.
pub fn open_link(url: &str) -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android_files::open_url(url)
    }
    #[cfg(not(target_os = "android"))]
    {
        use std::process::Command;
        #[cfg(target_os = "macos")]
        let r = Command::new("open").arg(url).spawn();
        #[cfg(target_os = "windows")]
        // Not `cmd /C start`, which would cut the address at its first "&".
        let r = Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let r = Command::new("xdg-open").arg(url).spawn();
        r.is_ok()
    }
}

/// A file name in `dir` that doesn't exist yet: "Name.pdf", "Name 2.pdf"...
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c })
        .collect();
    let clean = if clean.trim().is_empty() { "Untitled".to_owned() } else { clean.trim().to_owned() };
    let mut p = dir.join(format!("{clean}.pdf"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{clean} {n}.pdf"));
        n += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_notebooks_with_one_name_make_two_files() {
        let dir = std::env::temp_dir().join(format!("pen-notes-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut save = |name: &str| {
            let p = free_path(&dir, name);
            std::fs::write(&p, b"x").unwrap();
            p.file_name().unwrap().to_string_lossy().into_owned()
        };
        // Also when the names differ only in what a file name can't have.
        let files = [save("Maths"), save("Maths"), save("Maths 2"), save("A/B"), save("A:B")];
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files, ["Maths.pdf", "Maths 2.pdf", "Maths 2 2.pdf", "A-B.pdf", "A-B 2.pdf"]);
    }

    #[test]
    fn typed_text_sits_as_low_as_on_the_screen() {
        let mut nb = Library::sample().notebooks[0].clone();
        let card = crate::model::TextCard::new("Bring the book");
        let pic = Picture { id: "t".into(), x: 60.0, y: 100.0, w: 200.0, h: 20.0, diagram: None, text: Some(Box::new(card)), table: None };
        let base = crate::tidy::text_base(&pic).unwrap();
        nb.pages[0] = Page { pictures: vec![pic], ..Default::default() };
        let opts = PdfOptions { background_color: false, background_pattern: false, margin: false };
        let ops = page_content(&nb, &nb.pages[0], opts, &[None], &mut Vec::new());
        assert!(ops.contains(&format!("1 0 0 1 60.00 {:.2} Tm (Bring the book)", fy(base))), "{ops}");
    }

    #[test]
    fn sample_notebook_exports() {
        let lib = Library::sample();
        let mut nb = lib.notebooks[0].clone();
        nb.pages[1].pictures.push(Picture { id: "t".into(), x: 330.0, y: 600.0, w: 200.0, h: 150.0, diagram: None, text: None, table: None });
        let pdf = notebook_pdf(&nb, &[0, 1, 2], PdfOptions { background_color: true, background_pattern: true, margin: true }, |_| {
            let (w, h) = (40, 30);
            let rgba = (0..w * h).flat_map(|i| [(i % 255) as u8, 120, 200, if i % 7 == 0 { 0 } else { 255 }]).collect();
            Some(Pixels { w, h, rgba })
        });
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let _ = std::fs::write(std::env::temp_dir().join("pen_notes_test.pdf"), &pdf);
    }

    /// Where a page's drawing has a line from top to bottom.
    fn uprights(nb: &Notebook, page: &Page, margin: bool) -> Vec<String> {
        let s = page_content(nb, page, PdfOptions { background_color: true, background_pattern: true, margin }, &[], &mut Vec::new());
        // "x 0 m x height l S", the colour before it on the margin's.
        let x = |l: &str| l.split(" 0 m ").next().and_then(|a| a.rsplit(' ').next()).unwrap().to_owned();
        s.lines().filter(|l| l.contains(" 0 m ") && l.ends_with(" l S")).map(x).collect()
    }

    #[test]
    fn the_margin_is_on_ruled_pages_only() {
        let mut nb = Notebook::new("Ruled");
        nb.pattern = Pattern::Lines;
        let page = Page::default();
        assert_eq!(uprights(&nb, &page, true), [format!("{MARGIN_X:.2}")]);
        assert!(uprights(&nb, &page, false).is_empty());
        let layout = Page { template: Some(crate::templates::Template { kind: crate::templates::Kind::Todo, tint: 0, date: None }), ..Default::default() };
        assert!(!uprights(&nb, &layout, true).contains(&format!("{MARGIN_X:.2}")));
        nb.pattern = Pattern::Grid;
        assert!(!uprights(&nb, &page, true).contains(&format!("{MARGIN_X:.2}")));
    }
}
