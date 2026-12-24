//! How the app looks: every colour and the lettering of its interface comes from here. One look, an
//! Italian school exercise book, in light, dark and e-ink; the rules behind it are in DESIGN.md.
//! The ink and the paper of the pages are not part of it.

use super::*;
use egui::FontFamily;

/// Dark mode, kept here (as the e-ink switch is in `ink`) so any part of the interface can ask
/// for its colours.
static DARK: AtomicBool = AtomicBool::new(false);

/// The interface's lettering, regular and bold. Apart from egui's own family, which the text typed
/// on pages is laid out with: that text must not move.
const UI: &str = "ui";
const UI_BOLD: &str = "ui-bold";

pub(super) fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}
pub(super) fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_BOLD.into()))
}

/// Text in the bold lettering.
pub(super) trait Bold {
    fn bold(self) -> Self;
}
impl Bold for egui::RichText {
    fn bold(self) -> Self {
        self.family(FontFamily::Name(UI_BOLD.into()))
    }
}

/// The fonts of the app: Andika, then egui's own for the letters it doesn't have (Greek, symbols).
fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    let usual = f.families[&FontFamily::Proportional].clone();
    for (family, file, bytes) in [
        (UI, "Andika-Regular", &include_bytes!("../../assets/fonts/Andika-Regular.ttf")[..]),
        (UI_BOLD, "Andika-Bold", &include_bytes!("../../assets/fonts/Andika-Bold.ttf")[..]),
    ] {
        f.font_data.insert(file.into(), Arc::new(egui::FontData::from_static(bytes)));
        f.families.insert(FontFamily::Name(family.into()), std::iter::once(file.to_owned()).chain(usual.iter().cloned()).collect());
    }
    f
}

pub(super) fn setup_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
}

/// The accent: the main action, what's picked, and what's selected on a page. Nothing else.
pub(super) fn accent() -> Color32 {
    Theme::of(DARK.load(Ordering::Relaxed)).accent
}
/// Text and marks on top of the accent.
pub(super) fn on_accent() -> Color32 {
    Theme::of(DARK.load(Ordering::Relaxed)).on_accent
}

/// The app's colours for light, dark and e-ink.
#[derive(Clone, Copy)]
pub(super) struct Theme {
    /// Behind the pages and the shelf, and what is written on it.
    pub desk: Color32,
    pub on_desk: Color32,
    /// The cover cloth along the top, and what is on it.
    pub bar: Color32,
    pub on_bar: Color32,
    /// Menus, cards, windows, labels.
    pub sheet: Color32,
    pub line: Color32,
    /// Text on the sheet, and secondary text on it.
    pub fg: Color32,
    pub dim: Color32,
    pub hover: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub button_line: egui::Stroke,
    /// The accent as a fill, and what is written on it.
    pub accent: Color32,
    pub on_accent: Color32,
    /// Accent as a soft background (selected option).
    pub accent_soft: Color32,
    /// Accent for text and outlines, readable on this mode's backgrounds.
    pub accent_text: Color32,
    /// The outline of what's picked (e-ink, where a soft background isn't enough).
    pub picked_line: egui::Stroke,
    /// Short messages and the small menu over a selection: always dark, with white text.
    pub bubble: Color32,
    pub bubble_accent: Color32,
    /// The margin's red: flags, where something is dropped, what will be deleted, what went wrong.
    pub red: Color32,
    pub ok: Color32,
}

pub(super) fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// How bright a colour is to the eye (WCAG relative luminance).
fn luminance(c: Color32) -> f32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

/// The contrast between two colours, 1 (none) to 21 (black on white).
fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// `c` moved towards `to` just until it stands out by `least` from every one of `on`.
fn readable(c: Color32, on: &[Color32], least: f32, to: Color32) -> Color32 {
    (0..=20).map(|k| mix(c, to, k as f32 / 20.0)).find(|c| on.iter().all(|b| contrast(*c, *b) >= least)).unwrap_or(to)
}

impl Theme {
    pub fn of(dark: bool) -> Self {
        Self::make(dark, crate::ink::eink())
    }

