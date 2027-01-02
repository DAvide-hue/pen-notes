//! Charts that stay editable: function graphs, Bode, Nyquist, step response, pole–zero map,
//! root locus and phase portraits.
//!
//! A chart sits on the page like a picture (it can be moved, resized, copied, moved to another
//! page), but instead of pixels it keeps its settings: the formulas, colours, ranges and, for a
//! phase portrait, where each trajectory starts. It is drawn from them as lines and text, the same
//! way on screen and in an exported PDF, so it stays sharp at any zoom and can be changed later.

use crate::expr::{self, C, Tf};
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------------ settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Kind {
    #[default]
    Function,
    Bode,
    Nyquist,
    Step,
    PoleZero,
    RootLocus,
    Phase,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Function, Kind::Bode, Kind::Nyquist, Kind::Step, Kind::PoleZero, Kind::RootLocus, Kind::Phase];
    /// The kinds that draw transfer functions G(s), and can be switched from one to another.
    pub const SYSTEM: [Kind; 5] = [Kind::Bode, Kind::Nyquist, Kind::Step, Kind::PoleZero, Kind::RootLocus];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Function => "Function graph",
            Kind::Bode => "Bode plot",
            Kind::Nyquist => "Nyquist plot",
            Kind::Step => "Step response",
            Kind::PoleZero => "Pole\u{2013}zero map",
            Kind::RootLocus => "Root locus",
            Kind::Phase => "Phase portrait",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Kind::Function => "Graph",
            Kind::Bode => "Bode",
            Kind::Nyquist => "Nyquist",
            Kind::Step => "Step",
            Kind::PoleZero => "Poles/zeros",
            Kind::RootLocus => "Root locus",
            Kind::Phase => "Phase portrait",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            Kind::Function => "y = f(x), one or more curves",
            Kind::Bode => "Magnitude and phase of G(s), with margins",
            Kind::Nyquist => "G(j\u{03c9}) in the complex plane",
            Kind::Step => "Step or impulse response of G(s)",
            Kind::PoleZero => "Poles \u{00d7} and zeros \u{25cb} of G(s)",
            Kind::RootLocus => "Closed-loop poles as the gain K grows",
            Kind::Phase => "x' = f(x, y), y' = g(x, y), with trajectories",
        }
    }
    pub fn is_system(self) -> bool {
        Self::SYSTEM.contains(&self)
    }
    /// Size on the page when inserted, in points.
    pub fn default_size(self) -> (f32, f32) {
        match self {
            Kind::Function | Kind::Step => (320.0, 220.0),
            Kind::Bode => (320.0, 300.0),
            Kind::Nyquist | Kind::RootLocus => (290.0, 260.0),
            Kind::PoleZero => (270.0, 240.0),
            Kind::Phase => (320.0, 260.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub expr: String,
    pub color: [u8; 4],
}

/// A phase-portrait trajectory, by where it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trajectory {
    pub x: f64,
    pub y: f64,
    pub color: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagram {
    pub kind: Kind,
    pub title: String,
    pub grid: bool,
    pub line_width: f32,
    /// y = f(x) for a function graph, G(s) for the system charts.
    pub curves: Vec<Curve>,
    /// x range (function graph, phase portrait).
    pub x_min: f64,
    pub x_max: f64,
    /// y range: chosen from the curves when `y_auto` (phase portraits always use it as set).
    pub y_auto: bool,
    pub y_min: f64,
    pub y_max: f64,
    /// Frequency range (Bode, Nyquist) in rad/s.
    pub w_auto: bool,
    pub w_min: f64,
    pub w_max: f64,
    pub show_mag: bool,
    pub show_phase: bool,
    /// Bode: gain and phase margins.
    pub margins: bool,
    /// Step response: how long, impulse instead of step, the final value.
    pub t_auto: bool,
    pub t_end: f64,
    pub impulse: bool,
    pub final_value: bool,
    /// Phase portrait: x' = fx, y' = fy.
    pub fx: String,
    pub fy: String,
    pub field: bool,
    pub field_density: u32,
    pub field_color: [u8; 4],
    pub trajectories: Vec<Trajectory>,
    pub t_max: f64,
    pub backward: bool,
    pub equilibria: bool,
    pub nullclines: bool,
}

pub const BLUE: [u8; 4] = [0x2D, 0x6C, 0xDF, 0xFF];
pub const RED: [u8; 4] = [0xD6, 0x45, 0x3D, 0xFF];
pub const GREEN: [u8; 4] = [0x2E, 0x9E, 0x4F, 0xFF];
pub const AMBER: [u8; 4] = [0xE3, 0x9A, 0x12, 0xFF];
pub const TEAL: [u8; 4] = [0x0F, 0x9A, 0xA8, 0xFF];
pub const PINK: [u8; 4] = [0xD6, 0x4A, 0x8E, 0xFF];
const TEXT: [u8; 4] = [0x3C, 0x3C, 0x44, 0xFF];
const AXIS: [u8; 4] = [0x6E, 0x6E, 0x76, 0xFF];
const GRID: [u8; 4] = [0xDC, 0xDC, 0xE2, 0xFF];
const GRID_MINOR: [u8; 4] = [0xEE, 0xEE, 0xF2, 0xFF];
const FIELD: [u8; 4] = [0x9A, 0x9A, 0xA4, 0xFF];

/// Colours given to new curves and trajectories, in turn.
pub const CYCLE: [[u8; 4]; 6] = [BLUE, RED, GREEN, AMBER, TEAL, PINK];

impl Default for Diagram {
    fn default() -> Self {
        Self {
            kind: Kind::Function,
            title: String::new(),
            grid: true,
            line_width: 1.4,
            curves: vec![Curve { expr: "sin(x)".into(), color: BLUE }],
            x_min: -6.5,
            x_max: 6.5,
            y_auto: true,
            y_min: -1.5,
            y_max: 1.5,
            w_auto: true,
            w_min: 0.01,
            w_max: 100.0,
            show_mag: true,
            show_phase: true,
            margins: true,
            t_auto: true,
            t_end: 10.0,
            impulse: false,
            final_value: true,
            fx: "y".into(),
            fy: "-sin(x) - 0.3y".into(),
            field: true,
            field_density: 17,
            field_color: FIELD,
            trajectories: Vec::new(),
            t_max: 20.0,
            backward: false,
            equilibria: true,
            nullclines: false,
        }
    }
}

impl Diagram {
    pub fn new(kind: Kind) -> Self {
        let mut d = Diagram { kind, ..Default::default() };
        let tf = |s: &str| vec![Curve { expr: s.into(), color: BLUE }];
        match kind {
            Kind::Function => {}
            Kind::Bode | Kind::Step => d.curves = tf("10/(s^2 + 2s + 10)"),
            Kind::Nyquist => d.curves = tf("2/((s+1)(0.5s+1)(0.2s+1))"),
            Kind::PoleZero => d.curves = tf("(s+2)/((s+1)(s^2+2s+5))"),
            Kind::RootLocus => d.curves = tf("1/(s(s+2)(s+5))"),
            Kind::Phase => {
                d.curves.clear();
                d.x_min = -7.0;
                d.x_max = 7.0;
                d.y_min = -3.5;
                d.y_max = 3.5;
                d.trajectories = vec![
                    Trajectory { x: -6.5, y: 3.0, color: BLUE },
                    Trajectory { x: 6.5, y: -3.0, color: RED },
                    Trajectory { x: -6.5, y: 2.2, color: GREEN },
                    Trajectory { x: 6.5, y: -2.2, color: AMBER },
                    Trajectory { x: 2.5, y: 0.0, color: TEAL },
                ];
            }
        }
        d
    }
}

/// Ready-made examples for the editor's "Examples" menu.
pub fn system_examples() -> &'static [(&'static str, &'static str)] {
    &[
        ("First order", "1/(s+1)"),
        ("Second order, \u{03b6} = 0.3", "10/(s^2 + 2s + 10)"),
        ("Two real poles", "4/((s+1)(s+4))"),
        ("Type 1 (integrator)", "5/(s(s+2))"),
        ("Three poles", "1/(s(s+2)(s+5))"),
        ("Lead compensator", "(s+1)/(0.1s+1)"),
        ("Zero in the right half", "(1-s)/(s+1)^2"),
        ("Unstable pole", "1/(s-1)"),
    ]
}

pub fn function_examples() -> &'static [(&'static str, &'static str)] {
    &[
        ("Sine", "sin(x)"),
        ("Parabola", "x^2 - 2"),
        ("Damped oscillation", "exp(-0.3x) cos(2x)"),
        ("Gaussian", "exp(-x^2/2)"),
        ("Tangent", "tan(x)"),
        ("Absolute value", "abs(x) - 1"),
        ("Logistic", "1/(1 + exp(-x))"),
    ]
}

