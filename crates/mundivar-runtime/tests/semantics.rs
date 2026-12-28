//! End-to-end tests of the language semantics, through `run_source`.

use mundivar_runtime::{run_source, Json, RunOutput};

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
world baseline:
    price = 100
    quantity = 20
    cost = 1200

world expansion from baseline:
    quantity = 30

fn profit(price, quantity, cost) = price * quantity - cost

compare profit across baseline, expansion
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
    let out = ok("world a:\n    x = 1\n    y = x + 1\nb = a with x = 10\nshow a.y\nshow b.y\nshow a.x\n");
    assert_eq!(out, "2\n11\n1\n");
}

#[test]
fn runs_are_reproducible() {
    let src = "world w:\n    seed 3\n    r = random()\nshow w.r\nseed(9)\nshow random()\n";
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
    let twice = run(&format!("{MVP}compare profit across baseline, expansion\n"));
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
    let src = "world w:\n    x = 2\nfn f(x) = x * k\nk = 3\ncompare f across w\nk = 5\ncompare f across w\n";
    let out = ok(src);
    assert!(out.contains("F: 6"), "{out}");
    assert!(out.contains("F: 10"), "{out}");
}

#[test]
fn violated_assumption_is_explicit() {
    let src = "world p:\n    a = 5\n    b = 9\n    assume b <= a\nshow p.b\n";
    let out = run(src);
    let d = out.error.expect("assumption should fail");
    assert_eq!(d.code, "E0401");
    assert!(d.hint.unwrap_or_default().contains("b = 9"));
}

#[test]
fn verify_and_require_failures_have_codes() {
    assert_eq!(err_code("verify 1 + 1 == 3\n"), "E0403");
    assert_eq!(err_code("require:\n    1 > 0\n    2 < 1\n"), "E0404");
    let ok_out = run("verify 2 > 1\nrequire: true\n");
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
        err_code("world w:\n    r = write_file(\"x.txt\", \"y\")\nshow w.r\n"),
        "E0601"
    );
    assert_eq!(err_code("world w:\n    r = read_file(\"x.txt\")\nshow w.r\n"), "E0601");
    assert_eq!(err_code("world w:\n    r = random()\nshow w.r\n"), "E0601");
    assert_eq!(err_code("world w:\n    t = now()\nshow w.t\n"), "E0602");
    let out = ok("world w:\n    asof \"2026-01-01\"\n    t = now()\nshow w.t\n");
    assert_eq!(out, "2026-01-01\n");
}

#[test]
fn do_pins_value_evaluated_in_parent() {
    let src = "world a:\n    x = 1\n    y = x * 10\nworld b from a:\n    x = 2\n    do y = 7\nworld c from a:\n    x = 2\nshow b.y\nshow c.y\n";
    assert_eq!(ok(src), "7\n20\n");
}

#[test]
fn self_reference_reads_parent_definition() {
    let src = "world a:\n    price = 100\nworld b from a:\n    price = price * 1.1\nshow b.price\nshow a.price\n";
    assert_eq!(ok(src), "110\n100\n");
}

#[test]
fn definitions_are_lazy_and_inherited() {
    let src = "world a:\n    base = 10\n    total = base * 2\nworld b from a:\n    base = 50\nshow b.total\n";
    assert_eq!(ok(src), "100\n");
}

#[test]
fn semantic_id_ignores_names_but_not_definitions() {
    let src = "world a: x = 1\nworld b: x = 1\nworld c: x = 2\nshow semantic_id(a) == semantic_id(b)\nshow semantic_id(a) == semantic_id(c)\n";
    assert_eq!(ok(src), "true\nfalse\n");
}

#[test]
fn shapley_contributions_sum_to_total_change() {
    let src = "world a:\n    p = 10\n    q = 5\n    c = 3\nworld b from a:\n    p = 12\n    q = 7\n    c = 4\nmetric m = p * q - c * q\nexplain m from a to b\n";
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
    let out = run("x = f(1,\n");
    let d = out.error.unwrap();
    assert_eq!(d.code, "E0102");
    let text = d.render("x = f(1,\n", "t.mdv");
    assert!(text.contains("t.mdv:1:"), "{text}");
    assert_eq!(err_code("world b from nope:\n    x = 1\n"), "E0318");
    assert_eq!(err_code("world a {\n"), "E0101");
    assert_eq!(err_code("show 1 / 0\n"), "E0202");
    assert_eq!(err_code("show 9223372036854775807 + 1\n"), "E0201");
}

#[test]
fn cycles_are_detected() {
    assert_eq!(err_code("world a:\n    x = y\n    y = x\nshow a.x\n"), "E0310");
}

#[test]
fn deep_recursion_is_an_error_not_a_crash() {
    assert_eq!(err_code("fn f(n) = f(n + 1)\nf(0)\n"), "E0330");
}

#[test]
fn closures_lists_and_records() {
    let src = "xs = [3, 1, 2]\nshow sort(xs)\nshow map(xs, x => x * 2)\nr = {a: 1, b: \"t\"}\nshow r.b\nshow sum(filter(xs, fn(x) = x > 1))\nshow xs |> len\n";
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
            "world p:\n    a = {a}\n    b = {b}\n    s = a + b\nworld k from p:\n    a = {c}\nshow p.s\nshow k.s\nshow p.s\n"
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
            "world a:\n    x = {}\n    y = {}\n    z = {}\nworld b from a:\n    x = {}\n    y = {}\n    z = {}\nmetric m = x * y + z * x - y\nexplain m from a to b\n",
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
    assert_eq!(err_code("world v: allow network\n"), "E0319");
}

#[test]
fn a_world_definition_has_one_value_per_run() {
    let out = ok("world w:\n    seed 1\n    r = random()\nshow w.r == w.r\n");
    assert_eq!(out, "true\n");
}

#[test]
fn effectful_results_are_not_inherited() {
    // `c` inherits `r` unchanged, but `r` performed an effect, so it is
    // evaluated afresh in `c` (with `c`'s own seeded stream).
    let out = run("world p:\n    seed 1\n    r = random()\nworld c from p: seed 2\nshow p.r\nshow c.r\n");
    assert!(out.error.is_none());
    assert_eq!(out.stats.inherited_reuses, 0, "{:?}", out.stats);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_ne!(lines[0], lines[1]);
}

// ------------------------------------------------------------ Mundivar 0.2

#[test]
fn one_line_worlds_with_with() {
    let src =
        format!("{MVP}bigger = baseline with quantity = 40, price = 90\ncompare profit across baseline, bigger\n");
    let out = ok(&src);
    assert!(out.contains("Profit: 2400"), "{out}");
}

#[test]
fn eval_at_a_world() {
    assert_eq!(
        ok(&format!("{MVP}show quantity at expansion\n")).lines().last(),
        Some("30")
    );
}

#[test]
fn power_percent_and_if_expressions() {
    assert_eq!(
        ok("show 2 ^ 10\nshow 2 ^ 3 ^ 2\nshow -2 ^ 2\nshow 15%\nshow if 3 > 2 then \"a\" else \"b\"\n"),
        "1024\n512\n-4\n0.15\na\n"
    );
    assert_eq!(err_code("show (-8) ^ 0.5\n"), "E0209");
}

#[test]
fn string_interpolation() {
    assert_eq!(
        ok("p = 800\nshow \"profit is {p + 1}, braces {{}}\"\n"),
        "profit is 801, braces {}\n"
    );
}

#[test]
fn units_are_checked_and_combined() {
    assert_eq!(
        ok("show 3 m * 4 m\nshow 10 usd + 5 usd\nshow 9 [m/s^2] * 2 s\nshow (6 usd) / (2 usd)\n"),
        "12 m^2\n15 usd\n18 m/s\n3\n"
    );
    assert_eq!(err_code("show 1 usd + 1 eur\n"), "E0210");
    assert_eq!(err_code("show 1 usd + 1\n"), "E0210");
    assert_eq!(err_code("show (2 m) ^ 0.5\n"), "E0211");
    assert_eq!(ok("show 2 usd < 3 usd\nshow 2 usd == 2 eur\n"), "true\nfalse\n");
    assert_eq!(
        ok("show sum([1 usd, 2 usd])\nshow unit(4 [kg*m/s^2])\nshow magnitude(7 kg)\n"),
        "3 usd\nkg*m/s^2\n7\n"
    );
}

