//! The pen case: the person's own pens, each with its colour and size, ready to pick.

use super::*;
use crate::desk::{MAX_SLOTS, More, Picked, Slot};
use crate::hold::{By, Up};
use icons::{Icon, draw_icon};

pub(super) const CASE_W: f32 = 76.0;
/// The same on a phone or in a narrow window.
const NARROW_CASE_W: f32 = 60.0;
const SLOT_H: f32 = 48.0;

/// Whether the window is a phone's, or as narrow as one.
pub(super) fn narrow(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 600.0
}

pub(super) fn case_w(ctx: &egui::Context) -> f32 {
    if narrow(ctx) { NARROW_CASE_W } else { CASE_W }
}

/// How far a slot reaches into a case this wide, and how far the picked one sticks out.
fn slot_len(case_w: f32, picked: bool) -> f32 {
    match (case_w < 70.0, picked) {
        (false, true) => 70.0,
        (false, false) => 54.0,
        (true, true) => 56.0,
        (true, false) => 44.0,
    }
}

/// The card open beside the case: a slot's settings, or what's behind `···`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Card {
    Slot(usize),
    More,
    /// The menu of a page (on the page strip).
    Page(usize),
}

/// The case as it is on the screen, and what is open over it.
#[derive(Default)]
pub(super) struct Case {
    slots: Vec<(Picked, Rect)>,
    more: Option<Rect>,
    pub card: Option<Card>,
    card_rect: Option<Rect>,
    /// The press that is going on closed this card: letting go doesn't open it again.
    pub just_closed: Option<Card>,
    /// The whole palette is open in the card.
    pub palette: bool,
    pub arranging: bool,
    /// The slot being dragged in "Arrange the pen case".
    dragged: Option<usize>,
}

/// How many slots fit above `···`; the last ones give way first.
pub(super) fn slots_that_fit(height: f32, slots: usize) -> usize {
    ((height / SLOT_H + 0.001) as usize).saturating_sub(1).min(slots)
}

impl PenNotesApp {
    /// Takes something out of the case (or a tool behind `···`), with its own settings.
    pub(super) fn pick(&mut self, p: Picked) {
        let tool = self.tool_of(p);
        self.load_slot(p);
        self.set_tool(tool);
    }

    /// The same without letting go of the selection or of the text being typed: for the app's own
    /// changes of tool (what was just pasted is selected with the lasso).
    pub(super) fn switch_to(&mut self, tool: Tool) {
        if let Some(p) = self.slot_for(tool) {
            self.load_slot(p);
        }
        self.tool = tool;
    }

    fn tool_of(&self, p: Picked) -> Tool {
        match p {
            Picked::Slot(i) => match self.desk.case.get(i) {
                Some(Slot::Highlighter { .. }) => Tool::Highlighter,
                Some(Slot::Eraser { .. }) => Tool::Eraser,
                Some(Slot::Lasso { .. }) => Tool::Lasso,
                Some(Slot::Pen { .. }) | None => Tool::Pen,
            },
            Picked::More(More::Hand) => Tool::Hand,
            Picked::More(More::Text) => Tool::Text,
            Picked::More(More::Ruler) => Tool::Ruler,
            Picked::More(More::Laser) => Tool::Laser,
        }
    }

    fn load_slot(&mut self, p: Picked) {
        self.desk.picked = p;
        let i = match p {
            Picked::Slot(i) => i,
            // The ruler and new text use the pen used last.
            Picked::More(More::Ruler) => self.last_pen,
            Picked::More(More::Text) if self.tool != Tool::Text => self.last_pen,
            Picked::More(_) => return,
        };
        match self.desk.case.get(i).copied() {
            Some(Slot::Pen { brush, color, step }) => {
                (self.pen_brush, self.pen_color, self.pen_step) = (brush, color, step);
                self.last_pen = i;
            }
            Some(Slot::Highlighter { color, step }) => (self.hl_color, self.hl_step) = (color, step),
            Some(Slot::Eraser { precise, step }) => {
                (self.eraser_mode, self.eraser_step) = (if precise { EraserMode::Precise } else { EraserMode::Stroke }, step);
            }
            Some(Slot::Lasso { rect }) => self.lasso_mode = if rect { LassoMode::Rectangle } else { LassoMode::Freehand },
            None => {}
        }
    }

