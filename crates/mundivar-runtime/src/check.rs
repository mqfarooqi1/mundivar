//! Static checks run by `mundivar check` without executing the program.
//!
//! These are deliberately conservative: a name is reported only when it is
//! never defined *anywhere* in the program (not as a variable, parameter,
//! function, world, world binding, metric, group, loop variable or builtin).
//! Scoping mistakes that this whole-program view cannot see are still caught
//! at run time (E0301). Unknown parent worlds and duplicate worlds are errors.

use crate::builtins;
use crate::numeric;
use mundivar_syntax::ast::{
    unit_text, BinOp, Block, Expr, ExprKind, FnDef, Program, Stmt, StmtKind, StrPart, UnOp, Unit, WorldItem,
};
use mundivar_syntax::{Diagnostic, Span};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
struct Names {
    /// also visit the clauses of queries
    clauses: bool,
    defined: HashSet<String>,
    uses: Vec<(String, mundivar_syntax::Span)>,
    /// how many enclosing constructs evaluate the current expression inside a
    /// world (a world's items, a metric, `e at w`, a compared target)
    in_world: usize,
    /// names defined outside every world, so visible everywhere
    outside: HashSet<String>,
    /// uses that cannot see a world's names
    uses_outside: Vec<(String, mundivar_syntax::Span)>,
    /// expressions the program evaluates inside a named world:
    /// `e at w`, `w.m`, and the targets of `compare`, `explain … from … to`
    /// and `sensitivity` (the world name may turn out not to be a world)
    reads: Vec<(Expr, String)>,
}

impl Names {
    fn define(&mut self, name: &str) {
        self.defined.insert(name.to_string());
        self.outside.insert(name.to_string());
    }

    /// Visit an expression that is evaluated inside a world.
    fn world_expr(&mut self, e: &Expr) {
        self.in_world += 1;
        self.expr(e);
        self.in_world -= 1;
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Ident(n) => {
                self.uses.push((n.clone(), e.span));
                if self.in_world == 0 {
                    self.uses_outside.push((n.clone(), e.span));
                }
            }
            ExprKind::List(xs) => xs.iter().for_each(|x| self.expr(x)),
            ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| self.expr(x)),
            ExprKind::Field(a, n) => {
                if let ExprKind::Ident(w) = &a.kind {
                    let read = Expr {
                        kind: ExprKind::Ident(n.clone()),
                        span: e.span,
                    };
                    self.reads.push((read, w.clone()));
                }
                self.expr(a);
            }
            ExprKind::Unary(_, a) | ExprKind::Track(a) | ExprKind::Quantity(a, _) | ExprKind::As(a, _) => self.expr(a),
            ExprKind::Interp(parts) => {
                for p in parts {
                    if let StrPart::Expr(x) = p {
                        self.expr(x);
                    }
                }
            }
            ExprKind::Cond(c, a, b) => {
                self.expr(c);
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Uncertain(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            // Names inside the clauses are mostly row fields, unknown until run
            // time; only the source is checked.
            ExprKind::Query(q) => {
                self.expr(&q.source);
                if self.clauses {
                    q.filter.iter().for_each(|x| self.expr(x));
                    q.select.iter().for_each(|(_, x)| self.expr(x));
                    q.order_by.iter().for_each(|(x, _)| self.expr(x));
                    q.limit.iter().for_each(|x| self.expr(x));
                }
            }
            ExprKind::Binary(_, a, b) | ExprKind::And(a, b) | ExprKind::Or(a, b) | ExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call(f, args) => {
                self.expr(f);
                args.iter().for_each(|x| self.expr(x));
            }
            ExprKind::EvalIn { expr, world } => {
                if let ExprKind::Ident(w) = &world.kind {
                    self.reads.push(((**expr).clone(), w.clone()));
                }
                self.world_expr(expr);
                self.expr(world);
            }
            ExprKind::Fork { base, items } => {
                self.expr(base);
                self.items(items);
            }
            ExprKind::Lambda(f) => self.func(f),
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => {}
        }
    }

    fn items(&mut self, items: &[WorldItem]) {
        self.in_world += 1;
        for it in items {
            match it {
                WorldItem::Bind { name, expr, .. } | WorldItem::Intervene { name, expr, .. } => {
                    self.defined.insert(name.clone());
                    self.expr(expr);
                }
                WorldItem::Assume(e) | WorldItem::Asof(e) | WorldItem::Seed(e) => self.expr(e),
                WorldItem::Allow(..) => {}
            }
        }
        self.in_world -= 1;
    }

    fn func(&mut self, f: &FnDef) {
        if let Some(n) = &f.name {
            self.define(n);
        }
        f.params.iter().for_each(|p| self.define(p));
        self.block(&f.body);
    }

