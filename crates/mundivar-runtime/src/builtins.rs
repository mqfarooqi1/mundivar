//! Built-in functions and the effect policy they are subject to.
//!
//! Every effectful builtin calls `effect()` first. Inside a world (during
//! `compare`, `eval ... in`, field access on a world, `explain change`) the
//! policy is:
//!
//! | effect    | inside a world                                   |
//! |-----------|--------------------------------------------------|
//! | console   | allowed, recorded                                |
//! | fs_read   | needs `allow fs_read` in the world or an ancestor |
//! | fs_write  | needs `allow fs_write`                           |
//! | random    | needs a `seed`; the stream is per world          |
//! | clock     | `now()` returns the world's `asof`; error if none |
//!
//! At top level every effect is permitted (that is the program's own,
//! non-hypothetical context), and still recorded inside `track`.

use crate::evidence::SourceRecord;
use crate::hash::Fnv;
use crate::interp::{err, fail, fail_hint, Interp, Unwind, R};
use crate::numeric;
use crate::value::Value;
use mundivar_syntax::Span;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub const BUILTINS: &[&str] = &[
    "print",
    "len",
    "sum",
    "mean",
    "min",
    "max",
    "abs",
    "round",
    "sqrt",
    "floor",
    "ceil",
    "range",
    "map",
    "filter",
    "reduce",
    "sort",
    "reverse",
    "keys",
    "values",
    "str",
    "int",
    "float",
    "type",
    "push",
    "join",
    "contains",
    "read_file",
    "write_file",
    "load_csv",
    "load_json",
    "random",
    "now",
    "seed",
    "semantic_id",
    "worlds",
    "normal",
    "correlate",
    "corr",
    "uniform",
    "triangular",
    "lognormal",
    "prob",
    "sd",
    "quantile",
    "samples",
    "magnitude",
    "unit",
    "merge",
    "load_world",
];

pub const CAPABILITIES: &[&str] = &["fs_read", "fs_write"];

/// Largest list `range` will build.
pub const MAX_RANGE: i64 = 10_000_000;

/// How many arguments each builtin accepts, as (fewest, most). Used by
/// `mundivar check`; a test keeps it in step with the checks in `call`.
pub fn arity_of(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "print" => (0, usize::MAX),
        "min" | "max" => (1, usize::MAX),
        "random" | "now" | "worlds" => (0, 0),
        "round" | "range" | "load_world" | "sum" => (1, 2),
        "map" | "filter" | "push" | "join" | "contains" | "write_file" | "quantile" | "merge" | "normal"
        | "uniform" | "lognormal" | "corr" => (2, 2),
        "reduce" | "triangular" | "correlate" => (3, 3),
        "len" | "mean" | "abs" | "sqrt" | "floor" | "ceil" | "sort" | "reverse" | "keys" | "values" | "str" | "int"
        | "float" | "type" | "read_file" | "load_csv" | "load_json" | "seed" | "semantic_id" | "prob" | "sd"
        | "samples" | "magnitude" | "unit" => (1, 1),
        _ => return None,
    })
}

pub fn lookup(name: &str) -> Option<&'static str> {
    BUILTINS.iter().find(|b| **b == name).copied()
}

