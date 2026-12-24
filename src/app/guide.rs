//! The tour: four cards, each with a small moving picture. It opens by itself the first time the
//! app starts (after an update, only the cards about what changed), and again from the shelf and
//! Settings.

use super::*;
use icons::{Icon, draw_icon};

/// The tour, while it's open.
pub(super) struct Guide {
    cards: &'static [CardKind],
    pub page: usize,
    /// When this card was shown (its picture starts moving from there).
    pub since: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardKind {
    PenCase,
    Pages,
    ByHand,
    BringIn,
}

/// The tour as it is now, for `Desk::tour_seen`.
const TOUR: u8 = 1;
const ALL: &[CardKind] = &[CardKind::PenCase, CardKind::Pages, CardKind::ByHand, CardKind::BringIn];

/// Which cards open by themselves.
pub(super) fn cards_for(guide_done: bool, tour_seen: u8) -> &'static [CardKind] {
    match (guide_done, tour_seen) {
        (_, TOUR..) => &[],
        (true, _) => &ALL[..2],
        (false, _) => ALL,
    }
}

struct Card {
    title: &'static str,
    body: &'static str,
    picture: fn(&Painter, Rect, f32, bool),
}

impl CardKind {
    fn card(self) -> Card {
        let android = cfg!(target_os = "android");
        match self {
            CardKind::PenCase => Card {
                title: "The pen case",
                body: if android {
                    "Tap a pen to write with it. Tap it again to change its colour and thickness. Keep a finger on it while you write, and the pen you had comes back when you let go."
                } else {
                    "Click a pen to write with it. Click it again to change its colour and thickness. Keep its number key down (1 to 8) while you write, and the pen you had comes back when you let go."
                },
                picture: pen_case,
            },
            CardKind::Pages => Card {
                title: "Pages and notebooks",
                body: if android {
                    "The numbers down the side are the pages: tap one to go there, hold one to see them all. The tabs at the top are the notebooks you have open. The books beside them open the shelf, with all the others."
                } else {
                    "The numbers down the side are the pages: click one to go there. The tabs at the top are the notebooks you have open. The books beside them open the shelf, with all the others."
                },
                picture: pages,
            },
            CardKind::ByHand => Card {
                title: "Erase and draw by hand",
                body: if android {
                    "Scratch back and forth over a word and it's gone. Draw a line or a shape, keep the pen still for a moment, and it comes out straight. Tap with two fingers to undo."
                } else {
                    "Scratch back and forth over a word and it's gone. Draw a line or a shape, keep the pen still for a moment, and it comes out straight."
                },
                picture: |p, r, t, dark| {
                    // One after the other.
                    let t = t % 9.4;
                    if t < 4.4 { scribble(p, r, t, dark) } else { hold_to_snap(p, r, t - 4.4, dark) }
                },
            },
            CardKind::BringIn => Card {
                title: "Bring your notes in",
                body: "Import, on the shelf, opens PDFs to write on and notes saved from other apps. Sync keeps your notebooks the same on your tablet and your computer, through your own Google Drive.",
                picture: |p, r, t, dark| {
                    let t = t % 9.6;
                    if t < 5.4 { templates(p, r, t, dark) } else { sync(p, r, t - 5.4, dark) }
                },
            },
        }
    }
}

impl PenNotesApp {
    /// The whole tour, when asked for.
    pub(super) fn open_guide(&mut self, now: f64) {
        self.show_guide(ALL, now);
    }

    pub(super) fn show_guide(&mut self, cards: &'static [CardKind], now: f64) {
        self.guide = (!cards.is_empty()).then_some(Guide { cards, page: 0, since: now });
    }

    fn close_guide(&mut self, now: f64) {
        self.guide = None;
        self.desk.tour_seen = TOUR;
        if !self.lib.guide_done {
            self.lib.guide_done = true;
            self.touch_local(now);
        }
    }

