//! Tidying a page: crooked lines of writing are turned level, lines that start almost at the same
//! place are lined up, and lines are evenly spaced — on ruled paper each one sits on a rule, on
//! squared or dotted paper on the grid. Drawings, charts, pictures and typed text keep their place
//! and shape, together with anything written inside them, and writing next to a drawing stays
//! with it. Ink is only moved (and crooked lines turned), never redrawn or resized.
//!
//! How the page is read:
//! - the usual height of the writing (`h`) is the median height of the strokes;
//! - tall or big strokes, pictures and charts make up drawings ("blocks"), with what is inside;
//! - the other strokes are linked into lines: next to each other and at the same height. Dots,
//!   accents and underlines go with the line they belong to;
//! - lines at the same height (a title and a date at the other end) make one row;
//! - a drawing and the rows beside it move together, as they are.

use crate::model::{Brush, Page, Pattern, GRID_SPACING, LINE_SPACING, PAGE_H};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The first rule on ruled paper.
const FIRST_RULE: f32 = LINE_SPACING * 3.0;

#[derive(Clone, Copy, PartialEq)]
enum Class {
    /// Dots, accents, commas.
    Mark,
    /// Thin and long: an underline or a line struck through.
    Rule,
    Writing,
    Drawing,
}

struct Line {
    strokes: Vec<usize>,
    rect: Rect,
}

struct Row {
    lines: Vec<usize>,
    rect: Rect,
    base: f32,
}

struct Block {
    strokes: Vec<usize>,
    pictures: Vec<usize>,
    rect: Rect,
}

enum Unit {
    Row(usize),
    Band { rows: Vec<usize>, blocks: Vec<usize> },
}

