//! Toolbar tools drawn like the real thing: a pen in the ink's colour with a shaded body, a
//! highlighter with a chisel tip, a rubber eraser in its sleeve, a wooden ruler, a laser pointer
//! with its glow, a rope lasso and a hand.

use super::*;
use egui::epaint::Mesh;
use std::f32::consts::FRAC_1_SQRT_2;

fn shade(c: Color32, f: f32) -> Color32 {
    if f >= 0.0 { c.lerp_to_gamma(Color32::WHITE, f.min(1.0)) } else { c.lerp_to_gamma(Color32::BLACK, (-f).min(1.0)) }
}

/// Light across a round body, lit from the top left: s goes from -1 (top left edge) to 1.
fn round_light(s: f32) -> f32 {
    let hi = (1.0 - ((s + 0.4) / 0.5).powi(2)).max(0.0) * 0.55;
    let lo = ((s + 0.1).max(0.0) / 1.1).powi(2) * 0.5;
    hi - lo
}

/// Light across a flat block: brighter on the top left edge, darker on the other.
fn flat_light(s: f32) -> f32 {
    if s < -0.75 { 0.35 } else { -0.18 * (s + 0.2) }
}

/// A shaded body from `a` to `b`, `ra` wide at `a` and `rb` at `b` (a cone when they differ).
fn body(p: &Painter, a: Pos2, b: Pos2, ra: f32, rb: f32, base: Color32, light: fn(f32) -> f32) {
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    let n = if n.x + n.y > 0.0 { n } else { -n }; // +n points down-right, away from the light
    let k = 12;
    let mut mesh = Mesh::default();
    for i in 0..=k {
        let s = -1.0 + 2.0 * i as f32 / k as f32;
        let col = shade(base, light(s));
        mesh.colored_vertex(a + n * s * ra, col);
        mesh.colored_vertex(b + n * s * rb, col);
    }
    for i in 0..k as u32 {
        let j = i * 2;
        mesh.add_triangle(j, j + 1, j + 2);
        mesh.add_triangle(j + 1, j + 3, j + 2);
    }
    p.add(Shape::mesh(mesh));
}

/// A thin darker outline around a body, which also smooths its edges.
fn rim(p: &Painter, a: Pos2, b: Pos2, ra: f32, rb: f32, col: Color32) {
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::closed_line(vec![a + n * ra, b + n * rb, b - n * rb, a - n * ra], egui::Stroke::new(0.8, col)));
}

fn capsule(p: &Painter, a: Pos2, b: Pos2, w: f32, c: Color32) {
    p.line_segment([a, b], egui::Stroke::new(w, c));
    p.circle_filled(a, w / 2.0, c);
    p.circle_filled(b, w / 2.0, c);
}

