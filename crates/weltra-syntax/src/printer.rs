//! Canonical text for expressions.
//!
//! Used for evidence records ("this value came from `price * quantity`") and
//! for semantic world identity, so the output must be deterministic and must
//! not depend on the original formatting.

use crate::ast::*;

fn prec(e: &Expr) -> u8 {
    match &e.kind {
        // a query ends in an open clause (`limit 2`), so it is wrapped wherever it is an operand
        ExprKind::Lambda(_) | ExprKind::Cond(..) | ExprKind::Query(_) => 0,
        ExprKind::EvalIn { .. } => 1,
        ExprKind::Fork { .. } => 2,
        ExprKind::Track(_) => 3,
        ExprKind::Or(..) => 4,
        ExprKind::And(..) => 5,
        ExprKind::Unary(UnOp::Not, _) => 6,
        ExprKind::Binary(op, ..) if op.is_comparison() => 7,
        ExprKind::Uncertain(..) | ExprKind::As(..) => 8,
        ExprKind::Binary(BinOp::Add | BinOp::Sub, ..) => 9,
        ExprKind::Binary(BinOp::Pow, ..) => 12,
        ExprKind::Binary(..) => 10,
        ExprKind::Unary(UnOp::Neg, _) => 11,
        ExprKind::Quantity(..) => 13,
        _ => 14,
    }
}

/// Writes expressions. With the program's source, numbers and strings are
/// copied as written (`18_000`, `19%`, escapes) and `fn(...)` functions keep
/// that form; without it, the canonical text used for evidence and identity.
pub struct Printer<'a> {
    src: Option<&'a str>,
}

impl<'a> Printer<'a> {
    pub fn canonical() -> Self {
        Printer { src: None }
    }

    pub fn with_source(src: &'a str) -> Self {
        Printer { src: Some(src) }
    }

    pub fn expr(&self, e: &Expr) -> String {
        let mut s = String::new();
        self.write_expr(e, &mut s);
        s
    }