/// The page tidied, or `None` when there is nothing to do (already tidy, a template or PDF page,
/// no writing).
pub fn tidy(page: &Page, pattern: Pattern) -> Option<Page> {
    if page.background.is_some() || page.template.is_some() || page.strokes.is_empty() {
        return None;
    }
    let n = page.strokes.len();
    let mut pts: Vec<Vec<Pos2>> = page.strokes.iter().map(|s| s.points.iter().map(|p| pos2(p.x, p.y)).collect()).collect();
    let hl = |i: usize| page.strokes[i].brush == Brush::Highlighter;
    let ink: Vec<usize> = (0..n).filter(|&i| !hl(i) && !pts[i].is_empty()).collect();
    let mut heights: Vec<f32> = ink
        .iter()
        .map(|&i| bounds(&pts[i]))
        .filter(|r| r.width().max(r.height()) > LINE_SPACING * 0.25 && r.height() < LINE_SPACING * 3.0 && r.width() < 300.0)
        .map(|r| r.height())
        .collect();
    if heights.len() < 2 {
        return None;
    }
    let h = median(&mut heights).max(4.0);

    // What each stroke is.
    let mut class: Vec<Option<Class>> = vec![None; n];
    for &i in &ink {
        let r = bounds(&pts[i]);
        class[i] = Some(if r.width().max(r.height()) < 0.45 * h {
            Class::Mark
        } else if r.height() > 2.6 * h || (r.width() > 10.0 * h && r.height() > 1.5 * h) {
            Class::Drawing
        } else if r.height() < 0.45 * h && r.width() > 1.5 * h {
            Class::Rule
        } else {
            Class::Writing
        });
    }

    // Drawings: big strokes and pictures that touch, with whatever lies inside them.
    let m = page.pictures.len();
    let item_rect = |k: usize, pts: &[Vec<Pos2>]| if k < n { bounds(&pts[k]) } else { page.pictures[k - n].rect() };
    let gfx: Vec<usize> = (0..n).filter(|&i| class[i] == Some(Class::Drawing)).chain(n..n + m).collect();
    let mut uf = Groups::new(n + m);
    for a in 0..gfx.len() {
        let ra = item_rect(gfx[a], &pts).expand(0.25 * h);
        for &b in &gfx[a + 1..] {
            if ra.intersects(item_rect(b, &pts)) {
                uf.join(gfx[a], b);
            }
        }
    }
    let mut blocks: Vec<Block> = Vec::new();
    for group in uf.groups(&gfx) {
        let rect = group.iter().fold(Rect::NOTHING, |r, &k| r.union(item_rect(k, &pts)));
        blocks.push(Block { strokes: group.iter().copied().filter(|&k| k < n).collect(), pictures: group.iter().filter(|&&k| k >= n).map(|&k| k - n).collect(), rect });
    }
    let mut placed = vec![false; n];
    for &k in &gfx {
        if k < n {
            placed[k] = true;
        }
    }
    for &i in &ink {
        if placed[i] {
            continue;
        }
        let c = bounds(&pts[i]).center();
        if let Some(b) = blocks.iter_mut().find(|b| b.rect.contains(c)) {
            b.strokes.push(i);
            placed[i] = true;
        }
    }

    // Lines of writing: strokes next to each other at the same height.
    let words: Vec<usize> = ink.iter().copied().filter(|&i| !placed[i] && class[i] == Some(Class::Writing)).collect();
    let mut uf = Groups::new(n);
    for a in 0..words.len() {
        let ra = bounds(&pts[words[a]]);
        for &b in &words[a + 1..] {
            let rb = bounds(&pts[b]);
            let overlap = ra.bottom().min(rb.bottom()) - ra.top().max(rb.top());
            let gap = ra.left().max(rb.left()) - ra.right().min(rb.right());
            if overlap > 0.0 && (ra.center().y - rb.center().y).abs() < 0.6 * h && gap < 2.5 * h {
                uf.join(words[a], b);
            }
        }
    }
    let mut lines: Vec<Line> = uf
        .groups(&words)
        .into_iter()
        .map(|strokes| {
            let rect = strokes.iter().fold(Rect::NOTHING, |r, &i| r.union(bounds(&pts[i])));
            Line { strokes, rect }
        })
        .collect();
    for &i in &words {
        placed[i] = true;
    }
    // Dots and accents, then underlines, go with their line.
    for &i in &ink {
        if placed[i] || class[i] != Some(Class::Mark) {
            continue;
        }
        let c = bounds(&pts[i]).center();
        let best = (0..lines.len())
            .filter(|&l| {
                let r = lines[l].rect;
                c.x > r.left() - 0.5 * h && c.x < r.right() + 0.5 * h && c.y > r.top() - 0.9 * h && c.y < r.bottom() + 0.4 * h
            })
            .min_by(|&a, &b| (lines[a].rect.center().y - c.y).abs().total_cmp(&(lines[b].rect.center().y - c.y).abs()));
        if let Some(l) = best {
            lines[l].strokes.push(i);
            placed[i] = true;
        }
    }
    for &i in &ink {
        if placed[i] || class[i] != Some(Class::Rule) {
            continue;
        }
        let r = bounds(&pts[i]);
        let best = (0..lines.len())
            .filter(|&l| {
                let lr = lines[l].rect;
                lr.left() < r.right() && lr.right() > r.left() && r.center().y > lr.top() - 0.2 * h && r.center().y < lr.bottom() + 0.9 * h
            })
            .min_by(|&a, &b| (lines[a].rect.bottom() - r.center().y).abs().total_cmp(&(lines[b].rect.bottom() - r.center().y).abs()));
        match best {
            Some(l) => lines[l].strokes.push(i),
            // A line across the page on its own: it keeps its place like a drawing.
            None => blocks.push(Block { strokes: vec![i], pictures: vec![], rect: r }),
        }
        placed[i] = true;
    }
    // Highlights go with what they highlight.
    for i in (0..n).filter(|&i| hl(i) && !pts[i].is_empty()) {
        let r = bounds(&pts[i]);
        let area = |o: Rect| {
            let x = r.intersect(o);
            if x.is_positive() { x.area() } else { 0.0 }
        };
        let line = (0..lines.len()).map(|l| (area(lines[l].rect), l)).max_by(|a, b| a.0.total_cmp(&b.0));
        let block = (0..blocks.len()).map(|b| (area(blocks[b].rect), b)).max_by(|a, b| a.0.total_cmp(&b.0));
        match (line, block) {
            (Some((a, l)), b) if a > 0.0 && b.is_none_or(|(ab, _)| a >= ab) => lines[l].strokes.push(i),
            (_, Some((ab, b))) if ab > 0.0 => blocks[b].strokes.push(i),
            _ => {}
        }
    }

    // Crooked lines are turned level, about their left end.
    let mut turned = vec![false; n];
    for line in &mut lines {
        let main: Vec<Pos2> = line.strokes.iter().filter(|&&i| class[i] == Some(Class::Writing)).flat_map(|&i| pts[i].iter().copied()).collect();
        if line.rect.width() < 4.0 * h || main.len() < 8 {
            continue;
        }
        let k = main.len() as f32;
        let (mx, my) = (main.iter().map(|p| p.x).sum::<f32>() / k, main.iter().map(|p| p.y).sum::<f32>() / k);
        let (sxx, sxy) = main.iter().fold((0.0, 0.0), |(a, b), p| (a + (p.x - mx) * (p.x - mx), b + (p.x - mx) * (p.y - my)));
        if sxx < 1e-3 {
            continue;
        }
        let slope = sxy / sxx;
        let angle = slope.atan();
        if !(0.8..=10.0).contains(&angle.to_degrees().abs()) {
            continue;
        }
        let pivot = pos2(line.rect.left(), my + slope * (line.rect.left() - mx));
        let (s, c) = (-angle).sin_cos();
        for &i in &line.strokes {
            for p in &mut pts[i] {
                let d = *p - pivot;
                *p = pivot + vec2(d.x * c - d.y * s, d.x * s + d.y * c);
            }
            turned[i] = true;
        }
    }
    for line in &mut lines {
        line.rect = line.strokes.iter().fold(Rect::NOTHING, |r, &i| r.union(bounds(&pts[i])));
    }

    // Rows: lines at the same height.
    let ids: Vec<usize> = (0..lines.len()).collect();
    let mut uf = Groups::new(lines.len());
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            if (lines[a].rect.center().y - lines[b].rect.center().y).abs() < 0.6 * h {
                uf.join(a, b);
            }
        }
    }
    let rows: Vec<Row> = uf
        .groups(&ids)
        .into_iter()
        .map(|ls| {
            let rect = ls.iter().fold(Rect::NOTHING, |r, &l| r.union(lines[l].rect));
            // Where the writing sits: near the bottom of most strokes (a few go below the line).
            let mut bottoms: Vec<f32> = ls
                .iter()
                .flat_map(|&l| lines[l].strokes.iter().copied())
                .filter(|&i| class[i] == Some(Class::Writing))
                .map(|i| {
                    let mut ys: Vec<f32> = pts[i].iter().map(|p| p.y).collect();
                    ys.sort_by(f32::total_cmp);
                    ys[((ys.len() - 1) as f32 * 0.9).round() as usize]
                })
                .collect();
            let base = if bottoms.is_empty() { rect.bottom() } else { median(&mut bottoms) };
            Row { lines: ls, rect, base }
        })
        .collect();

    // A drawing and the rows beside it move as one.
    let k = rows.len();
    let unit_rect = |u: usize| if u < k { rows[u].rect } else { blocks[u - k].rect };
    let mut uf = Groups::new(k + blocks.len());
    for a in 0..k + blocks.len() {
        for b in (a + 1).max(k)..k + blocks.len() {
            let (ra, rb) = (unit_rect(a), unit_rect(b));
            let overlap = ra.bottom().min(rb.bottom()) - ra.top().max(rb.top());
            if overlap > 0.25 * ra.height().min(rb.height()) {
                uf.join(a, b);
            }
        }
    }
    let all: Vec<usize> = (0..k + blocks.len()).collect();
    let mut units: Vec<(Unit, Rect, Option<f32>)> = uf
        .groups(&all)
        .into_iter()
        .map(|g| {
            let rect = g.iter().fold(Rect::NOTHING, |r, &u| r.union(unit_rect(u)));
            if g.len() == 1 && g[0] < k {
                (Unit::Row(g[0]), rect, Some(rows[g[0]].base))
            } else {
                (Unit::Band { rows: g.iter().copied().filter(|&u| u < k).collect(), blocks: g.iter().filter(|&&u| u >= k).map(|&u| u - k).collect() }, rect, None)
            }
        })
        .collect();
    units.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));

    // Lines that start almost at the same place are lined up.
    let mut dx = vec![0.0f32; rows.len()];
    let mut lefts: Vec<(f32, usize)> = units.iter().filter_map(|u| if let Unit::Row(r) = u.0 { Some((rows[r].rect.left(), r)) } else { None }).collect();
    lefts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut start = 0;
    while start < lefts.len() {
        let mut end = start + 1;
        while end < lefts.len() && lefts[end].0 - lefts[start].0 < 1.2 * h {
            end += 1;
        }
        if end - start >= 2 {
            let mut xs: Vec<f32> = lefts[start..end].iter().map(|l| l.0).collect();
            let target = median(&mut xs);
            for &(x, r) in &lefts[start..end] {
                if (target - x).abs() > 0.5 {
                    dx[r] = target - x;
                }
            }
        }
        start = end;
    }

    // Even spacing: on the rules, on the grid, or the page's own usual spacing.
    let grid = matches!(pattern, Pattern::Grid | Pattern::Dots);
    let mut gaps: Vec<f32> = units
        .windows(2)
        .filter_map(|w| match (w[0].2, w[1].2) {
            (Some(a), Some(b)) if b - a > 0.8 * h && b - a < 2.6 * h => Some(b - a),
            _ => None,
        })
        .collect();
    let pitch = (!gaps.is_empty()).then(|| median(&mut gaps)).map(|p| if grid { (p / GRID_SPACING).round().max(1.0) * GRID_SPACING } else { p });
    let on_grid = |y: f32| (y / GRID_SPACING).round() * GRID_SPACING;
    let mut dy = vec![0.0f32; units.len()];
    // The unit above: its bottom before and after, and its writing line before and after.
    let mut prev: Option<(f32, f32, Option<(f32, f32)>)> = None;
    let mut last_rule: Option<i32> = None;
    for (u, (unit, rect, base)) in units.iter().enumerate() {
        let keep_gap = prev.map_or(0.0, |(ob, nb, _)| nb - ob);
        let d = match (unit, *base) {
            (Unit::Row(_), Some(base)) if pattern == Pattern::Lines && base > FIRST_RULE - LINE_SPACING * 0.5 => {
                let mut k = ((base - FIRST_RULE) / LINE_SPACING).round() as i32;
                if let Some(l) = last_rule {
                    k = k.max(l + 1);
                }
                let mut d = FIRST_RULE + k as f32 * LINE_SPACING - base;
                while prev.is_some_and(|(_, nb, _)| rect.top() + d < nb + 0.1 * h) && k < 60 {
                    k += 1;
                    d = FIRST_RULE + k as f32 * LINE_SPACING - base;
                }
                last_rule = Some(k);
                d
            }
            (Unit::Row(_), Some(base)) if pattern != Pattern::Lines => {
                let mut d = match (prev, pitch) {
                    (Some((_, _, Some((ob, nb)))), Some(p)) if base - ob < 1.45 * p => nb + p - base,
                    (Some(_), _) => keep_gap,
                    (None, _) => 0.0,
                };
                if grid {
                    d = on_grid(base + d) - base;
                }
                if let Some((_, nb, _)) = prev {
                    while rect.top() + d < nb + 0.1 * h {
                        d += if grid { GRID_SPACING } else { nb + 0.1 * h - rect.top() - d };
                    }
                }
                d
            }
            _ => keep_gap,
        };
        dy[u] = d;
        prev = Some((rect.bottom(), rect.bottom() + d, base.map(|b| (b, b + d))));
    }
    // Nothing pushed off the page: if it doesn't fit, lines stay at their heights.
    if units.iter().zip(&dy).any(|((_, r, _), &d)| (d > 0.0 && r.bottom() + d > PAGE_H - 2.0) || (d < 0.0 && r.top() + d < 2.0)) {
        dy.iter_mut().for_each(|d| *d = 0.0);
    }

    // Move everything.
    let mut shift = vec![Vec2::ZERO; n];
    let mut pic_shift = vec![Vec2::ZERO; m];
    for (u, (unit, _, _)) in units.iter().enumerate() {
        let mut row = |r: usize, x: f32| {
            for &l in &rows[r].lines {
                for &i in &lines[l].strokes {
                    shift[i] = vec2(x, dy[u]);
                }
            }
        };
        match unit {
            Unit::Row(r) => row(*r, dx[*r]),
            Unit::Band { rows: rs, blocks: bs } => {
                for &r in rs {
                    row(r, 0.0);
                }
                for &b in bs {
                    for &i in &blocks[b].strokes {
                        shift[i] = vec2(0.0, dy[u]);
                    }
                    for &p in &blocks[b].pictures {
                        pic_shift[p] = vec2(0.0, dy[u]);
                    }
                }
            }
        }
    }
    let mut out = page.clone();
    let mut most: f32 = 0.0;
    for i in 0..n {
        if shift[i] == Vec2::ZERO && !turned[i] {
            continue;
        }
        for (p, q) in out.strokes[i].points.iter_mut().zip(&pts[i]) {
            let to = *q + shift[i];
            most = most.max((to - pos2(p.x, p.y)).length());
            p.x = to.x;
            p.y = to.y;
        }
    }
    for (p, d) in out.pictures.iter_mut().zip(&pic_shift) {
        p.x += d.x;
        p.y += d.y;
        most = most.max(d.length());
    }
    (most >= 0.75).then_some(out)
}

