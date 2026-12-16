//! "Import notes": choosing files or folders from other apps, the progress while they are read, and
//! the report at the end (what became what, what was left out and how to export it instead).

use super::*;
use crate::import::{self, FileKind, LogLine};

/// The window for choosing what to import.
#[cfg_attr(file_dialogs, allow(dead_code))]
pub(super) struct ImportDialog {
    /// Files found on the device, newest first (where there's no "Open" window).
    files: Vec<(PathBuf, std::time::SystemTime)>,
    chosen: std::collections::HashSet<PathBuf>,
    has_access: bool,
    checked_at: f64,
    settings_failed: bool,
}

/// An import being read in the background.
pub(super) struct ImportRun {
    job: import::Job,
    /// The library folder it goes into.
    folder: Option<String>,
    /// Folders made for it, by their path of names.
    folders: HashMap<Vec<String>, String>,
    notebooks: Vec<String>,
    pages: usize,
    log: Vec<LogLine>,
}

pub(super) struct ImportReport {
    notebooks: Vec<String>,
    pages: usize,
    /// The folder made for the import, if everything went in one.
    folder: Option<String>,
    log: Vec<LogLine>,
    stopped: bool,
}

/// How to get notes out of other apps, in their own words where it matters.
const GUIDES: [(&str, &str); 13] = [
    ("GoodNotes", "Open the notebook and choose Share \u{203a} Export \u{203a} PDF, then save it to Files or your computer. Import the PDFs here: you can choose many at once, and every page can be written on."),
    ("Notability", "Choose Share \u{203a} Export \u{203a} PDF for the notes you want. If several notes come out as one ZIP file, import the ZIP as it is."),
    ("Microsoft OneNote", "On Windows: File \u{203a} Export, choose the page, section or notebook and PDF (or Word, to keep the typed text). On a Mac or iPad, print the pages and save them as PDF."),
    ("Apple Notes", "On a Mac: open the note, then File \u{203a} Export as PDF. On iPhone or iPad: Share \u{203a} Print, then use the share button of the print preview to save the PDF to Files."),
    ("Samsung Notes", "Open the note, tap More \u{203a} Save as file \u{203a} PDF file, and keep it in Download or Documents. Then import it from the list here."),
    ("Evernote", "In the Evernote desktop app, export a notebook or the notes you select as ENEX (.enex). Import the .enex file: each note becomes a notebook, with its pictures and PDFs."),
    ("Google Keep", "Go to takeout.google.com, choose only Keep and create the export. Import the ZIP you download as it is: notes are grouped by label, checklists stay checklists, pictures come along."),
    ("Notion", "Use Export (for a page) or Settings \u{203a} Export all workspace content, with the format Markdown & CSV. Import the ZIP as it is."),
    ("Obsidian, Bear, Simplenote, Joplin", "These keep notes as Markdown or text: import your vault or export folder directly, or the ZIP their export makes."),
    ("Xournal++ and Rnote", "Xournal++ files (.xopp) open directly and every stroke stays editable; keep the PDF they annotate next to them. In Rnote, export the document as Xournal++ (.xopp), or as PDF."),
    ("MyScript Notes (Nebo)", "Open the note, tap the three dots at the top right \u{203a} Export \u{203a} Format. For a notebook or a board choose SVG (the ink stays sharp, and lines drawn as lines can be edited) or PDF (every page exactly as it looks); for a document, Word keeps the typed text editable. To export a few pages, tap the three dots on a page thumbnail \u{203a} Manage pages. Import the file, or all the files at once. The .nebo format itself isn't published by MyScript, so Pen Notes can't open it."),
    ("Noteshelf, Flexcil, CollaNote, Zoom Notes", "Export the notebooks as PDF from the app's share or export menu, then import the PDFs."),
    ("reMarkable, Kindle Scribe, Boox, Supernote", "Export the notebooks as PDF (from the tablet's share or export menu, or its desktop app), then import the PDFs."),
];

/// What Pen Notes reads, for the window.
const FORMATS: [(&str, &str); 7] = [
    ("PDF", "every page becomes a page you can write on"),
    ("Excel, OpenDocument and CSV spreadsheets", "every sheet becomes a table on its pages, to write on"),
    ("Pictures", "PNG and JPEG scans or photos of pages; a long one is cut into pages"),
    ("SVG drawings", "from MyScript Notes (Nebo), reMarkable, Inkscape and others; lines become ink you can edit"),
    ("Xournal++, InkML", "handwriting stays handwriting, every stroke editable"),
    ("Evernote, Google Keep, Word, OpenDocument, Markdown, text, HTML", "typed text, with headings and checklists"),
    ("Folders and ZIP files", "of any of these; folders are kept"),
];