pub fn seed_state(seed: u64) -> u64 {
    seed ^ 0x9E37_79B9_7F4A_7C15
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Every function being called that declares its effects must list `kind`
/// (E0604); the innermost one that does not is reported.
pub(crate) fn declared_effect(it: &Interp, kind: &str, span: Span) -> R<()> {
    for (f, list) in it.fn_limits.iter().rev() {
        if !list.iter().any(|e| e == kind) {
            let declared = if list.is_empty() {
                "`uses none`".to_string()
            } else {
                format!("`uses {}`", list.join(", "))
            };
            return fail_hint(
                "E0604",
                format!("`{f}` performs `{kind}` but declares {declared}"),
                format!("add `{kind}` to the `uses` list of `{f}`, or remove the call that performs it"),
                span,
            );
        }
    }
    Ok(())
}

pub(crate) fn effect(it: &mut Interp, kind: &'static str, span: Span) -> R<()> {
    if it.host_denied.contains(&kind) {
        let flag = if kind == "fs_write" {
            "--allow-write"
        } else {
            "--allow-read"
        };
        return fail_hint(
            "E0605",
            format!("effect `{kind}` is turned off by the program running Mundivar here"),
            format!("a `mundivar mcp` server allows it only when started with `{flag}`"),
            span,
        );
    }
    if kind != "console" {
        declared_effect(it, kind, span)?;
    }
    if let Some(&w) = it.world_stack.last() {
        let ok = match kind {
            "console" => true,
            "fs_read" | "fs_write" => it.allowed(w, kind),
            "random" => it.find_def(Some(w), "@seed").is_some(),
            _ => false,
        };
        if !ok {
            let wname = it.worlds[w].name();
            let hint = match kind {
                _ if it.withholds(w, kind) => format!(
                    "`{wname}` merges two worlds that do not both allow it; put `allow {kind}` in both, or in the world they share"
                ),
                "random" => format!("add a seed to the world, e.g. a line `seed 42` under `world {wname}:`, so results are reproducible"),
                _ => format!(
                    "worlds are isolated by default; add `allow {kind}` to `{wname}` (or an ancestor) if this is intended"
                ),
            };
            return fail_hint(
                "E0601",
                format!("effect `{kind}` is not permitted inside world `{wname}`"),
                hint,
                span,
            );
        }
        if kind == "fs_write" && it.is_hypothetical(w) {
            return fail_hint(
                "E0606",
                "this would write a file while trying out values that belong to no world",
                "`explain` and `sensitivity` evaluate their target with made-up mixtures of inputs; compute the value in one definition and write it in another",
                span,
            );
        }
    }
    if let Some(top) = it.recorders.last_mut() {
        top.effects.insert(kind);
    }
    Ok(())
}

fn arity(name: &str, args: &[Value], min: usize, max: usize, span: Span) -> R<()> {
    if args.len() < min || args.len() > max {
        let want = if min == max {
            format!("{min}")
        } else {
            format!("{min} to {max}")
        };
        return fail(
            "E0321",
            format!("`{name}` takes {want} arguments but {} were given", args.len()),
            span,
        );
    }
    Ok(())
}

fn list_arg<'a>(name: &str, v: &'a Value, span: Span) -> R<&'a Rc<Vec<Value>>> {
    match v.plain() {
        Value::List(xs) => Ok(xs),
        other => {
            let d = err(
                "E0207",
                format!("`{name}` needs a list, found a {}", other.type_name()),
                span,
            );
            Err(if matches!(name, "sum" | "mean") {
                hinted(d, COLUMN_HINT)
            } else {
                d
            })
        }
    }
}

fn str_arg<'a>(name: &str, v: &'a Value, span: Span) -> R<&'a str> {
    match v.plain() {
        Value::Str(s) => Ok(s),
        other => fail(
            "E0207",
            format!("`{name}` needs a string, found a {}", other.type_name()),
            span,
        ),
    }
}

fn num_arg(name: &str, v: &Value, span: Span) -> R<f64> {
    v.as_f64().ok_or_else(|| {
        err(
            "E0207",
            format!("`{name}` needs a number, found a {}", v.type_name()),
            span,
        )
    })
}

const COLUMN_HINT: &str = "to use one field of a list of records, write e.g. `sum(map(rows, r => r.qty))`";

fn hinted(e: Unwind, hint: &str) -> Unwind {
    match e {
        Unwind::Err(d) => Unwind::Err(d.with_hint(hint)),
        other => other,
    }
}

fn sum_values(xs: &[Value], span: Span) -> R<Value> {
    if xs.iter().any(numeric::is_ext) {
        let mut acc = xs[0].plain().clone();
        for x in &xs[1..] {
            acc = crate::interp::binop(mundivar_syntax::ast::BinOp::Add, &acc, x, span)?;
        }
        return Ok(acc);
    }
    let mut int_sum: Option<i64> = Some(0);
    let mut f = 0.0;
    for x in xs {
        match x.plain() {
            Value::Int(i) => {
                int_sum = int_sum.and_then(|s| s.checked_add(*i));
                f += *i as f64;
                if int_sum.is_none() && xs.iter().all(|x| matches!(x.plain(), Value::Int(_))) {
                    return fail("E0201", "integer overflow in sum", span);
                }
            }
            Value::Float(v) => {
                int_sum = None;
                f += v;
            }
            Value::None => {
                return fail_hint(
                    "E0208",
                    "`sum` met a missing value (none)",
                    "filter missing values first, e.g. `filter(xs, fn(x) { return x != none })`",
                    span,
                )
            }
            other => {
                return fail_hint(
                    "E0207",
                    format!("`sum` needs numbers, found a {}", other.type_name()),
                    COLUMN_HINT,
                    span,
                )
            }
        }
    }
    Ok(match int_sum {
        Some(s) if xs.iter().all(|x| matches!(x.plain(), Value::Int(_))) => Value::Int(s),
        _ => Value::Float(f),
    })
}

/// Apply `f` to a distribution (possibly inside a quantity), keeping the unit.
/// The samples of an uncertain number (its unit, if any, is ignored).
fn uncertain_samples(name: &str, v: &Value, span: Span) -> R<Vec<f64>> {
    let (m, _) = numeric::split(v);
    match m.plain() {
        Value::Dist(d) if !d.boolean => Ok(d.xs.clone()),
        other => fail_hint(
            "E0207",
            format!("`{name}` needs uncertain numbers, found a {}", other.type_name()),
            "make one with `normal`, `uniform`, `triangular` or `lognormal`",
            span,
        ),
    }
}

