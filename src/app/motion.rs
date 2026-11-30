//! Small animations: a ripple where a button or menu is tapped, a glow around anything just
//! created (a shape, a pasted or inserted item, a new page) and a soft fade between screens.

use super::*;

const RIPPLE_SECS: f64 = 0.42;
const POP_SECS: f64 = 0.55;
const SCREEN_FADE_SECS: f64 = 0.22;

/// Something just created: its page and its box in page points.
pub(super) struct Pop {
    pub page: usize,
    pub rect: Rect,
    pub at: f64,
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// `ctx.animate_bool_with_time`, but straight to the end on an e-ink screen (where every
/// in-between frame is another slow redraw of the screen).
pub(super) fn anim(ctx: &egui::Context, id: egui::Id, value: bool, secs: f32) -> f32 {
    if crate::ink::eink() {
        // Still told, so it doesn't jump when e-ink mode is turned off.
        ctx.animate_bool_with_time(id, value, 0.0);
        return if value { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time(id, value, secs)
}

impl PenNotesApp {
    pub(super) fn pop(&mut self, page: usize, rect: Rect, now: f64) {
        if self.lib.eink {
            return;
        }
        self.pops.retain(|p| now - p.at < POP_SECS);
        self.pops.push(Pop { page, rect, at: now });
    }

    /// Glow around the selection just inserted or pasted.
    pub(super) fn pop_selection(&mut self, now: f64) {
        let Some(sel) = self.selection.clone() else { return };
        if let Some(b) = selection_bounds(&self.nb().pages[sel.page], &sel) {
            self.pop(sel.page, b, now);
        }
    }

    /// The glow: an accent ring that opens out and fades, over a faint wash.
    pub(super) fn paint_pops(&mut self, ctx: &egui::Context, painter: &Painter, view: Rect) {
        if self.pops.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.pops.retain(|p| now - p.at < POP_SECS);
        let n = self.nb().pages.len();
        for p in &self.pops {
            if p.page >= n {
                continue;
            }
            let t = ((now - p.at) / POP_SECS) as f32;
            let e = ease_out(t);
            let xf = self.page_xf(view, p.page);
            let r = xf.rect_to_screen(p.rect);
            let fade = 1.0 - t;
            let grow = 4.0 + 14.0 * e;
            painter.rect_filled(r.expand(4.0), 10.0, ACCENT.gamma_multiply(0.10 * fade * fade));
            painter.rect_stroke(r.expand(grow), 10.0 + grow * 0.5, egui::Stroke::new(2.0 * fade + 0.5, ACCENT.gamma_multiply(0.7 * fade)), egui::StrokeKind::Outside);
        }
        ctx.request_repaint();
    }

    /// Remember taps on buttons, menus and dialogs (not ink on the page) for the ripple.
    pub(super) fn note_clicks(&mut self, ctx: &egui::Context, now: f64) {
        let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) else { return };
        let on_page = matches!(self.screen, Screen::Editor)
            && self.last_view.contains(pos)
            && !self.overlay_blocks(pos)
            && !egui::Popup::is_any_open(ctx)
            && self.renaming.is_none()
            && self.renaming_folder.is_none()
            && !self.sync_dialog;
        if !on_page && !self.lib.eink {
            self.ripples.retain(|(_, t)| now - t < RIPPLE_SECS);
            self.ripples.push((pos, now));
        }
    }

    pub(super) fn paint_ripples(&mut self, ctx: &egui::Context, now: f64) {
        self.ripples.retain(|(_, t)| now - t < RIPPLE_SECS);
        if self.ripples.is_empty() {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("ripples")));
        let dark = self.lib.dark_mode;
        let color = Theme::of(dark).accent_text;
        for (p, t0) in &self.ripples {
            let t = ((now - t0) / RIPPLE_SECS) as f32;
            let e = ease_out(t);
            let fade = 1.0 - t;
            painter.circle_filled(*p, 4.0 + 18.0 * e, color.gamma_multiply(0.16 * fade));
            painter.circle_stroke(*p, 4.0 + 22.0 * e, egui::Stroke::new(1.5, color.gamma_multiply(0.45 * fade)));
        }
        ctx.request_repaint();
    }

    /// Switching between the library and a notebook: the new screen fades in from the desk colour.
    pub(super) fn paint_screen_fade(&mut self, ctx: &egui::Context, now: f64) {
        let kind = matches!(self.screen, Screen::Editor);
        if self.screen_was != Some(kind) {
            // Not on the very first frame.
            if self.screen_was.is_some() {
                self.screen_changed = now;
            }
            self.screen_was = Some(kind);
        }
        let age = now - self.screen_changed;
        if age >= SCREEN_FADE_SECS {
            return;
        }
        if self.lib.eink {
            // No fade: one clean refresh of the new screen instead.
            self.screen_changed = f64::MIN;
            self.eink_refresh(now);
            return;
        }
        let a = 1.0 - ease_out((age / SCREEN_FADE_SECS) as f32);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("screen-fade")));
        painter.rect_filled(ctx.content_rect(), 0.0, desk_color(self.lib.dark_mode).gamma_multiply(a));
        ctx.request_repaint();
    }
}

