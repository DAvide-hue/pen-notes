//! Formulas typed by the person, for the charts: "sin(x) - 0.3y", "10/(s^2+2s+10)".
//!
//! One parser, two uses: real functions of x, y, t (function graphs, phase portraits) and
//! transfer functions in s, turned into a ratio of two polynomials (Bode, Nyquist, step response,
//! poles and zeros, root locus).

use std::fmt;

#[derive(Clone, Debug)]
pub enum Node {
    Num(f64),
    Var(usize),
    Neg(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Exp,
    Ln,
    Log10,
    Sqrt,
    Abs,
    Sign,
    Floor,
    Ceil,
    Min,
    Max,
    Atan2,
}

const FUNCS: [(&str, Func, usize); 23] = [
    ("sin", Func::Sin, 1),
    ("cos", Func::Cos, 1),
    ("tan", Func::Tan, 1),
    ("asin", Func::Asin, 1),
    ("acos", Func::Acos, 1),
    ("atan", Func::Atan, 1),
    ("arcsin", Func::Asin, 1),
    ("arccos", Func::Acos, 1),
    ("arctan", Func::Atan, 1),
    ("sinh", Func::Sinh, 1),
    ("cosh", Func::Cosh, 1),
    ("tanh", Func::Tanh, 1),
    ("exp", Func::Exp, 1),
    ("ln", Func::Ln, 1),
    ("log", Func::Ln, 1),
    ("log10", Func::Log10, 1),
    ("sqrt", Func::Sqrt, 1),
    ("abs", Func::Abs, 1),
    ("sign", Func::Sign, 1),
    ("sgn", Func::Sign, 1),
    ("floor", Func::Floor, 1),
    ("ceil", Func::Ceil, 1),
    ("atan2", Func::Atan2, 2),
];

#[derive(Clone, Debug, PartialEq)]
pub struct ExprError(pub String);

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(msg: impl Into<String>) -> Result<T, ExprError> {
    Err(ExprError(msg.into()))
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    Open,
    Close,
    Comma,
}

fn lex(text: &str) -> Result<Vec<Tok>, ExprError> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // 1e-3, 2.5E4 (but not "2e" followed by a letter: that is 2·e).
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let s: String = chars[start..i].iter().collect();
            match s.parse::<f64>() {
                Ok(v) => out.push(Tok::Num(v)),
                Err(_) => return err(format!("\u{201c}{s}\u{201d} is not a number")),
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            out.push(Tok::Ident(s));
        } else {
            i += 1;
            match c {
                '+' => out.push(Tok::Op('+')),
                '-' | '\u{2212}' => out.push(Tok::Op('-')),
                '*' | '\u{00b7}' | '\u{00d7}' | '\u{22c5}' => {
                    if chars.get(i) == Some(&'*') {
                        i += 1;
                        out.push(Tok::Op('^'));
                    } else {
                        out.push(Tok::Op('*'));
                    }
                }
                '/' | '\u{00f7}' => out.push(Tok::Op('/')),
                '^' => out.push(Tok::Op('^')),
                '(' | '[' | '{' => out.push(Tok::Open),
                ')' | ']' | '}' => out.push(Tok::Close),
                ',' | ';' => out.push(Tok::Comma),
                '\u{03c0}' => out.push(Tok::Ident("pi".into())),
                _ => return err(format!("\u{201c}{c}\u{201d} can't be used in a formula")),
            }
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    vars: &'a [&'a str],
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn expr(&mut self) -> Result<Node, ExprError> {
        let mut a = self.term()?;
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let b = self.term()?;
            a = Node::Bin(if c == '+' { Op::Add } else { Op::Sub }, Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn term(&mut self) -> Result<Node, ExprError> {
        let mut a = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op(c @ ('*' | '/'))) => {
                    let op = if *c == '*' { Op::Mul } else { Op::Div };
                    self.pos += 1;
                    let b = self.unary()?;
                    a = Node::Bin(op, Box::new(a), Box::new(b));
                }
                // Written side by side: 2s, 3x y, s(s+1), (s+1)(s+2).
                Some(Tok::Num(_) | Tok::Ident(_) | Tok::Open) => {
                    let b = self.power()?;
                    a = Node::Bin(Op::Mul, Box::new(a), Box::new(b));
                }
                _ => return Ok(a),
            }
        }
    }

    fn unary(&mut self) -> Result<Node, ExprError> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Node::Neg(Box::new(self.unary()?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Node, ExprError> {
        let base = self.primary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.unary()?;
            return Ok(Node::Bin(Op::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Node, ExprError> {
        match self.next() {
            Some(Tok::Num(v)) => Ok(Node::Num(v)),
            Some(Tok::Open) => {
                let e = self.expr()?;
                match self.next() {
                    Some(Tok::Close) => Ok(e),
                    _ => err("A bracket is opened but not closed"),
                }
            }
            Some(Tok::Ident(name)) => self.ident(name),
            Some(Tok::Close) => err("A bracket is closed but was never opened"),
            Some(Tok::Comma) => err("A comma is out of place"),
            Some(Tok::Op(c)) => err(format!("Something is missing before \u{201c}{c}\u{201d}")),
            None => err("The formula ends too early"),
        }
    }

    fn ident(&mut self, name: String) -> Result<Node, ExprError> {
        let lower = name.to_lowercase();
        if let Some(&(_, f, n)) = FUNCS.iter().find(|(s, _, _)| *s == lower) {
            if self.peek() == Some(&Tok::Open) {
                self.pos += 1;
                let mut args = vec![self.expr()?];
                while self.peek() == Some(&Tok::Comma) {
                    self.pos += 1;
                    args.push(self.expr()?);
                }
                if self.next() != Some(Tok::Close) {
                    return err(format!("Close the bracket after {name}(\u{2026}"));
                }
                if args.len() != n {
                    return err(format!("{name} takes {n} value{}", if n == 1 { "" } else { "s" }));
                }
                return Ok(Node::Call(f, args));
            }
            // "sin x": one factor as the argument.
            if n == 1 {
                let arg = self.power()?;
                return Ok(Node::Call(f, vec![arg]));
            }
        }
        if matches!(lower.as_str(), "min" | "max") {
            if self.next() != Some(Tok::Open) {
                return err(format!("Write {name}(a, b)"));
            }
            let a = self.expr()?;
            if self.next() != Some(Tok::Comma) {
                return err(format!("Write {name}(a, b)"));
            }
            let b = self.expr()?;
            if self.next() != Some(Tok::Close) {
                return err(format!("Close the bracket after {name}(\u{2026}"));
            }
            return Ok(Node::Call(if lower == "min" { Func::Min } else { Func::Max }, vec![a, b]));
        }
        if let Some(n) = self.single(&name) {
            return Ok(n);
        }
        // "xy" = x·y, "pix" = π·x: split into names we know.
        if let Some(parts) = self.split(&name) {
            let mut it = parts.into_iter();
            let mut a = it.next().unwrap();
            for b in it {
                a = Node::Bin(Op::Mul, Box::new(a), Box::new(b));
            }
            return Ok(a);
        }
        let allowed = self.vars.join(", ");
        err(format!("Unknown name \u{201c}{name}\u{201d} (you can use {allowed}, pi, e and functions like sin, exp, sqrt)"))
    }

    fn single(&self, name: &str) -> Option<Node> {
        if let Some(i) = self.vars.iter().position(|v| *v == name) {
            return Some(Node::Var(i));
        }
        match name {
            "pi" | "PI" | "Pi" => Some(Node::Num(std::f64::consts::PI)),
            "e" => Some(Node::Num(std::f64::consts::E)),
            "j" | "i" if !self.vars.contains(&name) => None,
            _ => None,
        }
    }

    fn split(&self, name: &str) -> Option<Vec<Node>> {
        let mut out = Vec::new();
        let mut rest = name;
        'outer: while !rest.is_empty() {
            for len in (1..=rest.len().min(2)).rev() {
                if !rest.is_char_boundary(len) {
                    continue;
                }
                if let Some(n) = self.single(&rest[..len]) {
                    out.push(n);
                    rest = &rest[len..];
                    continue 'outer;
                }
            }
            return None;
        }
        Some(out)
    }
}

/// Read a formula that may use the variables `vars` (by position).
pub fn parse(text: &str, vars: &[&str]) -> Result<Node, ExprError> {
    if text.trim().is_empty() {
        return err("Type a formula");
    }
    let toks = lex(text)?;
    let mut p = Parser { toks, pos: 0, vars };
    let n = p.expr()?;
    match p.peek() {
        None => Ok(n),
        Some(Tok::Close) => err("A bracket is closed but was never opened"),
        Some(_) => err("Something after the formula doesn't fit"),
    }
}

impl Node {
    pub fn eval(&self, v: &[f64]) -> f64 {
        match self {
            Node::Num(x) => *x,
            Node::Var(i) => v.get(*i).copied().unwrap_or(f64::NAN),
            Node::Neg(a) => -a.eval(v),
            Node::Bin(op, a, b) => {
                let (a, b) = (a.eval(v), b.eval(v));
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Pow => {
                        if b.fract() == 0.0 && b.abs() < 64.0 {
                            a.powi(b as i32)
                        } else {
                            a.powf(b)
                        }
                    }
                }
            }
            Node::Call(f, args) => {
                let a = args[0].eval(v);
                match f {
                    Func::Sin => a.sin(),
                    Func::Cos => a.cos(),
                    Func::Tan => a.tan(),
                    Func::Asin => a.asin(),
                    Func::Acos => a.acos(),
                    Func::Atan => a.atan(),
                    Func::Sinh => a.sinh(),
                    Func::Cosh => a.cosh(),
                    Func::Tanh => a.tanh(),
                    Func::Exp => a.exp(),
                    Func::Ln => a.ln(),
                    Func::Log10 => a.log10(),
                    Func::Sqrt => a.sqrt(),
                    Func::Abs => a.abs(),
                    Func::Sign => {
                        if a > 0.0 {
                            1.0
                        } else if a < 0.0 {
                            -1.0
                        } else {
                            0.0
                        }
                    }
                    Func::Floor => a.floor(),
                    Func::Ceil => a.ceil(),
                    Func::Min => a.min(args[1].eval(v)),
                    Func::Max => a.max(args[1].eval(v)),
                    Func::Atan2 => a.atan2(args[1].eval(v)),
                }
            }
        }
    }

    fn uses_vars(&self) -> bool {
        match self {
            Node::Num(_) => false,
            Node::Var(_) => true,
            Node::Neg(a) => a.uses_vars(),
            Node::Bin(_, a, b) => a.uses_vars() || b.uses_vars(),
            Node::Call(_, args) => args.iter().any(|a| a.uses_vars()),
        }
    }
}

// ------------------------------------------------------------------ complex numbers

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct C {
    pub re: f64,
    pub im: f64,
}

impl C {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }
    pub fn inv(self) -> C {
        let d = self.re * self.re + self.im * self.im;
        C::new(self.re / d, -self.im / d)
    }
}

impl std::ops::Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
}
impl std::ops::Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
}
impl std::ops::Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}
impl std::ops::Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        self * o.inv()
    }
}
impl std::ops::Mul<f64> for C {
    type Output = C;
    fn mul(self, k: f64) -> C {
        C::new(self.re * k, self.im * k)
    }
}