    fn block(&mut self, b: &Block) {
        b.stmts.iter().for_each(|s| self.stmt(s));
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Expr(e)
            | StmtKind::Explain(e)
            | StmtKind::Assume(e)
            | StmtKind::Verify(e)
            | StmtKind::Show(e)
            | StmtKind::UnitDef { value: e, .. } => self.expr(e),
            StmtKind::Publish { world, path } => {
                self.expr(world);
                self.expr(path);
            }
            StmtKind::ShowIn { value, .. } => self.expr(value),
            StmtKind::Assign { name, value } => {
                self.define(name);
                self.expr(value);
            }
            StmtKind::Fn(f) => self.func(f),
            StmtKind::Return(e) => e.iter().for_each(|e| self.expr(e)),
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                els.iter().for_each(|b| self.block(b));
            }
            StmtKind::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::For { var, iter, body } => {
                self.define(var);
                self.expr(iter);
                self.block(body);
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::World { name, items, .. } => {
                self.define(name);
                self.items(items);
            }
            StmtKind::Metric { name, expr } => {
                self.define(name);
                self.world_expr(expr);
            }
            StmtKind::Group { name, .. } => {
                self.define(name);
            }
            StmtKind::Compare { target, worlds } => {
                for w in worlds {
                    if let ExprKind::Ident(w) = &w.kind {
                        self.reads.push((target.clone(), w.clone()));
                    }
                }
                self.world_expr(target);
                worlds.iter().for_each(|w| self.expr(w));
            }
            StmtKind::ExplainChange { target, from, to, .. } => {
                for w in [from, to] {
                    if let ExprKind::Ident(w) = &w.kind {
                        self.reads.push((target.clone(), w.clone()));
                    }
                }
                self.world_expr(target);
                self.expr(from);
                self.expr(to);
            }
            StmtKind::Require(es) => es.iter().for_each(|e| self.expr(e)),
            StmtKind::Sensitivity { target, world, by, .. } => {
                if let ExprKind::Ident(w) = &world.kind {
                    self.reads.push((target.clone(), w.clone()));
                }
                self.world_expr(target);
                self.expr(world);
                by.iter().for_each(|b| self.expr(b));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Static units
//
// An abstract interpretation of world definitions over a two-point domain:
// a value is a number with a known unit (an empty unit is a plain number), or
// `Other` (not a number, or not known without running the program). A warning
// is issued only when both operands have known units that the runtime would
// reject, so every finding is an error the program would hit if that line ran
// in that world. Anything uncertain is `Other` and silently accepted.
// ---------------------------------------------------------------------------

/// Is a number one value or a distribution?
#[derive(Clone, Copy, PartialEq, Debug)]
enum D {
    Point,
    Dist,
    /// not known
    Any,
}

impl D {
    /// Of arithmetic on two numbers: a distribution on either side makes one.
    fn with(self, other: D) -> D {
        match (self, other) {
            (D::Dist, _) | (_, D::Dist) => D::Dist,
            (D::Point, D::Point) => D::Point,
            _ => D::Any,
        }
    }

    /// Of a comparison of such numbers.
    fn truth(self) -> U {
        match self {
            D::Point => U::Bool,
            D::Dist => U::Chance,
            D::Any => U::Other,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum U {
    /// a number with this unit
    Num(Unit, D),
    /// A list whose elements all have this unit (`Other` when unknown or mixed).
    List(Box<U>),
    /// a string, for certain
    Str,
    /// plain true or false
    Bool,
    /// An uncertain comparison such as `normal(5, 1) > 4`: true in some samples.
    /// It fails as a condition even when it is true in all of them.
    Chance,
    /// a record with exactly these fields
    Rec(Vec<(String, U)>),
    Other,
}

impl U {
    /// The runtime type this abstract value certainly has, if any.
    fn kind(&self) -> Option<&'static str> {
        match self {
            U::Num(_, _) => Some("number"),
            U::List(_) => Some("list"),
            U::Str => Some("string"),
            U::Bool => Some("bool"),
            U::Rec(_) => Some("record"),
            U::Chance | U::Other => None,
        }
    }

    fn spread(&self) -> D {
        match self {
            U::Num(_, d) => *d,
            U::Chance => D::Dist,
            U::Bool | U::Str | U::List(_) | U::Rec(_) => D::Point,
            U::Other => D::Any,
        }
    }
}

struct WorldInfo {
    parent: Option<String>,
    /// name -> (expression, is an intervention `do x = e`)
    defs: HashMap<String, (Rc<Expr>, bool)>,
    /// capabilities granted by `allow` in this world itself
    allow: HashSet<String>,
    seed: bool,
    asof: bool,
}

#[derive(Clone, Default)]
struct Ctx {
    /// the world names are looked up in
    world: Option<String>,
    /// The world a top-level function was called from. Its body does not see
    /// that world's names (a function reads names where it was written), but
    /// warnings about the body say which call they come from.
    called_in: Option<String>,
    /// While evaluating a definition of `name` from world `D`, a reference
    /// to `name` itself reads the definition in `D`'s parent.
    shadow: Option<(String, Option<String>)>,
    locals: HashMap<String, U>,
}

impl Ctx {
    fn in_world(w: Option<String>) -> Ctx {
        Ctx {
            world: w,
            ..Ctx::default()
        }
    }

    /// The context a function written at top level runs in when called here.
    fn top_level_call(&self) -> Ctx {
        Ctx {
            called_in: self.called_in.clone().or_else(|| self.world.clone()),
            ..Ctx::default()
        }
    }

    /// The same place with other locals.
    fn with_locals(&self, locals: HashMap<String, U>) -> Ctx {
        Ctx {
            world: self.world.clone(),
            called_in: self.called_in.clone(),
            shadow: self.shadow.clone(),
            locals,
        }
    }
}

fn norm(u: &Unit, scale: i32) -> Unit {
    let mut out: Unit = Vec::new();
    for (n, e) in u {
        match out.iter_mut().find(|(m, _)| m == n) {
            Some(slot) => slot.1 += e * scale,
            None => out.push((n.clone(), e * scale)),
        }
    }
    out.retain(|(_, e)| *e != 0);
    out.sort();
    out
}

fn combine(a: &Unit, b: &Unit, sign: i32) -> Unit {
    let mut all = a.clone();
    all.extend(b.iter().map(|(n, e)| (n.clone(), e * sign)));
    norm(&all, 1)
}

/// What a builtin's argument must be, for the builtins that refuse some kind
/// of value whatever the other arguments are.
#[derive(Clone, Copy, PartialEq)]
enum Needs {
    /// a number without a unit
    Plain,
    /// a number, with or without a unit
    Number,
    List,
    /// a number or distribution, with or without a unit
    Summand,
    /// a list, string or record
    Sized,
    /// a list or a distribution
    ListOrDist,
    /// a distribution that is not a comparison
    Uncertain,
    Dist,
    Str,
    Record,
    Bool,
}

impl Needs {
    fn text(self) -> &'static str {
        match self {
            Needs::Plain => "a plain number",
            Needs::Number => "a number that is not a distribution",
            Needs::List => "a list",
            Needs::Summand => "a number",
            Needs::Sized => "a list, string or record",
            Needs::ListOrDist => "a list or a distribution",
            Needs::Uncertain => "an uncertain number",
            Needs::Dist => "a distribution",
            Needs::Str => "a string",
            Needs::Record => "a record",
            Needs::Bool => "a comparison or true/false",
        }
    }

    /// Is a value like this certainly refused?
    fn refuses(self, u: &U) -> bool {
        match u {
            U::Other => false,
            U::Num(unit, d) => match self {
                Needs::Plain => !unit.is_empty() || *d == D::Dist,
                Needs::Number => *d == D::Dist,
                Needs::Summand => false,
                Needs::ListOrDist | Needs::Dist | Needs::Uncertain => *d == D::Point,
                _ => true,
            },
            U::Chance => !matches!(self, Needs::Bool | Needs::ListOrDist | Needs::Dist | Needs::Summand),
            U::Str => !matches!(self, Needs::Str | Needs::Sized),
            U::Bool => self != Needs::Bool,
            U::Rec(_) => !matches!(self, Needs::Record | Needs::Sized),
            U::List(_) => !matches!(self, Needs::List | Needs::Sized | Needs::ListOrDist),
        }
    }
}

/// What argument `i` of builtin `n`, called with `given` arguments, must be
/// (E0207 otherwise). The test `builtin_needs_match_the_interpreter` runs
/// every entry.
fn builtin_needs(n: &str, i: usize, given: usize) -> Option<Needs> {
    Some(match (n, i) {
        ("abs" | "sqrt" | "floor" | "ceil" | "round" | "seed", 0) | ("range", _) => Needs::Plain,
        ("quantile", 1) | ("correlate", 2) => Needs::Plain,
        ("normal" | "uniform" | "triangular" | "lognormal", _) => Needs::Number,
        ("corr", _) | ("correlate", 0 | 1) => Needs::Uncertain,
        ("sum" | "sort" | "reverse" | "map" | "filter" | "reduce" | "push" | "join", 0) => Needs::List,
        ("sum", 1) => Needs::Summand,
        ("min" | "max", 0) if given == 1 => Needs::List,
        ("len" | "contains", 0) => Needs::Sized,
        ("mean" | "sd" | "quantile", 0) => Needs::ListOrDist,
        ("samples", 0) => Needs::Dist,
        ("join", 1) => Needs::Str,
        ("keys" | "values", 0) => Needs::Record,
        ("prob", 0) => Needs::Bool,
        _ => return None,
    })
}

/// The type error a binary operator certainly raises on these operands:
/// arithmetic needs numbers (`+` also joins two strings or two lists), and
/// ordering needs two numbers or two strings.
fn operand_clash(op: BinOp, a: &U, b: &U) -> Option<(&'static str, String, &'static str)> {
    // a list or record beside a value of unknown kind: only `+` can join two
    // lists, and nothing else accepts either
    if let (U::Other, known) | (known, U::Other) = (a, b) {
        let refused = match known {
            U::Rec(_) => true,
            U::List(_) => op != BinOp::Add,
            U::Str => !op.is_comparison() && op != BinOp::Add,
            _ => false,
        };
        if refused && !matches!(op, BinOp::Eq | BinOp::Ne) {
            let msg = format!("`{}` does not work on {}", op.text(), type_name(known));
            return Some(if op.is_comparison() {
                (
                    "W0206",
                    msg,
                    "only two numbers or two strings can be ordered; this fails when it runs",
                )
            } else {
                (
                    "W0205",
                    msg,
                    "only numbers support this operator; this fails when it runs",
                )
            });
        }
    }
    let (x, y) = (a.kind()?, b.kind()?);
    // true and false count as 1 and 0 next to a distribution, and a number may
    // be one; a quantity has a unit that a bool lacks, which `*` and `/` allow
    if let (U::Bool, U::Num(u, _)) | (U::Num(u, _), U::Bool) = (a, b) {
        if u.is_empty() || matches!(op, BinOp::Mul | BinOp::Div | BinOp::Pow) {
            return None;
        }
    }
    let verb = match op {
        BinOp::Eq | BinOp::Ne => return None,
        BinOp::Add if x == y && matches!(x, "number" | "string" | "list") => return None,
        BinOp::Add => "add",
        BinOp::Sub => "subtract",
        BinOp::Mul => "multiply",
        BinOp::Div | BinOp::FloorDiv | BinOp::Rem => "divide",
        BinOp::Pow => "raise",
        _ => {
            if x == y && matches!(x, "number" | "string") {
                return None;
            }
            let msg = format!("`{}` cannot order a {x} and a {y}", op.text());
            return Some((
                "W0206",
                msg,
                "only two numbers or two strings can be ordered; this fails when it runs",
            ));
        }
    };
    if x == "number" && y == "number" {
        return None;
    }
    let msg = format!("`{}` cannot {verb} a {x} and a {y}", op.text());
    let hint = if op == BinOp::Add {
        "`+` adds numbers or joins two strings or two lists; write \"{x}\" to put a value in a string; this fails when it runs"
    } else {
        "only numbers support this operator; this fails when it runs"
    };
    Some(("W0205", msg, hint))
}

/// The type of a known abstract value, for messages.
fn type_name(u: &U) -> String {
    match u {
        U::Num(n, _) => unit_name(n),
        U::List(_) => "a list".into(),
        U::Str => "a string".into(),
        U::Bool => "a bool".into(),
        U::Chance => "an uncertain comparison".into(),
        U::Rec(_) => "a record".into(),
        U::Other => "unknown".into(),
    }
}

fn has_var(u: &Unit) -> bool {
    u.iter().any(|(n, _)| numeric::is_unit_var(n))
}

fn subst(u: &Unit, sol: &HashMap<String, Unit>) -> Unit {
    let mut all: Unit = Vec::new();
    for (n, e) in u {
        match sol.get(n) {
            Some(v) => all.extend(norm(v, *e)),
            None => all.push((n.clone(), *e)),
        }
    }
    norm(&all, 1)
}

/// Solve equations between units for the variables in them, over the free
/// abelian group of units: each equation `x = y` is `x / y = 1`; a variable
/// whose exponent divides every other exponent in its equation is solved and
/// substituted everywhere. `None` when the equations contradict each other
/// or cannot be solved this way.
fn solve_units(eqs: &[(Unit, Unit)]) -> Option<HashMap<String, Unit>> {
    let mut rest: Vec<Unit> = eqs.iter().map(|(x, y)| combine(x, y, -1)).collect();
    let mut sol: HashMap<String, Unit> = HashMap::new();
    loop {
        rest.retain(|m| !m.is_empty());
        if rest.is_empty() {
            return Some(sol);
        }
        if rest.iter().any(|m| !has_var(m)) {
            return None;
        }
        let mut found = None;
        'eqs: for (i, m) in rest.iter().enumerate() {
            for (v, e) in m.iter().filter(|(n, _)| numeric::is_unit_var(n)) {
                if m.iter().all(|(_, k)| k % e == 0) {
                    let value: Unit = m
                        .iter()
                        .filter(|(n, _)| n != v)
                        .map(|(n, k)| (n.clone(), -k / e))
                        .collect();
                    found = Some((i, v.clone(), norm(&value, 1)));
                    break 'eqs;
                }
            }
        }
        let (i, v, value) = found?;
        rest.remove(i);
        let one: HashMap<String, Unit> = [(v.clone(), value.clone())].into_iter().collect();
        for s in sol.values_mut() {
            *s = subst(s, &one);
        }
        sol.insert(v, value);
        for m in rest.iter_mut() {
            *m = subst(m, &one);
        }
    }
}

fn unit_name(u: &Unit) -> String {
    if u.is_empty() {
        "a plain number".into()
    } else {
        format!("`{}`", unit_text(u))
    }
}

struct Units {
    worlds: HashMap<String, WorldInfo>,
    /// `find_def` answers, (start world, name) -> defining world. The worlds
    /// do not change after `new`, so an answer never goes stale; caching
    /// every world on the walked path keeps a long chain of derived worlds
    /// from costing a walk per name per world (cubic in the chain length).
    owners: std::cell::RefCell<HashMap<(String, String), Option<String>>>,
    /// how many worlds define each name, so that `find_def` can answer at
    /// once for a name that no world, or only one, defines
    definers: HashMap<String, usize>,
    order: Vec<String>,
    fns: HashMap<String, Rc<FnDef>>,
    globals: HashMap<String, Expr>,
    metrics: HashMap<String, Rc<Expr>>,
    bundles: HashSet<String>,
    assigned: HashSet<String>,
    /// `unit km = 1000 m` -> base unit; `None` when it cannot be known statically
    unit_defs: HashMap<String, Option<Unit>>,
    memo: HashMap<(Option<String>, String, String), U>,
    busy: HashSet<(Option<String>, String, String)>,
    reported: HashSet<(usize, usize)>,
    reported_params: HashSet<(String, String)>,
    depth: usize,
    /// Set while a function with unit variables is followed with each
    /// variable standing for an arbitrary unit (W0219).
    symbolic: Option<String>,
    /// where each function whose body some call has followed starts
    followed: HashSet<usize>,
    /// Set while a signature is inferred: equations between units that a
    /// `+`, `-` or comparison demands, instead of warnings.
    inferring: Option<Vec<(Unit, Unit)>>,
    /// a clash during inference that is not an equation between variables
    infer_failed: bool,
    out: Vec<Diagnostic>,
}

fn count_assignments(b: &[Stmt], counts: &mut HashMap<String, usize>) {
    for s in b {
        match &s.kind {
            StmtKind::Assign { name, .. } | StmtKind::For { var: name, .. } => {
                *counts.entry(name.clone()).or_default() += 1;
            }
            StmtKind::UnitDef { name, .. } => {
                *counts.entry(format!("unit {name}")).or_default() += 1;
            }
            _ => {}
        }
        match &s.kind {
            StmtKind::If { then, els, .. } => {
                count_assignments(&then.stmts, counts);
                if let Some(e) = els {
                    count_assignments(&e.stmts, counts);
                }
            }
            StmtKind::While { body, .. } | StmtKind::For { body, .. } => count_assignments(&body.stmts, counts),
            _ => {}
        }
    }
}

/// The common unit of several values, or `Other` if any is unknown or they differ.
fn agree(us: Vec<U>) -> U {
    us.into_iter().reduce(join).unwrap_or(U::Other)
}

/// What is known of a value that is one of two.
fn join(a: U, b: U) -> U {
    match (a, b) {
        (U::Num(x, d), U::Num(y, e)) if x == y => U::Num(x, if d == e { d } else { D::Any }),
        (U::List(x), U::List(y)) => U::List(Box::new(join(*x, *y))),
        (U::Rec(x), U::Rec(y)) if x.iter().map(|f| &f.0).eq(y.iter().map(|f| &f.0)) => {
            U::Rec(x.into_iter().zip(y).map(|((n, u), (_, v))| (n, join(u, v))).collect())
        }
        (a, b) if a == b => a,
        _ => U::Other,
    }
}

/// The expression of a one-line function `fn f(a) = e`.
fn one_line_body(f: &FnDef) -> Option<&Expr> {
    match f.body.stmts.as_slice() {
        [Stmt {
            kind: StmtKind::Return(Some(e)),
            ..
        }] => Some(e),
        _ => None,
    }
}

impl Units {
    fn new(prog: &Program) -> Units {
        let mut counts = HashMap::new();
        count_assignments(&prog.stmts, &mut counts);
        let mut fn_counts: HashMap<String, usize> = HashMap::new();
        let mut u = Units {
            worlds: HashMap::new(),
            owners: Default::default(),
            definers: HashMap::new(),
            order: Vec::new(),
            fns: HashMap::new(),
            globals: HashMap::new(),
            metrics: HashMap::new(),
            bundles: HashSet::new(),
            assigned: counts.keys().cloned().collect(),
            unit_defs: HashMap::new(),
            memo: HashMap::new(),
            busy: HashSet::new(),
            reported: HashSet::new(),
            reported_params: HashSet::new(),
            depth: 0,
            symbolic: None,
            followed: HashSet::new(),
            inferring: None,
            infer_failed: false,
            out: Vec::new(),
        };
        let add_world = |u: &mut Units, name: &str, parent: Option<String>, items: &[WorldItem]| {
            let mut defs = HashMap::new();
            let (mut allow, mut seed, mut asof) = (HashSet::new(), false, false);
            for it in items {
                match it {
                    WorldItem::Bind { name, expr, .. } => {
                        defs.insert(name.clone(), (expr.clone(), false));
                    }
                    WorldItem::Intervene { name, expr, .. } => {
                        defs.insert(name.clone(), (expr.clone(), true));
                    }
                    WorldItem::Allow(caps, _) => allow.extend(caps.iter().cloned()),
                    WorldItem::Seed(_) => seed = true,
                    WorldItem::Asof(_) => asof = true,
                    WorldItem::Assume(_) => {}
                }
            }
            if !u.worlds.contains_key(name) {
                u.order.push(name.to_string());
            }
            u.worlds.insert(
                name.to_string(),
                WorldInfo {
                    parent,
                    defs,
                    allow,
                    seed,
                    asof,
                },
            );
        };
        for s in &prog.stmts {
            match &s.kind {
                StmtKind::World { name, parent, items } => add_world(&mut u, name, parent.clone(), items),
                StmtKind::Assign { name, value } if counts.get(name) == Some(&1) => match &value.kind {
                    ExprKind::Fork { base, items } => {
                        if let ExprKind::Ident(b) = &base.kind {
                            add_world(&mut u, name, Some(b.clone()), items);
                        }
                    }
                    _ => {
                        u.globals.insert(name.clone(), value.clone());
                    }
                },
                StmtKind::Fn(f) => {
                    if let Some(n) = &f.name {
                        *fn_counts.entry(n.clone()).or_default() += 1;
                        u.fns.insert(n.clone(), f.clone());
                    }
                }
                StmtKind::Metric { name, expr } => {
                    u.metrics.insert(name.clone(), expr.clone());
                }
                StmtKind::Group { name, .. } => {
                    u.bundles.insert(name.clone());
                }
                _ => {}
            }
        }
        u.fns
            .retain(|n, _| fn_counts.get(n) == Some(&1) && !counts.contains_key(n));
        for k in counts.keys() {
            if let Some(n) = k.strip_prefix("unit ") {
                u.unit_defs.insert(n.to_string(), None);
            }
        }
        u.assigned.retain(|k| !k.starts_with("unit "));
        for info in u.worlds.values() {
            for name in info.defs.keys() {
                *u.definers.entry(name.clone()).or_insert(0) += 1;
            }
        }
        u
    }

    /// Units defined once at top level get their base unit, in program order.
    fn learn_units(&mut self, prog: &Program, counts: &HashMap<String, usize>) {
        for s in &prog.stmts {
            if let StmtKind::UnitDef { name, value } = &s.kind {
                if counts.get(&format!("unit {name}")) == Some(&1) {
                    let base = match self.infer(value, &Ctx::default()) {
                        U::Num(b, _) if !b.iter().any(|(n, _)| n == name) => Some(b),
                        _ => None,
                    };
                    self.unit_defs.insert(name.clone(), base);
                }
            }
        }
    }

    /// A written unit in base units, or `None` if it uses a unit whose
    /// definition is not known statically.
    fn normalize(&self, unit: &Unit) -> Option<Unit> {
        let mut all: Unit = Vec::new();
        for (n, e) in unit {
            match self.unit_defs.get(n) {
                Some(Some(base)) => all.extend(base.iter().map(|(b, be)| (b.clone(), be * e))),
                Some(None) => return None,
                None => all.push((n.clone(), *e)),
            }
        }
        Some(norm(&all, 1))
    }

    fn parent(&self, w: &str) -> Option<String> {
        self.worlds.get(w).and_then(|i| i.parent.clone())
    }

    /// The world, starting at `start` and walking up, that defines `name`.
    fn find_def(&self, start: Option<String>, name: &str) -> Option<String> {
        if !self.definers.contains_key(name) {
            return None;
        }
        let mut cur = start;
        let mut path: Vec<String> = Vec::new();
        let found = loop {
            let Some(w) = cur else { break None };
            if let Some(known) = self.owners.borrow().get(&(w.clone(), name.to_string())) {
                break known.clone();
            }
            let Some(info) = self.worlds.get(&w) else { break None };
            if info.defs.contains_key(name) {
                break Some(w);
            }
            cur = info.parent.clone();
            path.push(w);
            if path.len() > 10_000 {
                // a cycle: answer without remembering it
                return None;
            }
        };
        let mut owners = self.owners.borrow_mut();
        for w in path {
            owners.insert((w, name.to_string()), found.clone());
        }
        found
    }

    fn warn(&mut self, code: &'static str, span: Span, msg: String, ctx: &Ctx, hint: &str) {
        if self.inferring.is_some() {
            self.infer_failed = true;
            return;
        }
        if let Some(f) = self.symbolic.clone() {
            // only clashes that involve a unit variable say something about
            // the signature; anything else is reported at real calls, or by
            // `check_uncalled_bodies`
            if !msg.contains("`'") || !self.reported.insert((span.start, span.end)) {
                return;
            }
            self.out.push(
                Diagnostic::warning("W0219", format!("`{f}` holds only for some units: {msg}"), Some(span)).with_hint(
                    "a unit variable such as `'u` must work for every unit; this line fails for some of them when it runs",
                ),
            );
            return;
        }
        if !self.reported.insert((span.start, span.end)) {
            return;
        }
        let at = match ctx.called_in.as_ref().or(ctx.world.as_ref()) {
            Some(w) => format!(" in world `{w}`"),
            None => String::new(),
        };
        self.out
            .push(Diagnostic::warning(code, format!("{msg}{at}"), Some(span)).with_hint(hint.to_string()));
    }

    fn lookup(&mut self, ctx: &Ctx, name: &str) -> U {
        if let Some(u) = ctx.locals.get(name) {
            return u.clone();
        }
        if let Some(w) = &ctx.world {
            let start = match &ctx.shadow {
                Some((n, s)) if n == name => s.clone(),
                _ => Some(w.clone()),
            };
            if let Some(d) = self.find_def(start, name) {
                return self.def_unit(w, &d, name);
            }
        }
        if let Some(m) = self.metrics.get(name).cloned() {
            if ctx.world.is_none() {
                return U::Other; // E0302: a metric has a value only in a world
            }
            return self.memoized((ctx.world.clone(), "#metric".into(), name.into()), |me| {
                me.infer(&m, &Ctx::in_world(ctx.world.clone()))
            });
        }
        if let Some(g) = self.globals.get(name).cloned() {
            return self.memoized((None, "#global".into(), name.into()), |me| {
                me.infer(&g, &Ctx::default())
            });
        }
        U::Other
    }

    fn memoized(&mut self, key: (Option<String>, String, String), f: impl FnOnce(&mut Units) -> U) -> U {
        if let Some(u) = self.memo.get(&key) {
            return u.clone();
        }
        if !self.busy.insert(key.clone()) {
            return U::Other;
        }
        let r = f(self);
        self.busy.remove(&key);
        self.memo.insert(key, r.clone());
        r
    }

    /// Unit of `name` evaluated in world `w`, using the definition in world `d`.
    fn def_unit(&mut self, w: &str, d: &str, name: &str) -> U {
        let (expr, is_do) = self.worlds[d].defs[name].clone();
        let parent = self.parent(d);
        self.memoized((Some(w.to_string()), d.to_string(), name.to_string()), |me| {
            let ctx = if is_do {
                Ctx::in_world(parent)
            } else {
                Ctx {
                    world: Some(w.to_string()),
                    shadow: Some((name.to_string(), parent)),
                    ..Ctx::default()
                }
            };
            me.infer(&expr, &ctx)
        })
    }

    /// Call a function written at top level.
    fn call_fn(&mut self, f: &FnDef, args: Vec<U>, ctx: &Ctx, at: &[Span]) -> U {
        self.call_fn_with(f, args, &ctx.top_level_call(), HashMap::new(), at)
    }

    /// Follow `f`'s body with these argument units; `outer` are the locals a
    /// lambda written inside a function can see, and `ctx` is where its names
    /// are looked up.
    /// `at` holds the span of each argument, for warnings (may be empty).
    fn call_fn_with(&mut self, f: &FnDef, args: Vec<U>, ctx: &Ctx, outer: HashMap<String, U>, at: &[Span]) -> U {
        if self.depth >= 16 || args.len() != f.params.len() {
            return U::Other;
        }
        let fname = f.name.clone().unwrap_or_else(|| "<fn>".into());
        if self.symbolic.is_none() && self.inferring.is_none() {
            self.followed.insert(f.span.start);
        }
        let mut args = args;
        // match the declared units against the arguments whose unit is known
        let mut pairs = Vec::new();
        let mut who = Vec::new();
        let mut declared_base: Vec<Option<Unit>> = Vec::new();
        for (i, (p, declared)) in f.params.iter().zip(&f.units).enumerate() {
            let want = declared.as_ref().and_then(|u| self.normalize(u));
            declared_base.push(want.clone());
            let (Some(want), Some(written)) = (want, declared.as_ref()) else {
                continue;
            };
            match &args[i] {
                U::Num(have, _) => {
                    pairs.push((want, have.clone()));
                    who.push((i, p.clone(), written.clone(), unit_name(have)));
                }
                U::List(_) | U::Str | U::Bool | U::Rec(_) => {
                    let msg = format!(
                        "argument `{p}` of `{fname}` would be {}, declared `{}`",
                        type_name(&args[i]),
                        unit_text(written)
                    );
                    let span = at.get(i).copied().unwrap_or(f.span);
                    self.warn("W0217", span, msg, ctx, "this fails with E0217 when it runs");
                }
                U::Chance | U::Other => {}
            }
        }
        let bound = match numeric::match_units(&pairs) {
            Ok(bound) => bound,
            Err(numeric::UnitMatch::Mismatch(j)) => {
                let (i, p, written, found) = &who[j];
                let msg = format!(
                    "argument `{p}` of `{fname}` would be {found}, declared `{}`",
                    unit_text(written)
                );
                let span = at.get(*i).copied().unwrap_or(f.span);
                self.warn("W0217", span, msg, ctx, "this fails with E0217 when it runs");
                HashMap::new()
            }
            Err(numeric::UnitMatch::Undetermined(_)) => HashMap::new(),
        };
        // inside the body the declared unit holds, whatever was passed; a
        // unit variable no known argument fixed leaves its parameter unknown
        for (i, want) in declared_base.iter().enumerate() {
            if let Some(want) = want {
                args[i] = match numeric::substitute(want, &bound) {
                    (u, free) if free.is_empty() => U::Num(u, args[i].spread()),
                    _ => U::Other,
                };
            }
        }
        self.depth += 1;
        let mut locals = outer;
        locals.extend(f.params.iter().cloned().zip(args));
        let r = match one_line_body(f) {
            Some(body) => self.infer(body, &ctx.with_locals(locals)),
            None => 'body: {
                let mut returns = Vec::new();
                self.fn_block(&f.body.stmts, &mut locals, ctx, &mut returns);
                let ends_in_return = matches!(f.body.stmts.last().map(|s| &s.kind), Some(StmtKind::Return(Some(_))));
                // while inferring, returns that differ only by unit variables
                // become equations rather than an unknown result
                if self.inferring.is_some() && ends_in_return {
                    if let Some((U::Num(first, _), rest)) = returns.split_first() {
                        if rest.iter().all(|r| matches!(r, U::Num(_, _))) {
                            for r in rest {
                                if let U::Num(x, _) = r {
                                    if x != first && (has_var(x) || has_var(first)) {
                                        if let Some(eqs) = self.inferring.as_mut() {
                                            eqs.push((first.clone(), x.clone()));
                                        }
                                    }
                                }
                            }
                            let all_agree = rest.iter().all(|r| match r {
                                U::Num(x, _) => x == first || has_var(x) || has_var(first),
                                _ => false,
                            });
                            if all_agree {
                                break 'body U::Num(first.clone(), D::Any);
                            }
                        }
                    }
                }
                if ends_in_return {
                    agree(returns)
                } else {
                    U::Other
                }
            }
        };
        self.depth -= 1;
        let Some(want) = f.returns.as_ref().and_then(|u| self.normalize(u)) else {
            return r;
        };
        let want = match numeric::substitute(&want, &bound) {
            (u, free) if free.is_empty() => u,
            _ => return r,
        };
        let found = match &r {
            U::Num(have, _) if *have != want => Some(unit_name(have)),
            U::List(_) | U::Str | U::Bool | U::Rec(_) => Some(type_name(&r)),
            _ => None,
        };
        if let Some(found) = found {
            let written = f.returns.as_ref().unwrap();
            let here = if written.iter().any(|(n, _)| numeric::is_unit_var(n))
                && !want.iter().any(|(n, _)| numeric::is_unit_var(n))
            {
                format!(" (here {})", unit_name(&want))
            } else {
                String::new()
            };
            let msg = format!(
                "`{fname}` would return {found}, declared `{}`{here}",
                unit_text(written)
            );
            self.warn(
                "W0217",
                f.span,
                msg,
                ctx,
                "this fails with E0217 when the function is called",
            );
        }
        U::Num(want, r.spread())
    }

    /// Abstract execution of a function body. `locals` maps each local to its
    /// unit; a name that may hold different units on different paths becomes
    /// `Other`, and names assigned in a loop are `Other` throughout the loop.
    fn fn_block(&mut self, stmts: &[Stmt], locals: &mut HashMap<String, U>, base: &Ctx, returns: &mut Vec<U>) {
        for s in stmts {
            let ctx = base.with_locals(locals.clone());
            match &s.kind {
                StmtKind::Assign { name, value } => {
                    let u = self.infer(value, &ctx);
                    locals.insert(name.clone(), u);
                }
                StmtKind::Return(Some(e)) => {
                    let u = self.infer(e, &ctx);
                    returns.push(u);
                }
                StmtKind::Return(None) => returns.push(U::Other),
                StmtKind::Expr(e)
                | StmtKind::Show(e)
                | StmtKind::Explain(e)
                | StmtKind::Assume(e)
                | StmtKind::Verify(e) => {
                    self.infer(e, &ctx);
                }
                StmtKind::Require(es) => es.iter().for_each(|e| {
                    self.infer(e, &ctx);
                }),
                StmtKind::If { cond, then, els } => {
                    self.condition(cond, &ctx, "a condition must be true or false");
                    let mut a = locals.clone();
                    self.fn_block(&then.stmts, &mut a, base, returns);
                    let mut b = locals.clone();
                    if let Some(e) = els {
                        self.fn_block(&e.stmts, &mut b, base, returns);
                    }
                    let keys: BTreeSet<String> = a.keys().chain(b.keys()).cloned().collect();
                    for k in keys {
                        let merged = match (a.get(&k), b.get(&k)) {
                            (Some(x), Some(y)) => join(x.clone(), y.clone()),
                            _ => U::Other,
                        };
                        locals.insert(k, merged);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.widen(&body.stmts, locals);
                    let ctx = base.with_locals(locals.clone());
                    self.condition(cond, &ctx, "a condition must be true or false");
                    let mut inner = locals.clone();
                    self.fn_block(&body.stmts, &mut inner, base, returns);
                }
                StmtKind::For { var, iter, body } => {
                    self.loop_over(iter, &ctx);
                    locals.insert(var.clone(), U::Other);
                    self.widen(&body.stmts, locals);
                    let mut inner = locals.clone();
                    self.fn_block(&body.stmts, &mut inner, base, returns);
                }
                StmtKind::Fn(f) => {
                    if let Some(n) = &f.name {
                        locals.insert(n.clone(), U::Other);
                    }
                }
                _ => {}
            }
        }
    }

    /// Every name assigned anywhere in `stmts` becomes `Other`.
    fn widen(&self, stmts: &[Stmt], locals: &mut HashMap<String, U>) {
        let mut counts = HashMap::new();
        count_assignments(stmts, &mut counts);
        for k in counts.keys() {
            if !k.starts_with("unit ") {
                locals.insert(k.clone(), U::Other);
            }
        }
    }

    /// A type warning; skipped while a unit signature is inferred, where a
    /// parameter's unit variable says nothing about its runtime type.
    fn type_warn(&mut self, code: &'static str, span: Span, msg: String, ctx: &Ctx, hint: &str) {
        if self.inferring.is_none() {
            self.warn(code, span, msg, ctx, hint);
        }
    }

    /// Infer a condition: only a bool can be one.
    fn condition(&mut self, e: &Expr, ctx: &Ctx, what: &str) {
        let u = self.infer(e, ctx);
        if u == U::Chance {
            let msg = format!("{what}, but this comparison is uncertain");
            let hint = "ask how likely it is, e.g. `prob(x > 5) > 0.95`, or compare a summary, e.g. `mean(x) > 5`; this fails with E0212 (E0203 after `not`) when it runs";
            self.type_warn("W0203", e.span, msg, ctx, hint);
        } else if let Some(k) = u.kind().filter(|k| *k != "bool") {
            let msg = format!("{what}, but this is a {k}");
            let hint = if k == "number" {
                "compare explicitly, e.g. `x != 0` or `prob(x > 0) > 0.95`; this fails with E0203 (E0212 for an uncertain value) when it runs"
            } else {
                "compare explicitly, e.g. `len(xs) > 0`; this fails with E0203 when it runs"
            };
            self.type_warn("W0203", e.span, msg, ctx, hint);
        }
    }

    /// Infer what a `for` loop walks over: not a number or a bool.
    fn loop_over(&mut self, e: &Expr, ctx: &Ctx) {
        let u = self.infer(e, ctx);
        if let U::Num(_, _) | U::Bool = u {
            self.type_warn(
                "W0204",
                e.span,
                format!("`for` cannot loop over a {}", u.kind().unwrap_or("value")),
                ctx,
                "loop over a list, e.g. `for i in range(n)`; this fails with E0204 when it runs",
            );
        }
    }

    fn is_world_name(&self, ctx: &Ctx, n: &str) -> bool {
        !ctx.locals.contains_key(n) && self.worlds.contains_key(n)
    }

    fn infer(&mut self, e: &Expr, ctx: &Ctx) -> U {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) => U::Num(Vec::new(), D::Point),
            ExprKind::Str(_) => U::Str,
            ExprKind::Bool(_) => U::Bool,
            ExprKind::None | ExprKind::Lambda(_) => U::Other,
            ExprKind::Interp(parts) => {
                for p in parts {
                    if let StrPart::Expr(x) = p {
                        self.infer(x, ctx);
                    }
                }
                U::Str
            }
            ExprKind::Ident(n) => self.lookup(ctx, n),
            ExprKind::Quantity(x, unit) => match (self.infer(x, ctx), self.normalize(unit)) {
                (U::Num(u, d), Some(base)) if u.is_empty() => U::Num(base, d),
                _ => U::Other,
            },
            ExprKind::As(x, unit) => {
                let ux = self.infer(x, ctx);
                let spread = ux.spread();
                if let (U::Num(have, _), Some(want)) = (ux, self.normalize(unit)) {
                    if have != want {
                        let base = unit_name(&want);
                        let target = format!("`{}`", unit_text(unit));
                        let msg = if base == target {
                            format!("{} cannot be expressed as {target}", unit_name(&have))
                        } else {
                            format!("{} cannot be expressed as {target}, which is {base}", unit_name(&have))
                        };
                        self.warn(
                            "W0216",
                            e.span,
                            msg,
                            ctx,
                            "`as` and `show … in` convert between units of the same dimension; this fails with E0216 when it runs",
                        );
                    }
                }
                U::Num(Vec::new(), spread)
            }
            ExprKind::Uncertain(a, b) => {
                let (ua, ub) = (self.infer(a, ctx), self.infer(b, ctx));
                for (u, side) in [(&ua, a), (&ub, b)] {
                    let wrong = match u {
                        U::Num(_, D::Dist) | U::Chance => Some("distribution"),
                        u => u.kind().filter(|k| *k != "number"),
                    };
                    if let Some(k) = wrong {
                        let msg = format!("`+-` needs plain numbers, but this is a {k}");
                        self.type_warn("W0207", side.span, msg, ctx, "this fails with E0207 when it runs");
                        return U::Other;
                    }
                }
                if let (U::Num(x, _), U::Num(y, _)) = (&ua, &ub) {
                    if !y.is_empty() && x != y {
                        let msg = format!(
                            "the spread after `+-` is {} but the value is {}",
                            unit_name(y),
                            unit_name(x)
                        );
                        self.warn(
                            "W0210",
                            b.span,
                            msg,
                            ctx,
                            "give the spread the value's unit, or a plain number",
                        );
                    }
                }
                match ua {
                    U::Num(x, _) => U::Num(x, D::Dist),
                    _ => U::Other,
                }
            }
            ExprKind::Unary(UnOp::Neg, a) => {
                let ua = self.infer(a, ctx);
                if matches!(ua, U::Str | U::List(_) | U::Bool | U::Rec(_)) {
                    let msg = format!("`-` cannot negate a {}", ua.kind().unwrap_or("value"));
                    self.type_warn(
                        "W0205",
                        e.span,
                        msg,
                        ctx,
                        "only numbers can be negated; this fails with E0205 when it runs",
                    );
                    return U::Other;
                }
                match ua {
                    U::Chance => U::Num(Vec::new(), D::Dist),
                    ua => ua,
                }
            }
            ExprKind::Track(a) => self.infer(a, ctx),
            ExprKind::Unary(UnOp::Not, a) => {
                self.condition(a, ctx, "`not` needs true or false");
                U::Bool
            }
            ExprKind::Index(a, b) => {
                let ua = self.infer(a, ctx);
                let ub = self.infer(b, ctx);
                if let U::Num(_, _) | U::Bool | U::Chance = ua {
                    let msg = format!("a {} cannot be indexed", ua.kind().unwrap_or("distribution"));
                    self.type_warn(
                        "W0324",
                        e.span,
                        msg,
                        ctx,
                        "only lists, strings and records can; this fails with E0324 when it runs",
                    );
                    return U::Other;
                }
                match (ua, &b.kind) {
                    (U::List(elem), _) => *elem,
                    (U::Str, _) => U::Str,
                    (U::Rec(fs), ExprKind::Str(k)) => self.field_of(&U::Rec(fs), k, e.span, ctx),
                    (U::Rec(_), _) if ub.kind().is_some_and(|k| k != "string") => {
                        let msg = format!(
                            "a record is indexed by a field name, but this is a {}",
                            ub.kind().unwrap_or("value")
                        );
                        self.type_warn(
                            "W0324",
                            e.span,
                            msg,
                            ctx,
                            "write `r.name` or `r[\"name\"]`; this fails with E0324 when it runs",
                        );
                        U::Other
                    }
                    _ => U::Other,
                }
            }
            ExprKind::And(a, b) | ExprKind::Or(a, b) => {
                let op = if matches!(e.kind, ExprKind::And(..)) {
                    "and"
                } else {
                    "or"
                };
                self.condition(a, ctx, &format!("`{op}` needs true or false"));
                // it runs only when the left side does not settle the answer
                self.condition(b, ctx, &format!("`{op}` needs true or false"));
                U::Bool
            }
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, e.span, ctx),
            ExprKind::Cond(c, a, b) => {
                self.condition(c, ctx, "a condition must be true or false");
                let (ua, ub) = (self.infer(a, ctx), self.infer(b, ctx));
                join(ua, ub)
            }
            ExprKind::List(xs) => {
                let us: Vec<U> = xs.iter().map(|x| self.infer(x, ctx)).collect();
                U::List(Box::new(agree(us)))
            }
            ExprKind::Record(fs) => U::Rec(fs.iter().map(|(n, x)| (n.clone(), self.infer(x, ctx))).collect()),
            ExprKind::Call(f, args) => {
                if let ExprKind::Ident(n) = &f.kind {
                    if !self.shadowed(ctx, n) && !self.arity_ok(n, args.len(), e.span, ctx) {
                        args.iter().for_each(|a| {
                            self.infer(a, ctx);
                        });
                        return U::Other;
                    }
                    if matches!(n.as_str(), "map" | "filter" | "reduce") && self.is_builtin(ctx, n) {
                        return self.higher_order(n, args, e.span, ctx);
                    }
                }
                let mut us: Vec<U> = args.iter().map(|a| self.infer(a, ctx)).collect();
                let ExprKind::Ident(n) = &f.kind else {
                    self.infer(f, ctx);
                    return U::Other;
                };
                if self.shadowed(ctx, n) {
                    return U::Other;
                }
                let at: Vec<Span> = args.iter().map(|a| a.span).collect();
                if let Some(def) = self.fns.get(n).cloned() {
                    return self.call_fn(&def, us, ctx, &at);
                }
                if let Some(ExprKind::Lambda(def)) = self.globals.get(n).map(|g| g.kind.clone()) {
                    return self.call_fn(&def, us, ctx, &at);
                }
                if self.globals.contains_key(n) || self.assigned.contains(n) {
                    return U::Other;
                }
                if !self.builtin_args_ok(n, &mut us, e.span, ctx) || !self.one_unit(n, args, &us, e.span, ctx) {
                    return U::Other;
                }
                match n.as_str() {
                    "normal" | "uniform" | "triangular" => {
                        let mut unit: Option<Unit> = None;
                        for (u, a) in us.iter().zip(args) {
                            match u {
                                U::Num(x, _) if !x.is_empty() => match &unit {
                                    Some(prev) if prev != x => {
                                        let msg =
                                            format!("`{n}` parameters mix {} and {}", unit_name(prev), unit_name(x));
                                        self.warn("W0210", a.span, msg, ctx, "give every parameter the same unit");
                                        return U::Other;
                                    }
                                    _ => unit = Some(x.clone()),
                                },
                                U::Num(_, _) => {}
                                _ => return U::Other,
                            }
                        }
                        U::Num(unit.unwrap_or_default(), D::Dist)
                    }
                    "abs" | "round" | "floor" | "ceil" | "sqrt" | "prob" | "int" | "float" | "random" => {
                        U::Num(Vec::new(), D::Point)
                    }
                    "magnitude" => match us.first() {
                        Some(u @ (U::Num(_, _) | U::Chance)) => U::Num(Vec::new(), u.spread()),
                        _ => U::Other,
                    },
                    "samples" => match us.first() {
                        Some(U::Num(x, _)) => U::List(Box::new(U::Num(x.clone(), D::Point))),
                        _ => U::Other,
                    },
                    "contains" => U::Bool,
                    "range" => U::List(Box::new(U::Num(Vec::new(), D::Point))),
                    "str" | "join" | "type" => U::Str,
                    // a distribution's summaries keep its unit; a list's are its element unit
                    "mean" | "sd" | "quantile" | "sum" | "min" | "max" => match us.as_slice() {
                        // the start fixes the unit; an empty list adds nothing to it
                        [list, U::Num(x, d)] if n == "sum" => {
                            let elem = match list {
                                U::List(e) if e.spread() == D::Point => D::Point,
                                _ => D::Any,
                            };
                            U::Num(x.clone(), d.with(elem))
                        }
                        [U::List(elem)] if n != "sd" && matches!(**elem, U::Num(_, _)) => (**elem).clone(),
                        [U::List(_)] if n == "sd" => U::Num(Vec::new(), D::Point),
                        [U::Num(x, _)] if n != "sum" => U::Num(x.clone(), D::Point),
                        [U::Num(x, _), _] if n == "quantile" => U::Num(x.clone(), D::Point),
                        [U::Chance] | [U::Chance, _] => U::Num(Vec::new(), D::Point),
                        many if many.len() > 1 && matches!(n.as_str(), "min" | "max") => match agree(us.clone()) {
                            U::Num(x, _) => U::Num(x, D::Point),
                            _ => U::Other,
                        },
                        _ => U::Other,
                    },
                    "sort" | "reverse" => match us.into_iter().next() {
                        Some(l @ U::List(_)) => l,
                        _ => U::Other,
                    },
                    "len" | "corr" => U::Num(Vec::new(), D::Point),
                    // the reordered samples keep the unit of the second argument
                    "correlate" => match us.into_iter().nth(1) {
                        Some(U::Num(x, _)) => U::Num(x, D::Dist),
                        _ => U::Other,
                    },
                    _ => U::Other,
                }
            }
            ExprKind::Field(a, name) => {
                if let ExprKind::Ident(w) = &a.kind {
                    if self.is_world_name(ctx, w) {
                        return self.lookup(&Ctx::in_world(Some(w.clone())), name);
                    }
                }
                let ua = self.infer(a, ctx);
                self.field_of(&ua, name, e.span, ctx)
            }
            ExprKind::EvalIn { expr, world } => {
                if let ExprKind::Ident(w) = &world.kind {
                    if self.is_world_name(ctx, w) {
                        return self.infer(expr, &Ctx::in_world(Some(w.clone())));
                    }
                }
                self.infer(world, ctx);
                U::Other
            }
            ExprKind::Fork { base, .. } => {
                self.infer(base, ctx);
                U::Other
            }
            ExprKind::Query(q) => {
                self.infer(&q.source, ctx);
                U::Other
            }
        }
    }