/// An icon button whose highlight fades in, and whose icon dips a little while pressed.
/// With `own_bg` false the selected background is left to the caller (the sliding tool pill).
pub(super) fn icon_button_ex(ui: &mut Ui, selected: bool, own_bg: bool, tip: &str, fg: Color32, draw: impl FnOnce(&Painter, Rect, Color32)) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let t = Theme::of(ui.visuals().dark_mode);
    let ctx = ui.ctx().clone();
    let sel = anim(&ctx, resp.id.with("sel"), selected, 0.18);
    let hov = anim(&ctx, resp.id.with("hov"), resp.hovered() && !selected, 0.12);
    let down = anim(&ctx, resp.id.with("down"), resp.is_pointer_button_down_on(), 0.08);
    if hov > 0.0 {
        ui.painter().rect_filled(r, 10.0, t.hover.gamma_multiply(hov));
    }
    if own_bg && sel > 0.0 {
        let rr = Rect::from_center_size(r.center(), r.size() * (0.8 + 0.2 * ease_out(sel)));
        ui.painter().rect_filled(rr, 10.0, t.accent_soft.gamma_multiply(sel));
    }
    let color = fg.lerp_to_gamma(t.accent_text, sel);
    let mut inner = Rect::from_center_size(r.center(), r.shrink(7.0).size() * (1.0 - 0.12 * down));
    if !own_bg {
        // A tool is picked up a little when chosen.
        inner = inner.translate(vec2(0.0, -1.5 * ease_out(sel)));
    }
    draw(ui.painter(), inner, color);
    resp.on_hover_text(tip)
}

/// The pen sizes, with the selection and hover easing in.
pub(super) fn thickness_row(ui: &mut Ui, step: &mut usize, fg: Color32, dark: bool) {
    let t = Theme::of(dark);
    for i in 0..PEN_WIDTHS.len() {
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::click());
        let selected = *step == i;
        let ctx = ui.ctx().clone();
        let sel = anim(&ctx, resp.id.with("sel"), selected, 0.16);
        let hov = anim(&ctx, resp.id.with("hov"), resp.hovered() && !selected, 0.12);
        let down = anim(&ctx, resp.id.with("down"), resp.is_pointer_button_down_on(), 0.08);
        if hov > 0.0 {
            ui.painter().circle_filled(r.center(), 11.5, t.hover.gamma_multiply(hov));
        }
        if sel > 0.0 {
            ui.painter().circle_filled(r.center(), 7.0 + 4.5 * ease_out(sel), t.accent_soft.gamma_multiply(sel));
        }
        let d = (2.5 + pen_width(i) * 1.6) * (1.0 - 0.15 * down);
        ui.painter().circle_filled(r.center(), d / 2.0, fg.lerp_to_gamma(t.accent_text, sel));
        if resp.on_hover_text(format!("Size {} ({:.1} pt)", i + 1, pen_width(i))).clicked() {
            *step = i;
        }
    }
}

/// A number that glides to `target` over `secs`, fast at first and settling softly.
pub(super) fn ease_value(ctx: &egui::Context, id: egui::Id, target: f32, secs: f64) -> f32 {
    let now = ctx.input(|i| i.time);
    if crate::ink::eink() {
        ctx.data_mut(|d| d.insert_temp(id, (target, target, now)));
        return target;
    }
    // (from, to, start)
    let state: Option<(f32, f32, f64)> = ctx.data(|d| d.get_temp(id));
    let Some((from, to, start)) = state else {
        ctx.data_mut(|d| d.insert_temp(id, (target, target, now)));
        return target;
    };
    let value_at = |t: f64| {
        let x = ((t - start) / secs).clamp(0.0, 1.0) as f32;
        from + (to - from) * (1.0 - (1.0 - x).powi(3))
    };
    if (to - target).abs() > 0.01 {
        // A new target: start from where we are now.
        let cur = value_at(now);
        ctx.data_mut(|d| d.insert_temp(id, (cur, target, now)));
        ctx.request_repaint();
        return cur;
    }
    let v = value_at(now);
    if now - start < secs {
        ctx.request_repaint();
    }
    v
}