// ------------------------------------------------------------------ polynomials

/// Coefficients from the constant term up: [c0, c1, c2] = c0 + c1·s + c2·s².
pub type Poly = Vec<f64>;

fn trim(mut p: Poly) -> Poly {
    let big = p.iter().fold(0.0f64, |m, c| m.max(c.abs()));
    while p.len() > 1 && p.last().is_some_and(|c| c.abs() <= big * 1e-13) {
        p.pop();
    }
    if p.is_empty() {
        p.push(0.0);
    }
    p
}

fn padd(a: &[f64], b: &[f64]) -> Poly {
    let n = a.len().max(b.len());
    trim((0..n).map(|i| a.get(i).unwrap_or(&0.0) + b.get(i).unwrap_or(&0.0)).collect())
}

fn pmul(a: &[f64], b: &[f64]) -> Poly {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    trim(out)
}

fn pscale(a: &[f64], k: f64) -> Poly {
    a.iter().map(|c| c * k).collect()
}

fn is_zero(p: &[f64]) -> bool {
    p.iter().all(|c| *c == 0.0)
}

pub fn peval(p: &[f64], z: C) -> C {
    let mut acc = C::default();
    for c in p.iter().rev() {
        acc = acc * z + C::new(*c, 0.0);
    }
    acc
}

