//! The Model Context Protocol server, message by message.

use mundivar_runtime::json::{parse, Json};
use mundivar_runtime::mcp::{serve, Options};

/// Send each message on its own line; return the replies, one per line.
fn session(messages: &[&str], opts: Options) -> Vec<Json> {
    let input = messages.join("\n") + "\n";
    let mut out = Vec::new();
    serve(input.as_bytes(), &mut out, opts).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| parse(l).unwrap())
        .collect()
}

fn call(tool: &str, args: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":"{tool}","arguments":{args}}}}}"#)
}

fn one(msg: &str, opts: Options) -> Json {
    let mut r = session(&[msg], opts);
    assert_eq!(r.len(), 1);
    r.remove(0)
}

const MVP: &str = r#"world baseline:\n    price = 100\n    quantity = 20\n    cost = 1200\n\nworld expansion from baseline:\n    quantity = 30\n\nfn profit(price, quantity, cost) = price * quantity - cost\n\ncompare profit across baseline, expansion\n"#;

#[test]
fn initialize_lists_tools_and_ignores_notifications() {
    let r = session(
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
        ],
        Options::default(),
    );
    assert_eq!(r.len(), 3, "a notification gets no reply");
    assert_eq!(
        r[0].at(&["result", "protocolVersion"]).and_then(Json::as_str),
        Some("2025-03-26")
    );
    assert_eq!(
        r[0].at(&["result", "serverInfo", "name"]).and_then(Json::as_str),
        Some("mundivar")
    );
    assert_eq!(r[1].get("result"), Some(&Json::Obj(Vec::new())));
    let names: Vec<&str> = match r[2].at(&["result", "tools"]) {
        Some(Json::Arr(ts)) => ts.iter().filter_map(|t| t.get("name").and_then(Json::as_str)).collect(),
        _ => panic!("no tools"),
    };
    assert_eq!(
        names,
        [
            "mundivar_guide",
            "mundivar_check",
            "mundivar_run",
            "mundivar_fix",
            "mundivar_format",
            "mundivar_doc"
        ]
    );
    // without file access, no tool offers `path`
    assert!(!r[2].compact().contains("\"path\""));
    // an unknown protocol revision gets the newest one
    let r = one(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        Options::default(),
    );
    assert_eq!(
        r.at(&["result", "protocolVersion"]).and_then(Json::as_str),
        Some("2025-06-18")
    );
}

