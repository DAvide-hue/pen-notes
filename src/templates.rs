//! Ready-made page layouts, modelled on the ones note-taking apps and paper planners use most:
//! Cornell notes, planners, meeting notes, to-do lists, millimetre and engineering paper, music
//! staves, storyboards…
//!
//! A template is drawn from its settings as lines, fills and text (the same pieces charts use),
//! so it is sharp at any zoom, in the page list and in exported PDFs, and it needs no picture
//! files. Planner pages can carry a date: the next page added after them continues with the
//! next day, week or month.

use crate::diagram::{Drawing, Prim};
use crate::model::{GUIDE_COLOR, PAGE_H, PAGE_W};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    NarrowLines,
    WideLines,
    Millimetre,
    Engineering,
    Isometric,
    Hexagon,
    Music,
    Handwriting,
    CoordinatePlanes,
    Cornell,
    LabReport,
    QuestionAnswer,
    ProblemSet,
    Daily,
    Weekly,
    Monthly,
    Todo,
    Habits,
    Budget,
    Meeting,
    Kanban,
    ProsCons,
    Storyboard,
    Journal,
    MindMap,
    ReadingLog,
    /// A layout made by a newer version of the app: drawn as plain paper.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Paper,
    Study,
    Planning,
    Work,
    Creative,
}

impl Category {
    pub const ALL: [Category; 5] = [Category::Paper, Category::Study, Category::Planning, Category::Work, Category::Creative];
    pub fn name(self) -> &'static str {
        match self {
            Category::Paper => "Paper",
            Category::Study => "Study",
            Category::Planning => "Planning",
            Category::Work => "Work",
            Category::Creative => "Creative",
        }
    }
}

/// How a dated template moves on from one page to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Day,
    Week,
    Month,
}

impl Kind {
    pub const ALL: [Kind; 26] = [
        Kind::NarrowLines,
        Kind::WideLines,
        Kind::Millimetre,
        Kind::Engineering,
        Kind::Isometric,
        Kind::Hexagon,
        Kind::Music,
        Kind::Handwriting,
        Kind::CoordinatePlanes,
        Kind::Cornell,
        Kind::LabReport,
        Kind::QuestionAnswer,
        Kind::ProblemSet,
        Kind::Daily,
        Kind::Weekly,
        Kind::Monthly,
        Kind::Todo,
        Kind::Habits,
        Kind::Budget,
        Kind::Meeting,
        Kind::Kanban,
        Kind::ProsCons,
        Kind::Storyboard,
        Kind::Journal,
        Kind::MindMap,
        Kind::ReadingLog,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::NarrowLines => "Narrow lines",
            Kind::WideLines => "Wide lines",
            Kind::Millimetre => "Millimetre paper",
            Kind::Engineering => "Engineering paper",
            Kind::Isometric => "Isometric",
            Kind::Hexagon => "Hexagons",
            Kind::Music => "Music staves",
            Kind::Handwriting => "Handwriting",
            Kind::CoordinatePlanes => "Coordinate planes",
            Kind::Cornell => "Cornell notes",
            Kind::LabReport => "Lab report",
            Kind::QuestionAnswer => "Questions & answers",
            Kind::ProblemSet => "Problem set",
            Kind::Daily => "Daily planner",
            Kind::Weekly => "Weekly planner",
            Kind::Monthly => "Monthly calendar",
            Kind::Todo => "To-do list",
            Kind::Habits => "Habit tracker",
            Kind::Budget => "Monthly budget",
            Kind::Meeting => "Meeting notes",
            Kind::Kanban => "Project board",
            Kind::ProsCons => "Pros & cons",
            Kind::Storyboard => "Storyboard",
            Kind::Journal => "Journal",
            Kind::MindMap => "Mind map",
            Kind::ReadingLog => "Reading log",
            Kind::Unknown => "Unknown layout",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Kind::NarrowLines => "College ruled, 6 mm, with a margin",
            Kind::WideLines => "Wide ruled, 8.7 mm, with a margin",
            Kind::Millimetre => "1 mm, 5 mm and 1 cm lines",
            Kind::Engineering => "5 mm grid, 25 mm blocks, title strip",
            Kind::Isometric => "30° grid for 3D sketches",
            Kind::Hexagon => "For chemistry rings and maps",
            Kind::Music => "Twelve five-line staves",
            Kind::Handwriting => "Three-line school paper",
            Kind::CoordinatePlanes => "Two x–y planes with axes",
            Kind::Cornell => "Cues, notes and a summary",
            Kind::LabReport => "Objective, method, data, results",
            Kind::QuestionAnswer => "Two columns to test yourself",
            Kind::ProblemSet => "Three exercises on a grid",
            Kind::Daily => "Hours, top 3, to-dos, notes",
            Kind::Weekly => "Seven days at a glance",
            Kind::Monthly => "The whole month on one page",
            Kind::Todo => "Checkboxes with a due column",
            Kind::Habits => "Habits ticked off day by day",
            Kind::Budget => "Income, expenses, savings",
            Kind::Meeting => "Agenda, notes, action items",
            Kind::Kanban => "To do, doing, done",
            Kind::ProsCons => "Weigh up a decision",
            Kind::Storyboard => "Six 16:9 frames with captions",
            Kind::Journal => "Mood, gratitude and lines",
            Kind::MindMap => "A central idea on dots",
            Kind::ReadingLog => "Books, dates and ratings",
            Kind::Unknown => "",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Kind::NarrowLines
            | Kind::WideLines
            | Kind::Millimetre
            | Kind::Engineering
            | Kind::Isometric
            | Kind::Hexagon
            | Kind::Music
            | Kind::Handwriting
            | Kind::CoordinatePlanes
            | Kind::Unknown => Category::Paper,
            Kind::Cornell | Kind::LabReport | Kind::QuestionAnswer | Kind::ProblemSet => Category::Study,
            Kind::Daily | Kind::Weekly | Kind::Monthly | Kind::Todo | Kind::Habits | Kind::Budget => Category::Planning,
            Kind::Meeting | Kind::Kanban | Kind::ProsCons => Category::Work,
            Kind::Storyboard | Kind::Journal | Kind::MindMap | Kind::ReadingLog => Category::Creative,
        }
    }

    /// Planner pages that print their date.
    pub fn step(self) -> Option<Step> {
        match self {
            Kind::Daily | Kind::Journal => Some(Step::Day),
            Kind::Weekly => Some(Step::Week),
            Kind::Monthly | Kind::Habits | Kind::Budget => Some(Step::Month),
            _ => None,
        }
    }
}

