//! End-to-end tests of the language semantics, through `run_source`.

use aevora_runtime::{run_source, Json, RunOutput};

fn run(src: &str) -> RunOutput {
    run_source(src, 0)
}

fn ok(src: &str) -> String {
    let out = run(src);
    if let Some(e) = &out.error {
        panic!(
            "unexpected error {}: {}\noutput so far:\n{}",
            e.code, e.message, out.stdout
        );
    }
    out.stdout
}

fn err_code(src: &str) -> &'static str {
    match run(src).error {
        Some(d) => d.code,
        None => panic!("expected an error, program succeeded"),
    }
}

const MVP: &str = "\
world baseline { price = 100  quantity = 20  cost = 1200 }
world expansion extends baseline { quantity = 30 }
fn profit(price, quantity, cost) { return price * quantity - cost }
compare profit across { baseline, expansion }
";

#[test]
fn mvp_output_is_exact() {
    let expected = "World: baseline\nProfit: 800\n\nWorld: expansion\nProfit: 1800\n\nChange: +1000\n\nChanged input:\n    quantity: 20 -> 30\n";
    assert_eq!(ok(MVP), expected);
}

#[test]
fn parent_world_is_unchanged_by_child() {
    let src = format!("{MVP}show baseline.quantity\nshow expansion.quantity\nshow baseline.price\n");
    assert!(ok(&src).ends_with("20\n30\n100\n"));
}

#[test]
fn forks_do_not_modify_their_base() {
    let out = ok("world a { x = 1  y = x + 1 }\nb = fork a { x = 10 }\nshow a.y\nshow b.y\nshow a.x\n");
    assert_eq!(out, "2\n11\n1\n");
}

#[test]
fn runs_are_reproducible() {
    let src = "world w { seed 3  r = random() }\nshow w.r\nseed(9)\nshow random()\n";
    let a = run(src);
    let b = run(src);
    assert!(a.error.is_none());
    assert_eq!(a.stdout, b.stdout);
    assert_eq!(a.evidence.pretty(), b.evidence.pretty());
}

#[test]
fn compare_identifies_dependencies_in_evidence() {
    let out = run(MVP);
    let text = out.evidence.pretty();
    for name in [
        "\"price\"",
        "\"quantity\"",
        "\"cost\"",
        "\"baseline\"",
        "\"expansion\"",
        "semantic_id",
    ] {
        assert!(text.contains(name), "evidence lacks {name}:\n{text}");
    }
}

#[test]
fn unchanged_dependencies_are_reused_not_recomputed() {
    let out = run(MVP);
    // `price` and `cost` are identical in `expansion`; their values come from
    // the parent's evaluation instead of being evaluated again.
    assert_eq!(out.stats.inherited_reuses, 2, "{:?}", out.stats);
    // A second compare of the same function and worlds is served from cache.
    let twice = run(&format!("{MVP}compare profit across {{ baseline, expansion }}\n"));
    assert_eq!(twice.stats.target_cache_hits, 2, "{:?}", twice.stats);
    // ...so no function body and no binding is evaluated a second time.
    assert_eq!(
        twice.stats.target_calls - twice.stats.target_cache_hits,
        out.stats.target_calls
    );
    assert_eq!(twice.stats.binding_evaluations, out.stats.binding_evaluations);
}

#[test]
fn reassignment_invalidates_function_cache() {
    let src =
        "world w { x = 2 }\nfn f(x) { return x * k }\nk = 3\ncompare f across { w }\nk = 5\ncompare f across { w }\n";
    let out = ok(src);
    assert!(out.contains("F: 6"), "{out}");
    assert!(out.contains("F: 10"), "{out}");
}

#[test]
fn violated_assumption_is_explicit() {
    let src = "world p { a = 5  b = 9  assume b <= a }\nshow p.b\n";
    let out = run(src);
    let d = out.error.expect("assumption should fail");
    assert_eq!(d.code, "E0401");
    assert!(d.hint.unwrap_or_default().contains("b = 9"));
}

