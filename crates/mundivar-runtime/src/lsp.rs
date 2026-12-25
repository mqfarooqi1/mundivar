//! `mundivar lsp`: a language server over standard input and output.
//!
//! It speaks the Language Server Protocol (JSON-RPC 2.0 with
//! `Content-Length` framing) and keeps every open document in full
//! (`textDocumentSync: Full`). On each change it publishes what the parser
//! and `mundivar check` find. It also answers formatting (through
//! `mundivar fmt`), hover (a definition in every world that has it, or a
//! function's inferred units and effects, and the value a definition
//! takes in each world), go to definition, and the outline of worlds,
//! definitions and functions.
//!
//! Only hover runs anything: to show values it runs the document with file
//! reading and writing turned off (E0605) and at most `HOVER_STEPS` steps,
//! its output discarded, on a thread of its own. Every file access in the
//! interpreter goes through that check, so a hover cannot touch the disk.
//!
//! Positions follow the protocol: lines from 0 and characters counted in
//! UTF-16 code units, converted from the byte offsets in Mundivar spans.

use crate::check;
use crate::doc::{comment_above, comment_lines};
use crate::json::{self, Json};
use mundivar_syntax::ast::*;
use mundivar_syntax::printer::Printer;
use mundivar_syntax::Span;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};

/// Read one framed message; `None` at the end of the input.
pub fn read_message(r: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if len.is_some() {
                break;
            }
            continue;
        }
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().ok();
            }
        }
    }
    let n = len.unwrap_or(0);
    if n > 64 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut buf = vec![0; n];
    r.read_exact(&mut buf)?;
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write_message(w: &mut impl Write, body: &str) -> io::Result<()> {
    write!(w, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    w.flush()
}

/// Serve until `exit`. Returns whether `shutdown` came first, which is
/// the protocol's condition for a successful exit status.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<bool> {
    let mut server = Server::default();
    while let Some(body) = read_message(&mut input)? {
        let replies = match json::parse(&body) {
            Ok(msg) => server.handle(&msg),
            Err(e) => vec![error(Json::Null, -32700, &format!("cannot parse the message: {e}"))],
        };
        for r in replies {
            write_message(&mut output, &r.compact())?;
        }
        if server.exit {
            return Ok(server.shutdown);
        }
    }
    Ok(false)
}

#[derive(Default)]
pub struct Server {
    docs: HashMap<String, String>,
    shutdown: bool,
    exit: bool,
}

fn response(id: Json, result: Json) -> Json {
    Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id), ("result", result)])
}

fn error(id: Json, code: i64, message: &str) -> Json {
    Json::obj(vec![
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        (
            "error",
            Json::obj(vec![("code", Json::Int(code)), ("message", Json::str(message))]),
        ),
    ])
}

fn notification(method: &str, params: Json) -> Json {
    Json::obj(vec![
        ("jsonrpc", Json::str("2.0")),
        ("method", Json::str(method)),
        ("params", params),
    ])
}