    pub fn make(dark: bool, eink: bool) -> Self {
        // desk, on it, bar, on it, sheet, line, text, dim text, hover, button hovered, accent, bubble, red, ok
        let c: [u32; 14] = match (eink, dark) {
            (false, false) => [0xBFD3E6, 0x1E3368, 0x2F4B8F, 0xFFFFFF, 0xFFFFFF, 0x1E3368, 0x1B1F21, 0x545C68, 0xEEF3F9, 0xDFE8F2, 0x2F4B8F, 0x1E3368, 0xC8321F, 0x1F7A45],
            (false, true) => [0x141A26, 0xD5DEF2, 0x22345F, 0xEEF2FA, 0x1D2433, 0x4A5F92, 0xE8ECF5, 0xA3AEC4, 0x28324A, 0x303C58, 0x9DB4EE, 0x34466F, 0xF08A7C, 0x5CCB8C],
            (true, false) => [0xFFFFFF, 0x000000, 0xFFFFFF, 0x000000, 0xFFFFFF, 0x000000, 0x000000, 0x4A4A4A, 0xECECEC, 0xE4E4E4, 0x000000, 0x000000, 0x000000, 0x000000],
            (true, true) => [0x000000, 0xFFFFFF, 0x000000, 0xFFFFFF, 0x000000, 0xFFFFFF, 0xFFFFFF, 0xC8C8C8, 0x262626, 0x303030, 0xFFFFFF, 0x303030, 0xFFFFFF, 0xFFFFFF],
        };
        let [desk, on_desk, bar, on_bar, sheet, line, fg, dim, hover, button_hover, accent, bubble, red, ok] = c.map(hex);
        let accent_soft = if eink { hex(if dark { 0x333333 } else { 0xE2E2E2 }) } else { mix(sheet, accent, if dark { 0.22 } else { 0.13 }) };
        let all = [desk, sheet, hover, accent_soft];
        Self {
            desk,
            on_desk,
            bar,
            on_bar,
            sheet,
            line,
            fg,
            dim,
            hover,
            button: sheet,
            button_hover,
            button_line: egui::Stroke::new(1.0, line),
            accent,
            on_accent: if contrast(accent, Color32::WHITE) >= 4.5 { Color32::WHITE } else { hex(0x10131A) },
            accent_soft,
            accent_text: readable(accent, &all, 4.5, fg),
            picked_line: if eink { egui::Stroke::new(1.5, fg) } else { egui::Stroke::NONE },
            bubble,
            bubble_accent: readable(accent, &[bubble], 3.0, Color32::WHITE),
            red: readable(red, &all, 4.5, fg),
            ok: readable(ok, &all, 4.5, fg),
        }
    }
}

/// A notebook's cover: the cloth, and its darker spine (red edges on the black one). Always the
/// same for the same notebook.
pub(super) fn cover_color(id: &str, dark: bool) -> (Color32, Color32) {
    if crate::ink::eink() {
        return if dark { (Color32::BLACK, Color32::WHITE) } else { (Color32::WHITE, Color32::BLACK) };
    }
    let n = id.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let (cloth, spine) = [(0x2F4B8F, 0x1E3368), (0x25282E, 0xC8321F), (0x7A2436, 0x521422), (0x2C6547, 0x1B4430)][(n >> 8) as usize % 4];
    if dark { (mix(hex(cloth), Color32::BLACK, 0.18), mix(hex(spine), Color32::BLACK, 0.18)) } else { (hex(cloth), hex(spine)) }
}

pub(super) fn desk_color(dark: bool) -> Color32 {
    Theme::of(dark).desk
}
pub(super) fn dim_color(dark: bool) -> Color32 {
    Theme::of(dark).dim
}

