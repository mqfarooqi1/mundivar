//! Canonical text for expressions.
//!
//! Used for evidence records ("this value came from `price * quantity`") and
//! for semantic world identity, so the output must be deterministic and must
//! not depend on the original formatting.

use crate::ast::*;

fn prec(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Or(..) => 1,
        ExprKind::And(..) => 2,
        ExprKind::Unary(UnOp::Not, _) => 3,
        ExprKind::Binary(op, ..) => match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 4,
            BinOp::Add | BinOp::Sub => 5,
            _ => 6,
        },
        ExprKind::Unary(UnOp::Neg, _) => 7,
        ExprKind::Track(_) | ExprKind::EvalIn { .. } => 0,
        _ => 9,
    }
}

fn wrap(e: &Expr, min: u8, out: &mut String) {
    if prec(e) < min {
        out.push('(');
        write_expr(e, out);
        out.push(')');
    } else {
        write_expr(e, out);
    }
}

pub fn expr_to_string(e: &Expr) -> String {
    let mut s = String::new();
    write_expr(e, &mut s);
    s
}

fn fmt_float(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn write_expr(e: &Expr, out: &mut String) {
    match &e.kind {
        ExprKind::Int(v) => out.push_str(&v.to_string()),
        ExprKind::Float(v) => out.push_str(&fmt_float(*v)),
        ExprKind::Str(s) => {
            out.push('"');
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    c => out.push(c),
                }
            }
            out.push('"');
        }
        ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExprKind::None => out.push_str("none"),
        ExprKind::Ident(n) => out.push_str(n),
        ExprKind::List(xs) => {
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_expr(x, out);
            }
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
                write_expr(x, out);
            }
            out.push('}');
        }
        ExprKind::Unary(UnOp::Neg, a) => {
            out.push('-');
            wrap(a, 7, out);
        }
        ExprKind::Unary(UnOp::Not, a) => {
            out.push_str("not ");
            wrap(a, 3, out);
        }
        ExprKind::Binary(op, a, b) => {
            let p = prec(e);
            wrap(a, p, out);
            out.push(' ');
            out.push_str(op.text());
            out.push(' ');
            // left-associative: the right operand needs strictly higher precedence
            wrap(b, p + 1, out);
        }
        ExprKind::And(a, b) => {
            wrap(a, 2, out);
            out.push_str(" and ");
            wrap(b, 3, out);
        }
        ExprKind::Or(a, b) => {
            wrap(a, 1, out);
            out.push_str(" or ");
            wrap(b, 2, out);
        }
        ExprKind::Call(f, args) => {
            wrap(f, 9, out);
            out.push('(');
            for (i, x) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_expr(x, out);
            }
            out.push(')');
        }
        ExprKind::Index(a, i) => {
            wrap(a, 9, out);
            out.push('[');
            write_expr(i, out);
            out.push(']');
        }
        ExprKind::Field(a, name) => {
            wrap(a, 9, out);
            out.push('.');
            out.push_str(name);
        }
        ExprKind::Lambda(def) => {
            out.push_str("fn(");
            out.push_str(&def.params.join(", "));
            out.push_str(") { ... }");
        }
        ExprKind::Track(a) => {
            out.push_str("track ");
            write_expr(a, out);
        }
        ExprKind::EvalIn { expr, world } => {
            out.push_str("eval ");
            write_expr(expr, out);
            out.push_str(" in ");
            wrap(world, 9, out);
        }
        ExprKind::Fork { base, items } => {
            out.push_str("fork ");
            wrap(base, 9, out);
            out.push_str(&format!(" {{ {} items }}", items.len()));
        }
    }
}
