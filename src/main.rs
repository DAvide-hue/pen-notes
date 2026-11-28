#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let mut screenshot = None;
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            screenshot = args.next().map(std::path::PathBuf::from);
        }
    }
    pen_notes::run_desktop(screenshot)
}

#[cfg(target_os = "android")]
fn main() {}
