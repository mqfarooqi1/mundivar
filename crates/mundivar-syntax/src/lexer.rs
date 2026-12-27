//! Lexer with layout.
//!
//! Mundivar is indentation-structured. Lexing happens in two passes:
//!
//! 1. `raw_tokens` turns characters into tokens and records, for each token,
//!    whether it is the first on its line and that line's indentation.
//! 2. `layout` inserts `Newline`, `Indent` and `Dedent` tokens. Inside
//!    brackets, line breaks are ignored. A line also continues the previous
//!    one when the previous line ends with an operator or a comma, or when it
//!    starts with a query clause (`where`, `select`, `order`, `limit`, `group`).

use crate::diag::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(String),
    /// A string containing `{expr}` holes: literal and expression parts.
    Template(Vec<TemplatePart>),
    Ident(String),
    /// A unit variable `'u` (the name without the quote), used in signatures.
    UnitVar(String),
    Kw(Kw),
    Sym(Sym),
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TemplatePart {
    Lit(String),
    /// Source text of the hole and the position of its first character.
    Expr(String, Span),
}

/// Reserved words. Words such as `across`, `to`, `then`, `bundle` or
/// `sensitivity` are *contextual*: they stay ordinary identifiers and the
/// parser recognises them only where they are meaningful.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kw {
    Fn,
    Return,
    If,
    Elif,
    Else,
    While,
    For,
    In,
    World,
    Metric,
    Compare,
    Explain,
    Track,
    Assume,
    Verify,
    Require,
    And,
    Or,
    Not,
    True,
    False,
    None,
    Break,
    Continue,
    From,
    Where,
    Select,
    Order,
    By,
    Limit,
    Group,
    With,
    At,
    Do,
}

const KEYWORDS: &[(&str, Kw)] = &[
    ("fn", Kw::Fn),
    ("return", Kw::Return),
    ("if", Kw::If),
    ("elif", Kw::Elif),
    ("else", Kw::Else),
    ("while", Kw::While),
    ("for", Kw::For),
    ("in", Kw::In),
    ("world", Kw::World),
    ("metric", Kw::Metric),
    ("compare", Kw::Compare),
    ("explain", Kw::Explain),
    ("track", Kw::Track),
    ("assume", Kw::Assume),
    ("verify", Kw::Verify),
    ("require", Kw::Require),
    ("and", Kw::And),
    ("or", Kw::Or),
    ("not", Kw::Not),
    ("true", Kw::True),
    ("false", Kw::False),
    ("none", Kw::None),
    ("break", Kw::Break),
    ("continue", Kw::Continue),
    ("from", Kw::From),
    ("where", Kw::Where),
    ("select", Kw::Select),
    ("order", Kw::Order),
    ("by", Kw::By),
    ("limit", Kw::Limit),
    ("group", Kw::Group),
    ("with", Kw::With),
    ("at", Kw::At),
    ("do", Kw::Do),
];

fn keyword(word: &str) -> Option<Kw> {
    KEYWORDS.iter().find(|(w, _)| *w == word).map(|(_, k)| *k)
}

/// Every reserved word, for tools such as editor grammars.
pub fn keywords() -> impl Iterator<Item = &'static str> {
    KEYWORDS.iter().map(|(w, _)| *w)
}

pub fn keyword_text(kw: Kw) -> &'static str {
    KEYWORDS.iter().find(|(_, k)| *k == kw).map(|(w, _)| *w).unwrap_or("?")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sym {
    Plus,
    Minus,
    Star,
    Slash,
    SlashSlash,
    Percent,
    Caret,
    PlusMinus,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Assign,
    Arrow,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Dot,
    Colon,
    Semi,
    Pipe,
}

