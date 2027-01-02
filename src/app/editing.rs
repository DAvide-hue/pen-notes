//! Changing what's on a page after it's drawn: selecting with a tap, the handles that move,
//! stretch and reshape the selection, and the small menus next to it (Cut, Copy, Duplicate,
//! Delete…; Paste and Select all where the page is touched and held).

use super::*;
use crate::shapes::{self, Editable};

/// How long a finger stays still on the page before it counts as touching and holding.
pub(super) use crate::resting::LONG_PRESS;
/// How far (screen points) from a handle a press still takes it: a fingertip, a pen tip; and
/// how near it must be to take it even inside a selection that could be moved instead.
const HANDLE_REACH_FINGER: f32 = 26.0;
const HANDLE_REACH_PEN: f32 = 18.0;
const HANDLE_ON: f32 = 12.0;
/// How far (screen points) a finger or pen may wander and still be tapping.
pub(super) const TAP_SLOP: f32 = 8.0;
/// How near (screen points) a tap must be to ink to pick it.
const TAP_REACH: f32 = 12.0;
/// How far (screen points) below the selection its turning handle sits.
const TURN_HANDLE_GAP: f32 = 30.0;
/// How near (screen points) a shape's end must come to another shape to join it.
pub(super) const JOIN_REACH: f32 = 12.0;

/// A handle of the selection, or the selection itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grip {
    /// One point of a shape (a line's end, a corner): it follows the pen or finger.
    Vertex(usize),
    /// One of the eight handles of the box of a shape, chart or text box (see
    /// [`shapes::box_handles`]): stretches it that way.
    Box(usize),
    /// A corner of the selection's box (0–3): everything grows or shrinks evenly.
    Scale(usize),
    /// Below the selection: turns it round its middle.
    Rotate,
    /// A corner or end of shapes picked together because they meet (see [`shapes::Joined`]):
    /// every shape there goes along, so they stay joined.
    Joint(usize),
    /// The middle of a straight side of shapes picked together: the side moves, with its ends.
    Side(usize),
}

/// Something on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Thing {
    Stroke(usize),
    Picture(usize),
}

/// A finger on the page in "pen only" mode: where and when it came down, whether it has moved
/// (or another finger joined it: not a tap then) and whether it was held long enough for the
/// menu.
#[derive(Clone, Copy, Debug)]
pub(super) struct FingerDown {
    pub at: Pos2,
    pub t: f64,
    pub moved: bool,
    pub held: bool,
}

fn stroke_points(s: &Stroke) -> Vec<Pos2> {
    s.points.iter().map(|p| pos2(p.x, p.y)).collect()
}

/// The points of the selected strokes, in the selection's order.
fn selected_points(pg: &Page, sel: &Selection) -> Vec<Vec<Pos2>> {
    sel.strokes.iter().map(|&i| pg.strokes.get(i).map(stroke_points).unwrap_or_default()).collect()
}

/// The direction of a shape's box: turned with the shape, (1, 0) when level.
fn box_axis(pts: &[Pos2]) -> Vec2 {
    match shapes::editable(pts) {
        Some(Editable::Box { u }) => u,
        _ => vec2(1.0, 0.0),
    }
}

/// The clean shapes joined to stroke `i` on the page (corners and ends meeting, or an end on a
/// side), stroke `i` included.
fn joined_group(pg: &Page, i: usize) -> Vec<usize> {
    let shapes: Vec<Vec<Pos2>> = pg.strokes.iter().map(|s| if s.points.len() <= 9 { stroke_points(s) } else { Vec::new() }).collect();
    if shapes.get(i).is_none_or(|p| p.is_empty()) {
        return vec![i];
    }
    shapes::Joined::new(&shapes, shapes::JOIN_TOL).group_of(i)
}

/// Where the clean shapes on the page, other than `skip`, can be joined.
pub(super) fn anchors_except(pg: &Page, skip: &[usize]) -> shapes::Anchors {
    let mut a = shapes::Anchors::default();
    for (i, s) in pg.strokes.iter().enumerate() {
        if s.points.len() <= 9 && !skip.contains(&i) {
            a.add(&stroke_points(s));
        }
    }
    a
}

/// Whether the selection can be turned round: ink only (pictures stay level), and more than a
/// single line (its ends already turn it).
fn turnable(pg: &Page, sel: &Selection) -> bool {
    if !sel.pictures.is_empty() || sel.strokes.is_empty() {
        return false;
    }
    match sel.strokes.as_slice() {
        [i] => pg.strokes.get(*i).is_some_and(|s| s.points.len() != 2),
        _ => true,
    }
}

/// The direction (radians) of the longest straight side among the strokes, or of the longest
/// ellipse; 0 for handwriting. A turn settles when this ends up level or upright.
fn main_axis(strokes: &[(usize, Stroke)]) -> f32 {
    let mut best = (0.0f32, 0.0f32);
    for (_, s) in strokes {
        let pts = stroke_points(s);
        if let Some((vs, closed)) = shapes::corners(&pts) {
            let n = vs.len();
            for k in 0..n {
                if k + 1 == n && !closed {
                    break;
                }
                let d = pts[vs[(k + 1) % n]] - pts[vs[k]];
                if d.length() > best.0 {
                    best = (d.length(), d.y.atan2(d.x));
                }
            }
        } else if let Some(Editable::Box { u }) = shapes::editable(&pts) {
            let r = shapes::frame_bounds(&pts, u);
            if r.width().max(r.height()) > best.0 {
                best = (r.width().max(r.height()), u.y.atan2(u.x));
            }
        }
    }
    best.1
}

