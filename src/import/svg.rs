//! SVG drawings: the vector export of MyScript Notes (Nebo), reMarkable, Rnote, Xournal++,
//! Concepts, Excalidraw and Inkscape. Lines become pen strokes that can be edited; filled shapes
//! (and text drawn as outlines) are drawn once, sharply, as the page's background; text becomes
//! text boxes. A drawing much taller than a page (several pages exported as one file) is cut into
//! pages: along the pages' own frames when it has them, otherwise where no line crosses.

use super::notes::b64;
use super::xml::{self, El, Node};
use super::{to_png, Pics};
use crate::model::*;
use hayro::kurbo::{self, Affine, BezPath, PathEl, Point, Rect, Shape};
use hayro::vello_cpu;
use std::collections::HashMap;

/// Pixels per point of the background the filled shapes are drawn into.
const RES: f64 = 2.0;
/// More shapes than this and the rest is left out (a guard against endless files).
const MAX_ITEMS: usize = 300_000;
/// One CSS pixel in points.
const PX: f64 = 0.75;

/// The pages of an SVG file (plain or gzipped).
pub fn svg_pages(bytes: &[u8], pics: &mut Pics) -> Result<Vec<Page>, String> {
    let data = if bytes.starts_with(&[0x1f, 0x8b]) { gunzip(bytes)? } else { bytes.to_vec() };
    let root = xml::parse(&data)?;
    if root.name != "svg" {
        return Err("This isn't an SVG drawing.".into());
    }
    let mut doc = Doc::new(&root);
    let (root_t, area) = root_frame(&root);
    let root_t = match root.attr("transform") {
        Some(t) => root_t * transform(t),
        None => root_t,
    };
    let (st, opacity, hidden) = doc.style(&root, &Style::default());
    if !hidden {
        for c in root.elements() {
            doc.walk(c, root_t, &st, opacity, 1, 0);
        }
    }
    if doc.items.is_empty() {
        return Err("The drawing is empty.".into());
    }
    let area = area.unwrap_or_else(|| doc.items.iter().map(Item::bounds).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO));
    if area.width() < 1e-3 || area.height() < 1e-3 {
        return Err("The drawing is empty.".into());
    }
    Ok(layout(doc.items, area, pics))
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes).take(256 << 20).read_to_end(&mut out).map_err(|e| format!("The drawing couldn't be unpacked ({e})."))?;
    Ok(out)
}

// ------------------------------------------------------------------ what the drawing is made of

/// Everything in document points (1/72 inch at the drawing's own size), top to bottom of the
/// file's order.
enum Item {
    Shape { path: BezPath, fill: Option<([u8; 4], bool)>, stroke: Option<Line> },
    Text { at: Point, size: f64, color: [u8; 4], anchor: i8, text: String },
    Image { to_doc: Affine, png: Vec<u8>, w: u32, h: u32 },
}

#[derive(Clone, Debug)]
struct Line {
    color: [u8; 4],
    width: f64,
    dash: Vec<f64>,
}

impl Item {
    fn bounds(&self) -> Rect {
        match self {
            Item::Shape { path, stroke, .. } => {
                let pad = stroke.as_ref().map_or(0.0, |l| l.width / 2.0);
                path.bounding_box().inflate(pad, pad)
            }
            Item::Text { at, size, text, anchor, .. } => {
                let longest = text.lines().map(|l| crate::text::text_width(l, *size as f32) as f64).fold(0.0, f64::max);
                let x0 = match anchor {
                    0 => at.x - longest / 2.0,
                    1 => at.x - longest,
                    _ => at.x,
                };
                let more = text.lines().count().saturating_sub(1) as f64;
                Rect::new(x0, at.y - size * 0.85, x0 + longest, at.y + size * (0.3 + 1.2 * more))
            }
            Item::Image { to_doc, w, h, .. } => to_doc.transform_rect_bbox(Rect::new(0.0, 0.0, *w as f64, *h as f64)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    None,
    Color([u8; 4]),
    Current,
}

/// The properties children inherit.
#[derive(Clone, Debug)]
struct Style {
    fill: Paint,
    fill_opacity: f32,
    evenodd: bool,
    stroke: Paint,
    stroke_opacity: f32,
    stroke_width: f64,
    dash: Vec<f64>,
    color: [u8; 4],
    font_size: f64,
    anchor: i8,
    visible: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            fill: Paint::Color([0, 0, 0, 255]),
            fill_opacity: 1.0,
            evenodd: false,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            dash: Vec::new(),
            color: [0, 0, 0, 255],
            font_size: 16.0,
            anchor: -1,
            visible: true,
        }
    }
}

impl Style {
    fn resolve(&self, p: Paint, opacity: f32) -> Option<[u8; 4]> {
        let c = match p {
            Paint::None => return None,
            Paint::Color(c) => c,
            Paint::Current => self.color,
        };
        let a = (c[3] as f32 * opacity.clamp(0.0, 1.0)).round() as u8;
        (a > 0).then_some([c[0], c[1], c[2], a])
    }
}

/// What an element sets for itself only.
struct Own {
    opacity: f32,
    hidden: bool,
}

const PRESENTATION: [&str; 13] =
    ["fill", "fill-opacity", "fill-rule", "stroke", "stroke-opacity", "stroke-width", "stroke-dasharray", "color", "font-size", "text-anchor", "visibility", "display", "opacity"];

struct Doc<'a> {
    ids: HashMap<&'a str, &'a El>,
    rules: Vec<Rule>,
    items: Vec<Item>,
}