fn dist_summary(v: &Value, f: impl Fn(&crate::value::Dist) -> f64) -> Option<Value> {
    let (m, u) = numeric::split(v);
    match m.plain() {
        Value::Dist(d) => Some(numeric::with_unit(Value::Float(f(d)), u)),
        _ => None,
    }
}

pub(crate) fn order(a: &Value, b: &Value, span: Span) -> R<std::cmp::Ordering> {
    if let (Value::Quantity(x), Value::Quantity(y)) = (a.plain(), b.plain()) {
        if x.unit != y.unit {
            return fail("E0210", "cannot order values with different units", span);
        }
        return order(&x.v, &y.v, span);
    }
    match (a.plain(), b.plain()) {
        (Value::Str(x), Value::Str(y)) => Ok(x.cmp(y)),
        _ if a.is_numeric() && b.is_numeric() => a
            .as_f64()
            .unwrap()
            .partial_cmp(&b.as_f64().unwrap())
            .ok_or_else(|| err("E0206", "cannot order NaN", span)),
        _ => fail(
            "E0206",
            format!("cannot order a {} and a {}", a.type_name(), b.type_name()),
            span,
        ),
    }
}

fn fnv_hex(bytes: &[u8]) -> String {
    let mut h = Fnv::new();
    h.bytes(bytes);
    format!("{:016x}", h.finish())
}

pub(crate) fn read_text(it: &mut Interp, path: &str, span: Span) -> R<String> {
    effect(it, "fs_read", span)?;
    std::fs::read_to_string(path).map_err(|e| {
        let d = mundivar_syntax::Diagnostic::error("E0701", format!("cannot read `{path}`: {e}"), Some(span));
        Unwind::Err(if e.kind() == std::io::ErrorKind::InvalidData {
            d.with_hint("save the file as UTF-8; in Excel, choose \"CSV UTF-8\"")
        } else {
            d
        })
    })
}

/// `text` without the byte order mark some Windows programs, Excel among
/// them, write at the start of a file.
fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub(crate) fn record_source(it: &mut Interp, path: &str, text: &str, rows: Option<usize>) {
    if let Some(top) = it.recorders.last_mut() {
        let rec = SourceRecord {
            path: path.to_string(),
            fnv64: fnv_hex(text.as_bytes()),
            bytes: text.len(),
            rows,
        };
        if !top.sources.contains(&rec) {
            top.sources.push(rec);
        }
    }
}

/// Split one CSV line, honouring double quotes and `""` escapes.
/// The records of a CSV file, each with the line it starts on. A quoted
/// field may hold commas, doubled quotes and line breaks. Blank lines are
/// skipped.
fn csv_records(text: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let mut out = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut opened: Option<usize> = None;
    let (mut line, mut start) = (1, 1);
    let mut chars = text.chars().peekable();
    loop {
        let c = chars.next();
        if let (Some(_), Some(ch)) = (opened, c) {
            match ch {
                '"' if chars.peek() == Some(&'"') => {
                    cur.push('"');
                    chars.next();
                }
                '"' => opened = None,
                '\r' if chars.peek() == Some(&'\n') => {}
                _ => {
                    line += usize::from(ch == '\n');
                    cur.push(ch);
                }
            }
            continue;
        }
        match c {
            // a quote opens a quoted field only at the start of the field
            Some('"') if cur.trim().is_empty() => {
                cur.clear();
                opened = Some(line);
            }
            Some(',') => fields.push(std::mem::take(&mut cur)),
            Some('\r') if chars.peek() == Some(&'\n') => {}
            Some('\n') | None => {
                if let Some(at) = opened {
                    return Err(format!("the quote opened on line {at} is never closed"));
                }
                if !fields.is_empty() || !cur.trim().is_empty() {
                    fields.push(std::mem::take(&mut cur));
                    out.push((start, std::mem::take(&mut fields)));
                }
                cur.clear();
                if c.is_none() {
                    return Ok(out);
                }
                line += 1;
                start = line;
            }
            Some(ch) => cur.push(ch),
        }
    }
}

/// A cell as a value. A number is read only when that keeps what was
/// written: `02139` and an integer beyond 64 bits stay text, as codes and
/// identifiers must, and so do `NaN` and `inf`.
fn csv_value(s: &str) -> Value {
    let t = s.trim();
    let digits = t.strip_prefix(['-', '+']).unwrap_or(t);
    let numeric = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    let leading_zero = digits.len() > 1 && digits.starts_with('0') && digits.as_bytes()[1].is_ascii_digit();
    if t.is_empty() {
        return Value::None;
    }
    if t == "true" || t == "false" {
        return Value::Bool(t == "true");
    }
    if numeric && !leading_zero {
        if let Ok(i) = t.parse::<i64>() {
            return Value::Int(i);
        }
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Some(f) = t.parse::<f64>().ok().filter(|f| f.is_finite()) {
                return Value::Float(f);
            }
        }
    }
    Value::str(t)
}

