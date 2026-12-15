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
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(String),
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
    /// `track e`: evaluate `e` and keep its evidence.
    Track(Box<Expr>),
    /// `fork base { ... }`: a new world derived from `base`.
    Fork {
        base: Box<Expr>,
        items: Vec<WorldItem>,
    },
    /// `eval e in w`: evaluate `e` with free names resolved in world `w`.
    EvalIn {
        expr: Box<Expr>,
        world: Box<Expr>,
    },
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

/// One entry inside `world name { ... }` or `fork base { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldItem {
    /// `name = expr`: a lazy definition, re-evaluated in every world that
    /// inherits it (spreadsheet semantics).
    Bind {
        name: String,
        expr: Rc<Expr>,
        span: Span,
    },
    /// `intervene name = expr`: `expr` is evaluated once, in the parent
    /// world, and the result replaces the definition (a do-style intervention).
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
    Assume(Expr),
    Verify(Expr),
    Require(Vec<Expr>),
    Show(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub stmts: Vec<Stmt>,
}

/// Every identifier read by `e`, in order of appearance (lambda bodies included).
pub fn free_idents(e: &Expr, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Ident(n) => out.push(n.clone()),
        ExprKind::List(xs) => xs.iter().for_each(|x| free_idents(x, out)),
        ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| free_idents(x, out)),
        ExprKind::Unary(_, a) | ExprKind::Track(a) | ExprKind::Field(a, _) => free_idents(a, out),
        ExprKind::Binary(_, a, b) | ExprKind::And(a, b) | ExprKind::Or(a, b) | ExprKind::Index(a, b) => {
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
        ExprKind::Lambda(_) => {}
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => {}
    }
}