impl<'a> Doc<'a> {
    fn new(root: &'a El) -> Self {
        fn index<'a>(e: &'a El, ids: &mut HashMap<&'a str, &'a El>, css: &mut String, depth: usize) {
            if depth > 200 {
                return;
            }
            if let Some(id) = e.attr("id") {
                ids.entry(id).or_insert(e);
            }
            if e.name == "style" {
                css.push_str(&e.text());
                css.push('\n');
            }
            for c in e.elements() {
                index(c, ids, css, depth + 1);
            }
        }
        let mut ids = HashMap::new();
        let mut css = String::new();
        index(root, &mut ids, &mut css, 0);
        Doc { ids, rules: parse_css(&css), items: Vec::new() }
    }

    /// An element's style: inherited, then its attributes, then style sheets, then its own
    /// `style`, as browsers do.
    fn style(&self, el: &El, parent: &Style) -> (Style, f32, bool) {
        let mut s = parent.clone();
        let mut own = Own { opacity: 1.0, hidden: false };
        for (k, v) in &el.attrs {
            if PRESENTATION.contains(&k.as_str()) {
                s.set(k, v, parent, &mut own, self);
            }
        }
        if !self.rules.is_empty() {
            let classes: Vec<&str> = el.attr("class").map(|c| c.split_whitespace().collect()).unwrap_or_default();
            let id = el.attr("id");
            let mut matched: Vec<&Rule> = self.rules.iter().filter(|r| r.matches(&el.name, &classes, id)).collect();
            matched.sort_by_key(|r| (r.spec, r.order));
            for r in matched {
                for (k, v) in &r.decls {
                    s.set(k, v, parent, &mut own, self);
                }
            }
        }
        if let Some(st) = el.attr("style") {
            for (k, v) in declarations(st) {
                s.set(&k, &v, parent, &mut own, self);
            }
        }
        (s, own.opacity, own.hidden)
    }

    fn paint(&self, v: &str) -> Option<Paint> {
        let v = v.trim();
        let lower = v.to_ascii_lowercase();
        if lower == "none" || lower == "transparent" {
            return Some(Paint::None);
        }
        if lower == "currentcolor" {
            return Some(Paint::Current);
        }
        if lower.starts_with("url(") {
            let close = v.find(')')?;
            let id = v[4..close].trim().trim_matches(|c| c == '\'' || c == '"').trim_start_matches('#');
            if let Some(c) = self.gradient(id) {
                return Some(Paint::Color(c));
            }
            let fallback = v[close + 1..].trim();
            return if fallback.is_empty() { Some(Paint::None) } else { self.paint(fallback) };
        }
        color(v).map(Paint::Color)
    }

    /// A gradient drawn flat, in the average of its colours.
    fn gradient(&self, id: &str) -> Option<[u8; 4]> {
        let mut el = *self.ids.get(id)?;
        for _ in 0..4 {
            if !el.name.ends_with("Gradient") {
                return None;
            }
            let stops: Vec<[u8; 4]> = el.elements().filter(|e| e.name == "stop").map(stop_color).collect();
            if !stops.is_empty() {
                let n = stops.len() as u32;
                let avg = |i: usize| (stops.iter().map(|c| c[i] as u32).sum::<u32>() / n) as u8;
                return Some([avg(0), avg(1), avg(2), avg(3)]);
            }
            el = el.attr("href").and_then(|h| h.strip_prefix('#')).and_then(|i| self.ids.get(i)).copied()?;
        }
        None
    }

    fn walk(&mut self, el: &'a El, ctm: Affine, parent: &Style, alpha: f32, depth: usize, uses: usize) {
        if depth > 64 || self.items.len() >= MAX_ITEMS {
            return;
        }
        let (st, opacity, hidden) = self.style(el, parent);
        if hidden {
            return;
        }
        let alpha = alpha * opacity;
        let ctm = match el.attr("transform") {
            Some(t) => ctm * transform(t),
            None => ctm,
        };
        let fs = st.font_size;
        let len = |name: &str| el.attr(name).and_then(|v| length(v, fs));
        match el.name.as_str() {
            "svg" => {
                let mut t = ctm * Affine::translate((len("x").unwrap_or(0.0), len("y").unwrap_or(0.0)));
                if let Some(vb) = view_box(el) {
                    let (w, h) = (len("width").unwrap_or(vb[2]), len("height").unwrap_or(vb[3]));
                    t = t * vb_transform(vb, w, h, el.attr("preserveAspectRatio"));
                }
                for c in el.elements() {
                    self.walk(c, t, &st, alpha, depth + 1, uses);
                }
            }
            "g" | "a" | "switch" => {
                for c in el.elements() {
                    self.walk(c, ctm, &st, alpha, depth + 1, uses);
                }
            }
            "use" => {
                if uses >= 8 {
                    return;
                }
                let Some(target) = el.attr("href").and_then(|h| h.trim().strip_prefix('#')).and_then(|id| self.ids.get(id).copied()) else {
                    return;
                };
                if std::ptr::eq(target, el) {
                    return;
                }
                let t = ctm * Affine::translate((len("x").unwrap_or(0.0), len("y").unwrap_or(0.0)));
                if target.name == "symbol" {
                    let (sst, sop, shidden) = self.style(target, &st);
                    if shidden {
                        return;
                    }
                    let mut t2 = t;
                    if let Some(vb) = view_box(target) {
                        let (w, h) = (len("width").unwrap_or(vb[2]), len("height").unwrap_or(vb[3]));
                        t2 = t * vb_transform(vb, w, h, target.attr("preserveAspectRatio"));
                    }
                    for c in target.elements() {
                        self.walk(c, t2, &sst, alpha * sop, depth + 1, uses + 1);
                    }
                } else {
                    self.walk(target, t, &st, alpha, depth + 1, uses + 1);
                }
            }
            "path" => {
                if let Some(d) = el.attr("d") {
                    self.shape(path_data(d), ctm, &st, alpha);
                }
            }
            "rect" => {
                let (x, y) = (len("x").unwrap_or(0.0), len("y").unwrap_or(0.0));
                let (w, h) = (len("width").unwrap_or(0.0), len("height").unwrap_or(0.0));
                if w > 0.0 && h > 0.0 {
                    let r = len("rx").or(len("ry")).unwrap_or(0.0).clamp(0.0, w.min(h) / 2.0);
                    let p = if r > 0.0 { kurbo::RoundedRect::new(x, y, x + w, y + h, r).to_path(0.05) } else { Rect::new(x, y, x + w, y + h).to_path(0.05) };
                    self.shape(p, ctm, &st, alpha);
                }
            }
            "circle" => {
                let r = len("r").unwrap_or(0.0);
                if r > 0.0 {
                    self.shape(kurbo::Circle::new((len("cx").unwrap_or(0.0), len("cy").unwrap_or(0.0)), r).to_path(0.05), ctm, &st, alpha);
                }
            }
            "ellipse" => {
                let (rx, ry) = (len("rx").unwrap_or(0.0), len("ry").unwrap_or(0.0));
                if rx > 0.0 && ry > 0.0 {
                    self.shape(kurbo::Ellipse::new((len("cx").unwrap_or(0.0), len("cy").unwrap_or(0.0)), (rx, ry), 0.0).to_path(0.05), ctm, &st, alpha);
                }
            }
            "line" => {
                let mut p = BezPath::new();
                p.move_to((len("x1").unwrap_or(0.0), len("y1").unwrap_or(0.0)));
                p.line_to((len("x2").unwrap_or(0.0), len("y2").unwrap_or(0.0)));
                self.shape(p, ctm, &st, alpha);
            }
            "polyline" | "polygon" => {
                let n = numbers(el.attr("points").unwrap_or(""));
                if n.len() >= 4 {
                    let mut p = BezPath::new();
                    p.move_to((n[0], n[1]));
                    for xy in n[2..].chunks_exact(2) {
                        p.line_to((xy[0], xy[1]));
                    }
                    if el.name == "polygon" {
                        p.close_path();
                    }
                    self.shape(p, ctm, &st, alpha);
                }
            }
            "text" => self.text(el, ctm, &st, alpha),
            "image" => self.image(el, ctm, &st),
            _ => {}
        }
    }

    fn shape(&mut self, mut path: BezPath, ctm: Affine, st: &Style, alpha: f32) {
        if !st.visible || path.elements().is_empty() {
            return;
        }
        let scale = ctm.determinant().abs().sqrt();
        // Fill is black unless said otherwise, even for a plain line, where it covers nothing.
        let fill = st.resolve(st.fill, alpha * st.fill_opacity).map(|c| (c, st.evenodd)).filter(|_| path.area().abs() > 1e-6);
        let stroke = st.resolve(st.stroke, alpha * st.stroke_opacity).filter(|_| st.stroke_width > 0.0).map(|c| {
            let mut dash: Vec<f64> = st.dash.iter().map(|d| d * scale).collect();
            if dash.len() % 2 == 1 {
                dash.extend(dash.clone());
            }
            Line { color: c, width: st.stroke_width * scale, dash }
        });
        if fill.is_none() && stroke.is_none() {
            return;
        }
        path.apply_affine(ctm);
        self.items.push(Item::Shape { path, fill, stroke });
    }

    fn text(&mut self, el: &El, ctm: Affine, st: &Style, alpha: f32) {
        if !st.visible {
            return;
        }
        let mut lines = vec![String::new()];
        let mut at = first(el.attr("x")).zip(first(el.attr("y")));
        let mut y = first(el.attr("y"));
        text_runs(el, &mut lines, &mut at, &mut y, 0);
        let lines: Vec<String> = lines.iter().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        let start = lines.iter().position(|l| !l.is_empty());
        let end = lines.iter().rposition(|l| !l.is_empty());
        let (Some(start), Some(end)) = (start, end) else { return };
        let text = lines[start..=end].join("\n");
        let (x, y) = at.unwrap_or((0.0, 0.0));
        let color = st.resolve(st.fill, alpha * st.fill_opacity).or_else(|| st.resolve(st.stroke, alpha)).unwrap_or([0, 0, 0, 255]);
        let size = st.font_size * ctm.determinant().abs().sqrt();
        self.items.push(Item::Text { at: ctm * Point::new(x, y), size, color, anchor: st.anchor, text });
    }

    /// A picture inside the file (as data). Pictures kept outside the file aren't read.
    fn image(&mut self, el: &El, ctm: Affine, st: &Style) {
        if !st.visible {
            return;
        }
        let Some(rest) = el.attr("href").and_then(|h| h.trim().strip_prefix("data:")) else { return };
        let Some((meta, data)) = rest.split_once(',') else { return };
        if !meta.ends_with(";base64") {
            return;
        }
        let Some(bytes) = b64(data) else { return };
        let Ok((png, w, h)) = to_png(&bytes) else { return };
        let fs = st.font_size;
        let len = |name: &str| el.attr(name).and_then(|v| length(v, fs));
        let (x, y) = (len("x").unwrap_or(0.0), len("y").unwrap_or(0.0));
        let (bw, bh) = (len("width").unwrap_or(w as f64), len("height").unwrap_or(h as f64));
        if bw <= 0.0 || bh <= 0.0 {
            return;
        }
        let (iw, ih) = (w as f64, h as f64);
        let fit = if el.attr("preserveAspectRatio").is_some_and(|p| p.trim_start().starts_with("none")) {
            Affine::translate((x, y)) * Affine::scale_non_uniform(bw / iw, bh / ih)
        } else {
            let s = (bw / iw).min(bh / ih);
            Affine::translate((x + (bw - iw * s) / 2.0, y + (bh - ih * s) / 2.0)) * Affine::scale(s)
        };
        self.items.push(Item::Image { to_doc: ctm * fit, png, w, h });
    }
}