fn pderiv(p: &[f64]) -> Poly {
    if p.len() <= 1 {
        return vec![0.0];
    }
    p.iter().enumerate().skip(1).map(|(i, c)| c * i as f64).collect()
}

/// The roots of a polynomial (Aberth's method).
pub fn roots(p: &[f64]) -> Vec<C> {
    let mut p = trim(p.to_vec());
    let mut out = Vec::new();
    // Roots at 0.
    while p.len() > 1 && p[0] == 0.0 {
        p.remove(0);
        out.push(C::default());
    }
    let n = p.len() - 1;
    if n == 0 {
        return out;
    }
    let lead = p[n];
    let p: Poly = p.iter().map(|c| c / lead).collect();
    if n == 1 {
        out.push(C::new(-p[0], 0.0));
        return out;
    }
    let dp = pderiv(&p);
    // Start on a circle about as big as the roots.
    let radius = (0..n).map(|i| p[i].abs().powf(1.0 / (n - i) as f64)).fold(0.0f64, f64::max).max(1e-3);
    let mut z: Vec<C> = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64 + 0.4;
            C::new(radius * a.cos(), radius * a.sin())
        })
        .collect();
    for _ in 0..800 {
        let mut biggest = 0.0f64;
        for k in 0..n {
            let pv = peval(&p, z[k]);
            if pv.abs() == 0.0 {
                continue;
            }
            let dv = peval(&dp, z[k]);
            let ratio = if dv.abs() == 0.0 { C::new(1e-6, 1e-6) } else { pv / dv };
            let mut sum = C::default();
            for j in 0..n {
                if j != k {
                    let d = z[k] - z[j];
                    if d.abs() > 0.0 {
                        sum = sum + d.inv();
                    }
                }
            }
            let w = ratio / (C::new(1.0, 0.0) - ratio * sum);
            if w.re.is_finite() && w.im.is_finite() {
                z[k] = z[k] - w;
                biggest = biggest.max(w.abs() / (1.0 + z[k].abs()));
            }
        }
        if biggest < 1e-15 {
            break;
        }
    }
    for r in &mut z {
        if r.im.abs() < 1e-9 * (1.0 + r.re.abs()) {
            r.im = 0.0;
        }
    }
    out.extend(z);
    out
}