/// The selection's handles (page points), with what each one does: where shapes picked
/// together meet and the middles of their sides; the points of a clean shape; the box of a
/// shape, chart or text box; or else the four corners of the selection. (The turning handle is
/// added on screen.)
fn handles_of(pg: &Page, sel: &Selection) -> Vec<(Grip, Pos2)> {
    if sel.joined && sel.pictures.is_empty() && sel.strokes.len() > 1 {
        let pts = selected_points(pg, sel);
        let j = shapes::Joined::new(&pts, shapes::JOIN_TOL);
        if !j.joints.is_empty() {
            let mut out: Vec<(Grip, Pos2)> = (0..j.joints.len()).map(|k| (Grip::Joint(k), j.joint_at(&pts, k))).collect();
            out.extend(j.sides.iter().enumerate().map(|(k, &(s, a, b))| (Grip::Side(k), pts[s][a].lerp(pts[s][b], 0.5))));
            return out;
        }
    }
    if let ([i], []) = (sel.strokes.as_slice(), sel.pictures.as_slice()) {
        if let Some(s) = pg.strokes.get(*i) {
            let pts = stroke_points(s);
            match shapes::editable(&pts) {
                Some(Editable::Points { vertices, .. }) => return vertices.into_iter().map(|i| (Grip::Vertex(i), pts[i])).collect(),
                Some(Editable::Box { u }) => return shapes::frame_handles(shapes::frame_bounds(&pts, u), u).into_iter().enumerate().map(|(i, h)| (Grip::Box(i), h)).collect(),
                None => {}
            }
        }
    }
    if let ([], [i]) = (sel.strokes.as_slice(), sel.pictures.as_slice()) {
        if let Some(pic) = pg.pictures.get(*i) {
            let handles = shapes::box_handles(pic.rect());
            if pic.diagram.is_some() {
                return handles.into_iter().enumerate().map(|(i, h)| (Grip::Box(i), h)).collect();
            }
            if pic.text.is_some() {
                // A text box gets wider or narrower; its height follows the text.
                return [5, 7].into_iter().map(|i| (Grip::Box(i), handles[i])).collect();
            }
        }
    }
    let Some(b) = selection_bounds(pg, sel) else { return Vec::new() };
    let r = b.expand(4.0);
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().enumerate().map(|(i, c)| (Grip::Scale(i), c)).collect()
}

/// The box a handle pulls (page points), as it is before the pull: for a shape's box, in the
/// shape's own (maybe turned) frame; for the turning handle, the box it turns round the middle of.
fn grip_bounds(pg: &Page, sel: &Selection, grip: Grip) -> Option<Rect> {
    match grip {
        Grip::Scale(_) | Grip::Rotate => selection_bounds(pg, sel).map(|b| b.expand(4.0)),
        Grip::Box(_) => match (sel.strokes.first(), sel.pictures.first()) {
            (Some(&i), _) => pg.strokes.get(i).map(|s| {
                let pts = stroke_points(s);
                shapes::frame_bounds(&pts, box_axis(&pts))
            }),
            (None, Some(&i)) => pg.pictures.get(i).map(|p| p.rect()),
            _ => None,
        },
        Grip::Vertex(_) | Grip::Joint(_) | Grip::Side(_) => Some(Rect::NOTHING),
    }
}

/// What a pull did, to show while it goes on: how far the selection is turned, and where a
/// dragged end joined another shape.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Pulled {
    pub turn: Option<f32>,
    pub joined: Option<Pos2>,
}

/// A handle pulled to `q` (page points): the selection reshaped on the page, always worked out
/// from `strokes` and `pictures` as they were when the handle was taken at `start`, and `b`,
/// the box the handle belonged to then. A dragged end or joint joins a clean shape it comes
/// within `reach` of (0: never).
#[allow(clippy::too_many_arguments)]
fn reshape(pg: &mut Page, grip: Grip, b: Rect, start: Pos2, strokes: &[(usize, Stroke)], pictures: &[(usize, Picture)], q: Pos2, reach: f32) -> Pulled {
    let mut pulled = Pulled::default();
    let skip: Vec<usize> = strokes.iter().map(|(i, _)| *i).collect();
    let anchors = if reach > 0.0 && matches!(grip, Grip::Vertex(_) | Grip::Joint(_)) { anchors_except(pg, &skip) } else { shapes::Anchors::default() };
    let mut join = |q: Pos2| match anchors.snap(q, reach) {
        Some(j) => {
            pulled.joined = Some(j);
            j
        }
        None => q,
    };
    let mut put = |i: usize, pts: Vec<Pos2>| {
        if let Some(s) = pg.strokes.get_mut(i) {
            for (p, m) in s.points.iter_mut().zip(pts) {
                (p.x, p.y) = (m.x, m.y);
            }
        }
    };
    match grip {
        Grip::Vertex(v) => {
            let Some((i, s0)) = strokes.first() else { return pulled };
            let pts = stroke_points(s0);
            let closed = matches!(shapes::editable(&pts), Some(Editable::Points { closed: true, .. }));
            put(*i, shapes::move_vertex(&pts, v, join(q), closed));
        }
        Grip::Joint(_) | Grip::Side(_) => {
            let shapes0: Vec<Vec<Pos2>> = strokes.iter().map(|(_, s)| stroke_points(s)).collect();
            let j = shapes::Joined::new(&shapes0, shapes::JOIN_TOL);
            let to: Vec<(usize, Pos2)> = match grip {
                Grip::Joint(k) if k < j.joints.len() => vec![(k, join(q))],
                Grip::Side(k) if k < j.sides.len() => {
                    let (s, a, bv) = j.sides[k];
                    let mut d = q - start;
                    if j.is_closed(s) {
                        // A side of a rectangle or polygon moves straight out or in.
                        let side = shapes0[s][bv] - shapes0[s][a];
                        let n = vec2(-side.y, side.x).normalized();
                        d = n * d.dot(n);
                    }
                    [j.joint_of(s, a), j.joint_of(s, bv)].into_iter().flatten().map(|k| (k, j.joint_at(&shapes0, k) + d)).collect()
                }
                _ => Vec::new(),
            };
            for ((i, _), pts) in strokes.iter().zip(j.moved(&shapes0, &to)) {
                put(*i, pts);
            }
        }
        Grip::Rotate => {
            let c = b.center();
            let (a0, a1) = (start - c, q - c);
            if a0.length() > 1e-3 && a1.length() > 1e-3 {
                use std::f32::consts::{PI, TAU};
                let mut raw = a1.y.atan2(a1.x) - a0.y.atan2(a0.x);
                if raw > PI {
                    raw -= TAU;
                } else if raw <= -PI {
                    raw += TAU;
                }
                let turn = shapes::snap_turn(raw, main_axis(strokes));
                for (i, s0) in strokes {
                    put(*i, shapes::rotate_points(&stroke_points(s0), c, turn));
                }
                pulled.turn = Some(turn);
            }
        }
        Grip::Box(h) => {
            if let Some((i, s0)) = strokes.first() {
                let pts = stroke_points(s0);
                let u = box_axis(&pts);
                let nb = shapes::pull_box(b, h, shapes::to_frame(q, u), 4.0);
                put(*i, shapes::stretch_in_frame(&pts, u, b, nb));
            } else if let Some((i, p0)) = pictures.first() {
                let nb = shapes::pull_box(b, h, q, 60.0);
                if let Some(pc) = pg.pictures.get_mut(*i) {
                    (pc.x, pc.w) = (nb.left(), nb.width().min(PAGE_W * 1.5));
                    match p0.text.as_deref() {
                        Some(card) => pc.h = crate::text::height(card, pc.w),
                        None => (pc.y, pc.h) = (nb.top(), nb.height().min(PAGE_H * 1.5)),
                    }
                }
            }
        }
        Grip::Scale(c) => {
            // Everything grows or shrinks evenly from the opposite corner, ink widths too.
            let k = shapes::pull_corner_evenly(b, c, q);
            let corners = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom()];
            let o = corners[(c + 2) % 4];
            for (i, s0) in strokes {
                if let Some(s) = pg.strokes.get_mut(*i) {
                    for (p, p0) in s.points.iter_mut().zip(&s0.points) {
                        p.x = o.x + (p0.x - o.x) * k;
                        p.y = o.y + (p0.y - o.y) * k;
                    }
                    s.width = s0.width * k;
                }
            }
            for (i, p0) in pictures {
                if let Some(pc) = pg.pictures.get_mut(*i) {
                    pc.x = o.x + (p0.x - o.x) * k;
                    pc.y = o.y + (p0.y - o.y) * k;
                    pc.w = (p0.w * k).max(8.0);
                    pc.h = match p0.text.as_deref() {
                        Some(card) => crate::text::height(card, pc.w),
                        None => (p0.h * k).max(8.0),
                    };
                }
            }
        }
    }
    pulled
}

