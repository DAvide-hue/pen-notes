//! Drawing ink, page backgrounds and the geometry for the eraser and lasso.

use crate::model::*;
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};

/// Page coordinates → screen coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Xf {
    pub origin: Pos2,
    pub scale: f32,
}

impl Xf {
    pub fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale)
    }
    pub fn to_page(&self, p: Pos2) -> Pos2 {
        pos2((p.x - self.origin.x) / self.scale, (p.y - self.origin.y) / self.scale)
    }
    pub fn rect_to_screen(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min.x, r.min.y), self.to_screen(r.max.x, r.max.y))
    }
    pub fn page_rect(&self) -> Rect {
        self.rect_to_screen(Rect::from_min_size(Pos2::ZERO, vec2(PAGE_W, PAGE_H)))
    }
}

/// In dark mode colours are shown with their brightness inverted and their hue kept, so dark
/// ink reads as light ink on the dark page.
pub fn display_color(c: [u8; 4], dark: bool) -> Color32 {
    if !dark {
        return Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    }
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    // Light becomes dark and dark becomes light. Coloured ink is kept out of the darkest
    // range so pale and faded colours stay readable on a dark page; greys and page colours
    // are simply inverted.
    let chroma = max - min;
    let lift = ((chroma - 0.06) / 0.1).clamp(0.0, 1.0);
    let nl = (1.0 - l) + lift * 0.3 * l;
    // Scale the colour around the new lightness, keeping hue and chroma.
    let shift = nl - l;
    let f = |v: f32| (v + shift).clamp(0.0, 1.0);
    let (r2, g2, b2) = (f(r), f(g), f(b));
    Color32::from_rgba_unmultiplied((r2 * 255.0) as u8, (g2 * 255.0) as u8, (b2 * 255.0) as u8, c[3])
}

pub fn paint_page_background(painter: &Painter, xf: &Xf, nb: &Notebook, dark: bool, thumbnail: bool, margin: bool) {
    let rect = xf.page_rect();
    painter.rect_filled(rect, 0.0, display_color(nb.page_color, dark));
    let guide = display_color(GUIDE_COLOR, dark);
    let line_w = if thumbnail { 0.5 } else { (0.6 * xf.scale).clamp(0.5, 1.5) };
    let stroke = egui::Stroke::new(line_w, guide);
    match nb.pattern {
        Pattern::Blank => {}
        Pattern::Lines => {
            let mut y = LINE_SPACING * 3.0;
            while y < PAGE_H {
                painter.line_segment([xf.to_screen(0.0, y), xf.to_screen(PAGE_W, y)], stroke);
                y += LINE_SPACING;
            }
            if margin {
                let red = if eink() { Color32::from_gray(0x77) } else { display_color(MARGIN_COLOR, dark) };
                painter.line_segment([xf.to_screen(MARGIN_X, 0.0), xf.to_screen(MARGIN_X, PAGE_H)], egui::Stroke::new(line_w * 1.3, red));
            }
        }
        Pattern::Grid => {
            // Thumbnails too small for 5 mm squares show 1 cm (or bigger) ones.
            let step = thumbnail_step(xf, thumbnail);
            let mut x = 0.0;
            while x <= PAGE_W {
                painter.line_segment([xf.to_screen(x, 0.0), xf.to_screen(x, PAGE_H)], stroke);
                x += step;
            }
            let mut y = 0.0;
            while y <= PAGE_H {
                painter.line_segment([xf.to_screen(0.0, y), xf.to_screen(PAGE_W, y)], stroke);
                y += step;
            }
        }
        Pattern::Dots => {
            let step = thumbnail_step(xf, thumbnail);
            let r = (1.0 * xf.scale).clamp(0.6, 2.0);
            let mut y = step;
            while y < PAGE_H {
                let mut x = step;
                while x < PAGE_W {
                    painter.circle_filled(xf.to_screen(x, y), r, guide);
                    x += step;
                }
                y += step;
            }
        }
    }
}

