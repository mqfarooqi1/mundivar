//! `mundivar fmt` on every program in the repository: each example, CLI fixture
//! and website sample must format, format again to the same text, and print
//! exactly what the original prints.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mdv_files(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("mdv"))
        .map(|p| (p.display().to_string(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    out.sort();
    out
}

fn site_samples() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for page in [
        "index.html",
        "learn.html",
        "style.html",
        "reference.html",
        "roadmap.html",
    ] {
        let Ok(html) = std::fs::read_to_string(root().join("site").join(page)) else {
            continue;
        };
        let html = html.replace("\r\n", "\n");
        let mut rest = html.as_str();
        let mut n = 0;
        while let Some(i) = rest.find("<pre class=\"mdv\"") {
            let start = i + rest[i..].find('>').unwrap() + 1;
            let end = start + rest[start..].find("</pre>").unwrap();
            let src = rest[start..end]
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&amp;", "&");
            n += 1;
            out.push((format!("{page} sample {n}"), src));
            rest = &rest[end..];
        }
    }
    out
}

fn printed(src: &str) -> String {
    let out = mundivar_runtime::run_source(src, 0);
    let mut s = out.stdout;
    if let Some(e) = out.error {
        s.push_str(&format!("error[{}]\n", e.code));
    }
    s
}

#[test]
fn every_program_formats_stably_and_runs_the_same() {
    let mut programs = mdv_files(&root().join("examples"));
    programs.extend(mdv_files(&root().join("crates/mundivar-cli/tests/fixtures")));
    programs.extend(site_samples());
    assert!(programs.len() > 40, "found only {} programs", programs.len());
    let mut failures = Vec::new();
    for (name, src) in &programs {
        let once = match mundivar_syntax::format::format(src) {
            Ok(t) => t,
            Err(d) => {
                failures.push(format!("{name}: {} {}", d.code, d.message));
                continue;
            }
        };
        match mundivar_syntax::format::format(&once) {
            Ok(twice) if twice == once => {}
            Ok(twice) => failures.push(format!(
                "{name}: formatting twice differs\n--- once\n{once}--- twice\n{twice}"
            )),
            Err(d) => failures.push(format!("{name}: the formatted text fails: {} {}", d.code, d.message)),
        }
        // programs that write files are formatted and re-parsed but not run,
        // so the test leaves nothing behind
        let writes = src.contains("publish ") || src.contains("write_file(");
        if !writes && printed(src) != printed(&once) {
            failures.push(format!("{name}: prints differently after formatting\n{once}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn the_examples_are_already_formatted() {
    for (name, src) in mdv_files(&root().join("examples")) {
        let src = src.replace("\r\n", "\n");
        let formatted = mundivar_syntax::format::format(&src).unwrap();
        assert_eq!(formatted, src, "{name} is not formatted: run `mundivar fmt {name}`");
    }
}
