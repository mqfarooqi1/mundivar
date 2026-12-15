//! The `aevora` command-line interface.

use aevora_runtime::{check, Interp, STACK_BYTES};
use std::io::{BufRead, Write};
use std::process::ExitCode;

const USAGE: &str = "\
aevora — a world-aware, evidence-native programming language (v0.1, experimental)

USAGE:
    aevora run <file.aev> [--evidence <out.json>] [--stats] [--seed <n>]
    aevora check <file.aev>
    aevora explain <file.aev>            run, then print the evidence log as JSON
    aevora world list <file.aev>         run, then list the worlds it declared
    aevora world compare <file.aev> <a> <b>
                                         run, then show how two worlds' definitions differ
    aevora repl
    aevora version
    aevora help

Exit status: 0 success, 1 program error or failed check, 2 usage error.";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n\n{USAGE}");
    ExitCode::from(2)
}

fn read_source(path: &str) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|e| {
        eprintln!("error: cannot read `{path}`: {e}");
        ExitCode::from(1)
    })
}

/// Parse and run a file. Program output goes to stdout unless `quiet`.
/// On success returns the interpreter so callers can inspect worlds and evidence.
fn execute(path: &str, seed: i64, quiet: bool) -> Result<Interp, ExitCode> {
    let src = read_source(path)?;
    let prog = aevora_syntax::parse(&src).map_err(|d| {
        eprint!("{}", d.render(&src, path));
        ExitCode::from(1)
    })?;
    let out: Box<dyn Write> = if quiet {
        Box::new(std::io::sink())
    } else {
        Box::new(std::io::stdout())
    };
    let mut it = Interp::new(out);
    it.set_seed(seed);
    match it.run(&prog) {
        Ok(()) => Ok(it),
        Err(d) => {
            let _ = std::io::stdout().flush();
            eprint!("{}", d.render(&src, path));
            Err(ExitCode::from(1))
        }
    }
}

fn cmd_run(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut evidence = None;
    let mut stats = false;
    let mut seed = 0i64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--evidence" => {
                i += 1;
                match args.get(i) {
                    Some(p) => evidence = Some(p.clone()),
                    None => return usage_error("--evidence needs a file name"),
                }
            }
            "--stats" => stats = true,
            "--seed" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse().ok()) {
                    Some(s) => seed = s,
                    None => return usage_error("--seed needs an integer"),
                }
            }
            a if a.starts_with("--") => return usage_error(&format!("unknown option `{a}`")),
            a if file.is_none() => file = Some(a.to_string()),
            a => return usage_error(&format!("unexpected argument `{a}`")),
        }
        i += 1;
    }
    let Some(file) = file else {
        return usage_error("`run` needs a file");
    };
    let it = match execute(&file, seed, false) {
        Ok(it) => it,
        Err(code) => return code,
    };
    let _ = std::io::stdout().flush();
    if let Some(p) = evidence {
        if let Err(e) = std::fs::write(&p, it.evidence_json().pretty()) {
            eprintln!("error: cannot write `{p}`: {e}");
            return ExitCode::from(1);
        }
    }
    if stats {
        let s = &it.stats;
        eprintln!(
            "stats: binding evaluations {}, cache hits {}, inherited reuses {}, target calls {}, target cache hits {}",
            s.binding_evaluations, s.cache_hits, s.inherited_reuses, s.target_calls, s.target_cache_hits
        );
    }
    ExitCode::SUCCESS
}

