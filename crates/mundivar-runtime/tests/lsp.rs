//! The language server, driven through a whole session as an editor would:
//! framed messages in, framed replies out.

use mundivar_runtime::json::{self, Json};
use mundivar_runtime::lsp::{read_message, serve};

fn frame(msgs: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in msgs {
        out.extend_from_slice(format!("Content-Length: {}\r\n\r\n{m}", m.len()).as_bytes());
    }
    out
}

fn request(id: i64, method: &str, params: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#)
}

fn notify(method: &str, params: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","method":"{method}","params":{params}}}"#)
}

fn quoted(s: &str) -> String {
    Json::str(s).compact()
}

/// Run a session; return whether it exited cleanly and every reply.
fn session(msgs: &[String]) -> (bool, Vec<Json>) {
    let input = frame(msgs);
    let mut output = Vec::new();
    let clean = serve(&input[..], &mut output).unwrap();
    let mut replies = Vec::new();
    let mut r = &output[..];
    while let Some(body) = read_message(&mut r).unwrap() {
        replies.push(json::parse(&body).unwrap());
    }
    (clean, replies)
}

fn reply(replies: &[Json], id: i64) -> &Json {
    replies
        .iter()
        .find(|r| r.get("id").and_then(Json::as_i64) == Some(id))
        .unwrap_or_else(|| panic!("no reply {id}"))
}

fn diagnostics_after(replies: &[Json], n: usize) -> Vec<(String, i64, i64)> {
    let notes: Vec<&Json> = replies
        .iter()
        .filter(|r| r.get("method").and_then(Json::as_str) == Some("textDocument/publishDiagnostics"))
        .collect();
    match notes[n].at(&["params", "diagnostics"]) {
        Some(Json::Arr(ds)) => ds
            .iter()
            .map(|d| {
                (
                    d.get("code").and_then(Json::as_str).unwrap().to_string(),
                    d.at(&["range", "start", "line"]).and_then(Json::as_i64).unwrap(),
                    d.at(&["severity"]).and_then(Json::as_i64).unwrap(),
                )
            })
            .collect(),
        _ => panic!("no diagnostics"),
    }
}

const URI: &str = "file:///plan.mdv";

const PROGRAM: &str = "\
# Price per unit, before tax.
fn price_of(cost, margin) = cost * (1 + margin)

world base:
    cost = 40 usd
    margin = 25%  # agreed in March
    price = price_of(cost, margin)

world premium from base:
    margin = 40%

compare price across base, premium
";

fn open(text: &str) -> String {
    notify(
        "textDocument/didOpen",
        &format!(
            r#"{{"textDocument":{{"uri":"{URI}","languageId":"mundivar","version":1,"text":{}}}}}"#,
            quoted(text)
        ),
    )
}

