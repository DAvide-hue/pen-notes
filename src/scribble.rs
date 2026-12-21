//! Scribble to erase: going back and forth with the pen over some writing, the way you would
//! scratch it out on paper, erases the writing (and the scribble).
//!
//! Two questions, in turn.
//!
//! **Is the stroke scratching something out?** It must zig-zag: turn back on itself at least four
//! times along one direction, each time having gone a good part of the way across (the runs
//! between the turns are its "passes"). Then what lies under it must show that it's a scribble
//! and not writing or drawing that happens to touch other ink:
//! - writing (a letter, a word, a curve) that the passes cut through, mostly inside the ground the
//!   scribble covers, filling a good part of it; but not a letter the new stroke follows, close
//!   by and the same way round (going over it again to make it clearer), and not ink only its
//!   turns reach (the first letter of the next word); a dense scribble is never mistaken for
//!   writing gone over again;
//! - or, with nothing but straight lines under it, a dense scribble made for them: as long as the
//!   line it scratches out and with its passes close together (a little less close over several
//!   strokes it runs along: the letters of a printed word). A spring drawn as a zig-zag or as
//!   loops along a line, or an "m" written across a minus sign, crosses the line too, but its
//!   passes are far apart, or it's much longer than the line, or it starts and ends on the line
//!   (a spring is hooked onto what it joins).
//! - Dots and other tiny marks are never enough on their own: an "m" written where a stray dot or
//!   an accent already is stays writing.
//!
//! **What goes?** Everything mostly under it: writing that reaches out of the scribbled ground a
//! little (the top of an l, the tail of a g) goes whole, and so does writing the passes cut
//! through again and again from end to end though much of it sticks out (a word scribbled out
//! with a narrow scribble), and the rest of a word written in pieces (a piece that starts where a
//! piece going ends). The small marks that belong to it (the dot of an i, the bar of a t, an
//! accent: over it, and with no other writing nearer under them) go even when the scribble
//! didn't reach them. Ink that only pokes into it (the tail of a g from the line above) stays.
//! Straight strokes need more care:
//! - a straight stroke the passes run along (going back and forth over a fraction bar) goes when
//!   it's well inside the scribble, closely covered, with passes on both sides of it;
//! - a level line that only the scribble's turns reach never goes: an "m" written just over a
//!   fraction bar with its feet through it, or a numerator scratched out down to its bar, leaves
//!   the bar;
//! - other straight strokes go when they're closely covered and the passes cross them.

use crate::model::{Brush, Stroke};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The fewest turns back for a zig-zag.
const MIN_TURNS: usize = 4;
/// With nothing but straight lines under it, the passes must be this close together (how far the
/// scribble moves along per pass, against how far each pass goes).
const DENSE: f32 = 0.18;

/// The strokes in `strokes` that `s` scribbles out (in order), or `None` when `s` is not a
/// scribble over ink.
pub fn scratched_out(s: &Stroke, strokes: &[Stroke]) -> Option<Vec<usize>> {
    let sc = Scribble::new(s)?;
    let under: Vec<Under> = strokes.iter().enumerate().filter_map(|(i, o)| sc.under(i, o)).collect();
    sc.decide(&under, strokes)
}

/// What the scribble test sees, for working out why a test scene goes wrong.
#[cfg(test)]
pub fn explain(s: &Stroke, strokes: &[Stroke], targets: &[usize]) -> String {
    let Some(sc) = Scribble::new(s) else { return "not a zig-zag".into() };
    let under: Vec<Under> = strokes.iter().enumerate().filter_map(|(i, o)| sc.under(i, o)).collect();
    let taken: Vec<&Under> = under.iter().filter(|u| u.taken).collect();
    let writing: Vec<&Under> = taken.iter().copied().filter(|u| u.kind == Kind::Writing && (!u.at_turns || u.inside >= 0.8) && u.crossings >= 2).collect();
    let mut out = format!(
        "passes {} spacing {:.2} filled {:.2} traced {:.2?} writing {}\n",
        sc.passes,
        sc.spacing(),
        sc.filled(&taken.iter().copied().filter(|u| u.kind != Kind::Dot).collect::<Vec<_>>()),
        sc.tracing(&taken.iter().copied().filter(|u| u.kind != Kind::Dot).collect::<Vec<_>>()),
        writing.len()
    );
    for u in &under {
        out += &format!(
            "  {}{:>3} {:?} inside {:.2} wide {:.2} near {:.2} over {} cross {} turns {} run {:.2} taken {}\n",
            if targets.contains(&u.index) { "*" } else { " " },
            u.index,
            u.kind,
            u.inside,
            u.wide,
            u.near,
            u.over,
            u.crossings,
            u.at_turns,
            sc.within_run(&u.q),
            u.taken
        );
    }
    out
}

