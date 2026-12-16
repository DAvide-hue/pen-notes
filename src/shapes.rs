//! Hold to snap: draw a rough shape, keep the pen still at the end, and it becomes a clean one —
//! a straight line, a circle or ellipse, a triangle, a rectangle, a polygon, or a path of straight
//! segments. Keeping the pen down after that pulls the shape into another size or form ([`Pull`]).

use egui::{Pos2, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Line,
    Path,
    Circle,
    Ellipse,
    Triangle,
    Rectangle,
    Square,
    Polygon,
}

impl ShapeKind {
    pub fn name(self) -> &'static str {
        match self {
            ShapeKind::Line => "Line",
            ShapeKind::Path => "Straight lines",
            ShapeKind::Circle => "Circle",
            ShapeKind::Ellipse => "Ellipse",
            ShapeKind::Triangle => "Triangle",
            ShapeKind::Rectangle => "Rectangle",
            ShapeKind::Square => "Square",
            ShapeKind::Polygon => "Polygon",
        }
    }
}

/// How far (in degrees) a line or a rectangle may lean and still be made exactly level.
const LEVEL_SNAP_DEG: f32 = 7.0;

fn length(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

/// `n` points evenly spaced along the path.
pub fn resample(pts: &[Pos2], n: usize) -> Vec<Pos2> {
    if pts.len() < 2 || n < 2 {
        return pts.to_vec();
    }
    let total = length(pts);
    if total <= 0.0 {
        return vec![pts[0]; n];
    }
    let step = total / (n - 1) as f32;
    let mut out = vec![pts[0]];
    let mut acc = 0.0;
    let mut i = 1;
    let mut prev = pts[0];
    while out.len() < n - 1 && i < pts.len() {
        let seg = (pts[i] - prev).length();
        if acc + seg >= step && seg > 0.0 {
            let t = (step - acc) / seg;
            let q = prev + (pts[i] - prev) * t;
            out.push(q);
            prev = q;
            acc = 0.0;
        } else {
            acc += seg;
            prev = pts[i];
            i += 1;
        }
    }
    while out.len() < n {
        out.push(*pts.last().unwrap());
    }
    out
}

fn dist_to_seg(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 < 1e-9 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// Mean distance from the points to the polygon's sides.
fn mean_dist_to_polygon(pts: &[Pos2], poly: &[Pos2], closed: bool) -> f32 {
    let n = poly.len();
    let segs = if closed { n } else { n - 1 };
    pts.iter()
        .map(|p| (0..segs).map(|i| dist_to_seg(*p, poly[i], poly[(i + 1) % n])).fold(f32::INFINITY, f32::min))
        .sum::<f32>()
        / pts.len() as f32
}

/// How much the path turns (radians, signed) around each of its points, summed over the `w`
/// points on either side: a corner, even a rounded one, turns a lot within a short stretch.
fn windowed_turns(p: &[Pos2], closed: bool, w: usize) -> Vec<f32> {
    let n = p.len();
    let turn = |i: usize| -> f32 {
        if !closed && (i == 0 || i + 1 >= n) {
            return 0.0;
        }
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (d1, d2) = (b - a, c - b);
        if d1.length() < 1e-4 || d2.length() < 1e-4 {
            return 0.0;
        }
        d1.x.mul_add(d2.y, -d1.y * d2.x).atan2(d1.dot(d2))
    };
    let t: Vec<f32> = (0..n).map(turn).collect();
    (0..n)
        .map(|i| {
            let mut s = 0.0;
            for k in 0..=2 * w {
                let j = i as isize + k as isize - w as isize;
                let j = if closed {
                    j.rem_euclid(n as isize) as usize
                } else if j < 0 || j >= n as isize {
                    continue;
                } else {
                    j as usize
                };
                s += t[j];
            }
            s
        })
        .collect()
}

/// The corners: points where the path turns more than `min_turn` (radians) within the window,
/// the sharpest first, at least `gap` points apart. In order along the path.
fn find_corners(turns: &[f32], closed: bool, min_turn: f32, gap: usize) -> Vec<usize> {
    let n = turns.len();
    let mut order: Vec<usize> = (0..n).filter(|&i| turns[i].abs() >= min_turn).collect();
    order.sort_by(|&a, &b| turns[b].abs().total_cmp(&turns[a].abs()));
    let mut picked: Vec<usize> = Vec::new();
    for i in order {
        let far = picked.iter().all(|&j| {
            let d = i.abs_diff(j);
            (if closed { d.min(n - d) } else { d }) >= gap
        });
        if far {
            picked.push(i);
        }
    }
    picked.sort_unstable();
    picked
}

/// The straight line through points (a point on it and its direction), and how far the points
/// stray from it at most.
fn fit_line(pts: &[Pos2]) -> (Pos2, Vec2, f32) {
    let n = pts.len().max(1) as f32;
    let c = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        let d = p.to_vec2() - c;
        sxx += d.x * d.x;
        syy += d.y * d.y;
        sxy += d.x * d.y;
    }
    let a = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let u = vec2(a.cos(), a.sin());
    let nrm = vec2(-u.y, u.x);
    let dev = pts.iter().map(|p| (p.to_vec2() - c).dot(nrm).abs()).fold(0.0, f32::max);
    (c.to_pos2(), u, dev)
}

/// Where two lines cross (None when they're about parallel).
fn intersect(p: Pos2, u: Vec2, q: Pos2, v: Vec2) -> Option<Pos2> {
    let den = u.x * v.y - u.y * v.x;
    if den.abs() < 0.17 {
        return None;
    }
    let d = q - p;
    let t = (d.x * v.y - d.y * v.x) / den;
    Some(p + u * t)
}

/// The points of each straight stretch between corners (a little away from the corners, which
/// may be rounded).
fn sides(p: &[Pos2], corners: &[usize], closed: bool) -> Vec<Vec<Pos2>> {
    let n = p.len();
    let mut bounds: Vec<(usize, usize)> = Vec::new();
    if closed {
        for k in 0..corners.len() {
            let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
            let b = if b <= a { b + n } else { b };
            bounds.push((a, b));
        }
    } else {
        let mut stops = vec![0];
        stops.extend(corners);
        stops.push(n - 1);
        for w in stops.windows(2) {
            bounds.push((w[0], w[1]));
        }
    }
    bounds
        .into_iter()
        .map(|(a, b)| {
            let len = b - a;
            let trim = (len / 5).min(3);
            let (from, to) = (a + trim, b - trim);
            (from..=to.max(from)).map(|i| p[i % n]).collect()
        })
        .collect()
}

/// A closed stroke: the part that goes round once, from where it starts to where it comes back
/// closest to its start (a gap or a tail past the start is left out). None if it doesn't close.
fn closed_loop(p: &[Pos2], diag: f32) -> Option<Vec<Pos2>> {
    let n = p.len();
    let mut best = (f32::INFINITY, 0, n - 1);
    for i in 0..n / 6 {
        for j in (n * 3 / 5..n).rev() {
            let d = (p[i] - p[j]).length();
            if d < best.0 {
                best = (d, i, j);
            }
        }
    }
    let (d, i, j) = best;
    if d > 0.3 * diag {
        return None;
    }
    let part = &p[i..=j];
    if length(part) < 0.6 * length(p) {
        return None;
    }
    let mut ring = part.to_vec();
    ring.push(part[0]);
    Some(ring)
}

/// The little hooks where the pen landed and lifted, cut off: a sharp turn very near either end.
fn without_hooks(p: &[Pos2]) -> Vec<Pos2> {
    let n = p.len();
    let turns = windowed_turns(p, false, 2);
    // Within 10 points or a tenth of the stroke of either end (the points are evenly spaced).
    let total = length(p).max(1e-3);
    let edge = ((n as f32 * (10.0 / total).min(0.1)).ceil() as usize).clamp(2, n / 2);
    let mut from = 0;
    let mut to = n - 1;
    for i in (1..edge).rev() {
        if turns[i].abs() > 0.6 {
            from = i;
            break;
        }
    }
    for i in n - edge..n - 1 {
        if turns[i].abs() > 0.6 {
            to = i;
            break;
        }
    }
    p[from..=to].to_vec()
}

/// The centre, axes (unit vectors) and half-lengths of the ellipse that fits the points best.
fn fit_ellipse(pts: &[Pos2]) -> (Pos2, Vec2, f32, f32) {
    let n = pts.len() as f32;
    let c = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        let d = p.to_vec2() - c;
        sxx += d.x * d.x;
        syy += d.y * d.y;
        sxy += d.x * d.y;
    }
    let (sxx, syy, sxy) = (sxx / n, syy / n, sxy / n);
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let u = vec2(angle.cos(), angle.sin());
    let v = vec2(-u.y, u.x);
    // Half-lengths from how far the points reach along each axis (robust to uneven drawing speed).
    let mut au = 0.0f32;
    let mut av = 0.0f32;
    for p in pts {
        let d = p.to_vec2() - c;
        au += d.dot(u).abs();
        av += d.dot(v).abs();
    }
    // For an ellipse, the mean of |cos| over the turn is 2/π.
    let a = au / n * std::f32::consts::FRAC_PI_2;
    let b = av / n * std::f32::consts::FRAC_PI_2;
    (c.to_pos2(), u, a.max(0.5), b.max(0.5))
}

fn ellipse_points(c: Pos2, u: Vec2, a: f32, b: f32, start: Pos2) -> Vec<Pos2> {
    let v = vec2(-u.y, u.x);
    // Start where the person started, so the morph doesn't spin.
    let d = start - c;
    let t0 = (d.dot(v) / b).atan2(d.dot(u) / a);
    let n = 96;
    (0..=n)
        .map(|i| {
            let t = t0 + std::f32::consts::TAU * i as f32 / n as f32;
            c + u * (a * t.cos()) + v * (b * t.sin())
        })
        .collect()
}

fn ellipse_error(pts: &[Pos2], c: Pos2, u: Vec2, a: f32, b: f32) -> f32 {
    let v = vec2(-u.y, u.x);
    let scale = a.min(b);
    pts.iter()
        .map(|p| {
            let d = *p - c;
            let r = ((d.dot(u) / a).powi(2) + (d.dot(v) / b).powi(2)).sqrt();
            (r - 1.0).abs() * scale
        })
        .sum::<f32>()
        / pts.len() as f32
}

/// Turn a direction that is nearly level or upright into an exactly level or upright one.
fn level(d: Vec2) -> Vec2 {
    let ang = d.y.atan2(d.x).to_degrees();
    for target in [-180.0f32, -90.0, 0.0, 90.0, 180.0] {
        if (ang - target).abs() < LEVEL_SNAP_DEG {
            let r = target.to_radians();
            return vec2(r.cos(), r.sin()) * d.length();
        }
    }
    d
}