    /// A name the program (or the current world or function) defines itself.
    fn shadowed(&mut self, ctx: &Ctx, n: &str) -> bool {
        ctx.locals.contains_key(n)
            || ctx
                .world
                .as_ref()
                .is_some_and(|w| self.find_def(Some(w.clone()), n).is_some())
    }

    /// A builtin name the program has not redefined anywhere.
    fn is_builtin(&mut self, ctx: &Ctx, n: &str) -> bool {
        !self.shadowed(ctx, n)
            && !self.fns.contains_key(n)
            && !self.globals.contains_key(n)
            && !self.assigned.contains(n)
    }

    /// `map(xs, f)`, `filter(xs, f)`, `reduce(xs, init, f)` with `f` a lambda
    /// or a named function: the function is followed with the element unit.
    /// W0321: a call to a named function or builtin with a number of
    /// arguments it cannot take, which fails with E0321 when it runs.
    fn arity_ok(&mut self, n: &str, given: usize, span: Span, ctx: &Ctx) -> bool {
        let (lo, hi) = if let Some(f) = self.fns.get(n) {
            (f.params.len(), f.params.len())
        } else if let Some(ExprKind::Lambda(f)) = self.globals.get(n).map(|g| &g.kind) {
            (f.params.len(), f.params.len())
        } else if self.globals.contains_key(n) || self.assigned.contains(n) {
            return true;
        } else if let Some(r) = builtins::arity_of(n) {
            r
        } else {
            return true;
        };
        if (lo..=hi).contains(&given) {
            return true;
        }
        let want = if lo == hi {
            format!("{lo} argument{}", if lo == 1 { "" } else { "s" })
        } else if hi == usize::MAX {
            format!("at least {lo} argument{}", if lo == 1 { "" } else { "s" })
        } else {
            format!("{lo} to {hi} arguments")
        };
        let were = if given == 1 { "was" } else { "were" };
        self.warn(
            "W0321",
            span,
            format!("`{n}` takes {want} but {given} {were} given"),
            ctx,
            "this call fails with E0321 when it runs",
        );
        false
    }