#[test]
fn uncertainty_propagates_and_is_reproducible() {
    let src = "x = 100 +- 10\ny = x * 2\nshow round(mean(y))\nshow round(sd(y))\nshow prob(x > 100) > 0.4 and prob(x > 100) < 0.6\n";
    let a = ok(src);
    assert_eq!(a, ok(src));
    assert_eq!(a, "200\n20\ntrue\n");
    assert_eq!(err_code("x = 1 +- 1\nif x > 0:\n    show 1\n"), "E0212");
}

#[test]
fn common_random_numbers_across_worlds() {
    // `noise` is inherited unchanged, so both worlds see the same samples
    // and the difference is exact, with no sampling noise.
    let src = "world a:\n    noise = 0 +- 50\n    v = 100 + noise\nworld b from a: v = 130 + noise\nshow round(sd(b.v - a.v), 9)\nshow round(mean(b.v - a.v), 9)\n";
    assert_eq!(ok(src), "0\n30\n");
}

#[test]
fn distributions_with_units() {
    let out = ok("d = normal(100 usd, 5 usd)\nshow unit(d)\nshow round(magnitude(mean(d)))\n");
    assert_eq!(out, "usd\n100\n");
    assert_eq!(err_code("show normal(1 usd, 1 eur)\n"), "E0210");
    assert_eq!(err_code("show uniform(5, 1)\n"), "E0214");
}

#[test]
fn queries_filter_select_order_limit() {
    let src = "rows = [{n: \"a\", v: 3}, {n: \"b\", v: 9}, {n: \"c\", v: 6}]\nshow from rows where v > 3 select n, w = v * 2 order by w desc\nshow from rows order by v limit 1\n";
    assert_eq!(ok(src), "[{n: \"b\", w: 18}, {n: \"c\", w: 12}]\n[{n: \"a\", v: 3}]\n");
}

#[test]
fn queries_group_by() {
    let src = "rows = [{k: 1, v: 2}, {k: 2, v: 5}, {k: 1, v: 4}]\nshow from rows group by k select k, total = sum(v), n = len(rows) order by total desc\n";
    assert_eq!(ok(src), "[{k: 1, n: 2, total: 6}, {k: 2, n: 1, total: 5}]\n");
    assert_eq!(err_code("show from 3 select x\n"), "E0360");
    assert_eq!(err_code("show from [{a: 1}] group by b select b\n"), "E0361");
}

#[test]
fn sensitivity_ranks_inputs_by_swing() {
    let src = format!("{MVP}sensitivity profit in baseline by 10%\n");
    let out = ok(&src);
    let tail: Vec<&str> = out.lines().skip_while(|l| !l.starts_with("Sensitivity")).collect();
    assert_eq!(tail[1], "Base: 800");
    assert!(
        tail[2].trim_start().starts_with("price") && tail[2].ends_with("swing 400"),
        "{out}"
    );
    assert!(
        tail[4].trim_start().starts_with("cost") && tail[4].ends_with("swing 240"),
        "{out}"
    );
}

#[test]
fn merge_combines_independent_changes_and_refuses_conflicts() {
    let base = "world p:\n    a = 1\n    b = 2\n    s = a + b\nx = p with a = 10\ny = p with b = 20\n";
    assert_eq!(ok(&format!("{base}m = merge(x, y)\nshow m.s\nshow p.s\n")), "30\n3\n");
    assert_eq!(
        ok(&format!(
            "{base}m = merge(x, y)\nn = merge(y, x)\nshow m.s == n.s and m.a == n.a and m.b == n.b\n"
        )),
        "true\n"
    );
    assert_eq!(err_code(&format!("{base}z = p with a = 5\nm = merge(x, z)\n")), "E0350");
}

#[test]
fn uncertain_compare_reports_probability_of_increase() {
    let src = "world a:\n    d = 100 +- 10\n    r = d * 2\nworld b from a: r = d * 3\ncompare r across a, b\n";
    let out = ok(src);
    assert!(out.contains("P(increase) = 1"), "{out}");
}

#[test]
fn crlf_and_lf_sources_give_identical_results_and_evidence() {
    let lf = "world a:\n    d = 100 +- 10\n    u = uniform(1, 2)\n    r = d * u\ncompare r across a\nshow sd(a.r)\n";
    let crlf = lf.replace('\n', "\r\n");
    let (x, y) = (run(lf), run(&crlf));
    assert!(x.error.is_none() && y.error.is_none());
    assert_eq!(x.stdout, y.stdout);
    assert_eq!(x.evidence.pretty(), y.evidence.pretty());
}