/// The turning handle: a circle with a curved arrow.
fn paint_turn_handle(painter: &Painter, at: Pos2) {
    painter.circle(at, 11.0, Color32::WHITE, egui::Stroke::new(1.5, accent()));
    let (r, a0, a1) = (5.0, -0.6f32, 4.0f32);
    let arc: Vec<Pos2> = (0..=16).map(|k| a0 + (a1 - a0) * k as f32 / 16.0).map(|a| at + vec2(a.cos(), a.sin()) * r).collect();
    let end = arc[arc.len() - 1];
    painter.add(Shape::line(arc, egui::Stroke::new(1.6, accent())));
    let dir = vec2(-a1.sin(), a1.cos());
    let side = vec2(-dir.y, dir.x);
    painter.add(Shape::convex_polygon(vec![end + dir * 3.2, end - dir * 1.2 + side * 2.8, end - dir * 1.2 - side * 2.8], accent(), egui::Stroke::NONE));
}

/// What's under `q` (page points) on a page, topmost first: ink (a clean closed shape also by
/// its inside), then highlighter, then pictures. `reach`: how far off a tap may be (page points).
fn things_under(pg: &Page, q: Pos2, reach: f32) -> Vec<Thing> {
    let hit = |s: &Stroke| {
        if !s.bounds().expand(reach).contains(q) {
            return false;
        }
        if stroke_distance(s, q) <= s.width * 0.5 + reach {
            return true;
        }
        let pts = stroke_points(s);
        match shapes::editable(&pts) {
            Some(Editable::Box { .. }) | Some(Editable::Points { closed: true, .. }) => point_in_polygon(q, &pts),
            _ => false,
        }
    };
    let ink = pg.strokes.iter().enumerate().rev().filter(|(_, s)| s.brush != Brush::Highlighter && hit(s));
    let marker = pg.strokes.iter().enumerate().rev().filter(|(_, s)| s.brush == Brush::Highlighter && hit(s));
    let pictures = pg.pictures.iter().enumerate().rev().filter(|(_, p)| p.rect().expand(reach).contains(q)).map(|(i, _)| Thing::Picture(i));
    ink.chain(marker).map(|(i, _)| Thing::Stroke(i)).chain(pictures).collect()
}

/// Which of `hits` (topmost first) a tap picks: the top one, or, when `current` is one of them
/// (tapping what's already picked), the next one down, round again at the bottom.
fn next_pick(hits: &[Thing], current: Option<Thing>) -> Option<Thing> {
    let first = *hits.first()?;
    Some(match current.and_then(|c| hits.iter().position(|h| *h == c)) {
        Some(i) => hits[(i + 1) % hits.len()],
        None => first,
    })
}

/// The one thing selected, if just one is.
fn only_thing(sel: &Selection) -> Option<Thing> {
    match (sel.strokes.as_slice(), sel.pictures.as_slice()) {
        ([i], []) => Some(Thing::Stroke(*i)),
        ([], [i]) => Some(Thing::Picture(*i)),
        _ => None,
    }
}

impl PenNotesApp {
    /// The selection's handles on screen, with what each one does.
    pub(super) fn selection_handles(&self, view: Rect) -> Vec<(Grip, Pos2)> {
        let Some(sel) = &self.selection else { return Vec::new() };
        let Some(pg) = self.nb().pages.get(sel.page) else { return Vec::new() };
        let xf = self.page_xf(view, sel.page);
        let mut out: Vec<(Grip, Pos2)> = handles_of(pg, sel).into_iter().map(|(g, p)| (g, xf.to_screen(p.x, p.y))).collect();
        // The middle of a short side would sit on its ends: left out.
        let joints: Vec<Pos2> = out.iter().filter(|(g, _)| matches!(g, Grip::Joint(_))).map(|(_, p)| *p).collect();
        out.retain(|(g, p)| !matches!(g, Grip::Side(_)) || joints.iter().all(|j| (*j - *p).length() >= 24.0));
        if let Some(at) = self.turn_handle_at(view) {
            out.push((Grip::Rotate, at));
        }
        out
    }

    /// Where the selection's turning handle is on screen: below it (above it at the bottom of
    /// the view), and under the pen while it's being turned.
    fn turn_handle_at(&self, view: Rect) -> Option<Pos2> {
        let sel = self.selection.as_ref()?;
        let pg = self.nb().pages.get(sel.page)?;
        if !turnable(pg, sel) {
            return None;
        }
        if let (Some(Active::Reshape { grip: Grip::Rotate, .. }), Some(p)) = (&self.active, self.last_pointer) {
            return Some(p);
        }
        let r = self.page_xf(view, sel.page).rect_to_screen(selection_bounds(pg, sel)?);
        let below = pos2(r.center().x, r.bottom() + TURN_HANDLE_GAP);
        Some(if below.y > view.bottom() - 16.0 { pos2(r.center().x, r.top() - TURN_HANDLE_GAP) } else { below })
    }

