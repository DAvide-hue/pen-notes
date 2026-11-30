//! Scribble to erase: going back and forth with the pen over some writing, the way you would
//! scratch it out on paper, erases the writing (and the scribble).
//!
//! A stroke counts as a scribble over writing when
//! - it zig-zags: it turns back on itself at least four times along one direction, each time
//!   having gone a good part of the way across (its "passes" are the runs between the turns);
//! - other ink lies under it: most of that ink is inside the ground the scribble covers, much of
//!   it close to the scribble's own line, at least two passes go over it, and the scribble runs
//!   across that ink (dots and other tiny marks only need to be under it). So a word circled
//!   twice (the loop runs round the ink, not over it), a word struck through once, shading inside
//!   a drawn circle (the shading stops at the circle), a wave drawn through points or across an
//!   axis (it passes each bit of them once) and new writing next to old writing are left alone.
//!
//! Straight strokes (fraction bars, minus and equals signs, a 1) are easy to miss: going back and
//! forth along one, the passes run beside it rather than across it. Such a stroke goes when it's
//! well inside the scribble, closely covered, with passes on both sides of it. And a level line
//! that only the scribble's turns reach is never taken: an "m" written just over a fraction bar
//! with its feet through it, or a numerator scratched out down to its bar, leaves the bar.
//!
//! Ink only the turns reach (the first letter of a scratched-out word) goes along with the rest,
//! but a scribble that reaches nothing else isn't one: it's writing.

use crate::model::{Brush, Stroke};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The fewest turns back for a zig-zag.
const MIN_TURNS: usize = 4;

/// The strokes in `strokes` that `s` scribbles out (in order), or `None` when `s` is not a
/// scribble over ink.
pub fn scratched_out(s: &Stroke, strokes: &[Stroke]) -> Option<Vec<usize>> {
    if s.brush == Brush::Highlighter || s.points.len() < 8 {
        return None;
    }
    let raw: Vec<Pos2> = s.points.iter().map(|p| pos2(p.x, p.y)).collect();
    let length = length(&raw);
    if length < 30.0 {
        return None;
    }
    let pts = crate::shapes::resample(&raw, ((length / 1.5) as usize).clamp(16, 600));
    let (u, v) = axes(&pts);
    let (turns_u, turns_v) = (turn_points(&pts, u), turn_points(&pts, v));
    if turns_u.len() < MIN_TURNS && turns_v.len() < MIN_TURNS {
        return None;
    }
    // `swing`: the way the pen goes back and forth; `drift`: the way the scribble moves along.
    let (swing, drift, turns) = if turns_v.len() > turns_u.len() { (v, u, turns_v) } else { (u, v, turns_u) };
    // Which pass (the run between two turns) each piece of the line is in.
    let pass_of: Vec<usize> = (0..pts.len() - 1).map(|i| turns.partition_point(|&t| t <= i)).collect();
    let passes = turns.len() + 1;
    let (s_lo, s_hi) = extent(&pts, swing);
    let (d_lo, d_hi) = extent(&pts, drift);
    // The ends of the swing, where the turns are.
    let band = 0.25 * (s_hi - s_lo);
    // Going round and round (a word circled twice) rather than moving along.
    let wander: f32 = pts.windows(2).map(|w| (w[1] - w[0]).dot(drift).abs()).sum();
    let circling = wander > 2.0 * (d_hi - d_lo).max(1.0);
    let hull = convex_hull(&pts);
    let reach = 3.5 + s.width;
    let (lo, hi) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let area = Rect::from_min_max(lo, hi).expand(reach);
    let (mut core, mut edge) = (Vec::new(), Vec::new());
    for (i, other) in strokes.iter().enumerate() {
        if other.points.is_empty() || !area.intersects(other.bounds()) {
            continue;
        }
        // Evenly spread points, so a long stroke drawn with the ruler (two points) or slowly
        // (many) counts by its length.
        let q = spread(&other.points.iter().map(|p| pos2(p.x, p.y)).collect::<Vec<_>>());
        let n = q.len() as f32;
        let close = reach + other.width * 0.5;
        let (mut inside, mut near, mut low, mut high) = (0.0, 0.0, 0.0, 0.0);
        let mut over = vec![false; passes];
        for &p in &q {
            if in_hull(&hull, p) {
                inside += 1.0;
            }
            let mut best = f32::MAX;
            for (k, w) in pts.windows(2).enumerate() {
                let d = distance_to_segment(w[0], w[1], p);
                if d <= close {
                    over[pass_of[k]] = true;
                }
                best = best.min(d);
            }
            if best <= close {
                near += 1.0;
            }
            let t = p.to_vec2().dot(swing);
            if t < s_lo + band {
                low += 1.0;
            }
            if t > s_hi - band {
                high += 1.0;
            }
        }
        // Gone over more than once: a wave drawn through a point passes it once.
        if over.iter().filter(|&&o| o).count() < 2 {
            continue;
        }
        let (inside, near) = (inside / n, near / n);
        let at_turns = low / n >= 0.7 || high / n >= 0.7;
        let b = other.bounds();
        let taken = if b.width().max(b.height()) < 4.0 + other.width {
            // A dot.
            inside >= 0.6 && near >= 0.35
        } else if let Some(dir) = straight(&q, other.width) {
            if dir.dot(swing).abs() >= 0.82 {
                // The passes run along it (back and forth over a fraction bar): passes on both
                // sides of it, and the scribble moving across it rather than circling it.
                let at = q.iter().map(|p| p.to_vec2().dot(drift)).sum::<f32>() / n;
                let margin = (0.1 * (d_hi - d_lo)).max(3.0);
                let between = at > d_lo + margin && at < d_hi - margin;
                inside >= 0.75 && near >= 0.75 && between && (!circling || crossings(&pts, &q) >= 1)
            } else if at_turns && dir.x.abs() >= 0.87 {
                // A level line only the turns reach: the bar under a numerator.
                false
            } else {
                // The passes cross it: closely, so a wave across an axis leaves the axis.
                inside >= 0.75 && near >= 0.75 && crossings(&pts, &q) >= 1
            }
        } else {
            inside >= 0.6 && near >= 0.35 && crossings(&pts, &q) >= 2
        };
        if taken {
            if at_turns { edge.push(i) } else { core.push(i) }
        }
    }
    if core.is_empty() {
        return None;
    }
    core.extend(edge);
    core.sort_unstable();
    Some(core)
}