    /// Picks a kind of tool: the pen used last, the first highlighter…
    pub(super) fn pick_tool(&mut self, tool: Tool) {
        if let Some(p) = self.slot_for(tool) {
            self.pick(p);
        }
    }

    fn slot_for(&self, tool: Tool) -> Option<Picked> {
        let slot = |f: fn(&Slot) -> bool| self.desk.case.iter().position(f).map(Picked::Slot);
        match tool {
            Tool::Pen if matches!(self.desk.case.get(self.last_pen), Some(Slot::Pen { .. })) => Some(Picked::Slot(self.last_pen)),
            Tool::Pen => slot(|s| matches!(s, Slot::Pen { .. })),
            Tool::Highlighter => slot(|s| matches!(s, Slot::Highlighter { .. })),
            Tool::Eraser => slot(|s| matches!(s, Slot::Eraser { .. })),
            Tool::Lasso => slot(|s| matches!(s, Slot::Lasso { .. })),
            Tool::Hand => Some(Picked::More(More::Hand)),
            Tool::Text => Some(Picked::More(More::Text)),
            Tool::Ruler => Some(Picked::More(More::Ruler)),
            Tool::Laser => Some(Picked::More(More::Laser)),
        }
    }

    /// What was changed in the picked slot's settings stays in that slot.
    pub(super) fn keep_slot(&mut self) {
        let Picked::Slot(i) = self.desk.picked else { return };
        let Some(slot) = self.desk.case.get_mut(i) else { return };
        match (slot, self.tool) {
            (Slot::Pen { brush, color, step }, Tool::Pen) => (*brush, *color, *step) = (self.pen_brush, self.pen_color, self.pen_step),
            (Slot::Highlighter { color, step }, Tool::Highlighter) => (*color, *step) = (self.hl_color, self.hl_step),
            (Slot::Eraser { precise, step }, Tool::Eraser) if self.button_eraser.is_none() => (*precise, *step) = (self.eraser_mode == EraserMode::Precise, self.eraser_step),
            (Slot::Lasso { rect }, Tool::Lasso) => *rect = self.lasso_mode == LassoMode::Rectangle,
            _ => {}
        }
    }

    // ------------------------------------------------------------------ pressing and holding

    /// What is at `p` in the case, when nothing covers it: a slot, or `···` (`None`).
    fn case_at(&self, ctx: &egui::Context, p: Pos2) -> Option<Option<Picked>> {
        let hit = match self.case.slots.iter().find(|(_, r)| r.contains(p)) {
            Some((slot, _)) => Some(*slot),
            None if self.case.more.is_some_and(|r| r.contains(p)) => None,
            None => return None,
        };
        let free = matches!(self.screen, Screen::Editor) && !self.overlay_blocks(p) && !ui_open(ctx) && !ui_at(ctx, p);
        free.then_some(hit)
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(super) fn on_case(&self, ctx: &egui::Context, p: Pos2) -> bool {
        self.case_at(ctx, p).is_some()
    }

    pub(super) fn on_card(&self, p: Pos2) -> bool {
        self.case.card.is_some() && self.case.card_rect.is_some_and(|r| r.contains(p))
    }

    /// Reads the presses on the case: touches one by one on Android (a slot can be held while
    /// the pen writes), the mouse elsewhere, and the keys 1 to 8 (`keys`: they aren't typing).
    pub(super) fn case_input(&mut self, ctx: &egui::Context, keys: bool, events: &[egui::Event]) {
        const NUMBERS: [Key; MAX_SLOTS] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8];
        const MOUSE: By = By::Touch(u64::MAX);
        for e in events.iter().cloned() {
            match e {
                egui::Event::Touch { id, phase, pos, .. } if on_android() => match phase {
                    egui::TouchPhase::Start => self.case_down(ctx, By::Touch(id.0), pos),
                    egui::TouchPhase::End => self.case_up(By::Touch(id.0)),
                    egui::TouchPhase::Cancel if self.hold.is_by(By::Touch(id.0)) => self.let_go_of_case(),
                    _ => {}
                },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if !crate::touch_pointer::is_away(pos) => {
                    if pressed {
                        self.case_down(ctx, MOUSE, pos);
                    } else {
                        self.case_up(MOUSE);
                    }
                }
                egui::Event::Key { key, pressed, modifiers, .. } => {
                    if pressed && key == Key::Escape {
                        self.case.card = None;
                    }
                    let Some(i) = NUMBERS.iter().position(|k| *k == key) else { continue };
                    if !pressed {
                        self.case_up(By::Key(i as u8));
                    } else if keys && !modifiers.any() && i < self.desk.case.len() && !ui_open(ctx) {
                        self.hold_slot(By::Key(i as u8), Picked::Slot(i));
                    }
                }
                egui::Event::WindowFocused(false) => self.let_go_of_case(),
                _ => {}
            }
        }
    }

