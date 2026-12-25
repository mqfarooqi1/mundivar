//! `mundivar fmt`: the one layout of Mundivar programs.
//!
//! The program is parsed and printed again in canonical form: four-space
//! indentation, one statement per line, single spaces around operators and
//! after commas, at most one blank line in a row, and a blank line around
//! every top-level block (`world`, `fn`, `if`, loops). Numbers and strings
//! are copied as written, comments stay where they were, and blank lines the
//! author left between statements are kept (collapsed to one).
//!
//! The result is parsed again and compared with the original program; if
//! anything but positions differs, formatting is refused rather than
//! changing what the program means.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::printer::{unit_annotation, Printer};
use std::collections::HashSet;

struct Comment {
    start: usize,
    line: u32,
    text: String,
}

struct Fmt<'a> {
    src: &'a str,
    p: Printer<'a>,
    out: String,
    comments: Vec<Comment>,
    next_comment: usize,
    blank: HashSet<u32>,
    /// source line of the last item written
    last_line: u32,
    /// whether the last item written was code (a trailing comment may follow)
    last_was_code: bool,
    /// a block header was just written: no blank line before its first item
    at_block_start: bool,
}

type R<T> = Result<T, Diagnostic>;

/// A query longer than this, indentation included, gets a clause per line.
const MAX_LINE: usize = 88;

/// Format a whole program. Fails on a syntax error, or (never expected) when
/// the formatted text would not parse to the same program.
pub fn format(src: &str) -> R<String> {
    let crlf = src.contains("\r\n");
    let prog = crate::parse(src)?;
    let tokens = crate::lexer::lex(src)?;
    let mut f = Fmt {
        src,
        p: Printer::with_source(src),
        out: String::new(),
        comments: find_comments(src, &tokens),
        next_comment: 0,
        blank: blank_lines(src),
        last_line: 0,
        last_was_code: false,
        at_block_start: false,
    };
    f.block(&prog.stmts, 0, true)?;
    f.flush_comments(usize::MAX, 0, None, false);
    let mut text = f.out.trim_end().to_string();
    if !text.is_empty() {
        text.push('\n');
    }
    let again = crate::parse(&text).map_err(|d| internal(&format!("the result does not parse: {}", d.message)))?;
    if without_spans(&format!("{prog:?}")) != without_spans(&format!("{again:?}")) {
        return Err(internal("the result would be a different program"));
    }
    if crlf {
        text = text.replace('\n', "\r\n");
    }
    Ok(text)
}

fn internal(what: &str) -> Diagnostic {
    Diagnostic::error("E0901", format!("cannot format this program: {what}"), None)
        .with_hint("this is a bug in `mundivar fmt`; the file was left unchanged")
}

/// Comments are the `#` that no token covers (a `#` inside a string is part
/// of the string token); each runs to the end of its line.
fn find_comments(src: &str, tokens: &[crate::lexer::Token]) -> Vec<Comment> {
    let mut covered = vec![false; src.len() + 1];
    for t in tokens {
        for c in covered.iter_mut().take(t.span.end.min(src.len())).skip(t.span.start) {
            *c = true;
        }
    }
    let mut out = Vec::new();
    let mut line = 1u32;
    let mut skip_to_eol = false;
    for (b, c) in src.char_indices() {
        if c == '\n' {
            line += 1;
            skip_to_eol = false;
            continue;
        }
        if skip_to_eol || c != '#' || covered[b] {
            continue;
        }
        let eol = src[b..].find('\n').map_or(src.len(), |i| b + i);
        out.push(Comment {
            start: b,
            line,
            text: src[b..eol].trim_end().to_string(),
        });
        skip_to_eol = true;
    }
    out
}

/// Every comment as (line, text without the leading `#` and one space,
/// whether it stands on a line of its own), in order. Used by `mundivar doc`.
pub fn line_comments(src: &str) -> Result<Vec<(u32, String, bool)>, Diagnostic> {
    let tokens = crate::lexer::lex(src)?;
    Ok(find_comments(src, &tokens)
        .into_iter()
        .map(|c| {
            let own = src[..c.start].rsplit('\n').next().is_some_and(|b| b.trim().is_empty());
            let t = c.text.trim_start_matches('#');
            (
                c.line,
                t.strip_prefix(' ').unwrap_or(t).trim_end_matches('\r').to_string(),
                own,
            )
        })
        .collect())
}

fn blank_lines(src: &str) -> HashSet<u32> {
    src.split('\n')
        .enumerate()
        .filter(|(_, l)| l.trim().is_empty())
        .map(|(i, _)| i as u32 + 1)
        .collect()
}