/// Colours a template can be printed in: (name, colour).
pub const TINTS: [(&str, [u8; 3]); 6] = [
    ("Indigo", [0x5B, 0x5B, 0xD6]),
    ("Sage", [0x3F, 0x8A, 0x62]),
    ("Rose", [0xC2, 0x4F, 0x74]),
    ("Sand", [0xB0, 0x7A, 0x2E]),
    ("Ocean", [0x24, 0x7F, 0xAE]),
    ("Graphite", [0x5A, 0x5E, 0x6A]),
];

/// A page's layout: what it is, its colour, and for planner pages the date it shows (days since
/// 1 January 1970; the Monday for weeks, the 1st for months).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Template {
    pub kind: Kind,
    #[serde(default)]
    pub tint: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<i32>,
}

impl Template {
    pub fn new(kind: Kind, tint: u8) -> Self {
        let date = kind.step().map(|_| align(kind, today()));
        Self { kind, tint, date }
    }

    /// The same layout for the page after this one: planner pages move on by a day, a week or a
    /// month.
    pub fn next(&self) -> Self {
        let mut t = *self;
        if let (Some(step), Some(d)) = (self.kind.step(), self.date) {
            t.date = Some(match step {
                Step::Day => d + 1,
                Step::Week => d + 7,
                Step::Month => {
                    let (y, m, _) = civil(d);
                    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                    days(y, m, 1)
                }
            });
        }
        t
    }

    pub fn previous(&self) -> Self {
        let mut t = *self;
        if let (Some(step), Some(d)) = (self.kind.step(), self.date) {
            t.date = Some(match step {
                Step::Day => d - 1,
                Step::Week => d - 7,
                Step::Month => {
                    let (y, m, _) = civil(d);
                    let (y, m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                    days(y, m, 1)
                }
            });
        }
        t
    }

    /// "Wed 26 Nov 2026", "Week of 23 Nov 2026", "November 2026".
    pub fn date_label(&self) -> Option<String> {
        let d = self.date?;
        let (y, m, day) = civil(d);
        Some(match self.kind.step()? {
            Step::Day => format!("{} {} {} {}", &WEEKDAYS[weekday(d)][..3], day, &MONTHS[m as usize - 1][..3], y),
            Step::Week => format!("Week of {} {} {}", day, &MONTHS[m as usize - 1][..3], y),
            Step::Month => format!("{} {}", MONTHS[m as usize - 1], y),
        })
    }
}

// ------------------------------------------------------------------ dates

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Days since 1970-01-01 of a calendar date (proleptic Gregorian).
pub fn days(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i32 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The calendar date of a day count: (year, month 1–12, day 1–31).
pub fn civil(z: i32) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(z: i32) -> usize {
    (z + 3).rem_euclid(7) as usize
}

pub fn month_len(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days(ny, nm, 1) - days(y, m, 1)) as u32
}

/// Today on this device's clock, in its time zone.
pub fn today() -> i32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    (secs + local_offset_secs(secs)).div_euclid(86_400) as i32
}

#[cfg(unix)]
fn local_offset_secs(secs: i64) -> i64 {
    // SAFETY: localtime_r only writes into the `tm` we hand it.
    unsafe {
        let t: libc::time_t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

#[cfg(not(unix))]
fn local_offset_secs(_secs: i64) -> i64 {
    0
}

/// ISO 8601 week number of the week containing day `d` (weeks start on Monday; week 1 holds
/// the year's first Thursday).
pub fn iso_week(d: i32) -> u32 {
    let thursday = d - weekday(d) as i32 + 3;
    let (y, _, _) = civil(thursday);
    ((thursday - days(y, 1, 1)) / 7 + 1) as u32
}

/// The day a dated page starts on: the day itself, its week's Monday, or its month's 1st.
pub fn align(kind: Kind, d: i32) -> i32 {
    match kind.step() {
        Some(Step::Week) => d - weekday(d) as i32,
        Some(Step::Month) => {
            let (y, m, _) = civil(d);
            days(y, m, 1)
        }
        _ => d,
    }
}

// ------------------------------------------------------------------ drawing

const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
const DIM: [u8; 4] = [0x86, 0x86, 0x90, 0xFF];
const M: f32 = 36.0;
const RX: f32 = PAGE_W - M;

fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), 0xFF]
}

struct B {
    p: Vec<Prim>,
    tint: [u8; 4],
}

impl B {
    fn ink(&self) -> [u8; 4] {
        self.tint
    }
    /// Pale wash behind headers and boxes.
    fn soft(&self) -> [u8; 4] {
        mix(WHITE, self.tint, 0.07)
    }
    /// Box outlines and separators.
    fn frame(&self) -> [u8; 4] {
        mix(WHITE, self.tint, 0.42)
    }
    /// Ruled lines.
    fn rule(&self) -> [u8; 4] {
        mix(GUIDE_COLOR, self.tint, 0.12)
    }
    fn faint(&self) -> [u8; 4] {
        mix(WHITE, GUIDE_COLOR, 0.55)
    }

