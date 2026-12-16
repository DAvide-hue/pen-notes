//! Handwriting from other apps, kept as strokes you can erase, move and recolour:
//! Xournal++ and Xournal (.xopp, .xoj) and InkML (.inkml, the W3C format for digital ink).

use super::notes::b64;
use super::xml::{self, El};
use super::{to_png, Pics};
use crate::model::*;
use std::collections::{HashMap, HashSet};

pub struct Xournal {
    pub pages: Vec<Page>,
    /// The paper most pages use.
    pub pattern: Pattern,
    /// PDFs or pictures the pages are drawn on that weren't found.
    pub missing: Vec<String>,
}

/// Unpacks (gzip) and reads a Xournal++ notebook.
pub fn open_xournal(bytes: &[u8]) -> Result<El, String> {
    let data = if bytes.starts_with(&[0x1F, 0x8B]) {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes)
            .take(512 << 20)
            .read_to_end(&mut out)
            .map_err(|_| "The file is damaged (it couldn't be unpacked).".to_owned())?;
        out
    } else {
        bytes.to_vec()
    };
    let root = xml::parse(&data)?;
    if root.name != "xournal" {
        return Err("This isn't a Xournal++ notebook.".into());
    }
    Ok(root)
}

/// The base name of a file named in a notebook ("C:\\notes\\slides.pdf" → "slides.pdf").
pub fn base_name(f: &str) -> &str {
    f.rsplit(['/', '\\']).next().unwrap_or(f)
}