#[test]
fn static_warnings_match_runtime_errors() {
    // Each program draws exactly one warning from `mundivar check`; running it
    // must fail with the runtime error that the warning predicts.
    let cases = [
        (
            "world b:\n    p = 100 usd\n    c = 55 usd\n    m = p - c\nworld eu from b:\n    c = 50 eur\nshow eu.m\n",
            "W0210",
            "E0210",
        ),
        ("x = 3 usd\nshow x > 3\n", "W0210", "E0210"),
        ("d = 10 +- 2 usd\n", "W0210", "E0210"),
        ("a = (3 m) ^ (2 s)\n", "W0211", "E0211"),
        ("v = normal(1 m, 2 s)\n", "W0210", "E0210"),
        (
            "d = normal(100, 10)\np = correlate(d, uniform(8 usd, 12 usd), 0.5)\nshow p + 1\n",
            "W0210",
            "E0210",
        ),
        ("fn f(x) = x + 1\nshow f(2 usd)\n", "W0210", "E0210"),
        (
            "world a:\n    p = 1\nfn f(p, q) = p + q\ncompare f across a\n",
            "W0311",
            "E0311",
        ),
        ("unit km = 1000 m\nshow 3 s as km\n", "W0216", "E0216"),
        (
            "fn net(p, c):\n    g = p - c\n    return g\nshow net(1 usd, 1 eur)\n",
            "W0210",
            "E0210",
        ),
        ("double = x => x * 2\nshow double(3 usd) + 1 eur\n", "W0210", "E0210"),
        (
            "fn t(p) = p * 1.2\nshow sum(map([1 usd, 2 usd], t)) + 1 eur\n",
            "W0210",
            "E0210",
        ),
        ("show reduce([1 usd], 0 eur, (a, x) => a + x)\n", "W0210", "E0210"),
        (
            "show mean(filter([1 usd, 3 usd], p => p > 2 usd)) + 1 eur\n",
            "W0210",
            "E0210",
        ),
        ("show [1 usd, 2 usd][1] + 1 eur\n", "W0210", "E0210"),
        (
            "fn s(xs, k):\n    return map(xs, x => x * k)\nshow s([1 usd], 2 m)[0] + 1 usd\n",
            "W0210",
            "E0210",
        ),
        ("d = 10 usd +- 1 usd\nshow quantile(d, 0.5) + 1 eur\n", "W0210", "E0210"),
        ("show max(1 usd, 3 usd) + 1 eur\n", "W0210", "E0210"),
        ("fn f(d: m) = d\nshow f(3 s)\n", "W0217", "E0217"),
        ("fn f(d: m) = d\nshow f(3)\n", "W0217", "E0217"),
        ("fn f(d: m) -> s = d\nshow f(3 m)\n", "W0217", "E0217"),
        ("fn f(d: m) -> m = d * 2\nshow f(3 m) + 1 usd\n", "W0210", "E0210"),
        ("fn f(a: 'u, b: 'u) = a\nshow f(1 m, 1 s)\n", "W0217", "E0217"),
        ("fn f(x: 'u) -> 'u = x * x\nshow f(2 m)\n", "W0217", "E0217"),
        (
            "fn f(t: 'u, d: s) -> ['u/s] = t / d\nshow f(4 usd, 2 s) + 1 [m/s]\n",
            "W0210",
            "E0210",
        ),
        ("fn f(a, b) = a + b\nshow f(1)\n", "W0321", "E0321"),
        ("g = x => x * 2\nshow g(1, 2)\n", "W0321", "E0321"),
        ("show len([1], 2)\n", "W0321", "E0321"),
        ("show max()\n", "W0321", "E0321"),
        ("world w:\n    x = sqrt()\nshow w.x\n", "W0321", "E0321"),
        ("world b:\n    x = random()\nshow b.x\n", "W0601", "E0601"),
        ("name = \"Ann\"\nshow name + 3\n", "W0205", "E0205"),
        ("fn roll() uses none = random()\nshow roll()\n", "W0604", "E0604"),
        ("fn load(p) uses random = read_file(p)\nshow load(\"x.txt\")\n", "W0604", "E0604"),
        (
            "fn stamp() uses none = now()\nworld a:\n    asof \"2026-01-01\"\n    t = stamp()\nshow a.t\n",
            "W0604",
            "E0604",
        ),
        (
            "fn inner() uses none = random()\nfn outer() uses random = inner() + 1\nshow outer()\n",
            "W0604",
            "E0604",
        ),
        ("show \"ab\" * 2\n", "W0205", "E0205"),
        ("show [1] + 2\n", "W0205", "E0205"),
        ("show -\"a\"\n", "W0205", "E0205"),
        ("n = 4\nshow \"id {n}\" - 1\n", "W0205", "E0205"),
        ("show \"a\" < 2\n", "W0206", "E0206"),
        ("show [1] < [2]\n", "W0206", "E0206"),
        ("n = 3\nif n:\n    show 1\n", "W0203", "E0203"),
        ("show not 3\n", "W0203", "E0203"),
        ("fn f(s) = s + 1\nshow f(\"a\")\n", "W0205", "E0205"),
        ("for i in 5:\n    show i\n", "W0204", "E0204"),
        (
            "world a:\n    f = fn() = random()\n    x = f()\nshow a.x\n",
            "W0601",
            "E0601",
        ),
        ("metric m = random()\nworld a:\n    x = m + 1\nshow a.x\n", "W0601", "E0601"),
        ("world a:\n    y = 1\nshow random() at a\n", "W0601", "E0601"),
        ("metric m = random()\nworld a:\n    y = 1\nshow a.m\n", "W0601", "E0601"),
        (
            "metric m = random()\nworld a:\n    y = 1\nworld b from a:\n    y = 2\ncompare m across a, b\n",
            "W0601",
            "E0601",
        ),
        (
            "fn load() = read_file(\"none.txt\")\nworld a:\n    y = 1\nworld b from a:\n    y = 2\ncompare load across a, b\n",
            "W0601",
            "E0601",
        ),
        (
            "world a:\n    y = 1\n    t = y * now()\nsensitivity t in a\n",
            "W0602",
            "E0602",
        ),
        (
            "fn noisy() = random()\nworld b:\n    x = noisy()\nshow b.x\n",
            "W0601",
            "E0601",
        ),
        ("world b:\n    t = now()\nshow b.t\n", "W0602", "E0602"),
        (
            "fn load(p) = read_file(p)\nworld b:\n    s = load(\"none.txt\")\nshow b.s\n",
            "W0601",
            "E0601",
        ),
        (
            "world b:\n    w = write_file(\"none-written.txt\", 1)\nshow b.w\n",
            "W0601",
            "E0601",
        ),
        ("x = normal(5, 1)\nif x > 4:\n    print(1)\n", "W0203", "E0212"),
        ("x = normal(5, 1)\nif x > -1000:\n    print(1)\n", "W0203", "E0212"),
        ("x = 5 +- 1\nshow (x > 4) and true\n", "W0203", "E0212"),
        ("x = 5 +- 1\nshow not (x > 4)\n", "W0203", "E0203"),
        ("x = 5 +- 1\nwhile x > 4:\n    break\n", "W0203", "E0212"),
        ("x = 5 +- 1\nshow filter([1], y => y > x)\n", "W0203", "E0203"),
        ("x = normal(5, 1)\nshow round(x * 2, 1)\n", "W0207", "E0207"),
        ("mu = normal(5 usd, 1 usd)\nshow normal(mu, 1 usd)\n", "W0207", "E0207"),
        ("show (5 +- 1) +- 1\n", "W0207", "E0207"),
        ("show prob(normal(5, 1))\n", "W0207", "E0207"),
        ("show mean(5)\n", "W0207", "E0207"),
        ("show samples(5)\n", "W0207", "E0207"),
        ("show corr(1, normal(5, 1))\n", "W0207", "E0207"),
        ("x = normal(5, 1)\nshow max(x, 2)\n", "W0206", "E0206"),
        ("x = normal(5, 1)\nshow sort([x, x])\n", "W0206", "E0206"),
        ("x = normal(5, 1)\nshow x == \"a\"\n", "W0205", "E0205"),
        ("n = 3\nshow true * n\n", "W0205", "E0205"),
        ("world a:\n    x = 5 +- 1\n    y = if x > 4 then 1 else 2\nshow a.y\n", "W0203", "E0212"),
        ("show [1 usd][0] + ([2 usd] + [3 usd])[0] + 1\n", "W0210", "E0210"),
        ("fn f(p) = p * [1, 1]\nfor i in range(2):\n    print(f(i))\n", "W0205", "E0205"),
        ("for i in range(2):\n    print({k: 1} + i)\n", "W0205", "E0205"),
        ("for i in range(2):\n    print([1] < i)\n", "W0206", "E0206"),
        ("show true and 1\n", "W0203", "E0203"),
        ("show sum([\"a\", \"b\"])\n", "W0207", "E0207"),
        ("show sum([1], \"a\")\n", "W0207", "E0207"),
        ("show sum([1], true)\n", "W0207", "E0207"),
        ("show sum([1 usd], 0)\n", "W0210", "E0210"),
        ("xs = [1 usd, 2 usd]\nshow sum(xs, 0 eur)\n", "W0210", "E0210"),
        ("show sum([], 0 usd) + 1\n", "W0210", "E0210"),
        ("show sum([1], 0, 0)\n", "W0321", "E0321"),
        ("show sum([true, 2])\n", "W0207", "E0207"),
        ("xs = [\"a\", \"b\"]\nshow mean(xs)\n", "W0207", "E0207"),
        ("show true * 3\n", "W0205", "E0205"),
        ("show true + true\n", "W0205", "E0205"),
        ("show -true\n", "W0205", "E0205"),
        ("show {k: 1} + {k: 2}\n", "W0205", "E0205"),
        ("show (1 == 1) < 2\n", "W0206", "E0206"),
        ("show {k: 1} < {k: 2}\n", "W0206", "E0206"),
        ("show max(true, 1)\n", "W0206", "E0206"),
        ("for i in true:\n    print(i)\n", "W0204", "E0204"),
        ("show 1 and true\n", "W0203", "E0203"),
        ("if {k: 1}:\n    print(1)\n", "W0203", "E0203"),
        ("show abs(true)\n", "W0207", "E0207"),
        ("show sum({k: 1})\n", "W0207", "E0207"),
        ("show 1 +- \"a\"\n", "W0207", "E0207"),
        ("r = {cost: 3 usd}\nshow r.cost + 1\n", "W0210", "E0210"),
        ("rs = [{cost: 3 usd}, {cost: 4 usd}]\nshow sum(rs.cost) + 1\n", "W0210", "E0210"),
        ("r = {cost: 3}\nshow r.price\n", "W0322", "E0322"),
        ("world a:\n    r = {cost: 3}\n    y = r[\"price\"]\nshow a.y\n", "W0322", "E0322"),
        ("n = 3\nshow n.price\n", "W0323", "E0323"),
        ("show {k: 1}[0]\n", "W0324", "E0324"),
        ("show true[0]\n", "W0324", "E0324"),
        ("n = 4 usd\nshow n[0]\n", "W0324", "E0324"),
        ("fn f(d: m) = d\nshow f(\"a\")\n", "W0217", "E0217"),
        ("fn f(d) -> m = d\nshow f(true)\n", "W0217", "E0217"),
        ("show sqrt(4 usd)\n", "W0207", "E0207"),
        ("show round(1.234 usd, 2)\n", "W0207", "E0207"),
        ("fn f(x) = abs(x)\nworld a:\n    y = f(2 usd)\nshow a.y\n", "W0207", "E0207"),
        ("show sum(3)\n", "W0207", "E0207"),
        ("show map(3, x => x)\n", "W0207", "E0207"),
        ("show max(3)\n", "W0207", "E0207"),
        ("show quantile([1, 2], 5 usd)\n", "W0207", "E0207"),
        ("show join([\"a\"], 1)\n", "W0207", "E0207"),
        ("show sd([1 usd, 2 usd])\n", "W0207", "E0207"),
        ("show max(1, [2])\n", "W0206", "E0206"),
        ("show min(3 usd, 8)\n", "W0206", "E0206"),
        ("show min(3 usd, 8 eur)\n", "W0210", "E0210"),
        ("show sum([1 usd, 2 usd, 3 eur])\n", "W0210", "E0210"),
        ("show sum([1 usd, 2])\n", "W0210", "E0210"),
        ("show max([1 usd, 2])\n", "W0206", "E0206"),
        ("show max(\"a\", 1)\n", "W0206", "E0206"),
        ("show sqrt(4) + 1 usd\n", "W0210", "E0210"),
        ("show str(1) + 1\n", "W0205", "E0205"),
        ("show range(3) + 1\n", "W0205", "E0205"),
        ("show y + 1\n", "W0301", "E0301"),
        ("world a:\n    rate = 2\nshow rate\n", "W0301", "E0301"),
        (
            "fn f(p) = p + rate\nworld a:\n    rate = 1 usd\n    cost = f(2 usd)\nshow a.cost\n",
            "W0301",
            "E0301",
        ),
        ("show 7 usd // 2 usd + 1 usd\n", "W0210", "E0210"),
        ("world a:\n    p = 1\nk = 3\ncompare p across a, k\n", "W0312", "E0317"),
        ("k = 3\npublish k to \"f.json\"\n", "W0312", "E0317"),
    ];
    for (src, warning, error) in cases {
        let found: Vec<&str> = mundivar_runtime::check::check(&mundivar_syntax::parse(src).unwrap())
            .iter()
            .map(|d| d.code)
            // W0313 (an override changing its type) is a world-type rule,
            // not a prediction of a runtime error; W0219, the other warning
            // left out here, flags a signature that fails only for some units
            .filter(|c| *c != "W0313")
            .collect();
        assert_eq!(found, vec![warning], "{src}");
        assert_eq!(err_code(src), error, "{src}");
    }
}