/// A clean rectangle through four rough corners (sides kept at right angles; level when close).
fn rectangle(v: &[Pos2]) -> (Vec<Pos2>, bool) {
    let c = v.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / 4.0;
    // Direction of the sides: average of the four edges folded onto one quarter-turn.
    let mut acc = Vec2::ZERO;
    for i in 0..4 {
        let e = v[(i + 1) % 4] - v[i];
        let ang = e.y.atan2(e.x) * 4.0;
        acc += vec2(ang.cos(), ang.sin()) * e.length();
    }
    let mut ang = acc.y.atan2(acc.x) / 4.0;
    let deg = ang.to_degrees();
    if deg.abs() < LEVEL_SNAP_DEG {
        ang = 0.0;
    }
    let u = vec2(ang.cos(), ang.sin());
    let w = vec2(-u.y, u.x);
    let (mut lo_u, mut hi_u, mut lo_w, mut hi_w) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for p in v {
        let d = p.to_vec2() - c;
        lo_u = lo_u.min(d.dot(u));
        hi_u = hi_u.max(d.dot(u));
        lo_w = lo_w.min(d.dot(w));
        hi_w = hi_w.max(d.dot(w));
    }
    let mut hu = (hi_u - lo_u) / 2.0;
    let mut hw = (hi_w - lo_w) / 2.0;
    let square = (hu - hw).abs() < 0.1 * hu.max(hw);
    if square {
        let s = (hu + hw) / 2.0;
        hu = s;
        hw = s;
    }
    let mid = c + u * ((hi_u + lo_u) / 2.0) + w * ((hi_w + lo_w) / 2.0);
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    // Start at the corner nearest to where the person started.
    let pts: Vec<Pos2> = corners.iter().map(|(a, b)| (mid + u * (a * hu) + w * (b * hw)).to_pos2()).collect();
    (pts, square)
}

fn rotate_to_start(v: &mut Vec<Pos2>, start: Pos2) {
    if let Some(k) = (0..v.len()).min_by(|&i, &j| (v[i] - start).length().total_cmp(&(v[j] - start).length())) {
        v.rotate_left(k);
    }
}

/// The shortest a line or a path of straight pieces snaps (points, about 1.1 cm): a letter's
/// stroke held still at its end stays handwriting.
pub const MIN_LINE: f32 = 32.0;
/// The smallest a closed shape snaps, measured across.
pub const MIN_CLOSED: f32 = 22.0;

/// What a rough stroke looks like it was meant to be, and the clean points for it.
/// `None` when it doesn't look like any shape (handwriting, a curve, a scribble).
pub fn recognize(raw: &[Pos2]) -> Option<(ShapeKind, Vec<Pos2>)> {
    if raw.len() < 2 || length(raw) < MIN_LINE {
        return None;
    }
    let pts = resample(raw, 128);
    let (min, max) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let diag = (max - min).length().max(1.0);
    match closed_loop(&pts, diag) {
        // Going round more than about once and a half is a spiral or a scribble.
        Some(_) if windowed_turns(&without_hooks(&pts), false, 0).iter().sum::<f32>().abs() > 1.45 * std::f32::consts::TAU => None,
        Some(ring) if diag >= MIN_CLOSED => closed_shape(&ring, raw[0], diag),
        Some(_) => None,
        None => open_shape(&pts, diag),
    }
}

/// A stroke that comes back to its start: an ellipse or circle, or a polygon.
fn closed_shape(ring: &[Pos2], start: Pos2, diag: f32) -> Option<(ShapeKind, Vec<Pos2>)> {
    let n = 96;
    let mut p = resample(ring, n + 1);
    p.pop();
    let round_len = length(ring);
    let (c, u, a, b) = fit_ellipse(&p);
    let e_err = ellipse_error(&p, c, u, a, b) / diag;

    // Corners: where the outline turns more than 40° within a short stretch, the same way round
    // as the whole outline (a kink where the ends meet turns back). A polygon's corners add up to
    // one full turn: of the sharpest few, the ones that do and fit the stroke best.
    // (Turns measured on a lightly smoothed copy: a jittery hand doesn't add up to corners.)
    let mut smooth = p.clone();
    for _ in 0..2 {
        smooth = (0..n).map(|i| (smooth[(i + n - 1) % n].to_vec2() * 0.25 + smooth[i].to_vec2() * 0.5 + smooth[(i + 1) % n].to_vec2() * 0.25).to_pos2()).collect();
    }
    let turns = windowed_turns(&smooth, true, 3);
    let way = windowed_turns(&smooth, true, 0).iter().sum::<f32>().signum();
    let mut cand: Vec<usize> = find_corners(&turns, true, 40f32.to_radians(), 6).into_iter().filter(|&i| turns[i] * way > 0.0).collect();
    cand.sort_by(|&a, &b| turns[b].abs().total_cmp(&turns[a].abs()));
    cand.truncate(7);
    let mut best: Option<(f32, Vec<Pos2>, f32)> = None;
    for mask in 0u32..(1 << cand.len()) {
        let k = mask.count_ones() as usize;
        if !(3..=6).contains(&k) {
            continue;
        }
        let mut cs: Vec<usize> = (0..cand.len()).filter(|j| mask & (1 << j) != 0).map(|j| cand[j]).collect();
        let sum: f32 = cs.iter().map(|&i| turns[i].abs()).sum();
        if (sum - std::f32::consts::TAU).abs() > 80f32.to_radians() {
            continue;
        }
        cs.sort_unstable();
        // Each side a straight line through its points; the corners where they meet (so rounded
        // corners come out sharp).
        let sd = sides(&p, &cs, true);
        let lines: Vec<(Pos2, Vec2, f32)> = sd.iter().map(|s| fit_line(s)).collect();
        if lines.iter().any(|l| l.2 >= 0.06 * diag + 1.5) {
            continue;
        }
        let v: Vec<Pos2> = (0..k)
            .map(|i| {
                let (p0, u0, _) = lines[(i + k - 1) % k];
                let (p1, u1, _) = lines[i];
                let at = p[cs[i]];
                intersect(p0, u0, p1, u1).filter(|q| (*q - at).length() < 0.25 * diag).unwrap_or(at)
            })
            .collect();
        let outline: f32 = (0..k).map(|i| (v[(i + 1) % k] - v[i]).length()).sum();
        if !(0.8..=1.3).contains(&(round_len / outline.max(1.0))) {
            continue;
        }
        let p_err = mean_dist_to_polygon(&p, &v, true) / diag;
        // Fewer corners when about as good.
        let score = p_err * (1.0 + 0.4 * (k - 3) as f32);
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, v, p_err));
        }
    }
    if let Some((_, v, p_err)) = best.filter(|b| b.2 < 0.04 && b.2 < e_err * 0.8) {
        let (kind, mut out) = match v.len() {
            3 => (ShapeKind::Triangle, v),
            4 => {
                // Four corners near right angles: a rectangle.
                let right = (0..4).all(|i| {
                    let (a, b, c) = (v[(i + 3) % 4], v[i], v[(i + 1) % 4]);
                    (a - b).normalized().dot((c - b).normalized()).abs() < 0.3
                });
                if right {
                    let (r, square) = rectangle(&v);
                    (if square { ShapeKind::Square } else { ShapeKind::Rectangle }, r)
                } else {
                    (ShapeKind::Polygon, v)
                }
            }
            _ => (ShapeKind::Polygon, v),
        };
        let _ = p_err;
        rotate_to_start(&mut out, start);
        out.push(out[0]);
        return Some((kind, out));
    }

    // An ellipse: close to the fitted one, and gone round about once (Ramanujan's perimeter).
    let h = ((a - b) / (a + b)).powi(2);
    let perimeter = std::f32::consts::PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
    if e_err > 0.05 || !(0.8..=1.3).contains(&(round_len / perimeter)) {
        return None;
    }
    // Not a spiral: where it ends it's about as far out as where it started (the same place on
    // the outline).
    let reach = |q: &Pos2| {
        let d = *q - c;
        let v = vec2(-u.y, u.x);
        ((d.dot(u) / a).powi(2) + (d.dot(v) / b).powi(2)).sqrt()
    };
    let early = p[..3].iter().map(reach).sum::<f32>() / 3.0;
    let late = p[n - 3..].iter().map(reach).sum::<f32>() / 3.0;
    if (late - early).abs() > 0.2 {
        return None;
    }
    if (a - b).abs() < 0.16 * a.max(b) {
        let r = (a + b) / 2.0;
        return Some((ShapeKind::Circle, ellipse_points(c, vec2(1.0, 0.0), r, r, start)));
    }
    // Level the ellipse when it is almost level.
    let ang = u.y.atan2(u.x).to_degrees();
    let u = if ang.rem_euclid(90.0) < LEVEL_SNAP_DEG || ang.rem_euclid(90.0) > 90.0 - LEVEL_SNAP_DEG {
        let r = (ang / 90.0).round() * 90.0;
        vec2(r.to_radians().cos(), r.to_radians().sin())
    } else {
        u
    };
    Some((ShapeKind::Ellipse, ellipse_points(c, u, a, b, start)))
}

/// An open stroke: a straight line, or a path of a few straight pieces (a corner, an arrow head,
/// a zig-zag). Curves and handwriting stay as they are.
fn open_shape(pts: &[Pos2], diag: f32) -> Option<(ShapeKind, Vec<Pos2>)> {
    let p = without_hooks(pts);
    if length(&p) < MIN_LINE {
        return None;
    }
    let p = resample(&p, 96);
    let n = p.len();
    let (first, last) = (p[0], p[n - 1]);
    let chord = (last - first).length();

    // A straight line.
    let dev = p.iter().map(|q| dist_to_seg(*q, first, last)).fold(0.0f32, f32::max);
    if chord >= MIN_LINE && chord > 0.85 * length(&p) && dev < 0.06 * chord + 1.0 {
        let (c, u, _) = fit_line(&p);
        let a = c + u * (first - c).dot(u);
        let b = c + u * (last - c).dot(u);
        return Some((ShapeKind::Line, vec![a, a + level(b - a)]));
    }

    // Straight pieces meeting at corners.
    let turns = windowed_turns(&p, false, 3);
    let corners: Vec<usize> = find_corners(&turns, false, 35f32.to_radians(), 8).into_iter().filter(|&i| i >= 4 && i + 4 < n).collect();
    if corners.is_empty() || corners.len() > 4 {
        return None;
    }
    let sd = sides(&p, &corners, false);
    let lines: Vec<(Pos2, Vec2, f32)> = sd.iter().map(|s| fit_line(s)).collect();
    if lines.iter().zip(&sd).any(|(l, s)| l.2 > 0.05 * length(s) + 1.2) {
        return None;
    }
    let along = |q: Pos2, (c, u, _): (Pos2, Vec2, f32)| c + u * (q - c).dot(u);
    let mut v = vec![along(first, lines[0])];
    for k in 0..corners.len() {
        let (p0, u0, _) = lines[k];
        let (p1, u1, _) = lines[k + 1];
        let at = p[corners[k]];
        v.push(intersect(p0, u0, p1, u1).filter(|q| (*q - at).length() < 0.25 * diag).unwrap_or(at));
    }
    v.push(along(last, *lines.last().unwrap()));
    if mean_dist_to_polygon(&p, &v, false) > 0.025 * diag + 0.8 {
        return None;
    }
    // The stroke goes right into each corner: the bend of a curve cuts it short.
    let cut = |q: Pos2| p.iter().map(|x| (*x - q).length()).fold(f32::INFINITY, f32::min);
    if v[1..v.len() - 1].iter().any(|q| cut(*q) > 0.035 * diag + 1.5) {
        return None;
    }
    Some((ShapeKind::Path, v))
}