/// Grid spacing for a page drawn this small: whole multiples of 5 mm, at least 3 pixels apart.
fn thumbnail_step(xf: &Xf, thumbnail: bool) -> f32 {
    let px = xf.scale * GRID_SPACING;
    if !thumbnail || px >= 3.0 {
        return GRID_SPACING;
    }
    GRID_SPACING * (3.0 / px.max(0.1)).ceil()
}

/// Width multiplier of a calligraphic brush: a flat nib held at 45°.
pub fn brush_factor(dir: Vec2) -> f32 {
    if dir.length_sq() < 1e-6 {
        return 1.0;
    }
    let d = dir.normalized();
    let nib = vec2(std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2);
    let cross = (d.x * nib.y - d.y * nib.x).abs();
    0.25 + 0.95 * cross
}

/// E-ink screen mode (set by the app): ink without soft edges, which on a screen of black and
/// white dots only blur into grey specks, and fewer triangles to draw.
static EINK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_eink(on: bool) {
    EINK.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn eink() -> bool {
    EINK.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn paint_stroke(painter: &Painter, s: &Stroke, xf: &Xf, dark: bool) {
    paint_stroke_kept(painter, s, xf, dark, true);
}

/// Ink still being drawn: it changes every frame, so the work for see-through ink isn't kept.
pub fn paint_live_stroke(painter: &Painter, s: &Stroke, xf: &Xf, dark: bool) {
    paint_stroke_kept(painter, s, xf, dark, false);
}

/// The highlighter and faded colours: painted by `see_through`, so places the line runs over
/// twice don't darken. All other ink is solid (see `solid_stroke_shapes`).
pub fn is_see_through(s: &Stroke) -> bool {
    s.brush == Brush::Highlighter || s.color[3] < 255
}

fn paint_stroke_kept(painter: &Painter, s: &Stroke, xf: &Xf, dark: bool, keep: bool) {
    if s.points.is_empty() {
        return;
    }
    if is_see_through(s) {
        crate::see_through::paint_stroke(painter, s, xf, display_color(s.color, dark), keep);
        return;
    }
    let mut shapes = Vec::new();
    solid_stroke_shapes(s, xf, dark, &mut shapes);
    painter.extend(shapes);
}

/// The shapes that draw a solid stroke (one that isn't `is_see_through`).
pub fn solid_stroke_shapes(s: &Stroke, xf: &Xf, dark: bool, out: &mut Vec<Shape>) {
    if s.points.is_empty() {
        return;
    }
    let color = display_color(s.color, dark);
    let pts: Vec<Pos2> = s.points.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
    let base = (s.width * xf.scale).max(0.6);
    match s.brush {
        Brush::Highlighter => {}
        Brush::Felt => {
            if pts.len() == 1 {
                out.push(Shape::circle_filled(pts[0], base * 0.5, color));
                return;
            }
            let (first, last) = (pts[0], pts[pts.len() - 1]);
            out.push(Shape::line(pts, egui::Stroke::new(base, color)));
            out.push(Shape::circle_filled(first, base * 0.5, color));
            out.push(Shape::circle_filled(last, base * 0.5, color));
        }
        Brush::Fountain | Brush::Brush => {
            let widths: Vec<f32> = (0..pts.len())
                .map(|i| {
                    let p = &s.points[i];
                    let f = if s.brush == Brush::Brush {
                        let a = pts[i.saturating_sub(1)];
                        let b = pts[(i + 1).min(pts.len() - 1)];
                        brush_factor(b - a)
                    } else {
                        1.0
                    };
                    (base * p.w * f).max(0.5)
                })
                .collect();
            variable_width_shapes(&pts, &widths, color, out);
        }
    }
}

/// A line whose width changes along it, with soft edges.
pub fn variable_width_line(painter: &Painter, pts: &[Pos2], widths: &[f32], color: Color32) {
    let mut shapes = Vec::new();
    variable_width_shapes(pts, widths, color, &mut shapes);
    painter.extend(shapes);
}

/// The shapes of `variable_width_line`: soft edges, except on an e-ink screen.
pub fn variable_width_shapes(pts: &[Pos2], widths: &[f32], color: Color32, out: &mut Vec<Shape>) {
    if pts.is_empty() {
        return;
    }
    if pts.len() == 1 {
        out.push(Shape::circle_filled(pts[0], widths[0] * 0.5, color));
        return;
    }
    let soft = !eink();
    // Vertices across the line at each point: soft edge, ink, ink, soft edge (or just the ink).
    let per: u32 = if soft { 4 } else { 2 };
    let mut mesh = Mesh::default();
    let clear = Color32::TRANSPARENT;
    let feather = 0.8;
    let n = pts.len();
    mesh.reserve_vertices(n * per as usize);
    mesh.reserve_triangles((n - 1) * 2 * (per as usize - 1));
    for i in 0..n {
        let prev = pts[i.saturating_sub(1)];
        let next = pts[(i + 1).min(n - 1)];
        let mut d = next - prev;
        if d.length_sq() < 1e-6 {
            d = vec2(1.0, 0.0);
        }
        let normal = vec2(-d.y, d.x).normalized();
        let p = pts[i];
        if soft {
            let hw = (widths[i] * 0.5 - feather * 0.5).max(0.15);
            mesh.colored_vertex(p + normal * (hw + feather), clear);
            mesh.colored_vertex(p + normal * hw, color);
            mesh.colored_vertex(p - normal * hw, color);
            mesh.colored_vertex(p - normal * (hw + feather), clear);
        } else {
            let hw = (widths[i] * 0.5).max(0.3);
            mesh.colored_vertex(p + normal * hw, color);
            mesh.colored_vertex(p - normal * hw, color);
        }
    }
    for i in 0..(n as u32 - 1) {
        let a = i * per;
        let b = (i + 1) * per;
        for k in 0..per - 1 {
            mesh.add_triangle(a + k, a + k + 1, b + k);
            mesh.add_triangle(a + k + 1, b + k + 1, b + k);
        }
    }
    out.push(Shape::mesh(mesh));
    if color.a() == 255 {
        out.push(Shape::circle_filled(pts[0], widths[0] * 0.5, color));
        out.push(Shape::circle_filled(pts[n - 1], widths[n - 1] * 0.5, color));
    }
}

/// Distance from point `p` to the segment `a`–`b`.
pub fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-9 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// Does the stroke come within `r` of the eraser path a→b?
pub fn stroke_touched(s: &Stroke, a: Pos2, b: Pos2, r: f32) -> bool {
    let reach = r + s.width * 0.5;
    if s.points.len() == 1 {
        let p = pos2(s.points[0].x, s.points[0].y);
        return dist_to_segment(p, a, b) <= reach;
    }
    s.points.windows(2).any(|w| {
        let p = pos2(w[0].x, w[0].y);
        let q = pos2(w[1].x, w[1].y);
        segments_distance(p, q, a, b) <= reach
    })
}

fn segments_distance(p: Pos2, q: Pos2, a: Pos2, b: Pos2) -> f32 {
    dist_to_segment(p, a, b)
        .min(dist_to_segment(q, a, b))
        .min(dist_to_segment(a, p, q))
        .min(dist_to_segment(b, p, q))
}

/// Precise eraser: cut away the parts of the stroke inside the eraser and keep the rest.
pub fn erase_precise(s: &Stroke, a: Pos2, b: Pos2, r: f32) -> Option<Vec<Stroke>> {
    let reach = r + s.width * 0.3;
    // Make the stroke dense enough that cutting looks clean.
    let mut dense: Vec<InkPoint> = Vec::with_capacity(s.points.len());
    for (i, p) in s.points.iter().enumerate() {
        if i > 0 {
            let prev = s.points[i - 1];
            let d = ((p.x - prev.x).powi(2) + (p.y - prev.y).powi(2)).sqrt();
            let steps = (d / (r * 0.5).max(1.0)) as usize;
            for k in 1..steps {
                let t = k as f32 / steps as f32;
                dense.push(InkPoint {
                    x: prev.x + (p.x - prev.x) * t,
                    y: prev.y + (p.y - prev.y) * t,
                    w: prev.w + (p.w - prev.w) * t,
                });
            }
        }
        dense.push(*p);
    }
    let inside: Vec<bool> = dense.iter().map(|p| dist_to_segment(pos2(p.x, p.y), a, b) <= reach).collect();
    if !inside.iter().any(|&x| x) {
        return None;
    }
    let mut out = Vec::new();
    let mut run: Vec<InkPoint> = Vec::new();
    for (p, ins) in dense.iter().zip(inside.iter()) {
        if *ins {
            if run.len() >= 2 {
                out.push(Stroke { points: std::mem::take(&mut run), ..s.clone() });
            }
            run.clear();
        } else {
            run.push(*p);
        }
    }
    if run.len() >= 2 {
        out.push(Stroke { points: run, ..s.clone() });
    }
    Some(out)
}

pub fn point_in_polygon(p: Pos2, poly: &[Pos2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Is the stroke caught by the lasso? Any part of it will do: a point inside, or a piece of it
/// crossing the lasso's line (the whole stroke is then selected).
pub fn stroke_in_polygon(s: &Stroke, poly: &[Pos2]) -> bool {
    if poly.len() < 3 || s.points.is_empty() {
        return false;
    }
    let lasso = poly.iter().fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, *p)));
    if !s.bounds().intersects(lasso) {
        return false;
    }
    if s.points.iter().any(|p| point_in_polygon(pos2(p.x, p.y), poly)) {
        return true;
    }
    let n = poly.len();
    s.points.windows(2).any(|w| {
        let (p, q) = (pos2(w[0].x, w[0].y), pos2(w[1].x, w[1].y));
        let seg = Rect::from_two_pos(p, q);
        seg.intersects(lasso) && (0..n).any(|i| segments_cross(p, q, poly[i], poly[(i + 1) % n]))
    })
}

/// Is any part of the box inside the lasso (or the lasso inside the box)?
pub fn rect_in_polygon(r: Rect, poly: &[Pos2]) -> bool {
    poly.len() >= 3 && (rect_crosses_polygon(r, poly) || poly.iter().any(|p| r.contains(*p)))
}

/// Does the lasso take in a corner of the box, or cross its edges? (Unlike [`rect_in_polygon`],
/// a lasso drawn wholly inside the box doesn't count: that's a lasso around something on top
/// of a picture.)
pub fn rect_crosses_polygon(r: Rect, poly: &[Pos2]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    if corners.iter().any(|c| point_in_polygon(*c, poly)) {
        return true;
    }
    let n = poly.len();
    (0..4).any(|k| (0..n).any(|i| segments_cross(corners[k], corners[(k + 1) % 4], poly[i], poly[(i + 1) % n])))
}

/// Do the segments p–q and a–b cross?
pub fn segments_cross(p: Pos2, q: Pos2, a: Pos2, b: Pos2) -> bool {
    let side = |o: Pos2, x: Pos2, y: Pos2| (x - o).x * (y - o).y - (x - o).y * (y - o).x;
    let (d1, d2) = (side(a, b, p), side(a, b, q));
    let (d3, d4) = (side(p, q, a), side(p, q, b));
    ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) && d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && d4 != 0.0
}