#[test]
fn declared_units_convert() {
    let src = "unit km = 1000 m\nunit h = 3600 s\nunit dozen = 12\nworld trip:\n    distance = 42 km + 195 m\n    time = 2 h + 1500 s\nshow trip.distance\nshow trip.distance as km\nshow trip.distance / trip.time as [km/h]\nshow (3 km) ^ 2 as [m^2]\nshow 2 dozen\nshow 1.5 km == 1500 m\n";
    assert_eq!(ok(src), "42195 m\n42.195\n17.46\n9000000\n24\ntrue\n");
    // distributions scale too
    assert_eq!(
        ok("unit km = 1000 m\nx = 10 km +- 1 km\nshow round(mean(x as km), 1)\n"),
        "10\n"
    );
    assert_eq!(err_code("unit km = 1000 m\nshow 3 s as km\n"), "E0216");
    assert_eq!(err_code("unit km = -5 m\n"), "E0215");
    assert_eq!(err_code("unit km = 1000 m\nunit km = 1 m\n"), "E0215");
    assert_eq!(err_code("unit bad = \"x\"\n"), "E0215");
}

#[test]
fn show_in_a_chosen_unit() {
    let src = "unit km = 1000 m\nunit h = 3600 s\nd = 42 km + 195 m\nshow d in km\nshow d / (3 h) in [km/h]\n";
    assert_eq!(ok(src), "42.195 km\n14.065 km/h\n");
    assert_eq!(err_code("unit km = 1000 m\nshow 3 s in km\n"), "E0216");
}

