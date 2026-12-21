//! Realistic test scenes for scribble to erase: cursive handwriting, springs and human-looking
//! scribbles, with a little randomness (fixed seeds).

use crate::model::{Brush, InkPoint, Stroke};
use egui::{Pos2, Vec2, pos2, vec2};

#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    /// -a..a
    pub fn pm(&mut self, a: f32) -> f32 {
        (self.f() * 2.0 - 1.0) * a
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.f() * (hi - lo)
    }
    pub fn int(&mut self, lo: usize, hi: usize) -> usize {
        lo + ((self.f() * (hi - lo + 1) as f32) as usize).min(hi - lo)
    }
}

pub fn stroke(pts: &[Pos2], width: f32) -> Stroke {
    Stroke { brush: Brush::Felt, color: [20, 20, 20, 255], width, points: pts.iter().map(|p| InkPoint { x: p.x, y: p.y, w: 1.0 }).collect() }
}

/// Corner cutting, keeping the ends.
pub fn smooth(pts: &[Pos2], rounds: usize) -> Vec<Pos2> {
    let mut p = pts.to_vec();
    for _ in 0..rounds {
        if p.len() < 3 {
            break;
        }
        let mut q = vec![p[0]];
        for w in p.windows(2) {
            q.push(w[0].lerp(w[1], 0.25));
            q.push(w[0].lerp(w[1], 0.75));
        }
        q.push(*p.last().unwrap());
        p = q;
    }
    p
}

/// Points about `step` apart along the line, as a tablet reports them.
pub fn dense(pts: &[Pos2], step: f32) -> Vec<Pos2> {
    let len: f32 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    if pts.len() < 2 || len < 0.01 {
        return pts.to_vec();
    }
    crate::shapes::resample(pts, ((len / step).ceil() as usize + 1).max(2))
}

/// A cursive letter: its key points (x along, y up, x-height 1), how far it goes along, and a
/// second stroke drawn after the word (the dot of an i, the bar of a t).
fn letter(c: char) -> (Vec<(f32, f32)>, f32, Option<Vec<(f32, f32)>>) {
    match c {
        'm' => (vec![(0.0, 0.0), (0.2, 0.85), (0.25, 1.0), (0.25, 0.05), (0.3, 0.7), (0.5, 1.0), (0.7, 0.7), (0.7, 0.05), (0.75, 0.7), (0.95, 1.0), (1.15, 0.7), (1.15, 0.05), (1.3, 0.1), (1.4, 0.3)], 1.4, None),
        'n' => (vec![(0.0, 0.0), (0.2, 0.85), (0.25, 1.0), (0.25, 0.05), (0.3, 0.7), (0.5, 1.0), (0.7, 0.7), (0.7, 0.05), (0.85, 0.1), (0.95, 0.3)], 0.95, None),
        'u' => (vec![(0.0, 0.1), (0.15, 1.0), (0.15, 0.25), (0.35, 0.0), (0.55, 0.25), (0.6, 1.0), (0.6, 0.2), (0.75, 0.0), (0.9, 0.3)], 0.9, None),
        'a' => (vec![(0.0, 0.3), (0.6, 0.9), (0.3, 1.0), (0.05, 0.6), (0.1, 0.1), (0.35, 0.0), (0.6, 0.5), (0.62, 1.0), (0.62, 0.15), (0.8, 0.0), (0.95, 0.3)], 0.95, None),
        'o' => (vec![(0.0, 0.3), (0.5, 0.9), (0.2, 0.95), (0.02, 0.5), (0.2, 0.02), (0.5, 0.1), (0.6, 0.6), (0.5, 0.95), (0.75, 0.8), (0.9, 0.6)], 0.9, None),
        'e' => (vec![(0.0, 0.3), (0.5, 0.55), (0.45, 0.95), (0.2, 0.9), (0.05, 0.4), (0.25, 0.0), (0.55, 0.05), (0.7, 0.3)], 0.7, None),
        'l' => (vec![(0.0, 0.3), (0.4, 1.6), (0.45, 2.3), (0.25, 2.2), (0.2, 1.6), (0.25, 0.3), (0.4, 0.0), (0.6, 0.3)], 0.6, None),
        'g' => (vec![(0.0, 0.3), (0.6, 0.9), (0.3, 1.0), (0.05, 0.6), (0.15, 0.1), (0.45, 0.15), (0.62, 0.9), (0.6, -0.6), (0.4, -1.1), (0.15, -0.9), (0.3, -0.4), (0.8, 0.1), (0.95, 0.3)], 0.95, None),
        'i' => (vec![(0.0, 0.2), (0.2, 1.0), (0.2, 0.2), (0.35, 0.0), (0.5, 0.3)], 0.5, Some(vec![(0.27, 1.55), (0.29, 1.6)])),
        't' => (vec![(0.0, 0.2), (0.25, 1.7), (0.22, 0.2), (0.4, 0.0), (0.55, 0.3)], 0.55, Some(vec![(-0.05, 1.1), (0.55, 1.15)])),
        'r' => (vec![(0.0, 0.2), (0.2, 1.0), (0.4, 0.85), (0.55, 1.0), (0.5, 0.0), (0.65, 0.3)], 0.65, None),
        'c' => (vec![(0.0, 0.3), (0.55, 0.9), (0.35, 1.0), (0.05, 0.6), (0.15, 0.05), (0.45, 0.0), (0.7, 0.3)], 0.7, None),
        'k' => (vec![(0.0, 0.3), (0.35, 2.2), (0.15, 2.1), (0.2, 0.0), (0.3, 0.6), (0.6, 0.9), (0.45, 0.5), (0.3, 0.5), (0.6, 0.0), (0.75, 0.3)], 0.75, None),
        _ => (vec![(0.0, 0.0), (0.5, 0.3)], 0.5, None),
    }
}

