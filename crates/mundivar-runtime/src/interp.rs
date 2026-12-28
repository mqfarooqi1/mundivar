//! The tree-walking interpreter and the world runtime.
//!
//! Key ideas (see WORLD_ALGEBRA.md for the formal account):
//!
//! * A world is an immutable set of *definitions* plus a parent. A name is
//!   resolved by walking from a world towards the root; the first world that
//!   defines it supplies the definition, which is then evaluated **in the
//!   world being asked**, so a child that overrides `demand` changes every
//!   inherited definition that reads `demand` (spreadsheet semantics).
//! * `do x = e` evaluates `e` once in the parent and pins the result,
//!   cutting `x` off from its old definition (a do-style intervention).
//! * Every evaluation inside a world records which definitions it used.
//!   Results are cached per world, and a child world reuses a parent's result
//!   when none of the definitions that result used differs in the child.

use crate::attribution::{self, Method};
use crate::builtins;
use crate::evidence::*;
use crate::hash::Fnv;
use crate::json::Json;
use crate::numeric;
use crate::value::*;
use mundivar_syntax::ast::*;
use mundivar_syntax::{expr_to_string, Diagnostic, Span};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;

/// Limit on nested function calls and definition evaluations.
pub const MAX_DEPTH: usize = 300;

/// Default limit on steps: loop iterations plus function calls. A count,
/// not a time, so the same program stops at the same place on every
/// machine. `mundivar run --max-steps` changes it; 0 means no limit.
pub const DEFAULT_MAX_STEPS: u64 = 10_000_000;

pub enum Unwind {
    Err(Diagnostic),
    Return(Value),
    Break,
    Continue,
}

impl From<Diagnostic> for Unwind {
    fn from(d: Diagnostic) -> Self {
        Unwind::Err(d)
    }
}

pub type R<T> = Result<T, Unwind>;

pub(crate) fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Unwind {
    Unwind::Err(Diagnostic::error(code, msg, Some(span)))
}

pub(crate) fn fail<T>(code: &'static str, msg: impl Into<String>, span: Span) -> R<T> {
    Err(err(code, msg, span))
}

pub(crate) fn fail_hint<T>(code: &'static str, msg: impl Into<String>, hint: impl Into<String>, span: Span) -> R<T> {
    Err(Unwind::Err(Diagnostic::error(code, msg, Some(span)).with_hint(hint)))
}

#[derive(Clone)]
pub enum Binding {
    /// A lazy definition, evaluated in whichever world asks for it.
    Def(Rc<Expr>),
    /// A pinned value, with a note on where it came from.
    Fixed(Value, String),
}

pub struct World {
    pub handle: Rc<WorldHandle>,
    pub parent: Option<usize>,
    pub bindings: BTreeMap<String, Binding>,
    pub assumptions: Vec<Rc<Expr>>,
    pub allow: BTreeSet<String>,
    /// Permissions an ancestor grants that stop here: a merged world has only
    /// those both of its sides have.
    pub withheld: BTreeSet<String>,
    pub asof: Option<Value>,
    pub seed: Option<i64>,
    /// "declared", "fork" or "hybrid" (built internally for attribution).
    pub origin: &'static str,
    pub line: u32,
}

impl World {
    pub fn name(&self) -> String {
        self.handle.name.borrow().clone()
    }
}

struct CacheEntry {
    value: Value,
    rec: Rc<Recorder>,
    def: Option<usize>,
}

/// Counters exposed by `mundivar run --stats` and used by the tests that check
/// incremental reuse.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Stats {
    /// Definitions actually evaluated (cache misses).
    pub binding_evaluations: u64,
    /// Lookups answered from the same world's cache.
    pub cache_hits: u64,
    /// Lookups answered by re-using an ancestor world's result.
    pub inherited_reuses: u64,
    /// Calls of a function used as a `compare`/`explain change` target.
    pub target_calls: u64,
    /// Of those, calls answered from the memo table.
    pub target_cache_hits: u64,
}

pub struct Interp {
    pub globals: Env,
    pub(crate) worlds: Vec<World>,
    /// name -> the newest world with that name (internal attribution
    /// worlds excluded); worlds are never removed
    world_names: HashMap<String, usize>,
    pub(crate) metrics: HashMap<String, Rc<Expr>>,
    /// `unit km = 1000 m`: name -> (size in base units, base unit)
    pub(crate) unit_defs: HashMap<String, (f64, mundivar_syntax::ast::Unit)>,
    groups: BTreeMap<String, Vec<String>>,
    out: Box<dyn Write>,
    pub(crate) recorders: Vec<Recorder>,
    pub(crate) world_stack: Vec<usize>,
    /// Functions being called that declare their effects with `uses`:
    /// (name, declared effects), innermost last.
    pub(crate) fn_limits: Vec<(String, Vec<String>)>,
    cache: HashMap<(usize, String, Option<usize>), CacheEntry>,
    in_progress: Vec<(usize, String, Option<usize>)>,
    #[allow(clippy::type_complexity)]
    fn_cache: HashMap<(u64, u64, u64), (Vec<Value>, Value, Rc<Recorder>)>,
    assumptions_checked: HashSet<usize>,
    world_checks: HashMap<usize, Vec<CheckRecord>>,
    pub stats: Stats,
    pub evidence_log: Vec<Json>,
    depth: usize,
    /// Loop iterations and function calls so far, and the limit on them.
    steps: u64,
    pub max_steps: u64,
    /// Effects the host turns off everywhere, top level included (E0605):
    /// `mundivar mcp` turns off file access unless it was started with it.
    pub host_denied: Vec<&'static str>,
    epoch: u64,
    next_closure_id: u64,
    next_evidence_id: u64,
    fork_counter: usize,
    pub(crate) rng: u64,
    /// Program seed for uncertain values; see `numeric::seed_for`.
    pub(crate) base_seed: u64,
    pub(crate) world_rng: HashMap<usize, u64>,
    /// Number of report blocks (`compare`, `explain change`) printed so far;
    /// later blocks are separated from earlier ones by a blank line.
    report_blocks: usize,
    /// FNV-1a hash of the program text, recorded in the evidence so that
    /// `mundivar replay` can tell whether the source changed.
    pub source_fnv64: Option<u64>,
}

impl Interp {
    pub fn new(out: Box<dyn Write>) -> Self {
        Interp {
            globals: Scope::root(),
            worlds: Vec::new(),
            world_names: HashMap::new(),
            metrics: HashMap::new(),
            unit_defs: HashMap::new(),
            groups: BTreeMap::new(),
            out,
            recorders: Vec::new(),
            world_stack: Vec::new(),
            fn_limits: Vec::new(),
            cache: HashMap::new(),
            in_progress: Vec::new(),
            fn_cache: HashMap::new(),
            assumptions_checked: HashSet::new(),
            world_checks: HashMap::new(),
            stats: Stats::default(),
            evidence_log: Vec::new(),
            depth: 0,
            steps: 0,
            max_steps: DEFAULT_MAX_STEPS,
            host_denied: Vec::new(),
            epoch: 0,
            next_closure_id: 1,
            next_evidence_id: 1,
            fork_counter: 0,
            rng: builtins::seed_state(0),
            base_seed: 0,
            world_rng: HashMap::new(),
            report_blocks: 0,
            source_fnv64: None,
        }
    }

    /// Count one step; fail once the program has taken more than
    /// `max_steps`.
    fn step(&mut self, span: Span) -> R<()> {
        self.steps += 1;
        if self.max_steps != 0 && self.steps > self.max_steps {
            return fail_hint(
                "E0331",
                format!(
                    "the program took more than {} steps (loop iterations and function calls)",
                    self.max_steps
                ),
                "a loop that never ends? `mundivar run --max-steps <n>` raises the limit, 0 removes it",
                span,
            );
        }
        Ok(())
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.rng = builtins::seed_state(seed as u64);
        self.base_seed = seed as u64;
    }

    // ------------------------------------------------------------------ driving

    pub fn run(&mut self, prog: &Program) -> Result<(), Diagnostic> {
        self.run_repl(prog).map(|_| ())
    }

    /// Run statements; if the last one is an expression, return its value.
    pub fn run_repl(&mut self, prog: &Program) -> Result<Option<Value>, Diagnostic> {
        let env = self.globals.clone();
        let mut last = None;
        for (i, s) in prog.stmts.iter().enumerate() {
            let r = if let (StmtKind::Expr(e), true) = (&s.kind, i + 1 == prog.stmts.len()) {
                self.eval(e, &env).map(|v| {
                    last = Some(v);
                })
            } else {
                self.exec_stmt(s, &env)
            };
            if let Err(u) = r {
                let _ = self.out.flush();
                return Err(self.unwind_to_diag(u, s.span));
            }
        }
        let _ = self.out.flush();
        Ok(last)
    }

    fn unwind_to_diag(&self, u: Unwind, span: Span) -> Diagnostic {
        match u {
            Unwind::Err(d) => d,
            Unwind::Return(_) => Diagnostic::error("E0340", "`return` outside a function", Some(span)),
            Unwind::Break | Unwind::Continue => {
                Diagnostic::error("E0341", "`break` or `continue` outside a loop", Some(span))
            }
        }
    }

    pub(crate) fn emit(&mut self, text: &str) -> R<()> {
        self.out
            .write_all(text.as_bytes())
            .map_err(|e| Unwind::Err(Diagnostic::error("E0901", format!("cannot write output: {e}"), None)))
    }

    /// Emit a report block, separated from any earlier block by a blank line.
    fn emit_block(&mut self, text: &str) -> R<()> {
        if self.report_blocks > 0 {
            self.emit("\n")?;
        }
        self.report_blocks += 1;
        self.emit(text)
    }

    fn log(&mut self, j: Json) {
        self.evidence_log.push(j);
    }

    pub fn evidence_json(&self) -> Json {
        let mut f = vec![
            ("mundivar_evidence_version", Json::Int(2)),
            ("seed", Json::Int(self.base_seed as i64)),
        ];
        if let Some(h) = self.source_fnv64 {
            f.push(("source_fnv64", Json::str(format!("{h:016x}"))));
        }
        f.push(("records", Json::Arr(self.evidence_log.clone())));
        Json::obj(f)
    }

    // --------------------------------------------------------------- statements

