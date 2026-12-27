//! `publish w to "file.json"` and `load_world("file.json")`.
//!
//! A published world is the chain of worlds from its root to itself: each
//! world's definitions as canonical expression text, its interventions as
//! pinned values, its assumptions, permissions, time and seed. The file also
//! carries the unit definitions in force, the names the definitions need from
//! the surrounding program, and the world's semantic id.
//!
//! Loading rebuilds the chain as new worlds, recomputes the semantic id of
//! every world in it and refuses the file if any differs, so a file edited by hand, or read by an
//! incompatible version, is rejected instead of silently changing results.
//! Each expression keeps the source positions it had when published: random
//! samples are seeded from positions, so a reloaded uncertain input draws
//! the same samples under the same program seed.

use crate::builtins;
use crate::interp::{fail_hint, Binding, Interp, R};
use crate::json::{self, Json};
use crate::numeric::SAMPLES;
use crate::value::{Dist, Quantity, Value};
use mundivar_syntax::ast::{expr_spans, free_idents, set_expr_spans, Expr, Unit};
use mundivar_syntax::{expr_to_string, parse_expression, Span};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Version of the file format, stored as `mundivar_world_version`.
pub const FORMAT_VERSION: i64 = 1;

fn unit_json(u: &Unit) -> Json {
    Json::Arr(
        u.iter()
            .map(|(n, e)| Json::Arr(vec![Json::str(n.clone()), Json::Int(*e as i64)]))
            .collect(),
    )
}