/// A word in cursive, its baseline starting at (x, y), x-height `h`, slanted a little. The pen
/// lifts before the letters in `lifts`; dots and bars come last.
pub fn cursive(word: &str, x: f32, y: f32, h: f32, lifts: &[usize], rng: &mut Rng) -> Vec<Stroke> {
    let slant = 0.2 + rng.pm(0.1);
    let wobble = 0.05;
    let mut pieces: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
    let mut extra: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut at = 0.0;
    for (i, c) in word.chars().enumerate() {
        let (pts, w, more) = letter(c);
        if i > 0 && lifts.contains(&i) {
            pieces.push(Vec::new());
        }
        let piece = pieces.last_mut().unwrap();
        for (k, &(px, py)) in pts.iter().enumerate() {
            if k == 0 && !piece.is_empty() {
                continue;
            }
            piece.push((at + px + rng.pm(wobble), py + rng.pm(wobble)));
        }
        if let Some(m) = more {
            extra.push(m.iter().map(|&(px, py)| (at + px + rng.pm(wobble), py + rng.pm(wobble))).collect());
        }
        at += w + 0.05;
    }
    let place = |v: &[(f32, f32)]| -> Vec<Pos2> { v.iter().map(|&(px, py)| pos2(x + (px + slant * py) * h, y - py * h)).collect() };
    let width = 2.0;
    let mut out = Vec::new();
    for p in pieces.iter().filter(|p| !p.is_empty()) {
        out.push(stroke(&dense(&smooth(&place(p), 3), 1.2), width));
    }
    for e in &extra {
        let p = place(e);
        out.push(stroke(&dense(&p, 1.0), width));
    }
    out
}

/// How far a cursive word goes along (in x-heights).
pub fn cursive_len(word: &str) -> f32 {
    word.chars().map(|c| letter(c).1 + 0.05).sum::<f32>()
}

/// A scribble as a hand makes it: back and forth along `swing` (an angle), `passes` times,
/// each pass about `amp` long, moving `drift` along the other way in all, centred on `c`.
/// Turns are rounded and the passes uneven.
pub fn scribble(c: Pos2, angle: f32, amp: f32, drift: f32, passes: usize, rng: &mut Rng) -> Stroke {
    let u = vec2(angle.cos(), angle.sin());
    scribble_along(c, u, vec2(-u.y, u.x), amp, drift, passes, rng)
}