/// A shape that has just snapped, while the pen is still down: moving the pen pulls it.
/// A line's end follows the pen; a path of straight pieces turns and grows about its first point;
/// a closed shape grows or shrinks about its centre so the point the pen holds follows it — held
/// near a corner it also stretches wider or taller, held at the middle of a side it keeps its
/// proportions. Pulled about evenly a shape keeps its proportions, and pulled to about even sides
/// it becomes a circle or a square.
#[derive(Clone, Debug)]
pub struct Pull {
    kind: ShapeKind,
    base: Vec<Pos2>,
    grip: Pos2,
    how: How,
}

#[derive(Clone, Debug)]
enum How {
    End,
    Turn,
    /// Centre, the shape's own axes, and half its width and height along them.
    Stretch { c: Pos2, u: Vec2, v: Vec2, half: Vec2 },
}

/// The smallest a pulled shape gets, in points.
const PULL_MIN: f32 = 2.0;

impl Pull {
    /// `base`: the clean shape's points; `grip`: where the pen is.
    pub fn new(kind: ShapeKind, base: Vec<Pos2>, grip: Pos2) -> Pull {
        let how = match kind {
            ShapeKind::Line => How::End,
            ShapeKind::Path => How::Turn,
            _ => {
                // The corners or outline without the point that closes it.
                let n = base.len();
                let pts = if n > 3 && (base[0] - base[n - 1]).length() < 1e-3 { &base[..n - 1] } else { &base[..] };
                let mean = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / pts.len().max(1) as f32;
                let (c, u) = match kind {
                    ShapeKind::Rectangle | ShapeKind::Square if pts.len() >= 2 => (mean.to_pos2(), (pts[1] - pts[0]).normalized()),
                    ShapeKind::Ellipse => {
                        let c = mean.to_pos2();
                        let far = pts.iter().copied().max_by(|a, b| (*a - c).length().total_cmp(&(*b - c).length())).unwrap_or(c);
                        (c, if (far - c).length() > 1e-3 { (far - c).normalized() } else { vec2(1.0, 0.0) })
                    }
                    ShapeKind::Circle => (mean.to_pos2(), vec2(1.0, 0.0)),
                    _ => {
                        let (lo, hi) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
                        (lo + (hi - lo) * 0.5, vec2(1.0, 0.0))
                    }
                };
                let v = vec2(-u.y, u.x);
                let half = pts.iter().fold(vec2(PULL_MIN, PULL_MIN) * 0.5, |h, p| {
                    let q = *p - c;
                    vec2(h.x.max(q.dot(u).abs()), h.y.max(q.dot(v).abs()))
                });
                How::Stretch { c, u, v, half }
            }
        };
        Pull { kind, base, grip, how }
    }

    /// The shape with the pen at `pen`: what it is now, its points, and its size (a line's length,
    /// or width and height; none for a path).
    pub fn at(&self, pen: Pos2) -> (ShapeKind, Vec<Pos2>, Option<Vec2>) {
        let d = pen - self.grip;
        let first = self.base[0];
        let last = self.base[self.base.len() - 1];
        match &self.how {
            How::End => {
                let mut e = level(last + d - first);
                if e.length() < PULL_MIN {
                    e = (last - first).normalized() * PULL_MIN;
                }
                (ShapeKind::Line, vec![first, first + e], Some(vec2(e.length(), 0.0)))
            }
            How::Turn => {
                let (from, to) = (last - first, last + d - first);
                if from.length() < 1.0 || to.length() < PULL_MIN {
                    return (self.kind, self.base.clone(), None);
                }
                let k = to.length() / from.length();
                let (sin, cos) = (to.y.atan2(to.x) - from.y.atan2(from.x)).sin_cos();
                let pts = self.base.iter().map(|p| {
                    let r = *p - first;
                    first + vec2(r.x * cos - r.y * sin, r.x * sin + r.y * cos) * k
                }).collect();
                (ShapeKind::Path, pts, None)
            }
            How::Stretch { c, u, v, half } => {
                // Stretch factors along the shape's axes that take the held point (g) to the pen
                // (p), with a pull towards stretching evenly: where the held point has little
                // reach along an axis (the middle of a side), that axis just follows the other.
                let (g, p) = (self.grip - *c, pen - *c);
                let (gu, gv, pu, pv) = (g.dot(*u), g.dot(*v), p.dot(*u), p.dot(*v));
                let r = half.x.min(half.y).max(PULL_MIN);
                let even = 0.12 * r * r;
                let det = gu * gu * gv * gv + even * (gu * gu + gv * gv);
                if det < 1e-6 || d.length() < 1e-4 {
                    return (self.kind, self.base.clone(), Some(*half * 2.0));
                }
                let ku = ((gu * pu * (gv * gv + even) + even * gv * pv) / det).max(PULL_MIN * 0.5 / half.x);
                let kv = ((gv * pv * (gu * gu + even) + even * gu * pu) / det).max(PULL_MIN * 0.5 / half.y);
                let (mut hu, mut hv) = (half.x * ku, half.y * kv);
                if (ku / kv - 1.0).abs() < 0.06 {
                    let k = (ku + kv) * 0.5;
                    (hu, hv) = (half.x * k, half.y * k);
                } else if (hu / hv - 1.0).abs() < 0.08 && matches!(self.kind, ShapeKind::Circle | ShapeKind::Ellipse | ShapeKind::Rectangle | ShapeKind::Square) {
                    let m = (hu + hv) * 0.5;
                    (hu, hv) = (m, m);
                }
                let (ku, kv) = (hu / half.x, hv / half.y);
                let pts = self.base.iter().map(|q| {
                    let q = *q - *c;
                    *c + *u * (q.dot(*u) * ku) + *v * (q.dot(*v) * kv)
                }).collect();
                let even = (hu - hv).abs() <= 1e-3 * hu.max(hv);
                let kind = match self.kind {
                    ShapeKind::Circle | ShapeKind::Ellipse => if even { ShapeKind::Circle } else { ShapeKind::Ellipse },
                    ShapeKind::Rectangle | ShapeKind::Square => if even { ShapeKind::Square } else { ShapeKind::Rectangle },
                    k => k,
                };
                (kind, pts, Some(vec2(hu * 2.0, hv * 2.0)))
            }
        }
    }
}

/// How a stroke already on the page can be reshaped, when it's a clean shape (the app keeps
/// shapes as plain strokes, so this is worked out from the points).
#[derive(Clone, Debug, PartialEq)]
pub enum Editable {
    /// Points to pull one by one: a line's ends, the corners of a path, a triangle or polygon.
    /// For a closed shape the last point repeats the first.
    Points { vertices: Vec<usize>, closed: bool },
    /// Stretched by its box: a rectangle or square, an ellipse or circle. `u` is the direction
    /// of the box's width, (1, 0) when the shape is level; a turned shape keeps its box turned.
    Box { u: Vec2 },
}

/// Of a side's direction and the three at right angles to it, the one nearest to pointing
/// right: the direction of a box's width. Exactly (1, 0) for a level box.
fn width_axis(d: Vec2) -> Vec2 {
    let d = d.normalized();
    let u = [d, -d, vec2(-d.y, d.x), vec2(d.y, -d.x)].into_iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap_or(vec2(1.0, 0.0));
    if u.y.abs() < 1e-4 { vec2(1.0, 0.0) } else { u }
}

/// The width direction of four corners that make a rectangle (right angles all round), at any
/// angle.
fn rectangle_axis(c: &[Pos2]) -> Option<Vec2> {
    if c.len() != 4 {
        return None;
    }
    let sides: Vec<Vec2> = (0..4).map(|i| c[(i + 1) % 4] - c[i]).collect();
    let square = (0..4).all(|i| {
        let (a, b) = (sides[i], sides[(i + 1) % 4]);
        a.length() > 1e-3 && b.length() > 1e-3 && a.dot(b).abs() <= 0.02 * a.length() * b.length()
    });
    square.then(|| width_axis(sides[0]))
}

/// Whether these points are a clean shape that can be reshaped, and how.
pub fn editable(pts: &[Pos2]) -> Option<Editable> {
    let n = pts.len();
    if n < 2 {
        return None;
    }
    if n == 2 {
        return ((pts[1] - pts[0]).length() > 1.0).then_some(Editable::Points { vertices: vec![0, 1], closed: false });
    }
    let closed = n >= 4 && (pts[0] - pts[n - 1]).length() < 0.01;
    let distinct = if closed { n - 1 } else { n };
    // Corners of a shape are far apart; a short pen stroke has many points close together.
    let far_apart = |k: usize| (0..k).all(|i| (pts[i + 1] - pts[i]).length() >= 6.0);
    if (3..=8).contains(&distinct) && far_apart(n - 1) {
        if closed && distinct == 4 {
            if let Some(u) = rectangle_axis(&pts[..4]) {
                return Some(Editable::Box { u });
            }
        }
        return Some(Editable::Points { vertices: (0..distinct).collect(), closed });
    }
    // An ellipse: many points, closed, all on the ellipse through them.
    if closed && (24..=400).contains(&n) {
        let ring = &pts[..n - 1];
        let (c, u, a, b) = fit_ellipse(ring);
        let v = vec2(-u.y, u.x);
        let worst = ring
            .iter()
            .map(|p| {
                let d = *p - c;
                (((d.dot(u) / a).powi(2) + (d.dot(v) / b).powi(2)).sqrt() - 1.0).abs()
            })
            .fold(0.0f32, f32::max);
        if worst < 0.02 && a.min(b) > 1.0 {
            // A circle has no direction of its own: its box stays level.
            let round = (a - b).abs() < 0.03 * a.max(b);
            return Some(Editable::Box { u: if round { vec2(1.0, 0.0) } else { width_axis(u) } });
        }
    }
    None
}

/// The corners of a shape made of straight sides (a line, a path, a polygon, a rectangle at
/// any angle), and whether it's closed. Not for ellipses and handwriting.
pub fn corners(pts: &[Pos2]) -> Option<(Vec<usize>, bool)> {
    if pts.len() > 9 {
        return None;
    }
    match editable(pts)? {
        Editable::Points { vertices, closed } => Some((vertices, closed)),
        Editable::Box { .. } if pts.len() == 5 => Some(((0..4).collect(), true)),
        Editable::Box { .. } => None,
    }
}

/// A point in the frame of a box turned by `u` (the direction of its width): how far along
/// the width and along the height.
pub fn to_frame(p: Pos2, u: Vec2) -> Pos2 {
    pos2(p.x * u.x + p.y * u.y, p.y * u.x - p.x * u.y)
}

/// Back from a turned box's frame to the page.
pub fn from_frame(l: Pos2, u: Vec2) -> Pos2 {
    pos2(l.x * u.x - l.y * u.y, l.x * u.y + l.y * u.x)
}

/// The box around points, in the frame turned by `u`.
pub fn frame_bounds(pts: &[Pos2], u: Vec2) -> egui::Rect {
    bounds(&pts.iter().map(|p| to_frame(*p, u)).collect::<Vec<_>>())
}