    fn case_down(&mut self, ctx: &egui::Context, by: By, p: Pos2) {
        if self.on_card(p) {
            return;
        }
        // A press anywhere else closes the card, and does what it does.
        let hit = self.case_at(ctx, p);
        self.case.just_closed = self.case.card.take();
        if hit.is_some() {
            self.close_menus();
        }
        match hit {
            Some(Some(slot)) => self.hold_slot(by, slot),
            Some(None) if self.case.just_closed != Some(Card::More) => self.open_card(Card::More),
            _ => {}
        }
    }

    pub(super) fn open_card(&mut self, card: Card) {
        self.case.card = Some(card);
        self.case.card_rect = None;
        self.case.palette = false;
    }

    fn hold_slot(&mut self, by: By, slot: Picked) {
        if let Some(p) = self.hold.down(by, slot, self.next_pick.unwrap_or(self.desk.picked)) {
            if self.is_drawing() {
                self.next_pick = Some(p);
            } else {
                self.pick(p);
            }
        }
    }

    fn case_up(&mut self, by: By) {
        match self.hold.up(by) {
            Up::Nothing | Up::Stay => {}
            Up::OpenCard => {
                if let Picked::Slot(i) = self.desk.picked {
                    if self.case.just_closed != Some(Card::Slot(i)) {
                        self.open_card(Card::Slot(i));
                    }
                }
            }
            Up::Back(p) => self.go_back_to_pick(p),
        }
    }

    pub(super) fn let_go_of_case(&mut self) {
        if let Some(p) = self.hold.cancel() {
            self.go_back_to_pick(p);
        }
    }

    /// Back to what was picked before the hold: what was selected while holding stays selected.
    fn go_back_to_pick(&mut self, p: Picked) {
        self.next_pick = Some(p);
        self.pick_waiting();
    }

    /// The pen is down: a stroke keeps the tool it began with.
    fn is_drawing(&self) -> bool {
        self.active.is_some() || self.button_eraser.is_some()
    }

    /// Picks what was waiting for the stroke to end.
    pub(super) fn pick_waiting(&mut self) {
        if self.is_drawing() {
            return;
        }
        if let Some(p) = self.next_pick.take() {
            let tool = self.tool_of(p);
            self.load_slot(p);
            self.tool = tool;
        }
    }

    // ------------------------------------------------------------------ on the screen

