//! Static types: inference with type variables, without running anything.
//!
//! Mundivar is dynamically typed, so this is a *gradual* inference in the
//! Hindley–Milner style. Every expression gets a type term:
//!
//! `num bool str none list[T] {field: T, ..} fn(T, …) -> U world any`
//!
//! plus type variables. `num` is any number (an `int`, a `float`, a
//! quantity or a distribution); `bool` includes the boolean distribution a
//! comparison of uncertain numbers gives. Records are rows: a record read
//! from a CSV file is open (`{orders: num, ..}`), and reading a field of an
//! open record adds the field to its row. Top-level functions are
//! generalised (`fn first(xs: list[T]) -> T`); a world definition's type is
//! inferred in every world that inherits it.
//!
//! Where the program is dynamic, inference gives up locally instead of
//! failing: two branches of different types, a variable assigned values of
//! different types, or an operation applied to the wrong type all become
//! `any`. So a type stated here is a claim about every value the expression
//! can produce, and `any` makes none. A test checks the claims for every
//! world and top-level definition of every example and site sample against
//! `type()` at run time.
//!
//! Inference produces no warnings yet; `mundivar check` finds type mistakes
//! through its own abstract values (W0203–W0206).

use crate::builtins::BUILTINS;
use crate::check::{unit_signatures, UnitSig};
use mundivar_syntax::ast::*;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Var(u32),
    Any,
    Num,
    Bool,
    Str,
    None,
    List(Box<Ty>),
    /// fields sorted by name, and the row variable when the record is open
    Rec(Vec<(String, Ty)>, Option<u32>),
    Fn(Vec<Ty>, Box<Ty>),
    /// a world, and its name when known
    World(Option<String>),
}

impl Ty {
    /// The names `type()` can give at run time for a value of this type;
    /// `None` when the type makes no claim (a variable or `any`).
    pub fn runtime_names(&self) -> Option<&'static [&'static str]> {
        Some(match self {
            Ty::Num => &["int", "float", "quantity", "distribution"],
            Ty::Bool => &["bool", "distribution"],
            Ty::Str => &["string"],
            Ty::None => &["none"],
            Ty::List(_) => &["list"],
            Ty::Rec(..) => &["record"],
            Ty::Fn(..) => &["function"],
            Ty::World(_) => &["world"],
            Ty::Var(_) | Ty::Any => return Option::None,
        })
    }
}

/// A function's or definition's type, generalised over the variables listed.
#[derive(Clone, Debug)]
struct Scheme(Ty, Vec<u32>);

#[derive(Clone, Default)]
struct Scope {
    locals: HashMap<String, Ty>,
    world: Option<String>,
    /// inside the definition of `.0` in a world, the name means the
    /// definition it overrides, in world `.1`
    selfref: Option<(String, Option<String>)>,
}

enum WorldSrc<'a> {
    Items {
        parent: Option<String>,
        items: &'a [WorldItem],
    },
    Merge,
}

enum Item<'a> {
    Bind(&'a Expr),
    Do(&'a Expr),
}

#[derive(Clone, Default)]
struct Memo {
    schemes: HashMap<String, Scheme>,
    /// top-level functions being inferred (for recursion)
    mono: HashMap<String, Ty>,
    defs: HashMap<(String, String), Scheme>,
    busy: HashSet<(String, String)>,
}

struct Snap {
    subst: Vec<Option<Ty>>,
    memo: Memo,
}

#[derive(Default)]
struct FnState {
    ret: Option<Ty>,
    failed: Vec<String>,
}

pub struct Infer<'a> {
    subst: Vec<Option<Ty>>,
    memo: Memo,
    fns: HashMap<String, &'a FnDef>,
    worlds: HashMap<String, WorldSrc<'a>>,
    /// `find_item` answers, (world, name) -> the world whose items define it.
    /// The worlds never change after `new`; caching the whole walked path
    /// keeps a long chain of derived worlds from costing a walk per name per
    /// world.
    owners: std::cell::RefCell<HashMap<(String, String), Option<String>>>,
    metrics: HashMap<String, &'a Expr>,
    /// top-level variables: plain variables during the top-level pass,
    /// closed schemes after it
    globals: HashMap<String, Ty>,
    global_schemes: HashMap<String, Scheme>,
    top_done: bool,
}

/// Inferred types for a program.
pub struct Types {
    /// each function's signature, with units for numbers
    pub functions: Vec<(String, String)>,
    /// (world, or `None` at top level; name; type) for every definition
    pub definitions: Vec<(Option<String>, String, Ty)>,
}

fn count_assignments(stmts: &[Stmt], counts: &mut HashMap<String, usize>, for_vars: &mut Vec<String>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { name, .. } => *counts.entry(name.clone()).or_default() += 1,
            StmtKind::If { then, els, .. } => {
                count_assignments(&then.stmts, counts, for_vars);
                if let Some(e) = els {
                    count_assignments(&e.stmts, counts, for_vars);
                }
            }
            StmtKind::While { body, .. } => count_assignments(&body.stmts, counts, for_vars),
            StmtKind::For { var, body, .. } => {
                for_vars.push(var.clone());
                count_assignments(&body.stmts, counts, for_vars);
            }
            _ => {}
        }
    }
}

/// Names a function body assigns (not those of functions nested in it).
fn assigned_in(b: &Block, out: &mut Vec<String>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Assign { name, .. } => out.push(name.clone()),
            StmtKind::Fn(f) => out.extend(f.name.clone()),
            StmtKind::If { then, els, .. } => {
                assigned_in(then, out);
                if let Some(e) = els {
                    assigned_in(e, out);
                }
            }
            StmtKind::While { body, .. } => assigned_in(body, out),
            StmtKind::For { var, body, .. } => {
                out.push(var.clone());
                assigned_in(body, out);
            }
            _ => {}
        }
    }
}

