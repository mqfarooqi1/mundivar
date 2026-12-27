//! Recursive-descent parser for Mundivar's indentation-structured syntax.
//!
//! The lexer has already turned layout into `Newline`, `Indent` and `Dedent`
//! tokens. A block is `:` followed either by one simple statement on the same
//! line or by a newline and an indented run of statements.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{keyword_text, lex, lex_fragment, Kw, Sym, TemplatePart, Tok, Token};
use std::rc::Rc;

/// Nesting limit for expressions and blocks; protects the parser's own stack
/// against pathological or malicious input.
pub const MAX_NESTING: usize = 32;

/// The most operators, calls, fields and indexes chained along one path
/// through a statement. A chain such as `1 + 1 + ... + 1` parses in a loop,
/// but it makes a tree as deep as the chain is long, and every later pass
/// walks that tree recursively; without a limit a long enough chain
/// overflows the stack (a million terms did, even on the interpreter's
/// 256 MiB thread). A nested statement continues its parent's count.
pub const MAX_CHAIN: usize = 4096;

/// Words that end a number's unit position: `if x > 3 then ...`, `... across a`.
const NOT_UNITS: &[&str] = &["then", "across", "to", "as", "desc", "asc", "on", "per"];

pub fn parse(src: &str) -> Result<Program, Diagnostic> {
    let toks = lex(src)?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
        links: 0,
        unit_vars: false,
    };
    p.program()
}

/// Parse a single expression (used by tools and tests).
pub fn parse_expression(src: &str) -> Result<Expr, Diagnostic> {
    let toks = lex(src)?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
        links: 0,
        unit_vars: false,
    };
    let e = p.expr()?;
    while matches!(p.peek().tok, Tok::Newline) {
        p.advance();
    }
    if !matches!(p.peek().tok, Tok::Eof) {
        return Err(p.unexpected("end of input"));
    }
    Ok(e)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    depth: usize,
    /// operators chained so far on the current path (see `MAX_CHAIN`)
    links: usize,
    /// Unit variables (`'u`) are allowed: only inside a function signature.
    unit_vars: bool,
}

type PResult<T> = Result<T, Diagnostic>;

fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(v) => format!("number `{v}`"),
        Tok::Float(v) => format!("number `{v}`"),
        Tok::Str(_) | Tok::Template(_) => "a string".into(),
        Tok::Ident(n) => format!("`{n}`"),
        Tok::UnitVar(n) => format!("unit variable `'{n}`"),
        Tok::Kw(k) => format!("keyword `{}`", keyword_text(*k)),
        Tok::Sym(s) => format!("`{}`", s.text()),
        Tok::Newline => "end of line".into(),
        Tok::Indent => "an indented block".into(),
        Tok::Dedent => "end of block".into(),
        Tok::Eof => "end of input".into(),
    }
}

