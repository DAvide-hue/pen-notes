//! The ink of a page kept as ready-made triangles from one frame to the next.
//!
//! Every frame used to turn every stroke of every page in view, and of every page picture in the
//! small ones, into triangles again. Now a page's triangles are kept while its ink, the zoom and the
//! colours stay the same, and only moved along when the page scrolls. While writing, a frame then
//! only works out the stroke being written: that keeps the pen up with the hand on a slow tablet
//! (e-ink ones above all) and saves battery everywhere.
//!
//! See-through ink (faded colours) is drawn by `see_through`, which keeps its own work; it
//! splits the solid ink into runs so everything stays layered in the order it was drawn.

use crate::ink::Xf;
use crate::model::{PAGE_H, PAGE_W, Stroke};
use egui::epaint::{Mesh, TessellationOptions, Tessellator};
use egui::{Pos2, Rect, Shape, vec2};
use std::collections::HashMap;
use std::sync::Arc;

/// Which page: its notebook (hashed id), its number, and whether it's one of the small pictures.
pub(super) type PageKey = (u64, usize, bool);

#[derive(Default)]
pub(super) struct InkCache {
    pages: HashMap<PageKey, Kept>,
    frame: u64,
}

struct Kept {
    /// What the triangles were made from (`content_key`).
    content: u64,
    scale: f32,
    /// The part of the page (page points) whose ink is in the triangles.
    covers: Rect,
    /// Where the page's top-left corner was on screen for these triangles.
    at: Pos2,
    /// The solid ink between see-through strokes: one more run than there are see-through ones.
    runs: Vec<Arc<Mesh>>,
    vertices: usize,
    /// The zoom the page was last asked for at: triangles are only made again once the zoom
    /// holds still, not on every frame of a pinch.
    last_scale: f32,
    used: u64,
}

/// About 40 MB of triangles.
const KEEP_VERTICES: usize = 2_000_000;

impl InkCache {
    /// Once per frame: forget pages not drawn for a while, and the oldest when there are too many.
    pub fn new_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.pages.retain(|_, k| frame - k.used < 600);
        let mut total: usize = self.pages.values().map(|k| k.vertices).sum();
        while total > KEEP_VERTICES {
            let Some((&key, _)) = self.pages.iter().filter(|(_, k)| k.used + 1 < frame).min_by_key(|(_, k)| k.used) else { break };
            total -= self.pages.remove(&key).map_or(0, |k| k.vertices);
        }
    }

    /// The solid ink of a page as triangles, in runs (see the module notes), placed for `xf`; None
    /// when it isn't worth keeping this frame (the zoom is changing): then the caller draws the
    /// strokes as before. `make(covers, xf, runs)` lists the shapes of the solid ink touching
    /// `covers` (page points), drawn with `xf`, one list per run.
    pub fn page_ink(
        &mut self,
        key: PageKey,
        content: u64,
        xf: &Xf,
        clip: Rect,
        ppp: f32,
        options: TessellationOptions,
        make: impl FnOnce(Rect, &Xf) -> Vec<Vec<Shape>>,
    ) -> Option<Vec<Arc<Mesh>>> {
        let frame = self.frame;
        let page = Rect::from_min_size(Pos2::ZERO, vec2(PAGE_W, PAGE_H)).expand(40.0);
        let seen = Rect::from_min_max(xf.to_page(clip.min), xf.to_page(clip.max)).intersect(page);
        if !seen.is_positive() {
            return None;
        }
        if let Some(k) = self.pages.get_mut(&key) {
            if k.content == content && k.scale == xf.scale && k.covers.contains_rect(seen) {
                k.used = frame;
                k.last_scale = xf.scale;
                let delta = xf.origin - k.at;
                if delta != egui::Vec2::ZERO {
                    for run in &mut k.runs {
                        Arc::make_mut(run).translate(delta);
                    }
                    k.at = xf.origin;
                }
                return Some(k.runs.clone());
            }
            if k.scale != xf.scale && k.last_scale != xf.scale {
                // Zooming: wait until the zoom holds still.
                k.last_scale = xf.scale;
                k.used = frame;
                return None;
            }
        }
        // The whole page unless zoomed in a lot; then what's in view and as much again around it.
        let shown = xf.rect_to_screen(page);
        let covers = if shown.area() <= clip.area() * 4.0 { page } else { seen.expand2(seen.size() * 0.5).intersect(page) };
        let mut tess = Tessellator::new(ppp, options, [1, 1], Vec::new());
        let runs: Vec<Arc<Mesh>> = make(covers, xf)
            .into_iter()
            .map(|shapes| {
                let mut mesh = Mesh::default();
                for s in shapes {
                    tess.tessellate_shape(s, &mut mesh);
                }
                Arc::new(mesh)
            })
            .collect();
        let vertices = runs.iter().map(|m| m.vertices.len()).sum();
        self.pages.insert(key, Kept { content, scale: xf.scale, covers, at: xf.origin, runs: runs.clone(), vertices, last_scale: xf.scale, used: frame });
        Some(runs)
    }
}