/// A transfer function N(s)/D(s), coefficients from the constant term up.
#[derive(Clone, Debug, PartialEq)]
pub struct Tf {
    pub num: Poly,
    pub den: Poly,
}

impl Tf {
    pub fn at(&self, s: C) -> C {
        peval(&self.num, s) / peval(&self.den, s)
    }
    pub fn poles(&self) -> Vec<C> {
        roots(&self.den)
    }
    pub fn zeros(&self) -> Vec<C> {
        if is_zero(&self.num) {
            Vec::new()
        } else {
            roots(&self.num)
        }
    }
    /// Gain at s = 0 (None when there is a pole at 0).
    pub fn dc_gain(&self) -> Option<f64> {
        let d = self.den[0];
        (d.abs() > 1e-300).then(|| self.num[0] / d)
    }
}

/// Read a transfer function in s: "10/(s^2+2s+10)", "(s+1)/(s(s+10))", "5 (0.1s+1)/s^2".
pub fn parse_tf(text: &str) -> Result<Tf, ExprError> {
    let node = parse(text, &["s"])?;
    let (num, den) = rational(&node)?;
    if is_zero(&den) {
        return err("The denominator is zero");
    }
    let lead = *den.last().unwrap();
    Ok(Tf { num: trim(pscale(&num, 1.0 / lead)), den: trim(pscale(&den, 1.0 / lead)) })
}