/// How far `q` is from the stroke's line (0 on it; the ink's own width not counted).
pub fn stroke_distance(s: &Stroke, q: Pos2) -> f32 {
    match s.points.len() {
        0 => f32::INFINITY,
        1 => (pos2(s.points[0].x, s.points[0].y) - q).length(),
        _ => s.points.windows(2).map(|w| dist_to_segment(q, pos2(w[0].x, w[0].y), pos2(w[1].x, w[1].y))).fold(f32::INFINITY, f32::min),
    }
}

/// Dashed outline, for the lasso and the selection box.
pub fn dashed_polyline(painter: &Painter, pts: &[Pos2], closed: bool, stroke: egui::Stroke) {
    let mut all: Vec<Pos2> = pts.to_vec();
    if closed && pts.len() > 2 {
        all.push(pts[0]);
    }
    let mut draw = true;
    let mut left = 5.0;
    for w in all.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut seg = (b - a).length();
        while seg > 0.0 {
            let step = seg.min(left);
            let dir = (b - a).normalized();
            let c = a + dir * step;
            if draw {
                painter.line_segment([a, c], stroke);
            }
            a = c;
            seg -= step;
            left -= step;
            if left <= 0.0 {
                draw = !draw;
                left = if draw { 5.0 } else { 4.0 };
            }
        }
    }
}

