//! Scribble to erase: going back and forth with the pen over some writing, the way you would
//! scratch it out on paper, erases the writing (and the scribble).
//!
//! A stroke counts as a scribble over writing when
//! - it zig-zags: it turns back on itself at least four times along one direction, each time
//!   having gone a good part of the way across;
//! - other ink lies under it: most of that ink's points are inside the ground the scribble
//!   covers, many of them close to the scribble's own line, and the scribble runs across that ink
//!   (dots and other tiny marks only need to be under it). So a word circled twice (the loop runs
//!   round the ink, not over it), a word struck through once, shading inside a drawn circle (the
//!   shading stops at the circle) and new writing next to old writing are left alone.

use crate::model::{Brush, Stroke};
use egui::{Pos2, Vec2, pos2, vec2};

/// The fewest turns back for a zig-zag.
const MIN_TURNS: usize = 4;

/// The strokes in `strokes` that `s` scribbles out, or `None` when `s` is not a scribble over ink.
pub fn scratched_out(s: &Stroke, strokes: &[Stroke]) -> Option<Vec<usize>> {
    if s.brush == Brush::Highlighter || s.points.len() < 8 {
        return None;
    }
    let raw: Vec<Pos2> = s.points.iter().map(|p| pos2(p.x, p.y)).collect();
    let length: f32 = raw.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    if length < 30.0 {
        return None;
    }
    let pts = crate::shapes::resample(&raw, ((length / 1.5) as usize).clamp(16, 600));
    let (u, v) = axes(&pts);
    if turns(&pts, u) < MIN_TURNS && turns(&pts, v) < MIN_TURNS {
        return None;
    }
    let hull = convex_hull(&pts);
    let reach = 3.5 + s.width;
    let (lo, hi) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let area = egui::Rect::from_min_max(lo, hi).expand(reach);
    let mut out = Vec::new();
    for (i, other) in strokes.iter().enumerate() {
        if other.points.is_empty() || !area.intersects(other.bounds()) {
            continue;
        }
        let n = other.points.len() as f32;
        let mut inside = 0.0;
        let mut near = 0.0;
        for p in &other.points {
            let q = pos2(p.x, p.y);
            if in_hull(&hull, q) {
                inside += 1.0;
            }
            if distance_to_line(&pts, q) <= reach + other.width * 0.5 {
                near += 1.0;
            }
        }
        if inside / n < 0.6 || near / n < 0.35 {
            continue;
        }
        let b = other.bounds();
        let tiny = b.width().max(b.height()) < 4.0 + other.width;
        if tiny || crossings(&pts, other) >= 2 {
            out.push(i);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The main direction of the points and the one across it.
fn axes(pts: &[Pos2]) -> (Vec2, Vec2) {
    let n = pts.len() as f32;
    let c = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n;
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for p in pts {
        let d = p.to_vec2() - c;
        xx += d.x * d.x;
        yy += d.y * d.y;
        xy += d.x * d.y;
    }
    let a = 0.5 * (2.0 * xy).atan2(xx - yy);
    let u = vec2(a.cos(), a.sin());
    (u, vec2(-u.y, u.x))
}

/// How many times the line turns back along `dir`, counting only turns after going at least a
/// third of the way across (and 2.5 pt).
fn turns(pts: &[Pos2], dir: Vec2) -> usize {
    let xs: Vec<f32> = pts.iter().map(|p| p.to_vec2().dot(dir)).collect();
    let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let need = ((hi - lo) / 3.0).max(2.5);
    let mut count = 0;
    let mut going = 0i8;
    let mut extreme = xs[0];
    for &x in &xs[1..] {
        match going {
            0 => {
                if (x - extreme).abs() >= need {
                    going = if x > extreme { 1 } else { -1 };
                    extreme = x;
                }
            }
            1 => {
                if x > extreme {
                    extreme = x;
                } else if extreme - x >= need {
                    count += 1;
                    going = -1;
                    extreme = x;
                }
            }
            _ => {
                if x < extreme {
                    extreme = x;
                } else if x - extreme >= need {
                    count += 1;
                    going = 1;
                    extreme = x;
                }
            }
        }
    }
    count
}

fn distance_to_line(pts: &[Pos2], q: Pos2) -> f32 {
    pts.windows(2)
        .map(|w| {
            let ab = w[1] - w[0];
            let t = if ab.length_sq() > 1e-9 { ((q - w[0]).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (q - (w[0] + ab * t)).length()
        })
        .fold(f32::MAX, f32::min)
}

/// Andrew's monotone chain, anticlockwise (in y-up terms).
fn convex_hull(pts: &[Pos2]) -> Vec<Pos2> {
    let mut p: Vec<Pos2> = pts.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: Pos2, a: Pos2, b: Pos2| (a - o).x * (b - o).y - (a - o).y * (b - o).x;
    let mut hull: Vec<Pos2> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &Pos2>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in iter {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0 {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    hull
}

fn in_hull(hull: &[Pos2], q: Pos2) -> bool {
    let n = hull.len();
    n >= 3
        && (0..n).all(|i| {
            let (a, b) = (hull[i], hull[(i + 1) % n]);
            (b - a).x * (q - a).y - (b - a).y * (q - a).x >= 0.0
        })
}

/// How many times the line `pts` crosses the stroke `s` (counting at most 8).
fn crossings(pts: &[Pos2], s: &Stroke) -> usize {
    let other: Vec<Pos2> = s.points.iter().map(|p| pos2(p.x, p.y)).collect();
    let side = |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    let mut count = 0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (lo, hi) = (a.min(b), a.max(b));
        for v in other.windows(2) {
            let (c, d) = (v[0], v[1]);
            if c.x.max(d.x) < lo.x || c.x.min(d.x) > hi.x || c.y.max(d.y) < lo.y || c.y.min(d.y) > hi.y {
                continue;
            }
            let (s1, s2) = (side(a, b, c), side(a, b, d));
            let (s3, s4) = (side(c, d, a), side(c, d, b));
            if (s1 > 0.0) != (s2 > 0.0) && (s3 > 0.0) != (s4 > 0.0) {
                count += 1;
                if count >= 8 {
                    return count;
                }
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::InkPoint;

    fn ink(pts: &[Pos2]) -> Stroke {
        Stroke { brush: Brush::Felt, color: [20, 20, 20, 255], width: 2.0, points: pts.iter().map(|p| InkPoint { x: p.x, y: p.y, w: 1.0 }).collect() }
    }

    /// A handwritten-looking word: letters as small loops, `x` to `x + 12 * letters`.
    fn word(x: f32, y: f32, letters: usize) -> Vec<Stroke> {
        (0..letters)
            .map(|k| {
                let cx = x + 6.0 + k as f32 * 12.0;
                ink(&(0..=24).map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    pos2(cx + 4.5 * t.cos(), y + 5.0 * t.sin())
                }).collect::<Vec<_>>())
            })
            .collect()
    }

    fn zigzag(from: Pos2, w: f32, h: f32, passes: usize) -> Stroke {
        let mut pts = Vec::new();
        for k in 0..=passes {
            let x = if k % 2 == 0 { from.x } else { from.x + w };
            let y = from.y + h * k as f32 / passes as f32;
            pts.push(pos2(x, y));
        }
        let mut dense = Vec::new();
        for w in pts.windows(2) {
            for i in 0..20 {
                dense.push(w[0].lerp(w[1], i as f32 / 20.0));
            }
        }
        dense.push(*pts.last().unwrap());
        ink(&dense)
    }

    #[test]
    fn scribbling_over_a_word_erases_it() {
        let mut page = word(100.0, 100.0, 5);
        page.extend(word(100.0, 140.0, 4)); // the next line stays
        let s = zigzag(pos2(98.0, 93.0), 64.0, 14.0, 7);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1, 2, 3, 4]));
        // A zig-zag going up and down while moving along (\/\/\/) works too.
        let mut pts = Vec::new();
        for k in 0..=12 {
            pts.push(pos2(98.0 + k as f32 * 5.4, if k % 2 == 0 { 92.0 } else { 108.0 }));
        }
        let mut dense = Vec::new();
        for w in pts.windows(2) {
            for i in 0..12 {
                dense.push(w[0].lerp(w[1], i as f32 / 12.0));
            }
        }
        assert_eq!(scratched_out(&ink(&dense), &page), Some(vec![0, 1, 2, 3, 4]));
    }

    #[test]
    fn circling_striking_and_writing_are_left_alone() {
        let page = word(100.0, 100.0, 5);
        // Circled twice.
        let ring: Vec<Pos2> = (0..=200).map(|i| {
            let t = i as f32 / 200.0 * std::f32::consts::TAU * 2.1;
            pos2(130.0 + 42.0 * t.cos(), 100.0 + 16.0 * t.sin())
        }).collect();
        assert_eq!(scratched_out(&ink(&ring), &page), None);
        // Struck through once.
        let line: Vec<Pos2> = (0..=60).map(|i| pos2(96.0 + i as f32, 100.0)).collect();
        assert_eq!(scratched_out(&ink(&line), &page), None);
        // "mmmm" written next to the word.
        let m: Vec<Pos2> = (0..=160).map(|i| {
            let t = i as f32 / 160.0;
            pos2(180.0 + t * 40.0, 104.0 - ((t * 8.0 * std::f32::consts::PI).sin()).abs() * 9.0)
        }).collect();
        assert_eq!(scratched_out(&ink(&m), &page), None);
        // A scribble on an empty part of the page.
        assert_eq!(scratched_out(&zigzag(pos2(300.0, 300.0), 60.0, 14.0, 7), &page), None);
        // The highlighter never scribbles out.
        let mut hl = zigzag(pos2(98.0, 93.0), 64.0, 14.0, 7);
        hl.brush = Brush::Highlighter;
        assert_eq!(scratched_out(&hl, &page), None);
    }

    #[test]
    fn tight_circling_and_shading_inside_a_shape_are_left_alone() {
        // A short word circled twice, closely.
        let page = word(100.0, 100.0, 3);
        let ring: Vec<Pos2> = (0..=200).map(|i| {
            let t = i as f32 / 200.0 * std::f32::consts::TAU * 2.1;
            pos2(118.0 + 22.0 * t.cos(), 100.0 + 9.5 * t.sin())
        }).collect();
        assert_eq!(scratched_out(&ink(&ring), &page), None);
        // A circle, shaded inside up to its edge.
        let circle = ink(&(0..=72).map(|i| {
            let t = i as f32 / 72.0 * std::f32::consts::TAU;
            pos2(200.0 + 30.0 * t.cos(), 200.0 + 30.0 * t.sin())
        }).collect::<Vec<_>>());
        let mut shade = Vec::new();
        for k in 0..=12 {
            let y = 176.0 + k as f32 * 4.0;
            let half = (30.0f32 * 30.0 - (y - 200.0) * (y - 200.0)).max(0.0).sqrt() * 0.96;
            shade.push(pos2(if k % 2 == 0 { 200.0 - half } else { 200.0 + half }, y));
        }
        let mut dense = Vec::new();
        for w in shade.windows(2) {
            for i in 0..16 {
                dense.push(w[0].lerp(w[1], i as f32 / 16.0));
            }
        }
        assert_eq!(scratched_out(&ink(&dense), &[circle.clone()]), None);
        // Scribbling over the whole circle does erase it.
        let s = zigzag(pos2(164.0, 166.0), 72.0, 68.0, 14);
        assert_eq!(scratched_out(&s, &[circle]), Some(vec![0]));
    }

    #[test]
    fn dots_under_the_scribble_go_too() {
        let mut page = word(100.0, 100.0, 3);
        page.push(ink(&[pos2(112.0, 92.0)])); // the dot of an i
        let s = zigzag(pos2(98.0, 89.0), 40.0, 18.0, 9);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1, 2, 3]));
    }

    #[test]
    fn a_scribble_over_part_of_a_line_erases_only_that_part() {
        let page = word(100.0, 100.0, 8); // letters at x = 106, 118, …, 190
        // Over the first three letters (the third ends at x = 134.5), stopping before the fourth.
        let s = zigzag(pos2(98.0, 93.0), 36.0, 14.0, 7);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1, 2]));
    }
}
