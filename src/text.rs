//! Typed text on a page (notes brought over from Evernote, Google Keep, Word, Markdown…).
//!
//! Lines are broken with Helvetica's character widths, the font Pen Notes uses in PDFs, so a page
//! breaks its lines the same way on screen and in an exported PDF. A little Markdown is understood:
//! "# " headings, "- " bullets and "[ ] " / "[x] " checkboxes.

use crate::diagram::{Drawing, Prim};
use crate::model::TextCard;

/// Space between lines, × the font size.
const LEADING: f32 = 1.38;
/// Lines are broken a little early: the screen font is not exactly Helvetica.
const SAFETY: f32 = 0.96;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Plain,
    Heading(u8),
    Bullet,
    Check(bool),
}

/// One paragraph of the text: its style and words.
struct Para<'a> {
    style: Style,
    text: &'a str,
}

fn parse_line(line: &str) -> Para<'_> {
    let t = line.trim_start();
    for (prefix, level) in [("### ", 3u8), ("## ", 2), ("# ", 1)] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return Para { style: Style::Heading(level), text: rest.trim() };
        }
    }
    let t2 = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
    for (prefix, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
        if let Some(rest) = t2.strip_prefix(prefix) {
            return Para { style: Style::Check(done), text: rest };
        }
    }
    for prefix in ["- ", "* ", "\u{2022} "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return Para { style: Style::Bullet, text: rest };
        }
    }
    Para { style: Style::Plain, text: line }
}

fn font_size(style: Style, base: f32) -> f32 {
    match style {
        Style::Heading(1) => base * 1.55,
        Style::Heading(2) => base * 1.3,
        Style::Heading(_) => base * 1.12,
        _ => base,
    }
}

/// Where the text of a paragraph starts (room for a bullet or a checkbox).
fn indent(style: Style, size: f32) -> f32 {
    match style {
        Style::Bullet | Style::Check(_) => size * 1.5,
        _ => 0.0,
    }
}

/// Width of a character in Helvetica, in ems.
pub fn helvetica_em(c: char) -> f32 {
    const ASCII: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, // space – /
        556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // 0 – 9
        278, 278, 584, 584, 584, 556, 1015, // : – @
        667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, // A – Z
        278, 278, 278, 469, 556, 333, // [ – `
        556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, // a – z
        334, 260, 334, 584, // { – ~
    ];
    let u = c as u32;
    let w = if (32..127).contains(&u) {
        ASCII[(u - 32) as usize]
    } else {
        match c {
            '\u{2019}' | '\u{2018}' => 222,
            '\u{201c}' | '\u{201d}' => 333,
            '\u{2022}' => 350,
            '\u{2013}' => 556,
            '\u{2014}' | '\u{2026}' => 1000,
            '\u{20ac}' => 556,
            'ì' | 'í' | 'î' | 'ï' => 278,
            'Ì' | 'Í' | 'Î' | 'Ï' => 278,
            'æ' => 889,
            'Æ' => 1000,
            'ß' => 611,
            '\u{c0}'..='\u{de}' => 700,
            '\u{df}'..='\u{ff}' => 556,
            '\u{a0}'..='\u{bf}' => 400,
            _ => 600,
        }
    };
    w as f32 / 1000.0
}

pub fn text_width(s: &str, size: f32) -> f32 {
    s.chars().map(helvetica_em).sum::<f32>() * size
}

/// Breaks `text` into lines no wider than `width` (words longer than a line are cut).
fn wrap(text: &str, size: f32, width: f32) -> Vec<String> {
    let width = (width * SAFETY).max(size);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0.0;
    let space = helvetica_em(' ') * size;
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let ww = text_width(word, size);
        if !cur.is_empty() && cur_w + space + ww <= width {
            cur.push(' ');
            cur.push_str(word);
            cur_w += space + ww;
            continue;
        }
        if !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
        }
        if ww <= width {
            cur = word.to_owned();
            cur_w = ww;
            continue;
        }
        // A very long word (a link): cut it where the line is full.
        cur_w = 0.0;
        for ch in word.chars() {
            let cw = helvetica_em(ch) * size;
            if cur_w + cw > width && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur_w = 0.0;
            }
            cur.push(ch);
            cur_w += cw;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// One line of laid-out text.
struct Line {
    style: Style,
    /// The first line of its paragraph (where the bullet or checkbox goes).
    first: bool,
    text: String,
    size: f32,
    y: f32,
}

fn layout(card: &TextCard, width: f32) -> (Vec<Line>, f32) {
    let mut out = Vec::new();
    let mut y = 0.0;
    let mut prev_blank = true;
    for raw in card.text.split('\n') {
        let raw = raw.trim_end_matches('\r');
        if raw.trim().is_empty() {
            if !prev_blank {
                y += card.size * 0.6;
            }
            prev_blank = true;
            continue;
        }
        let p = parse_line(raw);
        let size = font_size(p.style, card.size);
        if matches!(p.style, Style::Heading(_)) && y > 0.0 {
            y += size * 0.35;
        }
        let text = p.text.replace('\t', "    ");
        for (i, l) in wrap(&text, size, width - indent(p.style, card.size)).into_iter().enumerate() {
            out.push(Line { style: p.style, first: i == 0, text: l, size, y });
            y += size * LEADING;
        }
        if matches!(p.style, Style::Heading(_)) {
            y += size * 0.2;
        }
        prev_blank = false;
    }
    (out, y)
}

/// Where letters sit, below the top of their line, × the font size (as egui draws them).
pub const BASELINE: f32 = 0.93;