#[test]
fn run_gives_the_same_output_as_the_command_line() {
    let r = one(
        &call("mundivar_run", &format!(r#"{{"source":"{MVP}"}}"#)),
        Options::default(),
    );
    let stdout = r
        .at(&["result", "structuredContent", "stdout"])
        .and_then(Json::as_str)
        .unwrap();
    assert!(
        stdout.ends_with("Change: +1000\n\nChanged input:\n    quantity: 20 -> 30\n"),
        "{stdout}"
    );
    assert_eq!(r.at(&["result", "isError"]), Some(&Json::Bool(false)));
    assert!(r.at(&["result", "structuredContent", "evidence", "records"]).is_some());
}

#[test]
fn file_effects_are_off_unless_allowed() {
    let read = call(
        "mundivar_run",
        r#"{"source":"show len(read_file(\"Cargo.toml\")) > 0\n"}"#,
    );
    let r = one(&read, Options::default());
    assert_eq!(r.at(&["result", "isError"]), Some(&Json::Bool(true)));
    assert_eq!(
        r.at(&["result", "structuredContent", "error", "code"])
            .and_then(Json::as_str),
        Some("E0605")
    );
    let r = one(
        &read,
        Options {
            allow_read: true,
            allow_write: false,
        },
    );
    assert_eq!(
        r.at(&["result", "structuredContent", "stdout"]).and_then(Json::as_str),
        Some("true\n")
    );
    let write = call("mundivar_run", r#"{"source":"write_file(\"never.txt\", \"x\")\n"}"#);
    let r = one(
        &write,
        Options {
            allow_read: true,
            allow_write: false,
        },
    );
    assert_eq!(
        r.at(&["result", "structuredContent", "error", "code"])
            .and_then(Json::as_str),
        Some("E0605")
    );
    assert!(!std::path::Path::new("never.txt").exists());
    // `path` needs read access
    let r = one(&call("mundivar_check", r#"{"path":"Cargo.toml"}"#), Options::default());
    assert_eq!(r.at(&["error", "code"]).and_then(Json::as_i64), Some(-32602));
}

#[test]
fn check_format_doc_and_guide_answer() {
    let r = one(
        &call("mundivar_check", r#"{"source":"x = 3 usd\nshow x + 1\n"}"#),
        Options::default(),
    );
    assert_eq!(
        r.at(&["result", "structuredContent", "warnings"])
            .and_then(Json::as_i64),
        Some(1)
    );
    let text = r.at(&["result", "content"]).unwrap().compact();
    assert!(text.contains("W0210"), "{text}");
    let r = one(&call("mundivar_format", r#"{"source":"x=1+2\n"}"#), Options::default());
    assert_eq!(
        r.at(&["result", "structuredContent", "text"]).and_then(Json::as_str),
        Some("x = 1 + 2\n")
    );
    let r = one(&call("mundivar_format", r#"{"source":"x = (\n"}"#), Options::default());
    assert_eq!(r.at(&["result", "isError"]), Some(&Json::Bool(true)));
    let r = one(
        &call("mundivar_doc", &format!(r#"{{"source":"{MVP}"}}"#)),
        Options::default(),
    );
    assert!(r
        .at(&["result", "structuredContent", "text"])
        .and_then(Json::as_str)
        .unwrap()
        .contains("expansion"));
    let r = one(&call("mundivar_guide", "{}"), Options::default());
    assert!(r
        .at(&["result", "structuredContent", "text"])
        .and_then(Json::as_str)
        .unwrap()
        .contains("mundivar"));
}

#[test]
fn bad_requests_get_protocol_errors() {
    let code = |r: &Json| r.at(&["error", "code"]).and_then(Json::as_i64);
    assert_eq!(code(&one("not json", Options::default())), Some(-32700));
    assert_eq!(
        code(&one(
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
            Options::default()
        )),
        Some(-32601)
    );
    assert_eq!(code(&one(&call("nope", "{}"), Options::default())), Some(-32602));
    assert_eq!(
        code(&one(&call("mundivar_run", "{}"), Options::default())),
        Some(-32602)
    );
    assert_eq!(
        code(&one(
            &call("mundivar_run", r#"{"source":"x = 1\n","max_steps":0}"#),
            Options::default()
        )),
        Some(-32602)
    );
    // an unknown notification is ignored
    assert!(session(
        &[r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#],
        Options::default()
    )
    .is_empty());
    // an endless loop stops at the step limit
    let r = one(
        &call(
            "mundivar_run",
            r#"{"source":"while true:\n    x = 1\n","max_steps":1000}"#,
        ),
        Options::default(),
    );
    assert_eq!(
        r.at(&["result", "structuredContent", "error", "code"])
            .and_then(Json::as_str),
        Some("E0331")
    );
}

#[test]
fn fix_returns_the_fixed_source_and_a_clean_report() {
    let r = one(
        &call(
            "mundivar_fix",
            r#"{"source":"world a:\n    p = 10 usd\nworld b from a:\n    p = 9\nshow b.p\n"}"#,
        ),
        Options::default(),
    );
    assert_eq!(
        r.at(&["result", "structuredContent", "fixed"]).and_then(Json::as_i64),
        Some(1)
    );
    let text = r
        .at(&["result", "structuredContent", "text"])
        .and_then(Json::as_str)
        .unwrap();
    assert!(text.contains("    p = 9 usd\n"), "{text}");
    assert_eq!(
        r.at(&["result", "structuredContent", "check", "warnings"])
            .and_then(Json::as_i64),
        Some(0)
    );
}