/// A fresh file path in the system temporary directory.
fn temp_path(tag: &str) -> String {
    let dir = std::env::temp_dir().join(format!("mundivar-test-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("world.json").to_string_lossy().replace('\\', "/")
}

#[test]
fn published_worlds_reload_with_identical_results() {
    let path = temp_path("roundtrip");
    let publisher = format!(
        "unit k = 1000 usd\nfn margin(p, c) = p - c\nworld base:\n    price = 100 usd\n    cost = 55 usd\n    demand = 20_000 +- 3_000\n    tags = [\"a\", {{x: 1.0}}]\n    profit = margin(price, cost) * demand - 600 k\n    assume price > cost\nworld plan from base:\n    price = price * 1.1\n    do cost = cost + 2 usd\n    do noise = uniform(0, 1)\n    allow fs_read\n    seed 7\nshow plan.profit\nshow mean(plan.noise)\nshow plan.tags\nshow semantic_id(plan)\npublish plan to \"{path}\"\n"
    );
    let first = ok(&publisher);
    let loader = format!(
        "fn margin(p, c) = p - c\nworld plan = load_world(\"{path}\", true)\nshow plan.profit\nshow mean(plan.noise)\nshow plan.tags\nshow semantic_id(plan)\nshow plan\n"
    );
    let second = ok(&loader);
    let lines: Vec<&str> = first.lines().collect();
    assert_eq!(
        second,
        format!("{}\n{}\n{}\n{}\n<world plan>\n", lines[0], lines[1], lines[2], lines[3])
    );
    assert!(lines[4].starts_with("published world `plan` to "));

    // permissions need trust; then: missing function, conflicting unit,
    // tampered file, not a world file
    assert_eq!(
        err_code(&format!("fn margin(p, c) = p - c\nw = load_world(\"{path}\")\n")),
        "E0725"
    );
    assert_eq!(err_code(&format!("w = load_world(\"{path}\", true)\n")), "E0723");
    assert_eq!(
        err_code(&format!(
            "unit k = 999 usd\nfn margin(p, c) = p - c\nw = load_world(\"{path}\", true)\n"
        )),
        "E0722"
    );
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("55 usd", "56 usd")).unwrap();
    assert_eq!(
        err_code(&format!("fn margin(p, c) = p - c\nw = load_world(\"{path}\", true)\n")),
        "E0724"
    );
    std::fs::write(&path, "{\"hello\": 1}").unwrap();
    assert_eq!(err_code(&format!("w = load_world(\"{path}\")\n")), "E0720");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn unpublishable_worlds_are_refused() {
    // pinned values must be data: a function or builtin cannot be written
    let path = temp_path("refuse");
    let pinned_fn =
        format!("g = x => x\nworld a:\n    h = 1\nworld b from a:\n    do h = g\npublish b to \"{path}\"\n");
    assert_eq!(err_code(&pinned_fn), "E0721");
    let pinned_builtin = format!("world a:\n    h = 1\nworld b from a:\n    do h = print\npublish b to \"{path}\"\n");
    assert_eq!(err_code(&pinned_builtin), "E0721");
    assert!(
        std::fs::metadata(&path).is_err(),
        "nothing is written when publishing fails"
    );
}

#[test]
fn declared_units_are_checked_when_functions_run() {
    let pre = "unit km = 1000 m\nunit h = 3600 s\nfn speed(d: km, t: h) -> [km/h] = d / t\n";
    // any unit of the same dimension is accepted
    assert_eq!(
        ok(&format!("{pre}show speed(42195 m, 10800 s) as [km/h]\n")),
        "14.065\n"
    );
    for bad in [
        "show speed(42 km, 3)\n",
        "show speed(3 h, 42 km)\n",
        "show speed(\"far\", 3 h)\n",
        "fn wrong(d: m) -> s = d\nshow wrong(3 m)\n",
        "f = fn(x: usd) = x\nshow map([1 eur], f)\n",
    ] {
        assert_eq!(err_code(&format!("{pre}{bad}")), "E0217", "{bad}");
    }
}

#[test]
fn unit_variables_take_one_unit_per_call() {
    let pre = "unit km = 1000 m\nfn add(a: 'u, b: 'u) -> 'u = a + b\nfn area(s: 'u) -> 'u^2 = s * s\nfn rate(t: 'u, d: s) -> ['u/s] = t / d\n";
    assert_eq!(
        ok(&format!(
            "{pre}show add(1 km, 500 m)\nshow add(2, 3)\nshow area(3 m)\nshow rate(10 usd, 5 s)\n"
        )),
        "1500 m\n5\n9 m^2\n2 usd/s\n"
    );
    for bad in [
        "show add(1 m, 1 s)\n",
        "show add(1 m, \"x\")\n",
        "fn sq(x: 'u) -> 'u = x * x\nshow sq(2 m)\n",
        "fn f(x: ['a*'b]) = x\nshow f(1 m)\n",
    ] {
        assert_eq!(err_code(&format!("{pre}{bad}")), "E0217", "{bad}");
    }
    // where unit variables may and may not be written
    assert_eq!(err_code("fn f(x) -> 'u = x\n"), "E0111");
    assert_eq!(err_code("show 3 ['u]\n"), "E0101");
    assert_eq!(err_code("show 3 m as 'u\n"), "E0101");
}

#[test]
fn the_static_arity_table_matches_the_runtime() {
    // mundivar check uses builtins::arity_of; every builtin must be in it, and
    // one argument too few or too many must fail with E0321 when run.
    for name in mundivar_runtime::builtins::BUILTINS {
        let (lo, hi) =
            mundivar_runtime::builtins::arity_of(name).unwrap_or_else(|| panic!("`{name}` is missing from arity_of"));
        let call = |n: usize| format!("show {name}({})\n", vec!["1"; n].join(", "));
        if hi != usize::MAX {
            assert_eq!(err_code(&call(hi + 1)), "E0321", "{name} with {} arguments", hi + 1);
        }
        if lo > 0 {
            assert_eq!(err_code(&call(lo - 1)), "E0321", "{name} with {} arguments", lo - 1);
        }
    }
}

#[test]
fn load_json_reads_values_and_needs_fs_read_in_a_world() {
    let dir = std::env::temp_dir().join(format!("mundivar-json-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("plan.json");
    std::fs::write(
        &good,
        r#"{"price": 20, "rate": 0.5, "name": "north", "open": true, "note": null, "units": [1, 2, 3]}"#,
    )
    .unwrap();
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{\"price\": }").unwrap();
    let p = good.to_string_lossy().replace('\\', "/");
    let src = format!(
        "world plan:\n    allow fs_read\n    d = load_json(\"{p}\")\n    revenue = d.price * sum(d.units)\n\
         show plan.revenue\nshow plan.d.rate\nshow plan.d.name\nshow type(plan.d.note)\nshow plan.d.open\n"
    );
    assert_eq!(ok(&src), "120\n0.5\nnorth\nnone\ntrue\n");
    // a world must allow reading files
    assert_eq!(
        err_code(&format!("world w:\n    d = load_json(\"{p}\")\nshow w.d\n")),
        "E0601"
    );
    let b = bad.to_string_lossy().replace('\\', "/");
    assert_eq!(err_code(&format!("x = load_json(\"{b}\")\n")), "E0708");
    assert_eq!(err_code("x = load_json(\"/no/such/file.json\")\n"), "E0701");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_step_limit_stops_endless_loops_and_recursion() {
    let mut it = mundivar_runtime::Interp::new(Box::new(std::io::sink()));
    assert_eq!(it.max_steps, mundivar_runtime::interp::DEFAULT_MAX_STEPS);
    it.max_steps = 1000;
    let prog = mundivar_syntax::parse("x = 0\nwhile true:\n    x = x + 1\n").unwrap();
    assert_eq!(it.run(&prog).err().map(|e| e.code), Some("E0331"));
    // a for loop over a long list, and calls, count too
    let mut it = mundivar_runtime::Interp::new(Box::new(std::io::sink()));
    it.max_steps = 50;
    let prog = mundivar_syntax::parse("fn f(n) = n\nfor i in range(100):\n    y = f(i)\n").unwrap();
    assert_eq!(it.run(&prog).err().map(|e| e.code), Some("E0331"));
    // 0 removes the limit
    let mut it = mundivar_runtime::Interp::new(Box::new(std::io::sink()));
    it.max_steps = 0;
    let prog = mundivar_syntax::parse("x = 0\nwhile x < 100:\n    x = x + 1\n").unwrap();
    assert!(it.run(&prog).is_ok());
}

#[test]
fn correlate_keeps_the_distribution_and_sets_the_rank_correlation() {
    for rho in [-0.9, -0.5, 0.0, 0.3, 0.8, 1.0] {
        let src = format!(
            "d = normal(100, 10)\ny = uniform(8, 12)\nz = correlate(d, y, {rho})\n\
             print(corr(d, z))\nprint(sort(samples(y)) == sort(samples(z)))\n"
        );
        let out = ok(&src);
        let mut lines = out.lines();
        let r: f64 = lines.next().unwrap().parse().unwrap();
        assert!((r - rho).abs() < 0.05, "rho {rho}: got {r}");
        assert_eq!(lines.next(), Some("true"), "rho {rho}: the values changed");
    }
    // the unit of the second argument is kept, and two runs agree
    let src = "d = normal(100, 10)\np = correlate(d, uniform(8 usd, 12 usd), -0.6)\nprint(unit(p))\nprint(mean(p))\n";
    let a = ok(src);
    assert!(a.starts_with("usd\n"), "{a}");
    assert_eq!(a, ok(src));
    // independent draws are close to uncorrelated
    let r: f64 = ok("print(corr(normal(0, 1), uniform(0, 1)))\n").trim().parse().unwrap();
    assert!(r.abs() < 0.1, "{r}");
}

#[test]
fn correlate_and_corr_refuse_bad_arguments() {
    assert_eq!(err_code("show correlate(normal(0, 1), normal(0, 1), 1.5)\n"), "E0214");
    assert_eq!(err_code("show correlate(3, normal(0, 1), 0.5)\n"), "E0207");
    assert_eq!(err_code("show corr(normal(0, 1), [1, 2])\n"), "E0207");
    assert_eq!(err_code("show corr(normal(0, 1) > 0, normal(0, 1))\n"), "E0207");
}

fn shares(out: &str) -> Vec<(String, f64)> {
    out.lines()
        .filter(|l| l.starts_with("    ") && l.trim_end().ends_with('%'))
        .map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next().unwrap().to_string();
            let p: f64 = it.next().unwrap().trim_end_matches('%').parse().unwrap();
            (name, p / 100.0)
        })
        .collect()
}

#[test]
fn variance_sensitivity_matches_known_indices() {
    // y = x1 + x2 with sd 1 and 2: first-order indices 1/5 and 4/5
    let out = ok("world s:\n    x1 = normal(0, 1)\n    x2 = 0 +- 2\n    y = x1 + x2\nsensitivity y in s by variance\n");
    let s = shares(&out);
    assert_eq!(s[0].0, "x2", "{out}");
    assert!((s[0].1 - 0.8).abs() < 0.05 && (s[1].1 - 0.2).abs() < 0.05, "{out}");
    // a product of two centred inputs: no first-order effect, all interaction
    let out =
        ok("world s:\n    a = normal(0, 1)\n    b = normal(0, 1)\n    z = a * b\nsensitivity z in s by variance\n");
    assert!(shares(&out).iter().all(|(_, x)| *x < 0.05), "{out}");
    assert!(out.contains("is inputs acting together"), "{out}");
    // a plain input and a derived uncertain value are not listed as sources
    let out = ok("world s:\n    k = 3\n    a = normal(10, 1)\n    m = a * k\n    z = m + uniform(0, 1)\nsensitivity z in s by variance\n");
    let names: Vec<String> = shares(&out).into_iter().map(|x| x.0).collect();
    assert_eq!(names, vec!["a".to_string()], "{out}");
    // `correlate` stands in for the input it reorders
    let out = ok("world s:\n    d = normal(100, 10)\n    p = uniform(8, 12)\n    q = correlate(d, p, 0.5)\n    r = d * q\nsensitivity r in s by variance\n");
    let mut names: Vec<String> = shares(&out).into_iter().map(|x| x.0).collect();
    names.sort();
    assert_eq!(names, vec!["d".to_string(), "q".to_string()], "{out}");
    assert!(out.contains("correlated inputs share credit"), "{out}");
}

#[test]
fn variance_sensitivity_needs_an_uncertain_result() {
    assert_eq!(
        err_code("world s:\n    a = 3\n    z = a * 2\nsensitivity z in s by variance\n"),
        "E0506"
    );
    // a world may still define a name `variance` and move inputs by it
    let out = ok("world s:\n    a = 3\n    z = a * 2\nvariance = 20%\nsensitivity z in s by variance * 1\n");
    assert!(out.contains("moved -20% and +20%"), "{out}");
}

#[test]
fn inputs_drawn_with_a_builtin_are_inputs() {
    let out = ok("world s:\n    a = normal(10, 1)\n    z = a * 2\nsensitivity z in s\n");
    assert!(out.contains("    a  "), "{out}");
}

#[test]
fn a_programs_own_definitions_win_over_builtins() {
    // COMPATIBILITY.md: a builtin added in 1.x must not change a program
    // that already defines the name
    let out = ok("fn sum(xs) = 99\nshow sum([1, 2])\ncorr = 5\nshow corr + 1\nworld a:\n    mean = 3\n    x = mean * 2\nshow a.x\n");
    assert_eq!(out, "99\n6\n6\n");
}

#[test]
fn a_long_chain_of_worlds_is_checked_in_reasonable_time() {
    // Each world reads `x` from the first one. Looking an inherited name up
    // by walking the chain every time made checking cubic in the chain's
    // length (400 worlds took 6 s); with the owners cached it is quadratic.
    let mut src = String::from("world w0:\n    x = 1\n");
    for i in 1..300 {
        src.push_str(&format!("world w{i} from w{}:\n    y{i} = x + 1\n", i - 1));
    }
    src.push_str("show w299.y299\n");
    let prog = mundivar_syntax::parse(&src).unwrap();
    let t = std::time::Instant::now();
    assert!(mundivar_runtime::check::check(&prog).is_empty());
    let types = mundivar_runtime::types::infer_program(&prog);
    assert!(types.definitions.len() > 300 * 150);
    // a debug build is slow; the old cubic version needed far longer
    assert!(t.elapsed().as_secs() < 60, "{:?}", t.elapsed());
    assert_eq!(ok(&src), "2\n");

    // the checker alone handles a much longer chain: each world is checked
    // for its own definitions and what reads them, not every inherited one
    let mut long = String::from("world w0:\n    x = 1 usd\n");
    for i in 1..2000 {
        long.push_str(&format!("world w{i} from w{}:\n    y{i} = x + 1 usd\n", i - 1));
    }
    long.push_str("world bad from w1999:\n    x = 2 eur\n");
    let t = std::time::Instant::now();
    let found = mundivar_runtime::check::check(&mundivar_syntax::parse(&long).unwrap());
    // about 20 s in a debug build, more on a busy machine; the cubic version
    // took 16 s for 1,600 worlds even in a release build
    assert!(t.elapsed().as_secs() < 60, "{:?}", t.elapsed());
    // the override in `bad` still reaches the definitions that read `x`
    let codes: Vec<&str> = found.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"W0210"), "{codes:?}");
    assert!(codes.contains(&"W0313"), "{codes:?}");
}

/// A function made inside a world reads that world's names. A derived world
/// makes its own copy, whatever was computed first.
#[test]
fn functions_defined_in_a_world_follow_its_overrides() {
    for f in [
        "    f = p => p + rate\n    cost = f(2)\n",
        "    f = p => p + rate\n    g = f\n    cost = g(2)\n",
        "    fs = [p => p + rate]\n    cost = fs[0](2)\n",
        "    r = {k: p => p + rate}\n    cost = r.k(2)\n",
        "    f = wrap(p => p + rate)\n    cost = f(2)\n",
        "    f = p => p + rate\n    cost = sum(map([2], f))\n",
    ] {
        let src = format!(
            "fn wrap(g):\n    h = g\n    return q => h(q)\n\
             world a:\n    rate = 1\n{f}world b from a:\n    rate = 10\n"
        );
        assert_eq!(ok(&format!("{src}show a.cost\nshow b.cost\n")), "3\n12\n", "{src}");
        assert_eq!(ok(&format!("{src}show b.cost\nshow a.cost\n")), "12\n3\n", "{src}");
        let compared = ok(&format!("{src}compare cost across a, b\n"));
        assert!(compared.contains("Change: +9"), "{compared}");
        // the function itself is not a changed input; the name it reads is
        assert!(compared.contains("Changed input:\n    rate: 1 -> 10\n"), "{compared}");
        let explained = ok(&format!("{src}explain cost from a to b\n"));
        assert!(explained.contains("rate: +9"), "{explained}");
    }
}

/// Programs with functions inside worlds, made by a small generator: a value
/// is the same computed alone or after every other value, in any order.
#[test]
fn evaluation_order_never_changes_a_value() {
    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }
    // each definition reads only the ones before it
    const NAMES: [&str; 6] = ["n0", "f0", "n1", "f1", "n2", "n3"];
    fn number(r: &mut Rng, upto: usize) -> String {
        let pick = |r: &mut Rng, kind: char| {
            let of: Vec<&str> = NAMES[..upto].iter().copied().filter(|n| n.starts_with(kind)).collect();
            (!of.is_empty()).then(|| of[r.below(of.len())])
        };
        let a = pick(r, 'n').map_or_else(|| (1 + r.below(9)).to_string(), str::to_string);
        let k = 1 + r.below(9);
        match (r.below(5), pick(r, 'f')) {
            (0 | 1, Some(f)) => format!("{f}({a}) + {k}"),
            (2, Some(f)) => format!("sum(map([{k}, {a}], {f}))"),
            (3, _) => format!("sum(map([1, 2], z => z + {a}))"),
            _ => format!("{a} * 2 + {k}"),
        }
    }
    fn definition(r: &mut Rng, i: usize) -> String {
        let body = number(r, i);
        match (NAMES[i].starts_with('f'), r.below(3)) {
            (false, _) => body,
            (true, 0) => format!("wrap(p => p + {body})"),
            (true, 1) => format!("adder({body})"),
            (true, _) => format!("p => p + {body}"),
        }
    }
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..60 {
        let mut src = String::from("fn adder(k) = p => p + k\nfn wrap(g):\n    h = g\n    return q => h(q) * 2\n");
        for w in 0..4 {
            match w {
                0 => src.push_str("world w0:\n"),
                _ => src.push_str(&format!("world w{w} from w{}:\n    z = 1\n", r.below(w))),
            }
            for (i, name) in NAMES.iter().enumerate() {
                if w == 0 || r.below(4) == 0 {
                    src.push_str(&format!("    {name} = {}\n", definition(&mut r, i)));
                }
            }
        }
        let mut asks: Vec<String> = (0..4)
            .flat_map(|w| ["n1", "n2", "n3", "f1(3)"].map(|t| format!("show {t} at w{w}\n")))
            .collect();
        for i in (1..asks.len()).rev() {
            asks.swap(i, r.below(i + 1));
        }
        let alone: String = asks.iter().map(|a| ok(&format!("{src}{a}"))).collect();
        assert_eq!(ok(&format!("{src}{}", asks.concat())), alone, "{src}{}", asks.concat());
    }
}

