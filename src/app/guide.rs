//! The welcome tour: a few cards, each with a small moving picture of one feature. It opens by
//! itself the first time the app starts, and again from "Tour of the app" (home screen, ••• menu).

use super::*;

/// The tour, while it's open.
pub(super) struct Guide {
    pub page: usize,
    /// When this card was shown (its picture starts moving from there).
    pub since: f64,
    /// Which way the last turn went (1 forward, -1 back), for the slide-in.
    pub dir: f32,
}

struct Card {
    title: &'static str,
    body: &'static str,
    picture: fn(&Painter, Rect, f32, bool),
}

fn cards() -> [Card; 9] {
    [
        Card {
            title: "Welcome to Pen Notes",
            body: "Handwritten notebooks that stay yours: no account, no subscription, no ads. Here's a quick look at what it can do.",
            picture: welcome,
        },
        Card {
            title: "Write and highlight",
            body: if cfg!(target_os = "android") {
                "Choose a pen, a colour and a thickness in the toolbar. The highlighter never gets darker where it overlaps. Write with an active pen and Pen Notes notices: the pen writes, fingers scroll and zoom, a resting hand does nothing. Hold the pen's side button to erase. Tap with two fingers to undo, three to redo."
            } else {
                "Choose a pen, a colour and a thickness in the toolbar. The highlighter never gets darker where it overlaps. With a drawing tablet the pen's pressure shapes the line."
            },
            picture: write_and_highlight,
        },
        Card {
            title: "Hold to snap",
            body: "Draw a line, circle, rectangle or triangle and keep the pen still for a moment: it becomes a clean shape. Keep holding and move to change its size, shown in centimetres.",
            picture: hold_to_snap,
        },
        Card {
            title: "Scribble to erase",
            body: "Scratch back and forth over words and they're gone. Undo brings them back. If you'd rather use the eraser, turn it off in Settings (home screen, or the \u{2022}\u{2022}\u{2022} menu).",
            picture: scribble,
        },
        Card {
            title: "The lasso",
            body: "Draw around ink to select it. Then move, resize, recolour, copy or delete it, even onto another page.",
            picture: lasso,
        },
        Card {
            title: "Type with the keyboard",
            body: "Pick the T tool, tap the page and type. Start a line with # for a heading, - for a list or [ ] for a to-do. Tap typed text to change it.",
            picture: typing,
        },
        Card {
            title: "Tidy pages",
            body: "\"Tidy this page\" in the \u{2022}\u{2022}\u{2022} menu levels crooked lines, lines up their left edges and evens the spacing (on the rules of lined paper). Or let it happen by itself when you turn the page.",
            picture: tidy,
        },
        Card {
            title: "Templates, PDFs and your old notes",
            body: "Start notebooks from Cornell notes, planners, to-do lists, music paper and more. Write on PDFs, and bring in notes from other apps through the files they export.",
            picture: templates,
        },
        Card {
            title: "On all your devices",
            body: "Keep notebooks in step between your tablet and your computer through your own Google Drive: connect it once from the home screen, and syncing happens by itself. Nothing else ever leaves your device.",
            picture: sync,
        },
    ]
}

impl PenNotesApp {
    pub(super) fn open_guide(&mut self, now: f64) {
        self.guide = Some(Guide { page: 0, since: now, dir: 1.0 });
    }

    fn close_guide(&mut self, now: f64) {
        self.guide = None;
        if !self.lib.guide_done {
            self.lib.guide_done = true;
            self.touch_local(now);
        }
    }