fn capabilities() -> Json {
    Json::obj(vec![
        (
            "capabilities",
            Json::obj(vec![
                ("textDocumentSync", Json::Int(1)),
                ("hoverProvider", Json::Bool(true)),
                ("definitionProvider", Json::Bool(true)),
                ("documentSymbolProvider", Json::Bool(true)),
                ("documentFormattingProvider", Json::Bool(true)),
                (
                    "codeActionProvider",
                    Json::obj(vec![("codeActionKinds", Json::Arr(vec![Json::str("quickfix")]))]),
                ),
            ]),
        ),
        (
            "serverInfo",
            Json::obj(vec![
                ("name", Json::str("mundivar")),
                ("version", Json::str(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
    ])
}

impl Server {
    /// The replies (responses and notifications) to one message.
    pub fn handle(&mut self, msg: &Json) -> Vec<Json> {
        let method = msg.get("method").and_then(Json::as_str);
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Json::Null);
        let uri = params
            .at(&["textDocument", "uri"])
            .and_then(Json::as_str)
            .map(str::to_string);
        match (method, id) {
            (Some("initialize"), Some(id)) => vec![response(id, capabilities())],
            (Some("shutdown"), Some(id)) => {
                self.shutdown = true;
                vec![response(id, Json::Null)]
            }
            (Some("exit"), _) => {
                self.exit = true;
                vec![]
            }
            (Some(_), Some(id)) if self.shutdown => vec![error(id, -32600, "the server is shutting down")],
            (Some("textDocument/didOpen"), None) => {
                let (Some(uri), Some(text)) = (uri, params.at(&["textDocument", "text"]).and_then(Json::as_str)) else {
                    return vec![];
                };
                self.docs.insert(uri.clone(), text.to_string());
                vec![self.publish(&uri)]
            }
            (Some("textDocument/didChange"), None) => {
                let text = match params.get("contentChanges") {
                    Some(Json::Arr(changes)) => changes.last().and_then(|c| c.get("text")).and_then(Json::as_str),
                    _ => None,
                };
                let (Some(uri), Some(text)) = (uri, text) else {
                    return vec![];
                };
                self.docs.insert(uri.clone(), text.to_string());
                vec![self.publish(&uri)]
            }
            (Some("textDocument/didClose"), None) => {
                let Some(uri) = uri else { return vec![] };
                self.docs.remove(&uri);
                vec![notification(
                    "textDocument/publishDiagnostics",
                    Json::obj(vec![("uri", Json::str(uri)), ("diagnostics", Json::Arr(vec![]))]),
                )]
            }
            (Some(m), Some(id)) => {
                let src = uri.as_ref().and_then(|u| self.docs.get(u));
                let pos = params
                    .get("position")
                    .and_then(|p| Some((p.get("line")?.as_i64()?, p.get("character")?.as_i64()?)));
                let result = match (m, src) {
                    ("textDocument/formatting", Some(src)) => formatting(src),
                    ("textDocument/documentSymbol", Some(src)) => symbols(src),
                    ("textDocument/hover", Some(src)) => pos.and_then(|(l, c)| hover(src, l, c)).unwrap_or(Json::Null),
                    ("textDocument/definition", Some(src)) => {
                        let uri = uri.clone().unwrap_or_default();
                        pos.map(|(l, c)| definition(src, &uri, l, c))
                            .unwrap_or(Json::Arr(vec![]))
                    }
                    ("textDocument/codeAction", Some(src)) => {
                        let uri = uri.clone().unwrap_or_default();
                        code_actions(src, &uri, &params)
                    }
                    ("textDocument/formatting" | "textDocument/documentSymbol" | "textDocument/codeAction", None) => {
                        Json::Arr(vec![])
                    }
                    ("textDocument/hover" | "textDocument/definition", None) => Json::Null,
                    _ => return vec![error(id, -32601, &format!("method `{m}` is not supported"))],
                };
                vec![response(id, result)]
            }
            _ => vec![],
        }
    }

    fn publish(&self, uri: &str) -> Json {
        let src = self.docs.get(uri).map(String::as_str).unwrap_or("");
        notification(
            "textDocument/publishDiagnostics",
            Json::obj(vec![
                ("uri", Json::str(uri)),
                ("diagnostics", Json::Arr(diagnostics(src))),
            ]),
        )
    }
}

// ---- positions -------------------------------------------------------

fn boundary(src: &str, mut off: usize) -> usize {
    off = off.min(src.len());
    while !src.is_char_boundary(off) {
        off -= 1;
    }
    off
}

fn position(src: &str, off: usize) -> Json {
    let off = boundary(src, off);
    let before = &src[..off];
    let line = before.matches('\n').count();
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let character = src[start..off].encode_utf16().count();
    Json::obj(vec![
        ("line", Json::Int(line as i64)),
        ("character", Json::Int(character as i64)),
    ])
}

fn range(src: &str, start: usize, end: usize) -> Json {
    Json::obj(vec![
        ("start", position(src, start)),
        ("end", position(src, end.max(start))),
    ])
}

/// The byte offset of an LSP position; past the end of a line is its end.
fn offset(src: &str, line: i64, character: i64) -> usize {
    let mut start = 0;
    for _ in 0..line.max(0) {
        match src[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return src.len(),
        }
    }
    let mut units = 0;
    for (i, c) in src[start..].char_indices() {
        if c == '\n' || c == '\r' || units >= character {
            return start + i;
        }
        units += c.len_utf16() as i64;
    }
    src.len()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier touching `off`, with its byte range.
fn word_at(src: &str, off: usize) -> Option<(String, usize, usize)> {
    let off = boundary(src, off);
    let start = src[..off]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(off, |(i, _)| i);
    let end = off
        + src[off..]
            .chars()
            .take_while(|c| is_word(*c))
            .map(char::len_utf8)
            .sum::<usize>();
    let w = &src[start..end];
    let first = w.chars().next()?;
    // unit variables `'a` and numbers are not names
    if first.is_numeric() || src[..start].ends_with('\'') {
        return None;
    }
    Some((w.to_string(), start, end))
}

/// The first whole-word occurrence of `name` within `span` or the rest of
/// the line it starts on (a statement's span may end at its keyword), else
/// the span.
fn name_range(src: &str, span: Span, name: &str) -> (usize, usize) {
    let s = boundary(src, span.start);
    let line_end = src[s..].find('\n').map_or(src.len(), |i| s + i);
    let e = boundary(src, span.end.max(line_end));
    let text = &src[s..e];
    let mut from = 0;
    while let Some(i) = text[from..].find(name) {
        let a = s + from + i;
        let b = a + name.len();
        let before_ok = src[..a].chars().next_back().map_or(true, |c| !is_word(c));
        let after_ok = src[b..].chars().next().map_or(true, |c| !is_word(c));
        if before_ok && after_ok {
            return (a, b);
        }
        from += i + name.len();
    }
    (s, e.max(s))
}

// ---- diagnostics and formatting -------------------------------------

fn diagnostics(src: &str) -> Vec<Json> {
    let found = match mundivar_syntax::parse(src) {
        Err(d) => vec![d],
        Ok(prog) => check::check(&prog),
    };
    found
        .iter()
        .map(|d| {
            let (start, mut end) = d
                .span
                .map_or((0, 0), |s| (boundary(src, s.start), boundary(src, s.end)));
            if end <= start {
                // an empty span covers the word (or character) it points at
                let rest = &src[start..];
                let w: usize = rest.chars().take_while(|c| is_word(*c)).map(char::len_utf8).sum();
                end = start
                    + if w > 0 {
                        w
                    } else {
                        rest.chars().next().filter(|c| *c != '\n').map_or(0, char::len_utf8)
                    };
            }
            let mut message = d.message.clone();
            if let Some(h) = &d.hint {
                message.push_str("\nhint: ");
                message.push_str(h);
            }
            Json::obj(vec![
                ("range", range(src, start, end)),
                ("severity", Json::Int(if d.warning { 2 } else { 1 })),
                ("code", Json::str(d.code)),
                ("source", Json::str("mundivar")),
                ("message", Json::str(message)),
            ])
        })
        .collect()
}

/// Quick fixes for the findings on the lines of the requested range.
fn code_actions(src: &str, uri: &str, params: &Json) -> Json {
    let Ok(prog) = mundivar_syntax::parse(src) else {
        return Json::Arr(vec![]);
    };
    let line = |k: &str| params.at(&["range", k, "line"]).and_then(Json::as_i64).unwrap_or(0);
    let (first, last) = (line("start"), line("end"));
    let line_of = |off: usize| src[..boundary(src, off)].matches('\n').count() as i64;
    let mut actions = Vec::new();
    for d in crate::fix::check_with_fixes(src, &prog) {
        let (Some(span), Some(fix)) = (d.span, &d.fix) else {
            continue;
        };
        if line_of(span.end) < first || line_of(span.start) > last {
            continue;
        }
        let edits = fix
            .edits
            .iter()
            .map(|e| {
                Json::obj(vec![
                    ("range", range(src, boundary(src, e.start), boundary(src, e.end))),
                    ("newText", Json::str(&e.text)),
                ])
            })
            .collect();
        actions.push(Json::obj(vec![
            ("title", Json::str(fix.label.clone())),
            ("kind", Json::str("quickfix")),
            ("isPreferred", Json::Bool(true)),
            (
                "edit",
                Json::obj(vec![("changes", Json::obj(vec![(uri, Json::Arr(edits))]))]),
            ),
        ]));
    }
    Json::Arr(actions)
}

fn formatting(src: &str) -> Json {
    match mundivar_syntax::format::format(src) {
        Ok(text) if text != src => Json::Arr(vec![Json::obj(vec![
            ("range", range(src, 0, src.len())),
            ("newText", Json::str(text)),
        ])]),
        // unchanged, or a program the formatter declines: no edits
        _ => Json::Arr(vec![]),
    }
}

// ---- what a name means ------------------------------------------------

enum Found<'a> {
    Function(&'a FnDef, Span),
    World {
        parent: Option<String>,
        span: Span,
    },
    /// definitions of the name: (world or `None` at top level, expression, span, `do`)
    Defs(Vec<(Option<String>, &'a Expr, Span, bool)>),
    Metric(&'a Expr, Span),
    Unit(&'a Expr, Span),
}

fn find<'a>(prog: &'a Program, name: &str) -> Option<Found<'a>> {
    let mut defs = Vec::new();
    let worlds_items = |world: &str, items: &'a [WorldItem], defs: &mut Vec<_>| {
        for it in items {
            match it {
                WorldItem::Bind { name: n, expr, span } if n == name => {
                    defs.push((Some(world.to_string()), &**expr, *span, false))
                }
                WorldItem::Intervene { name: n, expr, span } if n == name => {
                    defs.push((Some(world.to_string()), &**expr, *span, true))
                }
                _ => {}
            }
        }
    };
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::Fn(f) if f.name.as_deref() == Some(name) => return Some(Found::Function(f, s.span)),
            StmtKind::World { name: w, parent, .. } if w == name => {
                return Some(Found::World {
                    parent: parent.clone(),
                    span: s.span,
                })
            }
            StmtKind::Metric { name: m, expr } if m == name => return Some(Found::Metric(expr, s.span)),
            StmtKind::UnitDef { name: u, value } if u == name => return Some(Found::Unit(value, s.span)),
            StmtKind::Assign { name: a, value } if a == name => match &value.kind {
                ExprKind::Lambda(f) => return Some(Found::Function(f, s.span)),
                ExprKind::Fork { base, .. } => {
                    let parent = match &base.kind {
                        ExprKind::Ident(b) => Some(b.clone()),
                        _ => None,
                    };
                    return Some(Found::World { parent, span: s.span });
                }
                _ => defs.push((None, value, s.span, false)),
            },
            StmtKind::World { name: w, items, .. } => worlds_items(w, items, &mut defs),
            StmtKind::Assign { name: w, value } => {
                if let ExprKind::Fork { items, .. } = &value.kind {
                    worlds_items(w, items, &mut defs)
                }
            }
            _ => {}
        }
    }
    (!defs.is_empty()).then_some(Found::Defs(defs))
}

fn hover(src: &str, line: i64, character: i64) -> Option<Json> {
    let (name, start, end) = word_at(src, offset(src, line, character))?;
    let prog = mundivar_syntax::parse(src).ok()?;
    let p = Printer::with_source(src);
    let (own, trailing) = comment_lines(src).unwrap_or_default();
    let note = |line: u32| comment_above(&own, line).or_else(|| trailing.get(&line).cloned());
    let block = |code: &str| format!("```mundivar\n{code}\n```");
    let text = match find(&prog, &name)? {
        Found::Function(f, span) => {
            let sig = crate::types::signatures(&prog)
                .into_iter()
                .find(|s| {
                    s.strip_prefix("fn ")
                        .is_some_and(|b| b.split('(').next() == Some(name.as_str()))
                })
                .unwrap_or_else(|| format!("fn {name}({})", f.params.join(", ")));
            let effects = match f.uses.as_deref() {
                Some([]) => "pure (`uses none`)".to_string(),
                Some(list) => format!("uses {}", list.join(", ")),
                None => "effects not declared".to_string(),
            };
            let mut t = format!("{}\n\n{effects}", block(&sig));
            if let Some(n) = note(span.line) {
                t = format!("{t}\n\n{n}");
            }
            t
        }
        Found::World { parent, span } => {
            let head = match parent {
                Some(p) => format!("world {name} from {p}"),
                None => format!("world {name}"),
            };
            match note(span.line) {
                Some(n) => format!("{}\n\n{n}", block(&head)),
                None => block(&head),
            }
        }
        Found::Metric(e, span) => {
            let t = block(&format!("metric {name} = {}", p.expr(e)));
            match note(span.line) {
                Some(n) => format!("{t}\n\n{n}"),
                None => t,
            }
        }
        Found::Unit(e, _) => block(&format!("unit {name} = {}", p.expr(e))),
        Found::Defs(defs) => {
            let mut lines = Vec::new();
            let mut notes = Vec::new();
            for (world, e, span, is_do) in &defs {
                let lhs = if *is_do { format!("do {name}") } else { name.clone() };
                lines.push(match world {
                    Some(w) => format!("{w}: {lhs} = {}", p.expr(e)),
                    None => format!("{lhs} = {}", p.expr(e)),
                });
                if let Some(n) = note(span.line) {
                    if !notes.contains(&n) {
                        notes.push(n);
                    }
                }
            }
            let mut t = block(&lines.join("\n"));
            // the inferred type, when every world that defines the name agrees
            let mut kinds: Vec<String> = crate::types::infer_program(&prog)
                .definitions
                .iter()
                .filter(|(_, n, _)| *n == name)
                .map(|(_, _, ty)| crate::types::type_text(ty))
                .collect();
            kinds.sort();
            kinds.dedup();
            if let [k] = kinds.as_slice() {
                if k != "any" {
                    t = format!("{t}\n\ntype `{k}`");
                }
            }
            if defs.len() > 1 {
                t = format!("{t}\n\ndefined in {} places", defs.len());
            }
            let values = computed_values(src, &name);
            if !values.is_empty() {
                let rows: Vec<String> = values
                    .iter()
                    .map(|(w, v)| match w {
                        Some(w) => format!("{w}: {v}"),
                        None => v.clone(),
                    })
                    .collect();
                t = format!(
                    "{t}\n\nvalue (run here with file access off):\n{}",
                    block(&rows.join("\n"))
                );
            }
            for n in notes {
                t = format!("{t}\n\n{n}");
            }
            t
        }
    };
    Some(Json::obj(vec![
        (
            "contents",
            Json::obj(vec![("kind", Json::str("markdown")), ("value", Json::str(text))]),
        ),
        ("range", range(src, start, end)),
    ]))
}

/// The most steps a hover may spend running the document.
pub const HOVER_STEPS: u64 = 2_000_000;
/// The most worlds a hover lists values for.
#[cfg(not(target_arch = "wasm32"))]
const HOVER_WORLDS: usize = 12;

/// The value `name` takes at the top level and in each named world, for
/// hover: the document is run with file access off and a step limit, then
/// `name` and `w.name` are evaluated. A world where the name is undefined,
/// or where evaluating it fails, is left out. Empty when nothing evaluates.
pub fn computed_values(src: &str, name: &str) -> Vec<(Option<String>, String)> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (src, name);
        Vec::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (src, name) = (src.to_string(), name.to_string());
        std::thread::Builder::new()
            .stack_size(crate::STACK_BYTES)
            .spawn(move || values_here(&src, &name))
            .ok()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn values_here(src: &str, name: &str) -> Vec<(Option<String>, String)> {
    use crate::interp::Interp;
    let Ok(prog) = mundivar_syntax::parse(src) else {
        return Vec::new();
    };
    let mut it = Interp::new(Box::new(io::sink()));
    it.max_steps = HOVER_STEPS;
    it.host_denied = vec!["fs_read", "fs_write"];
    // a program that stops part-way still leaves the worlds made before it
    let _ = it.run(&prog);
    let worlds: Vec<String> = it
        .world_ids()
        .into_iter()
        .map(|id| it.world_name(id))
        .filter(|w| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .collect();
    let mut eval = |text: &str| -> Option<String> {
        let p = mundivar_syntax::parse(&format!("{text}\n")).ok()?;
        it.run_repl(&p).ok().flatten().map(|v| v.display())
    };
    let mut out = Vec::new();
    if let Some(v) = eval(name) {
        out.push((None, v));
    }
    for w in worlds {
        if out.len() >= HOVER_WORLDS {
            break;
        }
        if let Some(v) = eval(&format!("{w}.{name}")) {
            out.push((Some(w), v));
        }
    }
    out
}

fn definition(src: &str, uri: &str, line: i64, character: i64) -> Json {
    let found = word_at(src, offset(src, line, character)).and_then(|(name, ..)| {
        let prog = mundivar_syntax::parse(src).ok()?;
        let spans: Vec<Span> = match find(&prog, &name)? {
            Found::Function(_, s) | Found::World { span: s, .. } | Found::Metric(_, s) | Found::Unit(_, s) => vec![s],
            Found::Defs(defs) => defs.iter().map(|d| d.2).collect(),
        };
        Some(
            spans
                .into_iter()
                .map(|s| {
                    let (a, b) = name_range(src, s, &name);
                    Json::obj(vec![("uri", Json::str(uri)), ("range", range(src, a, b))])
                })
                .collect::<Vec<_>>(),
        )
    });
    Json::Arr(found.unwrap_or_default())
}

// ---- outline ----------------------------------------------------------

fn symbol(src: &str, name: &str, detail: &str, kind: i64, span: Span, children: Vec<Json>) -> Json {
    let (a, b) = name_range(src, span, name);
    let whole_end = boundary(src, span.end.max(b));
    let mut fields = vec![
        ("name", Json::str(name)),
        ("kind", Json::Int(kind)),
        ("range", range(src, span.start.min(a), whole_end)),
        ("selectionRange", range(src, a, b)),
    ];
    if !detail.is_empty() {
        fields.push(("detail", Json::str(detail)));
    }
    if !children.is_empty() {
        fields.push(("children", Json::Arr(children)));
    }
    Json::obj(fields)
}

// LSP SymbolKind values
const NAMESPACE: i64 = 3;
const PROPERTY: i64 = 7;
const FUNCTION: i64 = 12;
const VARIABLE: i64 = 13;
const CONSTANT: i64 = 14;

fn world_children(src: &str, items: &[WorldItem], p: &Printer) -> Vec<Json> {
    items
        .iter()
        .filter_map(|it| match it {
            WorldItem::Bind { name, expr, span } => Some(symbol(src, name, &p.expr(expr), VARIABLE, *span, vec![])),
            WorldItem::Intervene { name, expr, span } => Some(symbol(
                src,
                name,
                &format!("do {}", p.expr(expr)),
                VARIABLE,
                *span,
                vec![],
            )),
            _ => None,
        })
        .collect()
}

fn symbols(src: &str) -> Json {
    let Ok(prog) = mundivar_syntax::parse(src) else {
        return Json::Arr(vec![]);
    };
    let p = Printer::with_source(src);
    let mut out = Vec::new();
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::World { name, parent, items } => {
                let detail = parent.as_ref().map(|p| format!("from {p}")).unwrap_or_default();
                out.push(symbol(
                    src,
                    name,
                    &detail,
                    NAMESPACE,
                    s.span,
                    world_children(src, items, &p),
                ));
            }
            StmtKind::Fn(f) => {
                if let Some(n) = &f.name {
                    out.push(symbol(
                        src,
                        n,
                        &format!("({})", f.params.join(", ")),
                        FUNCTION,
                        s.span,
                        vec![],
                    ));
                }
            }
            StmtKind::Metric { name, expr } => out.push(symbol(src, name, &p.expr(expr), PROPERTY, s.span, vec![])),
            StmtKind::UnitDef { name, value } => out.push(symbol(src, name, &p.expr(value), CONSTANT, s.span, vec![])),
            StmtKind::Assign { name, value } => match &value.kind {
                ExprKind::Lambda(f) => out.push(symbol(
                    src,
                    name,
                    &format!("({})", f.params.join(", ")),
                    FUNCTION,
                    s.span,
                    vec![],
                )),
                ExprKind::Fork { base, items } => {
                    let detail = format!("from {}", p.expr(base));
                    out.push(symbol(
                        src,
                        name,
                        &detail,
                        NAMESPACE,
                        s.span,
                        world_children(src, items, &p),
                    ));
                }
                _ => out.push(symbol(src, name, &p.expr(value), VARIABLE, s.span, vec![])),
            },
            _ => {}
        }
    }
    Json::Arr(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units() {
        let src = "a = \"é😀\"\nb = 1\n";
        let emoji_end = src.find("\"\n").unwrap();
        // `a = "` is 5 units, `é` 1, the emoji 2
        assert_eq!(position(src, emoji_end).compact(), r#"{"line":0,"character":8}"#);
        assert_eq!(offset(src, 0, 8), emoji_end);
        assert_eq!(offset(src, 1, 0), src.find('b').unwrap());
        assert_eq!(offset(src, 1, 99), src.len() - 1);
        assert_eq!(offset(src, 9, 0), src.len());
    }

    #[test]
    fn words_and_names() {
        let src = "fn f(d: 'a) = d\nworld base:\n    base_price = 1\n";
        assert_eq!(word_at(src, 3).map(|w| w.0), Some("f".to_string()));
        assert_eq!(word_at(src, src.find("'a").unwrap() + 1), None);
        let span = Span {
            start: 16,
            end: src.len(),
            line: 2,
            col: 1,
        };
        let (a, b) = name_range(src, span, "base");
        assert_eq!(&src[a..b], "base");
        assert_eq!(
            a,
            src.find("world base").unwrap() + 6,
            "the world name, not the prefix of base_price"
        );
    }
}