/// The text of a <text> element, a new line wherever a part moves down.
fn text_runs(el: &El, lines: &mut Vec<String>, at: &mut Option<(f64, f64)>, y: &mut Option<f64>, depth: usize) {
    if depth > 16 {
        return;
    }
    for c in &el.children {
        match c {
            Node::Text(t) => lines.last_mut().unwrap().push_str(t),
            Node::El(e) if matches!(e.name.as_str(), "tspan" | "textPath" | "a" | "tref") => {
                let ny = first(e.attr("y"));
                let dy = first(e.attr("dy")).unwrap_or(0.0);
                let moved = ny.is_some_and(|ny| y.is_none_or(|y| (ny - y).abs() > 0.01)) || dy.abs() > 0.01;
                if moved && !lines.last().unwrap().trim().is_empty() {
                    lines.push(String::new());
                } else {
                    lines.last_mut().unwrap().push(' ');
                }
                if at.is_none() {
                    *at = first(e.attr("x")).zip(ny);
                }
                *y = ny.or(y.map(|y| y + dy));
                text_runs(e, lines, at, y, depth + 1);
            }
            _ => {}
        }
    }
}

fn first(v: Option<&str>) -> Option<f64> {
    v.and_then(|v| numbers(v).first().copied())
}

fn stop_color(stop: &El) -> [u8; 4] {
    let mut c = [0, 0, 0, 255];
    let mut op = 1.0f32;
    let mut apply = |k: &str, v: &str| match k {
        "stop-color" => {
            if let Some(x) = color(v) {
                c = x;
            }
        }
        "stop-opacity" => {
            if let Some(o) = opacity(v) {
                op = o;
            }
        }
        _ => {}
    };
    for (k, v) in &stop.attrs {
        apply(k, v);
    }
    if let Some(st) = stop.attr("style") {
        for (k, v) in declarations(st) {
            apply(&k, &v);
        }
    }
    [c[0], c[1], c[2], (c[3] as f32 * op).round() as u8]
}