    pub(super) fn guide_window(&mut self, ctx: &egui::Context, now: f64) {
        let Some(g) = self.guide.as_mut() else { return };
        let cards = cards();
        let last = cards.len() - 1;
        g.page = g.page.min(last);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        // Screenshot tests can stop the pictures at a chosen moment.
        let shown_for = std::env::var("PEN_NOTES_TEST_GUIDE_T").ok().and_then(|s| s.parse().ok()).unwrap_or((now - g.since) as f32);
        let (page, dir) = (g.page, g.dir);
        let card = &cards[page];
        let width = (ctx.content_rect().width() - 32.0).clamp(280.0, 560.0);
        let pic_h = (width * 0.36).round();

        let mut go: Option<usize> = None;
        let mut close = false;
        let mut set_up_sync = false;
        let can_sync = self.sync.as_ref().is_some_and(|s| !s.connected());
        let modal = egui::Modal::new(egui::Id::unique("welcome-tour"))
            .backdrop_color(Color32::from_black_alpha(if dark { 150 } else { 110 }))
            .frame(
                egui::Frame::new()
                    .fill(t.raised)
                    .stroke(egui::Stroke::new(1.0, t.line))
                    .corner_radius(18)
                    .shadow(soft_shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 36 }) })),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                // The picture, on a little sheet of dotted paper.
                let (pr, _) = ui.allocate_exact_size(vec2(width, pic_h), Sense::hover());
                let paper = if dark { Color32::from_rgb(0x2A, 0x2A, 0x31) } else { Color32::from_rgb(0xFB, 0xFA, 0xF5) };
                ui.painter().rect_filled(pr, CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 }, paper);
                let dot = if dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(26) };
                let step = 18.0;
                let mut y = pr.top() + step * 0.75;
                while y < pr.bottom() - 4.0 {
                    let mut x = pr.left() + step * 0.75;
                    while x < pr.right() - 4.0 {
                        ui.painter().circle_filled(pos2(x, y), 1.0, dot);
                        x += step;
                    }
                    y += step;
                }
                ui.painter().hline(pr.x_range(), pr.bottom(), egui::Stroke::new(1.0, t.line));
                let fade_in = if crate::ink::eink() { 1.0 } else { ease(phase(shown_for, 0.0, 0.22)) };
                let slide = (1.0 - fade_in) * 22.0 * dir;
                let picture = ui.painter_at(pr.shrink(2.0));
                (card.picture)(&picture, pr.translate(vec2(slide, 0.0)), shown_for, dark);

                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 18, bottom: 18 }).show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    ui.multiply_opacity(fade_in);
                    ui.label(egui::RichText::new(card.title).size(21.0).strong().color(t.fg));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(card.body).size(15.0).color(t.dim));
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        // Where you are: one dot per card.
                        let (dr, _) = ui.allocate_exact_size(vec2(cards.len() as f32 * 14.0 + 10.0, 24.0), Sense::hover());
                        for i in 0..cards.len() {
                            let x = dr.left() + 4.0 + i as f32 * 14.0 + if i > page { 10.0 } else { 0.0 };
                            let c = if i == page { ACCENT } else { t.line };
                            let w = if i == page { 18.0 } else { 7.0 };
                            ui.painter().rect_filled(Rect::from_min_size(pos2(x, dr.center().y - 3.5), vec2(w, 7.0)), 4.0, c);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let next_label = if page == last { "Start writing" } else { "Next" };
                            let next = egui::Button::new(egui::RichText::new(next_label).size(15.0).strong().color(Color32::WHITE))
                                .fill(ACCENT)
                                .corner_radius(10)
                                .min_size(vec2(96.0, 36.0));
                            if ui.add(next).clicked() {
                                if page == last {
                                    close = true;
                                } else {
                                    go = Some(page + 1);
                                }
                            }
                            if page == last && can_sync {
                                let b = egui::Button::new(egui::RichText::new("Set up sync").size(15.0).color(ACCENT)).fill(t.accent_soft).corner_radius(10).min_size(vec2(96.0, 36.0));
                                if ui.add(b).clicked() {
                                    set_up_sync = true;
                                }
                            }
                            if page > 0 {
                                let back = egui::Button::new(egui::RichText::new("Back").size(15.0).color(t.fg)).fill(t.button).corner_radius(10).min_size(vec2(72.0, 36.0));
                                if ui.add(back).clicked() {
                                    go = Some(page - 1);
                                }
                            }
                            if page < last {
                                let skip = egui::Button::new(egui::RichText::new("Skip").size(14.0).color(t.dim)).frame(false).min_size(vec2(56.0, 36.0));
                                if ui.add(skip).on_hover_text("Close the tour (it's in the home screen whenever you want it)").clicked() {
                                    close = true;
                                }
                            }
                        });
                    });
                });
            });
        // Keys: arrows turn the cards, Escape closes. A tap outside does nothing, so the tour
        // isn't lost by accident.
        let (right, left, esc) = ctx.input(|i| (i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Enter), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::Escape)));
        if modal.is_top_modal {
            if right {
                if page == last {
                    close = true;
                } else {
                    go = Some(page + 1);
                }
            }
            if left && page > 0 {
                go = Some(page - 1);
            }
            if esc {
                close = true;
            }
        }
        if set_up_sync {
            self.close_guide(now);
            self.open_sync();
            return;
        }
        if close {
            self.close_guide(now);
            return;
        }
        if let (Some(p), Some(g)) = (go, self.guide.as_mut()) {
            g.dir = if p > g.page { 1.0 } else { -1.0 };
            g.page = p;
            g.since = now;
        }
        if self.lib.eink {
            // Each frame is a slow redraw of an e-ink screen: the drawings move on twice a second.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        } else {
            ctx.request_repaint();
        }
    }
}