/// The eight handles of box `r` of the frame turned by `u`, on the page (in the order of
/// [`box_handles`]).
pub fn frame_handles(r: egui::Rect, u: Vec2) -> [Pos2; 8] {
    box_handles(r).map(|h| from_frame(h, u))
}

/// The four corners of box `r` of the frame turned by `u`, on the page.
pub fn frame_corners(r: egui::Rect, u: Vec2) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|c| from_frame(c, u))
}

/// The points stretched from box `from` to box `to`, both in the frame turned by `u`.
pub fn stretch_in_frame(pts: &[Pos2], u: Vec2, from: egui::Rect, to: egui::Rect) -> Vec<Pos2> {
    let local: Vec<Pos2> = pts.iter().map(|p| to_frame(*p, u)).collect();
    stretch(&local, from, to).into_iter().map(|l| from_frame(l, u)).collect()
}

/// The points turned by `angle` (radians, clockwise on the page) round `c`.
pub fn rotate_points(pts: &[Pos2], c: Pos2, angle: f32) -> Vec<Pos2> {
    let (sin, cos) = angle.sin_cos();
    pts.iter()
        .map(|p| {
            let d = *p - c;
            c + vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
        })
        .collect()
}

/// How close (degrees) a turned shape must come to level or upright to settle there.
const TURN_SNAP_DEG: f32 = 4.0;

/// The turn for a handle dragged round by `raw` radians, settled so that `axis` (the direction,
/// in radians, of the selection's longest straight side; 0 for handwriting) ends up level or
/// upright when it comes within a few degrees of it.
pub fn snap_turn(raw: f32, axis: f32) -> f32 {
    let q = std::f32::consts::FRAC_PI_2;
    let total = axis + raw;
    let nearest = (total / q).round() * q;
    if (total - nearest).abs() < TURN_SNAP_DEG.to_radians() { nearest - axis } else { raw }
}

/// Where new shapes and dragged ends join the clean shapes already on a page: their corners and
/// ends, and their straight sides.
#[derive(Clone, Debug, Default)]
pub struct Anchors {
    pub points: Vec<Pos2>,
    pub sides: Vec<(Pos2, Pos2)>,
}

impl Anchors {
    /// Adds a stroke's points, when it's a shape made of straight sides.
    pub fn add(&mut self, pts: &[Pos2]) {
        let Some((vs, closed)) = corners(pts) else { return };
        self.points.extend(vs.iter().map(|&v| pts[v]));
        for w in vs.windows(2) {
            self.sides.push((pts[w[0]], pts[w[1]]));
        }
        if closed && vs.len() > 2 {
            self.sides.push((pts[vs[vs.len() - 1]], pts[vs[0]]));
        }
    }

    /// Where `p` joins: the nearest corner or end within `reach`, or else the nearest spot on a
    /// side within `reach`.
    pub fn snap(&self, p: Pos2, reach: f32) -> Option<Pos2> {
        let nearest = |it: &mut dyn Iterator<Item = Pos2>| it.map(|q| (q, (q - p).length())).filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(q, _)| q);
        nearest(&mut self.points.iter().copied()).or_else(|| nearest(&mut self.sides.iter().map(|&(a, b)| closest_on_segment(p, a, b))))
    }
}

/// The point of segment a–b nearest to `p`.
pub fn closest_on_segment(p: Pos2, a: Pos2, b: Pos2) -> Pos2 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 < 1e-9 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
}

/// The points moved so that `from` lands on `to` while `fixed` stays put: turned and stretched
/// round `fixed` (just moved along when `from` is `fixed`).
fn swing(pts: &[Pos2], fixed: Pos2, from: Pos2, to: Pos2) -> Vec<Pos2> {
    let (a, b) = (from - fixed, to - fixed);
    if a.length() < 1.0 || b.length() < 1.0 {
        return pts.iter().map(|p| *p + (to - from)).collect();
    }
    let k = b.length() / a.length();
    let (sin, cos) = (b.y.atan2(b.x) - a.y.atan2(a.x)).sin_cos();
    pts.iter()
        .map(|p| {
            let d = *p - fixed;
            fixed + vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos) * k
        })
        .collect()
}

/// A shape that just snapped, joined to the shapes around it: a line's or path's ends go onto a
/// nearby corner, end or side (with both ends near something, it's stretched between them); a
/// closed shape moves so that its corner nearest to one meets it. Ellipses stay as they are.
pub fn join_shape(kind: ShapeKind, pts: &[Pos2], anchors: &Anchors, reach: f32) -> Vec<Pos2> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    match kind {
        ShapeKind::Circle | ShapeKind::Ellipse => pts.to_vec(),
        ShapeKind::Line | ShapeKind::Path => {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let ja = anchors.snap(a, reach);
            let jb = anchors.snap(b, reach).filter(|q| ja.is_none_or(|j| (*q - j).length() > reach));
            match (ja, jb) {
                (Some(ja), Some(jb)) => {
                    let moved: Vec<Pos2> = pts.iter().map(|p| *p + (ja - a)).collect();
                    swing(&moved, ja, b + (ja - a), jb)
                }
                (Some(ja), None) => pts.iter().map(|p| *p + (ja - a)).collect(),
                (None, Some(jb)) => pts.iter().map(|p| *p + (jb - b)).collect(),
                (None, None) => pts.to_vec(),
            }
        }
        _ => {
            let n = pts.len();
            let ring = if n > 3 && (pts[0] - pts[n - 1]).length() < 1e-3 { &pts[..n - 1] } else { pts };
            let best = ring.iter().filter_map(|v| anchors.snap(*v, reach).map(|q| q - *v)).min_by(|a, b| a.length().total_cmp(&b.length()));
            match best {
                Some(d) => pts.iter().map(|p| *p + d).collect(),
                None => pts.to_vec(),
            }
        }
    }
}

/// A line or path being pulled by its end: the end joins a nearby corner, end or side, the
/// start stays put.
pub fn join_end(kind: ShapeKind, pts: &[Pos2], anchors: &Anchors, reach: f32) -> Vec<Pos2> {
    if !matches!(kind, ShapeKind::Line | ShapeKind::Path) || pts.len() < 2 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    match anchors.snap(b, reach).filter(|q| (*q - a).length() > reach) {
        Some(jb) => swing(pts, a, b, jb),
        None => pts.to_vec(),
    }
}

/// How near (page points) corners and ends must be to count as joined.
pub const JOIN_TOL: f32 = 2.5;

/// Clean shapes made of straight sides that meet (an end or corner on another's end, corner or
/// side), taken as one drawing, the way they're reshaped together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joined {
    /// Every corner and end, once: the (shape, point) pairs at that spot. Where shapes meet,
    /// several.
    pub joints: Vec<Vec<(usize, usize)>>,
    /// The straight sides: (shape, point, next point).
    pub sides: Vec<(usize, usize, usize)>,
    /// A joint lying along a side of another shape: (joint, side, how far along it, 0–1).
    pub on_side: Vec<(usize, usize, f32)>,
    closed: Vec<bool>,
}

impl Joined {
    /// `shapes`: the points of each stroke (those that aren't shapes made of straight sides are
    /// left out).
    pub fn new(shapes: &[Vec<Pos2>], tol: f32) -> Joined {
        let mut verts: Vec<(usize, usize)> = Vec::new();
        let mut closed = vec![false; shapes.len()];
        let mut sides = Vec::new();
        for (s, pts) in shapes.iter().enumerate() {
            let Some((vs, c)) = corners(pts) else { continue };
            closed[s] = c;
            verts.extend(vs.iter().map(|&v| (s, v)));
            sides.extend(vs.windows(2).map(|w| (s, w[0], w[1])));
            if c && vs.len() > 2 {
                sides.push((s, vs[vs.len() - 1], vs[0]));
            }
        }
        let at = |(s, v): (usize, usize)| shapes[s][v];
        // Corners of different shapes at the same spot are one joint.
        let mut parent: Vec<usize> = (0..verts.len()).collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for i in 0..verts.len() {
            for k in i + 1..verts.len() {
                if verts[i].0 != verts[k].0 && (at(verts[i]) - at(verts[k])).length() <= tol {
                    let (a, b) = (root(&mut parent, i), root(&mut parent, k));
                    if a != b {
                        parent[b.max(a)] = a.min(b);
                    }
                }
            }
        }
        let mut joints: Vec<Vec<(usize, usize)>> = Vec::new();
        let mut slot = vec![usize::MAX; verts.len()];
        for i in 0..verts.len() {
            let r = root(&mut parent, i);
            if slot[r] == usize::MAX {
                slot[r] = joints.len();
                joints.push(Vec::new());
            }
            joints[slot[r]].push(verts[i]);
        }
        // Joints along another shape's side (a T): they stay on it.
        let mut on_side = Vec::new();
        for (k, members) in joints.iter().enumerate() {
            let p = at(members[0]);
            for (j, &(s, a, b)) in sides.iter().enumerate() {
                if members.iter().any(|m| m.0 == s) {
                    continue;
                }
                let (pa, pb) = (shapes[s][a], shapes[s][b]);
                let ab = pb - pa;
                if ab.length_sq() < 1e-6 {
                    continue;
                }
                let t = (p - pa).dot(ab) / ab.length_sq();
                if t > 0.0 && t < 1.0 && (p - (pa + ab * t)).length() <= tol {
                    on_side.push((k, j, t));
                    break;
                }
            }
        }
        Joined { joints, sides, on_side, closed }
    }

    /// Where joint `k` is.
    pub fn joint_at(&self, shapes: &[Vec<Pos2>], k: usize) -> Pos2 {
        let (s, v) = self.joints[k][0];
        shapes[s][v]
    }

    /// The joint that point `v` of shape `s` belongs to.
    pub fn joint_of(&self, s: usize, v: usize) -> Option<usize> {
        self.joints.iter().position(|m| m.contains(&(s, v)))
    }

    /// Whether shape `s` is closed (a polygon or rectangle).
    pub fn is_closed(&self, s: usize) -> bool {
        self.closed.get(s).copied().unwrap_or(false)
    }

    /// The shapes joined to shape `s`, itself included, in order.
    pub fn group_of(&self, s: usize) -> Vec<usize> {
        let n = self.closed.len();
        let mut links: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut link = |a: usize, b: usize| {
            if a != b {
                links[a].push(b);
                links[b].push(a);
            }
        };
        for m in &self.joints {
            for w in m.windows(2) {
                link(w[0].0, w[1].0);
            }
        }
        for &(k, j, _) in &self.on_side {
            link(self.joints[k][0].0, self.sides[j].0);
        }
        let mut seen = vec![false; n];
        let mut todo = vec![s];
        if s < n {
            seen[s] = true;
        }
        while let Some(a) = todo.pop() {
            for &b in links.get(a).map(|l| l.as_slice()).unwrap_or(&[]) {
                if !seen[b] {
                    seen[b] = true;
                    todo.push(b);
                }
            }
        }
        (0..n).filter(|&i| seen[i]).collect()
    }