fn rational(n: &Node) -> Result<(Poly, Poly), ExprError> {
    if !n.uses_vars() {
        let v = n.eval(&[]);
        if !v.is_finite() {
            return err("A number in the formula isn't finite (division by zero?)");
        }
        return Ok((vec![v], vec![1.0]));
    }
    match n {
        Node::Num(v) => Ok((vec![*v], vec![1.0])),
        Node::Var(_) => Ok((vec![0.0, 1.0], vec![1.0])),
        Node::Neg(a) => {
            let (p, q) = rational(a)?;
            Ok((pscale(&p, -1.0), q))
        }
        Node::Bin(op, a, b) => {
            let (an, ad) = rational(a)?;
            match op {
                Op::Pow => {
                    if b.uses_vars() {
                        return err("Powers of s must be whole numbers, like s^2");
                    }
                    let k = b.eval(&[]);
                    if k.fract() != 0.0 || k.abs() > 40.0 {
                        return err("Powers of s must be whole numbers, like s^2");
                    }
                    let (mut p, mut q) = (vec![1.0], vec![1.0]);
                    for _ in 0..(k.abs() as usize) {
                        p = pmul(&p, &an);
                        q = pmul(&q, &ad);
                    }
                    if k < 0.0 {
                        if is_zero(&p) {
                            return err("Division by zero");
                        }
                        Ok((q, p))
                    } else {
                        Ok((p, q))
                    }
                }
                _ => {
                    let (bn, bd) = rational(b)?;
                    match op {
                        Op::Add | Op::Sub => {
                            let k = if *op == Op::Add { 1.0 } else { -1.0 };
                            if ad == bd {
                                Ok((padd(&an, &pscale(&bn, k)), ad))
                            } else {
                                Ok((padd(&pmul(&an, &bd), &pscale(&pmul(&bn, &ad), k)), pmul(&ad, &bd)))
                            }
                        }
                        Op::Mul => Ok((pmul(&an, &bn), pmul(&ad, &bd))),
                        Op::Div => {
                            if is_zero(&bn) {
                                return err("Division by zero");
                            }
                            Ok((pmul(&an, &bd), pmul(&ad, &bn)))
                        }
                        Op::Pow => unreachable!(),
                    }
                }
            }
        }
        Node::Call(..) => err("A transfer function can only use s with + \u{2212} \u{00d7} \u{00f7} and powers (no sin, exp\u{2026} of s)"),
    }
}

// ------------------------------------------------------------------ time response

