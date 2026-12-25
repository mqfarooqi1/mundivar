//! Golden-output tests: every `mundivar` command, run on the examples, must
//! print exactly what `tests/golden/<case>.txt` records (stdout, stderr and
//! the exit code). To accept a deliberate change, run the tests with
//! `MUNDIVAR_BLESS=1` and review the diff of the golden files.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn scratch() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("golden");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Run `mundivar` from the repository root and render everything it did.
fn run(args: &[&str], stdin: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mundivar"))
        .args(args)
        .current_dir(repo())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run mundivar");
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let norm = |b: &[u8]| {
        let tmp = scratch().to_string_lossy().replace('\\', "/");
        String::from_utf8_lossy(b)
            .replace("\r\n", "\n")
            .replace('\r', "")
            .replace('\\', "/")
            .replace(&tmp, "<tmp>")
    };
    format!(
        "$ mundivar {}\n--- stdout ---\n{}--- stderr ---\n{}--- exit {} ---\n",
        args.join(" ")
            .replace(&scratch().to_string_lossy().replace('\\', "/"), "<tmp>"),
        norm(&out.stdout),
        norm(&out.stderr),
        out.status.code().unwrap_or(-1)
    )
}

fn compare(case: &str, actual: String) -> Option<String> {
    let path = golden_dir().join(format!("{case}.txt"));
    if std::env::var_os("MUNDIVAR_BLESS").is_some() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return None;
    }
    let expected = match std::fs::read_to_string(&path) {
        Ok(t) => t.replace("\r\n", "\n"),
        Err(_) => return Some(format!("{case}: no golden file; run with MUNDIVAR_BLESS=1\n{actual}")),
    };
    (expected != actual).then(|| format!("{case}: output differs\n--- expected\n{expected}--- actual\n{actual}"))
}

#[test]
fn every_command_matches_its_golden_output() {
    let tmp = scratch();
    let evidence = tmp.join("mvp_evidence.json").to_string_lossy().replace('\\', "/");
    let mut cases: Vec<(String, Vec<String>, &str)> = Vec::new();
    let mut add = |case: &str, args: &[&str], stdin: &'static str| {
        cases.push((case.to_string(), args.iter().map(|a| a.to_string()).collect(), stdin));
    };
    add("help", &["help"], "");
    add("version", &["version"], "");
    add("usage_error", &["run"], "");
    add("unknown_command", &["frobnicate"], "");
    // every example, so a new one cannot be added without its golden output
    let mut examples: Vec<String> = std::fs::read_dir(repo().join("examples"))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            name.strip_suffix(".mdv").map(str::to_string)
        })
        .collect();
    examples.sort();
    assert!(examples.len() >= 9, "examples directory not found");
    for ex in &examples {
        let file = format!("examples/{ex}.mdv");
        add(&format!("run_{ex}"), &["run", &file], "");
        add(&format!("check_{ex}"), &["check", &file], "");
        add(&format!("doc_{ex}"), &["doc", &file], "");
    }
    add("run_stats", &["run", "examples/mvp_profit.mdv", "--stats"], "");
    add(
        "run_seed",
        &["run", "examples/units_and_uncertainty.mdv", "--seed", "7"],
        "",
    );
    add(
        "check_unit_mistakes",
        &["check", "crates/mundivar-cli/tests/fixtures/unit_mistakes.mdv"],
        "",
    );
    add(
        "run_unit_mistakes",
        &["run", "crates/mundivar-cli/tests/fixtures/unit_mistakes.mdv"],
        "",
    );
    add(
        "check_unit_mistakes_json",
        &[
            "check",
            "crates/mundivar-cli/tests/fixtures/unit_mistakes.mdv",
            "--json",
        ],
        "",
    );
    add(
        "run_max_steps",
        &[
            "run",
            "crates/mundivar-cli/tests/fixtures/endless.mdv",
            "--max-steps",
            "1000",
        ],
        "",
    );
    add("explain_evidence", &["explain", "examples/evidence.mdv"], "");
    add("world_list", &["world", "list", "examples/merge_worlds.mdv"], "");
    add(
        "world_list_json",
        &["world", "list", "examples/merge_worlds.mdv", "--json"],
        "",
    );
    add(
        "world_compare",
        &["world", "compare", "examples/mvp_profit.mdv", "baseline", "expansion"],
        "",
    );
    add(
        "world_compare_unknown",
        &["world", "compare", "examples/mvp_profit.mdv", "baseline", "nowhere"],
        "",
    );
    add(
        "run_with_evidence",
        &["run", "examples/mvp_profit.mdv", "--evidence", &evidence],
        "",
    );
    add("replay", &["replay", "examples/mvp_profit.mdv", &evidence], "");
    add(
        "repl",
        &["repl"],
        "x = 2\nshow x * 3 usd\nworld a:\n    p = 1\n\nshow a.p + 1\nshow y\n",
    );

    // Cases run in order: `replay` reads the evidence `run_with_evidence` wrote.
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|(case, args, stdin)| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            compare(case, run(&args, stdin))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