impl Style {
    fn set(&mut self, prop: &str, value: &str, parent: &Style, own: &mut Own, doc: &Doc) {
        let v = value.trim().trim_end_matches("!important").trim();
        if v.eq_ignore_ascii_case("inherit") || v.is_empty() {
            return;
        }
        match prop {
            "fill" => {
                if let Some(p) = doc.paint(v) {
                    self.fill = p;
                }
            }
            "stroke" => {
                if let Some(p) = doc.paint(v) {
                    self.stroke = p;
                }
            }
            "fill-opacity" => {
                if let Some(o) = opacity(v) {
                    self.fill_opacity = o;
                }
            }
            "stroke-opacity" => {
                if let Some(o) = opacity(v) {
                    self.stroke_opacity = o;
                }
            }
            "opacity" => {
                if let Some(o) = opacity(v) {
                    own.opacity = o;
                }
            }
            "fill-rule" => self.evenodd = v == "evenodd",
            "stroke-width" => {
                if let Some(w) = length(v, self.font_size) {
                    self.stroke_width = w.max(0.0);
                }
            }
            "stroke-dasharray" => {
                self.dash = if v == "none" { Vec::new() } else { numbers(v).into_iter().map(f64::abs).collect() };
                if self.dash.iter().all(|d| *d <= 0.0) {
                    self.dash.clear();
                }
            }
            "color" => {
                if let Some(c) = color(v) {
                    self.color = c;
                }
            }
            "font-size" => {
                if let Some(s) = font_size(v, parent.font_size) {
                    self.font_size = s;
                }
            }
            "text-anchor" => {
                self.anchor = match v {
                    "middle" => 0,
                    "end" => 1,
                    _ => -1,
                }
            }
            "visibility" => self.visible = v == "visible",
            "display" => own.hidden = v == "none",
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ style sheets

#[derive(Debug)]
struct Rule {
    tag: Option<String>,
    classes: Vec<String>,
    id: Option<String>,
    spec: u32,
    order: usize,
    decls: Vec<(String, String)>,
}

impl Rule {
    fn matches(&self, name: &str, classes: &[&str], id: Option<&str>) -> bool {
        self.tag.as_deref().is_none_or(|t| t == name) && self.id.as_deref().is_none_or(|i| Some(i) == id) && self.classes.iter().all(|c| classes.contains(&c.as_str()))
    }
}

/// Rules of the simple kind drawing programs write ("path", ".st0", "#id", "g.ink"); rules with
/// descendants or pseudo-classes are left out.
fn parse_css(css: &str) -> Vec<Rule> {
    let mut s = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        s.push_str(&rest[..i]);
        rest = match rest[i + 2..].find("*/") {
            Some(j) => &rest[i + 2 + j + 2..],
            None => "",
        };
    }
    s.push_str(rest);
    let mut rules = Vec::new();
    let mut rest = s.as_str();
    while let Some(open) = rest.find('{') {
        let sel = rest[..open].trim();
        let b = rest.as_bytes();
        let (mut depth, mut j) = (1, open + 1);
        while j < b.len() && depth > 0 {
            match b[j] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            j += 1;
        }
        let body = if depth == 0 { &rest[open + 1..j - 1] } else { &rest[open + 1..] };
        rest = &rest[j..];
        if sel.starts_with('@') {
            continue;
        }
        let decls = declarations(body);
        for one in sel.split(',') {
            let one = one.trim();
            if one.is_empty() || one.contains(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~' | ':' | '[')) {
                continue;
            }
            let mut tag = None;
            let mut classes = Vec::new();
            let mut id = None;
            let mut cur = String::new();
            let mut kind = 't';
            let mut flush = |kind: char, cur: &mut String| {
                let v = std::mem::take(cur);
                match kind {
                    't' if !v.is_empty() && v != "*" => tag = Some(v),
                    '.' if !v.is_empty() => classes.push(v),
                    '#' if !v.is_empty() => id = Some(v),
                    _ => {}
                }
            };
            for ch in one.chars() {
                if ch == '.' || ch == '#' {
                    flush(kind, &mut cur);
                    kind = ch;
                } else {
                    cur.push(ch);
                }
            }
            flush(kind, &mut cur);
            let spec = 100 * id.is_some() as u32 + 10 * classes.len() as u32 + tag.is_some() as u32;
            let order = rules.len();
            rules.push(Rule { tag, classes, id, spec, order, decls: decls.clone() });
        }
    }
    rules
}

fn declarations(s: &str) -> Vec<(String, String)> {
    s.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned())).collect()
}

// ------------------------------------------------------------------ values

/// Numbers in a list such as "10,20 30-40 1e2.5": commas, spaces and signs all separate.
fn numbers(s: &str) -> Vec<f64> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match number_at(s, i) {
            Some((v, end)) => {
                out.push(v);
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

/// A number starting at byte `i`: its value and where it ends.
fn number_at(s: &str, i: usize) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let start = i;
    let mut j = i;
    if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
        j += 1;
    }
    let mut digits = false;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
        digits = true;
    }
    if j < b.len() && b[j] == b'.' {
        j += 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
            digits = true;
        }
    }
    if !digits {
        return None;
    }
    if j + 1 < b.len() && (b[j] == b'e' || b[j] == b'E') {
        let k = if b[j + 1] == b'-' || b[j + 1] == b'+' { j + 2 } else { j + 1 };
        if k < b.len() && b[k].is_ascii_digit() {
            j = k;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        }
    }
    s[start..j].parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| (v, j))
}

/// A length in CSS pixels ("12", "3mm", "1.5em"); percentages aren't lengths here.
fn length(v: &str, font_size: f64) -> Option<f64> {
    let v = v.trim();
    let (n, end) = number_at(v, 0)?;
    Some(match v[end..].trim() {
        "" | "px" => n,
        "pt" => n * 96.0 / 72.0,
        "pc" => n * 16.0,
        "mm" => n * 96.0 / 25.4,
        "cm" => n * 96.0 / 2.54,
        "in" => n * 96.0,
        "q" | "Q" => n * 96.0 / 101.6,
        "em" => n * font_size,
        "ex" => n * font_size * 0.5,
        _ => return None,
    })
}

fn font_size(v: &str, parent: f64) -> Option<f64> {
    Some(match v {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "smaller" => parent / 1.2,
        "larger" => parent * 1.2,
        _ => match v.strip_suffix('%') {
            Some(p) => parent * p.trim().parse::<f64>().ok()? / 100.0,
            None => length(v, parent)?,
        },
    })
    .filter(|s| *s > 0.0 && s.is_finite())
}

fn opacity(v: &str) -> Option<f32> {
    let v = v.trim();
    let o = match v.strip_suffix('%') {
        Some(p) => p.trim().parse::<f32>().ok()? / 100.0,
        None => v.parse::<f32>().ok()?,
    };
    o.is_finite().then(|| o.clamp(0.0, 1.0))
}

/// "#rgb", "#rrggbb(aa)", "rgb(…)" (numbers or percentages), "hsl(…)" or a colour name.
fn color(v: &str) -> Option<[u8; 4]> {
    let lower = v.trim().to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        let d: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|x| x as u8)).collect::<Option<_>>()?;
        return match d.len() {
            3 => Some([d[0] * 17, d[1] * 17, d[2] * 17, 255]),
            4 => Some([d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17]),
            6 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], 255]),
            8 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], d[6] * 16 + d[7]]),
            _ => None,
        };
    }
    let args = |prefix: &[&str]| prefix.iter().find_map(|p| lower.strip_prefix(p)).map(|a| a.trim_end_matches(')'));
    if let Some(a) = args(&["rgba(", "rgb("]) {
        let parts: Vec<&str> = a.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
        if parts.len() < 3 {
            return None;
        }
        let ch = |p: &str| -> Option<u8> {
            match p.strip_suffix('%') {
                Some(pc) => pc.parse::<f64>().ok().map(|x| (x.clamp(0.0, 100.0) * 2.55).round() as u8),
                None => p.parse::<f64>().ok().map(|x| x.clamp(0.0, 255.0).round() as u8),
            }
        };
        let a = parts.get(3).and_then(|p| opacity(p)).unwrap_or(1.0);
        return Some([ch(parts[0])?, ch(parts[1])?, ch(parts[2])?, (a * 255.0).round() as u8]);
    }
    if let Some(a) = args(&["hsla(", "hsl("]) {
        let n = numbers(a);
        if n.len() < 3 {
            return None;
        }
        let (h, s, l) = (n[0].rem_euclid(360.0) / 60.0, (n[1] / 100.0).clamp(0.0, 1.0), (n[2] / 100.0).clamp(0.0, 1.0));
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        let a = n.get(3).map(|a| if *a > 1.0 { a / 100.0 } else { *a }).unwrap_or(1.0);
        return Some([to(r), to(g), to(b), (a.clamp(0.0, 1.0) * 255.0).round() as u8]);
    }
    named(&lower).map(|[r, g, b]| [r, g, b, 255])
}