/// Where the first line of the text sits, below the top of its box.
pub fn first_baseline(card: &TextCard, width: f32) -> f32 {
    layout(card, width).0.first().map_or(card.size, |l| l.size) * BASELINE
}

/// Height the text needs at this width, in points.
pub fn height(card: &TextCard, width: f32) -> f32 {
    layout(card, width).1.max(card.size * LEADING)
}

/// The text as lines and shapes, in the box's own coordinates.
pub fn drawing(card: &TextCard, width: f32) -> Drawing {
    let (lines, _) = layout(card, width);
    let mut prims = Vec::new();
    let c = card.color;
    let soft = [c[0], c[1], c[2], (c[3] as f32 * 0.55) as u8];
    for l in &lines {
        let x = indent(l.style, card.size);
        match l.style {
            Style::Bullet if l.first => {
                prims.push(Prim::Dot { c: [card.size * 0.55, l.y + l.size * 0.55], r: card.size * 0.14, fill: Some(c), stroke: None, width: 0.0 });
            }
            Style::Check(done) if l.first => {
                let s = card.size * 0.78;
                let (x0, y0) = (card.size * 0.1, l.y + (l.size * 1.05 - s) / 2.0);
                let sq = vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s], [x0, y0]];
                prims.push(Prim::Line { pts: sq, color: soft, width: (card.size * 0.07).max(0.5), dash: false });
                if done {
                    let tick = vec![[x0 + s * 0.2, y0 + s * 0.52], [x0 + s * 0.42, y0 + s * 0.76], [x0 + s * 0.82, y0 + s * 0.22]];
                    prims.push(Prim::Line { pts: tick, color: c, width: (card.size * 0.1).max(0.6), dash: false });
                }
            }
            _ => {}
        }
        let color = if l.style == Style::Check(true) { soft } else { c };
        prims.push(Prim::Text { at: [x, l.y], text: l.text.clone(), size: l.size, color, h: -1, v: -1, up: false });
    }
    Drawing { prims, errors: Vec::new(), frame: None }
}

/// Splits `text` into pieces that each fit in a box `width` × `max_h` (one piece per page).
/// Paragraphs too long for what is left of a page continue on the next one.
pub fn paginate(text: &str, size: f32, width: f32, max_h: f32) -> Vec<String> {
    let mut pages = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let card_h = |lines: &[String]| height(&TextCard { text: lines.join("\n"), size, color: TextCard::default_color() }, width);
    for raw in text.split('\n') {
        cur.push(raw.trim_end_matches('\r').to_owned());
        if card_h(&cur) <= max_h {
            continue;
        }
        let para = cur.pop().unwrap_or_default();
        // Fit as much of this paragraph as there is room for.
        let p = parse_line(&para);
        let fsize = font_size(p.style, size);
        let lines = wrap(&p.text.replace('\t', "    "), fsize, width - indent(p.style, size));
        let prefix = &para[..para.len() - p.text.len()];
        let mut taken = 0;
        while taken < lines.len() {
            let mut try_cur = cur.clone();
            try_cur.push(format!("{prefix}{}", lines[..=taken].join(" ")));
            if card_h(&try_cur) > max_h {
                break;
            }
            taken += 1;
        }
        if taken > 0 {
            cur.push(format!("{prefix}{}", lines[..taken].join(" ")));
        }
        if cur.iter().any(|l| !l.trim().is_empty()) {
            pages.push(cur.join("\n").trim_matches('\n').to_owned());
        }
        cur = Vec::new();
        // The rest of the paragraph starts the next page (long ones fill several pages).
        let mut rest: Vec<String> = lines[taken..].to_vec();
        let cont_prefix = if matches!(p.style, Style::Bullet | Style::Check(_)) { "" } else { prefix };
        loop {
            if rest.is_empty() {
                break;
            }
            let mut n = 0;
            while n < rest.len() && card_h(&[format!("{cont_prefix}{}", rest[..=n].join(" "))]) <= max_h {
                n += 1;
            }
            let n = n.max(1);
            if n >= rest.len() {
                cur.push(format!("{cont_prefix}{}", rest.join(" ")));
                break;
            }
            pages.push(format!("{cont_prefix}{}", rest[..n].join(" ")));
            rest = rest[n..].to_vec();
        }
    }
    if cur.iter().any(|l| !l.trim().is_empty()) {
        pages.push(cur.join("\n").trim_matches('\n').to_owned());
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fit_their_box() {
        let card = TextCard::new("# Shopping\nA fairly long sentence that has to be broken over a few lines of a narrow box.\n- milk\n[x] bread\n[ ] eggs");
        let d = drawing(&card, 160.0);
        for p in &d.prims {
            if let Prim::Text { at, text, size, .. } = p {
                assert!(at[0] + text_width(text, *size) <= 160.0 + 0.01, "{text}");
            }
        }
        // Heading, at least three wrapped lines, three list items.
        assert!(d.prims.iter().filter(|p| matches!(p, Prim::Text { .. })).count() >= 7);
        assert!(height(&card, 160.0) > height(&card, 400.0));
    }

    #[test]
    fn long_text_continues_on_more_pages() {
        let para = "word ".repeat(800);
        let text = format!("# Title\n{para}\n\nSecond paragraph.\n- a bullet");
        let pages = paginate(&text, 11.0, 300.0, 400.0);
        assert!(pages.len() >= 3, "{}", pages.len());
        for p in &pages {
            assert!(height(&TextCard { text: p.clone(), size: 11.0, color: TextCard::default_color() }, 300.0) <= 400.0 + 0.01);
        }
        let words: usize = pages.iter().map(|p| p.matches("word").count()).sum();
        assert_eq!(words, 800);
        assert!(pages.last().unwrap().contains("a bullet"));
    }
}
