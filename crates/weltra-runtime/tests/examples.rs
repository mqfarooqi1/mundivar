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
        let prog = weltra_syntax::parse(&src).unwrap();
        round_trips(&name, &prog);
        // an example that demonstrates an error names the warning it expects
        let expected: Vec<&str> = src
            .lines()
            .filter_map(|l| l.trim().strip_prefix("# expect-check:"))
            .flat_map(|l| l.split(',').map(str::trim))
            .collect();
        let findings: Vec<_> = weltra_runtime::check::check(&prog)
            .into_iter()
            .filter(|d| !expected.contains(&d.code))
            .collect();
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

/// Every top-level and world expression prints to text that parses back to
/// the same expression with the same number of nodes; published worlds and
/// semantic ids depend on it.
fn round_trips(name: &str, prog: &weltra_syntax::ast::Program) {
    use weltra_syntax::ast::{expr_spans, Expr, StmtKind, WorldItem};
    let check = |e: &Expr| {
        let text = weltra_syntax::expr_to_string(e);
        let back =
            weltra_syntax::parse_expression(&text).unwrap_or_else(|d| panic!("{name}: `{text}` does not parse: {d}"));
        assert_eq!(weltra_syntax::expr_to_string(&back), text, "{name}");
        assert_eq!(expr_spans(&back).len(), expr_spans(e).len(), "{name}: `{text}`");
    };
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::World { items, .. } => {
                for it in items {
                    match it {
                        WorldItem::Bind { expr, .. } | WorldItem::Intervene { expr, .. } | WorldItem::Assume(expr) => {
                            check(expr)
                        }
                        _ => {}
                    }
                }
            }
            StmtKind::Assign { value, .. } | StmtKind::Show(value) | StmtKind::Expr(value) => check(value),
            StmtKind::Metric { expr, .. } => check(expr),
            _ => {}
        }
    }
}