/// The scribble's line and its shape.
struct Scribble {
    /// Evenly spread points, about 1.5 pt apart.
    pts: Vec<Pos2>,
    /// `swing`: the way the pen goes back and forth; `drift`: the way the scribble moves along.
    swing: Vec2,
    drift: Vec2,
    /// Which pass each piece of the line is in.
    pass_of: Vec<usize>,
    passes: usize,
    s_lo: f32,
    s_hi: f32,
    d_lo: f32,
    d_hi: f32,
    hull: Vec<Pos2>,
    /// How far around the scribbled ground ink still counts as under it (the top of an l).
    margin: f32,
    /// How close to the scribble's line ink counts as covered (plus half the ink's width).
    reach: f32,
    /// Going round and round (a word circled twice) rather than moving along.
    circling: bool,
    width: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// A dot, an accent: tiny.
    Dot,
    /// Writing, a curve, a drawing.
    Writing,
    /// A straight stroke the passes run along.
    Along,
    /// A straight stroke the passes cross.
    Across,
}

/// A stroke near the scribble, and how the scribble lies over it.
struct Under {
    index: usize,
    kind: Kind,
    /// Its points, evenly spread.
    q: Vec<Pos2>,
    /// The share of it inside the scribbled ground, and within its margin.
    inside: f32,
    wide: f32,
    /// The share of it close to the scribble's line.
    near: f32,
    /// How many passes come close to it (kept for `explain`), and how many times the scribble
    /// crosses it (up to 8).
    #[cfg_attr(not(test), allow(dead_code))]
    over: usize,
    crossings: usize,
    /// Only the scribble's turns reach it: it lies at one end of the swing.
    at_turns: bool,
    /// The scribble goes over it.
    taken: bool,
}

impl Scribble {
    fn new(s: &Stroke) -> Option<Scribble> {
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
        let (swing, drift, turns) = if turns_v.len() > turns_u.len() { (v, u, turns_v) } else { (u, v, turns_u) };
        let pass_of: Vec<usize> = (0..pts.len() - 1).map(|i| turns.partition_point(|&t| t <= i)).collect();
        let (s_lo, s_hi) = extent(&pts, swing);
        let (d_lo, d_hi) = extent(&pts, drift);
        let wander: f32 = pts.windows(2).map(|w| (w[1] - w[0]).dot(drift).abs()).sum();
        let circling = wander > 2.0 * (d_hi - d_lo).max(1.0);
        let hull = convex_hull(&pts);
        let thick = (s_hi - s_lo).min(d_hi - d_lo);
        Some(Scribble {
            passes: turns.len() + 1,
            margin: (0.3 * thick).clamp(1.5, 10.0),
            reach: 3.5 + s.width,
            width: s.width,
            pts,
            swing,
            drift,
            pass_of,
            s_lo,
            s_hi,
            d_lo,
            d_hi,
            hull,
            circling,
        })
    }

    /// The way the writing under the scribble runs, and how far the scribble reaches along it:
    /// the longer of its two extents (along the passes when going side to side over a word,
    /// along the way it moves when going up and down along it).
    fn writing_way(&self) -> (Vec2, f32, f32) {
        if self.s_hi - self.s_lo >= self.d_hi - self.d_lo { (self.swing, self.s_lo, self.s_hi) } else { (self.drift, self.d_lo, self.d_hi) }
    }

    /// The share of these points within the scribble's reach along the line of writing (the rest
    /// of a word scribbled out to its middle lies further along).
    fn within_run(&self, q: &[Pos2]) -> f32 {
        let (way, lo, hi) = self.writing_way();
        let slack = self.margin;
        q.iter().filter(|p| (lo - slack..=hi + slack).contains(&p.to_vec2().dot(way))).count() as f32 / q.len().max(1) as f32
    }

    /// How far the scribble moves along per pass, against how far each pass goes: small when the
    /// passes are close together.
    fn spacing(&self) -> f32 {
        (self.d_hi - self.d_lo) / self.passes as f32 / (self.s_hi - self.s_lo).max(1.0)
    }

    /// Where the scribble is, a little beyond its margin.
    fn area(&self) -> Rect {
        let (lo, hi) = self.pts.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
        Rect::from_min_max(lo, hi).expand(self.reach + self.margin)
    }

