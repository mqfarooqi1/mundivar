//! Recursive-descent parser.
//!
//! Statements end at a newline, a `;`, a closing `}` or end of input.
//! Inside an expression, newlines are insignificant except that a `(` or `[`
//! starting a new line does not continue a call or index on the line above.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{keyword_text, lex, Kw, Sym, Tok, Token};
use std::rc::Rc;

/// Nesting limit for expressions and blocks; protects the parser's own stack
/// against pathological or malicious input.
pub const MAX_NESTING: usize = 64;

pub fn parse(src: &str) -> Result<Program, Diagnostic> {
    let toks = lex(src)?;
    let mut p = Parser { toks, pos: 0, depth: 0 };
    p.program()
}

/// Parse a single expression (used by tools and tests).
pub fn parse_expression(src: &str) -> Result<Expr, Diagnostic> {
    let toks = lex(src)?;
    let mut p = Parser { toks, pos: 0, depth: 0 };
    let e = p.expr()?;
    if !matches!(p.peek().tok, Tok::Eof) {
        return Err(p.unexpected("end of input"));
    }
    Ok(e)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    depth: usize,
}

type PResult<T> = Result<T, Diagnostic>;

fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(v) => format!("number `{v}`"),
        Tok::Float(v) => format!("number `{v}`"),
        Tok::Str(_) => "a string".into(),
        Tok::Ident(n) => format!("`{n}`"),
        Tok::Kw(k) => format!("keyword `{}`", keyword_text(*k)),
        Tok::Sym(s) => format!("`{}`", s.text()),
        Tok::Eof => "end of input".into(),
    }
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }
    fn peek_at(&self, n: usize) -> &Token {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i]
    }
    fn advance(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_sym(&self, s: Sym) -> bool {
        self.peek().tok == Tok::Sym(s)
    }
    fn eat_sym(&mut self, s: Sym) -> bool {
        if self.is_sym(s) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn is_kw(&self, k: Kw) -> bool {
        self.peek().tok == Tok::Kw(k)
    }
    fn eat_kw(&mut self, k: Kw) -> bool {
        if self.is_kw(k) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(&self.peek().tok, Tok::Ident(n) if n == w)
    }
    fn unexpected(&self, expected: &str) -> Diagnostic {
        let t = self.peek();
        Diagnostic::error(
            "E0101",
            format!("expected {expected}, found {}", describe(&t.tok)),
            Some(t.span),
        )
    }
    fn expect_sym(&mut self, s: Sym, what: &str) -> PResult<Span> {
        if self.is_sym(s) {
            Ok(self.advance().span)
        } else {
            Err(self.unexpected(what))
        }
    }
    fn expect_word(&mut self, w: &str) -> PResult<Span> {
        if self.is_word(w) {
            Ok(self.advance().span)
        } else {
            Err(self.unexpected(&format!("`{w}`")))
        }
    }
    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        match &self.peek().tok {
            Tok::Ident(n) => {
                let n = n.clone();
                let s = self.advance().span;
                Ok((n, s))
            }
            Tok::Kw(k) => Err(self.unexpected(what).with_hint(format!(
                "`{}` is a reserved word and cannot be used as a name",
                keyword_text(*k)
            ))),
            _ => Err(self.unexpected(what)),
        }
    }
    fn at_stmt_end(&self) -> bool {
        let t = self.peek();
        t.nl_before || matches!(t.tok, Tok::Eof | Tok::Sym(Sym::Semi) | Tok::Sym(Sym::RBrace))
    }
    fn end_stmt(&mut self) -> PResult<()> {
        if self.eat_sym(Sym::Semi) || self.at_stmt_end() {
            Ok(())
        } else {
            Err(self.unexpected("end of statement (a newline or `;`)"))
        }
    }
    fn skip_semis(&mut self) {
        while self.eat_sym(Sym::Semi) {}
    }
    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            Err(Diagnostic::error(
                "E0104",
                format!("program is nested more than {MAX_NESTING} levels deep"),
                Some(self.peek().span),
            ))
        } else {
            Ok(())
        }
    }
    fn leave(&mut self) {
        self.depth -= 1;
    }

    // ---------------------------------------------------------------- statements

    fn program(&mut self) -> PResult<Program> {
        let mut stmts = Vec::new();
        loop {
            self.skip_semis();
            if matches!(self.peek().tok, Tok::Eof) {
                break;
            }
            if self.is_sym(Sym::RBrace) {
                return Err(self.unexpected("a statement").with_hint("this `}` has no matching `{`"));
            }
            stmts.push(self.statement()?);
            self.end_stmt()?;
        }
        Ok(Program { stmts })
    }

    fn block(&mut self) -> PResult<Block> {
        self.enter()?;
        let open = self.expect_sym(Sym::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        loop {
            self.skip_semis();
            if self.is_sym(Sym::RBrace) {
                break;
            }
            if matches!(self.peek().tok, Tok::Eof) {
                return Err(Diagnostic::error("E0102", "this block is never closed", Some(open))
                    .with_hint("add a matching `}`"));
            }
            stmts.push(self.statement()?);
            self.end_stmt()?;
        }
        self.advance();
        self.leave();
        Ok(Block { stmts })
    }

    fn statement(&mut self) -> PResult<Stmt> {
        let start = self.peek().span;
        let kind = match self.peek().tok.clone() {
            Tok::Kw(Kw::Fn) if matches!(self.peek_at(1).tok, Tok::Ident(_)) => {
                self.advance();
                let (name, _) = self.ident("a function name")?;
                let def = self.fn_rest(Some(name), start)?;
                StmtKind::Fn(Rc::new(def))
            }
            Tok::Kw(Kw::Return) => {
                self.advance();
                if self.at_stmt_end() {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::Kw(Kw::If) => self.if_stmt()?,
            Tok::Kw(Kw::While) => {
                self.advance();
                let cond = self.expr()?;
                let body = self.block()?;
                StmtKind::While { cond, body }
            }
            Tok::Kw(Kw::For) => {
                self.advance();
                let (var, _) = self.ident("a loop variable")?;
                if !self.eat_kw(Kw::In) {
                    return Err(self.unexpected("`in`"));
                }
                let iter = self.expr()?;
                let body = self.block()?;
                StmtKind::For { var, iter, body }
            }
            Tok::Kw(Kw::Break) => {
                self.advance();
                StmtKind::Break
            }
            Tok::Kw(Kw::Continue) => {
                self.advance();
                StmtKind::Continue
            }
            Tok::Kw(Kw::World) => {
                self.advance();
                let (name, _) = self.ident("a world name")?;
                let parent = if self.is_word("extends") {
                    self.advance();
                    Some(self.ident("the parent world's name")?.0)
                } else {
                    None
                };
                let items = self.world_items()?;
                StmtKind::World { name, parent, items }
            }
            Tok::Kw(Kw::Metric) => {
                self.advance();
                let (name, _) = self.ident("a metric name")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                StmtKind::Metric {
                    name,
                    expr: Rc::new(self.expr()?),
                }
            }
            Tok::Kw(Kw::Compare) => self.compare_stmt()?,
            Tok::Kw(Kw::Explain) => {
                self.advance();
                let is_change = self.is_word("change")
                    && !matches!(
                        self.peek_at(1).tok,
                        Tok::Sym(Sym::Assign) | Tok::Sym(Sym::LParen) | Tok::Eof
                    )
                    && !self.peek_at(1).nl_before;
                if is_change {
                    self.advance();
                    let target = self.expr()?;
                    self.expect_word("between")?;
                    let from = self.cmp()?;
                    if !self.eat_kw(Kw::And) {
                        return Err(self.unexpected("`and`"));
                    }
                    let to = self.cmp()?;
                    let attribute = if self.is_word("attribute") {
                        self.advance();
                        self.expect_sym(Sym::LBracket, "`[`")?;
                        let mut names = Vec::new();
                        while !self.is_sym(Sym::RBracket) {
                            names.push(self.ident("a group or input name")?.0);
                            if !self.eat_sym(Sym::Comma) {
                                break;
                            }
                        }
                        self.expect_sym(Sym::RBracket, "`]`")?;
                        Some(names)
                    } else {
                        None
                    };
                    StmtKind::ExplainChange {
                        target,
                        from,
                        to,
                        attribute,
                    }
                } else {
                    StmtKind::Explain(self.expr()?)
                }
            }
            Tok::Kw(Kw::Assume) => {
                self.advance();
                StmtKind::Assume(self.expr()?)
            }
            Tok::Kw(Kw::Verify) => {
                self.advance();
                StmtKind::Verify(self.expr()?)
            }
            Tok::Kw(Kw::Require) => {
                self.advance();
                let open = self.expect_sym(Sym::LBrace, "`{`")?;
                let mut conds = Vec::new();
                loop {
                    while self.eat_sym(Sym::Comma) || self.eat_sym(Sym::Semi) {}
                    if self.eat_sym(Sym::RBrace) {
                        break;
                    }
                    if matches!(self.peek().tok, Tok::Eof) {
                        return Err(Diagnostic::error(
                            "E0102",
                            "this `require` block is never closed",
                            Some(open),
                        ));
                    }
                    conds.push(self.expr()?);
                }
                StmtKind::Require(conds)
            }
            Tok::Ident(name) => {
                let next = &self.peek_at(1);
                if next.tok == Tok::Sym(Sym::Assign) {
                    self.advance();
                    self.advance();
                    StmtKind::Assign {
                        name,
                        value: self.expr()?,
                    }
                } else if name == "show" && !next.nl_before && !matches!(next.tok, Tok::Eof) {
                    self.advance();
                    StmtKind::Show(self.expr()?)
                } else if name == "group"
                    && matches!(next.tok, Tok::Ident(_))
                    && self.peek_at(2).tok == Tok::Sym(Sym::Assign)
                {
                    self.advance();
                    let (gname, _) = self.ident("a group name")?;
                    self.advance();
                    self.expect_sym(Sym::LBracket, "`[` and a list of names")?;
                    let mut members = Vec::new();
                    while !self.is_sym(Sym::RBracket) {
                        members.push(self.ident("a name")?.0);
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                    self.expect_sym(Sym::RBracket, "`]`")?;
                    StmtKind::Group { name: gname, members }
                } else {
                    StmtKind::Expr(self.expr()?)
                }
            }
            _ => StmtKind::Expr(self.expr()?),
        };
        let end = self.toks[self.pos.saturating_sub(1)].span;
        Ok(Stmt {
            kind,
            span: start.to(end),
        })
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.advance(); // `if`
        let cond = self.expr()?;
        let then = self.block()?;
        let els = if self.eat_kw(Kw::Else) {
            if self.is_kw(Kw::If) {
                let start = self.peek().span;
                let kind = self.if_stmt()?;
                Some(Block {
                    stmts: vec![Stmt { kind, span: start }],
                })
            } else {
                Some(self.block()?)
            }
        } else {
            None
        };
        Ok(StmtKind::If { cond, then, els })
    }

    fn compare_stmt(&mut self) -> PResult<StmtKind> {
        self.advance(); // `compare`
        let mut first = vec![self.expr()?];
        while self.eat_sym(Sym::Comma) {
            first.push(self.expr()?);
        }
        if self.is_word("across") {
            self.advance();
            if first.len() != 1 {
                return Err(Diagnostic::error(
                    "E0105",
                    "`compare ... across` takes exactly one target",
                    Some(first[1].span),
                ));
            }
            let open = self.expect_sym(Sym::LBrace, "`{` and a list of worlds")?;
            let mut worlds = Vec::new();
            loop {
                while self.eat_sym(Sym::Comma) || self.eat_sym(Sym::Semi) {}
                if self.eat_sym(Sym::RBrace) {
                    break;
                }
                if matches!(self.peek().tok, Tok::Eof) {
                    return Err(Diagnostic::error(
                        "E0102",
                        "this world list is never closed",
                        Some(open),
                    ));
                }
                worlds.push(self.expr()?);
            }
            Ok(StmtKind::Compare {
                target: first.pop().unwrap(),
                worlds,
            })
        } else if self.is_word("on") {
            self.advance();
            let target = self.expr()?;
            Ok(StmtKind::Compare { target, worlds: first })
        } else {
            Err(self
                .unexpected("`across` or `on`")
                .with_hint("write `compare target across { w1, w2 }` or `compare w1, w2 on target`"))
        }
    }

    fn world_items(&mut self) -> PResult<Vec<WorldItem>> {
        let open = self.expect_sym(Sym::LBrace, "`{`")?;
        let mut items = Vec::new();
        loop {
            while self.eat_sym(Sym::Comma) || self.eat_sym(Sym::Semi) {}
            if self.eat_sym(Sym::RBrace) {
                break;
            }
            if matches!(self.peek().tok, Tok::Eof) {
                return Err(Diagnostic::error(
                    "E0102",
                    "this world body is never closed",
                    Some(open),
                ));
            }
            let start = self.peek().span;
            let next_is_assign = self.peek_at(1).tok == Tok::Sym(Sym::Assign);
            let item = if self.is_kw(Kw::Assume) {
                self.advance();
                WorldItem::Assume(Rc::new(self.expr()?))
            } else if self.is_word("intervene") && !next_is_assign {
                self.advance();
                let (name, span) = self.ident("the name to intervene on")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                WorldItem::Intervene {
                    name,
                    expr: Rc::new(self.expr()?),
                    span,
                }
            } else if self.is_word("allow") && !next_is_assign {
                self.advance();
                let mut caps = vec![self.ident("a capability name")?.0];
                while self.eat_sym(Sym::Comma) {
                    caps.push(self.ident("a capability name")?.0);
                }
                WorldItem::Allow(caps, start)
            } else if self.is_word("asof") && !next_is_assign {
                self.advance();
                WorldItem::Asof(Rc::new(self.expr()?))
            } else if self.is_word("seed") && !next_is_assign {
                self.advance();
                WorldItem::Seed(Rc::new(self.expr()?))
            } else {
                let (name, span) = self.ident("a binding such as `price = 100`")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                WorldItem::Bind {
                    name,
                    expr: Rc::new(self.expr()?),
                    span,
                }
            };
            items.push(item);
            if !(self.is_sym(Sym::Comma)
                || self.is_sym(Sym::Semi)
                || self.is_sym(Sym::RBrace)
                || self.peek().nl_before
                // Juxtaposed bindings on one line: `{ price = 100  quantity = 20 }`.
                || (matches!(self.peek().tok, Tok::Ident(_)) && self.peek_at(1).tok == Tok::Sym(Sym::Assign))
                || self.is_kw(Kw::Assume)
                || ["intervene", "allow", "asof", "seed"].iter().any(|w| self.is_word(w)))
            {
                return Err(self.unexpected("a newline, `,` or `}` after this world entry"));
            }
        }
        Ok(items)
    }

    fn fn_rest(&mut self, name: Option<String>, start: Span) -> PResult<FnDef> {
        self.expect_sym(Sym::LParen, "`(`")?;
        let mut params = Vec::new();
        while !self.is_sym(Sym::RParen) {
            let (p, span) = self.ident("a parameter name")?;
            if params.contains(&p) {
                return Err(Diagnostic::error(
                    "E0106",
                    format!("parameter `{p}` is declared twice"),
                    Some(span),
                ));
            }
            params.push(p);
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "`)`")?;
        let body = self.block()?;
        Ok(FnDef {
            name,
            params,
            body,
            span: start,
        })
    }

    // --------------------------------------------------------------- expressions

    pub fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let r = self.pipe();
        self.leave();
        r
    }

    fn pipe(&mut self) -> PResult<Expr> {
        let mut lhs = self.or()?;
        while self.eat_sym(Sym::Pipe) {
            let rhs = self.unary()?;
            let span = lhs.span.to(rhs.span);
            lhs = match rhs.kind {
                ExprKind::Call(f, mut args) => {
                    args.insert(0, lhs);
                    Expr {
                        kind: ExprKind::Call(f, args),
                        span,
                    }
                }
                _ => Expr {
                    kind: ExprKind::Call(Box::new(rhs), vec![lhs]),
                    span,
                },
            };
        }
        Ok(lhs)
    }

    fn or(&mut self) -> PResult<Expr> {
        let mut lhs = self.and()?;
        while self.eat_kw(Kw::Or) {
            let rhs = self.and()?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr {
                kind: ExprKind::Or(Box::new(lhs), Box::new(rhs)),
                span,
            };
        }
        Ok(lhs)
    }

    fn and(&mut self) -> PResult<Expr> {
        let mut lhs = self.not()?;
        while self.eat_kw(Kw::And) {
            let rhs = self.not()?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr {
                kind: ExprKind::And(Box::new(lhs), Box::new(rhs)),
                span,
            };
        }
        Ok(lhs)
    }

    fn not(&mut self) -> PResult<Expr> {
        if self.is_kw(Kw::Not) {
            let start = self.advance().span;
            self.enter()?;
            let inner = self.not()?;
            self.leave();
            let span = start.to(inner.span);
            return Ok(Expr {
                kind: ExprKind::Unary(UnOp::Not, Box::new(inner)),
                span,
            });
        }
        self.cmp()
    }

    fn cmp_op(&self) -> Option<BinOp> {
        Some(match self.peek().tok {
            Tok::Sym(Sym::EqEq) => BinOp::Eq,
            Tok::Sym(Sym::NotEq) => BinOp::Ne,
            Tok::Sym(Sym::Lt) => BinOp::Lt,
            Tok::Sym(Sym::Le) => BinOp::Le,
            Tok::Sym(Sym::Gt) => BinOp::Gt,
            Tok::Sym(Sym::Ge) => BinOp::Ge,
            _ => return None,
        })
    }

    fn cmp(&mut self) -> PResult<Expr> {
        let lhs = self.add()?;
        if let Some(op) = self.cmp_op() {
            self.advance();
            let rhs = self.add()?;
            if self.cmp_op().is_some() {
                return Err(
                    Diagnostic::error("E0103", "comparisons cannot be chained", Some(self.peek().span))
                        .with_hint("combine them with `and`, e.g. `0 <= x and x <= 1`"),
                );
            }
            let span = lhs.span.to(rhs.span);
            return Ok(Expr {
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                span,
            });
        }
        Ok(lhs)
    }

    fn add(&mut self) -> PResult<Expr> {
        let mut lhs = self.mul()?;
        loop {
            let op = match self.peek().tok {
                Tok::Sym(Sym::Plus) => BinOp::Add,
                Tok::Sym(Sym::Minus) => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.mul()?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                span,
            };
        }
        Ok(lhs)
    }

    fn mul(&mut self) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek().tok {
                Tok::Sym(Sym::Star) => BinOp::Mul,
                Tok::Sym(Sym::Slash) => BinOp::Div,
                Tok::Sym(Sym::SlashSlash) => BinOp::FloorDiv,
                Tok::Sym(Sym::Percent) => BinOp::Rem,
                _ => break,
            };
            self.advance();
            let rhs = self.unary()?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                span,
            };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult<Expr> {
        if self.is_sym(Sym::Minus) {
            let start = self.advance().span;
            self.enter()?;
            let inner = self.unary()?;
            self.leave();
            let span = start.to(inner.span);
            return Ok(Expr {
                kind: ExprKind::Unary(UnOp::Neg, Box::new(inner)),
                span,
            });
        }
        self.postfix()
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            let t = self.peek();
            match t.tok {
                Tok::Sym(Sym::LParen) if !t.nl_before => {
                    self.advance();
                    let mut args = Vec::new();
                    while !self.is_sym(Sym::RParen) {
                        args.push(self.expr()?);
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                    let end = self.expect_sym(Sym::RParen, "`)` or `,`")?;
                    let span = e.span.to(end);
                    e = Expr {
                        kind: ExprKind::Call(Box::new(e), args),
                        span,
                    };
                }
                Tok::Sym(Sym::LBracket) if !t.nl_before => {
                    self.advance();
                    let idx = self.expr()?;
                    let end = self.expect_sym(Sym::RBracket, "`]`")?;
                    let span = e.span.to(end);
                    e = Expr {
                        kind: ExprKind::Index(Box::new(e), Box::new(idx)),
                        span,
                    };
                }
                Tok::Sym(Sym::Dot) => {
                    self.advance();
                    let (name, end) = self.ident("a field name")?;
                    let span = e.span.to(end);
                    e = Expr {
                        kind: ExprKind::Field(Box::new(e), name),
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.peek().clone();
        let simple = |kind| Ok(Expr { kind, span: t.span });
        match t.tok {
            Tok::Int(v) => {
                self.advance();
                simple(ExprKind::Int(v))
            }
            Tok::Float(v) => {
                self.advance();
                simple(ExprKind::Float(v))
            }
            Tok::Str(s) => {
                self.advance();
                simple(ExprKind::Str(s))
            }
            Tok::Ident(n) => {
                self.advance();
                simple(ExprKind::Ident(n))
            }
            Tok::Kw(Kw::True) => {
                self.advance();
                simple(ExprKind::Bool(true))
            }
            Tok::Kw(Kw::False) => {
                self.advance();
                simple(ExprKind::Bool(false))
            }
            Tok::Kw(Kw::None) => {
                self.advance();
                simple(ExprKind::None)
            }
            Tok::Sym(Sym::LParen) => {
                self.advance();
                let e = self.expr()?;
                self.expect_sym(Sym::RParen, "`)`")?;
                Ok(e)
            }
            Tok::Sym(Sym::LBracket) => {
                self.advance();
                let mut items = Vec::new();
                while !self.is_sym(Sym::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                let end = self.expect_sym(Sym::RBracket, "`]` or `,`")?;
                Ok(Expr {
                    kind: ExprKind::List(items),
                    span: t.span.to(end),
                })
            }
            Tok::Sym(Sym::LBrace) => {
                self.advance();
                let mut fields: Vec<(String, Expr)> = Vec::new();
                while !self.is_sym(Sym::RBrace) {
                    let (key, kspan) = match self.peek().tok.clone() {
                        Tok::Str(s) => (s, self.advance().span),
                        _ => self.ident("a field name")?,
                    };
                    if fields.iter().any(|(k, _)| *k == key) {
                        return Err(Diagnostic::error(
                            "E0107",
                            format!("field `{key}` appears twice"),
                            Some(kspan),
                        ));
                    }
                    self.expect_sym(Sym::Colon, "`:`")?;
                    fields.push((key, self.expr()?));
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                let end = self.expect_sym(Sym::RBrace, "`}` or `,`")?;
                Ok(Expr {
                    kind: ExprKind::Record(fields),
                    span: t.span.to(end),
                })
            }
            Tok::Kw(Kw::Fn) => {
                self.advance();
                let def = self.fn_rest(None, t.span)?;
                Ok(Expr {
                    kind: ExprKind::Lambda(Rc::new(def)),
                    span: t.span,
                })
            }
            Tok::Kw(Kw::Track) => {
                self.advance();
                let inner = self.or()?;
                let span = t.span.to(inner.span);
                Ok(Expr {
                    kind: ExprKind::Track(Box::new(inner)),
                    span,
                })
            }
            Tok::Kw(Kw::Eval) => {
                self.advance();
                let inner = self.or()?;
                if !self.eat_kw(Kw::In) {
                    return Err(self.unexpected("`in` and a world"));
                }
                let world = self.postfix()?;
                let span = t.span.to(world.span);
                Ok(Expr {
                    kind: ExprKind::EvalIn {
                        expr: Box::new(inner),
                        world: Box::new(world),
                    },
                    span,
                })
            }
            Tok::Kw(Kw::Fork) => {
                self.advance();
                let base = self.postfix()?;
                let items = self.world_items()?;
                let span = t.span.to(base.span);
                Ok(Expr {
                    kind: ExprKind::Fork {
                        base: Box::new(base),
                        items,
                    },
                    span,
                })
            }
            _ => Err(self.unexpected("an expression")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printer::expr_to_string;

    fn roundtrip(src: &str) -> String {
        expr_to_string(&parse_expression(src).unwrap())
    }

    #[test]
    fn precedence() {
        assert_eq!(roundtrip("1 + 2 * 3"), "1 + 2 * 3");
        assert_eq!(roundtrip("(1 + 2) * 3"), "(1 + 2) * 3");
        assert_eq!(roundtrip("a - (b - c)"), "a - (b - c)");
        assert_eq!(roundtrip("not a and b or c"), "not a and b or c");
        assert_eq!(roundtrip("-x * y"), "-x * y");
    }

    #[test]
    fn pipe_desugars_to_call() {
        assert_eq!(roundtrip("xs |> map(f) |> sum"), "sum(map(xs, f))");
    }

    #[test]
    fn chained_comparison_is_rejected() {
        assert_eq!(parse_expression("a < b < c").unwrap_err().code, "E0103");
    }

    #[test]
    fn newline_ends_statement_but_operators_continue() {
        let p = parse("x = 1\n  + 2\ny = (3)\n(4)").unwrap();
        assert_eq!(p.stmts.len(), 3);
    }

    #[test]
    fn worlds_and_compare() {
        let src = "world b { price = 100\n quantity = 20 }\nworld e extends b { quantity = 30 }\ncompare profit across { b, e }\ncompare b, e on profit";
        let p = parse(src).unwrap();
        assert_eq!(p.stmts.len(), 4);
        match &p.stmts[1].kind {
            StmtKind::World { parent, items, .. } => {
                assert_eq!(parent.as_deref(), Some("b"));
                assert_eq!(items.len(), 1);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn explain_change_with_attribution() {
        let p = parse("explain change perf between prev and cur attribute [data, policy]").unwrap();
        match &p.stmts[0].kind {
            StmtKind::ExplainChange { attribute, .. } => {
                assert_eq!(attribute.as_ref().unwrap().len(), 2)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let src = format!("x = {}1{}", "(".repeat(5000), ")".repeat(5000));
        assert_eq!(parse(&src).unwrap_err().code, "E0104");
    }

    #[test]
    fn missing_brace_reports_opening_position() {
        let e = parse("fn f() {\n  return 1\n").unwrap_err();
        assert_eq!(e.code, "E0102");
        assert_eq!(e.span.unwrap().line, 1);
    }
}