/// The same, swinging along `u` while moving along `v` (which needn't be square to it: the passes
/// of a scribble along a line of writing lean with the hand).
pub fn scribble_along(c: Pos2, u: Vec2, v: Vec2, amp: f32, drift: f32, passes: usize, rng: &mut Rng) -> Stroke {
    let mut corners = Vec::new();
    for k in 0..=passes {
        let side = if k % 2 == 0 { -0.5 } else { 0.5 };
        let a = amp * side + rng.pm((0.08 * amp).min(0.3 * drift));
        let d = drift * (k as f32 / passes as f32 - 0.5) + rng.pm(0.15 * drift / passes as f32);
        corners.push(c + u * a + v * d);
    }
    // Turns rounded over about the gap between passes, as a hand turns, not cut short.
    let gap = (drift / passes as f32).abs().max(1.0);
    stroke(&dense(&round_corners(&dense(&corners, 0.5), gap), 1.5), 2.0)
}

/// A moving average over about `radius` of the line on either side: corners round off over
/// that much, long straight runs stay as they are.
pub fn round_corners(pts: &[Pos2], radius: f32) -> Vec<Pos2> {
    let k = ((radius / 0.5).round() as usize).max(1);
    (0..pts.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(k), (i + k).min(pts.len() - 1));
            let n = (b - a + 1) as f32;
            let sum = pts[a..=b].iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2());
            (sum / n).to_pos2()
        })
        .collect()
}

/// A scribble going round in loops while moving along, centred on `c`: `drift` long, `amp` across.
pub fn loops(c: Pos2, drift: f32, amp: f32, turns: usize, rng: &mut Rng) -> Stroke {
    let n = turns * 24;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = i as f32 / 24.0 * std::f32::consts::TAU;
            let f = i as f32 / n as f32;
            let r = 0.5 * amp * (1.0 + 0.1 * (t * 0.37).sin());
            pos2(c.x - 0.5 * drift + drift * f + 0.6 * r * t.cos(), c.y + r * t.sin() + rng.pm(0.02 * amp))
        })
        .collect();
    stroke(&dense(&pts, 1.5), 2.0)
}

/// A word in print: each letter its own stroke (a loop, a stem or a hump), `h` high.
pub fn print(x: f32, y: f32, h: f32, letters: usize, rng: &mut Rng) -> Vec<Stroke> {
    (0..letters)
        .map(|k| {
            let cx = x + (0.45 + k as f32 * 0.8) * h;
            let pts: Vec<Pos2> = match rng.int(0, 2) {
                0 => (0..=24).map(|i| {
                    let t = i as f32 / 24.0 * std::f32::consts::TAU;
                    pos2(cx + 0.32 * h * t.cos(), y - 0.5 * h + 0.5 * h * t.sin())
                }).collect(),
                1 => vec![pos2(cx, y - h), pos2(cx + rng.pm(0.05 * h), y)],
                _ => vec![pos2(cx - 0.3 * h, y), pos2(cx - 0.3 * h, y - h), pos2(cx, y - h), pos2(cx + 0.3 * h, y - 0.8 * h), pos2(cx + 0.3 * h, y)],
            };
            stroke(&dense(&smooth(&pts, 2), 1.2), 2.0)
        })
        .collect()
}

/// A spring drawn as a zig-zag from `a` to `b`: a short straight lead at each end, `teeth`
/// points each side, `amp` from the axis.
pub fn zigzag_spring(a: Pos2, b: Pos2, teeth: usize, amp: f32, rng: &mut Rng) -> Stroke {
    let along = b - a;
    let len = along.length();
    let u = along / len;
    let v = vec2(-u.y, u.x);
    let lead = 0.12 * len;
    let mut pts = vec![a, a + u * lead];
    let n = 2 * teeth;
    for k in 0..n {
        let t = lead + (len - 2.0 * lead) * (k as f32 + 0.5) / n as f32;
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        pts.push(a + u * (t + rng.pm(0.5)) + v * s * (amp + rng.pm(0.1 * amp)));
    }
    pts.push(b - u * lead);
    pts.push(b);
    stroke(&dense(&pts, 1.2), 2.0)
}

