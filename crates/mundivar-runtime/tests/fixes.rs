//! Every fix `mundivar check` offers clears the finding it was offered for,
//! and the fixed program still parses, formats and runs.

use mundivar_runtime::{check_report, fix_source, json::Json, run_source};

fn codes(src: &str) -> Vec<String> {
    match check_report(src, "t.mdv").get("diagnostics") {
        Some(Json::Arr(ds)) => ds
            .iter()
            .filter_map(|d| d.get("code").and_then(Json::as_str).map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn fixed(src: &str) -> String {
    let (text, n) = fix_source(src).unwrap();
    assert!(n > 0, "no fix offered for:\n{src}");
    assert!(
        codes(&text).is_empty(),
        "findings left after fixing:\n{text}\n{:?}",
        codes(&text)
    );
    text
}

#[test]
fn a_misspelt_name_becomes_the_defined_one() {
    let t = fixed("revenue = 3\nshow revenu * 2\n");
    assert_eq!(t, "revenue = 3\nshow revenue * 2\n");
    assert_eq!(run_source(&t, 0).stdout, "6\n");
    let t = fixed("prnt(1)\n");
    assert_eq!(t, "print(1)\n");
    // two equally close names: no guess
    assert_eq!(fix_source("price = 1\nprices = 2\nshow prics\n").unwrap().1, 0);
}

#[test]
fn a_world_gets_the_permission_or_seed_it_needs() {
    let t = fixed("world a:\n    x = 1\nworld b from a:\n    y = read_file(\"f.txt\")\n    r = random()\n");
    assert!(
        t.contains("world b from a:\n    seed 42\n    allow fs_read\n    y = "),
        "{t}"
    );
    let t = fixed("world a:\n    w = write_file(\"o.txt\", 1)\n");
    assert!(t.contains("world a:\n    allow fs_write\n    w = "), "{t}");
}

#[test]
fn a_uses_list_gets_the_missing_effect() {
    let t = fixed("fn roll() = random()\nfn twice() uses none = roll() + 1\n");
    assert!(t.contains("fn twice() uses random = "), "{t}");
    let t = fixed("fn io() uses fs_read, fs_write = random()\n");
    assert!(t.contains("fn io() uses fs_read, fs_write, random = "), "{t}");
    let t = fixed("g = fn() uses fs_read = write_file(\"o.txt\", 1)\n");
    assert!(t.contains("uses fs_read, fs_write = "), "{t}");
}

#[test]
fn an_override_gets_back_its_unit() {
    let src =
        "world a:\n    price = 10 usd\n    n = 2\n    rev = price * n\nworld b from a:\n    price = 9\nshow b.rev\n";
    let t = fixed(src);
    assert!(t.contains("    price = 9 usd\n"), "{t}");
    assert_eq!(run_source(&t, 0).stdout, "18 usd\n");
    let t = fixed("world a:\n    v = 3 [km/h]\nworld b from a:\n    v = 4\n");
    assert!(t.contains("v = 4 [km/h]"), "{t}");
    // a different unit is a decision, not a slip: no fix
    assert_eq!(
        fix_source("world a:\n    p = 10 usd\nworld b from a:\n    p = 9 eur\n")
            .unwrap()
            .1,
        0
    );
}

#[test]
fn fixes_are_reported_in_json_with_positions() {
    let r = check_report("revenue = 3\nshow revenu\n", "t.mdv");
    let Some(Json::Arr(ds)) = r.get("diagnostics") else {
        panic!()
    };
    let f = ds[0].get("fix").expect("a fix");
    assert_eq!(
        f.get("label").and_then(Json::as_str),
        Some("rename `revenu` to `revenue`")
    );
    let e = f.at(&["edits"]).and_then(|e| match e {
        Json::Arr(v) => v.first(),
        _ => None,
    });
    let e = e.unwrap();
    assert_eq!(e.get("line").and_then(Json::as_i64), Some(2));
    assert_eq!(e.get("col").and_then(Json::as_i64), Some(6));
    assert_eq!(e.get("text").and_then(Json::as_str), Some("revenue"));
}

#[test]
fn a_name_only_worlds_define_is_not_a_typo() {
    let src = "rates = 1\nworld a:\n    rate = 2\nshow rate + rates\n";
    let found = mundivar_runtime::fix::check_with_fixes(src, &mundivar_syntax::parse(src).unwrap());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "W0301");
    assert!(found[0].fix.is_none(), "{found:?}");
}