fn named(n: &str) -> Option<[u8; 3]> {
    Some(match n {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 128, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "orange" => [255, 165, 0],
        "purple" => [128, 0, 128],
        "pink" => [255, 192, 203],
        "brown" => [165, 42, 42],
        "gray" | "grey" => [128, 128, 128],
        "darkgray" | "darkgrey" => [169, 169, 169],
        "lightgray" | "lightgrey" => [211, 211, 211],
        "dimgray" | "dimgrey" => [105, 105, 105],
        "silver" => [192, 192, 192],
        "gainsboro" => [220, 220, 220],
        "whitesmoke" => [245, 245, 245],
        "slategray" | "slategrey" => [112, 128, 144],
        "navy" => [0, 0, 128],
        "darkblue" => [0, 0, 139],
        "mediumblue" => [0, 0, 205],
        "royalblue" => [65, 105, 225],
        "steelblue" => [70, 130, 180],
        "dodgerblue" => [30, 144, 255],
        "deepskyblue" => [0, 191, 255],
        "skyblue" => [135, 206, 235],
        "lightblue" => [173, 216, 230],
        "cornflowerblue" => [100, 149, 237],
        "teal" => [0, 128, 128],
        "cyan" | "aqua" => [0, 255, 255],
        "turquoise" => [64, 224, 208],
        "darkgreen" => [0, 100, 0],
        "forestgreen" => [34, 139, 34],
        "seagreen" => [46, 139, 87],
        "limegreen" => [50, 205, 50],
        "lime" => [0, 255, 0],
        "lightgreen" => [144, 238, 144],
        "olive" => [128, 128, 0],
        "khaki" => [240, 230, 140],
        "gold" => [255, 215, 0],
        "goldenrod" => [218, 165, 32],
        "beige" => [245, 245, 220],
        "ivory" => [255, 255, 240],
        "tan" => [210, 180, 140],
        "chocolate" => [210, 105, 30],
        "sienna" => [160, 82, 45],
        "maroon" => [128, 0, 0],
        "darkred" => [139, 0, 0],
        "firebrick" => [178, 34, 34],
        "crimson" => [220, 20, 60],
        "tomato" => [255, 99, 71],
        "coral" => [255, 127, 80],
        "salmon" => [250, 128, 114],
        "orangered" => [255, 69, 0],
        "darkorange" => [255, 140, 0],
        "magenta" | "fuchsia" => [255, 0, 255],
        "violet" => [238, 130, 238],
        "orchid" => [218, 112, 214],
        "plum" => [221, 160, 221],
        "indigo" => [75, 0, 130],
        "darkviolet" => [148, 0, 211],
        "hotpink" => [255, 105, 180],
        "deeppink" => [255, 20, 147],
        _ => return None,
    })
}

/// "translate(…) scale(…) rotate(…) matrix(…) skewX(…)", applied left to right.
fn transform(s: &str) -> Affine {
    let mut t = Affine::IDENTITY;
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(close) = rest[open..].find(')') else { break };
        let a = numbers(&rest[open + 1..open + close]);
        let m = match (name, a.len()) {
            ("matrix", 6) => Affine::new([a[0], a[1], a[2], a[3], a[4], a[5]]),
            ("translate", 1) => Affine::translate((a[0], 0.0)),
            ("translate", 2) => Affine::translate((a[0], a[1])),
            ("scale", 1) => Affine::scale(a[0]),
            ("scale", 2) => Affine::scale_non_uniform(a[0], a[1]),
            ("rotate", 1) => Affine::rotate(a[0].to_radians()),
            ("rotate", 3) => Affine::rotate_about(a[0].to_radians(), (a[1], a[2])),
            ("skewX", 1) => Affine::skew(a[0].to_radians().tan(), 0.0),
            ("skewY", 1) => Affine::skew(0.0, a[0].to_radians().tan()),
            _ => Affine::IDENTITY,
        };
        t *= m;
        rest = &rest[open + close + 1..];
    }
    t
}

fn view_box(el: &El) -> Option<[f64; 4]> {
    let n = numbers(el.attr("viewBox")?);
    (n.len() == 4 && n[2] > 0.0 && n[3] > 0.0).then(|| [n[0], n[1], n[2], n[3]])
}

/// From a viewBox to a box `w` × `h`, fitted as `preserveAspectRatio` says (centred by default).
fn vb_transform(vb: [f64; 4], w: f64, h: f64, par: Option<&str>) -> Affine {
    let par = par.unwrap_or("xMidYMid meet");
    let (sx, sy) = (w / vb[2], h / vb[3]);
    let to_origin = Affine::translate((-vb[0], -vb[1]));
    if par.trim_start().starts_with("none") {
        return Affine::scale_non_uniform(sx, sy) * to_origin;
    }
    let s = if par.contains("slice") { sx.max(sy) } else { sx.min(sy) };
    let ax = if par.contains("xMin") { 0.0 } else if par.contains("xMax") { 1.0 } else { 0.5 };
    let ay = if par.contains("YMin") { 0.0 } else if par.contains("YMax") { 1.0 } else { 0.5 };
    Affine::translate(((w - vb[2] * s) * ax, (h - vb[3] * s) * ay)) * Affine::scale(s) * to_origin
}

/// The drawing's own size: (from SVG units to points, the page area in points).
fn root_frame(root: &El) -> (Affine, Option<Rect>) {
    let w = root.attr("width").and_then(|v| length(v, 16.0)).filter(|v| *v > 0.0);
    let h = root.attr("height").and_then(|v| length(v, 16.0)).filter(|v| *v > 0.0);
    match (view_box(root), w, h) {
        (Some(vb), w, h) => {
            let (w, h) = match (w, h) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w * vb[3] / vb[2]),
                (None, Some(h)) => (h * vb[2] / vb[3], h),
                (None, None) => (vb[2], vb[3]),
            };
            (Affine::scale(PX) * vb_transform(vb, w, h, root.attr("preserveAspectRatio")), Some(Rect::new(0.0, 0.0, w * PX, h * PX)))
        }
        (None, Some(w), Some(h)) => (Affine::scale(PX), Some(Rect::new(0.0, 0.0, w * PX, h * PX))),
        _ => (Affine::scale(PX), None),
    }
}

/// Path data; like browsers, a mistake ends the path but what came before it is drawn.
fn path_data(d: &str) -> BezPath {
    if let Ok(p) = BezPath::from_svg(d) {
        return p;
    }
    // Commands start with a letter; a letter that isn't a command is where the mistake is.
    let cuts: Vec<usize> = d.char_indices().filter(|(_, c)| c.is_ascii_alphabetic() && *c != 'e' && *c != 'E').map(|(i, _)| i).collect();
    // The longest run of whole commands that reads.
    let (mut lo, mut hi) = (0usize, cuts.len().saturating_sub(1));
    let mut best = BezPath::new();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        match BezPath::from_svg(&d[..cuts[mid]]) {
            Ok(p) => {
                best = p;
                lo = mid;
            }
            Err(_) => hi = mid - 1,
        }
    }
    best
}

// ------------------------------------------------------------------ onto pages

