//! Tidying a page: crooked lines of writing are turned level, lines that start almost at the same
//! place are lined up, and lines are evenly spaced — on ruled paper each one sits on a rule, on
//! squared or dotted paper on the grid. The first line of a box of typed text is put on them too.
//! Drawings, charts and pictures keep their place and shape, together with anything written inside
//! them, and writing next to a drawing stays with it. Ink is only moved (and crooked lines turned),
//! never redrawn or resized.
//!
//! How the page is read:
//! - the usual height of the writing (`h`) is the median height of the strokes;
//! - tall or big strokes, pictures and charts make up drawings ("blocks"), with what is inside;
//! - a fraction written one over the other (writing just above and just below a flat stroke, over
//!   it) is kept whole, and sits on its line at the height of its bar;
//! - the other strokes are linked into lines: next to each other and at the same height. Dots,
//!   accents and underlines go with the line they belong to, and so does a little writing tucked
//!   just above or below a line: exponents, indices, the limits of a sum;
//! - where a line sits and how it slants is read from the writing on its level, not from its
//!   fractions, exponents and indices;
//! - lines at the same height (a title and a date at the other end) make one row;
//! - a drawing and the rows beside it move together, as they are.

use crate::model::{Brush, Page, Pattern, Picture, GRID_SPACING, LINE_SPACING, PAGE_H};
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

/// A fraction written one over the other: its bar, the writing above and below it, and theirs.
struct Stack {
    /// The widest bar.
    bar: usize,
    strokes: Vec<usize>,
    /// Where it stands in a line: across the whole fraction, as tall as writing about the bar.
    link: Rect,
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
    if page.background.is_some() || page.template.is_some() {
        return None;
    }
    arrange(page, pattern, 2)
}

/// The page with only these strokes and pictures tidied, or `None` when there is nothing to do.
/// The rest stays where it is. On a template or a PDF page, which has no rules of its own, writing
/// is levelled and evenly spaced as on blank paper.
pub fn tidy_part(page: &Page, pattern: Pattern, strokes: &[usize], pictures: &[usize]) -> Option<Page> {
    let pattern = if page.background.is_some() || page.template.is_some() { Pattern::Blank } else { pattern };
    let strokes: Vec<usize> = strokes.iter().copied().filter(|&i| i < page.strokes.len()).collect();
    let pictures: Vec<usize> = pictures.iter().copied().filter(|&i| i < page.pictures.len()).collect();
    let part = Page {
        strokes: strokes.iter().map(|&i| page.strokes[i].clone()).collect(),
        pictures: pictures.iter().map(|&i| page.pictures[i].clone()).collect(),
        ..Default::default()
    };
    let done = arrange(&part, pattern, 1)?;
    let mut out = page.clone();
    for (&i, s) in strokes.iter().zip(done.strokes) {
        out.strokes[i] = s;
    }
    for (&i, p) in pictures.iter().zip(done.pictures) {
        out.pictures[i] = p;
    }
    Some(out)
}

/// The rule (or the line of the grid) nearest to `y`. None on blank paper, and above the first rule.
pub fn rule_near(y: f32, pattern: Pattern) -> Option<f32> {
    match pattern {
        Pattern::Blank => None,
        Pattern::Lines => (y > FIRST_RULE - LINE_SPACING * 0.5).then(|| FIRST_RULE + ((y - FIRST_RULE) / LINE_SPACING).round() * LINE_SPACING),
        Pattern::Grid | Pattern::Dots => Some((y / GRID_SPACING).round() * GRID_SPACING),
    }
}

/// Where the first line of a box of typed text sits on the page.
pub fn text_base(p: &Picture) -> Option<f32> {
    p.text.as_deref().map(|card| p.y + crate::text::first_baseline(card, p.w))
}