pub fn parse_csv(text: &str) -> Result<Vec<Value>, String> {
    let mut records = csv_records(text)?.into_iter();
    let header: Vec<String> = match records.next() {
        Some((_, h)) => h.into_iter().map(|s| s.trim().to_string()).collect(),
        None => return Ok(Vec::new()),
    };
    if let [only] = header.as_slice() {
        for (sep, name) in [(';', "semicolons"), ('\t', "tabs")] {
            if only.contains(sep) {
                return Err(format!(
                    "its columns are separated by {name}; save it with commas, and `.` in decimal numbers"
                ));
            }
        }
    }
    let mut seen = BTreeSet::new();
    if let Some(twice) = header.iter().find(|h| !h.is_empty() && !seen.insert(h.as_str())) {
        return Err(format!("two columns are named `{twice}`; rename one of them"));
    }
    let mut rows = Vec::new();
    for (line, fields) in records {
        if fields.len() != header.len() {
            return Err(format!(
                "line {line} has {} fields but the header has {}",
                fields.len(),
                header.len()
            ));
        }
        let rec: BTreeMap<String, Value> = header
            .iter()
            .cloned()
            .zip(fields.iter().map(|f| csv_value(f)))
            .collect();
        rows.push(Value::Record(Rc::new(rec)));
    }
    Ok(rows)
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn call(it: &mut Interp, name: &'static str, args: Vec<Value>, span: Span) -> R<Value> {
    match name {
        "print" => {
            effect(it, "console", span)?;
            let text: Vec<String> = args.iter().map(|a| a.display()).collect();
            it.emit(&format!("{}\n", text.join(" ")))?;
            Ok(Value::None)
        }
        "len" => {
            arity(name, &args, 1, 1, span)?;
            Ok(Value::Int(match args[0].plain() {
                Value::List(xs) => xs.len() as i64,
                Value::Str(s) => s.chars().count() as i64,
                Value::Record(fs) => fs.len() as i64,
                other => {
                    return fail(
                        "E0207",
                        format!("`len` needs a list, string or record, found a {}", other.type_name()),
                        span,
                    )
                }
            }))
        }
        "sum" => {
            arity(name, &args, 1, 2, span)?;
            let xs = list_arg(name, &args[0], span)?;
            // the start is added first, so an empty list gives it unchanged
            let Some(start) = args.get(1) else {
                return sum_values(xs, span);
            };
            let (number, _) = numeric::split(start);
            if !matches!(number.plain(), Value::Int(_) | Value::Float(_) | Value::Dist(_)) {
                return fail(
                    "E0207",
                    format!("`sum` starts from a number, found a {}", start.type_name()),
                    span,
                );
            }
            let mut all = vec![start.clone()];
            all.extend(xs.iter().cloned());
            sum_values(&all, span)
        }
        "mean" => {
            arity(name, &args, 1, 1, span)?;
            if let Some(r) = dist_summary(&args[0], |d| numeric::mean(&d.xs)) {
                return Ok(r);
            }
            let xs = list_arg(name, &args[0], span)?.clone();
            if xs.is_empty() {
                return fail("E0702", "`mean` of an empty list is undefined", span);
            }
            let s = sum_values(&xs, span)?;
            if numeric::is_ext(&s) {
                return crate::interp::binop(mundivar_syntax::ast::BinOp::Div, &s, &Value::Int(xs.len() as i64), span);
            }
            Ok(Value::Float(s.as_f64().unwrap() / xs.len() as f64))
        }
        "min" | "max" => {
            if args.is_empty() {
                return fail("E0321", format!("`{name}` needs a list or at least one argument"), span);
            }
            let items: Vec<Value> = if args.len() == 1 {
                list_arg(name, &args[0], span)?.to_vec()
            } else {
                args.clone()
            };
            if items.is_empty() {
                return fail("E0702", format!("`{name}` of an empty list is undefined"), span);
            }
            let mut best = items[0].clone();
            for x in &items[1..] {
                let o = order(x, &best, span)?;
                if (name == "min" && o.is_lt()) || (name == "max" && o.is_gt()) {
                    best = x.clone();
                }
            }
            Ok(best.plain().clone())
        }
        "abs" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::Int(i) => i
                    .checked_abs()
                    .map(Value::Int)
                    .ok_or_else(|| err("E0201", "integer overflow", span)),
                _ => Ok(Value::Float(num_arg(name, &args[0], span)?.abs())),
            }
        }
        "sqrt" => {
            arity(name, &args, 1, 1, span)?;
            let x = num_arg(name, &args[0], span)?;
            if x < 0.0 {
                return fail("E0703", "`sqrt` of a negative number", span);
            }
            Ok(Value::Float(x.sqrt()))
        }
        "floor" | "ceil" | "round" => {
            arity(name, &args, 1, if name == "round" { 2 } else { 1 }, span)?;
            if let Value::Int(i) = args[0].plain() {
                return Ok(Value::Int(*i));
            }
            let x = num_arg(name, &args[0], span)?;
            if name == "round" && args.len() == 2 {
                let d = match args[1].plain() {
                    Value::Int(d) if (0..=15).contains(d) => *d,
                    _ => return fail("E0207", "`round` digits must be an int from 0 to 15", span),
                };
                let m = 10f64.powi(d as i32);
                return Ok(Value::Float((x * m).round() / m));
            }
            let r = match name {
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                _ => x.round(),
            };
            if r.abs() < 9.0e18 {
                Ok(Value::Int(r as i64))
            } else {
                Ok(Value::Float(r))
            }
        }
        "range" => {
            arity(name, &args, 1, 2, span)?;
            let ints: Vec<i64> = args
                .iter()
                .map(|a| match a.plain() {
                    Value::Int(i) => Ok(*i),
                    other => fail(
                        "E0207",
                        format!("`range` needs ints, found a {}", other.type_name()),
                        span,
                    ),
                })
                .collect::<R<_>>()?;
            let (lo, hi) = if ints.len() == 1 {
                (0, ints[0])
            } else {
                (ints[0], ints[1])
            };
            if hi.saturating_sub(lo) > MAX_RANGE {
                return fail(
                    "E0704",
                    format!("`range` would build more than {MAX_RANGE} items"),
                    span,
                );
            }
            Ok(Value::list((lo..hi.max(lo)).map(Value::Int).collect()))
        }
        "map" | "filter" => {
            arity(name, &args, 2, 2, span)?;
            let xs = list_arg(name, &args[0], span)?.clone();
            let f = args[1].clone();
            let mut out = Vec::with_capacity(xs.len());
            for x in xs.iter() {
                let r = it.call(&f, vec![x.clone()], span)?;
                if name == "map" {
                    out.push(r);
                } else {
                    match r.plain() {
                        Value::Bool(true) => out.push(x.clone()),
                        Value::Bool(false) => {}
                        other => {
                            return fail(
                                "E0203",
                                format!(
                                    "`filter` needs a function returning true or false, got a {}",
                                    other.type_name()
                                ),
                                span,
                            )
                        }
                    }
                }
            }
            Ok(Value::list(out))
        }
        "reduce" => {
            arity(name, &args, 3, 3, span)?;
            let xs = list_arg(name, &args[0], span)?.clone();
            let mut acc = args[1].clone();
            for x in xs.iter() {
                acc = it.call(&args[2], vec![acc, x.clone()], span)?;
            }
            Ok(acc)
        }
        "sort" => {
            arity(name, &args, 1, 1, span)?;
            let mut xs = list_arg(name, &args[0], span)?.to_vec();
            let mut failure = None;
            xs.sort_by(|a, b| match order(a, b, span) {
                Ok(o) => o,
                Err(e) => {
                    failure.get_or_insert(e);
                    std::cmp::Ordering::Equal
                }
            });
            match failure {
                Some(e) => Err(e),
                None => Ok(Value::list(xs)),
            }
        }
        "reverse" => {
            arity(name, &args, 1, 1, span)?;
            let mut xs = list_arg(name, &args[0], span)?.to_vec();
            xs.reverse();
            Ok(Value::list(xs))
        }
        "keys" | "values" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::Record(fs) => Ok(Value::list(if name == "keys" {
                    fs.keys().map(|k| Value::str(k)).collect()
                } else {
                    fs.values().cloned().collect()
                })),
                other => fail(
                    "E0207",
                    format!("`{name}` needs a record, found a {}", other.type_name()),
                    span,
                ),
            }
        }
        "str" => {
            arity(name, &args, 1, 1, span)?;
            Ok(Value::str(&args[0].display()))
        }
        "int" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::Int(i) => Ok(Value::Int(*i)),
                Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(Value::Int(f.trunc() as i64)),
                Value::Bool(b) => Ok(Value::Int(*b as i64)),
                Value::Str(s) => s
                    .trim()
                    .parse::<i64>()
                    .map(Value::Int)
                    .map_err(|_| err("E0705", format!("cannot convert {:?} to an int", &**s), span)),
                other => fail(
                    "E0705",
                    format!("cannot convert a {} to an int", other.type_name()),
                    span,
                ),
            }
        }
        "float" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::Str(s) => s
                    .trim()
                    .parse::<f64>()
                    .map(Value::Float)
                    .map_err(|_| err("E0705", format!("cannot convert {:?} to a float", &**s), span)),
                v => Ok(Value::Float(num_arg(name, v, span)?)),
            }
        }
        "type" => {
            arity(name, &args, 1, 1, span)?;
            Ok(Value::str(args[0].type_name()))
        }
        "push" => {
            arity(name, &args, 2, 2, span)?;
            let mut xs = list_arg(name, &args[0], span)?.to_vec();
            xs.push(args[1].clone());
            Ok(Value::list(xs))
        }
        "join" => {
            arity(name, &args, 2, 2, span)?;
            let xs = list_arg(name, &args[0], span)?;
            let sep = str_arg(name, &args[1], span)?;
            let parts: Vec<String> = xs.iter().map(|x| x.display()).collect();
            Ok(Value::str(&parts.join(sep)))
        }
        "contains" => {
            arity(name, &args, 2, 2, span)?;
            Ok(Value::Bool(match args[0].plain() {
                Value::List(xs) => xs.iter().any(|x| x.equals(&args[1])),
                Value::Str(s) => s.contains(str_arg(name, &args[1], span)?),
                Value::Record(fs) => fs.contains_key(str_arg(name, &args[1], span)?),
                other => {
                    return fail(
                        "E0207",
                        format!(
                            "`contains` needs a list, string or record, found a {}",
                            other.type_name()
                        ),
                        span,
                    )
                }
            }))
        }
        "read_file" => {
            arity(name, &args, 1, 1, span)?;
            let path = str_arg(name, &args[0], span)?.to_string();
            let text = read_text(it, &path, span)?;
            record_source(it, &path, &text, None);
            Ok(Value::str(&text))
        }
        "write_file" => {
            arity(name, &args, 2, 2, span)?;
            let path = str_arg(name, &args[0], span)?.to_string();
            let text = args[1].display();
            effect(it, "fs_write", span)?;
            std::fs::write(&path, text).map_err(|e| err("E0706", format!("cannot write `{path}`: {e}"), span))?;
            Ok(Value::None)
        }
        "load_csv" => {
            arity(name, &args, 1, 1, span)?;
            let path = str_arg(name, &args[0], span)?.to_string();
            let text = read_text(it, &path, span)?;
            let rows = parse_csv(without_bom(&text)).map_err(|m| err("E0707", format!("`{path}`: {m}"), span))?;
            record_source(it, &path, &text, Some(rows.len()));
            Ok(Value::list(rows))
        }
        "load_json" => {
            arity(name, &args, 1, 1, span)?;
            let path = str_arg(name, &args[0], span)?.to_string();
            let text = read_text(it, &path, span)?;
            let data = crate::json::parse_data(without_bom(&text))
                .map_err(|m| err("E0708", format!("`{path}` is not valid JSON: {m}"), span))?;
            let rows = match &data {
                crate::json::Json::Arr(xs) => Some(xs.len()),
                _ => None,
            };
            record_source(it, &path, &text, rows);
            Ok(json_value(&data))
        }
        "random" => {
            arity(name, &args, 0, 0, span)?;
            effect(it, "random", span)?;
            let bits = match it.world_stack.last().copied() {
                Some(w) => {
                    let seed_world = it.find_def(Some(w), "@seed").expect("checked by effect()");
                    let seed = it.worlds[seed_world].seed.unwrap();
                    let sid = it.semantic_id(w);
                    let state = it.world_rng.entry(w).or_insert_with(|| seed_state(seed as u64 ^ sid));
                    splitmix(state)
                }
                None => splitmix(&mut it.rng),
            };
            Ok(Value::Float((bits >> 11) as f64 / (1u64 << 53) as f64))
        }
        "now" => {
            arity(name, &args, 0, 0, span)?;
            // reading a world's fixed time is still reading the clock
            declared_effect(it, "clock", span)?;
            if let Some(&w) = it.world_stack.last() {
                return match it.find_def(Some(w), "@asof") {
                    Some(d) => {
                        if let Some(top) = it.recorders.last_mut() {
                            top.add_dep(crate::evidence::Dep {
                                world: w,
                                name: "@asof".into(),
                                start: Some(w),
                                def: Some(d),
                            });
                        }
                        Ok(it.worlds[d].asof.clone().unwrap())
                    }
                    None => {
                        let wname = it.worlds[w].name();
                        fail_hint(
                            "E0602",
                            format!("`now()` inside world `{wname}` has no fixed time"),
                            format!("declare the world's time, e.g. a line `asof \"2026-01-01\"` under `world {wname}:`, so the result is reproducible"),
                            span,
                        )
                    }
                };
            }
            effect(it, "clock", span)?;
            let secs = clock_seconds();
            let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
            let rem = secs.rem_euclid(86_400);
            Ok(Value::str(&format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
                rem / 3600,
                rem % 3600 / 60,
                rem % 60
            )))
        }
        "seed" => {
            arity(name, &args, 1, 1, span)?;
            if !it.world_stack.is_empty() {
                return fail(
                    "E0603",
                    "`seed()` sets the top-level random stream; inside a world declare `seed N` instead",
                    span,
                );
            }
            match args[0].plain() {
                Value::Int(s) => {
                    it.set_seed(*s);
                    Ok(Value::None)
                }
                other => fail(
                    "E0207",
                    format!("`seed` needs an int, found a {}", other.type_name()),
                    span,
                ),
            }
        }
        "semantic_id" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::World(h) => Ok(Value::str(&format!("{:016x}", it.semantic_id(h.id)))),
                other => fail(
                    "E0317",
                    format!("expected a world, found a {}", other.type_name()),
                    span,
                ),
            }
        }
        "worlds" => {
            arity(name, &args, 0, 0, span)?;
            let ids = it.world_ids();
            Ok(Value::list(
                ids.into_iter()
                    .map(|i| Value::World(it.worlds[i].handle.clone()))
                    .collect(),
            ))
        }
        "normal" | "uniform" | "lognormal" | "triangular" => {
            let n = if name == "triangular" { 3 } else { 2 };
            arity(name, &args, n, n, span)?;
            let mut unit: Option<mundivar_syntax::ast::Unit> = None;
            let mut ps = Vec::new();
            for a in &args {
                let (m, u) = numeric::split(a);
                if !u.is_empty() {
                    if name == "lognormal" {
                        return fail(
                            "E0210",
                            "`lognormal` takes plain numbers (the log-scale mean and sigma)",
                            span,
                        );
                    }
                    match &unit {
                        Some(prev) if *prev != u => {
                            return fail("E0210", format!("`{name}` parameters have different units"), span)
                        }
                        _ => unit = Some(u),
                    }
                }
                ps.push(num_arg(name, &m, span)?);
            }
            let seed = numeric::seed_for(it.base_seed, span, name);
            let xs = numeric::sample(name, &ps, seed, span)?;
            Ok(numeric::with_unit(numeric::dist(xs, false), unit.unwrap_or_default()))
        }
        "correlate" => {
            arity(name, &args, 3, 3, span)?;
            let rho = num_arg(name, &args[2], span)?;
            if !(-1.0..=1.0).contains(&rho) {
                return fail_hint(
                    "E0214",
                    format!("a rank correlation must be between -1 and 1, got {rho}"),
                    "e.g. `correlate(demand, price, -0.6)`",
                    span,
                );
            }
            let xs = uncertain_samples(name, &args[0], span)?;
            let (m, u) = numeric::split(&args[1]);
            let ys = uncertain_samples(name, &m, span)?;
            let seed = numeric::seed_for(it.base_seed, span, name);
            let out = numeric::correlate(&xs, &ys, rho, seed);
            Ok(numeric::with_unit(numeric::dist(out, false), u))
        }
        "corr" => {
            arity(name, &args, 2, 2, span)?;
            let xs = uncertain_samples(name, &args[0], span)?;
            let ys = uncertain_samples(name, &args[1], span)?;
            Ok(Value::Float(numeric::rank_correlation(&xs, &ys)))
        }
        "prob" => {
            arity(name, &args, 1, 1, span)?;
            match args[0].plain() {
                Value::Dist(d) if d.boolean => Ok(Value::Float(numeric::mean(&d.xs))),
                Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
                other => fail_hint(
                    "E0207",
                    format!("`prob` needs an uncertain condition, found a {}", other.type_name()),
                    "pass a comparison, e.g. `prob(profit > 0)`",
                    span,
                ),
            }
        }
        "sd" => {
            arity(name, &args, 1, 1, span)?;
            if let Some(r) = dist_summary(&args[0], |d| numeric::sd(&d.xs)) {
                return Ok(r);
            }
            let xs = list_arg(name, &args[0], span)?;
            let fs: Vec<f64> = xs.iter().map(|x| num_arg(name, x, span)).collect::<R<_>>()?;
            Ok(Value::Float(numeric::sd(&fs)))
        }
        "quantile" => {
            arity(name, &args, 2, 2, span)?;
            let q = num_arg(name, &args[1], span)?;
            if !(0.0..=1.0).contains(&q) {
                return fail("E0207", "`quantile` level must be between 0 and 1", span);
            }
            if let Some(r) = dist_summary(&args[0], |d| numeric::quantile(&d.xs, q)) {
                return Ok(r);
            }
            let xs = list_arg(name, &args[0], span)?;
            let fs: Vec<f64> = xs.iter().map(|x| num_arg(name, x, span)).collect::<R<_>>()?;
            if fs.is_empty() {
                return fail("E0702", "`quantile` of an empty list is undefined", span);
            }
            Ok(Value::Float(numeric::quantile(&fs, q)))
        }
        "samples" => {
            arity(name, &args, 1, 1, span)?;
            let (m, u) = numeric::split(&args[0]);
            match m.plain() {
                Value::Dist(d) => Ok(Value::list(
                    d.xs.iter()
                        .map(|x| numeric::with_unit(Value::Float(*x), u.clone()))
                        .collect(),
                )),
                other => fail(
                    "E0207",
                    format!("`samples` needs a distribution, found a {}", other.type_name()),
                    span,
                ),
            }
        }
        "magnitude" => {
            arity(name, &args, 1, 1, span)?;
            Ok(numeric::split(&args[0]).0)
        }
        "unit" => {
            arity(name, &args, 1, 1, span)?;
            Ok(Value::str(&mundivar_syntax::ast::unit_text(
                &numeric::split(&args[0]).1,
            )))
        }
        "load_world" => {
            arity(name, &args, 1, 2, span)?;
            let path = str_arg(name, &args[0], span)?.to_string();
            let trust = match args.get(1).map(|v| v.plain()) {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(other) => {
                    return fail(
                        "E0205",
                        format!(
                            "`load_world`'s second argument is `true` or `false`, found a {}",
                            other.type_name()
                        ),
                        span,
                    )
                }
            };
            crate::publish::load_world(it, &path, trust, span)
        }
        "merge" => {
            arity(name, &args, 2, 2, span)?;
            match (args[0].plain(), args[1].plain()) {
                (Value::World(a), Value::World(b)) => it.merge_worlds(a.id, b.id, span),
                _ => fail("E0317", "`merge` needs two worlds", span),
            }
        }
        _ => Err(Unwind::Err(mundivar_syntax::Diagnostic::error(
            "E0399",
            format!("builtin `{name}` is not implemented"),
            Some(span),
        ))),
    }
}

