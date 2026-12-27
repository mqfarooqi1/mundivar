//! Recording of dependencies, effects and checks during evaluation.
//!
//! A `Recorder` is pushed while a world binding, a `track` expression or a
//! `compare` target is evaluated; everything it captures was *observed* by
//! the interpreter ("recorded"). Facts derived afterwards by comparing
//! recordings (for example "this input changed") are labelled "inferred" in
//! the JSON output.

use crate::json::Json;
use std::collections::BTreeSet;
use std::rc::Rc;

/// A dependency on one definition, used for cache validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    /// The world in whose context the name was read.
    pub world: usize,
    pub name: String,
    /// Where resolution of the name started (differs from `world` for
    /// self-references inside an overriding definition).
    pub start: Option<usize>,
    /// The world whose definition was used; `None` for a metric.
    pub def: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadRecord {
    pub world: String,
    pub name: String,
    pub value: String,
    pub defined_in: String,
    /// "input", "derived", "intervention" or "metric".
    pub kind: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    /// The condition was evaluated at run time and held.
    RuntimeValidated,
    /// The condition was evaluated at run time and did not hold.
    Violated,
}

impl CheckStatus {
    pub fn label(self) -> &'static str {
        match self {
            CheckStatus::RuntimeValidated => "runtime_validated",
            CheckStatus::Violated => "violated",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckRecord {
    /// "assume", "verify" or "require".
    pub kind: &'static str,
    pub expr: String,
    pub world: Option<String>,
    pub status: CheckStatus,
}

impl CheckRecord {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("kind", Json::str(self.kind)),
            ("condition", Json::str(&self.expr)),
            ("world", self.world.clone().map(Json::Str).unwrap_or(Json::Null)),
            ("status", Json::str(self.status.label())),
            (
                "proof",
                Json::str("none: checked by evaluation at run time, not proven"),
            ),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceRecord {
    pub path: String,
    pub fnv64: String,
    pub bytes: usize,
    pub rows: Option<usize>,
}

#[derive(Default, Clone)]
pub struct Recorder {
    pub deps: Vec<Dep>,
    /// Names looked for in a world and not found there: (world, where the
    /// search started, name). A child that defines one gets another result.
    pub missed: Vec<(usize, Option<usize>, String)>,
    pub reads: Vec<ReadRecord>,
    /// Effects that make a result unrepeatable or externally visible.
    pub effects: BTreeSet<&'static str>,
    pub functions: BTreeSet<String>,
    pub checks: Vec<CheckRecord>,
    pub sources: Vec<SourceRecord>,
    pub tracked: Vec<Rc<Evidence>>,
}

impl Recorder {
    pub fn add_missed(&mut self, world: usize, start: Option<usize>, name: &str) {
        if !self.missed.iter().any(|m| m.0 == world && m.1 == start && m.2 == name) {
            self.missed.push((world, start, name.to_string()));
        }
    }

    pub fn add_dep(&mut self, d: Dep) {
        if !self.deps.contains(&d) {
            self.deps.push(d);
        }
    }
    pub fn add_read(&mut self, r: ReadRecord) {
        if !self.reads.iter().any(|x| x.world == r.world && x.name == r.name) {
            self.reads.push(r);
        }
    }
    pub fn merge(&mut self, o: &Recorder) {
        for d in &o.deps {
            self.add_dep(d.clone());
        }
        for (w, start, name) in &o.missed {
            self.add_missed(*w, *start, name);
        }
        for r in &o.reads {
            self.add_read(r.clone());
        }
        self.effects.extend(o.effects.iter().copied());
        self.functions.extend(o.functions.iter().cloned());
        for c in &o.checks {
            if !self.checks.contains(c) {
                self.checks.push(c.clone());
            }
        }
        for s in &o.sources {
            if !self.sources.contains(s) {
                self.sources.push(s.clone());
            }
        }
        for t in &o.tracked {
            if !self.tracked.iter().any(|x| x.id == t.id) {
                self.tracked.push(t.clone());
            }
        }
    }
    /// True when re-using the result elsewhere cannot skip a visible effect
    /// or change a nondeterministic outcome.
    pub fn is_repeatable(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn reads_json(&self) -> Json {
        Json::Arr(
            self.reads
                .iter()
                .map(|r| {
                    Json::obj(vec![
                        ("world", Json::str(&r.world)),
                        ("name", Json::str(&r.name)),
                        ("value", Json::str(&r.value)),
                        ("defined_in", Json::str(&r.defined_in)),
                        ("kind", Json::str(r.kind)),
                    ])
                })
                .collect(),
        )
    }

    pub fn recorded_json(&self) -> Json {
        Json::obj(vec![
            ("dependencies", self.reads_json()),
            ("functions", Json::Arr(self.functions.iter().map(Json::str).collect())),
            (
                "effects",
                Json::Arr(self.effects.iter().map(|e| Json::str(*e)).collect()),
            ),
            ("checks", Json::Arr(self.checks.iter().map(|c| c.to_json()).collect())),
            ("sources", sources_json(&self.sources)),
        ])
    }
}

pub fn sources_json(sources: &[SourceRecord]) -> Json {
    Json::Arr(
        sources
            .iter()
            .map(|s| {
                Json::obj(vec![
                    ("path", Json::str(&s.path)),
                    ("fnv64", Json::str(&s.fnv64)),
                    ("bytes", Json::Int(s.bytes as i64)),
                    ("rows", s.rows.map(|r| Json::Int(r as i64)).unwrap_or(Json::Null)),
                ])
            })
            .collect(),
    )
}

/// Evidence attached to a tracked value.
pub struct Evidence {
    pub id: u64,
    pub expr: String,
    pub line: u32,
    pub world: Option<String>,
    pub value: String,
    pub record: Recorder,
    pub derived_from: Vec<Rc<Evidence>>,
}

impl Evidence {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("id", Json::Int(self.id as i64)),
            ("expression", Json::str(&self.expr)),
            ("line", Json::Int(self.line as i64)),
            ("world", self.world.clone().map(Json::Str).unwrap_or(Json::Null)),
            ("value", Json::str(&self.value)),
            ("recorded", self.record.recorded_json()),
            (
                "derived_from",
                Json::Arr(self.derived_from.iter().map(|e| e.to_json()).collect()),
            ),
        ])
    }

    pub fn render(&self, label: &str, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        out.push_str(&format!("{pad}{label} = {}\n", self.value));
        out.push_str(&format!("{pad}  computed by: {} (line {})\n", self.expr, self.line));
        out.push_str(&format!(
            "{pad}  world: {}\n",
            self.world.as_deref().unwrap_or("(top level, no world)")
        ));
        for s in &self.record.sources {
            let rows = s.rows.map(|r| format!(", {r} rows")).unwrap_or_default();
            out.push_str(&format!(
                "{pad}  source: {} ({} bytes{rows}, fnv64 {})\n",
                s.path, s.bytes, s.fnv64
            ));
        }
        for r in &self.record.reads {
            out.push_str(&format!(
                "{pad}  read: {} = {} [{}, defined in {}, world {}]\n",
                r.name, r.value, r.kind, r.defined_in, r.world
            ));
        }
        if !self.record.functions.is_empty() {
            let f: Vec<&str> = self.record.functions.iter().map(|s| s.as_str()).collect();
            out.push_str(&format!("{pad}  functions: {}\n", f.join(", ")));
        }
        if !self.record.effects.is_empty() {
            let e: Vec<&str> = self.record.effects.iter().copied().collect();
            out.push_str(&format!("{pad}  effects: {}\n", e.join(", ")));
        }
        for c in &self.record.checks {
            out.push_str(&format!(
                "{pad}  {} {}: {} (checked at run time, not proven)\n",
                c.kind,
                c.expr,
                c.status.label()
            ));
        }
        for d in &self.derived_from {
            d.render("derived from", depth + 1, out);
        }
    }
}
