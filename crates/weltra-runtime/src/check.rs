//! Static checks run by `weltra check` without executing the program.
//!
//! These are deliberately conservative: a name is reported only when it is
//! never defined *anywhere* in the program (not as a variable, parameter,
//! function, world, world binding, metric, group, loop variable or builtin).
//! Scoping mistakes that this whole-program view cannot see are still caught
//! at run time (E0301). Unknown parent worlds and duplicate worlds are errors.

use crate::builtins;
use std::collections::HashSet;
use weltra_syntax::ast::{Block, Expr, ExprKind, FnDef, Program, Stmt, StmtKind, StrPart, WorldItem};
use weltra_syntax::Diagnostic;

#[derive(Default)]
struct Names {
    defined: HashSet<String>,
    uses: Vec<(String, weltra_syntax::Span)>,
}

impl Names {
    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Ident(n) => self.uses.push((n.clone(), e.span)),
            ExprKind::List(xs) => xs.iter().for_each(|x| self.expr(x)),
            ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| self.expr(x)),
            ExprKind::Unary(_, a) | ExprKind::Track(a) | ExprKind::Field(a, _) | ExprKind::Quantity(a, _) => {
                self.expr(a)
            }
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
            ExprKind::Query(q) => self.expr(&q.source),
            ExprKind::Binary(_, a, b) | ExprKind::And(a, b) | ExprKind::Or(a, b) | ExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call(f, args) => {
                self.expr(f);
                args.iter().for_each(|x| self.expr(x));
            }
            ExprKind::EvalIn { expr, world } => {
                self.expr(expr);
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
    }

    fn func(&mut self, f: &FnDef) {
        if let Some(n) = &f.name {
            self.defined.insert(n.clone());
        }
        self.defined.extend(f.params.iter().cloned());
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
            | StmtKind::Show(e) => self.expr(e),
            StmtKind::Assign { name, value } => {
                self.defined.insert(name.clone());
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
                self.defined.insert(var.clone());
                self.expr(iter);
                self.block(body);
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::World { name, items, .. } => {
                self.defined.insert(name.clone());
                self.items(items);
            }
            StmtKind::Metric { name, expr } => {
                self.defined.insert(name.clone());
                self.expr(expr);
            }
            StmtKind::Group { name, .. } => {
                self.defined.insert(name.clone());
            }
            StmtKind::Compare { target, worlds } => {
                self.expr(target);
                worlds.iter().for_each(|w| self.expr(w));
            }
            StmtKind::ExplainChange { target, from, to, .. } => {
                self.expr(target);
                self.expr(from);
                self.expr(to);
            }
            StmtKind::Require(es) => es.iter().for_each(|e| self.expr(e)),
            StmtKind::Sensitivity { target, world, by } => {
                self.expr(target);
                self.expr(world);
                by.iter().for_each(|b| self.expr(b));
            }
        }
    }
}

/// Run the static checks. Errors and warnings are returned together;
/// `Diagnostic::warning` distinguishes them.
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_undefined_and_bad_parent() {
        let p = weltra_syntax::parse("world b from a:\n    x = 1\nprint(y)\n").unwrap();
        let d = check(&p);
        let codes: Vec<&str> = d.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["E0318", "W0301"]);
    }

    #[test]
    fn clean_program_has_no_findings() {
        let p = weltra_syntax::parse(
            "world a:\n    x = 1\nfn f(x) = x + 1\ncompare f across a\nfor i in range(3):\n    print(i)\nr = from [{v: 1}] where v > 0 select w = v * 2\n",
        )
        .unwrap();
        assert!(check(&p).is_empty());
    }
}