    /// Warn about an argument that builtin `n` refuses whatever the others
    /// are. While a signature is being inferred, a unit variable where a plain
    /// number is needed becomes an equation instead.
    fn builtin_args_ok(&mut self, n: &str, us: &mut [U], span: Span, ctx: &Ctx) -> bool {
        let given = us.len();
        for (i, u) in us.iter_mut().enumerate() {
            if n == "sd" && matches!(u, U::List(e) if matches!(&**e, U::Num(x, _) if !x.is_empty() && !has_var(x))) {
                let msg = "`sd` of a list needs plain numbers, but these have a unit".to_string();
                let hint = "take the numbers out first, e.g. `sd(map(xs, x => magnitude(x)))`; this fails with E0207 when it runs";
                self.type_warn("W0207", span, msg, ctx, hint);
                return false;
            }
            let Some(needs) = builtin_needs(n, i, given) else {
                if matches!(n, "min" | "max") && given > 1 && matches!(u, U::List(_) | U::Bool | U::Rec(_)) {
                    let msg = format!("`{n}` of several values cannot order {}", type_name(u));
                    self.type_warn(
                        "W0206",
                        span,
                        msg,
                        ctx,
                        "give one list, or several numbers; this fails with E0206 when it runs",
                    );
                    return false;
                }
                continue;
            };
            if !needs.refuses(u) {
                continue;
            }
            if let (Some(eqs), U::Num(x, _)) = (self.inferring.as_mut(), &*u) {
                if has_var(x) {
                    // a parameter of unknown type is held as a number with an
                    // unknown unit, so it may still be a list or a string
                    if needs == Needs::Plain {
                        eqs.push((x.clone(), Vec::new()));
                        *u = U::Num(Vec::new(), D::Any);
                    }
                    continue;
                }
            }
            let found = match &*u {
                U::Num(_, D::Dist) => "a distribution".to_string(),
                U::Num(x, _) if !x.is_empty() => format!("a quantity in {}", unit_name(x)),
                U::Num(_, _) => "a number".to_string(),
                other => type_name(other),
            };
            let msg = format!("`{n}` needs {}, but this is {found}", needs.text());
            let hint = match &*u {
                U::Num(_, D::Dist) | U::Chance if matches!(needs, Needs::Plain | Needs::Number) => {
                    "take one number from it first, e.g. `mean(x)` or `quantile(x, 0.9)`; this fails with E0207 when it runs"
                }
                U::Num(x, _) if needs == Needs::Plain && !x.is_empty() => {
                    "take the number out with `magnitude(x)` and put the unit back after, e.g. `round(magnitude(x), 2) * 1 usd`; this fails with E0207 when it runs"
                }
                _ => "this fails with E0207 when it runs",
            };
            self.type_warn("W0207", span, msg, ctx, hint);
            return false;
        }
        true
    }