#[cfg(test)]
mod lasso_tests {
    use super::*;

    fn line(a: (f32, f32), b: (f32, f32)) -> Stroke {
        let points = (0..=20).map(|k| {
            let t = k as f32 / 20.0;
            InkPoint { x: a.0 + (b.0 - a.0) * t, y: a.1 + (b.1 - a.1) * t, w: 1.0 }
        }).collect();
        Stroke { brush: Brush::Felt, color: [0, 0, 0, 255], width: 2.0, points }
    }

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Pos2> {
        vec![pos2(x0, y0), pos2(x1, y0), pos2(x1, y1), pos2(x0, y1)]
    }

    #[test]
    fn a_lasso_around_part_of_a_stroke_takes_all_of_it() {
        let s = line((0.0, 50.0), (400.0, 50.0));
        // Only the first tenth of the line is inside.
        assert!(stroke_in_polygon(&s, &square(-10.0, 0.0, 40.0, 100.0)));
        // The lasso crosses the line between two of its points (no point inside).
        let two = Stroke { points: vec![InkPoint { x: 0.0, y: 50.0, w: 1.0 }, InkPoint { x: 400.0, y: 50.0, w: 1.0 }], ..s.clone() };
        assert!(stroke_in_polygon(&two, &square(180.0, 0.0, 220.0, 100.0)));
        // A lasso that misses it.
        assert!(!stroke_in_polygon(&s, &square(0.0, 60.0, 400.0, 100.0)));
        assert!(!stroke_in_polygon(&s, &square(500.0, 0.0, 600.0, 100.0)));
    }