    /// The case, down the edge by the free hand.
    pub(super) fn case_panel(&mut self, ui: &mut Ui) {
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let area = ui.max_rect();
        let mirrored = self.desk.left_handed;
        let edge = if mirrored { area.left() } else { area.right() };
        ui.painter().line_segment([pos2(edge, area.top()), pos2(edge, area.bottom())], egui::Stroke::new(1.0, t.line));
        let row = |i: usize| Rect::from_min_size(area.min + vec2(0.0, i as f32 * SLOT_H), vec2(area.width(), SLOT_H));
        let fit = slots_that_fit(area.height(), self.desk.case.len());
        self.case.slots.clear();
        for (i, s) in self.desk.case.iter().take(fit).enumerate() {
            let r = row(i);
            draw_slot(ui.painter(), r, s, self.desk.picked == Picked::Slot(i), mirrored, dark);
            ui.interact(r, ui.scope_id().with(("slot", i)), Sense::hover()).on_hover_text(format!("{} ({})", slot_name(s), i + 1));
            self.case.slots.push((Picked::Slot(i), r));
        }
        let r = row(fit);
        self.case.more = Some(r);
        // What's in use but has no slot in sight is drawn here.
        let x = |d: f32| if mirrored { r.right() - d } else { r.left() + d };
        match self.desk.picked {
            Picked::Slot(i) if i >= fit && i < self.desk.case.len() => draw_slot(ui.painter(), r, &self.desk.case[i], true, mirrored, dark),
            Picked::More(m) => {
                let tab = Rect::from_two_pos(pos2(x(-2.0), r.top() + 4.0), pos2(x(slot_len(r.width(), true)), r.bottom() - 4.0));
                ui.painter().rect(tab, 0.0, t.sheet, egui::Stroke::new(if crate::ink::eink() { 2.0 } else { 1.0 }, t.line), egui::StrokeKind::Inside);
                self.draw_more(ui.painter(), Rect::from_center_size(pos2(x(r.width() / 2.0), r.center().y), vec2(24.0, 24.0)), m);
            }
            _ => draw_icon(ui.painter(), Rect::from_center_size(pos2(x(slot_len(r.width(), false) / 2.0), r.center().y), vec2(24.0, 24.0)), Icon::Dots, t.on_desk),
        }
        ui.interact(r, ui.scope_id().with("more"), Sense::hover()).on_hover_text("Hand, text, ruler, laser");
    }

    fn draw_more(&self, p: &Painter, r: Rect, m: More) {
        let icon = match m {
            More::Hand => Icon::Hand,
            More::Text => Icon::Text,
            More::Ruler => Icon::Ruler,
            More::Laser if self.laser_mode == LaserMode::Dot => Icon::LaserDot,
            More::Laser => Icon::LaserTrail,
        };
        draw_icon(p, r, icon, Theme::of(self.lib.dark_mode).fg);
    }

    /// The card that is open beside its slot, inside the window.
    pub(super) fn case_card(&mut self, ctx: &egui::Context) {
        let Some(card) = self.case.card else { return };
        let slot = match card {
            Card::Slot(i) => self.case.slots.get(i).map(|(_, r)| *r),
            Card::More | Card::Page(_) => None,
        };
        let Some(r) = slot.or(self.case.more) else { return };
        let now = self.last_frame_t;
        let t = Theme::of(self.lib.dark_mode);
        let (pivot, at) = if self.desk.left_handed { (Align2::RIGHT_TOP, r.left_top() + vec2(-4.0, 2.0)) } else { (Align2::LEFT_TOP, r.right_top() + vec2(4.0, 2.0)) };
        let (pivot, at) = self.strip.menu_at.filter(|_| matches!(card, Card::Page(_))).unwrap_or((pivot, at));
        let shown = egui::Area::new(egui::Id::unique(("case-card", std::mem::discriminant(&card))))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(at)
            .constrain_to(ctx.content_rect().shrink(6.0))
            .show(ctx, |ui| {
                egui::Frame::new().fill(t.sheet).stroke(egui::Stroke::new(1.0, t.line)).inner_margin(egui::Margin::same(12)).show(ui, |ui| match card {
                    Card::Slot(i) => self.slot_card(ui, i),
                    Card::More => self.more_card(ui),
                    Card::Page(page) => self.page_menu(ui, page, now),
                });
            });
        if self.case.card == Some(card) {
            self.case.card_rect = Some(shown.response.rect);
        }
    }