fn bounds(v: &[Pos2]) -> Rect {
    let mut r = Rect::NOTHING;
    for p in v {
        r.extend_with(*p);
    }
    r
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// Things joined into groups (union–find).
struct Groups(Vec<usize>);

impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    fn root(&mut self, mut a: usize) -> usize {
        while self.0[a] != a {
            self.0[a] = self.0[self.0[a]];
            a = self.0[a];
        }
        a
    }
    fn join(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.root(a), self.root(b));
        if ra != rb {
            self.0[ra.max(rb)] = ra.min(rb);
        }
    }
    /// The groups of `items`, in the order their first member comes.
    fn groups(&mut self, items: &[usize]) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = Vec::new();
        let mut at: std::collections::HashMap<usize, usize> = Default::default();
        for &i in items {
            let r = self.root(i);
            let g = *at.entry(r).or_insert_with(|| {
                out.push(Vec::new());
                out.len() - 1
            });
            out[g].push(i);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{InkPoint, Picture, Stroke};

    fn ink(pts: &[Pos2]) -> Stroke {
        Stroke { brush: Brush::Felt, color: [20, 20, 20, 255], width: 1.6, points: pts.iter().map(|p| InkPoint { x: p.x, y: p.y, w: 1.0 }).collect() }
    }

    /// A line of print writing sitting on `base`: words of small loops, 10 pt tall.
    fn line(x: f32, base: f32, words: &[usize]) -> Vec<Stroke> {
        let mut out = Vec::new();
        let mut cx = x + 4.5;
        for &letters in words {
            for _ in 0..letters {
                out.push(ink(&(0..=24).map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    pos2(cx + 4.5 * t.cos(), base - 5.0 + 5.0 * t.sin())
                }).collect::<Vec<_>>()));
                cx += 11.0;
            }
            cx += 9.0;
        }
        out
    }

    fn turn(strokes: &mut [Stroke], about: Pos2, degrees: f32) {
        let (s, c) = degrees.to_radians().sin_cos();
        for st in strokes {
            for p in &mut st.points {
                let d = pos2(p.x, p.y) - about;
                p.x = about.x + d.x * c - d.y * s;
                p.y = about.y + d.x * s + d.y * c;
            }
        }
    }

    fn page(strokes: Vec<Stroke>) -> Page {
        Page { strokes, ..Default::default() }
    }

    /// Where a stroke sits: the bottom of its loop.
    fn bottom(s: &Stroke) -> f32 {
        s.points.iter().map(|p| p.y).fold(f32::MIN, f32::max)
    }

    fn left(s: &Stroke) -> f32 {
        s.points.iter().map(|p| p.x).fold(f32::MAX, f32::min)
    }

    #[test]
    fn crooked_lines_are_turned_level() {
        let mut strokes = line(60.0, 300.0, &[4, 3, 5, 4, 2]);
        let n = strokes.len();
        turn(&mut strokes, pos2(60.0, 300.0), -4.0);
        strokes.extend(line(60.0, 340.0, &[3, 4]));
        let out = tidy(&page(strokes), Pattern::Blank).expect("tidied");
        let first = bottom(&out.strokes[0]);
        for s in &out.strokes[..n] {
            assert!((bottom(s) - first).abs() < 0.6, "{} vs {}", bottom(s), first);
        }
        // Its left end stays where it was.
        assert!((left(&out.strokes[0]) - 60.0).abs() < 0.6);
    }

    #[test]
    fn ruled_paper_puts_writing_on_the_rules() {
        let mut strokes = line(60.0, 100.0, &[3, 4, 2]);
        let a = strokes.len();
        strokes.extend(line(60.0, 131.0, &[5, 2]));
        let b = strokes.len();
        strokes.extend(line(60.0, 160.0, &[2, 3, 3]));
        let out = tidy(&page(strokes), Pattern::Lines).expect("tidied");
        let rule = |k: f32| FIRST_RULE + k * LINE_SPACING;
        for (range, k) in [(0..a, 1.0), (a..b, 2.0), (b..out.strokes.len(), 3.0)] {
            for s in &out.strokes[range] {
                assert!((bottom(s) - rule(k)).abs() < 1.0, "{} vs rule {}", bottom(s), rule(k));
            }
        }
    }

    #[test]
    fn left_edges_line_up_and_spacing_evens_out() {
        let mut strokes = line(60.0, 200.0, &[4, 3]);
        let a = strokes.len();
        strokes.extend(line(63.5, 222.0, &[5, 2]));
        let b = strokes.len();
        strokes.extend(line(58.0, 250.0, &[3, 3]));
        let c = strokes.len();
        strokes.extend(line(90.0, 272.0, &[2, 4])); // indented on purpose
        let out = tidy(&page(strokes), Pattern::Blank).expect("tidied");
        let lefts: Vec<f32> = [0, a, b, c].iter().map(|&i| left(&out.strokes[i])).collect();
        assert!((lefts[0] - lefts[1]).abs() < 0.6 && (lefts[1] - lefts[2]).abs() < 0.6, "{lefts:?}");
        assert!((lefts[0] - 60.0).abs() < 0.6, "{lefts:?}");
        assert!((lefts[3] - 90.0).abs() < 0.6, "{lefts:?}");
        // Three gaps of 22, 28 and 22: all made the same.
        let bases: Vec<f32> = [0, a, b, c].iter().map(|&i| bottom(&out.strokes[i])).collect();
        let gaps: Vec<f32> = bases.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 0.6), "{gaps:?}");
    }

    #[test]
    fn drawings_keep_their_place_and_what_is_written_in_them() {
        let mut strokes = line(60.0, 100.0, &[4, 3]);
        strokes.extend(line(61.5, 124.0, &[4, 2]));
        // A circle with a word inside it, then more writing.
        let circle = ink(&(0..=72).map(|i| {
            let t = i as f32 / 72.0 * std::f32::consts::TAU;
            pos2(200.0 + 60.0 * t.cos(), 220.0 + 60.0 * t.sin())
        }).collect::<Vec<_>>());
        strokes.push(circle.clone());
        let label = strokes.len();
        strokes.extend(line(185.0, 225.0, &[3]));
        strokes.extend(line(60.0, 320.0, &[4, 4]));
        let mut p = page(strokes);
        p.pictures.push(Picture { id: "x".into(), x: 300.0, y: 400.0, w: 120.0, h: 90.0, diagram: None, text: None });
        let out = tidy(&p, Pattern::Lines).expect("tidied");
        // Moved up or down only, not turned or pushed sideways, and the word inside went with it.
        let i = label - 1;
        let d = vec2(out.strokes[i].points[0].x - circle.points[0].x, out.strokes[i].points[0].y - circle.points[0].y);
        assert!(d.x.abs() < 1e-3);
        for (a, b) in out.strokes[i].points.iter().zip(&circle.points) {
            assert!((a.x - b.x - d.x).abs() < 1e-3 && (a.y - b.y - d.y).abs() < 1e-3);
        }
        let moved = out.strokes[label].points[0].y - p.strokes[label].points[0].y;
        assert!((moved - d.y).abs() < 1e-3);
        assert_eq!(out.pictures[0].x, 300.0);
    }

    #[test]
    fn a_tidy_page_and_special_pages_are_left_alone() {
        let mut strokes = line(60.0, FIRST_RULE + LINE_SPACING, &[4, 3]);
        strokes.extend(line(60.0, FIRST_RULE + 2.0 * LINE_SPACING, &[2, 5]));
        assert!(tidy(&page(strokes.clone()), Pattern::Lines).is_none());
        let mut crooked = line(60.0, 300.0, &[4, 3, 5, 4]);
        turn(&mut crooked, pos2(60.0, 300.0), 3.0);
        let mut p = page(crooked);
        p.template = Some(crate::templates::Template { kind: crate::templates::Kind::Cornell, tint: 0, date: None });
        assert!(tidy(&p, Pattern::Blank).is_none());
    }

    #[test]
    fn nothing_is_pushed_off_the_page() {
        let mut strokes = Vec::new();
        let mut y = FIRST_RULE + 4.0;
        while y < PAGE_H - 10.0 {
            strokes.extend(line(60.0, y, &[3, 4]));
            y += 20.0; // closer than the rules: they can't all fit on them
        }
        if let Some(out) = tidy(&page(strokes), Pattern::Lines) {
            for s in &out.strokes {
                assert!(bottom(s) <= PAGE_H);
            }
        }
    }
}