/// A top-level function reads names where it is written, so a world's
/// override of a global does not reach it, and the checker must not say so.
#[test]
fn a_function_does_not_see_the_calling_worlds_names() {
    for f in [
        "fn f(p) = p + rate\n",
        "f = p => p + rate\n",
        "fn f(p):\n    q = rate\n    return p + q\n",
    ] {
        for call in ["f(2 usd)", "sum(map([2 usd], f))"] {
            let src = format!("rate = 1 usd\n{f}world a:\n    rate = 1 eur\n    cost = {call}\nshow a.cost\n");
            assert_eq!(ok(&src), "3 usd\n", "{src}");
            let found = mundivar_runtime::check::check(&mundivar_syntax::parse(&src).unwrap());
            assert!(found.is_empty(), "{src}\n{found:?}");
        }
    }
    // a unit clash in the body is still tied to the world that called it
    let src = "fn f(p) = p + 1 usd\nworld a:\n    cost = f(2 eur)\n";
    let found = mundivar_runtime::check::check(&mundivar_syntax::parse(src).unwrap());
    assert!(
        found.len() == 1 && found[0].message.contains("in world `a`"),
        "{found:?}"
    );
}

#[test]
fn floor_division_counts_so_it_has_no_unit() {
    let src = "a = 7 usd\nb = 2 usd\nshow a // b\nshow (a // b) * b + a % b\nshow (a // b) + 1\n";
    assert_eq!(ok(src), "3\n7 usd\n4\n");
    assert!(mundivar_runtime::check::check(&mundivar_syntax::parse(src).unwrap()).is_empty());
}

/// Next to a distribution, true and false count as 1 and 0, so the checker
/// must accept a bool beside any number that may be one.
#[test]
fn bools_and_records_that_work_are_not_warned_about() {
    for src in [
        "x = normal(5, 1)\nshow mean(true * x) > 0\n",
        "x = normal(5, 1)\nshow mean((x > 5) * 2) > 0\n",
        "x = normal(5 usd, 1 usd)\nshow mean(true * x) > 0 usd\n",
        "fn f(b, x) = b * x\nshow mean(f(true, normal(5, 1))) > 0\n",
        "show len({k: 1})\nshow contains({k: 1}, \"k\")\n",
        "for k in {a: 1, b: 2}:\n    print(k)\n",
        "show true and 1 < 2\nshow not contains([1], 2)\n",
        "show {k: 1} == {k: 1}\nshow true == true\n",
        "fn cost(r) = r.price * r.n\nshow cost({price: 3 usd, n: 2}) + 1 usd\n",
        "rs = [{a: 1}, {b: 2}]\nshow rs[0].a\n",
        "xs = [5 usd, 2 usd]\nshow sum(filter(xs, x => x > 9 usd), 0 usd) + 1 usd\n",
        "show mean(sum([1 usd], 5 usd +- 1 usd)) > 0 usd\n",
        "fn total(xs, zero) = sum(xs, zero)\nshow total([1 m], 0 m) + 1 m\nshow total([], 0 usd) + 1 usd\n",
        "show mean(sum([true, normal(5, 1)])) > 0\n",
        "for i in [[1], [2]]:\n    print([0] + i)\n",
        "for i in [\"a\", \"b\"]:\n    print(\"x\" + i, \"b\" > i)\n",
        "fn f(p, q) = p + q * 2\nfn g(p):\n    if p:\n        return [p]\n    return p\n",
        "x = normal(5, 1)\nif prob(x > 4) > 0.5:\n    print(round(mean(x), 1))\n",
        "x = normal(5, 1)\nshow mean([x, 1]) > 0\nshow min([x]) > 0\n",
        "x = normal(5 usd, 1 usd)\nif x == 5:\n    print(1)\n",
        "x = normal(5, 1)\nshow max(mean(x), quantile(x, 0.9), sd(x))\n",
        "x = normal(5, 1)\nshow sort(samples(x))[0] < 9\nshow mean(x > 4) <= 1\n",
        "fn f(p) = if p > 1 then p else 1\nshow f(3)\nshow f(mean(normal(5, 1))) > 0\n",
        "world a:\n    x = 5\n    y = if x > 4 then 1 else 2\nworld b from a:\n    x = 5 +- 1\n    y = prob(x > 4)\nshow a.y\n",
        "show ([1 usd] + [1 eur])[1] + 1 eur\n",
    ] {
        ok(src);
        let found = mundivar_runtime::check::check(&mundivar_syntax::parse(src).unwrap());
        assert!(found.is_empty(), "{src}\n{found:?}");
    }
}