    /// The settings of the slot in use.
    fn slot_card(&mut self, ui: &mut Ui, i: usize) {
        let t = Theme::of(self.lib.dark_mode);
        let Some(slot) = self.desk.case.get(i).copied() else {
            self.case.card = None;
            return;
        };
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(section(slot_name(&slot), t.dim));
        match slot {
            Slot::Pen { .. } => {
                ui.horizontal(|ui| {
                    let ink = display_color(self.pen_color, self.lib.dark_mode);
                    for (b, name) in [(Brush::Felt, "Felt"), (Brush::Fountain, "Fountain"), (Brush::Brush, "Brush")] {
                        if icon_button(ui, self.pen_brush == b, name, t.fg, |p, r, _| draw_brush_sample(p, r, b, ink)).clicked() {
                            self.pen_brush = b;
                        }
                    }
                });
                ui.horizontal(|ui| thickness_row(ui, &mut self.pen_step));
                color_choice(ui, &mut self.pen_color, false, &mut self.case.palette, &mut self.lib.recent_colors);
            }
            Slot::Highlighter { .. } => {
                ui.horizontal(|ui| thickness_row(ui, &mut self.hl_step));
                color_choice(ui, &mut self.hl_color, true, &mut self.case.palette, &mut self.lib.recent_colors);
            }
            Slot::Eraser { .. } => {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.eraser_mode, EraserMode::Stroke, "Whole strokes");
                    ui.selectable_value(&mut self.eraser_mode, EraserMode::Precise, "Precise");
                });
                ui.horizontal(|ui| thickness_row(ui, &mut self.eraser_step));
            }
            Slot::Lasso { .. } => {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.lasso_mode, LassoMode::Freehand, "Freehand");
                    ui.selectable_value(&mut self.lasso_mode, LassoMode::Rectangle, "Rectangle");
                });
            }
        }
        self.keep_slot();
    }

    /// Behind `···`: the slots that don't fit, the other tools, arranging the case.
    fn more_card(&mut self, ui: &mut Ui) {
        let t = Theme::of(self.lib.dark_mode);
        let dark = self.lib.dark_mode;
        ui.set_width(230.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut pick = None;
        let hidden = self.case.slots.len();
        for i in hidden..self.desk.case.len() {
            let s = self.desk.case[i];
            if self.more_row(ui, &slot_name(&s), self.desk.picked == Picked::Slot(i), |_, p, r| draw_slot(p, r, &s, false, false, dark)) {
                pick = Some(Picked::Slot(i));
            }
        }
        let laser = |app: &Self, mode| app.desk.picked == Picked::More(More::Laser) && app.laser_mode == mode;
        let rows = [
            (More::Hand, "Hand", self.desk.picked == Picked::More(More::Hand), None, Icon::Hand),
            (More::Text, "Text", self.desk.picked == Picked::More(More::Text), None, Icon::Text),
            (More::Ruler, "Ruler", self.desk.picked == Picked::More(More::Ruler), None, Icon::Ruler),
            (More::Laser, "Laser, a dot", laser(self, LaserMode::Dot), Some(LaserMode::Dot), Icon::LaserDot),
            (More::Laser, "Laser, a trail", laser(self, LaserMode::Trail), Some(LaserMode::Trail), Icon::LaserTrail),
        ];
        for (m, name, on, mode, icon) in rows {
            if self.more_row(ui, name, on, |_, p, r| draw_icon(p, Rect::from_center_size(r.center(), vec2(22.0, 22.0)), icon, t.fg)) {
                pick = Some(Picked::More(m));
                self.laser_mode = mode.unwrap_or(self.laser_mode);
            }
        }
        ui.add_space(4.0);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, t.line));
        ui.add_space(6.0);
        if ui.button("Arrange the pen case\u{2026}").clicked() {
            self.case.card = None;
            self.case.arranging = true;
        }
        if let Some(p) = pick {
            self.case.card = None;
            self.pick(p);
        }
    }

    fn more_row(&self, ui: &mut Ui, name: &str, on: bool, draw: impl FnOnce(&Self, &Painter, Rect)) -> bool {
        let t = Theme::of(self.lib.dark_mode);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        if on {
            paint_picked(ui.painter(), r, &t);
        } else if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(r, 0.0, t.hover);
        }
        draw(self, &ui.painter_at(r), Rect::from_min_size(r.min, vec2(CASE_W - 16.0, r.height())));
        ui.painter().text(pos2(r.left() + CASE_W - 8.0, r.center().y), Align2::LEFT_CENTER, name, ui_font(15.0), if on { t.accent_text } else { t.fg });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        resp.clicked()
    }

    /// "Arrange the pen case": add, remove and move what's in it.
    pub(super) fn arrange_window(&mut self, ctx: &egui::Context) {
        if !self.case.arranging {
            return;
        }
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let mut done = false;
        let mut moved = None;
        let mut removed = None;
        let shown = modal(ctx, "arrange-case").show(ctx, |ui| {
            ui.set_width(400.0f32.min(ctx.content_rect().width() - 60.0));
            ui.label(egui::RichText::new("Pen case").size(21.0).bold());
            ui.add_space(8.0);
            let n = self.desk.case.len();
            let top = ui.cursor().top();
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).max(SLOT_H * 2.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for i in 0..n {
                    let s = self.desk.case[i];
                    ui.horizontal(|ui| {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 3.0 * 44.0, SLOT_H), Sense::drag());
                        if self.case.dragged == Some(i) {
                            paint_picked(ui.painter(), r, &t);
                        }
                        draw_slot(&ui.painter_at(r), Rect::from_min_size(r.min, vec2(CASE_W, SLOT_H)), &s, false, false, dark);
                        ui.painter_at(r).text(pos2(r.left() + CASE_W, r.center().y), Align2::LEFT_CENTER, slot_name(&s), ui_font(15.0), t.fg);
                        if resp.drag_started() {
                            self.case.dragged = Some(i);
                        }
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let mut button = |icon, tip: &str, on: bool| ui.add_enabled_ui(on, |ui| icon_button(ui, false, tip, if on { t.fg } else { t.dim.gamma_multiply(0.4) }, |p, r, c| draw_icon(p, r, icon, c)).clicked()).inner;
                        if button(Icon::Up, "Move up", i > 0) {
                            moved = Some((i, i - 1));
                        }
                        if button(Icon::Down, "Move down", i + 1 < n) {
                            moved = Some((i, i + 1));
                        }
                        if button(Icon::Close, "Take out", self.desk.can_remove(i)) {
                            removed = Some(i);
                        }
                    });
                }
                // Dragging: the slot goes where the pointer is.
                if let Some(from) = self.case.dragged {
                    let (down, at) = ui.input(|i| (i.pointer.any_down(), i.pointer.interact_pos()));
                    let first = ui.min_rect().top().min(top);
                    match at.filter(|_| down) {
                        Some(p) => {
                            let to = (((p.y - first) / SLOT_H).floor().max(0.0) as usize).min(n - 1);
                            if to != from {
                                moved = Some((from, to));
                                self.case.dragged = Some(to);
                            }
                        }
                        None => self.case.dragged = None,
                    }
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let room = n < MAX_SLOTS;
                if ui.add_enabled(room, egui::Button::new("Add a pen")).clicked() {
                    self.add_to_case(Slot::Pen { brush: Brush::Felt, color: PEN_COLORS[4], step: DEFAULT_THICKNESS_STEP });
                }
                if ui.add_enabled(room, egui::Button::new("Add a highlighter")).clicked() {
                    self.add_to_case(Slot::Highlighter { color: HIGHLIGHTER_COLORS[1], step: DEFAULT_THICKNESS_STEP });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| done = primary_button(ui, "Done").clicked());
            });
        });
        if let Some((from, to)) = moved {
            let new = self.desk.move_slot(from, to);
            self.last_pen = new.get(self.last_pen).copied().unwrap_or(0);
        }
        if let Some(i) = removed.filter(|i| self.desk.remove_slot(*i)) {
            self.last_pen -= (self.last_pen > i) as usize;
            // What is picked now may be another pen.
            self.switch_to_picked();
        }
        if done || shown.should_close() {
            self.case.arranging = false;
            self.case.dragged = None;
        }
    }

    fn add_to_case(&mut self, s: Slot) {
        if let Some(at) = self.desk.add_slot(s) {
            self.last_pen += (self.last_pen >= at) as usize;
        }
    }

    fn switch_to_picked(&mut self) {
        let p = self.desk.picked;
        self.load_slot(p);
        self.tool = self.tool_of(p);
    }
}