    fn seg(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 4], w: f32) {
        self.p.push(Prim::Line { pts: vec![[x0, y0], [x1, y1]], color: c, width: w, dash: false });
    }
    fn dashed(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 4], w: f32) {
        self.p.push(Prim::Line { pts: vec![[x0, y0], [x1, y1]], color: c, width: w, dash: true });
    }
    fn poly(&mut self, mut pts: Vec<[f32; 2]>, c: [u8; 4], w: f32, closed: bool) {
        if closed && !pts.is_empty() {
            pts.push(pts[0]);
        }
        if pts.len() >= 2 {
            self.p.push(Prim::Line { pts, color: c, width: w, dash: false });
        }
    }
    fn fill(&mut self, pts: Vec<[f32; 2]>, c: [u8; 4]) {
        self.p.push(Prim::Fill { pts, color: c });
    }
    fn rect_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 4], w: f32) {
        self.poly(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], c, w, true);
    }
    fn rrect_pts(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<[f32; 2]> {
        let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
        let mut v = Vec::new();
        for (cx, cy, a0) in [(x1 - r, y0 + r, -90.0f32), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, 90.0), (x0 + r, y0 + r, 180.0)] {
            for k in 0..=4 {
                let a = (a0 + k as f32 * 22.5).to_radians();
                v.push([cx + r * a.cos(), cy + r * a.sin()]);
            }
        }
        v
    }
    fn rrect_fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, c: [u8; 4]) {
        self.fill(Self::rrect_pts(x0, y0, x1, y1, r), c);
    }
    fn rrect_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, c: [u8; 4], w: f32) {
        self.poly(Self::rrect_pts(x0, y0, x1, y1, r), c, w, true);
    }
    fn text(&mut self, x: f32, y: f32, s: impl Into<String>, size: f32, c: [u8; 4], h: i8, v: i8) {
        self.p.push(Prim::Text { at: [x, y], text: s.into(), size, color: c, h, v, up: false });
    }
    /// A small heading in the template's colour, hanging below (x, y).
    fn label(&mut self, x: f32, y: f32, s: &str) {
        let c = self.ink();
        self.text(x, y, s.to_uppercase(), 7.5, c, -1, -1);
    }
    /// A field to write in: its name in grey, then a line to write on.
    fn field(&mut self, x0: f32, x1: f32, y: f32, name: &str) {
        self.text(x0, y, name, 8.0, DIM, -1, -1);
        let c = self.frame();
        self.seg(x0, y + 22.0, x1, y + 22.0, c, 0.7);
    }
    /// Fields side by side across the page, sharing out the width by weight.
    fn fields(&mut self, y: f32, items: &[(&str, f32)]) {
        let total: f32 = items.iter().map(|i| i.1).sum();
        let gap = 14.0;
        let avail = RX - M - gap * (items.len() as f32 - 1.0);
        let mut x = M;
        for (name, wgt) in items {
            let w = avail * wgt / total;
            self.field(x, x + w, y, name);
            x += w + gap;
        }
    }
    fn ruled(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, step: f32) {
        let c = self.rule();
        let mut y = y0 + step;
        while y <= y1 + 0.1 {
            self.seg(x0, y, x1, y, c, 0.6);
            y += step;
        }
    }
    fn grid(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, step: f32, c: [u8; 4], w: f32) {
        let mut x = x0;
        while x <= x1 + 0.1 {
            self.seg(x, y0, x, y1, c, w);
            x += step;
        }
        let mut y = y0;
        while y <= y1 + 0.1 {
            self.seg(x0, y, x1, y, c, w);
            y += step;
        }
    }
    fn dots(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, step: f32) {
        let c = mix(WHITE, GUIDE_COLOR, 0.9);
        let mut y = y0;
        while y <= y1 + 0.1 {
            let mut x = x0;
            while x <= x1 + 0.1 {
                self.p.push(Prim::Dot { c: [x, y], r: 0.8, fill: Some(c), stroke: None, width: 0.0 });
                x += step;
            }
            y += step;
        }
    }
    fn checkbox(&mut self, x: f32, y: f32, s: f32) {
        let c = self.frame();
        self.rrect_line(x, y, x + s, y + s, 2.0, c, 0.8);
    }
    /// A titled box: soft header strip with the title, outline, ruled lines inside.
    fn section(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, title: &str, step: Option<f32>) {
        let (soft, frame) = (self.soft(), self.frame());
        self.rrect_fill(x0, y0, x1, y0 + 18.0, 4.0, soft);
        self.label(x0 + 7.0, y0 + 5.5, title);
        if let Some(step) = step {
            self.ruled(x0, y0 + 18.0, x1, y1, step);
        }
        self.rrect_line(x0, y0, x1, y1, 4.0, frame, 0.7);
    }
    /// A table: column titles in a soft strip, then rows.
    fn table(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, cols: &[(&str, f32)], row_h: f32) -> Vec<f32> {
        let (soft, frame, rule) = (self.soft(), self.frame(), self.rule());
        let head = 20.0;
        self.rrect_fill(x0, y0, x1, y0 + head, 4.0, soft);
        let total: f32 = cols.iter().map(|c| c.1).sum();
        let mut xs = vec![x0];
        let mut x = x0;
        for (name, w) in cols {
            self.label(x + 6.0, y0 + 6.5, name);
            x += (x1 - x0) * w / total;
            xs.push(x);
        }
        let mut y = y0 + head + row_h;
        while y < y1 - 0.5 {
            self.seg(x0, y, x1, y, rule, 0.6);
            y += row_h;
        }
        for &cx in &xs[1..xs.len() - 1] {
            self.seg(cx, y0, cx, y1, frame, 0.6);
        }
        self.rrect_line(x0, y0, x1, y1, 4.0, frame, 0.7);
        xs
    }
    /// A big date (or, undated, a field for it) at the top of planner pages. Returns where the
    /// body can start.
    fn date_head(&mut self, t: &Template, big: &str, small: &str) -> f32 {
        if t.date.is_some() {
            let ink = self.ink();
            self.text(M, 30.0, big, 21.0, ink, -1, -1);
            self.text(M, 58.0, small, 10.0, DIM, -1, -1);
        } else {
            self.fields(30.0, &[("Date", 1.0)]);
        }
        let frame = self.frame();
        self.seg(M, 80.0, RX, 80.0, frame, 0.8);
        92.0
    }
}

