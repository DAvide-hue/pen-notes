//! Pen Notes: handwritten notebooks for Mac (and Android, from the same code).

#[cfg(target_os = "android")]
pub mod android_bars;
#[cfg(target_os = "android")]
pub mod android_clipboard;
pub mod app;
pub mod desk;
pub mod hold;
pub mod resting;
pub mod diagram;
pub mod expr;
pub mod ink;
pub mod model;
pub mod pdf;
pub mod pdf_import;
pub mod see_through;
pub mod templates;
pub mod text;
pub mod import;
pub mod zip;
pub mod shapes;
pub mod scribble;
#[cfg(test)]
mod scribble_scenes;
pub mod tidy;
pub mod multi_tap;
pub mod touch_pointer;
#[cfg(target_os = "android")]
pub mod android_files;
#[cfg(target_os = "android")]
pub mod android_keyboard;
#[cfg(target_os = "android")]
pub mod android_eink;
pub mod keyboard;
pub mod sync;
pub mod updates;
pub mod sheet;

use std::path::PathBuf;

#[cfg(target_os = "android")]
pub static ANDROID_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The app's folder in shared storage (Android/data/<app>/files): reachable from a computer over
/// USB, unlike ANDROID_DATA_DIR. Exported PDFs go there when Download can't be written.
#[cfg(target_os = "android")]
pub static ANDROID_EXTERNAL_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The running Android app (for its current Activity).
#[cfg(target_os = "android")]
pub static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// The icon of the window and the taskbar (Linux, Windows; a Mac app takes it from its bundle).
#[cfg(not(target_os = "android"))]
fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon-256.png")).expect("icon").to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// Start the desktop app. `screenshot`: draw ~120 frames, save the window as PNG and quit.
#[cfg(not(target_os = "android"))]
pub fn run_desktop(screenshot: Option<PathBuf>) -> eframe::Result {
    // Screenshot test: another window size, e.g. PEN_NOTES_SIZE=800x1180 (a tablet held upright).
    let size = screenshot
        .as_ref()
        .and_then(|_| std::env::var("PEN_NOTES_SIZE").ok())
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])))
        .unwrap_or([1280.0, 840.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pen Notes")
            .with_inner_size(size)
            .with_min_inner_size([360.0, 480.0])
            .with_drag_and_drop(true)
            .with_icon(window_icon())
            .with_app_id("pen-notes"),
        ..Default::default()
    };
    if screenshot.is_some() {
        // Safety net: never hang in test mode.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(60));
            eprintln!("screenshot timed out");
            std::process::exit(2);
        });
    }
    eframe::run_native(
        "Pen Notes",
        options,
        Box::new(move |cc| Ok(Box::new(app::PenNotesApp::new(cc, screenshot)))),
    )
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
    if let Some(dir) = android_app.internal_data_path() {
        let _ = ANDROID_DATA_DIR.set(dir.join("pen-notes"));
    }
    if let Some(dir) = android_app.external_data_path() {
        let _ = ANDROID_EXTERNAL_DIR.set(dir);
    }
    let _ = ANDROID_APP.set(android_app.clone());
    // Hide Android's status bar so it doesn't sit over the app's top bar (swipe down from the top
    // edge to see it for a moment).
    {
        use winit::platform::android::activity::WindowManagerFlags;
        android_app.set_window_flags(WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());
    }
    let options = eframe::NativeOptions { android_app: Some(android_app), ..Default::default() };
    let _ = eframe::run_native("Pen Notes", options, Box::new(|cc| Ok(Box::new(app::PenNotesApp::new(cc, None)))));
    // The Activity was closed (the notes are saved by now). The window code can't start again in
    // this process, so end it: opening the app again starts it afresh.
    std::process::exit(0);
}

#[allow(dead_code)]
fn _unused(_: PathBuf) {}