#[cfg_attr(file_dialogs, allow(dead_code))]
fn tag(kind: FileKind) -> (&'static str, Color32) {
    match kind {
        FileKind::Pdf => ("PDF", Color32::from_rgb(0xD6, 0x45, 0x3D)),
        FileKind::Picture => ("IMG", Color32::from_rgb(0x2E, 0x9E, 0x4F)),
        FileKind::Svg => ("SVG", Color32::from_rgb(0xC2, 0x4F, 0x74)),
        FileKind::Xournal | FileKind::InkMl => ("INK", Color32::from_rgb(0x5B, 0x5B, 0xD6)),
        FileKind::Evernote => ("ENEX", Color32::from_rgb(0x1F, 0x8A, 0x4C)),
        FileKind::Zip => ("ZIP", Color32::from_rgb(0xB0, 0x7A, 0x2E)),
        FileKind::Word | FileKind::OpenDocument => ("DOC", Color32::from_rgb(0x24, 0x7F, 0xAE)),
        FileKind::Spreadsheet => ("XLS", Color32::from_rgb(0x1D, 0x7A, 0x46)),
        _ => ("TXT", Color32::from_rgb(0x6E, 0x6E, 0x76)),
    }
}

impl PenNotesApp {
    pub(super) fn open_import_dialog(&mut self) {
        self.import_dialog = Some(ImportDialog { files: Vec::new(), chosen: Default::default(), has_access: false, checked_at: -100.0, settings_failed: false });
    }

    /// Starts reading `paths` (files, folders, ZIPs) into the folder shown in the library.
    pub(super) fn start_import(&mut self, paths: Vec<PathBuf>, folder: Option<String>, now: f64) {
        if paths.is_empty() {
            return;
        }
        if self.import_run.is_some() {
            self.show_toast("An import is already running. Wait for it to finish.", now);
            return;
        }
        let dir = self.store.as_ref().map(|s| s.dir.join("pictures"));
        self.import_run = Some(ImportRun { job: import::Job::start(paths, dir), folder, folders: HashMap::new(), notebooks: Vec::new(), pages: 0, log: Vec::new() });
    }

    /// The folder for an imported notebook (made on the way, or one already there with that name).
    fn import_folder(&mut self, run: &mut ImportRun, path: &[String]) -> Option<String> {
        let mut parent = run.folder.clone();
        for i in 0..path.len() {
            let key = path[..=i].to_vec();
            if let Some(id) = run.folders.get(&key) {
                parent = Some(id.clone());
                continue;
            }
            let name = &path[i];
            let id = match self.lib.folders.iter().find(|f| f.parent == parent && f.name == *name) {
                Some(f) => f.id.clone(),
                None => {
                    let f = Folder { id: new_id(), name: name.clone(), parent: parent.clone(), modified: now_ms() };
                    let id = f.id.clone();
                    self.lib.folders.push(f);
                    id
                }
            };
            run.folders.insert(key, id.clone());
            parent = Some(id);
        }
        parent
    }

    /// Puts the notebooks that are ready into the library; shows the report at the end.
    pub(super) fn poll_import(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut run) = self.import_run.take() else { return };
        let (ready, log, finished) = match run.job.progress.lock() {
            Ok(mut g) => (std::mem::take(&mut g.ready), std::mem::take(&mut g.log), g.finished),
            Err(_) => (Vec::new(), Vec::new(), true),
        };
        run.log.extend(log);
        if !ready.is_empty() {
            for new in ready {
                let folder = self.import_folder(&mut run, &new.folders);
                for (id, png) in new.pictures {
                    if let Some(store) = &self.store {
                        store.save_picture(&id, &png);
                    } else if let Some(img) = decode_png(&png) {
                        self.pictures_mem.insert(id, img);
                    }
                }
                let mut nb = Notebook::new(&new.name);
                nb.folder = folder;
                nb.pattern = new.pattern;
                if !new.pages.is_empty() {
                    nb.pages = new.pages;
                }
                run.pages += nb.pages.len();
                run.notebooks.push(nb.id.clone());
                self.lib.notebooks.push(nb);
            }
            self.touch_local(now);
            self.sync_dirty = true;
        }
        if finished {
            let stopped = run.job.progress.lock().map(|g| g.done < g.total).unwrap_or(false);
            // The one top folder everything went in, to show it.
            let tops: std::collections::HashSet<&String> = run.folders.iter().filter(|(k, _)| k.len() == 1).map(|(_, v)| v).collect();
            let folder = if tops.len() == 1 && run.notebooks.iter().all(|id| self.lib.notebooks.iter().any(|n| &n.id == id && n.folder.is_some())) { tops.into_iter().next().cloned() } else { None };
            self.import_report = Some(ImportReport { notebooks: run.notebooks, pages: run.pages, folder, log: run.log, stopped });
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        self.import_run = Some(run);
    }

