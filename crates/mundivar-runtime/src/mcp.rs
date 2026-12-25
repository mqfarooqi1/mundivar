//! `mundivar mcp`: a Model Context Protocol server over standard input and
//! output, so that an AI agent can run, check, format and document Mundivar
//! programs through tool calls instead of a shell.
//!
//! Messages are JSON-RPC 2.0, one per line. The server answers
//! `initialize`, `ping`, `tools/list` and `tools/call` (tools
//! `mundivar_guide`, `mundivar_check`, `mundivar_fix`, `mundivar_run`,
//! `mundivar_format`, `mundivar_doc`), and ignores
//! notifications. Programs are passed as text (`source`). File access is
//! off unless the server was started with it: `--allow-read` lets tools
//! take a `path` and lets programs read files; `--allow-write` lets programs
//! write them. A refused effect is error E0605.

use crate::json::{self, Json};
use crate::{check_report, diagnostic_json, doc, interp, run_source_with, RunOptions};
use std::io::{self, BufRead, Write};

/// Protocol revisions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The language guide the `mundivar_guide` tool returns.
const GUIDE: &str = include_str!("../../../site/llms.txt");

/// The most steps a tool call may ask for; a run cannot be unlimited here.
const MAX_STEPS_CAP: u64 = 100_000_000;

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub allow_read: bool,
    pub allow_write: bool,
}

/// Serve until the input ends.
pub fn serve(input: impl BufRead, mut output: impl Write, opts: Options) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match json::parse(&line) {
            Ok(msg) => handle(&msg, opts),
            Err(e) => Some(error(Json::Null, -32700, &format!("cannot parse the message: {e}"))),
        };
        if let Some(r) = reply {
            writeln!(output, "{}", r.compact())?;
            output.flush()?;
        }
    }
    Ok(())
}

