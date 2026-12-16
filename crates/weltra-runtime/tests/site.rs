//! Every runnable sample on the website (`site/*.html`) is run here, and its
//! printed output must match the `<pre class="out">` block that follows it.
//! Re-record the outputs with `WELTRA_BLESS=1 cargo test -p weltra-runtime --test site`,
//! then review the diff of `site/` before committing.

use std::path::PathBuf;

const CODE: &str = "<pre class=\"wlt\" data-run>";
const OUT: &str = "<pre class=\"out\">";
const END: &str = "</pre>";

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// What a reader would see from `weltra run`: the output, then the error
/// line if the program stops with one.
fn printed(src: &str) -> String {
    let out = weltra_runtime::run_source(src, 0);
    let mut s = out.stdout;
    if let Some(e) = out.error {
        s.push_str(&format!("error[{}]: {}\n", e.code, e.message));
    }
    s
}

#[test]
fn every_site_sample_prints_what_the_page_shows() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site");
    let bless = std::env::var("WELTRA_BLESS").is_ok();
    let mut samples = 0;
    let mut failures = Vec::new();
    let mut pages: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("site/ exists")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("html"))
        .collect();
    pages.sort();
    for page in pages {
        let name = page.file_name().unwrap().to_string_lossy().to_string();
        let html = std::fs::read_to_string(&page).unwrap().replace("\r\n", "\n");
        // samples shown without output must still be valid Weltra
        let mut rest_all = html.as_str();
        while let Some(i) = rest_all.find("<pre class=\"wlt\">") {
            let start = i + "<pre class=\"wlt\">".len();
            let end = start + rest_all[start..].find(END).expect("closed code block");
            let src = unescape(&rest_all[start..end]);
            if let Err(e) = weltra_syntax::parse(&src) {
                failures.push(format!("{name}: a shown sample does not parse: {}\n{src}", e.message));
            }
            rest_all = &rest_all[end..];
        }
        let mut rebuilt = String::new();
        let mut rest = html.as_str();
        while let Some(i) = rest.find(CODE) {
            let code_start = i + CODE.len();
            let code_end = code_start + rest[code_start..].find(END).expect("closed code block");
            let src = unescape(&rest[code_start..code_end]);
            let after = &rest[code_end + END.len()..];
            let gap = after
                .find(OUT)
                .unwrap_or_else(|| panic!("{name}: sample without an output block"));
            assert!(
                after[..gap].trim().is_empty(),
                "{name}: the output block must follow its sample directly"
            );
            let out_start = gap + OUT.len();
            let out_end = out_start + after[out_start..].find(END).expect("closed output block");
            let shown = unescape(&after[out_start..out_end]);
            let actual = printed(&src);
            samples += 1;
            if shown != actual {
                failures.push(format!(
                    "{name}, sample {samples}:\n{src}\n--- page shows\n{shown}--- run prints\n{actual}"
                ));
            }
            rebuilt.push_str(&rest[..code_end + END.len()]);
            rebuilt.push_str(&after[..out_start]);
            rebuilt.push_str(&escape(&actual));
            rest = &after[out_end..];
        }
        rebuilt.push_str(rest);
        if bless && rebuilt != html {
            std::fs::write(&page, rebuilt).unwrap();
        }
    }
    assert!(samples > 0, "no runnable samples found in site/");
    if !bless {
        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}
