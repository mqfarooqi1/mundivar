//! Source spans and diagnostics shared by every phase.

use std::fmt;

/// A region of source text. `line` and `col` are 1-based and point at `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start,
            end: other.end.max(self.end),
            line: self.line,
            col: self.col,
        }
    }
}

/// A user-facing error or warning.
///
/// `code` is stable (documented in LANGUAGE_SPECIFICATION.md) so tools and
/// tests can match on it; `message` is for people.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: Option<Span>,
    pub hint: Option<String>,
    pub warning: bool,
    /// A change to the source that resolves the finding, when one is sure
    /// enough to offer (`mundivar check --fix`, editor quick fixes).
    pub fix: Option<Box<Fix>>,
}

/// Replace the bytes `start..end` of the source with `text` (an insertion
/// when `start == end`).
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// A labelled set of edits that resolves one finding.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub label: String,
    pub edits: Vec<Edit>,
}

impl Diagnostic {
    pub fn error(code: &'static str, message: impl Into<String>, span: Option<Span>) -> Self {
        Diagnostic {
            code,
            message: message.into(),
            span,
            hint: None,
            warning: false,
            fix: None,
        }
    }

    pub fn warning(code: &'static str, message: impl Into<String>, span: Option<Span>) -> Self {
        Diagnostic {
            code,
            message: message.into(),
            span,
            hint: None,
            warning: true,
            fix: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Render in the familiar `error[CODE]: message --> file:line:col` form,
    /// with the offending source line and a caret underline.
    pub fn render(&self, source: &str, file: &str) -> String {
        let level = if self.warning { "warning" } else { "error" };
        let mut out = format!("{level}[{}]: {}\n", self.code, self.message);
        if let Some(span) = self.span {
            out.push_str(&format!("  --> {file}:{}:{}\n", span.line, span.col));
            if let Some(text) = source.lines().nth(span.line.saturating_sub(1) as usize) {
                let num = span.line.to_string();
                let pad = " ".repeat(num.len());
                // the span is in bytes, the carets are per character
                let width = source
                    .get(span.start..span.end)
                    .map_or(span.end.saturating_sub(span.start), |s| s.chars().count())
                    .max(1);
                let text = text.strip_prefix('\u{feff}').unwrap_or(text);
                let remaining = text.chars().count().saturating_sub(span.col as usize - 1).max(1);
                let carets = "^".repeat(width.min(remaining));
                out.push_str(&format!(" {pad} |\n"));
                out.push_str(&format!(" {num} | {text}\n"));
                out.push_str(&format!(
                    " {pad} | {}{carets}\n",
                    " ".repeat(span.col.saturating_sub(1) as usize)
                ));
            }
        }
        if let Some(hint) = &self.hint {
            out.push_str(&format!("  = hint: {hint}\n"));
        }
        if let Some(fix) = &self.fix {
            out.push_str(&format!("  = fix: {} (`mundivar check --fix` applies it)\n", fix.label));
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.span {
            Some(s) => write!(f, "[{}] {}:{}: {}", self.code, s.line, s.col, self.message),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}
