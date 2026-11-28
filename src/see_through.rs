//! See-through ink: the highlighter, and pen colours made faded.
//!
//! Drawn as an ordinary line, see-through ink gets its colour twice wherever the line runs back
//! over itself (a wavy highlighter stroke, a loop, a sharp turn), which shows as darker blotches
//! and seams. Here the ground the ink covers is worked out first, one pixel row at a time, as
//! strips that never overlap; they are painted once, with soft edges. Highlighter strokes of one
//! colour that touch are worked out together, so going over a highlight again doesn't darken it
//! either, as with a dry highlighter.
//!
//! The rows are spaced by the pixels of the zoom level (rounded to steps of √2), so the work is
//! kept and reused while the page scrolls, and done again only when the zoom changes a lot.

use crate::ink::{Xf, brush_factor, display_color};
use crate::model::{Brush, Stroke};
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, pos2, vec2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// A strip of covered ground between the heights `y0` and `y1`. Its left side runs from `l0` to
/// `l1`, its right side from `r0` to `r1`. Page units, measured from the ink's first point.
/// `top` / `bottom`: the ink ends just above / below it, so that edge is softened too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub y0: f32,
    pub y1: f32,
    pub l0: f32,
    pub l1: f32,
    pub r0: f32,
    pub r1: f32,
    pub top: bool,
    pub bottom: bool,
}

/// A convex polygon, its corners going round the same way as every other one.
pub type Poly = Vec<[f32; 2]>;

/// Paints one stroke of see-through ink in `color`. `keep`: remember the work for the next
/// frame (not for ink still being drawn, which changes every frame).
pub fn paint_stroke(painter: &Painter, s: &Stroke, xf: &Xf, color: Color32, keep: bool) {
    let Some(first) = s.points.first() else { return };
    let at = pos2(first.x, first.y);
    let px = pixels_per_unit(painter, xf);
    let key = keep.then(|| {
        let mut h = start_hash(px);
        fingerprint(&mut h, s, at);
        h
    });
    let strips = strips_for(key, || build(&[s], at, px));
    paint_strips(painter, &strips, at, xf, color);
}

/// Paints highlighter strokes, those of one colour that touch as one layer, in the order the
/// first stroke of each was drawn. The flag says whether the stroke is finished (its work can be
/// remembered) or still being drawn.
pub fn paint_highlighter(painter: &Painter, xf: &Xf, dark: bool, strokes: &[(&Stroke, bool)]) {
    let strokes: Vec<(&Stroke, bool)> = strokes.iter().copied().filter(|(s, _)| !s.points.is_empty()).collect();
    if strokes.is_empty() {
        return;
    }
    let px = pixels_per_unit(painter, xf);
    let clip = painter.clip_rect();
    for group in touching_groups(&strokes) {
        let bounds = group.iter().fold(Rect::NOTHING, |r, &i| r.union(strokes[i].0.bounds()));
        if !clip.intersects(xf.rect_to_screen(bounds)) {
            continue;
        }
        let first = strokes[group[0]].0;
        let at = pos2(first.points[0].x, first.points[0].y);
        let key = group.iter().all(|&i| strokes[i].1).then(|| {
            let mut h = start_hash(px);
            for &i in &group {
                fingerprint(&mut h, strokes[i].0, at);
            }
            h
        });
        let members: Vec<&Stroke> = group.iter().map(|&i| strokes[i].0).collect();
        let strips = strips_for(key, || build(&members, at, px));
        paint_strips(painter, &strips, at, xf, display_color(first.color, dark));
    }
}