/// (name, x', y', x range, y range)
pub fn phase_examples() -> &'static [(&'static str, &'static str, &'static str, f64, f64)] {
    &[
        ("Damped pendulum", "y", "-sin(x) - 0.3y", 7.0, 3.5),
        ("Undamped pendulum", "y", "-sin(x)", 7.0, 3.5),
        ("Van der Pol", "y", "(1 - x^2) y - x", 4.0, 4.0),
        ("Lotka\u{2013}Volterra", "x(1 - 0.5y)", "y(0.5x - 1)", 6.0, 6.0),
        ("Stable focus", "-0.5x + 2y", "-2x - 0.5y", 3.0, 3.0),
        ("Centre", "y", "-x", 3.0, 3.0),
        ("Saddle", "x + y", "4x + y", 3.0, 3.0),
        ("Stable node", "-x", "-3y", 3.0, 3.0),
        ("Duffing", "y", "x - x^3 - 0.2y", 2.0, 1.5),
    ]
}

// ------------------------------------------------------------------ drawing instructions

/// What a chart is drawn with, in its own box (0,0)–(w,h), in page points (y down).
#[derive(Clone, Debug)]
pub enum Prim {
    Line { pts: Vec<[f32; 2]>, color: [u8; 4], width: f32, dash: bool },
    Fill { pts: Vec<[f32; 2]>, color: [u8; 4] },
    Dot { c: [f32; 2], r: f32, fill: Option<[u8; 4]>, stroke: Option<[u8; 4]>, width: f32 },
    /// `h`, `v`: -1 left / top, 0 centre, 1 right / bottom of the text at `at`. `up`: written
    /// from bottom to top, centred on `at`.
    Text { at: [f32; 2], text: String, size: f32, color: [u8; 4], h: i8, v: i8, up: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub min: f64,
    pub max: f64,
    pub log: bool,
}

impl Axis {
    fn lin(min: f64, max: f64) -> Self {
        Self { min, max, log: false }
    }
    fn t(&self, v: f64) -> f64 {
        if self.log {
            (v.log10() - self.min.log10()) / (self.max.log10() - self.min.log10())
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }
    fn inv(&self, t: f64) -> f64 {
        if self.log {
            10f64.powf(self.min.log10() + t * (self.max.log10() - self.min.log10()))
        } else {
            self.min + t * (self.max - self.min)
        }
    }
}

/// A plot area inside the chart box and the data range it shows.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub ax: Axis,
    pub ay: Axis,
}

impl Frame {
    fn lx(&self, x: f64) -> f64 {
        self.x0 as f64 + self.ax.t(x) * (self.x1 - self.x0) as f64
    }
    fn ly(&self, y: f64) -> f64 {
        self.y1 as f64 - self.ay.t(y) * (self.y1 - self.y0) as f64
    }
    pub fn to_local(&self, x: f64, y: f64) -> [f32; 2] {
        [self.lx(x) as f32, self.ly(y) as f32]
    }
    pub fn to_data(&self, p: [f32; 2]) -> (f64, f64) {
        let tx = ((p[0] - self.x0) / (self.x1 - self.x0)) as f64;
        let ty = ((self.y1 - p[1]) / (self.y1 - self.y0)) as f64;
        (self.ax.inv(tx), self.ay.inv(ty))
    }
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x0 && p[0] <= self.x1 && p[1] >= self.y0 && p[1] <= self.y1
    }
    fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    fn h(&self) -> f32 {
        self.y1 - self.y0
    }
}

/// A chart worked out for one size: what to draw, what went wrong, and (phase portraits) the
/// plot area, so a tap on the chart can be turned into x and y.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    pub prims: Vec<Prim>,
    pub errors: Vec<String>,
    pub frame: Option<Frame>,
}

struct B {
    p: Vec<Prim>,
    errors: Vec<String>,
}

const TICK: f32 = 6.5;
const LABEL: f32 = 7.5;

impl B {
    fn line(&mut self, pts: Vec<[f32; 2]>, color: [u8; 4], width: f32, dash: bool) {
        if pts.len() >= 2 {
            self.p.push(Prim::Line { pts, color, width, dash });
        }
    }
    fn seg(&mut self, a: [f32; 2], b: [f32; 2], color: [u8; 4], width: f32, dash: bool) {
        self.line(vec![a, b], color, width, dash);
    }
    fn text(&mut self, at: [f32; 2], text: impl Into<String>, size: f32, color: [u8; 4], h: i8, v: i8) {
        self.p.push(Prim::Text { at, text: text.into(), size, color, h, v, up: false });
    }
    fn text_up(&mut self, at: [f32; 2], text: impl Into<String>, size: f32, color: [u8; 4]) {
        self.p.push(Prim::Text { at, text: text.into(), size, color, h: 0, v: 0, up: true });
    }
    fn circle(&mut self, c: [f32; 2], r: f32, fill: Option<[u8; 4]>, stroke: Option<[u8; 4]>, width: f32) {
        self.p.push(Prim::Dot { c, r, fill, stroke, width });
    }
    fn cross(&mut self, c: [f32; 2], r: f32, color: [u8; 4], width: f32) {
        self.seg([c[0] - r, c[1] - r], [c[0] + r, c[1] + r], color, width, false);
        self.seg([c[0] - r, c[1] + r], [c[0] + r, c[1] - r], color, width, false);
    }
    /// A filled arrowhead with its tip at `tip`, pointing along `dir`.
    fn arrow(&mut self, tip: [f32; 2], dir: [f32; 2], size: f32, color: [u8; 4]) {
        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
        if len < 1e-6 {
            return;
        }
        let (dx, dy) = (dir[0] / len, dir[1] / len);
        let back = [tip[0] - dx * size, tip[1] - dy * size];
        let (nx, ny) = (-dy * size * 0.45, dx * size * 0.45);
        self.p.push(Prim::Fill { pts: vec![tip, [back[0] + nx, back[1] + ny], [back[0] - nx, back[1] - ny]], color });
    }
    /// A curve given in data coordinates, cut to the plot area. `jumps`: don't join points that
    /// leave the area on opposite sides (tan(x) near its poles).
    fn data_line(&mut self, f: &Frame, pts: &[(f64, f64)], color: [u8; 4], width: f32, dash: bool, jumps: bool) {
        let local: Vec<[f64; 2]> = pts.iter().map(|&(x, y)| [f.lx(x), f.ly(y)]).collect();
        let r = [f.x0 as f64, f.y0 as f64, f.x1 as f64, f.y1 as f64];
        for part in clip_polyline(&local, r, jumps) {
            self.line(part, color, width, dash);
        }
    }
}

fn finite2(p: [f64; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite() && p[0].abs() < 1e9 && p[1].abs() < 1e9
}

/// Liang–Barsky: the part of segment a→b inside r, as (start, end, start moved, end moved).
fn clip_seg(a: [f64; 2], b: [f64; 2], r: [f64; 4]) -> Option<([f64; 2], [f64; 2], bool, bool)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    for (p, q) in [(-dx, a[0] - r[0]), (dx, r[2] - a[0]), (-dy, a[1] - r[1]), (dy, r[3] - a[1])] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    Some(([a[0] + t0 * dx, a[1] + t0 * dy], [a[0] + t1 * dx, a[1] + t1 * dy], t0 > 0.0, t1 < 1.0))
}

