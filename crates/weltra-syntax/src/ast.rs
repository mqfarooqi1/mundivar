//! Abstract syntax tree.

use crate::diag::Span;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::FloorDiv => "//",
            BinOp::Rem => "%",
            BinOp::Pow => "^",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

/// A unit of measure as a product of named base units with integer
/// exponents, e.g. `m/s^2` is `[("m", 1), ("s", -2)]`. Sorted by name.
pub type Unit = Vec<(String, i32)>;

/// One piece of an interpolated string `"profit is {p} usd"`.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(String),
    /// A string with `{expr}` holes.
    Interp(Vec<StrPart>),
    Bool(bool),
    None,
    Ident(String),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    Lambda(Rc<FnDef>),
    /// `if c then a else b`
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `100 usd`, `9.8 [m/s^2]`: a value with a unit of measure.
    Quantity(Box<Expr>, Unit),
    /// `d as km`: the magnitude of `d` expressed in a unit, as a plain number.
    As(Box<Expr>, Unit),
    /// `mean +- sd`: a normally distributed uncertain value.
    Uncertain(Box<Expr>, Box<Expr>),
    /// `track e`: evaluate `e` and keep its evidence.
    Track(Box<Expr>),
    /// `base with x = 1, y = 2`: a new world derived from `base`.
    Fork {
        base: Box<Expr>,
        items: Vec<WorldItem>,
    },
    /// `e at w`: evaluate `e` with free names resolved in world `w`.
    EvalIn {
        expr: Box<Expr>,
        world: Box<Expr>,
    },
    /// `from rows where ... select ... order by ... limit n`
    Query(Box<Query>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub source: Expr,
    pub filter: Option<Expr>,
    pub group_by: Vec<String>,
    /// `(output name, expression)`; empty means "keep the whole row".
    pub select: Vec<(String, Expr)>,
    /// `(expression, descending)`
    pub order_by: Vec<(Expr, bool)>,
    pub limit: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    pub name: Option<String>,
    pub params: Vec<String>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
}

/// One entry inside `world name: ...` or `base with ...`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldItem {
    /// `name = expr`: a lazy definition, re-evaluated in every world that
    /// inherits it (spreadsheet semantics).
    Bind {
        name: String,
        expr: Rc<Expr>,
        span: Span,
    },
    /// `do name = expr`: `expr` is evaluated once, in the parent world, and
    /// the result replaces the definition (Pearl's do-operator, in-program).
    Intervene {
        name: String,
        expr: Rc<Expr>,
        span: Span,
    },
    Assume(Rc<Expr>),
    Allow(Vec<String>, Span),
    Asof(Rc<Expr>),
    Seed(Rc<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    Assign {
        name: String,
        value: Expr,
    },
    Fn(Rc<FnDef>),
    Return(Option<Expr>),
    If {
        cond: Expr,
        then: Block,
        els: Option<Block>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    For {
        var: String,
        iter: Expr,
        body: Block,
    },
    Break,
    Continue,
    World {
        name: String,
        parent: Option<String>,
        items: Vec<WorldItem>,
    },
    Metric {
        name: String,
        expr: Rc<Expr>,
    },
    /// `bundle pricing = [price, discount]`: names attributed together.
    Group {
        name: String,
        members: Vec<String>,
    },
    Compare {
        target: Expr,
        worlds: Vec<Expr>,
    },
    Explain(Expr),
    ExplainChange {
        target: Expr,
        from: Expr,
        to: Expr,
        attribute: Option<Vec<String>>,
    },
    /// `sensitivity t in w by 10%`
    Sensitivity {
        target: Expr,
        world: Expr,
        by: Option<Expr>,
    },
    /// `unit km = 1000 m`: a unit defined by its size in other units.
    UnitDef {
        name: String,
        value: Expr,
    },
    Assume(Expr),
    Verify(Expr),
    Require(Vec<Expr>),
    Show(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub stmts: Vec<Stmt>,
}

/// Every identifier read by `e`, in order of appearance (lambda bodies and
/// query clauses excluded: they introduce their own names).
pub fn free_idents(e: &Expr, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Ident(n) => out.push(n.clone()),
        ExprKind::List(xs) => xs.iter().for_each(|x| free_idents(x, out)),
        ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| free_idents(x, out)),
        ExprKind::Interp(parts) => parts.iter().for_each(|p| {
            if let StrPart::Expr(x) = p {
                free_idents(x, out)
            }
        }),
        ExprKind::Unary(_, a)
        | ExprKind::Track(a)
        | ExprKind::Field(a, _)
        | ExprKind::Quantity(a, _)
        | ExprKind::As(a, _) => free_idents(a, out),
        ExprKind::Binary(_, a, b)
        | ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Index(a, b)
        | ExprKind::Uncertain(a, b) => {
            free_idents(a, out);
            free_idents(b, out);
        }
        ExprKind::Cond(c, a, b) => {
            free_idents(c, out);
            free_idents(a, out);
            free_idents(b, out);
        }
        ExprKind::Call(f, args) => {
            free_idents(f, out);
            args.iter().for_each(|x| free_idents(x, out));
        }
        ExprKind::EvalIn { expr, world } => {
            free_idents(expr, out);
            free_idents(world, out);
        }
        ExprKind::Fork { base, .. } => free_idents(base, out),
        ExprKind::Query(q) => free_idents(&q.source, out),
        ExprKind::Lambda(_) => {}
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => {}
    }
}

/// Render a unit in conventional form: `usd`, `m/s^2`, `kg*m/s^2`.
pub fn unit_text(u: &[(String, i32)]) -> String {
    let fmt = |n: &str, e: i32| if e == 1 { n.to_string() } else { format!("{n}^{e}") };
    let num: Vec<String> = u.iter().filter(|(_, e)| *e > 0).map(|(n, e)| fmt(n, *e)).collect();
    let den: Vec<String> = u.iter().filter(|(_, e)| *e < 0).map(|(n, e)| fmt(n, -e)).collect();
    match (num.is_empty(), den.is_empty()) {
        (true, true) => String::new(),
        (false, true) => num.join("*"),
        (true, false) => format!("1/{}", den.join("/")),
        (false, false) => format!("{}/{}", num.join("*"), den.join("/")),
    }
}
