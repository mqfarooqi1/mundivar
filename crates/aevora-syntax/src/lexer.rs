//! Hand-written lexer. Produces tokens that remember whether a newline
//! preceded them, which the parser uses to end statements.

use crate::diag::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    Kw(Kw),
    Sym(Sym),
    Eof,
}

/// Reserved words. Words such as `across`, `between`, `extends` or
/// `intervene` are *contextual*: they stay ordinary identifiers and the
/// parser recognises them only where they are meaningful.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kw {
    Fn,
    Return,
    If,
    Else,
    While,
    For,
    In,
    World,
    Metric,
    Compare,
    Explain,
    Track,
    Fork,
    Assume,
    Verify,
    Require,
    Eval,
    And,
    Or,
    Not,
    True,
    False,
    None,
    Break,
    Continue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sym {
    Plus,
    Minus,
    Star,
    Slash,
    SlashSlash,
    Percent,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Assign,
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
            Sym::EqEq => "==",
            Sym::NotEq => "!=",
            Sym::Lt => "<",
            Sym::Le => "<=",
            Sym::Gt => ">",
            Sym::Ge => ">=",
            Sym::Assign => "=",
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// True when at least one newline separates this token from the previous one.
    pub nl_before: bool,
}

fn keyword(word: &str) -> Option<Kw> {
    Some(match word {
        "fn" => Kw::Fn,
        "return" => Kw::Return,
        "if" => Kw::If,
        "else" => Kw::Else,
        "while" => Kw::While,
        "for" => Kw::For,
        "in" => Kw::In,
        "world" => Kw::World,
        "metric" => Kw::Metric,
        "compare" => Kw::Compare,
        "explain" => Kw::Explain,
        "track" => Kw::Track,
        "fork" => Kw::Fork,
        "assume" => Kw::Assume,
        "verify" => Kw::Verify,
        "require" => Kw::Require,
        "eval" => Kw::Eval,
        "and" => Kw::And,
        "or" => Kw::Or,
        "not" => Kw::Not,
        "true" => Kw::True,
        "false" => Kw::False,
        "none" => Kw::None,
        "break" => Kw::Break,
        "continue" => Kw::Continue,
        _ => return None,
    })
}

pub fn keyword_text(kw: Kw) -> &'static str {
    match kw {
        Kw::Fn => "fn",
        Kw::Return => "return",
        Kw::If => "if",
        Kw::Else => "else",
        Kw::While => "while",
        Kw::For => "for",
        Kw::In => "in",
        Kw::World => "world",
        Kw::Metric => "metric",
        Kw::Compare => "compare",
        Kw::Explain => "explain",
        Kw::Track => "track",
        Kw::Fork => "fork",
        Kw::Assume => "assume",
        Kw::Verify => "verify",
        Kw::Require => "require",
        Kw::Eval => "eval",
        Kw::And => "and",
        Kw::Or => "or",
        Kw::Not => "not",
        Kw::True => "true",
        Kw::False => "false",
        Kw::None => "none",
        Kw::Break => "break",
        Kw::Continue => "continue",
    }
}

/// Maximum source size accepted, to bound memory use on hostile input.
pub const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;

pub fn lex(src: &str) -> Result<Vec<Token>, Diagnostic> {
    if src.len() > MAX_SOURCE_BYTES {
        return Err(Diagnostic::error(
            "E0001",
            format!("source file is larger than the {} byte limit", MAX_SOURCE_BYTES),
            None,
        ));
    }
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    let mut line: u32 = 1;
    let mut col: u32 = 1;
    let mut nl_before = false;

    let byte_at = |idx: usize| chars.get(idx).map(|c| c.0).unwrap_or(src.len());

    while i < chars.len() {
        let c = chars[i].1;
        // whitespace and comments
        if c == '\n' {
            nl_before = true;
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i].1 != '\n' {
                i += 1;
            }
            continue;
        }

        let start_i = i;
        let start_line = line;
        let start_col = col;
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
            if is_float {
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
            }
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
            let mut text = String::new();
            loop {
                if i >= chars.len() {
                    return Err(
                        Diagnostic::error("E0003", "unterminated string literal", Some(mk_span(i)))
                            .with_hint("add a closing `\"`"),
                    );
                }
                let d = chars[i].1;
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
                if d == '\\' {
                    let esc = chars.get(i + 1).map(|c| c.1);
                    let ch = match esc {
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
                            .with_hint("supported escapes are \\n \\t \\\" \\\\"))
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
            Tok::Str(text)
        } else {
            let next = chars.get(i + 1).map(|c| c.1);
            let (sym, len) = match (c, next) {
                ('=', Some('=')) => (Sym::EqEq, 2),
                ('!', Some('=')) => (Sym::NotEq, 2),
                ('<', Some('=')) => (Sym::Le, 2),
                ('>', Some('=')) => (Sym::Ge, 2),
                ('/', Some('/')) => (Sym::SlashSlash, 2),
                ('|', Some('>')) => (Sym::Pipe, 2),
                ('+', _) => (Sym::Plus, 1),
                ('-', _) => (Sym::Minus, 1),
                ('*', _) => (Sym::Star, 1),
                ('/', _) => (Sym::Slash, 1),
                ('%', _) => (Sym::Percent, 1),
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
                    return Err(Diagnostic::error(
                        "E0005",
                        format!("unexpected character `{c}`"),
                        Some(mk_span(i + 1)),
                    ))
                }
            };
            i += len;
            col += len as u32;
            Tok::Sym(sym)
        };
        toks.push(Token {
            tok,
            span: mk_span(i),
            nl_before,
        });
        nl_before = false;
    }
    let end = src.len();
    toks.push(Token {
        tok: Tok::Eof,
        span: Span {
            start: end,
            end,
            line,
            col,
        },
        nl_before: true,
    });
    Ok(toks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn numbers_with_separators_and_exponents() {
        assert_eq!(
            kinds("2_000_000 1.5 2e3"),
            vec![Tok::Int(2_000_000), Tok::Float(1.5), Tok::Float(2000.0), Tok::Eof]
        );
    }

    #[test]
    fn field_access_is_not_a_float() {
        assert_eq!(
            kinds("a.b"),
            vec![
                Tok::Ident("a".into()),
                Tok::Sym(Sym::Dot),
                Tok::Ident("b".into()),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn newline_flag_and_comments() {
        let t = lex("a # note\nb").unwrap();
        assert!(!t[0].nl_before);
        assert!(t[1].nl_before);
    }

    #[test]
    fn errors_have_positions() {
        let e = lex("x = \"open").unwrap_err();
        assert_eq!(e.code, "E0003");
        let e = lex("a = 1\n  $").unwrap_err();
        assert_eq!(e.span.unwrap().line, 2);
        assert_eq!(e.span.unwrap().col, 3);
        let e = lex("99999999999999999999").unwrap_err();
        assert_eq!(e.code, "E0002");
    }
}
