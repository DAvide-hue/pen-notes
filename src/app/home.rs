//! The Settings window.

use super::*;

impl PenNotesApp {
    /// Show the app in light or dark, or for e-ink, everywhere at once.
    pub(super) fn apply_look(&self, ctx: &egui::Context) {
        setup_style(ctx, self.lib.dark_mode);
    }

    /// Opens a web page, or says that it couldn't.
    fn open_page(&mut self, url: &str, now: f64) {
        if !crate::pdf::open_link(url) {
            self.show_toast_for(format!("The browser didn't open: go to {url}"), now, 6.0);
        }
    }

    /// Settings for the whole app (every notebook): from the shelf, or from the menu of a
    /// notebook's tab.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let now = ctx.input(|i| i.time);
        let dim = dim_color(self.lib.dark_mode);
        let mut keep = true;
        let modal = modal(ctx, "settings").show(ctx, |ui| {
            ui.set_width(fit(ui.ctx(), 340.0));
            ui.heading("Settings");
            let max_h = (ctx.content_rect().height() - 160.0).max(160.0);
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                let head = |ui: &mut Ui, text: &str| {
                    ui.add_space(8.0);
                    ui.label(section(text, dim));
                };
                head(ui, "Look");
                let mut dark = self.lib.dark_mode;
                if tick(ui, &mut dark, "Dark mode").changed() {
                    self.lib.dark_mode = dark;
                    self.apply_look(ui.ctx());
                    self.eink_refresh(now);
                    self.touch_local(now);
                }
                let mut eink = self.lib.eink;
                if tick(ui, &mut eink, "E-ink screen").on_hover_text("No animations, crisp ink, and the screen redrawn only when something changes").changed() {
                    self.lib.eink = eink;
                    self.lib.eink_auto_done = true;
                    crate::ink::set_eink(eink);
                    self.apply_look(ui.ctx());
                    self.touch_local(now);
                }
                #[cfg(target_os = "android")]
                if self.lib.eink {
                    if crate::android_eink::can_refresh_area()
                        && tick(ui, &mut self.lib.eink_cleanup, "Clean up ink after writing")
                            .on_hover_text("A moment after the pen lifts, the part just written on is redrawn cleanly (it flashes once): no ragged lines or shadows")
                            .changed()
                    {
                        self.touch_local(now);
                    }
                    ui.small("On a Boox, choose Fast or Ultrafast for Pen Notes\nin the E-Ink Center: the pen keeps up better, and\nthe ink is cleaned up once you lift it.");
                }
                head(ui, "Writing hand");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.desk.left_handed, false, "Right");
                    ui.selectable_value(&mut self.desk.left_handed, true, "Left");
                });
                head(ui, "Pen");
                tick(ui, &mut self.desk.pressure, "Pressure sensitivity");
                if tick(ui, &mut self.lib.scribble_erase, "Scribble to erase").on_hover_text("Scratch back and forth over writing to erase it").changed() {
                    self.touch_local(now);
                }
                #[cfg(target_os = "android")]
                {
                    let mut pen_only = self.lib.pen_only;
                    if tick(ui, &mut pen_only, "Pen only").changed() {
                        self.lib.pen_only = pen_only;
                        self.lib.pen_auto_done = true;
                        self.active = None;
                        self.pen_touch = None;
                        self.fingers.clear();
                        self.resting.clear();
                        self.touch_local(now);
                    }
                    ui.small(if self.lib.pen_only {
                        "The pen writes; fingers scroll, zoom and tap buttons.\nA hand resting on the screen does nothing."
                    } else {
                        "Fingers write too."
                    });
                }
                head(ui, "Pages");
                tick(ui, &mut self.desk.margin, "Red margin on ruled pages");
                if tick(ui, &mut self.lib.tidy_on_turn, "Tidy pages when turning").on_hover_text("A page you wrote on is tidied when you go to another page").changed() {
                    self.touch_local(now);
                }
                head(ui, "New versions");
                if tick(ui, &mut self.desk.check_updates, "Tell me when there's a new version").changed() {
                    // Switched on again: look at once.
                    self.desk.updates_checked = 0;
                }
                ui.small("Asks GitHub once a day. Nothing about you\nor your notes is sent.");
                if let Some(version) = self.new_version().map(str::to_owned) {
                    if ui.button(format!("Get Pen Notes {version}")).clicked() {
                        self.open_page(crate::updates::PAGE, now);
                    }
                }
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if self.sync.is_some() && ui.button("Google Drive sync\u{2026}").clicked() {
                        keep = false;
                        self.open_sync();
                    }
                    if ui.button("Tour of the app").clicked() {
                        keep = false;
                        self.open_guide(now);
                    }
                    if ui.button("Tell me what you think\u{2026}").on_hover_text("Opens a page on GitHub, where everyone can read what you write").clicked() {
                        self.open_page(&crate::updates::feedback_page(), now);
                    }
                });
                ui.small(format!("Pen Notes {}", crate::updates::THIS));
            });
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                if primary_button(ui, "Done").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        self.settings_open = keep;
    }
}