fn mix(h: &mut u64, v: u64) {
    *h = (*h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    *h ^= *h >> 29;
}

/// What a page's solid ink looks like depends on: every stroke drawn (a few of its points, its
/// colour, width and kind), which are left out and why (`left_out` gives a reason other than 0:
/// a see-through stroke also starts a new run), dark mode, soft or crisp edges and the screen's
/// pixel size.
pub(super) fn content_key(strokes: &[Stroke], left_out: impl Fn(usize) -> u8, dark: bool, crisp: bool, thumbnail: bool, ppp: f32) -> u64 {
    let mut h = 0x1A7C_0DE5u64;
    mix(&mut h, strokes.len() as u64);
    mix(&mut h, dark as u64 | (crisp as u64) << 1 | (thumbnail as u64) << 2);
    mix(&mut h, ppp.to_bits() as u64);
    for (i, s) in strokes.iter().enumerate() {
        let why = left_out(i);
        if why != 0 {
            mix(&mut h, (why as u64) << 56 | i as u64);
            continue;
        }
        mix(&mut h, s.brush as u64 | (u32::from_le_bytes(s.color) as u64) << 8);
        mix(&mut h, s.width.to_bits() as u64 | (s.points.len() as u64) << 32);
        let n = s.points.len();
        if n == 0 {
            continue;
        }
        for j in [0, n / 4, n / 2, 3 * n / 4, n - 1] {
            let p = s.points[j];
            mix(&mut h, p.x.to_bits() as u64 | (p.y.to_bits() as u64) << 32);
            mix(&mut h, p.w.to_bits() as u64);
        }
    }
    h
}

/// A number for a notebook's id, for `PageKey`.
pub(super) fn notebook_key(id: &str) -> u64 {
    let mut h = 0x0B00_C5u64;
    for b in id.bytes() {
        mix(&mut h, b as u64);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Brush, InkPoint};
    use egui::pos2;

    fn line(y: f32) -> Stroke {
        Stroke { brush: Brush::Felt, color: [0, 0, 0, 255], width: 2.0, points: (0..20).map(|k| InkPoint { x: 50.0 + k as f32 * 10.0, y, w: 1.0 }).collect() }
    }

    fn shapes(strokes: &[Stroke], xf: &Xf) -> Vec<Vec<Shape>> {
        let mut out = Vec::new();
        for s in strokes {
            crate::ink::solid_stroke_shapes(s, xf, false, &mut out);
        }
        vec![out]
    }

    #[test]
    fn kept_while_nothing_changes_and_moved_when_scrolling() {
        let mut cache = InkCache::default();
        let strokes = vec![line(100.0), line(200.0)];
        let key = content_key(&strokes, |_| 0, false, false, false, 2.0);
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 1200.0));
        let xf = Xf { origin: pos2(20.0, 30.0), scale: 1.2 };
        let mut made = 0;
        cache.new_frame();
        let a = cache.page_ink((1, 0, false), key, &xf, clip, 2.0, TessellationOptions::default(), |_, xf| {
            made += 1;
            shapes(&strokes, xf)
        });
        let a = a.expect("made");
        assert_eq!(made, 1);
        assert!(!a[0].vertices.is_empty());
        let first = a[0].vertices[0].pos;
        drop(a);
        // Scrolled by 15 points: the same triangles, moved.
        cache.new_frame();
        let xf2 = Xf { origin: pos2(20.0, 15.0), scale: 1.2 };
        let b = cache.page_ink((1, 0, false), key, &xf2, clip, 2.0, TessellationOptions::default(), |_, _| {
            made += 1;
            Vec::new()
        });
        assert_eq!(made, 1);
        let b = b.expect("kept");
        assert!((b[0].vertices[0].pos.y - (first.y - 15.0)).abs() < 1e-3);
        // A stroke added: made again.
        let mut more = strokes.clone();
        more.push(line(300.0));
        let key2 = content_key(&more, |_| 0, false, false, false, 2.0);
        assert_ne!(key, key2);
        cache.new_frame();
        cache.page_ink((1, 0, false), key2, &xf2, clip, 2.0, TessellationOptions::default(), |_, xf| {
            made += 1;
            shapes(&more, xf)
        });
        assert_eq!(made, 2);
    }

    #[test]
    fn not_kept_while_zooming() {
        let mut cache = InkCache::default();
        let strokes = vec![line(100.0)];
        let key = content_key(&strokes, |_| 0, false, false, false, 2.0);
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 1200.0));
        let opts = TessellationOptions::default();
        let mut made = 0;
        for (i, scale) in [1.0, 1.1, 1.2, 1.3, 1.3, 1.3].into_iter().enumerate() {
            cache.new_frame();
            let xf = Xf { origin: pos2(10.0, 10.0), scale };
            let got = cache.page_ink((1, 0, false), key, &xf, clip, 2.0, opts, |_, xf| {
                made += 1;
                shapes(&strokes, xf)
            });
            // The first frame makes them; while the zoom changes nothing is made; once it holds
            // still (frame 4: 1.3 twice) they're made once and then kept.
            assert_eq!(got.is_some(), i == 0 || i >= 4, "frame {i}");
        }
        assert_eq!(made, 2);
    }

    #[test]
    fn edits_anywhere_in_a_stroke_change_the_key() {
        let strokes = vec![line(100.0)];
        let key = content_key(&strokes, |_| 0, false, false, false, 2.0);
        let mut moved = strokes.clone();
        for p in &mut moved[0].points {
            p.y += 3.0;
        }
        assert_ne!(key, content_key(&moved, |_| 0, false, false, false, 2.0));
        let mut recoloured = strokes.clone();
        recoloured[0].color = [200, 0, 0, 255];
        assert_ne!(key, content_key(&recoloured, |_| 0, false, false, false, 2.0));
        assert_ne!(key, content_key(&strokes, |_| 1, false, false, false, 2.0));
        assert_ne!(key, content_key(&strokes, |_| 0, true, false, false, 2.0));
    }
}
