//! Quantities with units, and uncertain values represented by samples.
//!
//! * A **quantity** is a number (or a distribution) tagged with a unit such
//!   as `usd` or `m/s^2`. Addition, subtraction and comparison need equal
//!   units; multiplication and division combine them; a power needs a whole,
//!   dimensionless exponent. Units are checked, never converted.
//! * A **distribution** is a fixed-length vector of samples (Monte Carlo).
//!   Arithmetic is elementwise, with plain numbers broadcast. Samples are
//!   seeded from the program seed and the position of the expression that
//!   created them, so the *same* uncertain input gives the *same* samples in
//!   every world (common random numbers): the difference between two worlds
//!   then reflects the change, not sampling noise.

use crate::interp::{err, fail, fail_hint, R};
use crate::value::{fmt_float, fmt_signed_scaled, Dist, Quantity, Value};
use mundivar_syntax::ast::{unit_text, BinOp, Unit};
use mundivar_syntax::Span;
use std::collections::HashMap;
use std::rc::Rc;

/// Samples per uncertain value.
pub const SAMPLES: usize = 2000;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0xD1B5_4A32_D192_ED03)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in the open interval (0, 1).
    pub fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    pub fn normal(&mut self) -> f64 {
        let (u1, u2) = (self.unit(), self.unit());
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

/// Seed for the samples created by the expression at `span`; `kind` tells
/// apart different expressions that start at the same place. Line and column
/// are used rather than byte offsets so that a file checked out with CRLF line
/// endings gives the same samples as the LF original.
pub fn seed_for(base: u64, span: Span, kind: &str) -> u64 {
    let mut h = crate::hash::Fnv::new();
    h.u64(base);
    h.u64(span.line as u64);
    h.u64(span.col as u64);
    h.str(kind);
    Rng::new(h.finish()).next_u64()
}

pub fn is_ext(v: &Value) -> bool {
    matches!(v.plain(), Value::Quantity(_) | Value::Dist(_))
}

/// Split a value into its magnitude and unit (empty for plain values).
pub fn split(v: &Value) -> (Value, Unit) {
    match v.plain() {
        Value::Quantity(q) => (q.v.clone(), q.unit.clone()),
        other => (other.clone(), Vec::new()),
    }
}

pub fn with_unit(v: Value, unit: Unit) -> Value {
    if unit.is_empty() || matches!(v, Value::Bool(_)) {
        v
    } else {
        Value::Quantity(Rc::new(Quantity { v, unit }))
    }
}

pub fn dist(xs: Vec<f64>, boolean: bool) -> Value {
    Value::Dist(Rc::new(Dist { xs, boolean }))
}

fn combine(a: &Unit, b: &Unit, sign: i32) -> Unit {
    let mut out = a.clone();
    for (n, e) in b {
        match out.iter_mut().find(|(m, _)| m == n) {
            Some(slot) => slot.1 += sign * e,
            None => out.push((n.clone(), sign * e)),
        }
    }
    out.retain(|(_, e)| *e != 0);
    out.sort();
    out
}

/// Express `unit` in base units using the definitions made with
/// `unit name = value`: returns the scale factor and the base unit, so that
/// `5 km` with `unit km = 1000 m` is `5 * 1000` of `m`.
pub fn normalize(unit: &Unit, defs: &HashMap<String, (f64, Unit)>) -> (f64, Unit) {
    let mut factor = 1.0;
    let mut out: Unit = Vec::new();
    for (n, e) in unit {
        match defs.get(n) {
            Some((f, base)) => {
                factor *= f.powi(*e);
                let scaled: Unit = base.iter().map(|(b, be)| (b.clone(), be * e)).collect();
                out = combine(&out, &scaled, 1);
            }
            None => {
                let single: Unit = vec![(n.clone(), *e)];
                out = combine(&out, &single, 1);
            }
        }
    }
    (factor, out)
}

fn unit_name(u: &Unit) -> String {
    if u.is_empty() {
        "a plain number".into()
    } else {
        format!("`{}`", unit_text(u))
    }
}

fn verb(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "subtract",
        BinOp::Rem | BinOp::FloorDiv => "divide",
        _ => "compare",
    }
}