    /// The literal's text as written, when the source is known.
    fn verbatim(&self, e: &Expr) -> Option<&'a str> {
        let src = self.src?;
        let t = src.get(e.span.start..e.span.end)?;
        let ok = match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) => t.starts_with(|c: char| c.is_ascii_digit() || c == '.'),
            ExprKind::Str(_) | ExprKind::Interp(_) => t.len() >= 2 && t.starts_with('"') && t.ends_with('"'),
            _ => false,
        };
        ok.then_some(t)
    }

    /// Whether this anonymous function was written `fn(...) = e`.
    fn written_as_fn(&self, def: &FnDef) -> bool {
        self.src
            .and_then(|s| s.get(def.span.start..))
            .is_some_and(|t| t.starts_with("fn"))
    }

    fn wrap(&self, e: &Expr, min: u8, out: &mut String) {
        if prec(e) < min {
            out.push('(');
            self.write_expr(e, out);
            out.push(')');
        } else {
            self.write_expr(e, out);
        }
    }

    fn fmt_float(v: f64) -> String {
        if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
            format!("{v:.1}")
        } else {
            format!("{v}")
        }
    }

    fn write_str_lit(s: &str, out: &mut String) {
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '{' => out.push_str("{{"),
                '}' => out.push_str("}}"),
                c => out.push(c),
            }
        }
    }

    fn write_items(&self, items: &[WorldItem], out: &mut String) {
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            match it {
                WorldItem::Bind { name, expr, .. } => {
                    out.push_str(name);
                    out.push_str(" = ");
                    self.write_expr(expr, out);
                }
                WorldItem::Intervene { name, expr, .. } => {
                    out.push_str("do ");
                    out.push_str(name);
                    out.push_str(" = ");
                    self.write_expr(expr, out);
                }
                WorldItem::Assume(e) => {
                    out.push_str("assume ");
                    self.write_expr(e, out);
                }
                WorldItem::Allow(caps, _) => {
                    out.push_str("allow ");
                    out.push_str(&caps.join(", "));
                }
                WorldItem::Asof(e) => {
                    out.push_str("asof ");
                    self.write_expr(e, out);
                }
                WorldItem::Seed(e) => {
                    out.push_str("seed ");
                    self.write_expr(e, out);
                }
            }
        }
    }

    fn write_list(&self, xs: &[Expr], out: &mut String) {
        for (i, x) in xs.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            self.write_expr(x, out);
        }
    }

    fn write_expr(&self, e: &Expr, out: &mut String) {
        if let Some(t) = self.verbatim(e) {
            out.push_str(t);
            return;
        }
        match &e.kind {
            ExprKind::Int(v) => out.push_str(&v.to_string()),
            ExprKind::Float(v) => out.push_str(&Self::fmt_float(*v)),
            ExprKind::Str(s) => {
                out.push('"');
                Self::write_str_lit(s, out);
                out.push('"');
            }
            ExprKind::Interp(parts) => {
                out.push('"');
                for p in parts {
                    match p {
                        StrPart::Lit(s) => Self::write_str_lit(s, out),
                        StrPart::Expr(x) => {
                            out.push('{');
                            self.write_expr(x, out);
                            out.push('}');
                        }
                    }
                }
                out.push('"');
            }
            ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            ExprKind::None => out.push_str("none"),
            ExprKind::Ident(n) => out.push_str(n),
            ExprKind::List(xs) => {
                out.push('[');
                self.write_list(xs, out);
                out.push(']');
            }
            ExprKind::Record(fs) => {
                out.push('{');
                for (i, (k, x)) in fs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(k);
                    out.push_str(": ");
                    self.write_expr(x, out);
                }
                out.push('}');
            }
            ExprKind::Unary(UnOp::Neg, a) => {
                out.push('-');
                self.wrap(a, 11, out);
            }
            ExprKind::Unary(UnOp::Not, a) => {
                out.push_str("not ");
                self.wrap(a, 6, out);
            }
            ExprKind::Binary(BinOp::Pow, a, b) => {
                // right-associative
                self.wrap(a, 13, out);
                out.push_str(" ^ ");
                self.wrap(b, 11, out);
            }
            ExprKind::Binary(op, a, b) => {
                let p = prec(e);
                self.wrap(a, p, out);
                out.push(' ');
                out.push_str(op.text());
                out.push(' ');
                // left-associative: the right operand needs strictly higher precedence
                self.wrap(b, p + 1, out);
            }
            ExprKind::Uncertain(a, b) => {
                self.wrap(a, 9, out);
                out.push_str(" +- ");
                self.wrap(b, 9, out);
            }
            ExprKind::As(v, unit) => {
                self.wrap(v, 8, out);
                out.push_str(" as ");
                let text = unit_text(unit);
                if unit.len() == 1 && unit[0].1 == 1 {
                    out.push_str(&text);
                } else {
                    out.push('[');
                    out.push_str(&text);
                    out.push(']');
                }
            }
            ExprKind::Quantity(v, unit) => {
                self.write_expr(v, out);
                out.push(' ');
                let text = unit_text(unit);
                if unit.len() == 1 {
                    out.push_str(&text);
                } else {
                    out.push('[');
                    out.push_str(&text);
                    out.push(']');
                }
            }
            ExprKind::And(a, b) => {
                self.wrap(a, 5, out);
                out.push_str(" and ");
                self.wrap(b, 6, out);
            }
            ExprKind::Or(a, b) => {
                self.wrap(a, 4, out);
                out.push_str(" or ");
                self.wrap(b, 5, out);
            }
            ExprKind::Cond(c, a, b) => {
                out.push_str("if ");
                self.write_expr(c, out);
                out.push_str(" then ");
                self.write_expr(a, out);
                out.push_str(" else ");
                self.write_expr(b, out);
            }
            ExprKind::Call(f, args) => {
                self.wrap(f, 14, out);
                out.push('(');
                self.write_list(args, out);
                out.push(')');
            }
            ExprKind::Index(a, i) => {
                self.wrap(a, 14, out);
                out.push('[');
                self.write_expr(i, out);
                out.push(']');
            }
            ExprKind::Field(a, name) => {
                self.wrap(a, 14, out);
                out.push('.');
                out.push_str(name);
            }
            ExprKind::Lambda(def)
                if def.returns.is_some()
                    || def.uses.is_some()
                    || def.units.iter().any(Option::is_some)
                    || self.written_as_fn(def) =>
            {
                // annotated: only the `fn(...)` form can carry the units
                let params: Vec<String> = def
                    .params
                    .iter()
                    .zip(&def.units)
                    .map(|(p, u)| match u {
                        Some(u) => format!("{p}: {}", unit_annotation(u)),
                        None => p.clone(),
                    })
                    .collect();
                out.push_str(&format!("fn({})", params.join(", ")));
                if let Some(r) = &def.returns {
                    out.push_str(&format!(" -> {}", unit_annotation(r)));
                }
                match def.uses.as_deref() {
                    Some([]) => out.push_str(" uses none"),
                    Some(list) => out.push_str(&format!(" uses {}", list.join(", "))),
                    None => {}
                }
                out.push_str(" = ");
                match def.body.stmts.as_slice() {
                    [Stmt {
                        kind: StmtKind::Return(Some(x)),
                        ..
                    }] => self.write_expr(x, out),
                    stmts => out.push_str(&format!("<block of {} statements>", stmts.len())),
                }
            }
            ExprKind::Lambda(def) => {
                if def.params.len() == 1 {
                    out.push_str(&def.params[0]);
                } else {
                    out.push('(');
                    out.push_str(&def.params.join(", "));
                    out.push(')');
                }
                out.push_str(" => ");
                match def.body.stmts.as_slice() {
                    [Stmt {
                        kind: StmtKind::Return(Some(x)),
                        ..
                    }] => self.write_expr(x, out),
                    stmts => out.push_str(&format!("<block of {} statements>", stmts.len())),
                }
            }
            ExprKind::Track(a) => {
                out.push_str("track ");
                self.wrap(a, 4, out);
            }
            ExprKind::EvalIn { expr, world } => {
                self.wrap(expr, 2, out);
                out.push_str(" at ");
                self.wrap(world, 2, out);
            }
            ExprKind::Fork { base, items } => {
                self.wrap(base, 3, out);
                out.push_str(" with ");
                self.write_items(items, out);
            }
            ExprKind::Query(q) => {
                out.push_str("from ");
                self.write_expr(&q.source, out);
                if let Some(f) = &q.filter {
                    out.push_str(" where ");
                    self.write_expr(f, out);
                }
                if !q.group_by.is_empty() {
                    out.push_str(" group by ");
                    out.push_str(&q.group_by.join(", "));
                }
                if !q.select.is_empty() {
                    out.push_str(" select ");
                    for (i, (n, x)) in q.select.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        if !matches!(&x.kind, ExprKind::Ident(id) if id == n) {
                            out.push_str(n);
                            out.push_str(" = ");
                        }
                        self.write_expr(x, out);
                    }
                }
                if !q.order_by.is_empty() {
                    out.push_str(" order by ");
                    for (i, (x, desc)) in q.order_by.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        self.write_expr(x, out);
                        if *desc {
                            out.push_str(" desc");
                        }
                    }
                }
                if let Some(l) = &q.limit {
                    out.push_str(" limit ");
                    self.write_expr(l, out);
                }
            }
        }
    }
}

pub fn expr_to_string(e: &Expr) -> String {
    Printer::canonical().expr(e)
}

/// A unit as written after `:` or `->`: a bare name, or brackets otherwise.
pub fn unit_annotation(u: &Unit) -> String {
    match u.as_slice() {
        [(n, 1)] => n.clone(),
        _ => format!("[{}]", unit_text(u)),
    }
}