    fn exec_block(&mut self, b: &Block, env: &Env) -> R<()> {
        for s in &b.stmts {
            self.exec_stmt(s, env)?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, s: &Stmt, env: &Env) -> R<()> {
        match &s.kind {
            StmtKind::Expr(e) => {
                self.eval(e, env)?;
            }
            StmtKind::Assign { name, value } => {
                let v = self.eval(value, env)?;
                if let Value::World(h) = &v {
                    let unnamed = {
                        let n = h.name.borrow();
                        n.starts_with("fork#") || n.starts_with("loaded#")
                    };
                    if unnamed {
                        let old = std::mem::replace(&mut *h.name.borrow_mut(), name.clone());
                        if self.world_names.get(&old) == Some(&h.id) {
                            self.world_names.remove(&old);
                        }
                        if self.worlds[h.id].origin != "hybrid" {
                            let newest = self.world_names.entry(name.clone()).or_insert(h.id);
                            *newest = (*newest).max(h.id);
                        }
                    }
                }
                env.vars.borrow_mut().insert(name.clone(), v);
                self.epoch += 1;
            }
            StmtKind::Fn(def) => {
                let c = self.make_closure(def, env);
                env.vars.borrow_mut().insert(def.name.clone().unwrap_or_default(), c);
                self.epoch += 1;
            }
            StmtKind::Return(e) => {
                let v = match e {
                    Some(e) => self.eval(e, env)?,
                    None => Value::None,
                };
                return Err(Unwind::Return(v));
            }
            StmtKind::If { cond, then, els } => {
                if self.cond(cond, env)? {
                    self.exec_block(then, env)?;
                } else if let Some(b) = els {
                    self.exec_block(b, env)?;
                }
            }
            StmtKind::While { cond, body } => loop {
                if !self.cond(cond, env)? {
                    break;
                }
                self.step(s.span)?;
                match self.exec_block(body, env) {
                    Err(Unwind::Break) => break,
                    Err(Unwind::Continue) => continue,
                    r => r?,
                }
            },
            StmtKind::For { var, iter, body } => {
                let it = self.eval(iter, env)?;
                let items: Vec<Value> = match it.plain() {
                    Value::List(xs) => xs.to_vec(),
                    Value::Record(fs) => fs.keys().map(|k| Value::str(k)).collect(),
                    Value::Str(s) => s.chars().map(|c| Value::str(&c.to_string())).collect(),
                    other => return fail("E0204", format!("cannot loop over a {}", other.type_name()), iter.span),
                };
                for item in items {
                    self.step(s.span)?;
                    env.vars.borrow_mut().insert(var.clone(), item);
                    self.epoch += 1;
                    match self.exec_block(body, env) {
                        Err(Unwind::Break) => break,
                        Err(Unwind::Continue) => continue,
                        r => r?,
                    }
                }
            }
            StmtKind::Break => return Err(Unwind::Break),
            StmtKind::Continue => return Err(Unwind::Continue),
            StmtKind::World { name, parent, items } => {
                self.declare_world(name, parent.as_deref(), items, s.span, env)?
            }
            StmtKind::Metric { name, expr } => {
                if self.metrics.contains_key(name) {
                    return fail("E0316", format!("metric `{name}` is already defined"), s.span);
                }
                self.metrics.insert(name.clone(), expr.clone());
            }
            StmtKind::Group { name, members } => {
                self.groups.insert(name.clone(), members.clone());
            }
            StmtKind::Publish { world, path } => {
                let wv = self.eval(world, env)?;
                let w = self.expect_world(&wv, world.span)?;
                let pv = self.eval(path, env)?;
                let Value::Str(p) = pv.plain() else {
                    return fail("E0205", "`publish ... to` needs a file name string", path.span);
                };
                let p = p.to_string();
                crate::publish::publish(self, w, &p, s.span)?;
            }
            StmtKind::UnitDef { name, value } => {
                let v = self.eval(value, env)?;
                let (mag, base) = numeric::split(&v);
                let Some(factor) = mag.as_f64().filter(|f| f.is_finite() && *f > 0.0) else {
                    return fail_hint(
                        "E0215",
                        format!("unit `{name}` must be defined as a positive number of other units"),
                        "write e.g. `unit km = 1000 m` or `unit dozen = 12`",
                        value.span,
                    );
                };
                if self.unit_defs.contains_key(name) || base.iter().any(|(b, _)| b == name) {
                    return fail("E0215", format!("unit `{name}` is already defined"), s.span);
                }
                self.unit_defs.insert(name.clone(), (factor, base));
            }
            StmtKind::Compare { target, worlds } => self.compare(target, worlds, s.span, env)?,
            StmtKind::Explain(e) => self.explain(e, env)?,
            StmtKind::ExplainChange {
                target,
                from,
                to,
                attribute,
            } => self.explain_change(target, from, to, attribute.as_deref(), s.span, env)?,
            StmtKind::Assume(e) => self.check("assume", e, env)?,
            StmtKind::Verify(e) => self.check("verify", e, env)?,
            StmtKind::Require(es) => {
                for e in es {
                    self.check("require", e, env)?;
                }
            }
            StmtKind::Sensitivity {
                target,
                world,
                variance: true,
                ..
            } => self.variance_sensitivity(target, world, s.span, env)?,
            StmtKind::Sensitivity { target, world, by, .. } => {
                self.sensitivity(target, world, by.as_ref(), s.span, env)?
            }
            StmtKind::Show(e) => {
                let v = self.eval(e, env)?;
                let text = format!("{}\n", v.display());
                self.emit(&text)?;
            }
            StmtKind::ShowIn { value, unit } => {
                let conv = Expr {
                    kind: ExprKind::As(Box::new(value.clone()), unit.clone()),
                    span: value.span,
                };
                let mag = self.eval(&conv, env)?;
                let text = format!("{}\n", numeric::with_unit(mag, unit.clone()).display());
                self.emit(&text)?;
            }
        }
        Ok(())
    }

    fn cond(&mut self, e: &Expr, env: &Env) -> R<bool> {
        let v = self.eval(e, env)?;
        match v.plain() {
            Value::Bool(b) => Ok(*b),
            Value::Dist(d) => fail_hint(
                "E0212",
                format!(
                    "this condition is uncertain: it holds in {} of the samples",
                    fmt_float(numeric::sig(numeric::mean(&d.xs), 3))
                ),
                "decide on a probability, e.g. `prob(x > 0) > 0.95`, or on the mean, e.g. `mean(x) > 0`",
                e.span,
            ),
            other => fail_hint(
                "E0203",
                format!("a condition must be true or false, but this is a {}", other.type_name()),
                "compare explicitly, e.g. `x != 0` or `len(xs) > 0`",
                e.span,
            ),
        }
    }

    fn make_closure(&mut self, def: &Rc<FnDef>, env: &Env) -> Value {
        let id = self.next_closure_id;
        self.next_closure_id += 1;
        Value::Func(Rc::new(Closure {
            def: def.clone(),
            env: env.clone(),
            id,
        }))
    }

    // -------------------------------------------------------------- expressions

    pub(crate) fn eval(&mut self, e: &Expr, env: &Env) -> R<Value> {
        Ok(match &e.kind {
            ExprKind::Int(v) => Value::Int(*v),
            ExprKind::Float(v) => Value::Float(*v),
            ExprKind::Str(s) => Value::str(s),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::None => Value::None,
            ExprKind::Ident(n) => self.lookup(n, env, e.span)?,
            ExprKind::List(xs) => {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(self.eval(x, env)?);
                }
                Value::list(out)
            }
            ExprKind::Record(fs) => {
                let mut out = BTreeMap::new();
                for (k, x) in fs {
                    out.insert(k.clone(), self.eval(x, env)?);
                }
                Value::Record(Rc::new(out))
            }
            ExprKind::Unary(op, a) => {
                let v = self.eval(a, env)?;
                let r = match (op, v.plain()) {
                    (UnOp::Neg, Value::Int(i)) => match i.checked_neg() {
                        Some(n) => Value::Int(n),
                        None => return fail("E0201", "integer overflow", e.span),
                    },
                    (UnOp::Neg, Value::Float(f)) => Value::Float(-f),
                    (UnOp::Not, Value::Bool(b)) => Value::Bool(!b),
                    (UnOp::Neg, other) => numeric::neg(other, e.span)?,
                    (UnOp::Not, other) => {
                        return fail(
                            "E0203",
                            format!("`not` needs true or false, found a {}", other.type_name()),
                            e.span,
                        )
                    }
                };
                self.wrap_derived(r, e, &[&v])
            }
            ExprKind::Binary(op, a, b) => {
                let va = self.eval(a, env)?;
                let vb = self.eval(b, env)?;
                let r = binop(*op, &va, &vb, e.span)?;
                self.wrap_derived(r, e, &[&va, &vb])
            }
            ExprKind::And(a, b) => Value::Bool(self.cond(a, env)? && self.cond(b, env)?),
            ExprKind::Or(a, b) => Value::Bool(self.cond(a, env)? || self.cond(b, env)?),
            ExprKind::Call(f, args) => {
                let fv = self.eval(f, env)?;
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(a, env)?);
                }
                self.call(&fv, vals, e.span)?
            }
            ExprKind::Index(a, i) => {
                let v = self.eval(a, env)?;
                let iv = self.eval(i, env)?;
                index(&v, &iv, e.span)?
            }
            ExprKind::Field(a, name) => {
                let v = self.eval(a, env)?;
                self.field(&v, name, e.span)?
            }
            ExprKind::Lambda(def) => self.make_closure(def, env),
            ExprKind::Track(inner) => self.track(inner, env, e.span)?,
            ExprKind::Fork { base, items } => {
                let b = self.eval(base, env)?;
                let pid = self.expect_world(&b, base.span)?;
                self.fork_counter += 1;
                let id = self.new_world(format!("fork#{}", self.fork_counter), Some(pid), "fork", e.span.line);
                self.define_items(id, items, env)?;
                Value::World(self.worlds[id].handle.clone())
            }
            ExprKind::Interp(parts) => {
                let mut out = String::new();
                for p in parts {
                    match p {
                        StrPart::Lit(t) => out.push_str(t),
                        StrPart::Expr(x) => out.push_str(&self.eval(x, env)?.display()),
                    }
                }
                Value::str(&out)
            }
            ExprKind::Cond(c, a, b) => {
                if self.cond(c, env)? {
                    self.eval(a, env)?
                } else {
                    self.eval(b, env)?
                }
            }
            ExprKind::Quantity(x, unit) => {
                let v = self.eval(x, env)?;
                let (factor, base) = numeric::normalize(unit, &self.unit_defs);
                let v = if factor == 1.0 {
                    v.plain().clone()
                } else {
                    scale(v.plain(), factor, e.span)?
                };
                numeric::with_unit(v, base)
            }
            ExprKind::As(x, unit) => {
                let v = self.eval(x, env)?;
                let (mag, have) = numeric::split(&v);
                let (factor, want) = numeric::normalize(unit, &self.unit_defs);
                if have != want {
                    let name = |u: &mundivar_syntax::ast::Unit| {
                        if u.is_empty() {
                            "a plain number".to_string()
                        } else {
                            format!("`{}`", unit_text(u))
                        }
                    };
                    return fail_hint(
                        "E0216",
                        if name(&want) == format!("`{}`", unit_text(unit)) {
                            format!("cannot express {} as `{}`", name(&have), unit_text(unit))
                        } else {
                            format!(
                                "cannot express {} as `{}`, which is {}",
                                name(&have),
                                unit_text(unit),
                                name(&want)
                            )
                        },
                        "`as` and `show … in` convert between units of the same dimension; define the relation with `unit name = value`",
                        e.span,
                    );
                }
                binop(BinOp::Div, &mag, &Value::Float(factor), e.span)?
            }
            ExprKind::Uncertain(m, sd) => {
                let (mv, mu) = numeric::split(&self.eval(m, env)?);
                let (sv, su) = numeric::split(&self.eval(sd, env)?);
                if !su.is_empty() && su != mu {
                    return fail_hint(
                        "E0210",
                        "the spread after `+-` has a different unit from the value",
                        "write both with the same unit, e.g. `100 usd +- 10 usd`, or give the spread as a plain number",
                        sd.span,
                    );
                }
                let num = |v: &Value, sp: Span| -> R<f64> {
                    v.as_f64().ok_or_else(|| {
                        err(
                            "E0207",
                            format!("`+-` needs plain numbers, found a {}", v.type_name()),
                            sp,
                        )
                    })
                };
                let (mean, spread) = (num(&mv, m.span)?, num(&sv, sd.span)?);
                let seed = numeric::seed_for(self.base_seed, e.span, "+-");
                let xs = numeric::sample("normal", &[mean, spread], seed, e.span)?;
                numeric::with_unit(numeric::dist(xs, false), mu)
            }
            ExprKind::Query(q) => self.query(q, env, e.span)?,
            ExprKind::EvalIn { expr, world } => {
                let w = self.eval(world, env)?;
                let id = self.expect_world(&w, world.span)?;
                self.in_world(id, e.span, |me| {
                    let wenv = me.world_env(id, None);
                    me.eval(expr, &wenv)
                })?
            }
        })
    }

    fn wrap_derived(&mut self, result: Value, e: &Expr, inputs: &[&Value]) -> Value {
        let ev: Vec<Rc<Evidence>> = inputs
            .iter()
            .filter_map(|v| match v {
                Value::Tracked(t) => Some(t.evidence.clone()),
                _ => None,
            })
            .collect();
        if ev.is_empty() {
            return result;
        }
        let id = self.next_evidence_id;
        self.next_evidence_id += 1;
        let evidence = Evidence {
            id,
            expr: expr_to_string(e),
            line: e.span.line,
            world: self.current_world_name(),
            value: result.repr(),
            record: Recorder::default(),
            derived_from: ev,
        };
        Value::Tracked(Rc::new(Tracked {
            value: result,
            evidence: Rc::new(evidence),
        }))
    }

    fn track(&mut self, inner: &Expr, env: &Env, span: Span) -> R<Value> {
        self.recorders.push(Recorder::default());
        let r = self.eval(inner, env);
        let mut rec = self.recorders.pop().unwrap();
        let v = r?;
        if let Value::Tracked(t) = &v {
            if !rec.tracked.iter().any(|x| x.id == t.evidence.id) {
                rec.tracked.push(t.evidence.clone());
            }
        }
        if let Some(top) = self.recorders.last_mut() {
            top.merge(&rec);
        }
        let derived = std::mem::take(&mut rec.tracked);
        let id = self.next_evidence_id;
        self.next_evidence_id += 1;
        let evidence = Evidence {
            id,
            expr: expr_to_string(inner),
            line: span.line,
            world: self.current_world_name(),
            value: v.repr(),
            record: rec,
            derived_from: derived,
        };
        Ok(Value::Tracked(Rc::new(Tracked {
            value: v.plain().clone(),
            evidence: Rc::new(evidence),
        })))
    }

    pub(crate) fn current_world_name(&self) -> Option<String> {
        self.world_stack.last().map(|w| self.worlds[*w].name())
    }

    fn note_tracked(&mut self, v: &Value) {
        if let (Value::Tracked(t), Some(top)) = (v, self.recorders.last_mut()) {
            if !top.tracked.iter().any(|x| x.id == t.evidence.id) {
                top.tracked.push(t.evidence.clone());
            }
        }
    }

    fn lookup(&mut self, name: &str, env: &Env, span: Span) -> R<Value> {
        let mut cur = Some(env.clone());
        while let Some(s) = cur {
            let found = s.vars.borrow().get(name).cloned();
            if let Some(v) = found {
                self.note_tracked(&v);
                return Ok(v);
            }
            if let Some(frame) = &s.world {
                if let Some(v) = self.world_lookup(frame, name, span)? {
                    self.note_tracked(&v);
                    return Ok(v);
                }
            }
            cur = s.parent.clone();
        }
        if let Some(b) = builtins::lookup(name) {
            return Ok(Value::Builtin(b));
        }
        if self.metrics.contains_key(name) {
            return fail_hint(
                "E0302",
                format!("metric `{name}` can only be evaluated inside a world"),
                format!("use `eval {name} in some_world` or `compare {name} across {{ ... }}`"),
                span,
            );
        }
        let mut known: Vec<String> = self.globals.vars.borrow().keys().cloned().collect();
        // the names this place can see: local ones and the world's definitions
        let mut cur = Some(env.clone());
        while let Some(s) = cur {
            known.extend(s.vars.borrow().keys().cloned());
            if let Some(frame) = &s.world {
                known.extend(self.chain_names(frame.world));
            }
            cur = s.parent.clone();
        }
        known.extend(builtins::BUILTINS.iter().map(|s| s.to_string()));
        let d = Diagnostic::error("E0301", format!("unknown name `{name}`"), Some(span));
        let foreign = match name {
            "True" | "TRUE" => Some("true"),
            "False" | "FALSE" => Some("false"),
            "null" | "nil" | "None" | "NULL" => Some("none"),
            _ => None,
        };
        let in_world = || {
            let w = self
                .worlds
                .iter()
                .find(|w| w.origin == "declared" && w.bindings.contains_key(name))?;
            Some(format!(
                "worlds such as `{0}` define `{name}`: write `{0}.{name}`, or in a function take `{name}` as a parameter",
                w.name()
            ))
        };
        let hint = foreign
            .map(|s| format!("write `{s}`"))
            .or_else(in_world)
            .or_else(|| closest(name, &known).map(|s| format!("did you mean `{s}`?")));
        Err(Unwind::Err(match hint {
            Some(h) => d.with_hint(h),
            None => d,
        }))
    }

    pub(crate) fn call(&mut self, f: &Value, args: Vec<Value>, span: Span) -> R<Value> {
        match f.plain() {
            Value::Func(c) => {
                let c = c.clone();
                self.call_closure(&c, args, span)
            }
            Value::Builtin(n) => builtins::call(self, n, args, span),
            other => fail("E0320", format!("a {} is not a function", other.type_name()), span),
        }
    }

    fn call_closure(&mut self, c: &Rc<Closure>, args: Vec<Value>, span: Span) -> R<Value> {
        let fname = c.def.name.clone().unwrap_or_else(|| "<fn>".into());
        if args.len() != c.def.params.len() {
            return fail(
                "E0321",
                format!(
                    "`{fname}` takes {} argument{} but {} {} given",
                    c.def.params.len(),
                    if c.def.params.len() == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ),
                span,
            );
        }
        if self.depth >= MAX_DEPTH {
            return fail_hint(
                "E0330",
                format!("evaluation is nested more than {MAX_DEPTH} levels deep"),
                "this usually means unbounded recursion",
                span,
            );
        }
        self.step(span)?;
        let bound = self.match_declared_units(&c.def, &fname, &args, span)?;
        let scope = Scope::child(&c.env);
        for (p, a) in c.def.params.iter().zip(args) {
            scope.vars.borrow_mut().insert(p.clone(), a);
        }
        if let Some(top) = self.recorders.last_mut() {
            top.functions.insert(fname.clone());
        }
        if let Some(list) = &c.def.uses {
            self.fn_limits.push((fname.clone(), list.clone()));
        }
        self.depth += 1;
        let r = self.exec_block(&c.def.body, &scope);
        self.depth -= 1;
        if c.def.uses.is_some() {
            self.fn_limits.pop();
        }
        let declared = |me: &mut Self, v: Value| -> R<Value> {
            if let Some(u) = &c.def.returns {
                let base = numeric::normalize(u, &me.unit_defs).1;
                let (want, _) = numeric::substitute(&base, &bound);
                if !fits(&v, &want) {
                    let shown = if want != base {
                        format!(" (here `{}`)", unit_text(&want))
                    } else {
                        String::new()
                    };
                    return unit_mismatch(&v, &format!("the result of `{fname}`"), u, &shown, span);
                }
            }
            Ok(v)
        };
        match r {
            Ok(()) => declared(self, Value::None),
            Err(Unwind::Return(v)) => declared(self, v),
            Err(Unwind::Break) | Err(Unwind::Continue) => fail("E0341", "`break` or `continue` outside a loop", span),
            Err(e) => Err(e),
        }
    }

    /// Check the declared parameter units of a call (E0217) and solve its
    /// unit variables; returns what each variable stands for in this call.
    fn match_declared_units(&self, def: &FnDef, fname: &str, args: &[Value], span: Span) -> R<HashMap<String, Unit>> {
        let mut pairs = Vec::new();
        let mut who = Vec::new();
        for ((p, u), a) in def.params.iter().zip(&def.units).zip(args) {
            let Some(u) = u else { continue };
            let (mag, have) = numeric::split(a);
            if !is_number(&mag) {
                return unit_mismatch(a, &format!("argument `{p}` of `{fname}`"), u, "", span);
            }
            pairs.push((numeric::normalize(u, &self.unit_defs).1, have));
            who.push((p, a, u));
        }
        match numeric::match_units(&pairs) {
            Ok(bound) => Ok(bound),
            Err(numeric::UnitMatch::Mismatch(i)) => {
                let (p, a, u) = who[i];
                unit_mismatch(a, &format!("argument `{p}` of `{fname}`"), u, "", span)
            }
            Err(numeric::UnitMatch::Undetermined(i)) => fail_hint(
                "E0217",
                format!(
                    "the unit variables in `{}` (argument `{}` of `{fname}`) cannot be told apart",
                    unit_text(who[i].2),
                    who[i].0
                ),
                "give each unit variable a parameter of its own, e.g. `fn f(a: 'u, b: 'v, c: ['u*'v])`",
                span,
            ),
        }
    }

    fn field(&mut self, v: &Value, name: &str, span: Span) -> R<Value> {
        match v.plain() {
            Value::World(h) => {
                let id = h.id;
                self.in_world(id, span, |me| {
                    let frame = WorldFrame {
                        world: id,
                        shadow: None,
                    };
                    match me.world_lookup(&frame, name, span)? {
                        Some(v) => Ok(v),
                        None => {
                            let message = format!(
                                "world `{}` has no binding or metric named `{name}`",
                                me.worlds[id].name()
                            );
                            let mut known: Vec<String> = me.metrics.keys().cloned().collect();
                            let mut at = Some(id);
                            while let Some(w) = at {
                                known.extend(me.worlds[w].bindings.keys().cloned());
                                at = me.worlds[w].parent;
                            }
                            match closest(name, &known) {
                                Some(s) => fail_hint("E0315", message, format!("did you mean `{s}`?"), span),
                                None => fail("E0315", message, span),
                            }
                        }
                    }
                })
            }
            Value::Record(fs) => match fs.get(name) {
                Some(v) => Ok(v.clone()),
                None => {
                    let keys: Vec<&str> = fs.keys().map(|k| k.as_str()).collect();
                    fail_hint(
                        "E0322",
                        format!("record has no field `{name}`"),
                        format!("available fields: {}", keys.join(", ")),
                        span,
                    )
                }
            },
            Value::List(xs) => {
                // Column projection: rows.amount -> [row.amount for each row]
                let mut out = Vec::with_capacity(xs.len());
                for (i, x) in xs.iter().enumerate() {
                    match x.plain() {
                        Value::Record(fs) => match fs.get(name) {
                            Some(v) => out.push(v.clone()),
                            None => return fail("E0322", format!("row {i} has no field `{name}`"), span),
                        },
                        other => {
                            return fail(
                                "E0323",
                                format!("cannot take field `{name}` of a list of {}", other.type_name()),
                                span,
                            )
                        }
                    }
                }
                Ok(Value::list(out))
            }
            other => fail("E0323", format!("a {} has no fields", other.type_name()), span),
        }
    }

    fn expect_world(&self, v: &Value, span: Span) -> R<usize> {
        match v.plain() {
            Value::World(h) => Ok(h.id),
            other => fail(
                "E0317",
                format!("expected a world, found a {}", other.type_name()),
                span,
            ),
        }
    }

    // ------------------------------------------------------------------- worlds

    pub(crate) fn world_env(&self, w: usize, shadow: Option<(String, Option<usize>)>) -> Env {
        Scope::world(&self.globals, WorldFrame { world: w, shadow })
    }

    pub(crate) fn new_world(&mut self, name: String, parent: Option<usize>, origin: &'static str, line: u32) -> usize {
        let id = self.worlds.len();
        if origin != "hybrid" {
            self.world_names.insert(name.clone(), id);
        }
        self.worlds.push(World {
            handle: Rc::new(WorldHandle {
                id,
                name: std::cell::RefCell::new(name),
            }),
            parent,
            bindings: BTreeMap::new(),
            assumptions: Vec::new(),
            allow: BTreeSet::new(),
            withheld: BTreeSet::new(),
            asof: None,
            seed: None,
            origin,
            line,
        });
        id
    }

    pub(crate) fn world_by_name(&self, name: &str) -> Option<usize> {
        let found = self.world_names.get(name).copied();
        debug_assert_eq!(
            found,
            self.worlds
                .iter()
                .rposition(|w| w.origin != "hybrid" && *w.handle.name.borrow() == name),
            "world name index out of step for `{name}`"
        );
        found
    }

    fn declare_world(&mut self, name: &str, parent: Option<&str>, items: &[WorldItem], span: Span, env: &Env) -> R<()> {
        if self.world_by_name(name).is_some() {
            return fail_hint(
                "E0314",
                format!("world `{name}` is already defined"),
                format!("worlds are immutable; derive a new one with `world {name}_v2 from {name}:`"),
                span,
            );
        }
        let pid = match parent {
            None => None,
            Some(p) => match self.world_by_name(p) {
                Some(id) => Some(id),
                None => {
                    let known: Vec<String> = self.world_names.keys().cloned().collect();
                    let hint = match closest(p, &known) {
                        Some(s) => format!("did you mean `{s}`?"),
                        None => "a parent must be declared before the worlds that extend it".to_string(),
                    };
                    return fail_hint("E0318", format!("unknown parent world `{p}`"), hint, span);
                }
            },
        };
        let id = self.new_world(name.to_string(), pid, "declared", span.line);
        self.define_items(id, items, env)?;
        env.vars
            .borrow_mut()
            .insert(name.to_string(), Value::World(self.worlds[id].handle.clone()));
        Ok(())
    }

    fn define_items(&mut self, id: usize, items: &[WorldItem], env: &Env) -> R<()> {
        for item in items {
            match item {
                WorldItem::Bind { name, expr, span } => {
                    if self.worlds[id].bindings.contains_key(name) {
                        return fail("E0313", format!("`{name}` is defined twice in this world"), *span);
                    }
                    self.worlds[id]
                        .bindings
                        .insert(name.clone(), Binding::Def(expr.clone()));
                }
                WorldItem::Intervene { name, expr, span } => {
                    if self.worlds[id].bindings.contains_key(name) {
                        return fail("E0313", format!("`{name}` is defined twice in this world"), *span);
                    }
                    let parent = match self.worlds[id].parent {
                        Some(p) => p,
                        None => return fail("E0312", "`do` needs a parent world to evaluate in", *span),
                    };
                    let v = self.in_world(parent, *span, |me| {
                        let wenv = me.world_env(parent, None);
                        me.eval(expr, &wenv)
                    })?;
                    let note = format!(
                        "do {name} = {} (evaluated in {}: {})",
                        expr_to_string(expr),
                        self.worlds[parent].name(),
                        v.repr()
                    );
                    self.worlds[id].bindings.insert(name.clone(), Binding::Fixed(v, note));
                }
                WorldItem::Assume(e) => self.worlds[id].assumptions.push(e.clone()),
                WorldItem::Allow(caps, span) => {
                    for c in caps {
                        if !builtins::CAPABILITIES.contains(&c.as_str()) {
                            return fail_hint(
                                "E0319",
                                format!("unknown capability `{c}`"),
                                format!("known capabilities: {}", builtins::CAPABILITIES.join(", ")),
                                *span,
                            );
                        }
                        self.worlds[id].allow.insert(c.clone());
                    }
                }
                WorldItem::Asof(e) => {
                    let v = self.eval(e, env)?;
                    self.worlds[id].asof = Some(v);
                }
                WorldItem::Seed(e) => {
                    let v = self.eval(e, env)?;
                    match v.plain() {
                        Value::Int(i) => self.worlds[id].seed = Some(*i),
                        other => {
                            return fail(
                                "E0205",
                                format!("`seed` needs an int, found a {}", other.type_name()),
                                e.span,
                            )
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The world whose definition of `name` is visible from `start`.
    /// `@asof` and `@seed` resolve the temporal and randomness settings.
    pub(crate) fn find_def(&self, start: Option<usize>, name: &str) -> Option<usize> {
        let mut cur = start;
        while let Some(w) = cur {
            let wd = &self.worlds[w];
            let has = match name {
                "@asof" => wd.asof.is_some(),
                "@seed" => wd.seed.is_some(),
                _ => wd.bindings.contains_key(name),
            };
            if has {
                return Some(w);
            }
            cur = wd.parent;
        }
        None
    }

    pub(crate) fn allowed(&self, w: usize, cap: &str) -> bool {
        let mut cur = Some(w);
        while let Some(id) = cur {
            if self.worlds[id].allow.contains(cap) {
                return true;
            }
            if self.worlds[id].withheld.contains(cap) {
                return false;
            }
            cur = self.worlds[id].parent;
        }
        false
    }

    /// Whether a merge between `w` and the ancestor that grants `cap` stops it.
    pub(crate) fn withholds(&self, w: usize, cap: &str) -> bool {
        let mut cur = Some(w);
        while let Some(id) = cur {
            if self.worlds[id].withheld.contains(cap) {
                return true;
            }
            cur = self.worlds[id].parent;
        }
        false
    }

    /// Whether `w` was made by `explain` or `sensitivity`, or derives from
    /// such a world.
    pub(crate) fn is_hypothetical(&self, w: usize) -> bool {
        let mut cur = Some(w);
        while let Some(id) = cur {
            if self.worlds[id].origin == "hybrid" {
                return true;
            }
            cur = self.worlds[id].parent;
        }
        false
    }

    /// Enter world `w` for the duration of `f`: effect policy and assumption
    /// checks apply while inside.
    pub(crate) fn in_world<T>(&mut self, w: usize, span: Span, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.world_stack.push(w);
        if let Err(e) = self.ensure_assumptions(w, span) {
            self.world_stack.pop();
            return Err(e);
        }
        let r = f(self);
        self.world_stack.pop();
        r
    }

    fn ensure_assumptions(&mut self, w: usize, span: Span) -> R<()> {
        if self.assumptions_checked.contains(&w) {
            return Ok(());
        }
        self.assumptions_checked.insert(w);
        let mut chain = Vec::new();
        let mut cur = Some(w);
        while let Some(id) = cur {
            for a in self.worlds[id].assumptions.iter().rev() {
                chain.push((a.clone(), id));
            }
            cur = self.worlds[id].parent;
        }
        chain.reverse();
        let wname = self.worlds[w].name();
        for (expr, origin) in chain {
            self.recorders.push(Recorder::default());
            let env = self.world_env(w, None);
            let r = self.eval(&expr, &env);
            let rec = self.recorders.pop().unwrap();
            let v = match r {
                Ok(v) => v,
                Err(e) => {
                    self.assumptions_checked.remove(&w);
                    return Err(e);
                }
            };
            let ok = match v.plain() {
                Value::Bool(b) => *b,
                other => {
                    self.assumptions_checked.remove(&w);
                    return fail(
                        "E0402",
                        format!("an assumption must be true or false, found a {}", other.type_name()),
                        expr.span,
                    );
                }
            };
            let text = expr_to_string(&expr);
            let record = CheckRecord {
                kind: "assume",
                expr: text.clone(),
                world: Some(wname.clone()),
                status: if ok {
                    CheckStatus::RuntimeValidated
                } else {
                    CheckStatus::Violated
                },
            };
            self.log(Json::obj(vec![
                ("kind", Json::str("check")),
                ("check", record.to_json()),
            ]));
            self.world_checks.entry(w).or_default().push(record);
            if !ok {
                let values: Vec<String> = rec.reads.iter().map(|r| format!("{} = {}", r.name, r.value)).collect();
                let origin_note = if origin == w {
                    String::new()
                } else {
                    format!(" (inherited from `{}`)", self.worlds[origin].name())
                };
                return Err(Unwind::Err(
                    Diagnostic::error(
                        "E0401",
                        format!("assumption `{text}` does not hold in world `{wname}`{origin_note}"),
                        Some(expr.span),
                    )
                    .with_hint(if values.is_empty() {
                        format!("reached while entering `{wname}` at line {}", span.line)
                    } else {
                        format!("in `{wname}`: {}", values.join(", "))
                    }),
                ));
            }
        }
        Ok(())
    }

    fn world_lookup(&mut self, frame: &WorldFrame, name: &str, span: Span) -> R<Option<Value>> {
        let start = match &frame.shadow {
            Some((n, s)) if n == name => *s,
            _ => Some(frame.world),
        };
        let def = self.find_def(start, name);
        if def.is_none() && !self.metrics.contains_key(name) {
            if let Some(top) = self.recorders.last_mut() {
                top.add_missed(frame.world, start, name);
            }
            return Ok(None);
        }
        self.eval_slot(frame.world, name, start, def, span).map(Some)
    }

    /// Evaluate `name` in world `w` using the definition from world `def`
    /// (or the metric of that name when `def` is `None`), with caching and
    /// reuse of ancestor results.
    fn eval_slot(&mut self, w: usize, name: &str, start: Option<usize>, def: Option<usize>, span: Span) -> R<Value> {
        let key = (w, name.to_string(), start);
        if let Some(e) = self.cache.get(&key) {
            let (v, rec) = (e.value.clone(), e.rec.clone());
            self.stats.cache_hits += 1;
            self.after_slot(w, name, start, def, &v, &rec);
            return Ok(v);
        }
        if start == Some(w) {
            if let Some((v, rec)) = self.try_inherit(w, name, def) {
                self.stats.inherited_reuses += 1;
                self.cache.insert(
                    key,
                    CacheEntry {
                        value: v.clone(),
                        rec: rec.clone(),
                        def,
                    },
                );
                self.after_slot(w, name, start, def, &v, &rec);
                return Ok(v);
            }
        }
        if self.in_progress.contains(&key) {
            let mut cycle: Vec<String> = self
                .in_progress
                .iter()
                .skip_while(|k| **k != key)
                .map(|k| k.1.clone())
                .collect();
            cycle.push(name.to_string());
            return fail_hint(
                "E0310",
                format!("cyclic definition: {}", cycle.join(" -> ")),
                "a definition may refer to its own name only to mean the parent world's value",
                span,
            );
        }
        if self.depth >= MAX_DEPTH {
            return fail(
                "E0330",
                format!("evaluation is nested more than {MAX_DEPTH} levels deep"),
                span,
            );
        }
        self.depth += 1;
        self.in_progress.push(key.clone());
        self.recorders.push(Recorder::default());
        let result = match def {
            Some(d) => match self.worlds[d].bindings.get(name).cloned() {
                Some(Binding::Fixed(v, _)) => Ok(v),
                Some(Binding::Def(expr)) => {
                    let env = self.world_env(w, Some((name.to_string(), self.worlds[d].parent)));
                    self.eval(&expr, &env)
                }
                None => unreachable!("find_def returned a world without the binding"),
            },
            None => {
                let expr = self.metrics[name].clone();
                let env = self.world_env(w, None);
                self.eval(&expr, &env)
            }
        };
        let rec = Rc::new(self.recorders.pop().unwrap());
        self.in_progress.pop();
        self.depth -= 1;
        let v = result?;
        self.stats.binding_evaluations += 1;
        self.cache.insert(
            key,
            CacheEntry {
                value: v.clone(),
                rec: rec.clone(),
                def,
            },
        );
        self.after_slot(w, name, start, def, &v, &rec);
        Ok(v)
    }

    fn binding_kind(&self, def: Option<usize>, name: &str) -> &'static str {
        match def.and_then(|d| self.worlds[d].bindings.get(name)) {
            None => "metric",
            Some(Binding::Fixed(..)) => "intervention",
            Some(Binding::Def(e)) => {
                let mut ids = Vec::new();
                free_idents(e, &mut ids);
                // `normal(100, 10)` reads no definition: a builtin name is not one
                ids.retain(|n| crate::builtins::lookup(n).is_none() || self.find_def(def, n).is_some());
                if ids.is_empty() {
                    "input"
                } else {
                    "derived"
                }
            }
        }
    }

    fn after_slot(
        &mut self,
        w: usize,
        name: &str,
        start: Option<usize>,
        def: Option<usize>,
        v: &Value,
        rec: &Recorder,
    ) {
        if self.recorders.is_empty() {
            return;
        }
        let read = ReadRecord {
            world: self.worlds[w].name(),
            name: name.to_string(),
            value: v.repr(),
            defined_in: def.map(|d| self.worlds[d].name()).unwrap_or_else(|| "metric".into()),
            kind: self.binding_kind(def, name),
        };
        let top = self.recorders.last_mut().unwrap();
        top.merge(rec);
        top.add_dep(Dep {
            world: w,
            name: name.to_string(),
            start,
            def,
        });
        top.add_read(read);
    }

    /// Re-use an ancestor's cached result when every definition it depended
    /// on resolves identically from `w`. A function made in the ancestor
    /// reads names there when it is called, which its recorded dependencies
    /// do not show, so a value holding one is made again in `w`.
    fn try_inherit(&self, w: usize, name: &str, def: Option<usize>) -> Option<(Value, Rc<Recorder>)> {
        let wname = self.worlds[w].name();
        let mut p = self.worlds[w].parent;
        while let Some(pw) = p {
            if let Some(e) = self.cache.get(&(pw, name.to_string(), Some(pw))) {
                let valid = e.def == def
                    && e.rec.is_repeatable()
                    && !e.value.reads_a_world()
                    && e.rec
                        .deps
                        .iter()
                        .all(|d| d.world != pw || d.start != Some(pw) || self.find_def(Some(w), &d.name) == d.def)
                    && e.rec
                        .missed
                        .iter()
                        .all(|(mw, start, n)| *mw != pw || *start != Some(pw) || self.find_def(Some(w), n).is_none());
                if valid {
                    let pname = self.worlds[pw].name();
                    let mut rec = (*e.rec).clone();
                    for d in rec.deps.iter_mut() {
                        if d.world == pw {
                            d.world = w;
                            if d.start == Some(pw) {
                                d.start = Some(w);
                            }
                        }
                    }
                    for m in rec.missed.iter_mut() {
                        if m.0 == pw {
                            m.0 = w;
                            if m.1 == Some(pw) {
                                m.1 = Some(w);
                            }
                        }
                    }
                    for r in rec.reads.iter_mut() {
                        if r.world == pname {
                            r.world = wname.clone();
                        }
                    }
                    return Some((e.value.clone(), Rc::new(rec)));
                }
            }
            p = self.worlds[pw].parent;
        }
        None
    }

    /// Value of `name` as seen from world `w`, or `None` if it is not defined there.
    fn world_value(&mut self, w: usize, name: &str, span: Span) -> R<Option<Value>> {
        self.in_world(w, span, |me| {
            me.world_lookup(&WorldFrame { world: w, shadow: None }, name, span)
        })
    }

    /// Source text of the definition of `name` visible from `w`.
    fn def_text(&self, w: usize, name: &str) -> String {
        match self
            .find_def(Some(w), name)
            .and_then(|d| self.worlds[d].bindings.get(name))
        {
            Some(Binding::Def(e)) => expr_to_string(e),
            Some(Binding::Fixed(v, _)) => v.repr(),
            None => "(undefined)".into(),
        }
    }

    /// Every name that evaluating `target` could read through the definitions
    /// of `a` or `b`, or any mixture of them.
    fn reachable_names(&self, target: &Expr, a: usize, b: usize) -> BTreeSet<String> {
        let mut todo = Vec::new();
        free_idents(target, &mut todo);
        if let ExprKind::Ident(n) = &target.kind {
            if let Some(Value::Func(c)) = self.globals.vars.borrow().get(n).map(|v| v.plain().clone()) {
                todo.extend(c.def.params.iter().cloned());
            }
        }
        let mut seen = BTreeSet::new();
        while let Some(n) = todo.pop() {
            if !seen.insert(n.clone()) {
                continue;
            }
            for w in [a, b] {
                for link in self.definition_chain(w, &n) {
                    if let Binding::Def(e) = &link {
                        free_idents(e, &mut todo);
                    }
                }
            }
            if let Some(m) = self.metrics.get(&n) {
                free_idents(m, &mut todo);
            }
        }
        seen
    }

    /// The definitions that decide `name` in world `w`, first to last: its
    /// own, and the ones before it for as long as each reads its own name.
    fn definition_chain(&self, w: usize, name: &str) -> Vec<Binding> {
        let mut chain = Vec::new();
        let mut at = self.find_def(Some(w), name);
        let mut open = true;
        while let Some(d) = at {
            let b = self.worlds[d].bindings[name].clone();
            open = match &b {
                Binding::Def(e) => {
                    let mut ids = Vec::new();
                    free_idents(e, &mut ids);
                    ids.iter().any(|i| i == name)
                }
                Binding::Fixed(..) => false,
            };
            chain.push(b);
            if !open {
                break;
            }
            at = self.find_def(self.worlds[d].parent, name);
        }
        if open {
            if let Some(v) = self.globals.vars.borrow().get(name) {
                chain.push(Binding::Fixed(v.clone(), "the top-level value".into()));
            }
        }
        chain.reverse();
        chain
    }

    fn same_chain(&self, a: &[Binding], b: &[Binding]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| match (x, y) {
                (Binding::Def(x), Binding::Def(y)) => expr_to_string(x) == expr_to_string(y),
                (Binding::Fixed(x, _), Binding::Fixed(y, _)) => x.equals(y),
                _ => false,
            })
    }

    fn chain_names(&self, w: usize) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut cur = Some(w);
        while let Some(id) = cur {
            names.extend(self.worlds[id].bindings.keys().cloned());
            cur = self.worlds[id].parent;
        }
        names
    }

    /// Semantic identity: equal ids mean equal effective definitions, so
    /// (for one program) every deterministic evaluation gives equal results.
    pub fn semantic_id(&self, w: usize) -> u64 {
        let mut h = Fnv::new();
        // one walk up the chain finds the world that defines each name (the
        // nearest one); looking each name up from `w` again made an id cost
        // the chain's length squared
        let mut owners: BTreeMap<&str, usize> = BTreeMap::new();
        let mut cur = Some(w);
        while let Some(id) = cur {
            for n in self.worlds[id].bindings.keys() {
                owners.entry(n.as_str()).or_insert(id);
            }
            cur = self.worlds[id].parent;
        }
        for (n, d) in owners {
            h.str(n);
            self.binding_hash_at(d, n, &mut h);
        }
        let mut assumptions = BTreeSet::new();
        let mut allow = BTreeSet::new();
        let mut cur = Some(w);
        while let Some(id) = cur {
            for a in &self.worlds[id].assumptions {
                assumptions.insert(expr_to_string(a));
            }
            allow.extend(self.worlds[id].allow.iter().cloned());
            cur = self.worlds[id].parent;
        }
        allow.retain(|cap| self.allowed(w, cap));
        h.str("#assume");
        assumptions.iter().for_each(|a| h.str(a));
        h.str("#allow");
        allow.iter().for_each(|a| h.str(a));
        h.str("#asof");
        match self
            .find_def(Some(w), "@asof")
            .and_then(|d| self.worlds[d].asof.clone())
        {
            Some(v) => v.hash_into(&mut h),
            None => h.u64(0),
        }
        h.str("#seed");
        h.u64(
            self.find_def(Some(w), "@seed")
                .and_then(|d| self.worlds[d].seed)
                .map(|s| s as u64 ^ 1 << 63)
                .unwrap_or(0),
        );
        h.finish()
    }

    fn binding_hash(&self, start: Option<usize>, name: &str, h: &mut Fnv) {
        match self.find_def(start, name) {
            None => h.u64(0),
            Some(d) => self.binding_hash_at(d, name, h),
        }
    }

    /// The hash of `name` as world `d` (which binds it) defines it.
    fn binding_hash_at(&self, d: usize, name: &str, h: &mut Fnv) {
        match &self.worlds[d].bindings[name] {
            Binding::Def(e) => {
                h.u64(1);
                h.str(&expr_to_string(e));
                let mut ids = Vec::new();
                free_idents(e, &mut ids);
                if ids.iter().any(|i| i == name) {
                    self.binding_hash(self.worlds[d].parent, name, h);
                }
            }
            Binding::Fixed(v, _) => {
                h.u64(2);
                v.hash_into(h);
            }
        }
    }

    // ------------------------------------------------------- compare & explain

    fn target_label(target: &Expr) -> String {
        match &target.kind {
            ExprKind::Ident(n) => {
                let mut c = n.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().replace('_', " "),
                    None => String::new(),
                }
            }
            _ => expr_to_string(target),
        }
    }

    /// Evaluate a compare/attribution target in world `w`. A bare name that
    /// refers to a global function (and not to a world binding or metric) is
    /// applied to the world's bindings named like its parameters.
    fn eval_target(&mut self, target: &Expr, w: usize, span: Span) -> R<(Value, Rc<Recorder>)> {
        self.world_stack.push(w);
        if let Err(e) = self.ensure_assumptions(w, span) {
            self.world_stack.pop();
            return Err(e);
        }
        self.recorders.push(Recorder::default());
        let r = self.eval_target_inner(target, w);
        let mut rec = self.recorders.pop().unwrap();
        self.world_stack.pop();
        if let Some(cs) = self.world_checks.get(&w) {
            for c in cs {
                if !rec.checks.contains(c) {
                    rec.checks.push(c.clone());
                }
            }
        }
        let v = r?;
        Ok((v, Rc::new(rec)))
    }

    fn eval_target_inner(&mut self, target: &Expr, w: usize) -> R<Value> {
        if let ExprKind::Ident(n) = &target.kind {
            if self.find_def(Some(w), n).is_none() && !self.metrics.contains_key(n) {
                let g = self.globals.vars.borrow().get(n).cloned();
                if let Some(Value::Func(c)) = g.as_ref().map(|v| v.plain().clone()) {
                    let mut args = Vec::with_capacity(c.def.params.len());
                    for p in &c.def.params {
                        match self.world_lookup(&WorldFrame { world: w, shadow: None }, p, target.span)? {
                            Some(v) => args.push(v),
                            None => {
                                return fail_hint(
                                    "E0311",
                                    format!(
                                        "world `{}` has no binding `{p}` for parameter `{p}` of `{n}`",
                                        self.worlds[w].name()
                                    ),
                                    "a function compared across worlds takes its arguments from world bindings with the same names",
                                    target.span,
                                )
                            }
                        }
                    }
                    return self.call_memo(&c, args, target.span);
                }
            }
        }
        let env = self.world_env(w, None);
        self.eval(target, &env)
    }

    fn call_memo(&mut self, c: &Rc<Closure>, args: Vec<Value>, span: Span) -> R<Value> {
        self.stats.target_calls += 1;
        let mut h = Fnv::new();
        args.iter().for_each(|a| a.hash_into(&mut h));
        let key = (c.id, h.finish(), self.epoch);
        if let Some((cargs, v, rec)) = self.fn_cache.get(&key) {
            if cargs.len() == args.len() && cargs.iter().zip(&args).all(|(a, b)| a.equals(b)) {
                let (v, rec) = (v.clone(), rec.clone());
                self.stats.target_cache_hits += 1;
                if let Some(top) = self.recorders.last_mut() {
                    top.merge(&rec);
                }
                return Ok(v);
            }
        }
        self.recorders.push(Recorder::default());
        let r = self.call_closure(c, args.clone(), span);
        let rec = Rc::new(self.recorders.pop().unwrap());
        let v = r?;
        if rec.is_repeatable() {
            self.fn_cache.insert(key, (args, v.clone(), rec.clone()));
        }
        if let Some(top) = self.recorders.last_mut() {
            top.merge(&rec);
        }
        Ok(v)
    }

    fn eval_worlds(&mut self, exprs: &[Expr], env: &Env) -> R<Vec<usize>> {
        let mut ws = Vec::new();
        for e in exprs {
            let v = self.eval(e, env)?;
            ws.push(self.expect_world(&v, e.span)?);
        }
        Ok(ws)
    }

    fn compare(&mut self, target: &Expr, world_exprs: &[Expr], span: Span, env: &Env) -> R<()> {
        let ws = self.eval_worlds(world_exprs, env)?;
        if ws.is_empty() {
            return fail("E0325", "`compare` needs at least one world", span);
        }
        let label = Self::target_label(target);
        let mut rows = Vec::new();
        for &w in &ws {
            let (v, rec) = self.eval_target(target, w, span)?;
            rows.push((w, v, rec));
        }
        let mut text = String::new();
        let mut world_json = Vec::new();
        let mut change_json = Vec::new();
        let (base_w, base_v, base_rec) = (rows[0].0, rows[0].1.clone(), rows[0].2.clone());
        for (i, (w, v, rec)) in rows.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&format!(
                "World: {}\n{label}: {}\n",
                self.worlds[*w].name(),
                v.display()
            ));
            world_json.push(Json::obj(vec![
                ("world", Json::str(self.worlds[*w].name())),
                ("semantic_id", Json::str(format!("{:016x}", self.semantic_id(*w)))),
                ("value", value_json(v)),
                ("recorded", rec.recorded_json()),
            ]));
            if i == 0 {
                continue;
            }
            let heading = if rows.len() > 2 {
                format!("Change from {}", self.worlds[base_w].name())
            } else {
                "Change".to_string()
            };
            let change = describe_change(&base_v, v);
            text.push_str(&format!("\n{heading}: {change}\n"));

            // Inputs this result read, in either world, whose values differ.
            let mut names: Vec<String> = Vec::new();
            for d in base_rec.deps.iter().chain(rec.deps.iter()) {
                let is_target = matches!(&target.kind, ExprKind::Ident(t) if *t == d.name);
                if (d.world == base_w || d.world == *w)
                    && !d.name.starts_with('@')
                    && !is_target
                    && !names.contains(&d.name)
                {
                    names.push(d.name.clone());
                }
            }
            let mut changed = Vec::new();
            let mut changed_json = Vec::new();
            for n in &names {
                // A name only one of the worlds defines has its top-level
                // value, if any, in the other.
                let top = self.globals.vars.borrow().get(n).cloned();
                let a = self.world_value(base_w, n, span)?.or_else(|| top.clone());
                let b = self.world_value(*w, n, span)?.or(top);
                let differs = match (&a, &b) {
                    (Some(x), Some(y)) => !x.same_input(y),
                    (None, None) => false,
                    _ => true,
                };
                if differs {
                    let kind = self.binding_kind(self.find_def(Some(*w), n), n);
                    let show = |v: &Option<Value>| v.as_ref().map(|x| x.repr()).unwrap_or_else(|| "(undefined)".into());
                    let mut suffix = String::from(if kind == "derived" { " (derived)" } else { "" });
                    if show(&a) == show(&b) {
                        suffix.push_str(" (they differ beyond the digits shown)");
                    }
                    changed.push(format!("    {n}: {} -> {}{suffix}", show(&a), show(&b)));
                    changed_json.push(Json::obj(vec![
                        ("name", Json::str(n)),
                        ("from", Json::str(show(&a))),
                        ("to", Json::str(show(&b))),
                        ("kind", Json::str(kind)),
                    ]));
                }
            }
            // The compared name's own definition may be what differs.
            let own = match &target.kind {
                ExprKind::Ident(t) if self.find_def(Some(base_w), t) != self.find_def(Some(*w), t) => {
                    let (a, b) = (self.def_text(base_w, t), self.def_text(*w, t));
                    (a != b).then(|| (t.clone(), a, b))
                }
                _ => None,
            };
            if let Some((n, a, b)) = &own {
                text.push_str(&format!("\nChanged definition:\n    {n}: {a} -> {b}\n"));
            }
            if changed.is_empty() {
                if own.is_none() {
                    text.push_str("\nNo input used by this result changed.\n");
                }
            } else {
                let title = if changed.len() == 1 {
                    "Changed input"
                } else {
                    "Changed inputs"
                };
                text.push_str(&format!("\n{title}:\n{}\n", changed.join("\n")));
            }
            // Definitions that differ but were not read by this result.
            let mut all = self.chain_names(base_w);
            all.extend(self.chain_names(*w));
            let mut unused = Vec::new();
            let mut unused_json = Vec::new();
            for n in all {
                if names.contains(&n)
                    || own.as_ref().is_some_and(|o| o.0 == n)
                    || self.find_def(Some(base_w), &n) == self.find_def(Some(*w), &n)
                {
                    continue;
                }
                let (a, b) = (self.def_text(base_w, &n), self.def_text(*w, &n));
                if a == b {
                    continue;
                }
                unused.push(format!("    {n}: {a} -> {b}"));
                unused_json.push(Json::obj(vec![
                    ("name", Json::str(&n)),
                    ("from", Json::str(a)),
                    ("to", Json::str(b)),
                ]));
            }
            if !unused.is_empty() {
                text.push_str(&format!(
                    "\nChanged but not used by this result:\n{}\n",
                    unused.join("\n")
                ));
            }
            let mut fields = vec![
                ("from_world", Json::str(self.worlds[base_w].name())),
                ("to_world", Json::str(self.worlds[*w].name())),
                ("change", Json::str(&change)),
            ];
            if let Some((n, a, b)) = &own {
                fields.push((
                    "changed_definition",
                    Json::obj(vec![
                        ("name", Json::str(n)),
                        ("from", Json::str(a)),
                        ("to", Json::str(b)),
                    ]),
                ));
            }
            fields.push(("changed_inputs", Json::Arr(changed_json)));
            fields.push(("changed_but_unused", Json::Arr(unused_json)));
            change_json.push(Json::obj(fields));
        }
        self.emit_block(&text)?;
        self.log(Json::obj(vec![
            ("kind", Json::str("compare")),
            ("target", Json::str(expr_to_string(target))),
            ("line", Json::Int(span.line as i64)),
            ("worlds", Json::Arr(world_json)),
            (
                "inferred",
                Json::obj(vec![
                    (
                        "note",
                        Json::str("derived by comparing the recorded evaluations; not observed directly"),
                    ),
                    ("changes", Json::Arr(change_json)),
                ]),
            ),
        ]));
        Ok(())
    }

    fn explain(&mut self, e: &Expr, env: &Env) -> R<()> {
        let v = self.eval(e, env)?;
        let label = expr_to_string(e);
        match &v {
            Value::Tracked(t) => {
                let mut s = String::new();
                t.evidence.render(&label, 0, &mut s);
                self.emit(&s)?;
                let j = Json::obj(vec![
                    ("kind", Json::str("explain")),
                    ("target", Json::str(&label)),
                    ("evidence", t.evidence.to_json()),
                ]);
                self.log(j);
            }
            Value::World(h) => {
                let s = self.describe_world(h.id);
                self.emit(&s)?;
            }
            other => {
                let s = format!(
                    "{label} = {}\n  no evidence recorded: wrap the computation in `track` to record its sources and dependencies\n",
                    other.repr()
                );
                self.emit(&s)?;
            }
        }
        Ok(())
    }

    pub fn describe_world(&self, id: usize) -> String {
        let w = &self.worlds[id];
        let mut s = format!(
            "world {} ({}, line {}, semantic id {:016x})\n",
            w.name(),
            w.origin,
            w.line,
            self.semantic_id(id)
        );
        let mut lineage = vec![w.name()];
        let mut cur = w.parent;
        while let Some(p) = cur {
            lineage.push(self.worlds[p].name());
            cur = self.worlds[p].parent;
        }
        s.push_str(&format!("  lineage: {}\n", lineage.join(" <- ")));
        for (n, b) in &w.bindings {
            match b {
                Binding::Def(e) => s.push_str(&format!("  defines {n} = {}\n", expr_to_string(e))),
                Binding::Fixed(_, note) => s.push_str(&format!("  {note}\n")),
            }
        }
        let inherited: Vec<String> = self
            .chain_names(id)
            .into_iter()
            .filter(|n| !w.bindings.contains_key(n))
            .collect();
        if !inherited.is_empty() {
            s.push_str(&format!("  inherits: {}\n", inherited.join(", ")));
        }
        for a in &w.assumptions {
            s.push_str(&format!("  assume {}\n", expr_to_string(a)));
        }
        if !w.allow.is_empty() {
            s.push_str(&format!(
                "  allow {}\n",
                w.allow.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if !w.withheld.is_empty() {
            s.push_str(&format!(
                "  does not allow {} (not granted by both merged worlds)\n",
                w.withheld.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        if let Some(a) = &w.asof {
            s.push_str(&format!("  asof {}\n", a.repr()));
        }
        if let Some(seed) = w.seed {
            s.push_str(&format!("  seed {seed}\n"));
        }
        s
    }

    #[allow(clippy::too_many_arguments)]
    fn explain_change(
        &mut self,
        target: &Expr,
        from: &Expr,
        to: &Expr,
        attribute: Option<&[String]>,
        span: Span,
        env: &Env,
    ) -> R<()> {
        let fv = self.eval(from, env)?;
        let a = self.expect_world(&fv, from.span)?;
        let tv = self.eval(to, env)?;
        let b = self.expect_world(&tv, to.span)?;

        // Factors: names whose definition differs between the two worlds.
        let mut names = self.chain_names(a);
        names.extend(self.chain_names(b));
        let mut factors: Vec<String> = Vec::new();
        let mut taken: Vec<Vec<Binding>> = Vec::new();
        let reachable = self.reachable_names(target, a, b);
        // Names only one of the worlds has. Nothing the other world defines
        // can read them, so their effect belongs to the definitions that do.
        let mut one_sided: Vec<(String, bool)> = Vec::new();
        let mut added: Vec<(String, Vec<Binding>)> = Vec::new();
        for n in names {
            if self.find_def(Some(a), &n) == self.find_def(Some(b), &n) {
                continue;
            }
            let outside = self.globals.vars.borrow().contains_key(&n) || self.metrics.contains_key(&n);
            let (in_a, in_b) = (
                self.find_def(Some(a), &n).is_some(),
                self.find_def(Some(b), &n).is_some(),
            );
            if !in_b {
                if outside {
                    // In the other world the name has its top-level meaning.
                    let top = self.globals.vars.borrow().get(&n).cloned();
                    let meaning = match top {
                        Some(v) => Binding::Fixed(v, "the top-level value".into()),
                        None => Binding::Def(self.metrics[&n].clone()),
                    };
                    factors.push(n);
                    taken.push(vec![meaning]);
                    continue;
                }
                one_sided.push((n, false));
                continue;
            }
            let chain = self.definition_chain(b, &n);
            // Nothing the target can read reaches this name, so it is worth 0.
            // It is not evaluated: it may write a file, or fail.
            if in_a && !reachable.contains(&n) {
                if !self.same_chain(&self.definition_chain(a, &n), &chain) {
                    factors.push(n);
                    taken.push(chain);
                }
                continue;
            }
            if in_a && self.same_chain(&self.definition_chain(a, &n), &chain) {
                continue;
            }
            // A result that depends on more than definitions (a random draw,
            // the world's time) is taken as the value it had.
            self.recorders.push(Recorder::default());
            let vb = self.world_value(b, &n, span);
            let rec = self.recorders.pop().unwrap();
            let vb = vb?.expect("defined in this world");
            let pinned = !rec.is_repeatable() || rec.deps.iter().any(|d| d.name.starts_with('@'));
            let constant = |me: &Self, w: usize| me.binding_kind(me.find_def(Some(w), &n), &n) != "derived";
            if in_a && (pinned || (constant(self, a) && constant(self, b))) {
                let va = self.world_value(a, &n, span)?;
                if va.is_some_and(|x| x.equals(&vb)) {
                    continue;
                }
            }
            let chain = if pinned {
                let note = format!("attribution: value of {n} from `{}`", self.worlds[b].name());
                vec![Binding::Fixed(vb, note)]
            } else {
                chain
            };
            if !in_a && !outside {
                one_sided.push((n.clone(), true));
                added.push((n, chain));
                continue;
            }
            factors.push(n);
            taken.push(chain);
        }

        // Players: groups or single factors; unclaimed factors become "other".
        let mut players: Vec<(String, Vec<usize>)> = Vec::new();
        let mut empty_players = Vec::new();
        match attribute {
            None => {
                for (i, f) in factors.iter().enumerate() {
                    players.push((f.clone(), vec![i]));
                }
            }
            Some(list) => {
                let mut claimed = vec![false; factors.len()];
                for item in list {
                    let members: Vec<String> = match self.groups.get(item) {
                        Some(m) => m.clone(),
                        None => {
                            if self.chain_names(a).contains(item) || self.chain_names(b).contains(item) {
                                vec![item.clone()]
                            } else {
                                let groups: Vec<&str> = self.groups.keys().map(|s| s.as_str()).collect();
                                return fail_hint(
                                    "E0503",
                                    format!("`{item}` is neither a bundle nor a binding of these worlds"),
                                    format!(
                                        "declare it with `bundle {item} = [name, ...]`; known bundles: {}",
                                        if groups.is_empty() {
                                            "none".to_string()
                                        } else {
                                            groups.join(", ")
                                        }
                                    ),
                                    span,
                                );
                            }
                        }
                    };
                    let idx: Vec<usize> = factors
                        .iter()
                        .enumerate()
                        .filter(|(i, f)| !claimed[*i] && members.contains(f))
                        .map(|(i, _)| i)
                        .collect();
                    idx.iter().for_each(|i| claimed[*i] = true);
                    if idx.is_empty() {
                        empty_players.push(item.clone());
                    } else {
                        players.push((item.clone(), idx));
                    }
                }
                let rest: Vec<usize> = (0..factors.len()).filter(|i| !claimed[*i]).collect();
                if !rest.is_empty() {
                    players.push(("other".into(), rest));
                }
            }
        }
        if players.len() > 63 {
            return fail(
                "E0504",
                "too many changed definitions to attribute (limit 63); group them",
                span,
            );
        }

        let label = expr_to_string(target);
        let numeric = |v: &Value, wname: &str, sp: Span| -> R<f64> {
            numeric::summary(v).ok_or_else(|| {
                err(
                    "E0501",
                    format!(
                        "change attribution needs a number, but `{label}` in `{wname}` is a {}",
                        v.type_name()
                    ),
                    sp,
                )
            })
        };
        let (va, _) = self.eval_target(target, a, span)?;
        let (vb, rec_b) = self.eval_target(target, b, span)?;
        // Debug builds check that all changes together give `b` itself.
        let check_full = cfg!(debug_assertions) && rec_b.is_repeatable();
        let before = numeric(&va, &self.worlds[a].name(), span)?;
        let after = numeric(&vb, &self.worlds[b].name(), span)?;
        let n = players.len();
        let full: u64 = if n == 0 { 0 } else { (1u64 << n) - 1 };

        let result = attribution::attribute(n, |mask| -> R<f64> {
            if mask == 0 {
                return Ok(before);
            }
            if mask == full && !check_full {
                return Ok(after);
            }
            let mut picked = Vec::new();
            for (pi, (pname, _)) in players.iter().enumerate() {
                if mask & (1 << pi) != 0 {
                    picked.push(pname.clone());
                }
            }
            let hname = format!("{}+[{}]", self.worlds[a].name(), picked.join(","));
            let mut chains: Vec<(&String, &Vec<Binding>)> = added.iter().map(|(n, c)| (n, c)).collect();
            for (pi, (_, idx)) in players.iter().enumerate() {
                if mask & (1 << pi) != 0 {
                    chains.extend(idx.iter().map(|&fi| (&factors[fi], &taken[fi])));
                }
            }
            // One world per link, so that a definition reading its own name
            // finds the parent's value it had in `b`.
            let mut h = a;
            for link in 0..chains.iter().map(|c| c.1.len()).max().unwrap_or(0) {
                h = self.new_world(hname.clone(), Some(h), "hybrid", span.line);
                for (n, chain) in &chains {
                    if let Some(d) = chain.get(link) {
                        self.worlds[h].bindings.insert((*n).clone(), d.clone());
                    }
                }
            }
            let (v, _) = self.eval_target(target, h, span).map_err(|e| match e {
                Unwind::Err(d) if d.code == "E0310" => Unwind::Err(
                    Diagnostic::error(
                        "E0502",
                        format!(
                            "cannot attribute one definition at a time: with only `{}` taken from `{}`, there is a {}",
                            picked.join("`, `"),
                            self.worlds[b].name(),
                            d.message
                        ),
                        Some(span),
                    )
                    .with_hint(
                        "name the definitions that belong together: `bundle together = [x, y]`, then `explain ... by together`",
                    ),
                ),
                other => other,
            })?;
            let hn = self.worlds[h].name();
            let x = numeric(&v, &hn, span)?;
            if mask == full {
                debug_assert!(
                    x == after || x.is_nan() || (x - after).abs() <= 1e-9 * after.abs(),
                    "all changes together give {x}, not {after}"
                );
                return Ok(after);
            }
            Ok(x)
        })?;

        let (aname, bname) = (self.worlds[a].name(), self.worlds[b].name());
        let scale = before.abs().max(after.abs());
        let mut text = format!(
            "Change in {label} from {aname} to {bname}: {} -> {} ({})\n",
            fmt_scaled(before, scale),
            fmt_scaled(after, scale),
            fmt_signed_scaled(after - before, scale)
        );
        let method_text = match &result.method {
            Method::Exact { evaluations } => format!(
                "exact Shapley attribution over {n} factor{} ({evaluations} world evaluations)",
                if n == 1 { "" } else { "s" }
            ),
            Method::Sampled { permutations, seed, evaluations, .. } => format!(
                "APPROXIMATE Shapley attribution: {permutations} sampled permutations, seed {seed:#x}, {evaluations} world evaluations"
            ),
        };
        text.push_str(&format!("Method: {method_text}\n"));
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|x, y| {
            result.shapley[*y]
                .abs()
                .partial_cmp(&result.shapley[*x].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut players_json = Vec::new();
        for i in order {
            let se = match &result.method {
                Method::Sampled { std_err, .. } => format!(" ± {}", fmt_scaled(std_err[i], scale)),
                _ => String::new(),
            };
            let members: Vec<&str> = players[i].1.iter().map(|f| factors[*f].as_str()).collect();
            let member_note = if players[i].1.len() > 1 || members[0] != players[i].0 {
                format!(" [{}]", members.join(", "))
            } else {
                String::new()
            };
            text.push_str(&format!(
                "    {}{member_note}: {}{se} (alone: {})\n",
                players[i].0,
                fmt_signed_scaled(result.shapley[i], scale),
                fmt_signed_scaled(result.alone[i], scale)
            ));
            players_json.push(Json::obj(vec![
                ("player", Json::str(&players[i].0)),
                ("members", Json::Arr(members.iter().map(|m| Json::str(*m)).collect())),
                ("shapley", Json::Num(result.shapley[i])),
                ("alone", Json::Num(result.alone[i])),
            ]));
        }
        for p in &empty_players {
            let members = self.groups.get(p).cloned().unwrap_or_else(|| vec![p.clone()]);
            if !one_sided.iter().any(|(n, _)| members.contains(n)) {
                text.push_str(&format!("    {p}: +0 (no definition in this group changed)\n"));
            }
        }
        for (new, w) in [(true, &bname), (false, &aname)] {
            let ns: Vec<&str> = one_sided.iter().filter(|o| o.1 == new).map(|o| o.0.as_str()).collect();
            if !ns.is_empty() {
                text.push_str(&format!(
                    "    only in {w}, counted with the definitions that read {}: {}\n",
                    if ns.len() == 1 { "it" } else { "them" },
                    ns.join(", ")
                ));
            }
        }
        if n == 0 && one_sided.is_empty() {
            text.push_str("    (no definitions differ between these worlds)\n");
        }
        text.push_str(&format!(
            "Interaction (total minus one-at-a-time effects): {}\n",
            fmt_signed_scaled(result.interaction(), scale)
        ));
        text.push_str(
            "Note: this attributes a computed change to changed definitions in the program.\n      It is not an estimate of real-world causal effects.\n",
        );
        self.emit_block(&text)?;
        let method_json = match &result.method {
            Method::Exact { evaluations } => Json::obj(vec![
                ("type", Json::str("exact_shapley")),
                ("evaluations", Json::Int(*evaluations as i64)),
            ]),
            Method::Sampled {
                permutations,
                seed,
                evaluations,
                std_err,
            } => Json::obj(vec![
                ("type", Json::str("sampled_shapley")),
                ("permutations", Json::Int(*permutations as i64)),
                ("seed", Json::Int(*seed as i64)),
                ("evaluations", Json::Int(*evaluations as i64)),
                ("std_err", Json::Arr(std_err.iter().map(|x| Json::Num(*x)).collect())),
            ]),
        };
        self.log(Json::obj(vec![
            ("kind", Json::str("explain_change")),
            ("target", Json::str(&label)),
            ("from_world", Json::str(aname)),
            ("to_world", Json::str(bname)),
            ("before", Json::Num(before)),
            ("after", Json::Num(after)),
            ("method", method_json),
            ("players", Json::Arr(players_json)),
            ("interaction", Json::Num(result.interaction())),
            (
                "only_in_one_world",
                Json::Arr(one_sided.iter().map(|o| Json::str(&o.0)).collect()),
            ),
            ("causal_claim", Json::Bool(false)),
        ]));
        Ok(())
    }

    /// Top-level names that a result read through world `w`, which does not
    /// define them. They are inputs of the result like the world's own; a
    /// child world that defines one changes it for that world only.
    fn top_level_reads(&self, rec: &Recorder, w: usize) -> Vec<String> {
        let vars = self.globals.vars.borrow();
        let mut names: Vec<String> = Vec::new();
        for (mw, _, n) in &rec.missed {
            if *mw == w && vars.contains_key(n) && self.find_def(Some(w), n).is_none() && !names.contains(n) {
                names.push(n.clone());
            }
        }
        names
    }

    /// What the definition of `name` in `w` reads: `(own, others)`, whether it
    /// builds on its own earlier value, and whether it, or a definition it
    /// builds on that way, reads any other name.
    fn reads_itself_or_others(&self, w: usize, name: &str) -> (bool, bool) {
        let (mut own, mut others) = (false, false);
        for link in self.definition_chain(w, name) {
            if let Binding::Def(e) = &link {
                let mut ids = Vec::new();
                free_idents(e, &mut ids);
                for n in ids {
                    if n == name {
                        own = true;
                    } else if crate::builtins::lookup(&n).is_none() || self.find_def(Some(w), &n).is_some() {
                        others = true;
                    }
                }
            }
        }
        (own, others)
    }

    /// `name` as world `w` sees it: its own value, or the top-level one.
    fn seen_value(&mut self, w: usize, name: &str, span: Span) -> R<Option<Value>> {
        let own = self.world_value(w, name, span)?;
        Ok(own.or_else(|| self.globals.vars.borrow().get(name).cloned()))
    }

    /// One-at-a-time sensitivity: move each input the target reads by ±δ in
    /// a hypothetical child of `world` and report the target's range.
    fn sensitivity(&mut self, target: &Expr, world: &Expr, by: Option<&Expr>, span: Span, env: &Env) -> R<()> {
        let wv = self.eval(world, env)?;
        let w = self.expect_world(&wv, world.span)?;
        let delta = match by {
            None => 0.1,
            Some(e) => match self.eval(e, env)?.as_f64() {
                Some(d) if d > 0.0 && d < 1.0 => d,
                _ => {
                    return fail_hint(
                        "E0505",
                        "`sensitivity ... by` needs a fraction between 0 and 1",
                        "write it as a percentage, e.g. `by 10%`",
                        e.span,
                    )
                }
            },
        };
        let label = Self::target_label(target);
        let wname = self.worlds[w].name();
        let (v0, rec) = self.eval_target(target, w, span)?;
        let base = numeric::summary(&v0).ok_or_else(|| {
            err(
                "E0501",
                format!(
                    "sensitivity needs a number, but `{label}` in `{wname}` is a {}",
                    v0.type_name()
                ),
                span,
            )
        })?;
        let mut inputs: Vec<String> = Vec::new();
        // definitions that change their own earlier value and read more
        let mut built_on: Vec<String> = Vec::new();
        for d in rec.deps.iter() {
            let is_target = matches!(&target.kind, ExprKind::Ident(t) if *t == d.name);
            if d.name.starts_with('@') || is_target || inputs.contains(&d.name) {
                continue;
            }
            if d.world != w || self.find_def(Some(w), &d.name).is_none() {
                continue;
            }
            match self.reads_itself_or_others(w, &d.name) {
                (_, false) => inputs.push(d.name.clone()),
                (true, true) if !built_on.contains(&d.name) => built_on.push(d.name.clone()),
                _ => {}
            }
        }
        for n in self.top_level_reads(&rec, w) {
            if !inputs.contains(&n) {
                inputs.push(n);
            }
        }
        let mut rows: Vec<(String, f64, f64)> = Vec::new();
        // a percentage of 0 is 0, so these were not really tried
        let mut unmoved: Vec<String> = Vec::new();
        for n in &inputs {
            let v = match self.seen_value(w, n, span)? {
                Some(v) if numeric::summary(&v).is_some() => v,
                _ => continue,
            };
            let mut ends = [0.0; 2];
            for (k, f) in [1.0 - delta, 1.0 + delta].iter().enumerate() {
                let moved = binop(BinOp::Mul, &v, &Value::Float(*f), span)?;
                let pct = fmt_signed(numeric::sig((f - 1.0) * 100.0, 6));
                let h = self.new_world(format!("{wname}~{n}{pct}%"), Some(w), "hybrid", span.line);
                let note = format!("sensitivity: {n} moved {pct}%");
                self.worlds[h].bindings.insert(n.clone(), Binding::Fixed(moved, note));
                let (r, _) = self.eval_target(target, h, span)?;
                ends[k] = numeric::summary(&r).unwrap_or(f64::NAN);
            }
            if numeric::summary(&v) == Some(0.0) {
                unmoved.push(n.clone());
            }
            rows.push((n.clone(), ends[0], ends[1]));
        }
        rows.sort_by(|x, y| {
            (y.2 - y.1)
                .abs()
                .partial_cmp(&(x.2 - x.1).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| x.0.cmp(&y.0))
        });
        let pct = fmt_float(numeric::sig(delta * 100.0, 6));
        let scale = rows.iter().fold(base.abs(), |m, r| m.max(r.1.abs()).max(r.2.abs()));
        let mut text = format!(
            "Sensitivity of {label} in {wname} (each input moved -{pct}% and +{pct}%, one at a time)\nBase: {}\n",
            fmt_scaled(numeric::sig(base, 6), scale)
        );
        let width = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
        let mut rows_json = Vec::new();
        for (n, lo, hi) in &rows {
            text.push_str(&format!(
                "    {n:<width$}  {} .. {}   swing {}{}\n",
                fmt_scaled(numeric::sig(*lo, 6), scale),
                fmt_scaled(numeric::sig(*hi, 6), scale),
                fmt_scaled(numeric::sig((hi - lo).abs(), 6), scale),
                if unmoved.contains(n) {
                    "  (not tried: it is 0, and a percentage of 0 is 0)"
                } else {
                    ""
                }
            ));
            rows_json.push(Json::obj(vec![
                ("input", Json::str(n)),
                ("low", Json::Num(*lo)),
                ("high", Json::Num(*hi)),
            ]));
        }
        if rows.is_empty() {
            text.push_str("    (no numeric input found; values read inside functions are not listed)\n");
        }
        if !built_on.is_empty() {
            text.push_str(&format!(
                "Not moved: the earlier value that {} built on: {}\n",
                if built_on.len() == 1 {
                    "this definition is"
                } else {
                    "these definitions are"
                },
                built_on.join(", ")
            ));
        }
        text.push_str("Note: one input at a time; interactions between inputs are not shown.\n");
        self.emit_block(&text)?;
        self.log(Json::obj(vec![
            ("kind", Json::str("sensitivity")),
            ("target", Json::str(expr_to_string(target))),
            ("world", Json::str(&wname)),
            ("delta", Json::Num(delta)),
            ("base", Json::Num(base)),
            ("inputs", Json::Arr(rows_json)),
        ]));
        Ok(())
    }

    /// `sensitivity t in w by variance`: the share of the variance of an
    /// uncertain result that each uncertain input explains on its own
    /// (first-order Sobol indices), estimated from the samples already drawn.
    fn variance_sensitivity(&mut self, target: &Expr, world: &Expr, span: Span, env: &Env) -> R<()> {
        let wv = self.eval(world, env)?;
        let w = self.expect_world(&wv, world.span)?;
        let label = Self::target_label(target);
        let wname = self.worlds[w].name();
        let (v0, rec) = self.eval_target(target, w, span)?;
        let ys = match numeric::split(&v0).0.plain() {
            Value::Dist(d) if !d.boolean => d.xs.clone(),
            other => {
                return fail_hint(
                    "E0506",
                    format!(
                        "`by variance` needs an uncertain result, but `{label}` in `{wname}` is a {}",
                        other.type_name()
                    ),
                    "make an input uncertain, e.g. `demand = 20_000 +- 3_000`, or move inputs with `by 10%`",
                    span,
                )
            }
        };
        let total = numeric::variance(&ys);
        if total <= 0.0 {
            return fail("E0506", format!("`{label}` in `{wname}` has no spread to split"), span);
        }
        // the uncertain definitions this result reads
        let mut cands: Vec<String> = Vec::new();
        let read: Vec<String> = rec.deps.iter().map(|d| d.name.clone()).collect();
        for n in read.into_iter().chain(self.top_level_reads(&rec, w)) {
            let is_target = matches!(&target.kind, ExprKind::Ident(t) if *t == n);
            if n.starts_with('@') || is_target || cands.contains(&n) {
                continue;
            }
            if let Some(v) = self.seen_value(w, &n, span)? {
                if matches!(numeric::split(&v).0.plain(), Value::Dist(x) if !x.boolean && x.xs.len() == ys.len()) {
                    cands.push(n);
                }
            }
        }
        // the sources among them: drawn directly, or made by `correlate`
        // (which then stands in for the input it reorders)
        let mut sources: Vec<String> = Vec::new();
        let mut replaced: Vec<String> = Vec::new();
        for c in &cands {
            let def = self.find_def(Some(w), c);
            let expr = match def.and_then(|d| self.worlds[d].bindings.get(c)) {
                Some(Binding::Def(e)) => e.clone(),
                _ => {
                    sources.push(c.clone());
                    continue;
                }
            };
            if let ExprKind::Call(f, args) = &expr.kind {
                if matches!(&f.kind, ExprKind::Ident(n) if n == "correlate")
                    && self.find_def(def, "correlate").is_none()
                {
                    if let Some(ExprKind::Ident(y)) = args.get(1).map(|a| &a.kind) {
                        replaced.push(y.clone());
                    }
                    sources.push(c.clone());
                    continue;
                }
            }
            let mut ids = Vec::new();
            free_idents(&expr, &mut ids);
            if !ids.iter().any(|n| n != c && cands.contains(n)) {
                sources.push(c.clone());
            }
        }
        sources.retain(|s| !replaced.contains(s));
        let mut rows: Vec<(String, f64)> = Vec::new();
        for n in &sources {
            if let Some(v) = self.seen_value(w, n, span)? {
                if let Value::Dist(d) = numeric::split(&v).0.plain() {
                    rows.push((n.clone(), numeric::first_order_index(&d.xs, &ys)));
                }
            }
        }
        rows.sort_by(|x, y| {
            y.1.partial_cmp(&x.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| x.0.cmp(&y.0))
        });
        let together: f64 = rows.iter().map(|r| r.1).sum();
        let pct = |x: f64| format!("{}%", (x * 100.0).round() as i64);
        let (_, unit) = numeric::split(&v0);
        let sd = numeric::with_unit(Value::Float(numeric::sig(total.sqrt(), 4)), unit);
        let mut text = format!(
            "Variance sensitivity of {label} in {wname} (the share of its variance each uncertain input explains on its own)\nSpread: sd {}\n",
            sd.repr()
        );
        let width = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
        let mut rows_json = Vec::new();
        for (n, s) in &rows {
            text.push_str(&format!("    {n:<width$}  {:>4}\n", pct(*s)));
            rows_json.push(Json::obj(vec![("input", Json::str(n)), ("first_order", Json::Num(*s))]));
        }
        if rows.is_empty() {
            text.push_str("    (no uncertain input found; values read inside functions are not listed)\n");
        } else if together > 1.02 {
            text.push_str(&format!(
                "Together: {}, more than all of it, because correlated inputs share credit.\n",
                pct(together)
            ));
        } else if together > 0.98 {
            text.push_str(&format!(
                "Together: {}, so the inputs act almost independently.\n",
                pct(together.min(1.0))
            ));
        } else {
            let rest = (1.0 - together).max(0.0);
            text.push_str(&format!(
                "Together: {}; the other {} is inputs acting together, values not listed (read inside a function, or by a definition under its own name), or estimation error.\n",
                pct(together),
                pct(rest)
            ));
        }
        text.push_str(&format!(
            "Note: first-order indices estimated from the {} samples; small shares are within estimation noise.\n",
            ys.len()
        ));
        self.emit_block(&text)?;
        self.log(Json::obj(vec![
            ("kind", Json::str("sensitivity")),
            ("method", Json::str("variance")),
            ("target", Json::str(expr_to_string(target))),
            ("world", Json::str(&wname)),
            ("variance", Json::Num(total)),
            ("inputs", Json::Arr(rows_json)),
        ]));
        Ok(())
    }

    /// `from rows where … group by … select … order by … limit …`
    fn query(&mut self, q: &Query, env: &Env, span: Span) -> R<Value> {
        let src = self.eval(&q.source, env)?;
        let rows: Vec<Value> = match src.plain() {
            Value::List(xs) => xs.to_vec(),
            other => {
                return fail(
                    "E0360",
                    format!("`from` needs a list of records, found a {}", other.type_name()),
                    q.source.span,
                )
            }
        };
        let bind = |row: &Value, parent: &Env| -> Env {
            let sc = Scope::child(parent);
            if let Value::Record(fs) = row.plain() {
                let mut vars = sc.vars.borrow_mut();
                for (k, v) in fs.iter() {
                    vars.insert(k.clone(), v.clone());
                }
            }
            sc.vars.borrow_mut().insert("row".into(), row.clone());
            sc
        };
        let mut kept: Vec<(Value, Env)> = Vec::new();
        for r in rows {
            let e = bind(&r, env);
            if let Some(f) = &q.filter {
                if !self.cond(f, &e)? {
                    continue;
                }
            }
            kept.push((r, e));
        }
        let field_of = |r: &Value, k: &str| -> Option<Value> {
            match r.plain() {
                Value::Record(fs) => fs.get(k).cloned(),
                _ => None,
            }
        };
        let mut outs: Vec<(Value, Env)> = Vec::new();
        if q.group_by.is_empty() {
            for (r, e) in kept {
                let out = if q.select.is_empty() {
                    r.clone()
                } else {
                    let mut rec = BTreeMap::new();
                    for (n, x) in &q.select {
                        rec.insert(n.clone(), self.eval(x, &e)?);
                    }
                    Value::Record(Rc::new(rec))
                };
                outs.push((out.clone(), bind(&out, &e)));
            }
        } else {
            let mut groups: Vec<(Vec<Value>, Vec<Value>)> = Vec::new();
            for (r, _) in &kept {
                let mut key = Vec::new();
                for k in &q.group_by {
                    match field_of(r, k) {
                        Some(v) => key.push(v),
                        None => return fail("E0361", format!("`group by {k}`: a row has no field `{k}`"), span),
                    }
                }
                match groups
                    .iter_mut()
                    .find(|(gk, _)| gk.iter().zip(key.iter()).all(|(a, b)| a.equals(b)))
                {
                    Some((_, rs)) => rs.push(r.clone()),
                    None => groups.push((key, vec![r.clone()])),
                }
            }
            for (key, rs) in groups {
                let sc = Scope::child(env);
                {
                    let mut cols: BTreeMap<String, Vec<Value>> = BTreeMap::new();
                    for r in &rs {
                        if let Value::Record(fs) = r.plain() {
                            for k in fs.keys() {
                                cols.entry(k.clone()).or_default();
                            }
                        }
                    }
                    for (k, col) in cols.iter_mut() {
                        for r in &rs {
                            col.push(field_of(r, k).unwrap_or(Value::None));
                        }
                    }
                    let mut vars = sc.vars.borrow_mut();
                    for (k, col) in cols {
                        vars.insert(k, Value::list(col));
                    }
                    for (k, v) in q.group_by.iter().zip(key.iter()) {
                        vars.insert(k.clone(), v.clone());
                    }
                    vars.insert("rows".into(), Value::list(rs.clone()));
                }
                let mut rec = BTreeMap::new();
                for (n, x) in &q.select {
                    rec.insert(n.clone(), self.eval(x, &sc)?);
                }
                let out = Value::Record(Rc::new(rec));
                outs.push((out.clone(), bind(&out, &sc)));
            }
        }
        if !q.order_by.is_empty() {
            let mut keyed: Vec<(Vec<Value>, Value)> = Vec::with_capacity(outs.len());
            for (out, e) in &outs {
                let mut ks = Vec::new();
                for (x, _) in &q.order_by {
                    ks.push(self.eval(x, e)?);
                }
                keyed.push((ks, out.clone()));
            }
            let mut failure: Option<Unwind> = None;
            keyed.sort_by(|a, b| {
                for (i, (_, desc)) in q.order_by.iter().enumerate() {
                    let o = match builtins::order(&a.0[i], &b.0[i], span) {
                        Ok(o) => o,
                        Err(e) => {
                            failure.get_or_insert(e);
                            std::cmp::Ordering::Equal
                        }
                    };
                    let o = if *desc { o.reverse() } else { o };
                    if o != std::cmp::Ordering::Equal {
                        return o;
                    }
                }
                std::cmp::Ordering::Equal
            });
            if let Some(e) = failure {
                return Err(e);
            }
            outs = keyed.into_iter().map(|(_, v)| (v, env.clone())).collect();
        }
        if let Some(l) = &q.limit {
            match self.eval(l, env)?.plain() {
                Value::Int(n) if *n >= 0 => outs.truncate(*n as usize),
                other => {
                    return fail(
                        "E0362",
                        format!("`limit` needs a whole number of at least 0, found {}", other.repr()),
                        l.span,
                    )
                }
            }
        }
        Ok(Value::list(outs.into_iter().map(|(v, _)| v).collect()))
    }

    /// `merge(a, b)`: a new child of `a` that also carries the definitions
    /// `b` changed since the worlds' common ancestor. A name changed
    /// differently on both sides is a conflict.
    pub(crate) fn merge_worlds(&mut self, a: usize, b: usize, span: Span) -> R<Value> {
        let chain = |me: &Self, w: usize| {
            let mut v = vec![w];
            let mut cur = me.worlds[w].parent;
            while let Some(x) = cur {
                v.push(x);
                cur = me.worlds[x].parent;
            }
            v
        };
        let (ca, cb) = (chain(self, a), chain(self, b));
        let common = ca.iter().find(|x| cb.contains(x)).copied();
        let own = |me: &Self, c: &[usize]| {
            let mut m: BTreeMap<String, Binding> = BTreeMap::new();
            let mut assumptions = Vec::new();
            for &w in c.iter().take_while(|w| Some(**w) != common) {
                for (n, bnd) in &me.worlds[w].bindings {
                    m.entry(n.clone()).or_insert_with(|| bnd.clone());
                }
                assumptions.extend(me.worlds[w].assumptions.iter().cloned());
            }
            (m, assumptions)
        };
        let (own_a, _) = own(self, &ca);
        let (own_b, assume_b) = own(self, &cb);
        for n in own_b.keys() {
            if own_a.contains_key(n) {
                let (ta, tb) = (self.def_text(a, n), self.def_text(b, n));
                if ta != tb {
                    return fail_hint(
                        "E0350",
                        format!(
                            "cannot merge: both `{}` and `{}` change `{n}` ({ta} vs {tb})",
                            self.worlds[a].name(),
                            self.worlds[b].name()
                        ),
                        "decide which change wins: derive one world from the other (`world c from a:` ...), then override the name there",
                        span,
                    );
                }
            }
        }
        self.fork_counter += 1;
        let id = self.new_world(format!("fork#{}", self.fork_counter), Some(a), "fork", span.line);
        for (n, bnd) in own_b {
            self.worlds[id].bindings.insert(n, bnd);
        }
        self.worlds[id].assumptions.extend(assume_b);
        // `a` must not lend its permissions to the definitions of `b`
        for cap in crate::builtins::CAPABILITIES {
            if self.allowed(a, cap) && !self.allowed(b, cap) {
                self.worlds[id].withheld.insert(cap.to_string());
            }
        }
        Ok(Value::World(self.worlds[id].handle.clone()))
    }

    fn check(&mut self, kind: &'static str, e: &Expr, env: &Env) -> R<()> {
        let v = self.eval(e, env)?;
        let ok = match v.plain() {
            Value::Bool(b) => *b,
            other => {
                return fail(
                    "E0402",
                    format!("`{kind}` needs a true/false condition, found a {}", other.type_name()),
                    e.span,
                )
            }
        };
        let text = expr_to_string(e);
        let record = CheckRecord {
            kind,
            expr: text.clone(),
            world: self.current_world_name(),
            status: if ok {
                CheckStatus::RuntimeValidated
            } else {
                CheckStatus::Violated
            },
        };
        self.log(Json::obj(vec![
            ("kind", Json::str("check")),
            ("check", record.to_json()),
        ]));
        if let Some(top) = self.recorders.last_mut() {
            top.checks.push(record);
        }
        if ok {
            return Ok(());
        }
        let mut ids = Vec::new();
        free_idents(e, &mut ids);
        let mut values = Vec::new();
        for id in ids {
            if let Ok(v) = self.lookup(&id, env, e.span) {
                if !matches!(v.plain(), Value::Func(_) | Value::Builtin(_)) {
                    let s = format!("{id} = {}", v.repr());
                    if !values.contains(&s) {
                        values.push(s);
                    }
                }
            }
        }
        let (code, msg) = match kind {
            "assume" => ("E0401", format!("assumption `{text}` does not hold")),
            "verify" => ("E0403", format!("verification failed: `{text}` is false")),
            _ => ("E0404", format!("requirement not met: `{text}` is false")),
        };
        let d = Diagnostic::error(code, msg, Some(e.span));
        Err(Unwind::Err(if values.is_empty() {
            d
        } else {
            let near = match &e.kind {
                ExprKind::Binary(BinOp::Eq, x, y) => match (self.eval(x, env), self.eval(y, env)) {
                    (Ok(x), Ok(y)) => x.repr() == y.repr(),
                    _ => false,
                },
                _ => false,
            };
            d.with_hint(format!(
                "with {}{}",
                values.join(", "),
                if near {
                    "; the two sides differ beyond the digits shown, so compare them with a tolerance, e.g. `abs(x - y) < 1e-9`"
                } else {
                    ""
                }
            ))
        }))
    }

    // ------------------------------------------------------------ tool support

    /// Declared and forked worlds (not internal attribution worlds).
    pub fn world_ids(&self) -> Vec<usize> {
        (0..self.worlds.len())
            .filter(|i| self.worlds[*i].origin != "hybrid")
            .collect()
    }

    pub fn world_name(&self, id: usize) -> String {
        self.worlds[id].name()
    }

    pub fn world_parent(&self, id: usize) -> Option<usize> {
        self.worlds[id].parent
    }

    /// The worlds as JSON for `mundivar world list --json`: name, parent,
    /// semantic id, how the world was made, its line, and the names it
    /// defines itself (inherited names are not repeated).
    pub fn worlds_json(&self) -> Json {
        let rows = self
            .world_ids()
            .into_iter()
            .map(|id| {
                let w = &self.worlds[id];
                let defs: Vec<Json> = w
                    .bindings
                    .iter()
                    .map(|(n, b)| {
                        let kind = match b {
                            Binding::Def(_) => "definition",
                            Binding::Fixed(..) => "do",
                        };
                        Json::obj(vec![("name", Json::str(n.clone())), ("kind", Json::str(kind))])
                    })
                    .collect();
                Json::obj(vec![
                    ("name", Json::str(w.name())),
                    (
                        "parent",
                        w.parent.map(|p| Json::str(self.worlds[p].name())).unwrap_or(Json::Null),
                    ),
                    ("semantic_id", Json::str(format!("{:016x}", self.semantic_id(id)))),
                    ("origin", Json::str(w.origin)),
                    ("line", Json::Int(w.line as i64)),
                    ("definitions", Json::Arr(defs)),
                ])
            })
            .collect();
        Json::obj(vec![("worlds", Json::Arr(rows))])
    }

    pub fn find_world(&self, name: &str) -> Option<usize> {
        self.world_by_name(name)
    }

    /// Definitions that differ between two worlds, with evaluated values
    /// where evaluation succeeds.
    pub fn world_diff(&mut self, a: usize, b: usize) -> String {
        let mut names = self.chain_names(a);
        names.extend(self.chain_names(b));
        let mut out = format!(
            "Definitions that differ between {} and {}:\n",
            self.worlds[a].name(),
            self.worlds[b].name()
        );
        let mut any = false;
        let span = Span::default();
        for n in names {
            if self.find_def(Some(a), &n) == self.find_def(Some(b), &n) {
                continue;
            }
            let (da, db) = (self.def_text(a, &n), self.def_text(b, &n));
            let show = |r: R<Option<Value>>| match r {
                Ok(Some(v)) => v.repr(),
                Ok(None) => "(undefined)".into(),
                Err(Unwind::Err(d)) => format!("(error {})", d.code),
                Err(_) => "(error)".into(),
            };
            let va = show(self.world_value(a, &n, span));
            let vb = show(self.world_value(b, &n, span));
            if da == db && va == vb {
                continue;
            }
            any = true;
            out.push_str(&format!("    {n}: {da} -> {db}"));
            if va != da || vb != db {
                out.push_str(&format!("   (values {va} -> {vb})"));
            }
            out.push('\n');
        }
        if !any {
            out.push_str("    (none: the worlds have the same effective definitions)\n");
        }
        out
    }
}

// ---------------------------------------------------------------- operators

fn describe_change(a: &Value, b: &Value) -> String {
    if let Some(t) = numeric::describe_change(a, b) {
        return t;
    }
    match (a.plain(), b.plain()) {
        (Value::Int(x), Value::Int(y)) => match y.checked_sub(*x) {
            Some(d) if d >= 0 => format!("+{d}"),
            Some(d) => d.to_string(),
            None => fmt_signed(*y as f64 - *x as f64),
        },
        _ if a.is_numeric() && b.is_numeric() => {
            let (x, y) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            fmt_signed_scaled(y - x, x.abs().max(y.abs()))
        }
        _ if a.equals(b) => "unchanged".into(),
        _ => format!("{} -> {}", a.repr(), b.repr()),
    }
}

pub fn value_json(v: &Value) -> Json {
    match v.plain() {
        Value::None => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::Int(*i),
        Value::Float(f) => Json::Num(*f),
        Value::Str(s) => Json::str(&**s),
        Value::List(xs) => Json::Arr(xs.iter().map(value_json).collect()),
        Value::Record(fs) => Json::Obj(fs.iter().map(|(k, v)| (k.clone(), value_json(v))).collect()),
        Value::Quantity(q) => Json::obj(vec![
            ("value", value_json(&q.v)),
            ("unit", Json::str(mundivar_syntax::ast::unit_text(&q.unit))),
        ]),
        Value::Dist(d) => {
            let mut f = vec![
                (
                    "kind",
                    Json::str(if d.boolean { "probability" } else { "distribution" }),
                ),
                ("samples", Json::Int(d.xs.len() as i64)),
                ("mean", Json::Num(numeric::mean(&d.xs))),
            ];
            if !d.boolean {
                f.push(("sd", Json::Num(numeric::sd(&d.xs))));
                f.push(("p05", Json::Num(numeric::quantile(&d.xs, 0.05))));
                f.push(("p95", Json::Num(numeric::quantile(&d.xs, 0.95))));
            }
            Json::obj(f)
        }
        other => Json::str(other.repr()),
    }
}

fn floor_div_i(x: i64, y: i64) -> Option<i64> {
    let q = x.checked_div(y)?;
    if x % y != 0 && ((x < 0) != (y < 0)) {
        q.checked_sub(1)
    } else {
        Some(q)
    }
}

fn mod_i(x: i64, y: i64) -> Option<i64> {
    let r = x.checked_rem(y)?;
    if r != 0 && ((r < 0) != (y < 0)) {
        Some(r + y)
    } else {
        Some(r)
    }
}

/// Multiply a magnitude by a unit's scale factor, keeping whole numbers whole
/// where the factor is whole and the result fits.
fn scale(v: &Value, factor: f64, span: Span) -> R<Value> {
    if let (Value::Int(i), true) = (v, factor.fract() == 0.0 && factor.abs() < 9.0e15) {
        if let Some(r) = i.checked_mul(factor as i64) {
            return Ok(Value::Int(r));
        }
    }
    binop(BinOp::Mul, v, &Value::Float(factor), span)
}

pub(crate) fn binop(op: BinOp, a: &Value, b: &Value, span: Span) -> R<Value> {
    use Value::*;
    let (pa, pb) = (a.plain(), b.plain());
    if numeric::is_ext(pa) || numeric::is_ext(pb) {
        return numeric::binop(op, pa, pb, span);
    }
    let overflow = || err("E0201", "integer overflow", span);
    let type_err = |verb: &str| {
        err(
            "E0205",
            format!("cannot {verb} a {} and a {}", pa.type_name(), pb.type_name()),
            span,
        )
    };
    let both_num = a.is_numeric() && b.is_numeric();
    let (fa, fb) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
    Ok(match op {
        BinOp::Add => match (pa, pb) {
            (Int(x), Int(y)) => Int(x.checked_add(*y).ok_or_else(overflow)?),
            (Str(x), Str(y)) => Value::str(&format!("{x}{y}")),
            (List(x), List(y)) => Value::list(x.iter().chain(y.iter()).cloned().collect()),
            _ if both_num => Float(fa + fb),
            _ => return Err(type_err("add")),
        },
        BinOp::Sub => match (pa, pb) {
            (Int(x), Int(y)) => Int(x.checked_sub(*y).ok_or_else(overflow)?),
            _ if both_num => Float(fa - fb),
            _ => return Err(type_err("subtract")),
        },
        BinOp::Mul => match (pa, pb) {
            (Int(x), Int(y)) => Int(x.checked_mul(*y).ok_or_else(overflow)?),
            _ if both_num => Float(fa * fb),
            _ => return Err(type_err("multiply")),
        },
        BinOp::Div => {
            if !both_num {
                return Err(type_err("divide"));
            }
            if fb == 0.0 {
                return fail("E0202", "division by zero", span);
            }
            Float(fa / fb)
        }
        BinOp::FloorDiv | BinOp::Rem => {
            if !both_num {
                return Err(type_err("divide"));
            }
            if fb == 0.0 {
                return fail("E0202", "division by zero", span);
            }
            match (pa, pb, op) {
                (Int(x), Int(y), BinOp::FloorDiv) => Int(floor_div_i(*x, *y).ok_or_else(overflow)?),
                (Int(x), Int(y), _) => Int(mod_i(*x, *y).ok_or_else(overflow)?),
                (_, _, BinOp::FloorDiv) => Float((fa / fb).floor()),
                _ => Float(fa - fb * (fa / fb).floor()),
            }
        }
        BinOp::Pow => match (pa, pb) {
            (Int(x), Int(y)) if *y >= 0 => Int(u32::try_from(*y)
                .ok()
                .and_then(|y| x.checked_pow(y))
                .ok_or_else(overflow)?),
            _ if both_num => {
                if fa == 0.0 && fb < 0.0 {
                    return fail("E0202", "division by zero (0 to a negative power)", span);
                }
                let r = fa.powf(fb);
                if r.is_nan() {
                    return fail(
                        "E0209",
                        "this power has no real value (a negative base with a fractional exponent)",
                        span,
                    );
                }
                Float(r)
            }
            _ => return Err(type_err("raise")),
        },
        BinOp::Eq => Bool(a.equals(b)),
        BinOp::Ne => Bool(!a.equals(b)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let ord = match (pa, pb) {
                (Str(x), Str(y)) => x.cmp(y),
                _ if both_num => match fa.partial_cmp(&fb) {
                    Some(o) => o,
                    Option::None => return fail("E0206", "cannot order NaN", span),
                },
                _ => {
                    return fail(
                        "E0206",
                        format!("cannot compare a {} with a {}", pa.type_name(), pb.type_name()),
                        span,
                    )
                }
            };
            use std::cmp::Ordering::*;
            Bool(match op {
                BinOp::Lt => ord == Less,
                BinOp::Le => ord != Greater,
                BinOp::Gt => ord == Greater,
                _ => ord != Less,
            })
        }
    })
}

fn index(v: &Value, i: &Value, span: Span) -> R<Value> {
    match (v.plain(), i.plain()) {
        (Value::List(xs), Value::Int(k)) => {
            if *k < 0 || *k as usize >= xs.len() {
                return fail(
                    "E0324",
                    format!("index {k} is out of range for a list of length {}", xs.len()),
                    span,
                );
            }
            Ok(xs[*k as usize].clone())
        }
        (Value::Record(fs), Value::Str(k)) => match fs.get(&**k) {
            Some(v) => Ok(v.clone()),
            None => fail("E0322", format!("record has no field `{k}`"), span),
        },
        (Value::Str(s), Value::Int(k)) => match s.chars().nth((*k).max(0) as usize) {
            Some(c) if *k >= 0 => Ok(Value::str(&c.to_string())),
            _ => fail("E0324", format!("index {k} is out of range for this string"), span),
        },
        (a, b) => fail(
            "E0324",
            format!("cannot index a {} with a {}", a.type_name(), b.type_name()),
            span,
        ),
    }
}

/// Closest candidate by edit distance, for "did you mean" hints.
fn closest(name: &str, candidates: &[String]) -> Option<String> {
    let dist = |a: &str, b: &str| -> usize {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i; b.len() + 1];
            for j in 1..=b.len() {
                let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
                cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            }
            prev = cur;
        }
        prev[b.len()]
    };
    candidates
        .iter()
        .map(|c| (dist(name, c), c))
        .filter(|(d, _)| *d <= 2 && *d < name.len())
        .min_by_key(|(d, c)| (*d, (*c).clone()))
        .map(|(_, c)| c.clone())
}

fn is_number(v: &Value) -> bool {
    v.is_numeric() || matches!(v.plain(), Value::Dist(_))
}

/// Does `v` have exactly the base unit `want`?
fn fits(v: &Value, want: &Unit) -> bool {
    let (mag, have) = numeric::split(v);
    is_number(&mag) && have == *want
}

/// E0217 for a value that does not have its declared unit.
fn unit_mismatch<T>(v: &Value, what: &str, declared: &Unit, shown: &str, span: Span) -> R<T> {
    let (mag, have) = numeric::split(v);
    let found = if !is_number(&mag) {
        format!("a {}", v.type_name())
    } else if have.is_empty() {
        "a plain number".to_string()
    } else {
        format!("`{}`", unit_text(&have))
    };
    let hint = if declared.iter().any(|(n, _)| numeric::is_unit_var(n)) {
        "a unit variable such as `'u` stands for one unit in a call, the same everywhere it appears"
    } else {
        "a declared unit accepts any unit of the same dimension (`km` accepts `m`), and only numbers"
    };
    fail_hint(
        "E0217",
        format!("{what} is {found}, declared `{}`{shown}", unit_text(declared)),
        hint,
        span,
    )
}