fn clip_polyline(pts: &[[f64; 2]], r: [f64; 4], jumps: bool) -> Vec<Vec<[f32; 2]>> {
    let mut out = Vec::new();
    let mut cur: Vec<[f32; 2]> = Vec::new();
    let f = |p: [f64; 2]| [p[0] as f32, p[1] as f32];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let jump = jumps && ((a[1] < r[1] && b[1] > r[3]) || (a[1] > r[3] && b[1] < r[1]));
        if !finite2(a) || !finite2(b) || jump {
            if cur.len() >= 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            continue;
        }
        match clip_seg(a, b, r) {
            Some((p, q, moved_a, moved_b)) => {
                if cur.is_empty() || moved_a {
                    if cur.len() >= 2 {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                    cur.push(f(p));
                }
                cur.push(f(q));
                if moved_b {
                    if cur.len() >= 2 {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
            }
            None => {
                if cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

// ------------------------------------------------------------------ axes

fn nice_step(span: f64, target: f64) -> f64 {
    let raw = span / target.max(1.0);
    if !(raw > 0.0) || !raw.is_finite() {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let k = if n < 1.5 {
        1.0
    } else if n < 3.5 {
        2.0
    } else if n < 7.5 {
        5.0
    } else {
        10.0
    };
    k * mag
}

fn ticks(min: f64, max: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut v = (min / step).ceil() * step;
    while v <= max + step * 1e-9 && out.len() < 200 {
        out.push(if v.abs() < step * 1e-9 { 0.0 } else { v });
        v += step;
    }
    out
}

pub fn fmt_num(v: f64, step: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e5 || v.abs() < 1e-3 {
        let s = format!("{v:.1e}");
        return s.replace(".0e", "e");
    }
    let decimals = (-(step.log10().floor())).max(0.0) as usize;
    let decimals = if (step * 10f64.powi(decimals as i32) - 2.5).abs() < 1e-6 { decimals + 1 } else { decimals };
    format!("{:.*}", decimals.min(6), v)
}

fn fmt_decade(k: i32) -> String {
    if (-3..=4).contains(&k) {
        let v = 10f64.powi(k);
        if k < 0 {
            format!("{:.*}", (-k) as usize, v)
        } else {
            format!("{v:.0}")
        }
    } else {
        format!("1e{k}")
    }
}

/// Size the plot area inside `area`, leaving room for tick labels and axis names.
fn inner(area: [f32; 4], xticks: bool, xlabel: bool, ylabel: bool) -> [f32; 4] {
    [
        area[0] + 27.0 + if ylabel { 10.0 } else { 0.0 },
        area[1] + 4.0,
        area[2] - 8.0,
        area[3] - if xticks { 11.0 } else { 3.0 } - if xlabel { 10.0 } else { 0.0 },
    ]
}

struct AxesOpts<'a> {
    grid: bool,
    xticks: bool,
    xlabel: Option<&'a str>,
    ylabel: Option<&'a str>,
    zero_axes: bool,
    /// Fixed y tick spacing (Bode phase in steps of 45°).
    y_step: Option<f64>,
}

fn draw_axes(b: &mut B, f: &Frame, area: [f32; 4], o: &AxesOpts) {
    // Grid.
    let xs: Vec<(f64, bool)> = if f.ax.log {
        let (k0, k1) = (f.ax.min.log10().floor() as i32, f.ax.max.log10().ceil() as i32);
        let mut v = Vec::new();
        for k in k0..=k1 {
            for m in 1..10 {
                let x = m as f64 * 10f64.powi(k);
                if x >= f.ax.min * 0.999 && x <= f.ax.max * 1.001 {
                    v.push((x, m == 1));
                }
            }
        }
        v
    } else {
        let step = nice_step(f.ax.max - f.ax.min, (f.w() / 55.0) as f64);
        ticks(f.ax.min, f.ax.max, step).into_iter().map(|x| (x, true)).collect()
    };
    let ystep = o.y_step.unwrap_or_else(|| nice_step(f.ay.max - f.ay.min, (f.h() / 30.0) as f64));
    let ys = ticks(f.ay.min, f.ay.max, ystep);
    if o.grid {
        for &(x, major) in &xs {
            let lx = f.lx(x) as f32;
            b.seg([lx, f.y0], [lx, f.y1], if major { GRID } else { GRID_MINOR }, if major { 0.45 } else { 0.35 }, false);
        }
        for &y in &ys {
            let ly = f.ly(y) as f32;
            b.seg([f.x0, ly], [f.x1, ly], GRID, 0.45, false);
        }
    }
    if o.zero_axes {
        if !f.ax.log && f.ax.min < 0.0 && f.ax.max > 0.0 {
            let lx = f.lx(0.0) as f32;
            b.seg([lx, f.y0], [lx, f.y1], AXIS, 0.7, false);
        }
        if f.ay.min < 0.0 && f.ay.max > 0.0 {
            let ly = f.ly(0.0) as f32;
            b.seg([f.x0, ly], [f.x1, ly], AXIS, 0.7, false);
        }
    }
    b.line(vec![[f.x0, f.y0], [f.x1, f.y0], [f.x1, f.y1], [f.x0, f.y1], [f.x0, f.y0]], AXIS, 0.6, false);
    // Tick labels.
    if o.xticks {
        let xstep = if f.ax.log { 0.0 } else { nice_step(f.ax.max - f.ax.min, (f.w() / 55.0) as f64) };
        for &(x, major) in &xs {
            if !major {
                continue;
            }
            let label = if f.ax.log { fmt_decade(x.log10().round() as i32) } else { fmt_num(x, xstep) };
            b.text([f.lx(x) as f32, f.y1 + 2.0], label, TICK, TEXT, 0, -1);
        }
    }
    for &y in &ys {
        b.text([f.x0 - 3.0, f.ly(y) as f32], fmt_num(y, ystep), TICK, TEXT, 1, 0);
    }
    if let Some(l) = o.xlabel {
        b.text([(f.x0 + f.x1) / 2.0, area[3] - 1.0], l, LABEL, TEXT, 0, 1);
    }
    if let Some(l) = o.ylabel {
        b.text_up([area[0] + 5.0, (f.y0 + f.y1) / 2.0], l, LABEL, TEXT);
    }
}

fn pad_range(min: f64, max: f64, frac: f64, min_span: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (min, max);
    if !(lo.is_finite() && hi.is_finite()) {
        return (-1.0, 1.0);
    }
    if hi - lo < min_span {
        let c = (lo + hi) / 2.0;
        lo = c - min_span / 2.0;
        hi = c + min_span / 2.0;
    }
    let pad = (hi - lo) * frac;
    (lo - pad, hi + pad)
}

/// The range that holds most values (outliers near poles left out).
fn robust_range(vals: &mut Vec<f64>, lo_q: f64, hi_q: f64) -> Option<(f64, f64)> {
    vals.retain(|v| v.is_finite());
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let n = vals.len() - 1;
    Some((vals[(n as f64 * lo_q).round() as usize], vals[(n as f64 * hi_q).round() as usize]))
}

/// Same scale on both axes (the complex plane).
fn equalize(ax: &mut Axis, ay: &mut Axis, fw: f64, fh: f64) {
    let ux = (ax.max - ax.min) / fw;
    let uy = (ay.max - ay.min) / fh;
    if ux > uy {
        let c = (ay.min + ay.max) / 2.0;
        let half = ux * fh / 2.0;
        ay.min = c - half;
        ay.max = c + half;
    } else {
        let c = (ax.min + ax.max) / 2.0;
        let half = uy * fw / 2.0;
        ax.min = c - half;
        ax.max = c + half;
    }
}

fn legend(b: &mut B, f: &Frame, entries: &[(String, [u8; 4])], lw: f32) {
    if entries.len() < 2 {
        return;
    }
    for (i, (text, color)) in entries.iter().enumerate() {
        let y = f.y0 + 7.0 + i as f32 * 9.0;
        let x = f.x0 + 5.0;
        b.seg([x, y], [x + 10.0, y], *color, lw, false);
        let mut t: String = text.chars().take(34).collect();
        if text.chars().count() > 34 {
            t.push('\u{2026}');
        }
        b.text([x + 13.0, y], t, TICK, TEXT, -1, 0);
    }
}

// ------------------------------------------------------------------ the charts

/// Work out a chart for a box of `w` × `h` points.
pub fn render(d: &Diagram, w: f32, h: f32) -> Drawing {
    let mut b = B { p: Vec::new(), errors: Vec::new() };
    let mut top = 2.0;
    if !d.title.trim().is_empty() {
        b.text([w / 2.0, 3.0], d.title.trim(), 9.0, TEXT, 0, -1);
        top = 15.0;
    }
    let area = [2.0, top, w - 2.0, h - 2.0];
    let lw = d.line_width.clamp(0.3, 6.0);
    let frame = match d.kind {
        Kind::Function => function(&mut b, d, area, lw),
        Kind::Bode => {
            bode(&mut b, d, area, lw);
            None
        }
        Kind::Nyquist => nyquist(&mut b, d, area, lw),
        Kind::Step => step(&mut b, d, area, lw),
        Kind::PoleZero => pole_zero(&mut b, d, area, lw),
        Kind::RootLocus => root_locus(&mut b, d, area, lw),
        Kind::Phase => phase(&mut b, d, area, lw),
    };
    Drawing { prims: b.p, errors: b.errors, frame }
}

fn parse_tfs(b: &mut B, d: &Diagram) -> Vec<(Tf, [u8; 4], String)> {
    let mut out = Vec::new();
    let many = d.curves.len() > 1;
    for (i, c) in d.curves.iter().enumerate() {
        match expr::parse_tf(&c.expr) {
            Ok(tf) => out.push((tf, c.color, c.expr.trim().to_owned())),
            Err(e) => b.errors.push(if many { format!("G{}(s): {e}", i + 1) } else { format!("G(s): {e}") }),
        }
    }
    out
}

fn function(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let (x0, x1) = if d.x_max > d.x_min { (d.x_min, d.x_max) } else { (-1.0, 1.0) };
    let n = 700;
    let mut curves = Vec::new();
    let many = d.curves.len() > 1;
    for (i, c) in d.curves.iter().enumerate() {
        match expr::parse(&c.expr, &["x"]) {
            Ok(node) => {
                let pts: Vec<(f64, f64)> = (0..=n)
                    .map(|k| {
                        let x = x0 + (x1 - x0) * k as f64 / n as f64;
                        (x, node.eval(&[x]))
                    })
                    .collect();
                curves.push((pts, c.color, c.expr.trim().to_owned()));
            }
            Err(e) => b.errors.push(if many { format!("Curve {}: {e}", i + 1) } else { e.0 }),
        }
    }
    let (y0, y1) = if d.y_auto {
        let mut ys: Vec<f64> = curves.iter().flat_map(|(p, _, _)| p.iter().map(|q| q.1)).collect();
        match robust_range(&mut ys, 0.02, 0.98) {
            Some((lo, hi)) => pad_range(lo, hi, 0.08, 1e-6_f64.max((hi.abs() + lo.abs()) * 1e-3).max(0.5)),
            None => (-1.0, 1.0),
        }
    } else if d.y_max > d.y_min {
        (d.y_min, d.y_max)
    } else {
        (-1.0, 1.0)
    };
    let r = inner(area, true, true, true);
    let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax: Axis::lin(x0, x1), ay: Axis::lin(y0, y1) };
    draw_axes(b, &f, area, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("x"), ylabel: Some("y"), zero_axes: true, y_step: None });
    for (pts, color, _) in &curves {
        b.data_line(&f, pts, *color, lw, false, true);
    }
    let entries: Vec<(String, [u8; 4])> = curves.iter().map(|(_, c, e)| (format!("y = {e}"), *c)).collect();
    legend(b, &f, &entries, lw);
    Some(f)
}

fn auto_freq(tfs: &[(Tf, [u8; 4], String)]) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = 0.0f64;
    for (tf, _, _) in tfs {
        for r in tf.poles().into_iter().chain(tf.zeros()) {
            let m = r.abs();
            if m > 1e-9 {
                lo = lo.min(m);
                hi = hi.max(m);
            }
        }
    }
    if !lo.is_finite() {
        return (0.01, 100.0);
    }
    let a = 10f64.powf(lo.log10().floor() - 1.0);
    let z = 10f64.powf(hi.log10().ceil() + 1.0);
    let z = z.max(a * 1000.0);
    (a.max(1e-6), z.min(a * 1e8))
}

/// Phase of G(jω) in degrees, continuous in ω: the sum of the angles of each zero and pole.
fn phase_parts(tf: &Tf) -> (f64, Vec<C>, Vec<C>) {
    let k = tf.num.last().copied().unwrap_or(1.0) / tf.den.last().copied().unwrap_or(1.0);
    let base = if k < 0.0 { -180.0 } else { 0.0 };
    (base, tf.zeros(), tf.poles())
}

fn phase_at(parts: &(f64, Vec<C>, Vec<C>), w: f64) -> f64 {
    let jw = C::new(0.0, w);
    let mut ph = parts.0;
    for z in &parts.1 {
        ph += (jw - *z).arg().to_degrees();
    }
    for p in &parts.2 {
        ph -= (jw - *p).arg().to_degrees();
    }
    ph
}

fn bode(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) {
    let tfs = parse_tfs(b, d);
    let (w0, w1) = if d.w_auto || !(d.w_max > d.w_min && d.w_min > 0.0) { auto_freq(&tfs) } else { (d.w_min, d.w_max) };
    let n = 500;
    let ws: Vec<f64> = (0..=n).map(|k| 10f64.powf(w0.log10() + (w1.log10() - w0.log10()) * k as f64 / n as f64)).collect();
    struct Data {
        mag: Vec<f64>,
        ph: Vec<f64>,
        color: [u8; 4],
        name: String,
    }
    let data: Vec<Data> = tfs
        .iter()
        .map(|(tf, color, name)| {
            let parts = phase_parts(tf);
            let mag = ws.iter().map(|&w| 20.0 * tf.at(C::new(0.0, w)).abs().log10()).collect();
            let ph = ws.iter().map(|&w| phase_at(&parts, w)).collect();
            Data { mag, ph, color: *color, name: name.clone() }
        })
        .collect();
    let (show_mag, show_phase) = if !d.show_mag && !d.show_phase { (true, true) } else { (d.show_mag, d.show_phase) };
    let full = inner(area, true, true, true);
    let (mag_r, ph_r) = if show_mag && show_phase {
        let mid = (full[1] + full[3]) / 2.0;
        (Some([full[0], full[1], full[2], mid - 5.0]), Some([full[0], mid + 5.0, full[2], full[3]]))
    } else if show_mag {
        (Some(full), None)
    } else {
        (None, Some(full))
    };
    let ax = Axis { min: w0, max: w1, log: true };
    let pairs: Vec<(f64, f64)> = Vec::new();
    let _ = pairs;
    let mut margin_lines: Vec<(String, [u8; 4])> = Vec::new();
    let mut mag_f: Option<Frame> = None;
    if let Some(r) = mag_r {
        let mut all: Vec<f64> = data.iter().flat_map(|d| d.mag.iter().copied()).collect();
        let (lo, hi) = robust_range(&mut all, 0.0, 1.0).unwrap_or((-40.0, 20.0));
        let lo = (lo.max(-400.0) / 10.0).floor() * 10.0 - 5.0;
        let hi = (hi.min(400.0) / 10.0).ceil() * 10.0 + 5.0;
        let (lo, hi) = if hi - lo < 30.0 { (lo - 10.0, hi + 10.0) } else { (lo, hi) };
        let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax, ay: Axis::lin(lo, hi) };
        let a = [area[0], r[1], area[2], if ph_r.is_some() { r[3] } else { area[3] }];
        let xl = if ph_r.is_none() { Some("Frequency (rad/s)") } else { None };
        draw_axes(b, &f, a, &AxesOpts { grid: d.grid, xticks: ph_r.is_none(), xlabel: xl, ylabel: Some("Magnitude (dB)"), zero_axes: false, y_step: None });
        if f.ay.min < 0.0 && f.ay.max > 0.0 {
            let y = f.ly(0.0) as f32;
            b.seg([f.x0, y], [f.x1, y], AXIS, 0.6, false);
        }
        for dd in &data {
            let pts: Vec<(f64, f64)> = ws.iter().copied().zip(dd.mag.iter().copied()).collect();
            b.data_line(&f, &pts, dd.color, lw, false, false);
        }
        mag_f = Some(f);
    }
    let mut ph_f: Option<Frame> = None;
    if let Some(r) = ph_r {
        let mut all: Vec<f64> = data.iter().flat_map(|d| d.ph.iter().copied()).collect();
        let (lo, hi) = robust_range(&mut all, 0.0, 1.0).unwrap_or((-180.0, 0.0));
        let (lo, hi) = if d.margins { (lo.min(-180.0), hi.max(-180.0)) } else { (lo, hi) };
        let span = hi - lo;
        let step = if span <= 200.0 {
            45.0
        } else if span <= 500.0 {
            90.0
        } else {
            180.0
        };
        let mut lo = (lo / step).floor() * step;
        let mut hi = (hi / step).ceil() * step;
        if hi - lo < 2.0 * step {
            lo -= step / 2.0;
            hi += step / 2.0;
        }
        let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax, ay: Axis::lin(lo - step * 0.15, hi + step * 0.15) };
        let a = [area[0], r[1], area[2], area[3]];
        draw_axes(b, &f, a, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("Frequency (rad/s)"), ylabel: Some("Phase (deg)"), zero_axes: false, y_step: Some(step) });
        if d.margins && f.ay.min < -180.0 && f.ay.max > -180.0 {
            let y = f.ly(-180.0) as f32;
            b.seg([f.x0, y], [f.x1, y], AXIS, 0.6, true);
        }
        for dd in &data {
            let pts: Vec<(f64, f64)> = ws.iter().copied().zip(dd.ph.iter().copied()).collect();
            b.data_line(&f, &pts, dd.color, lw, false, false);
        }
        ph_f = Some(f);
    }
    // Gain and phase margins.
    if d.margins {
        for dd in &data {
            let interp = |i: usize, a: f64, bb: f64| -> f64 {
                // Where between sample i-1 and i a value went from a to bb through 0.
                let t = a / (a - bb);
                10f64.powf(ws[i - 1].log10() + t * (ws[i].log10() - ws[i - 1].log10()))
            };
            let mut gm: Option<(f64, f64)> = None; // (ω, margin dB)
            let mut pm: Option<(f64, f64)> = None; // (ω, margin deg)
            for i in 1..ws.len() {
                if pm.is_none() && dd.mag[i - 1] >= 0.0 && dd.mag[i] < 0.0 {
                    let wc = interp(i, dd.mag[i - 1], dd.mag[i]);
                    let t = (wc.log10() - ws[i - 1].log10()) / (ws[i].log10() - ws[i - 1].log10());
                    let ph = dd.ph[i - 1] + t * (dd.ph[i] - dd.ph[i - 1]);
                    let mut m = 180.0 + ph;
                    while m > 180.0 {
                        m -= 360.0;
                    }
                    while m <= -180.0 {
                        m += 360.0;
                    }
                    pm = Some((wc, m));
                }
                let cell = |p: f64| ((p + 180.0) / 360.0).floor();
                if gm.is_none() && cell(dd.ph[i - 1]) != cell(dd.ph[i]) {
                    let k = cell(dd.ph[i - 1]).max(cell(dd.ph[i]));
                    let target = -180.0 + 360.0 * k;
                    let wp = interp(i, dd.ph[i - 1] - target, dd.ph[i] - target);
                    let t = (wp.log10() - ws[i - 1].log10()) / (ws[i].log10() - ws[i - 1].log10());
                    let mag = dd.mag[i - 1] + t * (dd.mag[i] - dd.mag[i - 1]);
                    gm = Some((wp, -mag));
                }
            }
            if let (Some(f), Some((wp, g))) = (&mag_f, gm) {
                let x = f.lx(wp) as f32;
                let (ya, yb) = (f.ly(0.0).clamp(f.y0 as f64, f.y1 as f64) as f32, f.ly(-g).clamp(f.y0 as f64, f.y1 as f64) as f32);
                if x >= f.x0 && x <= f.x1 {
                    b.seg([x, ya], [x, yb], dd.color, lw * 0.8, true);
                    b.circle([x, yb], 1.6, Some(dd.color), None, 0.0);
                }
            }
            if let (Some(f), Some((wc, m))) = (&ph_f, pm) {
                let x = f.lx(wc) as f32;
                let ph = m - 180.0;
                let (ya, yb) = (f.ly(-180.0).clamp(f.y0 as f64, f.y1 as f64) as f32, f.ly(ph).clamp(f.y0 as f64, f.y1 as f64) as f32);
                if x >= f.x0 && x <= f.x1 {
                    b.seg([x, ya], [x, yb], dd.color, lw * 0.8, true);
                    b.circle([x, yb], 1.6, Some(dd.color), None, 0.0);
                }
            }
            let g = match gm {
                Some((w, g)) => format!("GM {g:.1} dB at {w:.3} rad/s"),
                None => "GM \u{221e}".to_owned(),
            };
            let p = match pm {
                Some((w, m)) => format!("PM {m:.1}\u{00b0} at {w:.3} rad/s"),
                None => "PM \u{2014}".to_owned(),
            };
            let who = if data.len() > 1 { format!("{}: ", short_name(&dd.name)) } else { String::new() };
            margin_lines.push((format!("{who}{g},  {p}"), dd.color));
        }
        if let Some(f) = ph_f.or(mag_f) {
            for (i, (t, c)) in margin_lines.iter().enumerate() {
                b.text([f.x1 - 4.0, f.y0 + 4.0 + i as f32 * 8.5], t.clone(), TICK, *c, 1, -1);
            }
        }
    }
    if let Some(f) = mag_f.or(ph_f) {
        let entries: Vec<(String, [u8; 4])> = data.iter().map(|dd| (format!("G = {}", dd.name), dd.color)).collect();
        legend(b, &f, &entries, lw);
    }
}

