//! Front end of the Mundivar language: lexing, parsing, the AST and diagnostics.

pub mod ast;
pub mod diag;
pub mod format;
pub mod lexer;
pub mod parser;
pub mod printer;

pub use diag::{Diagnostic, Edit, Fix, Span};
pub use parser::{parse, parse_expression};
pub use printer::expr_to_string;