#[test]
fn verify_and_require_failures_have_codes() {
    assert_eq!(err_code("verify 1 + 1 == 3\n"), "E0403");
    assert_eq!(err_code("require { 1 > 0, 2 < 1 }\n"), "E0404");
    let ok_out = run("verify 2 > 1\nrequire { true }\n");
    assert!(ok_out.error.is_none());
}

#[test]
fn checks_are_reported_as_validated_never_proven() {
    let out = run("verify 2 > 1\n");
    let text = out.evidence.pretty();
    assert!(text.contains("runtime_validated"), "{text}");
    assert!(!text.contains("\"proven\""), "{text}");
}

#[test]
fn effects_are_refused_inside_worlds() {
    assert_eq!(
        err_code("world w { r = write_file(\"x.txt\", \"y\") }\nshow w.r\n"),
        "E0601"
    );
    assert_eq!(err_code("world w { r = read_file(\"x.txt\") }\nshow w.r\n"), "E0601");
    assert_eq!(err_code("world w { r = random() }\nshow w.r\n"), "E0601");
    assert_eq!(err_code("world w { t = now() }\nshow w.t\n"), "E0602");
    let out = ok("world w { asof \"2026-01-01\"\n t = now() }\nshow w.t\n");
    assert_eq!(out, "2026-01-01\n");
}

#[test]
fn intervene_pins_value_evaluated_in_parent() {
    let src = "world a { x = 1  y = x * 10 }\nworld b extends a { x = 2  intervene y = 7 }\nworld c extends a { x = 2 }\nshow b.y\nshow c.y\n";
    assert_eq!(ok(src), "7\n20\n");
}

#[test]
fn self_reference_reads_parent_definition() {
    let src = "world a { price = 100 }\nworld b extends a { price = price * 1.1 }\nshow b.price\nshow a.price\n";
    assert_eq!(ok(src), "110\n100\n");
}

#[test]
fn definitions_are_lazy_and_inherited() {
    let src = "world a { base = 10  total = base * 2 }\nworld b extends a { base = 50 }\nshow b.total\n";
    assert_eq!(ok(src), "100\n");
}

#[test]
fn semantic_id_ignores_names_but_not_definitions() {
    let src = "world a { x = 1 }\nworld b { x = 1 }\nworld c { x = 2 }\nshow semantic_id(a) == semantic_id(b)\nshow semantic_id(a) == semantic_id(c)\n";
    assert_eq!(ok(src), "true\nfalse\n");
}

#[test]
fn shapley_contributions_sum_to_total_change() {
    let src = "world a { p = 10  q = 5  c = 3 }\nworld b extends a { p = 12  q = 7  c = 4 }\nmetric m = p * q - c * q\nexplain change m between a and b\n";
    let out = run(src);
    assert!(out.error.is_none());
    let rec = match &out.evidence {
        Json::Obj(fields) => fields
            .iter()
            .find(|(k, _)| k == "records")
            .map(|(_, v)| v.clone())
            .unwrap(),
        _ => panic!(),
    };
    let text = rec.pretty();
    assert!(text.contains("\"causal_claim\": false"), "{text}");
    // before = 35, after = 56; contributions must add up to +21.
    assert!(out.stdout.contains("(+21)"), "{}", out.stdout);
}

#[test]
fn unknown_names_get_a_suggestion() {
    let out = run("quantity = 3\nshow quantiti\n");
    let d = out.error.unwrap();
    assert_eq!(d.code, "E0301");
    assert!(d.hint.unwrap_or_default().contains("quantity"));
}

#[test]
fn invalid_programs_get_understandable_errors() {
    let out = run("world a { x = 1\n");
    let d = out.error.unwrap();
    assert_eq!(d.code, "E0102");
    let text = d.render("world a { x = 1\n", "t.aev");
    assert!(text.contains("t.aev:1:"), "{text}");
    assert_eq!(err_code("world b extends nope { x = 1 }\n"), "E0318");
    assert_eq!(err_code("show 1 / 0\n"), "E0202");
    assert_eq!(err_code("show 9223372036854775807 + 1\n"), "E0201");
}

