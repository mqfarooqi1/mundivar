//! Every runnable sample on the website (`site/*.html`) is run here, and its
//! printed output must match the `<pre class="out">` block that follows it.
//! Re-record the outputs with `MUNDIVAR_BLESS=1 cargo test -p mundivar-runtime --test site`,
//! then review the diff of `site/` before committing.

use std::path::PathBuf;

const CODE: &str = "<pre class=\"mdv\" data-run>";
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

/// What a reader would see from `mundivar run`: the output, then the error
/// line if the program stops with one.
fn printed(src: &str) -> String {
    let out = mundivar_runtime::run_source(src, 0);
    let mut s = out.stdout;
    if let Some(e) = out.error {
        s.push_str(&format!("error[{}]: {}\n", e.code, e.message));
    }
    s
}

#[test]
fn every_site_sample_prints_what_the_page_shows() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site");
    let bless = std::env::var("MUNDIVAR_BLESS").is_ok();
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
        // samples shown without output must still be valid Mundivar
        let mut rest_all = html.as_str();
        while let Some(i) = rest_all.find("<pre class=\"mdv\">") {
            let start = i + "<pre class=\"mdv\">".len();
            let end = start + rest_all[start..].find(END).expect("closed code block");
            let src = unescape(&rest_all[start..end]);
            if let Err(e) = mundivar_syntax::parse(&src) {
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

/// The site's pages in menu order, with the name the search shows.
const PAGES: &[(&str, &str)] = &[
    ("index.html", "Overview"),
    ("learn.html", "Learn"),
    ("playground.html", "Playground"),
    ("style.html", "Writing style"),
    ("reference.html", "Reference"),
    ("ai.html", "For AI agents"),
    ("roadmap.html", "Roadmap"),
];

/// Examples the playground offers: those that read or write no files,
/// because a browser page has none.
fn playground_examples(root: &std::path::Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(root.join("examples"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("mdv"))
        .map(|p| {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            (name, std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n"))
        })
        .filter(|(_, src)| {
            ![
                "load_csv",
                "load_json",
                "read_file",
                "load_world",
                "write_file",
                "publish ",
            ]
            .iter()
            .any(|f| src.contains(f))
        })
        .collect();
    out.sort();
    // the first example the playground opens with
    if let Some(i) = out.iter().position(|(n, _)| n == "mvp_profit") {
        let mvp = out.remove(i);
        out.insert(0, mvp);
    }
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    unescape(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every `<h2 id>` and `<h3 id>` of a page, as (id, text).
fn headings(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for tag in ["<h2 ", "<h3 "] {
        let mut rest = html;
        while let Some(i) = rest.find(tag) {
            let open_end = i + rest[i..].find('>').unwrap();
            let attrs = &rest[i..open_end];
            let close = open_end + rest[open_end..].find("</h").unwrap();
            if let Some(a) = attrs.find("id=\"") {
                let id = &attrs[a + 4..];
                let id = &id[..id.find('"').unwrap()];
                out.push((id.to_string(), strip_tags(&rest[open_end + 1..close])));
            }
            rest = &rest[close..];
        }
    }
    let pos = |id: &str| html.find(&format!("id=\"{id}\"")).unwrap();
    out.sort_by_key(|(id, _)| pos(id));
    out
}

/// `site/generated.js` holds the search index and the playground's
/// examples. It is written by `MUNDIVAR_BLESS=1 cargo test -p mundivar-runtime
/// --test site` and must match the pages and examples it is built from.
#[test]
fn generated_js_matches_the_pages_and_examples() {
    use mundivar_runtime::Json;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let site = root.join("site");
    let mut index = Vec::new();
    for (page, name) in PAGES {
        let html = std::fs::read_to_string(site.join(page))
            .unwrap_or_else(|_| panic!("site/{page} is missing"))
            .replace("\r\n", "\n");
        let h1 = html.find("<h1").map(|i| {
            let s = i + html[i..].find('>').unwrap() + 1;
            strip_tags(&html[s..s + html[s..].find("</h1>").unwrap()])
        });
        index.push(Json::Arr(vec![
            Json::str(*page),
            Json::str(*name),
            Json::str("Page"),
            Json::str(h1.unwrap_or_default()),
        ]));
        for (id, text) in headings(&html) {
            index.push(Json::Arr(vec![
                Json::str(format!("{page}#{id}")),
                Json::str(text),
                Json::str(*name),
            ]));
        }
    }
    let examples = playground_examples(&root)
        .into_iter()
        .map(|(n, s)| Json::Arr(vec![Json::str(n), Json::str(s)]))
        .collect();
    let text = format!(
        "// Generated by crates/mundivar-runtime/tests/site.rs from the pages and\n\
         // examples/; re-record with MUNDIVAR_BLESS=1 cargo test -p mundivar-runtime --test site.\n\
         window.MUNDIVAR_INDEX = {};\nwindow.MUNDIVAR_EXAMPLES = {};\n",
        Json::Arr(index).compact(),
        Json::Arr(examples).compact()
    );
    let path = site.join("generated.js");
    let current = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    if std::env::var("MUNDIVAR_BLESS").is_ok() {
        if current != text {
            std::fs::write(&path, &text).unwrap();
        }
    } else {
        assert!(
            current == text,
            "site/generated.js is out of date: re-record it with MUNDIVAR_BLESS=1"
        );
    }
}

/// Every link from one page of the site to another, or to a section of
/// one, leads somewhere that exists.
#[test]
fn links_between_pages_resolve() {
    let site = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site");
    let mut broken = Vec::new();
    for (page, _) in PAGES {
        let html = std::fs::read_to_string(site.join(page)).unwrap();
        let mut rest = html.as_str();
        while let Some(i) = rest.find("href=\"") {
            let start = i + 6;
            let end = start + rest[start..].find('"').unwrap();
            let href = &rest[start..end];
            rest = &rest[end..];
            if href.contains("://") || href.starts_with("mailto:") {
                continue;
            }
            let (file, frag) = href.split_once('#').unwrap_or((href, ""));
            let file = if file.is_empty() { *page } else { file };
            let Ok(target) = std::fs::read_to_string(site.join(file)) else {
                broken.push(format!("{page}: {href} (no such file)"));
                continue;
            };
            if !frag.is_empty() && !frag.contains('=') && !target.contains(&format!("id=\"{frag}\"")) {
                broken.push(format!("{page}: {href} (no such section)"));
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Codes written as `X0000` in `text`, with ranges such as `E0101–E0112`
/// filled in.
fn codes(text: &str, ranges: bool) -> std::collections::BTreeSet<String> {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| -> Option<(char, u32)> {
        let w = c.get(i..i + 5)?;
        let more = c.get(i + 5).is_some_and(char::is_ascii_digit);
        let code = matches!(w[0], 'E' | 'W') && w[1] == '0' && !more;
        let digits: String = w[1..].iter().collect();
        if code {
            Some((w[0], digits.parse().ok()?))
        } else {
            None
        }
    };
    let mut found = std::collections::BTreeSet::new();
    for i in 0..c.len() {
        let Some((kind, first)) = at(i) else { continue };
        let last = match at(i + 6) {
            Some((k, n)) if ranges && c[i + 5] == '–' && k == kind => n,
            _ => first,
        };
        found.extend((first..=last).map(|n| format!("{kind}{n:04}")));
    }
    found
}

/// Every error and warning code in the source is in the specification and in
/// the site's reference page, by itself or inside a range.
#[test]
fn every_code_is_documented() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut used = std::collections::BTreeSet::new();
    for krate in std::fs::read_dir(root.join("crates")).unwrap() {
        let Ok(files) = std::fs::read_dir(krate.unwrap().path().join("src")) else {
            continue;
        };
        for f in files.map(|f| f.unwrap().path()) {
            if f.extension().is_some_and(|x| x == "rs") {
                // a code in quotes is one the program can print
                for quoted in std::fs::read_to_string(&f).unwrap().split('"') {
                    if quoted.len() == 5 {
                        used.extend(codes(quoted, false));
                    }
                }
            }
        }
    }
    assert!(used.len() > 100, "only {} codes found in the source", used.len());
    for page in ["LANGUAGE_SPECIFICATION.md", "site/reference.html"] {
        let listed = codes(&std::fs::read_to_string(root.join(page)).unwrap(), true);
        let missing: Vec<_> = used.difference(&listed).collect();
        assert!(missing.is_empty(), "{page} does not list {missing:?}");
    }
}