// ------------------------------------------------------------------------------------ pictures
// Each picture is drawn in its own 360 × 160 space, scaled to the card; `t` is the time in
// seconds since the card was shown.

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far `t` is from `a` to `b`, from 0 to 1.
fn phase(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

fn space(r: Rect) -> Xf {
    let s = r.width() / 360.0;
    Xf { origin: pos2(r.left(), r.center().y - 80.0 * s), scale: s }
}

fn ink(pts: &[Pos2], width: f32, color: [u8; 4], brush: Brush) -> Stroke {
    Stroke { brush, color, width, points: pts.iter().map(|p| InkPoint { x: p.x, y: p.y, w: 1.0 }).collect() }
}

fn faded(c: [u8; 4], a: f32) -> [u8; 4] {
    [c[0], c[1], c[2], (c[3] as f32 * a.clamp(0.0, 1.0)).round() as u8]
}

/// The first part of a line, `f` from 0 to 1.
fn part(pts: &[Pos2], f: f32) -> &[Pos2] {
    let n = ((pts.len() as f32 * f.clamp(0.0, 1.0)).ceil() as usize).min(pts.len());
    &pts[..n]
}

fn draw(p: &Painter, xf: &Xf, pts: &[Pos2], width: f32, color: [u8; 4], dark: bool) {
    if pts.len() > 1 && color[3] > 0 {
        crate::ink::paint_live_stroke(p, &ink(pts, width, color, Brush::Felt), xf, dark);
    }
}

fn word(x: f32, y: f32, loops: usize, h: f32) -> Vec<Pos2> {
    PenNotesApp::test_word(x, y, loops, h)
}

/// A line of handwritten words, one after the other from `x`.
fn words(x: f32, y: f32, loops: &[usize], h: f32) -> Vec<Vec<Pos2>> {
    let mut x = x;
    loops
        .iter()
        .map(|&l| {
            let w = word(x, y, l, h);
            let right = w.iter().map(|q| q.x).fold(x, f32::max);
            x = right + h * 0.75;
            w
        })
        .collect()
}

/// The box around some words.
fn bounds(ws: &[Vec<Pos2>]) -> Rect {
    Rect::from_points(&ws.iter().flatten().copied().collect::<Vec<_>>())
}

/// The pen's tip, where it's writing.
fn nib(p: &Painter, at: Pos2) {
    p.circle_filled(at, 4.0, ACCENT.gamma_multiply(0.85));
    p.circle_stroke(at, 7.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.35)));
}

/// Words written one after the other over `from..to` seconds.
fn write_words(p: &Painter, xf: &Xf, words: &[Vec<Pos2>], t: f32, from: f32, to: f32, color: [u8; 4], dark: bool) -> Option<Pos2> {
    let total: usize = words.iter().map(Vec::len).sum();
    let mut done = (phase(t, from, to) * total as f32) as usize;
    let mut tip = None;
    for w in words {
        let n = done.min(w.len());
        draw(p, xf, &w[..n], 2.2, color, dark);
        if n > 0 && n < w.len() {
            tip = Some(xf.to_screen(w[n - 1].x, w[n - 1].y));
        }
        done -= n;
    }
    tip
}