    #[test]
    fn a_lasso_over_part_of_a_picture_takes_it() {
        let pic = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0));
        // Around one corner only.
        assert!(rect_in_polygon(pic, &square(80.0, 80.0, 120.0, 120.0)));
        // Across the middle, no corner inside.
        assert!(rect_in_polygon(pic, &square(150.0, 50.0, 160.0, 300.0)));
        // Inside it entirely.
        assert!(rect_in_polygon(pic, &square(150.0, 120.0, 160.0, 130.0)));
        // Next to it.
        assert!(!rect_in_polygon(pic, &square(320.0, 100.0, 400.0, 200.0)));
    }

    #[test]
    fn a_lasso_wholly_inside_a_picture_is_around_something_on_it() {
        let pic = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0));
        // Inside it: it only "crosses" the picture when its edge or a corner is taken in.
        assert!(!rect_crosses_polygon(pic, &square(150.0, 120.0, 160.0, 130.0)));
        assert!(rect_crosses_polygon(pic, &square(80.0, 80.0, 120.0, 120.0)));
        assert!(rect_crosses_polygon(pic, &square(150.0, 50.0, 160.0, 300.0)));
        assert!(!rect_crosses_polygon(pic, &square(320.0, 100.0, 400.0, 200.0)));
    }

    #[test]
    fn distance_to_a_stroke() {
        let s = line((0.0, 0.0), (100.0, 0.0));
        assert!(stroke_distance(&s, pos2(50.0, 3.0)) - 3.0 < 1e-4);
        assert!((stroke_distance(&s, pos2(110.0, 0.0)) - 10.0).abs() < 1e-4);
        assert!(segments_cross(pos2(0.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0), pos2(10.0, 0.0)));
        assert!(!segments_cross(pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(0.0, 1.0), pos2(10.0, 1.0)));
    }
}