/// Binary operation where at least one side is a quantity or distribution.
pub fn binop(op: BinOp, a: &Value, b: &Value, span: Span) -> R<Value> {
    let (pa, pb) = (a.plain(), b.plain());
    if matches!(pa, Value::Quantity(_)) || matches!(pb, Value::Quantity(_)) {
        let (va, ua) = split(pa);
        let (vb, ub) = split(pb);
        let unit = match op {
            BinOp::Mul => combine(&ua, &ub, 1),
            BinOp::Div => combine(&ua, &ub, -1),
            BinOp::Pow => {
                if !ub.is_empty() {
                    return fail(
                        "E0211",
                        format!("an exponent must be a plain number, not {}", unit_name(&ub)),
                        span,
                    );
                }
                if ua.is_empty() {
                    Vec::new()
                } else {
                    let k =
                        match vb.plain() {
                            Value::Int(k) if k.abs() <= 64 => *k as i32,
                            Value::Float(f) if f.fract() == 0.0 && f.abs() <= 64.0 => *f as i32,
                            _ => return fail_hint(
                                "E0211",
                                format!("{} can only be raised to a whole power", unit_name(&ua)),
                                "a fractional power of a unit has no meaning here; take the power of a plain number",
                                span,
                            ),
                        };
                    let mut u: Unit = ua.iter().map(|(n, e)| (n.clone(), e * k)).collect();
                    u.retain(|(_, e)| *e != 0);
                    u
                }
            }
            BinOp::Eq | BinOp::Ne if ua != ub => return Ok(Value::Bool(op == BinOp::Ne)),
            _ => {
                if ua != ub {
                    let plain_zero = |v: &Value, u: &Unit| u.is_empty() && matches!(v.plain(), Value::Int(0));
                    let hint = if plain_zero(&va, &ua) || plain_zero(&vb, &ub) {
                        "both sides must have the same unit; if the 0 is the `sum` of an empty list, give `sum` a start with the unit, e.g. `sum(xs, 0 usd)`"
                    } else {
                        "both sides must have the same unit; units are checked, not converted"
                    };
                    return fail_hint(
                        "E0210",
                        format!("cannot {} {} and {}", verb(op), unit_name(&ua), unit_name(&ub)),
                        hint,
                        span,
                    );
                }
                // a floor division says how many times one goes into the other
                if op.is_comparison() || op == BinOp::FloorDiv {
                    Vec::new()
                } else {
                    ua
                }
            }
        };
        let r = crate::interp::binop(op, &va, &vb, span)?;
        return Ok(with_unit(r, unit));
    }
    dist_binop(op, pa, pb, span)
}

enum Side<'a> {
    S(f64),
    D(&'a [f64]),
}

fn side<'a>(v: &'a Value, op: BinOp, span: Span) -> R<Side<'a>> {
    match v {
        Value::Dist(d) => Ok(Side::D(&d.xs)),
        Value::Int(i) => Ok(Side::S(*i as f64)),
        Value::Float(f) => Ok(Side::S(*f)),
        Value::Bool(b) => Ok(Side::S(if *b { 1.0 } else { 0.0 })),
        other => fail(
            "E0205",
            format!("cannot {} a distribution and a {}", op_verb(op), other.type_name()),
            span,
        ),
    }
}

fn op_verb(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "subtract",
        BinOp::Mul => "multiply",
        BinOp::Div | BinOp::FloorDiv | BinOp::Rem => "divide",
        BinOp::Pow => "raise",
        _ => "compare",
    }
}

