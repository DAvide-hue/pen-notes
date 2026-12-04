//! How buttons and the screen respond: at once, without animations. A pressed or picked button
//! shows it in the same frame, as on a good tablet app: nothing slides, fades or ripples, so
//! nothing keeps the screen redrawing (lighter on the battery, and on an e-ink screen every
//! in-between frame would be another slow redraw).

use super::*;

/// A highlight's strength (picked, hovered, pressed): full or none, never in between.
pub(super) fn shown(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

impl PenNotesApp {
    /// Switching between the library and a notebook: on an e-ink screen the new screen gets one
    /// clean refresh, as an e-reader's does.
    pub(super) fn watch_screen_change(&mut self, now: f64) {
        let kind = matches!(self.screen, Screen::Editor);
        if self.screen_was != Some(kind) {
            // Not on the very first frame.
            if self.screen_was.is_some() {
                self.eink_refresh(now);
            }
            self.screen_was = Some(kind);
        }
    }
}

/// A square icon button: a soft background when picked, a darker one while pressed.
pub(super) fn icon_button_ex(ui: &mut Ui, selected: bool, tip: &str, fg: Color32, draw: impl FnOnce(&Painter, Rect, Color32)) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let t = Theme::of(ui.visuals().dark_mode);
    let pressed = resp.is_pointer_button_down_on();
    if selected {
        ui.painter().rect_filled(r, 10.0, t.accent_soft);
    }
    if pressed || resp.hovered() && !selected {
        ui.painter().rect_filled(r, 10.0, t.hover.gamma_multiply(if pressed { 1.6 } else { 1.0 }));
    }
    let color = if selected { t.accent_text } else { fg };
    draw(ui.painter(), r.shrink(7.0), color);
    resp.on_hover_text(tip)
}

/// The pen sizes: the picked one sits on a soft disc.
pub(super) fn thickness_row(ui: &mut Ui, step: &mut usize, fg: Color32, dark: bool) {
    let t = Theme::of(dark);
    for i in 0..PEN_WIDTHS.len() {
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::click());
        let selected = *step == i;
        if resp.is_pointer_button_down_on() || resp.hovered() && !selected {
            ui.painter().circle_filled(r.center(), 11.5, t.hover);
        }
        if selected {
            ui.painter().circle_filled(r.center(), 11.5, t.accent_soft);
        }
        let d = 2.5 + pen_width(i) * 1.6;
        ui.painter().circle_filled(r.center(), d / 2.0, if selected { t.accent_text } else { fg });
        if resp.on_hover_text(format!("Size {} ({:.1} pt)", i + 1, pen_width(i))).clicked() {
            *step = i;
        }
    }
}