    fn under(&self, index: usize, other: &Stroke) -> Option<Under> {
        if other.points.is_empty() || !self.area().intersects(other.bounds()) {
            return None;
        }
        // Evenly spread points, so a long stroke drawn with the ruler (two points) or slowly
        // (many) counts by its length.
        let q = spread(&other.points.iter().map(|p| pos2(p.x, p.y)).collect::<Vec<_>>());
        let n = q.len() as f32;
        let close = self.reach + other.width * 0.5;
        let band = 0.25 * (self.s_hi - self.s_lo);
        let (mut inside, mut wide, mut near, mut low, mut high) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut over = vec![false; self.passes];
        for &p in &q {
            if in_hull(&self.hull, p) {
                inside += 1.0;
                wide += 1.0;
            } else if distance_to_outline(&self.hull, p) <= self.margin {
                wide += 1.0;
            }
            let mut best = f32::MAX;
            for (k, w) in self.pts.windows(2).enumerate() {
                let d = distance_to_segment(w[0], w[1], p);
                if d <= close {
                    over[self.pass_of[k]] = true;
                }
                best = best.min(d);
            }
            if best <= close {
                near += 1.0;
            }
            let t = p.to_vec2().dot(self.swing);
            if t < self.s_lo + band {
                low += 1.0;
            }
            if t > self.s_hi - band {
                high += 1.0;
            }
        }
        if wide == 0.0 && near == 0.0 {
            return None;
        }
        let (inside, wide, near) = (inside / n, wide / n, near / n);
        let over = over.iter().filter(|&&o| o).count();
        let at_turns = low / n >= 0.7 || high / n >= 0.7;
        let b = other.bounds();
        let crossings = crossings(&self.pts, &q);
        let kind = if b.width().max(b.height()) < 4.0 + other.width {
            Kind::Dot
        } else if let Some(dir) = straight(&q, other.width) {
            if dir.dot(self.swing).abs() >= 0.82 { Kind::Along } else { Kind::Across }
        } else {
            Kind::Writing
        };
        let taken = match kind {
            Kind::Dot => inside >= 0.6,
            // The passes run along it (back and forth over a fraction bar): passes on both sides
            // of it, and the scribble moving across it rather than circling it.
            Kind::Along => {
                let at = q.iter().map(|p| p.to_vec2().dot(self.drift)).sum::<f32>() / n;
                let margin = (0.1 * (self.d_hi - self.d_lo)).max(3.0);
                let between = at > self.d_lo + margin && at < self.d_hi - margin;
                over >= 2 && (inside >= 0.75 || (wide >= 0.95 && inside >= 0.5)) && near >= 0.75 && between && (!self.circling || crossings >= 1)
            }
            // A level line only the turns reach is the bar under a numerator. Otherwise the passes
            // cross it, closely, so a wave across an axis leaves the axis.
            Kind::Across => {
                !(at_turns && straight(&q, other.width).is_some_and(|d| d.x.abs() >= 0.87))
                    && ((over >= 2 && wide >= 0.75 && near >= 0.7 && crossings >= 1) || (inside >= 0.9 && near >= 0.9))
            }
            // Mostly under the scribble (the top of an l may reach out of it), gone over by more
            // than one pass and crossed; or well inside it, crossed or not (a letter between two
            // passes); or crossed by most of the passes from end to end of it along the line of
            // writing, its tall letters and tails reaching well out of the scribble's band.
            Kind::Writing => {
                (over >= 2 && wide >= 0.55 && inside >= 0.15 && near >= 0.3 && crossings >= 1)
                    || (wide >= 0.8 && inside >= 0.5)
                    || (over * 2 >= self.passes && crossings >= 3 && near >= 0.3 && self.within_run(&q) >= 0.8)
            }
        };
        Some(Under { index, kind, q, inside, wide, near, over, crossings, at_turns, taken })
    }