/// Give egui's own widgets the app's look.
pub(super) fn setup_style(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let t = Theme::of(dark);
    v.panel_fill = t.desk;
    v.window_fill = t.sheet;
    v.window_stroke = egui::Stroke::new(1.0, t.line);
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.extreme_bg_color = t.sheet;
    v.faint_bg_color = t.hover;
    v.hyperlink_color = t.accent_text;
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = egui::Stroke::new(1.0, t.accent_text);
    v.override_text_color = None;
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, t.fg);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, t.line);
    for (w, fill) in [
        (&mut v.widgets.inactive, t.button),
        (&mut v.widgets.hovered, t.button_hover),
        (&mut v.widgets.active, t.button_hover),
        (&mut v.widgets.open, t.button_hover),
    ] {
        w.corner_radius = CornerRadius::ZERO;
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = t.button_line;
        w.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, t.fg);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, t.fg);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.5, t.fg);
    ctx.set_visuals(v);
    // E-ink: soft edges only blur into grey specks there, and every in-between frame of an
    // animation is another slow redraw of the screen.
    let eink = crate::ink::eink();
    ctx.tessellation_options_mut(|o| o.feathering = !eink);
    ctx.global_style_mut(|s| {
        // Menus, windows and sections open at once.
        s.animation_time = 0.0;
        s.scroll_animation = if eink { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.item_spacing = vec2(8.0, if touch() { 4.0 } else { 8.0 });
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.window_margin = egui::Margin::same(20);
        s.spacing.interact_size.y = if touch() { TOUCH_H } else { 32.0 };
        use egui::TextStyle as T;
        s.text_styles.insert(T::Body, ui_font(15.0));
        s.text_styles.insert(T::Button, ui_font(15.0));
        s.text_styles.insert(T::Small, ui_font(12.5));
        s.text_styles.insert(T::Heading, ui_bold(21.0));
    });
}

// ---------------------------------------------------------------------- shared pieces

/// What a finger needs to hit a button or a row without looking twice.
pub(super) const TOUCH_H: f32 = 44.0;

/// Fingers do the tapping here, not a mouse.
pub(super) fn touch() -> bool {
    cfg!(target_os = "android") || std::env::var_os("PEN_NOTES_TEST_TOUCH").is_some()
}

/// The width of what a dialog holds: `w`, or what a narrow window leaves.
pub(super) fn fit(ctx: &egui::Context, w: f32) -> f32 {
    w.min(ctx.content_rect().width() - 60.0)
}

/// A window over the app, with room around what it holds.
pub(super) fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(20));
    egui::Modal::new(egui::Id::unique(id)).frame(frame)
}

/// The name of a group of things, in small dim letters.
pub(super) fn section(text: impl Into<String>, color: Color32) -> egui::RichText {
    egui::RichText::new(text).size(12.5).bold().color(color)
}

/// A filled accent button for the main action of a screen or dialog.
pub(super) fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(on_accent()).bold()).fill(accent()).stroke(egui::Stroke::NONE)
}

pub(super) fn primary_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(primary(text))
}

/// The background of something picked: the soft accent, with an outline on e-ink.
pub(super) fn paint_picked(p: &Painter, r: Rect, t: &Theme) {
    p.rect(r, 0.0, t.accent_soft, t.picked_line, egui::StrokeKind::Inside);
}

/// A row of a menu, and what it does.
pub(super) enum Row<A> {
    Item(A, String),
    /// It deletes something.
    Danger(A, String),
    Line,
}
pub(super) fn item<A>(a: A, text: impl Into<String>) -> Row<A> {
    Row::Item(a, text.into())
}

/// The rows of a menu. Gives what was tapped.
pub(super) fn menu_rows<A>(ui: &mut Ui, rows: Vec<Row<A>>) -> Option<A> {
    let t = Theme::of(ui.visuals().dark_mode);
    let mut hit = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    for row in rows {
        let (a, text, c) = match row {
            Row::Item(a, text) => (a, text, t.fg),
            Row::Danger(a, text) => (a, text, t.red),
            Row::Line => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, t.line.gamma_multiply(0.5)));
                continue;
            }
        };
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if touch() { TOUCH_H } else { 38.0 }), Sense::click());
        if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(r, 0.0, t.hover);
        }
        ui.painter_at(r).text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &text, ui_font(15.0), c);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
        if resp.clicked() {
            hit = Some(a);
        }
    }
    hit
}