    pub(super) fn guide_window(&mut self, ctx: &egui::Context, now: f64) {
        let Some(g) = self.guide.as_mut() else { return };
        let cards = g.cards;
        let last = cards.len() - 1;
        g.page = g.page.min(last);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        // Screenshot tests can stop the pictures at a chosen moment.
        let shown_for = std::env::var("PEN_NOTES_TEST_GUIDE_T").ok().and_then(|s| s.parse().ok()).unwrap_or((now - g.since) as f32);
        let page = g.page;
        let card = cards[page].card();
        let width = (ctx.content_rect().width() - 32.0).clamp(280.0, 560.0);
        let pic_h = (width * 0.36).round();

        let mut go: Option<usize> = None;
        let mut close = false;
        let mut set_up_sync = false;
        let can_sync = cards[page] == CardKind::BringIn && self.sync.as_ref().is_some_and(|s| !s.connected());
        let modal = egui::Modal::new(egui::Id::unique("welcome-tour"))
            .backdrop_color(Color32::from_black_alpha(if dark { 150 } else { 110 }))
            .frame(
                egui::Frame::new()
                    .fill(t.sheet)
                    .stroke(egui::Stroke::new(1.0, t.line)),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                // The picture, on a little sheet of dotted paper.
                let (pr, _) = ui.allocate_exact_size(vec2(width, pic_h), Sense::hover());
                let paper = t.desk;
                ui.painter().rect_filled(pr, 0.0, paper);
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
                let picture = ui.painter_at(pr.shrink(2.0));
                (card.picture)(&picture, pr, shown_for, dark);

                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 18, bottom: 18 }).show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    ui.label(egui::RichText::new(card.title).size(21.0).bold().color(t.fg));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(card.body).size(15.0).color(t.dim));
                    if can_sync {
                        ui.add_space(12.0);
                        let b = egui::Button::new(egui::RichText::new("Set up sync").color(t.accent_text)).fill(t.accent_soft);
                        set_up_sync = ui.add(b).clicked();
                    }
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        // Where you are: one dot per card.
                        let (dr, _) = ui.allocate_exact_size(vec2(cards.len() as f32 * 14.0 + 10.0, 24.0), Sense::hover());
                        for i in 0..cards.len() {
                            let x = dr.left() + 4.0 + i as f32 * 14.0 + if i > page { 10.0 } else { 0.0 };
                            let c = if i == page { accent() } else { t.line };
                            let w = if i == page { 18.0 } else { 7.0 };
                            ui.painter().rect_filled(Rect::from_min_size(pos2(x, dr.center().y - 3.5), vec2(w, 7.0)), 0.0, c);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let next_label = match (page == last, self.lib.guide_done) {
                                (false, _) => "Next",
                                (true, false) => "Start writing",
                                (true, true) => "Done",
                            };
                            let next = egui::Button::new(egui::RichText::new(next_label).size(15.0).bold().color(on_accent()))
                                .fill(accent())
                                .min_size(vec2(96.0, 36.0));
                            if ui.add(next).clicked() {
                                if page == last {
                                    close = true;
                                } else {
                                    go = Some(page + 1);
                                }
                            }
                            if page > 0 {
                                let back = egui::Button::new(egui::RichText::new("Back").size(15.0).color(t.fg)).fill(t.button).min_size(vec2(72.0, 36.0));
                                if ui.add(back).clicked() {
                                    go = Some(page - 1);
                                }
                            }
                            if page < last {
                                let skip = egui::Button::new(egui::RichText::new("Skip").size(14.0).color(t.dim)).frame(false).min_size(vec2(56.0, 36.0));
                                if ui.add(skip).on_hover_text("Close the tour (it's on the shelf whenever you want it)").clicked() {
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
    p.circle_filled(at, 4.0, accent().gamma_multiply(0.85));
    p.circle_stroke(at, 7.0, egui::Stroke::new(1.0, accent().gamma_multiply(0.35)));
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

/// Three pens: one picked and used, another tapped, a third kept down for one line.
fn pen_case(p: &Painter, r: Rect, t: f32, dark: bool) {
    use crate::desk::Slot;
    let t = t % 6.6;
    let theme = Theme::of(dark);
    let slots: Vec<Slot> = crate::desk::Desk::default().case.into_iter().take(3).collect();
    let picked = match t {
        ..1.7 => 0,
        3.5..5.3 => 2,
        _ => 1,
    };
    let row = (r.height() / 3.4).min(48.0);
    let top = r.center().y - row * 1.5;
    let place = |i: usize| Rect::from_min_size(pos2(r.left(), top + i as f32 * row), vec2(case::CASE_W, row));
    for (i, s) in slots.iter().enumerate() {
        case::draw_slot(p, place(i), s, i == picked, false, dark);
    }
    let xf = space(r);
    let sheet = Rect::from_min_max(pos2(r.left() + case::CASE_W + 24.0, r.top() + 14.0), pos2(r.right() - 24.0, r.bottom()));
    p.rect(sheet, 0.0, theme.sheet, egui::Stroke::new(1.0, theme.line), egui::StrokeKind::Inside);
    let color = |i: usize| match slots[i] {
        Slot::Pen { color, .. } => color,
        _ => PEN_COLORS[0],
    };
    let x = (sheet.left() - xf.origin.x) / xf.scale + 16.0;
    let line: Vec<Pos2> = (0..=30).map(|i| pos2(x + i as f32 * 3.4, 102.0 + (i as f32 * 0.4).sin())).collect();
    for (words, i, from, to) in [(words(x, 48.0, &[4, 3, 5], 16.0), 0, 0.3, 1.4), (words(x, 88.0, &[5, 2], 16.0), 1, 2.0, 3.0), (vec![line], 2, 4.0, 4.8), (words(x + 108.0, 88.0, &[3], 16.0), 1, 5.5, 6.0)] {
        if let Some(tip) = write_words(p, &xf, &words, t, from, to, color(i), dark) {
            nib(p, tip);
        }
    }
    // The finger: a tap on the blue one, then the red one kept down while its line is drawn.
    let finger = |i: usize| {
        let at = place(i).left_center() + vec2(26.0, 6.0);
        p.circle(at, 13.0, theme.accent_text.gamma_multiply(0.25), egui::Stroke::new(1.5, theme.accent_text));
    };
    match t {
        1.5..1.9 => finger(1),
        3.4..5.3 => finger(2),
        _ => {}
    }
}

/// A tap on a page number, then on another tab.
fn pages(p: &Painter, r: Rect, t: f32, dark: bool) {
    let t = t % 6.0;
    let xf = space(r);
    let s = xf.scale;
    let theme = Theme::of(dark);
    let line = egui::Stroke::new(1.0, theme.line);
    let window = Rect::from_min_max(xf.to_screen(40.0, 14.0), pos2(xf.to_screen(320.0, 0.0).x, r.bottom() + 2.0));
    p.rect(window, 0.0, theme.desk, line, egui::StrokeKind::Inside);
    let bar = Rect::from_min_size(window.min, vec2(window.width(), 24.0 * s));
    p.rect_filled(bar, 0.0, theme.bar);
    draw_icon(p, Rect::from_center_size(pos2(bar.left() + 14.0 * s, bar.center().y), vec2(15.0, 15.0) * s), Icon::Shelf, theme.on_bar);
    let tab = |i: usize| Rect::from_min_max(pos2(bar.left() + (30.0 + 72.0 * i as f32) * s, bar.top() + 4.0 * s), pos2(bar.left() + (98.0 + 72.0 * i as f32) * s, bar.bottom()));
    let other = t >= 4.0;
    for (i, name) in ["Physics", "Maths"].into_iter().enumerate() {
        let on = (i == 1) == other;
        if on {
            p.rect_filled(tab(i), 0.0, theme.desk);
        }
        p.text(tab(i).center(), Align2::CENTER_CENTER, name, ui_font(11.0 * s), if on { theme.on_desk } else { theme.on_bar });
    }
    let page = if other { 1 } else if t < 2.0 { 1 } else { 3 };
    let number = |n: usize| Rect::from_min_size(pos2(window.right() - 34.0 * s, bar.bottom() + (6.0 + (n - 1) as f32 * 21.0) * s), vec2(28.0, 19.0) * s);
    for n in 1..=5 {
        if n == page {
            p.rect(number(n), 0.0, if crate::ink::eink() { theme.fg } else { theme.sheet }, line, egui::StrokeKind::Inside);
        }
        let c = if n != page { theme.on_desk } else if crate::ink::eink() { theme.sheet } else { theme.accent_text };
        p.text(number(n).center(), Align2::CENTER_CENTER, n, ui_font(11.0 * s), c);
    }
    let sheet = Rect::from_min_max(pos2(window.left() + 34.0 * s, bar.bottom() + 10.0 * s), pos2(window.right() - 50.0 * s, window.bottom()));
    p.rect(sheet, 0.0, theme.sheet, line, egui::StrokeKind::Inside);
    let written: [&[usize]; 3] = match (other, page) {
        (false, 1) => [&[4, 3, 2], &[2, 5, 3], &[5, 4]],
        (false, _) => [&[6, 2], &[3, 3, 4], &[4, 5, 2]],
        _ => [&[2, 2, 6], &[5, 3], &[3, 2, 4]],
    };
    for (i, loops) in written.iter().enumerate() {
        for w in words(88.0, 66.0 + i as f32 * 28.0, loops, 13.0) {
            draw(p, &xf, &w, 1.8, if other { PEN_COLORS[2] } else { PEN_COLORS[0] }, dark);
        }
    }
    let finger = |at: Pos2| {
        p.circle(at + vec2(2.0, 5.0) * s, 11.0 * s, theme.accent_text.gamma_multiply(0.25), egui::Stroke::new(1.5, theme.accent_text));
    };
    match t {
        1.6..2.2 => finger(number(3).center()),
        3.6..4.2 => finger(tab(1).center()),
        _ => {}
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
            p.add(Shape::line(ring, egui::Stroke::new(2.0, accent())));
        }
        if grow > 0.0 {
            let cm = radius * 2.0 * 0.0353;
            p.text(at + vec2(16.0, 0.0), Align2::LEFT_CENTER, format!("{cm:.1} cm"), ui_font(13.0 * s.max(0.8)), accent());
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
        let font = ui_font(12.5 * s.max(0.85));
        let galley = p.layout_no_wrap(text.into(), font, if dark { Color32::from_gray(235) } else { Color32::WHITE });
        let bg = Rect::from_center_size(at, galley.size() + vec2(22.0, 10.0));
        p.rect_filled(bg, 0.0, Color32::from_rgb(0x2B, 0x2B, 0x33).gamma_multiply(0.92 * note));
        p.galley(bg.center() - galley.size() / 2.0, galley, Color32::WHITE.gamma_multiply(note));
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
        p.rect_filled(rr, 0.0, paper.gamma_multiply(a));
        p.rect_stroke(rr, 0.0, egui::Stroke::new(1.0, line.gamma_multiply(a)), egui::StrokeKind::Inside);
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
                        p.rect_stroke(b, 0.0, egui::Stroke::new(1.0, line.gamma_multiply(a)), egui::StrokeKind::Inside);
                    }
                }
            }
            _ => {
                // A PDF, with a note written on it.
                for k in 0..7 {
                    p.hline((rr.left() + 8.0 * s)..=(rr.left() + (if k % 3 == 2 { 44.0 } else { 62.0 }) * s), rr.top() + (26.0 + k as f32 * 9.0) * s, egui::Stroke::new(2.0 * s, ink_c.gamma_multiply(a * 0.55)));
                }
                let badge = Rect::from_min_size(rr.min + vec2(6.0, 6.0) * s, vec2(24.0, 12.0) * s);
                p.rect_filled(badge, 0.0, Color32::from_rgb(0xD6, 0x45, 0x3D).gamma_multiply(a));
                p.text(badge.center(), Align2::CENTER_CENTER, "PDF", ui_font(8.0 * s), Color32::WHITE.gamma_multiply(a));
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
    p.rect_filled(tablet, 0.0, screen_c);
    p.rect_stroke(tablet, 0.0, egui::Stroke::new(2.0, fg), egui::StrokeKind::Inside);
    let laptop = Rect::from_min_size(xf.to_screen(246.0, 52.0), vec2(80.0, 52.0) * s);
    p.rect_filled(laptop, 0.0, screen_c);
    p.rect_stroke(laptop, 0.0, egui::Stroke::new(2.0, fg), egui::StrokeKind::Inside);
    let base = Rect::from_min_max(pos2(laptop.left() - 8.0 * s, laptop.bottom() + 2.0 * s), pos2(laptop.right() + 8.0 * s, laptop.bottom() + 7.0 * s));
    p.rect_filled(base, 2.5 * s, fg);
    let cloud = xf.to_screen(180.0, 42.0);
    let cloud_c = accent().gamma_multiply(0.85);
    for (dx, dy, rad) in [(-14.0, 4.0, 11.0), (0.0, -3.0, 15.0), (15.0, 3.0, 11.0)] {
        p.circle_filled(cloud + vec2(dx, dy) * s, rad * s, cloud_c);
    }
    p.rect_filled(Rect::from_min_max(cloud + vec2(-24.0, 4.0) * s, cloud + vec2(25.0, 14.0) * s), 5.0 * s, cloud_c);
    // Writing on the tablet, then on the laptop once it has travelled.
    let t = t % 4.2;
    let w = word(46.0, 80.0, 4, 14.0);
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
        p.rect_filled(page, 0.0, Color32::WHITE);
        p.rect_stroke(page, 0.0, egui::Stroke::new(1.2, accent()), egui::StrokeKind::Inside);
    }
    let arrived = phase(t, 2.2, 2.5);
    if arrived > 0.0 {
        let w2: Vec<Pos2> = w.iter().map(|q| *q + vec2(210.0, -4.0)).collect();
        draw(p, &xf, &w2, 1.8, faded(PEN_COLORS[2], arrived * (1.0 - phase(t, 3.8, 4.15))), dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_sees_which_cards() {
        use CardKind::*;
        assert_eq!(cards_for(false, 0), [PenCase, Pages, ByHand, BringIn], "somebody new");
        assert_eq!(cards_for(true, 0), [PenCase, Pages], "after an update");
        assert_eq!(cards_for(true, 1), []);
        assert_eq!(cards_for(false, 1), []);
    }
}