    /// The shapes with joints `to` moved: (joint, where it goes). Every corner at a moved
    /// joint goes with it, so shapes stay joined; a joint lying along a side slides along it
    /// (moved itself) or keeps its place along it (when the side moves).
    pub fn moved(&self, shapes: &[Vec<Pos2>], to: &[(usize, Pos2)]) -> Vec<Vec<Pos2>> {
        let start: Vec<Pos2> = (0..self.joints.len()).map(|k| self.joint_at(shapes, k)).collect();
        let mut pos = start.clone();
        let mut held = vec![false; pos.len()];
        for &(k, q) in to {
            if k < pos.len() {
                pos[k] = q;
                held[k] = true;
            }
        }
        for _ in 0..3 {
            for &(k, j, t) in &self.on_side {
                let (s, a, b) = self.sides[j];
                let (Some(ka), Some(kb)) = (self.joint_of(s, a), self.joint_of(s, b)) else { continue };
                let (pa, pb) = (pos[ka], pos[kb]);
                pos[k] = if held[k] { closest_on_segment(pos[k], pa, pb) } else { pa + (pb - pa) * t };
            }
        }
        let mut out = shapes.to_vec();
        for (k, members) in self.joints.iter().enumerate() {
            if (pos[k] - start[k]).length() < 1e-5 {
                continue;
            }
            for &(s, v) in members {
                out[s][v] = pos[k];
                let n = out[s].len();
                if self.closed[s] && v == 0 && n > 1 {
                    out[s][n - 1] = pos[k];
                }
            }
        }
        out
    }
}

/// The points with vertex `i` moved to `to` (for a closed shape, its first and last point are
/// the same corner and move together).
pub fn move_vertex(pts: &[Pos2], i: usize, to: Pos2, closed: bool) -> Vec<Pos2> {
    let mut out = pts.to_vec();
    if i < out.len() {
        out[i] = to;
    }
    let n = out.len();
    if closed && n >= 2 {
        if i == 0 {
            out[n - 1] = to;
        } else if i == n - 1 {
            out[0] = to;
        }
    }
    out
}

/// The points taken from box `from` to box `to` (stretched or squeezed to fit).
pub fn stretch(pts: &[Pos2], from: egui::Rect, to: egui::Rect) -> Vec<Pos2> {
    let (fw, fh) = (from.width().max(1e-3), from.height().max(1e-3));
    pts.iter().map(|p| pos2(to.min.x + (p.x - from.min.x) / fw * to.width(), to.min.y + (p.y - from.min.y) / fh * to.height())).collect()
}

/// The box around points (not counting the ink's width).
pub fn bounds(pts: &[Pos2]) -> egui::Rect {
    let (min, max) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    egui::Rect::from_min_max(min, max)
}

/// The eight handles of a box: the corners 0–3 (top left, top right, bottom right, bottom
/// left), then the middles of the sides 4–7 (top, right, bottom, left).
pub fn box_handles(r: egui::Rect) -> [Pos2; 8] {
    let c = r.center();
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), pos2(c.x, r.top()), pos2(r.right(), c.y), pos2(c.x, r.bottom()), pos2(r.left(), c.y)]
}

/// Handle `h` of box `r` pulled to `to`: the new box. The opposite corner or side stays put; a
/// side's handle only moves that side. The box never gets smaller than `min` or turns inside out.
pub fn pull_box(r: egui::Rect, h: usize, to: Pos2, min: f32) -> egui::Rect {
    let (mut l, mut t, mut rt, mut b) = (r.left(), r.top(), r.right(), r.bottom());
    let (left, right, top, bottom) = match h {
        0 => (true, false, true, false),
        1 => (false, true, true, false),
        2 => (false, true, false, true),
        3 => (true, false, false, true),
        4 => (false, false, true, false),
        5 => (false, true, false, false),
        6 => (false, false, false, true),
        _ => (true, false, false, false),
    };
    if left {
        l = to.x.min(rt - min);
    }
    if right {
        rt = to.x.max(l + min);
    }
    if top {
        t = to.y.min(b - min);
    }
    if bottom {
        b = to.y.max(t + min);
    }
    egui::Rect::from_min_max(pos2(l, t), pos2(rt, b))
}