/// A tick box: filled with the accent when on, so what's on is seen at a glance.
pub(super) fn tick(ui: &mut Ui, on: &mut bool, text: &str) -> egui::Response {
    let t = Theme::of(ui.visuals().dark_mode);
    let side = 20.0;
    let galley = ui.painter().layout(text.to_owned(), egui::TextStyle::Body.resolve(ui.style()), t.fg, (ui.available_width() - side - 10.0).max(60.0));
    let size = vec2(side + 10.0 + galley.size().x, galley.size().y.max(ui.spacing().interact_size.y));
    let (r, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, text));
    let b = Rect::from_center_size(pos2(r.left() + side / 2.0, r.center().y), vec2(side, side));
    if *on {
        ui.painter().rect_filled(b, 0.0, t.accent);
        let c = b.center();
        ui.painter().add(Shape::line(vec![c + vec2(-4.5, 0.2), c + vec2(-1.3, 3.5), c + vec2(4.8, -3.6)], egui::Stroke::new(2.0, t.on_accent)));
    } else {
        let edge = if resp.hovered() { t.fg } else { t.dim };
        ui.painter().rect_stroke(b, 0.0, egui::Stroke::new(1.5, edge), egui::StrokeKind::Inside);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(b.expand(3.0), 0.0, egui::Stroke::new(1.5, t.accent_text), egui::StrokeKind::Outside);
    }
    ui.painter().galley(pos2(b.right() + 10.0, r.center().y - galley.size().y / 2.0), galley, t.fg);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Light, dark and e-ink can all be read.
    #[test]
    fn the_look_is_readable() {
        for (dark, eink) in [(false, false), (true, false), (false, true), (true, true)] {
            let t = Theme::make(dark, eink);
            let check = |what: &str, a: Color32, b: Color32, least: f32| {
                let c = contrast(a, b);
                assert!(c >= least, "dark={dark} eink={eink}: {what} has a contrast of {c:.2}, under {least}");
            };
            check("text on the desk", t.on_desk, t.desk, 7.0);
            check("text on the bar", t.on_bar, t.bar, 7.0);
            for (on, bg) in [("sheet", t.sheet), ("hover", t.hover), ("button", t.button), ("a pressed button", t.button_hover)] {
                check(&format!("text on {on}"), t.fg, bg, 7.0);
                check(&format!("dim text on {on}"), t.dim, bg, 4.5);
            }
            for (on, bg) in [("desk", t.desk), ("sheet", t.sheet), ("hover", t.hover), ("what's picked", t.accent_soft)] {
                check(&format!("accent text on {on}"), t.accent_text, bg, 4.5);
                check(&format!("red on {on}"), t.red, bg, 4.5);
                check(&format!("ok on {on}"), t.ok, bg, 4.5);
            }
            check("text of the main button", t.on_accent, t.accent, 4.5);
            check("the main button", t.accent, t.sheet, 3.0);
            check("a message", Color32::WHITE, t.bubble, 7.0);
            check("progress in a message", t.bubble_accent, t.bubble, 3.0);
            check("lines on the desk", t.line, t.desk, if eink { 4.5 } else { 2.5 });
            if eink {
                check("lines on the sheet", t.line, t.sheet, 4.5);
            }
        }
    }

    #[test]
    fn a_cover_keeps_its_colour() {
        assert_eq!(cover_color("19a7c3", false), cover_color("19a7c3", false));
        let all: HashSet<_> = (0..200).map(|i| cover_color(&format!("19a7c3{i}"), false).0).collect();
        assert_eq!(all.len(), 4);
    }

    /// The interface's font is a family of its own: text typed on pages keeps egui's.
    #[test]
    fn page_text_keeps_its_font() {
        let f = fonts();
        assert_eq!(f.families[&FontFamily::Proportional], egui::FontDefinitions::default().families[&FontFamily::Proportional]);
        for family in [UI, UI_BOLD] {
            assert!(f.families[&FontFamily::Name(family.into())].len() > 1, "{family} has no font to fall back on");
        }
    }
}