    /// A press at `p` on the selection: on one of its handles it reshapes it; inside it (with a
    /// finger, or the lasso or hand tool) it moves it. Returns whether the press was taken.
    pub(super) fn grab_selection(&mut self, p: Pos2, view: Rect, finger: bool, now: f64) -> bool {
        let Some(sel) = self.selection.clone() else { return false };
        if sel.page >= self.nb().pages.len() {
            self.selection = None;
            return false;
        }
        let xf = self.page_xf(view, sel.page);
        let q = xf.to_page(p);
        let reach = if finger || cfg!(target_os = "android") { HANDLE_REACH_FINGER } else { HANDLE_REACH_PEN };
        let movable = finger || matches!(self.tool, Tool::Lasso | Tool::Hand);
        let pg = &self.nb().pages[sel.page];
        let inside = selection_bounds(pg, &sel).is_some_and(|b| b.expand(6.0 / xf.scale.max(0.1)).contains(q));
        // Right on a handle it's the handle; near one, it's the handle unless the press is inside
        // a selection it can move (a small one would be all handles otherwise).
        let nearest = self
            .selection_handles(view)
            .into_iter()
            .map(|(g, at)| (g, (at - p).length()))
            .filter(|(_, d)| *d < HANDLE_ON || (*d < reach && !(inside && movable)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((grip, _)) = nearest {
            let Some(bounds) = grip_bounds(pg, &sel, grip) else { return false };
            let before = pg.clone();
            let strokes: Vec<(usize, Stroke)> = sel.strokes.iter().filter_map(|&i| pg.strokes.get(i).map(|s| (i, s.clone()))).collect();
            let pictures: Vec<(usize, Picture)> = sel.pictures.iter().filter_map(|&i| pg.pictures.get(i).map(|s| (i, s.clone()))).collect();
            self.active = Some(Active::Reshape { page: sel.page, before, grip, bounds, strokes, pictures, start: q, turn: None });
            return true;
        }
        if movable && inside {
            let before = pg.clone();
            self.active = Some(Active::Move { page: sel.page, last: q, before, start: q, at: now, moved: false });
            return true;
        }
        false
    }

    /// A tap at `p` (screen): selects what's there, or nothing (off the pages).
    pub(super) fn tap_at(&mut self, view: Rect, p: Pos2) {
        match self.page_at(view, p) {
            Some(page) => {
                let xf = self.page_xf(view, page);
                self.tap_select(page, xf.to_page(p), xf.scale);
            }
            None => {
                self.selection = None;
                self.close_menus();
            }
        }
    }

    /// Pulling a handle to `q` (page points).
    pub(super) fn reshape_selection(&mut self, page: usize, q: Pos2) {
        let Some(Active::Reshape { grip, bounds, strokes, pictures, start, .. }) = &self.active else { return };
        let (grip, b, start, strokes, pictures) = (*grip, *bounds, *start, strokes.clone(), pictures.clone());
        let reach = JOIN_REACH / self.scale_for(self.last_view).max(0.1);
        let pulled = match self.nb_mut().pages.get_mut(page) {
            Some(pg) => reshape(pg, grip, b, start, &strokes, &pictures, q, reach),
            None => return,
        };
        if let Some(Active::Reshape { turn, .. }) = self.active.as_mut() {
            *turn = pulled.turn;
        }
        self.join_mark = pulled.joined.map(|p| (page, p));
    }

    /// What's under `q` (page points) on a page, topmost first.
    pub(super) fn things_at(&self, page: usize, q: Pos2, reach: f32) -> Vec<Thing> {
        self.nb().pages.get(page).map(|pg| things_under(pg, q, reach)).unwrap_or_default()
    }

    /// A tap on a page at `q` (page points): selects what's there (tapping what's already
    /// selected picks the next thing underneath), or clears the selection on an empty spot. A
    /// clean shape that meets others is picked with them; tapped again, on its own.
    pub(super) fn tap_select(&mut self, page: usize, q: Pos2, scale: f32) -> bool {
        self.close_menus();
        let hits = self.things_at(page, q, TAP_REACH / scale.max(0.1));
        let current = self.selection.as_ref().filter(|s| s.page == page).and_then(only_thing);
        let in_joined = |i: usize| self.selection.as_ref().is_some_and(|s| s.page == page && s.joined && s.strokes.contains(&i));
        self.selection = match next_pick(&hits, current) {
            Some(Thing::Stroke(i)) => {
                let group = match (in_joined(i), self.nb().pages.get(page)) {
                    (false, Some(pg)) => joined_group(pg, i),
                    _ => vec![i],
                };
                Some(Selection { page, joined: group.len() > 1, strokes: group, pictures: vec![] })
            }
            Some(Thing::Picture(i)) => Some(Selection { page, strokes: vec![], pictures: vec![i], joined: false }),
            None => None,
        };
        self.selection.is_some()
    }

    /// Touching and holding the page at `p` (or a right click): what's there gets selected (its
    /// menu shows); on an empty spot, a menu to paste or select everything.
    pub(super) fn long_press(&mut self, view: Rect, p: Pos2) {
        let Some(page) = self.page_at(view, p) else { return };
        let xf = self.page_xf(view, page);
        let q = xf.to_page(p);
        if !self.things_at(page, q, TAP_REACH / xf.scale.max(0.1)).is_empty() {
            let keep = self.selection.as_ref().is_some_and(|s| s.page == page && selection_bounds(&self.nb().pages[page], s).is_some_and(|b| b.contains(q)));
            if !keep {
                self.tap_select(page, q, xf.scale);
            }
            return;
        }
        self.selection = None;
        let pg = &self.nb().pages[page];
        if self.ink_clipboard.is_some() || !pg.strokes.is_empty() || !pg.pictures.is_empty() {
            self.close_menus();
            self.paste_menu = Some((page, q));
        }
    }

    /// Everything on the page.
    pub(super) fn select_all(&mut self, page: usize) {
        let Some(pg) = self.nb().pages.get(page) else { return };
        if pg.strokes.is_empty() && pg.pictures.is_empty() {
            self.selection = None;
            return;
        }
        self.selection = Some(Selection { page, strokes: (0..pg.strokes.len()).collect(), pictures: (0..pg.pictures.len()).collect(), joined: false });
    }

    /// The selection's outline and handles.
    pub(super) fn paint_selection(&self, painter: &Painter, view: Rect) {
        let Some(sel) = &self.selection else { return };
        let Some(pg) = self.nb().pages.get(sel.page) else { return };
        let xf = self.page_xf(view, sel.page);
        let handles = self.selection_handles(view);
        let by_points = !handles.is_empty() && handles.iter().all(|(g, _)| matches!(g, Grip::Vertex(_) | Grip::Joint(_) | Grip::Side(_) | Grip::Rotate));
        if by_points {
            // Shapes picked by their points: their lines in the accent colour.
            for &i in &sel.strokes {
                if let Some(s) = pg.strokes.get(i) {
                    let pts: Vec<Pos2> = s.points.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
                    painter.add(Shape::line(pts, egui::Stroke::new(1.5, accent().gamma_multiply(0.8))));
                }
            }
        } else if let Some(b) = selection_bounds(pg, sel) {
            let outline: Vec<Pos2> = match handles.first() {
                Some((Grip::Box(_), _)) if sel.pictures.is_empty() => {
                    // A shape's box, turned with it.
                    let pts = sel.strokes.first().and_then(|&i| pg.strokes.get(i)).map(stroke_points).unwrap_or_default();
                    let u = box_axis(&pts);
                    shapes::frame_corners(shapes::frame_bounds(&pts, u), u).iter().map(|c| xf.to_screen(c.x, c.y)).collect()
                }
                _ => {
                    let r = if matches!(handles.first(), Some((Grip::Box(_), _))) { xf.rect_to_screen(b) } else { xf.rect_to_screen(b.expand(4.0)) };
                    vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
                }
            };
            dashed_polyline(painter, &outline, true, egui::Stroke::new(1.2, accent()));
        }
        for (g, at) in &handles {
            match g {
                Grip::Side(_) => {
                    painter.circle_filled(*at, 4.5, accent());
                }
                Grip::Rotate => paint_turn_handle(painter, *at),
                _ => {
                    painter.circle(*at, 5.5, Color32::WHITE, egui::Stroke::new(1.5, accent()));
                }
            }
        }
        // Being turned: the middle it turns round, and by how much.
        if let Some(Active::Reshape { grip: Grip::Rotate, bounds, turn, .. }) = &self.active {
            let c = xf.to_screen(bounds.center().x, bounds.center().y);
            let st = egui::Stroke::new(1.4, accent());
            painter.line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], st);
            painter.line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)], st);
            if let (Some(t), Some(p)) = (turn, self.last_pointer) {
                let text = format!("{:.0}\u{00b0}", t.to_degrees());
                let font = ui_font(13.0);
                let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
                let r = Rect::from_center_size(p - vec2(0.0, 34.0), galley.size() + vec2(14.0, 8.0));
                painter.rect_filled(r, 0.0, Theme::of(self.lib.dark_mode).bubble);
                painter.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
            }
        }
    }

    /// A ring where a shape's end being drawn or dragged joins another shape.
    pub(super) fn paint_join_mark(&self, painter: &Painter, view: Rect) {
        let Some((page, q)) = self.join_mark else { return };
        if page >= self.nb().pages.len() || self.active.is_none() {
            return;
        }
        let p = self.page_xf(view, page).to_screen(q.x, q.y);
        painter.circle_filled(p, 9.0, accent().gamma_multiply(0.25));
        painter.circle_stroke(p, 9.0, egui::Stroke::new(1.5, accent()));
    }

    /// Where the selection is on screen (with its handles), if it's in view.
    pub(super) fn selection_screen_rect(&self, view: Rect) -> Option<Rect> {
        let sel = self.selection.as_ref()?;
        let pg = self.nb().pages.get(sel.page)?;
        let b = selection_bounds(pg, sel)?;
        let r = self.page_xf(view, sel.page).rect_to_screen(b.expand(4.0));
        r.intersects(view).then_some(r)
    }

    /// The menus next to the selection and where the page was touched and held: a dark bar of
    /// words, as on a tablet. Shown only while nothing is being drawn or dragged.
    pub(super) fn edit_menus(&mut self, ctx: &egui::Context, view: Rect, now: f64) {
        self.menu_rects.clear();
        // Choosing a colour, or dragging a slider of the palette, is one step to undo.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.commit_recolor();
        }
        // Out of the way while something is drawn, dragged or scrolled (the pen pressing the
        // menu itself draws nothing, so the menu stays for its tap).
        if self.active.is_some() || self.finger_edit.is_some() || self.text_editor.is_some() || self.finger_down.values().any(|d| d.moved) || self.fling.abs() > 30.0 || self.glide.is_some() {
            return;
        }
        #[derive(Clone, Copy, PartialEq)]
        enum Do {
            Cut,
            Copy,
            Duplicate,
            Color,
            Tidy,
            Delete,
            Edit,
            Symbol,
            Paste,
            SelectAll,
        }
        if self.quick_menu.is_some() {
            return self.show_quick_menu(ctx, view, now);
        }
        if self.selection_colors.is_some() {
            return self.show_selection_colors(ctx, view, now);
        }
        let (items, anchor): (Vec<(Do, &str)>, Rect) = if let Some(r) = self.selection_screen_rect(view) {
            let mut items = Vec::new();
            if self.selected_chart().is_some() || self.selected_text().is_some() {
                items.push((Do::Edit, "Edit"));
            }
            items.extend([(Do::Cut, "Cut"), (Do::Copy, "Copy"), (Do::Duplicate, "Duplicate")]);
            if self.selection_color().is_some() {
                items.push((Do::Color, "Colour"));
            }
            if self.can_tidy_selection() {
                items.push((Do::Tidy, "Tidy"));
            }
            if !self.selection_strokes().is_empty() {
                items.push((Do::Symbol, "Save as symbol"));
            }
            items.push((Do::Delete, "Delete"));
            (items, r)
        } else if let Some((page, q)) = self.paste_menu {
            if page >= self.nb().pages.len() {
                self.paste_menu = None;
                return;
            }
            let p = self.page_xf(view, page).to_screen(q.x, q.y);
            let mut items = Vec::new();
            if self.ink_clipboard.is_some() {
                items.push((Do::Paste, "Paste"));
            }
            items.push((Do::SelectAll, "Select all"));
            (items, Rect::from_center_size(p, vec2(2.0, 2.0)))
        } else {
            return;
        };
        let dark = self.lib.dark_mode;
        let font = ui_font(14.0);
        let (pad, h) = (13.0, 36.0);
        let widths: Vec<f32> = ctx.fonts_mut(|f| items.iter().map(|(_, t)| f.layout_no_wrap((*t).to_owned(), font.clone(), Color32::WHITE).size().x + 2.0 * pad).collect());
        // In a narrow window it takes more than one row.
        let mut cells: Vec<(usize, f32)> = Vec::new();
        let (mut row, mut x, mut w) = (0, 0.0f32, 0.0f32);
        for cw in &widths {
            if x > 0.0 && x + cw > view.width() - 12.0 {
                (row, x) = (row + 1, 0.0);
            }
            cells.push((row, x));
            x += cw + 1.0;
            w = w.max(x - 1.0);
        }
        let row_h = h;
        let h = (row + 1) as f32 * row_h;
        let gap = 12.0;
        let mut top = anchor.top() - gap - h;
        if top < view.top() + 6.0 {
            top = anchor.bottom() + gap;
            if top + h > view.bottom() - 6.0 {
                top = (anchor.top() + 8.0).max(view.top() + 6.0);
            }
        }
        let left = (anchor.center().x - w / 2.0).clamp(view.left() + 6.0, (view.right() - 6.0 - w).max(view.left() + 6.0));
        let rect = Rect::from_min_size(pos2(left, top), vec2(w, h));
        let bg = Theme::of(dark).bubble;
        let mut chosen = None;
        egui::Area::new(egui::Id::new("edit-menu")).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            ui.painter().rect_filled(r, 0.0, bg);
            for (k, ((what, text), w)) in items.iter().zip(&widths).enumerate() {
                let (row, x) = cells[k];
                let cell = Rect::from_min_size(r.min + vec2(x, row as f32 * row_h), vec2(*w, row_h));
                if x > 0.0 {
                    ui.painter().vline(cell.left() - 1.0, cell.top() + 9.0..=cell.bottom() - 9.0, egui::Stroke::new(1.0, Color32::from_white_alpha(46)));
                }
                let resp = ui.interact(cell, ui.id().with(("edit-menu", k)), Sense::click());
                if resp.is_pointer_button_down_on() {
                    ui.painter().rect_filled(cell, 0.0, Color32::from_white_alpha(34));
                }
                let color = if *what == Do::Delete { Color32::from_rgb(0xFF, 0x8A, 0x80) } else { Color32::WHITE };
                ui.painter().text(cell.center(), Align2::CENTER_CENTER, *text, font.clone(), color);
                if resp.clicked() {
                    chosen = Some(*what);
                }
            }
        });
        self.menu_rects.push(rect);
        let Some(what) = chosen else { return };
        match what {
            Do::Cut => self.copy_selection(ctx, true, now),
            Do::Copy => self.copy_selection(ctx, false, now),
            Do::Duplicate => self.duplicate_selection(now),
            Do::Color => self.selection_colors = Some(false),
            Do::Tidy => self.tidy_selection(now),
            Do::Delete => self.delete_selection(now),
            Do::Symbol => self.save_selection_as_symbol(now),
            Do::Edit => {
                if let Some((page, pic)) = self.selected_chart() {
                    self.open_chart_editor(page, pic);
                } else if let Some((page, pic)) = self.selected_text() {
                    self.open_text_editor(page, pic);
                }
            }
            Do::Paste => {
                if let Some((page, q)) = self.paste_menu.take() {
                    self.paste_ink_at(page, Some(q), now);
                }
            }
            Do::SelectAll => {
                if let Some((page, _)) = self.paste_menu.take() {
                    self.select_all(page);
                }
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn stroke(pts: &[(f32, f32)], brush: Brush) -> Stroke {
        Stroke { brush, color: [0, 0, 0, 255], width: 2.0, points: pts.iter().map(|&(x, y)| InkPoint { x, y, w: 1.0 }).collect() }
    }

    fn ink(pts: &[(f32, f32)]) -> Stroke {
        stroke(pts, Brush::Felt)
    }

    fn picture(x: f32, y: f32, w: f32, h: f32) -> Picture {
        Picture { id: "p".into(), x, y, w, h, diagram: None, text: None, table: None }
    }

    fn sel(strokes: &[usize], pictures: &[usize]) -> Selection {
        Selection { page: 0, strokes: strokes.to_vec(), pictures: pictures.to_vec(), joined: false }
    }

    fn grips(h: &[(Grip, Pos2)]) -> Vec<Grip> {
        h.iter().map(|(g, _)| *g).collect()
    }

    const LINE: [(f32, f32); 2] = [(100.0, 100.0), (300.0, 100.0)];
    const RECT: [(f32, f32); 5] = [(100.0, 200.0), (300.0, 200.0), (300.0, 300.0), (100.0, 300.0), (100.0, 200.0)];

    /// A loop of handwriting, not a clean shape.
    fn scribble() -> Vec<(f32, f32)> {
        (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0 * TAU;
                (200.0 + 50.0 * t.cos() + (3.0 * t).sin() * 8.0, 450.0 + 50.0 * t.sin())
            })
            .collect()
    }

    #[test]
    fn a_tap_on_a_line_or_inside_a_shape_picks_it() {
        let mut pg = Page::default();
        pg.strokes.push(ink(&LINE));
        pg.strokes.push(ink(&RECT));
        pg.strokes.push(ink(&scribble()));
        // On the line, or a little off it; too far off, nothing.
        assert_eq!(things_under(&pg, pos2(200.0, 104.0), 6.0), vec![Thing::Stroke(0)]);
        assert!(things_under(&pg, pos2(200.0, 130.0), 6.0).is_empty());
        // A clean shape is picked by its inside too…
        assert_eq!(things_under(&pg, pos2(200.0, 250.0), 6.0), vec![Thing::Stroke(1)]);
        // …handwriting only by its ink.
        assert!(things_under(&pg, pos2(200.0, 450.0), 6.0).is_empty());
        assert_eq!(things_under(&pg, pos2(250.0, 450.0), 6.0), vec![Thing::Stroke(2)]);
    }

    #[test]
    fn tapping_again_picks_what_is_underneath() {
        // Ink over the highlighter over a picture, all at one spot.
        let mut pg = Page::default();
        pg.pictures.push(picture(50.0, 50.0, 300.0, 300.0));
        pg.strokes.push(stroke(&[(60.0, 200.0), (340.0, 200.0)], Brush::Highlighter));
        pg.strokes.push(ink(&[(60.0, 201.0), (340.0, 201.0)]));
        let hits = things_under(&pg, pos2(200.0, 200.0), 6.0);
        assert_eq!(hits, vec![Thing::Stroke(1), Thing::Stroke(0), Thing::Picture(0)]);
        assert_eq!(next_pick(&hits, None), Some(Thing::Stroke(1)));
        assert_eq!(next_pick(&hits, Some(Thing::Stroke(1))), Some(Thing::Stroke(0)));
        assert_eq!(next_pick(&hits, Some(Thing::Stroke(0))), Some(Thing::Picture(0)));
        assert_eq!(next_pick(&hits, Some(Thing::Picture(0))), Some(Thing::Stroke(1)));
        // Something picked elsewhere: the top one here.
        assert_eq!(next_pick(&hits, Some(Thing::Stroke(7))), Some(Thing::Stroke(1)));
        assert_eq!(next_pick(&[], None), None);
        assert_eq!(only_thing(&sel(&[1], &[])), Some(Thing::Stroke(1)));
        assert_eq!(only_thing(&sel(&[0, 1], &[])), None);
    }

    #[test]
    fn each_kind_of_thing_gets_its_own_handles() {
        let mut pg = Page::default();
        pg.strokes.push(ink(&LINE));
        pg.strokes.push(ink(&RECT));
        pg.strokes.push(ink(&scribble()));
        pg.pictures.push(Picture { text: Some(Box::new(TextCard::new("Some words"))), ..picture(100.0, 600.0, 200.0, 40.0) });
        pg.pictures.push(Picture { diagram: Some(Box::new(crate::diagram::Diagram::new(crate::diagram::Kind::Bode))), ..picture(300.0, 600.0, 200.0, 150.0) });
        pg.pictures.push(picture(100.0, 700.0, 100.0, 80.0));
        // A line: its two ends, right on them.
        assert_eq!(handles_of(&pg, &sel(&[0], &[])), vec![(Grip::Vertex(0), pos2(100.0, 100.0)), (Grip::Vertex(1), pos2(300.0, 100.0))]);
        // A level rectangle and a chart: the eight handles of their box.
        let rect = handles_of(&pg, &sel(&[1], &[]));
        assert_eq!(grips(&rect), (0..8).map(Grip::Box).collect::<Vec<_>>());
        assert_eq!(rect[2].1, pos2(300.0, 300.0));
        assert_eq!(grips(&handles_of(&pg, &sel(&[], &[1]))), (0..8).map(Grip::Box).collect::<Vec<_>>());
        // A text box: its two sides (its height follows the text).
        assert_eq!(grips(&handles_of(&pg, &sel(&[], &[0]))), vec![Grip::Box(5), Grip::Box(7)]);
        // Handwriting, a photo, or several things: the corners, to scale evenly.
        let corners: Vec<Grip> = (0..4).map(Grip::Scale).collect();
        assert_eq!(grips(&handles_of(&pg, &sel(&[2], &[]))), corners);
        assert_eq!(grips(&handles_of(&pg, &sel(&[], &[2]))), corners);
        assert_eq!(grips(&handles_of(&pg, &sel(&[0, 1], &[]))), corners);
        // Nothing (gone from the page): no handles.
        assert!(handles_of(&pg, &sel(&[9], &[])).is_empty());
    }

    #[test]
    fn pulling_a_handle_reshapes_only_that_shape() {
        let mut pg = Page::default();
        let (line, rect) = (ink(&LINE), ink(&RECT));
        pg.strokes.push(line.clone());
        pg.strokes.push(rect.clone());
        // The line's end follows the pen; the rectangle stays as it is.
        reshape(&mut pg, Grip::Vertex(1), Rect::NOTHING, Pos2::ZERO, &[(0, line.clone())], &[], pos2(320.0, 160.0), 0.0);
        assert_eq!(stroke_points(&pg.strokes[0]), vec![pos2(100.0, 100.0), pos2(320.0, 160.0)]);
        assert_eq!(pg.strokes[1], rect);
        // The rectangle's right side: wider, its left side stays.
        let b = grip_bounds(&pg, &sel(&[1], &[]), Grip::Box(5)).unwrap();
        assert_eq!(b, Rect::from_min_max(pos2(100.0, 200.0), pos2(300.0, 300.0)));
        reshape(&mut pg, Grip::Box(5), b, Pos2::ZERO, &[(1, rect.clone())], &[], pos2(400.0, 0.0), 0.0);
        assert_eq!(shapes::bounds(&stroke_points(&pg.strokes[1])), Rect::from_min_max(pos2(100.0, 200.0), pos2(400.0, 300.0)));
        // Worked out from the shape as it was when the handle was taken: back where it started,
        // it's the same rectangle again.
        reshape(&mut pg, Grip::Box(5), b, Pos2::ZERO, &[(1, rect.clone())], &[], pos2(300.0, 0.0), 0.0);
        assert_eq!(pg.strokes[1], rect);
        // A corner of a triangle moves, and the triangle stays closed.
        let tri = ink(&[(0.0, 0.0), (80.0, 10.0), (30.0, 70.0), (0.0, 0.0)]);
        pg.strokes.push(tri.clone());
        reshape(&mut pg, Grip::Vertex(0), Rect::NOTHING, Pos2::ZERO, &[(2, tri)], &[], pos2(-20.0, -20.0), 0.0);
        let p = stroke_points(&pg.strokes[2]);
        assert_eq!((p[0], p[3]), (pos2(-20.0, -20.0), pos2(-20.0, -20.0)));
    }

    #[test]
    fn a_corner_scales_everything_evenly() {
        let mut pg = Page::default();
        pg.strokes.push(ink(&LINE));
        pg.strokes.push(ink(&RECT));
        pg.pictures.push(picture(120.0, 220.0, 60.0, 40.0));
        let s = sel(&[0, 1], &[0]);
        let b = grip_bounds(&pg, &s, Grip::Scale(2)).unwrap();
        let strokes: Vec<(usize, Stroke)> = s.strokes.iter().map(|&i| (i, pg.strokes[i].clone())).collect();
        let pictures: Vec<(usize, Picture)> = s.pictures.iter().map(|&i| (i, pg.pictures[i].clone())).collect();
        // The bottom-right corner pulled twice as far from the top-left one: twice the size.
        let o = b.min;
        reshape(&mut pg, Grip::Scale(2), b, Pos2::ZERO, &strokes, &pictures, o + (b.max - o) * 2.0, 0.0);
        for (i, s0) in &strokes {
            for (p, p0) in pg.strokes[*i].points.iter().zip(&s0.points) {
                assert!((pos2(p.x, p.y) - (o + (pos2(p0.x, p0.y) - o) * 2.0)).length() < 1e-3);
            }
            assert!((pg.strokes[*i].width - s0.width * 2.0).abs() < 1e-4);
        }
        let pc = &pg.pictures[0];
        assert!((pc.w - 120.0).abs() < 1e-3 && (pc.h - 80.0).abs() < 1e-3);
        assert!((pos2(pc.x, pc.y) - (o + (pos2(120.0, 220.0) - o) * 2.0)).length() < 1e-3);
    }

    #[test]
    fn a_text_box_gets_wider_and_its_height_follows_the_text() {
        let card = TextCard::new("A few words that need two or three lines in a narrow box");
        let h0 = crate::text::height(&card, 100.0);
        let mut pg = Page::default();
        let p0 = Picture { text: Some(Box::new(card.clone())), ..picture(100.0, 100.0, 100.0, h0) };
        pg.pictures.push(p0.clone());
        let b = grip_bounds(&pg, &sel(&[], &[0]), Grip::Box(5)).unwrap();
        reshape(&mut pg, Grip::Box(5), b, Pos2::ZERO, &[], &[(0, p0)], pos2(400.0, 900.0), 0.0);
        let pc = &pg.pictures[0];
        assert_eq!((pc.x, pc.y, pc.w), (100.0, 100.0, 300.0));
        assert_eq!(pc.h, crate::text::height(&card, 300.0));
        assert!(pc.h < h0);
    }

    fn points(pg: &Page, i: usize) -> Vec<Pos2> {
        stroke_points(&pg.strokes[i])
    }

    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn a_rectangle_turns_and_keeps_its_box() {
        let mut pg = Page::default();
        let rect = ink(&RECT);
        pg.strokes.push(rect.clone());
        let s = sel(&[0], &[]);
        assert!(turnable(&pg, &s));
        // The turning handle dragged a quarter of the way round its middle (200, 250), less a
        // little: it settles at exactly a right angle.
        let b = grip_bounds(&pg, &s, Grip::Rotate).unwrap();
        let c = b.center();
        let start = c + vec2(0.0, 100.0);
        let to = c + vec2(-100.0, -3.0);
        let pulled = reshape(&mut pg, Grip::Rotate, b, start, &[(0, rect.clone())], &[], to, 0.0);
        assert!((pulled.turn.unwrap().to_degrees() - 90.0).abs() < 1e-3, "{pulled:?}");
        let p = points(&pg, 0);
        assert!(near(p[0], pos2(250.0, 150.0)) && near(p[2], pos2(150.0, 350.0)), "{p:?}");
        // Turned by 30 degrees instead: still a rectangle, with its box turned the same way.
        let to = c + vec2(100.0 * (120f32).to_radians().cos(), 100.0 * (120f32).to_radians().sin());
        let pulled = reshape(&mut pg, Grip::Rotate, b, start, &[(0, rect.clone())], &[], to, 0.0);
        assert!((pulled.turn.unwrap().to_degrees() - 30.0).abs() < 1e-3);
        let handles = handles_of(&pg, &s);
        assert_eq!(grips(&handles), (0..8).map(Grip::Box).collect::<Vec<_>>());
        let p = points(&pg, 0);
        assert!(near(handles[0].1, p[0]) && near(handles[2].1, p[2]));
        // Its right side pulled out along its own width: wider, not skewed.
        let turned = pg.strokes[0].clone();
        let bb = grip_bounds(&pg, &s, Grip::Box(5)).unwrap();
        let u = vec2(30f32.to_radians().cos(), 30f32.to_radians().sin());
        reshape(&mut pg, Grip::Box(5), bb, Pos2::ZERO, &[(0, turned)], &[], handles[5].1 + u * 50.0, 0.0);
        let p = points(&pg, 0);
        assert!(((p[1] - p[0]).length() - 250.0).abs() < 1e-2 && ((p[2] - p[1]).length() - 100.0).abs() < 1e-2);
        assert!((p[1] - p[0]).dot(p[2] - p[1]).abs() < 1e-2);
        // A single line has no turning handle (its ends turn it); a photo doesn't turn.
        pg.strokes.push(ink(&LINE));
        pg.pictures.push(picture(0.0, 0.0, 10.0, 10.0));
        assert!(!turnable(&pg, &sel(&[1], &[])));
        assert!(!turnable(&pg, &sel(&[0], &[0])));
        assert!(turnable(&pg, &sel(&[0, 1], &[])));
    }

    #[test]
    fn shapes_that_meet_are_picked_and_pulled_together() {
        let mut pg = Page::default();
        // A level line with an upright one standing on its left end and a stem hanging from its
        // middle; a line far away; and handwriting touching the level line.
        pg.strokes.push(ink(&[(100.0, 100.0), (300.0, 100.0)]));
        pg.strokes.push(ink(&[(100.0, 100.0), (100.0, 20.0)]));
        pg.strokes.push(ink(&[(200.0, 100.0), (200.0, 180.0)]));
        pg.strokes.push(ink(&[(500.0, 500.0), (600.0, 500.0)]));
        pg.strokes.push(ink(&scribble()));
        assert_eq!(joined_group(&pg, 2), vec![0, 1, 2]);
        assert_eq!(joined_group(&pg, 3), vec![3]);
        assert_eq!(joined_group(&pg, 4), vec![4]);
        let s = Selection { page: 0, strokes: vec![0, 1, 2], pictures: vec![], joined: true };
        let h = handles_of(&pg, &s);
        let joints = h.iter().filter(|(g, _)| matches!(g, Grip::Joint(_))).count();
        let sides = h.iter().filter(|(g, _)| matches!(g, Grip::Side(_))).count();
        // Where the lines meet counts once: five points, three sides.
        assert_eq!((joints, sides), (5, 3));
        let strokes: Vec<(usize, Stroke)> = s.strokes.iter().map(|&i| (i, pg.strokes[i].clone())).collect();
        // The corner where the level and upright lines meet, dragged up: both lines follow,
        // the stem stays halfway along the level line.
        let (corner, _) = *h.iter().find(|(_, p)| *p == pos2(100.0, 100.0)).unwrap();
        reshape(&mut pg, corner, Rect::NOTHING, pos2(100.0, 100.0), &strokes, &[], pos2(100.0, 60.0), 0.0);
        assert_eq!(points(&pg, 0)[0], pos2(100.0, 60.0));
        assert_eq!(points(&pg, 1)[0], pos2(100.0, 60.0));
        assert!(near(points(&pg, 2)[0], pos2(200.0, 80.0)));
        // The middle of the stem dragged sideways: the stem moves, its foot sliding along the
        // level line.
        let (side, _) = *h.iter().find(|(_, p)| *p == pos2(200.0, 140.0)).unwrap();
        reshape(&mut pg, side, Rect::NOTHING, pos2(200.0, 140.0), &strokes, &[], pos2(240.0, 150.0), 0.0);
        assert!(near(points(&pg, 2)[0], pos2(240.0, 100.0)), "{:?}", points(&pg, 2));
        assert!(near(points(&pg, 2)[1], pos2(240.0, 190.0)));
        assert_eq!(points(&pg, 0), vec![pos2(100.0, 100.0), pos2(300.0, 100.0)]);
        // The far line's end, dragged near the level line's end, joins it exactly.
        let far = pg.strokes[3].clone();
        let pulled = reshape(&mut pg, Grip::Vertex(0), Rect::NOTHING, pos2(500.0, 500.0), &[(3, far)], &[], pos2(305.0, 104.0), 8.0);
        assert_eq!(points(&pg, 3)[0], pos2(300.0, 100.0));
        assert_eq!(pulled.joined, Some(pos2(300.0, 100.0)));
    }
}