/// Groups of strokes of the same colour whose bounds touch (each group in drawing order, the
/// groups in the order of their first stroke).
fn touching_groups(strokes: &[(&Stroke, bool)]) -> Vec<Vec<usize>> {
    let n = strokes.len();
    let bounds: Vec<Rect> = strokes.iter().map(|(s, _)| s.bounds()).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut by_left: Vec<usize> = (0..n).collect();
    by_left.sort_by(|&a, &b| bounds[a].min.x.total_cmp(&bounds[b].min.x));
    for (k, &a) in by_left.iter().enumerate() {
        for &b in &by_left[k + 1..] {
            if bounds[b].min.x > bounds[a].max.x {
                break;
            }
            if strokes[a].0.color == strokes[b].0.color && bounds[a].intersects(bounds[b]) {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                if ra != rb {
                    parent[ra.max(rb)] = ra.min(rb);
                }
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        let g = *slot.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    groups
}

/// Screen pixels per page unit, rounded up to a step of √2 (so small zoom changes reuse the work).
fn pixels_per_unit(painter: &Painter, xf: &Xf) -> f32 {
    let px = (xf.scale * painter.ctx().pixels_per_point()).max(0.01);
    2f32.powf((px.log2() * 2.0).ceil() / 2.0)
}

/// The strips for several strokes together (their ground's union).
fn build(strokes: &[&Stroke], at: Pos2, px: f32) -> Vec<Strip> {
    // Corners closer than a quarter pixel to a straight line through their neighbours are dropped.
    let tol = 0.25 / px;
    let mut polys = Vec::new();
    let mut thinnest = f32::MAX;
    for s in strokes {
        let (p, half) = outline(s, at, tol);
        polys.extend(p);
        thinnest = thinnest.min(half);
    }
    // A row per pixel; closer for ink thinner than that, so no part of it falls between two rows.
    let mut h = (1.0 / px).min(thinnest * 0.9).max(1e-3);
    let (lo, hi) = polys.iter().flatten().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[1]), b.max(q[1])));
    if hi > lo && (hi - lo) / h > 40_000.0 {
        h = (hi - lo) / 40_000.0;
    }
    rows(&polys, h, tol)
}

/// Half the ink's width at each point.
fn half_widths(s: &Stroke) -> Vec<f32> {
    let n = s.points.len();
    (0..n)
        .map(|i| {
            let p = s.points[i];
            let w = match s.brush {
                Brush::Felt => s.width,
                Brush::Highlighter | Brush::Fountain => s.width * p.w,
                Brush::Brush => {
                    let a = s.points[i.saturating_sub(1)];
                    let b = s.points[(i + 1).min(n - 1)];
                    s.width * p.w * brush_factor(vec2(b.x - a.x, b.y - a.y))
                }
            };
            (w * 0.5).max(0.15)
        })
        .collect()
}