impl<'a> Infer<'a> {
    fn new(prog: &'a Program) -> Infer<'a> {
        let mut counts = HashMap::new();
        let mut for_vars = Vec::new();
        count_assignments(&prog.stmts, &mut counts, &mut for_vars);
        let once = |n: &str| counts.get(n) == Some(&1);
        let mut fns = HashMap::new();
        let mut worlds = HashMap::new();
        let mut metrics = HashMap::new();
        let mut globals = HashMap::new();
        for s in &prog.stmts {
            match &s.kind {
                StmtKind::Fn(f) => {
                    if let Some(n) = &f.name {
                        fns.insert(n.clone(), &**f);
                    }
                }
                StmtKind::World { name, parent, items } => {
                    worlds.insert(
                        name.clone(),
                        WorldSrc::Items {
                            parent: parent.clone(),
                            items,
                        },
                    );
                }
                StmtKind::Metric { name, expr } => {
                    metrics.insert(name.clone(), &**expr);
                }
                StmtKind::Assign { name, value } if once(name) => match &value.kind {
                    ExprKind::Lambda(f) => {
                        fns.insert(name.clone(), &**f);
                    }
                    ExprKind::Fork { base, items } => {
                        let parent = match &base.kind {
                            ExprKind::Ident(b) => Some(b.clone()),
                            _ => Option::None,
                        };
                        worlds.insert(name.clone(), WorldSrc::Items { parent, items });
                    }
                    ExprKind::Call(f, _) if matches!(&f.kind, ExprKind::Ident(m) if m == "merge") => {
                        worlds.insert(name.clone(), WorldSrc::Merge);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for n in counts.keys().chain(for_vars.iter()) {
            if !fns.contains_key(n) && !worlds.contains_key(n) {
                globals.insert(n.clone(), Ty::Any);
            }
        }
        Infer {
            subst: Vec::new(),
            memo: Memo::default(),
            fns,
            worlds,
            owners: Default::default(),
            metrics,
            globals,
            global_schemes: HashMap::new(),
            top_done: false,
        }
    }

    // ---- terms --------------------------------------------------------

    fn fresh_id(&mut self) -> u32 {
        self.subst.push(Option::None);
        (self.subst.len() - 1) as u32
    }

    fn fresh(&mut self) -> Ty {
        Ty::Var(self.fresh_id())
    }

    fn resolve(&self, t: &Ty) -> Ty {
        let mut t = t.clone();
        while let Ty::Var(v) = t {
            match &self.subst[v as usize] {
                Some(b) => t = b.clone(),
                Option::None => break,
            }
        }
        t
    }

    fn zonk(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::List(e) => Ty::List(Box::new(self.zonk(&e))),
            Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(|p| self.zonk(p)).collect(), Box::new(self.zonk(&r))),
            Ty::Rec(fields, tail) => {
                let mut all: BTreeMap<String, Ty> = fields.into_iter().collect();
                let mut tail = tail;
                while let Some(v) = tail {
                    match &self.subst[v as usize] {
                        Some(Ty::Rec(more, t2)) => {
                            for (k, t) in more {
                                all.entry(k.clone()).or_insert_with(|| t.clone());
                            }
                            tail = *t2;
                        }
                        _ => break,
                    }
                }
                Ty::Rec(all.into_iter().map(|(k, t)| (k, self.zonk(&t))).collect(), tail)
            }
            t => t,
        }
    }

    fn free(&self, t: &Ty, out: &mut Vec<u32>) {
        match self.zonk(t) {
            Ty::Var(v) => {
                if !out.contains(&v) {
                    out.push(v)
                }
            }
            Ty::List(e) => self.free(&e, out),
            Ty::Fn(ps, r) => {
                for p in &ps {
                    self.free(p, out);
                }
                self.free(&r, out);
            }
            Ty::Rec(fields, tail) => {
                for (_, t) in &fields {
                    self.free(t, out);
                }
                if let Some(v) = tail {
                    if !out.contains(&v) {
                        out.push(v)
                    }
                }
            }
            _ => {}
        }
    }

    fn occurs(&self, v: u32, t: &Ty) -> bool {
        let mut fv = Vec::new();
        self.free(t, &mut fv);
        fv.contains(&v)
    }

    fn unify(&mut self, a: &Ty, b: &Ty) -> bool {
        let (a, b) = (self.resolve(a), self.resolve(b));
        match (&a, &b) {
            (Ty::Var(x), Ty::Var(y)) if x == y => true,
            // a variable that meets `any` becomes `any`: left free, it would
            // claim to be every type
            (Ty::Var(x), t) | (t, Ty::Var(x)) => {
                if self.occurs(*x, t) {
                    return false;
                }
                self.subst[*x as usize] = Some(t.clone());
                true
            }
            (Ty::Any, _) | (_, Ty::Any) => true,
            (Ty::Num, Ty::Num) | (Ty::Bool, Ty::Bool) | (Ty::Str, Ty::Str) | (Ty::None, Ty::None) => true,
            (Ty::World(_), Ty::World(_)) => true,
            // a world has fields, like an open record
            (Ty::World(_), Ty::Rec(_, Some(_))) | (Ty::Rec(_, Some(_)), Ty::World(_)) => true,
            (Ty::List(x), Ty::List(y)) => self.unify(x, y),
            (Ty::Fn(pa, ra), Ty::Fn(pb, rb)) => {
                pa.len() == pb.len() && pa.iter().zip(pb).all(|(x, y)| self.unify(x, y)) && self.unify(ra, rb)
            }
            (Ty::Rec(..), Ty::Rec(..)) => self.unify_rows(&a, &b),
            _ => false,
        }
    }

    fn unify_rows(&mut self, a: &Ty, b: &Ty) -> bool {
        let (Ty::Rec(fa, ta), Ty::Rec(fb, tb)) = (self.zonk(a), self.zonk(b)) else {
            return false;
        };
        for (k, t) in &fa {
            if let Some((_, u)) = fb.iter().find(|(k2, _)| k2 == k) {
                if !self.unify(t, u) {
                    return false;
                }
            }
        }
        let only = |x: &[(String, Ty)], y: &[(String, Ty)]| -> Vec<(String, Ty)> {
            x.iter()
                .filter(|(k, _)| !y.iter().any(|(k2, _)| k2 == k))
                .cloned()
                .collect()
        };
        let (only_a, only_b) = (only(&fa, &fb), only(&fb, &fa));
        match (ta, tb) {
            (Some(x), Some(y)) if x == y => only_a.is_empty() && only_b.is_empty(),
            (Option::None, Option::None) => only_a.is_empty() && only_b.is_empty(),
            (Some(x), Option::None) => {
                only_a.is_empty() && {
                    self.subst[x as usize] = Some(Ty::Rec(only_b, Option::None));
                    true
                }
            }
            (Option::None, Some(y)) => {
                only_b.is_empty() && {
                    self.subst[y as usize] = Some(Ty::Rec(only_a, Option::None));
                    true
                }
            }
            (Some(x), Some(y)) => {
                let r = self.fresh_id();
                self.subst[x as usize] = Some(Ty::Rec(only_b, Some(r)));
                self.subst[y as usize] = Some(Ty::Rec(only_a, Some(r)));
                true
            }
        }
    }

    /// Unify, or leave everything as it was and say no.
    fn fit(&mut self, a: &Ty, b: &Ty) -> bool {
        let saved = self.subst.clone();
        if self.unify(a, b) {
            return true;
        }
        let n = self.subst.len();
        self.subst = saved;
        self.subst.resize(n, Option::None);
        false
    }

    /// `a` if `b` agrees with it, else `any`.
    fn join(&mut self, a: Ty, b: &Ty) -> Ty {
        if self.fit(&a, b) {
            a
        } else {
            Ty::Any
        }
    }

    fn snap(&self) -> Snap {
        Snap {
            subst: self.subst.clone(),
            memo: self.memo.clone(),
        }
    }

    fn restore(&mut self, s: Snap) {
        // variable numbers are never reused
        let n = self.subst.len();
        self.subst = s.subst;
        self.subst.resize(n, Option::None);
        self.memo = s.memo;
    }

    /// Generalise over the variables no enclosing binding holds.
    fn generalize(&self, t: &Ty) -> Scheme {
        let t = self.zonk(t);
        let mut fixed = Vec::new();
        for g in self.globals.values() {
            self.free(g, &mut fixed);
        }
        for m in self.memo.mono.values() {
            self.free(m, &mut fixed);
        }
        let mut vars = Vec::new();
        self.free(&t, &mut vars);
        vars.retain(|v| !fixed.contains(v));
        Scheme(t, vars)
    }

    fn instantiate(&mut self, s: &Scheme) -> Ty {
        let map: HashMap<u32, u32> = s.1.iter().map(|v| (*v, self.fresh_id())).collect();
        fn go(t: &Ty, map: &HashMap<u32, u32>) -> Ty {
            match t {
                Ty::Var(v) => Ty::Var(*map.get(v).unwrap_or(v)),
                Ty::List(e) => Ty::List(Box::new(go(e, map))),
                Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(|p| go(p, map)).collect(), Box::new(go(r, map))),
                Ty::Rec(fs, tail) => Ty::Rec(
                    fs.iter().map(|(k, t)| (k.clone(), go(t, map))).collect(),
                    tail.map(|v| *map.get(&v).unwrap_or(&v)),
                ),
                t => t.clone(),
            }
        }
        go(&s.0, &map)
    }

    // ---- names --------------------------------------------------------

    fn find_item(&self, world: &str, name: &str) -> Option<(String, Item<'a>)> {
        let owner = self.owner(world, name)?;
        let Some(WorldSrc::Items { items, .. }) = self.worlds.get(&owner) else {
            return Option::None;
        };
        items.iter().rev().find_map(|it| match it {
            WorldItem::Bind { name: n, expr, .. } if n == name => Some((owner.clone(), Item::Bind(expr))),
            WorldItem::Intervene { name: n, expr, .. } if n == name => Some((owner.clone(), Item::Do(expr))),
            _ => Option::None,
        })
    }

    /// The world, from `world` up its parents, whose items define `name`;
    /// none past a merged world or after 1000 steps.
    fn owner(&self, world: &str, name: &str) -> Option<String> {
        let defines = |items: &[WorldItem], name: &str| {
            items.iter().any(
                |it| matches!(it, WorldItem::Bind { name: n, .. } | WorldItem::Intervene { name: n, .. } if n == name),
            )
        };
        let mut cur = Some(world.to_string());
        let mut path: Vec<String> = Vec::new();
        let found = loop {
            let Some(w) = cur else { break Option::None };
            if let Some(known) = self.owners.borrow().get(&(w.clone(), name.to_string())) {
                break known.clone();
            }
            if path.len() >= 1000 {
                break Option::None;
            }
            match self.worlds.get(&w) {
                Some(WorldSrc::Items { parent, items }) => {
                    if defines(items, name) {
                        break Some(w);
                    }
                    cur = parent.clone();
                    path.push(w);
                }
                _ => break Option::None,
            }
        };
        let mut owners = self.owners.borrow_mut();
        for w in path {
            owners.insert((w, name.to_string()), found.clone());
        }
        found
    }

    fn parent_of(&self, w: &str) -> Option<String> {
        match self.worlds.get(w) {
            Some(WorldSrc::Items { parent, .. }) => parent.clone(),
            _ => Option::None,
        }
    }

    /// The type of `name` read in world `world`.
    fn def_type(&mut self, world: &str, name: &str) -> Ty {
        let key = (world.to_string(), name.to_string());
        if let Some(s) = self.memo.defs.get(&key).cloned() {
            return self.instantiate(&s);
        }
        if !self.memo.busy.insert(key.clone()) {
            return Ty::Any;
        }
        let t = match self.find_item(world, name) {
            Some((owner, Item::Bind(e))) => {
                let sc = Scope {
                    locals: HashMap::new(),
                    world: Some(world.to_string()),
                    selfref: Some((name.to_string(), self.parent_of(&owner))),
                };
                self.infer(e, &sc)
            }
            Some((owner, Item::Do(e))) => {
                let sc = Scope {
                    locals: HashMap::new(),
                    world: self.parent_of(&owner),
                    selfref: Option::None,
                };
                self.infer(e, &sc)
            }
            Option::None => match self.metrics.get(name).copied() {
                Some(e) if !matches!(self.worlds.get(world), Some(WorldSrc::Merge)) => {
                    let sc = Scope {
                        locals: HashMap::new(),
                        world: Some(world.to_string()),
                        selfref: Option::None,
                    };
                    self.infer(e, &sc)
                }
                _ => Ty::Any,
            },
        };
        self.memo.busy.remove(&key);
        let scheme = self.generalize(&t);
        self.memo.defs.insert(key, scheme.clone());
        self.instantiate(&scheme)
    }

    fn fn_type(&mut self, name: &str) -> Ty {
        if let Some(s) = self.memo.schemes.get(name).cloned() {
            return self.instantiate(&s);
        }
        if let Some(t) = self.memo.mono.get(name) {
            return t.clone();
        }
        let f = self.fns[name];
        let ps = f.params.iter().map(|_| self.fresh()).collect();
        let r = self.fresh();
        let placeholder = Ty::Fn(ps, Box::new(r));
        self.memo.mono.insert(name.to_string(), placeholder.clone());
        let t = self.infer_fn(f, &Scope::default());
        let t = if self.fit(&placeholder, &t) { placeholder } else { t };
        self.memo.mono.remove(name);
        let scheme = self.generalize(&t);
        self.memo.schemes.insert(name.to_string(), scheme.clone());
        self.instantiate(&scheme)
    }

    fn world_defines(&self, sc: &Scope, name: &str) -> bool {
        match &sc.world {
            Some(w) => self.find_item(w, name).is_some() || self.metrics.contains_key(name),
            Option::None => false,
        }
    }

    fn lookup(&mut self, name: &str, sc: &Scope) -> Ty {
        if let Some(t) = sc.locals.get(name) {
            return t.clone();
        }
        if let Some((n, parent)) = &sc.selfref {
            if n == name {
                return match parent.clone() {
                    Some(p) => self.def_type(&p, name),
                    Option::None => Ty::Any,
                };
            }
        }
        if let Some(w) = sc.world.clone() {
            if self.world_defines(sc, name) {
                return self.def_type(&w, name);
            }
        }
        if self.worlds.contains_key(name) {
            return Ty::World(Some(name.to_string()));
        }
        if self.fns.contains_key(name) {
            return self.fn_type(name);
        }
        if self.top_done {
            if let Some(s) = self.global_schemes.get(name).cloned() {
                return self.instantiate(&s);
            }
        } else if let Some(t) = self.globals.get(name) {
            return t.clone();
        }
        if BUILTINS.contains(&name) {
            return self.builtin_value(name);
        }
        Ty::Any
    }

    fn is_builtin_here(&self, name: &str, sc: &Scope) -> bool {
        BUILTINS.contains(&name)
            && !sc.locals.contains_key(name)
            && !self.world_defines(sc, name)
            && !self.worlds.contains_key(name)
            && !self.fns.contains_key(name)
            && !self.globals.contains_key(name)
    }

    // ---- expressions ----------------------------------------------------

    fn infer(&mut self, e: &Expr, sc: &Scope) -> Ty {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) => Ty::Num,
            ExprKind::Str(_) | ExprKind::Interp(_) => Ty::Str,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::None => Ty::None,
            ExprKind::Ident(n) => self.lookup(n, sc),
            ExprKind::List(xs) => {
                let el = self.fresh();
                let mut agree = true;
                for x in xs {
                    let t = self.infer(x, sc);
                    if agree && !self.fit(&el, &t) {
                        agree = false;
                    }
                }
                Ty::List(Box::new(if agree { el } else { Ty::Any }))
            }
            ExprKind::Record(fields) => {
                let mut all = BTreeMap::new();
                for (k, x) in fields {
                    let t = self.infer(x, sc);
                    all.insert(k.clone(), t);
                }
                Ty::Rec(all.into_iter().collect(), Option::None)
            }
            ExprKind::Unary(UnOp::Neg, x) => {
                let t = self.infer(x, sc);
                self.fit(&t, &Ty::Num);
                Ty::Num
            }
            ExprKind::Unary(UnOp::Not, x) => {
                let t = self.infer(x, sc);
                self.fit(&t, &Ty::Bool);
                Ty::Bool
            }
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, sc),
            ExprKind::And(a, b) | ExprKind::Or(a, b) => {
                for x in [a, b] {
                    let t = self.infer(x, sc);
                    self.fit(&t, &Ty::Bool);
                }
                Ty::Bool
            }
            ExprKind::Call(f, args) => self.call(f, args, sc),
            ExprKind::Index(x, i) => {
                let tx = self.infer(x, sc);
                self.infer(i, sc);
                match self.resolve(&tx) {
                    Ty::List(t) => *t,
                    Ty::Str => Ty::Str,
                    _ => Ty::Any,
                }
            }
            ExprKind::Field(x, name) => self.field(x, name, sc),
            ExprKind::Lambda(f) => self.infer_fn(f, sc),
            ExprKind::Cond(c, a, b) => {
                let tc = self.infer(c, sc);
                self.fit(&tc, &Ty::Bool);
                let ta = self.infer(a, sc);
                let tb = self.infer(b, sc);
                self.join(ta, &tb)
            }
            ExprKind::Quantity(..) | ExprKind::As(..) | ExprKind::Uncertain(..) => Ty::Num,
            ExprKind::Track(x) => self.infer(x, sc),
            ExprKind::Fork { .. } => Ty::World(Option::None),
            ExprKind::EvalIn { expr, world } => match &world.kind {
                ExprKind::Ident(w) if self.worlds.contains_key(w) && !sc.locals.contains_key(w) => {
                    let inner = Scope {
                        locals: HashMap::new(),
                        world: Some(w.clone()),
                        selfref: Option::None,
                    };
                    self.infer(expr, &inner)
                }
                _ => Ty::Any,
            },
            ExprKind::Query(q) => {
                let ts = self.infer(&q.source, sc);
                let e = self.fresh();
                let elem = if self.fit(&ts, &Ty::List(Box::new(e.clone()))) {
                    e
                } else {
                    Ty::Any
                };
                if !q.group_by.is_empty() {
                    Ty::List(Box::new(Ty::Any))
                } else if q.select.is_empty() {
                    Ty::List(Box::new(elem))
                } else {
                    let mut names: Vec<String> = q.select.iter().map(|(n, _)| n.clone()).collect();
                    names.sort();
                    names.dedup();
                    let tail = self.fresh_id();
                    Ty::List(Box::new(Ty::Rec(
                        names.into_iter().map(|n| (n, Ty::Any)).collect(),
                        Some(tail),
                    )))
                }
            }
        }
    }

    fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr, sc: &Scope) -> Ty {
        let ta = self.infer(a, sc);
        let tb = self.infer(b, sc);
        match op {
            BinOp::Add => match (self.resolve(&ta), self.resolve(&tb)) {
                // lists of different elements concatenate into a mixed list
                (Ty::List(x), Ty::List(y)) => Ty::List(Box::new(self.join(*x, &y))),
                _ => {
                    if !self.fit(&ta, &tb) {
                        return Ty::Any;
                    }
                    match self.resolve(&ta) {
                        Ty::Num | Ty::Str | Ty::List(_) | Ty::Var(_) => ta,
                        _ => Ty::Any,
                    }
                }
            },
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::FloorDiv | BinOp::Rem | BinOp::Pow => {
                self.fit(&ta, &Ty::Num);
                self.fit(&tb, &Ty::Num);
                Ty::Num
            }
            BinOp::Eq | BinOp::Ne => Ty::Bool,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.fit(&ta, &tb);
                Ty::Bool
            }
        }
    }

    fn call(&mut self, f: &Expr, args: &[Expr], sc: &Scope) -> Ty {
        let targs: Vec<Ty> = args.iter().map(|a| self.infer(a, sc)).collect();
        if let ExprKind::Ident(n) = &f.kind {
            if self.is_builtin_here(n, sc) {
                return self.builtin_call(n, targs);
            }
        }
        let tf = self.infer(f, sc);
        let r = self.fresh();
        if self.fit(&tf, &Ty::Fn(targs, Box::new(r.clone()))) {
            r
        } else {
            Ty::Any
        }
    }

    fn field(&mut self, x: &Expr, name: &str, sc: &Scope) -> Ty {
        if let ExprKind::Ident(w) = &x.kind {
            if self.worlds.contains_key(w) && !sc.locals.contains_key(w) && !self.world_defines(sc, w) {
                return self.def_type(w, name);
            }
        }
        let tx = self.infer(x, sc);
        match self.resolve(&tx) {
            Ty::World(Some(w)) => self.def_type(&w, name),
            // a field of a list of records is the column
            Ty::List(e) => {
                let f = self.fresh();
                let tail = self.fresh_id();
                if self.fit(&e, &Ty::Rec(vec![(name.to_string(), f.clone())], Some(tail))) {
                    Ty::List(Box::new(f))
                } else {
                    Ty::Any
                }
            }
            // records as rows: a field read from a record adds it to the row
            Ty::Rec(..) => {
                let f = self.fresh();
                let tail = self.fresh_id();
                if self.fit(&tx, &Ty::Rec(vec![(name.to_string(), f.clone())], Some(tail))) {
                    f
                } else {
                    Ty::Any
                }
            }
            // an unknown value may be a record, a world or a list of records
            _ => Ty::Any,
        }
    }

    fn builtin_value(&mut self, name: &str) -> Ty {
        match name {
            "abs" | "sqrt" | "floor" | "ceil" | "magnitude" | "sd" => Ty::Fn(vec![Ty::Num], Box::new(Ty::Num)),
            "str" | "type" => Ty::Fn(vec![Ty::Any], Box::new(Ty::Str)),
            "len" => Ty::Fn(vec![Ty::Any], Box::new(Ty::Num)),
            _ => Ty::Any,
        }
    }

    fn list_of(&mut self, t: &Ty) -> Option<Ty> {
        let e = self.fresh();
        self.fit(t, &Ty::List(Box::new(e.clone()))).then_some(e)
    }

    fn builtin_call(&mut self, name: &str, args: Vec<Ty>) -> Ty {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Ty::Any);
        match name {
            "print" | "write_file" | "seed" => Ty::None,
            "abs" | "sqrt" | "floor" | "ceil" | "round" => {
                self.fit(&arg(0), &Ty::Num);
                Ty::Num
            }
            "len" | "magnitude" | "sd" | "prob" | "quantile" | "normal" | "uniform" | "triangular" | "lognormal"
            | "random" | "int" | "float" | "correlate" | "corr" => Ty::Num,
            "sum" | "mean" => {
                if matches!(args.len(), 1 | 2) {
                    self.fit(&args[0], &Ty::List(Box::new(Ty::Num)));
                }
                if let Some(start) = args.get(1) {
                    self.fit(start, &Ty::Num);
                }
                Ty::Num
            }
            "min" | "max" => {
                if args.len() == 1 {
                    return self.list_of(&args[0]).unwrap_or(Ty::Any);
                }
                let t = self.fresh();
                for a in &args {
                    if !self.fit(&t, a) {
                        return Ty::Any;
                    }
                }
                t
            }
            "range" | "samples" => Ty::List(Box::new(Ty::Num)),
            "map" => {
                let r = self.fresh();
                match self.list_of(&arg(0)) {
                    Some(e) if self.fit(&arg(1), &Ty::Fn(vec![e.clone()], Box::new(r.clone()))) => {
                        Ty::List(Box::new(r))
                    }
                    Some(_) => Ty::List(Box::new(Ty::Any)),
                    Option::None => Ty::Any,
                }
            }
            "filter" => match self.list_of(&arg(0)) {
                Some(e) => {
                    self.fit(&arg(1), &Ty::Fn(vec![e.clone()], Box::new(Ty::Bool)));
                    Ty::List(Box::new(e))
                }
                Option::None => Ty::Any,
            },
            "reduce" => {
                let acc = arg(1);
                match self.list_of(&arg(0)) {
                    Some(e) if self.fit(&arg(2), &Ty::Fn(vec![acc.clone(), e.clone()], Box::new(acc.clone()))) => acc,
                    _ => Ty::Any,
                }
            }
            "sort" | "reverse" => match self.list_of(&arg(0)) {
                Some(e) => Ty::List(Box::new(e)),
                Option::None => Ty::Any,
            },
            "push" => match self.list_of(&arg(0)) {
                Some(e) => Ty::List(Box::new(self.join(e, &arg(1)))),
                Option::None => Ty::Any,
            },
            "keys" => Ty::List(Box::new(Ty::Str)),
            "values" => Ty::List(Box::new(Ty::Any)),
            "str" | "type" | "join" | "read_file" | "semantic_id" | "unit" => Ty::Str,
            "contains" => Ty::Bool,
            "load_csv" => {
                let row = self.fresh_id();
                Ty::List(Box::new(Ty::Rec(vec![], Some(row))))
            }
            "worlds" => Ty::List(Box::new(Ty::World(Option::None))),
            "merge" | "load_world" => Ty::World(Option::None),
            _ => Ty::Any,
        }
    }

    // ---- functions and statements -------------------------------------

    /// A function's type. Each local holds one type for the whole body; a
    /// local (or the result) given values that disagree becomes `any`, and
    /// the body is inferred again.
    fn infer_fn(&mut self, f: &FnDef, outer: &Scope) -> Ty {
        let mut forced: HashSet<String> = HashSet::new();
        let mut names = Vec::new();
        assigned_in(&f.body, &mut names);
        loop {
            let snap = self.snap();
            let mut sc = Scope {
                locals: outer.locals.clone(),
                world: outer.world.clone(),
                selfref: Option::None,
            };
            let mut params = Vec::new();
            for (i, p) in f.params.iter().enumerate() {
                let t = if forced.contains(p) {
                    Ty::Any
                } else if f.units.get(i).is_some_and(Option::is_some) {
                    Ty::Num
                } else {
                    self.fresh()
                };
                sc.locals.insert(p.clone(), t.clone());
                params.push(t);
            }
            for n in &names {
                if !f.params.contains(n) {
                    let t = if forced.contains(n) { Ty::Any } else { self.fresh() };
                    sc.locals.insert(n.clone(), t);
                }
            }
            let ret = if forced.contains("@ret") {
                Ty::Any
            } else if f.returns.is_some() {
                Ty::Num
            } else {
                self.fresh()
            };
            let mut st = FnState {
                ret: Some(ret.clone()),
                failed: Vec::new(),
            };
            self.block(&f.body, &mut sc, &mut st);
            let returns_last = matches!(f.body.stmts.last().map(|s| &s.kind), Some(StmtKind::Return(_)));
            if !returns_last && !self.fit(&ret, &Ty::None) {
                st.failed.push("@ret".into());
            }
            let new: Vec<String> = st.failed.into_iter().filter(|n| !forced.contains(n)).collect();
            if new.is_empty() {
                return Ty::Fn(params, Box::new(ret));
            }
            forced.extend(new);
            self.restore(snap);
        }
    }

    fn block(&mut self, b: &Block, sc: &mut Scope, st: &mut FnState) {
        for s in &b.stmts {
            self.stmt(s, sc, st);
        }
    }

    fn assign(&mut self, name: &str, t: Ty, sc: &mut Scope, st: &mut FnState) {
        match sc.locals.get(name).cloned() {
            Some(cur) => {
                if !self.fit(&cur, &t) {
                    st.failed.push(name.to_string());
                }
            }
            Option::None => {
                sc.locals.insert(name.to_string(), t);
            }
        }
    }

    fn stmt(&mut self, s: &Stmt, sc: &mut Scope, st: &mut FnState) {
        match &s.kind {
            StmtKind::Expr(e)
            | StmtKind::Show(e)
            | StmtKind::Explain(e)
            | StmtKind::Assume(e)
            | StmtKind::Verify(e) => {
                self.infer(e, sc);
            }
            StmtKind::ShowIn { value, .. } => {
                self.infer(value, sc);
            }
            StmtKind::Assign { name, value } => {
                let t = self.infer(value, sc);
                self.assign(name, t, sc, st);
            }
            StmtKind::Fn(f) => {
                if let Some(n) = &f.name {
                    let t = self.infer_fn(f, sc);
                    self.assign(n, t, sc, st);
                }
            }
            StmtKind::Return(e) => {
                let t = match e {
                    Some(e) => self.infer(e, sc),
                    Option::None => Ty::None,
                };
                if let Some(ret) = st.ret.clone() {
                    if !self.fit(&ret, &t) {
                        st.failed.push("@ret".into());
                    }
                }
            }
            StmtKind::If { cond, then, els } => {
                let c = self.infer(cond, sc);
                self.fit(&c, &Ty::Bool);
                self.block(then, sc, st);
                if let Some(e) = els {
                    self.block(e, sc, st);
                }
            }
            StmtKind::While { cond, body } => {
                let c = self.infer(cond, sc);
                self.fit(&c, &Ty::Bool);
                self.block(body, sc, st);
            }
            StmtKind::For { var, iter, body } => {
                let ti = self.infer(iter, sc);
                let elem = self.list_of(&ti).unwrap_or(Ty::Any);
                self.assign(var, elem, sc, st);
                self.block(body, sc, st);
            }
            _ => {}
        }
    }

    /// The top level, as one flow-insensitive pass like a function body.
    fn top_level(&mut self, prog: &Program) {
        let mut forced: HashSet<String> = HashSet::new();
        let names: Vec<String> = self.globals.keys().cloned().collect();
        loop {
            let snap = self.snap();
            for n in &names {
                let t = if forced.contains(n) { Ty::Any } else { self.fresh() };
                self.globals.insert(n.clone(), t);
            }
            let mut sc = Scope {
                locals: self.globals.clone(),
                world: Option::None,
                selfref: Option::None,
            };
            let mut st = FnState::default();
            for s in &prog.stmts {
                match &s.kind {
                    StmtKind::World { .. } | StmtKind::Metric { .. } | StmtKind::Fn(_) => {}
                    StmtKind::Assign { name, .. } if !self.globals.contains_key(name) => {}
                    _ => self.stmt(s, &mut sc, &mut st),
                }
            }
            let new: Vec<String> = st.failed.into_iter().filter(|n| !forced.contains(n)).collect();
            if new.is_empty() {
                break;
            }
            forced.extend(new);
            self.restore(snap);
        }
        // close the top-level variables, then infer everything again
        // against their final types
        let closed: Vec<(String, Ty)> = self.globals.iter().map(|(n, t)| (n.clone(), self.zonk(t))).collect();
        self.globals.clear();
        for (n, t) in closed {
            let s = self.generalize(&t);
            self.global_schemes.insert(n.clone(), s);
            self.globals.insert(n, Ty::Any);
        }
        self.memo = Memo::default();
        self.top_done = true;
    }

    // ---- display ------------------------------------------------------

    fn signature(&mut self, name: &str, f: &FnDef, units: Option<&UnitSig>) -> String {
        let t = self.fn_type(name);
        let Ty::Fn(ps, r) = self.zonk(&t) else {
            return format!("fn {name}({})", f.params.join(", "));
        };
        let units = units.filter(|u| u.solved);
        let mut names = Names::default();
        let mut params = Vec::new();
        for (i, (p, t)) in f.params.iter().zip(&ps).enumerate() {
            let unit = units.and_then(|u| u.params.get(i)).and_then(|(_, u)| u.clone());
            params.push(match (t, unit) {
                (Ty::Any, _) => p.clone(),
                (Ty::Num, Some(u)) => format!("{p}: {u}"),
                (t, _) => format!("{p}: {}", names.show(t)),
            });
        }
        let unit_ret = units.and_then(|u| u.ret.clone());
        let ret = match (&*r, unit_ret) {
            (Ty::Any, _) => String::new(),
            (Ty::Num, Some(u)) if !u.starts_with("list of ") => format!(" -> {u}"),
            (Ty::List(e), Some(u)) if **e == Ty::Num && u.starts_with("list of ") => {
                format!(" -> list[{}]", &u["list of ".len()..])
            }
            (t, _) => format!(" -> {}", names.show(t)),
        };
        format!("fn {name}({}){ret}", params.join(", "))
    }
}

