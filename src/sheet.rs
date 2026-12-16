//! Spreadsheets (Excel .xlsx and .xlsm, OpenDocument .ods, CSV and tab-separated text): every
//! sheet is laid out on pages as a table, the way a spreadsheet app shows it (column letters, row
//! numbers, grid lines), under the ink so it can be written on. The table is drawn from its cells,
//! so it stays sharp at any zoom and goes into exported PDFs as text.
//!
//! Values look as they do in the spreadsheet: Excel's number formats (decimals, thousands,
//! percentages, currencies, dates and times) are applied, OpenDocument files keep the text the
//! app that saved them showed, formulas show their last result. Hidden rows and columns stay
//! hidden, column widths are kept, merged cells span their columns. A sheet too wide for a page
//! is shrunk a little, then split into groups of columns; a long one goes on as many pages as it
//! needs.
//!
//! The older binary Excel files (.xls, .xlsb) aren't read: Excel saves them as .xlsx.

use crate::diagram::{Drawing, Prim};
use crate::import::xml::{self, Step};
use crate::model::{PAGE_H, PAGE_W, Page, Picture, new_id};
use crate::zip;
use egui::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Text size of the cells, and the height of a row (points).
const TEXT: f32 = 10.0;
const ROW_H: f32 = 15.0;
/// The line with the sheet's name above the table, and the row of column letters.
const TITLE_H: f32 = 18.0;
const HEAD_H: f32 = 15.0;
/// Space between a cell's text and its sides.
const PAD: f32 = 3.0;
/// Space around the table on its page.
const MARGIN: f32 = 24.0;
/// A sheet a little too wide for the page is shrunk down to this, then split into columns.
const MIN_SCALE: f32 = 0.72;
/// The most pages one file becomes, rows and columns read from one sheet, and cells in one sheet.
const MAX_PAGES: usize = 300;
const MAX_ROWS: u32 = 10_000;
const MAX_COLS: u32 = 200;
const MAX_CELLS: usize = 400_000;
/// How much wider the screen's letters are than the widths [`crate::text::text_width`] works
/// with, to be safe.
const WIDE: f32 = 1.08;

const GRID: [u8; 4] = [0xD3, 0xD3, 0xDA, 0xFF];
const HEAD_FILL: [u8; 4] = [0xF1, 0xF1, 0xF4, 0xFF];
const HEAD_TEXT: [u8; 4] = [0x6E, 0x6E, 0x76, 0xFF];
const INK: [u8; 4] = [0x1C, 0x1C, 0x1F, 0xFF];

/// Where a cell's text sits.
pub const LEFT: u8 = 0;
pub const RIGHT: u8 = 1;
pub const CENTRE: u8 = 2;

fn is_zero(a: &u8) -> bool {
    *a == 0
}

fn at_most_one(s: &u16) -> bool {
    *s <= 1
}

/// One cell as it's shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    #[serde(rename = "t", default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// [`LEFT`], [`RIGHT`] or [`CENTRE`].
    #[serde(rename = "a", default, skip_serializing_if = "is_zero")]
    pub align: u8,
    /// How many columns it covers (merged cells); 0 or 1: its own.
    #[serde(rename = "s", default, skip_serializing_if = "at_most_one")]
    pub span: u16,
    /// A number: too wide for its cell, it shows ### instead of being cut short.
    #[serde(rename = "n", default, skip_serializing_if = "std::ops::Not::not")]
    pub number: bool,
}

impl Cell {
    fn text(text: String) -> Self {
        Cell { text, ..Default::default() }
    }
    fn number(text: String) -> Self {
        Cell { text, align: RIGHT, number: true, ..Default::default() }
    }
}

/// Part of a sheet, as much as fits on a page: some of its columns and rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// The sheet's name and the cells shown ("Budget · A1:H52").
    pub title: String,
    /// Each column shown: its number (0 is A) and its width (points).
    pub cols: Vec<(u32, f32)>,
    /// Each row shown: its number (1 is the first) and its cells, one for each column.
    pub rows: Vec<(u32, Vec<Cell>)>,
}

/// A whole sheet, before it's cut into pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub cols: Vec<(u32, f32)>,
    pub rows: Vec<(u32, Vec<Cell>)>,
    /// Rows or columns were left out (too many).
    pub cut: bool,
}

/// Column letters: 0 is A, 25 is Z, 26 is AA.
pub fn column_name(mut n: u32) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// "B12" → (row 12, column 1).
fn cell_ref(r: &str) -> Option<(u32, u32)> {
    let r = r.trim().trim_start_matches('$');
    let letters: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    let col = letters.to_ascii_uppercase().bytes().fold(0u32, |a, b| a.saturating_mul(26).saturating_add((b - b'A' + 1) as u32)) - 1;
    let row: u32 = r[letters.len()..].trim_start_matches('$').parse().ok()?;
    Some((row, col))
}

/// A cell's text on one line, not endlessly long.
fn tidy(s: &str) -> String {
    let one_line = s.replace(['\n', '\r', '\t'], " ");
    if one_line.chars().count() > 2000 { one_line.chars().take(2000).collect() } else { one_line }
}

fn width_of(s: &str) -> f32 {
    crate::text::text_width(s, TEXT) * WIDE
}

/// The text cut short with "…" to fit `room` points.
fn fit(s: &str, room: f32) -> String {
    if width_of(s) <= room {
        return s.to_owned();
    }
    // No letter is narrower than a quarter of the text size.
    let mut out: String = s.chars().take((room / (TEXT * 0.25)).max(0.0) as usize + 2).collect();
    while !out.is_empty() {
        out.pop();
        let t = format!("{}\u{2026}", out.trim_end());
        if width_of(&t) <= room {
            return t;
        }
    }
    String::new()
}

/// Width of the column of row numbers.
fn numbers_width(last_row: u32) -> f32 {
    12.0 + last_row.max(1).to_string().len() as f32 * 6.0
}

impl Table {
    fn numbers_w(&self) -> f32 {
        numbers_width(self.rows.iter().map(|r| r.0).max().unwrap_or(1))
    }

    /// Its size as laid out (points), before it's fitted to its box.
    pub fn size(&self) -> Vec2 {
        vec2(self.numbers_w() + self.cols.iter().map(|c| c.1).sum::<f32>(), TITLE_H + HEAD_H + self.rows.len() as f32 * ROW_H)
    }
}