/// Remove every `Span { … }` from a debug rendering.
fn without_spans(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("Span {") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let close = after.find('}').map_or(after.len(), |j| j + 1);
        rest = &after[close..];
    }
    out.push_str(rest);
    out
}

/// The last source line any part of `x` starts on.
fn last_line<T: std::fmt::Debug>(x: &T) -> u32 {
    let d = format!("{x:?}");
    d.match_indices("line: ")
        .filter_map(|(i, m)| {
            let n: String = d[i + m.len()..].chars().take_while(char::is_ascii_digit).collect();
            n.parse().ok()
        })
        .max()
        .unwrap_or(0)
}

fn is_block(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::If { .. } | StmtKind::While { .. } | StmtKind::For { .. } | StmtKind::World { .. } => true,
        StmtKind::Fn(f) => !is_inline(f),
        StmtKind::Assign { value, .. } => matches!(&value.kind, ExprKind::Lambda(f) if !is_inline(f)),
        _ => false,
    }
}

/// `fn f(x) = e`, written on one line.
fn is_inline(f: &FnDef) -> bool {
    matches!(f.body.stmts.as_slice(), [Stmt { kind: StmtKind::Return(Some(_)), span }] if span.line == f.span.line)
}

impl Fmt<'_> {
    fn src_at(&self, span: Span) -> &str {
        self.src.get(span.start..).unwrap_or("")
    }

    fn e(&self, x: &Expr) -> R<String> {
        let t = self.p.expr(x);
        if t.contains("<block of ") {
            return Err(Diagnostic::error(
                "E0902",
                "`mundivar fmt` cannot yet lay out a multi-line function inside an expression",
                Some(x.span),
            )
            .with_hint("define it with `fn name(...):` and refer to it by name"));
        }
        Ok(t)
    }

    fn ensure_blank(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    /// Keep one blank line where the author left at least one.
    fn gap(&mut self, next_line: u32) {
        if self.at_block_start || self.last_line == 0 {
            return;
        }
        if (self.last_line + 1..next_line).any(|l| self.blank.contains(&l)) {
            self.ensure_blank();
        }
    }

    /// Write every comment that starts before `before`. A comment on the line
    /// the last code ended on stays at the end of that line. `attach_from`:
    /// the first line of a comment run that belongs to the next top-level
    /// block, which gets the block's leading blank line.
    /// `blank_first`: put a blank line before the first own-line comment.
    /// Returns whether a comment line was written after a blank line.
    fn flush_comments(&mut self, before: usize, indent: usize, attach_from: Option<u32>, blank_first: bool) -> bool {
        let mut blank_first = blank_first;
        let mut wrote_blank = false;
        while let Some(c) = self.comments.get(self.next_comment) {
            if c.start >= before {
                break;
            }
            let (line, text) = (c.line, c.text.clone());
            self.next_comment += 1;
            if self.last_was_code && line == self.last_line && self.out.ends_with('\n') {
                self.out.pop();
                self.out.push_str("  ");
                self.out.push_str(&text);
                self.out.push('\n');
                self.last_was_code = false;
                continue;
            }
            if blank_first || attach_from.is_some_and(|a| line == a) {
                self.ensure_blank();
                wrote_blank = true;
            } else {
                self.gap(line);
            }
            self.out.push_str(&"    ".repeat(indent));
            self.out.push_str(&text);
            self.out.push('\n');
            self.last_line = line;
            self.last_was_code = false;
            self.at_block_start = false;
            blank_first = false;
        }
        wrote_blank
    }

    /// The first line of the comment-only lines directly above `line`.
    fn attached_comments(&self, line: u32) -> Option<u32> {
        let own: HashSet<u32> = self
            .comments
            .iter()
            .filter(|c| {
                self.src[..c.start]
                    .rsplit('\n')
                    .next()
                    .is_some_and(|b| b.trim().is_empty())
            })
            .map(|c| c.line)
            .collect();
        let mut first = None;
        let mut l = line.checked_sub(1)?;
        while l > 0 && own.contains(&l) {
            first = Some(l);
            l -= 1;
        }
        first
    }

    fn code(&mut self, indent: usize, text: &str, line: u32) {
        self.out.push_str(&"    ".repeat(indent));
        self.out.push_str(text);
        self.out.push('\n');
        self.last_line = line;
        self.last_was_code = true;
        self.at_block_start = false;
    }

    fn header(&mut self, indent: usize, text: &str, line: u32) {
        self.code(indent, text, line);
        self.at_block_start = true;
    }

    fn block(&mut self, stmts: &[Stmt], indent: usize, top: bool) -> R<()> {
        let mut after_block = false;
        for s in stmts {
            let spaced = top && is_block(s);
            let attach = if spaced {
                self.attached_comments(s.span.line)
            } else {
                None
            };
            // the blank after a block goes before whatever follows it, a
            // comment included (but not a comment ending the block's last line)
            let wrote_blank = self.flush_comments(s.span.start, indent, attach, top && after_block);
            if (spaced && attach.is_none()) || (top && after_block && !wrote_blank) {
                self.ensure_blank();
            } else {
                self.gap(s.span.line);
            }
            self.stmt(s, indent)?;
            after_block = spaced;
        }
        Ok(())
    }

    fn signature(&self, f: &FnDef) -> String {
        let params: Vec<String> = f
            .params
            .iter()
            .zip(&f.units)
            .map(|(p, u)| match u {
                Some(u) => format!("{p}: {}", unit_annotation(u)),
                None => p.clone(),
            })
            .collect();
        let mut s = format!("({})", params.join(", "));
        if let Some(r) = &f.returns {
            s.push_str(&format!(" -> {}", unit_annotation(r)));
        }
        match f.uses.as_deref() {
            Some([]) => s.push_str(" uses none"),
            Some(list) => s.push_str(&format!(" uses {}", list.join(", "))),
            None => {}
        }
        s
    }

    /// `head = e` on one line, or `head:` and the body as a block.
    fn function(&mut self, head: &str, f: &FnDef, indent: usize, line: u32) -> R<()> {
        if is_inline(f) {
            let [Stmt {
                kind: StmtKind::Return(Some(e)),
                ..
            }] = f.body.stmts.as_slice()
            else {
                unreachable!("checked by is_inline")
            };
            let text = format!("{head} = {}", self.e(e)?);
            self.code(indent, &text, last_line(e).max(line));
        } else {
            self.header(indent, &format!("{head}:"), line);
            self.block(&f.body.stmts, indent + 1, false)?;
        }
        Ok(())
    }

    fn if_chain(
        &mut self,
        kw: &str,
        cond: &Expr,
        then: &Block,
        els: &Option<Block>,
        indent: usize,
        line: u32,
    ) -> R<()> {
        let text = format!("{kw} {}:", self.e(cond)?);
        self.header(indent, &text, line);
        self.block(&then.stmts, indent + 1, false)?;
        if let Some(b) = els {
            if let [Stmt {
                kind: StmtKind::If { cond, then, els },
                span,
            }] = b.stmts.as_slice()
            {
                if self.src_at(*span).starts_with("elif") {
                    return self.if_chain("elif", cond, then, els, indent, span.line);
                }
            }
            let line = b
                .stmts
                .first()
                .map_or(self.last_line, |s| s.span.line.saturating_sub(1));
            self.header(indent, "else:", line);
            self.block(&b.stmts, indent + 1, false)?;
        }
        Ok(())
    }

    /// `prefix` and a value. A query written over several lines, or too long
    /// for one, is laid out a clause per line, one level deeper.
    fn value(&mut self, ind: usize, prefix: &str, e: &Expr, end: u32) -> R<()> {
        let one = format!("{prefix}{}", self.e(e)?);
        let ExprKind::Query(q) = &e.kind else {
            self.code(ind, &one, end);
            return Ok(());
        };
        if last_line(e) == e.span.line && 4 * ind + one.len() <= MAX_LINE {
            self.code(ind, &one, end);
            return Ok(());
        }
        let first = format!("{prefix}from {}", self.e(&q.source)?);
        self.code(ind, &first, end);
        let mut clauses = Vec::new();
        if let Some(f) = &q.filter {
            clauses.push(format!("where {}", self.e(f)?));
        }
        if !q.group_by.is_empty() {
            clauses.push(format!("group by {}", q.group_by.join(", ")));
        }
        if !q.select.is_empty() {
            let items = q
                .select
                .iter()
                .map(|(n, x)| match &x.kind {
                    ExprKind::Ident(id) if id == n => Ok(n.clone()),
                    _ => Ok(format!("{n} = {}", self.e(x)?)),
                })
                .collect::<R<Vec<_>>>()?;
            clauses.push(format!("select {}", items.join(", ")));
        }
        if !q.order_by.is_empty() {
            let items = q
                .order_by
                .iter()
                .map(|(x, desc)| Ok(format!("{}{}", self.e(x)?, if *desc { " desc" } else { "" })))
                .collect::<R<Vec<_>>>()?;
            clauses.push(format!("order by {}", items.join(", ")));
        }
        if let Some(l) = &q.limit {
            clauses.push(format!("limit {}", self.e(l)?));
        }
        for c in clauses {
            self.code(ind + 1, &c, end);
        }
        Ok(())
    }

    fn list(&self, xs: &[Expr]) -> R<String> {
        Ok(xs.iter().map(|x| self.e(x)).collect::<R<Vec<_>>>()?.join(", "))
    }

    fn stmt(&mut self, s: &Stmt, ind: usize) -> R<()> {
        let line = s.span.line;
        let end = last_line(s).max(line);
        let simple = |me: &mut Self, text: String| {
            me.code(ind, &text, end);
            Ok(())
        };
        match &s.kind {
            StmtKind::Expr(e) => self.value(ind, "", e, end),
            StmtKind::Assign { name, value } => {
                let kw = if self.src_at(s.span).starts_with("world") && !self.src_at(s.span).starts_with(name.as_str())
                {
                    "world "
                } else {
                    ""
                };
                if let ExprKind::Lambda(f) = &value.kind {
                    if !is_inline(f) {
                        let head = format!("{kw}{name} = fn{}", self.signature(f));
                        return self.function(&head, f, ind, line);
                    }
                }
                self.value(ind, &format!("{kw}{name} = "), value, end)
            }
            StmtKind::Fn(f) => {
                let head = format!("fn {}{}", f.name.as_deref().unwrap_or(""), self.signature(f));
                self.function(&head, f, ind, line)
            }
            StmtKind::Return(None) => simple(self, "return".into()),
            StmtKind::Return(Some(e)) => simple(self, format!("return {}", self.e(e)?)),
            StmtKind::If { cond, then, els } => self.if_chain("if", cond, then, els, ind, line),
            StmtKind::While { cond, body } => {
                let text = format!("while {}:", self.e(cond)?);
                self.header(ind, &text, line);
                self.block(&body.stmts, ind + 1, false)
            }
            StmtKind::For { var, iter, body } => {
                let text = format!("for {var} in {}:", self.e(iter)?);
                self.header(ind, &text, line);
                self.block(&body.stmts, ind + 1, false)
            }
            StmtKind::Break => simple(self, "break".into()),
            StmtKind::Continue => simple(self, "continue".into()),
            StmtKind::World { name, parent, items } => {
                let from = parent.as_ref().map(|p| format!(" from {p}")).unwrap_or_default();
                self.header(ind, &format!("world {name}{from}:"), line);
                for it in items {
                    self.world_item(it, ind + 1)?;
                }
                Ok(())
            }
            StmtKind::Metric { name, expr } => simple(self, format!("metric {name} = {}", self.e(expr)?)),
            StmtKind::Group { name, members } => simple(self, format!("bundle {name} = [{}]", members.join(", "))),
            StmtKind::Compare { target, worlds } => simple(
                self,
                format!("compare {} across {}", self.e(target)?, self.list(worlds)?),
            ),
            StmtKind::Explain(e) => simple(self, format!("explain {}", self.e(e)?)),
            StmtKind::ExplainChange {
                target,
                from,
                to,
                attribute,
            } => {
                let mut t = format!("explain {} from {} to {}", self.e(target)?, self.e(from)?, self.e(to)?);
                if let Some(names) = attribute {
                    t.push_str(&format!(" by {}", names.join(", ")));
                }
                simple(self, t)
            }
            StmtKind::Sensitivity {
                target,
                world,
                by,
                variance,
            } => {
                let mut t = format!("sensitivity {} in {}", self.e(target)?, self.e(world)?);
                if let Some(b) = by {
                    t.push_str(&format!(" by {}", self.e(b)?));
                }
                if *variance {
                    t.push_str(" by variance");
                }
                simple(self, t)
            }
            StmtKind::Publish { world, path } => {
                simple(self, format!("publish {} to {}", self.e(world)?, self.e(path)?))
            }
            StmtKind::UnitDef { name, value } => simple(self, format!("unit {name} = {}", self.e(value)?)),
            StmtKind::Assume(e) => simple(self, format!("assume {}", self.e(e)?)),
            StmtKind::Verify(e) => simple(self, format!("verify {}", self.e(e)?)),
            StmtKind::Require(es) => {
                let rest = self.src_at(s.span).trim_start_matches("require").trim_start();
                let block_form = rest.starts_with(':')
                    && rest[1..].split('\n').next().is_some_and(|l| {
                        let l = l.trim();
                        l.is_empty() || l.starts_with('#')
                    });
                if block_form {
                    self.header(ind, "require:", line);
                    for e in es {
                        self.flush_comments(e.span.start, ind + 1, None, false);
                        self.gap(e.span.line);
                        let text = self.e(e)?;
                        self.code(ind + 1, &text, last_line(e));
                    }
                    Ok(())
                } else {
                    simple(self, format!("require {}", self.list(es)?))
                }
            }
            StmtKind::Show(e) => self.value(ind, "show ", e, end),
            StmtKind::ShowIn { value, unit } => {
                simple(self, format!("show {} in {}", self.e(value)?, unit_annotation(unit)))
            }
        }
    }

    fn world_item(&mut self, it: &WorldItem, ind: usize) -> R<()> {
        let (start, line) = match it {
            WorldItem::Bind { span, .. } | WorldItem::Intervene { span, .. } | WorldItem::Allow(_, span) => {
                (span.start, span.line)
            }
            WorldItem::Assume(e) | WorldItem::Asof(e) | WorldItem::Seed(e) => (e.span.start, e.span.line),
        };
        self.flush_comments(start, ind, None, false);
        self.gap(line);
        let end = last_line(it).max(line);
        if let WorldItem::Bind { name, expr, .. } = it {
            return self.value(ind, &format!("{name} = "), expr, end);
        }
        let text = match it {
            WorldItem::Bind { .. } => unreachable!("handled above"),
            WorldItem::Intervene { name, expr, .. } => format!("do {name} = {}", self.e(expr)?),
            WorldItem::Assume(e) => format!("assume {}", self.e(e)?),
            WorldItem::Allow(caps, _) => format!("allow {}", caps.join(", ")),
            WorldItem::Asof(e) => format!("asof {}", self.e(e)?),
            WorldItem::Seed(e) => format!("seed {}", self.e(e)?),
        };
        self.code(ind, &text, end);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::format;

    fn fmt(s: &str) -> String {
        format(s).unwrap_or_else(|d| panic!("{}: {}", d.code, d.message))
    }

    #[test]
    fn layout_is_normalized() {
        assert_eq!(fmt("x=1+2*3\nshow  x\n"), "x = 1 + 2 * 3\nshow x\n");
        assert_eq!(fmt("xs = [ 1,2 ,3 ]\n\n\n\nshow xs\n"), "xs = [1, 2, 3]\n\nshow xs\n");
        assert_eq!(fmt("show (1 + 2) * 3\nshow ((4))\n"), "show (1 + 2) * 3\nshow 4\n");
        assert_eq!(fmt("a = 1; b = 2\n"), "a = 1\nb = 2\n");
    }

    #[test]
    fn queries_keep_one_clause_per_line() {
        let src = "rows = [{a: 1}]\nnet = from rows\n  where a > 0\n  select a, b = a * 2\n  order by b desc\nshow from rows select a\n";
        assert_eq!(
            fmt(src),
            "rows = [{a: 1}]\nnet = from rows\n    where a > 0\n    select a, b = a * 2\n    order by b desc\nshow from rows select a\n"
        );
    }

    #[test]
    fn literals_are_kept_as_written() {
        let src = "cap = 18_000\nrate = 19%\nx = 1.50\nmsg = \"a\\tb {cap}\"\nshow cap\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn comments_and_blocks() {
        let src = "# header\nx = 1  # one\nworld a:\n  # price comment\n  price = 10 usd\n  seed 3\nshow x\n";
        assert_eq!(
            fmt(src),
            "# header\nx = 1  # one\n\nworld a:\n    # price comment\n    price = 10 usd\n    seed 3\n\nshow x\n"
        );
        // a comment directly above a block stays with it
        let src = "x = 1\n# the base case\nworld a:\n    y = 2\n";
        assert_eq!(fmt(src), "x = 1\n\n# the base case\nworld a:\n    y = 2\n");
    }

    #[test]
    fn functions_conditions_and_worlds() {
        let src = "fn f(x)->usd uses none=x\nfn g(a):\n  if a>1: return 1\n  elif a<0:\n    return 2\n  else:\n    return 3\nworld b from a: do price = 12 usd; allow fs_read\nworld c = b with price = 1 usd\n";
        assert_eq!(
            fmt(src),
            "fn f(x) -> usd uses none = x\n\nfn g(a):\n    if a > 1:\n        return 1\n    elif a < 0:\n        return 2\n    else:\n        return 3\n\nworld b from a:\n    do price = 12 usd\n    allow fs_read\n\nworld c = b with price = 1 usd\n"
        );
    }

    #[test]
    fn formatting_twice_changes_nothing_and_line_endings_are_kept() {
        let src = "x=1\r\n\r\n\r\nif x>0:\r\n  show x # yes\r\n";
        let once = fmt(src);
        assert_eq!(once, "x = 1\r\n\r\nif x > 0:\r\n    show x  # yes\r\n");
        assert_eq!(fmt(&once), once);
    }
}