/// JSON as a Mundivar value: `null` is `none`, numbers without a fraction
/// or exponent are `int`, arrays are lists and objects are records.
fn json_value(j: &crate::json::Json) -> Value {
    use crate::json::Json;
    match j {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Int(n) => Value::Int(*n),
        Json::Num(x) => Value::Float(*x),
        Json::Str(s) => Value::str(s),
        Json::Arr(xs) => Value::list(xs.iter().map(json_value).collect()),
        Json::Obj(fields) => Value::Record(std::rc::Rc::new(
            fields.iter().map(|(k, v)| (k.clone(), json_value(v))).collect(),
        )),
    }
}

/// Seconds since the Unix epoch, from the system clock.
#[cfg(not(target_arch = "wasm32"))]
fn clock_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Seconds since the Unix epoch, from the page embedding the WebAssembly
/// module, which has the only clock there is.
#[cfg(target_arch = "wasm32")]
fn clock_seconds() -> i64 {
    #[link(wasm_import_module = "mundivar_host")]
    extern "C" {
        fn mundivar_host_now_seconds() -> f64;
    }
    // SAFETY: the import takes no arguments and returns a number; the
    // embedding page must provide it (site/playground.js does).
    unsafe { mundivar_host_now_seconds() as i64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes_and_types() {
        let rows = parse_csv("name,amount,ok\n\"Smith, J\",12,true\nLee,3.5,\n").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].repr(), "{amount: 12, name: \"Smith, J\", ok: true}");
        assert_eq!(rows[1].repr(), "{amount: 3.5, name: \"Lee\", ok: none}");
        assert!(parse_csv("a,b\n1\n").is_err());
    }

    #[test]
    fn csv_cells_keep_what_was_written() {
        let one = |cell: &str| {
            let rows = parse_csv(&format!("v\n{cell}\n")).unwrap();
            match rows[0].plain() {
                Value::Record(r) => format!("{} {}", r["v"].type_name(), r["v"].display()),
                _ => unreachable!(),
            }
        };
        for text in [
            "02139",
            "007",
            "99999999999999999999",
            "NaN",
            "inf",
            "-inf",
            "$12",
            "1e999",
        ] {
            assert_eq!(one(text), format!("string {text}"));
        }
        for (text, want) in [
            ("0", "int 0"),
            ("-3", "int -3"),
            ("+4", "int 4"),
            ("0.5", "float 0.5"),
            (".5", "float 0.5"),
            ("1e3", "float 1000"),
        ] {
            assert_eq!(one(text), want);
        }
    }

    #[test]
    fn csv_quoted_fields_and_refusals() {
        let shown = |t: &str| Value::list(parse_csv(t).unwrap()).display();
        assert_eq!(
            shown("a,b\r\n\"one\r\ntwo\",1\r\n\r\n\"x \"\"y\"\"\",2\r\n"),
            "[{a: \"one\\ntwo\", b: 1}, {a: \"x \\\"y\\\"\", b: 2}]"
        );
        assert_eq!(shown("a,b\n5\" pipe,1"), "[{a: \"5\\\" pipe\", b: 1}]");
        for (text, want) in [
            ("a,b\n1,2\n\"x\ny\",2\n3\n", "line 5 has 1 fields"),
            ("a,b\n1,2\n\"x,1\ny,2\n", "opened on line 3"),
            ("x,x\n1,2\n", "two columns are named `x`"),
            ("a;b\n1;2\n", "semicolons"),
            ("a\tb\n1\t2\n", "tabs"),
        ] {
            let Err(e) = parse_csv(text) else {
                panic!("{text:?} was read")
            };
            assert!(e.contains(want), "{text:?}: {e}");
        }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
    }
}