/// The table drawn in a box `w` by `h` (points), shrunk evenly to fit, from its top left corner.
pub fn render(t: &Table, w: f32, h: f32) -> Drawing {
    let nat = t.size();
    let k = (w / nat.x.max(1.0)).min(h / nat.y.max(1.0)).max(0.01);
    let at = |x: f32, y: f32| [x * k, y * k];
    let line = |a: [f32; 2], b: [f32; 2]| Prim::Line { pts: vec![a, b], color: GRID, width: 0.6 * k, dash: false };
    let label = |x: f32, y: f32, text: String, size: f32, color: [u8; 4], h: i8| Prim::Text { at: at(x, y), text, size: size * k, color, h, v: 0, up: false };
    let fill = |x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]| Prim::Fill { pts: vec![at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)], color };

    let nw = t.numbers_w();
    let n = t.cols.len();
    let top = TITLE_H;
    let body = top + HEAD_H;
    let mut xs = vec![nw];
    for c in &t.cols {
        xs.push(xs[xs.len() - 1] + c.1);
    }
    let right = xs[n];
    let bottom = body + t.rows.len() as f32 * ROW_H;

    let mut fills = vec![fill(0.0, top, right, body, HEAD_FILL), fill(0.0, body, nw, bottom, HEAD_FILL)];
    let mut texts = vec![label(0.0, top * 0.45, t.title.clone(), 9.0, HEAD_TEXT, -1)];
    for (i, (col, _)) in t.cols.iter().enumerate() {
        texts.push(label((xs[i] + xs[i + 1]) / 2.0, top + HEAD_H / 2.0, column_name(*col), 8.5, HEAD_TEXT, 0));
    }
    // Which lines between columns the text of a row runs over (merged cells, long text spilling
    // into empty cells): no line is drawn there.
    let mut over = vec![vec![false; n + 1]; t.rows.len()];
    for (r, (num, cells)) in t.rows.iter().enumerate() {
        let ym = body + (r as f32 + 0.5) * ROW_H;
        texts.push(label(nw / 2.0, ym, num.to_string(), 8.5, HEAD_TEXT, 0));
        for c in 0..n {
            let Some(cell) = cells.get(c).filter(|c| !c.text.is_empty()) else { continue };
            let span = (cell.span.max(1) as usize).min(n - c);
            let x0 = xs[c];
            let mut x1 = xs[c + span];
            for b in &mut over[r][c + 1..c + span] {
                *b = true;
            }
            let wide = width_of(&cell.text);
            let mut text = cell.text.clone();
            if wide > x1 - x0 - 2.0 * PAD {
                if cell.number {
                    let room = x1 - x0 - 2.0 * PAD;
                    text = "#".repeat(((room / width_of("#")).floor() as usize).max(1));
                } else if cell.align == LEFT && span == 1 {
                    // Spills over the empty cells to its right, like in a spreadsheet.
                    let mut e = c + 1;
                    while e < n && cells.get(e).is_none_or(|x| x.text.is_empty()) && x1 - x0 - 2.0 * PAD < wide {
                        x1 = xs[e + 1];
                        e += 1;
                    }
                    let end = x0 + PAD + wide;
                    for (b, o) in over[r].iter_mut().enumerate().take(e).skip(c + 1) {
                        *o |= xs[b] < end;
                    }
                    text = fit(&cell.text, x1 - x0 - 2.0 * PAD);
                } else {
                    text = fit(&cell.text, x1 - x0 - 2.0 * PAD);
                }
            }
            let (x, h) = match cell.align {
                RIGHT => (x1 - PAD, 1),
                CENTRE => ((x0 + x1) / 2.0, 0),
                _ => (x0 + PAD, -1),
            };
            texts.push(label(x, ym, text, TEXT, INK, h));
        }
    }
    let mut lines = vec![line(at(0.0, top), at(right, top))];
    for r in 0..=t.rows.len() {
        let y = body + r as f32 * ROW_H;
        lines.push(line(at(0.0, y), at(right, y)));
    }
    for (b, x) in xs.iter().enumerate() {
        if b == 0 || b == n {
            lines.push(line(at(*x, top), at(*x, bottom)));
            continue;
        }
        // Between two columns: in runs, broken where text runs over it.
        let mut from = top;
        for r in 0..t.rows.len() {
            if over[r][b] {
                let y = body + r as f32 * ROW_H;
                if y > from {
                    lines.push(line(at(*x, from), at(*x, y)));
                }
                from = y + ROW_H;
            }
        }
        if bottom > from {
            lines.push(line(at(*x, from), at(*x, bottom)));
        }
    }
    lines.push(line(at(0.0, top), at(0.0, bottom)));
    fills.extend(lines);
    fills.extend(texts);
    Drawing { prims: fills, errors: Vec::new(), frame: None }
}

/// The sheets laid out on pages, each page's table under its ink. Also whether pages were left
/// out (more than [`MAX_PAGES`]).
pub fn pages(sheets: &[Sheet]) -> (Vec<Page>, bool) {
    let avail = vec2(PAGE_W - 2.0 * MARGIN, PAGE_H - 2.0 * MARGIN);
    let mut pages = Vec::new();
    for sh in sheets {
        if sh.rows.is_empty() || sh.cols.is_empty() {
            continue;
        }
        let nw = numbers_width(sh.rows.iter().map(|r| r.0).max().unwrap_or(1));
        let total: f32 = sh.cols.iter().map(|c| c.1).sum();
        let k = if nw + total <= avail.x { 1.0 } else { (avail.x / (nw + total)).max(MIN_SCALE) };
        let room = avail.x / k - nw;
        // Columns in groups that fit across a page.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut cur: Vec<usize> = Vec::new();
        let mut used = 0.0;
        for (i, c) in sh.cols.iter().enumerate() {
            let w = c.1.min(room);
            if !cur.is_empty() && used + w > room + 0.01 {
                groups.push(std::mem::take(&mut cur));
                used = 0.0;
            }
            cur.push(i);
            used += w;
        }
        groups.push(cur);
        let per_page = ((avail.y / k - TITLE_H - HEAD_H) / ROW_H).floor().max(1.0) as usize;
        for g in &groups {
            for chunk in sh.rows.chunks(per_page) {
                if pages.len() >= MAX_PAGES {
                    return (pages, true);
                }
                let cols: Vec<(u32, f32)> = g.iter().map(|&i| (sh.cols[i].0, sh.cols[i].1.min(room))).collect();
                let rows: Vec<(u32, Vec<Cell>)> = chunk
                    .iter()
                    .map(|(num, cells)| {
                        let row = g
                            .iter()
                            .enumerate()
                            .map(|(j, &i)| {
                                let mut c = cells.get(i).cloned().unwrap_or_default();
                                c.span = c.span.min((g.len() - j) as u16);
                                c
                            })
                            .collect();
                        (*num, row)
                    })
                    .collect();
                let (c0, c1) = (cols[0].0, cols[cols.len() - 1].0);
                let (r0, r1) = (rows[0].0, rows[rows.len() - 1].0);
                let title = format!("{} \u{00b7} {}{}:{}{}", sh.name, column_name(c0), r0, column_name(c1), r1);
                let table = Table { title, cols, rows };
                let size = table.size() * k;
                let pic = Picture { id: new_id(), x: MARGIN, y: MARGIN, w: size.x, h: size.y, diagram: None, text: None, table: Some(Box::new(table)) };
                pages.push(Page { background: Some(pic), ..Default::default() });
            }
        }
    }
    (pages, false)
}