/// Names type variables `T`, `U`, `V`, `W`, `T1`, … in order of appearance.
#[derive(Default)]
struct Names(HashMap<u32, String>);

impl Names {
    fn name(&mut self, v: u32) -> String {
        let n = self.0.len();
        self.0
            .entry(v)
            .or_insert_with(|| match n {
                0..=3 => ["T", "U", "V", "W"][n].to_string(),
                _ => format!("T{}", n - 3),
            })
            .clone()
    }

    fn show(&mut self, t: &Ty) -> String {
        match t {
            Ty::Var(v) => self.name(*v),
            Ty::Any => "any".into(),
            Ty::Num => "num".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::None => "none".into(),
            Ty::World(_) => "world".into(),
            Ty::List(e) => format!("list[{}]", self.show(e)),
            Ty::Fn(ps, r) => {
                let ps: Vec<String> = ps.iter().map(|p| self.show(p)).collect();
                format!("fn({}) -> {}", ps.join(", "), self.show(r))
            }
            Ty::Rec(fields, tail) => {
                let mut parts: Vec<String> = fields.iter().map(|(k, t)| format!("{k}: {}", self.show(t))).collect();
                if tail.is_some() {
                    parts.push("..".into());
                }
                format!("{{{}}}", parts.join(", "))
            }
        }
    }
}