/// Clip the line through `p` along `d` to the rectangle; the visible piece, if any.
fn clip_line(p: [f32; 2], d: [f32; 2], x0: f32, y0: f32, x1: f32, y1: f32) -> Option<([f32; 2], [f32; 2])> {
    let (mut t0, mut t1) = (-1e6f32, 1e6f32);
    for (pc, dc, lo, hi) in [(p[0], d[0], x0, x1), (p[1], d[1], y0, y1)] {
        if dc.abs() < 1e-6 {
            if pc < lo || pc > hi {
                return None;
            }
        } else {
            let (a, b) = ((lo - pc) / dc, (hi - pc) / dc);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    (t1 > t0).then(|| ([p[0] + d[0] * t0, p[1] + d[1] * t0], [p[0] + d[0] * t1, p[1] + d[1] * t1]))
}

fn star(cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    (0..10)
        .map(|i| {
            let a = (-90.0 + i as f32 * 36.0).to_radians();
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            [cx + rr * a.cos(), cy + rr * a.sin()]
        })
        .collect()
}

/// The template drawn on an A4 page (page points, y going down).
pub fn render(t: &Template) -> Drawing {
    let tint = TINTS[t.tint as usize % TINTS.len()].1;
    let mut b = B { p: Vec::new(), tint: [tint[0], tint[1], tint[2], 0xFF] };
    let (w, h) = (PAGE_W, PAGE_H);
    match t.kind {
        Kind::Unknown => {}
        Kind::NarrowLines | Kind::WideLines => {
            let step = if t.kind == Kind::NarrowLines { 17.0 } else { 24.66 };
            b.ruled(0.0, 62.0 - step, w, h - 20.0, step);
            let margin = mix(WHITE, [0xE0, 0x6C, 0x6C, 0xFF], 0.55);
            b.seg(72.0, 0.0, 72.0, h, margin, 0.8);
        }
        Kind::Millimetre => {
            let mm = 72.0 / 25.4;
            let (gw, gh) = (190.0, 270.0);
            let x0 = (w - gw * mm) / 2.0;
            let y0 = (h - gh * mm) / 2.0;
            let (c1, c5, c10) = (mix(WHITE, b.tint, 0.16), mix(WHITE, b.tint, 0.34), mix(WHITE, b.tint, 0.55));
            for pass in 0..3 {
                for i in 0..=(gw as i32) {
                    let (c, wd) = if i % 10 == 0 { (c10, 0.75) } else if i % 5 == 0 { (c5, 0.5) } else { (c1, 0.3) };
                    let lvl = if i % 10 == 0 { 2 } else if i % 5 == 0 { 1 } else { 0 };
                    if lvl == pass {
                        let x = x0 + i as f32 * mm;
                        b.seg(x, y0, x, y0 + gh * mm, c, wd);
                    }
                }
                for j in 0..=(gh as i32) {
                    let (c, wd) = if j % 10 == 0 { (c10, 0.75) } else if j % 5 == 0 { (c5, 0.5) } else { (c1, 0.3) };
                    let lvl = if j % 10 == 0 { 2 } else if j % 5 == 0 { 1 } else { 0 };
                    if lvl == pass {
                        let y = y0 + j as f32 * mm;
                        b.seg(x0, y, x0 + gw * mm, y, c, wd);
                    }
                }
            }
        }
        Kind::Engineering => {
            b.fields(26.0, &[("Name", 3.0), ("Subject", 3.0), ("Date", 2.0), ("Page", 1.0)]);
            let mm5 = 5.0 * 72.0 / 25.4;
            // Whole 25 mm blocks, centred.
            let cols = ((RX - M) / (mm5 * 5.0)).floor() * 5.0;
            let rows = ((h - 30.0 - 66.0) / (mm5 * 5.0)).floor() * 5.0;
            let x0 = (w - cols * mm5) / 2.0;
            let y0 = 66.0;
            let (x1, y1) = (x0 + cols * mm5, y0 + rows * mm5);
            let (minor, major) = (mix(WHITE, b.tint, 0.18), mix(WHITE, b.tint, 0.45));
            b.grid(x0, y0, x1, y1, mm5, minor, 0.4);
            b.grid(x0, y0, x1, y1, mm5 * 5.0, major, 0.7);
            b.rect_line(x0, y0, x1, y1, major, 0.9);
        }
        Kind::Isometric => {
            let a = 17.0f32;
            let c = b.rule();
            let (x0, y0, x1, y1) = (18.0, 18.0, w - 18.0, h - 18.0);
            let dx = a * 3f32.sqrt() / 2.0;
            let mut x = x0;
            while x <= x1 {
                b.seg(x, y0, x, y1, c, 0.5);
                x += dx;
            }
            for dir in [[dx, a / 2.0], [dx, -a / 2.0]] {
                for j in -80..140 {
                    if let Some((p, q)) = clip_line([x0, y0 + j as f32 * a], dir, x0, y0, x1, y1) {
                        b.seg(p[0], p[1], q[0], q[1], c, 0.5);
                    }
                }
            }
        }
        Kind::Hexagon => {
            let s = 13.0f32;
            let c = b.rule();
            let hh = 3f32.sqrt() * s;
            let mut col = 0;
            let mut cx = 20.0 + s;
            while cx + s <= w - 14.0 {
                let mut cy = 20.0 + hh / 2.0 + if col % 2 == 1 { hh / 2.0 } else { 0.0 };
                while cy + hh / 2.0 <= h - 14.0 {
                    let pts: Vec<[f32; 2]> = (0..6)
                        .map(|k| {
                            let a = (k as f32 * 60.0).to_radians();
                            [cx + s * a.cos(), cy + s * a.sin()]
                        })
                        .collect();
                    b.poly(pts, c, 0.5, true);
                    cy += hh;
                }
                cx += 1.5 * s;
                col += 1;
            }
        }
        Kind::Music => {
            let ink = mix(GUIDE_COLOR, [0x40, 0x40, 0x48, 0xFF], 0.35);
            let gap = 7.0;
            let mut y = 70.0;
            for _ in 0..12 {
                for k in 0..5 {
                    let yy = y + k as f32 * gap;
                    b.seg(M, yy, RX, yy, ink, 0.6);
                }
                b.seg(M, y, M, y + 4.0 * gap, ink, 0.8);
                b.seg(RX, y, RX, y + 4.0 * gap, ink, 0.8);
                y += 62.0;
            }
            b.fields(22.0, &[("Title", 3.0), ("Composer", 2.0)]);
        }
        Kind::Handwriting => {
            let x = 13.0;
            let (top, mid, base) = (mix(GUIDE_COLOR, b.tint, 0.1), mix(WHITE, b.tint, 0.35), mix(WHITE, b.tint, 0.6));
            let mut y = 54.0;
            while y + 2.0 * x <= h - 30.0 {
                b.seg(M, y, RX, y, top, 0.6);
                b.dashed(M, y + x, RX, y + x, mid, 0.6);
                b.seg(M, y + 2.0 * x, RX, y + 2.0 * x, base, 0.9);
                y += 2.0 * x + 20.0;
            }
        }
        Kind::CoordinatePlanes => {
            let unit = 17.0;
            let n = 10;
            let size = unit * 2.0 * n as f32;
            for cy in [40.0 + size / 2.0, h - 34.0 - size / 2.0] {
                let cx = w / 2.0;
                let (x0, y0, x1, y1) = (cx - size / 2.0, cy - size / 2.0, cx + size / 2.0, cy + size / 2.0);
                let minor = b.faint();
                b.grid(x0, y0, x1, y1, unit, minor, 0.5);
                let ax = mix(WHITE, b.tint, 0.75);
                b.seg(x0 - 8.0, cy, x1 + 8.0, cy, ax, 1.0);
                b.seg(cx, y0 - 8.0, cx, y1 + 8.0, ax, 1.0);
                b.fill(vec![[x1 + 12.0, cy], [x1 + 5.0, cy - 3.0], [x1 + 5.0, cy + 3.0]], ax);
                b.fill(vec![[cx, y0 - 12.0], [cx - 3.0, y0 - 5.0], [cx + 3.0, y0 - 5.0]], ax);
                b.text(x1 + 14.0, cy, "x", 9.0, ax, -1, 0);
                b.text(cx + 6.0, y0 - 12.0, "y", 9.0, ax, -1, 0);
                for i in (-n..=n).step_by(2) {
                    if i == 0 {
                        continue;
                    }
                    let o = i as f32 * unit;
                    b.text(cx + o, cy + 3.0, i.to_string(), 5.5, DIM, 0, -1);
                    b.text(cx - 3.0, cy - o, i.to_string(), 5.5, DIM, 1, 0);
                }
            }
        }
        Kind::Cornell => {
            b.fields(26.0, &[("Topic", 3.0), ("Date", 1.2)]);
            let top = 72.0;
            let cue = 190.0;
            let sum_top = h - 150.0;
            let frame = b.frame();
            let soft = b.soft();
            b.rrect_fill(M, top, cue - 8.0, sum_top - 10.0, 6.0, soft);
            b.label(M + 8.0, top + 8.0, "Cues & questions");
            b.label(cue + 8.0, top + 8.0, "Notes");
            b.ruled(cue, top + 4.0, RX, sum_top - 14.0, 22.0);
            b.seg(cue, top, cue, sum_top - 10.0, frame, 0.9);
            b.section(M, sum_top, RX, h - 30.0, "Summary", Some(22.0));
        }
        Kind::LabReport => {
            b.fields(26.0, &[("Experiment", 3.0), ("Date", 1.0)]);
            let mut y = 72.0;
            let gap = 10.0;
            for (title, lines, grid) in [("Objective", 2, false), ("Materials", 3, false), ("Procedure", 5, false), ("Data & observations", 0, true), ("Results", 3, false), ("Conclusion", 3, false)] {
                let hgt = if grid { 190.0 } else { 18.0 + lines as f32 * 20.0 + 4.0 };
                if grid {
                    b.section(M, y, RX, y + hgt, title, None);
                    let c = b.faint();
                    let step = 5.0 * 72.0 / 25.4;
                    let rows = ((hgt - 24.0) / step).floor();
                    let cols = ((RX - M - 8.0) / step).floor();
                    let x0 = M + (RX - M - cols * step) / 2.0;
                    b.grid(x0, y + 21.0, x0 + cols * step, y + 21.0 + rows * step, step, c, 0.45);
                } else {
                    b.section(M, y, RX, y + hgt, title, Some(20.0));
                }
                y += hgt + gap;
            }
        }
        Kind::QuestionAnswer => {
            b.fields(26.0, &[("Topic", 3.0), ("Date", 1.0)]);
            let xs = b.table(M, 72.0, RX, h - 30.0, &[("#", 0.35), ("Question", 4.0), ("Answer", 5.0)], 56.0);
            let mut y = 72.0 + 20.0;
            let mut i = 1;
            while y + 56.0 <= h - 30.0 + 0.5 {
                b.text((xs[0] + xs[1]) / 2.0, y + 8.0, i.to_string(), 8.0, DIM, 0, -1);
                y += 56.0;
                i += 1;
            }
        }
        Kind::ProblemSet => {
            b.fields(26.0, &[("Course", 2.5), ("Problem set", 1.5), ("Date", 1.2)]);
            let top = 72.0;
            let bh = (h - 30.0 - top - 2.0 * 12.0) / 3.0;
            for i in 0..3 {
                let y0 = top + i as f32 * (bh + 12.0);
                b.section(M, y0, RX, y0 + bh, &format!("Problem {}", i + 1), None);
                let step = 5.0 * 72.0 / 25.4;
                let c = b.faint();
                let rows = ((bh - 24.0) / step).floor();
                let cols = ((RX - M - 8.0) / step).floor();
                let x0 = M + (RX - M - cols * step) / 2.0;
                b.grid(x0, y0 + 21.0, x0 + cols * step, y0 + 21.0 + rows * step, step, c, 0.45);
                let (soft, frame) = (b.soft(), b.frame());
                b.rrect_fill(RX - 150.0, y0 + bh - 34.0, RX - 6.0, y0 + bh - 6.0, 4.0, soft);
                b.rrect_line(RX - 150.0, y0 + bh - 34.0, RX - 6.0, y0 + bh - 6.0, 4.0, frame, 0.7);
                b.label(RX - 144.0, y0 + bh - 30.0, "Answer");
            }
        }
        Kind::Daily => {
            let (big, small) = match t.date {
                Some(d) => {
                    let (y, m, day) = civil(d);
                    (WEEKDAYS[weekday(d)].to_string(), format!("{} {} {}", day, MONTHS[m as usize - 1], y))
                }
                None => (String::new(), String::new()),
            };
            let top = b.date_head(t, &big, &small);
            // Schedule.
            let (x0, x1) = (M, 290.0);
            b.label(x0, top, "Schedule");
            let row = 30.0;
            let y0 = top + 16.0;
            let rule = b.rule();
            let faint = b.faint();
            for i in 0..16 {
                let y = y0 + i as f32 * row;
                b.seg(x0, y, x1, y, rule, 0.6);
                b.dashed(x0 + 34.0, y + row / 2.0, x1, y + row / 2.0, faint, 0.5);
                b.text(x0, y + 4.0, format!("{}:00", 7 + i), 7.5, DIM, -1, -1);
            }
            b.seg(x0, y0 + 16.0 * row, x1, y0 + 16.0 * row, rule, 0.6);
            // Top 3 and to-dos.
            let (rx0, rx1) = (310.0, RX);
            b.section(rx0, top, rx1, top + 96.0, "Top 3", None);
            for i in 0..3 {
                let y = top + 18.0 + 8.0 + i as f32 * 23.0;
                let ink = b.ink();
                b.text(rx0 + 10.0, y + 4.0, format!("{}", i + 1), 9.0, ink, -1, -1);
                let rule = b.rule();
                b.seg(rx0 + 24.0, y + 17.0, rx1 - 10.0, y + 17.0, rule, 0.6);
            }
            let ty = top + 110.0;
            b.label(rx0, ty, "To do");
            for i in 0..14 {
                let y = ty + 16.0 + i as f32 * 25.0;
                b.checkbox(rx0, y + 6.0, 10.0);
                let rule = b.rule();
                b.seg(rx0 + 16.0, y + 18.0, rx1, y + 18.0, rule, 0.6);
            }
            let ny = y0 + 16.0 * row + 14.0;
            b.section(M, ny, RX, h - 30.0, "Notes", Some(22.0));
        }
        Kind::Weekly => {
            let (big, small) = match t.date {
                Some(d) => {
                    let (y, m, day) = civil(d);
                    let (y2, m2, d2) = civil(d + 6);
                    let small = if m == m2 { format!("{} – {} {} {}", day, d2, MONTHS[m as usize - 1], y2) } else { format!("{} {} – {} {} {}", day, &MONTHS[m as usize - 1][..3], d2, &MONTHS[m2 as usize - 1][..3], y2) };
                    let _ = y;
                    (format!("Week {}", iso_week(d)), small)
                }
                None => (String::new(), String::new()),
            };
            let top = b.date_head(t, &big, &small);
            let (cw, gap) = ((RX - M - 12.0) / 2.0, 12.0);
            let bh = (h - 30.0 - top - 3.0 * gap) / 4.0;
            for i in 0..8 {
                let (cx, ry) = (i % 2, i / 2);
                let x0 = M + cx as f32 * (cw + gap);
                let y0 = top + ry as f32 * (bh + gap);
                let title = if i < 7 {
                    match t.date {
                        Some(d) => format!("{} {}", WEEKDAYS[i], civil(d + i as i32).2),
                        None => WEEKDAYS[i].to_string(),
                    }
                } else {
                    "Notes & goals".to_string()
                };
                b.section(x0, y0, x0 + cw, y0 + bh, &title, Some(20.0));
            }
        }
        Kind::Monthly => {
            let (yy, mm) = t.date.map(|d| {
                let (y, m, _) = civil(d);
                (y, m)
            }).unwrap_or((0, 0));
            if t.date.is_some() {
                let ink = b.ink();
                b.text(M, 26.0, MONTHS[mm as usize - 1], 24.0, ink, -1, -1);
                b.text(RX, 34.0, yy.to_string(), 14.0, DIM, 1, -1);
            } else {
                b.fields(26.0, &[("Month", 3.0), ("Year", 1.0)]);
            }
            let top = 76.0;
            let (frame, soft, rule) = (b.frame(), b.soft(), b.rule());
            let cw = (RX - M) / 7.0;
            b.rrect_fill(M, top, RX, top + 20.0, 4.0, soft);
            for (i, d) in WEEKDAYS.iter().enumerate() {
                b.label(M + i as f32 * cw + 6.0, top + 6.5, &d[..3]);
            }
            let (first, len) = match t.date {
                Some(d) => (weekday(d), month_len(yy, mm)),
                None => (0, 0),
            };
            let weeks = if t.date.is_some() { ((first as u32 + len) as f32 / 7.0).ceil() as usize } else { 6 };
            let gy = top + 20.0;
            let notes_h = if weeks <= 5 { 120.0 } else { 0.0 };
            let rh = (h - 30.0 - gy - notes_h - if notes_h > 0.0 { 12.0 } else { 0.0 }) / weeks as f32;
            for r in 0..=weeks {
                let y = gy + r as f32 * rh;
                b.seg(M, y, RX, y, if r == 0 || r == weeks { frame } else { rule }, 0.7);
            }
            for c in 0..=7 {
                let x = M + c as f32 * cw;
                b.seg(x, top, x, gy + weeks as f32 * rh, if c == 0 || c == 7 { frame } else { rule }, 0.7);
            }
            if t.date.is_some() {
                for day in 1..=len {
                    let cell = first + day as usize - 1;
                    let (r, c) = (cell / 7, cell % 7);
                    let ink = if c >= 5 { b.ink() } else { [0x55, 0x55, 0x5E, 0xFF] };
                    b.text(M + c as f32 * cw + 6.0, gy + r as f32 * rh + 5.0, day.to_string(), 9.0, ink, -1, -1);
                }
            }
            if notes_h > 0.0 {
                b.section(M, h - 30.0 - notes_h, RX, h - 30.0, "Notes", Some(20.0));
            }
        }
        Kind::Todo => {
            b.fields(26.0, &[("List", 3.0), ("Date", 1.0)]);
            let top = 74.0;
            let due = RX - 70.0;
            let (frame, rule) = (b.frame(), b.rule());
            b.label(M + 22.0, top, "Task");
            b.label(due + 8.0, top, "Due");
            let row = 25.0;
            let mut y = top + 14.0;
            while y + row <= h - 30.0 {
                b.checkbox(M, y + 8.0, 11.0);
                b.seg(M + 18.0, y + row - 2.0, RX, y + row - 2.0, rule, 0.6);
                y += row;
            }
            b.seg(due, top - 2.0, due, y - 2.0, frame, 0.6);
        }
        Kind::Habits => {
            let (yy, mm) = t.date.map(|d| {
                let (y, m, _) = civil(d);
                (y, m)
            }).unwrap_or((0, 0));
            if t.date.is_some() {
                let ink = b.ink();
                b.text(M, 26.0, "Habit tracker", 20.0, ink, -1, -1);
                b.text(RX, 34.0, format!("{} {}", MONTHS[mm as usize - 1], yy), 12.0, DIM, 1, -1);
            } else {
                b.fields(26.0, &[("Habit tracker – month", 3.0)]);
            }
            let top = 76.0;
            let name_w = 150.0;
            let days_n = if t.date.is_some() { month_len(yy, mm) } else { 31 };
            let cw = (RX - M - name_w) / 31.0;
            let row = 30.0;
            let rows = 22;
            let (frame, rule, soft) = (b.frame(), b.rule(), b.soft());
            b.rrect_fill(M, top, RX, top + 20.0, 4.0, soft);
            b.label(M + 6.0, top + 6.5, "Habit");
            let y_end = top + 20.0 + rows as f32 * row;
            for d in 1..=31u32 {
                let x = M + name_w + (d - 1) as f32 * cw;
                if d <= days_n {
                    let ink = b.ink();
                    b.text(x + cw / 2.0, top + 6.0, d.to_string(), 6.0, ink, 0, -1);
                } else {
                    let pale = mix(WHITE, GUIDE_COLOR, 0.35);
                    b.fill(vec![[x, top + 20.0], [x + cw, top + 20.0], [x + cw, y_end], [x, y_end]], pale);
                }
                b.seg(x, top, x, y_end, rule, 0.5);
            }
            for r in 0..=rows {
                let y = top + 20.0 + r as f32 * row;
                b.seg(M, y, RX, y, rule, 0.5);
            }
            b.rrect_line(M, top, RX, y_end, 4.0, frame, 0.7);
            b.section(M, y_end + 14.0, RX, h - 30.0, "Notes", Some(20.0));
        }
        Kind::Budget => {
            match t.date {
                Some(d) => {
                    let (y, m, _) = civil(d);
                    let ink = b.ink();
                    b.text(M, 26.0, "Budget", 20.0, ink, -1, -1);
                    b.text(RX, 34.0, format!("{} {}", MONTHS[m as usize - 1], y), 12.0, DIM, 1, -1);
                }
                None => b.fields(26.0, &[("Budget – month", 3.0)]),
            }
            let cols: [(&str, f32); 3] = [("Item", 3.0), ("Planned", 1.2), ("Actual", 1.2)];
            let top = 76.0;
            b.label(M, top, "Income");
            let inc_y = top + 14.0;
            let row = 22.0;
            let inc_h = 20.0 + 6.0 * row;
            let xs = b.table(M, inc_y, RX, inc_y + inc_h, &cols, row);
            b.text(xs[1] - 6.0, inc_y + inc_h - row + 6.0, "Total", 8.0, DIM, 1, -1);
            let ey = inc_y + inc_h + 22.0;
            b.label(M, ey - 14.0, "Expenses");
            let exp_h = 20.0 + 17.0 * row;
            let xs = b.table(M, ey, RX, ey + exp_h, &[("Category", 3.0), ("Planned", 1.2), ("Actual", 1.2)], row);
            b.text(xs[1] - 6.0, ey + exp_h - row + 6.0, "Total", 8.0, DIM, 1, -1);
            b.section(M, ey + exp_h + 14.0, RX, h - 30.0, "Savings & notes", Some(20.0));
        }
        Kind::Meeting => {
            b.fields(26.0, &[("Meeting", 3.0), ("Date", 1.2), ("Time", 0.8)]);
            b.fields(66.0, &[("Attendees", 1.0)]);
            let mut y = 108.0;
            b.section(M, y, RX, y + 18.0 + 4.0 * 20.0 + 4.0, "Agenda", Some(20.0));
            for i in 0..4 {
                let ink = b.ink();
                b.text(M + 6.0, y + 18.0 + i as f32 * 20.0 + 7.0, format!("{}.", i + 1), 8.0, ink, -1, -1);
            }
            y += 18.0 + 4.0 * 20.0 + 4.0 + 12.0;
            let act_h = 20.0 + 6.0 * 24.0;
            let notes_end = h - 30.0 - act_h - 26.0;
            b.section(M, y, RX, notes_end, "Notes", Some(22.0));
            let ay = notes_end + 26.0;
            b.label(M, ay - 14.0, "Action items");
            let xs = b.table(M, ay, RX, ay + act_h, &[("Task", 4.0), ("Owner", 1.5), ("Due", 1.0)], 24.0);
            for i in 0..6 {
                b.checkbox(xs[0] + 6.0, ay + 20.0 + i as f32 * 24.0 + 7.0, 10.0);
            }
        }
        Kind::Kanban => {
            b.fields(26.0, &[("Project", 3.0), ("Date", 1.0)]);
            let top = 74.0;
            let gap = 10.0;
            let cw = (RX - M - 2.0 * gap) / 3.0;
            for (i, title) in ["To do", "Doing", "Done"].iter().enumerate() {
                let x0 = M + i as f32 * (cw + gap);
                b.section(x0, top, x0 + cw, h - 30.0, title, None);
                let faint = b.faint();
                let card = 82.0;
                let mut y = top + 28.0;
                while y + card <= h - 38.0 {
                    b.rrect_line(x0 + 8.0, y, x0 + cw - 8.0, y + card, 6.0, faint, 0.7);
                    y += card + 10.0;
                }
            }
        }
        Kind::ProsCons => {
            b.fields(26.0, &[("Decision", 3.0), ("Date", 1.0)]);
            let top = 74.0;
            let gap = 12.0;
            let cw = (RX - M - gap) / 2.0;
            let bottom = h - 30.0 - 130.0;
            b.section(M, top, M + cw, bottom, "Pros  +", Some(22.0));
            b.section(M + cw + gap, top, RX, bottom, "Cons  –", Some(22.0));
            b.section(M, bottom + 14.0, RX, h - 30.0, "Verdict", Some(22.0));
        }
        Kind::Storyboard => {
            b.fields(26.0, &[("Project", 3.0), ("Scene", 1.0), ("Page", 0.7)]);
            let top = 74.0;
            let gap = 16.0;
            let fw = (RX - M - gap) / 2.0;
            let fh = fw * 9.0 / 16.0;
            let cell = (h - 30.0 - top) / 3.0;
            for i in 0..6 {
                let (c, r) = (i % 2, i / 2);
                let x0 = M + c as f32 * (fw + gap);
                let y0 = top + r as f32 * cell;
                let (frame, soft) = (b.frame(), b.soft());
                b.rrect_fill(x0, y0, x0 + fw, y0 + fh, 4.0, soft);
                b.rrect_line(x0, y0, x0 + fw, y0 + fh, 4.0, frame, 0.9);
                let ink = b.ink();
                b.text(x0 + 6.0, y0 + 5.0, (i + 1).to_string(), 8.0, ink, -1, -1);
                b.ruled(x0, y0 + fh + 2.0, x0 + fw, y0 + cell - 12.0, 18.0);
            }
        }
        Kind::Journal => {
            let (big, small) = match t.date {
                Some(d) => {
                    let (y, m, day) = civil(d);
                    (format!("{} {}", day, MONTHS[m as usize - 1]), format!("{}, {}", WEEKDAYS[weekday(d)], y))
                }
                None => (String::new(), String::new()),
            };
            let top = b.date_head(t, &big, &small);
            b.label(M, top + 2.0, "Mood");
            let frame = b.frame();
            for i in 0..5 {
                let cx = M + 60.0 + i as f32 * 26.0;
                b.p.push(Prim::Dot { c: [cx, top + 6.0], r: 8.0, fill: None, stroke: Some(frame), width: 0.8 });
            }
            b.label(310.0, top + 2.0, "Weather");
            b.seg(370.0, top + 14.0, RX, top + 14.0, frame, 0.7);
            let gy = top + 30.0;
            b.section(M, gy, RX, gy + 18.0 + 3.0 * 22.0 + 4.0, "Grateful for", Some(22.0));
            let ly = gy + 18.0 + 3.0 * 22.0 + 4.0 + 10.0;
            b.ruled(M, ly, RX, h - 30.0, 22.0);
        }
        Kind::MindMap => {
            b.dots(M, 40.0, RX, h - 30.0, 14.17);
            let (cx, cy) = (w / 2.0, h / 2.0);
            let (soft, frame) = (b.soft(), b.frame());
            let ell: Vec<[f32; 2]> = (0..48)
                .map(|i| {
                    let a = i as f32 / 48.0 * std::f32::consts::TAU;
                    [cx + 92.0 * a.cos(), cy + 46.0 * a.sin()]
                })
                .collect();
            b.fill(ell.clone(), soft);
            b.poly(ell, frame, 1.2, true);
            let faint = mix(WHITE, b.tint, 0.3);
            b.text(cx, cy, "Main idea", 9.0, faint, 0, 0);
            for k in 0..6 {
                let a = (k as f32 * 60.0 + 30.0).to_radians();
                let (ex, ey) = (cx + 92.0 * a.cos(), cy + 46.0 * a.sin());
                b.dashed(ex, ey, cx + 190.0 * a.cos(), cy + 150.0 * a.sin(), faint, 0.7);
            }
        }
        Kind::ReadingLog => {
            let ink = b.ink();
            b.text(M, 26.0, "Reading log", 20.0, ink, -1, -1);
            let top = 70.0;
            let row = 40.0;
            let xs = b.table(M, top, RX, h - 30.0, &[("Title", 3.0), ("Author", 2.0), ("Started", 1.1), ("Finished", 1.1), ("Rating", 1.5)], row);
            let frame = b.frame();
            let mut y = top + 20.0;
            while y + row <= h - 30.0 + 0.5 {
                let x0 = xs[4] + 8.0;
                let sw = (xs[5] - xs[4] - 16.0) / 5.0;
                for k in 0..5 {
                    b.poly(star(x0 + sw * (k as f32 + 0.5), y + row / 2.0, sw * 0.42), frame, 0.6, true);
                }
                y += row;
            }
        }
    }
    Drawing { prims: b.p, errors: Vec::new(), frame: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for z in [-800, -1, 0, 1, 59, 365, 10_957, 20_418, 25_000] {
            let (y, m, d) = civil(z);
            assert_eq!(days(y, m, d), z, "{z}");
        }
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(weekday(0), 3); // a Thursday
        assert_eq!(days(2026, 11, 26) - days(2026, 11, 23), 3);
        assert_eq!(weekday(days(2026, 11, 26)), 3); // Thursday 26 November 2026
        assert_eq!(month_len(2024, 2), 29);
        assert_eq!(month_len(2026, 2), 28);
        assert_eq!(month_len(2026, 12), 31);
        assert_eq!(iso_week(days(2026, 11, 26)), 48);
        assert_eq!(iso_week(days(2027, 1, 1)), 53); // Friday 1 Jan 2027 is in week 53 of 2026
        assert_eq!(iso_week(days(2026, 1, 1)), 1);
    }

    #[test]
    fn planner_pages_move_on() {
        let d = days(2026, 11, 26);
        let day = Template { kind: Kind::Daily, tint: 0, date: Some(d) };
        assert_eq!(day.next().date, Some(d + 1));
        let wk = Template { kind: Kind::Weekly, tint: 0, date: Some(align(Kind::Weekly, d)) };
        assert_eq!(civil(wk.date.unwrap()), (2026, 11, 23));
        assert_eq!(weekday(wk.next().date.unwrap()), 0);
        let mo = Template { kind: Kind::Monthly, tint: 0, date: Some(align(Kind::Monthly, d)) };
        assert_eq!(civil(mo.next().date.unwrap()), (2026, 12, 1));
        assert_eq!(civil(mo.next().next().date.unwrap()), (2027, 1, 1));
        assert_eq!(civil(mo.previous().date.unwrap()), (2026, 10, 1));
        assert_eq!(day.date_label().unwrap(), "Thu 26 Nov 2026");
    }

    #[test]
    fn every_template_draws_inside_the_page() {
        for kind in Kind::ALL {
            for date in [None, Some(days(2026, 2, 1))] {
                let t = Template { kind, tint: 2, date };
                let d = render(&t);
                assert!(!d.prims.is_empty(), "{kind:?} draws something");
                for p in &d.prims {
                    let pts: Vec<[f32; 2]> = match p {
                        Prim::Line { pts, .. } | Prim::Fill { pts, .. } => pts.clone(),
                        Prim::Dot { c, .. } => vec![*c],
                        Prim::Text { at, .. } => vec![*at],
                    };
                    for q in pts {
                        assert!(q[0] >= -1.0 && q[0] <= PAGE_W + 1.0 && q[1] >= -1.0 && q[1] <= PAGE_H + 1.0, "{kind:?} {q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_layouts_still_load() {
        let t: Template = serde_json::from_str(r#"{"kind":"SomethingNew","tint":1}"#).unwrap();
        assert_eq!(t.kind, Kind::Unknown);
    }
}