/// Whether Pen Notes reads this kind of spreadsheet file (by its name).
pub fn is_spreadsheet(name: &str) -> bool {
    matches!(extension(name).as_str(), "xlsx" | "xlsm" | "ods" | "csv" | "tsv")
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// A spreadsheet file read into its sheets (the empty ones left out).
pub fn read(name: &str, bytes: Vec<u8>) -> Result<Vec<Sheet>, String> {
    let sheets = match extension(name).as_str() {
        "csv" => csv(&bytes, None),
        "tsv" => csv(&bytes, Some('\t')),
        _ if zip::is_zip(&bytes) => {
            let mut a = zip::Archive::from_bytes(bytes).map_err(|_| "This spreadsheet is damaged.".to_owned())?;
            if a.find("xl/workbook.xml").is_some() {
                xlsx(&mut a)?
            } else if a.find("content.xml").is_some() {
                ods(&mut a)?
            } else {
                return Err("This isn't an Excel or OpenDocument spreadsheet.".into());
            }
        }
        "xlsx" | "xlsm" | "ods" => return Err("This spreadsheet is damaged.".into()),
        _ => csv(&bytes, None),
    };
    let mut sheets: Vec<Sheet> = sheets.into_iter().filter(|s| !s.rows.is_empty() && !s.cols.is_empty()).collect();
    if matches!(extension(name).as_str(), "csv" | "tsv") {
        // Text files have no sheet names: the file's own name instead.
        for s in &mut sheets {
            s.name = crate::import::stem(name);
        }
    }
    if sheets.is_empty() {
        return Err("The spreadsheet is empty.".into());
    }
    Ok(sheets)
}

// ------------------------------------------------------------------ cells to a sheet

/// What's read from a sheet before it's laid out.
#[derive(Default)]
struct Raw {
    name: String,
    /// (row from 1, column from 0, cell)
    cells: Vec<(u32, u32, Cell)>,
    /// Widths (points) of the columns that have their own; others are `default_w`.
    widths: HashMap<u32, f32>,
    default_w: f32,
    hidden_cols: HashSet<u32>,
    hidden_rows: HashSet<u32>,
    /// (first row, first column, last row, last column)
    merges: Vec<(u32, u32, u32, u32)>,
    cut: bool,
}

impl Raw {
    /// The rows and columns from the first to the last that have something in them, the hidden
    /// ones left out.
    fn into_sheet(mut self) -> Sheet {
        let empty = Sheet { name: self.name.clone(), cols: Vec::new(), rows: Vec::new(), cut: self.cut };
        self.cells.retain(|(_, _, c)| !c.text.trim().is_empty());
        if self.cells.is_empty() {
            return empty;
        }
        let r0 = self.cells.iter().map(|c| c.0).min().unwrap_or(1);
        let mut r1 = self.cells.iter().map(|c| c.0).max().unwrap_or(1);
        let c0 = self.cells.iter().map(|c| c.1).min().unwrap_or(0);
        let mut c1 = self.cells.iter().map(|c| c.1).max().unwrap_or(0);
        // A merged title reaches as far right as it's merged.
        let filled: HashSet<(u32, u32)> = self.cells.iter().map(|c| (c.0, c.1)).collect();
        for &(ra, ca, _, cb) in &self.merges {
            if filled.contains(&(ra, ca)) {
                c1 = c1.max(cb.min(c0 + MAX_COLS - 1));
            }
        }
        let cols: Vec<(u32, f32)> = (c0..=c1)
            .filter(|c| !self.hidden_cols.contains(c))
            .map(|c| (c, self.widths.get(&c).copied().unwrap_or(self.default_w).clamp(12.0, 420.0)))
            .collect();
        if cols.is_empty() {
            return empty;
        }
        let mut cut = self.cut;
        let most_rows = (MAX_CELLS / cols.len()).max(1) as u32;
        if r1 - r0 + 1 > most_rows {
            r1 = r0 + most_rows - 1;
            cut = true;
        }
        let row_nums: Vec<u32> = (r0..=r1).filter(|r| !self.hidden_rows.contains(r)).collect();
        let col_at: HashMap<u32, usize> = cols.iter().enumerate().map(|(i, c)| (c.0, i)).collect();
        let row_at: HashMap<u32, usize> = row_nums.iter().enumerate().map(|(i, r)| (*r, i)).collect();
        let mut rows: Vec<(u32, Vec<Cell>)> = row_nums.iter().map(|r| (*r, vec![Cell::default(); cols.len()])).collect();
        for (r, c, cell) in self.cells {
            if let (Some(&ri), Some(&ci)) = (row_at.get(&r), col_at.get(&c)) {
                rows[ri].1[ci] = cell;
            }
        }
        for (ra, ca, _, cb) in self.merges {
            if let (Some(&ri), Some(&ci)) = (row_at.get(&ra), col_at.get(&ca)) {
                let span = (ca..=cb).filter(|c| col_at.contains_key(c)).count().max(1);
                rows[ri].1[ci].span = span.min(u16::MAX as usize) as u16;
            }
        }
        Sheet { name: self.name, cols, rows, cut }
    }
}

// ------------------------------------------------------------------ Excel

/// Excel's column width (in characters of its usual font) in points.
fn excel_width(chars: f32) -> f32 {
    if chars <= 0.0 {
        return 0.0;
    }
    (chars * 7.0 + 5.0).floor() * 0.75
}

/// How Excel shows a cell: (number format, alignment set in the style).
struct Styles {
    xfs: Vec<(u32, Option<u8>)>,
    formats: HashMap<u32, String>,
}

impl Styles {
    fn read(a: &mut zip::Archive) -> Styles {
        let mut st = Styles { xfs: Vec::new(), formats: HashMap::new() };
        let Some(doc) = a.find("xl/styles.xml").and_then(|i| a.read(i).ok()).and_then(|b| xml::parse(&b).ok()) else { return st };
        if let Some(fmts) = doc.child("numFmts") {
            for f in fmts.elements().filter(|e| e.name == "numFmt") {
                if let (Some(id), Some(code)) = (f.attr("numFmtId").and_then(|v| v.parse().ok()), f.attr("formatCode")) {
                    st.formats.insert(id, code.to_owned());
                }
            }
        }
        if let Some(xfs) = doc.child("cellXfs") {
            for xf in xfs.elements().filter(|e| e.name == "xf") {
                let fmt = xf.attr("numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0);
                let align = xf.child("alignment").and_then(|a| a.attr("horizontal")).and_then(|h| match h {
                    "left" | "fill" | "justify" | "distributed" => Some(LEFT),
                    "right" => Some(RIGHT),
                    "center" | "centerContinuous" => Some(CENTRE),
                    _ => None,
                });
                st.xfs.push((fmt, align));
            }
        }
        st
    }

    fn code(&self, style: usize) -> (String, Option<u8>) {
        let (id, align) = self.xfs.get(style).copied().unwrap_or((0, None));
        let code = self.formats.get(&id).cloned().or_else(|| builtin_format(id).map(str::to_owned)).unwrap_or_else(|| "General".to_owned());
        (code, align)
    }
}

/// Excel's built-in number formats (the ones that depend on the computer's language are given
/// one fixed form).
fn builtin_format(id: u32) -> Option<&'static str> {
    Some(match id {
        0 | 12 | 13 => "General",
        1 => "0",
        2 => "0.00",
        3 | 5 | 6 | 37 | 38 => "#,##0",
        4 | 7 | 8 | 39 | 40 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        14 | 27..=36 | 50..=58 => "yyyy-mm-dd",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy-mm-dd h:mm",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

fn xlsx(a: &mut zip::Archive) -> Result<Vec<Sheet>, String> {
    let wb = xml::parse(&a.read(a.find("xl/workbook.xml").ok_or("This isn't an Excel workbook.")?)?)?;
    let date1904 = wb.child("workbookPr").and_then(|e| e.attr("date1904")).is_some_and(|v| v == "1" || v == "true");
    let rels: HashMap<String, String> = a
        .find("xl/_rels/workbook.xml.rels")
        .and_then(|i| a.read(i).ok())
        .and_then(|b| xml::parse(&b).ok())
        .map(|r| r.elements().filter(|e| e.name == "Relationship").filter_map(|e| Some((e.attr("Id")?.to_owned(), e.attr("Target")?.to_owned()))).collect())
        .unwrap_or_default();
    let strings = shared_strings(a)?;
    let styles = Styles::read(a);
    let mut out = Vec::new();
    let Some(list) = wb.child("sheets") else { return Ok(out) };
    for (k, sh) in list.elements().filter(|e| e.name == "sheet").enumerate() {
        if sh.attr("state").is_some_and(|s| s != "visible") {
            continue;
        }
        let name = sh.attr("name").unwrap_or("Sheet").to_owned();
        let target = sh.attr("id").and_then(|id| rels.get(id)).cloned().unwrap_or_else(|| format!("worksheets/sheet{}.xml", k + 1));
        let path = match target.strip_prefix('/') {
            Some(abs) => abs.to_owned(),
            None => format!("xl/{}", target.trim_start_matches("./")),
        };
        // Chart sheets and the like have no cells.
        let Some(i) = a.find(&path) else { continue };
        let bytes = a.read(i)?;
        let mut raw = worksheet(&bytes, &strings, &styles, date1904)?;
        raw.name = name;
        out.push(raw.into_sheet());
    }
    Ok(out)
}

/// The workbook's shared texts, in order (phonetic guides left out).
fn shared_strings(a: &mut zip::Archive) -> Result<Vec<String>, String> {
    let mut strings = Vec::new();
    let Some(i) = a.find("xl/sharedStrings.xml") else { return Ok(strings) };
    let bytes = a.read(i)?;
    let (mut cur, mut in_t, mut phonetic) = (String::new(), false, 0);
    xml::stream(&bytes, |st| {
        match st {
            Step::Open("si", _) => cur.clear(),
            Step::Close("si") => strings.push(std::mem::take(&mut cur)),
            Step::Open("rPh", _) => phonetic += 1,
            Step::Close("rPh") => phonetic -= 1,
            Step::Open("t", _) => in_t = true,
            Step::Close("t") => in_t = false,
            Step::Text(t) if in_t && phonetic == 0 => cur.push_str(t),
            _ => {}
        }
        true
    })?;
    Ok(strings)
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn yes(v: Option<&str>) -> bool {
    matches!(v, Some("1") | Some("true"))
}

/// One worksheet, read as it goes.
fn worksheet(bytes: &[u8], strings: &[String], styles: &Styles, date1904: bool) -> Result<Raw, String> {
    let mut raw = Raw { default_w: excel_width(8.43), ..Default::default() };
    let (mut row, mut col) = (0u32, 0u32);
    let (mut kind, mut style) = (String::new(), 0usize);
    let (mut v, mut inline) = (String::new(), String::new());
    let (mut in_v, mut in_is, mut in_t, mut phonetic) = (false, false, false, 0);
    xml::stream(bytes, |st| {
        match st {
            Step::Open("sheetFormatPr", a) => {
                if let Some(w) = attr(a, "defaultColWidth").and_then(|w| w.parse::<f32>().ok()) {
                    raw.default_w = excel_width(w);
                } else if let Some(b) = attr(a, "baseColWidth").and_then(|w| w.parse::<f32>().ok()) {
                    raw.default_w = excel_width(b + 0.43);
                }
            }
            Step::Open("col", a) => {
                let min = attr(a, "min").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).max(1);
                let max = attr(a, "max").and_then(|v| v.parse::<u32>().ok()).unwrap_or(min).clamp(min, min + MAX_COLS * 2);
                let w = attr(a, "width").and_then(|v| v.parse::<f32>().ok());
                for c in min - 1..max {
                    if yes(attr(a, "hidden")) || w == Some(0.0) {
                        raw.hidden_cols.insert(c);
                    } else if let Some(w) = w {
                        raw.widths.insert(c, excel_width(w));
                    }
                }
            }
            Step::Open("row", a) => {
                row = attr(a, "r").and_then(|v| v.parse().ok()).unwrap_or(row + 1);
                col = 0;
                if row > MAX_ROWS {
                    raw.cut = true;
                    return false;
                }
                if yes(attr(a, "hidden")) {
                    raw.hidden_rows.insert(row);
                }
            }
            Step::Open("c", a) => {
                match attr(a, "r").and_then(cell_ref) {
                    Some((r, c)) => (row, col) = (r.max(row), c),
                    None => col += 1,
                }
                kind = attr(a, "t").unwrap_or("n").to_owned();
                style = attr(a, "s").and_then(|v| v.parse().ok()).unwrap_or(0);
                v.clear();
                inline.clear();
            }
            Step::Open("v", _) => in_v = true,
            Step::Close("v") => in_v = false,
            Step::Open("is", _) => in_is = true,
            Step::Close("is") => in_is = false,
            Step::Open("rPh", _) => phonetic += 1,
            Step::Close("rPh") => phonetic -= 1,
            Step::Open("t", _) => in_t = true,
            Step::Close("t") => in_t = false,
            Step::Text(t) if in_v => v.push_str(t),
            Step::Text(t) if in_is && in_t && phonetic == 0 => inline.push_str(t),
            Step::Close("c") => {
                if col < MAX_COLS {
                    let (code, align) = styles.code(style);
                    let mut cell = match kind.as_str() {
                        "s" => Cell::text(v.trim().parse::<usize>().ok().and_then(|i| strings.get(i)).cloned().unwrap_or_default()),
                        "inlineStr" => Cell::text(std::mem::take(&mut inline)),
                        "str" => Cell::text(v.clone()),
                        "b" => Cell { text: if v.trim() == "1" { "TRUE" } else { "FALSE" }.into(), align: CENTRE, ..Default::default() },
                        "e" => Cell { text: v.clone(), align: CENTRE, ..Default::default() },
                        "d" => Cell::number(v.replace('T', " ").trim_end_matches("00:00:00").trim().to_owned()),
                        _ => match v.trim().parse::<f64>() {
                            // Formatted as text: the digits as typed, on the left.
                            Ok(_) if code.contains('@') && !code.contains('0') => Cell::text(v.trim().to_owned()),
                            Ok(x) => Cell::number(format_number(x, &code, date1904)),
                            Err(_) => Cell::text(v.clone()),
                        },
                    };
                    if let Some(al) = align {
                        cell.align = al;
                    }
                    cell.text = tidy(&cell.text);
                    if !cell.text.is_empty() {
                        raw.cells.push((row, col, cell));
                        if raw.cells.len() >= MAX_CELLS {
                            raw.cut = true;
                            return false;
                        }
                    }
                }
            }
            Step::Open("mergeCell", a) => {
                if let Some((p, q)) = attr(a, "ref").and_then(|r| r.split_once(':')) {
                    if let (Some((ra, ca)), Some((rb, cb))) = (cell_ref(p), cell_ref(q)) {
                        raw.merges.push((ra.min(rb), ca.min(cb), ra.max(rb), ca.max(cb)));
                    }
                }
            }
            _ => {}
        }
        true
    })?;
    Ok(raw)
}

// ------------------------------------------------------------------ number formats

/// The parts of a format for positive numbers, negative ones, zero and text.
fn sections(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted, mut bracket, mut escaped) = (0, false, false, false);
    for (i, ch) in code.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if !quoted => escaped = true,
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            ';' if !quoted && !bracket => {
                out.push(&code[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&code[start..]);
    out
}

/// A format's bracketed parts: a currency (`[$€-410]`) becomes its symbol in quotes, an elapsed
/// time (`[h]`) stays, colours and conditions go.
fn without_brackets(sec: &str) -> String {
    let mut out = String::new();
    let mut rest = sec;
    while let Some(i) = rest.find('[') {
        // Not inside quotes: count the quotes before it.
        let before = &rest[..i];
        if before.matches('"').count() % 2 == 1 {
            let Some(q) = rest[i..].find('"') else { break };
            out.push_str(&rest[..i + q + 1]);
            rest = &rest[i + q + 1..];
            continue;
        }
        out.push_str(before);
        let Some(j) = rest[i..].find(']') else {
            rest = "";
            break;
        };
        let inner = &rest[i + 1..i + j];
        if let Some(cur) = inner.strip_prefix('$') {
            let sym = cur.split('-').next().unwrap_or("");
            if !sym.is_empty() {
                out.push('"');
                out.push_str(sym);
                out.push('"');
            }
        } else if inner.chars().all(|c| matches!(c.to_ascii_lowercase(), 'h' | 'm' | 's')) && !inner.is_empty() {
            out.push('[');
            out.push_str(inner);
            out.push(']');
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether a format shows a date or time.
fn is_date(sec: &str) -> bool {
    let (mut quoted, mut escaped) = (false, false);
    for ch in sec.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            c if !quoted && matches!(c.to_ascii_lowercase(), 'y' | 'd' | 'h' | 's' | 'm') => return true,
            _ => {}
        }
    }
    false
}

/// `x` rounded to `d` decimals, the way Excel does (halves away from zero, after smoothing the
/// tiny errors of binary fractions).
fn round_to(x: f64, d: usize) -> f64 {
    let p = 10f64.powi(d as i32);
    let mut s = x * p;
    if s.abs() < 1e9 {
        s = (s * 1e6).round() / 1e6;
    }
    s.round() / p
}

/// Digits with a comma every three.
fn thousands(int: &str) -> String {
    let b = int.as_bytes();
    let mut out = String::new();
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c as char);
    }
    out
}

/// Excel's "General": whole numbers as they are, others with up to ten digits, very big or
/// small ones as 1.23E+12.
pub fn general(v: f64) -> String {
    if !v.is_finite() {
        return "#NUM!".into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-9..1e11).contains(&a) {
        return scientific(v, 5, 2, true);
    }
    let int_digits = (a.log10().floor() as i32 + 1).max(1);
    let d = (10 - int_digits).clamp(0, 10) as usize;
    let s = format!("{:.*}", d, round_to(v, d));
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// `v` as 1.23E+05: `d` decimals (trailing zeros dropped when `trim`), at least `e` exponent
/// digits.
fn scientific(v: f64, d: usize, e: usize, trim: bool) -> String {
    let s = format!("{:.*e}", d, v);
    let (m, x) = s.split_once('e').unwrap_or((&s, "0"));
    let m = if trim && m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
    let x: i32 = x.parse().unwrap_or(0);
    format!("{m}E{}{:0w$}", if x < 0 { '-' } else { '+' }, x.abs(), w = e)
}

/// A number shown with an Excel number format code.
pub fn format_number(v: f64, code: &str, date1904: bool) -> String {
    let secs = sections(code);
    let (which, x) = if v < 0.0 && secs.len() >= 2 {
        (1, -v)
    } else if v == 0.0 && secs.len() >= 3 {
        (2, v)
    } else {
        (0, v)
    };
    let sec = without_brackets(secs[which]);
    if sec.to_ascii_lowercase().contains("general") {
        let g = if which == 1 { general(x) } else { general(v) };
        return sec.to_ascii_lowercase().replacen("general", &g, 1).replace('"', "");
    }
    if sec.trim().is_empty() {
        // An empty part hides the value.
        return String::new();
    }
    if is_date(&sec) {
        return format_date(x, &sec, date1904);
    }
    // Literal text around the digits, and the digits' pattern.
    let (mut prefix, mut suffix, mut pattern) = (String::new(), String::new(), String::new());
    let mut percent = false;
    let mut chars = sec.chars().peekable();
    let push = |s: &str, pattern: &String, prefix: &mut String, suffix: &mut String| if pattern.is_empty() { prefix.push_str(s) } else { suffix.push_str(s) };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut lit = String::new();
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                    lit.push(d);
                }
                push(&lit, &pattern, &mut prefix, &mut suffix);
            }
            '\\' => {
                if let Some(d) = chars.next() {
                    push(&d.to_string(), &pattern, &mut prefix, &mut suffix);
                }
            }
            '_' => {
                chars.next();
                push(" ", &pattern, &mut prefix, &mut suffix);
            }
            '*' => {
                chars.next();
            }
            '%' => {
                percent = true;
                push("%", &pattern, &mut prefix, &mut suffix);
            }
            '0' | '#' | '?' | '.' | ',' if suffix.is_empty() || c != ',' => pattern.push(c),
            'E' | 'e' if !pattern.is_empty() && matches!(chars.peek(), Some('+') | Some('-')) => {
                pattern.push('E');
                pattern.push(chars.next().unwrap_or('+'));
                while let Some('0' | '#') = chars.peek() {
                    pattern.push(chars.next().unwrap_or('0'));
                }
            }
            '@' => {}
            c => push(&c.to_string(), &pattern, &mut prefix, &mut suffix),
        }
    }
    let neg = v < 0.0 && which == 0;
    let sign = if neg { "-" } else { "" };
    if pattern.is_empty() {
        return format!("{sign}{prefix}{suffix}");
    }
    let mut x = x.abs();
    if percent {
        x *= 100.0;
    }
    let (mantissa, exponent) = match pattern.find('E') {
        Some(i) => (&pattern[..i], Some(pattern[i + 2..].len().max(1))),
        None => (pattern.as_str(), None),
    };
    // Commas after the last digit divide by a thousand each.
    let trimmed = mantissa.trim_end_matches(',');
    for _ in 0..mantissa.len() - trimmed.len() {
        x /= 1000.0;
    }
    let (int_pat, frac_pat) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    let grouped = int_pat.contains(',');
    let decimals = frac_pat.chars().filter(|c| matches!(c, '0' | '#' | '?')).count();
    let min_decimals = frac_pat.chars().filter(|c| *c == '0').count();
    let body = if let Some(e) = exponent {
        scientific(x, decimals, e, false)
    } else {
        let s = format!("{:.*}", decimals, round_to(x, decimals));
        let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
        let mut frac = frac.to_owned();
        while frac.len() > min_decimals && frac.ends_with('0') {
            frac.pop();
        }
        let int = if int == "0" && !int_pat.contains('0') { String::new() } else if grouped { thousands(int) } else { int.to_owned() };
        if frac.is_empty() { int } else { format!("{int}.{frac}") }
    };
    let zero = body.chars().all(|c| matches!(c, '0' | '.' | ','));
    let sign = if zero { "" } else { sign };
    format!("{sign}{prefix}{body}{suffix}")
}

/// A serial date (days since the start of 1900, or 1904) as (year, month, day, weekday from
/// Sunday, hour, minute, second, fraction of a second).
fn from_serial(x: f64, date1904: bool) -> (i64, u32, u32, u32, u32, u32, u32, f64) {
    let mut days = x.floor() as i64;
    let mut secs = (x - x.floor()) * 86400.0;
    if (secs - secs.round()).abs() < 1e-3 {
        secs = secs.round();
    }
    if secs >= 86400.0 {
        days += 1;
        secs -= 86400.0;
    }
    // Days since 1970-01-01. Excel counts a 29 February 1900 that never was.
    let unix = if date1904 {
        days - 24107
    } else if days >= 61 {
        days - 25569
    } else {
        days - 25568
    };
    let z = unix + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    let wd = (unix + 4).rem_euclid(7) as u32;
    let whole = secs.floor();
    let s = whole as u32;
    (y, m, d, wd, s / 3600, s / 60 % 60, s % 60, secs - whole)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Lit(String),
    Year(usize),
    /// Month, or minutes when next to hours or seconds.
    M(usize),
    Day(usize),
    Hour(usize),
    Sec(usize),
    /// [h], [m], [s]: time that runs past a day.
    Elapsed(char),
    AmPm(bool),
    /// Tenths, hundredths… of a second.
    Frac(usize),
}

/// A serial date and time shown with a date format ("dd/mm/yyyy", "h:mm AM/PM"…).
fn format_date(x: f64, sec: &str, date1904: bool) -> String {
    let mut toks = Vec::new();
    let chars: Vec<char> = sec.chars().collect();
    let mut i = 0;
    let lit = |toks: &mut Vec<Tok>, s: &str| match toks.last_mut() {
        Some(Tok::Lit(l)) => l.push_str(s),
        _ => toks.push(Tok::Lit(s.to_owned())),
    };
    while i < chars.len() {
        let c = chars[i];
        let lower = c.to_ascii_lowercase();
        let run = chars[i..].iter().take_while(|d| d.to_ascii_lowercase() == lower).count();
        let upper: String = chars[i..].iter().take(5).collect::<String>().to_ascii_uppercase();
        match lower {
            '"' => {
                let end = chars[i + 1..].iter().position(|d| *d == '"').map(|p| i + 1 + p).unwrap_or(chars.len());
                lit(&mut toks, &chars[i + 1..end].iter().collect::<String>());
                i = end + 1;
                continue;
            }
            '\\' => {
                if let Some(d) = chars.get(i + 1) {
                    lit(&mut toks, &d.to_string());
                }
                i += 2;
                continue;
            }
            '[' => {
                let end = chars[i..].iter().position(|d| *d == ']').map(|p| i + p).unwrap_or(chars.len());
                if let Some(u) = chars.get(i + 1) {
                    toks.push(Tok::Elapsed(u.to_ascii_lowercase()));
                }
                i = end + 1;
                continue;
            }
            'y' => toks.push(Tok::Year(run)),
            'm' => toks.push(Tok::M(run)),
            'd' => toks.push(Tok::Day(run)),
            'h' => toks.push(Tok::Hour(run)),
            's' => toks.push(Tok::Sec(run)),
            'a' if upper.starts_with("AM/PM") => {
                toks.push(Tok::AmPm(true));
                i += 5;
                continue;
            }
            'a' if upper.starts_with("A/P") => {
                toks.push(Tok::AmPm(false));
                i += 3;
                continue;
            }
            '.' if chars.get(i + 1) == Some(&'0') => {
                let n = chars[i + 1..].iter().take_while(|d| **d == '0').count();
                toks.push(Tok::Frac(n));
                i += 1 + n;
                continue;
            }
            '_' => {
                lit(&mut toks, " ");
                i += 2;
                continue;
            }
            '*' => {
                i += 2;
                continue;
            }
            _ => {
                lit(&mut toks, &c.to_string());
                i += 1;
                continue;
            }
        }
        i += run;
    }
    let (y, mo, d, wd, hh, mi, ss, frac) = from_serial(x, date1904);
    let twelve = toks.iter().any(|t| matches!(t, Tok::AmPm(_)));
    let mut out = String::new();
    let units: Vec<usize> = (0..toks.len()).filter(|&k| !matches!(toks[k], Tok::Lit(_))).collect();
    for (pos, &k) in units.iter().enumerate() {
        // Literal text before this part.
        let from = if pos == 0 { 0 } else { units[pos - 1] + 1 };
        for t in &toks[from..k] {
            if let Tok::Lit(l) = t {
                out.push_str(l);
            }
        }
        let prev = pos.checked_sub(1).map(|p| &toks[units[p]]);
        let next = units.get(pos + 1).map(|&n| &toks[n]);
        match &toks[k] {
            Tok::Year(n) => out.push_str(&if *n <= 2 { format!("{:02}", y.rem_euclid(100)) } else { y.to_string() }),
            Tok::M(n) if *n <= 2 && (matches!(prev, Some(Tok::Hour(_)) | Some(Tok::Elapsed('h'))) || matches!(next, Some(Tok::Sec(_)) | Some(Tok::Elapsed('s')))) => {
                out.push_str(&if *n == 2 { format!("{mi:02}") } else { mi.to_string() });
            }
            Tok::M(n) => out.push_str(&match n {
                1 => mo.to_string(),
                2 => format!("{mo:02}"),
                3 => MONTHS[(mo as usize + 11) % 12][..3].to_owned(),
                5 => MONTHS[(mo as usize + 11) % 12][..1].to_owned(),
                _ => MONTHS[(mo as usize + 11) % 12].to_owned(),
            }),
            Tok::Day(n) => out.push_str(&match n {
                1 => d.to_string(),
                2 => format!("{d:02}"),
                3 => DAYS[wd as usize % 7][..3].to_owned(),
                _ => DAYS[wd as usize % 7].to_owned(),
            }),
            Tok::Hour(n) => {
                let h = if twelve { (hh + 11) % 12 + 1 } else { hh };
                out.push_str(&if *n >= 2 { format!("{h:02}") } else { h.to_string() });
            }
            Tok::Sec(n) => out.push_str(&if *n >= 2 { format!("{ss:02}") } else { ss.to_string() }),
            Tok::Elapsed(u) => {
                let total = (x * 86400.0).round().max(0.0) as u64;
                out.push_str(&match u {
                    'h' => (total / 3600).to_string(),
                    'm' => (total / 60).to_string(),
                    _ => total.to_string(),
                });
            }
            Tok::AmPm(full) => out.push_str(match (hh < 12, full) {
                (true, true) => "AM",
                (false, true) => "PM",
                (true, false) => "A",
                (false, false) => "P",
            }),
            Tok::Frac(n) => {
                let f = format!("{:.*}", n, frac);
                out.push_str(f.trim_start_matches('0'));
            }
            Tok::Lit(_) => {}
        }
    }
    let from = units.last().map(|k| k + 1).unwrap_or(0);
    for t in &toks[from..] {
        if let Tok::Lit(l) = t {
            out.push_str(l);
        }
    }
    out
}

// ------------------------------------------------------------------ OpenDocument

/// A length in an OpenDocument file ("2.258cm", "0.889in", "64pt") in points.
fn length_pt(s: &str) -> Option<f32> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (n, unit) = s.split_at(split);
    let n: f32 = n.parse().ok()?;
    Some(match unit {
        "cm" => n * 72.0 / 2.54,
        "mm" => n * 72.0 / 25.4,
        "in" => n * 72.0,
        "pc" => n * 12.0,
        "px" => n * 0.75,
        _ => n,
    })
}