/// A function that nothing calls is still checked for what fails whatever
/// its arguments are.
#[test]
fn uncalled_functions_are_checked() {
    for (src, code) in [
        ("fn f(k):\n    return k + (2 usd + 1 eur)\n", "W0210"),
        (
            "fn f(k):\n    if k > sum(8 eur):\n        return 1\n    return 2\n",
            "W0207",
        ),
        ("f = k => k * \"a\"\n", "W0205"),
        ("fn f(d: m) = d + 1 s\n", "W0210"),
        ("fn g(k) = k + abs([1])\nfn f(k) = g(k)\n", "W0207"),
    ] {
        let found = mundivar_runtime::check::check(&mundivar_syntax::parse(src).unwrap());
        assert_eq!(found.len(), 1, "{src}\n{found:?}");
        assert_eq!(found[0].code, code, "{src}");
        assert!(!found[0].message.contains("in world"), "{found:?}");
    }
}

/// The sum of an empty list is a plain 0, which clashes with a quantity. A
/// start keeps the unit whatever the list holds.
#[test]
fn a_start_keeps_the_unit_of_an_empty_sum() {
    let xs = "xs = [5 usd, 2 usd]\n";
    assert_eq!(
        ok(&format!("{xs}show sum(xs, 0 usd)\nshow sum(xs, 10 usd)\n")),
        "7 usd\n17 usd\n"
    );
    assert_eq!(
        ok(&format!("{xs}show sum(filter(xs, x => x > 9 usd), 0 usd) + 1 usd\n")),
        "1 usd\n"
    );
    assert_eq!(
        ok("show sum([], 0 usd)\nshow sum([], 3)\nshow sum([1, 2], 0.5)\nshow sum([])\n"),
        "0 usd\n3\n3.5\n0\n"
    );
    let out = mundivar_runtime::run_source(&format!("{xs}show sum(filter(xs, x => x > 9 usd)) + 1 usd\n"), 0);
    let e = out.error.unwrap();
    assert_eq!(e.code, "E0210");
    assert!(e.hint.as_deref().unwrap_or("").contains("sum(xs, 0 usd)"), "{e:?}");
}

#[test]
fn a_changed_definition_is_never_called_unused() {
    let src =
        "world a:\n    x = 2\n    p = x * 2\n    idle = 1\nworld b from a:\n    x = 5\n    p = x * 3\n    idle = 2\n";
    let out = run(&format!("{src}compare p across a, b\n"));
    assert!(
        out.stdout.ends_with(
            "Change: +11\n\nChanged definition:\n    p: x * 2 -> x * 3\n\nChanged input:\n    x: 2 -> 5\n\nChanged but not used by this result:\n    idle: 1 -> 2\n"
        ),
        "{}",
        out.stdout
    );
    assert!(out.evidence.pretty().contains("\"changed_definition\""));
    // an input compared directly
    let out = ok(&format!("{src}compare x across a, b\n"));
    assert!(out.contains("Changed definition:\n    x: 2 -> 5\n"), "{out}");
    assert!(!out.contains("No input used"), "{out}");
}

#[test]
fn small_changes_are_not_shown_as_zero() {
    let src = "world a:\n    r = 0.00000001\nworld b from a:\n    r = 0.00000005\nfn f(r) = r * 2\n";
    let out = ok(&format!(
        "{src}compare f across a, b\nexplain f from a to b\nsensitivity f in a\n"
    ));
    for want in [
        "Change: +0.00000008\n",
        "0.00000002 -> 0.0000001 (+0.00000008)",
        "r: +0.00000008 (alone: +0.00000008)",
        "swing 0.000000004\n",
    ] {
        assert!(out.contains(want), "{want}: {out}");
    }
    // rounding error is still 0
    let out = ok("world a:\n    x = 0.1 + 0.2\n    y = x\nworld b from a:\n    x = 0.3\ncompare y across a, b\n");
    assert!(out.contains("Change: +0\n"), "{out}");
    assert!(
        out.contains("x: 0.3 -> 0.3 (they differ beyond the digits shown)"),
        "{out}"
    );
}

#[test]
fn sensitivity_marks_an_input_that_is_zero() {
    let out = ok("world a:\n    x = 0\n    y = 3\n    p = x + y\nsensitivity p in a\n");
    assert!(out.contains("not tried: it is 0"), "{out}");
    assert_eq!(out.matches("not tried").count(), 1, "{out}");
}

#[test]
fn a_float_shows_its_whole_part() {
    assert_eq!(
        ok("show 12345678901234.5\nshow -9007199254740991.0\nshow 55.00000000000001\n"),
        "12345678901235\n-9007199254740991\n55\n"
    );
}

// ------------------------------------------- order, reuse and attribution

#[test]
fn a_world_that_overrides_a_top_level_name_is_not_given_its_parents_result() {
    let top = "k = 3\nworld a:\n    p = k * 2\nworld b from a:\n    k = 5\n";
    assert_eq!(ok(&format!("{top}show b.p\n")), "10\n");
    assert_eq!(ok(&format!("{top}show a.p\nshow b.p\n")), "6\n10\n");
    // through a metric, a world function and a third world
    let more = "k = 3\nmetric m = k * 2\nworld a:\n    z = 1\n    q = m + z\nworld b from a:\n    z = 1\nworld c from b:\n    k = 5\n";
    assert_eq!(ok(&format!("{more}show a.q\nshow b.q\nshow c.q\n")), "7\n7\n11\n");
    let out = ok(&format!("{top}compare p across a, b\n"));
    assert!(out.contains("Change: +4") && out.contains("k: 3 -> 5"), "{out}");
    let out = ok(&format!("{top}explain p from a to b\n"));
    assert!(out.contains("k: +4"), "{out}");
}

/// The next number below `n` from a small generator, so the programs are the
/// same on every run.
fn pick(state: &mut u64, n: u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 33) % n
}

/// Four worlds over the names v0..v5. Each definition reads only names with
/// a lower number, or its own, so no program has a cycle.
fn random_worlds(seed: u64) -> String {
    let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) + 1;
    let mut src = String::from("fn f(x) = x + v0\n");
    for i in 0..6 {
        src.push_str(&format!("v{i} = {}\n", i + 2));
    }
    src.push_str("metric t = v1 + v5 * 2\n");

    for w in 0..4 {
        if w == 0 {
            src.push_str("world w0:\n    base = 1\n");
        } else {
            let parent = pick(&mut r, w as u64);
            src.push_str(&format!("world w{w} from w{parent}:\n    own{w} = 1\n"));
        }
        for i in 0..6 {
            if pick(&mut r, 2) == 0 {
                continue;
            }
            let low = |r: &mut u64| {
                if i == 0 {
                    "1".to_string()
                } else {
                    format!("v{}", pick(r, i))
                }
            };
            let (a, b) = (low(&mut r), low(&mut r));
            let n = pick(&mut r, 9) + 1;
            let e = match pick(&mut r, 6) {
                0 => format!("{n}"),
                1 => format!("{a} + {b}"),
                2 => format!("{a} * {n}"),
                3 => format!("v{i} + {n}"),
                4 => format!("f({a}) - {b}"),
                _ => format!("if {a} > {n} then {b} else {n}"),
            };
            src.push_str(&format!("    v{i} = {e}\n"));
        }
    }
    src
}