/// Step (or impulse) response of `tf` from 0 to `t_end`: `samples` + 1 points (t, y).
pub fn time_response(tf: &Tf, t_end: f64, samples: usize, impulse: bool) -> Result<Vec<(f64, f64)>, ExprError> {
    let n = tf.den.len() - 1;
    if tf.num.len() - 1 > n {
        return err("For a time response the system needs at least as many poles as zeros");
    }
    let a = &tf.den; // monic: a[n] = 1
    let b: Vec<f64> = (0..=n).map(|i| *tf.num.get(i).unwrap_or(&0.0)).collect();
    let d = b[n];
    let c: Vec<f64> = (0..n).map(|i| b[i] - a[i] * d).collect();
    if n == 0 {
        return Ok((0..=samples).map(|k| (t_end * k as f64 / samples as f64, if impulse { 0.0 } else { d })).collect());
    }
    // Small enough steps for the fastest pole.
    let fastest = tf.poles().iter().map(|p| p.abs()).fold(0.0f64, f64::max).max(1e-9);
    let dt_out = t_end / samples as f64;
    let sub = ((dt_out * fastest / 0.25).ceil() as usize).clamp(1, (400_000 / samples).max(1));
    let h = dt_out / sub as f64;
    let u = if impulse { 0.0 } else { 1.0 };
    let f = |x: &[f64], out: &mut [f64]| {
        for i in 0..n - 1 {
            out[i] = x[i + 1];
        }
        let mut acc = u;
        for i in 0..n {
            acc -= a[i] * x[i];
        }
        out[n - 1] = acc;
    };
    let mut x = vec![0.0; n];
    if impulse {
        x[n - 1] = 1.0;
    }
    let y = |x: &[f64]| c.iter().zip(x).map(|(c, x)| c * x).sum::<f64>() + if impulse { 0.0 } else { d };
    let mut out = vec![(0.0, y(&x))];
    let (mut k1, mut k2, mut k3, mut k4, mut tmp) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    for k in 1..=samples {
        for _ in 0..sub {
            f(&x, &mut k1);
            for i in 0..n {
                tmp[i] = x[i] + 0.5 * h * k1[i];
            }
            f(&tmp, &mut k2);
            for i in 0..n {
                tmp[i] = x[i] + 0.5 * h * k2[i];
            }
            f(&tmp, &mut k3);
            for i in 0..n {
                tmp[i] = x[i] + h * k3[i];
            }
            f(&tmp, &mut k4);
            for i in 0..n {
                x[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
            }
        }
        let yv = y(&x);
        if !yv.is_finite() || yv.abs() > 1e12 {
            break;
        }
        out.push((k as f64 * dt_out, yv));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str, x: f64, y: f64) -> f64 {
        parse(s, &["x", "y"]).unwrap().eval(&[x, y])
    }

    #[test]
    fn real_formulas() {
        assert_eq!(ev("1+2*3", 0.0, 0.0), 7.0);
        assert_eq!(ev("2^3^2", 0.0, 0.0), 512.0);
        assert_eq!(ev("-x^2", 3.0, 0.0), -9.0);
        assert_eq!(ev("2x y", 3.0, 4.0), 24.0);
        assert_eq!(ev("xy", 3.0, 4.0), 12.0);
        assert!((ev("sin(pi/2)", 0.0, 0.0) - 1.0).abs() < 1e-12);
        assert!((ev("2pi x", 1.0, 0.0) - std::f64::consts::TAU).abs() < 1e-12);
        assert_eq!(ev("(x+1)(x-1)", 3.0, 0.0), 8.0);
        assert_eq!(ev("max(x, y)", 3.0, 4.0), 4.0);
        assert_eq!(ev("1e-3*1000", 0.0, 0.0), 1.0);
        assert!(parse("foo(x)", &["x"]).is_err());
        assert!(parse("(x+1", &["x"]).is_err());
    }

    #[test]
    fn transfer_functions() {
        let tf = parse_tf("10/(s^2+2s+10)").unwrap();
        assert_eq!(tf.num, vec![10.0]);
        assert_eq!(tf.den, vec![10.0, 2.0, 1.0]);
        let p = tf.poles();
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|r| (r.re + 1.0).abs() < 1e-9 && (r.im.abs() - 3.0).abs() < 1e-9));
        assert_eq!(tf.dc_gain(), Some(1.0));
        let tf = parse_tf("(s+1)/(s(s+10))").unwrap();
        assert_eq!(tf.den, vec![0.0, 10.0, 1.0]);
        assert_eq!(tf.zeros().len(), 1);
        assert!(parse_tf("sin(s)").is_err());
        let tf = parse_tf("1/(s+1)^3").unwrap();
        assert_eq!(tf.den, vec![1.0, 3.0, 3.0, 1.0]);
        for r in tf.poles() {
            assert!((r.re + 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn step_of_first_order() {
        let tf = parse_tf("1/(s+1)").unwrap();
        let r = time_response(&tf, 5.0, 500, false).unwrap();
        let (t, y) = r[100];
        assert!((t - 1.0).abs() < 1e-9);
        assert!((y - (1.0 - (-1.0f64).exp())).abs() < 1e-6);
        let r = time_response(&tf, 5.0, 500, true).unwrap();
        assert!((r[100].1 - (-1.0f64).exp()).abs() < 1e-6);
    }
}
