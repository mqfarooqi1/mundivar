//! A mutation fuzzer: takes every example and every code sample on the
//! website, damages it in small random ways, and feeds the result to the
//! parser, the formatter, `mundivar check` (with its fixes), `mundivar doc` and
//! the interpreter. Any panic is a bug (SECURITY.md).
//!
//!     cargo run --release -p mundivar-runtime --example fuzz -- [cases] [seed]
//!
//! Before each case the program is written to `fuzz-current.mdv` in the
//! system temporary folder, so a crash that ends the process (a stack
//! overflow) can still be traced to its input. Panicking cases are written
//! to `fuzz-panic-N.mdv` beside it. Runs are repeatable for a given seed.

use mundivar_runtime::RunOptions;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;

const PIECES: &[&str] = &[
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ":",
    ",",
    ".",
    "\n",
    "\n    ",
    "\n        ",
    "    ",
    "\t",
    " ",
    "\"",
    "'",
    "#",
    "+",
    "-",
    "*",
    "/",
    "^",
    "%",
    "=",
    "==",
    "<",
    ">",
    "+-",
    "->",
    "..",
    "_",
    "0",
    "1",
    "-1",
    "0.0",
    "1e309",
    "1e-400",
    "9223372036854775807",
    "-9223372036854775808",
    "1_000",
    "usd",
    "eur",
    "m",
    "s",
    "[m/s]",
    "'u",
    "world",
    "from",
    "with",
    "at",
    "do",
    "fn",
    "return",
    "if",
    "else",
    "while",
    "for",
    "in",
    "as",
    "show",
    "track",
    "compare",
    "across",
    "explain",
    "to",
    "sensitivity",
    "by",
    "variance",
    "assume",
    "verify",
    "require",
    "unit",
    "metric",
    "bundle",
    "publish",
    "seed",
    "asof",
    "allow",
    "uses",
    "none",
    "true",
    "false",
    "and",
    "or",
    "not",
    "select",
    "where",
    "group",
    "order",
    "limit",
    "normal(1, 2)",
    "uniform(1 usd, 2 usd)",
    "correlate(",
    "corr(",
    "range(",
    "merge(",
    "load_world(",
    "prob(",
    "é",
    "𝔘",
    "\u{202e}",
    "\r\n",
    "\r",
    "\0",
];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn mutate(src: &str, rng: &mut Rng) -> String {
    let mut s = src.to_string();
    for _ in 0..1 + rng.below(4) {
        let len = s.len();
        let a = boundary(&s, rng.below(len + 1));
        let b = boundary(&s, (a + 1 + rng.below(24)).min(len));
        match rng.below(6) {
            0 => s.replace_range(a..b, ""),
            1 => {
                let piece = s[a..b].to_string();
                s.insert_str(a, &piece);
            }
            2 | 3 => s.insert_str(a, PIECES[rng.below(PIECES.len())]),
            4 => {
                let mut lines: Vec<&str> = s.lines().collect();
                if lines.len() > 1 {
                    let (i, j) = (rng.below(lines.len()), rng.below(lines.len()));
                    lines.swap(i, j);
                }
                s = lines.join("\n") + "\n";
            }
            _ => {
                let piece = PIECES[rng.below(PIECES.len())];
                s.replace_range(a..b, piece);
            }
        }
    }
    s
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn corpus(root: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    for dir in ["examples", "site"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            paths.push(e.unwrap().path());
        }
    }
    paths.sort();
    for p in paths {
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t.replace("\r\n", "\n"),
            Err(_) => continue,
        };
        match p.extension().and_then(|e| e.to_str()) {
            Some("mdv") => out.push(text),
            Some("html") => {
                for open in ["<pre class=\"mdv\" data-run>", "<pre class=\"mdv\">"] {
                    let mut rest = text.as_str();
                    while let Some(i) = rest.find(open) {
                        let start = i + open.len();
                        let end = start + rest[start..].find("</pre>").unwrap();
                        out.push(unescape(&rest[start..end]));
                        rest = &rest[end..];
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Programs nested deeper than any limit, to look for stack overflows:
/// each is tried at several depths.
fn deep_cases() -> Vec<String> {
    let mut out = Vec::new();
    for n in [100, 299, 300, 301, 1_000, 10_000, 100_000] {
        out.push(format!("x = {}1{}\nshow x\n", "(".repeat(n), ")".repeat(n)));
        out.push(format!("x = {}1{}\nshow x\n", "[".repeat(n), "]".repeat(n)));
        out.push(format!("x = {}1\nshow x\n", "-".repeat(n)));
        out.push(format!("x = {}true\nshow x\n", "not ".repeat(n)));
        out.push(format!("x = 1{}\nshow x\n", " + 1".repeat(n)));
        out.push(format!("x = 2{}\nshow x\n", " ^ 1".repeat(n)));
        out.push(format!("x = {}1{}\nshow x\n", "f(".repeat(n), ")".repeat(n)));
        let mut block = String::new();
        for d in 0..n.min(2_000) {
            block.push_str(&format!("{}if true:\n", "    ".repeat(d)));
        }
        block.push_str(&format!("{}show 1\n", "    ".repeat(n.min(2_000))));
        out.push(block);
        let mut worlds = String::from("world w0:\n    x = 1\n");
        for i in 1..n.min(1_000) {
            worlds.push_str(&format!("world w{i} from w{}:\n    y{i} = x + 1\n", i - 1));
        }
        worlds.push_str(&format!("show w{}.x\n", n.min(1_000) - 1));
        out.push(worlds);
        out.push(format!("fn f(n) = if n == 0: 0 else: f(n - 1)\nshow f({n})\n"));
        out.push(format!(
            "fn f(n):\n    if n == 0:\n        return 0\n    return 1 + f(n - 1)\nshow f({n})\n"
        ));
    }
    out
}

/// Runs every stage on a thread with the interpreter's stack, as the
/// `mundivar` command does; a panic on that thread comes back as a panic here.
fn exercise(src: &str) {
    let src = src.to_string();
    let joined = std::thread::Builder::new()
        .stack_size(mundivar_runtime::STACK_BYTES)
        .spawn(move || stages(&src))
        .unwrap()
        .join();
    if let Err(e) = joined {
        panic::resume_unwind(e);
    }
}

fn stages(src: &str) {
    let _ = mundivar_syntax::format::format(src);
    let _ = mundivar_runtime::check_report(src, "fuzz.mdv");
    let _ = mundivar_runtime::fix_source(src);
    let _ = mundivar_runtime::doc::document(src, "fuzz");
    let _ = mundivar_runtime::run_source_with(
        src,
        RunOptions {
            seed: 0,
            max_steps: 200_000,
            denied: vec!["fs_read", "fs_write"],
        },
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cases: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(2000);
    let seed: u64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tmp = std::env::temp_dir();
    let seeds = corpus(&root);
    println!("corpus: {} programs; {cases} cases from seed {seed}", seeds.len());
    panic::set_hook(Box::new(|_| {}));
    let mut panics = 0;
    for (i, src) in deep_cases().iter().enumerate() {
        std::fs::write(tmp.join("fuzz-current.mdv"), src).unwrap();
        if panic::catch_unwind(AssertUnwindSafe(|| exercise(src))).is_err() {
            let path = tmp.join(format!("fuzz-panic-deep-{i}.mdv"));
            std::fs::write(&path, src).unwrap();
            println!("deep case {i}: panic ({})", path.display());
            panics += 1;
        }
    }
    println!("deep cases done");
    let (mut parsed, mut ran) = (0, 0);
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for case in 0..cases {
        let base = &seeds[rng.below(seeds.len())];
        let src = mutate(base, &mut rng);
        std::fs::write(tmp.join("fuzz-current.mdv"), &src).unwrap();
        if mundivar_syntax::parse(&src).is_ok() {
            parsed += 1;
            if mundivar_runtime::run_source_with(
                &src,
                RunOptions {
                    seed: 0,
                    max_steps: 200_000,
                    denied: vec!["fs_read", "fs_write"],
                },
            )
            .error
            .is_none()
            {
                ran += 1;
            }
        }
        let r = panic::catch_unwind(AssertUnwindSafe(|| exercise(&src)));
        if let Err(e) = r {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            let path = tmp.join(format!("fuzz-panic-{panics}.mdv"));
            std::fs::write(&path, &src).unwrap();
            println!("case {case}: panic: {msg} ({})", path.display());
            panics += 1;
        }
    }
    println!("{cases} cases ({parsed} parsed, {ran} ran without an error), {panics} panics");
    if panics > 0 {
        std::process::exit(1);
    }
}
