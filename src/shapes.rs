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

/// Douglas–Peucker: the corners of a path, within `tol`.
fn simplify(pts: &[Pos2], tol: f32) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], *pts.last().unwrap());
    let (mut far, mut idx) = (0.0, 0);
    for (i, p) in pts.iter().enumerate().skip(1).take(pts.len() - 2) {
        let d = dist_to_seg(*p, a, b);
        if d > far {
            far = d;
            idx = i;
        }
    }
    if far > tol {
        let mut left = simplify(&pts[..=idx], tol);
        let right = simplify(&pts[idx..], tol);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

/// Drop corners that are almost straight (the two sides nearly in line).
fn drop_flat_corners(v: &mut Vec<Pos2>, closed: bool, min_turn_deg: f32) {
    loop {
        let n = v.len();
        if n < if closed { 4 } else { 3 } {
            return;
        }
        let mut worst: Option<(usize, f32)> = None;
        let range: Vec<usize> = if closed { (0..n).collect() } else { (1..n - 1).collect() };
        for i in range {
            let a = v[(i + n - 1) % n];
            let b = v[i];
            let c = v[(i + 1) % n];
            let (d1, d2) = (b - a, c - b);
            if d1.length() < 1e-3 || d2.length() < 1e-3 {
                worst = Some((i, 0.0));
                break;
            }
            let turn = d1.normalized().dot(d2.normalized()).clamp(-1.0, 1.0).acos().to_degrees();
            if turn < min_turn_deg && worst.is_none_or(|w| turn < w.1) {
                worst = Some((i, turn));
            }
        }
        match worst {
            Some((i, _)) => {
                v.remove(i);
            }
            None => return,
        }
    }
}

fn mean_dist_to_polygon(pts: &[Pos2], poly: &[Pos2], closed: bool) -> f32 {
    let n = poly.len();
    let segs = if closed { n } else { n - 1 };
    pts.iter()
        .map(|p| (0..segs).map(|i| dist_to_seg(*p, poly[i], poly[(i + 1) % n])).fold(f32::INFINITY, f32::min))
        .sum::<f32>()
        / pts.len() as f32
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

/// What a rough stroke looks like it was meant to be, and the clean points for it.
/// `None` when it doesn't look like any shape.
pub fn recognize(raw: &[Pos2]) -> Option<(ShapeKind, Vec<Pos2>)> {
    if raw.len() < 2 {
        return None;
    }
    let total = length(raw);
    if total < 12.0 {
        return None;
    }
    let pts = resample(raw, 96);
    let (min, max) = pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let diag = (max - min).length().max(1.0);
    let (first, last) = (pts[0], *pts.last().unwrap());
    let chord = (last - first).length();

    // A straight line.
    let dev = pts.iter().map(|p| dist_to_seg(*p, first, last)).fold(0.0f32, f32::max);
    if chord > 0.6 * total && dev < 0.07 * chord.max(1.0) + 1.0 {
        let d = level(last - first);
        return Some((ShapeKind::Line, vec![first, first + d]));
    }

    let closed = chord < 0.22 * diag;
    if !closed {
        // An open path of straight pieces (a corner, a zig-zag, a tick, an arrow…).
        let mut v = simplify(&pts, 0.06 * diag);
        drop_flat_corners(&mut v, false, 22.0);
        if v.len() <= 6 && mean_dist_to_polygon(&pts, &v, false) < 0.035 * diag + 0.8 {
            return Some((if v.len() == 2 { ShapeKind::Line } else { ShapeKind::Path }, v));
        }
        return None;
    }

    // Closed: compare an ellipse with a polygon.
    let (c, u, a, b) = fit_ellipse(&pts);
    let e_err = ellipse_error(&pts, c, u, a, b) / diag;
    // Corners of the closed loop: split at the point farthest from the start, simplify each half.
    let far = (0..pts.len()).max_by(|&i, &j| (pts[i] - first).length().total_cmp(&(pts[j] - first).length())).unwrap_or(0);
    let tol = 0.055 * diag;
    let mut v = simplify(&pts[..=far], tol);
    v.pop();
    let mut back: Vec<Pos2> = pts[far..].to_vec();
    back.push(first);
    let mut half = simplify(&back, tol);
    half.pop();
    v.extend(half);
    drop_flat_corners(&mut v, true, 28.0);
    // Remove a corner made only by the stroke's two ends meeting.
    if v.len() > 3 {
        let n = v.len();
        let gap = (v[0] - v[n - 1]).length();
        if gap < 0.12 * diag {
            v.pop();
        }
    }
    let p_err = if v.len() >= 3 { mean_dist_to_polygon(&pts, &v, true) / diag } else { f32::INFINITY };

    let polygon_wins = v.len() >= 3 && v.len() <= 6 && p_err < e_err * 0.85;
    if !polygon_wins {
        // Ramanujan's perimeter: the stroke should go round about once, not scribble.
        let h = ((a - b) / (a + b)).powi(2);
        let perimeter = std::f32::consts::PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
        let laps = total / perimeter;
        if e_err > 0.06 || !(0.75..=1.45).contains(&laps) {
            return None;
        }
        let round = (a - b).abs() < 0.16 * a.max(b);
        if round {
            let r = (a + b) / 2.0;
            return Some((ShapeKind::Circle, ellipse_points(c, vec2(1.0, 0.0), r, r, first)));
        }
        // Level the ellipse when it is almost level.
        let ang = u.y.atan2(u.x).to_degrees();
        let u = if (ang.rem_euclid(90.0)) < LEVEL_SNAP_DEG || (ang.rem_euclid(90.0)) > 90.0 - LEVEL_SNAP_DEG {
            let r = (ang / 90.0).round() * 90.0;
            vec2(r.to_radians().cos(), r.to_radians().sin())
        } else {
            u
        };
        return Some((ShapeKind::Ellipse, ellipse_points(c, u, a, b, first)));
    }
    let outline: f32 = (0..v.len()).map(|i| (v[(i + 1) % v.len()] - v[i]).length()).sum();
    if p_err > 0.05 || !(0.75..=1.45).contains(&(total / outline.max(1.0))) {
        return None;
    }
    let (kind, mut out) = match v.len() {
        3 => (ShapeKind::Triangle, v),
        4 => {
            // Four corners near right angles: a rectangle.
            let right = (0..4).all(|i| {
                let a = v[(i + 3) % 4];
                let b = v[i];
                let c = v[(i + 1) % 4];
                let cos = (a - b).normalized().dot((c - b).normalized());
                cos.abs() < 0.3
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
    rotate_to_start(&mut out, first);
    out.push(out[0]);
    Some((kind, out))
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