impl Sym {
    pub fn text(self) -> &'static str {
        match self {
            Sym::Plus => "+",
            Sym::Minus => "-",
            Sym::Star => "*",
            Sym::Slash => "/",
            Sym::SlashSlash => "//",
            Sym::Percent => "%",
            Sym::Caret => "^",
            Sym::PlusMinus => "+-",
            Sym::EqEq => "==",
            Sym::NotEq => "!=",
            Sym::Lt => "<",
            Sym::Le => "<=",
            Sym::Gt => ">",
            Sym::Ge => ">=",
            Sym::Assign => "=",
            Sym::Arrow => "=>",
            Sym::LParen => "(",
            Sym::RParen => ")",
            Sym::LBracket => "[",
            Sym::RBracket => "]",
            Sym::LBrace => "{",
            Sym::RBrace => "}",
            Sym::Comma => ",",
            Sym::Dot => ".",
            Sym::Colon => ":",
            Sym::Semi => ";",
            Sym::Pipe => "|>",
        }
    }

    /// Symbols after which a line cannot end, so the next line continues it.
    fn continues_line(self) -> bool {
        !matches!(
            self,
            Sym::RParen | Sym::RBracket | Sym::RBrace | Sym::Colon | Sym::Semi | Sym::Percent
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// True when no whitespace separates this token from the previous one.
    pub glued: bool,
}

/// Maximum source size accepted, to bound memory use on hostile input.
pub const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;

/// Words that start a query clause; a line starting with one continues the
/// previous line (unless it is an assignment such as `limit = 3`).
const CLAUSE_WORDS: &[Kw] = &[Kw::Where, Kw::Select, Kw::Order, Kw::Limit, Kw::Group];

struct Raw {
    tok: Tok,
    span: Span,
    glued: bool,
    /// Indentation (in spaces) of the line, if this token starts it.
    line_start: Option<u32>,
}

pub fn lex(src: &str) -> Result<Vec<Token>, Diagnostic> {
    // Some Windows programs start a UTF-8 file with a byte order mark.
    let skip = usize::from(src.starts_with('\u{feff}'));
    let raw = raw_tokens(src, skip)?;
    layout(raw, src.len())
}

/// Lex `text`, which was found inside a larger source at `origin`; spans are
/// shifted so diagnostics point into the original file. No layout tokens.
pub fn lex_fragment(text: &str, origin: Span) -> Result<Vec<Token>, Diagnostic> {
    let shift = |mut s: Span| {
        if s.line == 1 {
            s.col += origin.col - 1;
        }
        s.line += origin.line - 1;
        s.start += origin.start;
        s.end += origin.start;
        s
    };
    let raw = raw_tokens(text, 0).map_err(|mut d| {
        d.span = d.span.map(shift);
        d
    })?;
    let mut out: Vec<Token> = raw
        .into_iter()
        .map(|r| Token {
            tok: r.tok,
            span: shift(r.span),
            glued: r.glued,
        })
        .collect();
    let end = origin.start + text.len();
    out.push(Token {
        tok: Tok::Eof,
        span: Span {
            start: end,
            end,
            line: origin.line,
            col: origin.col,
        },
        glued: false,
    });
    Ok(out)
}

/// What to write instead of a character that starts no token.
fn character_hint(c: char) -> Option<&'static str> {
    Some(match c {
        '$' | '€' | '£' | '¥' => "a currency is a unit after the number, e.g. `100 usd`",
        '“' | '”' | '„' => "use straight double quotes, e.g. `\"text\"`",
        '\'' | '‘' | '’' | '`' => "strings are written in double quotes, e.g. `\"text\"`",
        '−' | '–' | '—' => "write a minus sign as `-`",
        '×' => "write multiplication as `*`",
        '÷' => "write division as `/`",
        '≤' => "write `<=`",
        '≥' => "write `>=`",
        '≠' => "write `!=`",
        '&' => "write `and`",
        '|' => "write `or`",
        '!' => "write `not`",
        _ => return None,
    })
}