// ---------------------------------------------------------------------- names and drawing

/// The nearest of the usual colours, by name.
fn color_name(c: [u8; 4]) -> &'static str {
    let far = |o: &[u8; 4]| (0..3).map(|k| (o[k] as i32 - c[k] as i32).pow(2)).sum::<i32>();
    let i = (0..PEN_COLORS.len()).min_by_key(|i| far(&PEN_COLORS[*i])).unwrap_or(0);
    PEN_COLOR_NAMES[i]
}

/// The same in three letters, written on the pens on e-ink.
fn short_name(c: [u8; 4]) -> String {
    match color_name(c) {
        "Ink" => "BLK".into(),
        "Graphite" => "GRY".into(),
        "Green" => "GRN".into(),
        "Pink" => "PNK".into(),
        n => n[..3].to_uppercase(),
    }
}

pub(super) fn slot_name(s: &Slot) -> String {
    match s {
        Slot::Pen { brush, color, .. } => {
            let kind = match brush {
                Brush::Fountain => "Fountain pen",
                Brush::Brush => "Brush pen",
                _ => "Felt pen",
            };
            let color = color_name(*color);
            format!("{kind}, {}", if color == "Ink" { "black".to_owned() } else { color.to_lowercase() })
        }
        Slot::Highlighter { .. } => "Highlighter".into(),
        Slot::Eraser { .. } => "Eraser".into(),
        Slot::Lasso { .. } => "Lasso".into(),
    }
}