fn welcome(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let pop = ease(phase(t, 0.05, 0.45));
    let size = 64.0 * s * (0.8 + 0.2 * pop);
    let bob = (t * 1.6).sin() * 2.0 * s;
    let tile = Rect::from_center_size(xf.to_screen(180.0, 70.0) + vec2(0.0, bob), vec2(size, size));
    p.rect_filled(tile, 18.0 * s, ACCENT.gamma_multiply(pop));
    let wave: Vec<Pos2> = (0..=24)
        .map(|i| {
            let x = i as f32 / 24.0;
            pos2(tile.left() + size * (0.22 + 0.56 * x), tile.center().y + size * 0.05 + (x * 6.0).sin() * size * 0.13 * (1.0 - x * 0.4))
        })
        .collect();
    p.add(Shape::line(part(&wave, phase(t, 0.35, 1.0)).to_vec(), egui::Stroke::new(3.6 * s, Color32::WHITE)));
    // A hand-drawn underline.
    let line: Vec<Pos2> = (0..=40).map(|i| pos2(120.0 + i as f32 * 3.0, 132.0 + (i as f32 * 0.5).sin() * 1.6 - i as f32 * 0.08)).collect();
    let pen = if dark { [0x9C, 0x9C, 0xF0, 0xFF] } else { [0x5B, 0x5B, 0xD6, 0xFF] };
    draw(p, &xf, part(&line, phase(t, 0.9, 1.6)), 2.6, pen, dark);
}

fn write_and_highlight(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let t = t % 5.2;
    let alpha = 1.0 - phase(t, 4.7, 5.1);
    let first = words(36.0, 58.0, &[4, 3, 5, 2], 17.0);
    let mut all = first.clone();
    all.extend(words(36.0, 106.0, &[5, 2, 4, 3], 17.0));
    let end = bounds(&first).right() + 8.0;
    let hl: Vec<Pos2> = (0..=30).map(|i| pos2(28.0 + i as f32 * (end - 28.0) / 30.0, 59.0 + (i as f32 * 0.4).sin() * 0.8)).collect();
    // The highlighter goes under the ink.
    let f = phase(t, 2.5, 3.2);
    if f > 0.0 {
        let s = ink(part(&hl, f), 15.0, faded(HIGHLIGHTER_COLORS[0], alpha), Brush::Highlighter);
        crate::ink::paint_live_stroke(p, &s, &xf, dark);
        if f < 1.0 {
            nib(p, xf.to_screen(part(&hl, f).last().unwrap().x, 60.0));
        }
    }
    if let Some(tip) = write_words(p, &xf, &all, t, 0.2, 2.3, faded(PEN_COLORS[0], alpha), dark) {
        nib(p, tip);
    }
}

fn hold_to_snap(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let t = t % 5.0;
    let alpha = 1.0 - phase(t, 4.4, 4.8);
    let c = pos2(160.0, 80.0);
    let grow = ease(phase(t, 2.3, 3.2));
    let radius = 44.0 + 16.0 * grow;
    let n = 64;
    let snap = ease(phase(t, 1.6, 1.85));
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = -0.35 + i as f32 / n as f32 * std::f32::consts::TAU * 1.04;
            let wob = 1.0 + 0.07 * (a * 3.0).sin() + 0.04 * (a * 5.0 + 1.0).cos();
            let rr = radius * (wob + (1.0 - wob) * snap);
            c + vec2(a.cos(), a.sin() * (1.0 - 0.06 * (1.0 - snap))) * rr
        })
        .collect();
    let drawn = phase(t, 0.1, 1.1);
    let color = faded(PEN_COLORS[2], alpha);
    draw(p, &xf, part(&pts, drawn), 2.4, color, dark);
    if drawn > 0.0 && t < 3.4 {
        let end = *part(&pts, drawn).last().unwrap();
        let tip = if grow > 0.0 { c + (end - c).normalized() * radius } else { end };
        let at = xf.to_screen(tip.x, tip.y);
        nib(p, at);
        // The pen held still: a ring fills up, then the shape snaps.
        let hold = phase(t, 1.1, 1.6);
        if hold > 0.0 && hold < 1.0 {
            let ring: Vec<Pos2> = (0..=32).map(|i| at + Vec2::angled(-std::f32::consts::FRAC_PI_2 + hold * std::f32::consts::TAU * i as f32 / 32.0) * 13.0).collect();
            p.add(Shape::line(ring, egui::Stroke::new(2.0, ACCENT)));
        }
        if grow > 0.0 {
            let cm = radius * 2.0 * 0.0353;
            p.text(at + vec2(16.0, 0.0), Align2::LEFT_CENTER, format!("{cm:.1} cm"), FontId::proportional(13.0 * s.max(0.8)), ACCENT);
        }
    }
}