/// PDFs and pictures the pages are drawn on, by the names the notebook gives them.
pub fn xournal_files(doc: &El) -> Vec<String> {
    let mut out = Vec::new();
    for page in doc.elements().filter(|e| e.name == "page") {
        let Some(bg) = page.child("background") else { continue };
        if !matches!(bg.attr("type"), Some("pdf") | Some("pixmap")) || bg.attr("domain") == Some("clone") {
            continue;
        }
        if let Some(f) = bg.attr("filename").filter(|f| !f.trim().is_empty()) {
            let f = base_name(f).to_owned();
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// Colours by the names old Xournal files use.
fn color(s: &str) -> [u8; 4] {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let v = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        if let (Some(r), Some(g), Some(b)) = (v(0), v(2), v(4)) {
            return [r, g, b, if hex.len() >= 8 { v(6).unwrap_or(0xFF) } else { 0xFF }];
        }
    }
    match s {
        "blue" => [0x33, 0x33, 0xCC, 0xFF],
        "red" => [0xFF, 0x00, 0x00, 0xFF],
        "green" => [0x00, 0x80, 0x00, 0xFF],
        "gray" | "grey" => [0x80, 0x80, 0x80, 0xFF],
        "lightblue" => [0x00, 0xC0, 0xFF, 0xFF],
        "lightgreen" => [0x00, 0xFF, 0x00, 0xFF],
        "magenta" => [0xFF, 0x00, 0xFF, 0xFF],
        "orange" => [0xFF, 0x80, 0x00, 0xFF],
        "yellow" => [0xFF, 0xFF, 0x00, 0xFF],
        "white" => [0xFF, 0xFF, 0xFF, 0xFF],
        _ => [0x00, 0x00, 0x00, 0xFF],
    }
}

fn num(e: &El, name: &str, default: f32) -> f32 {
    e.attr(name).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(default)
}

/// The leading digits of a page number ("3ll" → 3).
fn page_no(s: &str) -> usize {
    s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(1)
}

/// The pages of a Xournal++ notebook: strokes (with pressure), highlighter, typed text, pictures,
/// and the PDF or picture each page is drawn on when it's among `files`.
pub fn xournal(doc: &El, files: &HashMap<String, Vec<u8>>, pics: &mut Pics, progress: &mut dyn FnMut(usize, usize)) -> Result<Xournal, String> {
    let page_els: Vec<&El> = doc.elements().filter(|e| e.name == "page").collect();
    if page_els.is_empty() {
        return Err("The notebook has no pages.".into());
    }
    // Which page of which PDF each page shows (a PDF is named once, on the first page using it).
    let mut pdf_of_page: Vec<Option<(String, usize)>> = Vec::new();
    let mut current_pdf: Option<String> = None;
    for p in &page_els {
        let bg = p.child("background");
        if bg.and_then(|b| b.attr("type")) == Some("pdf") {
            let bg = bg.unwrap();
            if let Some(f) = bg.attr("filename").filter(|f| !f.trim().is_empty()) {
                current_pdf = Some(base_name(f).to_owned());
            }
            pdf_of_page.push(current_pdf.clone().map(|f| (f, page_no(bg.attr("pageno").unwrap_or("1")))));
        } else {
            pdf_of_page.push(None);
        }
    }
    // Draw the PDF pages that are used, once.
    let mut drawn: HashMap<(String, usize), (String, f32, f32)> = HashMap::new();
    let mut missing = Vec::new();
    let pdfs: Vec<String> = pdf_of_page.iter().flatten().map(|(f, _)| f.clone()).collect::<HashSet<_>>().into_iter().collect();
    for f in pdfs {
        let Some(bytes) = files.get(&f) else {
            missing.push(f);
            continue;
        };
        let wanted: HashSet<usize> = pdf_of_page.iter().flatten().filter(|(g, _)| *g == f).map(|(_, n)| *n).collect();
        let r = crate::pdf_import::render_each(bytes.clone(), |rp, done, total| {
            progress(done, total);
            if wanted.contains(&done) {
                let id = pics.save(rp.png);
                drawn.insert((f.clone(), done), (id, rp.w, rp.h));
            }
            done < wanted.iter().copied().max().unwrap_or(0)
        });
        if r.is_err() {
            missing.push(f);
        }
    }

    let mut pages = Vec::new();
    let mut papers: HashMap<&str, usize> = HashMap::new();
    for (pi, p) in page_els.iter().enumerate() {
        let (w, h) = (num(p, "width", 595.28).max(1.0), num(p, "height", 841.89).max(1.0));
        // Fit the page in Pen Notes' page, at the top.
        let k = (PAGE_W / w).min(PAGE_H / h);
        let ox = (PAGE_W - w * k) / 2.0;
        let (tx, ty) = (|x: f32| ox + x * k, |y: f32| y * k);
        let mut pg = Page::default();
        if let Some(bg) = p.child("background") {
            match bg.attr("type") {
                Some("pdf") => {
                    if let Some(key) = &pdf_of_page[pi] {
                        if let Some((id, _, _)) = drawn.get(key) {
                            pg.background = Some(Picture::image(id.clone(), ox, 0.0, w * k, h * k));
                        }
                    }
                    *papers.entry("pdf").or_default() += 1;
                }
                Some("pixmap") => {
                    let img = bg.attr("filename").and_then(|f| files.get(base_name(f))).and_then(|b| to_png(b).ok());
                    if let Some((png, _, _)) = img {
                        let id = pics.save(png);
                        pg.background = Some(Picture::image(id, ox, 0.0, w * k, h * k));
                    } else if let Some(f) = bg.attr("filename").filter(|f| !f.trim().is_empty() && bg.attr("domain") != Some("clone")) {
                        let f = base_name(f).to_owned();
                        if !missing.contains(&f) {
                            missing.push(f);
                        }
                    }
                    *papers.entry("pdf").or_default() += 1;
                }
                _ => {
                    let style = match bg.attr("style").unwrap_or("plain") {
                        "lined" | "ruled" | "staves" => "lines",
                        "graph" | "isograph" => "grid",
                        "dotted" | "isodotted" => "dots",
                        _ => "plain",
                    };
                    *papers.entry(style).or_default() += 1;
                }
            }
        }
        for layer in p.elements().filter(|e| e.name == "layer") {
            for el in layer.elements() {
                match el.name.as_str() {
                    "stroke" => {
                        if let Some(s) = stroke(el, k, ox) {
                            pg.strokes.push(s);
                        }
                    }
                    "text" => {
                        let text = el.text();
                        if text.trim().is_empty() {
                            continue;
                        }
                        let size = (num(el, "size", 12.0) * k).clamp(4.0, 96.0);
                        let (x, y) = (tx(num(el, "x", 0.0)), ty(num(el, "y", 0.0)));
                        let longest = text.lines().map(|l| crate::text::text_width(l, size)).fold(0.0f32, f32::max);
                        let w = (longest / 0.95 + 4.0).clamp(20.0, (PAGE_W - x).max(40.0));
                        let card = TextCard { text, size, color: color(el.attr("color").unwrap_or("black")) };
                        let h = crate::text::height(&card, w);
                        pg.pictures.push(Picture { id: new_id(), x, y, w, h, diagram: None, text: Some(Box::new(card)), table: None });
                    }
                    "image" | "teximage" => {
                        let (l, t, r, b) = (num(el, "left", 0.0), num(el, "top", 0.0), num(el, "right", 0.0), num(el, "bottom", 0.0));
                        if r <= l || b <= t {
                            continue;
                        }
                        if let Some((png, _, _)) = b64(&el.text()).and_then(|d| to_png(&d).ok()) {
                            let id = pics.save(png);
                            pg.pictures.push(Picture::image(id, tx(l), ty(t), (r - l) * k, (b - t) * k));
                        }
                    }
                    _ => {}
                }
            }
        }
        pages.push(pg);
    }
    let pattern = match papers.iter().max_by_key(|(_, n)| **n).map(|(s, _)| *s) {
        Some("lines") => Pattern::Lines,
        Some("grid") => Pattern::Grid,
        Some("dots") => Pattern::Dots,
        _ => Pattern::Blank,
    };
    Ok(Xournal { pages, pattern, missing })
}

/// One stroke: "x y x y …", a nominal width followed by one width per segment when the pen
/// measured pressure.
fn stroke(el: &El, k: f32, ox: f32) -> Option<Stroke> {
    let nums: Vec<f32> = el.text().split_ascii_whitespace().filter_map(|t| t.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
    let n = nums.len() / 2;
    if n == 0 {
        return None;
    }
    let widths: Vec<f32> = el.attr("width").unwrap_or("1").split_ascii_whitespace().filter_map(|t| t.parse().ok()).collect();
    let base = widths.first().copied().unwrap_or(1.0).max(0.05);
    let mut c = color(el.attr("color").unwrap_or("black"));
    let brush = if el.attr("tool") == Some("highlighter") {
        c[3] = c[3].min(0x70);
        Brush::Highlighter
    } else {
        Brush::Felt
    };
    let points = (0..n)
        .map(|i| {
            let w = if widths.len() > 1 { (widths[i.clamp(1, widths.len() - 1)] / base).clamp(0.1, 4.0) } else { 1.0 };
            InkPoint { x: ox + nums[2 * i] * k, y: nums[2 * i + 1] * k, w }
        })
        .collect();
    Some(Stroke { brush, color: c, width: (base * k).clamp(0.2, 60.0), points })
}

// ------------------------------------------------------------------ InkML

/// Values of one trace: "x y, x y, …" where a value may be explicit (!), a difference from the
/// last one (') or a difference of differences ("); the kind carries on until it changes.
fn trace_points(s: &str, channels: usize) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    let mut last = vec![0.0f64; channels];
    let mut vel = vec![0.0f64; channels];
    let mut mode = vec![b'!'; channels];
    for (pi, chunk) in s.split(',').enumerate() {
        let tokens = tokens(chunk);
        if tokens.is_empty() {
            continue;
        }
        let mut cur = last.clone();
        for (ci, (prefix, v)) in tokens.into_iter().enumerate().take(channels) {
            if let Some(p) = prefix {
                mode[ci] = p;
            }
            match mode[ci] {
                b'\'' => {
                    vel[ci] = v;
                    cur[ci] = last[ci] + v;
                }
                b'"' => {
                    vel[ci] += v;
                    cur[ci] = last[ci] + vel[ci];
                }
                _ => {
                    if pi > 0 {
                        vel[ci] = v - last[ci];
                    }
                    cur[ci] = v;
                }
            }
        }
        last = cur.clone();
        out.push(cur);
    }
    out
}

/// Numbers in one point of a trace, each with its "!", "'" or "\"" if it has one. Numbers may
/// follow each other without spaces ("10-5").
fn tokens(s: &str) -> Vec<(Option<u8>, f64)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut prefix = None;
    while i < b.len() {
        let c = b[i];
        match c {
            b'!' | b'\'' | b'"' => {
                prefix = Some(c);
                i += 1;
            }
            b'T' | b'F' => {
                out.push((prefix.take(), if c == b'T' { 1.0 } else { 0.0 }));
                i += 1;
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || ((b[i] == b'e' || b[i] == b'E') && i + 1 < b.len())) {
                    if (b[i] == b'e' || b[i] == b'E') && (b[i + 1] == b'-' || b[i + 1] == b'+') {
                        i += 1;
                    }
                    i += 1;
                }
                if let Ok(v) = s[start..i].parse::<f64>() {
                    out.push((prefix.take(), v));
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// The handwriting of an InkML file, scaled to the page width; long writing continues on more
/// pages.
pub fn inkml(bytes: &[u8]) -> Result<Vec<Page>, String> {
    let root = xml::parse(bytes)?;
    if root.name != "ink" {
        return Err("This isn't an InkML file.".into());
    }
    let mut formats = Vec::new();
    root.descendants("traceFormat", &mut formats);
    let mut names: Vec<String> = Vec::new();
    if let Some(f) = formats.first() {
        let mut ch = Vec::new();
        f.descendants("channel", &mut ch);
        names = ch.iter().filter_map(|c| c.attr("name").map(str::to_owned)).collect();
    }
    if names.is_empty() {
        names = vec!["X".into(), "Y".into()];
    }
    let find = |n: &str| names.iter().position(|c| c.eq_ignore_ascii_case(n));
    let (ix, iy, iforce) = (find("X").unwrap_or(0), find("Y").unwrap_or(1), find("F"));
    let channels = names.len().max(2);

    // Brushes: width and colour.
    let mut brushes: HashMap<String, (Option<f64>, [u8; 4])> = HashMap::new();
    let mut bs = Vec::new();
    root.descendants("brush", &mut bs);
    for b in bs {
        let Some(id) = b.attr("id") else { continue };
        let (mut width, mut col, mut alpha) = (None, [0, 0, 0, 0xFF], 0xFFu8);
        for p in b.elements().filter(|e| e.name == "brushProperty") {
            let v = p.attr("value").unwrap_or("");
            match p.attr("name").unwrap_or("") {
                "width" => width = v.parse().ok(),
                "color" => col = color(v),
                "transparency" => alpha = 255 - v.parse::<f64>().unwrap_or(0.0).clamp(0.0, 255.0) as u8,
                _ => {}
            }
        }
        col[3] = col[3].min(alpha);
        brushes.insert(id.to_owned(), (width, col));
    }
    // Traces with their brush (their own, or their group's).
    fn collect<'a>(el: &'a El, brush: Option<&'a str>, out: &mut Vec<(&'a El, Option<&'a str>)>) {
        for c in el.elements() {
            match c.name.as_str() {
                "trace" => out.push((c, c.attr("brushRef").or(brush))),
                "traceGroup" => collect(c, c.attr("brushRef").or(brush), out),
                "definitions" => {}
                _ => collect(c, brush, out),
            }
        }
    }
    let mut traces = Vec::new();
    collect(&root, None, &mut traces);
    let strokes: Vec<(Vec<Vec<f64>>, Option<&str>)> =
        traces.into_iter().map(|(t, b)| (trace_points(&t.text(), channels), b)).filter(|(p, _)| !p.is_empty()).collect();
    if strokes.is_empty() {
        return Err("There is no handwriting in this file.".into());
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut fmax: f64 = 0.0;
    for (pts, _) in &strokes {
        for p in pts {
            x0 = x0.min(p[ix]);
            x1 = x1.max(p[ix]);
            y0 = y0.min(p[iy]);
            y1 = y1.max(p[iy]);
            if let Some(f) = iforce {
                fmax = fmax.max(p[f]);
            }
        }
    }
    let margin = 40.0f64;
    let band = PAGE_H as f64 - 2.0 * margin;
    let k = if x1 - x0 > 1e-9 { (PAGE_W as f64 - 2.0 * margin) / (x1 - x0) } else { 1.0 };
    // Writing much narrower than tall (a single word) shouldn't fill pages: cap the size.
    let k = k.min(band / (y1 - y0).max(1e-9) * 4.0).max(1e-6);
    let mut pages: Vec<Page> = Vec::new();
    for (pts, brush) in strokes {
        let (width, col) = brush.and_then(|b| brushes.get(b.trim_start_matches('#'))).copied().unwrap_or((None, [0, 0, 0, 0xFF]));
        let width = width.map(|w| (w * k) as f32).filter(|w| (0.2..15.0).contains(w)).unwrap_or(1.5);
        let page = (((pts[0][iy] - y0) * k) / band).floor().max(0.0) as usize;
        while pages.len() <= page {
            pages.push(Page::default());
        }
        let points = pts
            .iter()
            .map(|p| {
                let w = match iforce {
                    Some(f) if fmax > 0.0 => (0.4 + 1.2 * p[f] / fmax).clamp(0.3, 1.6) as f32,
                    _ => 1.0,
                };
                InkPoint { x: (margin + (p[ix] - x0) * k) as f32, y: (margin + (p[iy] - y0) * k - page as f64 * band) as f32, w }
            })
            .collect();
        pages[page].strokes.push(Stroke { brush: Brush::Felt, color: col, width, points });
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xournal_strokes_text_and_paper() {
        let doc = r##"<?xml version="1.0" standalone="no"?>
<xournal creator="Xournal++ 1.2.3" fileversion="4">
<title>Xournal++ document</title>
<page width="595.27559100" height="841.88976400">
<background type="solid" color="#ffffffff" style="graph"/>
<layer>
<stroke tool="pen" color="#3333ccff" width="1.41 1.2 1.6 2.0">10 10 20 20 30 30 40 42</stroke>
<stroke tool="highlighter" color="#ffff00ff" width="8.5">50 50 150 50</stroke>
<text font="Sans" size="12.00" x="100" y="200" color="#000000ff">Hello &amp; welcome</text>
</layer>
</page>
<page width="842" height="595"><background type="solid" style="graph"/><layer><stroke tool="pen" color="red" width="2">0 0 842 595</stroke></layer></page>
</xournal>"##;
        let mut gz = Vec::new();
        {
            use std::io::Write;
            let mut e = flate2::write::GzEncoder::new(&mut gz, flate2::Compression::default());
            e.write_all(doc.as_bytes()).unwrap();
            e.finish().unwrap();
        }
        let root = open_xournal(&gz).unwrap();
        assert!(xournal_files(&root).is_empty());
        let mut pics = Pics::in_memory();
        let r = xournal(&root, &HashMap::new(), &mut pics, &mut |_, _| {}).unwrap();
        assert_eq!(r.pages.len(), 2);
        assert_eq!(r.pattern, Pattern::Grid);
        let p = &r.pages[0];
        assert_eq!(p.strokes.len(), 2);
        assert_eq!(p.strokes[0].color, [0x33, 0x33, 0xCC, 0xFF]);
        assert_eq!(p.strokes[0].points.len(), 4);
        // Pressure: the last segment is wider than the first.
        assert!(p.strokes[0].points[3].w > p.strokes[0].points[1].w);
        assert_eq!(p.strokes[1].brush, Brush::Highlighter);
        assert!(p.strokes[1].color[3] <= 0x70);
        let t = p.pictures[0].text.as_ref().unwrap();
        assert_eq!(t.text, "Hello & welcome");
        // A landscape page is fitted to the width.
        let s = &r.pages[1].strokes[0];
        assert!((s.points[1].x - PAGE_W).abs() < 0.5);
        assert_eq!(s.color, [0xFF, 0, 0, 0xFF]);
    }

    #[test]
    fn xournal_pdf_background_is_reported_when_missing() {
        let doc = r#"<xournal><page width="595" height="842"><background type="pdf" domain="absolute" filename="C:\Users\me\slides.pdf" pageno="1ll"/><layer/></page>
<page width="595" height="842"><background type="pdf" pageno="2ll"/><layer/></page></xournal>"#;
        let root = open_xournal(doc.as_bytes()).unwrap();
        assert_eq!(xournal_files(&root), vec!["slides.pdf".to_string()]);
        let mut pics = Pics::in_memory();
        let r = xournal(&root, &HashMap::new(), &mut pics, &mut |_, _| {}).unwrap();
        assert_eq!(r.missing, vec!["slides.pdf".to_string()]);
        assert_eq!(r.pages.len(), 2);
    }

    #[test]
    fn inkml_differences_and_brushes() {
        assert_eq!(tokens("10-5 '3\"-1"), vec![(None, 10.0), (None, -5.0), (Some(b'\''), 3.0), (Some(b'"'), -1.0)]);
        let pts = trace_points("10 0, '1'2, 1 2, \"0\"1", 2);
        assert_eq!(pts, vec![vec![10.0, 0.0], vec![11.0, 2.0], vec![12.0, 4.0], vec![13.0, 7.0]]);
        let doc = r##"<ink xmlns="http://www.w3.org/2003/InkML">
  <definitions><brush xml:id="red"><brushProperty name="color" value="#FF0000"/></brush></definitions>
  <trace brushRef="#red">0 0, 100 0, 100 50</trace>
  <traceGroup><trace>0 100, 50 150</trace></traceGroup>
</ink>"##;
        let pages = inkml(doc.as_bytes()).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].strokes.len(), 2);
        assert_eq!(pages[0].strokes[0].color, [0xFF, 0, 0, 0xFF]);
        // Fitted to the page width, inside the margins.
        let xs: Vec<f32> = pages[0].strokes.iter().flat_map(|s| s.points.iter().map(|p| p.x)).collect();
        assert!(xs.iter().all(|&x| (39.9..=PAGE_W - 39.9).contains(&x)));
    }
}