/// Something of the case lying in its slot, its tip towards the page (`mirrored`: to the left).
pub(super) fn draw_slot(p: &Painter, r: Rect, s: &Slot, picked: bool, mirrored: bool, dark: bool) {
    let t = Theme::of(dark);
    let eink = crate::ink::eink();
    let len = slot_len(r.width(), picked);
    let edge = egui::Stroke::new(if eink && picked { 2.5 } else if eink { 1.5 } else { 1.0 }, if dark && !eink { t.on_desk } else { t.line });
    let at = |d: f32, y: f32| pos2(if mirrored { r.right() - d } else { r.left() + d }, r.center().y + y);
    // A piece from `a` to `b`, `ha` half as high at `a` and `hb` at `b`.
    let piece = |a: f32, b: f32, ha: f32, hb: f32, fill: Color32| {
        p.add(Shape::convex_polygon(vec![at(a, -ha), at(b, -hb), at(b, hb), at(a, ha)], fill, edge));
    };
    let solid = |c: [u8; 4]| if eink { t.sheet } else { display_color([c[0], c[1], c[2], 0xFF], dark) };
    // A white label around the barrel: how thick it writes, or on e-ink its colour in words.
    let label = |color: [u8; 4], step: usize| {
        let (a, b) = (len - 44.0, len - 20.0);
        if eink {
            p.text(at((a + b) / 2.0 - 2.0, 0.0), Align2::CENTER_CENTER, short_name(color), ui_bold(10.5), t.fg);
        } else {
            piece(a, b, 10.0, 10.0, t.sheet);
            p.line_segment([at(a + 4.0, 0.0), at(b - 4.0, 0.0)], egui::Stroke::new((pen_width(step) * 1.3).clamp(1.0, 9.0), solid(color)));
        }
    };
    match *s {
        Slot::Pen { brush, color, step } => {
            let ink = solid(color);
            piece(-2.0, len - 16.0, 10.0, 10.0, ink);
            label(color, step);
            match brush {
                Brush::Fountain => {
                    piece(len - 16.0, len, 6.5, 0.6, t.sheet);
                    p.line_segment([at(len - 9.0, 0.0), at(len - 1.0, 0.0)], edge);
                }
                Brush::Brush => {
                    piece(len - 16.0, len - 11.0, 7.0, 6.0, t.sheet);
                    piece(len - 11.0, len, 5.5, 0.4, ink);
                }
                _ => {
                    piece(len - 16.0, len - 6.0, 7.0, 3.5, t.sheet);
                    piece(len - 6.0, len, 2.2, 1.6, ink);
                }
            }
        }
        Slot::Highlighter { color, step } => {
            let ink = solid(color);
            piece(-2.0, len - 16.0, 12.0, 12.0, ink);
            if eink {
                p.text(at(len - 34.0, 0.0), Align2::CENTER_CENTER, "HI", ui_bold(10.5), t.fg);
            } else {
                label(color, step);
            }
            piece(len - 16.0, len - 9.0, 9.0, 7.0, t.sheet);
            p.add(Shape::convex_polygon(vec![at(len - 9.0, -5.5), at(len - 4.0, -5.5), at(len, 5.5), at(len - 9.0, 5.5)], ink, edge));
        }
        Slot::Eraser { precise, .. } => {
            piece(-2.0, len - 18.0, 12.0, 12.0, if eink { t.sheet } else { accent() });
            piece(len - 30.0, len - 26.0, 12.0, 12.0, t.sheet);
            let rubber = if eink { t.sheet } else { hex(0xF2A79B) };
            piece(len - 18.0, len, 11.0, if precise { 4.0 } else { 11.0 }, rubber);
        }
        Slot::Lasso { rect } => {
            let rope = egui::Stroke::new(2.2, t.on_desk);
            let (c, rx, ry) = (len - 18.0, 17.0, 12.0);
            let ring: Vec<Pos2> = if rect {
                [(-rx, -ry), (rx, -ry), (rx, ry), (-rx, ry), (-rx, -ry)].iter().map(|(x, y)| at(c + x, *y)).collect()
            } else {
                (0..=32).map(|i| i as f32 / 32.0 * std::f32::consts::TAU).map(|a| at(c - rx * a.cos(), ry * a.sin())).collect()
            };
            p.extend(Shape::dashed_line(&ring, rope, 5.0, 3.5));
            p.line_segment([at(-2.0, 0.0), at(c - rx, 0.0)], egui::Stroke::new(3.0, t.on_desk));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_gets_a_thinner_case() {
        assert_eq!((slot_len(CASE_W, false), slot_len(CASE_W, true)), (54.0, 70.0));
        assert_eq!((slot_len(NARROW_CASE_W, false), slot_len(NARROW_CASE_W, true)), (44.0, 56.0));
    }

    #[test]
    fn the_last_slots_give_way_first() {
        assert_eq!(slots_that_fit(754.0, 6), 6);
        assert_eq!(slots_that_fit(240.0, 6), 4);
        assert_eq!(slots_that_fit(7.0 * SLOT_H, 6), 6);
        assert_eq!(slots_that_fit(20.0, 6), 0);
    }

    /// On e-ink a pen's colour is a word: the nearest of the usual ones.
    #[test]
    fn a_colour_has_a_name() {
        assert_eq!(color_name(PEN_COLORS[2]), "Blue");
        assert_eq!(color_name([0xC0, 0x30, 0x30, 0x80]), "Red");
        assert_eq!(short_name(PEN_COLORS[0]), "BLK");
        let short: HashSet<_> = PEN_COLORS.iter().map(|c| short_name(*c)).collect();
        assert_eq!(short.len(), PEN_COLORS.len());
    }
}