fn dist_binop(op: BinOp, a: &Value, b: &Value, span: Span) -> R<Value> {
    let (sa, sb) = (side(a, op, span)?, side(b, op, span)?);
    let n = match (&sa, &sb) {
        (Side::D(x), Side::D(y)) => {
            if x.len() != y.len() {
                return fail("E0213", "these distributions have different sample counts", span);
            }
            x.len()
        }
        (Side::D(x), _) | (_, Side::D(x)) => x.len(),
        _ => unreachable!(),
    };
    let at = |s: &Side, i: usize| match s {
        Side::S(v) => *v,
        Side::D(xs) => xs[i],
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (x, y) = (at(&sa, i), at(&sb, i));
        let r = match op {
            BinOp::Add => x + y,
            BinOp::Sub => x - y,
            BinOp::Mul => x * y,
            BinOp::Div | BinOp::FloorDiv | BinOp::Rem => {
                if y == 0.0 {
                    return fail("E0202", "division by zero (in at least one sample)", span);
                }
                match op {
                    BinOp::Div => x / y,
                    BinOp::FloorDiv => (x / y).floor(),
                    _ => x - y * (x / y).floor(),
                }
            }
            BinOp::Pow => {
                let r = x.powf(y);
                if r.is_nan() && !x.is_nan() && !y.is_nan() {
                    return fail(
                        "E0209",
                        "in at least one sample this power has no real value (a negative base with a fractional exponent)",
                        span,
                    );
                }
                if x == 0.0 && y < 0.0 {
                    return fail("E0202", "division by zero (in at least one sample)", span);
                }
                r
            }
            BinOp::Eq => (x == y) as u8 as f64,
            BinOp::Ne => (x != y) as u8 as f64,
            BinOp::Lt => (x < y) as u8 as f64,
            BinOp::Le => (x <= y) as u8 as f64,
            BinOp::Gt => (x > y) as u8 as f64,
            BinOp::Ge => (x >= y) as u8 as f64,
        };
        out.push(r);
    }
    Ok(dist(out, op.is_comparison()))
}

pub fn neg(v: &Value, span: Span) -> R<Value> {
    match v.plain() {
        Value::Quantity(q) => {
            let inner = neg(&q.v, span)?;
            Ok(with_unit(inner, q.unit.clone()))
        }
        Value::Dist(d) => Ok(dist(d.xs.iter().map(|x| -x).collect(), false)),
        Value::Int(i) => i
            .checked_neg()
            .map(Value::Int)
            .ok_or_else(|| err("E0201", "integer overflow", span)),
        Value::Float(f) => Ok(Value::Float(-f)),
        other => fail("E0205", format!("cannot negate a {}", other.type_name()), span),
    }
}

// ------------------------------------------------------------- summaries

pub fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len().max(1) as f64
}

pub fn sd(xs: &[f64]) -> f64 {
    if xs.len() < 2 || xs.iter().all(|x| *x == xs[0]) {
        return 0.0;
    }
    let m = mean(xs);
    (xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (xs.len() - 1) as f64).sqrt()
}

