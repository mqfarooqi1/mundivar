//! Static types against run time: for every world and top-level definition
//! of every example, CLI fixture and site sample, the type `types` infers
//! must name the type `type()` reports when the program runs; for a list,
//! every element's type too. `any` and type variables claim nothing and are
//! skipped.

use mundivar_runtime::types::{infer_program, type_text, Ty};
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

/// The last line `show` printed after `src`, or `None` if the run failed.
fn last_shown(src: &str, line: &str) -> Option<String> {
    let out = mundivar_runtime::run_source(&format!("{}\n{line}\n", src.trim_end()), 0);
    if out.error.is_some() {
        return None;
    }
    out.stdout
        .lines()
        .last()
        .map(|l| l.trim().trim_matches('"').to_string())
}

#[test]
fn inferred_types_name_the_runtime_types() {
    // the examples read data relative to the repository root
    std::env::set_current_dir(root()).unwrap();
    let mut programs = mdv_files(&root().join("examples"));
    programs.extend(mdv_files(&root().join("crates/mundivar-cli/tests/fixtures")));
    programs.extend(site_samples());
    let (mut checked, mut elements) = (0, 0);
    let mut wrong = Vec::new();
    for (name, src) in &programs {
        // programs that write files are not run by the tests
        if src.contains("publish ") || src.contains("write_file(") {
            continue;
        }
        let Ok(prog) = mundivar_syntax::parse(src) else {
            continue;
        };
        if mundivar_runtime::run_source(src, 0).error.is_some() {
            continue;
        }
        for (world, def, ty) in infer_program(&prog).definitions {
            let Some(allowed) = ty.runtime_names() else { continue };
            let path = match &world {
                Some(w) => format!("{w}.{def}"),
                None => def.clone(),
            };
            let Some(got) = last_shown(src, &format!("show type({path})")) else {
                continue;
            };
            checked += 1;
            if !allowed.contains(&got.as_str()) {
                wrong.push(format!("{name}: {path} inferred {}, is {got}", type_text(&ty)));
                continue;
            }
            if let Ty::List(e) = &ty {
                let Some(each) = e.runtime_names() else { continue };
                let line = format!("show join(map({path}, fn(v) = type(v)), \",\")");
                let Some(got) = last_shown(src, &line) else { continue };
                for t in got.split(',').filter(|t| !t.is_empty()) {
                    elements += 1;
                    if !each.contains(&t) {
                        wrong.push(format!(
                            "{name}: an element of {path} inferred {}, is {t}",
                            type_text(e)
                        ));
                        break;
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(checked >= 40, "only {checked} definitions were checked");
    println!("{checked} definitions and {elements} list elements agree");
}