/// A coil spring drawn as loops from `a` to `b`, `amp` across.
pub fn coil_spring(a: Pos2, b: Pos2, loops: usize, amp: f32) -> Stroke {
    let along = b - a;
    let len = along.length();
    let u = along / len;
    let v = vec2(-u.y, u.x);
    let tau = std::f32::consts::TAU;
    let pitch = 1.0;
    let r = 0.35 * amp / (amp / 2.0).max(0.01) * 0.5 + 0.25;
    let total = loops as f32 * tau;
    let raw: Vec<(f32, f32)> = (0..=loops * 40)
        .map(|i| {
            let t = i as f32 / 40.0 * tau;
            (pitch * t / tau - r * t.sin(), -0.5 * t.cos())
        })
        .collect();
    let (x0, x1) = (raw[0].0, raw.last().unwrap().0);
    let _ = total;
    let pts: Vec<Pos2> = raw.iter().map(|&(x, y)| a + u * ((x - x0) / (x1 - x0) * len) + v * (y * amp)).collect();
    stroke(&dense(&pts, 1.2), 2.0)
}

pub fn line(a: Pos2, b: Pos2) -> Stroke {
    stroke(&dense(&[a, b], 1.0), 2.0)
}

pub fn dot(p: Pos2) -> Stroke {
    stroke(&[p, p + Vec2::splat(0.3)], 2.0)
}