fn scribble(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let t = t % 4.4;
    let back = phase(t, 3.6, 4.1);
    let ink_c = PEN_COLORS[0];
    let ws = words(40.0, 78.0, &[4, 2, 5], 22.0);
    let gone = phase(t, 1.55, 1.95);
    let fade = (1.0 - gone).powi(2).max(back);
    for (i, w) in ws.iter().enumerate() {
        draw(p, &xf, w, 2.2, if i == 2 { faded(ink_c, fade) } else { ink_c }, dark);
    }
    // Back and forth over the last word.
    let b = bounds(&ws[2..]).expand(3.0);
    let zig: Vec<Pos2> = (0..=90)
        .map(|i| {
            let u = i as f32 / 90.0;
            let x = b.left() + b.width() * (0.5 - 0.5 * (u * std::f32::consts::TAU * 3.5).cos()) + (u - 0.5) * 6.0;
            pos2(x, b.top() + 4.0 + u * (b.height() - 8.0) + (u * 40.0).sin() * 3.0)
        })
        .collect();
    let f = phase(t, 0.5, 1.45);
    if f > 0.0 && gone < 1.0 {
        let c = faded(PEN_COLORS[2], (1.0 - gone).powi(2));
        draw(p, &xf, part(&zig, f), 2.2, c, dark);
        if f < 1.0 {
            let e = part(&zig, f).last().unwrap();
            nib(p, xf.to_screen(e.x, e.y));
        }
    }
    // The note at the bottom.
    let note = phase(t, 1.6, 1.9) * (1.0 - phase(t, 3.1, 3.4));
    if note > 0.0 {
        let at = xf.to_screen(180.0, 138.0);
        let text = "Scribbled out \u{00b7} Undo brings it back";
        let font = FontId::proportional(12.5 * s.max(0.85));
        let galley = p.layout_no_wrap(text.into(), font, if dark { Color32::from_gray(235) } else { Color32::WHITE });
        let bg = Rect::from_center_size(at, galley.size() + vec2(22.0, 10.0));
        p.rect_filled(bg, bg.height() / 2.0, Color32::from_rgb(0x2B, 0x2B, 0x33).gamma_multiply(0.92 * note));
        p.galley(bg.center() - galley.size() / 2.0, galley, Color32::WHITE.gamma_multiply(note));
    }
}

fn lasso(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let t = t % 4.6;
    let alpha = 1.0 - phase(t, 4.1, 4.5);
    let moved = ease(phase(t, 1.5, 2.2));
    let shift = vec2(96.0, 4.0) * moved;
    let picked = words(40.0, 60.0, &[4, 3], 17.0);
    for w in &picked {
        let w: Vec<Pos2> = w.iter().map(|q| *q + shift).collect();
        draw(p, &xf, &w, 2.2, faded(PEN_COLORS[6], alpha), dark);
    }
    for w in words(40.0, 116.0, &[5, 3, 4], 17.0) {
        draw(p, &xf, &w, 2.2, faded(PEN_COLORS[0], alpha), dark);
    }
    let b = bounds(&picked);
    let lasso: Vec<Pos2> = (0..=60)
        .map(|i| {
            let a = std::f32::consts::PI + i as f32 / 60.0 * std::f32::consts::TAU;
            pos2(b.center().x + a.cos() * (b.width() / 2.0 + 20.0) * (1.0 + 0.04 * (a * 3.0).sin()), b.center().y + a.sin() * (b.height() / 2.0 + 12.0)) + shift
        })
        .collect();
    let f = phase(t, 0.2, 1.1);
    if f > 0.0 {
        let pts: Vec<Pos2> = part(&lasso, f).iter().map(|q| xf.to_screen(q.x, q.y)).collect();
        if f >= 1.0 {
            let fill = Shape::convex_polygon(pts.clone(), ACCENT.gamma_multiply(0.07 * alpha), egui::Stroke::NONE);
            p.add(fill);
        }
        crate::ink::dashed_polyline(p, &pts, f >= 1.0, egui::Stroke::new(1.6, ACCENT.gamma_multiply(alpha)));
        if f < 1.0 {
            nib(p, *pts.last().unwrap());
        }
    }
}