/// The tokens of `src` after its first `skip` characters.
fn raw_tokens(src: &str, skip: usize) -> Result<Vec<Raw>, Diagnostic> {
    if src.len() > MAX_SOURCE_BYTES {
        return Err(Diagnostic::error(
            "E0001",
            format!("source file is larger than the {} byte limit", MAX_SOURCE_BYTES),
            None,
        ));
    }
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let byte_at = |idx: usize| chars.get(idx).map(|c| c.0).unwrap_or(src.len());
    let mut toks: Vec<Raw> = Vec::new();
    let mut i = skip;
    let mut line: u32 = 1;
    let mut col: u32 = 1;
    let mut at_line_start = true;
    let mut indent: u32 = 0;
    let mut glued = false;

    while i < chars.len() {
        let c = chars[i].1;
        if c == '\n' {
            i += 1;
            line += 1;
            col = 1;
            at_line_start = true;
            indent = 0;
            glued = false;
            continue;
        }
        if c == '\r' {
            i += 1;
            continue;
        }
        if c == '\t' && at_line_start {
            return Err(Diagnostic::error(
                "E0006",
                "tab used for indentation",
                Some(Span {
                    start: byte_at(i),
                    end: byte_at(i + 1),
                    line,
                    col,
                }),
            )
            .with_hint("indent with spaces"));
        }
        if c.is_whitespace() {
            if at_line_start {
                indent += 1;
            }
            i += 1;
            col += 1;
            glued = false;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i].1 != '\n' {
                i += 1;
            }
            continue;
        }

        let start_i = i;
        let (start_line, start_col) = (line, col);
        let mk_span = |end_i: usize| Span {
            start: byte_at(start_i),
            end: byte_at(end_i),
            line: start_line,
            col: start_col,
        };

        let tok = if c.is_ascii_digit() {
            let mut text = String::new();
            let mut is_float = false;
            while i < chars.len() {
                let d = chars[i].1;
                if d.is_ascii_digit() {
                    text.push(d);
                } else if d == '_' {
                    // digit separator: 2_000_000
                } else if d == '.' && !is_float && i + 1 < chars.len() && chars[i + 1].1.is_ascii_digit() {
                    is_float = true;
                    text.push('.');
                } else if (d == 'e' || d == 'E')
                    && i + 1 < chars.len()
                    && (chars[i + 1].1.is_ascii_digit()
                        || ((chars[i + 1].1 == '-' || chars[i + 1].1 == '+')
                            && i + 2 < chars.len()
                            && chars[i + 2].1.is_ascii_digit()))
                {
                    is_float = true;
                    text.push('e');
                    i += 1;
                    col += 1;
                    text.push(chars[i].1);
                } else {
                    break;
                }
                i += 1;
                col += 1;
            }
            // `10%` (no space before `%`, and nothing operand-like after it)
            // is a percentage: 0.1.
            let percent = chars.get(i).map(|c| c.1) == Some('%')
                && !chars
                    .get(i + 1)
                    .map(|c| c.1.is_alphanumeric() || c.1 == '_' || c.1 == '(')
                    .unwrap_or(false);
            let value = if is_float {
                match text.parse::<f64>() {
                    Ok(v) => Tok::Float(v),
                    Err(_) => {
                        return Err(Diagnostic::error(
                            "E0002",
                            format!("invalid number `{text}`"),
                            Some(mk_span(i)),
                        ))
                    }
                }
            } else {
                match text.parse::<i64>() {
                    Ok(v) => Tok::Int(v),
                    Err(_) => {
                        return Err(Diagnostic::error(
                            "E0002",
                            format!("integer `{text}` does not fit in 64 bits"),
                            Some(mk_span(i)),
                        )
                        .with_hint("write it as a decimal, e.g. 1e20"))
                    }
                }
            };
            if percent {
                i += 1;
                col += 1;
                let v = match value {
                    Tok::Int(v) => v as f64,
                    Tok::Float(v) => v,
                    _ => unreachable!(),
                };
                Tok::Float(v / 100.0)
            } else {
                value
            }
        } else if c == '\'' && chars.get(i + 1).is_some_and(|d| d.1.is_alphabetic()) {
            i += 1;
            col += 1;
            let mut text = String::new();
            while i < chars.len() && (chars[i].1.is_alphanumeric() || chars[i].1 == '_') {
                text.push(chars[i].1);
                i += 1;
                col += 1;
            }
            if chars.get(i).is_some_and(|d| d.1 == '\'') {
                return Err(Diagnostic::error(
                    "E0005",
                    format!("`'{text}'` is in single quotes"),
                    Some(mk_span(i + 1)),
                )
                .with_hint(format!("strings are written in double quotes: `\"{text}\"`")));
            }
            Tok::UnitVar(text)
        } else if c.is_alphabetic() || c == '_' {
            let mut text = String::new();
            while i < chars.len() && (chars[i].1.is_alphanumeric() || chars[i].1 == '_') {
                text.push(chars[i].1);
                i += 1;
                col += 1;
            }
            match keyword(&text) {
                Some(k) => Tok::Kw(k),
                None => Tok::Ident(text),
            }
        } else if c == '"' {
            i += 1;
            col += 1;
            let mut parts: Vec<TemplatePart> = Vec::new();
            let mut text = String::new();
            loop {
                if i >= chars.len() {
                    return Err(
                        Diagnostic::error("E0003", "unterminated string literal", Some(mk_span(i)))
                            .with_hint("add a closing `\"`"),
                    );
                }
                let d = chars[i].1;
                let next = chars.get(i + 1).map(|c| c.1);
                if d == '"' {
                    i += 1;
                    col += 1;
                    break;
                }
                if d == '\n' {
                    line += 1;
                    col = 1;
                    text.push('\n');
                    i += 1;
                    continue;
                }
                if (d == '{' && next == Some('{')) || (d == '}' && next == Some('}')) {
                    text.push(d);
                    i += 2;
                    col += 2;
                    continue;
                }
                if d == '{' {
                    // An interpolation hole: scan to the matching `}`.
                    let hole_start = i + 1;
                    let hole_span = Span {
                        start: byte_at(hole_start),
                        end: byte_at(hole_start),
                        line,
                        col: col + 1,
                    };
                    let mut depth = 1;
                    let mut j = hole_start;
                    while j < chars.len() && depth > 0 {
                        match chars[j].1 {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            '\n' | '"' => break,
                            _ => {}
                        }
                        if depth > 0 {
                            j += 1;
                        }
                    }
                    if depth != 0 {
                        return Err(Diagnostic::error("E0008", "unclosed `{` in string", Some(hole_span))
                            .with_hint("close the hole with `}`, or write `{{` for a literal brace"));
                    }
                    let inner: String = chars[hole_start..j].iter().map(|c| c.1).collect();
                    if inner.trim().is_empty() {
                        return Err(Diagnostic::error("E0008", "empty `{}` in string", Some(hole_span))
                            .with_hint("put an expression inside, or write `{{}}` for literal braces"));
                    }
                    if !text.is_empty() {
                        parts.push(TemplatePart::Lit(std::mem::take(&mut text)));
                    }
                    parts.push(TemplatePart::Expr(inner, hole_span));
                    col += (j + 1 - i) as u32;
                    i = j + 1;
                    continue;
                }
                if d == '}' {
                    return Err(Diagnostic::error(
                        "E0008",
                        "unmatched `}` in string",
                        Some(Span {
                            start: byte_at(i),
                            end: byte_at(i + 1),
                            line,
                            col,
                        }),
                    )
                    .with_hint("write `}}` for a literal brace"));
                }
                if d == '\\' {
                    let ch = match next {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('"') => '"',
                        Some('\\') => '\\',
                        _ => {
                            return Err(Diagnostic::error(
                                "E0004",
                                "unknown escape sequence in string",
                                Some(Span {
                                    start: byte_at(i),
                                    end: byte_at(i + 2),
                                    line,
                                    col,
                                }),
                            )
                            .with_hint("supported escapes are \\n \\t \\\" \\\\; write {{ and }} for braces"))
                        }
                    };
                    text.push(ch);
                    i += 2;
                    col += 2;
                    continue;
                }
                text.push(d);
                i += 1;
                col += 1;
            }
            if parts.is_empty() {
                Tok::Str(text)
            } else {
                if !text.is_empty() {
                    parts.push(TemplatePart::Lit(text));
                }
                Tok::Template(parts)
            }
        } else {
            let next = chars.get(i + 1).map(|c| c.1);
            let (sym, len) = match (c, next) {
                ('=', Some('=')) => (Sym::EqEq, 2),
                ('=', Some('>')) => (Sym::Arrow, 2),
                ('!', Some('=')) => (Sym::NotEq, 2),
                ('<', Some('=')) => (Sym::Le, 2),
                ('>', Some('=')) => (Sym::Ge, 2),
                ('/', Some('/')) => (Sym::SlashSlash, 2),
                ('|', Some('>')) => (Sym::Pipe, 2),
                ('+', Some('-')) => (Sym::PlusMinus, 2),
                ('±', _) => (Sym::PlusMinus, 1),
                ('+', _) => (Sym::Plus, 1),
                ('-', _) => (Sym::Minus, 1),
                ('*', _) => (Sym::Star, 1),
                ('/', _) => (Sym::Slash, 1),
                ('%', _) => (Sym::Percent, 1),
                ('^', _) => (Sym::Caret, 1),
                ('<', _) => (Sym::Lt, 1),
                ('>', _) => (Sym::Gt, 1),
                ('=', _) => (Sym::Assign, 1),
                ('(', _) => (Sym::LParen, 1),
                (')', _) => (Sym::RParen, 1),
                ('[', _) => (Sym::LBracket, 1),
                (']', _) => (Sym::RBracket, 1),
                ('{', _) => (Sym::LBrace, 1),
                ('}', _) => (Sym::RBrace, 1),
                (',', _) => (Sym::Comma, 1),
                ('.', _) => (Sym::Dot, 1),
                (':', _) => (Sym::Colon, 1),
                (';', _) => (Sym::Semi, 1),
                _ => {
                    let d = Diagnostic::error("E0005", format!("unexpected character `{c}`"), Some(mk_span(i + 1)));
                    return Err(match character_hint(c) {
                        Some(h) => d.with_hint(h),
                        None => d,
                    });
                }
            };
            i += len;
            col += len as u32;
            Tok::Sym(sym)
        };
        toks.push(Raw {
            tok,
            span: mk_span(i),
            glued,
            line_start: if at_line_start { Some(indent) } else { None },
        });
        at_line_start = false;
        glued = true;
    }
    Ok(toks)
}