fn short_name(s: &str) -> String {
    let t: String = s.chars().take(14).collect();
    if s.chars().count() > 14 { format!("{t}\u{2026}") } else { t }
}

fn nyquist(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let tfs = parse_tfs(b, d);
    let (w0, w1) = if d.w_auto || !(d.w_max > d.w_min && d.w_min > 0.0) {
        let (a, z) = auto_freq(&tfs);
        (a / 100.0, z * 100.0)
    } else {
        (d.w_min, d.w_max)
    };
    let n = 1500;
    let curves: Vec<(Vec<(f64, f64)>, [u8; 4], String)> = tfs
        .iter()
        .map(|(tf, c, name)| {
            let pts = (0..=n)
                .map(|k| {
                    let w = 10f64.powf(w0.log10() + (w1.log10() - w0.log10()) * k as f64 / n as f64);
                    let g = tf.at(C::new(0.0, w));
                    (g.re, g.im)
                })
                .collect();
            (pts, *c, name.clone())
        })
        .collect();
    let mut xs: Vec<f64> = vec![-1.0, 0.0];
    let mut ys: Vec<f64> = vec![0.0];
    for (pts, _, _) in &curves {
        for p in pts {
            xs.push(p.0);
            ys.push(p.1);
            ys.push(-p.1);
        }
    }
    let (xl, xh) = robust_range(&mut xs, 0.03, 0.97).unwrap_or((-2.0, 1.0));
    let (yl, yh) = robust_range(&mut ys, 0.03, 0.97).unwrap_or((-1.0, 1.0));
    let (xl, xh) = pad_range(xl.min(-1.0), xh.max(0.0), 0.12, 0.5);
    let (yl, yh) = pad_range(yl, yh, 0.12, 0.5);
    let r = inner(area, true, true, true);
    let mut ax = Axis::lin(xl, xh);
    let mut ay = Axis::lin(yl, yh);
    equalize(&mut ax, &mut ay, (r[2] - r[0]) as f64, (r[3] - r[1]) as f64);
    let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax, ay };
    draw_axes(b, &f, area, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("Real"), ylabel: Some("Imaginary"), zero_axes: true, y_step: None });
    for (pts, color, _) in &curves {
        let mirror: Vec<(f64, f64)> = pts.iter().map(|p| (p.0, -p.1)).collect();
        b.data_line(&f, &mirror, *color, lw * 0.75, true, false);
        b.data_line(&f, pts, *color, lw, false, false);
        // Arrows showing which way ω grows.
        let inside: Vec<usize> = (0..pts.len().saturating_sub(1)).filter(|&i| f.contains(f.to_local(pts[i].0, pts[i].1))).collect();
        for frac in [0.35] {
            if let Some(&i) = inside.get((inside.len() as f64 * frac) as usize) {
                let a = f.to_local(pts[i].0, pts[i].1);
                let c = f.to_local(pts[i + 1].0, pts[i + 1].1);
                b.arrow(c, [c[0] - a[0], c[1] - a[1]], 3.0 + lw, *color);
                let am = f.to_local(pts[i + 1].0, -pts[i + 1].1);
                let cm = f.to_local(pts[i].0, -pts[i].1);
                b.arrow(cm, [cm[0] - am[0], cm[1] - am[1]], 2.5 + lw * 0.75, *color);
            }
        }
    }
    let m = f.to_local(-1.0, 0.0);
    if f.contains(m) {
        b.cross(m, 2.6, RED, 1.0);
        b.text([m[0], m[1] + 3.5], "\u{2212}1", TICK, RED, 0, -1);
    }
    let entries: Vec<(String, [u8; 4])> = curves.iter().map(|(_, c, n)| (format!("G = {n}"), *c)).collect();
    legend(b, &f, &entries, lw);
    Some(f)
}