    /// `sum`, `mean`, `min`, `max` and `sort` need values they can add or
    /// order: warn about two in one call that they cannot, given as separate
    /// arguments (`min`, `max`) or in a list written in the call.
    fn one_unit(&mut self, n: &str, args: &[Expr], us: &[U], span: Span, ctx: &Ctx) -> bool {
        let orders = matches!(n, "min" | "max" | "sort");
        let values = match args {
            [a, _] if n == "sum" => {
                let mut values = match (&a.kind, us) {
                    (ExprKind::List(xs), _) => xs.iter().map(|x| self.infer(x, ctx)).collect(),
                    (_, [U::List(e), _]) => vec![(**e).clone()],
                    _ => return true,
                };
                values.extend(us.last().cloned());
                values
            }
            [a] if orders || matches!(n, "sum" | "mean") => match &a.kind {
                ExprKind::List(xs) => xs.iter().map(|x| self.infer(x, ctx)).collect(),
                _ => match us {
                    [U::List(e)] if matches!(**e, U::Str | U::Bool | U::List(_) | U::Rec(_)) && !orders => {
                        vec![(**e).clone()]
                    }
                    _ => return true,
                },
            },
            [_, _, ..] if matches!(n, "min" | "max") => us.to_vec(),
            _ => return true,
        };
        if !orders {
            // a bool counts as 1 or 0 once a distribution is in the sum
            let may_count = values.iter().any(|u| u.spread() != D::Point);
            let wrong = values.iter().find(|u| match u {
                U::Str | U::List(_) | U::Rec(_) => true,
                U::Bool => !may_count,
                _ => false,
            });
            if let Some(wrong) = wrong {
                let msg = format!("`{n}` adds numbers, but this list holds {}", type_name(wrong));
                self.type_warn("W0207", span, msg, ctx, "this fails when it runs");
                return false;
            }
        }
        let mut known = values.iter().filter(|u| matches!(u, U::Num(_, _) | U::Str));
        let Some(first) = known.next() else { return true };
        let spread = values.iter().any(|u| matches!(u, U::Num(_, D::Dist) | U::Chance));
        for u in known {
            let (code, msg, hint) = match (first, u) {
                (U::Num(x, _), U::Num(y, _)) if x != y => {
                    if self.inferring.is_some() && (has_var(x) || has_var(y)) {
                        if let Some(eqs) = self.inferring.as_mut() {
                            eqs.push((x.clone(), y.clone()));
                        }
                        continue;
                    }
                    let verb = if orders { "order" } else { "add" };
                    let msg = format!("`{n}` would {verb} {} and {}", unit_name(x), unit_name(y));
                    if orders && (x.is_empty() || y.is_empty()) {
                        (
                            "W0206",
                            msg,
                            "give every value the same unit; this fails with E0206 when it runs",
                        )
                    } else {
                        (
                            "W0210",
                            msg,
                            "give every value the same unit; this fails with E0210 when it runs",
                        )
                    }
                }
                (U::Num(_, _), U::Str) | (U::Str, U::Num(_, _)) if orders => (
                    "W0206",
                    format!("`{n}` cannot order a number and a string"),
                    "this fails with E0206 when it runs",
                ),
                _ => continue,
            };
            self.warn(code, span, msg, ctx, hint);
            return false;
        }
        if orders && spread && values.len() > 1 {
            let msg = format!("`{n}` cannot order distributions");
            let hint = "order summaries, e.g. `max(mean(x), mean(y))`; this fails with E0206 when it runs";
            self.type_warn("W0206", span, msg, ctx, hint);
            return false;
        }
        true
    }

    fn higher_order(&mut self, n: &str, args: &[Expr], span: Span, ctx: &Ctx) -> U {
        let mut us: Vec<U> = args.iter().map(|a| self.infer(a, ctx)).collect();
        if !self.builtin_args_ok(n, &mut us, span, ctx) {
            return U::Other;
        }
        let elem = match us.first() {
            Some(U::List(e)) => (**e).clone(),
            _ => U::Other,
        };
        let Some((def, outer, place)) = args.last().and_then(|f| self.fn_value(f, ctx)) else {
            return if n == "filter" {
                us.into_iter().next().unwrap_or(U::Other)
            } else {
                U::Other
            };
        };
        let at: Vec<Span> = vec![args[0].span; 3];
        let call = |me: &mut Self, xs: Vec<U>| me.call_fn_with(&def, xs, &place, outer.clone(), &at);
        match (n, us.as_slice()) {
            ("map", [_, _]) => U::List(Box::new(call(self, vec![elem]))),
            ("filter", [list, _]) => {
                let r = call(self, vec![elem]);
                let wrong = match &r {
                    U::Bool | U::Other => None,
                    U::Num(_, _) => Some("a number".to_string()),
                    other => Some(type_name(other)),
                };
                if let Some(wrong) = wrong {
                    let msg = format!("`filter` needs a function returning true or false, but this returns {wrong}");
                    self.type_warn("W0203", span, msg, ctx, "this fails with E0203 when it runs");
                }
                list.clone()
            }
            ("reduce", [_, init, _]) => {
                // the accumulator's unit must survive a step to be known
                let r = call(self, vec![init.clone(), elem]);
                match (&r, init) {
                    _ if &r == init => r,
                    (U::Num(x, _), U::Num(y, _)) if x == y => U::Num(x.clone(), D::Any),
                    _ => U::Other,
                }
            }
            _ => U::Other,
        }
    }

    /// The function an argument names: an inline lambda (which sees the
    /// caller's locals), a `fn`, or a lambda assigned once at top level; with
    /// the locals it sees and the place its other names are looked up.
    fn fn_value(&mut self, f: &Expr, ctx: &Ctx) -> Option<(FnDef, HashMap<String, U>, Ctx)> {
        match &f.kind {
            ExprKind::Lambda(def) => Some(((**def).clone(), ctx.locals.clone(), ctx.with_locals(HashMap::new()))),
            ExprKind::Ident(n) if !ctx.locals.contains_key(n) => {
                if ctx
                    .world
                    .as_ref()
                    .is_some_and(|w| self.find_def(Some(w.clone()), n).is_some())
                {
                    return None;
                }
                if let Some(def) = self.fns.get(n) {
                    return Some(((**def).clone(), HashMap::new(), ctx.top_level_call()));
                }
                match self.globals.get(n).map(|g| g.kind.clone()) {
                    Some(ExprKind::Lambda(def)) => Some(((*def).clone(), HashMap::new(), ctx.top_level_call())),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The value of field `name` of a value. A list of records gives the list
    /// of that field.
    fn field_of(&mut self, u: &U, name: &str, span: Span, ctx: &Ctx) -> U {
        match u {
            U::Rec(fs) => match fs.iter().find(|(n, _)| n == name) {
                Some((_, v)) => v.clone(),
                None => {
                    let has: Vec<String> = fs.iter().map(|(n, _)| format!("`{n}`")).collect();
                    let msg = format!("this record has no field `{name}`");
                    let hint = if has.is_empty() {
                        "it has no fields; this fails with E0322 when it runs".to_string()
                    } else {
                        format!("its fields are {}; this fails with E0322 when it runs", has.join(", "))
                    };
                    self.type_warn("W0322", span, msg, ctx, &hint);
                    U::Other
                }
            },
            U::List(e) => match &**e {
                U::Rec(fs) => match fs.iter().find(|(n, _)| n == name) {
                    Some((_, v)) => U::List(Box::new(v.clone())),
                    None => U::Other,
                },
                _ => U::Other,
            },
            U::Num(_, _) | U::Str | U::Bool | U::Chance => {
                let msg = format!(
                    "a {} has no fields, so `.{name}` fails",
                    u.kind().unwrap_or("distribution")
                );
                self.type_warn("W0323", span, msg, ctx, "this fails with E0323 when it runs");
                U::Other
            }
            U::Other => U::Other,
        }
    }

    fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr, span: Span, ctx: &Ctx) -> U {
        let (ua, ub) = (self.infer(a, ctx), self.infer(b, ctx));
        // in arithmetic an uncertain comparison is a distribution of 1s and 0s
        let number = |u: U| match u {
            U::Chance => U::Num(Vec::new(), D::Dist),
            u => u,
        };
        let (ua, ub) = (number(ua), number(ub));
        let spread = ua.spread().with(ub.spread());
        // true and false count as 1 and 0 only beside a distribution
        let bool_and_point = matches!(
            (&ua, &ub),
            (U::Bool, U::Num(_, D::Point)) | (U::Num(_, D::Point), U::Bool)
        );
        if bool_and_point && !matches!(op, BinOp::Eq | BinOp::Ne) {
            let (code, what) = if op.is_comparison() {
                ("W0206", "order")
            } else {
                ("W0205", "calculate with")
            };
            let msg = format!("`{}` cannot {what} a bool and a number", op.text());
            self.type_warn(
                code,
                span,
                msg,
                ctx,
                "write `if c then 1 else 0` to count a true or false value; this fails when it runs",
            );
            return U::Other;
        }
        if let Some((code, msg, hint)) = operand_clash(op, &ua, &ub) {
            self.type_warn(code, span, msg, ctx, hint);
            return U::Other;
        }
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Rem | BinOp::FloorDiv | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if let (U::Num(x, _), U::Num(y, _)) = (&ua, &ub) {
                    if x != y && self.inferring.is_some() && (has_var(x) || has_var(y)) {
                        if let Some(eqs) = self.inferring.as_mut() {
                            eqs.push((x.clone(), y.clone()));
                        }
                        return match op {
                            // how many times one goes into the other
                            BinOp::FloorDiv => U::Num(Vec::new(), spread),
                            _ if op.is_comparison() => U::Other,
                            _ => ua.clone(),
                        };
                    }
                    if x != y {
                        let verb = match op {
                            BinOp::Add => "add",
                            BinOp::Sub => "subtract",
                            BinOp::Rem | BinOp::FloorDiv => "divide",
                            _ => "compare",
                        };
                        let msg = format!("`{}` would {verb} {} and {}", op.text(), unit_name(x), unit_name(y));
                        self.warn(
                            "W0210",
                            span,
                            msg,
                            ctx,
                            "give both sides the same unit (a plain number is not silently a quantity); this fails with E0210 when it runs",
                        );
                        return U::Other;
                    }
                }
                if op.is_comparison() {
                    return match (&ua, &ub) {
                        (U::Str, U::Str) => U::Bool,
                        _ => spread.truth(),
                    };
                }
                match (ua, ub) {
                    (U::Num(_, _), _) | (_, U::Num(_, _)) if op == BinOp::FloorDiv => U::Num(Vec::new(), spread),
                    (U::Num(x, _), _) | (_, U::Num(x, _)) => U::Num(x, spread),
                    (U::List(x), U::List(y)) => U::List(Box::new(join(*x, *y))),
                    (U::List(_), _) | (_, U::List(_)) => U::List(Box::new(U::Other)),
                    (U::Str, _) | (_, U::Str) => U::Str,
                    _ => U::Other,
                }
            }
            BinOp::Eq | BinOp::Ne => match (&ua, &ub) {
                (U::Other, _) | (_, U::Other) => U::Other,
                (U::Num(x, _), U::Num(y, _)) if has_var(x) || has_var(y) => U::Other,
                // values with different units are unequal, for certain
                (U::Num(x, _), U::Num(y, _)) if x != y => U::Bool,
                (U::Num(_, _), U::Num(_, _)) => spread.truth(),
                (U::Num(x, d), other) | (other, U::Num(x, d)) if x.is_empty() => match (d, other) {
                    (_, U::Bool) => spread.truth(),
                    (D::Point, _) => U::Bool,
                    (D::Any, _) => U::Other,
                    (D::Dist, _) => {
                        let msg = format!("`{}` cannot compare a distribution and {}", op.text(), type_name(other));
                        self.type_warn("W0205", span, msg, ctx, "this fails with E0205 when it runs");
                        U::Other
                    }
                },
                _ => U::Bool,
            },
            BinOp::Mul | BinOp::Div => match (ua, ub) {
                (U::Num(x, _), U::Num(y, _)) => U::Num(combine(&x, &y, if op == BinOp::Mul { 1 } else { -1 }), spread),
                _ => U::Other,
            },
            BinOp::Pow => match (&ua, &ub) {
                (U::Num(x, _), _) if x.is_empty() => match ub {
                    U::Num(y, _) if y.is_empty() => U::Num(Vec::new(), spread),
                    _ => U::Other,
                },
                (U::Num(x, _), U::Num(y, _)) if !y.is_empty() => {
                    let msg = format!(
                        "the exponent of {} is {}, not a plain number",
                        unit_name(x),
                        unit_name(y)
                    );
                    self.warn(
                        "W0211",
                        span,
                        msg,
                        ctx,
                        "a power of a quantity needs a plain whole-number exponent",
                    );
                    U::Other
                }
                (U::Num(x, _), _) => {
                    let n = match &b.kind {
                        ExprKind::Int(n) => Some(*n),
                        ExprKind::Unary(UnOp::Neg, inner) => match inner.kind {
                            ExprKind::Int(n) => Some(-n),
                            _ => None,
                        },
                        _ => None,
                    };
                    match n.and_then(|n| i32::try_from(n).ok()) {
                        Some(n) => U::Num(norm(x, n), ua.spread()),
                        None => U::Other,
                    }
                }
                _ => U::Other,
            },
        }
    }

    /// Infer a statement-level target in world `w`, filling a compared
    /// function's parameters from the world as the runtime does.
    fn target_in(&mut self, target: &Expr, w: &str, check_params: bool) {
        let ctx = Ctx::in_world(Some(w.to_string()));
        if let ExprKind::Ident(n) = &target.kind {
            let is_def = self.find_def(Some(w.to_string()), n).is_some() || self.metrics.contains_key(n);
            if !is_def {
                if let Some(def) = self.fns.get(n).cloned() {
                    let mut args = Vec::new();
                    for p in &def.params {
                        let found = self.find_def(Some(w.to_string()), p).is_some() || self.metrics.contains_key(p);
                        if !found && check_params && self.reported_params.insert((w.to_string(), p.clone())) {
                            self.out.push(
                                Diagnostic::warning(
                                    "W0311",
                                    format!("world `{w}` has no binding `{p}` for parameter `{p}` of `{n}`"),
                                    Some(target.span),
                                )
                                .with_hint("a function compared across worlds takes its arguments from world bindings with the same names (E0311 when it runs)"),
                            );
                        }
                        args.push(self.lookup(&ctx, p));
                    }
                    self.call_fn(&def, args, &ctx, &[]);
                    return;
                }
            }
        }
        self.infer(target, &ctx);
    }

    /// `w` named where a world is expected: report names that are certainly not worlds.
    fn world_arg(&mut self, e: &Expr) -> Option<String> {
        let ExprKind::Ident(n) = &e.kind else { return None };
        if self.worlds.contains_key(n) {
            return Some(n.clone());
        }
        let what = if self.fns.contains_key(n) {
            Some("a function")
        } else if self.metrics.contains_key(n) {
            Some("a metric")
        } else if self.bundles.contains(n) {
            Some("a bundle")
        } else {
            match self.globals.get(n).map(|g| &g.kind) {
                Some(
                    ExprKind::Int(_)
                    | ExprKind::Float(_)
                    | ExprKind::Str(_)
                    | ExprKind::Interp(_)
                    | ExprKind::Bool(_)
                    | ExprKind::List(_)
                    | ExprKind::Record(_)
                    | ExprKind::Quantity(..)
                    | ExprKind::Uncertain(..)
                    | ExprKind::Lambda(_),
                ) => Some("a plain value"),
                _ => None,
            }
        };
        if let Some(what) = what {
            if self.reported.insert((e.span.start, e.span.end)) {
                self.out.push(
                    Diagnostic::warning("W0312", format!("`{n}` is {what}, not a world"), Some(e.span))
                        .with_hint("name a world declared with `world`, or one made with `with` or `merge`"),
                );
            }
        }
        None
    }

    fn stmts(&mut self, b: &[Stmt]) {
        let ctx = Ctx::default();
        for s in b {
            match &s.kind {
                StmtKind::Expr(e)
                | StmtKind::Explain(e)
                | StmtKind::Assume(e)
                | StmtKind::Verify(e)
                | StmtKind::Show(e) => {
                    self.infer(e, &ctx);
                }
                StmtKind::Assign { value, .. } | StmtKind::UnitDef { value, .. } => {
                    self.infer(value, &ctx);
                }
                StmtKind::Return(Some(e)) => {
                    self.infer(e, &ctx);
                }
                StmtKind::Require(es) => es.iter().for_each(|e| {
                    self.infer(e, &ctx);
                }),
                StmtKind::If { cond, then, els } => {
                    self.condition(cond, &ctx, "a condition must be true or false");
                    self.stmts(&then.stmts);
                    if let Some(e) = els {
                        self.stmts(&e.stmts);
                    }
                }
                StmtKind::While { cond, body } => {
                    self.condition(cond, &ctx, "a condition must be true or false");
                    self.stmts(&body.stmts);
                }
                StmtKind::For { iter, body, .. } => {
                    self.loop_over(iter, &ctx);
                    self.stmts(&body.stmts);
                }
                StmtKind::Compare { target, worlds } => {
                    for w in worlds {
                        if let Some(w) = self.world_arg(w) {
                            self.target_in(target, &w, true);
                        }
                    }
                }
                StmtKind::ExplainChange { target, from, to, .. } => {
                    for w in [from, to] {
                        if let Some(w) = self.world_arg(w) {
                            self.target_in(target, &w, true);
                        }
                    }
                }
                StmtKind::Publish { world, .. } => {
                    self.world_arg(world);
                }
                StmtKind::ShowIn { value, unit } => {
                    let conv = Expr {
                        kind: ExprKind::As(Box::new(value.clone()), unit.clone()),
                        span: value.span,
                    };
                    self.infer(&conv, &ctx);
                }
                StmtKind::Sensitivity { target, world, by, .. } => {
                    if let Some(w) = self.world_arg(world) {
                        self.target_in(target, &w, true);
                    }
                    if let Some(b) = by {
                        self.infer(b, &ctx);
                    }
                }
                _ => {}
            }
        }
    }

    fn run(mut self, prog: &Program) -> Vec<Diagnostic> {
        let mut counts = HashMap::new();
        count_assignments(&prog.stmts, &mut counts);
        self.learn_units(prog, &counts);
        // Each world is checked for its own definitions and for the
        // inherited ones that read them, directly or through other
        // definitions and metrics. Any other inherited definition reads only
        // what the parent world reads, so it has the units it has there and
        // any warning was already given (warnings are kept once per place).
        // Checking every inherited definition in every world made a long
        // chain of worlds quadratic. A lambda written in a definition counts
        // as part of it; the body of a top-level function does not matter,
        // since it cannot read a world's names.
        let mut readers: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut note = |reader: &str, names: Names| {
                let used: HashSet<String> = names.uses.into_iter().map(|(n, _)| n).collect();
                for n in used {
                    readers.entry(n).or_default().push(reader.to_string());
                }
            };
            let all = |e: &Expr| {
                let mut names = Names {
                    clauses: true,
                    ..Names::default()
                };
                names.expr(e);
                names
            };
            for info in self.worlds.values() {
                for (name, (e, _)) in &info.defs {
                    note(name, all(e));
                }
            }
            for (name, e) in &self.metrics {
                note(name, all(e));
            }
        }
        for w in self.order.clone() {
            let parent_known = self
                .worlds
                .get(&w)
                .and_then(|i| i.parent.as_ref())
                .is_some_and(|p| self.worlds.contains_key(p));
            let mut names: Vec<String> = Vec::new();
            if parent_known {
                let own: Vec<String> = self.worlds[&w].defs.keys().cloned().collect();
                let mut seen: HashSet<String> = own.iter().cloned().collect();
                let mut todo = own;
                while let Some(n) = todo.pop() {
                    for r in readers.get(&n).into_iter().flatten() {
                        if seen.insert(r.clone()) {
                            todo.push(r.clone());
                        }
                    }
                }
                names.extend(
                    seen.into_iter()
                        .filter(|n| !self.metrics.contains_key(n) && self.find_def(Some(w.clone()), n).is_some()),
                );
            } else {
                let mut cur = Some(w.clone());
                while let Some(c) = cur {
                    let Some(info) = self.worlds.get(&c) else { break };
                    names.extend(info.defs.keys().cloned());
                    cur = info.parent.clone();
                    if names.len() > 1_000_000 {
                        break;
                    }
                }
            }
            names.sort();
            names.dedup();
            let ctx = Ctx::in_world(Some(w.clone()));
            for n in &names {
                self.lookup(&ctx, n);
            }
            let metrics: Vec<String> = self.metrics.keys().cloned().collect();
            for m in metrics {
                self.lookup(&ctx, &m);
            }
        }
        self.stmts(&prog.stmts);
        self.check_polymorphic_bodies(prog);
        self.check_uncalled_bodies();
        self.check_effects(prog);
        self.check_world_types();
        self.check_declared_effects();
        self.out
    }