fn ends_incomplete(t: &Tok) -> bool {
    match t {
        Tok::Sym(s) => s.continues_line(),
        Tok::Kw(Kw::And | Kw::Or | Kw::Not | Kw::In | Kw::With | Kw::At | Kw::By | Kw::From) => true,
        _ => false,
    }
}

fn layout(raw: Vec<Raw>, src_len: usize) -> Result<Vec<Token>, Diagnostic> {
    let mut out: Vec<Token> = Vec::with_capacity(raw.len() + raw.len() / 4);
    let mut stack: Vec<u32> = vec![0];
    let mut depth: i32 = 0; // bracket nesting
    let mut prev: Option<Tok> = None;
    for k in 0..raw.len() {
        let r = &raw[k];
        if let (Some(ind), true) = (r.line_start, depth <= 0) {
            let is_clause = matches!(&r.tok, Tok::Kw(kw) if CLAUSE_WORDS.contains(kw))
                && raw.get(k + 1).map(|n| n.tok != Tok::Sym(Sym::Assign)).unwrap_or(true);
            let continues = prev.as_ref().map(ends_incomplete).unwrap_or(false) || is_clause;
            if prev.is_some() && !continues {
                let nl_span = out.last().map(|t: &Token| t.span).unwrap_or(r.span);
                out.push(Token {
                    tok: Tok::Newline,
                    span: nl_span,
                    glued: false,
                });
                let top = *stack.last().unwrap();
                if ind > top {
                    stack.push(ind);
                    out.push(Token {
                        tok: Tok::Indent,
                        span: r.span,
                        glued: false,
                    });
                } else if ind < top {
                    while ind < *stack.last().unwrap() {
                        stack.pop();
                        out.push(Token {
                            tok: Tok::Dedent,
                            span: r.span,
                            glued: false,
                        });
                    }
                    if ind != *stack.last().unwrap() {
                        return Err(Diagnostic::error(
                            "E0007",
                            "this line's indentation matches no enclosing block",
                            Some(r.span),
                        )
                        .with_hint("indent to the same column as an earlier line of the enclosing block"));
                    }
                }
            } else if prev.is_none() && ind > 0 {
                return Err(Diagnostic::error(
                    "E0007",
                    "the first line of a program must not be indented",
                    Some(r.span),
                ));
            }
        }
        match r.tok {
            Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => depth += 1,
            Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => depth -= 1,
            _ => {}
        }
        prev = Some(r.tok.clone());
        out.push(Token {
            tok: r.tok.clone(),
            span: r.span,
            glued: r.glued,
        });
    }
    let end_span = Span {
        start: src_len,
        end: src_len,
        line: raw.last().map(|r| r.span.line + 1).unwrap_or(1),
        col: 1,
    };
    // Inside an unclosed bracket no line ends; the parser reports the bracket.
    if prev.is_some() && depth <= 0 {
        out.push(Token {
            tok: Tok::Newline,
            span: out.last().unwrap().span,
            glued: false,
        });
    }
    while stack.len() > 1 {
        stack.pop();
        out.push(Token {
            tok: Tok::Dedent,
            span: end_span,
            glued: false,
        });
    }
    out.push(Token {
        tok: Tok::Eof,
        span: end_span,
        glued: false,
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn numbers_percent_and_separators() {
        assert_eq!(
            kinds("2_000_000 1.5 2e3 10%"),
            vec![
                Tok::Int(2_000_000),
                Tok::Float(1.5),
                Tok::Float(2000.0),
                Tok::Float(0.1),
                Tok::Newline,
                Tok::Eof
            ]
        );
        // `%` followed by an operand is the remainder operator.
        assert_eq!(kinds("7 % 2")[1], Tok::Sym(Sym::Percent));
    }

    #[test]
    fn indentation_becomes_blocks() {
        let t = kinds("world a:\n    x = 1\n    y = 2\nshow a\n");
        let indents = t.iter().filter(|t| **t == Tok::Indent).count();
        let dedents = t.iter().filter(|t| **t == Tok::Dedent).count();
        assert_eq!((indents, dedents), (1, 1));
    }

    #[test]
    fn brackets_and_trailing_operators_continue_lines() {
        let t = kinds("x = [1,\n   2]\ny = 1 +\n    2\n");
        assert_eq!(t.iter().filter(|t| **t == Tok::Newline).count(), 2);
        assert!(!t.contains(&Tok::Indent));
    }

    #[test]
    fn query_clauses_continue_lines() {
        let t = kinds("r = from rows\n    where a > 1\n    select a\nlimit = 3\n");
        assert_eq!(t.iter().filter(|t| **t == Tok::Newline).count(), 2);
    }

    #[test]
    fn templates_split_holes() {
        match &kinds("\"p = {a + 1} {{x}}\"")[0] {
            Tok::Template(parts) => {
                assert_eq!(parts.len(), 3);
                assert!(matches!(&parts[1], TemplatePart::Expr(s, _) if s == "a + 1"));
                assert_eq!(parts[2], TemplatePart::Lit(" {x}".into()));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn errors_have_positions() {
        assert_eq!(lex("x = \"open").unwrap_err().code, "E0003");
        let e = lex("a = 1\n  $").unwrap_err();
        assert_eq!((e.span.unwrap().line, e.span.unwrap().col), (2, 3));
        assert_eq!(lex("99999999999999999999").unwrap_err().code, "E0002");
        assert_eq!(lex("if a:\n\tb\n").unwrap_err().code, "E0006");
        assert_eq!(lex("if a:\n    b\n  c\n").unwrap_err().code, "E0007");
    }

    #[test]
    fn a_byte_order_mark_is_skipped_only_at_the_start() {
        let t = lex("\u{feff}x = 1").unwrap();
        assert_eq!(t[0].tok, Tok::Ident("x".into()));
        assert_eq!((t[0].span.start, t[0].span.col), (3, 1));
        assert_eq!(lex("x = \u{feff}1").unwrap_err().code, "E0005");
    }

    #[test]
    fn foreign_characters_say_what_to_write() {
        for (src, want) in [
            ("price = $100", "100 usd"),
            ("show “hi”", "straight double quotes"),
            ("show 'hi'", "`\"hi\"`"),
            ("show 'two words'", "double quotes"),
            ("show 5 − 3", "`-`"),
            ("a && b", "`and`"),
            ("a || b", "`or`"),
            ("!a", "`not`"),
        ] {
            let d = lex(src).unwrap_err();
            assert_eq!(d.code, "E0005", "{src}");
            assert!(d.hint.as_deref().unwrap_or("").contains(want), "{src}: {:?}", d.hint);
        }
        assert!(lex("fn f(x: 'u) -> 'u = x").is_ok());
    }
}