fn typing(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let t = t % 6.0;
    let alpha = 1.0 - phase(t, 5.5, 5.9);
    let key = Rect::from_min_size(xf.to_screen(30.0, 46.0), vec2(64.0, 64.0) * s);
    super::icons::draw_tool_icon(p, key, Tool::Text, Color32::from_rgb(0x2D, 0x6C, 0xDF), Color32::YELLOW, Brush::Felt, dark);
    let fg = if dark { Color32::from_gray(232) } else { Color32::from_gray(25) };
    let box_r = Rect::from_min_max(xf.to_screen(118.0, 30.0), xf.to_screen(336.0, 132.0));
    p.rect_stroke(box_r, 6.0 * s, egui::Stroke::new(1.5, ACCENT.gamma_multiply(0.8 * alpha)), egui::StrokeKind::Outside);
    let lines: [(&str, f32, bool); 3] = [("Lecture 4", 18.0, false), ("\u{2022}  typed notes on the page", 12.5, false), ("read chapter 5", 12.5, true)];
    let mut left = ((t - 0.3).max(0.0) * 18.0) as usize;
    let mut y = box_r.top() + 10.0 * s;
    let mut caret = None;
    for (text, size, todo) in lines {
        let n = left.min(text.chars().count());
        left -= n;
        let shown: String = text.chars().take(n).collect();
        let font = FontId::proportional(size * s);
        let mut x = box_r.left() + 10.0 * s;
        if todo && n > 0 {
            let b = Rect::from_min_size(pos2(x, y + 2.0 * s), vec2(10.0, 10.0) * s);
            p.rect_stroke(b, 2.0, egui::Stroke::new(1.2, fg.gamma_multiply(alpha)), egui::StrokeKind::Inside);
            x += 16.0 * s;
        }
        let g = p.layout_no_wrap(shown, font, fg.gamma_multiply(alpha));
        let w = g.size().x;
        p.galley(pos2(x, y), g, fg);
        if n > 0 {
            caret = Some((pos2(x + w + 1.5, y), size * s * 1.2));
        }
        y += size * s * 1.55;
    }
    if let Some((at, h)) = caret {
        if (t * 2.0).fract() < 0.6 {
            p.line_segment([at, at + vec2(0.0, h)], egui::Stroke::new(1.4, ACCENT.gamma_multiply(alpha)));
        }
    }
}

fn tidy(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let t = t % 4.8;
    let alpha = 1.0 - phase(t, 4.3, 4.7);
    let k = ease(phase(t, 1.0, 1.7));
    let rule = if dark { Color32::from_rgb(0x4A, 0x52, 0x6E) } else { Color32::from_rgb(0xB9, 0xCB, 0xE6) };
    for i in 0..3 {
        let y = 46.0 + i as f32 * 36.0 + 12.0;
        p.hline(xf.to_screen(24.0, 0.0).x..=xf.to_screen(336.0, 0.0).x, xf.to_screen(0.0, y).y, egui::Stroke::new(1.0, rule));
    }
    // Each line: (tilt, sideways, up/down, its words' loops).
    let crooked: [(f32, f32, f32, &[usize]); 3] = [(-0.07, 16.0, 6.0, &[4, 3, 5]), (0.05, -4.0, -5.0, &[6, 4]), (-0.045, 26.0, 7.0, &[3, 5, 2, 3])];
    for (i, (tilt, dx, dy, loops)) in crooked.iter().enumerate() {
        let y = 46.0 + i as f32 * 36.0;
        for (j, w) in words(36.0, y, loops, 16.0).iter().enumerate() {
            let pts: Vec<Pos2> = w
                .iter()
                .map(|q| {
                    let rel = *q - pos2(36.0, y);
                    let rot = vec2(rel.x * tilt.cos() - rel.y * tilt.sin(), rel.x * tilt.sin() + rel.y * tilt.cos());
                    let messy = pos2(36.0 + dx, y + dy) + rot + vec2([10.0, 22.0, 6.0][j % 3] * j as f32 * 0.5, 0.0);
                    messy + (*q - messy) * k
                })
                .collect();
            draw(p, &xf, &pts, 2.1, faded(PEN_COLORS[0], alpha), dark);
        }
    }
}