    /// Follow each top-level function that the program never calls, knowing
    /// nothing of its arguments but the units they are declared with. What
    /// fails then fails for every argument.
    fn check_uncalled_bodies(&mut self) {
        let mut defs: Vec<Rc<FnDef>> = self.fns.values().cloned().collect();
        defs.extend(self.globals.values().filter_map(|e| match &e.kind {
            ExprKind::Lambda(f) => Some(f.clone()),
            _ => None,
        }));
        defs.sort_by_key(|f| f.span.start);
        for f in defs {
            if !self.followed.contains(&f.span.start) {
                self.call_fn(&f, vec![U::Other; f.params.len()], &Ctx::default(), &[]);
            }
        }
    }

    /// A function that declares its effects with `uses` may reach only those:
    /// W0604 predicts E0604 when it runs.
    fn check_declared_effects(&mut self) {
        let mut defs: Vec<(String, Rc<FnDef>)> = self.fns.iter().map(|(n, f)| (n.clone(), f.clone())).collect();
        for (n, e) in &self.globals {
            if let ExprKind::Lambda(f) = &e.kind {
                defs.push((n.clone(), f.clone()));
            }
        }
        defs.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, f) in defs {
            let Some(list) = &f.uses else { continue };
            let reached = self.effects_of_name(&name, &mut HashSet::new());
            for (kind, via) in reached {
                if list.iter().any(|e| e == kind) {
                    continue;
                }
                let declared = if list.is_empty() {
                    "`uses none`".to_string()
                } else {
                    format!("`uses {}`", list.join(", "))
                };
                let through = if via == kind {
                    String::new()
                } else {
                    format!(" through `{via}`")
                };
                let msg = format!("`{name}` declares {declared} but reaches `{kind}`{through}");
                let hint =
                    format!("add `{kind}` to the `uses` list of `{name}`; this fails with E0604 when the call runs");
                self.warn("W0604", f.span, msg, &Ctx::default(), &hint);
            }
        }
    }

    /// World types: a world's type is the record of its definitions, and an
    /// override keeps the type and unit of the definition it replaces, so
    /// that every world answers the same questions in the same terms.
    fn check_world_types(&mut self) {
        for w in self.order.clone() {
            let Some(parent) = self.worlds.get(&w).and_then(|i| i.parent.clone()) else {
                continue;
            };
            let mut own: Vec<(String, Rc<Expr>)> = self.worlds[&w]
                .defs
                .iter()
                .map(|(n, (e, _))| (n.clone(), e.clone()))
                .collect();
            own.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, expr) in own {
                // defined in this world only: nothing in the parent to compare
                if self.definers.get(&name).copied().unwrap_or(0) < 2
                    || self.find_def(Some(parent.clone()), &name).is_none()
                {
                    continue;
                }
                let was = self.lookup(&Ctx::in_world(Some(parent.clone())), &name);
                let now = self.lookup(&Ctx::in_world(Some(w.clone())), &name);
                let (Some(kw), Some(kn)) = (was.kind(), now.kind()) else {
                    continue;
                };
                let changed = match (&was, &now) {
                    (U::Num(a, _), U::Num(b, _)) => a != b,
                    _ => kw != kn,
                };
                if !changed {
                    continue;
                }
                let msg = format!(
                    "`{name}` is {} in `{parent}` but {} here",
                    type_name(&was),
                    type_name(&now)
                );
                self.warn(
                    "W0313",
                    expr.span,
                    msg,
                    &Ctx::in_world(Some(w.clone())),
                    "an override keeps the type and unit of the definition it replaces, so the worlds stay comparable; keep the unit (e.g. `do price = 12 usd`) or give the new value a new name",
                );
            }
        }
    }

    /// The effects a name's call performs: a builtin's own effect, or every
    /// effect a user function's body can reach, with the builtin it comes from.
    fn effects_of_name(&self, n: &str, seen: &mut HashSet<String>) -> Vec<(&'static str, String)> {
        let body: Option<FnDef> = if let Some(f) = self.fns.get(n) {
            Some((**f).clone())
        } else if let Some(e) = self.globals.get(n) {
            match &e.kind {
                ExprKind::Lambda(f) => Some((**f).clone()),
                _ => return Vec::new(),
            }
        } else if self.assigned.contains(n) {
            return Vec::new();
        } else {
            let kind = match n {
                "read_file" | "load_csv" | "load_json" | "load_world" => "fs_read",
                "write_file" => "fs_write",
                "random" => "random",
                "now" => "clock",
                _ => return Vec::new(),
            };
            return vec![(kind, n.to_string())];
        };
        let f = body.expect("set above");
        if !seen.insert(n.to_string()) {
            return Vec::new();
        }
        let mut names = Names::default();
        names.func(&f);
        let mut out = Vec::new();
        for (u, _) in &names.uses {
            // names the function binds itself (parameters, locals) are not calls
            if names.defined.contains(u) && u != n {
                continue;
            }
            for e in self.effects_of_name(u, seen) {
                if !out.contains(&e) {
                    out.push(e);
                }
            }
        }
        out
    }

    fn world_grants(&self, w: &str, what: &str) -> bool {
        let mut cur = Some(w.to_string());
        let mut steps = 0;
        while let Some(c) = cur {
            let Some(info) = self.worlds.get(&c) else { break };
            let ok = match what {
                "seed" => info.seed,
                "asof" => info.asof,
                cap => info.allow.contains(cap),
            };
            if ok {
                return true;
            }
            cur = info.parent.clone();
            steps += 1;
            if steps > 10_000 {
                break;
            }
        }
        false
    }

    /// Effects a world's own definitions perform that the world does not
    /// permit: W0601 predicts E0601, W0602 predicts E0602. A definition that
    /// is itself a function value is not run by being defined, so it is
    /// skipped; an intervention `do x = e` runs in the parent world.
    fn check_effects(&mut self, prog: &Program) {
        for w in self.order.clone() {
            let Some(info) = self.worlds.get(&w) else { continue };
            let mut defs: Vec<(String, Rc<Expr>, bool)> =
                info.defs.iter().map(|(n, (e, i))| (n.clone(), e.clone(), *i)).collect();
            defs.sort_by_key(|(_, e, _)| e.span.start);
            let parent = info.parent.clone();
            for (_, e, intervene) in defs {
                if matches!(e.kind, ExprKind::Lambda(_)) {
                    continue;
                }
                let at = if intervene {
                    match &parent {
                        Some(p) => p.clone(),
                        None => continue,
                    }
                } else {
                    w.clone()
                };
                self.report_effects(&e, &at);
            }
        }
        // expressions the top level evaluates inside a world
        let mut top = Names::default();
        for s in &prog.stmts {
            top.stmt(s);
        }
        for (e, w) in top.reads {
            if self.worlds.contains_key(&w) {
                self.report_effects(&e, &w);
            }
        }
    }

    /// The effects reading `u` in world `at` performs: a function held in a
    /// world definition or a metric is followed into; a plain definition is
    /// checked where it is defined; anything else is a function or builtin.
    fn reach_use(&self, u: &str, at: &str, seen: &mut HashSet<String>) -> Vec<(&'static str, String)> {
        let names = if let Some(dw) = self.find_def(Some(at.to_string()), u) {
            let Some((e, _)) = self.worlds.get(&dw).and_then(|i| i.defs.get(u)) else {
                return Vec::new();
            };
            let ExprKind::Lambda(f) = &e.kind else {
                return Vec::new();
            };
            if !seen.insert(format!("{dw}.{u}")) {
                return Vec::new();
            }
            let mut n = Names::default();
            n.func(f);
            n
        } else if let Some(m) = self.metrics.get(u).cloned() {
            if !seen.insert(format!("metric {u}")) {
                return Vec::new();
            }
            let mut n = Names::default();
            n.expr(&m);
            n
        } else {
            return self.effects_of_name(u, &mut HashSet::new());
        };
        let mut out = Vec::new();
        for (v, _) in &names.uses {
            if names.defined.contains(v) {
                continue;
            }
            for (kind, via) in self.reach_use(v, at, seen) {
                if !out.contains(&(kind, via.clone())) {
                    out.push((kind, via));
                }
            }
        }
        out
    }

    fn report_effects(&mut self, e: &Expr, at: &str) {
        let mut names = Names::default();
        names.expr(e);
        for (u, span) in names.uses {
            if names.defined.contains(&u) {
                continue;
            }
            for (kind, via) in self.reach_use(&u, at, &mut HashSet::new()) {
                let through = if via == u {
                    format!("`{u}`")
                } else {
                    format!("`{u}` (through `{via}`)")
                };
                let ctx = Ctx::in_world(Some(at.to_string()));
                match kind {
                    "random" if !self.world_grants(at, "seed") => self.warn(
                        "W0601",
                        span,
                        format!("{through} uses effect `random` without a seed"),
                        &ctx,
                        &format!("add a line `seed 42` under `world {at}:` so results are reproducible; this fails when the line runs"),
                    ),
                    "clock" if !self.world_grants(at, "asof") => self.warn(
                        "W0602",
                        span,
                        format!("{through} reads the clock with no fixed time"),
                        &ctx,
                        &format!("add a line `asof \"2026-01-01\"` under `world {at}:`; this fails when the line runs"),
                    ),
                    "fs_read" | "fs_write" if !self.world_grants(at, kind) => self.warn(
                        "W0601",
                        span,
                        format!("{through} uses effect `{kind}`, which is not permitted"),
                        &ctx,
                        &format!("worlds are isolated by default; add `allow {kind}` to `{at}` (or an ancestor) if this is intended; this fails when the line runs"),
                    ),
                    _ => {}
                }
            }
        }
    }

    fn check_polymorphic_bodies(&mut self, prog: &Program) {
        let mut defs: Vec<(String, Rc<FnDef>)> = Vec::new();
        for s in &prog.stmts {
            match &s.kind {
                StmtKind::Fn(f) => {
                    if let Some(n) = &f.name {
                        defs.push((n.clone(), Rc::new((**f).clone())));
                    }
                }
                StmtKind::Assign { name, value } => {
                    if let ExprKind::Lambda(f) = &value.kind {
                        defs.push((name.clone(), Rc::new((**f).clone())));
                    }
                }
                _ => {}
            }
        }
        for (name, f) in defs {
            let has_var = f
                .units
                .iter()
                .flatten()
                .chain(f.returns.iter())
                .any(|u| u.iter().any(|(n, _)| numeric::is_unit_var(n)));
            if !has_var {
                continue;
            }
            let args: Vec<U> = f
                .units
                .iter()
                .map(|u| match u.as_ref().and_then(|u| self.normalize(u)) {
                    Some(u) => U::Num(u, D::Any),
                    None => U::Other,
                })
                .collect();
            self.symbolic = Some(name);
            self.call_fn_with(&f, args, &Ctx::default(), HashMap::new(), &[]);
            self.symbolic = None;
        }
    }
}