fn nice_up(v: f64) -> f64 {
    let mag = 10f64.powf(v.log10().floor());
    for k in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if k * mag >= v * 0.999 {
            return k * mag;
        }
    }
    10.0 * mag
}

fn step(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let tfs = parse_tfs(b, d);
    let t_end = if d.t_auto || d.t_end <= 0.0 {
        let mut t = 0.0f64;
        for (tf, _, _) in &tfs {
            let poles = tf.poles();
            let stable = !poles.is_empty() && poles.iter().all(|p| p.re < -1e-9);
            let here = if poles.is_empty() {
                1.0
            } else if stable {
                let sigma = poles.iter().map(|p| -p.re).fold(f64::INFINITY, f64::min);
                7.0 / sigma
            } else {
                let m = poles.iter().map(|p| p.abs()).filter(|m| *m > 1e-9).fold(f64::INFINITY, f64::min);
                if m.is_finite() { 8.0 / m } else { 10.0 }
            };
            t = t.max(here);
        }
        nice_up(if t > 0.0 { t.clamp(1e-3, 1e5) } else { 10.0 })
    } else {
        d.t_end
    };
    let mut curves = Vec::new();
    let mut finals = Vec::new();
    for (tf, c, name) in &tfs {
        match expr::time_response(tf, t_end, 700, d.impulse) {
            Ok(pts) => {
                let stable = tf.poles().iter().all(|p| p.re < -1e-9);
                if stable && !d.impulse {
                    if let Some(g) = tf.dc_gain() {
                        finals.push((g, *c));
                    }
                }
                curves.push((pts, *c, name.clone()));
            }
            Err(e) => b.errors.push(format!("{}: {e}", short_name(name))),
        }
    }
    let mut ys: Vec<f64> = vec![0.0];
    for (pts, _, _) in &curves {
        ys.extend(pts.iter().map(|p| p.1));
    }
    if d.final_value {
        ys.extend(finals.iter().map(|f| f.0));
    }
    let (lo, hi) = robust_range(&mut ys, 0.0, 1.0).unwrap_or((0.0, 1.0));
    let (lo, hi) = pad_range(lo, hi, 0.08, 1e-3);
    let r = inner(area, true, true, true);
    let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax: Axis::lin(0.0, t_end), ay: Axis::lin(lo, hi) };
    draw_axes(b, &f, area, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("Time (s)"), ylabel: Some(if d.impulse { "Impulse response" } else { "Amplitude" }), zero_axes: true, y_step: None });
    if d.final_value {
        for (g, c) in &finals {
            b.data_line(&f, &[(0.0, *g), (t_end, *g)], *c, 0.7, true, false);
        }
    }
    for (pts, color, _) in &curves {
        b.data_line(&f, pts, *color, lw, false, false);
    }
    let entries: Vec<(String, [u8; 4])> = curves.iter().map(|(_, c, n)| (format!("G = {n}"), *c)).collect();
    legend(b, &f, &entries, lw);
    Some(f)
}

fn complex_frame(b: &mut B, d: &Diagram, area: [f32; 4], pts: &[C], extra: f64) -> Frame {
    let mut xl: f64 = 0.0;
    let mut xh: f64 = 0.0;
    let mut yl: f64 = 0.0;
    let mut yh: f64 = 0.0;
    for p in pts {
        xl = xl.min(p.re);
        xh = xh.max(p.re);
        yl = yl.min(p.im);
        yh = yh.max(p.im);
    }
    let span = (xh - xl).max(yh - yl).max(1.0);
    let (xl, xh) = (xl - span * extra, xh + span * extra);
    let (yl, yh) = (yl - span * extra, yh + span * extra);
    let r = inner(area, true, true, true);
    let mut ax = Axis::lin(xl, xh);
    let mut ay = Axis::lin(yl, yh);
    equalize(&mut ax, &mut ay, (r[2] - r[0]) as f64, (r[3] - r[1]) as f64);
    let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax, ay };
    draw_axes(b, &f, area, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("Real"), ylabel: Some("Imaginary"), zero_axes: true, y_step: None });
    f
}