fn length(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

/// The points again, evenly spread along the line, about 1.5 pt apart.
fn spread(pts: &[Pos2]) -> Vec<Pos2> {
    let n = ((length(pts) / 1.5).ceil() as usize + 1).clamp(2, 400);
    crate::shapes::resample(pts, n)
}

/// Lowest and highest of the points along `dir`.
fn extent(pts: &[Pos2], dir: Vec2) -> (f32, f32) {
    pts.iter().map(|p| p.to_vec2().dot(dir)).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

/// The direction of a straight stroke (a fraction bar, a minus sign, a 1), or None.
fn straight(pts: &[Pos2], width: f32) -> Option<Vec2> {
    if pts.len() < 2 {
        return None;
    }
    let (along, across) = axes(pts);
    let (a0, a1) = extent(pts, along);
    let (c0, c1) = extent(pts, across);
    let long = a1 - a0;
    (long >= 4.0 + width && c1 - c0 <= 1.5 + 0.5 * width + 0.12 * long).then_some(along)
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

/// Where the line turns back along `dir` (the turning points), counting only turns after going
/// at least a third of the way across (and 2.5 pt).
fn turn_points(pts: &[Pos2], dir: Vec2) -> Vec<usize> {
    let xs: Vec<f32> = pts.iter().map(|p| p.to_vec2().dot(dir)).collect();
    let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let need = ((hi - lo) / 3.0).max(2.5);
    let mut out = Vec::new();
    let mut going = 0i8;
    let mut extreme = 0;
    for (i, &x) in xs.iter().enumerate().skip(1) {
        let e = xs[extreme];
        match going {
            0 => {
                if (x - e).abs() >= need {
                    going = if x > e { 1 } else { -1 };
                    extreme = i;
                }
            }
            1 => {
                if x > e {
                    extreme = i;
                } else if e - x >= need {
                    out.push(extreme);
                    going = -1;
                    extreme = i;
                }
            }
            _ => {
                if x < e {
                    extreme = i;
                } else if x - e >= need {
                    out.push(extreme);
                    going = 1;
                    extreme = i;
                }
            }
        }
    }
    out
}

fn distance_to_segment(a: Pos2, b: Pos2, q: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 1e-9 { ((q - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (q - (a + ab * t)).length()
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

/// How many times the line `pts` crosses the line `other` (counting at most 8).
fn crossings(pts: &[Pos2], other: &[Pos2]) -> usize {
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

    /// A straight stroke from `a` to `b`.
    fn line(a: Pos2, b: Pos2) -> Stroke {
        ink(&(0..=20).map(|i| a.lerp(b, i as f32 / 20.0)).collect::<Vec<_>>())
    }

    /// A stroke through `corners`, with a point every half point.
    fn through(corners: &[Pos2]) -> Stroke {
        let mut pts = Vec::new();
        for w in corners.windows(2) {
            let steps = ((w[1] - w[0]).length() * 2.0).ceil().max(1.0) as usize;
            for i in 0..steps {
                pts.push(w[0].lerp(w[1], i as f32 / steps as f32));
            }
        }
        pts.push(*corners.last().unwrap());
        ink(&pts)
    }

    /// Up and down while moving right (\/\/\/), `passes` strokes over `w` by `h`.
    fn updown(from: Pos2, w: f32, h: f32, passes: usize) -> Stroke {
        let corners: Vec<Pos2> =
            (0..=passes).map(|k| pos2(from.x + w * k as f32 / passes as f32, if k % 2 == 0 { from.y } else { from.y + h })).collect();
        through(&corners)
    }

    /// 12 over 34: two letters, the bar, two letters.
    fn fraction() -> Vec<Stroke> {
        let mut page = word(100.0, 100.0, 2); // x 101.5..122.5, y 95..105
        page.push(line(pos2(98.0, 112.0), pos2(127.0, 112.0)));
        page.extend(word(100.0, 124.0, 2)); // y 119..129
        page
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

    #[test]
    fn scribbling_out_a_fraction_takes_its_bar_too() {
        let page = fraction();
        // Back and forth across it, working down: the passes run along the bar, never crossing it.
        let s = zigzag(pos2(94.0, 92.0), 37.0, 40.0, 10);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1, 2, 3, 4]));
        // Up and down, working along: the passes cross the bar.
        let s = updown(pos2(95.0, 89.0), 34.0, 45.0, 10);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1, 2, 3, 4]));
    }

    #[test]
    fn scribbling_out_a_numerator_leaves_the_bar() {
        let page = fraction();
        // Up and down over the numerator, the turns going through the bar.
        let s = updown(pos2(95.0, 92.0), 32.4, 22.0, 9);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1]));
        // Back and forth over it, the last pass dipping through the bar.
        let s = zigzag(pos2(94.0, 92.0), 37.0, 22.0, 5);
        assert_eq!(scratched_out(&s, &page), Some(vec![0, 1]));
    }

    #[test]
    fn scribbling_out_an_equation_takes_its_signs_too() {
        // x − 1 = 0
        let mut page = word(100.0, 100.0, 1); // x 101.5..110.5
        page.push(line(pos2(115.0, 100.0), pos2(123.0, 100.0)));
        page.push(line(pos2(128.0, 95.0), pos2(128.0, 105.0)));
        page.push(line(pos2(133.0, 98.0), pos2(141.0, 98.0)));
        page.push(line(pos2(133.0, 102.0), pos2(141.0, 102.0)));
        page.extend(word(142.0, 100.0, 1)); // x 143.5..152.5
        let all = Some(vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(scratched_out(&zigzag(pos2(97.0, 91.0), 60.0, 18.0, 9), &page), all);
        assert_eq!(scratched_out(&updown(pos2(97.0, 91.0), 60.0, 18.0, 16), &page), all);
    }

    #[test]
    fn an_m_written_on_a_fraction_bar_leaves_the_bar() {
        // An "m" whose feet go through the bar under it (it zig-zags: down, up, down, up, down).
        let m = through(&[
            pos2(101.0, 113.0),
            pos2(101.0, 122.0),
            pos2(101.0, 115.0),
            pos2(104.0, 112.5),
            pos2(107.0, 115.0),
            pos2(107.0, 122.0),
            pos2(107.0, 115.0),
            pos2(110.0, 112.5),
            pos2(113.0, 115.0),
            pos2(113.0, 122.0),
        ]);
        assert_eq!(scratched_out(&m, &[line(pos2(99.5, 120.0), pos2(114.5, 120.0))]), None);
        // A minus sign it covers end to end.
        assert_eq!(scratched_out(&m, &[line(pos2(102.0, 120.0), pos2(112.0, 120.0))]), None);
        // The bar over it, its arches reaching up through the bar.
        assert_eq!(scratched_out(&m, &[line(pos2(99.5, 113.5), pos2(114.5, 113.5))]), None);
    }

    #[test]
    fn a_wave_through_points_and_across_an_axis_leaves_them() {
        // An axis with ticks, and points on it where the wave will cross it.
        let mut page = vec![line(pos2(40.0, 200.0), pos2(300.0, 200.0))];
        for x in [100.0, 140.0, 180.0, 220.0] {
            page.push(line(pos2(x, 196.0), pos2(x, 204.0)));
            page.push(ink(&[pos2(x, 200.0)]));
        }
        let wave: Vec<Pos2> = (0..=400)
            .map(|i| {
                let x = 60.0 + i as f32 * 0.5;
                pos2(x, 200.0 - 30.0 * ((x - 60.0) / 80.0 * std::f32::consts::TAU).sin())
            })
            .collect();
        assert_eq!(scratched_out(&ink(&wave), &page), None);
        // Over a narrow drawing of the axis alone (a step of a graph), a dense zig-zag still
        // scribbles it out.
        let short = vec![line(pos2(100.0, 200.0), pos2(130.0, 200.0))];
        assert_eq!(scratched_out(&updown(pos2(96.0, 190.0), 38.0, 20.0, 12), &short), Some(vec![0]));
    }
}