/// The unit signature of each function, inferred from its body: every
/// parameter without a declared unit gets its own unit variable, and the
/// equations `+`, `-` and comparisons demand are solved. `1` is a plain
/// number; a parameter the body never uses as a number has no annotation.
/// One function's inferred units: for each parameter its unit, when one was
/// inferred; the result's unit (`list of …` for a list of quantities); and
/// whether the unit equations had a solution at all.
pub struct UnitSig {
    pub name: String,
    pub params: Vec<(String, Option<String>)>,
    pub ret: Option<String>,
    pub solved: bool,
}

/// Each function's inferred units, as text: `fn name(a: 'a, b: 1) -> 'a`.
pub fn signatures(prog: &Program) -> Vec<String> {
    unit_signatures(prog)
        .into_iter()
        .map(|s| {
            if !s.solved {
                let names: Vec<&str> = s.params.iter().map(|(p, _)| p.as_str()).collect();
                return format!("fn {}({}): units could not be inferred", s.name, names.join(", "));
            }
            let params: Vec<String> = s
                .params
                .iter()
                .map(|(p, u)| match u {
                    Some(u) => format!("{p}: {u}"),
                    None => p.clone(),
                })
                .collect();
            let ret = s.ret.map(|r| format!(" -> {r}")).unwrap_or_default();
            format!("fn {}({}){ret}", s.name, params.join(", "))
        })
        .collect()
}