pub(super) fn draw_tool_icon(p: &Painter, r: Rect, tool: Tool, pen_c: Color32, hl_c: Color32, brush: Brush, dark: bool) {
    let k = r.width() / 22.0;
    let m = r.center();
    // Tools lie from the bottom left (tip) to the top right.
    let d = vec2(FRAC_1_SQRT_2, -FRAC_1_SQRT_2);
    let n = vec2(FRAC_1_SQRT_2, FRAC_1_SQRT_2);
    let edge = if dark { Color32::from_white_alpha(70) } else { Color32::from_black_alpha(70) };
    let silver = Color32::from_rgb(0xC4, 0xC8, 0xD0);
    // The tools show their colour solid, whatever the ink's opacity.
    let solid = |c: Color32| {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        Color32::from_rgb(r, g, b)
    };
    let (pen_c, hl_c) = (solid(pen_c), solid(hl_c));
    match tool {
        Tool::Pen => {
            let tip = m - d * 14.5 * k + n * 0.5 * k;
            let nib = tip + d * 5.0 * k;
            let grip = tip + d * 10.0 * k;
            let end = tip + d * 29.0 * k;
            let rb = 3.5 * k;
            // Body in the ink's colour, rounded end, metal band.
            p.circle_filled(end, rb, shade(pen_c, -0.15));
            body(p, grip, end, rb, rb, pen_c, round_light);
            rim(p, grip, end, rb, rb, edge);
            body(p, end - d * 6.0 * k, end - d * 4.4 * k, rb + 0.2, rb + 0.2, silver, round_light);
            match brush {
                Brush::Fountain => {
                    body(p, nib, grip, 1.8 * k, rb, Color32::from_rgb(0x2A, 0x2A, 0x30), round_light);
                    let gold = Color32::from_rgb(0xD9, 0xB0, 0x52);
                    body(p, tip, nib, 0.3 * k, 1.9 * k, gold, round_light);
                    p.line_segment([tip + d * 0.8 * k, nib - d * 1.2 * k], egui::Stroke::new(0.7, shade(gold, -0.55)));
                    p.circle_filled(nib - d * 1.6 * k, 0.7 * k, shade(gold, -0.55));
                }
                Brush::Brush => {
                    body(p, nib, grip, 2.4 * k, rb, silver, round_light);
                    body(p, tip - d * 1.0 * k, nib, 0.2 * k, 2.4 * k, pen_c, round_light);
                }
                Brush::Felt | Brush::Highlighter => {
                    body(p, nib, grip, 1.7 * k, rb, Color32::from_rgb(0xE2, 0xE3, 0xE8), round_light);
                    rim(p, nib, grip, 1.7 * k, rb, edge);
                    body(p, tip, nib, 0.8 * k, 1.7 * k, pen_c, round_light);
                    p.circle_filled(tip, 0.8 * k, shade(pen_c, -0.1));
                }
            }
        }
        Tool::Highlighter => {
            let tip = m - d * 13.5 * k + n * 0.5 * k;
            let nib = tip + d * 4.5 * k;
            let cap = tip + d * 11.0 * k;
            let end = tip + d * 28.0 * k;
            let rb = 4.6 * k;
            let shell = hl_c.lerp_to_gamma(Color32::WHITE, 0.55);
            p.circle_filled(end, rb, shade(shell, -0.12));
            body(p, cap, end, rb, rb, shell, round_light);
            rim(p, cap, end, rb, rb, edge);
            // The coloured collar and the chisel tip.
            body(p, nib, cap, 3.2 * k, rb, hl_c, round_light);
            rim(p, nib, cap, 3.2 * k, rb, edge);
            let chisel = vec![tip - n * 2.8 * k + d * 1.8 * k, tip + n * 2.6 * k - d * 0.4 * k, nib + n * 2.9 * k, nib - n * 2.9 * k];
            p.add(Shape::convex_polygon(chisel, shade(hl_c, -0.12), egui::Stroke::new(0.7, shade(hl_c, -0.4))));
            // A stroke of highlight under it.
            let y = r.bottom() + 1.5 * k;
            p.line_segment([pos2(r.left() - 2.0 * k, y), pos2(r.left() + 9.0 * k, y)], egui::Stroke::new(2.6 * k, hl_c.gamma_multiply(0.6)));
        }
        Tool::Eraser => {
            let a = m - d * 12.0 * k;
            let mid = m - d * 3.5 * k;
            let b = m + d * 12.0 * k;
            let w = 5.4 * k;
            let rubber = Color32::from_rgb(0xF3, 0x93, 0xA6);
            let sleeve = Color32::from_rgb(0x3F, 0x7A, 0xD8);
            body(p, a, mid, w, w, rubber, flat_light);
            body(p, mid, b, w + 0.4, w + 0.4, sleeve, flat_light);
            // White stripe printed on the sleeve.
            body(p, mid + d * 6.0 * k, mid + d * 8.0 * k, w + 0.4, w + 0.4, Color32::from_rgb(0xF4, 0xF6, 0xFA), flat_light);
            rim(p, a, b, w + 0.4, w + 0.4, edge);
            // Worn, rounded rubber end.
            p.line_segment([a - n * w * 0.8, a + n * w * 0.8], egui::Stroke::new(1.0, shade(rubber, 0.35)));
        }
        Tool::Ruler => {
            let a = m - d * 15.0 * k;
            let b = m + d * 15.0 * k;
            let w = 4.6 * k;
            let wood = Color32::from_rgb(0xE9, 0xC2, 0x76);
            body(p, a, b, w, w, wood, flat_light);
            rim(p, a, b, w, w, edge);
            let ink = Color32::from_rgb(0x6E, 0x4E, 0x20);
            for i in 1..10 {
                let q = a + d * (i as f32 * 3.0 * k) - n * w;
                let len = if i % 5 == 0 { 4.2 } else if i % 2 == 0 { 3.0 } else { 2.0 };
                p.line_segment([q, q + n * len * k], egui::Stroke::new(0.9, ink));
            }
            p.circle_filled(b - d * 3.0 * k + n * 1.2 * k, 1.1 * k, shade(wood, -0.45));
        }
        Tool::Laser => {
            let tip = m - d * 11.0 * k;
            let end = m + d * 15.0 * k;
            let rb = 2.6 * k;
            p.circle_filled(end, rb, shade(silver, -0.2));
            body(p, tip + d * 2.5 * k, end, 1.8 * k, rb, silver, round_light);
            rim(p, tip + d * 2.5 * k, end, 1.8 * k, rb, edge);
            body(p, m + d * 4.0 * k, m + d * 6.5 * k, rb + 0.3, rb + 0.3, Color32::from_rgb(0x26, 0x26, 0x2C), round_light);
            // The red glow at the tip.
            let red = Color32::from_rgb(0xFF, 0x3B, 0x3B);
            for (rad, a) in [(8.0, 0.10), (5.5, 0.22), (3.6, 0.5)] {
                p.circle_filled(tip, rad * k, red.gamma_multiply(a));
            }
            p.circle_filled(tip, 2.3 * k, red);
            p.circle_filled(tip - vec2(0.6, 0.6) * k, 0.9 * k, Color32::from_rgb(0xFF, 0xD6, 0xD6));
        }
        Tool::Lasso => {
            let rope = Color32::from_rgb(0xCB, 0x9C, 0x5C);
            let twist = shade(rope, -0.45);
            let c0 = m + vec2(1.5, -3.0) * k;
            let loop_pts: Vec<Pos2> = (0..=40).map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU + 2.2;
                c0 + vec2(a.cos() * 9.5, a.sin() * 6.5) * k
            }).collect();
            let knot = loop_pts[0];
            let tail: Vec<Pos2> = (0..=12).map(|i| {
                let t = i as f32 / 12.0;
                knot + vec2(-3.5 * t - 1.5 * (t * 3.0).sin() * (1.0 - t), 10.0 * t) * k
            }).collect();
            for pts in [&loop_pts, &tail] {
                p.add(Shape::line(pts.clone(), egui::Stroke::new(3.4 * k, shade(rope, -0.3))));
                p.add(Shape::line(pts.clone(), egui::Stroke::new(2.4 * k, rope)));
                // Twisted strands.
                for w in pts.windows(2).step_by(1) {
                    let dir = (w[1] - w[0]).normalized();
                    let nn = vec2(-dir.y, dir.x);
                    let c = w[0];
                    p.line_segment([c - nn * 1.1 * k - dir * 0.6 * k, c + nn * 1.1 * k + dir * 0.6 * k], egui::Stroke::new(0.6, twist));
                }
            }
            p.circle_filled(knot, 2.4 * k, shade(rope, -0.2));
            p.circle_filled(knot - vec2(0.6, 0.6) * k, 1.0 * k, shade(rope, 0.3));
        }
        Tool::Text => {
            // A keyboard key with a T in the pen's colour.
            let cap = if dark { Color32::from_rgb(0x4A, 0x4D, 0x57) } else { Color32::from_rgb(0xF4, 0xF5, 0xF8) };
            let key = Rect::from_center_size(m + vec2(0.0, 0.6) * k, vec2(19.0, 18.0) * k);
            p.rect_filled(key.translate(vec2(0.0, 1.6) * k), 4.2 * k, shade(cap, -0.42));
            p.rect_filled(key, 4.2 * k, shade(cap, -0.12));
            let face = Rect::from_min_max(key.min + vec2(1.6, 1.1) * k, key.max - vec2(1.6, 2.6) * k);
            p.rect_filled(face, 3.4 * k, cap);
            p.rect_stroke(key, 4.2 * k, egui::Stroke::new(0.8, edge), egui::StrokeKind::Outside);
            let c = face.center();
            let ink = egui::Stroke::new(2.3 * k, pen_c);
            p.line_segment([c + vec2(-4.6, -4.4) * k, c + vec2(4.6, -4.4) * k], ink);
            p.line_segment([c + vec2(0.0, -4.4) * k, c + vec2(0.0, 4.8) * k], ink);
        }
        Tool::Hand => {
            let skin = Color32::from_rgb(0xF6, 0xCC, 0xA3);
            let line = Color32::from_rgb(0xB8, 0x7E, 0x52);
            let palm = Rect::from_center_size(m + vec2(0.8, 4.5) * k, vec2(13.0, 10.5) * k);
            let fingers: Vec<(Pos2, Pos2)> = (0..4)
                .map(|j| {
                    let x = palm.left() + (1.8 + j as f32 * 3.15) * k;
                    let top = palm.top() - [6.5, 9.5, 8.8, 6.0][j] * k;
                    (pos2(x, palm.top() + 2.0 * k), pos2(x, top))
                })
                .collect();
            let thumb = (pos2(palm.left() + 1.5 * k, palm.center().y + 1.0 * k), pos2(palm.left() - 3.6 * k, palm.top() + 0.5 * k));
            // Outline first, then the skin on top, so the gaps between fingers show as lines.
            p.rect_filled(palm.expand(0.9 * k), 4.5 * k, line);
            for (a, b) in fingers.iter().chain([&thumb]) {
                capsule(p, *a, *b, 4.6 * k, line);
            }
            p.rect_filled(palm, 4.0 * k, skin);
            for (a, b) in fingers.iter().chain([&thumb]) {
                capsule(p, *a, *b, 2.8 * k, skin);
            }
        }
    }
}