/// The ground a stroke covers, as convex polygons (page units from `at`), and its thinnest half
/// width. The highlighter has flat ends and bevelled turns, like a chisel tip; pens are round.
pub fn outline(s: &Stroke, at: Pos2, tol: f32) -> (Vec<Poly>, f32) {
    let half = half_widths(s);
    let pts: Vec<[f32; 3]> = s.points.iter().zip(&half).map(|(p, &h)| [p.x - at.x, p.y - at.y, h]).collect();
    let kept = simplify(&pts, tol);
    let p: Vec<[f32; 3]> = kept.iter().map(|&i| pts[i]).collect();
    let thinnest = p.iter().map(|q| q[2]).fold(f32::MAX, f32::min);
    let round = s.brush != Brush::Highlighter;
    let mut polys: Vec<Poly> = Vec::new();
    if p.len() == 1 {
        let [x, y, h] = p[0];
        if round {
            polys.push(disc(x, y, h, tol));
        } else {
            polys.push(vec![[x - h * 0.5, y - h], [x + h * 0.5, y - h], [x + h * 0.5, y + h], [x - h * 0.5, y + h]]);
        }
        return (polys, thinnest);
    }
    let dirs: Vec<[f32; 2]> = p
        .windows(2)
        .map(|w| {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let l = dx.hypot(dy).max(1e-6);
            [dx / l, dy / l]
        })
        .collect();
    for (i, d) in dirs.iter().enumerate() {
        let (a, b) = (p[i], p[i + 1]);
        let n = [-d[1], d[0]];
        polys.push(vec![
            [a[0] + n[0] * a[2], a[1] + n[1] * a[2]],
            [b[0] + n[0] * b[2], b[1] + n[1] * b[2]],
            [b[0] - n[0] * b[2], b[1] - n[1] * b[2]],
            [a[0] - n[0] * a[2], a[1] - n[1] * a[2]],
        ]);
    }
    // Turns: on the outer side of each corner the two pieces leave a thin wedge open, as deep as
    // the ink is wide; it is filled.
    for i in 1..p.len() - 1 {
        let (d0, d1) = (dirs[i - 1], dirs[i]);
        let dot = (d0[0] * d1[0] + d0[1] * d1[1]).clamp(-1.0, 1.0);
        let [x, y, h] = p[i];
        let opening = h * (2.0 * (1.0 - dot)).max(0.0).sqrt();
        if opening < tol * 0.1 {
            continue;
        }
        if round && dot < 0.7 {
            polys.push(disc(x, y, h, tol));
            continue;
        }
        let cross = d0[0] * d1[1] - d0[1] * d1[0];
        let side = if cross > 0.0 { -1.0 } else { 1.0 };
        let (n0, n1) = ([-d0[1] * side, d0[0] * side], [-d1[1] * side, d1[0] * side]);
        polys.push(vec![[x, y], [x + n0[0] * h, y + n0[1] * h], [x + n1[0] * h, y + n1[1] * h]]);
    }
    if round {
        let (a, b) = (p[0], p[p.len() - 1]);
        polys.push(disc(a[0], a[1], a[2], tol));
        polys.push(disc(b[0], b[1], b[2], tol));
    }
    // All the same way round, so filling them together (in a PDF) never leaves holes.
    for poly in &mut polys {
        let n = poly.len();
        let area: f32 = (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum();
        if area < 0.0 {
            poly.reverse();
        }
    }
    (polys, thinnest)
}

/// A round dot of radius `r`, its sides within `tol` of the circle.
fn disc(x: f32, y: f32, r: f32, tol: f32) -> Poly {
    let n = (std::f32::consts::PI / (1.0 - (tol / r).min(1.0)).acos().max(1e-3)).ceil().clamp(8.0, 64.0) as usize;
    (0..n)
        .map(|k| {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// Douglas–Peucker over position and width: the points that matter, within `tol`.
fn simplify(p: &[[f32; 3]], tol: f32) -> Vec<usize> {
    let n = p.len();
    if n <= 2 {
        // Two points at the same spot: one is enough.
        if n == 2 && (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]) < 1e-4 {
            return vec![0];
        }
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut todo = vec![(0usize, n - 1)];
    while let Some((a, b)) = todo.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (p[a], p[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let l2 = dx * dx + dy * dy;
        let (mut far, mut at) = (0.0f32, a);
        for (i, q) in p.iter().enumerate().take(b).skip(a + 1) {
            let t = if l2 > 1e-12 { (((q[0] - pa[0]) * dx + (q[1] - pa[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = (q[0] - pa[0] - dx * t).hypot(q[1] - pa[1] - dy * t).max((q[2] - (pa[2] + (pb[2] - pa[2]) * t)).abs());
            if d > far {
                far = d;
                at = i;
            }
        }
        if far > tol {
            keep[at] = true;
            todo.push((a, at));
            todo.push((at, b));
        }
    }
    let mut out: Vec<usize> = (0..n).filter(|&i| keep[i]).collect();
    // Points on top of each other make no side.
    out.dedup_by(|b, a| (p[*b][0] - p[*a][0]).hypot(p[*b][1] - p[*a][1]) < 1e-4);
    out
}

/// Where a horizontal line at `y` crosses a convex polygon.
fn cut(poly: &Poly, y: f32) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] - y) * (b[1] - y) > 0.0 {
            continue;
        }
        if (b[1] - a[1]).abs() < 1e-9 {
            lo = lo.min(a[0].min(b[0]));
            hi = hi.max(a[0].max(b[0]));
        } else {
            let x = a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// The union of the polygons, measured on rows `h` apart and joined into strips. A strip goes on
/// over many rows while its sides stay within `tol` of straight.
pub fn rows(polys: &[Poly], h: f32, tol: f32) -> Vec<Strip> {
    let ranges: Vec<(f32, f32)> = polys.iter().map(|p| p.iter().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[1]), b.max(q[1])))).collect();
    let (lo, hi) = ranges.iter().fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(r.0), b.max(r.1)));
    if !(lo <= hi) {
        return Vec::new();
    }
    let k0 = (lo / h).ceil() as i64;
    let k1 = (hi / h).floor() as i64;
    if k1 <= k0 {
        return Vec::new();
    }
    let mut spans: Vec<Vec<(f32, f32)>> = vec![Vec::new(); (k1 - k0 + 1) as usize];
    for (poly, &(a, b)) in polys.iter().zip(&ranges) {
        let ka = ((a / h).ceil() as i64).max(k0);
        let kb = ((b / h).floor() as i64).min(k1);
        for k in ka..=kb {
            if let Some(iv) = cut(poly, k as f32 * h) {
                spans[(k - k0) as usize].push(iv);
            }
        }
    }
    let mut strips: Vec<Strip> = Vec::new();
    let mut above: Vec<(f32, f32)> = Vec::new();
    // For each span of the row above: the strip ending there that can still be carried on, and
    // whether the ink starts at that row (nothing above it).
    let mut above_open: Vec<Option<usize>> = Vec::new();
    let mut above_new: Vec<bool> = Vec::new();
    let mut above_y = 0.0;
    for (r, row) in spans.iter_mut().enumerate() {
        merge(row, h * 0.05);
        let y = (k0 + r as i64) as f32 * h;
        let mut open: Vec<Option<usize>> = vec![None; row.len()];
        let mut new = vec![false; row.len()];
        // Spans of the two rows that overlap belong together; a group of exactly one above and
        // one below carries a strip on, any other mix is bridged by one strip across both.
        let (mut i, mut j) = (0, 0);
        while i < above.len() || j < row.len() {
            let (i0, j0) = (i, j);
            let (mut reach_above, mut reach_below) = (f32::MIN, f32::MIN);
            if j >= row.len() || (i < above.len() && above[i].0 <= row[j].0) {
                reach_above = above[i].1;
                i += 1;
            } else {
                reach_below = row[j].1;
                j += 1;
            }
            loop {
                if i < above.len() && above[i].0 <= reach_below {
                    reach_above = reach_above.max(above[i].1);
                    i += 1;
                } else if j < row.len() && row[j].0 <= reach_above {
                    reach_below = reach_below.max(row[j].1);
                    j += 1;
                } else {
                    break;
                }
            }
            // The ink starts or ends between the rows.
            if i == i0 {
                new[j0..j].fill(true);
                continue;
            }
            if j == j0 {
                for t in above_open[i0..i].iter().flatten() {
                    strips[*t].bottom = true;
                }
                continue;
            }
            let (al, ar) = (above[i0].0, above[i - 1].1.max(reach_above));
            let (bl, br) = (row[j0].0, row[j - 1].1.max(reach_below));
            let top = above_new[i0..i].iter().all(|&n| n);
            if i - i0 == 1 && j - j0 == 1 {
                if let Some(t) = above_open[i0] {
                    if goes_on(&strips[t], bl, br, y, tol) {
                        let s = &mut strips[t];
                        (s.y1, s.l1, s.r1) = (y, bl, br);
                        open[j0] = Some(t);
                        continue;
                    }
                }
                strips.push(Strip { y0: above_y, y1: y, l0: al, l1: bl, r0: ar, r1: br, top, bottom: false });
                open[j0] = Some(strips.len() - 1);
            } else {
                strips.push(Strip { y0: above_y, y1: y, l0: al, l1: bl, r0: ar, r1: br, top, bottom: false });
            }
        }
        above = std::mem::take(row);
        above_open = open;
        above_new = new;
        above_y = y;
    }
    for t in above_open.iter().flatten() {
        strips[*t].bottom = true;
    }
    strips
}

/// Sort the spans of a row and join those that overlap or almost touch.
fn merge(v: &mut Vec<(f32, f32)>, gap: f32) {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut n = 0;
    for i in 0..v.len() {
        if n > 0 && v[i].0 <= v[n - 1].1 + gap {
            v[n - 1].1 = v[n - 1].1.max(v[i].1);
        } else {
            v[n] = v[i];
            n += 1;
        }
    }
    v.truncate(n);
}

/// Can the strip reach down to the row at `y` (sides `l`, `r`) and stay straight within `tol`?
fn goes_on(s: &Strip, l: f32, r: f32, y: f32, tol: f32) -> bool {
    let (tall, step) = (s.y1 - s.y0, y - s.y1);
    if tall <= 0.0 || step <= 0.0 {
        return false;
    }
    let bend_l = ((l - s.l1) / step - (s.l1 - s.l0) / tall).abs();
    let bend_r = ((r - s.r1) / step - (s.r1 - s.r0) / tall).abs();
    bend_l.max(bend_r) * (tall + step) < tol
}

/// Paints strips (measured from `at`) in `color`, with a one-pixel soft edge outside the ink.
pub fn paint_strips(painter: &Painter, strips: &[Strip], at: Pos2, xf: &Xf, color: Color32) {
    if strips.is_empty() || color.a() == 0 {
        return;
    }
    let clip = painter.clip_rect().expand(2.0);
    let soft = 1.0 / painter.ctx().pixels_per_point();
    let clear = Color32::TRANSPARENT;
    let (ox, oy, k) = (xf.origin.x + at.x * xf.scale, xf.origin.y + at.y * xf.scale, xf.scale);
    let mut mesh = Mesh::default();
    for s in strips {
        let (ya, yb) = (oy + s.y0 * k, oy + s.y1 * k);
        if yb < clip.min.y || ya > clip.max.y {
            continue;
        }
        let (l0, l1, r0, r1) = (ox + s.l0 * k, ox + s.l1 * k, ox + s.r0 * k, ox + s.r1 * k);
        if l0.min(l1) > clip.max.x || r0.max(r1) < clip.min.x {
            continue;
        }
        let (tl, tr, br, bl) = (pos2(l0, ya), pos2(r0, ya), pos2(r1, yb), pos2(l1, yb));
        let v = mesh.vertices.len() as u32;
        for p in [tl, tr, br, bl] {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(v, v + 1, v + 2);
        mesh.add_triangle(v, v + 2, v + 3);
        let mut edge = |a: Pos2, b: Pos2, out: egui::Vec2| {
            let v = mesh.vertices.len() as u32;
            mesh.colored_vertex(a, color);
            mesh.colored_vertex(b, color);
            mesh.colored_vertex(b + out, clear);
            mesh.colored_vertex(a + out, clear);
            mesh.add_triangle(v, v + 1, v + 2);
            mesh.add_triangle(v, v + 2, v + 3);
        };
        for (a, b, left) in [(tl, bl, true), (tr, br, false)] {
            let d = b - a;
            let len = d.length();
            if len >= 1e-4 {
                edge(a, b, if left { vec2(-d.y, d.x) } else { vec2(d.y, -d.x) } * (soft / len));
            }
        }
        if s.top {
            edge(tl, tr, vec2(0.0, -soft));
        }
        if s.bottom {
            edge(bl, br, vec2(0.0, soft));
        }
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
}

// ---------------------------------------------------------------------------------------------
// Remembering the work.

/// Strips worked out recently, by what they were worked out from, with when each was last used.
#[derive(Default)]
struct Kept {
    map: HashMap<u64, (Arc<Vec<Strip>>, u64)>,
    tick: u64,
    strips: usize,
}

/// About 50 MB of strips at most.
const KEEP_STRIPS: usize = 2_000_000;

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
}

fn strips_for(key: Option<u64>, make: impl FnOnce() -> Vec<Strip>) -> Arc<Vec<Strip>> {
    let Some(key) = key else { return Arc::new(make()) };
    let hit = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.tick += 1;
        let tick = k.tick;
        k.map.get_mut(&key).map(|e| {
            e.1 = tick;
            e.0.clone()
        })
    });
    if let Some(s) = hit {
        return s;
    }
    let made = Arc::new(make());
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.strips += made.len() + 1;
        if k.strips > KEEP_STRIPS || k.map.len() > 50_000 {
            // Forget the half used least recently.
            let mut ticks: Vec<u64> = k.map.values().map(|e| e.1).collect();
            ticks.sort_unstable();
            let cut = ticks.get(ticks.len() / 2).copied().unwrap_or(0);
            k.map.retain(|_, e| e.1 > cut);
            k.strips = k.map.values().map(|e| e.0.len() + 1).sum();
        }
        let tick = k.tick;
        k.map.insert(key, (made.clone(), tick));
    });
    made
}

fn mix(h: &mut u64, v: u64) {
    *h = (*h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    *h ^= *h >> 29;
}

fn start_hash(px: f32) -> u64 {
    let mut h = 0x5EE_7412u64;
    mix(&mut h, px.to_bits() as u64);
    h
}

/// What the strips of a stroke depend on: its kind, colour, width, and its points measured from
/// `at` to 1/64 pt (so moving the ink around keeps the work).
fn fingerprint(h: &mut u64, s: &Stroke, at: Pos2) {
    mix(h, s.brush as u64);
    mix(h, u32::from_le_bytes(s.color) as u64);
    mix(h, s.width.to_bits() as u64);
    mix(h, s.points.len() as u64);
    for p in &s.points {
        let x = ((p.x - at.x) * 64.0).round() as i32 as u32 as u64;
        let y = ((p.y - at.y) * 64.0).round() as i32 as u32 as u64;
        mix(h, x | (y << 32));
        mix(h, (p.w * 4096.0).round() as i64 as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::InkPoint;

    fn inside(s: &Strip, x: f32, y: f32) -> bool {
        if y < s.y0 || y >= s.y1 {
            return false;
        }
        let t = (y - s.y0) / (s.y1 - s.y0);
        let (l, r) = (s.l0 + (s.l1 - s.l0) * t, s.r0 + (s.r1 - s.r0) * t);
        x >= l && x < r
    }

    fn in_poly(p: &Poly, x: f32, y: f32) -> bool {
        cut(p, y).is_some_and(|(a, b)| x >= a && x <= b)
    }

    fn stroke(brush: Brush, width: f32, pts: &[(f32, f32)]) -> Stroke {
        Stroke { brush, color: [255, 220, 0, 92], width, points: pts.iter().map(|&(x, y)| InkPoint { x, y, w: 1.0 }).collect() }
    }

    /// Strips never overlap, and they cover the ink (apart from a row's height at its very top
    /// and bottom).
    fn check(polys: &[Poly], strips: &[Strip], h: f32) {
        let (lo, hi) = polys.iter().flatten().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[1]), b.max(q[1])));
        let (left, right) = polys.iter().flatten().fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q[0]), b.max(q[0])));
        let (mut covered, mut missed) = (0, 0);
        let mut y = lo + 0.37 * h;
        while y < hi {
            let mut x = left + 0.013;
            while x < right {
                let n = strips.iter().filter(|s| inside(s, x, y)).count();
                assert!(n <= 1, "painted {n} times at {x},{y}");
                let ink = polys.iter().any(|p| in_poly(p, x, y));
                if ink {
                    covered += 1;
                    // Near an edge the rows may cut a corner; deep inside they must not.
                    let deep = [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5 - h), (0.0, 1.5 + h)].iter().all(|(dx, dy)| polys.iter().any(|p| in_poly(p, x + dx, y + dy)));
                    if deep && n == 0 {
                        missed += 1;
                    }
                } else {
                    let near = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0 - h), (0.0, 1.0 + h)].iter().any(|(dx, dy)| polys.iter().any(|p| in_poly(p, x + dx, y + dy)));
                    assert!(n == 0 || near, "painted outside the ink at {x},{y}");
                }
                x += 0.29;
            }
            y += h * 0.71;
        }
        assert!(covered > 100);
        assert_eq!(missed, 0, "{missed} spots inside the ink left out");
    }

    fn dist_to_line(pts: &[(f32, f32)], x: f32, y: f32) -> f32 {
        pts.windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l2 = (dx * dx + dy * dy).max(1e-9);
                let t = (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0);
                (x - a.0 - dx * t).hypot(y - a.1 - dy * t)
            })
            .fold(f32::MAX, f32::min)
    }

    /// Everything closer to the line than `share` of the half width is painted (no gaps at turns).
    fn covers_line(pts: &[(f32, f32)], half: f32, share: f32, strips: &[Strip], at: Pos2) {
        let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let mut y = y0 - half + 0.031;
        let mut checked = 0;
        while y < y1 + half {
            let mut x = x0 - half + 0.017;
            while x < x1 + half {
                if dist_to_line(pts, x, y) < half * share {
                    checked += 1;
                    assert!(strips.iter().any(|s| inside(s, x - at.x, y - at.y)), "gap at {x},{y}");
                }
                x += 0.23;
            }
            y += 0.19;
        }
        assert!(checked > 100);
    }

    #[test]
    fn turns_leave_no_gaps() {
        // Gentle bends (many small turns) and loops, highlighter and pen.
        let pts: Vec<(f32, f32)> = (0..500).map(|i| {
            let t = i as f32 / 499.0 * 9.0 * std::f32::consts::PI;
            (140.0 + t * 12.0 + 22.0 * t.cos(), 370.0 + 18.0 * t.sin())
        }).collect();
        for brush in [Brush::Highlighter, Brush::Felt] {
            let s = stroke(brush, 15.0, &pts);
            let at = pos2(pts[0].0, pts[0].1);
            let (polys, _) = outline(&s, at, 0.25);
            let strips = rows(&polys, 0.5, 0.25);
            // The highlighter's corners are bevelled, so only most of the width is checked there.
            covers_line(&pts, 7.5, if brush == Brush::Felt { 0.93 } else { 0.85 }, &strips, at);
        }
    }

    #[test]
    fn a_wave_that_runs_over_itself_is_painted_once() {
        // A highlighter scribbled back and forth along a line: every pass overlaps the last.
        let pts: Vec<(f32, f32)> = (0..400).map(|i| {
            let t = i as f32 * 0.05;
            (100.0 + t * 12.0 + (t * 2.6).sin() * 18.0, 200.0 + (t * 5.1).sin() * 6.0)
        }).collect();
        let s = stroke(Brush::Highlighter, 14.0, &pts);
        let at = pos2(pts[0].0, pts[0].1);
        let (polys, thin) = outline(&s, at, 0.1);
        assert!((thin - 7.0).abs() < 1e-3);
        let h = 0.5;
        let strips = rows(&polys, h, 0.1);
        check(&polys, &strips, h);
        // Far fewer strips than rows × passes: straight sides go on over many rows.
        assert!(strips.len() < 4000, "{} strips", strips.len());
    }

    #[test]
    fn a_loop_keeps_its_hole_and_pens_stay_round() {
        let pts: Vec<(f32, f32)> = (0..=120).map(|i| {
            let t = i as f32 / 120.0 * std::f32::consts::TAU * 1.2;
            (300.0 + 40.0 * t.cos(), 300.0 + 30.0 * t.sin())
        }).collect();
        let s = stroke(Brush::Felt, 6.0, &pts);
        let at = pos2(pts[0].0, pts[0].1);
        let (polys, _) = outline(&s, at, 0.05);
        let strips = rows(&polys, 0.4, 0.05);
        check(&polys, &strips, 0.4);
        // The middle of the loop stays empty.
        let (cx, cy) = (300.0 - at.x, 300.0 - at.y);
        assert!(!strips.iter().any(|s| inside(s, cx, cy)));
    }

    #[test]
    fn highlights_of_one_colour_that_touch_are_one_layer() {
        let a = stroke(Brush::Highlighter, 12.0, &[(10.0, 10.0), (200.0, 12.0)]);
        let b = stroke(Brush::Highlighter, 12.0, &[(150.0, 16.0), (300.0, 18.0)]);
        let mut c = stroke(Brush::Highlighter, 12.0, &[(150.0, 16.0), (300.0, 18.0)]);
        c.color = [120, 200, 255, 92];
        let far = stroke(Brush::Highlighter, 12.0, &[(10.0, 400.0), (200.0, 400.0)]);
        let all = [(&a, true), (&b, true), (&c, true), (&far, true)];
        let g = touching_groups(&all);
        assert_eq!(g, vec![vec![0, 1], vec![2], vec![3]]);
        // Together they're painted once where they overlap.
        let at = pos2(10.0, 10.0);
        let mut polys = outline(&a, at, 0.1).0;
        polys.extend(outline(&b, at, 0.1).0);
        let strips = rows(&polys, 0.5, 0.1);
        check(&polys, &strips, 0.5);
    }

    #[test]
    fn work_is_kept_while_ink_moves() {
        let a = stroke(Brush::Highlighter, 12.0, &[(10.0, 10.0), (50.0, 30.0), (90.0, 12.0)]);
        let mut b = a.clone();
        for p in &mut b.points {
            p.x += 33.3;
            p.y -= 7.9;
        }
        let key = |s: &Stroke| {
            let mut h = start_hash(2.0);
            fingerprint(&mut h, s, pos2(s.points[0].x, s.points[0].y));
            h
        };
        assert_eq!(key(&a), key(&b));
        b.points[1].y += 1.0;
        assert_ne!(key(&a), key(&b));
    }

    #[test]
    fn a_dot_and_a_straight_line() {
        let dot = stroke(Brush::Highlighter, 10.0, &[(5.0, 5.0)]);
        let (polys, _) = outline(&dot, pos2(5.0, 5.0), 0.1);
        assert_eq!(polys.len(), 1);
        let strips = rows(&polys, 0.5, 0.1);
        assert_eq!(strips.len(), 1, "{strips:?}");
        // Many points on a straight line: one strip.
        let line: Vec<(f32, f32)> = (0..300).map(|i| (i as f32, 50.0 + i as f32 * 0.5)).collect();
        let s = stroke(Brush::Highlighter, 10.0, &line);
        let (polys, _) = outline(&s, pos2(0.0, 50.0), 0.1);
        assert_eq!(polys.len(), 1);
        // A leaning rectangle: a strip above and below each of its side corners, one between.
        let strips = rows(&polys, 0.5, 0.1);
        assert!(strips.len() <= 5, "{strips:?}");
    }
}