fn cmd_check(args: &[String]) -> ExitCode {
    let [file] = args else {
        return usage_error("`check` needs exactly one file");
    };
    let src = match read_source(file) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let prog = match aevora_syntax::parse(&src) {
        Ok(p) => p,
        Err(d) => {
            eprint!("{}", d.render(&src, file));
            return ExitCode::from(1);
        }
    };
    let findings = check::check(&prog);
    let errors = findings.iter().filter(|d| !d.warning).count();
    for d in &findings {
        eprint!("{}", d.render(&src, file));
    }
    let warnings = findings.len() - errors;
    println!("{file}: {errors} error(s), {warnings} warning(s)");
    if errors > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_explain(args: &[String]) -> ExitCode {
    let [file] = args else {
        return usage_error("`explain` needs exactly one file");
    };
    match execute(file, 0, true) {
        Ok(it) => {
            println!("{}", it.evidence_json().pretty());
            ExitCode::SUCCESS
        }
        Err(c) => c,
    }
}

fn cmd_world(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("list") => {
            let [_, file] = args else {
                return usage_error("usage: aevora world list <file>");
            };
            let it = match execute(file, 0, true) {
                Ok(it) => it,
                Err(c) => return c,
            };
            let ids = it.world_ids();
            if ids.is_empty() {
                println!("(no worlds)");
            }
            for id in ids {
                let parent = it
                    .world_parent(id)
                    .map(|p| it.world_name(p))
                    .unwrap_or_else(|| "-".into());
                println!(
                    "{:<20} parent {:<20} semantic id {:016x}",
                    it.world_name(id),
                    parent,
                    it.semantic_id(id)
                );
            }
            ExitCode::SUCCESS
        }
        Some("compare") => {
            let [_, file, a, b] = args else {
                return usage_error("usage: aevora world compare <file> <a> <b>");
            };
            let mut it = match execute(file, 0, true) {
                Ok(it) => it,
                Err(c) => return c,
            };
            let (Some(wa), Some(wb)) = (it.find_world(a), it.find_world(b)) else {
                eprintln!("error: `{file}` does not declare both `{a}` and `{b}`");
                return ExitCode::from(1);
            };
            print!("{}", it.world_diff(wa, wb));
            ExitCode::SUCCESS
        }
        _ => usage_error("`world` takes `list` or `compare`"),
    }
}

/// Net `{`/`(`/`[` depth outside strings and comments; used to decide when a
/// REPL entry is complete.
fn open_depth(text: &str) -> i64 {
    let mut depth = 0i64;
    let mut in_str = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '#' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn cmd_repl() -> ExitCode {
    println!(
        "aevora {} repl — enter statements; :quit to leave",
        env!("CARGO_PKG_VERSION")
    );
    let mut it = Interp::new(Box::new(std::io::stdout()));
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut buf = String::new();
    loop {
        print!("{}", if buf.is_empty() { "> " } else { ". " });
        let _ = std::io::stdout().flush();
        let Some(Ok(line)) = lines.next() else { break };
        if buf.is_empty() && matches!(line.trim(), ":quit" | ":q" | ":exit") {
            break;
        }
        buf.push_str(&line);
        buf.push('\n');
        if open_depth(&buf) > 0 {
            continue;
        }
        let src = std::mem::take(&mut buf);
        match aevora_syntax::parse(&src) {
            Ok(prog) => match it.run_repl(&prog) {
                Ok(Some(v)) if !matches!(v.plain(), aevora_runtime::Value::None) => println!("{}", v.repr()),
                Ok(_) => {}
                Err(d) => eprint!("{}", d.render(&src, "<repl>")),
            },
            Err(d) => eprint!("{}", d.render(&src, "<repl>")),
        }
    }
    ExitCode::SUCCESS
}

fn real_main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        Some("run") => cmd_run(rest),
        Some("check") => cmd_check(rest),
        Some("explain") => cmd_explain(rest),
        Some("world") => cmd_world(rest),
        Some("repl") => cmd_repl(),
        Some("version" | "--version" | "-V") => {
            println!("aevora {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("help" | "--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => usage_error(&format!("unknown command `{other}`")),
    }
}

fn main() -> ExitCode {
    // Evaluation is recursive; run it on a thread with a large stack.
    let code = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(real_main)
        .expect("spawn main thread")
        .join();
    code.unwrap_or(ExitCode::from(101))
}
