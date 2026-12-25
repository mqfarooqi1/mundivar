//! The `mundivar` binary end to end: exit codes, output, evidence and replay.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mundivar(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mundivar"))
        .args(args)
        .current_dir(repo())
        .output()
        .expect("run mundivar")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn run_prints_the_mvp_result() {
    let out = mundivar(&["run", "examples/mvp_profit.mdv"]);
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        "World: baseline\nProfit: 800\n\nWorld: expansion\nProfit: 1800\n\nChange: +1000\n\nChanged input:\n    quantity: 20 -> 30\n"
    );
}

#[test]
fn program_errors_exit_1_with_a_located_message() {
    let out = mundivar(&["run", "examples/contracts.mdv"]);
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert!(err.contains("error[E0401]"), "{err}");
    assert!(err.contains("examples/contracts.mdv:5:"), "{err}");
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(mundivar(&["frobnicate"]).status.code(), Some(2));
    assert_eq!(mundivar(&["run"]).status.code(), Some(2));
}

#[test]
fn check_reports_undefined_names_as_warnings() {
    let f = scratch("check.mdv");
    std::fs::write(&f, "world a:\n    x = 1\nshow y\n").unwrap();
    let out = mundivar(&["check", f.to_str().unwrap()]);
    assert!(out.status.success());
    assert!(text(&out.stderr).contains("W0301"));
    assert!(text(&out.stdout).contains("0 error(s), 1 warning(s)"));
}

#[test]
fn evidence_replays_exactly_and_detects_changes() {
    let ev = scratch("evidence.json");
    let out = mundivar(&[
        "run",
        "examples/units_and_uncertainty.mdv",
        "--seed",
        "11",
        "--evidence",
        ev.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = std::fs::read_to_string(&ev).unwrap();
    assert!(json.contains("\"seed\": 11"));
    assert!(json.contains("\"source_fnv64\""));

    let replay = mundivar(&["replay", "examples/units_and_uncertainty.mdv", ev.to_str().unwrap()]);
    assert!(replay.status.success(), "{}", text(&replay.stdout));
    assert!(text(&replay.stdout).starts_with("reproduced:"));

    let edited = scratch("edited.mdv");
    let src = std::fs::read_to_string(repo().join("examples/units_and_uncertainty.mdv")).unwrap();
    std::fs::write(&edited, src.replace("price = 90 usd", "price = 95 usd")).unwrap();
    let changed = mundivar(&["replay", edited.to_str().unwrap(), ev.to_str().unwrap()]);
    assert_eq!(changed.status.code(), Some(1));
    let t = text(&changed.stdout);
    assert!(t.contains("has changed since the evidence was recorded"), "{t}");
    assert!(t.contains("NOT reproduced"), "{t}");
}

#[test]
fn explain_prints_machine_readable_evidence() {
    let out = mundivar(&["explain", "examples/evidence.mdv"]);
    assert!(out.status.success());
    let t = text(&out.stdout);
    assert!(t.contains("\"mundivar_evidence_version\": 2"));
    assert!(t.contains("\"causal_claim\": false"));
}