fn templates(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let t = t % 5.4;
    let alpha = 1.0 - phase(t, 4.9, 5.3);
    let paper = if dark { Color32::from_rgb(0x33, 0x33, 0x3A) } else { Color32::WHITE };
    let line = if dark { Color32::from_gray(95) } else { Color32::from_gray(200) };
    let ink_c = if dark { Color32::from_gray(150) } else { Color32::from_gray(140) };
    for (i, x) in [54.0f32, 145.0, 236.0].into_iter().enumerate() {
        let k = ease(phase(t, 0.1 + i as f32 * 0.15, 0.55 + i as f32 * 0.15));
        let rr = Rect::from_min_size(xf.to_screen(x, 26.0 + (1.0 - k) * 18.0), vec2(72.0, 104.0) * s);
        let a = k * alpha;
        p.rect_filled(rr.translate(vec2(0.0, 2.0)), 4.0, Color32::from_black_alpha((30.0 * a) as u8));
        p.rect_filled(rr, 4.0, paper.gamma_multiply(a));
        p.rect_stroke(rr, 4.0, egui::Stroke::new(1.0, line.gamma_multiply(a)), egui::StrokeKind::Inside);
        let l = |y: f32, x0: f32, x1: f32| p.hline((rr.left() + x0 * s)..=(rr.left() + x1 * s), rr.top() + y * s, egui::Stroke::new(1.0, line.gamma_multiply(a)));
        match i {
            0 => {
                // Cornell notes.
                l(16.0, 4.0, 68.0);
                p.vline(rr.left() + 22.0 * s, (rr.top() + 16.0 * s)..=(rr.top() + 80.0 * s), egui::Stroke::new(1.0, line.gamma_multiply(a)));
                l(80.0, 4.0, 68.0);
                for k in 0..6 {
                    l(26.0 + k as f32 * 9.0, 26.0, 66.0);
                }
            }
            1 => {
                // A week planner.
                for row in 0..4 {
                    for col in 0..2 {
                        let b = Rect::from_min_size(rr.min + vec2(6.0 + col as f32 * 31.0, 8.0 + row as f32 * 23.0) * s, vec2(28.0, 20.0) * s);
                        p.rect_stroke(b, 2.0, egui::Stroke::new(1.0, line.gamma_multiply(a)), egui::StrokeKind::Inside);
                    }
                }
            }
            _ => {
                // A PDF, with a note written on it.
                for k in 0..7 {
                    p.hline((rr.left() + 8.0 * s)..=(rr.left() + (if k % 3 == 2 { 44.0 } else { 62.0 }) * s), rr.top() + (26.0 + k as f32 * 9.0) * s, egui::Stroke::new(2.0 * s, ink_c.gamma_multiply(a * 0.55)));
                }
                let badge = Rect::from_min_size(rr.min + vec2(6.0, 6.0) * s, vec2(24.0, 12.0) * s);
                p.rect_filled(badge, 3.0, Color32::from_rgb(0xD6, 0x45, 0x3D).gamma_multiply(a));
                p.text(badge.center(), Align2::CENTER_CENTER, "PDF", FontId::proportional(8.0 * s), Color32::WHITE.gamma_multiply(a));
                let circle: Vec<Pos2> = (0..=40)
                    .map(|j| {
                        let an = -2.6 + j as f32 / 40.0 * std::f32::consts::TAU * 1.05;
                        pos2(x + 36.0 + an.cos() * 26.0, 26.0 + 58.0 + an.sin() * 11.0)
                    })
                    .collect();
                draw(p, &xf, part(&circle, phase(t, 1.0, 1.7)), 2.0, faded(PEN_COLORS[2], a), dark);
            }
        }
    }
}