/// Linear-interpolated quantile, `q` in [0, 1].
pub fn quantile(xs: &[f64], q: f64) -> f64 {
    let mut s: Vec<f64> = xs.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if s.is_empty() {
        return f64::NAN;
    }
    let pos = q.clamp(0.0, 1.0) * (s.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    s[lo] + (s[hi] - s[lo]) * (pos - lo as f64)
}

/// Round to `digits` significant digits, for display.
pub fn sig(x: f64, digits: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let p = digits - 1 - x.abs().log10().floor() as i32;
    let m = 10f64.powi(p);
    (x * m).round() / m
}

pub fn dist_text(d: &Dist) -> String {
    if d.boolean {
        return format!("P = {}", fmt_float(sig(mean(&d.xs), 3)));
    }
    format!(
        "{} ± {} [90%: {} … {}]",
        fmt_float(sig(mean(&d.xs), 4)),
        fmt_float(sig(sd(&d.xs), 2)),
        fmt_float(sig(quantile(&d.xs, 0.05), 4)),
        fmt_float(sig(quantile(&d.xs, 0.95), 4))
    )
}

/// One number standing for a value: itself, a quantity's magnitude, or a
/// distribution's mean (a probability for a boolean distribution).
pub fn summary(v: &Value) -> Option<f64> {
    match v.plain() {
        Value::Quantity(q) => summary(&q.v),
        Value::Dist(d) => Some(mean(&d.xs)),
        other => other.as_f64(),
    }
}

/// Text for the change from `a` to `b` when either is a quantity or a
/// distribution; `None` otherwise.
pub fn describe_change(a: &Value, b: &Value) -> Option<String> {
    if !is_ext(a) && !is_ext(b) {
        return None;
    }
    let span = Span {
        start: 0,
        end: 0,
        line: 0,
        col: 0,
    };
    let d = binop(BinOp::Sub, b, a, span).ok()?;
    let (mag, unit) = split(&d);
    let size = |v: &Value| summary(v).unwrap_or(0.0).abs();
    let scale = size(a).max(size(b));
    let u = if unit.is_empty() {
        String::new()
    } else {
        format!(" {}", unit_text(&unit))
    };
    Some(match mag.plain() {
        Value::Dist(dd) => {
            let p = dd.xs.iter().filter(|x| **x > 0.0).count() as f64 / dd.xs.len().max(1) as f64;
            format!(
                "{}{u} ± {} (P(increase) = {})",
                fmt_signed_scaled(sig(mean(&dd.xs), 4), scale),
                fmt_float(sig(sd(&dd.xs), 2)),
                fmt_float(sig(p, 3))
            )
        }
        other => format!("{}{u}", fmt_signed_scaled(other.as_f64()?, scale)),
    })
}

/// Samples for a named distribution. Parameters are plain numbers here.
/// The standard normal quantile function (Acklam's rational approximation,
/// relative error below 1.2e-9), for `p` in (0, 1).
pub fn normal_quantile(p: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969683028665376e1,
        2.209460984245205e2,
        -2.759285104469687e2,
        1.38357751867269e2,
        -3.066479806614716e1,
        2.506628277459239,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e1,
        1.615858368580409e2,
        -1.556989798598866e2,
        6.680131188771972e1,
        -1.328068155288572e1,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-3,
        -3.223964580411365e-1,
        -2.400758277161838,
        -2.549732539343734,
        4.374664141464968,
        2.938163982698783,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-3,
        3.224671290700398e-1,
        2.445134137142996,
        3.754408661907416,
    ];
    let tail = |q: f64| {
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    if p < 0.02425 {
        tail((-2.0 * p.ln()).sqrt())
    } else if p > 1.0 - 0.02425 {
        -tail((-2.0 * (1.0 - p).ln()).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    }
}

/// Population variance.
pub fn variance(xs: &[f64]) -> f64 {
    let m = mean(xs);
    xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / xs.len() as f64
}

/// The first-order sensitivity index of `ys` to `xs`, `Var(E[Y|X]) / Var(Y)`,
/// estimated from paired samples: sort by `xs`, cut into 20 equal bins, and
/// compare the spread of the bin means of `ys` with the spread of `ys`. The
/// noise that the bins add on their own (about `(bins - 1) / (n - 1)` of the
/// unexplained part) is removed, and the result is kept within 0 and 1.
pub fn first_order_index(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len().min(ys.len());
    let total = variance(&ys[..n]);
    if n < 40 || total <= 0.0 {
        return 0.0;
    }
    let bins = 20;
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| xs[a].total_cmp(&xs[b]));
    let my = mean(&ys[..n]);
    let mut between = 0.0;
    for b in 0..bins {
        let part = &idx[b * n / bins..(b + 1) * n / bins];
        let m = part.iter().map(|&i| ys[i]).sum::<f64>() / part.len() as f64;
        between += part.len() as f64 * (m - my) * (m - my);
    }
    let raw = between / n as f64 / total;
    let c = (bins - 1) as f64 / (n - 1) as f64;
    ((raw - c) / (1.0 - c)).clamp(0.0, 1.0)
}

/// The rank of each sample (0 for the smallest); ties keep their order.
fn ranks(xs: &[f64]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..xs.len()).collect();
    idx.sort_by(|&a, &b| xs[a].total_cmp(&xs[b]));
    let mut r = vec![0; xs.len()];
    for (rank, i) in idx.into_iter().enumerate() {
        r[i] = rank;
    }
    r
}