fn unit_from(j: &Json) -> Option<Unit> {
    let Json::Arr(xs) = j else { return None };
    xs.iter()
        .map(|x| match x {
            Json::Arr(p) if p.len() == 2 => match (&p[0], &p[1]) {
                (Json::Str(n), Json::Int(e)) => i32::try_from(*e).ok().map(|e| (n.clone(), e)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Floats are written with Rust's round-trip formatting, as strings, so that
/// `3.0` stays a float and every bit is preserved.
fn float_json(f: f64) -> Json {
    Json::str(format!("{f:?}"))
}

fn float_from(j: &Json) -> Option<f64> {
    match j {
        Json::Str(s) => s.parse().ok(),
        _ => None,
    }
}

fn value_json(v: &Value) -> Result<Json, String> {
    Ok(match v.plain() {
        Value::None => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::Int(*i),
        Value::Float(f) => Json::obj(vec![("float", float_json(*f))]),
        Value::Str(s) => Json::str(s.to_string()),
        Value::List(xs) => Json::obj(vec![(
            "list",
            Json::Arr(xs.iter().map(value_json).collect::<Result<_, _>>()?),
        )]),
        Value::Record(fs) => Json::obj(vec![(
            "record",
            Json::Obj(
                fs.iter()
                    .map(|(k, v)| Ok((k.clone(), value_json(v)?)))
                    .collect::<Result<_, String>>()?,
            ),
        )]),
        Value::Quantity(q) => Json::obj(vec![("quantity", value_json(&q.v)?), ("unit", unit_json(&q.unit))]),
        Value::Dist(d) => Json::obj(vec![
            ("samples", Json::Arr(d.xs.iter().map(|x| float_json(*x)).collect())),
            ("boolean", Json::Bool(d.boolean)),
        ]),
        other => return Err(format!("a {} cannot be written to a file", other.type_name())),
    })
}

fn value_from(j: &Json) -> Option<Value> {
    Some(match j {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Int(i) => Value::Int(*i),
        Json::Str(s) => Value::str(s),
        Json::Obj(_) => {
            if let Some(f) = j.get("float") {
                Value::Float(float_from(f)?)
            } else if let Some(Json::Arr(xs)) = j.get("list") {
                Value::list(xs.iter().map(value_from).collect::<Option<_>>()?)
            } else if let Some(Json::Obj(fs)) = j.get("record") {
                let map: BTreeMap<String, Value> = fs
                    .iter()
                    .map(|(k, v)| Some((k.clone(), value_from(v)?)))
                    .collect::<Option<_>>()?;
                Value::Record(Rc::new(map))
            } else if let Some(q) = j.get("quantity") {
                let unit = unit_from(j.get("unit")?)?;
                let v = value_from(q)?;
                if unit.is_empty() || !matches!(v, Value::Int(_) | Value::Float(_) | Value::Dist(_)) {
                    return None;
                }
                Value::Quantity(Rc::new(Quantity { v, unit }))
            } else if let Some(Json::Arr(xs)) = j.get("samples") {
                let xs = xs.iter().map(float_from).collect::<Option<Vec<f64>>>()?;
                if xs.len() != SAMPLES {
                    return None;
                }
                let boolean = matches!(j.get("boolean"), Some(Json::Bool(true)));
                Value::Dist(Rc::new(Dist { xs, boolean }))
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

fn span_json(s: &Span) -> Json {
    Json::Arr(vec![
        Json::Int(s.line as i64),
        Json::Int(s.col as i64),
        Json::Int(s.start as i64),
        Json::Int(s.end as i64),
    ])
}

fn span_from(j: &Json) -> Option<Span> {
    let Json::Arr(p) = j else { return None };
    if p.len() != 4 {
        return None;
    }
    let n = |i: usize| match p.get(i) {
        Some(Json::Int(v)) if *v >= 0 => Some(*v),
        _ => None,
    };
    Some(Span {
        line: u32::try_from(n(0)?).ok()?,
        col: u32::try_from(n(1)?).ok()?,
        start: usize::try_from(n(2)?).ok()?,
        end: usize::try_from(n(3)?).ok()?,
    })
}

/// An expression as text plus the positions of its nodes; `None` if the text
/// would not parse back to the same expression (e.g. a multi-line lambda).
fn expr_json(e: &Expr) -> Option<Json> {
    let text = expr_to_string(e);
    let back = parse_expression(&text).ok()?;
    let spans = expr_spans(e);
    if expr_to_string(&back) != text || expr_spans(&back).len() != spans.len() {
        return None;
    }
    Some(Json::obj(vec![
        ("expr", Json::str(text)),
        ("spans", Json::Arr(spans.iter().map(span_json).collect())),
    ]))
}

fn expr_from(j: &Json) -> Option<Rc<Expr>> {
    let Some(Json::Str(text)) = j.get("expr") else {
        return None;
    };
    let Some(Json::Arr(sp)) = j.get("spans") else {
        return None;
    };
    let spans = sp.iter().map(span_from).collect::<Option<Vec<Span>>>()?;
    let mut e = parse_expression(text).ok()?;
    set_expr_spans(&mut e, &spans).then(|| Rc::new(e))
}

/// The worlds from the root down to `w`.
fn chain(it: &Interp, w: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut cur = Some(w);
    while let Some(id) = cur {
        out.push(id);
        cur = it.worlds[id].parent;
    }
    out.reverse();
    out
}

pub(crate) fn publish(it: &mut Interp, w: usize, path: &str, span: Span) -> R<()> {
    let wname = it.worlds[w].name();
    let cannot = |what: String| -> R<()> {
        fail_hint(
            "E0721",
            format!("cannot publish world `{wname}`: {what}"),
            "published definitions must be plain expressions, and pinned values must be data",
            span,
        )
    };
    let mut defined = BTreeSet::new();
    let mut used = Vec::new();
    let mut worlds = Vec::new();
    for id in chain(it, w) {
        let wd = &it.worlds[id];
        let mut items = Vec::new();
        for (name, b) in &wd.bindings {
            defined.insert(name.clone());
            match b {
                Binding::Def(e) => {
                    free_idents(e, &mut used);
                    match expr_json(e) {
                        Some(j) => items.push(Json::obj(vec![("def", Json::str(name.clone())), ("value", j)])),
                        None => return cannot(format!("`{name}` cannot be written as a single expression")),
                    }
                }
                Binding::Fixed(v, note) => match value_json(v) {
                    Ok(j) => items.push(Json::obj(vec![
                        ("do", Json::str(name.clone())),
                        ("value", j),
                        ("note", Json::str(note.clone())),
                    ])),
                    Err(m) => return cannot(format!("`{name}` is pinned to {m}")),
                },
            }
        }
        for a in &wd.assumptions {
            free_idents(a, &mut used);
            match expr_json(a) {
                Some(j) => items.push(Json::obj(vec![("assume", j)])),
                None => return cannot(format!("assumption `{}` cannot be written back", expr_to_string(a))),
            }
        }
        if !wd.allow.is_empty() {
            items.push(Json::obj(vec![(
                "allow",
                Json::Arr(wd.allow.iter().map(|c| Json::str(c.clone())).collect()),
            )]));
        }
        if !wd.withheld.is_empty() {
            items.push(Json::obj(vec![(
                "withheld",
                Json::Arr(wd.withheld.iter().map(|c| Json::str(c.clone())).collect()),
            )]));
        }
        if let Some(v) = &wd.asof {
            match value_json(v) {
                Ok(j) => items.push(Json::obj(vec![("asof", j)])),
                Err(m) => return cannot(format!("its time is {m}")),
            }
        }
        if let Some(s) = wd.seed {
            items.push(Json::obj(vec![("seed", Json::Int(s))]));
        }
        worlds.push(Json::obj(vec![
            ("name", Json::str(wd.name())),
            ("semantic_id", Json::str(format!("{:016x}", it.semantic_id(id)))),
            ("line", Json::Int(wd.line as i64)),
            ("items", Json::Arr(items)),
        ]));
    }
    let requires: BTreeSet<String> = used
        .into_iter()
        .filter(|n| !defined.contains(n) && builtins::lookup(n).is_none())
        .collect();
    let mut units: Vec<(&String, &(f64, Unit))> = it.unit_defs.iter().collect();
    units.sort_by(|a, b| a.0.cmp(b.0));
    let id = format!("{:016x}", it.semantic_id(w));
    let doc = Json::obj(vec![
        ("mundivar_world_version", Json::Int(FORMAT_VERSION)),
        ("world", Json::str(wname.clone())),
        ("semantic_id", Json::str(id.clone())),
        (
            "units",
            Json::Arr(
                units
                    .into_iter()
                    .map(|(n, (f, base))| {
                        Json::obj(vec![
                            ("name", Json::str(n.clone())),
                            ("factor", float_json(*f)),
                            ("base", unit_json(base)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("requires", Json::Arr(requires.into_iter().map(Json::str).collect())),
        ("worlds", Json::Arr(worlds)),
    ]);
    builtins::effect(it, "fs_write", span)?;
    let text = doc.pretty() + "\n";
    std::fs::write(path, &text)
        .map_err(|e| crate::interp::err("E0706", format!("cannot write `{path}`: {e}"), span))?;
    it.emit(&format!("published world `{wname}` to {path} (semantic id {id})\n"))
}

/// `trust` must be true for a file whose worlds grant capabilities: loading
/// it would let its definitions read or write files.
pub(crate) fn load_world(it: &mut Interp, path: &str, trust: bool, span: Span) -> R<Value> {
    let text = builtins::read_text(it, path, span)?;
    builtins::record_source(it, path, &text, None);
    let bad = |what: &str| -> R<Value> {
        fail_hint(
            "E0720",
            format!("`{path}` is not a published world: {what}"),
            "write one with `publish w to \"file.json\"`",
            span,
        )
    };
    let doc = match json::parse(&text) {
        Ok(d) => d,
        Err(m) => return bad(&m),
    };
    if doc.get("mundivar_world_version") != Some(&Json::Int(FORMAT_VERSION)) {
        return bad(&format!("expected `mundivar_world_version`: {FORMAT_VERSION}"));
    }
    let (Some(Json::Str(leaf)), Some(Json::Str(id_hex)), Some(Json::Arr(worlds))) =
        (doc.get("world"), doc.get("semantic_id"), doc.get("worlds"))
    else {
        return bad("missing `world`, `semantic_id` or `worlds`");
    };
    if worlds.is_empty() {
        return bad("no worlds");
    }

    // Units: add the file's definitions; a different definition of the same
    // name would change what the published expressions mean.
    if let Some(Json::Arr(us)) = doc.get("units") {
        for u in us {
            let (Some(Json::Str(n)), Some(f), Some(b)) = (
                u.get("name"),
                u.get("factor").and_then(float_from),
                u.get("base").and_then(unit_from),
            ) else {
                return bad("a malformed unit definition");
            };
            match it.unit_defs.get(n) {
                Some((f0, b0)) if *f0 != f || *b0 != b => {
                    return fail_hint(
                        "E0722",
                        format!("`{path}` defines unit `{n}` differently from this program"),
                        "use one definition of each unit in both programs",
                        span,
                    )
                }
                Some(_) => {}
                None => {
                    it.unit_defs.insert(n.clone(), (f, b));
                }
            }
        }
    }

    // Names the definitions read from the surrounding program.
    if let Some(Json::Arr(req)) = doc.get("requires") {
        let missing: Vec<String> = req
            .iter()
            .filter_map(|r| match r {
                Json::Str(n) => Some(n.clone()),
                _ => None,
            })
            .filter(|n| !it.globals.vars.borrow().contains_key(n) && !it.metrics.contains_key(n))
            .collect();
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().map(|n| format!("`{n}`")).collect();
            return fail_hint(
                "E0723",
                format!(
                    "the world in `{path}` uses {}, which this program does not define",
                    names.join(", ")
                ),
                "a published world carries its definitions, not the functions or values they call; define them before loading",
                span,
            );
        }
    }

    let stem = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let mut parent: Option<usize> = None;
    for (i, wj) in worlds.iter().enumerate() {
        let (Some(Json::Str(name)), Some(Json::Arr(items))) = (wj.get("name"), wj.get("items")) else {
            return bad("a malformed world");
        };
        let line = match wj.get("line") {
            Some(Json::Int(l)) => u32::try_from(*l).unwrap_or(0),
            _ => 0,
        };
        let shown = if i + 1 == worlds.len() {
            format!("loaded#{name}@{stem}")
        } else {
            format!("{name}@{stem}")
        };
        let id = it.new_world(shown, parent, "loaded", line);
        for item in items {
            if let (Some(Json::Str(n)), Some(v)) = (item.get("def"), item.get("value")) {
                let Some(e) = expr_from(v) else {
                    return bad(&format!("definition `{n}` does not parse"));
                };
                it.worlds[id].bindings.insert(n.clone(), Binding::Def(e));
            } else if let (Some(Json::Str(n)), Some(v)) = (item.get("do"), item.get("value")) {
                let Some(val) = value_from(v) else {
                    return bad(&format!("pinned value `{n}` is malformed"));
                };
                let note = match item.get("note") {
                    Some(Json::Str(s)) => s.clone(),
                    _ => String::new(),
                };
                it.worlds[id].bindings.insert(n.clone(), Binding::Fixed(val, note));
            } else if let Some(a) = item.get("assume") {
                let Some(e) = expr_from(a) else {
                    return bad("an assumption does not parse");
                };
                it.worlds[id].assumptions.push(e);
            } else if let Some(Json::Arr(caps)) = item.get("allow") {
                if !trust {
                    let names: Vec<String> = caps
                        .iter()
                        .map(|c| match c {
                            Json::Str(s) => s.clone(),
                            other => other.pretty(),
                        })
                        .collect();
                    return fail_hint(
                        "E0725",
                        format!("world `{name}` in `{path}` asks for {}", names.join(", ")),
                        format!("a loaded world's definitions would get that access; if you trust the file, load it with `load_world(\"{path}\", true)`"),
                        span,
                    );
                }
                for c in caps {
                    match c {
                        Json::Str(c) if builtins::CAPABILITIES.contains(&c.as_str()) => {
                            it.worlds[id].allow.insert(c.clone());
                        }
                        _ => return bad("an unknown capability"),
                    }
                }
            } else if let Some(Json::Arr(caps)) = item.get("withheld") {
                for c in caps {
                    match c {
                        Json::Str(c) if builtins::CAPABILITIES.contains(&c.as_str()) => {
                            it.worlds[id].withheld.insert(c.clone());
                        }
                        _ => return bad("an unknown capability"),
                    }
                }
            } else if let Some(v) = item.get("asof") {
                let Some(val) = value_from(v) else {
                    return bad("a malformed time");
                };
                it.worlds[id].asof = Some(val);
            } else if let Some(Json::Int(s)) = item.get("seed") {
                it.worlds[id].seed = Some(*s);
            } else {
                return bad("an unknown world item");
            }
        }
        let got = format!("{:016x}", it.semantic_id(id));
        if let Some(Json::Str(want)) = wj.get("semantic_id") {
            if &got != want {
                return fail_hint(
                    "E0724",
                    format!("world `{name}` in `{path}` has semantic id {got}, but the file records {want}"),
                    "the file was changed after publishing, or written by an incompatible version; publish it again",
                    span,
                );
            }
        } else {
            return bad(&format!("world `{name}` has no semantic id"));
        }
        parent = Some(id);
    }
    let leaf_id = parent.expect("at least one world");
    let got = format!("{:016x}", it.semantic_id(leaf_id));
    if &got != id_hex {
        return fail_hint(
            "E0724",
            format!("world `{leaf}` in `{path}` has semantic id {got}, but the file records {id_hex}"),
            "the file was changed after publishing, or written by an incompatible version; publish it again",
            span,
        );
    }
    Ok(Value::World(it.worlds[leaf_id].handle.clone()))
}
