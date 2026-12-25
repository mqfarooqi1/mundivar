//! Timing harness: `cargo run --release -p mundivar-runtime --example bench`.
//!
//! Each case is run `REPS` times on a fresh interpreter; the median and the
//! interpreter's own counters are printed. Numbers depend on the machine.

use mundivar_runtime::run_source;
use std::time::Instant;

const REPS: usize = 15;

fn chain(worlds: usize, bindings: usize) -> String {
    // One base world with `bindings` inputs and a metric reading all of them;
    // each child world overrides one input.
    let mut s = String::from("world w0:\n");
    for i in 0..bindings {
        s.push_str(&format!("    x{i} = {i}\n"));
    }
    for k in 1..worlds {
        s.push_str(&format!("world w{k} from w{}: x{} = {k}\n", k - 1, k % bindings));
    }
    let terms: Vec<String> = (0..bindings).map(|i| format!("x{i}")).collect();
    s.push_str(&format!("metric total = {}\n", terms.join(" + ")));
    let names: Vec<String> = (0..worlds).map(|k| format!("w{k}")).collect();
    s.push_str(&format!("compare total across {}\n", names.join(", ")));
    s
}

fn attribution(players: usize) -> String {
    let mut a = String::from("world a:\n");
    let mut b = String::from("world b from a:\n");
    for i in 0..players {
        a.push_str(&format!("    p{i} = {}\n", i + 1));
        b.push_str(&format!("    p{i} = {}\n", i + 2));
    }
    let prod: Vec<String> = (0..players).map(|i| format!("p{i}")).collect();
    format!("{a}{b}metric m = {}\nexplain m from a to b\n", prod.join(" * "))
}

fn loop_sum(n: usize) -> String {
    format!("s = 0\nfor i in range({n}):\n    s = s + i * 2\nshow s\n")
}

fn uncertain(worlds: usize) -> String {
    let mut s = String::from("world w0:\n    demand = 1000 +- 100\n    price = 10 usd\n    revenue = demand * price\n");
    for k in 1..worlds {
        s.push_str(&format!("world w{k} from w{}: price = {} usd\n", k - 1, 10 + k));
    }
    let names: Vec<String> = (0..worlds).map(|k| format!("w{k}")).collect();
    s.push_str(&format!("compare revenue across {}\n", names.join(", ")));
    s
}

fn time(name: &str, src: &str) {
    let mut times = Vec::with_capacity(REPS);
    let mut last = None;
    for _ in 0..REPS {
        let t = Instant::now();
        let out = run_source(src, 0);
        times.push(t.elapsed().as_secs_f64() * 1e3);
        assert!(out.error.is_none(), "{name}: {:?}", out.error.map(|d| d.message));
        last = Some(out.stats);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let s = last.unwrap();
    println!(
        "{name:<38} median {:>9.3} ms  min {:>9.3} ms  | bindings evaluated {:>7}  inherited reuses {:>6}  cache hits {:>7}",
        times[REPS / 2], times[0], s.binding_evaluations, s.inherited_reuses, s.cache_hits
    );
}

fn main() {
    println!("mundivar bench, {REPS} repetitions per case (wall clock, includes parsing and thread start)\n");
    time("mvp (2 worlds)", include_str!("../../../examples/mvp_profit.mdv"));
    time("chain 50 worlds x 20 inputs", &chain(50, 20));
    time("chain 200 worlds x 50 inputs", &chain(200, 50));
    time("attribution, 8 players (exact)", &attribution(8));
    time("attribution, 12 players (exact)", &attribution(12));
    time("attribution, 16 players (sampled)", &attribution(16));
    time("loop, 100k iterations", &loop_sum(100_000));
    time("uncertain, 10 worlds x 2000 samples", &uncertain(10));
}