/// Spearman's rank correlation of two equally long sample lists.
pub fn rank_correlation(xs: &[f64], ys: &[f64]) -> f64 {
    let (rx, ry) = (ranks(xs), ranks(ys));
    let fx: Vec<f64> = rx.iter().map(|&r| r as f64).collect();
    let fy: Vec<f64> = ry.iter().map(|&r| r as f64).collect();
    let (mx, my) = (mean(&fx), mean(&fy));
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for i in 0..fx.len() {
        let (dx, dy) = (fx[i] - mx, fy[i] - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if sxx == 0.0 || syy == 0.0 {
        0.0
    } else {
        sxy / (sxx * syy).sqrt()
    }
}

/// `ys` reordered so that its rank correlation with `xs` is close to `rho`,
/// keeping every value of `ys` (so its distribution is unchanged). This is
/// the Iman–Conover method for two variables: `xs`'s ranks become normal
/// scores, a second normal score is drawn with Pearson correlation
/// `2 sin(pi rho / 6)` to them (which gives Spearman correlation `rho` for a
/// Gaussian copula), and `ys`'s sorted values are laid out in the order of
/// that score.
pub fn correlate(xs: &[f64], ys: &[f64], rho: f64, seed: u64) -> Vec<f64> {
    let n = xs.len();
    let r = 2.0 * (std::f64::consts::PI * rho / 6.0).sin();
    let mut rng = Rng::new(seed);
    let rx = ranks(xs);
    let z: Vec<f64> = rx
        .iter()
        .map(|&k| {
            let s = normal_quantile((k as f64 + 0.5) / n as f64);
            r * s + (1.0 - r * r).max(0.0).sqrt() * rng.normal()
        })
        .collect();
    let mut sorted = ys.to_vec();
    sorted.sort_by(f64::total_cmp);
    ranks(&z).into_iter().map(|k| sorted[k]).collect()
}

pub fn sample(kind: &str, p: &[f64], seed: u64, span: Span) -> R<Vec<f64>> {
    let mut r = Rng::new(seed);
    let bad = |msg: String| -> R<Vec<f64>> { fail("E0214", msg, span) };
    let n = SAMPLES;
    Ok(match kind {
        "normal" => {
            if p[1] < 0.0 {
                return bad("a standard deviation cannot be negative".into());
            }
            (0..n).map(|_| p[0] + p[1] * r.normal()).collect()
        }
        "lognormal" => {
            if p[1] < 0.0 {
                return bad("`lognormal` sigma cannot be negative".into());
            }
            (0..n).map(|_| (p[0] + p[1] * r.normal()).exp()).collect()
        }
        "uniform" => {
            if p[1] < p[0] {
                return bad(format!(
                    "`uniform` needs low <= high, got {} and {}",
                    fmt_float(p[0]),
                    fmt_float(p[1])
                ));
            }
            (0..n).map(|_| p[0] + (p[1] - p[0]) * r.unit()).collect()
        }
        "triangular" => {
            let (a, c, b) = (p[0], p[1], p[2]);
            if !(a <= c && c <= b) || a == b {
                return bad("`triangular` needs low <= mode <= high, with low < high".into());
            }
            let fc = (c - a) / (b - a);
            (0..n)
                .map(|_| {
                    let u = r.unit();
                    if u < fc {
                        a + ((b - a) * (c - a) * u).sqrt()
                    } else {
                        b - ((b - a) * (b - c) * (1.0 - u)).sqrt()
                    }
                })
                .collect()
        }
        _ => unreachable!(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_samples_have_the_right_moments() {
        let xs = sample(
            "normal",
            &[100.0, 10.0],
            7,
            Span {
                start: 0,
                end: 0,
                line: 1,
                col: 1,
            },
        )
        .ok()
        .unwrap();
        assert!((mean(&xs) - 100.0).abs() < 1.0);
        assert!((sd(&xs) - 10.0).abs() < 0.6);
    }

    #[test]
    fn units_combine_and_cancel() {
        let m = vec![("m".to_string(), 1)];
        let s = vec![("s".to_string(), 1)];
        let v = combine(&m, &s, -1);
        assert_eq!(unit_text(&v), "m/s");
        assert!(combine(&v, &v, -1).is_empty());
    }

    #[test]
    fn quantile_interpolates() {
        assert_eq!(quantile(&[0.0, 10.0], 0.5), 5.0);
        assert_eq!(sig(1234.5678, 3), 1230.0);
    }
}

/// Is this unit name a unit variable (`'u`)?
pub fn is_unit_var(n: &str) -> bool {
    n.starts_with('\'')
}

/// Why a set of declared units could not be matched.
#[derive(Debug, Clone, PartialEq)]
pub enum UnitMatch {
    /// Pair `i` contradicts the declaration (or the variables fixed so far).
    Mismatch(usize),
    /// Pair `i` leaves its unit variables undetermined.
    Undetermined(usize),
}

/// Replace the bound variables in `pattern`; returns the unit with every
/// bound variable expanded, and the unbound variables that remain.
pub fn substitute(pattern: &Unit, bound: &HashMap<String, Unit>) -> (Unit, Vec<(String, i32)>) {
    let mut fixed: Unit = Vec::new();
    let mut free = Vec::new();
    for (n, e) in pattern {
        if !is_unit_var(n) {
            fixed = combine(&fixed, &vec![(n.clone(), *e)], 1);
        } else if let Some(u) = bound.get(n) {
            let scaled: Unit = u.iter().map(|(b, be)| (b.clone(), be * e)).collect();
            fixed = combine(&fixed, &scaled, 1);
        } else {
            free.push((n.clone(), *e));
        }
    }
    (fixed, free)
}

/// Solve declared units against actual base units. Each pair is a pattern
/// (in base units, possibly with variables) and the unit an argument has.
/// Units form a free abelian group, so a pattern with one unknown variable
/// `'u^k` fixes it when every exponent of the residual divides by `k`;
/// pairs are revisited until nothing more can be learnt.
pub fn match_units(pairs: &[(Unit, Unit)]) -> Result<HashMap<String, Unit>, UnitMatch> {
    let mut bound: HashMap<String, Unit> = HashMap::new();
    let mut open: Vec<usize> = (0..pairs.len()).collect();
    loop {
        let mut progress = false;
        let mut still = Vec::new();
        for &i in &open {
            let (pattern, actual) = &pairs[i];
            let (fixed, free) = substitute(pattern, &bound);
            let residual = combine(actual, &fixed, -1);
            match free.as_slice() {
                [] if residual.is_empty() => progress = true,
                [] => return Err(UnitMatch::Mismatch(i)),
                [(v, k)] => {
                    if residual.iter().any(|(_, e)| e % k != 0) {
                        return Err(UnitMatch::Mismatch(i));
                    }
                    bound.insert(v.clone(), residual.iter().map(|(n, e)| (n.clone(), e / k)).collect());
                    progress = true;
                }
                _ => still.push(i),
            }
        }
        open = still;
        if open.is_empty() {
            return Ok(bound);
        }
        if !progress {
            return Err(UnitMatch::Undetermined(open[0]));
        }
    }
}

#[cfg(test)]
mod unit_match_tests {
    use super::*;
    fn u(xs: &[(&str, i32)]) -> Unit {
        let mut v: Unit = xs.iter().map(|(n, e)| (n.to_string(), *e)).collect();
        v.sort();
        v
    }

    #[test]
    fn variables_are_solved_across_arguments() {
        // fn f(a: 'u, b: ['u/s]) with a in m, b in m/s
        let pairs = vec![
            (u(&[("'u", 1)]), u(&[("m", 1)])),
            (u(&[("'u", 1), ("s", -1)]), u(&[("m", 1), ("s", -1)])),
        ];
        assert_eq!(match_units(&pairs).unwrap()["'u"], u(&[("m", 1)]));
        // b in usd/s contradicts 'u = m
        let bad = vec![pairs[0].clone(), (pairs[1].0.clone(), u(&[("s", -1), ("usd", 1)]))];
        assert_eq!(match_units(&bad), Err(UnitMatch::Mismatch(1)));
        // 'u^2 against m^2 gives m; against m^3 is impossible
        assert_eq!(
            match_units(&[(u(&[("'u", 2)]), u(&[("m", 2)]))]).unwrap()["'u"],
            u(&[("m", 1)])
        );
        assert_eq!(
            match_units(&[(u(&[("'u", 2)]), u(&[("m", 3)]))]),
            Err(UnitMatch::Mismatch(0))
        );
        // a plain number binds a variable to the empty unit
        assert_eq!(match_units(&[(u(&[("'u", 1)]), u(&[]))]).unwrap()["'u"], u(&[]));
        // two unknowns in one pattern are solved once another pair fixes one
        let later = vec![
            (u(&[("'a", 1), ("'b", 1)]), u(&[("m", 1), ("s", 1)])),
            (u(&[("'a", 1)]), u(&[("m", 1)])),
        ];
        assert_eq!(match_units(&later).unwrap()["'b"], u(&[("s", 1)]));
        assert_eq!(match_units(&later[..1]), Err(UnitMatch::Undetermined(0)));
    }
}