fn ods(a: &mut zip::Archive) -> Result<Vec<Sheet>, String> {
    let bytes = a.read(a.find("content.xml").ok_or("This isn't an OpenDocument spreadsheet.")?)?;
    let mut sheets = Vec::new();
    let mut col_styles: HashMap<String, f32> = HashMap::new();
    let mut style: Option<String> = None;
    let mut raw: Option<Raw> = None;
    let (mut row, mut col) = (1u32, 0u32);
    let (mut row_rep, mut row_hidden) = (1u32, false);
    let mut row_cells: Vec<(u32, Cell)> = Vec::new();
    // The cell being read: its text, how often it repeats, whether it's hidden under a merge,
    // how many paragraphs it has had.
    let mut cell: Option<(Cell, u32, bool, usize)> = None;
    // Inside a comment on a cell (not the cell's text).
    let mut note = 0u32;
    let mut ncols = 0u32;
    xml::stream(&bytes, |st| {
        match st {
            Step::Open("style", a) if attr(a, "family") == Some("table-column") => style = attr(a, "name").map(str::to_owned),
            Step::Close("style") => style = None,
            Step::Open("table-column-properties", a) => {
                if let (Some(name), Some(w)) = (&style, attr(a, "column-width").and_then(length_pt)) {
                    col_styles.insert(name.clone(), w);
                }
            }
            Step::Open("table", a) => {
                raw = Some(Raw { name: attr(a, "name").unwrap_or("Sheet").to_owned(), default_w: 64.0, ..Default::default() });
                (row, ncols) = (1, 0);
            }
            Step::Close("table") => {
                if let Some(r) = raw.take() {
                    sheets.push(r.into_sheet());
                }
            }
            Step::Open("table-column", a) => {
                if let Some(r) = raw.as_mut() {
                    let rep = attr(a, "number-columns-repeated").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).max(1);
                    let w = attr(a, "style-name").and_then(|s| col_styles.get(s)).copied();
                    let hidden = attr(a, "visibility").is_some_and(|v| v != "visible");
                    for c in ncols..(ncols + rep).min(MAX_COLS) {
                        if hidden {
                            r.hidden_cols.insert(c);
                        } else if let Some(w) = w {
                            r.widths.insert(c, w);
                        }
                    }
                    ncols = ncols.saturating_add(rep);
                }
            }
            Step::Open("table-row", a) => {
                row_rep = attr(a, "number-rows-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                row_hidden = attr(a, "visibility").is_some_and(|v| v != "visible");
                col = 0;
                row_cells.clear();
            }
            Step::Close("table-row") => {
                if let Some(r) = raw.as_mut() {
                    if !row_cells.is_empty() {
                        for k in 0..row_rep {
                            let at = row.saturating_add(k);
                            if at > MAX_ROWS || r.cells.len() >= MAX_CELLS {
                                r.cut = true;
                                break;
                            }
                            if row_hidden {
                                r.hidden_rows.insert(at);
                            }
                            r.cells.extend(row_cells.iter().map(|(c, cell)| (at, *c, cell.clone())));
                        }
                    }
                }
                row = row.saturating_add(row_rep);
            }
            Step::Open(name @ ("table-cell" | "covered-table-cell"), a) => {
                let rep = attr(a, "number-columns-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                let mut c = Cell::default();
                match attr(a, "value-type") {
                    Some("float" | "percentage" | "currency" | "date" | "time") => (c.align, c.number) = (RIGHT, true),
                    Some("boolean") => c.align = CENTRE,
                    _ => {}
                }
                let span: u32 = attr(a, "number-columns-spanned").and_then(|v| v.parse().ok()).unwrap_or(1);
                if span > 1 {
                    if let Some(r) = raw.as_mut() {
                        let rows: u32 = attr(a, "number-rows-spanned").and_then(|v| v.parse().ok()).unwrap_or(1);
                        r.merges.push((row, col, row + rows.max(1) - 1, col + span - 1));
                    }
                }
                cell = Some((c, rep, name == "covered-table-cell", 0));
            }
            Step::Close("table-cell" | "covered-table-cell") => {
                if let Some((mut c, rep, covered, _)) = cell.take() {
                    c.text = tidy(c.text.trim());
                    if !covered && !c.text.is_empty() {
                        for k in 0..rep.min(MAX_COLS) {
                            if col + k < MAX_COLS {
                                row_cells.push((col + k, c.clone()));
                            }
                        }
                    }
                    col = col.saturating_add(rep);
                }
            }
            Step::Open("p", _) if note == 0 => {
                if let Some((c, _, _, paras)) = cell.as_mut() {
                    if *paras > 0 {
                        c.text.push(' ');
                    }
                    *paras += 1;
                }
            }
            Step::Open("s", a) if note == 0 => {
                if let Some((c, ..)) = cell.as_mut() {
                    let n: usize = attr(a, "c").and_then(|v| v.parse().ok()).unwrap_or(1);
                    c.text.push_str(&" ".repeat(n.min(40)));
                }
            }
            Step::Open("tab" | "line-break", _) if note == 0 => {
                if let Some((c, ..)) = cell.as_mut() {
                    c.text.push(' ');
                }
            }
            // Comments on a cell aren't its text.
            Step::Open("annotation", _) => note += 1,
            Step::Close("annotation") => note = note.saturating_sub(1),
            Step::Text(t) if note == 0 => {
                if let Some((c, ..)) = cell.as_mut() {
                    c.text.push_str(t);
                }
            }
            _ => {}
        }
        true
    })?;
    Ok(sheets)
}

// ------------------------------------------------------------------ CSV

/// The separator a CSV file most likely uses: the one found the same number of times (and at
/// least once) on most of its first lines.
fn guess_separator(text: &str) -> char {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(20).collect();
    let mut best = (',', 0usize);
    for sep in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| split_line(l, sep).len() - 1).collect();
        let Some(&first) = counts.first() else { continue };
        if first == 0 {
            continue;
        }
        let same = counts.iter().filter(|&&c| c == first).count();
        if same > best.1 {
            best = (sep, same);
        }
    }
    best.0
}