fn mark_roots(b: &mut B, f: &Frame, poles: &[C], zeros: &[C], color: [u8; 4], lw: f32) {
    for p in poles {
        let c = f.to_local(p.re, p.im);
        if f.contains(c) {
            b.cross(c, 3.2, color, lw.max(1.1));
        }
    }
    for z in zeros {
        let c = f.to_local(z.re, z.im);
        if f.contains(c) {
            b.circle(c, 3.2, None, Some(color), lw.max(1.1));
        }
    }
}

fn pole_zero(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let tfs = parse_tfs(b, d);
    let roots: Vec<(Vec<C>, Vec<C>, [u8; 4], String)> = tfs.iter().map(|(tf, c, n)| (tf.poles(), tf.zeros(), *c, n.clone())).collect();
    let all: Vec<C> = roots.iter().flat_map(|r| r.0.iter().chain(r.1.iter()).copied()).collect();
    let f = complex_frame(b, d, area, &all, 0.25);
    for (p, z, c, _) in &roots {
        mark_roots(b, &f, p, z, *c, lw);
    }
    let entries: Vec<(String, [u8; 4])> = roots.iter().map(|(_, _, c, n)| (format!("G = {n}"), *c)).collect();
    legend(b, &f, &entries, lw);
    Some(f)
}

fn root_locus(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let tfs = parse_tfs(b, d);
    let mut branches_all = Vec::new();
    let mut marks = Vec::new();
    for (tf, color, name) in &tfs {
        let n = tf.den.len().max(tf.num.len());
        let den: Vec<f64> = (0..n).map(|i| *tf.den.get(i).unwrap_or(&0.0)).collect();
        let num: Vec<f64> = (0..n).map(|i| *tf.num.get(i).unwrap_or(&0.0)).collect();
        let lead = tf.num.last().copied().unwrap_or(1.0).abs().max(1e-12);
        let scale = 1.0 / lead;
        let mut ks = vec![0.0];
        ks.extend((0..=600).map(|i| scale * 10f64.powf(-3.0 + 8.0 * i as f64 / 600.0)));
        let mut branches: Vec<Vec<C>> = Vec::new();
        for k in ks {
            let poly: Vec<f64> = den.iter().zip(&num).map(|(a, b)| a + k * b).collect();
            let mut rs = expr::roots(&poly);
            if branches.is_empty() {
                branches = rs.into_iter().map(|r| vec![r]).collect();
                continue;
            }
            // Follow each branch: give it the nearest new root.
            for br in branches.iter_mut() {
                if rs.is_empty() {
                    break;
                }
                let last = *br.last().unwrap();
                let (j, _) = rs.iter().enumerate().map(|(j, r)| (j, (*r - last).abs())).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                br.push(rs.swap_remove(j));
            }
        }
        marks.push((tf.poles(), tf.zeros(), *color, name.clone()));
        branches_all.push((branches, *color));
    }
    let mut key: Vec<C> = marks.iter().flat_map(|m| m.0.iter().chain(m.1.iter()).copied()).collect();
    let reach = key.iter().map(|c| c.abs()).fold(1.0f64, f64::max) * 2.5;
    for (brs, _) in &branches_all {
        for br in brs {
            key.extend(br.iter().filter(|c| c.abs() <= reach).copied());
        }
    }
    let f = complex_frame(b, d, area, &key, 0.08);
    for (brs, color) in &branches_all {
        for br in brs {
            let pts: Vec<(f64, f64)> = br.iter().map(|c| (c.re, c.im)).collect();
            b.data_line(&f, &pts, *color, lw, false, false);
        }
    }
    for (p, z, c, _) in &marks {
        mark_roots(b, &f, p, z, *c, lw);
    }
    let entries: Vec<(String, [u8; 4])> = marks.iter().map(|(_, _, c, n)| (format!("G = {n}"), *c)).collect();
    legend(b, &f, &entries, lw);
    Some(f)
}

fn phase(b: &mut B, d: &Diagram, area: [f32; 4], lw: f32) -> Option<Frame> {
    let vars = ["x", "y", "t"];
    let fx = expr::parse(&d.fx, &vars).map_err(|e| b.errors.push(format!("x': {e}"))).ok();
    let fy = expr::parse(&d.fy, &vars).map_err(|e| b.errors.push(format!("y': {e}"))).ok();
    let (x0, x1) = if d.x_max > d.x_min { (d.x_min, d.x_max) } else { (-1.0, 1.0) };
    let (y0, y1) = if d.y_max > d.y_min { (d.y_min, d.y_max) } else { (-1.0, 1.0) };
    let r = inner(area, true, true, true);
    let f = Frame { x0: r[0], y0: r[1], x1: r[2], y1: r[3], ax: Axis::lin(x0, x1), ay: Axis::lin(y0, y1) };
    draw_axes(b, &f, area, &AxesOpts { grid: d.grid, xticks: true, xlabel: Some("x"), ylabel: Some("y"), zero_axes: true, y_step: None });
    let (Some(fx), Some(fy)) = (fx, fy) else { return Some(f) };
    let field = |x: f64, y: f64, t: f64| (fx.eval(&[x, y, t]), fy.eval(&[x, y, t]));
    // Pixels per unit, to turn data directions into directions on the page.
    let (sx, sy) = ((f.w() as f64) / (x1 - x0), (f.h() as f64) / (y1 - y0));

    if d.field {
        let cols = d.field_density.clamp(5, 40) as usize;
        let cell = f.w() / cols as f32;
        let rows = ((f.h() / cell).round() as usize).max(2);
        let cell_y = f.h() / rows as f32;
        let len = cell.min(cell_y) * 0.62;
        for i in 0..cols {
            for j in 0..rows {
                let c = [f.x0 + (i as f32 + 0.5) * cell, f.y0 + (j as f32 + 0.5) * cell_y];
                let (x, y) = f.to_data(c);
                let (u, v) = field(x, y, 0.0);
                let (dx, dy) = ((u * sx) as f32, (-v * sy) as f32);
                let m = (dx * dx + dy * dy).sqrt();
                if !m.is_finite() {
                    continue;
                }
                if m < 1e-9 {
                    b.circle(c, 0.6, Some(d.field_color), None, 0.0);
                    continue;
                }
                let (ux, uy) = (dx / m * len, dy / m * len);
                let a = [c[0] - ux * 0.5, c[1] - uy * 0.5];
                let tip = [c[0] + ux * 0.5, c[1] + uy * 0.5];
                b.seg(a, tip, d.field_color, 0.5, false);
                b.arrow(tip, [ux, uy], len * 0.32, d.field_color);
            }
        }
    }

    if d.nullclines {
        for (which, color) in [(0usize, AMBER), (1usize, PINK)] {
            let n = 90;
            let val = |i: usize, j: usize| {
                let x = x0 + (x1 - x0) * i as f64 / n as f64;
                let y = y0 + (y1 - y0) * j as f64 / n as f64;
                let (u, v) = field(x, y, 0.0);
                if which == 0 { u } else { v }
            };
            let grid: Vec<Vec<f64>> = (0..=n).map(|i| (0..=n).map(|j| val(i, j)).collect()).collect();
            let at = |i: f64, j: f64| f.to_local(x0 + (x1 - x0) * i / n as f64, y0 + (y1 - y0) * j / n as f64);
            for i in 0..n {
                for j in 0..n {
                    let v = [grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]];
                    if v.iter().any(|x| !x.is_finite()) {
                        continue;
                    }
                    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                    let mut cross = Vec::new();
                    for e in 0..4 {
                        let (a, bb) = (v[e], v[(e + 1) % 4]);
                        if (a < 0.0) != (bb < 0.0) {
                            let t = a / (a - bb);
                            let (ca, cb) = (corners[e], corners[(e + 1) % 4]);
                            cross.push(at(i as f64 + ca.0 + t * (cb.0 - ca.0), j as f64 + ca.1 + t * (cb.1 - ca.1)));
                        }
                    }
                    if cross.len() >= 2 {
                        b.seg(cross[0], cross[1], color, 0.9, false);
                    }
                    if cross.len() == 4 {
                        b.seg(cross[2], cross[3], color, 0.9, false);
                    }
                }
            }
        }
    }

    // Trajectories (Runge–Kutta 4).
    let tmax = d.t_max.clamp(0.01, 1e4);
    let steps = 2500;
    let hstep = tmax / steps as f64;
    let (bx0, bx1) = (x0 - (x1 - x0), x1 + (x1 - x0));
    let (by0, by1) = (y0 - (y1 - y0), y1 + (y1 - y0));
    let run = |x: f64, y: f64, dir: f64| -> Vec<(f64, f64)> {
        let mut pts = vec![(x, y)];
        let (mut x, mut y, mut t) = (x, y, 0.0);
        let h = hstep * dir;
        for _ in 0..steps {
            let (k1x, k1y) = field(x, y, t);
            let (k2x, k2y) = field(x + 0.5 * h * k1x, y + 0.5 * h * k1y, t + 0.5 * h);
            let (k3x, k3y) = field(x + 0.5 * h * k2x, y + 0.5 * h * k2y, t + 0.5 * h);
            let (k4x, k4y) = field(x + h * k3x, y + h * k3y, t + h);
            x += h / 6.0 * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
            y += h / 6.0 * (k1y + 2.0 * k2y + 2.0 * k3y + k4y);
            t += h;
            if !x.is_finite() || !y.is_finite() || x < bx0 || x > bx1 || y < by0 || y > by1 {
                break;
            }
            pts.push((x, y));
        }
        pts
    };
    for tr in &d.trajectories {
        let fwd = run(tr.x, tr.y, 1.0);
        if d.backward {
            let mut back = run(tr.x, tr.y, -1.0);
            back.reverse();
            b.data_line(&f, &back, tr.color, lw, false, false);
        }
        b.data_line(&f, &fwd, tr.color, lw, false, false);
        // An arrow a little way along, showing the direction of motion.
        let local: Vec<[f32; 2]> = fwd.iter().map(|p| f.to_local(p.0, p.1)).collect();
        let mut walked = 0.0;
        let total: f32 = local.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
        let goal = (total * 0.3).min(45.0);
        for w in local.windows(2) {
            walked += ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            if walked >= goal && goal > 4.0 {
                if f.contains(w[1]) {
                    b.arrow(w[1], [w[1][0] - w[0][0], w[1][1] - w[0][1]], 3.0 + lw, tr.color);
                }
                break;
            }
        }
        let s = f.to_local(tr.x, tr.y);
        if f.contains(s) {
            b.circle(s, 1.4 + lw * 0.5, Some(tr.color), None, 0.0);
        }
    }

    if d.equilibria {
        for (x, y, kind, stable) in equilibria(&field, x0, x1, y0, y1) {
            let c = f.to_local(x, y);
            if !f.contains(c) {
                continue;
            }
            if stable {
                b.circle(c, 2.6, Some(TEXT), None, 0.0);
            } else {
                b.circle(c, 2.6, Some([0xFF, 0xFF, 0xFF, 0xFF]), Some(TEXT), 0.9);
            }
            b.text([c[0] + 4.0, c[1] - 3.0], kind, 6.0, TEXT, -1, 1);
        }
    }
    Some(f)
}