/// Corner `h` (0–3, as in [`box_handles`]) of box `r` pulled to `to`, keeping the box's
/// proportions: how much bigger it gets (the opposite corner stays put).
pub fn pull_corner_evenly(r: egui::Rect, h: usize, to: Pos2) -> f32 {
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    let (corner, anchor) = (corners[h % 4], corners[(h + 2) % 4]);
    let d = corner - anchor;
    let v = to - anchor;
    (v.dot(d) / d.length_sq().max(1e-6)).clamp(0.05, 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapped_shape_can_be_pulled() {
        // A line: its end follows the pen, and stays level when close.
        let p = Pull::new(ShapeKind::Line, vec![pos2(100.0, 100.0), pos2(200.0, 100.0)], pos2(201.0, 101.0));
        let (k, pts, size) = p.at(pos2(301.0, 104.0));
        assert_eq!(k, ShapeKind::Line);
        assert!((pts[0] - pos2(100.0, 100.0)).length() < 1e-3 && (pts[1] - pos2(300.0, 100.0)).length() < 0.05, "{pts:?}");
        assert_eq!(pts[1].y, 100.0);
        assert!((size.unwrap().x - 200.0).abs() < 0.05);
        // A circle held at the side grows about its centre and stays a circle, the held point
        // following the pen.
        let ring = ellipse_points(pos2(200.0, 200.0), vec2(1.0, 0.0), 50.0, 50.0, pos2(250.0, 200.0));
        let p = Pull::new(ShapeKind::Circle, ring.clone(), pos2(250.0, 200.0));
        let (_, same, _) = p.at(pos2(250.0, 200.0));
        assert!(same.iter().zip(&ring).all(|(a, b)| (*a - *b).length() < 1e-3), "nothing changes until the pen moves");
        let (k, pts, size) = p.at(pos2(280.0, 203.0));
        assert_eq!(k, ShapeKind::Circle);
        assert!((size.unwrap().x - 160.0).abs() < 0.5 && (size.unwrap().y - 160.0).abs() < 0.5, "{size:?}");
        assert!((pts[0] - pos2(280.0, 200.0)).length() < 0.5, "{:?}", pts[0]);
        // Held between the top and the side and pulled sideways, it becomes a wider ellipse.
        let grip = pos2(200.0 + 35.36, 200.0 - 35.36);
        let p = Pull::new(ShapeKind::Circle, ring.clone(), grip);
        let (k, _, size) = p.at(grip + vec2(40.0, 0.0));
        assert_eq!(k, ShapeKind::Ellipse);
        let s = size.unwrap();
        assert!(s.x > s.y * 1.3, "{s:?}");
        // A rectangle held at a corner: the corner goes about where the pen goes, the centre stays.
        let rect = vec![pos2(100.0, 100.0), pos2(300.0, 100.0), pos2(300.0, 200.0), pos2(100.0, 200.0), pos2(100.0, 100.0)];
        let p = Pull::new(ShapeKind::Rectangle, rect, pos2(100.0, 100.0));
        let (k, pts, _) = p.at(pos2(60.0, 120.0));
        assert_eq!(k, ShapeKind::Rectangle);
        assert!((pts[0] - pos2(60.0, 120.0)).length() < 7.0, "{pts:?}");
        assert!(((pts[0] + pts[2].to_vec2()).to_vec2() * 0.5 - vec2(200.0, 150.0)).length() < 1e-3, "{pts:?}");
        // Pulled to even sides it becomes a square.
        let rect = vec![pos2(140.0, 100.0), pos2(260.0, 100.0), pos2(260.0, 200.0), pos2(140.0, 200.0), pos2(140.0, 100.0)];
        let p = Pull::new(ShapeKind::Rectangle, rect, pos2(140.0, 100.0));
        let (k, _, size) = p.at(pos2(140.0, 90.0));
        assert_eq!(k, ShapeKind::Square, "{size:?}");
        // A path turns and grows about its first point.
        let tick = vec![pos2(0.0, 0.0), pos2(10.0, 10.0), pos2(30.0, -10.0)];
        let p = Pull::new(ShapeKind::Path, tick, pos2(30.0, -10.0));
        let (_, pts, _) = p.at(pos2(60.0, -20.0));
        assert_eq!(pts[0], pos2(0.0, 0.0));
        assert!((pts[2] - pos2(60.0, -20.0)).length() < 1e-3);
    }

    fn wobble(pts: Vec<Pos2>, amount: f32) -> Vec<Pos2> {
        pts.into_iter().enumerate().map(|(i, p)| p + vec2((i as f32 * 1.7).sin() * amount, (i as f32 * 2.3).cos() * amount)).collect()
    }

    fn poly(corners: &[(f32, f32)], per_side: usize) -> Vec<Pos2> {
        let mut out = Vec::new();
        for i in 0..corners.len() {
            let a = pos2(corners[i].0, corners[i].1);
            let b = pos2(corners[(i + 1) % corners.len()].0, corners[(i + 1) % corners.len()].1);
            for k in 0..per_side {
                out.push(a + (b - a) * (k as f32 / per_side as f32));
            }
        }
        out.push(pos2(corners[0].0, corners[0].1) + vec2(3.0, 2.0));
        out
    }

    #[test]
    fn rough_line() {
        let pts: Vec<Pos2> = (0..50).map(|i| pos2(i as f32 * 4.0, 100.0 + (i as f32 * 0.9).sin() * 2.0 + i as f32 * 0.1)).collect();
        let (k, out) = recognize(&pts).unwrap();
        assert_eq!(k, ShapeKind::Line);
        assert_eq!(out.len(), 2);
        assert!((out[0].y - out[1].y).abs() < 1e-3, "made level: {out:?}");
    }

    #[test]
    fn rough_circle() {
        let pts: Vec<Pos2> = (0..=80).map(|i| {
            let t = i as f32 / 80.0 * std::f32::consts::TAU * 1.03;
            pos2(200.0 + 60.0 * t.cos(), 200.0 + 58.0 * t.sin())
        }).collect();
        let (k, _) = recognize(&wobble(pts, 2.0)).unwrap();
        assert_eq!(k, ShapeKind::Circle);
    }

    #[test]
    fn rough_ellipse() {
        let pts: Vec<Pos2> = (0..=80).map(|i| {
            let t = i as f32 / 80.0 * std::f32::consts::TAU;
            pos2(200.0 + 100.0 * t.cos(), 200.0 + 45.0 * t.sin())
        }).collect();
        let (k, _) = recognize(&wobble(pts, 1.5)).unwrap();
        assert_eq!(k, ShapeKind::Ellipse);
    }

    #[test]
    fn rough_rectangle_and_triangle() {
        let r = wobble(poly(&[(100.0, 100.0), (300.0, 104.0), (298.0, 220.0), (102.0, 218.0)], 30), 1.5);
        let (k, out) = recognize(&r).unwrap();
        assert_eq!(k, ShapeKind::Rectangle);
        assert_eq!(out.len(), 5);
        assert!((out[0].y - out[1].y).abs() < 1e-3 || (out[0].x - out[1].x).abs() < 1e-3, "{out:?}");
        let t = wobble(poly(&[(100.0, 300.0), (200.0, 120.0), (300.0, 300.0)], 30), 1.5);
        assert_eq!(recognize(&t).unwrap().0, ShapeKind::Triangle);
        let s = wobble(poly(&[(100.0, 100.0), (200.0, 100.0), (200.0, 200.0), (100.0, 200.0)], 30), 1.0);
        assert_eq!(recognize(&s).unwrap().0, ShapeKind::Square);
    }

    #[test]
    fn corner_path() {
        let mut p: Vec<Pos2> = (0..40).map(|i| pos2(100.0, 100.0 + i as f32 * 5.0)).collect();
        p.extend((0..40).map(|i| pos2(100.0 + i as f32 * 5.0, 300.0)));
        let (k, out) = recognize(&wobble(p, 1.0)).unwrap();
        assert_eq!(k, ShapeKind::Path);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn scribble_is_left_alone() {
        let p: Vec<Pos2> = (0..200).map(|i| {
            let t = i as f32 * 0.31;
            pos2(100.0 + t * 8.0 + (t * 3.0).sin() * 30.0, 100.0 + (t * 1.7).cos() * 40.0 + (t * 0.5).sin() * 25.0)
        }).collect();
        let r = recognize(&p);
        assert!(r.is_none(), "{:?}", r.map(|x| (x.0, x.1.len())));
    }
}

/// A large set of shapes drawn the way a hand draws them (wobble, rounded or overshot corners, a
/// loop that doesn't quite close or goes past its start, little hooks where the pen lands and
/// lifts, uneven speed), and things that are not shapes (handwriting, spirals, curves): how often
/// `recognize` gets each one right.
#[cfg(test)]
mod corpus {
    use super::*;
    use std::f32::consts::{PI, TAU};

    pub(super) struct Rng(u64);
    impl Rng {
        pub(super) fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        pub(super) fn f(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
        pub(super) fn range(&mut self, a: f32, b: f32) -> f32 {
            a + (b - a) * self.f()
        }
        pub(super) fn chance(&mut self, p: f32) -> bool {
            self.f() < p
        }
    }

    /// The ideal outline drawn by a hand: points along it at an uneven pace, a slow wobble and a
    /// little jitter, then smoothed and thinned the way the app records the pen.
    pub(super) fn hand(ideal: &[Pos2], rng: &mut Rng, wobble: f32) -> Vec<Pos2> {
        let total = length(ideal).max(1.0);
        let (p1, p2) = (rng.range(0.0, TAU), rng.range(0.0, TAU));
        let (f1, f2) = (rng.range(1.0, 3.0), rng.range(3.0, 7.0));
        let mut raw = Vec::new();
        let mut s = 0.0;
        let mut i = 0;
        let mut seg_start = 0.0;
        while i + 1 < ideal.len() {
            let seg = (ideal[i + 1] - ideal[i]).length();
            if s > seg_start + seg {
                seg_start += seg;
                i += 1;
                continue;
            }
            let t = if seg > 0.0 { (s - seg_start) / seg } else { 0.0 };
            let p = ideal[i] + (ideal[i + 1] - ideal[i]) * t;
            let u = s / total;
            let off = vec2(
                (u * TAU * f1 + p1).sin() * wobble + (u * TAU * f2 + p2).sin() * wobble * 0.4,
                (u * TAU * f1 + p2).cos() * wobble + (u * TAU * f2 + p1).cos() * wobble * 0.4,
            );
            let jitter = vec2(rng.range(-0.35, 0.35), rng.range(-0.35, 0.35));
            raw.push(p + off + jitter);
            // Faster on the straight, slower near the ends.
            s += rng.range(0.8, 3.2) * (0.6 + 0.8 * (u * PI).sin());
        }
        raw.push(*ideal.last().unwrap());
        // As the app records it: smoothed, and points closer than 0.7 dropped.
        let mut out = vec![raw[0]];
        let mut last = raw[0];
        for q in raw.into_iter().skip(1) {
            if (q - last).length() < 0.7 {
                continue;
            }
            last = last + (q - last) * 0.6;
            out.push(last);
        }
        out
    }

    /// A polygon's outline with rounded corners (radius `r`), from `start` corner, going round
    /// `laps` times (a little under or over one to leave a gap or go past the start).
    pub(super) fn outline(corners: &[Pos2], r: f32, laps: f32) -> Vec<Pos2> {
        let n = corners.len();
        let mut ring = Vec::new();
        for i in 0..n {
            let (a, b, c) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let (da, dc) = ((a - b).normalized(), (c - b).normalized());
            let rr = r.min((a - b).length() * 0.4).min((c - b).length() * 0.4);
            if rr < 0.5 {
                ring.push(b);
                continue;
            }
            let (s, e) = (b + da * rr, b + dc * rr);
            for k in 0..=6 {
                let t = k as f32 / 6.0;
                // A quadratic curve through the corner.
                ring.push(s + (b - s) * (2.0 * t * (1.0 - t)) * 1.0 + (e - s) * (t * t));
            }
        }
        // Start halfway along the first side, so the closing point isn't a corner.
        let first = corners[0] + (corners[1] - corners[0]) * 0.5;
        let k0 = ring.iter().position(|p| (*p - corners[1]).length() < (corners[1] - corners[0]).length() * 0.45).unwrap_or(0);
        let mut path = vec![first];
        let total_ring: f32 = (0..ring.len()).map(|i| (ring[(i + 1) % ring.len()] - ring[i]).length()).sum();
        let want = total_ring * laps;
        let mut done = 0.0;
        let mut i = k0;
        let mut prev = first;
        while done < want {
            let q = ring[i % ring.len()];
            let d = (q - prev).length();
            if done + d > want {
                path.push(prev + (q - prev) * ((want - done) / d.max(1e-6)));
                break;
            }
            path.push(q);
            done += d;
            prev = q;
            i += 1;
        }
        path
    }

    pub(super) fn rotate(pts: &[Pos2], c: Pos2, deg: f32) -> Vec<Pos2> {
        let (s, co) = deg.to_radians().sin_cos();
        pts.iter().map(|p| {
            let d = *p - c;
            c + vec2(d.x * co - d.y * s, d.x * s + d.y * co)
        }).collect()
    }

    /// Little hooks where the pen lands and lifts.
    pub(super) fn hooks(mut pts: Vec<Pos2>, rng: &mut Rng) -> Vec<Pos2> {
        if rng.chance(0.5) {
            let n = pts.len();
            let end = pts[n - 1];
            let dir = vec2(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)).normalized();
            let len = rng.range(2.0, 6.0);
            for k in 1..=4 {
                pts.push(end + dir * (len * k as f32 / 4.0));
            }
        }
        if rng.chance(0.3) {
            let start = pts[0];
            let dir = vec2(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)).normalized();
            let len = rng.range(1.5, 4.0);
            let mut head: Vec<Pos2> = (1..=3).rev().map(|k| start + dir * (len * k as f32 / 3.0)).collect();
            head.extend(pts);
            pts = head;
        }
        pts
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(super) enum Want {
        Is(ShapeKind),
        /// A rectangle or a square (close to even sides either is right).
        RectOrSquare,
        /// A circle or an ellipse (close to round either is right).
        Round,
        Nothing,
    }

    fn accepts(want: Want, got: Option<ShapeKind>) -> bool {
        match (want, got) {
            (Want::Is(k), Some(g)) => k == g,
            (Want::RectOrSquare, Some(g)) => matches!(g, ShapeKind::Rectangle | ShapeKind::Square),
            (Want::Round, Some(g)) => matches!(g, ShapeKind::Circle | ShapeKind::Ellipse),
            (Want::Nothing, None) => true,
            _ => false,
        }
    }

    pub(super) fn sample(kind: usize, rng: &mut Rng) -> (&'static str, Want, Vec<Pos2>) {
        let c = pos2(300.0, 400.0);
        let wob = rng.range(0.4, 2.2);
        match kind {
            0 => {
                let len = rng.range(40.0, 420.0);
                let ang = if rng.chance(0.5) { rng.range(-5.0, 5.0) } else { rng.range(0.0, 360.0) };
                let d = vec2(ang.to_radians().cos(), ang.to_radians().sin()) * len;
                let bow = vec2(-d.y, d.x).normalized() * len * rng.range(-0.03, 0.03);
                let ideal = vec![c, c + d * 0.5 + bow, c + d];
                ("line", Want::Is(ShapeKind::Line), hooks(hand(&ideal, rng, wob.min(len * 0.01 + 0.4)), rng))
            }
            1 => {
                let r = rng.range(20.0, 150.0);
                let ratio = rng.range(0.92, 1.0);
                let laps = rng.range(0.9, 1.15);
                let t0 = rng.range(0.0, TAU);
                let dir = if rng.chance(0.5) { 1.0 } else { -1.0 };
                let ideal: Vec<Pos2> = (0..=120).map(|i| {
                    let t = t0 + dir * TAU * laps * i as f32 / 120.0;
                    c + vec2(r * t.cos(), r * ratio * t.sin())
                }).collect();
                ("circle", Want::Is(ShapeKind::Circle), hooks(hand(&ideal, rng, wob.min(r * 0.04)), rng))
            }
            2 => {
                let a = rng.range(45.0, 200.0);
                let b = a / rng.range(1.4, 3.0);
                let rot = rng.range(0.0, 180.0);
                let laps = rng.range(0.92, 1.12);
                let t0 = rng.range(0.0, TAU);
                let ideal: Vec<Pos2> = (0..=120).map(|i| {
                    let t = t0 + TAU * laps * i as f32 / 120.0;
                    c + vec2(a * t.cos(), b * t.sin())
                }).collect();
                ("ellipse", Want::Is(ShapeKind::Ellipse), hooks(hand(&rotate(&ideal, c, rot), rng, wob.min(b * 0.04)), rng))
            }
            3 | 4 => {
                let square = kind == 4;
                let w = rng.range(60.0, 320.0);
                let h = if square { w * rng.range(0.96, 1.04) } else { w * if rng.chance(0.5) { rng.range(0.3, 0.75) } else { rng.range(1.3, 2.5) } };
                let corners = vec![c, c + vec2(w, 0.0), c + vec2(w, h), c + vec2(0.0, h)];
                let mut corners = if rng.chance(0.5) { corners } else { corners.into_iter().rev().collect() };
                corners.rotate_left((rng.f() * 4.0) as usize % 4);
                let r = w.min(h) * rng.range(0.0, 0.14);
                let laps = rng.range(0.94, 1.1);
                let rot = if rng.chance(0.65) { rng.range(-4.0, 4.0) } else { rng.range(8.0, 82.0) };
                let ideal = rotate(&outline(&corners, r, laps), c, rot);
                let want = if square { Want::Is(ShapeKind::Square) } else { Want::Is(ShapeKind::Rectangle) };
                (if square { "square" } else { "rectangle" }, want, hooks(hand(&ideal, rng, wob.min(w.min(h) * 0.02 + 0.3)), rng))
            }
            5 => {
                // A triangle with no corner sharper than 28°.
                let size = rng.range(60.0, 300.0);
                let corners = loop {
                    let v: Vec<Pos2> = (0..3).map(|_| c + vec2(rng.range(0.0, size), rng.range(0.0, size))).collect();
                    let ok = (0..3).all(|i| {
                        let (a, b, cc) = (v[(i + 2) % 3], v[i], v[(i + 1) % 3]);
                        let cos = (a - b).normalized().dot((cc - b).normalized());
                        cos.acos().to_degrees() > 28.0 && (a - b).length() > size * 0.35
                    });
                    if ok {
                        break v;
                    }
                };
                let r = size * rng.range(0.0, 0.06);
                let ideal = outline(&corners, r, rng.range(0.95, 1.08));
                ("triangle", Want::Is(ShapeKind::Triangle), hooks(hand(&ideal, rng, wob.min(1.2)), rng))
            }
            6 => {
                // A corner or an arrow head: two straight pieces.
                let l1 = rng.range(50.0, 220.0);
                let l2 = rng.range(50.0, 220.0);
                let a1 = rng.range(0.0, 360.0f32).to_radians();
                let turn = rng.range(60.0, 140.0f32).to_radians() * if rng.chance(0.5) { 1.0 } else { -1.0 };
                let p1 = c + vec2(a1.cos(), a1.sin()) * l1;
                let p2 = p1 + vec2((a1 + turn).cos(), (a1 + turn).sin()) * l2;
                ("corner", Want::Is(ShapeKind::Path), hooks(hand(&[c, p1, p2], rng, wob.min(1.2)), rng))
            }
            7 => {
                // Handwriting: loops moving along a line (cursive "l", "e").
                let h = rng.range(12.0, 40.0);
                let loops = 2.0 + (rng.f() * 4.0).floor();
                let ideal: Vec<Pos2> = (0..=200).map(|i| {
                    let t = i as f32 / 200.0 * TAU * loops;
                    c + vec2(t * h * 0.35 - h * 0.5 * t.sin(), -h * 0.5 * (1.0 - t.cos()))
                }).collect();
                ("cursive", Want::Nothing, hand(&ideal, rng, 0.5))
            }
            8 => {
                // A spiral.
                let turns = rng.range(1.6, 3.0);
                let r0 = rng.range(5.0, 20.0);
                let r1 = rng.range(50.0, 120.0);
                let ideal: Vec<Pos2> = (0..=200).map(|i| {
                    let u = i as f32 / 200.0;
                    let t = u * TAU * turns;
                    c + vec2(t.cos(), t.sin()) * (r0 + (r1 - r0) * u)
                }).collect();
                ("spiral", Want::Nothing, hand(&ideal, rng, 0.8))
            }
            9 => {
                // A smooth curve: an arc (a C or U) or an S.
                let r = rng.range(40.0, 160.0);
                let ideal: Vec<Pos2> = if rng.chance(0.5) {
                    let span = rng.range(100.0, 220.0f32).to_radians();
                    let t0 = rng.range(0.0, TAU);
                    (0..=80).map(|i| {
                        let t = t0 + span * i as f32 / 80.0;
                        c + vec2(t.cos(), t.sin()) * r
                    }).collect()
                } else {
                    (0..=80).map(|i| {
                        let u = i as f32 / 80.0;
                        c + vec2(u * r * 2.0, (u * TAU).sin() * r * 0.45)
                    }).collect()
                };
                ("curve", Want::Nothing, hand(&ideal, rng, 0.8))
            }
            10 => {
                // A circle gone round twice.
                let r = rng.range(30.0, 120.0);
                let laps = rng.range(1.75, 2.3);
                let ideal: Vec<Pos2> = (0..=200).map(|i| {
                    let t = TAU * laps * i as f32 / 200.0;
                    c + vec2(t.cos(), t.sin()) * (r * (1.0 + 0.04 * (t * 0.5).sin()))
                }).collect();
                ("twice round", Want::Nothing, hand(&ideal, rng, 1.0))
            }
            _ => {
                // A short handwriting stroke ("l", "1", "-") held at its end.
                let len = rng.range(10.0, 26.0);
                let ang = rng.range(0.0, 360.0f32).to_radians();
                let ideal = vec![c, c + vec2(ang.cos(), ang.sin()) * len];
                ("letter stroke", Want::Nothing, hand(&ideal, rng, 0.4))
            }
        }
    }

    pub(super) const KINDS: usize = 12;

    /// For each kind: (name, right, total, what came out wrong and how often).
    pub(super) fn score(per_kind: usize, seed: u64) -> Vec<(&'static str, usize, usize, Vec<(String, usize)>)> {
        let mut out = Vec::new();
        for kind in 0..KINDS {
            let mut rng = Rng::new(seed + kind as u64 * 7919);
            let mut right = 0;
            let mut name = "";
            let mut wrong: std::collections::BTreeMap<String, usize> = Default::default();
            for _ in 0..per_kind {
                let (n, want, pts) = sample(kind, &mut rng);
                name = n;
                let got = recognize(&pts).map(|(k, _)| k);
                if accepts(want, got) {
                    right += 1;
                } else {
                    *wrong.entry(format!("{got:?}")).or_default() += 1;
                }
            }
            out.push((name, right, per_kind, wrong.into_iter().collect()));
        }
        out
    }

    /// Print the score of each kind: cargo test --lib shapes::corpus::report -- --ignored --nocapture
    #[test]
    #[ignore]
    fn report() {
        for (name, right, total, wrong) in score(400, 1) {
            println!("{name:>14}: {:5.1}%  {wrong:?}", 100.0 * right as f32 / total as f32);
        }
    }

    /// Each kind of shape is recognised at least 93 times in 100 (most nearly always), and
    /// handwriting, curves, spirals and loops gone round twice are left alone 98 times in 100.
    #[test]
    fn hand_drawn_shapes_are_recognised() {
        for (name, right, total, wrong) in score(250, 7) {
            let rate = right as f32 / total as f32;
            let need = match name {
                "cursive" | "spiral" | "curve" | "twice round" | "letter stroke" => 0.98,
                "line" | "circle" | "ellipse" => 0.98,
                _ => 0.93,
            };
            assert!(rate >= need, "{name}: {:.1}% right, wrong: {wrong:?}", rate * 100.0);
        }
    }
}

#[cfg(test)]
mod corpus_picture {
    use super::corpus::*;

    /// Draws a few of each kind into an SVG (path given by PEN_NOTES_CORPUS_SVG), to look at.
    #[test]
    #[ignore]
    fn picture() {
        let Ok(path) = std::env::var("PEN_NOTES_CORPUS_SVG") else { return };
        let mut svg = String::from("<svg xmlns='http://www.w3.org/2000/svg' width='2400' height='1800' style='background:white'>");
        for kind in 0..KINDS {
            let mut rng = Rng::new(1 + kind as u64 * 7919);
            for j in 0..6 {
                let (name, _, pts) = sample(kind, &mut rng);
                let got = super::recognize(&pts).map(|(k, _)| k.name()).unwrap_or("-");
                let (min, max) = pts.iter().fold((egui::pos2(f32::MAX, f32::MAX), egui::pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
                let s = 130.0 / (max - min).max_elem().max(1.0);
                let ox = 20.0 + j as f32 * 200.0 + (kind / 6) as f32 * 1200.0;
                let oy = 20.0 + (kind % 6) as f32 * 290.0;
                let d: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", ox + (p.x - min.x) * s, oy + 20.0 + (p.y - min.y) * s)).collect();
                svg += &format!("<polyline fill='none' stroke='black' stroke-width='1.5' points='{}'/>", d.join(" "));
                svg += &format!("<text x='{}' y='{}' font-size='13' font-family='sans-serif'>{} → {}</text>", ox, oy + 175.0, name, got);
            }
        }
        svg += "</svg>";
        std::fs::write(path, svg).unwrap();
    }
}

#[cfg(test)]
mod editing {
    use super::*;
    use egui::Rect;

    #[test]
    fn clean_shapes_can_be_reshaped_and_handwriting_cannot() {
        // A line: its two ends.
        assert_eq!(editable(&[pos2(0.0, 0.0), pos2(100.0, 0.0)]), Some(Editable::Points { vertices: vec![0, 1], closed: false }));
        // A rectangle: by its box, level or turned (the box turns with it). Four corners that
        // aren't at right angles: by its corners.
        let rect = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 50.0), pos2(0.0, 50.0), pos2(0.0, 0.0)];
        assert_eq!(editable(&rect), Some(Editable::Box { u: vec2(1.0, 0.0) }));
        let turned = super::corpus::rotate(&rect, pos2(50.0, 25.0), 20.0);
        let mut turned = turned;
        turned[4] = turned[0];
        match editable(&turned) {
            Some(Editable::Box { u }) => assert!((u.y.atan2(u.x).to_degrees().abs() - 20.0).abs() < 0.01, "{u:?}"),
            other => panic!("{other:?}"),
        }
        let skewed = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(120.0, 50.0), pos2(0.0, 50.0), pos2(0.0, 0.0)];
        assert_eq!(editable(&skewed), Some(Editable::Points { vertices: vec![0, 1, 2, 3], closed: true }));
        // A triangle and a path of straight pieces: by their corners.
        let tri = [pos2(0.0, 0.0), pos2(80.0, 10.0), pos2(30.0, 70.0), pos2(0.0, 0.0)];
        assert_eq!(editable(&tri), Some(Editable::Points { vertices: vec![0, 1, 2], closed: true }));
        let path = [pos2(0.0, 0.0), pos2(50.0, 50.0), pos2(100.0, 0.0)];
        assert_eq!(editable(&path), Some(Editable::Points { vertices: vec![0, 1, 2], closed: false }));
        // Every shape the pen snaps to can be reshaped.
        for raw in [
            (0..=80).map(|i| { let t = i as f32 / 80.0 * std::f32::consts::TAU; pos2(200.0 + 60.0 * t.cos(), 200.0 + 58.0 * t.sin()) }).collect::<Vec<_>>(),
            (0..=80).map(|i| { let t = i as f32 / 80.0 * std::f32::consts::TAU; pos2(200.0 + 100.0 * t.cos(), 200.0 + 45.0 * t.sin()) }).collect(),
        ] {
            let (_, shape) = recognize(&raw).unwrap();
            assert_eq!(editable(&shape), Some(Editable::Box { u: vec2(1.0, 0.0) }));
        }
        // Handwriting is not a shape: many points close together, or a loop that isn't an ellipse.
        let ink: Vec<Pos2> = (0..60).map(|i| pos2(i as f32 * 1.5, (i as f32 * 0.4).sin() * 8.0)).collect();
        assert_eq!(editable(&ink), None);
        let mut blob: Vec<Pos2> = (0..60).map(|i| { let t = i as f32 / 60.0 * std::f32::consts::TAU; pos2(t.cos() * (40.0 + (3.0 * t).sin() * 12.0), t.sin() * 40.0) }).collect();
        blob.push(blob[0]);
        assert_eq!(editable(&blob), None);
        // A short dash of a few points stays ink.
        assert_eq!(editable(&[pos2(0.0, 0.0), pos2(2.0, 0.5), pos2(4.0, 1.0)]), None);
    }

    #[test]
    fn corners_and_sides_pull_the_box() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
        // The bottom-right corner: the top-left stays.
        assert_eq!(pull_box(r, 2, pos2(150.0, 80.0), 4.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(150.0, 80.0)));
        // The left side: only the left edge moves.
        assert_eq!(pull_box(r, 7, pos2(-20.0, 999.0), 4.0), Rect::from_min_max(pos2(-20.0, 0.0), pos2(100.0, 50.0)));
        // Pulled past the other side, it stops at the smallest size instead of turning over.
        assert_eq!(pull_box(r, 5, pos2(-50.0, 0.0), 4.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(4.0, 50.0)));
        // Stretching keeps the points in place within the box.
        let pts = [pos2(0.0, 0.0), pos2(100.0, 50.0), pos2(50.0, 25.0)];
        let to = Rect::from_min_max(pos2(10.0, 10.0), pos2(210.0, 110.0));
        assert_eq!(stretch(&pts, r, to), vec![pos2(10.0, 10.0), pos2(210.0, 110.0), pos2(110.0, 60.0)]);
        // An even pull: twice as far from the opposite corner, twice the size.
        assert!((pull_corner_evenly(r, 2, pos2(200.0, 100.0)) - 2.0).abs() < 1e-4);
        assert!((pull_corner_evenly(r, 0, pos2(-100.0, -50.0)) - 2.0).abs() < 1e-4);
        // A corner of a closed shape: the first and the last point move together.
        let tri = [pos2(0.0, 0.0), pos2(80.0, 10.0), pos2(30.0, 70.0), pos2(0.0, 0.0)];
        let moved = move_vertex(&tri, 0, pos2(-10.0, -10.0), true);
        assert_eq!(moved[0], pos2(-10.0, -10.0));
        assert_eq!(moved[3], pos2(-10.0, -10.0));
        assert_eq!(&moved[1..3], &tri[1..3]);
    }

    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn a_turned_box_is_pulled_along_its_own_sides() {
        let rect = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 50.0), pos2(0.0, 50.0), pos2(0.0, 0.0)];
        let turned = rotate_points(&rect, pos2(50.0, 25.0), 30f32.to_radians());
        let Some(Editable::Box { u }) = editable(&turned) else { panic!() };
        // In its own frame it's 100 by 50 again.
        let b = frame_bounds(&turned, u);
        assert!((b.width() - 100.0).abs() < 1e-3 && (b.height() - 50.0).abs() < 1e-3);
        let handles = frame_handles(b, u);
        for (h, c) in handles.iter().take(4).zip(&turned[..4]) {
            assert!(near(*h, *c), "{h:?} {c:?}");
        }
        // Its right side pulled out by 40 along the width: 140 by 50, still turned, the left
        // side where it was.
        let q = handles[5] + u * 40.0;
        let nb = pull_box(b, 5, to_frame(q, u), 4.0);
        let out = stretch_in_frame(&turned, u, b, nb);
        let Some(Editable::Box { u: u2 }) = editable(&out) else { panic!() };
        assert!(near(u2.to_pos2(), u.to_pos2()));
        let b2 = frame_bounds(&out, u);
        assert!((b2.width() - 140.0).abs() < 1e-3 && (b2.height() - 50.0).abs() < 1e-3);
        assert!(near(out[0], turned[0]) && near(out[3], turned[3]));
    }

    #[test]
    fn turning_settles_level_near_a_right_angle() {
        let deg = |d: f32| d.to_radians();
        // Handwriting: the turn itself settles on 0 or 90 degrees.
        assert!((snap_turn(deg(2.5), 0.0)).abs() < 1e-6);
        assert!((snap_turn(deg(88.0), 0.0) - deg(90.0)).abs() < 1e-6);
        assert!((snap_turn(deg(30.0), 0.0) - deg(30.0)).abs() < 1e-6);
        // A shape turned by 30 degrees comes back level when turned back by about 30.
        assert!((snap_turn(deg(-28.0), deg(30.0)) - deg(-30.0)).abs() < 1e-6);
        assert!((snap_turn(deg(-20.0), deg(30.0)) - deg(-20.0)).abs() < 1e-6);
        // Turning round a point.
        let p = rotate_points(&[pos2(10.0, 0.0)], pos2(0.0, 0.0), deg(90.0));
        assert!(near(p[0], pos2(0.0, 10.0)));
    }

    fn anchors(shapes: &[&[Pos2]]) -> Anchors {
        let mut a = Anchors::default();
        for s in shapes {
            a.add(s);
        }
        a
    }

    #[test]
    fn a_new_line_joins_the_shapes_it_starts_or_ends_at() {
        let upright = [pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let flat = [pos2(200.0, 50.0), pos2(400.0, 50.0)];
        let a = anchors(&[&upright, &flat]);
        // Drawn from near the foot of the upright line: it moves there, still level.
        let line = [pos2(104.0, 103.0), pos2(250.0, 103.0)];
        assert_eq!(join_shape(ShapeKind::Line, &line, &a, 6.0), vec![pos2(100.0, 100.0), pos2(246.0, 100.0)]);
        // From near the side of the level line: onto it (a T).
        let stem = [pos2(300.0, 54.0), pos2(300.0, 150.0)];
        assert_eq!(join_shape(ShapeKind::Line, &stem, &a, 6.0), vec![pos2(300.0, 50.0), pos2(300.0, 146.0)]);
        // Both ends near something: stretched between them.
        let bridge = [pos2(103.0, 2.0), pos2(198.0, 52.0)];
        let j = join_shape(ShapeKind::Line, &bridge, &a, 6.0);
        assert!(near(j[0], pos2(100.0, 0.0)) && near(j[1], pos2(200.0, 50.0)), "{j:?}");
        // Far from everything: as drawn. Circles never move.
        let lone = [pos2(500.0, 500.0), pos2(600.0, 500.0)];
        assert_eq!(join_shape(ShapeKind::Line, &lone, &a, 6.0), lone.to_vec());
        let ring: Vec<Pos2> = (0..=40).map(|i| { let t = i as f32 / 40.0 * std::f32::consts::TAU; pos2(102.0 + 20.0 * t.cos(), 100.0 + 20.0 * t.sin()) }).collect();
        assert_eq!(join_shape(ShapeKind::Circle, &ring, &a, 6.0), ring);
        // A rectangle moves so its nearest corner meets the line's end.
        let rect = [pos2(403.0, 53.0), pos2(480.0, 53.0), pos2(480.0, 120.0), pos2(403.0, 120.0), pos2(403.0, 53.0)];
        let r = join_shape(ShapeKind::Rectangle, &rect, &a, 6.0);
        assert!(near(r[0], pos2(400.0, 50.0)) && near(r[4], pos2(400.0, 50.0)) && near(r[2], pos2(477.0, 117.0)));
        // Pulling a line's end: the end joins, the start stays.
        let pulled = join_end(ShapeKind::Line, &[pos2(0.0, 200.0), pos2(97.0, 98.0)], &a, 6.0);
        assert_eq!(pulled[0], pos2(0.0, 200.0));
        assert!(near(pulled[1], pos2(100.0, 100.0)));
        // Handwriting is no anchor.
        let ink: Vec<Pos2> = (0..60).map(|i| pos2(i as f32 * 1.5, 300.0 + (i as f32 * 0.4).sin() * 8.0)).collect();
        assert!(anchors(&[&ink]).points.is_empty());
    }

    /// The drawing of the joined shapes: a long level line, an upright line standing on its
    /// left end, a stem hanging from its middle (a T) and a rectangle hanging from its right end.
    fn drawing() -> Vec<Vec<Pos2>> {
        vec![
            vec![pos2(0.0, 100.0), pos2(300.0, 100.0)],
            vec![pos2(0.0, 100.0), pos2(0.0, 0.0)],
            vec![pos2(150.0, 100.0), pos2(150.0, 200.0)],
            vec![pos2(250.0, 100.0), pos2(300.0, 100.0), pos2(300.0, 160.0), pos2(250.0, 160.0), pos2(250.0, 100.0)],
            // Far away: not joined.
            vec![pos2(500.0, 500.0), pos2(600.0, 500.0)],
        ]
    }

    #[test]
    fn shapes_that_meet_are_one_drawing() {
        let d = drawing();
        let j = Joined::new(&d, JOIN_TOL);
        assert_eq!(j.group_of(2), vec![0, 1, 2, 3]);
        assert_eq!(j.group_of(4), vec![4]);
        // The level line's left end and the upright line's foot are one joint; so are its right
        // end and the rectangle's corner.
        let left = j.joint_of(0, 0).unwrap();
        assert_eq!(j.joint_of(1, 0), Some(left));
        assert_eq!(j.joint_of(0, 1), j.joint_of(3, 1));
        // The stem and the rectangle's other top corner stand on the level line.
        let stem = j.joint_of(2, 0).unwrap();
        let corner = j.joint_of(3, 0).unwrap();
        let on: Vec<usize> = j.on_side.iter().map(|o| o.0).collect();
        assert!(on.contains(&stem) && on.contains(&corner));
        // Sides: one per line, four for the rectangle.
        assert_eq!(j.sides.len(), 1 + 1 + 1 + 4 + 1);
    }

    #[test]
    fn moving_a_joint_keeps_the_shapes_joined() {
        let d = drawing();
        let j = Joined::new(&d, JOIN_TOL);
        // The level line's left end goes up by 20: the upright line's foot goes with it, the
        // stem keeps its place halfway along the line (it tilts with it).
        let left = j.joint_of(0, 0).unwrap();
        let out = j.moved(&d, &[(left, pos2(0.0, 80.0))]);
        assert_eq!(out[0][0], pos2(0.0, 80.0));
        assert_eq!(out[1][0], pos2(0.0, 80.0));
        assert!(near(out[2][0], pos2(150.0, 90.0)), "{:?}", out[2][0]);
        assert_eq!(out[2][1], pos2(150.0, 200.0));
        assert_eq!(out[4], d[4]);
        // The stem's foot dragged sideways (and off the line): it slides along the line.
        let stem = j.joint_of(2, 0).unwrap();
        let out = j.moved(&d, &[(stem, pos2(100.0, 130.0))]);
        assert!(near(out[2][0], pos2(100.0, 100.0)));
        assert_eq!(out[0], d[0]);
        // The rectangle's bottom side moved down: both its corners go, it stays closed.
        let (b0, b1) = (j.joint_of(3, 2).unwrap(), j.joint_of(3, 3).unwrap());
        let out = j.moved(&d, &[(b0, pos2(300.0, 190.0)), (b1, pos2(250.0, 190.0))]);
        assert_eq!(out[3], vec![pos2(250.0, 100.0), pos2(300.0, 100.0), pos2(300.0, 190.0), pos2(250.0, 190.0), pos2(250.0, 100.0)]);
        // Moving the rectangle's top-left corner (on the line) moves the first point and the
        // last one that closes it.
        let tl = j.joint_of(3, 0).unwrap();
        let out = j.moved(&d, &[(tl, pos2(220.0, 100.0))]);
        assert_eq!((out[3][0], out[3][4]), (pos2(220.0, 100.0), pos2(220.0, 100.0)));
    }
}