    fn decide(&self, under: &[Under], strokes: &[Stroke]) -> Option<Vec<usize>> {
        let taken: Vec<&Under> = under.iter().filter(|u| u.taken).collect();
        // Writing the passes cut through: not only at their turns, unless it's all inside (the
        // first and last letters of a word scribbled out side to side).
        let writing: Vec<&Under> = taken.iter().copied().filter(|u| u.kind == Kind::Writing && (!u.at_turns || u.inside >= 0.8) && u.crossings >= 2).collect();
        let lines: Vec<&Under> = taken.iter().copied().filter(|u| matches!(u.kind, Kind::Along | Kind::Across) && !u.at_turns).collect();
        let scratched = if !writing.is_empty() {
            // It fills a good part of the scribble, and the new stroke doesn't run along it.
            let ink: Vec<&Under> = taken.iter().copied().filter(|u| u.kind != Kind::Dot).collect();
            self.filled(&ink) >= 0.4 && !self.traced(&ink)
        } else if !lines.is_empty() {
            // Nothing but lines: a dense scribble as long as they are, not a spring hooked onto
            // them at both ends. Several strokes it goes along (the letters of a printed word) are
            // as good as writing: there, a looser one will do.
            let along = lines.iter().filter(|u| u.kind == Kind::Along).count();
            let dense = if along >= 2 { 0.3 } else { DENSE };
            self.spacing() <= dense && self.fits(&lines) && !self.hooked()
        } else {
            false
        };
        if !scratched {
            return None;
        }
        let mut out: Vec<usize> = taken.iter().map(|u| u.index).collect();
        let thick = (self.s_hi - self.s_lo).min(self.d_hi - self.d_lo);
        let points = |s: &Stroke| -> Vec<Pos2> { s.points.iter().map(|p| pos2(p.x, p.y)).collect() };
        let gap = |a: &[Pos2], b: &[Pos2]| a.iter().flat_map(|p| b.iter().map(move |q| (*p - *q).length())).fold(f32::MAX, f32::min);
        // The rest of a word written in pieces: a piece that starts where a piece going ends (or
        // ends where one starts) and is partly under the scribble.
        let mut grew = true;
        while grew {
            grew = false;
            for u in under {
                if out.contains(&u.index) || (u.wide < 0.1 && u.near < 0.2) || u.kind == Kind::Dot {
                    continue;
                }
                let o = &strokes[u.index];
                let ends = [o.points[0], *o.points.last().unwrap()].map(|p| pos2(p.x, p.y));
                let joined = out.iter().any(|&j| {
                    let t = &strokes[j];
                    let reach = 1.5 + 0.5 * (t.width + o.width);
                    [t.points[0], *t.points.last().unwrap()].iter().any(|e| ends.iter().any(|p| (pos2(e.x, e.y) - *p).length() <= reach))
                });
                if joined {
                    out.push(u.index);
                    grew = true;
                }
            }
        }
        // The small marks of what goes: the dot of an i, the bar of a t, an accent. They go when
        // the nearest writing under them is going (other small marks don't count), and they're
        // over it, not further along the line of writing (a letter of the next word).
        let small = |s: &Stroke| {
            let (lo, hi) = s.points.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), p| (a.min(pos2(p.x, p.y)), b.max(pos2(p.x, p.y))));
            (hi - lo).max_elem() <= 0.9 * thick
        };
        let (writing_way, mut w_lo, mut w_hi) = self.writing_way();
        let mut near_area = self.area();
        for &i in out.iter().filter(|&&i| !small(&strokes[i])) {
            near_area = near_area.union(strokes[i].bounds());
            let (lo, hi) = extent(&points(&strokes[i]), writing_way);
            (w_lo, w_hi) = (w_lo.min(lo), w_hi.max(hi));
        }
        let near_area = near_area.expand(0.5 * thick);
        let mut marks = Vec::new();
        for (i, o) in strokes.iter().enumerate() {
            if out.contains(&i) || o.points.is_empty() || !small(o) || !near_area.intersects(o.bounds()) {
                continue;
            }
            let along = o.bounds().center().to_vec2().dot(writing_way);
            if along < w_lo || along > w_hi {
                continue;
            }
            let q = points(o);
            // A mark belongs to the writing under it (an i to its dot, a letter to its accent; a t
            // goes down from its bar): only ink level with it or lower on the page counts.
            let top = o.bounds().center().y - 0.5 * o.width;
            let (mut going, mut staying) = (f32::MAX, f32::MAX);
            for (j, other) in strokes.iter().enumerate() {
                if j == i || other.points.is_empty() || !other.bounds().expand(thick).intersects(o.bounds()) {
                    continue;
                }
                let below: Vec<Pos2> = points(other).into_iter().filter(|p| p.y >= top).collect();
                if below.is_empty() {
                    continue;
                }
                if out.contains(&j) {
                    going = going.min(gap(&q, &below));
                } else if !small(other) {
                    staying = staying.min(gap(&q, &below));
                }
            }
            if going <= thick && going <= staying {
                marks.push(i);
            }
        }
        out.extend(marks);
        out.sort_unstable();
        Some(out)
    }

    /// How much of the scribble's run (along its drift) has this ink under it.
    fn filled(&self, ink: &[&Under]) -> f32 {
        let span = (self.d_hi - self.d_lo).max(1.0);
        let bins = ((span / 2.0).ceil() as usize).clamp(4, 60);
        let mut hit = vec![false; bins];
        for u in ink {
            for p in &u.q {
                if !in_hull(&self.hull, *p) && distance_to_outline(&self.hull, *p) > self.margin {
                    continue;
                }
                let t = ((p.to_vec2().dot(self.drift) - self.d_lo) / span * bins as f32).floor();
                if t >= 0.0 && (t as usize) < bins {
                    hit[t as usize] = true;
                }
            }
        }
        hit.iter().filter(|&&h| h).count() as f32 / bins as f32
    }

    /// Both ends of the stroke are halfway across its swing, where a spring or a wave drawn from
    /// one thing to another starts and ends; a scribble starts and ends at the tips of its passes,
    /// or anywhere.
    fn hooked(&self) -> bool {
        let mid = 0.5 * (self.s_lo + self.s_hi);
        let off = |p: Pos2| (p.to_vec2().dot(self.swing) - mid).abs() / (self.s_hi - self.s_lo).max(1.0);
        off(self.pts[0]) <= 0.15 && off(*self.pts.last().unwrap()) <= 0.15
    }

    /// Lines only: they reach across most of the scribble, the way it moves along for lines it
    /// crosses (a minus sign scribbled out end to end), the way it swings for lines it runs along
    /// (a fraction bar gone over back and forth).
    fn fits(&self, lines: &[&Under]) -> bool {
        lines.iter().any(|u| {
            let dir = if u.kind == Kind::Across { self.drift } else { self.swing };
            let (lo, hi) = extent(&u.q, dir);
            let (s0, s1) = if u.kind == Kind::Across { (self.d_lo, self.d_hi) } else { (self.s_lo, self.s_hi) };
            (hi.min(s1) - lo.max(s0)) >= 0.6 * (s1 - s0)
        })
    }

    /// Going over a letter again to make it clearer, rather than scratching it out: the new stroke
    /// runs along the ink, close by and the same way round, for most of its length, and most of
    /// the ink has it running along. A scribble's passes may lie along the downstrokes of the
    /// letters under them, but go up as often as down, and turn where the letters don't.
    fn traced(&self, ink: &[&Under]) -> bool {
        // Writing has its strokes well apart; a dense scribble is never writing.
        if self.spacing() <= 0.2 {
            return false;
        }
        let (new_on_ink, ink_followed) = self.tracing(ink);
        new_on_ink >= 0.5 && ink_followed >= 0.5
    }

    /// The shares `traced` looks at: of the new stroke running along the ink, and of the ink with
    /// the new stroke running along it.
    fn tracing(&self, ink: &[&Under]) -> (f32, f32) {
        let tight = 1.5 + self.width;
        let tangent = |p: &[Pos2], k: usize| (p[(k + 1).min(p.len() - 1)] - p[k.saturating_sub(1)]).normalized();
        // The share of the points of `a` with a point of `b` close by, going the same way.
        let along = |a: &[&[Pos2]], b: &[&[Pos2]]| {
            let (mut all, mut same) = (0, 0);
            for pa in a {
                for k in 0..pa.len() {
                    all += 1;
                    let mut best = (f32::MAX, 0.0f32);
                    for pb in b {
                        for (j, c) in pb.iter().enumerate() {
                            let d = (*c - pa[k]).length();
                            if d < best.0 && d <= tight {
                                best = (d, tangent(pb, j).dot(tangent(pa, k)));
                            }
                        }
                    }
                    if best.0 <= tight && best.1 >= 0.8 {
                        same += 1;
                    }
                }
            }
            same as f32 / all.max(1) as f32
        };
        let ink: Vec<&[Pos2]> = ink.iter().map(|u| u.q.as_slice()).collect();
        (along(&[self.pts.as_slice()], &ink), along(&ink, &[self.pts.as_slice()]))
    }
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
    // Not wiggling along: a line of small handwriting is long and low too.
    (long >= 4.0 + width && c1 - c0 <= 1.5 + 0.5 * width + 0.12 * long && length(pts) <= 1.3 * long + 2.0).then_some(along)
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

/// How far `q` is from the outline of `hull`.
fn distance_to_outline(hull: &[Pos2], q: Pos2) -> f32 {
    let n = hull.len();
    (0..n).map(|i| distance_to_segment(hull[i], hull[(i + 1) % n], q)).fold(f32::MAX, f32::min)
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