/// Points where x' = y' = 0 inside the range (Newton from a grid of starting points), with what
/// kind they are (from the Jacobian) and whether they are stable.
fn equilibria(field: &impl Fn(f64, f64, f64) -> (f64, f64), x0: f64, x1: f64, y0: f64, y1: f64) -> Vec<(f64, f64, &'static str, bool)> {
    let mut found: Vec<(f64, f64, &'static str, bool)> = Vec::new();
    let (spanx, spany) = (x1 - x0, y1 - y0);
    let jac = |x: f64, y: f64| {
        let hx = 1e-6 * (1.0 + x.abs());
        let hy = 1e-6 * (1.0 + y.abs());
        let (a1, b1) = field(x + hx, y, 0.0);
        let (a0, b0) = field(x - hx, y, 0.0);
        let (c1, d1) = field(x, y + hy, 0.0);
        let (c0, d0) = field(x, y - hy, 0.0);
        ((a1 - a0) / (2.0 * hx), (c1 - c0) / (2.0 * hy), (b1 - b0) / (2.0 * hx), (d1 - d0) / (2.0 * hy))
    };
    let n = 10;
    for i in 0..=n {
        for j in 0..=n {
            let (mut x, mut y) = (x0 + spanx * i as f64 / n as f64, y0 + spany * j as f64 / n as f64);
            let mut ok = false;
            for _ in 0..40 {
                let (u, v) = field(x, y, 0.0);
                if !u.is_finite() || !v.is_finite() {
                    break;
                }
                if u.abs() + v.abs() < 1e-10 {
                    ok = true;
                    break;
                }
                let (a, bb, c, dd) = jac(x, y);
                let det = a * dd - bb * c;
                if det.abs() < 1e-14 {
                    break;
                }
                x -= (dd * u - bb * v) / det;
                y -= (-c * u + a * v) / det;
            }
            if !ok || x < x0 || x > x1 || y < y0 || y > y1 {
                continue;
            }
            if found.iter().any(|p| ((p.0 - x) / spanx).abs() < 1e-4 && ((p.1 - y) / spany).abs() < 1e-4) {
                continue;
            }
            let (a, bb, c, dd) = jac(x, y);
            let (tr, det) = (a + dd, a * dd - bb * c);
            let disc = tr * tr - 4.0 * det;
            let scale = a.abs() + bb.abs() + c.abs() + dd.abs() + 1e-12;
            let (kind, stable) = if det < -1e-9 * scale * scale {
                ("saddle", false)
            } else if disc >= 0.0 {
                if tr < 0.0 { ("stable node", true) } else { ("unstable node", false) }
            } else if tr.abs() < 1e-6 * scale {
                ("centre", false)
            } else if tr < 0.0 {
                ("stable focus", true)
            } else {
                ("unstable focus", false)
            };
            found.push((x, y, kind, stable));
            if found.len() > 30 {
                return found;
            }
        }
    }
    found
}

// ------------------------------------------------------------------ painting on screen

/// Draw a chart on screen: `origin` is where the chart's top-left corner is, `scale` how many
/// pixels one point is.
pub fn paint(painter: &egui::Painter, drawing: &Drawing, origin: egui::Pos2, scale: f32, size: egui::Vec2, bg: Option<egui::Color32>, dark: bool) {
    use egui::{Color32, FontId, Pos2, Shape, pos2};
    let col = |c: [u8; 4]| crate::ink::display_color(c, dark);
    let at = |p: [f32; 2]| -> Pos2 { pos2(origin.x + p[0] * scale, origin.y + p[1] * scale) };
    let box_r = egui::Rect::from_min_size(origin, size * scale);
    if let Some(bg) = bg {
        painter.rect_filled(box_r, 0.0, bg);
    }
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(box_r.expand(1.0)));
    for p in &drawing.prims {
        match p {
            Prim::Line { pts, color, width, dash } => {
                let pts: Vec<Pos2> = pts.iter().map(|q| at(*q)).collect();
                let stroke = egui::Stroke::new((width * scale).max(0.5), col(*color));
                if *dash {
                    dashed(&painter, &pts, stroke, 3.0 * scale, 2.0 * scale);
                } else if pts.len() == 2 {
                    painter.line_segment([pts[0], pts[1]], stroke);
                } else {
                    painter.add(Shape::line(pts, stroke));
                }
            }
            Prim::Fill { pts, color } => {
                let pts: Vec<Pos2> = pts.iter().map(|q| at(*q)).collect();
                painter.add(Shape::convex_polygon(pts, col(*color), egui::Stroke::NONE));
            }
            Prim::Dot { c, r, fill, stroke, width } => {
                let r = (r * scale).max(0.8);
                if let Some(f) = fill {
                    painter.circle_filled(at(*c), r, col(*f));
                }
                if let Some(s) = stroke {
                    painter.circle_stroke(at(*c), r, egui::Stroke::new((width * scale).max(0.5), col(*s)));
                }
            }
            Prim::Text { at: a, text, size, color, h, v, up } => {
                let px = size * scale;
                if px < 4.5 {
                    // Too small to read (page thumbnails): a faint bar where the words are.
                    if !*up && px >= 1.2 && !text.trim().is_empty() {
                        let w = crate::text::text_width(text.trim_end(), *size) * scale;
                        let pos = at(*a);
                        let x0 = match h {
                            -1 => pos.x,
                            0 => pos.x - w / 2.0,
                            _ => pos.x - w,
                        };
                        let mid = match v {
                            -1 => pos.y + px * 0.62,
                            0 => pos.y,
                            _ => pos.y - px * 0.38,
                        };
                        let half = (px * 0.28).max(0.4);
                        let bar = egui::Rect::from_min_max(pos2(x0, mid - half), pos2(x0 + w, mid + half));
                        painter.rect_filled(bar, half, col(*color).gamma_multiply(0.45));
                    }
                    continue;
                }
                let font = FontId::proportional(px);
                let pos = at(*a);
                if *up {
                    let galley = painter.layout_no_wrap(text.clone(), font, col(*color));
                    let top_left = pos - galley.size() / 2.0;
                    let shape = egui::epaint::TextShape::new(top_left, galley, col(*color)).with_angle_and_anchor(-std::f32::consts::FRAC_PI_2, egui::Align2::CENTER_CENTER);
                    painter.add(shape);
                } else {
                    let ha = match h {
                        -1 => egui::Align::Min,
                        0 => egui::Align::Center,
                        _ => egui::Align::Max,
                    };
                    let va = match v {
                        -1 => egui::Align::Min,
                        0 => egui::Align::Center,
                        _ => egui::Align::Max,
                    };
                    painter.text(pos, egui::Align2([ha, va]), text, font, col(*color));
                }
            }
        }
    }
    let _ = Color32::WHITE;
}