fn at(method: &str, id: i64, line: i64, character: i64) -> String {
    request(
        id,
        method,
        &format!(r#"{{"textDocument":{{"uri":"{URI}"}},"position":{{"line":{line},"character":{character}}}}}"#),
    )
}

#[test]
fn a_whole_session() {
    let broken = PROGRAM.replace("cost * (1 + margin)", "cost * (1 + margn)");
    let (clean, replies) = session(&[
        request(1, "initialize", r#"{"capabilities":{}}"#),
        notify("initialized", "{}"),
        open(PROGRAM),
        notify(
            "textDocument/didChange",
            &format!(
                r#"{{"textDocument":{{"uri":"{URI}","version":2}},"contentChanges":[{{"text":{}}}]}}"#,
                quoted(&broken)
            ),
        ),
        notify(
            "textDocument/didChange",
            &format!(
                r#"{{"textDocument":{{"uri":"{URI}","version":3}},"contentChanges":[{{"text":{}}}]}}"#,
                quoted(PROGRAM)
            ),
        ),
        // hover on `margin` in the premium world (line 9)
        at("textDocument/hover", 2, 9, 5),
        // hover on the call to price_of (line 6)
        at("textDocument/hover", 3, 6, 14),
        at("textDocument/definition", 4, 6, 14),
        request(
            5,
            "textDocument/documentSymbol",
            &format!(r#"{{"textDocument":{{"uri":"{URI}"}}}}"#),
        ),
        request(
            6,
            "textDocument/rename",
            &format!(r#"{{"textDocument":{{"uri":"{URI}"}}}}"#),
        ),
        request(7, "shutdown", "null"),
        notify("exit", "null"),
    ]);
    assert!(clean, "shutdown then exit is a clean stop");

    let caps = reply(&replies, 1).at(&["result", "capabilities"]).unwrap();
    for c in [
        "hoverProvider",
        "definitionProvider",
        "documentSymbolProvider",
        "documentFormattingProvider",
    ] {
        assert_eq!(caps.get(c), Some(&Json::Bool(true)), "{c}");
    }

    // clean, then a misspelt name (error, line 1), then clean again
    assert_eq!(diagnostics_after(&replies, 0), vec![]);
    let broken_diags = diagnostics_after(&replies, 1);
    assert_eq!(broken_diags.len(), 1, "{broken_diags:?}");
    assert_eq!(broken_diags[0].1, 1);
    assert_eq!(diagnostics_after(&replies, 2), vec![]);

    let hover = |id| {
        reply(&replies, id)
            .at(&["result", "contents", "value"])
            .and_then(Json::as_str)
            .unwrap()
            .to_string()
    };
    let margin = hover(2);
    assert!(margin.contains("base: margin = 25%"), "{margin}");
    assert!(margin.contains("premium: margin = 40%"), "{margin}");
    assert!(margin.contains("agreed in March"), "{margin}");
    assert!(margin.contains("type `num`"), "{margin}");
    assert!(margin.contains("value (run here with file access off)"), "{margin}");
    assert!(margin.contains("base: 0.25\npremium: 0.4"), "{margin}");
    let f = hover(3);
    assert!(f.contains("fn price_of(cost: 'a, margin: 1) -> 'a"), "{f}");
    assert!(f.contains("effects not declared"), "{f}");
    assert!(f.contains("Price per unit, before tax."), "{f}");

    let def = reply(&replies, 4).get("result").unwrap();
    assert_eq!(
        def.compact(),
        format!(
            r#"[{{"uri":"{URI}","range":{{"start":{{"line":1,"character":3}},"end":{{"line":1,"character":11}}}}}}]"#
        )
    );

    let Some(Json::Arr(symbols)) = reply(&replies, 5).get("result") else {
        panic!()
    };
    let names: Vec<&str> = symbols
        .iter()
        .map(|s| s.get("name").and_then(Json::as_str).unwrap())
        .collect();
    assert_eq!(names, ["price_of", "base", "premium"]);
    let Some(Json::Arr(children)) = symbols[1].get("children") else {
        panic!()
    };
    assert_eq!(children.len(), 3);

    assert_eq!(
        reply(&replies, 6).at(&["error", "code"]).and_then(Json::as_i64),
        Some(-32601)
    );
    assert_eq!(reply(&replies, 7).get("result"), Some(&Json::Null));
}

#[test]
fn formatting_returns_one_edit_or_none() {
    let messy = "world  base:\n  x=1\nshow base.x\n";
    let (_, replies) = session(&[
        open(messy),
        request(
            1,
            "textDocument/formatting",
            &format!(r#"{{"textDocument":{{"uri":"{URI}"}},"options":{{}}}}"#),
        ),
        notify("exit", "null"),
    ]);
    let Some(Json::Arr(edits)) = reply(&replies, 1).get("result") else {
        panic!()
    };
    assert_eq!(edits.len(), 1);
    assert_eq!(
        edits[0].get("newText").and_then(Json::as_str),
        Some("world base:\n    x = 1\n\nshow base.x\n")
    );
    assert_eq!(
        edits[0].at(&["range", "end"]).unwrap().compact(),
        r#"{"line":3,"character":0}"#
    );

    let (clean, replies) = session(&[
        open(PROGRAM),
        request(
            1,
            "textDocument/formatting",
            &format!(r#"{{"textDocument":{{"uri":"{URI}"}},"options":{{}}}}"#),
        ),
        notify("exit", "null"),
    ]);
    assert!(!clean, "exit without shutdown is not a clean stop");
    assert_eq!(reply(&replies, 1).get("result"), Some(&Json::Arr(vec![])));
}

#[test]
fn warnings_and_parse_errors_are_published() {
    let (_, replies) = session(&[
        open("world a:\n    x = 1 usd + 2 km\n"),
        open("world a:\n    x = (1\n"),
        notify("exit", "null"),
    ]);
    let units = diagnostics_after(&replies, 0);
    assert_eq!(units.len(), 1, "{units:?}");
    assert_eq!((units[0].1, units[0].2), (1, 2), "a warning on line 2");
    let parse = diagnostics_after(&replies, 1);
    assert_eq!(parse.len(), 1);
    assert!(parse[0].0.starts_with("E01"), "{parse:?}");
    assert_eq!(parse[0].2, 1, "an error");
}

#[test]
fn bad_messages_get_errors_not_crashes() {
    let (_, replies) = session(&[
        "{not json".to_string(),
        request(
            1,
            "textDocument/hover",
            r#"{"textDocument":{"uri":"file:///unknown.mdv"},"position":{"line":0,"character":0}}"#,
        ),
        notify("exit", "null"),
    ]);
    assert_eq!(replies[0].at(&["error", "code"]).and_then(Json::as_i64), Some(-32700));
    assert_eq!(reply(&replies, 1).get("result"), Some(&Json::Null));
}

#[test]
fn the_editor_grammar_knows_every_keyword() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../editors/vscode/syntaxes/mundivar.tmLanguage.json");
    let grammar = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let Some(Json::Arr(groups)) = grammar.at(&["repository", "keywords", "patterns"]) else {
        panic!()
    };
    let mut words = Vec::new();
    for g in groups {
        let m = g.get("match").and_then(Json::as_str).unwrap();
        let inner = m.trim_start_matches("\\b(").trim_end_matches(")\\b");
        words.extend(inner.split('|').map(str::to_string));
    }
    // reserved words, then the contextual words the parser recognises
    let contextual = [
        "across",
        "to",
        "then",
        "as",
        "desc",
        "asc",
        "on",
        "per",
        "uses",
        "seed",
        "asof",
        "allow",
        "unit",
        "show",
        "sensitivity",
        "publish",
        "bundle",
    ];
    for k in mundivar_syntax::lexer::keywords().chain(contextual) {
        assert!(words.iter().any(|w| w == k), "`{k}` is not highlighted");
    }
}

#[test]
fn code_actions_offer_the_fixes_on_the_requested_lines() {
    let uri = "file:///t.mdv";
    let text = "revenue = 3\nshow revenu\n";
    let (_, replies) = session(&[
        request(1, "initialize", "{}"),
        notify(
            "textDocument/didOpen",
            &format!(
                r#"{{"textDocument":{{"uri":"{uri}","languageId":"mundivar","version":1,"text":{}}}}}"#,
                quoted(text)
            ),
        ),
        request(
            2,
            "textDocument/codeAction",
            &format!(
                r#"{{"textDocument":{{"uri":"{uri}"}},"range":{{"start":{{"line":1,"character":0}},"end":{{"line":1,"character":11}}}},"context":{{"diagnostics":[]}}}}"#
            ),
        ),
        request(
            3,
            "textDocument/codeAction",
            &format!(
                r#"{{"textDocument":{{"uri":"{uri}"}},"range":{{"start":{{"line":0,"character":0}},"end":{{"line":0,"character":3}}}},"context":{{"diagnostics":[]}}}}"#
            ),
        ),
    ]);
    assert!(reply(&replies, 1).compact().contains("codeActionProvider"));
    let Some(Json::Arr(actions)) = reply(&replies, 2).get("result") else {
        panic!()
    };
    assert_eq!(actions.len(), 1);
    let a = &actions[0];
    assert_eq!(
        a.get("title").and_then(Json::as_str),
        Some("rename `revenu` to `revenue`")
    );
    let Some(Json::Arr(edits)) = a.at(&["edit", "changes", uri]) else {
        panic!()
    };
    assert_eq!(edits[0].get("newText").and_then(Json::as_str), Some("revenue"));
    assert_eq!(edits[0].at(&["range", "start", "line"]).and_then(Json::as_i64), Some(1));
    assert_eq!(
        edits[0].at(&["range", "start", "character"]).and_then(Json::as_i64),
        Some(5)
    );
    assert_eq!(reply(&replies, 3).get("result"), Some(&Json::Arr(vec![])));
}

#[test]
fn hover_values_never_touch_files() {
    let dir = std::env::temp_dir().join(format!("mundivar-hover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let secret = dir.join("secret.txt");
    std::fs::write(&secret, "do not show").unwrap();
    let written = dir.join("written.txt");
    let src = format!(
        "world a:\n    allow fs_read, fs_write\n    s = read_file({:?})\n    w = write_file({:?}, 1)\n    n = 7\npublish a to {:?}\n",
        secret.display().to_string(),
        written.display().to_string(),
        dir.join("published.json").display().to_string(),
    );
    // the program itself is allowed both effects, but a hover runs it with
    // them turned off, so nothing is read, written or published
    assert!(mundivar_runtime::lsp::computed_values(&src, "s").is_empty());
    assert!(mundivar_runtime::lsp::computed_values(&src, "w").is_empty());
    assert_eq!(
        mundivar_runtime::lsp::computed_values(&src, "n"),
        vec![(Some("a".to_string()), "7".to_string())]
    );
    assert!(!written.exists());
    assert!(!dir.join("published.json").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hover_values_stop_at_the_step_limit() {
    // a definition that never finishes is left out rather than hanging
    let src = "fn spin(n) = spin(n + 1)\nworld a:\n    x = 1\n    y = loop_forever()\nfn loop_forever():\n    i = 0\n    while true:\n        i = i + 1\n    return i\n";
    let t = std::time::Instant::now();
    let values = mundivar_runtime::lsp::computed_values(src, "y");
    assert!(values.is_empty(), "{values:?}");
    assert_eq!(
        mundivar_runtime::lsp::computed_values(src, "x"),
        vec![(Some("a".to_string()), "1".to_string())]
    );
    assert!(t.elapsed().as_secs() < 30);
}