#[test]
fn cycles_are_detected() {
    assert_eq!(err_code("world a { x = y  y = x }\nshow a.x\n"), "E0310");
}

#[test]
fn deep_recursion_is_an_error_not_a_crash() {
    assert_eq!(err_code("fn f(n) { return f(n + 1) }\nf(0)\n"), "E0330");
}

#[test]
fn closures_lists_and_records() {
    let src = "xs = [3, 1, 2]\nshow sort(xs)\nshow map(xs, fn(x) { return x * 2 })\nr = {a: 1, b: \"t\"}\nshow r.b\nshow sum(filter(xs, fn(x) { return x > 1 }))\nshow xs |> len\n";
    assert_eq!(ok(src), "[1, 2, 3]\n[6, 2, 4]\nt\n5\n3\n");
}

/// Small deterministic generator for the property-style tests below.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, bound: i64) -> i64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as i64).rem_euclid(bound)
    }
}

#[test]
fn property_child_override_never_changes_parent() {
    let mut g = Lcg(42);
    for _ in 0..40 {
        let (a, b, c) = (g.next(1000), g.next(1000), g.next(1000));
        let src = format!(
            "world p {{ a = {a}  b = {b}  s = a + b }}\nworld k extends p {{ a = {c} }}\nshow p.s\nshow k.s\nshow p.s\n"
        );
        assert_eq!(ok(&src), format!("{}\n{}\n{}\n", a + b, c + b, a + b));
    }
}

#[test]
fn property_attribution_is_efficient() {
    let mut g = Lcg(7);
    for _ in 0..15 {
        let v: Vec<i64> = (0..6).map(|_| g.next(50) + 1).collect();
        let src = format!(
            "world a {{ x = {}  y = {}  z = {} }}\nworld b extends a {{ x = {}  y = {}  z = {} }}\nmetric m = x * y + z * x - y\nexplain change m between a and b\n",
            v[0], v[1], v[2], v[3], v[4], v[5]
        );
        let out = ok(&src);
        let before = v[0] * v[1] + v[2] * v[0] - v[1];
        let after = v[3] * v[4] + v[5] * v[3] - v[4];
        let d = after - before;
        let total = if d >= 0 { format!("(+{d})") } else { format!("({d})") };
        assert!(out.contains(&total), "{out}");
        // Sum the printed contributions.
        let sum: f64 = out
            .lines()
            .filter(|l| l.starts_with("    ") && l.contains("(alone:"))
            .map(|l| {
                l.split(':')
                    .nth(1)
                    .unwrap()
                    .split('(')
                    .next()
                    .unwrap()
                    .trim()
                    .parse::<f64>()
                    .unwrap()
            })
            .sum();
        assert!((sum - d as f64).abs() < 1e-6, "sum {sum} vs {d}\n{out}");
    }
}

#[test]
fn unknown_capability_is_rejected() {
    assert_eq!(err_code("world v { allow network }\n"), "E0319");
}

#[test]
fn a_world_definition_has_one_value_per_run() {
    let out = ok("world w { seed 1  r = random() }\nshow w.r == w.r\n");
    assert_eq!(out, "true\n");
}

#[test]
fn effectful_results_are_not_inherited() {
    // `c` inherits `r` unchanged, but `r` performed an effect, so it is
    // evaluated afresh in `c` (with `c`'s own seeded stream).
    let out = run("world p { seed 1  r = random() }\nworld c extends p { seed 2 }\nshow p.r\nshow c.r\n");
    assert!(out.error.is_none());
    assert_eq!(out.stats.inherited_reuses, 0, "{:?}", out.stats);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_ne!(lines[0], lines[1]);
}