/// The parts of a path: (points, closed).
fn subpaths(path: &BezPath, tolerance: f64) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    let mut start = Point::ZERO;
    kurbo::flatten(path.iter(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            cur.push(p);
            start = p;
        }
        PathEl::LineTo(p) => {
            if cur.is_empty() {
                cur.push(start);
            }
            cur.push(p);
        }
        PathEl::ClosePath => {
            if cur.len() > 1 {
                cur.push(cur[0]);
                out.push(std::mem::take(&mut cur));
            }
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// Long, perfectly straight, level or upright lines: the ruling of the paper.
fn long_straight(pts: &[Point], area: Rect) -> bool {
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let level = pts.iter().all(|p| (p.y - a.y).abs() < 0.6);
    let upright = pts.iter().all(|p| (p.x - a.x).abs() < 0.6);
    let page_h = area.height().min(area.width() * 1.5);
    (level && (b.x - a.x).abs() >= area.width() * 0.5) || (upright && (b.y - a.y).abs() >= page_h * 0.5)
}

/// Pages in a drawing that draws them as frames (several pages exported as one file, with their
/// paper): same-sized filled rectangles, one under the other, nearly as wide as the drawing.
fn find_frames(items: &[Item], area: Rect) -> Vec<Rect> {
    let mut frames: Vec<Rect> = items
        .iter()
        .filter_map(|it| match it {
            Item::Shape { path, fill: Some(_), .. } => {
                let b = path.bounding_box();
                let framelike = b.width() >= area.width() * 0.9 && b.height() >= area.width() * 0.5 && b.height() < area.height() * 0.9;
                (framelike && path.area().abs() >= b.area() * 0.97).then_some(b)
            }
            _ => None,
        })
        .collect();
    frames.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    frames.dedup_by(|later, kept| later.y0 < kept.y1 - kept.height() * 0.1);
    if frames.len() < 2 {
        return Vec::new();
    }
    let min = frames.iter().map(|f| f.height()).fold(f64::MAX, f64::min);
    let max = frames.iter().map(|f| f.height()).fold(0.0, f64::max);
    if max > min * 1.3 {
        return Vec::new();
    }
    frames
}

/// Where to cut a tall drawing into pages `page` tall: as near the page's end as possible, where
/// the fewest things (best, none) cross.
fn cuts(bounds: &[Rect], area: Rect, page: f64) -> Vec<(f64, f64)> {
    let ext: Vec<&Rect> = bounds.iter().filter(|b| b.height() < page * 0.6).collect();
    let mut starts: Vec<f64> = ext.iter().map(|b| b.y0).collect();
    let mut ends: Vec<f64> = ext.iter().map(|b| b.y1).collect();
    starts.sort_by(f64::total_cmp);
    ends.sort_by(f64::total_cmp);
    let crossing = |y: f64| starts.partition_point(|&s| s < y).saturating_sub(ends.partition_point(|&e| e <= y));
    let mut out = Vec::new();
    let mut top = area.y0;
    while area.y1 - top > page * 1.02 {
        let target = top + page;
        let lo = top + page * 0.7;
        let mut best = (crossing(target), target);
        let i0 = ends.partition_point(|&e| e < lo);
        let i1 = ends.partition_point(|&e| e <= target - 0.5);
        for &e in &ends[i0..i1] {
            let y = e + 0.5;
            let c = crossing(y);
            if c < best.0 || (c == best.0 && y > best.1) {
                best = (c, y);
            }
        }
        out.push((top, best.1));
        top = best.1;
    }
    out.push((top, area.y1));
    out
}

fn layout(items: Vec<Item>, area: Rect, pics: &mut Pics) -> Vec<Page> {
    let (pw, ph) = (PAGE_W as f64, PAGE_H as f64);
    let bounds: Vec<Rect> = items.iter().map(Item::bounds).collect();
    let frames = find_frames(&items, area);
    let fit_w = (pw / area.width()).min(1.0);
    let (k, chunks, framed) = if !frames.is_empty() {
        let tallest = frames.iter().map(|f| f.height()).fold(0.0, f64::max);
        (fit_w.min(ph / tallest), frames.iter().map(|f| (f.y0, f.y1)).collect::<Vec<_>>(), true)
    } else if area.height() * fit_w <= ph * 1.15 {
        (fit_w.min(ph / area.height()), vec![(area.y0, area.y1)], true)
    } else {
        (fit_w, cuts(&bounds, area, ph / fit_w), false)
    };
    let chunk_of = |y: f64| -> usize {
        if let Some(i) = chunks.iter().position(|&(t, b)| y >= t && y < b) {
            return i;
        }
        // Between frames, or outside them: the nearest page.
        let d = |&(t, b): &(f64, f64)| if y < t { t - y } else { y - b };
        (0..chunks.len()).min_by(|&a, &b| d(&chunks[a]).total_cmp(&d(&chunks[b]))).unwrap_or(0)
    };
    let x0 = (pw - area.width() * k) / 2.0;
    let tops: Vec<f64> = chunks.iter().map(|&(t, b)| if framed { (ph - (b - t) * k).max(0.0) / 2.0 } else { 0.0 }).collect();
    let map = |p: Point, c: usize| -> (f32, f32) { ((x0 + (p.x - area.x0) * k) as f32, (tops[c] + (p.y - chunks[c].0) * k) as f32) };

    let is_ink = |it: &Item| matches!(it, Item::Shape { fill: None, stroke: Some(l), .. } if l.dash.is_empty() && l.width * k <= 24.0);
    // The paper's ruling: long straight lines, light ones or three and more alike.
    let tolerance = 0.12 / k;
    let mut ruling_colors: HashMap<[u8; 4], usize> = HashMap::new();
    for it in &items {
        if let Item::Shape { path, stroke: Some(l), .. } = it {
            if is_ink(it) {
                for sp in subpaths(path, tolerance) {
                    if long_straight(&sp, area) {
                        *ruling_colors.entry(l.color).or_default() += 1;
                    }
                }
            }
        }
    }
    let light = |c: [u8; 4]| (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0 > 0.55 || c[3] < 150;
    let ruling = |c: [u8; 4]| ruling_colors.get(&c).copied().unwrap_or(0) >= 3 || light(c);
    let any_background = items.iter().any(|it| matches!(it, Item::Shape { .. }) && !is_ink(it));

    let mut pages: Vec<Page> = (0..chunks.len()).map(|_| Page::default()).collect();
    // What each page draws into its background: shapes from the file, and lines of the ruling.
    let mut drawn: Vec<Vec<usize>> = vec![Vec::new(); chunks.len()];
    let mut extra: Vec<Vec<(BezPath, Line)>> = vec![Vec::new(); chunks.len()];
    let mut last: Option<(usize, usize)> = None;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Shape { path, stroke: Some(l), .. } if is_ink(it) => {
                for sp in subpaths(path, tolerance) {
                    let mid = sp.iter().fold(Rect::from_points(sp[0], sp[0]), |r, p| r.union_pt(*p)).center();
                    let c = chunk_of(mid.y);
                    if long_straight(&sp, area) && ruling(l.color) {
                        let mut p = BezPath::new();
                        p.move_to(sp[0]);
                        p.line_to(sp[sp.len() - 1]);
                        extra[c].push((p, l.clone()));
                        continue;
                    }
                    let pts: Vec<(f32, f32)> = sp.iter().map(|p| map(*p, c)).collect();
                    let width = (l.width * k) as f32;
                    last = add_stroke(&mut pages[c].strokes, c, last, &pts, width, l.color);
                }
            }
            Item::Shape { .. } => {
                let b = bounds[i];
                for (c, &(t, bot)) in chunks.iter().enumerate() {
                    if b.y1 > t && b.y0 < bot {
                        drawn[c].push(i);
                    }
                }
            }
            Item::Text { at, size, color, anchor, text } => {
                let c = chunk_of(bounds[i].center().y);
                let size = (*size * k) as f32;
                let size = size.clamp(4.0, 96.0);
                let (x, y) = map(*at, c);
                let longest = text.lines().map(|l| crate::text::text_width(l, size)).fold(0.0f32, f32::max);
                let w = longest / 0.95 + 4.0;
                let x = match anchor {
                    0 => x - w / 2.0,
                    1 => x - w,
                    _ => x,
                }
                .clamp(0.0, PAGE_W - 20.0);
                let w = w.clamp(20.0, (PAGE_W - x).max(20.0));
                let card = TextCard { text: text.clone(), size, color: *color };
                let h = crate::text::height(&card, w);
                pages[c].pictures.push(Picture { id: new_id(), x, y: y - size * 0.8, w, h, diagram: None, text: Some(Box::new(card)), table: None });
            }
            Item::Image { png, .. } => {
                let b = bounds[i];
                if any_background {
                    for (c, &(t, bot)) in chunks.iter().enumerate() {
                        if b.y1 > t && b.y0 < bot {
                            drawn[c].push(i);
                        }
                    }
                } else {
                    let c = chunk_of(b.center().y);
                    let (x, y) = map(Point::new(b.x0, b.y0), c);
                    let id = pics.save(png.clone());
                    pages[c].pictures.push(Picture::image(id, x, y, (b.width() * k) as f32, (b.height() * k) as f32));
                }
            }
        }
    }
    for (c, page) in pages.iter_mut().enumerate() {
        if drawn[c].is_empty() && extra[c].is_empty() {
            continue;
        }
        let (t, b) = chunks[c];
        if let Some(png) = render(&items, &drawn[c], &extra[c], area, t, b, k) {
            let id = pics.save(png);
            page.background = Some(Picture::image(id, x0 as f32, tops[c] as f32, (area.width() * k) as f32, ((b - t) * k) as f32));
        }
    }
    // A drawing cut into pages may end in blank paper.
    while pages.len() > 1 && pages.last().is_some_and(|p| p.strokes.is_empty() && p.pictures.is_empty() && p.background.is_none()) && !framed {
        pages.pop();
    }
    pages
}

/// Adds a line to a page as a pen stroke. A line that carries on from the last one in the same
/// colour joins it: some programs save every bit of a stroke on its own, each with its width.
fn add_stroke(strokes: &mut Vec<Stroke>, chunk: usize, last: Option<(usize, usize)>, pts: &[(f32, f32)], width: f32, color: [u8; 4]) -> Option<(usize, usize)> {
    let width = width.clamp(0.2, 60.0);
    let (brush, color) = if color[3] <= 160 && width >= 4.0 { (Brush::Highlighter, [color[0], color[1], color[2], color[3].min(0x70)]) } else { (Brush::Felt, color) };
    if let Some((c, i)) = last {
        if c == chunk && i + 1 == strokes.len() {
            let prev = &mut strokes[i];
            let end = prev.points.last().copied();
            let ratio = width / prev.width;
            if let Some(end) = end {
                let (dx, dy) = (end.x - pts[0].0, end.y - pts[0].1);
                if prev.brush == brush && prev.color == color && dx * dx + dy * dy < 0.0025 && (0.25..=4.0).contains(&ratio) {
                    for &(x, y) in &pts[1..] {
                        push_point(&mut prev.points, x, y, ratio.clamp(0.1, 4.0));
                    }
                    return last;
                }
            }
        }
    }
    let mut points = Vec::with_capacity(pts.len());
    for &(x, y) in pts {
        push_point(&mut points, x, y, 1.0);
    }
    if points.len() == 1 {
        points.push(points[0]);
    }
    strokes.push(Stroke { brush, color, width, points });
    Some((chunk, strokes.len() - 1))
}

/// Points closer than a quarter point add nothing but weight; the last one always counts.
fn push_point(points: &mut Vec<InkPoint>, x: f32, y: f32, w: f32) {
    if let Some(p) = points.last_mut() {
        let (dx, dy) = (p.x - x, p.y - y);
        if dx * dx + dy * dy < 0.0625 {
            if points.len() > 1 {
                let p = points.last_mut().unwrap();
                p.x = x;
                p.y = y;
                p.w = w;
            }
            return;
        }
    }
    points.push(InkPoint { x, y, w });
}

/// Draws a page's share of the drawing (rows `top`…`bottom` of the document) as a PNG.
fn render(items: &[Item], which: &[usize], extra: &[(BezPath, Line)], area: Rect, top: f64, bottom: f64, k: f64) -> Option<Vec<u8>> {
    use vello_cpu::color::{AlphaColor, Srgb};
    use vello_cpu::peniko::{Extend, Fill, ImageQuality, ImageSampler};
    let s = k * RES;
    let w = ((area.width() * s).ceil() as u32).clamp(1, 4096) as u16;
    let h = (((bottom - top) * s).ceil() as u32).clamp(1, 4096) as u16;
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    let base = Affine::scale(s) * Affine::translate((-area.x0, -top));
    let rgba = |c: [u8; 4]| AlphaColor::<Srgb>::from_rgba8(c[0], c[1], c[2], c[3]);
    let line = |l: &Line| {
        let mut st = kurbo::Stroke::new(l.width).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round);
        if !l.dash.is_empty() {
            st = st.with_dashes(0.0, l.dash.iter().copied());
        }
        st
    };
    for &i in which {
        match &items[i] {
            Item::Shape { path, fill, stroke } => {
                ctx.set_transform(base);
                if let Some((c, evenodd)) = fill {
                    ctx.set_fill_rule(if *evenodd { Fill::EvenOdd } else { Fill::NonZero });
                    ctx.set_paint(rgba(*c));
                    ctx.fill_path(path);
                }
                if let Some(l) = stroke {
                    ctx.set_stroke(line(l));
                    ctx.set_paint(rgba(l.color));
                    ctx.stroke_path(path);
                }
            }
            Item::Image { to_doc, png, w, h } => {
                if let Ok(pm) = vello_cpu::Pixmap::from_png(std::io::Cursor::new(png)) {
                    ctx.set_transform(base * *to_doc);
                    ctx.set_paint_transform(Affine::IDENTITY);
                    ctx.set_paint(vello_cpu::Image {
                        image: vello_cpu::ImageSource::Pixmap(std::sync::Arc::new(pm)),
                        sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: ImageQuality::Medium, alpha: 1.0 },
                    });
                    ctx.fill_rect(&Rect::new(0.0, 0.0, *w as f64, *h as f64));
                }
            }
            Item::Text { .. } => {}
        }
    }
    ctx.set_transform(base);
    for (p, l) in extra {
        ctx.set_stroke(line(l));
        ctx.set_paint(rgba(l.color));
        ctx.stroke_path(p);
    }
    ctx.flush();
    let mut pm = vello_cpu::Pixmap::new(w, h);
    ctx.render_with(
        &mut pm,
        &mut vello_cpu::Resources::default(),
        vello_cpu::RasterizerSettings { target_init: vello_cpu::TargetInit::Clear(vello_cpu::color::palette::css::WHITE), ..Default::default() },
    );
    pm.into_png().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(svg: &str) -> (Vec<Page>, Pics) {
        let mut pics = Pics::in_memory();
        let p = svg_pages(svg.as_bytes(), &mut pics).unwrap();
        (p, pics)
    }

    #[test]
    fn values() {
        assert_eq!(numbers("10,20 30-40 1e2.5"), vec![10.0, 20.0, 30.0, -40.0, 100.0, 0.5]);
        assert_eq!(color("#0f08"), Some([0, 255, 0, 136]));
        assert_eq!(color("rgb(0%, 0%, 50.196078%)"), Some([0, 0, 128, 255]));
        assert_eq!(color("rgba(255,0,0,0.5)"), Some([255, 0, 0, 128]));
        assert_eq!(color("hsl(120, 100%, 25%)"), Some([0, 128, 0, 255]));
        assert_eq!(color("SteelBlue"), Some([70, 130, 180, 255]));
        assert!((length("210mm", 16.0).unwrap() * PX - 595.3).abs() < 0.1);
        assert_eq!(length("2em", 10.0), Some(20.0));
        assert_eq!(length("50%", 10.0), None);
        let t = transform("translate(10,20) scale(2)");
        assert_eq!(t * Point::new(1.0, 1.0), Point::new(12.0, 22.0));
        let r = transform("rotate(90 10 10)") * Point::new(20.0, 10.0);
        assert!((r.x - 10.0).abs() < 1e-9 && (r.y - 20.0).abs() < 1e-9);
        // A mistake in path data ends the path; what came before stays.
        let p = path_data("M 0 0 L 10 0 L 10 10 X 5 5");
        assert_eq!(p.elements().len(), 3);
    }

    #[test]
    fn lines_become_ink_and_shapes_the_background() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="210mm" height="297mm" viewBox="0 0 210 297">
            <rect x="20" y="20" width="40" height="30" fill="#fde68a"/>
            <polyline points="20,100 40,110 60,100" fill="none" stroke="#1d4ed8" stroke-width="0.5"/>
            <path d="M 20 150 Q 40 130 60 150" style="fill:none;stroke:black;stroke-width:1px"/>
        </svg>"##;
        let (p, pics) = pages(svg);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].strokes.len(), 2);
        let s = &p[0].strokes[0];
        assert_eq!(s.color, [0x1d, 0x4e, 0xd8, 255]);
        // 1 mm is 2.835 pt; the drawing is A4, so it fills the page.
        assert!((s.points[0].x - 20.0 * 2.8346).abs() < 0.1, "{:?}", s.points[0]);
        assert!((s.width - 0.5 * 2.8346).abs() < 0.01);
        assert!(p[0].strokes[1].points.len() > 4, "the curve is followed");
        assert!(p[0].background.is_some(), "the filled rectangle is drawn");
        assert_eq!(pics.mem.len(), 1);
    }

    #[test]
    fn segments_with_their_own_widths_join_into_one_stroke() {
        // How Xournal++ (through cairo) saves a stroke drawn with pressure.
        let svg = r##"<svg width="595pt" height="842pt" viewBox="0 0 595 842">
            <path style="fill:none;stroke-width:1;stroke:rgb(0%,0%,0%);" d="M 100 100 L 110 102"/>
            <path style="fill:none;stroke-width:2;stroke:rgb(0%,0%,0%);" d="M 110 102 L 120 106"/>
            <path style="fill:none;stroke-width:3;stroke:rgb(0%,0%,0%);" d="M 120 106 L 130 112"/>
        </svg>"##;
        let (p, _) = pages(svg);
        assert_eq!(p[0].strokes.len(), 1);
        let s = &p[0].strokes[0];
        assert_eq!(s.points.len(), 4);
        assert!((s.points[3].w - 3.0).abs() < 0.01, "{:?}", s.points);
    }

    #[test]
    fn style_sheets_groups_and_symbols() {
        let svg = r##"<svg width="400" height="300">
            <style>.ink { fill: none; stroke: #0000ff; stroke-width: 2 } #big { stroke-width: 4 }</style>
            <defs><symbol id="tick"><path class="ink" d="M 0 0 L 5 5 L 15 -5"/></symbol></defs>
            <g transform="translate(100,50)">
                <use href="#tick" x="10" y="10"/>
                <path id="big" class="ink" d="M 0 100 L 50 100"/>
            </g>
        </svg>"##;
        let (p, _) = pages(svg);
        let s = &p[0].strokes;
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].color, [0, 0, 255, 255]);
        // 400 × 300 px is 300 × 225 pt: it fits, so it keeps its size, centred.
        let x0 = (PAGE_W - 300.0) / 2.0;
        assert!((s[0].points[0].x - (x0 + 110.0 * 0.75)).abs() < 0.01, "{:?}", s[0].points[0]);
        assert!((s[1].width - 4.0 * 0.75).abs() < 0.01, "the id rule wins");
    }

    #[test]
    fn text_becomes_a_text_box() {
        let svg = r##"<svg width="400" height="300">
            <text x="20" y="40" font-size="20" fill="#333">Thermodynamics
                <tspan x="20" y="70">second line</tspan></text>
        </svg>"##;
        let (p, _) = pages(svg);
        let card = p[0].pictures[0].text.as_ref().unwrap();
        assert_eq!(card.text, "Thermodynamics\nsecond line");
        assert!((card.size - 15.0).abs() < 0.01);
    }

    #[test]
    fn a_tall_drawing_is_cut_between_lines() {
        // Three A4 pages one under the other (in points), a line of writing every 40 pt.
        let mut svg = String::from(r#"<svg width="595pt" height="2526pt" viewBox="0 0 595 2526">"#);
        let mut y = 30.0;
        while y < 2500.0 {
            svg.push_str(&format!(r#"<path d="M 60 {y} l 20 -12 l 20 12 l 20 -12" fill="none" stroke="black"/>"#));
            y += 40.0;
        }
        svg.push_str("</svg>");
        let (p, _) = pages(&svg);
        assert_eq!(p.len(), 3);
        let all: usize = p.iter().map(|pg| pg.strokes.len()).sum();
        assert_eq!(all, 62, "no line is lost or cut in two");
        for pg in &p {
            for s in &pg.strokes {
                assert!(s.points.iter().all(|q| q.y >= 0.0 && q.y <= PAGE_H), "{:?}", s.points);
            }
        }
    }

    #[test]
    fn page_frames_are_followed_and_the_ruling_stays_paper() {
        // Two Letter pages with their paper (a frame and ruled lines) and one line of ink each.
        let mut svg = String::from(r##"<svg width="612pt" height="1604pt" viewBox="0 0 612 1604">"##);
        for page in 0..2 {
            let top = page as f64 * 812.0;
            svg.push_str(&format!(r##"<rect x="0" y="{top}" width="612" height="792" fill="#ffffff"/>"##));
            for i in 1..20 {
                let y = top + i as f64 * 36.0;
                svg.push_str(&format!(r##"<line x1="0" y1="{y}" x2="612" y2="{y}" stroke="#c8d0e0" stroke-width="0.5"/>"##));
            }
            svg.push_str(&format!(r##"<path d="M 80 {} c 10 -20 30 -20 40 0" fill="none" stroke="#111"/>"##, top + 100.0));
        }
        svg.push_str("</svg>");
        let (p, _) = pages(&svg);
        assert_eq!(p.len(), 2);
        for pg in &p {
            assert_eq!(pg.strokes.len(), 1, "the ruling isn't ink");
            assert!(pg.background.is_some());
            let y = pg.strokes[0].points[0].y;
            let bg = pg.background.as_ref().unwrap();
            assert!((y - (bg.y + 100.0 * 595.0 / 612.0)).abs() < 0.5, "{y} {}", bg.y);
        }
    }
}