fn reply(id: Json, result: Json) -> Json {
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

/// Answer one message; `None` for a notification.
pub fn handle(msg: &Json, opts: Options) -> Option<Json> {
    if !matches!(msg, Json::Obj(_)) {
        return Some(error(Json::Null, -32600, "a message must be a JSON object"));
    }
    // a message without an id is a notification, e.g. `notifications/initialized`
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Json::Obj(Vec::new()));
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Json::as_str).unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            reply(
                id,
                Json::obj(vec![
                    ("protocolVersion", Json::str(*version)),
                    (
                        "capabilities",
                        Json::obj(vec![("tools", Json::obj(vec![("listChanged", Json::Bool(false))]))]),
                    ),
                    (
                        "serverInfo",
                        Json::obj(vec![
                            ("name", Json::str("mundivar")),
                            ("title", Json::str("Mundivar")),
                            ("version", Json::str(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                    ("instructions", Json::str(instructions(opts))),
                ]),
            )
        }
        "ping" => reply(id, Json::Obj(Vec::new())),
        "tools/list" => reply(id, Json::obj(vec![("tools", Json::Arr(tools(opts)))])),
        "tools/call" => match call(&params, opts) {
            Ok(result) => reply(id, result),
            Err(m) => error(id, -32602, &m),
        },
        "" => error(id, -32600, "the message has no method"),
        other => error(id, -32601, &format!("unknown method `{other}`")),
    })
}

fn instructions(opts: Options) -> String {
    let files = match (opts.allow_read, opts.allow_write) {
        (false, false) => "File access is off: pass programs as `source`; programs cannot read or write files.",
        (true, false) => "Programs may read files and tools accept a `path`; writing files is off.",
        (false, true) => "Programs may write files; reading files is off, so pass programs as `source`.",
        (true, true) => "Programs may read and write files, and tools accept a `path`.",
    };
    format!(
        "Mundivar is a language for what-if models: worlds that differ in a few inputs, compared \
         with their evidence. Call mundivar_guide once for the syntax. Then write the program, \
         call mundivar_check and fix what it finds, and call mundivar_run. {files}"
    )
}

fn schema(props: Vec<(&str, Json)>) -> Json {
    Json::obj(vec![("type", Json::str("object")), ("properties", Json::obj(props))])
}

fn prop(kind: &str, description: &str) -> Json {
    Json::obj(vec![("type", Json::str(kind)), ("description", Json::str(description))])
}

fn tool(name: &str, title: &str, description: &str, input: Json, read_only: bool) -> Json {
    Json::obj(vec![
        ("name", Json::str(name)),
        ("title", Json::str(title)),
        ("description", Json::str(description)),
        ("inputSchema", input),
        (
            "annotations",
            Json::obj(vec![
                ("readOnlyHint", Json::Bool(read_only)),
                ("destructiveHint", Json::Bool(false)),
                ("idempotentHint", Json::Bool(true)),
                ("openWorldHint", Json::Bool(false)),
            ]),
        ),
    ])
}

fn tools(opts: Options) -> Vec<Json> {
    let program = |extra: Vec<(&str, Json)>| {
        let mut props = vec![("source", prop("string", "The program text."))];
        if opts.allow_read {
            props.push((
                "path",
                prop(
                    "string",
                    "A .mdv file to read instead of `source`, relative to the server's folder.",
                ),
            ));
        }
        props.extend(extra);
        schema(props)
    };
    vec![
        tool(
            "mundivar_guide",
            "Mundivar guide",
            "The language in one page: syntax, worlds, units, uncertainty, queries, effects and limits.",
            schema(Vec::new()),
            true,
        ),
        tool(
            "mundivar_check",
            "Check a program",
            "Find mistakes without running: undefined names, argument counts, unit and type mismatches, \
             and effects, in every world. Returns findings with code, message, hint, line and column, \
             each function's inferred signature, and the type of every definition.",
            program(Vec::new()),
            true,
        ),
        tool(
            "mundivar_run",
            "Run a program",
            "Run a program and return what it prints, the error if it stops, and its evidence log. \
             Runs are reproducible: the same source and seed give the same output.",
            program(vec![
                ("seed", prop("integer", "Seed for uncertain values (default 0).")),
                (
                    "max_steps",
                    prop(
                        "integer",
                        "Loop iterations and function calls allowed (default 10,000,000; at most 100,000,000).",
                    ),
                ),
            ]),
            !opts.allow_write,
        ),
        tool(
            "mundivar_fix",
            "Fix a program",
            "Apply the fixes mundivar_check offers (a misspelt name, a missing `allow`, `seed` or `uses` \
             entry, a dropped unit) and check again. Returns the fixed source, how many findings were \
             fixed, and the new check report. Nothing is written to disk.",
            program(Vec::new()),
            true,
        ),
        tool(
            "mundivar_format",
            "Format a program",
            "Lay a program out in the Mundivar style, keeping comments.",
            program(Vec::new()),
            true,
        ),
        tool(
            "mundivar_doc",
            "Document a program",
            "A Markdown page describing the program without running it: its worlds, what each changes, \
             its functions and the questions it asks.",
            program(Vec::new()),
            true,
        ),
    ]
}

/// The program a call names, and the file name to report it under.
fn program(args: &Json, opts: Options) -> Result<(String, String), String> {
    if let Some(s) = args.get("source") {
        return match s.as_str() {
            Some(s) => Ok((s.to_string(), "input.mdv".into())),
            None => Err("`source` must be a string".into()),
        };
    }
    match args.get("path").map(Json::as_str) {
        Some(Some(p)) if opts.allow_read => std::fs::read_to_string(p)
            .map(|s| (s, p.to_string()))
            .map_err(|e| format!("cannot read `{p}`: {e}")),
        Some(Some(_)) => {
            Err("reading files is off: pass the program as `source`, or start `mundivar mcp --allow-read`".into())
        }
        Some(None) => Err("`path` must be a string".into()),
        None => Err("pass the program as `source`".into()),
    }
}

fn text_result(text: String, structured: Json, is_error: bool) -> Json {
    Json::obj(vec![
        (
            "content",
            Json::Arr(vec![Json::obj(vec![
                ("type", Json::str("text")),
                ("text", Json::str(text)),
            ])]),
        ),
        ("structuredContent", structured),
        ("isError", Json::Bool(is_error)),
    ])
}

fn int_arg(args: &Json, name: &str) -> Result<Option<i64>, String> {
    match args.get(name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Int(n)) => Ok(Some(*n)),
        Some(Json::Num(x)) if x.fract() == 0.0 && x.abs() < 9e15 => Ok(Some(*x as i64)),
        Some(_) => Err(format!("`{name}` must be a whole number")),
    }
}