/// The box around strokes.
pub fn bounds(s: &[Stroke]) -> egui::Rect {
    s.iter().fold(egui::Rect::NOTHING, |r, s| r.union(s.bounds()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scribble::scratched_out;

    const WORDS: [&str; 10] = ["mamma", "momento", "comune", "numero", "lungo", "tetto", "minimo", "gatto", "nome", "allora"];
    const M_WORDS: [&str; 6] = ["mm", "mamma", "momento", "comune", "minimo", "nume"];

    /// What is on the page, the new stroke, and the strokes it should take away (none: it is
    /// not a scribble at all).
    struct Scene {
        page: Vec<Stroke>,
        new: Stroke,
        target: Vec<usize>,
    }

    /// A line of words: the strokes and, for each word, which strokes are its own and where it
    /// starts and ends.
    fn text_line(x: f32, base: f32, h: f32, words: &[&str], rng: &mut Rng) -> (Vec<Stroke>, Vec<(usize, usize, f32, f32)>) {
        let mut out = Vec::new();
        let mut spans = Vec::new();
        let mut at = x;
        for w in words {
            let n = w.chars().count();
            let lifts: Vec<usize> = (1..n).filter(|_| rng.f() < 0.25).collect();
            let s = cursive(w, at, base, h, &lifts, rng);
            let first = out.len();
            out.extend(s);
            let end = at + cursive_len(w) * h + 0.3 * h;
            spans.push((first, out.len(), at, end));
            at = end + 0.9 * h + rng.pm(0.2 * h);
        }
        (out, spans)
    }

    /// A page of three lines of writing; the middle word of the middle line is the one to
    /// scribble out. Returns the page, the word's strokes and where it is (x0, x1, baseline).
    fn page(rng: &mut Rng, h: f32) -> (Vec<Stroke>, Vec<usize>, (f32, f32, f32)) {
        let gap = h * rng.range(2.2, 3.0);
        let mut all = Vec::new();
        let mut target = Vec::new();
        let mut bx = (0.0, 0.0, 0.0);
        for row in 0..3 {
            let base = 200.0 + row as f32 * gap;
            let words: Vec<&str> = (0..3).map(|_| WORDS[rng.int(0, WORDS.len() - 1)]).collect();
            let (s, spans) = text_line(60.0 + rng.pm(3.0), base, h, &words, rng);
            let off = all.len();
            all.extend(s);
            if row == 1 {
                let (a, b, x0, x1) = spans[1];
                target = (off + a..off + b).collect();
                bx = (x0, x1, base);
            }
        }
        (all, target, bx)
    }

    /// Scribbling out writing from x0 to x1: back and forth along it (kind 0), or up and down
    /// moving along it, the passes leaning with the hand (kind 1).
    fn scratch(kind: usize, x0: f32, x1: f32, base: f32, h: f32, rng: &mut Rng) -> Stroke {
        let mid = pos2(0.5 * (x0 + x1) + 0.12 * h, base - 0.5 * h + rng.pm(0.1 * h));
        let wide = x1 - x0;
        match kind {
            0 => {
                let passes = rng.int(5, 9);
                scribble(mid, rng.pm(0.6 * h / wide), wide + rng.range(0.2, 0.8) * h, h * rng.range(0.8, 1.4), passes, rng)
            }
            _ => {
                let amp = h * rng.range(1.2, 1.8);
                let pitch = amp * rng.range(0.08, 0.35);
                let drift = wide + rng.range(0.2, 0.6) * h;
                let passes = ((drift / pitch).round() as usize).max(6);
                let lean = std::f32::consts::FRAC_PI_2 + 0.2 + rng.pm(0.15);
                let tilt = rng.pm(0.05);
                scribble_along(mid, vec2(lean.cos(), lean.sin()), vec2(tilt.cos(), tilt.sin()), amp, drift, passes, rng)
            }
        }
    }

    // Scenes that should take a word away, all of it and nothing else.

    fn word_side_to_side(seed: usize) -> Scene {
        word_scribbled(0, seed)
    }

    fn word_up_and_down(seed: usize) -> Scene {
        word_scribbled(1, seed)
    }

    fn word_scribbled(kind: usize, seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 1000 * kind as u64);
        let h = rng.range(6.0, 14.0);
        let (page, target, (x0, x1, base)) = page(&mut rng, h);
        let new = scratch(kind, x0, x1, base, h, &mut rng);
        Scene { page, new, target }
    }

    fn word_looped(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 31);
        let h = rng.range(6.0, 14.0);
        let (page, target, (x0, x1, base)) = page(&mut rng, h);
        let new = loops(pos2(0.5 * (x0 + x1) + 0.1 * h, base - 0.5 * h), x1 - x0 + 0.4 * h, h * rng.range(1.2, 1.7), rng.int(6, 12), &mut rng);
        Scene { page, new, target }
    }

    fn printed_word(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 37);
        let h = rng.range(6.0, 14.0);
        let n = rng.int(2, 6);
        let mut page = print(100.0, 300.0, h, 3, &mut rng);
        let first = page.len();
        let x0 = 100.0 + 3.0 * 0.8 * h + 0.8 * h;
        page.extend(print(x0, 300.0, h, n, &mut rng));
        let last = page.len();
        page.extend(print(x0 + (n as f32 * 0.8 + 0.8) * h, 300.0, h, 3, &mut rng));
        let new = scratch(seed % 2, x0, x0 + n as f32 * 0.8 * h, 300.0, h, &mut rng);
        Scene { page, new, target: (first..last).collect() }
    }

    fn two_words(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 41);
        let h = rng.range(6.0, 14.0);
        let (page, spans) = text_line(60.0, 300.0, h, &["nome", "mamma", "gatto", "lungo"], &mut rng);
        let new = scratch(seed % 2, spans[1].2, spans[2].3, 300.0, h, &mut rng);
        Scene { page, new, target: (spans[1].0..spans[2].1).collect() }
    }

    // Scenes that should take nothing away.

    /// A spring drawn along the line it hangs on, level or upright.
    fn zigzag_spring_on_its_line(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 7);
        let len = rng.range(40.0, 120.0);
        let a = pos2(100.0, 300.0);
        let ang = if seed % 2 == 0 { 0.0 } else { std::f32::consts::FRAC_PI_2 };
        let u = vec2(ang.cos(), ang.sin());
        let b = a + u * len;
        let guide = line(a - u * rng.range(0.0, 10.0), b + u * rng.range(0.0, 10.0));
        let new = zigzag_spring(a, b, rng.int(4, 9), rng.range(4.0, 14.0), &mut rng);
        Scene { page: vec![guide], new, target: Vec::new() }
    }

    fn coil_spring_on_its_line(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 9);
        let len = rng.range(40.0, 120.0);
        let a = pos2(100.0, 300.0);
        let b = a + vec2(len, 0.0);
        let guide = line(a - vec2(rng.range(0.0, 10.0), 0.0), b + vec2(rng.range(0.0, 10.0), 0.0));
        let new = coil_spring(a, b, rng.int(4, 10), rng.range(6.0, 16.0));
        Scene { page: vec![guide], new, target: Vec::new() }
    }

    /// A spring from a hatched wall to a block with an m on it.
    fn spring_wall_to_block(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 11);
        let wall = 100.0;
        let mut page = vec![line(pos2(wall, 260.0), pos2(wall, 340.0))];
        for k in 0..8 {
            let y = 265.0 + k as f32 * 10.0;
            page.push(line(pos2(wall, y), pos2(wall - 6.0, y + 6.0)));
        }
        let bx = wall + rng.range(50.0, 110.0);
        let bh = rng.range(16.0, 40.0);
        for (p, q) in [((bx, 300.0 - bh), (bx + bh, 300.0 - bh)), ((bx + bh, 300.0 - bh), (bx + bh, 300.0 + bh)), ((bx + bh, 300.0 + bh), (bx, 300.0 + bh)), ((bx, 300.0 + bh), (bx, 300.0 - bh))] {
            page.push(line(pos2(p.0, p.1), pos2(q.0, q.1)));
        }
        page.extend(cursive("m", bx + 0.3 * bh, 300.0 + 0.2 * bh, 0.5 * bh, &[], &mut rng));
        let new = zigzag_spring(pos2(wall, 300.0), pos2(bx, 300.0), rng.int(4, 9), rng.range(4.0, 12.0), &mut rng);
        Scene { page, new, target: Vec::new() }
    }

    /// A spring hanging from a hatched ceiling, a mass with its label under it, k beside it.
    fn spring_from_ceiling(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 43);
        let mut page = vec![line(pos2(60.0, 200.0), pos2(160.0, 200.0))];
        for k in 0..10 {
            let x = 62.0 + k as f32 * 10.0;
            page.push(line(pos2(x, 200.0), pos2(x + 6.0, 194.0)));
        }
        let len = rng.range(40.0, 100.0);
        let s = 30.0;
        for (p, q) in [((95.0, 200.0 + len), (125.0, 200.0 + len)), ((125.0, 200.0 + len), (125.0, 200.0 + len + s)), ((125.0, 200.0 + len + s), (95.0, 200.0 + len + s)), ((95.0, 200.0 + len + s), (95.0, 200.0 + len))] {
            page.push(line(pos2(p.0, p.1), pos2(q.0, q.1)));
        }
        page.extend(cursive("m", 102.0, 200.0 + len + 0.7 * s, 10.0, &[], &mut rng));
        page.extend(cursive("k", 125.0, 200.0 + 0.5 * len, 9.0, &[], &mut rng));
        let new = if seed % 2 == 0 {
            zigzag_spring(pos2(110.0, 200.0), pos2(110.0, 200.0 + len), rng.int(4, 9), rng.range(5.0, 12.0), &mut rng)
        } else {
            coil_spring(pos2(110.0, 200.0), pos2(110.0, 200.0 + len), rng.int(4, 9), rng.range(8.0, 16.0))
        };
        Scene { page, new, target: Vec::new() }
    }

    /// A cursive word with m's written where a dot or a short mark already is.
    fn m_over_dots(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 13);
        let h = rng.range(6.0, 14.0);
        let w = M_WORDS[rng.int(0, M_WORDS.len() - 1)];
        let len = cursive_len(w) * h;
        let mut page = Vec::new();
        for _ in 0..rng.int(1, 3) {
            let p = pos2(100.0 + rng.f() * len, 300.0 - rng.f() * h);
            if rng.f() < 0.5 {
                page.push(dot(p));
            } else {
                let d = vec2(rng.pm(1.0), rng.pm(1.0)).normalized() * rng.range(2.0, 6.0);
                page.push(line(p, p + d));
            }
        }
        let new = cursive(w, 100.0, 300.0, h, &[], &mut rng).swap_remove(0);
        Scene { page, new, target: Vec::new() }
    }

    /// Going over an m again to make it clearer, following it as it is.
    fn m_gone_over_again(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 23);
        let h = rng.range(6.0, 14.0);
        let w = ["m", "mm", "nm", "um"][seed % 4];
        let mut same = rng.clone();
        let page = cursive(w, 100.0, 300.0, h, &[], &mut rng);
        let again = cursive(w, 100.0 + rng.pm(0.08 * h), 300.0 + rng.pm(0.08 * h), h * rng.range(0.96, 1.04), &[], &mut same);
        let (p1, p2) = (rng.range(0.0, 6.0), rng.range(0.0, 6.0));
        let pts: Vec<Pos2> = again[0]
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| pos2(p.x, p.y) + 0.06 * h * vec2((i as f32 * 0.15 + p1).sin(), (i as f32 * 0.11 + p2).cos()))
            .collect();
        Scene { page, new: stroke(&pts, 2.0), target: Vec::new() }
    }

    /// Another m written over an m, not quite where it was (in the report only: a hand can
    /// make it look like a scribble, and what it should do is anyone's guess).
    fn m_over_another_m(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 17);
        let h = rng.range(6.0, 14.0);
        let w = ["m", "mm", "nm", "um"][seed % 4];
        let page = cursive(w, 100.0, 300.0, h, &[], &mut rng);
        let new = cursive(w, 100.0 + rng.pm(0.15 * h), 300.0 + rng.pm(0.15 * h), h * rng.range(0.9, 1.1), &[], &mut rng).swap_remove(0);
        Scene { page, new, target: Vec::new() }
    }

    /// Writing across a line someone drew (an underline, a minus sign, the edge of a box).
    fn m_across_a_line(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 19);
        let h = rng.range(6.0, 14.0);
        let w = M_WORDS[rng.int(0, M_WORDS.len() - 1)];
        let len = cursive_len(w) * h;
        let y = 300.0 - rng.range(0.0, 1.0) * h;
        let x0 = 100.0 + rng.range(-0.2, 0.6) * len;
        let x1 = x0 + rng.range(0.2, 1.2) * len;
        let new = cursive(w, 100.0, 300.0, h, &[], &mut rng).swap_remove(0);
        Scene { page: vec![line(pos2(x0, y), pos2(x1, y))], new, target: Vec::new() }
    }

    /// Writing the next line close under the last one.
    fn m_under_a_line(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 23);
        let h = rng.range(6.0, 14.0);
        let (page, _) = text_line(100.0, 300.0, h, &["lungo", "gatto", "allora"], &mut rng);
        let w = M_WORDS[rng.int(0, M_WORDS.len() - 1)];
        let new = cursive(w, 100.0 + rng.range(0.0, 60.0), 300.0 + h * rng.range(1.6, 2.2), h, &[], &mut rng).swap_remove(0);
        Scene { page, new, target: Vec::new() }
    }

    /// Writing on after a word, the new piece starting over the end of the last.
    fn m_over_the_last_letter(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 29);
        let h = rng.range(6.0, 14.0);
        let w = M_WORDS[rng.int(0, M_WORDS.len() - 1)];
        let page = cursive("co", 100.0, 300.0, h, &[], &mut rng);
        let new = cursive(w, 100.0 + cursive_len("co") * h - rng.range(0.0, 0.4) * h, 300.0, h, &[], &mut rng).swap_remove(0);
        Scene { page, new, target: Vec::new() }
    }

    /// A zig-zag (a w, a signature) written just after a word.
    fn zigzag_after_a_word(seed: usize) -> Scene {
        let mut rng = Rng::new(seed as u64 + 47);
        let h = rng.range(6.0, 14.0);
        let (page, _) = text_line(100.0, 300.0, h, &["nome", "mamma"], &mut rng);
        let end = bounds(&page).right();
        let new = scribble(pos2(end + 2.9 * h, 300.0 - 0.5 * h), std::f32::consts::FRAC_PI_2 + 0.25, h, 5.0 * h, rng.int(6, 10), &mut rng);
        Scene { page, new, target: Vec::new() }
    }

    /// Each scene, and how many runs in a hundred may go wrong.
    const SCENES: [(&str, fn(usize) -> Scene, usize); 16] = [
        ("word, scribbled side to side", word_side_to_side, 5),
        ("word, scribbled up and down", word_up_and_down, 3),
        ("word, looped over", word_looped, 3),
        ("printed word", printed_word, 6),
        ("two words at once", two_words, 3),
        ("zig-zag spring on its line", zigzag_spring_on_its_line, 3),
        ("coil spring on its line", coil_spring_on_its_line, 3),
        ("spring from a wall to a block", spring_wall_to_block, 2),
        ("spring from a ceiling", spring_from_ceiling, 2),
        ("cursive m over dots and marks", m_over_dots, 4),
        ("m gone over again", m_gone_over_again, 3),
        ("cursive m across a drawn line", m_across_a_line, 4),
        ("cursive m under another line", m_under_a_line, 2),
        ("cursive m over the last letter", m_over_the_last_letter, 2),
        ("zig-zag just after a word", zigzag_after_a_word, 2),
        ("another m over an m (report only)", m_over_another_m, 100),
    ];

    /// How a scene went: never erased, erased only partly, erased more than it should.
    #[derive(Default)]
    struct Tally {
        none: usize,
        part: usize,
        extra: usize,
    }

    impl Tally {
        fn wrong(&self) -> usize {
            self.none + self.part + self.extra
        }
    }

    /// Runs a scene with seeds 0..runs. SCRIBBLE_DUMP=file with SCRIBBLE_FAILS set writes the
    /// runs that went wrong to the file (to draw them); SCRIBBLE_WHY=<start of the scene's name>
    /// prints why each went as it did.
    fn run(name: &str, scene: fn(usize) -> Scene, runs: usize) -> Tally {
        let mut t = Tally::default();
        for seed in 0..runs {
            let sc = scene(seed);
            let got = scratched_out(&sc.new, &sc.page);
            let (none, part, extra) = match (&got, sc.target.is_empty()) {
                (None, true) => (false, false, false),
                (None, false) => (true, false, false),
                (Some(hit), _) => (false, sc.target.iter().any(|i| !hit.contains(i)), sc.target.is_empty() || hit.iter().any(|i| !sc.target.contains(i))),
            };
            t.none += none as usize;
            t.part += part as usize;
            t.extra += extra as usize;
            if none || part || extra {
                if std::env::var("SCRIBBLE_FAILS").is_ok() {
                    dump(&format!("{name} {seed}"), &sc.page, &sc.new, &got);
                }
                if std::env::var("SCRIBBLE_WHY").is_ok_and(|w| name.starts_with(&w)) {
                    println!("{name} {seed}: {}", crate::scribble::explain(&sc.new, &sc.page, &sc.target));
                }
            }
        }
        t
    }

    /// Writes a scene (page, the new stroke, what it took) as a line of JSON to the file named by
    /// SCRIBBLE_DUMP.
    fn dump(name: &str, page: &[Stroke], s: &Stroke, hit: &Option<Vec<usize>>) {
        let Ok(path) = std::env::var("SCRIBBLE_DUMP") else { return };
        let pts = |s: &Stroke| format!("[{}]", s.points.iter().map(|p| format!("[{:.1},{:.1}]", p.x, p.y)).collect::<Vec<_>>().join(","));
        let line = format!(
            "{{\"name\":\"{name}\",\"page\":[{}],\"new\":{},\"hit\":{}}}\n",
            page.iter().map(pts).collect::<Vec<_>>().join(","),
            pts(s),
            match hit {
                Some(h) => format!("{h:?}"),
                None => "null".into(),
            }
        );
        use std::io::Write;
        std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap().write_all(line.as_bytes()).unwrap();
    }

    #[test]
    fn scenes_go_as_they_should() {
        let runs = 50;
        let mut bad = Vec::new();
        for (name, scene, limit) in SCENES {
            let t = run(name, scene, runs);
            if t.wrong() * 100 > limit * runs {
                bad.push(format!("{name}: {} of {runs} wrong (none {}, partly {}, too much {})", t.wrong(), t.none, t.part, t.extra));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// `cargo test --lib scenes_report -- --ignored --nocapture`: how each scene goes over more runs.
    #[test]
    #[ignore]
    fn scenes_report() {
        let runs = 150;
        for (name, scene, _) in SCENES {
            let t = run(name, scene, runs);
            println!("{name:<36} {:>3} / {runs} wrong (none {}, partly {}, too much {})", t.wrong(), t.none, t.part, t.extra);
        }
    }
}