/// A type as text, with its variables named `T`, `U`, ….
pub fn type_text(t: &Ty) -> String {
    Names::default().show(t)
}

/// Infer the types of a program's functions and definitions.
pub fn infer_program(prog: &Program) -> Types {
    let mut inf = Infer::new(prog);
    inf.top_level(prog);
    let units: HashMap<String, UnitSig> = unit_signatures(prog).into_iter().map(|u| (u.name.clone(), u)).collect();
    // functions in the order they are written
    let mut fn_names: Vec<String> = Vec::new();
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::Fn(f) => fn_names.extend(f.name.clone()),
            StmtKind::Assign { name, value }
                if matches!(value.kind, ExprKind::Lambda(_)) && inf.fns.contains_key(name) =>
            {
                fn_names.push(name.clone())
            }
            _ => {}
        }
    }
    let mut functions = Vec::new();
    for n in &fn_names {
        let f = inf.fns[n.as_str()];
        functions.push((n.clone(), inf.signature(n, f, units.get(n))));
    }
    let mut definitions = Vec::new();
    let mut world_names: Vec<&String> = inf.worlds.keys().collect();
    world_names.sort();
    let world_names: Vec<String> = world_names.into_iter().cloned().collect();
    for w in &world_names {
        let mut names: Vec<String> = Vec::new();
        let mut listed: HashSet<String> = HashSet::new();
        let mut cur = Some(w.clone());
        for _ in 0..1000 {
            let Some(c) = cur else { break };
            let Some(WorldSrc::Items { parent, items }) = inf.worlds.get(&c) else {
                break;
            };
            for it in items.iter() {
                if let WorldItem::Bind { name, .. } | WorldItem::Intervene { name, .. } = it {
                    if listed.insert(name.clone()) {
                        names.push(name.clone());
                    }
                }
            }
            cur = parent.clone();
        }
        for n in names {
            let t = inf.def_type(w, &n);
            definitions.push((Some(w.clone()), n, inf.zonk(&t)));
        }
    }
    let mut globals: Vec<String> = inf.global_schemes.keys().cloned().collect();
    globals.sort();
    for g in globals {
        let s = inf.global_schemes[&g].clone();
        let t = inf.instantiate(&s);
        definitions.push((Option::None, g, inf.zonk(&t)));
    }
    Types { functions, definitions }
}