fn split_line(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                out.last_mut().unwrap().push('"');
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// The records of a CSV text (a quoted field may run over several lines).
fn records(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut pending = String::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !pending.is_empty() {
            pending.push(' ');
        }
        pending.push_str(line);
        if pending.matches('"').count() % 2 == 1 {
            continue;
        }
        out.push(split_line(&pending, sep));
        pending.clear();
        if out.len() as u32 >= MAX_ROWS {
            break;
        }
    }
    if !pending.is_empty() {
        out.push(split_line(&pending, sep));
    }
    while out.last().is_some_and(|r| r.iter().all(|f| f.trim().is_empty())) {
        out.pop();
    }
    out
}

/// Whether a field is a number (with "," as the decimal point where ";" separates fields).
fn looks_numeric(s: &str, sep: char) -> bool {
    let t = s.trim().trim_end_matches('%').trim_start_matches(['$', '\u{20ac}', '\u{a3}']).trim();
    let t = if sep == ';' { t.replace('.', "").replace(',', ".") } else { t.replace(',', "") };
    !t.is_empty() && t.parse::<f64>().is_ok()
}

fn csv(bytes: &[u8], sep: Option<char>) -> Vec<Sheet> {
    let text = crate::import::notes::decode_text(bytes);
    let sep = sep.unwrap_or_else(|| guess_separator(&text));
    let recs = records(&text, sep);
    let mut raw = Raw { name: "Sheet".into(), default_w: 64.0, cut: recs.len() as u32 >= MAX_ROWS, ..Default::default() };
    let mut widest: HashMap<u32, f32> = HashMap::new();
    for (r, rec) in recs.iter().enumerate() {
        for (c, f) in rec.iter().enumerate().take(MAX_COLS as usize) {
            let t = f.trim();
            if t.is_empty() {
                continue;
            }
            let t = tidy(t);
            let cell = if looks_numeric(&t, sep) { Cell::number(t.clone()) } else { Cell::text(t.clone()) };
            let w = widest.entry(c as u32).or_insert(0.0);
            *w = w.max(width_of(&t) + 2.0 * PAD + 2.0);
            raw.cells.push((r as u32 + 1, c as u32, cell));
        }
    }
    raw.widths = widest.into_iter().map(|(c, w)| (c, w.clamp(30.0, 240.0))).collect();
    vec![raw.into_sheet()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_letters_and_cell_names() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(701), "ZZ");
        assert_eq!(column_name(702), "AAA");
        assert_eq!(cell_ref("B12"), Some((12, 1)));
        assert_eq!(cell_ref("$AA$3"), Some((3, 26)));
        assert_eq!(cell_ref("12"), None);
    }

    #[test]
    fn numbers_look_as_in_excel() {
        assert_eq!(general(1234.0), "1234");
        assert_eq!(general(0.1 + 0.2), "0.3");
        assert_eq!(general(-2.5), "-2.5");
        assert_eq!(general(1.0 / 3.0), "0.333333333");
        assert_eq!(general(123456789012.0), "1.23457E+11");
        let f = |v: f64, code: &str| format_number(v, code, false);
        assert_eq!(f(1234.567, "#,##0.00"), "1,234.57");
        assert_eq!(f(1234.5, "#,##0"), "1,235");
        assert_eq!(f(2.675, "0.00"), "2.68");
        assert_eq!(f(0.256, "0%"), "26%");
        assert_eq!(f(0.256, "0.00%"), "25.60%");
        assert_eq!(f(-1234.5, "#,##0.00"), "-1,234.50");
        assert_eq!(f(-1234.5, "#,##0.00;(#,##0.00)"), "(1,234.50)");
        assert_eq!(f(0.0, "#,##0.00;-#,##0.00;\"-\""), "-");
        assert_eq!(f(1234.5, "[$\u{20ac}-410] #,##0.00"), "\u{20ac} 1,234.50");
        assert_eq!(f(1234.5, "\"$\"#,##0.00_);[Red]\\(\"$\"#,##0.00\\)"), "$1,234.50 ");
        assert_eq!(f(12.0, "0.0 \"kg\""), "12.0 kg");
        assert_eq!(f(12345.678, "0.00E+00"), "1.23E+04");
        assert_eq!(f(0.5, "#.##"), ".5");
        assert_eq!(f(1500000.0, "#,##0.0,,\"M\""), "1.5M");
        assert_eq!(f(42.0, "General"), "42");
    }

    #[test]
    fn dates_and_times_look_as_in_excel() {
        let f = |v: f64, code: &str| format_number(v, code, false);
        // 45000 is 15 March 2023, a Wednesday.
        assert_eq!(f(45000.0, "yyyy-mm-dd"), "2023-03-15");
        assert_eq!(f(45000.0, "dd/mm/yyyy"), "15/03/2023");
        assert_eq!(f(45000.0, "d mmm yy"), "15 Mar 23");
        assert_eq!(f(45000.0, "dddd d mmmm yyyy"), "Wednesday 15 March 2023");
        assert_eq!(f(45000.75, "h:mm"), "18:00");
        assert_eq!(f(45000.75, "h:mm AM/PM"), "6:00 PM");
        assert_eq!(f(45000.5, "yyyy-mm-dd hh:mm:ss"), "2023-03-15 12:00:00");
        assert_eq!(f(0.0625, "mm:ss"), "30:00");
        assert_eq!(f(1.5, "[h]:mm"), "36:00");
        assert_eq!(f(45000.0, "[$-410]dd/mm/yyyy;@"), "15/03/2023");
        // Before and after Excel's 29 February 1900, and the 1904 calendar.
        assert_eq!(f(1.0, "yyyy-mm-dd"), "1900-01-01");
        assert_eq!(f(61.0, "yyyy-mm-dd"), "1900-03-01");
        assert_eq!(format_number(0.0, "yyyy-mm-dd", true), "1904-01-01");
        // Built-in date formats.
        assert_eq!(f(45000.0, builtin_format(14).unwrap()), "2023-03-15");
    }

    fn xlsx_file(sheet: &str) -> Vec<u8> {
        let workbook = r#"<workbook xmlns:r="r"><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/><sheet name="Secret" sheetId="2" r:id="rId2" state="hidden"/></sheets></workbook>"#;
        let rels = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Target="worksheets/sheet2.xml"/></Relationships>"#;
        let strings = r#"<sst><si><t>Item</t></si><si><t>Cost</t></si><si><r><t>Bo</t></r><r><t>oks</t></r><rPh><t>x</t></rPh></si><si><t>Total for the year</t></si></sst>"#;
        let styles = r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="#,##0.00 &quot;&#8364;&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/><xf numFmtId="0"><alignment horizontal="center"/></xf></cellXfs></styleSheet>"##;
        zip::write_zip(
            &[
                ("xl/workbook.xml", workbook.as_bytes()),
                ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
                ("xl/sharedStrings.xml", strings.as_bytes()),
                ("xl/styles.xml", styles.as_bytes()),
                ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
                ("xl/worksheets/sheet2.xml", b"<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData></worksheet>".as_slice()),
            ],
            false,
        )
    }

    #[test]
    fn an_excel_workbook_is_read_as_it_looks() {
        let sheet = r#"<worksheet><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="20.7109375" customWidth="1"/><col min="3" max="3" width="9" hidden="1"/></cols>
            <sheetData>
              <row r="1"><c r="A1" t="s" s="3"><v>3</v></c></row>
              <row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" t="s"><v>1</v></c><c r="C2"><v>99</v></c><c r="D2" s="2"><v>45000</v></c></row>
              <row r="3"><c r="A3" t="s"><v>2</v></c><c r="B3" s="1"><f>SUM(B4:B5)</f><v>1234.5</v></c><c r="D3" t="b"><v>1</v></c></row>
              <row r="4" hidden="1"><c r="A4" t="inlineStr"><is><t>hidden</t></is></c></row>
              <row r="5"><c r="A5" t="e"><v>#DIV/0!</v></c><c r="B5" t="str"><v>text from a formula</v></c></row>
            </sheetData>
            <mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;
        let sheets = read("budget.xlsx", xlsx_file(sheet)).unwrap();
        // The hidden sheet is left out.
        assert_eq!(sheets.len(), 1);
        let s = &sheets[0];
        assert_eq!(s.name, "Budget");
        // Column C is hidden; A is wider than the others.
        assert_eq!(s.cols.iter().map(|c| c.0).collect::<Vec<_>>(), vec![0, 1, 3]);
        assert!(s.cols[0].1 > 100.0 && (s.cols[1].1 - 48.0).abs() < 0.01, "{:?}", s.cols);
        // Row 4 is hidden.
        assert_eq!(s.rows.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2, 3, 5]);
        let cell = |r: usize, c: usize| &s.rows[r].1[c];
        assert_eq!((cell(0, 0).text.as_str(), cell(0, 0).span, cell(0, 0).align), ("Total for the year", 2, CENTRE));
        assert_eq!(cell(1, 0).text, "Item");
        assert_eq!(cell(1, 2).text, "2023-03-15");
        assert_eq!(cell(2, 0).text, "Books");
        assert_eq!((cell(2, 1).text.as_str(), cell(2, 1).align, cell(2, 1).number), ("1,234.50 \u{20ac}", RIGHT, true));
        assert_eq!((cell(2, 2).text.as_str(), cell(2, 2).align), ("TRUE", CENTRE));
        assert_eq!(cell(3, 0).text, "#DIV/0!");
        assert_eq!((cell(3, 1).text.as_str(), cell(3, 1).align), ("text from a formula", LEFT));
    }

    #[test]
    fn an_opendocument_spreadsheet_keeps_its_shown_text() {
        let content = r#"<office:document-content><office:automatic-styles>
            <style:style style:name="co1" style:family="table-column"><style:table-column-properties style:column-width="4cm"/></style:style>
            </office:automatic-styles><office:body><office:spreadsheet>
            <table:table table:name="Marks">
              <table:table-column table:style-name="co1"/><table:table-column table:number-columns-repeated="1023"/>
              <table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>Class 3B</text:p></table:table-cell><table:covered-table-cell/></table:table-row>
              <table:table-row><table:table-cell office:value-type="string"><text:p>Rossi</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="7.5"><text:p>7,5</text:p></table:table-cell></table:table-row>
              <table:table-row table:number-rows-repeated="3"><table:table-cell table:number-columns-repeated="2"/></table:table-row>
              <table:table-row><table:table-cell><text:p>Two<text:s/>words</text:p><text:p>and more</text:p><office:annotation><text:p>a comment</text:p></office:annotation></table:table-cell></table:table-row>
              <table:table-row table:number-rows-repeated="1048570"><table:table-cell table:number-columns-repeated="1024"/></table:table-row>
            </table:table>
            <table:table table:name="Empty"><table:table-row><table:table-cell/></table:table-row></table:table>
            </office:spreadsheet></office:body></office:document-content>"#;
        let file = zip::write_zip(&[("mimetype", b"application/vnd.oasis.opendocument.spreadsheet".as_slice()), ("content.xml", content.as_bytes())], false);
        let sheets = read("marks.ods", file).unwrap();
        assert_eq!(sheets.len(), 1);
        let s = &sheets[0];
        assert_eq!(s.name, "Marks");
        assert!((s.cols[0].1 - 4.0 * 72.0 / 2.54).abs() < 0.01);
        assert_eq!(s.rows.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5, 6]);
        assert_eq!((s.rows[0].1[0].text.as_str(), s.rows[0].1[0].span), ("Class 3B", 2));
        assert_eq!((s.rows[1].1[1].text.as_str(), s.rows[1].1[1].align), ("7,5", RIGHT));
        assert_eq!(s.rows[5].1[0].text, "Two words and more");
        assert!(!s.cut);
    }

    #[test]
    fn csv_files_with_commas_or_semicolons() {
        let text = "Name;Mark;Note\n\"Rossi, Anna\";7,5;\"said \"\"hi\"\"\"\nBianchi;8;\"two\nlines\"\n\n";
        let sheets = read("marks.csv", text.as_bytes().to_vec()).unwrap();
        let s = &sheets[0];
        assert_eq!(s.name, "marks");
        assert_eq!(s.cols.len(), 3);
        assert_eq!(s.rows.len(), 3);
        assert_eq!(s.rows[1].1[0].text, "Rossi, Anna");
        assert_eq!((s.rows[1].1[1].text.as_str(), s.rows[1].1[1].align), ("7,5", RIGHT));
        assert_eq!(s.rows[1].1[2].text, "said \"hi\"");
        assert_eq!(s.rows[2].1[2].text, "two lines");
        let commas = read("x.csv", b"a,b\n1,2\n".to_vec()).unwrap();
        assert_eq!(commas[0].cols.len(), 2);
        assert!(read("x.csv", b"\n\n".to_vec()).is_err());
    }

    fn sheet(rows: u32, cols: u32, width: f32) -> Sheet {
        Sheet {
            name: "S".into(),
            cols: (0..cols).map(|c| (c, width)).collect(),
            rows: (1..=rows).map(|r| (r, (0..cols).map(|c| Cell::text(format!("{}{r}", column_name(c)))).collect())).collect(),
            cut: false,
        }
    }

    #[test]
    fn a_big_sheet_goes_on_as_many_pages_as_it_needs() {
        // Small: one page, full size, inside the margins.
        let (p, cut) = pages(&[sheet(10, 4, 60.0)]);
        assert_eq!((p.len(), cut), (1, false));
        let bg = p[0].background.as_ref().unwrap();
        let t = bg.table.as_ref().unwrap();
        assert_eq!(t.title, "S \u{00b7} A1:D10");
        assert!((bg.w - t.size().x).abs() < 1e-3 && bg.x + bg.w <= PAGE_W - MARGIN + 1e-3);
        // A little too wide: shrunk onto one page across.
        let (p, _) = pages(&[sheet(10, 10, 60.0)]);
        assert_eq!(p.len(), 1);
        let bg = p[0].background.as_ref().unwrap();
        assert!(bg.x + bg.w <= PAGE_W - MARGIN + 1e-3 && bg.w < bg.table.as_ref().unwrap().size().x);
        // Much too wide and long: groups of columns, each on as many pages as the rows need.
        let (p, _) = pages(&[sheet(120, 30, 60.0)]);
        let titles: Vec<String> = p.iter().map(|pg| pg.background.as_ref().unwrap().table.as_ref().unwrap().title.clone()).collect();
        assert!(titles.len() >= 6 && titles[0].starts_with("S \u{00b7} A1:"), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains(":AD120")));
        for pg in &p {
            let bg = pg.background.as_ref().unwrap();
            assert!(bg.x + bg.w <= PAGE_W - MARGIN + 1e-3 && bg.y + bg.h <= PAGE_H - MARGIN + 1e-3);
        }
        // Never more than the most pages.
        let (p, cut) = pages(&[sheet(20_000, 2, 60.0)]);
        assert_eq!((p.len(), cut), (MAX_PAGES, true));
    }

    #[test]
    fn long_text_spills_into_empty_cells_and_numbers_never_get_cut() {
        let t = Table {
            title: "T".into(),
            cols: vec![(0, 40.0), (1, 40.0), (2, 40.0)],
            rows: vec![
                (1, vec![Cell::text("A long heading over the row".into()), Cell::default(), Cell::default()]),
                (2, vec![Cell::number("123456789.123".into()), Cell::text("x".into()), Cell::text("y".into())]),
            ],
        };
        let d = render(&t, t.size().x, t.size().y);
        let texts: Vec<String> = d.prims.iter().filter_map(|p| if let Prim::Text { text, .. } = p { Some(text.clone()) } else { None }).collect();
        assert!(texts.iter().any(|s| s.starts_with("A long heading")), "{texts:?}");
        assert!(texts.iter().any(|s| !s.is_empty() && s.chars().all(|c| c == '#')), "{texts:?}");
        assert!(texts.contains(&"A".to_owned()) && texts.contains(&"2".to_owned()));
        // Drawn smaller in a smaller box.
        let half = render(&t, t.size().x / 2.0, t.size().y / 2.0);
        let size = |d: &Drawing| d.prims.iter().find_map(|p| if let Prim::Text { size, .. } = p { Some(*size) } else { None }).unwrap();
        assert!((size(&half) - size(&d) / 2.0).abs() < 1e-4);
    }
}