/// `least`: with fewer strokes of writing than this (and no typed text), nothing is done.
fn arrange(page: &Page, pattern: Pattern, least: usize) -> Option<Page> {
    let typed = pattern != Pattern::Blank && page.pictures.iter().any(|p| p.text.is_some());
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
    if heights.len() < least && !typed {
        return None;
    }
    let h = if heights.is_empty() { 0.35 * LINE_SPACING } else { median(&mut heights).max(4.0) };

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

    // In big writing (a title) a tall letter or a tail is no drawing: it is narrow, and next to
    // writing of nearly its size.
    while let Some(i) = ink.iter().copied().find(|&i| {
        let r = bounds(&pts[i]);
        class[i] == Some(Class::Drawing)
            && r.width() <= 2.0 * h
            && r.height() <= 4.0 * h
            && ink.iter().any(|&j| {
                let o = bounds(&pts[j]);
                let beside = r.left().max(o.left()) - r.right().min(o.right());
                class[j] == Some(Class::Writing) && r.height() <= 2.0 * o.height() && beside < 2.5 * h && o.center().y > r.top() && o.center().y < r.bottom()
            })
    }) {
        class[i] = Some(Class::Writing);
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

    // Fractions written one over the other.
    let rects: Vec<Rect> = pts.iter().map(|p| bounds(p)).collect();
    let mut free = vec![false; n];
    for &i in &ink {
        free[i] = !placed[i];
    }
    let stacks = fractions(&rects, &class, &free, h);
    // Strokes off their line's level (fractions, exponents, indices): they go with the line but
    // don't say where it sits or how it slants.
    let mut off = vec![false; n];
    let mut stack_of: Vec<Option<usize>> = vec![None; n];
    for (k, st) in stacks.iter().enumerate() {
        for &i in &st.strokes {
            stack_of[i] = Some(k);
            off[i] = true;
            placed[i] = true;
        }
    }

    // A short flat stroke beside writing, with none right above or below it, is a sign (the bars
    // of an equals sign), not an underline.
    let signs: Vec<usize> = ink
        .iter()
        .copied()
        .filter(|&i| {
            let r = rects[i];
            let near = |o: &Rect| (o.center().y - r.center().y).abs() < 1.5 * h;
            let apart = |o: &Rect| r.left().max(o.left()) - r.right().min(o.right());
            let writing: Vec<Rect> = ink.iter().filter(|&&j| class[j] == Some(Class::Writing)).map(|&j| rects[j]).filter(near).collect();
            !placed[i]
                && class[i] == Some(Class::Rule)
                && r.width() <= 3.0 * h
                && writing.iter().any(|o| apart(o) < 2.5 * h && o.top() < r.center().y && o.bottom() > r.center().y)
                && writing.iter().all(|o| apart(o) > -0.25 * r.width())
        })
        .collect();
    for i in signs {
        class[i] = Some(Class::Writing);
    }

    // Lines of writing: strokes (and fractions) next to each other at the same height.
    let words: Vec<usize> =
        ink.iter().copied().filter(|&i| !placed[i] && class[i] == Some(Class::Writing)).chain(stacks.iter().map(|st| st.bar)).collect();
    // Where each stands: a fraction about its bar, a flat stroke (a minus sign) as if a little taller.
    let link = |i: usize| match stack_of[i] {
        Some(k) => stacks[k].link,
        None if rects[i].height() < 0.3 * h => Rect::from_center_size(rects[i].center(), vec2(rects[i].width(), 0.3 * h)),
        None => rects[i],
    };
    let mut uf = Groups::new(n);
    for a in 0..words.len() {
        let ra = link(words[a]);
        for &b in &words[a + 1..] {
            let rb = link(b);
            let overlap = ra.bottom().min(rb.bottom()) - ra.top().max(rb.top());
            let gap = ra.left().max(rb.left()) - ra.right().min(rb.right());
            // (In writing bigger than the rest, a low letter and a tall one are further apart.)
            let size = h.max(ra.height().min(rb.height()).min(2.0 * h));
            if overlap > 0.0 && (ra.center().y - rb.center().y).abs() < 0.6 * size && gap < 2.5 * size {
                uf.join(words[a], b);
            }
        }
    }
    let mut lines: Vec<Line> = uf
        .groups(&words)
        .into_iter()
        .map(|items| {
            let strokes: Vec<usize> = items.iter().flat_map(|&i| stack_of[i].map_or_else(|| vec![i], |k| stacks[k].strokes.clone())).collect();
            let rect = strokes.iter().fold(Rect::NOTHING, |r, &i| r.union(rects[i]));
            Line { strokes, rect }
        })
        .collect();
    for &i in &words {
        placed[i] = true;
    }
    // Exponents, indices, the limits of a sum, a word put in above a line: a little writing tucked
    // just above or below a line goes with it. Writing smaller than the rest (an exponent, a
    // limit) may keep a little more room.
    let small = |r: Rect| r.height() <= 1.1 * h && r.width() <= 3.5 * h;
    let room = |r: Rect| if r.height() <= 0.8 * h { 0.6 * h } else { 0.35 * h };
    let gap = |a: Rect, b: Rect| (a.top() - b.bottom()).max(b.top() - a.bottom());
    let into: Vec<Option<usize>> = (0..lines.len())
        .map(|a| {
            let ra = lines[a].rect;
            if !small(ra) {
                return None;
            }
            (0..lines.len())
                .filter(|&b| {
                    let rb = lines[b].rect;
                    b != a
                        && rb.area() > ra.area()
                        && gap(ra, rb) <= room(ra)
                        && (ra.center().y - rb.center().y).abs() >= 0.6 * h
                        && ra.left() < rb.right() + 0.8 * h
                        && ra.right() > rb.left() - 0.8 * h
                })
                .min_by(|&x, &y| gap(ra, lines[x].rect).total_cmp(&gap(ra, lines[y].rect)))
        })
        .collect();
    if into.iter().any(Option::is_some) {
        // Into the line it is tucked against, or the one that goes into (always a bigger one).
        let last = |mut a: usize| {
            while let Some(b) = into[a] {
                a = b;
            }
            a
        };
        let mut new_at = vec![usize::MAX; lines.len()];
        let mut kept: Vec<Line> = Vec::new();
        for (a, line) in lines.iter().enumerate() {
            if into[a].is_none() {
                new_at[a] = kept.len();
                kept.push(Line { strokes: line.strokes.clone(), rect: line.rect });
            }
        }
        for (a, line) in lines.iter().enumerate() {
            if into[a].is_some() {
                let to = &mut kept[new_at[last(a)]];
                to.strokes.extend(&line.strokes);
                to.rect = to.rect.union(line.rect);
                for &i in &line.strokes {
                    off[i] = true;
                }
            }
        }
        lines = kept;
    }
    // Words far apart on one crooked line (a title, a formula with wide spaces) are still one line.
    // (The two bars of an equals sign may have gone to the writing on either side of it.)
    let written = |line: &Line| -> Vec<&[Pos2]> { line.strokes.iter().filter(|&&i| class[i] == Some(Class::Writing) && !off[i]).map(|&i| pts[i].as_slice()).collect() };
    while let Some((a, b)) = (0..lines.len()).flat_map(|a| (0..lines.len()).map(move |b| (a, b))).find(|&(a, b)| {
        let (ra, rb) = (lines[a].rect, lines[b].rect);
        let gap = rb.left() - ra.right();
        let apart = gap.max(ra.left() - rb.right());
        a != b
            && ((-2.0 * h..6.0 * h).contains(&gap) && one_slant(&written(&lines[a]), &written(&lines[b]), h)
                || apart < 2.5 * h && on_slant(&written(&lines[a]), &written(&lines[b]), h))
    }) {
        let more = std::mem::replace(&mut lines[b], Line { strokes: Vec::new(), rect: Rect::NOTHING });
        lines[a].strokes.extend(more.strokes);
        lines[a].rect = lines[a].rect.union(more.rect);
        lines.remove(b);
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

    // Crooked lines are turned level, about their left end. The slant is read from the writing on
    // the line's level: an exponent at the end of a level line doesn't make it look crooked.
    let mut turned = vec![false; n];
    for line in &mut lines {
        let level: Vec<usize> = line.strokes.iter().copied().filter(|&i| class[i] == Some(Class::Writing) && !off[i]).collect();
        for (&i, o) in level.iter().zip(off_level(&level.iter().map(|&i| rects[i]).collect::<Vec<_>>(), h)) {
            off[i] |= o;
        }
        let main: Vec<Pos2> = level.iter().filter(|&&i| !off[i]).flat_map(|&i| pts[i].iter().copied()).collect();
        if line.rect.width() < 4.0 * h || main.len() < 8 {
            continue;
        }
        let Some((mid, slope)) = fit(&main) else { continue };
        let print: Vec<&[Pos2]> = level.iter().filter(|&&i| !off[i]).map(|&i| pts[i].as_slice()).collect();
        let slope = print_slant(&print, h).unwrap_or(slope);
        let angle = slope.atan();
        if !(0.8..=10.0).contains(&angle.to_degrees().abs()) {
            continue;
        }
        let pivot = pos2(line.rect.left(), mid.y + slope * (line.rect.left() - mid.x));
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
            // Where the writing sits: near the bottom of most strokes on the line's level (a few
            // go below the line; minus signs and the like float above it).
            let strokes = || ls.iter().flat_map(|&l| lines[l].strokes.iter().copied());
            let mut bottoms: Vec<f32> = strokes()
                .filter(|&i| {
                    let r = bounds(&pts[i]);
                    class[i] == Some(Class::Writing) && !off[i] && !(r.height() < 0.45 * h && r.height() < 0.3 * r.width())
                })
                .map(|i| {
                    let mut ys: Vec<f32> = pts[i].iter().map(|p| p.y).collect();
                    ys.sort_by(f32::total_cmp);
                    ys[((ys.len() - 1) as f32 * 0.9).round() as usize]
                })
                .collect();
            if bottoms.is_empty() {
                // Only fractions: writing beside them would sit half a line below the bar.
                let mut bars: Vec<usize> = strokes().filter_map(|i| stack_of[i].map(|k| stacks[k].bar)).collect();
                bars.dedup();
                bottoms = bars.iter().map(|&b| bounds(&pts[b]).center().y + 0.5 * h).collect();
            }
            let base = if bottoms.is_empty() { rect.bottom() } else { median(&mut bottoms) };
            Row { lines: ls, rect, base }
        })
        .collect();

    // Boxes of typed text (with what is written in them) sit on the rules by their first line.
    let typed_base: Vec<Option<f32>> = blocks
        .iter()
        .map(|b| {
            let alone = typed && b.strokes.iter().all(|&i| class[i] != Some(Class::Drawing));
            let bases: Option<Vec<f32>> = b.pictures.iter().map(|&p| text_base(&page.pictures[p])).collect();
            bases.filter(|_| alone)?.into_iter().min_by(f32::total_cmp)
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
                let bases: Option<Vec<f32>> = g.iter().map(|&u| if u < k { Some(rows[u].base) } else { typed_base[u - k] }).collect();
                let base = bases.and_then(|b| b.into_iter().min_by(f32::total_cmp));
                (Unit::Band { rows: g.iter().copied().filter(|&u| u < k).collect(), blocks: g.iter().filter(|&&u| u >= k).map(|&u| u - k).collect() }, rect, base)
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
    let row_base = |u: &(Unit, Rect, Option<f32>)| u.2.filter(|_| matches!(u.0, Unit::Row(_)));
    let mut gaps: Vec<f32> = units
        .windows(2)
        .filter_map(|w| match (row_base(&w[0]), row_base(&w[1])) {
            (Some(a), Some(b)) if b - a > 0.8 * h && b - a < 2.6 * h => Some(b - a),
            _ => None,
        })
        .collect();
    let pitch = (!gaps.is_empty()).then(|| median(&mut gaps)).map(|p| if grid { (p / GRID_SPACING).round().max(1.0) * GRID_SPACING } else { p });
    let on_grid = |y: f32| (y / GRID_SPACING).round() * GRID_SPACING;
    let mut dy = vec![0.0f32; units.len()];
    // Typed text and the writing beside it: how much further each goes, to its own rule.
    let mut row_dy = vec![0.0f32; rows.len()];
    let mut block_dy = vec![0.0f32; blocks.len()];
    // The unit above: its bottom before and after, and its writing line before and after.
    let mut prev: Option<(f32, f32, Option<(f32, f32)>)> = None;
    let mut last_rule: Option<i32> = None;
    for (u, (unit, rect, base)) in units.iter().enumerate() {
        let keep_gap = prev.map_or(0.0, |(ob, nb, _)| nb - ob);
        // Room kept above it: never less than it had, up to a little (a sum's lower limit doesn't
        // end up touching the line under it).
        let clear = prev.map_or(0.1 * h, |(ob, _, _)| (rect.top() - ob).clamp(0.1 * h, 0.4 * h));
        let d = match (unit, *base) {
            (_, Some(base)) if pattern == Pattern::Lines && base > FIRST_RULE - LINE_SPACING * 0.5 => {
                let mut k = ((base - FIRST_RULE) / LINE_SPACING).round() as i32;
                if let Some(l) = last_rule {
                    k = k.max(l + 1);
                }
                let mut d = FIRST_RULE + k as f32 * LINE_SPACING - base;
                while prev.is_some_and(|(_, nb, _)| rect.top() + d < nb + clear) && k < 60 {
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
                    while rect.top() + d < nb + clear {
                        d += if grid { GRID_SPACING } else { nb + clear - rect.top() - d };
                    }
                }
                d
            }
            (Unit::Band { .. }, Some(base)) if grid => {
                let mut d = on_grid(base + keep_gap) - base;
                while prev.is_some_and(|(_, nb, _)| rect.top() + d < nb + clear) {
                    d += GRID_SPACING;
                }
                d
            }
            _ => keep_gap,
        };
        dy[u] = d;
        let mut bottom = rect.bottom() + d;
        if let (Unit::Band { rows: rs, blocks: bs }, Some(_)) = (unit, *base) {
            let own = |b: f32| rule_near(b + d, pattern).map_or(0.0, |r| r - b - d);
            // Two lines of writing never end up on the same rule: then all of it moves as one.
            let mut to: Vec<f32> = rs.iter().map(|&r| rows[r].base + own(rows[r].base)).collect();
            to.sort_by(f32::total_cmp);
            if to.windows(2).all(|w| w[1] - w[0] > 1.0) {
                for &r in rs {
                    row_dy[r] = own(rows[r].base);
                    bottom = bottom.max(rows[r].rect.bottom() + d + row_dy[r]);
                }
                for &b in bs {
                    block_dy[b] = typed_base[b].map_or(0.0, own);
                    bottom = bottom.max(blocks[b].rect.bottom() + d + block_dy[b]);
                }
            }
        }
        prev = Some((rect.bottom(), bottom, row_base(&units[u]).map(|b| (b, b + d))));
    }
    // Nothing pushed off the page: if it doesn't fit, lines stay at their heights.
    if units.iter().zip(&dy).any(|((_, r, _), &d)| (d > 0.0 && r.bottom() + d > PAGE_H - 2.0) || (d < 0.0 && r.top() + d < 2.0)) {
        dy.iter_mut().chain(&mut row_dy).chain(&mut block_dy).for_each(|d| *d = 0.0);
    }

    // Move everything.
    let mut shift = vec![Vec2::ZERO; n];
    let mut pic_shift = vec![Vec2::ZERO; m];
    for (u, (unit, _, _)) in units.iter().enumerate() {
        let mut row = |r: usize, x: f32| {
            for &l in &rows[r].lines {
                for &i in &lines[l].strokes {
                    shift[i] = vec2(x, dy[u] + row_dy[r]);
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
                        shift[i] = vec2(0.0, dy[u] + block_dy[b]);
                    }
                    for &p in &blocks[b].pictures {
                        pic_shift[p] = vec2(0.0, dy[u] + block_dy[b]);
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

/// Fractions written one over the other: a flat stroke with writing just above and just below it,
/// over it, that stands on its own there (unlike words on the lines above and below a minus sign:
/// those go on past it). With them go what else lies over the bar close by: exponents, accents,
/// the parts of fractions inside them.
fn fractions(r: &[Rect], class: &[Option<Class>], free: &[bool], h: f32) -> Vec<Stack> {
    let n = r.len();
    let is = |i: usize, c: Class| free[i] && class[i] == Some(c);
    let flat = |i: usize| (is(i, Class::Writing) || is(i, Class::Rule)) && r[i].height() < 0.45 * h && r[i].height() < 0.3 * r[i].width() && r[i].width() > 0.7 * h;
    let loose = |i: usize| free[i] && class[i] != Some(Class::Drawing);
    let mut uf = Groups::new(n);
    let mut taken = vec![false; n];
    let mut bars = Vec::new();
    for b in (0..n).filter(|&i| flat(i)) {
        let rb = r[b];
        let level = rb.center().y;
        let (lo, hi) = (rb.left() - 0.3 * h, rb.right() + 0.3 * h);
        let over = |j: usize| j != b && r[j].left() >= lo && r[j].right() <= hi;
        let above: Vec<usize> = (0..n).filter(|&j| loose(j) && over(j) && r[j].bottom() <= level && r[j].bottom() > rb.top() - 0.9 * h).collect();
        let below: Vec<usize> = (0..n).filter(|&j| loose(j) && over(j) && r[j].top() >= level && r[j].top() < rb.bottom() + 0.9 * h).collect();
        let writing = |part: &[usize]| part.iter().any(|&j| is(j, Class::Writing) && !flat(j));
        if !writing(&above) || !writing(&below) {
            continue;
        }
        // Nothing beside the numerator (or denominator) at its height that keeps clear of the bar's
        // height, as the rest of a word would.
        let alone = |part: &[usize], up: bool| {
            let pr = part.iter().fold(Rect::NOTHING, |a, &j| a.union(r[j]));
            !(0..n).any(|k| {
                let rk = r[k];
                is(k, Class::Writing)
                    && k != b
                    && !over(k)
                    && if up { rk.bottom() < level - 0.15 * h } else { rk.top() > level + 0.15 * h }
                    && rk.bottom().min(pr.bottom()) - rk.top().max(pr.top()) > 0.5 * rk.height().min(pr.height())
                    && rk.right() > pr.left() - 0.5 * h
                    && rk.left() < pr.right() + 0.5 * h
            })
        };
        if !alone(&above, true) || !alone(&below, false) {
            continue;
        }
        bars.push(b);
        taken[b] = true;
        for &j in above.iter().chain(&below) {
            uf.join(b, j);
            taken[j] = true;
        }
    }
    if bars.is_empty() {
        return Vec::new();
    }
    let widest = |g: &[usize]| *g.iter().filter(|i| bars.contains(i)).max_by(|&&a, &&b| r[a].width().total_cmp(&r[b].width())).expect("a bar");
    for _ in 0..2 {
        let members: Vec<usize> = (0..n).filter(|&i| taken[i]).collect();
        for g in uf.groups(&members) {
            let bar = widest(&g);
            let rect = g.iter().fold(Rect::NOTHING, |a, &j| a.union(r[j]));
            let (lo, hi, level) = (r[bar].left() - 0.3 * h, r[bar].right() + 0.3 * h, r[bar].center().y);
            for j in 0..n {
                let rj = r[j];
                let at_bar = rj.top() < level + 0.25 * h && rj.bottom() > level - 0.25 * h;
                if !taken[j] && loose(j) && !at_bar && rj.left() >= lo && rj.right() <= hi && rj.height() < 1.5 * h && rj.bottom() > rect.top() - 0.6 * h && rj.top() < rect.bottom() + 0.6 * h {
                    uf.join(bar, j);
                    taken[j] = true;
                }
            }
        }
    }
    let members: Vec<usize> = (0..n).filter(|&i| taken[i]).collect();
    uf.groups(&members)
        .into_iter()
        .map(|strokes| {
            let bar = widest(&strokes);
            let rect = strokes.iter().fold(Rect::NOTHING, |a, &j| a.union(r[j]));
            let level = r[bar].center().y;
            Stack { bar, link: Rect::from_min_max(pos2(rect.left(), level - 0.5 * h), pos2(rect.right(), level + 0.5 * h)), strokes }
        })
        .collect()
}

/// Which strokes of a line are off its level: small ones well above or below the line through the
/// others (exponents, indices). That line is found through two strokes that most of the writing
/// lies along, then fitted to all of that writing.
fn off_level(r: &[Rect], h: f32) -> Vec<bool> {
    let n = r.len();
    if n < 3 {
        return vec![false; n];
    }
    let c: Vec<Pos2> = r.iter().map(|r| r.center()).collect();
    let w: Vec<f32> = r.iter().map(|r| r.width().max(1.0)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| c[a].x.total_cmp(&c[b].x));
    let near = |slope: f32, at: Pos2, i: usize| (c[i].y - at.y - slope * (c[i].x - at.x)).abs() <= 0.3 * h;
    let mut best: Option<(f32, Pos2, f32)> = None;
    for (k, &a) in order.iter().enumerate() {
        for &b in order.iter().skip(k + 1).take(24) {
            let d = c[b] - c[a];
            if d.x < h || (d.y / d.x).abs() > 0.2 {
                continue;
            }
            let slope = d.y / d.x;
            let weight: f32 = (0..n).filter(|&i| near(slope, c[a], i)).map(|i| w[i]).sum();
            if best.is_none_or(|(_, _, bw)| weight > bw) {
                best = Some((slope, c[a], weight));
            }
        }
    }
    let Some((slope, at, _)) = best else { return vec![false; n] };
    // Fitted to the strokes along it.
    let along: Vec<usize> = (0..n).filter(|&i| near(slope, at, i)).collect();
    let sw: f32 = along.iter().map(|&i| w[i]).sum();
    let (mx, my) = (along.iter().map(|&i| w[i] * c[i].x).sum::<f32>() / sw, along.iter().map(|&i| w[i] * c[i].y).sum::<f32>() / sw);
    let (sxx, sxy) = along.iter().fold((0.0, 0.0), |(a, b), &i| (a + w[i] * (c[i].x - mx) * (c[i].x - mx), b + w[i] * (c[i].x - mx) * (c[i].y - my)));
    let slope = if sxx > 1e-3 { (sxy / sxx).clamp(-0.2, 0.2) } else { slope };
    (0..n).map(|i| r[i].height() < 0.8 * h && (c[i].y - my - slope * (c[i].x - mx)).abs() > 0.3 * h).collect()
}

/// The middle of these points and how they slant (a fitted line).
fn fit(pts: &[Pos2]) -> Option<(Pos2, f32)> {
    let k = pts.len() as f32;
    let m = pos2(pts.iter().map(|p| p.x).sum::<f32>() / k, pts.iter().map(|p| p.y).sum::<f32>() / k);
    let (sxx, sxy) = pts.iter().fold((0.0, 0.0), |(a, b), p| (a + (p.x - m.x) * (p.x - m.x), b + (p.x - m.x) * (p.y - m.y)));
    (sxx >= 1e-3).then(|| (m, sxy / sxx))
}

/// The letters of a piece of writing, left to right: strokes one above the other (the bars of an
/// E, a dot on its i) are one letter. Signs made of flat strokes only (minus, equals) stand on
/// nothing and are left out.
fn letters(strokes: &[&[Pos2]], h: f32) -> Vec<Rect> {
    let mut r: Vec<Rect> = strokes.iter().map(|s| bounds(s)).collect();
    r.sort_by(|a, b| a.left().total_cmp(&b.left()));
    let flat = |r: Rect| r.height() < 0.45 * h;
    let mut out: Vec<(Rect, bool)> = Vec::new();
    for r in r {
        match out.last_mut() {
            Some((l, sign)) if l.right() - r.left() > 0.5 * l.width().min(r.width()) => {
                *l = l.union(r);
                *sign &= flat(r);
            }
            _ => out.push((r, flat(r))),
        }
    }
    out.into_iter().filter(|(_, sign)| !sign).map(|(r, _)| r).collect()
}

/// The line most of these letters stand on: its slant, and its height at x = 0. Letters with a
/// tail (y, g) and signs that float above the line don't change it.
fn lean(l: &[Rect], h: f32) -> Option<(f32, f32)> {
    let foot: Vec<Pos2> = l.iter().map(|r| pos2(r.center().x, r.bottom())).collect();
    let through = |a: Pos2, b: Pos2| {
        let slope = (b.y - a.y) / (b.x - a.x);
        (slope, a.y - slope * a.x)
    };
    let mut pairs: Vec<(f32, f32)> = Vec::new();
    for (i, &a) in foot.iter().enumerate() {
        pairs.extend(foot[i + 1..].iter().filter(|b| b.x - a.x > 2.0 * h).map(|&b| through(a, b)));
    }
    // (A long line has far more pairs than it takes to find it.)
    let some = pairs.len().div_ceil(300).max(1);
    // Each letter on the line counts for it; one that floats above it counts against it, since
    // a letter may hang below its line but hardly ever stands above it.
    let score = |(slope, at): (f32, f32)| {
        let worth = |p: &Pos2| match (p.y - slope * p.x - at) / (0.25 * h) {
            d if d.abs() <= 1.0 => 1.0 - 0.5 * d.abs(),
            d if d < 0.0 => -0.5,
            _ => 0.0,
        };
        foot.iter().map(worth).sum::<f32>()
    };
    let best = pairs.into_iter().step_by(some).map(|line| (score(line), line)).max_by(|a, b| a.0.total_cmp(&b.0))?.1;
    let on: Vec<Pos2> = foot.iter().copied().filter(|p| (p.y - best.0 * p.x - best.1).abs() <= 0.25 * h).collect();
    let (mid, slope) = fit(&on)?;
    Some((slope, mid.y - slope * mid.x))
}

/// The slant of a line of print: enough separate letters to tell where it stands. (In joined-up
/// writing a stroke is a whole word, and its bottom may be any letter's tail.)
fn print_slant(strokes: &[&[Pos2]], h: f32) -> Option<f32> {
    let l = letters(strokes, h);
    let narrow = l.iter().filter(|r| r.width() <= 2.0 * h).count();
    if narrow < 5 || narrow * 10 < l.len() * 7 {
        return None;
    }
    lean(&l, h).map(|(slope, _)| slope)
}

/// Whether two pieces of writing (each the points of its strokes) are parts of one crooked line:
/// the letters of both stand on the same slanting line, and a piece long enough to have a slant
/// of its own has that one. (Columns side by side at different heights are each level.)
fn one_slant(a: &[&[Pos2]], b: &[&[Pos2]], h: f32) -> bool {
    let (a, b) = (letters(a, h), letters(b, h));
    let all = [a.as_slice(), b.as_slice()].concat();
    let Some((slope, at)) = lean(&all, h) else { return false };
    if !(0.8..=10.0).contains(&slope.atan().to_degrees().abs()) {
        return false;
    }
    // On the line, or with a tail below it.
    let stands = |r: &&Rect| {
        let y = slope * r.center().x + at;
        let below = r.bottom() - y;
        below.abs() <= 0.35 * h || (below > 0.0 && below <= 1.5 * h && y - r.top() >= 0.4 * h)
    };
    let mut long = false;
    for piece in [&a, &b] {
        if piece.iter().filter(stands).count() * 10 < piece.len() * 6 {
            return false;
        }
        if piece.len() >= 3 && piece[piece.len() - 1].right() - piece[0].left() >= 4.0 * h {
            long = true;
            // Nearer to that slant than to level.
            if lean(piece, h).is_none_or(|(own, _)| (own - slope).abs() >= own.abs().min(0.06)) {
                return false;
            }
        }
    }
    long
}

/// Whether a letter or a sign or two, too little to have a slant, belong to this crooked line.
fn on_slant(line: &[&[Pos2]], bit: &[&[Pos2]], h: f32) -> bool {
    let l = letters(line, h);
    if l.len() < 4 || bit.is_empty() || letters(bit, h).len() > 2 || bit.len() > 6 {
        return false;
    }
    let Some((slope, at)) = lean(&l, h) else { return false };
    if !(0.8..=10.0).contains(&slope.atan().to_degrees().abs()) {
        return false;
    }
    let tall = median(&mut l.iter().map(|r| r.height()).collect::<Vec<_>>());
    bit.iter().all(|s| {
        let c = bounds(s).center();
        (-1.1 * tall..0.5 * tall).contains(&(c.y - slope * c.x - at))
    })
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
    fn words_far_apart_on_a_crooked_line_are_levelled_together() {
        // A title or a formula with wide spaces: one line, not a step for each word.
        for degrees in [-4.0, 3.0] {
            let mut strokes = line(60.0, 300.0, &[4, 2]);
            strokes.extend(line(173.0, 300.0, &[6]));
            strokes.extend(line(277.0, 300.0, &[2]));
            let n = strokes.len();
            turn(&mut strokes, pos2(60.0, 300.0), degrees);
            strokes.extend(line(60.0, 360.0, &[3, 4]));
            let out = tidy(&page(strokes), Pattern::Blank).expect("tidied");
            let first = bottom(&out.strokes[0]);
            for s in &out.strokes[..n] {
                assert!((bottom(s) - first).abs() < 0.6, "{degrees}: {} vs {first}", bottom(s));
            }
        }
    }

    /// A letter like d (tall), a (small) or y (with a tail below the line), 8 pt wide from `x`.
    fn letter(kind: char, x: f32, base: f32) -> Vec<Stroke> {
        let loop_of = |top: f32, bottom: f32| {
            ink(&(0..=24).map(|i| {
                let t = i as f32 / 24.0 * std::f32::consts::TAU;
                pos2(x + 4.0 + 4.0 * t.cos(), base + (top + bottom) / 2.0 + (bottom - top) / 2.0 * t.sin())
            }).collect::<Vec<_>>())
        };
        match kind {
            'd' => vec![loop_of(-18.0, 0.0)],
            'y' => vec![loop_of(-10.0, 9.0)],
            '=' => vec![bar(x - 2.0, x + 10.0, base - 9.0), bar(x - 2.0, x + 10.0, base - 4.0)],
            _ => vec![loop_of(-10.0, 0.0)],
        }
    }

    #[test]
    fn a_crooked_formula_with_wide_spaces_is_levelled_whole() {
        for text in ["d = d d = a a d", "daaaaa a: aaaagy", "a a d = y a d a"] {
            for (degrees, size) in [(-4.0, 1.0), (-3.0, 1.0), (3.0, 1.0), (4.0, 1.0), (-3.0, 1.3), (3.0, 1.3), (-3.0, 1.4), (3.0, 1.4)] {
                // Each stroke that tells where the line is, and how far below the line it ends.
                let (mut strokes, mut low) = (Vec::new(), Vec::new());
                let mut x = 60.0;
                for c in text.chars() {
                    match c {
                        ' ' => x += 9.0,
                        ':' => x += 20.0,
                        _ => {
                            low.push((strokes.len(), match c { 'y' | 'g' => 9.0, '=' => -9.0, _ => 0.0 } * size));
                            strokes.extend(letter(if c == 'g' { 'y' } else { c }, x, 300.0));
                            x += 11.0;
                        }
                    }
                }
                for p in strokes.iter_mut().flat_map(|s| &mut s.points) {
                    (p.x, p.y) = (60.0 + (p.x - 60.0) * size, 300.0 + (p.y - 300.0) * size);
                }
                turn(&mut strokes, pos2(60.0, 300.0), degrees);
                strokes.extend(line(60.0, 380.0, &[3, 4, 5, 3]));
                strokes.extend(line(60.0, 420.0, &[3, 4, 5, 3]));
                let out = tidy(&page(strokes), Pattern::Blank).expect("tidied");
                let bases: Vec<f32> = low.iter().map(|&(i, tail)| bottom(&out.strokes[i]) - tail).collect();
                for b in &bases {
                    assert!((b - bases[0]).abs() < 1.5 * size, "{text:?} at {degrees}, size {size}: {bases:?}");
                }
            }
        }
    }

    #[test]
    fn a_big_crooked_title_is_levelled_with_its_tails() {
        // "Lecture 3: energy" as written: the box of each stroke (left, top, right, bottom).
        let title = [
            [82.1, 65.5, 100.8, 81.2], [104.0, 66.4, 113.2, 81.8], [118.2, 67.2, 129.5, 80.0], [133.8, 61.7, 142.5, 79.0],
            [131.7, 66.3, 142.8, 67.7], [158.7, 72.0, 164.8, 78.1], [157.8, 72.5, 157.9, 72.6], [158.0, 66.8, 160.3, 72.4],
            [148.0, 67.3, 158.5, 78.4], [171.8, 65.2, 180.9, 73.5], [169.9, 66.2, 171.7, 78.6], [184.4, 63.7, 193.6, 79.1],
            [210.5, 63.0, 223.4, 69.6], [209.8, 69.7, 225.6, 77.4], [234.2, 76.5, 234.6, 76.9], [233.9, 68.0, 234.4, 68.4],
            [251.6, 60.2, 260.9, 76.0], [266.8, 61.7, 287.2, 72.2], [291.0, 58.2, 299.8, 73.0], [306.6, 58.7, 315.6, 66.5],
            [305.0, 59.4, 306.4, 71.4], [318.7, 56.4, 331.9, 70.3], [322.0, 56.4, 333.8, 79.2], [341.9, 55.7, 355.8, 69.3],
            [341.8, 56.4, 357.1, 82.4],
        ];
        let mut strokes: Vec<Stroke> = title
            .iter()
            .map(|&[x0, y0, x1, y1]: &[f32; 4]| {
                let (c, r) = (pos2((x0 + x1) / 2.0, (y0 + y1) / 2.0), vec2((x1 - x0) / 2.0, (y1 - y0) / 2.0));
                ink(&(0..=24).map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    c + vec2(r.x * t.cos(), r.y * t.sin())
                }).collect::<Vec<_>>())
            })
            .collect();
        for k in 0..4 {
            strokes.extend(line(84.0, 140.0 + 40.0 * k as f32, &[3, 4, 5, 3]));
        }
        let out = tidy(&page(strokes), Pattern::Lines).expect("tidied");
        // L, e, c, r, e | e, n, e, r: all stand on one line, and g and y hang from it.
        let base = bottom(&out.strokes[0]);
        for i in [1, 2, 10, 11, 16, 17, 18] {
            assert!((bottom(&out.strokes[i]) - base).abs() < 3.5, "stroke {i}: {} vs {base}", bottom(&out.strokes[i]));
        }
        // The colon stays between its words.
        for i in [14, 15] {
            let gap = |s: &[Stroke]| left(&s[i]) - left(&s[13]);
            let was = title[i][0] - title[13][0];
            assert!((gap(&out.strokes) - was).abs() < 1.5, "dot {i}: {} vs {was}", gap(&out.strokes));
        }
        for i in [22, 24] {
            assert!((4.0..14.0).contains(&(bottom(&out.strokes[i]) - base)), "tail {i}: {} vs {base}", bottom(&out.strokes[i]));
        }
    }

    #[test]
    fn level_columns_at_different_heights_are_not_one_crooked_line() {
        let mut strokes = line(60.0, 300.0, &[4, 3]);
        let n = strokes.len();
        strokes.extend(line(185.0, 308.0, &[4, 3]));
        let out = tidy(&page(strokes.clone()), Pattern::Blank).unwrap_or(page(strokes));
        for column in [&out.strokes[..n], &out.strokes[n..]] {
            for s in column {
                assert!((bottom(s) - bottom(&column[0])).abs() < 0.1, "{} vs {}", bottom(s), bottom(&column[0]));
            }
        }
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
        p.pictures.push(Picture { id: "x".into(), x: 300.0, y: 400.0, w: 120.0, h: 90.0, diagram: None, text: None, table: None });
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

    fn typed(text: &str, x: f32, y: f32, w: f32) -> Picture {
        let card = crate::model::TextCard::new(text);
        let h = crate::text::height(&card, w);
        Picture { id: "t".into(), x, y, w, h, diagram: None, text: Some(Box::new(card)), table: None }
    }

    /// How far `y` is from the nearest rule.
    fn off_rule(y: f32, pattern: Pattern) -> f32 {
        (y - rule_near(y, pattern).unwrap()).abs()
    }

    #[test]
    fn typed_text_sits_on_the_rules() {
        for pattern in [Pattern::Lines, Pattern::Grid, Pattern::Dots] {
            // On its own, with a heading, and between lines of writing.
            let mut p = page(Vec::new());
            p.pictures.push(typed("Bring the book", 60.0, 131.0, 200.0));
            p.pictures.push(typed("# Friday\nBring the book\nand the pen", 60.0, 303.0, 200.0));
            let out = tidy(&p, pattern).expect("tidied");
            for t in &out.pictures {
                assert!(off_rule(text_base(t).unwrap(), pattern) < 0.1, "{pattern:?}");
            }
            assert!(tidy(&out, pattern).is_none(), "tidy once is tidy");
            p.strokes = line(60.0, 118.0, &[3, 4]);
            let n = p.strokes.len();
            p.strokes.extend(line(60.0, 170.0, &[3, 4]));
            let out = tidy(&p, pattern).expect("tidied");
            let base = text_base(&out.pictures[0]).unwrap();
            assert!(off_rule(base, pattern) < 0.1);
            assert!(bottom(&out.strokes[0]) < base && base < bottom(&out.strokes[n]), "in the same order");
            assert_eq!(out.pictures[0].x, 60.0);
        }
        let mut p = page(Vec::new());
        p.pictures.push(typed("Bring the book", 60.0, 131.0, 200.0));
        assert!(tidy(&p, Pattern::Blank).is_none(), "blank paper has no rules");
    }

    #[test]
    fn typed_text_and_the_writing_beside_it_share_a_rule() {
        // Writing 5 pt lower than the text it stands next to.
        let mut p = page(line(60.0, 176.0, &[3, 4]));
        p.pictures.push(typed("Bring the book", 220.0, 171.0 - 11.0 * crate::text::BASELINE, 200.0));
        let out = tidy(&p, Pattern::Lines).expect("tidied");
        let base = text_base(&out.pictures[0]).unwrap();
        assert!(off_rule(base, Pattern::Lines) < 0.1);
        assert!((bottom(&out.strokes[0]) - base).abs() < 1.0, "{} vs {base}", bottom(&out.strokes[0]));
    }

    #[test]
    fn a_chart_next_to_typed_text_is_left_with_it() {
        let mut p = page(Vec::new());
        p.pictures.push(typed("Bring the book", 60.0, 131.0, 200.0));
        p.pictures.push(Picture { id: "x".into(), x: 300.0, y: 100.0, w: 120.0, h: 90.0, diagram: None, text: None, table: None });
        assert!(tidy(&p, Pattern::Lines).is_none());
    }

    #[test]
    fn only_the_part_picked_is_tidied() {
        // Two crooked lines; the second one is picked.
        let mut strokes = line(60.0, 200.0, &[4, 3, 5]);
        turn(&mut strokes, pos2(60.0, 200.0), 4.0);
        let n = strokes.len();
        let mut second = line(60.0, 300.0, &[4, 3, 5]);
        turn(&mut second, pos2(60.0, 300.0), -4.0);
        strokes.extend(second);
        let p = page(strokes);
        let picked: Vec<usize> = (n..p.strokes.len()).collect();
        for pattern in [Pattern::Lines, Pattern::Blank] {
            let out = tidy_part(&p, pattern, &picked, &[]).expect("tidied");
            assert_eq!(out.strokes[..n], p.strokes[..n]);
            let first = bottom(&out.strokes[n]);
            assert!(out.strokes[n..].iter().all(|s| (bottom(s) - first).abs() < 0.6));
            if pattern == Pattern::Lines {
                assert!(off_rule(first, pattern) < 1.0);
            }
            assert!(tidy_part(&out, pattern, &picked, &[]).is_none(), "tidy once is tidy");
        }
        assert!(tidy_part(&p, Pattern::Lines, &[], &[]).is_none());
        assert!(tidy_part(&p, Pattern::Lines, &[999], &[999]).is_none());
        // A ready-made layout has no rules: there the line is levelled where it is.
        let mut t = p.clone();
        t.template = Some(crate::templates::Template { kind: crate::templates::Kind::Cornell, tint: 0, date: None });
        let out = tidy_part(&t, Pattern::Lines, &picked, &[]).expect("tidied");
        assert!((left(&out.strokes[n]) - 60.0).abs() < 0.6);
        assert_eq!(out.template, t.template);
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

    /// A flat stroke (a fraction bar, a minus sign) from `x0` to `x1` at `y`.
    fn bar(x0: f32, x1: f32, y: f32) -> Stroke {
        ink(&(0..=12).map(|i| pos2(x0 + (x1 - x0) * i as f32 / 12.0, y)).collect::<Vec<_>>())
    }

    /// A small loop (an exponent, an index) around `c`, 5 pt wide and 6 pt tall.
    fn script(c: Pos2) -> Stroke {
        ink(&(0..=24).map(|i| {
            let t = i as f32 / 24.0 * std::f32::consts::TAU;
            pos2(c.x + 2.5 * t.cos(), c.y + 3.0 * t.sin())
        }).collect::<Vec<_>>())
    }

    /// The same shape, wherever it went: every stroke in `strokes` moved by the same amount.
    fn moved_as_one(before: &Page, after: &Page, strokes: std::ops::Range<usize>) {
        let first = &before.strokes[strokes.start].points[0];
        let d = vec2(after.strokes[strokes.start].points[0].x - first.x, after.strokes[strokes.start].points[0].y - first.y);
        for i in strokes {
            for (a, b) in after.strokes[i].points.iter().zip(&before.strokes[i].points) {
                assert!((a.x - b.x - d.x).abs() < 1e-3 && (a.y - b.y - d.y).abs() < 1e-3, "stroke {i} moved apart");
            }
        }
    }

    #[test]
    fn a_fraction_stays_whole_and_sits_on_its_line() {
        // A line, then  x = ab/cd + y  with the fraction written one over the other, then a line.
        let mut strokes = line(60.0, 75.0, &[3, 4]);
        let f0 = strokes.len();
        strokes.extend(line(60.0, 120.0, &[1])); // x
        strokes.push(bar(75.0, 83.0, 113.0)); // =
        strokes.push(bar(75.0, 83.0, 117.0));
        strokes.extend(line(90.0, 112.0, &[2])); // over
        strokes.push(bar(88.0, 112.0, 115.0)); // the bar
        strokes.extend(line(90.0, 128.0, &[2])); // under
        strokes.push(bar(117.0, 125.0, 115.0)); // +
        strokes.push(ink(&(0..=8).map(|i| pos2(121.0, 111.0 + i as f32)).collect::<Vec<_>>()));
        strokes.extend(line(128.0, 120.0, &[1])); // y
        let f1 = strokes.len();
        strokes.extend(line(60.0, 160.0, &[4, 3]));
        let p = page(strokes);
        let out = tidy(&p, Pattern::Lines).expect("tidied");
        moved_as_one(&p, &out, f0..f1);
        // On a rule: the writing beside the fraction sits on it.
        let rule = FIRST_RULE + LINE_SPACING;
        assert!((bottom(&out.strokes[f0]) - rule).abs() < 1.0, "{} vs {rule}", bottom(&out.strokes[f0]));
    }

    #[test]
    fn exponents_and_indices_stay_with_their_line() {
        // Unevenly spaced lines; in two of them an exponent and indices that don't reach the
        // height of the writing beside them.
        let mut strokes = line(60.0, 200.0, &[3, 2]);
        let a0 = strokes.len();
        strokes.extend(line(60.0, 224.0, &[1, 1, 2])); // E = mc
        strokes.push(script(pos2(124.0, 211.0))); // ²
        let b0 = strokes.len();
        strokes.extend(line(60.0, 252.0, &[1, 1, 1])); // a + a
        strokes.push(script(pos2(71.0, 253.5))); // ₁
        strokes.push(script(pos2(111.0, 253.5))); // ₂
        let b1 = strokes.len();
        strokes.extend(line(60.0, 274.0, &[4, 2]));
        let p = page(strokes);
        let out = tidy(&p, Pattern::Blank).expect("tidied");
        moved_as_one(&p, &out, a0..b0);
        moved_as_one(&p, &out, b0..b1);
    }

    #[test]
    fn the_limits_of_a_sum_stay_with_it() {
        let mut strokes = line(60.0, 120.0, &[3, 4]);
        let s0 = strokes.len();
        // A tall sign with something above it and something below it, then the rest of the line.
        strokes.push(ink(&(0..=24).map(|i| {
            let t = i as f32 / 24.0 * std::f32::consts::TAU;
            pos2(66.0 + 6.0 * t.cos(), 152.5 + 7.5 * t.sin())
        }).collect::<Vec<_>>()));
        strokes.push(script(pos2(66.0, 138.0)));
        for x in [60.0, 66.0, 72.0] {
            strokes.push(script(pos2(x, 167.0)));
        }
        strokes.extend(line(76.0, 160.0, &[2]));
        let s1 = strokes.len();
        strokes.extend(line(60.0, 215.0, &[3, 3]));
        let p = page(strokes);
        let out = tidy(&p, Pattern::Lines).expect("tidied");
        moved_as_one(&p, &out, s0..s1);
        let rule = FIRST_RULE + 3.0 * LINE_SPACING;
        assert!((bottom(&out.strokes[s1 - 1]) - rule).abs() < 1.0, "{} vs {rule}", bottom(&out.strokes[s1 - 1]));
    }

    #[test]
    fn an_exponent_does_not_make_a_level_line_look_crooked() {
        // E = mc², level, the exponent touching the height of the c.
        let mut strokes = line(60.0, 300.0, &[1, 1, 2]);
        strokes.push(script(pos2(124.5, 291.0)));
        strokes.extend(line(60.0, 340.0, &[3, 4]));
        assert!(tidy(&page(strokes), Pattern::Blank).is_none());
    }
}
