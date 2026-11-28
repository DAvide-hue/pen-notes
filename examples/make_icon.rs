//! Draws the Pen Notes icon: a sheet of paper on an indigo tile, with a yellow highlight, a line of
//! looped handwriting and the pen that wrote it.
//!
//! Usage:
//!   cargo run --example make_icon -- <folder.iconset>        the sizes macOS wants
//!   cargo run --example make_icon -- --android <res folder>  Android's launcher icons
//!   cargo run --example make_icon -- --png <file.png> <size> one picture (store, Linux, window)
//!   cargo run --example make_icon -- --ico <file.ico>        the Windows program's icon

use std::f32::consts::TAU;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};

/// How the icon is laid out in the picture.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    /// A rounded square with a margin around it (macOS, the store, Linux, Windows).
    Tile,
    /// Android's older launchers: a rounded square almost to the edge.
    Square,
    /// Android's round icon.
    Round,
    /// Android's adaptive icon, back layer: just the colour, to the edges.
    Back,
    /// Android's adaptive icon, front layer: the paper, ink and pen, inside the safe zone.
    Front,
}

const PAGE_W: f32 = 0.50;
const PAGE_H: f32 = 0.62;

fn rgba(hex: u32, a: f32) -> Color {
    let c = |s: u32| ((hex >> s) & 0xFF) as f32 / 255.0;
    Color::from_rgba(c(16), c(8), c(0), a).unwrap()
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn polyline(pts: &[(f32, f32)]) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for &(x, y) in &pts[1..] {
        pb.line_to(x, y);
    }
    pb.finish().unwrap()
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

/// The indigo of the tile (in tile coordinates), lighter at the top left.
fn tile_paint() -> Paint<'static> {
    let mut p = Paint::default();
    p.anti_alias = true;
    p.shader = LinearGradient::new(
        Point::from_xy(0.1, 0.0),
        Point::from_xy(0.9, 1.0),
        vec![GradientStop::new(0.0, rgba(0x8080F4, 1.0)), GradientStop::new(1.0, rgba(0x3B3BAE, 1.0))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    p
}

/// The looped handwriting, in page coordinates: a stretched cycloid, so each letter is a loop.
fn handwriting() -> Vec<(f32, f32)> {
    let loops = 3.0;
    let (x0, base) = (0.075, 0.40);
    let (a, b) = (0.0175, 0.042);
    (0..=240)
        .map(|i| {
            let th = i as f32 / 240.0 * loops * TAU + 0.9;
            (x0 + a * (th - 0.9) - b * (th.sin() - 0.9_f32.sin()), base - b * (1.0 - th.cos()) * 0.95)
        })
        .collect()
}

/// Draws the sheet, the ink and the pen, with `to_page` taking page coordinates to the picture.
fn draw_paper(pm: &mut Pixmap, to_page: Transform, clip: Option<&Mask>) {
    // A soft shadow under the sheet.
    for (grow, alpha, dy) in [(0.03, 0.06, 0.03), (0.018, 0.08, 0.022), (0.006, 0.12, 0.014)] {
        let sh = rounded(-grow, -grow + dy, PAGE_W + 2.0 * grow, PAGE_H + 2.0 * grow, 0.04 + grow);
        pm.fill_path(&sh, &paint(rgba(0x14143C, alpha)), FillRule::Winding, to_page, clip);
    }
    let sheet = rounded(0.0, 0.0, PAGE_W, PAGE_H, 0.04);
    pm.fill_path(&sheet, &paint(rgba(0xFFFDF7, 1.0)), FillRule::Winding, to_page, clip);
    // Ruled lines.
    for k in 0..5 {
        let y = 0.155 + k as f32 * 0.095;
        let line = polyline(&[(0.05, y), (PAGE_W - 0.05, y)]);
        pm.stroke_path(&line, &paint(rgba(0xC9D2EA, 1.0)), &stroke(0.007), to_page, clip);
    }
    // A highlighted word on the first line, and a shorter word after it.
    let band = rounded(0.05, 0.095, 0.25, 0.058, 0.012);
    pm.fill_path(&band, &paint(rgba(0xFFD43B, 0.95)), FillRule::Winding, to_page, clip);
    let word = |x0: f32, x1: f32, y: f32| -> Vec<(f32, f32)> {
        (0..=60).map(|i| {
            let t = i as f32 / 60.0;
            (x0 + (x1 - x0) * t, y - 0.008 * (1.0 + (t * (x1 - x0) / 0.036 * TAU).sin()))
        }).collect()
    };
    for (x0, x1, y, w) in [(0.065, 0.285, 0.142, 0.0105), (0.325, 0.43, 0.142, 0.0105), (0.065, 0.22, 0.237, 0.0105), (0.255, 0.38, 0.237, 0.0105)] {
        pm.stroke_path(&polyline(&word(x0, x1, y)), &paint(rgba(0x5A5A78, 1.0)), &stroke(w), to_page, clip);
    }
    // The looped handwriting being written.
    let hand = handwriting();
    pm.stroke_path(&polyline(&hand), &paint(rgba(0x1E1E3C, 1.0)), &stroke(0.022), to_page, clip);

    // The pen, its tip where the writing ends, leaning back towards the lower right.
    let tip = *hand.last().unwrap();
    let angle = 52.0_f32;
    let pen = to_page.pre_concat(Transform::from_translate(tip.0, tip.1)).pre_concat(Transform::from_rotate(angle));
    let len = 0.62;
    let w = 0.082;
    // Shadow of the pen on the paper.
    let shadow = pen.pre_concat(Transform::from_translate(0.012, 0.022));
    pm.fill_path(&rounded(0.11, -w / 2.0, len, w, w / 2.0), &paint(rgba(0x14143C, 0.18)), FillRule::Winding, shadow, clip);
    // Nib: a cone from the body to the tip.
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0);
    pb.line_to(0.125, -w * 0.42);
    pb.line_to(0.125, w * 0.42);
    pb.close();
    pm.fill_path(&pb.finish().unwrap(), &paint(rgba(0xE9D9B4, 1.0)), FillRule::Winding, pen, clip);
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0);
    pb.line_to(0.045, -w * 0.16);
    pb.line_to(0.045, w * 0.16);
    pb.close();
    pm.fill_path(&pb.finish().unwrap(), &paint(rgba(0x1E1E3C, 1.0)), FillRule::Winding, pen, clip);
    // Body, with a lighter stripe for roundness, and a band near the grip.
    let mut body = Paint::default();
    body.anti_alias = true;
    body.shader = LinearGradient::new(
        Point::from_xy(0.0, -w / 2.0),
        Point::from_xy(0.0, w / 2.0),
        vec![
            GradientStop::new(0.0, rgba(0xFF9B7A, 1.0)),
            GradientStop::new(0.35, rgba(0xFF7A54, 1.0)),
            GradientStop::new(1.0, rgba(0xD9502E, 1.0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    pm.fill_path(&rounded(0.12, -w / 2.0, len, w, w * 0.3), &body, FillRule::Winding, pen, clip);
    pm.fill_path(&rounded(0.12, -w / 2.0, 0.035, w, w * 0.2), &paint(rgba(0x2B2B4A, 1.0)), FillRule::Winding, pen, clip);
}

fn draw(size: u32, style: Style) -> Pixmap {
    let s = size as f32;
    let mut pm = Pixmap::new(size, size).unwrap();
    // Where the tile (0..1) sits in the picture.
    let (offset, scale) = match style {
        Style::Tile => (0.09, 0.82),
        Style::Square | Style::Round => (0.04, 0.92),
        Style::Back | Style::Front => (0.12, 0.76),
    };
    let to_tile = Transform::from_scale(s, s).pre_concat(Transform::from_translate(offset, offset)).pre_concat(Transform::from_scale(scale, scale));

    // The tile, and a mask so the pen doesn't stick out of it.
    let shape = match style {
        Style::Round => {
            let mut pb = PathBuilder::new();
            pb.push_circle(0.5, 0.5, 0.5);
            Some(pb.finish().unwrap())
        }
        Style::Tile => Some(rounded(0.0, 0.0, 1.0, 1.0, 0.225)),
        Style::Square => Some(rounded(0.0, 0.0, 1.0, 1.0, 0.16)),
        Style::Back | Style::Front => None,
    };
    let mut mask = None;
    if let Some(shape) = &shape {
        pm.fill_path(shape, &tile_paint(), FillRule::Winding, to_tile, None);
        let mut m = Mask::new(size, size).unwrap();
        m.fill_path(shape, FillRule::Winding, true, to_tile);
        mask = Some(m);
    }
    if style == Style::Back {
        pm.fill_rect(Rect::from_xywh(-1.0, -1.0, 3.0, 3.0).unwrap(), &tile_paint(), to_tile, None);
        return pm;
    }
    // The sheet, a little turned, in the middle of the tile.
    let to_page = to_tile
        .pre_concat(Transform::from_translate(0.5, 0.49))
        .pre_concat(Transform::from_rotate(-7.0))
        .pre_concat(Transform::from_translate(-PAGE_W / 2.0 - 0.03, -PAGE_H / 2.0));
    draw_paper(&mut pm, to_page, mask.as_ref());
    pm
}

fn save(pm: &Pixmap, path: &str) {
    // tiny-skia keeps colours premultiplied by their opacity; PNG files don't.
    let mut img = image::RgbaImage::new(pm.width(), pm.height());
    for (px, c) in img.pixels_mut().zip(pm.pixels()) {
        let c = c.demultiply();
        *px = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    img.save(path).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--android") => {
            let res = args.get(1).expect("res folder");
            for (dpi, scale) in [("mdpi", 1.0), ("hdpi", 1.5), ("xhdpi", 2.0), ("xxhdpi", 3.0), ("xxxhdpi", 4.0)] {
                let dir = format!("{res}/mipmap-{dpi}");
                let legacy = (48.0 * scale) as u32;
                let layer = (108.0 * scale) as u32;
                save(&draw(legacy, Style::Square), &format!("{dir}/ic_launcher.png"));
                save(&draw(legacy, Style::Round), &format!("{dir}/ic_launcher_round.png"));
                save(&draw(layer, Style::Back), &format!("{dir}/ic_launcher_background.png"));
                save(&draw(layer, Style::Front), &format!("{dir}/ic_launcher_foreground.png"));
            }
            let xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <background android:drawable=\"@mipmap/ic_launcher_background\" />\n    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\" />\n</adaptive-icon>\n";
            std::fs::create_dir_all(format!("{res}/mipmap-anydpi-v26")).unwrap();
            for name in ["ic_launcher", "ic_launcher_round"] {
                std::fs::write(format!("{res}/mipmap-anydpi-v26/{name}.xml"), xml).unwrap();
            }
        }
        Some("--ico") => {
            // A Windows icon: the same picture at several sizes, each stored as a PNG.
            let path = args.get(1).expect("file.ico");
            let sizes = [16u32, 24, 32, 48, 64, 128, 256];
            let pngs: Vec<Vec<u8>> = sizes
                .iter()
                .map(|&n| {
                    let tmp = std::env::temp_dir().join(format!("pen-notes-icon-{n}.png"));
                    save(&draw(n, Style::Tile), tmp.to_str().unwrap());
                    let bytes = std::fs::read(&tmp).unwrap();
                    let _ = std::fs::remove_file(&tmp);
                    bytes
                })
                .collect();
            let mut ico = vec![0u8, 0, 1, 0];
            ico.extend((sizes.len() as u16).to_le_bytes());
            let mut at = 6 + 16 * sizes.len() as u32;
            for (n, png) in sizes.iter().zip(&pngs) {
                let side = if *n >= 256 { 0 } else { *n as u8 };
                ico.extend([side, side, 0, 0]);
                ico.extend(1u16.to_le_bytes());
                ico.extend(32u16.to_le_bytes());
                ico.extend((png.len() as u32).to_le_bytes());
                ico.extend(at.to_le_bytes());
                at += png.len() as u32;
            }
            for png in &pngs {
                ico.extend(png);
            }
            std::fs::write(path, ico).unwrap();
        }
        Some("--png") => {
            let path = args.get(1).expect("file.png");
            let size = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(512);
            save(&draw(size, Style::Tile), path);
        }
        Some(out) => {
            for (name, size) in [
                ("icon_16x16.png", 16),
                ("icon_16x16@2x.png", 32),
                ("icon_32x32.png", 32),
                ("icon_32x32@2x.png", 64),
                ("icon_128x128.png", 128),
                ("icon_128x128@2x.png", 256),
                ("icon_256x256.png", 256),
                ("icon_256x256@2x.png", 512),
                ("icon_512x512.png", 512),
                ("icon_512x512@2x.png", 1024),
            ] {
                save(&draw(size, Style::Tile), &format!("{out}/{name}"));
            }
        }
        None => eprintln!("usage: make_icon <folder.iconset> | --android <res folder> | --png <file.png> <size> | --ico <file.ico>"),
    }
}
