//! Every program in `examples/` passes `weltra check` with no findings, runs,
//! and fails only where it says it will.

use std::path::Path;
use weltra_runtime::run_source;

/// Examples that end with a deliberate, documented failure, and its code.
const EXPECTED_FAILURES: &[(&str, &str)] = &[("contracts.wlt", "E0401"), ("effects_isolation.wlt", "E0601")];

#[test]
fn all_examples_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Examples read data relative to the repository root.
    std::env::set_current_dir(&root).unwrap();
    let mut count = 0;
    for entry in std::fs::read_dir(root.join("examples")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("wlt") {
            continue;
        }
        count += 1;
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let src = std::fs::read_to_string(&path).unwrap();
        let findings = weltra_runtime::check::check(&weltra_syntax::parse(&src).unwrap());
        assert!(
            findings.is_empty(),
            "{name}: `weltra check` reports {:?}",
            findings.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()
        );
        let out = run_source(&src, 0);
        let expected = EXPECTED_FAILURES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        match (&out.error, expected) {
            (None, None) => {}
            (Some(d), Some(code)) if d.code == code => {}
            (e, x) => panic!(
                "{name}: got {:?}, expected failure {x:?}\n{}",
                e.as_ref().map(|d| (d.code, &d.message)),
                out.stdout
            ),
        }
        assert!(!out.stdout.is_empty(), "{name} printed nothing");
    }
    assert!(count >= 9, "found only {count} examples");
}