#[test]
fn a_value_does_not_depend_on_what_was_evaluated_before_it() {
    let mut reused = 0;
    for seed in 0..150 {
        let src = random_worlds(seed);
        let alone: Vec<String> = (0..4).map(|w| ok(&format!("{src}show w{w}.t\n"))).collect();
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [1, 0, 3, 2]] {
            let shows: String = order.iter().map(|w| format!("show w{w}.t\n")).collect();
            let out = run(&format!("{src}{shows}"));
            reused += out.stats.inherited_reuses;
            let want: String = order.iter().map(|w| alone[*w].clone()).collect();
            assert_eq!(out.stdout, want, "seed {seed}, order {order:?}\n{src}");
        }
    }
    assert!(reused > 150, "the programs must exercise reuse: {reused}");
}

#[test]
fn attribution_uses_definitions_and_ends_at_the_target_world() {
    // `p` changed from `x * 2` to `x * 3`: taken alone it is worth 2, and it
    // must not carry the effect of the new `x` with it.
    let src = "world a:\n    x = 2\n    p = x * 2\nworld b from a:\n    x = 5\n    p = x * 3\n";
    let out = ok(&format!("{src}explain p from a to b\n"));
    assert!(
        out.contains("x: +7.5 (alone: +6)") && out.contains("p: +3.5 (alone: +2)"),
        "{out}"
    );
    // a definition that reads its own name means the parent's value
    let out = ok("world a:\n    p = 1\nworld b from a:\n    p = p + 10\nworld c from b:\n    p = p * 2\nexplain p from a to c\nexplain p from c to a\n");
    assert!(out.contains("p: +21") && out.contains("p: -21"), "{out}");
    // names only one world has are counted with what reads them
    let src = "world a:\n    x = 2\n    p = x * 2\nworld b from a:\n    k = 7\n    p = x * k\n";
    for (from, to, change) in [("a", "b", "+10"), ("b", "a", "-10")] {
        let out = ok(&format!("{src}explain p from {from} to {to}\n"));
        assert!(
            out.contains(&format!("p: {change}")) && out.contains("only in b, counted with"),
            "{out}"
        );
    }
    // definitions that only work together must be named together
    let src = "bundle both = [x, y]\nworld a:\n    x = 1\n    y = x + 1\nworld b from a:\n    y = 5\n    x = y + 1\n";
    assert_eq!(err_code(&format!("{src}explain x from a to b\n")), "E0502");
    assert!(ok(&format!("{src}explain x from a to b by both\n")).contains("+5"));
}

#[test]
fn taking_every_definition_gives_the_target_world() {
    // Debug builds evaluate the world that takes every changed definition and
    // assert that it gives the value of the world being explained.
    for seed in 0..100 {
        let src = random_worlds(seed);
        let src = format!("bundle one = [v0, v1, v2]\nbundle two = [v3, v4, v5]\n{src}");
        for (a, b) in [(0, 3), (3, 1)] {
            for by in ["", " by one, two"] {
                let r = run(&format!("{src}explain t from w{a} to w{b}{by}\n"));
                // changes that need each other are refused, never miscounted
                let refused = r.error.as_ref().is_some_and(|e| e.code == "E0502") && by.is_empty();
                assert!(r.error.is_none() || refused, "seed {seed}: {:?}\n{src}", r.error);
            }
        }
    }
}

#[test]
fn powers_without_a_value_are_errors() {
    assert_eq!(err_code("show 0 ^ -1\n"), "E0202");
    assert_eq!(err_code("show 0.0 ^ -0.5\n"), "E0202");
    assert_eq!(err_code("show (0 +- 1) ^ 0.5\n"), "E0209");
    assert_eq!(ok("show 2 ^ -1\n"), "0.5\n");
}

#[test]
fn a_failed_equality_of_close_numbers_says_why() {
    let e = run("x = 0.1 + 0.2\nverify x == 0.3\n").error.unwrap();
    assert!(e.hint.unwrap().contains("tolerance"));
    let e = run("x = 4\nverify x == 3\n").error.unwrap();
    assert!(!e.hint.unwrap().contains("tolerance"));
}

#[test]
fn sensitivity_counts_top_level_inputs() {
    let src = "rate = 5 +- 2\nbase = 10\nworld a:\n    x = 1 +- 0.1\n    y = x + rate + base\n";
    let out = ok(&format!("{src}sensitivity y in a by variance\n"));
    let s = shares(&out);
    assert_eq!(s[0].0, "rate", "{out}");
    assert!(s[0].1 > 0.95 && s.len() == 2, "{out}");
    let out = ok(&format!("{src}sensitivity y in a\nshow base\n"));
    let order: Vec<&str> = out
        .lines()
        .filter(|l| l.contains("swing"))
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(order, ["base", "rate", "x"], "{out}");
    // moving it in a hypothetical world leaves the top-level value alone
    assert!(out.ends_with("10\n"), "{out}");
    // a world's own definition wins over the top-level one
    let out = ok("k = 3\nworld a:\n    k = 4\n    p = k * 2\nsensitivity p in a\n");
    assert_eq!(out.matches("swing").count(), 1, "{out}");
    assert!(out.contains("7.2 .. 8.8"), "{out}");
    let out = ok("k = 3\nfn f(x) = x + k\nworld a:\n    p = f(1 + 1)\nsensitivity p in a\n");
    assert!(out.contains("inside functions are not listed"), "{out}");
    // a definition that builds only on its own earlier value is an input
    let out = ok("k = 3\nworld a:\n    k = k * 2\n    p = k + 1\nworld b from a:\n    n = 5\n    k = k + n\nsensitivity p in a\nsensitivity p in b\n");
    assert!(out.contains("k  6.4 .. 7.6"), "{out}");
    assert!(
        out.contains("n  11.5 .. 12.5") && out.contains("this definition is built on: k"),
        "{out}"
    );
}

#[test]
fn trying_out_values_never_writes_a_file() {
    let dir = std::env::temp_dir().join(format!("mundivar-hypothetical-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let base = dir.to_string_lossy().replace('\\', "/");
    let files = || std::fs::read_dir(&dir).unwrap().count();
    // the world's own evaluation writes; the made-up ones do not
    let src = format!("world a:\n    allow fs_write\n    n = 2\n    r = n * len(str(write_file(\"{base}/{{n}}.txt\", \"x\")))\nsensitivity r in a\n");
    assert_eq!(err_code(&src), "E0606");
    assert_eq!(files(), 1);
    // a changed definition the target cannot reach is not evaluated
    let src = format!("world a:\n    allow fs_write\n    r = write_file(\"{base}/other.txt\", \"x\")\n    p = 1\nworld b:\n    r = 1 / 0\n    p = 2\nexplain p from a to b\nexplain p from b to a\n");
    assert!(ok(&src).contains("p: +1"));
    assert_eq!(files(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_merged_world_has_only_the_permissions_both_sides_have() {
    let file = std::env::temp_dir().join(format!("mundivar-merge-{}.txt", std::process::id()));
    let w = format!("write_file(\"{}\", \"x\")", file.to_string_lossy().replace('\\', "/"));
    let src = format!(
        "world base:\n    p = 1\nworld x from base:\n    r = {w}\nworld y from base:\n    allow fs_write\n    q = 2\n"
    );
    for m in ["merge(x, y)", "merge(y, x)"] {
        assert_eq!(err_code(&format!("{src}m = {m}\nshow m.r\n")), "E0601", "{m}");
    }
    assert!(!file.exists());
    // granted by the shared parent, or again by a world derived from the merge
    let shared = src.replace("    p = 1\n", "    p = 1\n    allow fs_write\n");
    ok(&format!("{shared}m = merge(y, x)\nshow m.r\n"));
    ok(&format!(
        "{src}m = merge(y, x)\nworld k from m:\n    allow fs_write\nshow k.r\n"
    ));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_misspelled_name_suggests_the_names_in_reach() {
    let hint = |src: &str| run(src).error.unwrap().hint.unwrap_or_default();
    let h = hint("world shop:\n    price = 4\nworld sale from shop:\n    income = prise * 3\nshow sale.income\n");
    assert!(h.contains("`price`"), "{h}");
    let h = hint("fn f(total) = totl + 1\nshow f(2)\n");
    assert!(h.contains("`total`"), "{h}");
}

#[test]
fn error_messages_read_as_sentences() {
    let msg = |src: &str| run(src).error.unwrap().message;
    assert_eq!(msg("n = 4\nshow n(3)\n"), "an int is not a function");
    assert_eq!(msg("show abs(1, 2)\n"), "`abs` takes 1 argument but 2 were given");
    assert_eq!(msg("show [1] < 2\n"), "cannot compare a list with an int");
}