fn call(params: &Json, opts: Options) -> Result<Json, String> {
    let name = params
        .get("name")
        .and_then(Json::as_str)
        .ok_or("`tools/call` needs a tool `name`")?;
    let empty = Json::Obj(Vec::new());
    let args = params.get("arguments").unwrap_or(&empty);
    match name {
        "mundivar_guide" => Ok(text_result(
            GUIDE.to_string(),
            Json::obj(vec![("text", Json::str(GUIDE))]),
            false,
        )),
        "mundivar_check" => {
            let (src, file) = program(args, opts)?;
            let report = check_report(&src, &file);
            let mut text = String::new();
            if let Some(Json::Arr(ds)) = report.get("diagnostics") {
                for d in ds {
                    text.push_str(d.get("rendered").and_then(Json::as_str).unwrap_or(""));
                }
            }
            let count = |k: &str| report.get(k).and_then(Json::as_i64).unwrap_or(0);
            text.push_str(&format!(
                "{file}: {} error(s), {} warning(s)\n",
                count("errors"),
                count("warnings")
            ));
            if let Some(Json::Arr(sigs)) = report.get("signatures") {
                for s in sigs.iter().filter_map(Json::as_str) {
                    text.push_str(s);
                    text.push('\n');
                }
            }
            Ok(text_result(text, report, false))
        }
        "mundivar_run" => {
            let (src, file) = program(args, opts)?;
            let seed = int_arg(args, "seed")?.unwrap_or(0);
            let steps = match int_arg(args, "max_steps")? {
                None => interp::DEFAULT_MAX_STEPS,
                Some(n) if n >= 1 && n as u64 <= MAX_STEPS_CAP => n as u64,
                Some(_) => return Err(format!("`max_steps` must be between 1 and {MAX_STEPS_CAP}")),
            };
            let mut denied = Vec::new();
            if !opts.allow_read {
                denied.push("fs_read");
            }
            if !opts.allow_write {
                denied.push("fs_write");
            }
            let out = run_source_with(
                &src,
                RunOptions {
                    seed,
                    max_steps: steps,
                    denied,
                },
            );
            let mut text = out.stdout.clone();
            if let Some(d) = &out.error {
                text.push_str(&d.render(&src, &file));
            }
            let structured = Json::obj(vec![
                ("stdout", Json::str(&out.stdout)),
                (
                    "error",
                    out.error
                        .as_ref()
                        .map_or(Json::Null, |d| diagnostic_json(d, &src, &file)),
                ),
                ("evidence", out.evidence),
            ]);
            Ok(text_result(text, structured, out.error.is_some()))
        }
        "mundivar_fix" => {
            let (src, file) = program(args, opts)?;
            Ok(match crate::fix_source(&src) {
                Ok((text, n)) => {
                    let report = check_report(&text, &file);
                    let summary = format!("fixed {n} finding(s)\n\n{text}");
                    text_result(
                        summary,
                        Json::obj(vec![
                            ("text", Json::str(text)),
                            ("fixed", Json::Int(n as i64)),
                            ("check", report),
                        ]),
                        false,
                    )
                }
                Err(d) => text_result(
                    d.render(&src, &file),
                    Json::obj(vec![("error", diagnostic_json(&d, &src, &file))]),
                    true,
                ),
            })
        }
        "mundivar_format" => {
            let (src, file) = program(args, opts)?;
            Ok(match mundivar_syntax::format::format(&src) {
                Ok(t) => text_result(t.clone(), Json::obj(vec![("text", Json::str(t))]), false),
                Err(d) => text_result(
                    d.render(&src, &file),
                    Json::obj(vec![("error", diagnostic_json(&d, &src, &file))]),
                    true,
                ),
            })
        }
        "mundivar_doc" => {
            let (src, file) = program(args, opts)?;
            Ok(match doc::document(&src, &file) {
                Ok(t) => text_result(t.clone(), Json::obj(vec![("text", Json::str(t))]), false),
                Err(d) => text_result(
                    d.render(&src, &file),
                    Json::obj(vec![("error", diagnostic_json(&d, &src, &file))]),
                    true,
                ),
            })
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}