/// Each function's signature: units for numbers, types for the rest.
pub fn signatures(prog: &Program) -> Vec<String> {
    infer_program(prog).functions.into_iter().map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sigs(src: &str) -> Vec<String> {
        signatures(&mundivar_syntax::parse(src).unwrap())
    }

    fn def(src: &str, world: Option<&str>, name: &str) -> String {
        let t = infer_program(&mundivar_syntax::parse(src).unwrap());
        let (_, _, ty) = t
            .definitions
            .iter()
            .find(|(w, n, _)| w.as_deref() == world && n == name)
            .unwrap_or_else(|| panic!("no {name}"));
        type_text(ty)
    }

    #[test]
    fn functions_get_type_variables() {
        assert_eq!(
            sigs("fn first(xs) = xs[0]\nfn id(x) = x\nfn pair(a, b) = [a, b]\nfn add(a, b) = a + b\n"),
            [
                // `xs` may be a string as well as a list: no claim
                "fn first(xs: T)",
                "fn id(x: T) -> T",
                "fn pair(a: T, b: T) -> list[T]",
                "fn add(a: T, b: T) -> T",
            ]
        );
    }

    #[test]
    fn numbers_show_their_units() {
        assert_eq!(
            sigs("fn speed(d, t) = d / t\nfn greet(name) = \"hi \" + name\nfn pos(x) = x > 0\n"),
            [
                "fn speed(d: 'a, t: 'b) -> ['a/'b]",
                "fn greet(name: str) -> str",
                // compared with a plain 0, so a plain number
                "fn pos(x: 1) -> bool",
            ]
        );
    }

    #[test]
    fn higher_order_functions_and_builtins() {
        assert_eq!(
            sigs("fn twice(f, x) = f(f(x))\nfn lengths(xs) = map(xs, fn(s) = len(s))\nfn total(xs) = reduce(xs, 0, fn(a, x) = a + x)\n"),
            [
                "fn twice(f: fn(T) -> T, x: T) -> T",
                "fn lengths(xs: list[T]) -> list[1]",
                "fn total(xs: list[num]) -> 1",
            ]
        );
        assert_eq!(sigs("fn size(x) = abs(x)\n"), ["fn size(x: 1) -> 1"]);
    }

    #[test]
    fn disagreement_becomes_any_not_an_error() {
        assert_eq!(
            sigs("fn pick(c, a) = if c then a else \"none\"\nfn grow(x):\n    y = 1\n    y = \"one\"\n    return x\n"),
            ["fn pick(c: bool, a: str) -> str", "fn grow(x: T) -> T"]
        );
        let src = "fn sign(x):\n    if x > 0:\n        return 1\n    return \"neg\"\n";
        assert_eq!(sigs(src), ["fn sign(x: 1)"]);
    }

    #[test]
    fn world_definitions_and_rows() {
        let src = "world a:\n    rows = [{n: 1, s: \"x\"}, {n: 2, s: \"y\"}]\n    ns = rows.n\n    first = rows[0].s\n    flag = ns[0] > 1\nworld b from a:\n    rows = []\n";
        assert_eq!(def(src, Some("a"), "rows"), "list[{n: num, s: str}]");
        assert_eq!(def(src, Some("a"), "ns"), "list[num]");
        assert_eq!(def(src, Some("a"), "first"), "str");
        assert_eq!(def(src, Some("a"), "flag"), "bool");
        assert_eq!(
            def(src, Some("b"), "first"),
            "any",
            "an empty list gives no element type"
        );
        let csv = "world d:\n    allow fs_read\n    rows = load_csv(\"x.csv\")\n    total = sum(rows.orders)\n";
        assert_eq!(def(csv, Some("d"), "rows"), "list[{..}]", "rows of unknown fields");
        assert_eq!(def(csv, Some("d"), "total"), "num");
        let read = "r = {a: 1}\nf = fn(x) = x.b\ng = {a: 1, b: \"s\"}.b\n";
        assert_eq!(def(read, None, "g"), "str");
    }

    #[test]
    fn overrides_and_self_reference() {
        let src = "world a:\n    x = 1\n    label = \"x is {x}\"\nworld b from a:\n    x = x * 2\nworld c from a:\n    x = \"text\"\n";
        assert_eq!(def(src, Some("b"), "x"), "num");
        assert_eq!(def(src, Some("c"), "x"), "str");
        assert_eq!(def(src, Some("c"), "label"), "str");
    }

    #[test]
    fn top_level_variables_join_their_assignments() {
        let src = "x = 1\nx = x + 1\ny = 1\ny = \"s\"\nfor i in [1, 2]:\n    z = i\n";
        assert_eq!(def(src, None, "x"), "num");
        assert_eq!(def(src, None, "y"), "any");
        assert_eq!(def(src, None, "z"), "num");
    }
}