fn dashed(painter: &egui::Painter, pts: &[egui::Pos2], stroke: egui::Stroke, on: f32, off: f32) {
    let mut draw = true;
    let mut left = on.max(1.0);
    for w in pts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut seg = (b - a).length();
        while seg > 0.0 {
            let stepl = seg.min(left);
            let dir = (b - a).normalized();
            let c = a + dir * stepl;
            if draw {
                painter.line_segment([a, c], stroke);
            }
            a = c;
            seg -= stepl;
            left -= stepl;
            if left <= 0.0 {
                draw = !draw;
                left = if draw { on.max(1.0) } else { off.max(1.0) };
            }
        }
    }
}

// ------------------------------------------------------------------ writing into a PDF

fn rgb(c: [u8; 4]) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

/// Text for a PDF string in Helvetica (WinAnsi): brackets escaped, a few symbols swapped.
fn pdf_text(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\u{00b0}' => out.push_str("\\260"),
            '\u{00b7}' => out.push_str("\\267"),
            '\u{00d7}' => out.push_str("\\327"),
            '\u{2013}' => out.push_str("\\226"),
            '\u{2014}' => out.push_str("\\227"),
            '\u{2026}' => out.push_str("\\205"),
            '\u{2032}' => out.push('\''),
            '\u{2212}' => out.push('-'),
            '\u{221e}' => out.push_str("inf"),
            '\u{03c9}' => out.push('w'),
            '\u{03b6}' => out.push('z'),
            '\u{2018}' => out.push_str("\\221"),
            '\u{2019}' => out.push_str("\\222"),
            '\u{201c}' => out.push_str("\\223"),
            '\u{201d}' => out.push_str("\\224"),
            '\u{2022}' => out.push_str("\\225"),
            '\u{20ac}' => out.push_str("\\200"),
            c if (' '..='~').contains(&c) => out.push(c),
            // Accented letters and the rest of Latin-1 have the same codes in WinAnsi.
            c if ('\u{a0}'..='\u{ff}').contains(&c) => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("\\{:03o}", c as u32));
            }
            _ => out.push('?'),
        }
    }
    out
}

/// Rough Helvetica width of a text, in ems (to centre or right-align it).
fn text_em(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            '0'..='9' => 0.556,
            ' ' | '.' | ',' | ':' | ';' | '!' | 'i' | 'j' | 'l' | '\'' => 0.278,
            '-' | '(' | ')' | 'r' | 't' | 'f' | '[' | ']' | '\u{2212}' => 0.333,
            'm' | 'M' | 'W' | 'w' | '\u{03c9}' => 0.833,
            'A'..='Z' => 0.667,
            _ => 0.52,
        })
        .sum()
}

/// In a PDF, where letters hung from their top sit below it, × the font size.
pub const PDF_BASELINE: f32 = 0.75;

/// The chart as PDF drawing commands, at (x, y) on a page of height `page_h` (PDF y goes up).
pub fn pdf_ops(s: &mut String, drawing: &Drawing, x: f32, y: f32, w: f32, h: f32, page_h: f32, bg: Option<[u8; 4]>) {
    use std::fmt::Write as _;
    let px = |p: [f32; 2]| (x + p[0], page_h - (y + p[1]));
    let _ = writeln!(s, "q {:.2} {:.2} {:.2} {:.2} re W n", x, page_h - y - h, w, h);
    if let Some(bg) = bg {
        let _ = writeln!(s, "{} rg {:.2} {:.2} {:.2} {:.2} re f", rgb(bg), x, page_h - y - h, w, h);
    }
    s.push_str("1 J 1 j\n");
    for p in &drawing.prims {
        match p {
            Prim::Line { pts, color, width, dash } => {
                let _ = write!(s, "{} RG {:.2} w {} ", rgb(*color), width.max(0.2), if *dash { "[3 2] 0 d" } else { "[] 0 d" });
                for (i, q) in pts.iter().enumerate() {
                    let (a, b) = px(*q);
                    let _ = write!(s, "{a:.2} {b:.2} {} ", if i == 0 { "m" } else { "l" });
                }
                s.push_str("S\n");
            }
            Prim::Fill { pts, color } => {
                let _ = write!(s, "{} rg ", rgb(*color));
                for (i, q) in pts.iter().enumerate() {
                    let (a, b) = px(*q);
                    let _ = write!(s, "{a:.2} {b:.2} {} ", if i == 0 { "m" } else { "l" });
                }
                s.push_str("h f\n");
            }
            Prim::Dot { c, r, fill, stroke, width } => {
                let (cx, cy) = px(*c);
                let k = 0.5523 * r;
                let path = format!(
                    "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h",
                    cx + r, cy,
                    cx + r, cy + k, cx + k, cy + r, cx, cy + r,
                    cx - k, cy + r, cx - r, cy + k, cx - r, cy,
                    cx - r, cy - k, cx - k, cy - r, cx, cy - r,
                    cx + k, cy - r, cx + r, cy - k, cx + r, cy
                );
                match (fill, stroke) {
                    (Some(f), Some(st)) => {
                        let _ = writeln!(s, "{} rg {} RG {:.2} w [] 0 d {path} B", rgb(*f), rgb(*st), width.max(0.2));
                    }
                    (Some(f), None) => {
                        let _ = writeln!(s, "{} rg {path} f", rgb(*f));
                    }
                    (None, Some(st)) => {
                        let _ = writeln!(s, "{} RG {:.2} w [] 0 d {path} S", rgb(*st), width.max(0.2));
                    }
                    (None, None) => {}
                }
            }
            Prim::Text { at, text, size, color, h: ha, v: va, up } => {
                let tw = text_em(text) * size;
                let (ax, ay) = px(*at);
                let t = pdf_text(text);
                if *up {
                    // Reads bottom to top, centred on `at`.
                    let bx = ax + size * 0.35;
                    let by = ay - tw / 2.0;
                    let _ = writeln!(s, "BT /F1 {size:.2} Tf {} rg 0 1 -1 0 {bx:.2} {by:.2} Tm ({t}) Tj ET", rgb(*color));
                } else {
                    let bx = match ha {
                        -1 => ax,
                        0 => ax - tw / 2.0,
                        _ => ax - tw,
                    };
                    // Baseline: PDF y goes up, so "top" means the text hangs below `at`.
                    let by = match va {
                        -1 => ay - size * PDF_BASELINE,
                        0 => ay - size * 0.35,
                        _ => ay + size * 0.22,
                    };
                    let _ = writeln!(s, "BT /F1 {size:.2} Tf {} rg 1 0 0 1 {bx:.2} {by:.2} Tm ({t}) Tj ET", rgb(*color));
                }
            }
        }
    }
    s.push_str("Q\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_draws() {
        for k in Kind::ALL {
            let d = Diagram::new(k);
            let (w, h) = k.default_size();
            let r = render(&d, w, h);
            assert!(r.errors.is_empty(), "{k:?}: {:?}", r.errors);
            assert!(r.prims.len() > 10, "{k:?}");
            for p in &r.prims {
                if let Prim::Line { pts, .. } = p {
                    for q in pts {
                        assert!(q[0].is_finite() && q[1].is_finite());
                        assert!(q[0] > -5.0 && q[0] < w + 5.0 && q[1] > -5.0 && q[1] < h + 5.0, "{k:?} {q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn bode_margins_of_three_poles() {
        // 1/(s(s+2)(s+5)) · K: gain margin 20·log10(70) at ω = √10.
        let mut d = Diagram::new(Kind::Bode);
        d.curves[0].expr = "1/(s(s+2)(s+5))".into();
        let r = render(&d, 320.0, 300.0);
        let text: Vec<String> = r.prims.iter().filter_map(|p| if let Prim::Text { text, .. } = p { Some(text.clone()) } else { None }).collect();
        let gm = text.iter().find(|t| t.contains("GM")).unwrap();
        assert!(gm.contains("36.9 dB") && gm.contains("3.16"), "{gm}");
    }

    #[test]
    fn pendulum_equilibria() {
        let d = Diagram::new(Kind::Phase);
        let fx = expr::parse(&d.fx, &["x", "y", "t"]).unwrap();
        let fy = expr::parse(&d.fy, &["x", "y", "t"]).unwrap();
        let eq = equilibria(&|x, y, t| (fx.eval(&[x, y, t]), fy.eval(&[x, y, t])), -7.0, 7.0, -3.5, 3.5);
        let kinds: Vec<&str> = eq.iter().map(|e| e.2).collect();
        assert!(kinds.contains(&"stable focus"));
        assert!(kinds.contains(&"saddle"));
        assert_eq!(eq.len(), 5, "{eq:?}");
    }

    #[test]
    fn bad_formula_is_reported() {
        let mut d = Diagram::new(Kind::Function);
        d.curves[0].expr = "sin(".into();
        assert_eq!(render(&d, 300.0, 200.0).errors.len(), 1);
    }
}
