//! The app's icons: thin lines, one weight. (The things in the pen case are drawn in `case.rs`.)

use super::*;

/// The app's line icons: one set, one weight.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Hand,
    Text,
    Ruler,
    LaserDot,
    LaserTrail,
    Shelf,
    Undo,
    Redo,
    Insert,
    Search,
    Plus,
    Dots,
    Up,
    Down,
    Close,
}

/// A line icon in `r` (made for 22 points).
pub(super) fn draw_icon(p: &Painter, r: Rect, icon: Icon, c: Color32) {
    let k = r.width().min(r.height()) / 22.0;
    let s = egui::Stroke::new(1.8 * k.max(0.8), c);
    let o = r.center();
    let at = |x: f32, y: f32| o + vec2(x, y) * k;
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    match icon {
        // An open hand: what moves the page.
        Icon::Hand => line(&[
            (-3.5, 9.0), (-8.5, 2.5), (-7.0, 0.5), (-4.5, 2.5), (-4.5, -6.5), (-1.8, -6.5), (-1.8, -0.5), (-1.8, -8.5), (0.9, -8.5), (0.9, -0.5),
            (0.9, -7.5), (3.6, -7.5), (3.6, 0.0), (3.6, -5.0), (6.3, -5.0), (6.3, 4.0), (4.5, 9.0), (-3.5, 9.0),
        ]),
        Icon::Text => {
            line(&[(-7.0, -5.0), (-7.0, -8.0), (7.0, -8.0), (7.0, -5.0)]);
            line(&[(0.0, -8.0), (0.0, 8.0)]);
            line(&[(-3.0, 8.0), (3.0, 8.0)]);
        }
        Icon::Ruler => {
            line(&[(-9.5, 5.0), (5.0, -9.5), (9.5, -5.0), (-5.0, 9.5), (-9.5, 5.0)]);
            for i in 0..4 {
                let q = -6.5 + 3.6 * i as f32;
                line(&[(q, -4.5 - q), (q + 2.0, -2.5 - q)]);
            }
        }
        Icon::LaserDot | Icon::LaserTrail => {
            line(&[(1.0, 2.5), (6.5, 8.0), (8.5, 6.0), (3.0, 0.5), (1.0, 2.5)]);
            if icon == Icon::LaserDot {
                p.circle_filled(at(-4.0, -4.0), 2.2 * k, c);
                for (x, y) in [(-1.0, 0.0), (0.0, -1.0), (0.7, -0.7), (-0.7, 0.7), (-0.7, -0.7)] {
                    line(&[(-4.0 + x * 4.0, -4.0 + y * 4.0), (-4.0 + x * 6.0, -4.0 + y * 6.0)]);
                }
            } else {
                line(&[(0.0, 0.0), (-3.0, -1.0), (-3.5, -4.0), (-7.0, -4.5), (-7.5, -8.0)]);
            }
        }
        // Notebooks standing on a shelf, one leaning.
        Icon::Shelf => {
            line(&[(-9.0, 9.0), (9.0, 9.0)]);
            line(&[(-7.5, 9.0), (-7.5, -8.0), (-3.0, -8.0), (-3.0, 9.0)]);
            line(&[(-3.0, -5.0), (1.5, -5.0), (1.5, 9.0)]);
            line(&[(3.5, -5.5), (7.0, -6.5), (9.0, 9.0)]);
            line(&[(3.5, -5.5), (5.0, 9.0)]);
        }
        Icon::Undo | Icon::Redo => {
            let f = if icon == Icon::Undo { 1.0 } else { -1.0 };
            let mut pts = vec![(-8.0 * f, -4.0)];
            pts.extend((0..=14).map(|i| i as f32 / 14.0 * std::f32::consts::PI - std::f32::consts::FRAC_PI_2).map(|a| (f * (2.0 + 6.0 * a.cos()), 1.5 + 5.5 * a.sin())));
            pts.push((-4.0 * f, 7.0));
            line(&pts);
            line(&[(-4.0 * f, -8.0), (-8.0 * f, -4.0), (-4.0 * f, 0.0)]);
        }
        // A sheet with something being put on it.
        Icon::Insert => {
            line(&[(2.0, -8.5), (-7.5, -8.5), (-7.5, 8.5), (7.5, 8.5), (7.5, -1.0)]);
            line(&[(-3.5, 2.5), (3.5, 2.5)]);
            line(&[(0.0, -1.0), (0.0, 6.0)]);
            line(&[(7.0, -9.5), (7.0, -4.5)]);
            line(&[(4.5, -7.0), (9.5, -7.0)]);
        }
        Icon::Search => {
            p.circle_stroke(at(-1.5, -1.5), 6.0 * k, s);
            line(&[(3.0, 3.0), (8.5, 8.5)]);
        }
        Icon::Plus => {
            line(&[(-7.0, 0.0), (7.0, 0.0)]);
            line(&[(0.0, -7.0), (0.0, 7.0)]);
        }
        Icon::Dots => {
            for x in [-6.5, 0.0, 6.5] {
                p.circle_filled(at(x, 0.0), 2.0 * k, c);
            }
        }
        Icon::Up => line(&[(-5.5, 3.0), (0.0, -3.0), (5.5, 3.0)]),
        Icon::Down => line(&[(-5.5, -3.0), (0.0, 3.0), (5.5, -3.0)]),
        Icon::Close => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(5.0, -5.0), (-5.0, 5.0)]);
        }
    }
}