pub fn unit_signatures(prog: &Program) -> Vec<UnitSig> {
    let mut u = Units::new(prog);
    let mut counts = HashMap::new();
    count_assignments(&prog.stmts, &mut counts);
    u.learn_units(prog, &counts);
    let mut defs: Vec<(String, FnDef)> = Vec::new();
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::Fn(f) => {
                if let Some(n) = &f.name {
                    defs.push((n.clone(), (**f).clone()));
                }
            }
            StmtKind::Assign { name, value } => {
                if let ExprKind::Lambda(f) = &value.kind {
                    defs.push((name.clone(), (**f).clone()));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, f) in defs {
        let args: Vec<U> = f
            .units
            .iter()
            .enumerate()
            .map(|(i, d)| match d {
                Some(d) => u.normalize(d).map(|u| U::Num(u, D::Any)).unwrap_or(U::Other),
                None => U::Num(vec![(format!("'_{i}"), 1)], D::Any),
            })
            .collect();
        u.inferring = Some(Vec::new());
        u.infer_failed = false;
        let result = u.call_fn_with(&f, args.clone(), &Ctx::default(), HashMap::new(), &[]);
        let eqs = u.inferring.take().unwrap_or_default();
        let solved = if u.infer_failed { None } else { solve_units(&eqs) };
        let Some(sol) = solved else {
            out.push(UnitSig {
                name,
                params: f.params.iter().map(|p| (p.clone(), None)).collect(),
                ret: None,
                solved: false,
            });
            continue;
        };
        // name the remaining variables 'a, 'b, … in order of appearance
        let result_unit = match &result {
            U::Num(r, _) => Some(subst(r, &sol)),
            U::List(e) => match &**e {
                U::Num(r, _) => Some(subst(r, &sol)),
                _ => None,
            },
            U::Str | U::Bool | U::Chance | U::Rec(_) | U::Other => None,
        };
        let used: HashSet<String> = eqs
            .iter()
            .flat_map(|(x, y)| x.iter().chain(y.iter()))
            .chain(result_unit.iter().flatten())
            .chain(match &result {
                U::Num(r, _) => r.iter().collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .map(|(n, _)| n.clone())
            .collect();
        let mut rename: HashMap<String, Unit> = HashMap::new();
        let mut next = b'a';
        let mut show = |unit: &Unit, rename: &mut HashMap<String, Unit>| -> String {
            for (n, _) in unit {
                if n.starts_with("'_") && !rename.contains_key(n) {
                    rename.insert(n.clone(), vec![(format!("'{}", next as char), 1)]);
                    next = next.saturating_add(1);
                }
            }
            let shown = subst(unit, rename);
            if shown.is_empty() {
                "1".to_string()
            } else {
                mundivar_syntax::printer::unit_annotation(&shown)
            }
        };
        let mut params = Vec::new();
        for (i, (p, a)) in f.params.iter().zip(&args).enumerate() {
            if let Some(d) = &f.units[i] {
                params.push((p.clone(), Some(mundivar_syntax::printer::unit_annotation(d))));
                continue;
            }
            match a {
                U::Num(x, _) if used.contains(&format!("'_{i}")) => {
                    params.push((p.clone(), Some(show(&subst(x, &sol), &mut rename))));
                }
                _ => params.push((p.clone(), None)),
            }
        }
        let ret = match (&result, &result_unit) {
            (U::List(_), Some(r)) => Some(format!("list of {}", show(r, &mut rename))),
            (_, Some(r)) => Some(show(r, &mut rename)),
            _ => None,
        };
        out.push(UnitSig {
            name,
            params,
            ret,
            solved: true,
        });
    }
    out
}

/// Run the static checks. Errors and warnings are returned together;
/// `Diagnostic::warning` distinguishes them.
/// Every name the program defines anywhere, sorted.
pub fn defined_names(prog: &Program) -> Vec<String> {
    let mut n = Names::default();
    for s in &prog.stmts {
        n.stmt(s);
    }
    let mut v: Vec<String> = n.defined.into_iter().collect();
    v.sort();
    v
}

pub fn check(prog: &Program) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut worlds: HashSet<&str> = HashSet::new();
    for s in &prog.stmts {
        if let StmtKind::World { name, parent, .. } = &s.kind {
            if let Some(p) = parent {
                if !worlds.contains(p.as_str()) {
                    out.push(
                        Diagnostic::error(
                            "E0318",
                            format!("world `{name}` derives from `{p}`, which is not declared before it"),
                            Some(s.span),
                        )
                        .with_hint("declare the parent world first"),
                    );
                }
            }
            if !worlds.insert(name) {
                out.push(Diagnostic::error(
                    "E0314",
                    format!("world `{name}` is declared twice"),
                    Some(s.span),
                ));
            }
        }
    }
    let mut n = Names::default();
    for s in &prog.stmts {
        n.stmt(s);
    }
    let mut seen = HashSet::new();
    for (name, span) in &n.uses {
        if n.defined.contains(name) || builtins::lookup(name).is_some() || !seen.insert(name.clone()) {
            continue;
        }
        out.push(
            Diagnostic::warning(
                "W0301",
                format!("`{name}` is never defined in this program"),
                Some(*span),
            )
            .with_hint("define it, or check the spelling; this will fail when the line runs"),
        );
    }
    // a name that only worlds define, read where no world is in sight: at top
    // level, or in a function written there
    for (name, span) in &n.uses_outside {
        if n.outside.contains(name)
            || !n.defined.contains(name)
            || builtins::lookup(name).is_some()
            || !seen.insert(name.clone())
        {
            continue;
        }
        out.push(
            Diagnostic::warning(
                "W0301",
                format!("`{name}` is defined only inside worlds, and this line does not run in one"),
                Some(*span),
            )
            .with_hint(format!(
                "a function reads names where it is written, not where it is called: pass `{name}` as a parameter; elsewhere write `some_world.{name}`; this fails with E0301 when it runs"
            )),
        );
    }
    out.extend(Units::new(prog).run(prog));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind of value that `builtin_needs` refuses fails with E0207 when
    /// the call runs, whatever the other arguments are.
    #[test]
    fn builtin_needs_match_the_interpreter() {
        let kinds: [(U, &[&str]); 10] = [
            (U::Num(Vec::new(), D::Point), &["2", "0.5"]),
            (U::Num(Vec::new(), D::Dist), &["normal(5, 1)"]),
            (U::Num(vec![("usd".into(), 1)], D::Point), &["(4 usd)"]),
            (U::Num(vec![("usd".into(), 1)], D::Dist), &["normal(5 usd, 1 usd)"]),
            (U::Chance, &["(normal(5, 1) > 5)"]),
            (U::Str, &["\"ab\""]),
            (U::List(Box::new(U::Other)), &["[4, 1]", "[4 usd]", "[\"a\"]", "[]"]),
            (U::Bool, &["true"]),
            (U::Rec(vec![("k".into(), U::Other)]), &["{k: 1}"]),
            (U::Other, &["(p => p)"]),
        ];
        let all: Vec<&str> = kinds.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        let mut tried = 0;
        for name in builtins::BUILTINS {
            let (lo, hi) = builtins::arity_of(name).unwrap();
            for given in lo.max(1)..=hi.min(3) {
                for at in 0..given {
                    let Some(needs) = builtin_needs(name, at, given) else {
                        continue;
                    };
                    for (kind, values) in kinds.iter().filter(|(k, _)| needs.refuses(k)) {
                        for value in *values {
                            for other in &all {
                                let args: Vec<&str> =
                                    (0..given).map(|i| if i == at { *value } else { *other }).collect();
                                let src = format!("x = {name}({})\n", args.join(", "));
                                let code = crate::run_source(&src, 0).error.map(|e| e.code);
                                // a range or a function checked before it may fail first
                                let earlier = ["E0214", "E0320", "E0210"];
                                assert!(
                                    code == Some("E0207")
                                        || ((given == 3 || *name == "lognormal")
                                            && code.is_some_and(|c| earlier.contains(&c))),
                                    "{src}{kind:?}: {code:?}"
                                );
                                tried += 1;
                                if given == 1 {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(tried > 500, "{tried}");
    }

    #[test]
    fn reports_undefined_and_bad_parent() {
        let p = mundivar_syntax::parse("world b from a:\n    x = 1\nprint(y)\n").unwrap();
        let d = check(&p);
        let codes: Vec<&str> = d.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["E0318", "W0301"]);
    }

    fn codes(src: &str) -> Vec<&'static str> {
        check(&mundivar_syntax::parse(src).unwrap())
            .iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn unit_mismatches_are_found_per_world() {
        let src = "world b:\n    price = 100 usd\n    cost = 55 usd\n    m = price - cost\nworld eu from b:\n    cost = 50 eur\n";
        let d = check(&mundivar_syntax::parse(src).unwrap());
        // the clash in `eu`, then the override that caused it
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].code, "W0210");
        assert!(d[0].message.contains("world `eu`"), "{}", d[0].message);
        assert_eq!(d[1].code, "W0313");
        // plain number against a quantity, spread with another unit, powers
        assert_eq!(codes("x = 3 usd\nshow x > 3\n"), vec!["W0210"]);
        assert_eq!(codes("d = 10 +- 2 usd\n"), vec!["W0210"]);
        assert_eq!(codes("a = (3 m) ^ (2 s)\n"), vec!["W0211"]);
        assert_eq!(codes("v = normal(1 m, 2 s)\n"), vec!["W0210"]);
    }

    #[test]
    fn units_flow_through_functions_self_reference_and_interventions() {
        // one-line functions, compared functions, `x = x * k`, `do`, and units that cancel
        let ok = "world a:\n    p = 10 usd\n    q = 3\n    area = (2 m) ^ 2\n    ratio = p / (5 usd) + 1\nworld b from a:\n    p = p * 1.1\n    do q = q + 1\nfn rev(p, q) = p * q\ncompare rev across a, b\nshow rev(1 usd, 2) + 3 usd\nshow a.area > 1 [m^2]\n";
        assert!(codes(ok).is_empty(), "{:?}", codes(ok));
        assert_eq!(codes("fn f(x) = x + 1\nshow f(2 usd)\n"), vec!["W0210"]);
        assert_eq!(
            codes("world a:\n    p = 1 usd\nworld b from a:\n    p = p + 1\n"),
            vec!["W0210"]
        );
    }

    #[test]
    fn declared_units_are_normalised_statically() {
        let ok = "unit km = 1000 m\nunit h = 3600 s\nworld a:\n    d = 1 km + 500 m\n    v = d / (2 h) as [km/h]\n    w = v + 3\n";
        assert!(codes(ok).is_empty(), "{:?}", codes(ok));
        assert_eq!(codes("unit km = 1000 m\nshow 1 km + 1 s\n"), vec!["W0210"]);
        assert_eq!(codes("unit km = 1000 m\nshow 3 s in km\n"), vec!["W0216"]);
        // a unit defined inside a block is unknown statically: no warning either way
        let unknown = "if true:\n    unit km = 1000 m\nshow 1 km + 1 m\nshow 1 km + 1 s\n";
        assert!(codes(unknown).is_empty(), "{:?}", codes(unknown));
    }

    #[test]
    fn units_flow_through_block_functions_and_lambdas() {
        let net = "fn net(p, c):\n    g = p - c\n    return g * 0.8\nworld w:\n    a = net(10 usd, 4 usd) + 1 usd\n    b = net(10 usd, 4 eur)\n";
        assert_eq!(codes(net), vec!["W0210"]);
        let lam = "double = x => x * 2\nshow double(3 usd) + 1 usd\nshow double(3 usd) + 1 eur\n";
        assert_eq!(codes(lam), vec!["W0210"]);
        // the result of a block function is known only if every return agrees
        let ret = "fn f(c):\n    if c:\n        return 1 usd\n    return 2 usd\nshow f(true) + 1 eur\n";
        assert_eq!(codes(ret), vec!["W0210"]);
        let mixed = "fn f(c):\n    if c:\n        return 1 usd\n    return 2\nshow f(true) + 1 eur\n";
        assert!(codes(mixed).is_empty(), "{:?}", codes(mixed));
        // loop-carried and branch-dependent locals are unknown, not guessed
        let lp = "fn t(xs):\n    s = 0\n    for x in xs:\n        s = s + x\n    return s\nshow t([1 usd]) + 1 eur\n";
        assert!(codes(lp).is_empty(), "{:?}", codes(lp));
        let br = "fn p(c, a):\n    if c:\n        r = a\n    else:\n        r = 2\n    return r + 1 usd\nshow p(true, 1 usd)\n";
        assert!(codes(br).is_empty(), "{:?}", codes(br));
    }

    #[test]
    fn units_flow_through_lists_and_functions_passed_as_values() {
        let ok = "xs = [1 usd, 2 usd]\nshow sum(map(xs, x => x * 2)) + 1 usd\nshow reduce(xs, 0 usd, (a, x) => a + x)\nshow len(xs) + 1\nshow sort(xs)[0] - 1 usd\n";
        assert!(codes(ok).is_empty(), "{:?}", codes(ok));
        // mixed lists, accumulators that change unit, and functions held in
        // locals are unknown rather than guessed
        let unknown = "fn total(xs) = sum(xs)\nshow total([1 usd, 2 eur]) + 1 eur\nshow reduce([1 m], 1, (a, x) => a * x) + 1 eur\nfn f(xs):\n    g = x => x\n    return map(xs, g)\nshow f([1 usd])[0] + 1 eur\n";
        assert!(codes(unknown).is_empty(), "{:?}", codes(unknown));
        // written in the call itself, the clash is certain
        assert_eq!(codes("show sum([1 usd, 2 eur]) + 1 eur\n"), vec!["W0210"]);
        // a redefined `map` is not the builtin
        assert!(codes("fn map(xs, f) = xs\nshow map([1 usd], x => x + 1 eur)\n").is_empty());
        assert_eq!(codes("show map([1 usd], x => x + 1 eur)\n"), vec!["W0210"]);
    }

    #[test]
    fn declared_units_check_calls_and_stand_in_for_unknown_arguments() {
        let pre = "unit km = 1000 m\nfn speed(d: km, t: s) -> [m/s] = d / t\n";
        assert!(codes(&format!("{pre}show speed(5 m, 2 s) + 1 [km/s]\n")).is_empty());
        assert_eq!(codes(&format!("{pre}show speed(2 s, 5 m)\n")), vec!["W0217"]);
        // a declared unit is known inside the body even when the argument is not
        let unknown = "fn pace(d: m, t) = d / t\nx = load_csv(\"f.csv\")\nshow pace(x, 2 s) + 1 usd\n";
        assert_eq!(codes(unknown), vec!["W0210"]);
        assert_eq!(codes("fn f(d: m) -> s:\n    return d\nshow f(1 m)\n"), vec!["W0217"]);
        // the declared result is used even when the body cannot be followed
        assert_eq!(
            codes("fn f(xs) -> m:\n    for x in xs:\n        return x\n    return 0 m\nshow f([]) + 1 s\n"),
            vec!["W0210"]
        );
    }

    #[test]
    fn unit_variables_are_solved_per_call() {
        let pre = "fn add(a: 'u, b: 'u) -> 'u = a + b\nfn rate(t: 'u, d: s) -> ['u/s] = t / d\n";
        assert!(codes(&format!(
            "{pre}show add(1 m, 2 m) + 1 m\nshow rate(4 usd, 2 s) + 1 [usd/s]\n"
        ))
        .is_empty());
        assert_eq!(codes(&format!("{pre}show add(1 m, 1 s)\n")), vec!["W0217"]);
        assert_eq!(codes(&format!("{pre}show rate(4 usd, 2 s) + 1 [m/s]\n")), vec!["W0210"]);
        // one known argument is enough to fix the variable
        assert_eq!(
            codes(&format!("{pre}x = load_csv(\"f.csv\")\nshow add(x, 1 m) + 1 s\n")),
            vec!["W0210"]
        );
        // with nothing known the result is unknown, never guessed
        assert!(codes(&format!("{pre}x = load_csv(\"f.csv\")\nshow add(x, x) + 1 s\n")).is_empty());
        assert_eq!(codes("fn sq(x: 'u) -> 'u = x * x\nshow sq(2 m)\n"), vec!["W0217"]);
    }

    #[test]
    fn unit_variable_bodies_are_checked_for_every_unit() {
        let good = "fn add(a: 'u, b: 'u) -> 'u = a + b\nfn rate(t: 'u, d: s) -> ['u/s] = t / d\nfn sq(x: 'u) -> 'u^2 = x * x\nfn id(x: 'u):\n    y = x\n    return y\n";
        assert!(codes(good).is_empty(), "{:?}", codes(good));
        // each of these holds only when 'u happens to be one particular unit
        assert_eq!(codes("fn f(a: 'u) -> 'u = a + 1 usd\nshow f(1 usd)\n"), vec!["W0219"]);
        assert_eq!(codes("fn f(x: 'u) -> 'u = x * x\n"), vec!["W0219"]);
        assert_eq!(codes("f = fn(x: 'u, y: 'v) -> 'u = x + y\n"), vec!["W0219"]);
        assert_eq!(codes("fn f(x: 'u):\n    t = 0\n    return t + x\n"), vec!["W0219"]);
        // a clash that does not involve a variable fails for every call
        assert_eq!(codes("fn f(x: 'u) = 1 usd + 1 eur\n"), vec!["W0210"]);
        // a real call reports its own error once, not again as W0219
        assert_eq!(codes("fn f(a: 'u) -> 'u = a + 1 usd\nshow f(1 eur)\n"), vec!["W0210"]);
    }

    #[test]
    fn world_effects_are_checked_through_functions() {
        // granted by the world or an ancestor: quiet
        let ok = "fn noisy(x) = x + random()\nworld a:\n    seed 1\n    asof \"2026-01-01\"\n    allow fs_read\nworld b from a:\n    x = noisy(1)\n    t = now()\n    s = read_file(\"f\")\n";
        assert!(codes(ok).is_empty(), "{:?}", codes(ok));
        // a stored function value does not run when defined
        assert!(codes("world a:\n    f = fn() = random()\n").is_empty());
        // a parameter that shadows a builtin is not the builtin
        assert!(codes("fn f(now) = now\nworld a:\n    x = f(1)\n").is_empty());
        // through two functions, and recursion terminates
        assert_eq!(
            codes("fn g(n) = if n > 0 then g(n - 1) else random()\nfn f() = g(3)\nworld a:\n    x = f()\n"),
            vec!["W0601"]
        );
        // an intervention runs in the parent world, which grants the seed
        assert!(codes("world a:\n    seed 1\n    x = 1\nworld b from a:\n    do x = random()\n").is_empty());
        assert_eq!(codes("world a:\n    t = now()\n"), vec!["W0602"]);
        // a metric or world-held function is followed into; granted: quiet
        assert!(codes(
            "metric m = random()\nworld a:\n    seed 1\n    x = m\nshow a.x\nshow a.m\nshow random() at a\n"
        )
        .is_empty());
        // reading a plain definition from the top level adds nothing new
        assert!(codes("world a:\n    x = 1\nshow a.x\nshow x at a\n").is_empty());
    }

    #[test]
    fn calls_with_the_wrong_number_of_arguments_are_found() {
        assert_eq!(codes("fn f(a, b) = a + b\nshow f(1)\n"), vec!["W0321"]);
        assert_eq!(codes("if true:\n    show sort()\n"), vec!["W0321"]);
        // optional and variadic arguments are accepted
        assert!(codes("show round(1.5)\nshow round(1.5, 1)\nshow max(1, 2, 3)\nprint()\n").is_empty());
        // a parameter, local or redefinition is not the builtin
        assert!(codes("fn h(len) = len(1, 2)\nshow h(x => x)\n").is_empty());
        assert!(codes("fn len(a, b) = a\nshow len(1, 2)\n").is_empty());
        // reported once even when the definition is read in several worlds
        assert_eq!(
            codes("world a:\n    x = abs()\nworld b from a:\n    y = 1\n"),
            vec!["W0321"]
        );
    }

    #[test]
    fn declared_effects_are_checked() {
        // what is declared is allowed, through helpers too; undeclared is free
        let fine = "fn roll() uses random = random()\nfn twice() uses random = roll() + roll()\nfn pure(x) uses none = x * 2\nfn free() = random()\nf = fn(x) uses none = pure(x)\nshow pure(2)\n";
        assert!(codes(fine).is_empty());
        assert_eq!(
            codes("fn twice() uses none = roll() + 1\nfn roll() = random()\n"),
            vec!["W0604"]
        );
        assert_eq!(
            codes("g = fn() uses fs_read = write_file(\"o.txt\", 1)\n"),
            vec!["W0604"]
        );
    }

    #[test]
    fn overrides_keep_their_type_and_unit() {
        let base = "unit km = 1000 m\nworld a:\n    price = 10 usd\n    d = 5 km\n    n = 2\n    rev = price * n\n";
        // a new unit, a dropped unit, a new type: each warns once, at the override
        assert_eq!(
            codes(&format!("{base}world b from a:\n    price = 9 eur\n")),
            vec!["W0313"]
        );
        assert_eq!(
            codes(&format!("{base}world b from a:\n    do price = 12\n")),
            vec!["W0313"]
        );
        // a string `n` also breaks `rev = price * n` in `b`
        assert_eq!(
            codes(&format!("{base}world b from a:\n    n = \"two\"\n")),
            vec!["W0205", "W0313"]
        );
        // the same dimension in another unit, new names, unknown values: quiet
        let fine = format!(
            "{base}world b from a:\n    d = 3000 m\n    price = 12 usd\n    extra = \"x\"\n    n = len([1, 2])\nworld c from b:\n    do n = 4\n"
        );
        assert!(codes(&fine).is_empty());
    }

    #[test]
    fn certain_type_errors_are_found() {
        assert_eq!(codes("show \"a\" + 1\n"), vec!["W0205"]);
        assert_eq!(codes("show \"a\" < 1\n"), vec!["W0206"]);
        assert_eq!(codes("if 1:\n    show 1\n"), vec!["W0203"]);
        assert_eq!(codes("for i in 3:\n    show i\n"), vec!["W0204"]);
        // what does run is quiet: joins, equality, loops over strings
        let fine = "s = \"a\" + \"b\"\nxs = [1] + [2]\nshow s == 1\nshow \"a\" < \"b\"\nfor c in s:\n    show c\nfor x in xs:\n    show x\nif len(xs) > 0:\n    show s\n";
        assert!(codes(fine).is_empty());
        // unknown values never warn
        assert!(codes("fn f(a, b) = a + b\nshow f(1, 2)\nshow f(\"x\", \"y\")\n").is_empty());
    }

    #[test]
    fn unit_signatures_are_inferred() {
        let src = "fn speed(d, t) = d / t\nfn add(x, y) = x + y\nfn area(w) = w * w\nfn pay(h) = h * 30 usd\nfn bump(p) = p + 1\nfn greet(name) = \"hi {name}\"\nfn tax(i):\n    if i <= 100:\n        return 0\n    return (i - 100) * 19%\nfn mixed(a) = a + 1 usd\nfn bad() = 1 usd + 1 eur\nfn rel(a, b) = a * b + 3 m^2\nfn idd(a: 'u) -> 'u = a\nscale = x => x * 2\n";
        let got = signatures(&mundivar_syntax::parse(src).unwrap());
        assert_eq!(
            got,
            vec![
                "fn speed(d: 'a, t: 'b) -> ['a/'b]",
                "fn add(x: 'a, y: 'a) -> 'a",
                "fn area(w: 'a) -> ['a^2]",
                "fn pay(h: 'a) -> ['a*usd]",
                "fn bump(p: 1) -> 1",
                "fn greet(name)",
                "fn tax(i: 1) -> 1",
                "fn mixed(a: usd) -> usd",
                "fn bad(): units could not be inferred",
                "fn rel(a: [m^2/'a], b: 'a) -> [m^2]",
                "fn idd(a: 'u) -> 'u",
                "fn scale(x: 'a) -> 'a",
            ]
        );
        // inference adds no warnings to the ordinary check: the one here is
        // for `bad`, which fails whenever it is called
        assert_eq!(codes(src), vec!["W0210"]);
    }

    #[test]
    fn unit_equations_are_solved_or_refused() {
        let u = |s: &[(&str, i32)]| -> Unit { s.iter().map(|(n, e)| (n.to_string(), *e)).collect() };
        // 'a^2 = m^2: every exponent divides by 2, so 'a = m
        assert!(solve_units(&[(u(&[("'a", 2)]), u(&[("m", 2)]))]).is_some());
        let sol = solve_units(&[(u(&[("'a", 1)]), u(&[("'b", 1)])), (u(&[("'b", 1)]), u(&[("usd", 1)]))]).unwrap();
        assert_eq!(subst(&u(&[("'a", 1)]), &sol), u(&[("usd", 1)]));
        // contradictions are refused
        assert!(solve_units(&[(u(&[("'a", 1)]), u(&[("usd", 1)])), (u(&[("'a", 1)]), u(&[("eur", 1)]))]).is_none());
    }

    #[test]
    fn unknown_values_never_warn() {
        // values whose units need running the program are accepted silently
        let src = "x = 1 usd\nx = 2\nshow x + 1\nworld a:\n    allow fs_read\n    r = load_csv(\"f.csv\")\n    s = sum(r.v) + 1 usd\n    t = if r == none then 1 usd else 2\n    u = t + 1\n";
        assert!(codes(src).is_empty(), "{:?}", codes(src));
    }

    #[test]
    fn compare_targets_and_world_names() {
        assert_eq!(
            codes("world a:\n    p = 1\nfn f(p, q) = p + q\ncompare f across a\n"),
            vec!["W0311"]
        );
        assert_eq!(
            codes("world a:\n    p = 1\nk = 3\nfn g(x) = x\nbundle z = [p]\ncompare p across a, k, g, z\n"),
            vec!["W0312", "W0312", "W0312"]
        );
        let ok = "world a:\n    p = 1\nb = a with p = 2\nm = merge(a, b)\ncompare p across a, b, m\nexplain p from a to b\nsensitivity p in b\n";
        assert!(codes(ok).is_empty(), "{:?}", codes(ok));
        assert_eq!(codes("k = 3\npublish k to \"f.json\"\n"), vec!["W0312"]);
        assert!(
            codes("world a:\n    p = 1\nw = load_world(\"f.json\")\npublish w to \"g.json\"\nshow w.p\n").is_empty()
        );
    }

    #[test]
    fn clean_program_has_no_findings() {
        let p = mundivar_syntax::parse(
            "world a:\n    x = 1\nfn f(x) = x + 1\ncompare f across a\nfor i in range(3):\n    print(i)\nr = from [{v: 1}] where v > 0 select w = v * 2\n",
        )
        .unwrap();
        assert!(check(&p).is_empty());
    }
}