fn sync(p: &Painter, r: Rect, t: f32, dark: bool) {
    let xf = space(r);
    let s = xf.scale;
    let fg = if dark { Color32::from_gray(200) } else { Color32::from_gray(70) };
    let screen_c = if dark { Color32::from_rgb(0x3A, 0x3A, 0x42) } else { Color32::WHITE };
    // A tablet on the left, a laptop on the right, the cloud between.
    let tablet = Rect::from_min_size(xf.to_screen(34.0, 52.0), vec2(84.0, 60.0) * s);
    p.rect_filled(tablet, 8.0 * s, screen_c);
    p.rect_stroke(tablet, 8.0 * s, egui::Stroke::new(2.0, fg), egui::StrokeKind::Inside);
    let laptop = Rect::from_min_size(xf.to_screen(246.0, 52.0), vec2(80.0, 52.0) * s);
    p.rect_filled(laptop, 5.0 * s, screen_c);
    p.rect_stroke(laptop, 5.0 * s, egui::Stroke::new(2.0, fg), egui::StrokeKind::Inside);
    let base = Rect::from_min_max(pos2(laptop.left() - 8.0 * s, laptop.bottom() + 2.0 * s), pos2(laptop.right() + 8.0 * s, laptop.bottom() + 7.0 * s));
    p.rect_filled(base, 2.5 * s, fg);
    let cloud = xf.to_screen(180.0, 42.0);
    let cloud_c = ACCENT.gamma_multiply(0.85);
    for (dx, dy, rad) in [(-14.0, 4.0, 11.0), (0.0, -3.0, 15.0), (15.0, 3.0, 11.0)] {
        p.circle_filled(cloud + vec2(dx, dy) * s, rad * s, cloud_c);
    }
    p.rect_filled(Rect::from_min_max(cloud + vec2(-24.0, 4.0) * s, cloud + vec2(25.0, 14.0) * s), 5.0 * s, cloud_c);
    // Writing on the tablet, then on the laptop once it has travelled.
    let t = t % 4.2;
    let w = word(46.0, 80.0, 5, 16.0);
    let wrote = phase(t, 0.1, 0.9);
    draw(p, &xf, part(&w, wrote), 1.8, PEN_COLORS[2], dark);
    let path = |u: f32| -> Pos2 {
        // Up to the cloud, then down to the laptop.
        let a = xf.to_screen(118.0, 70.0);
        let b = cloud + vec2(0.0, 18.0 * s);
        let c = xf.to_screen(246.0, 70.0);
        if u < 0.5 {
            let v = u * 2.0;
            a.lerp(b, v) + vec2(0.0, -(v * std::f32::consts::PI).sin() * 10.0 * s)
        } else {
            let v = u * 2.0 - 1.0;
            b.lerp(c, v) + vec2(0.0, -(v * std::f32::consts::PI).sin() * 10.0 * s)
        }
    };
    let dots: Vec<Pos2> = (0..=40).map(|i| path(i as f32 / 40.0)).collect();
    for (i, d) in dots.iter().enumerate() {
        if i % 3 == 0 {
            p.circle_filled(*d, 1.2, fg.gamma_multiply(0.45));
        }
    }
    let u = ease(phase(t, 1.0, 2.2));
    if u > 0.0 && u < 1.0 {
        let at = path(u);
        let page = Rect::from_center_size(at, vec2(12.0, 15.0) * s);
        p.rect_filled(page, 2.0, Color32::WHITE);
        p.rect_stroke(page, 2.0, egui::Stroke::new(1.2, ACCENT), egui::StrokeKind::Inside);
    }
    let arrived = phase(t, 2.2, 2.5);
    if arrived > 0.0 {
        let w2: Vec<Pos2> = w.iter().map(|q| *q + vec2(210.0, -4.0)).collect();
        draw(p, &xf, &w2, 1.8, faded(PEN_COLORS[2], arrived * (1.0 - phase(t, 3.8, 4.15))), dark);
    }
}