    /// A bar at the bottom of the window while an import runs, with a Stop button.
    pub(super) fn paint_import_progress(&mut self, ctx: &egui::Context) {
        let Some(run) = &self.import_run else { return };
        let (current, done, total, pages) = run.job.progress.lock().map(|g| (g.current.clone(), g.done, g.total, g.pages)).unwrap_or_default();
        let made = run.notebooks.len();
        let mut stop = false;
        egui::Area::new(egui::Id::new("import-progress"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, if self.pdf_job.is_some() { -96.0 } else { -24.0 }))
            .show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_rgb(0x2A, 0x2A, 0x33)).corner_radius(16).inner_margin(egui::Margin::symmetric(18, 10)).show(ui, |ui| {
                    ui.set_width(340.0_f32.min(ctx.content_rect().width() - 60.0));
                    ui.horizontal(|ui| {
                        let what = if total == 0 {
                            "Looking at the files\u{2026}".to_owned()
                        } else {
                            let mut s = format!("Importing {} of {}", (done + 1).min(total), total);
                            if let Some((d, t)) = pages {
                                s.push_str(&format!("  \u{b7}  page {d} of {t}"));
                            }
                            s
                        };
                        ui.label(egui::RichText::new(what).color(Color32::WHITE).size(14.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(egui::RichText::new("Stop").color(Color32::WHITE)).fill(Color32::from_white_alpha(30))).clicked() {
                                stop = true;
                            }
                        });
                    });
                    let sub = if made > 0 { format!("{current}  \u{b7}  {made} notebook{} so far", if made == 1 { "" } else { "s" }) } else { current };
                    ui.add(egui::Label::new(egui::RichText::new(sub).color(Color32::from_white_alpha(170)).size(12.0)).truncate());
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, Color32::from_white_alpha(40));
                    let mut f = if total == 0 { 0.03 } else { done as f32 / total as f32 };
                    if let Some((d, t)) = pages.filter(|(_, t)| *t > 0) {
                        f += d as f32 / t as f32 / total.max(1) as f32;
                    }
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f.clamp(0.03, 1.0), r.height())), 2.0, ACCENT);
                });
            });
        if stop {
            run.job.stop();
        }
    }

    pub(super) fn import_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.import_dialog.take() else { return };
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        // Where there's no "Open" window: look for files every couple of seconds (the person may
        // have just allowed access, or saved a file).
        #[cfg(not(file_dialogs))]
        if now - d.checked_at > 2.0 {
            d.checked_at = now;
            #[cfg(target_os = "android")]
            {
                d.has_access = crate::android_files::has_access();
                if d.has_access {
                    d.files = import::find_importable(&crate::android_files::pdf_folders());
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                d.has_access = true;
                let roots: Vec<PathBuf> = [dirs::download_dir(), dirs::document_dir(), dirs::desktop_dir()].into_iter().flatten().collect();
                d.files = import::find_importable(&roots);
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        let folder = self.folder_view.clone();
        let mut keep = true;
        let mut start: Vec<PathBuf> = Vec::new();
        #[allow(unused_mut)]
        let mut settings_failed = false;
        let width = (ctx.content_rect().width() - 48.0).clamp(300.0, 640.0);
        let modal = egui::Modal::new(egui::Id::new("import-notes")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading("Import notes");
            ui.add_space(2.0);
            ui.label(egui::RichText::new("Bring your notes over from other apps. Files are read on this device: nothing is uploaded, no account is needed, nothing to pay.").color(t.dim));
            ui.add_space(10.0);

            #[cfg(file_dialogs)]
            {
                let _ = (&mut d.files, &mut d.chosen, d.has_access, d.settings_failed, &mut settings_failed);
                ui.horizontal(|ui| {
                    let start_dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
                    if primary_button(ui, "Choose files\u{2026}").clicked() {
                        if let Some(files) = rfd::FileDialog::new().set_title("Import notes").set_directory(&start_dir).pick_files() {
                            start = files;
                        }
                    }
                    if ui.button("Choose a folder\u{2026}").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().set_title("Import a folder of notes").set_directory(&start_dir).pick_folder() {
                            start = vec![dir];
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Or drop files and folders onto the library.").size(12.5).color(t.dim));
            }
            #[cfg(not(file_dialogs))]
            {
                if !d.has_access {
                    ui.label("To list your files, Pen Notes needs permission to read them.");
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("In the window that opens, turn on \u{201c}Allow access to manage all files\u{201d} for Pen Notes, then come back here.").color(t.dim));
                    ui.add_space(8.0);
                    if primary_button(ui, "Allow access to files").clicked() {
                        #[cfg(target_os = "android")]
                        if !crate::android_files::open_settings() {
                            settings_failed = true;
                        }
                        d.checked_at = now;
                    }
                    if d.settings_failed || settings_failed {
                        d.settings_failed = true;
                        ui.add_space(6.0);
                        ui.colored_label(
                            Color32::from_rgb(0xE0, 0x5A, 0x50),
                            "Android didn't open the settings page. Open it yourself: Settings \u{203a} Apps \u{203a} Pen Notes \u{203a} Permissions \u{203a} Files (or \u{201c}Special app access \u{203a} All files access\u{201d}).",
                        );
                    }
                } else if d.files.is_empty() {
                    ui.label("No files to import found in Download, Documents or Books.");
                    ui.label(egui::RichText::new("Export your notes from the other app and save them there (see below), then come back.").color(t.dim));
                } else {
                    ui.label(egui::RichText::new("Files in Download, Documents and Books, newest first. Tap to choose.").size(12.5).color(t.dim));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("import-files").max_height((ctx.content_rect().height() * 0.32).clamp(140.0, 320.0)).show(ui, |ui| {
                        for (path, modified) in &d.files {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let parent = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let ms = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                            let on = d.chosen.contains(path);
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                            if on {
                                ui.painter().rect_filled(r, 10.0, t.accent_soft);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 10.0, t.hover);
                            }
                            let check = Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(18.0, 18.0));
                            if on {
                                ui.painter().rect_filled(check, 5.0, ACCENT);
                                let c = check.center();
                                ui.painter().add(egui::Shape::line(vec![c + vec2(-4.5, 0.0), c + vec2(-1.2, 3.5), c + vec2(4.8, -3.8)], egui::Stroke::new(2.0, Color32::WHITE)));
                            } else {
                                ui.painter().rect_stroke(check, 5.0, egui::Stroke::new(1.5, t.dim), egui::StrokeKind::Inside);
                            }
                            let (label, color) = tag(import::kind_of(&name));
                            let icon = Rect::from_min_size(pos2(r.left() + 42.0, r.top() + 9.0), vec2(26.0, 30.0));
                            ui.painter().rect_filled(icon, 4.0, color);
                            ui.painter().text(icon.center(), Align2::CENTER_CENTER, label, FontId::proportional(8.0), Color32::WHITE);
                            let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(icon.right() + 10.0, r.top()), pos2(r.right() - 8.0, r.bottom())));
                            clip.text(pos2(icon.right() + 10.0, r.top() + 16.0), Align2::LEFT_CENTER, &name, FontId::proportional(14.0), t.fg);
                            clip.text(pos2(icon.right() + 10.0, r.top() + 34.0), Align2::LEFT_CENTER, format!("{parent}  \u{b7}  {}", ago(ms)), FontId::proportional(11.5), t.dim);
                            if resp.clicked() {
                                if on {
                                    d.chosen.remove(path);
                                } else {
                                    d.chosen.insert(path.clone());
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                    let n = d.chosen.len();
                    let label = if n == 0 { "Choose files to import".to_owned() } else { format!("Import {n} file{}", if n == 1 { "" } else { "s" }) };
                    if ui.add_enabled(n > 0, egui::Button::new(egui::RichText::new(label).color(Color32::WHITE).strong()).fill(ACCENT).corner_radius(8)).clicked() {
                        start = d.files.iter().map(|(p, _)| p.clone()).filter(|p| d.chosen.contains(p)).collect();
                    }
                }
            }

            ui.add_space(14.0);
            ui.label(egui::RichText::new("WHAT PEN NOTES READS").size(11.0).strong().color(t.dim));
            ui.add_space(2.0);
            for (what, how) in FORMATS {
                let mut job = egui::text::LayoutJob::default();
                let font = FontId::proportional(14.0);
                job.append(what, 0.0, egui::TextFormat { font_id: font.clone(), color: t.fg, ..Default::default() });
                job.append(&format!("  \u{2014}  {how}"), 0.0, egui::TextFormat { font_id: font, color: t.dim, ..Default::default() });
                ui.label(job);
            }
            ui.add_space(12.0);
            ui.label(egui::RichText::new("COMING FROM ANOTHER APP?").size(11.0).strong().color(t.dim));
            ui.add_space(2.0);
            let guide_h = (ctx.content_rect().height() * 0.3).clamp(120.0, 300.0);
            egui::ScrollArea::vertical().id_salt("import-guides").max_height(guide_h).show(ui, |ui| {
                for (app, how) in GUIDES {
                    egui::CollapsingHeader::new(egui::RichText::new(app).color(t.fg)).id_salt(app).show(ui, |ui| {
                        ui.label(egui::RichText::new(how).color(t.dim));
                    });
                }
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("Apps that keep their own file format to themselves can't be read directly: export as PDF from them and your pages come over as they are, ready to write on.")
                        .size(12.0)
                        .color(t.dim),
                );
            });
            ui.add_space(12.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if !start.is_empty() {
            self.start_import(start, folder, now);
            keep = false;
        }
        if keep {
            self.import_dialog = Some(d);
        }
    }

    pub(super) fn import_report_window(&mut self, ctx: &egui::Context) {
        let Some(rep) = self.import_report.take() else { return };
        let now = ctx.input(|i| i.time);
        let dark = self.lib.dark_mode;
        let t = Theme::of(dark);
        let mut keep = true;
        let mut open: Option<String> = None;
        let mut show_folder = false;
        let width = (ctx.content_rect().width() - 48.0).clamp(300.0, 560.0);
        let modal = egui::Modal::new(egui::Id::new("import-report")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading(if rep.stopped { "Import stopped" } else { "Import finished" });
            ui.add_space(4.0);
            let n = rep.notebooks.len();
            let summary = if n == 0 {
                "Nothing could be imported.".to_owned()
            } else {
                let mut s = format!("{n} notebook{} \u{b7} {} page{}", if n == 1 { "" } else { "s" }, rep.pages, if rep.pages == 1 { "" } else { "s" });
                if let Some(f) = rep.folder.as_ref().and_then(|id| self.lib.folders.iter().find(|f| &f.id == id)) {
                    s.push_str(&format!(" \u{b7} in the folder \u{201c}{}\u{201d}", f.name));
                }
                s
            };
            ui.label(egui::RichText::new(summary).size(16.0).strong().color(t.fg));
            let left_out = rep.log.iter().filter(|l| l.result.is_err()).count();
            if left_out > 0 {
                ui.label(egui::RichText::new(format!("{left_out} file{} left out \u{2014} see why below.", if left_out == 1 { "" } else { "s" })).color(t.dim));
            }
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() * 0.45).clamp(120.0, 380.0)).show(ui, |ui| {
                // What was left out first: that's what needs doing.
                let mut lines: Vec<&LogLine> = rep.log.iter().filter(|l| l.result.is_err()).collect();
                lines.extend(rep.log.iter().filter(|l| l.result.is_ok()));
                for l in lines {
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                        let c = if l.result.is_ok() { Color32::from_rgb(0x2E, 0x9E, 0x4F) } else { Color32::from_rgb(0xE3, 0x9A, 0x12) };
                        ui.painter().circle_filled(r.center(), 4.0, c);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&l.file).strong().color(t.fg));
                            let text = match &l.result {
                                Ok(s) => s.clone(),
                                Err(e) => e.clone(),
                            };
                            ui.label(egui::RichText::new(text).size(12.5).color(t.dim));
                        });
                    });
                    ui.add_space(4.0);
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if n == 1 {
                    if primary_button(ui, "Open notebook").clicked() {
                        open = rep.notebooks.first().cloned();
                    }
                } else if n > 1 && primary_button(ui, if rep.folder.is_some() { "Show the folder" } else { "Show in the library" }).clicked() {
                    show_folder = true;
                }
                if ui.button("Close").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(id) = open {
            if let Some(i) = self.lib.notebooks.iter().position(|n| n.id == id) {
                self.lib.current = i;
                self.screen = Screen::Editor;
                self.scroll_y = 0.0;
                self.scroll_x = 0.0;
                self.zoom = 1.0;
                self.selection = None;
                self.undo.clear();
                self.redo.clear();
                self.touch_local(now);
            }
            keep = false;
        }
        if show_folder {
            if rep.folder.is_some() {
                self.folder_view = rep.folder.clone();
            }
            self.screen = Screen::Library;
            keep = false;
        }
        if keep {
            self.import_report = Some(rep);
        }
    }
}