fn mk(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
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
        let mut d = Diagnostic::error(
            "E0101",
            format!("expected {expected}, found {}", describe(&t.tok)),
            Some(t.span),
        );
        if matches!(t.tok, Tok::Sym(Sym::LBrace)) && expected.contains("block") {
            d = d.with_hint("Mundivar uses `:` and indentation for blocks, not braces");
        } else if let Some(h) = self.habit_hint() {
            d = d.with_hint(h);
        }
        d
    }
    /// What to write instead, when the unexpected token is a habit from
    /// another language.
    fn habit_hint(&self) -> Option<String> {
        let starts_line = |i: usize| {
            i == 0
                || matches!(
                    self.toks[i - 1].tok,
                    Tok::Newline | Tok::Indent | Tok::Dedent | Tok::Sym(Sym::Semi)
                )
        };
        let here = self.peek();
        let before = self.pos.checked_sub(1).map(|i| &self.toks[i]);
        match (before.map(|t| &t.tok), &here.tok) {
            (_, Tok::Sym(Sym::SlashSlash)) if starts_line(self.pos) => Some("a comment starts with `#`".into()),
            (Some(Tok::Sym(Sym::Star)), Tok::Sym(Sym::Star)) if here.glued => Some("write a power as `x ^ 2`".into()),
            (Some(Tok::Sym(op @ (Sym::Plus | Sym::Minus | Sym::Star | Sym::Slash))), Tok::Sym(Sym::Assign))
                if here.glued =>
            {
                let op = op.text();
                Some(format!("there is no `{op}=`; write `x = x {op} 1`"))
            }
            (Some(Tok::Int(_)), Tok::Sym(Sym::Comma)) if here.glued && self.peek_at(1).glued => {
                Some("write a large number with `_` or without separators: `1_000_000`".into())
            }
            (Some(Tok::Kw(Kw::Else)), Tok::Kw(Kw::If)) => Some("write `elif`".into()),
            (Some(Tok::Ident(w)), found) if starts_line(self.pos - 1) => {
                let lower = w.to_lowercase();
                match (w.as_str(), found) {
                    ("def" | "func" | "function", Tok::Ident(_)) => {
                        Some("a function is declared with `fn`, e.g. `fn double(x) = x * 2`".into())
                    }
                    ("let" | "var" | "const" | "val", Tok::Ident(n)) => {
                        Some(format!("no keyword is needed: write `{n} = ...`"))
                    }
                    ("import" | "use" | "using" | "include", _) => {
                        Some("there are no imports; the built-in functions are always available".into())
                    }
                    ("print" | "echo", _) => Some("write `show ...`".into()),
                    _ if lower != *w && (crate::lexer::keywords().any(|k| k == lower) || lower == "show") => {
                        Some(format!("write `{lower}`: capital letters matter"))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
    fn expect_sym(&mut self, s: Sym, what: &str) -> PResult<Span> {
        if self.is_sym(s) {
            Ok(self.advance().span)
        } else {
            Err(self.unexpected(what))
        }
    }
    /// Expect a closing bracket; at the end of input, point at the opening one.
    fn close(&mut self, s: Sym, open: Span, what: &str) -> PResult<Span> {
        if self.is_sym(s) {
            return Ok(self.advance().span);
        }
        if matches!(self.peek().tok, Tok::Newline | Tok::Eof | Tok::Dedent) && self.peek_at(1).tok != Tok::Sym(s) {
            let rest_has_close = self.toks[self.pos..].iter().any(|t| t.tok == Tok::Sym(s));
            if !rest_has_close {
                return Err(Diagnostic::error(
                    "E0102",
                    format!(
                        "this `{}` is never closed",
                        match s {
                            Sym::RParen => "(",
                            Sym::RBracket => "[",
                            _ => "{",
                        }
                    ),
                    Some(open),
                )
                .with_hint(format!("add a matching `{}`", s.text())));
            }
        }
        Err(self.unexpected(what))
    }
    fn expect_kw(&mut self, k: Kw) -> PResult<Span> {
        if self.is_kw(k) {
            Ok(self.advance().span)
        } else {
            Err(self.unexpected(&format!("`{}`", keyword_text(k))))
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
    fn end_stmt(&mut self) -> PResult<()> {
        match self.peek().tok {
            Tok::Newline | Tok::Sym(Sym::Semi) => {
                self.advance();
                Ok(())
            }
            Tok::Dedent | Tok::Eof => Ok(()),
            _ => Err(self.unexpected("end of line")),
        }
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
    fn link(&mut self) -> PResult<()> {
        self.links += 1;
        if self.links > MAX_CHAIN {
            Err(Diagnostic::error(
                "E0104",
                format!("expression chains more than {MAX_CHAIN} operators"),
                Some(self.peek().span),
            )
            .with_hint("split it into named steps, or sum a list with `sum([...])`"))
        } else {
            Ok(())
        }
    }
    fn skip_newlines(&mut self) {
        while matches!(self.peek().tok, Tok::Newline | Tok::Sym(Sym::Semi)) {
            self.advance();
        }
    }

    // ---------------------------------------------------------------- statements

    fn program(&mut self) -> PResult<Program> {
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            match self.peek().tok {
                Tok::Eof => break,
                Tok::Indent => {
                    return Err(
                        Diagnostic::error("E0007", "unexpected indentation", Some(self.peek().span))
                            .with_hint("only lines inside a block (after a `:`) are indented"),
                    )
                }
                _ => stmts.push(self.statement()?),
            }
        }
        Ok(Program { stmts })
    }

    /// `:` then either one simple statement on the same line, or an indented block.
    fn block(&mut self, what: &str) -> PResult<Block> {
        self.enter()?;
        self.expect_sym(Sym::Colon, &format!("`:` to start {what}"))?;
        let mut stmts = Vec::new();
        if matches!(self.peek().tok, Tok::Newline) {
            self.advance();
            if !matches!(self.peek().tok, Tok::Indent) {
                return Err(Diagnostic::error(
                    "E0108",
                    format!("expected an indented block for {what}"),
                    Some(self.peek().span),
                )
                .with_hint("indent the lines that belong to the block"));
            }
            self.advance();
            loop {
                self.skip_newlines();
                match self.peek().tok {
                    Tok::Dedent => {
                        self.advance();
                        break;
                    }
                    Tok::Eof => break,
                    _ => stmts.push(self.statement()?),
                }
            }
        } else {
            stmts.push(self.statement()?);
        }
        self.leave();
        Ok(Block { stmts })
    }

    fn statement(&mut self) -> PResult<Stmt> {
        let saved = self.links;
        let s = self.statement_inner();
        self.links = saved;
        s
    }

    fn statement_inner(&mut self) -> PResult<Stmt> {
        let start = self.peek().span;
        let tok = self.peek().tok.clone();
        let (kind, compound) = match tok {
            Tok::Kw(Kw::Fn) if matches!(self.peek_at(1).tok, Tok::Ident(_)) => {
                self.advance();
                let (name, _) = self.ident("a function name")?;
                let def = self.fn_rest(Some(name), start)?;
                let compound = def.1;
                (StmtKind::Fn(Rc::new(def.0)), compound)
            }
            Tok::Kw(Kw::Return) => {
                self.advance();
                let value = if matches!(
                    self.peek().tok,
                    Tok::Newline | Tok::Dedent | Tok::Eof | Tok::Sym(Sym::Semi)
                ) {
                    None
                } else {
                    Some(self.expr()?)
                };
                (StmtKind::Return(value), false)
            }
            Tok::Kw(Kw::If) => (self.if_stmt()?, true),
            Tok::Kw(Kw::While) => {
                self.advance();
                let cond = self.expr()?;
                let body = self.block("the loop body")?;
                (StmtKind::While { cond, body }, true)
            }
            Tok::Kw(Kw::For) => {
                self.advance();
                let (var, _) = self.ident("a loop variable")?;
                self.expect_kw(Kw::In)?;
                let iter = self.expr()?;
                let body = self.block("the loop body")?;
                (StmtKind::For { var, iter, body }, true)
            }
            Tok::Kw(Kw::Break) => {
                self.advance();
                (StmtKind::Break, false)
            }
            Tok::Kw(Kw::Continue) => {
                self.advance();
                (StmtKind::Continue, false)
            }
            Tok::Kw(Kw::World) => self.world_stmt()?,
            Tok::Kw(Kw::Metric) => {
                self.advance();
                let (name, _) = self.ident("a metric name")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                (
                    StmtKind::Metric {
                        name,
                        expr: Rc::new(self.expr()?),
                    },
                    false,
                )
            }
            Tok::Kw(Kw::Compare) => {
                self.advance();
                let target = self.pipe()?;
                self.expect_word("across")
                    .map_err(|d| d.with_hint("write `compare <target> across <world>, <world>`"))?;
                let mut worlds = vec![self.pipe()?];
                while self.eat_sym(Sym::Comma) {
                    worlds.push(self.pipe()?);
                }
                (StmtKind::Compare { target, worlds }, false)
            }
            Tok::Kw(Kw::Explain) => {
                self.advance();
                let target = self.pipe()?;
                if self.eat_kw(Kw::From) {
                    let from = self.pipe()?;
                    self.expect_word("to")?;
                    let to = self.pipe()?;
                    let attribute = if self.eat_kw(Kw::By) {
                        let mut names = vec![self.ident("a name or bundle")?.0];
                        while self.eat_sym(Sym::Comma) {
                            names.push(self.ident("a name or bundle")?.0);
                        }
                        Some(names)
                    } else {
                        None
                    };
                    (
                        StmtKind::ExplainChange {
                            target,
                            from,
                            to,
                            attribute,
                        },
                        false,
                    )
                } else {
                    (StmtKind::Explain(target), false)
                }
            }
            Tok::Kw(Kw::Assume) => {
                self.advance();
                (StmtKind::Assume(self.expr()?), false)
            }
            Tok::Kw(Kw::Verify) => {
                self.advance();
                (StmtKind::Verify(self.expr()?), false)
            }
            Tok::Kw(Kw::Require) => {
                self.advance();
                if self.is_sym(Sym::Colon) {
                    let open = self.advance().span;
                    let mut items = Vec::new();
                    if matches!(self.peek().tok, Tok::Newline) {
                        self.advance();
                        if !matches!(self.peek().tok, Tok::Indent) {
                            return Err(Diagnostic::error(
                                "E0108",
                                "expected an indented list of conditions",
                                Some(open),
                            ));
                        }
                        self.advance();
                        loop {
                            self.skip_newlines();
                            if matches!(self.peek().tok, Tok::Dedent | Tok::Eof) {
                                self.advance();
                                break;
                            }
                            items.push(self.expr()?);
                            self.end_stmt()?;
                        }
                        (StmtKind::Require(items), true)
                    } else {
                        items.push(self.expr()?);
                        while self.eat_sym(Sym::Comma) {
                            items.push(self.expr()?);
                        }
                        (StmtKind::Require(items), false)
                    }
                } else {
                    let mut items = vec![self.expr()?];
                    while self.eat_sym(Sym::Comma) {
                        items.push(self.expr()?);
                    }
                    (StmtKind::Require(items), false)
                }
            }
            Tok::Ident(name) => {
                let next = self.peek_at(1).tok.clone();
                if next == Tok::Sym(Sym::Assign) {
                    self.advance();
                    self.advance();
                    (
                        StmtKind::Assign {
                            name,
                            value: self.expr()?,
                        },
                        false,
                    )
                } else if name == "show" && !matches!(next, Tok::Newline | Tok::Eof | Tok::Sym(Sym::Assign)) {
                    self.advance();
                    let value = self.expr()?;
                    if self.eat_kw(Kw::In) {
                        let unit = self.named_unit("`in`")?;
                        (StmtKind::ShowIn { value, unit }, false)
                    } else {
                        (StmtKind::Show(value), false)
                    }
                } else if name == "bundle" && matches!(next, Tok::Ident(_)) {
                    self.advance();
                    let (gname, _) = self.ident("a bundle name")?;
                    self.expect_sym(Sym::Assign, "`=`")?;
                    self.expect_sym(Sym::LBracket, "`[` and a list of names")?;
                    let mut members = Vec::new();
                    while !self.is_sym(Sym::RBracket) {
                        members.push(self.ident("a name")?.0);
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                    self.expect_sym(Sym::RBracket, "`]`")?;
                    (StmtKind::Group { name: gname, members }, false)
                } else if name == "publish" && matches!(next, Tok::Ident(_)) {
                    self.advance();
                    let world = self.pipe()?;
                    self.expect_word("to")?;
                    let path = self.pipe()?;
                    (StmtKind::Publish { world, path }, false)
                } else if name == "unit"
                    && matches!(next, Tok::Ident(_))
                    && self.peek_at(2).tok == Tok::Sym(Sym::Assign)
                {
                    self.advance();
                    let (uname, _) = self.ident("a unit name")?;
                    self.advance(); // `=`
                    (
                        StmtKind::UnitDef {
                            name: uname,
                            value: self.expr()?,
                        },
                        false,
                    )
                } else if name == "sensitivity" && !matches!(next, Tok::Newline | Tok::Eof | Tok::Sym(_)) {
                    self.advance();
                    let target = self.pipe()?;
                    self.expect_kw(Kw::In)?;
                    let world = self.pipe()?;
                    let mut variance = false;
                    let by = if self.eat_kw(Kw::By) {
                        let word = matches!(&self.peek().tok, Tok::Ident(n) if n == "variance")
                            && matches!(self.peek_at(1).tok, Tok::Newline | Tok::Eof);
                        if word {
                            self.advance();
                            variance = true;
                            None
                        } else {
                            Some(self.pipe()?)
                        }
                    } else {
                        None
                    };
                    (
                        StmtKind::Sensitivity {
                            target,
                            world,
                            by,
                            variance,
                        },
                        false,
                    )
                } else {
                    (StmtKind::Expr(self.expr()?), false)
                }
            }
            Tok::Kw(Kw::Else | Kw::Elif) => {
                return Err(self
                    .unexpected("a statement")
                    .with_hint("`else`/`elif` must follow an `if` block"))
            }
            Tok::Dedent => return Err(self.unexpected("a statement")),
            _ => (StmtKind::Expr(self.expr()?), false),
        };
        if !compound {
            self.end_stmt()?;
        }
        Ok(Stmt { kind, span: start })
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.advance(); // `if` or `elif`
        let cond = self.expr()?;
        let then = self.block("the `if` body")?;
        let els = if self.is_kw(Kw::Elif) {
            let span = self.peek().span;
            let kind = self.if_stmt()?;
            Some(Block {
                stmts: vec![Stmt { kind, span }],
            })
        } else if self.eat_kw(Kw::Else) {
            Some(self.block("the `else` body")?)
        } else {
            None
        };
        Ok(StmtKind::If { cond, then, els })
    }

    /// `world name[ from parent]:` items, or `world name = expr`.
    fn world_stmt(&mut self) -> PResult<(StmtKind, bool)> {
        self.advance();
        let (name, _) = self.ident("a world name")?;
        if self.eat_sym(Sym::Assign) {
            return Ok((
                StmtKind::Assign {
                    name,
                    value: self.expr()?,
                },
                false,
            ));
        }
        let parent = if self.eat_kw(Kw::From) {
            Some(self.ident("a parent world name")?.0)
        } else {
            None
        };
        let open = self.expect_sym(Sym::Colon, "`:` and the world's definitions, or `from <parent>`")?;
        let mut items = Vec::new();
        if matches!(self.peek().tok, Tok::Newline) {
            self.advance();
            if !matches!(self.peek().tok, Tok::Indent) {
                // An empty world body is allowed: `world copy from base:` followed by nothing.
                return Ok((StmtKind::World { name, parent, items }, true));
            }
            self.advance();
            loop {
                self.skip_newlines();
                match self.peek().tok {
                    Tok::Dedent => {
                        self.advance();
                        break;
                    }
                    Tok::Eof => {
                        return Err(Diagnostic::error(
                            "E0102",
                            "this world body is never closed",
                            Some(open),
                        ))
                    }
                    _ => {
                        items.push(self.world_item()?);
                        self.end_stmt()?;
                    }
                }
            }
            Ok((StmtKind::World { name, parent, items }, true))
        } else {
            items.push(self.world_item()?);
            while self.eat_sym(Sym::Semi) {
                if matches!(self.peek().tok, Tok::Newline | Tok::Eof) {
                    break;
                }
                items.push(self.world_item()?);
            }
            Ok((StmtKind::World { name, parent, items }, false))
        }
    }

    fn world_item(&mut self) -> PResult<WorldItem> {
        let saved = self.links;
        let item = self.world_item_inner();
        self.links = saved;
        item
    }

    fn world_item_inner(&mut self) -> PResult<WorldItem> {
        let span = self.peek().span;
        let next_is_assign = self.peek_at(1).tok == Tok::Sym(Sym::Assign);
        Ok(if self.eat_kw(Kw::Do) {
            let (name, span) = self.ident("the name to intervene on")?;
            self.expect_sym(Sym::Assign, "`=`")?;
            WorldItem::Intervene {
                name,
                expr: Rc::new(self.expr()?),
                span,
            }
        } else if self.eat_kw(Kw::Assume) {
            WorldItem::Assume(Rc::new(self.expr()?))
        } else if self.is_word("allow") && !next_is_assign {
            self.advance();
            let mut caps = vec![self.ident("a capability such as `fs_read`")?.0];
            while self.eat_sym(Sym::Comma) {
                caps.push(self.ident("a capability")?.0);
            }
            WorldItem::Allow(caps, span)
        } else if self.is_word("asof") && !next_is_assign {
            self.advance();
            WorldItem::Asof(Rc::new(self.expr()?))
        } else if self.is_word("seed") && !next_is_assign {
            self.advance();
            WorldItem::Seed(Rc::new(self.expr()?))
        } else {
            let (name, span) = self.ident("a definition such as `price = 100 usd`")?;
            self.expect_sym(Sym::Assign, "`=`")?;
            WorldItem::Bind {
                name,
                expr: Rc::new(self.expr()?),
                span,
            }
        })
    }

    /// Parameters and body after `fn [name]`. Returns the definition and
    /// whether the body was an indented block.
    fn fn_rest(&mut self, name: Option<String>, start: Span) -> PResult<(FnDef, bool)> {
        self.expect_sym(Sym::LParen, "`(`")?;
        let mut params: Vec<String> = Vec::new();
        let mut units: Vec<Option<Unit>> = Vec::new();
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
            units.push(if self.eat_sym(Sym::Colon) {
                self.unit_vars = true;
                let u = self.named_unit("`:`");
                self.unit_vars = false;
                Some(u?)
            } else {
                None
            });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "`)` or `,`")?;
        let returns = if self.is_sym(Sym::Minus) && self.peek_at(1).tok == Tok::Sym(Sym::Gt) {
            let at = self.advance().span;
            self.advance();
            self.unit_vars = true;
            let u = self.named_unit("`->`");
            self.unit_vars = false;
            let u = u?;
            // a result variable must be fixed by the arguments
            for (v, _) in u.iter().filter(|(n, _)| n.starts_with('\'')) {
                let bound = units.iter().flatten().any(|p| p.iter().any(|(n, _)| n == v));
                if !bound {
                    return Err(Diagnostic::error(
                        "E0111",
                        format!("unit variable `{v}` in the result does not appear in any parameter"),
                        Some(at),
                    )
                    .with_hint("a unit variable takes its unit from an argument, e.g. `fn f(x: 'u) -> 'u`"));
                }
            }
            Some(u)
        } else {
            None
        };
        let uses = if self.is_word("uses") {
            self.advance();
            if self.eat_kw(Kw::None) {
                Some(Vec::new())
            } else {
                let mut list = Vec::new();
                loop {
                    let (e, span) = self.ident("an effect such as `random` or `fs_read`, or `none`")?;
                    if !EFFECTS.contains(&e.as_str()) {
                        return Err(
                            Diagnostic::error("E0112", format!("`{e}` is not an effect"), Some(span)).with_hint(
                                format!(
                                    "the effects are {}; `uses none` declares a pure function",
                                    EFFECTS.join(", ")
                                ),
                            ),
                        );
                    }
                    if !list.contains(&e) {
                        list.push(e);
                    }
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                Some(list)
            }
        } else {
            None
        };
        if self.eat_sym(Sym::Assign) {
            let e = self.expr()?;
            let span = e.span;
            let body = Block {
                stmts: vec![Stmt {
                    kind: StmtKind::Return(Some(e)),
                    span,
                }],
            };
            return Ok((
                FnDef {
                    name,
                    params,
                    units,
                    returns,
                    uses,
                    body,
                    span: start,
                },
                false,
            ));
        }
        let body = self.block("the function body")?;
        Ok((
            FnDef {
                name,
                params,
                units,
                returns,
                uses,
                body,
                span: start,
            },
            true,
        ))
    }

    // --------------------------------------------------------------- expressions

    pub fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let r = self.expr_inner();
        self.leave();
        r
    }

    fn expr_inner(&mut self) -> PResult<Expr> {
        // Arrow lambdas: `x => e`, `(a, b) => e`, `() => e`.
        if let Tok::Ident(n) = &self.peek().tok {
            if self.peek_at(1).tok == Tok::Sym(Sym::Arrow) {
                let n = n.clone();
                let start = self.advance().span;
                self.advance();
                return self.lambda_body(vec![n], start);
            }
        }
        if self.is_sym(Sym::LParen) {
            if let Some(params) = self.arrow_params() {
                let start = self.peek().span;
                let mut seen = Vec::new();
                for p in &params {
                    if seen.contains(p) {
                        return Err(Diagnostic::error(
                            "E0106",
                            format!("parameter `{p}` is declared twice"),
                            Some(start),
                        ));
                    }
                    seen.push(p.clone());
                }
                // skip `( ... ) =>`
                while !self.is_sym(Sym::Arrow) {
                    self.advance();
                }
                self.advance();
                return self.lambda_body(params, start);
            }
        }
        if self.is_kw(Kw::If) {
            let start = self.advance().span;
            let c = self.expr()?;
            self.expect_word("then")
                .map_err(|d| d.with_hint("an `if` inside an expression is `if c then a else b`"))?;
            let a = self.expr()?;
            self.expect_kw(Kw::Else)?;
            let b = self.expr()?;
            let span = start.to(b.span);
            return Ok(mk(ExprKind::Cond(Box::new(c), Box::new(a), Box::new(b)), span));
        }
        self.at_expr()
    }

    /// If the tokens at the cursor are `( ident, ... ) =>`, return the names.
    fn arrow_params(&self) -> Option<Vec<String>> {
        let mut k = 1;
        let mut names = Vec::new();
        loop {
            match &self.peek_at(k).tok {
                Tok::Sym(Sym::RParen) => break,
                Tok::Ident(n) => {
                    names.push(n.clone());
                    k += 1;
                    match &self.peek_at(k).tok {
                        Tok::Sym(Sym::Comma) => k += 1,
                        Tok::Sym(Sym::RParen) => break,
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        (self.peek_at(k + 1).tok == Tok::Sym(Sym::Arrow)).then_some(names)
    }

    fn lambda_body(&mut self, params: Vec<String>, start: Span) -> PResult<Expr> {
        let e = self.expr()?;
        let span = start.to(e.span);
        let body = Block {
            stmts: vec![Stmt {
                kind: StmtKind::Return(Some(e)),
                span,
            }],
        };
        Ok(mk(
            ExprKind::Lambda(Rc::new(FnDef {
                name: None,
                units: vec![None; params.len()],
                params,
                returns: None,
                uses: None,
                body,
                span: start,
            })),
            span,
        ))
    }

    /// `e at w` (lowest binary level).
    fn at_expr(&mut self) -> PResult<Expr> {
        let mut e = self.with_expr()?;
        while self.eat_kw(Kw::At) {
            self.link()?;
            let w = self.with_expr()?;
            let span = e.span.to(w.span);
            e = mk(
                ExprKind::EvalIn {
                    expr: Box::new(e),
                    world: Box::new(w),
                },
                span,
            );
        }
        Ok(e)
    }

    /// `base with x = 1, do y = 2`
    fn with_expr(&mut self) -> PResult<Expr> {
        let base = self.pipe()?;
        if !self.eat_kw(Kw::With) {
            return Ok(base);
        }
        let mut items = Vec::new();
        loop {
            let item = if self.eat_kw(Kw::Do) {
                let (name, span) = self.ident("the name to intervene on")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                WorldItem::Intervene {
                    name,
                    expr: Rc::new(self.pipe()?),
                    span,
                }
            } else if self.eat_kw(Kw::Assume) {
                WorldItem::Assume(Rc::new(self.pipe()?))
            } else {
                let (name, span) = self.ident("a definition such as `price = 90`")?;
                self.expect_sym(Sym::Assign, "`=`")?;
                WorldItem::Bind {
                    name,
                    expr: Rc::new(self.pipe()?),
                    span,
                }
            };
            items.push(item);
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        let span = base.span;
        Ok(mk(
            ExprKind::Fork {
                base: Box::new(base),
                items,
            },
            span,
        ))
    }

    fn pipe(&mut self) -> PResult<Expr> {
        let mut lhs = self.or()?;
        while self.eat_sym(Sym::Pipe) {
            self.link()?;
            let rhs = self.unary()?;
            let span = lhs.span.to(rhs.span);
            lhs = match rhs.kind {
                ExprKind::Call(f, mut args) => {
                    args.insert(0, lhs);
                    mk(ExprKind::Call(f, args), span)
                }
                _ => mk(ExprKind::Call(Box::new(rhs), vec![lhs]), span),
            };
        }
        Ok(lhs)
    }

    fn or(&mut self) -> PResult<Expr> {
        let mut lhs = self.and()?;
        while self.eat_kw(Kw::Or) {
            self.link()?;
            let rhs = self.and()?;
            let span = lhs.span.to(rhs.span);
            lhs = mk(ExprKind::Or(Box::new(lhs), Box::new(rhs)), span);
        }
        Ok(lhs)
    }

    fn and(&mut self) -> PResult<Expr> {
        let mut lhs = self.not()?;
        while self.eat_kw(Kw::And) {
            self.link()?;
            let rhs = self.not()?;
            let span = lhs.span.to(rhs.span);
            lhs = mk(ExprKind::And(Box::new(lhs), Box::new(rhs)), span);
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
            return Ok(mk(ExprKind::Unary(UnOp::Not, Box::new(inner)), span));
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
        let lhs = self.as_expr()?;
        if let Some(op) = self.cmp_op() {
            self.advance();
            let rhs = self.as_expr()?;
            if self.cmp_op().is_some() {
                return Err(
                    Diagnostic::error("E0103", "comparisons cannot be chained", Some(self.peek().span))
                        .with_hint("combine them with `and`, e.g. `0 <= x and x <= 1`"),
                );
            }
            let span = lhs.span.to(rhs.span);
            return Ok(mk(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span));
        }
        Ok(lhs)
    }

    /// `distance as km`
    fn as_expr(&mut self) -> PResult<Expr> {
        let mut e = self.plus_minus()?;
        while self.is_word("as") {
            self.link()?;
            self.advance();
            let at = self.peek().span;
            let unit = self.named_unit("`as`")?;
            let span = e.span.to(at);
            e = mk(ExprKind::As(Box::new(e), unit), span);
        }
        Ok(e)
    }

    /// One name inside a unit: a unit, or `'u` where unit variables are allowed.
    fn unit_word(&mut self) -> PResult<String> {
        match &self.peek().tok {
            Tok::UnitVar(v) if self.unit_vars => {
                let v = format!("'{v}");
                self.advance();
                Ok(v)
            }
            Tok::UnitVar(_) => Err(self
                .unexpected("a unit name")
                .with_hint("unit variables such as `'u` are written only in function signatures")),
            _ => Ok(self.ident("a unit name")?.0),
        }
    }

    /// A unit after `as`, `in`, `:` or `->`: `km`, `m^2`, `'u` or `[km/h]`.
    fn named_unit(&mut self, after: &str) -> PResult<Unit> {
        match &self.peek().tok {
            Tok::Ident(_) | Tok::UnitVar(_) => {
                let n = self.unit_word()?;
                let mut exp = 1;
                if self.eat_sym(Sym::Caret) {
                    exp = self.unit_exponent()?;
                }
                Ok(vec![(n, exp)])
            }
            Tok::Sym(Sym::LBracket) => Ok(self.unit_suffix()?.unwrap_or_default()),
            _ => Err(self
                .unexpected(&format!("a unit after {after}"))
                .with_hint("write e.g. `km`, `m^2` or `[km/h]`")),
        }
    }

    /// `mean +- sd`
    fn plus_minus(&mut self) -> PResult<Expr> {
        let lhs = self.add()?;
        if self.eat_sym(Sym::PlusMinus) {
            let rhs = self.add()?;
            let span = lhs.span.to(rhs.span);
            return Ok(mk(ExprKind::Uncertain(Box::new(lhs), Box::new(rhs)), span));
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
            self.link()?;
            let rhs = self.mul()?;
            let span = lhs.span.to(rhs.span);
            lhs = mk(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span);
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
            self.link()?;
            let rhs = self.unary()?;
            let span = lhs.span.to(rhs.span);
            lhs = mk(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span);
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
            return Ok(mk(ExprKind::Unary(UnOp::Neg, Box::new(inner)), span));
        }
        self.power()
    }

    /// `a ^ b`, right-associative, binding tighter than unary minus on its left.
    fn power(&mut self) -> PResult<Expr> {
        let base = self.postfix()?;
        if self.eat_sym(Sym::Caret) {
            self.enter()?;
            let exp = self.unary()?;
            self.leave();
            let span = base.span.to(exp.span);
            return Ok(mk(ExprKind::Binary(BinOp::Pow, Box::new(base), Box::new(exp)), span));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            match self.peek().tok {
                Tok::Sym(Sym::LParen) => {
                    self.link()?;
                    let open = self.advance().span;
                    let mut args = Vec::new();
                    while !self.is_sym(Sym::RParen) {
                        if matches!(self.peek().tok, Tok::Eof) {
                            return Err(Diagnostic::error("E0102", "this `(` is never closed", Some(open)));
                        }
                        args.push(self.expr()?);
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                    let end = self.close(Sym::RParen, open, "`)` or `,`")?;
                    let span = e.span.to(end);
                    e = mk(ExprKind::Call(Box::new(e), args), span);
                }
                Tok::Sym(Sym::LBracket) => {
                    self.link()?;
                    self.advance();
                    let idx = self.expr()?;
                    let end = self.expect_sym(Sym::RBracket, "`]`")?;
                    let span = e.span.to(end);
                    e = mk(ExprKind::Index(Box::new(e), Box::new(idx)), span);
                }
                Tok::Sym(Sym::Dot) => {
                    self.link()?;
                    self.advance();
                    let (name, end) = self.ident("a field name")?;
                    let span = e.span.to(end);
                    e = mk(ExprKind::Field(Box::new(e), name), span);
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// After a number literal: an optional unit, `usd` or `[m/s^2]`.
    fn unit_suffix(&mut self) -> PResult<Option<Unit>> {
        match &self.peek().tok {
            Tok::Ident(n)
                if !NOT_UNITS.contains(&n.as_str())
                    && !matches!(self.peek_at(1).tok, Tok::Sym(Sym::Assign | Sym::LParen | Sym::Arrow)) =>
            {
                let n = n.clone();
                self.advance();
                let mut exp = 1;
                if self.is_sym(Sym::Caret) && self.peek().glued {
                    self.advance();
                    exp = self.unit_exponent()?;
                }
                Ok(Some(vec![(n, exp)]))
            }
            Tok::Sym(Sym::LBracket) => {
                let open = self.advance().span;
                let mut unit: Vec<(String, i32)> = Vec::new();
                let mut sign = 1;
                loop {
                    let n = self.unit_word()?;
                    let mut exp = 1;
                    if self.eat_sym(Sym::Caret) {
                        exp = self.unit_exponent()?;
                    }
                    match unit.iter_mut().find(|(u, _)| *u == n) {
                        Some(slot) => slot.1 += sign * exp,
                        None => unit.push((n, sign * exp)),
                    }
                    if self.eat_sym(Sym::Star) {
                        sign = 1;
                    } else if self.eat_sym(Sym::Slash) {
                        sign = -1;
                    } else {
                        break;
                    }
                }
                if !self.is_sym(Sym::RBracket) {
                    return Err(Diagnostic::error(
                        "E0109",
                        "a unit is written like `[m/s^2]` or `[usd/hour]`",
                        Some(open),
                    ));
                }
                self.advance();
                unit.retain(|(_, e)| *e != 0);
                unit.sort();
                Ok(Some(unit))
            }
            _ => Ok(None),
        }
    }

    fn unit_exponent(&mut self) -> PResult<i32> {
        let neg = self.eat_sym(Sym::Minus);
        match self.peek().tok {
            Tok::Int(v) if v <= 64 => {
                self.advance();
                Ok(if neg { -(v as i32) } else { v as i32 })
            }
            _ => Err(Diagnostic::error(
                "E0109",
                "unit exponents are small whole numbers",
                Some(self.peek().span),
            )),
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.peek().clone();
        match t.tok {
            Tok::Int(_) | Tok::Float(_) => {
                self.advance();
                let lit = match t.tok {
                    Tok::Int(v) => mk(ExprKind::Int(v), t.span),
                    Tok::Float(v) => mk(ExprKind::Float(v), t.span),
                    _ => unreachable!(),
                };
                Ok(match self.unit_suffix()? {
                    Some(u) => mk(ExprKind::Quantity(Box::new(lit), u), t.span),
                    None => lit,
                })
            }
            Tok::Str(s) => {
                self.advance();
                Ok(mk(ExprKind::Str(s), t.span))
            }
            Tok::Template(parts) => {
                self.advance();
                let mut out = Vec::new();
                for p in parts {
                    match p {
                        TemplatePart::Lit(s) => out.push(StrPart::Lit(s)),
                        TemplatePart::Expr(src, origin) => {
                            let toks = lex_fragment(&src, origin)?;
                            let mut sub = Parser {
                                toks,
                                pos: 0,
                                depth: self.depth,
                                links: self.links,
                                unit_vars: false,
                            };
                            let e = sub.expr()?;
                            self.links = sub.links;
                            if !matches!(sub.peek().tok, Tok::Eof) {
                                return Err(sub.unexpected("`}` to close the interpolation"));
                            }
                            out.push(StrPart::Expr(e));
                        }
                    }
                }
                Ok(mk(ExprKind::Interp(out), t.span))
            }
            Tok::Ident(n) => {
                self.advance();
                Ok(mk(ExprKind::Ident(n), t.span))
            }
            Tok::Kw(Kw::True) => {
                self.advance();
                Ok(mk(ExprKind::Bool(true), t.span))
            }
            Tok::Kw(Kw::False) => {
                self.advance();
                Ok(mk(ExprKind::Bool(false), t.span))
            }
            Tok::Kw(Kw::None) => {
                self.advance();
                Ok(mk(ExprKind::None, t.span))
            }
            Tok::Sym(Sym::LParen) => {
                self.advance();
                if matches!(self.peek().tok, Tok::Eof) {
                    return Err(Diagnostic::error("E0102", "this `(` is never closed", Some(t.span)));
                }
                let e = self.expr()?;
                if matches!(self.peek().tok, Tok::Eof) {
                    return Err(Diagnostic::error("E0102", "this `(` is never closed", Some(t.span)));
                }
                self.close(Sym::RParen, t.span, "`)`")?;
                Ok(e)
            }
            Tok::Sym(Sym::LBracket) => {
                self.advance();
                let mut items = Vec::new();
                while !self.is_sym(Sym::RBracket) {
                    if matches!(self.peek().tok, Tok::Eof) {
                        return Err(Diagnostic::error("E0102", "this `[` is never closed", Some(t.span)));
                    }
                    items.push(self.expr()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                let end = self.close(Sym::RBracket, t.span, "`]` or `,`")?;
                Ok(mk(ExprKind::List(items), t.span.to(end)))
            }
            Tok::Sym(Sym::LBrace) => {
                self.advance();
                let mut fields: Vec<(String, Expr)> = Vec::new();
                while !self.is_sym(Sym::RBrace) {
                    if matches!(self.peek().tok, Tok::Eof) {
                        return Err(Diagnostic::error("E0102", "this `{` is never closed", Some(t.span)));
                    }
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
                let end = self.close(Sym::RBrace, t.span, "`}` or `,`")?;
                Ok(mk(ExprKind::Record(fields), t.span.to(end)))
            }
            Tok::Kw(Kw::Fn) => {
                self.advance();
                let (def, block) = self.fn_rest(None, t.span)?;
                if block {
                    return Err(Diagnostic::error(
                        "E0101",
                        "an anonymous function must have a one-line body",
                        Some(t.span),
                    )
                    .with_hint("write `fn(x) = x * 2` or `x => x * 2`, or declare a named function"));
                }
                Ok(mk(ExprKind::Lambda(Rc::new(def)), t.span))
            }
            Tok::Kw(Kw::Track) => {
                self.advance();
                let inner = self.or()?;
                let span = t.span.to(inner.span);
                Ok(mk(ExprKind::Track(Box::new(inner)), span))
            }
            Tok::Kw(Kw::From) => self.query(t.span),
            Tok::Kw(Kw::If) => self.expr(),
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// `from src [where c] [group by k, ...] [select a, b = e, ...] [order by e [desc], ...] [limit n]`
    fn query(&mut self, start: Span) -> PResult<Expr> {
        self.advance();
        let source = self.pipe()?;
        let filter = if self.eat_kw(Kw::Where) { Some(self.or()?) } else { None };
        let mut group_by = Vec::new();
        if self.eat_kw(Kw::Group) {
            self.expect_kw(Kw::By)?;
            group_by.push(self.ident("a column name")?.0);
            while self.eat_sym(Sym::Comma) {
                group_by.push(self.ident("a column name")?.0);
            }
        }
        let mut select = Vec::new();
        if self.eat_kw(Kw::Select) {
            loop {
                let item = if matches!(self.peek().tok, Tok::Ident(_)) && self.peek_at(1).tok == Tok::Sym(Sym::Assign) {
                    let (n, _) = self.ident("a column name")?;
                    self.advance();
                    (n, self.or()?)
                } else {
                    let e = self.or()?;
                    let name = match &e.kind {
                        ExprKind::Ident(n) => n.clone(),
                        _ => crate::printer::expr_to_string(&e),
                    };
                    (name, e)
                };
                select.push(item);
                if !self.eat_sym(Sym::Comma) {
                    break;
                }
            }
        }
        let mut order_by = Vec::new();
        if self.eat_kw(Kw::Order) {
            self.expect_kw(Kw::By)?;
            loop {
                let e = self.or()?;
                let desc = if self.is_word("desc") {
                    self.advance();
                    true
                } else {
                    if self.is_word("asc") {
                        self.advance();
                    }
                    false
                };
                order_by.push((e, desc));
                if !self.eat_sym(Sym::Comma) {
                    break;
                }
            }
        }
        let limit = if self.eat_kw(Kw::Limit) { Some(self.or()?) } else { None };
        if !group_by.is_empty() && select.is_empty() {
            return Err(Diagnostic::error(
                "E0110",
                "`group by` needs a `select` saying what to compute per group",
                Some(start),
            )
            .with_hint("e.g. `group by region select region, total = sum(orders)`"));
        }
        Ok(mk(
            ExprKind::Query(Box::new(Query {
                source,
                filter,
                group_by,
                select,
                order_by,
                limit,
            })),
            start,
        ))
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
        assert_eq!(roundtrip("-x ^ 2"), "-x ^ 2");
        assert_eq!(roundtrip("2 ^ 3 ^ 2"), "2 ^ 3 ^ 2");
        assert_eq!(roundtrip("a + b +- c"), "a + b +- c");
    }

    #[test]
    fn spans_survive_a_reparse_of_the_printed_text() {
        let src = "x = (a +- 2) * normal(1, 2) + [1, {k: b}][0].k + (if c then 1 else 2) + (q at w) + (from r where v > 1 select v order by v limit 2)[0].v\n";
        let StmtKind::Assign { value, .. } = &parse(src).unwrap().stmts[0].kind else {
            panic!()
        };
        let spans = expr_spans(value);
        let mut back = parse_expression(&crate::printer::expr_to_string(value)).unwrap();
        assert_ne!(expr_spans(&back), spans);
        assert!(set_expr_spans(&mut back, &spans));
        assert_eq!(expr_spans(&back), spans);
        assert!(!set_expr_spans(&mut back, &spans[1..]));
    }

    #[test]
    fn declared_effects_on_functions() {
        let p = parse("fn roll() uses random = random()\nfn io(p) -> usd uses fs_read, fs_write, fs_read:\n    return 1 usd\nfn pure(x) uses none = x\nfn plain() = 1\n").unwrap();
        let uses: Vec<Option<Vec<String>>> = p
            .stmts
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Fn(f) => f.uses.clone(),
                _ => panic!(),
            })
            .collect();
        let v = |xs: &[&str]| Some(xs.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(uses, vec![v(&["random"]), v(&["fs_read", "fs_write"]), v(&[]), None]);
        let e = parse("fn f() uses network = 1\n").unwrap_err();
        assert_eq!(e.code, "E0112");
        // an anonymous function keeps its declared effects when printed
        let text = "fn(x) uses none = x + 1";
        assert_eq!(crate::printer::expr_to_string(&parse_expression(text).unwrap()), text);
        // `uses` stays an ordinary name elsewhere
        assert!(parse("uses = 3\nshow uses\n").is_ok());
    }

    #[test]
    fn declared_units_on_functions() {
        let p = parse(
            "fn speed(d: km, t: h) -> [km/h] = d / t\nfn g(a, b: m^2):\n    return a\nf = fn(x: usd) -> usd = x\n",
        )
        .unwrap();
        let StmtKind::Fn(f) = &p.stmts[0].kind else { panic!() };
        assert_eq!(f.units, vec![Some(vec![("km".into(), 1)]), Some(vec![("h".into(), 1)])]);
        assert_eq!(f.returns, Some(vec![("h".into(), -1), ("km".into(), 1)]));
        let StmtKind::Fn(g) = &p.stmts[1].kind else { panic!() };
        assert_eq!(g.units, vec![None, Some(vec![("m".into(), 2)])]);
        assert_eq!(g.returns, None);
        // an annotated anonymous function prints in a form that keeps its units
        let StmtKind::Assign { value, .. } = &p.stmts[2].kind else {
            panic!()
        };
        let text = crate::printer::expr_to_string(value);
        assert_eq!(text, "fn(x: usd) -> usd = x");
        assert_eq!(crate::printer::expr_to_string(&parse_expression(&text).unwrap()), text);
        assert!(parse("fn f(x:) = x\n").is_err());
        let p = parse("g = fn(t: 'u, d: s) -> ['u/s] = t / d\n").unwrap();
        let StmtKind::Assign { value, .. } = &p.stmts[0].kind else {
            panic!()
        };
        let text = crate::printer::expr_to_string(value);
        assert_eq!(text, "fn(t: 'u, d: s) -> ['u/s] = t / d");
        assert_eq!(crate::printer::expr_to_string(&parse_expression(&text).unwrap()), text);
    }

    #[test]
    fn units_and_percent() {
        assert_eq!(roundtrip("100 usd"), "100 usd");
        assert_eq!(roundtrip("9.8 [m/s^2]"), "9.8 [m/s^2]");
        assert_eq!(roundtrip("3 m^2"), "3 m^2");
        assert_eq!(roundtrip("12%"), "0.12");
        assert_eq!(roundtrip("if x > 3 then 1 else 2"), "if x > 3 then 1 else 2");
        // `as` binds looser than `+-` and arithmetic, tighter than comparison
        assert_eq!(roundtrip("d / t as [km/h]"), "d / t as [km/h]");
        assert_eq!(roundtrip("a + b as km > 3"), "a + b as km > 3");
        assert_eq!(roundtrip("(x as m) +- 1"), "(x as m) +- 1");
        let p = parse("unit km = 1000 m\nunit = 3\nshow unit(x)\n").unwrap();
        assert!(matches!(&p.stmts[0].kind, StmtKind::UnitDef { name, .. } if name == "km"));
        assert!(matches!(&p.stmts[1].kind, StmtKind::Assign { name, .. } if name == "unit"));
        assert!(matches!(&p.stmts[2].kind, StmtKind::Show(_)));
        let p = parse("show d in [km/h]\npublish w to \"f.json\"\npublish = 3\n").unwrap();
        assert!(matches!(&p.stmts[0].kind, StmtKind::ShowIn { unit, .. } if unit.len() == 2));
        assert!(matches!(&p.stmts[1].kind, StmtKind::Publish { .. }));
        assert!(matches!(&p.stmts[2].kind, StmtKind::Assign { .. }));
    }

    #[test]
    fn pipe_lambda_and_with() {
        assert_eq!(roundtrip("xs |> map(x => x * 2) |> sum"), "sum(map(xs, x => x * 2))");
        assert_eq!(roundtrip("(a, b) => a + b"), "(a, b) => a + b");
        assert_eq!(
            roundtrip("base with price = 90, do q = 3"),
            "base with price = 90, do q = 3"
        );
        assert_eq!(roundtrip("revenue at q2"), "revenue at q2");
    }

    #[test]
    fn chained_comparison_is_rejected() {
        assert_eq!(parse_expression("a < b < c").unwrap_err().code, "E0103");
    }

    #[test]
    fn worlds_blocks_and_compare() {
        let src = "world b:\n    price = 100\n    quantity = 20\n\nworld e from b:\n    quantity = 30\n\nfn profit(price, quantity) = price * quantity\ncompare profit across b, e\n";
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
    fn if_elif_else_and_loops() {
        let src =
            "if a:\n    x = 1\nelif b:\n    x = 2\nelse:\n    x = 3\nfor i in xs:\n    if i > 2: break\n    show i\n";
        let p = parse(src).unwrap();
        assert_eq!(p.stmts.len(), 2);
    }

    #[test]
    fn explain_change_with_factors() {
        let p = parse("explain perf from prev to cur by data, policy\n").unwrap();
        match &p.stmts[0].kind {
            StmtKind::ExplainChange { attribute, .. } => assert_eq!(attribute.as_ref().unwrap().len(), 2),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn queries() {
        let src = "top = from rows\n    where region != \"east\"\n    select region, revenue = orders * price\n    order by revenue desc\n    limit 2\n";
        let p = parse(src).unwrap();
        match &p.stmts[0].kind {
            StmtKind::Assign { value, .. } => match &value.kind {
                ExprKind::Query(q) => {
                    assert!(q.filter.is_some());
                    assert_eq!(q.select.len(), 2);
                    assert!(q.order_by[0].1);
                    assert!(q.limit.is_some());
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn interpolation() {
        let e = parse_expression("\"profit {p + 1} usd\"").unwrap();
        assert!(matches!(e.kind, ExprKind::Interp(ref parts) if parts.len() == 3));
        let err = parse("x = \"a {1 +} b\"\n").unwrap_err();
        assert_eq!(err.span.unwrap().line, 1);
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let src = format!("x = {}1{}\n", "(".repeat(5000), ")".repeat(5000));
        assert_eq!(parse(&src).unwrap_err().code, "E0104");
    }

    #[test]
    fn long_operator_chains_are_an_error_not_a_crash() {
        let chain = |n: usize, op: &str| format!("x = 1{}\n", format!(" {op} 1").repeat(n));
        for op in ["+", "*", "or", "and"] {
            assert!(parse(&chain(MAX_CHAIN, op)).is_ok(), "{op}");
            assert_eq!(parse(&chain(MAX_CHAIN + 1, op)).unwrap_err().code, "E0104", "{op}");
        }
        let pipe = |n: usize| format!("x = 1{}\n", " |> f".repeat(n));
        assert!(parse(&pipe(MAX_CHAIN)).is_ok());
        assert_eq!(parse(&pipe(MAX_CHAIN + 1)).unwrap_err().code, "E0104");
        // calls, fields and indexes chain too
        assert_eq!(
            parse(&format!("x = f{}\n", "()".repeat(MAX_CHAIN + 1)))
                .unwrap_err()
                .code,
            "E0104"
        );
        assert_eq!(
            parse(&format!("x = a{}\n", ".b".repeat(MAX_CHAIN + 1)))
                .unwrap_err()
                .code,
            "E0104"
        );
        assert_eq!(
            parse(&format!("x = a{}\n", "[0]".repeat(MAX_CHAIN + 1)))
                .unwrap_err()
                .code,
            "E0104"
        );
        // the count is per statement: siblings each get the whole allowance
        let half = format!("1{}", " + 1".repeat(MAX_CHAIN / 2 + 1));
        let lines: String = (0..4).map(|i| format!("x{i} = {half}\n")).collect();
        assert!(parse(&lines).is_ok());
        let world: String = (0..4).map(|i| format!("    y{i} = {half}\n")).collect();
        assert!(parse(&format!("world w:\n{world}")).is_ok());
        // ... and a statement inside a block continues its parent's count
        let body = format!("fn f(a):\n    return a{}\n", " + 1".repeat(MAX_CHAIN + 1));
        assert_eq!(parse(&body).unwrap_err().code, "E0104");
    }

    #[test]
    fn helpful_errors() {
        assert_eq!(parse("if x\n    y = 1\n").unwrap_err().code, "E0101");
        assert_eq!(parse("if x:\ny = 1\n").unwrap_err().code, "E0108");
        let e = parse("world a {\n").unwrap_err();
        assert_eq!(e.code, "E0101");
        assert_eq!(parse("f(1, 2\n").unwrap_err().code, "E0102");
    }
}
