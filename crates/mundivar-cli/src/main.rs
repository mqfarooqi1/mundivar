//! The `mundivar` command-line interface.

use mundivar_runtime::{Interp, STACK_BYTES};
use std::io::{BufRead, Write};
use std::process::ExitCode;

const USAGE: &str = "\
mundivar — a world-aware, evidence-native programming language (1.0 release candidate)

USAGE:
    mundivar run <file.mdv> [--evidence <out.json>] [--stats] [--seed <n>] [--max-steps <n>]
    mundivar check <file.mdv> [--signatures] [--json] [--fix]
                                         find mistakes without running; --signatures
                                         also prints each function's inferred types and units;
                                         --json prints findings, signatures and types as JSON
                                         --fix applies the fixes it offers, in place
    mundivar fmt [--check] <file.mdv>...   lay files out in the one Mundivar style, in place;
                                         --check lists the files that would change
    mundivar lsp                           language server on standard input and output,
                                         for editors (diagnostics, hover, go to
                                         definition, outline, formatting)
    mundivar mcp [--allow-read] [--allow-write]
                                         Model Context Protocol server on standard input
                                         and output, for AI agents (run, check, format,
                                         doc); file access is off unless allowed
    mundivar doc <file.mdv> [-o <out.md>]  describe the program's worlds, functions and
                                         questions as Markdown, without running it
    mundivar explain <file.mdv>            run, then print the evidence log as JSON
    mundivar world list <file.mdv> [--json]
                                         run, then list the worlds it declared
    mundivar world compare <file.mdv> <a> <b>
                                         run, then show how two worlds' definitions differ
    mundivar replay <file.mdv> <evidence.json>
                                         re-run with the recorded seed and check the
                                         evidence is reproduced exactly
    mundivar repl
    mundivar version
    mundivar help

Exit status: 0 success, 1 program error or failed check, 2 usage error.";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("error: {msg}\n\n{USAGE}");
    ExitCode::from(2)
}

fn read_source(path: &str) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|e| {
        eprintln!("error: cannot read `{path}`: {e}");
        if e.kind() == std::io::ErrorKind::InvalidData {
            eprintln!("  = hint: save the file as UTF-8");
        }
        ExitCode::from(1)
    })
}

/// Parse and run a file. Program output goes to stdout unless `quiet`.
/// On success returns the interpreter so callers can inspect worlds and evidence.
fn execute(path: &str, seed: i64, quiet: bool) -> Result<Interp, ExitCode> {
    execute_limited(path, seed, quiet, mundivar_runtime::interp::DEFAULT_MAX_STEPS)
}

/// `execute`, with a limit on steps (0: none).
fn execute_limited(path: &str, seed: i64, quiet: bool, max_steps: u64) -> Result<Interp, ExitCode> {
    let src = read_source(path)?;
    let prog = mundivar_syntax::parse(&src).map_err(|d| {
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
    it.max_steps = max_steps;
    it.source_fnv64 = Some(mundivar_runtime::hash::source_hash(&src));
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
    let mut max_steps = mundivar_runtime::interp::DEFAULT_MAX_STEPS;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--max-steps" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse().ok()) {
                    Some(n) => max_steps = n,
                    None => return usage_error("--max-steps needs a whole number (0 for no limit)"),
                }
            }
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
    let it = match execute_limited(&file, seed, false, max_steps) {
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
    let mut file = None;
    let (mut show_signatures, mut json, mut apply) = (false, false, false);
    for a in args {
        match a.as_str() {
            "--signatures" => show_signatures = true,
            "--json" => json = true,
            "--fix" => apply = true,
            o if o.starts_with("--") => return usage_error(&format!("unknown option `{o}` for `check`")),
            f if file.is_none() => file = Some(f.to_string()),
            _ => return usage_error("`check` needs exactly one file, and optionally --signatures, --json or --fix"),
        }
    }
    let Some(file) = file else {
        return usage_error("`check` needs exactly one file, and optionally --signatures, --json or --fix");
    };
    let file = &file;
    let mut src = match read_source(file) {
        Ok(s) => s,
        Err(c) => return c,
    };
    if apply {
        match mundivar_runtime::fix_source(&src) {
            Ok((text, n)) if n > 0 => {
                if let Err(e) = std::fs::write(file, &text) {
                    eprintln!("error: cannot write `{file}`: {e}");
                    return ExitCode::from(1);
                }
                eprintln!("fixed {n} finding(s) in {file}");
                src = text;
            }
            Ok(_) => eprintln!("nothing to fix in {file}"),
            Err(d) => {
                eprint!("{}", d.render(&src, file));
                return ExitCode::from(1);
            }
        }
    }
    if json {
        let report = mundivar_runtime::check_report(&src, file);
        println!("{}", report.pretty());
        return if report.get("errors").and_then(|e| e.as_i64()) == Some(0) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }
    let prog = match mundivar_syntax::parse(&src) {
        Ok(p) => p,
        Err(d) => {
            eprint!("{}", d.render(&src, file));
            return ExitCode::from(1);
        }
    };
    let findings = mundivar_runtime::fix::check_with_fixes(&src, &prog);
    let errors = findings.iter().filter(|d| !d.warning).count();
    for d in &findings {
        eprint!("{}", d.render(&src, file));
    }
    let warnings = findings.len() - errors;
    if show_signatures {
        for s in mundivar_runtime::types::signatures(&prog) {
            println!("{s}");
        }
    }
    println!("{file}: {errors} error(s), {warnings} warning(s)");
    if errors > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_fmt(args: &[String]) -> ExitCode {
    let check_only = args.iter().any(|a| a == "--check");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--check").collect();
    if files.is_empty() {
        return usage_error("`fmt` needs at least one file");
    }
    if let Some(f) = files.iter().find(|f| f.starts_with('-')) {
        return usage_error(&format!("unknown option `{f}` for `fmt`"));
    }
    let mut failed = false;
    let mut differ = 0;
    for file in files {
        let src = match read_source(file) {
            Ok(s) => s,
            Err(_) => {
                failed = true;
                continue;
            }
        };
        let formatted = match mundivar_syntax::format::format(&src) {
            Ok(t) => t,
            Err(d) => {
                eprint!("{}", d.render(&src, file));
                failed = true;
                continue;
            }
        };
        if formatted == src {
            continue;
        }
        differ += 1;
        if check_only {
            println!("would reformat {file}");
        } else if let Err(e) = std::fs::write(file, &formatted) {
            eprintln!("error: cannot write `{file}`: {e}");
            failed = true;
        } else {
            println!("formatted {file}");
        }
    }
    if failed || (check_only && differ > 0) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_lsp(args: &[String]) -> ExitCode {
    // editors may pass `--stdio`; standard input and output is the only transport
    if args.iter().any(|a| a != "--stdio") {
        return usage_error("`lsp` takes no arguments (it speaks on standard input and output)");
    }
    let stdin = std::io::stdin();
    match mundivar_runtime::lsp::serve(stdin.lock(), std::io::stdout().lock()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: language server stopped: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_mcp(args: &[String]) -> ExitCode {
    let mut opts = mundivar_runtime::mcp::Options::default();
    for a in args {
        match a.as_str() {
            "--allow-read" => opts.allow_read = true,
            "--allow-write" => opts.allow_write = true,
            other => {
                return usage_error(&format!(
                    "`mcp` does not take `{other}` (only --allow-read and --allow-write)"
                ))
            }
        }
    }
    let stdin = std::io::stdin();
    match mundivar_runtime::mcp::serve(stdin.lock(), std::io::stdout().lock(), opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: MCP server stopped: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_doc(args: &[String]) -> ExitCode {
    let (file, out) = match args {
        [file] => (file, None),
        [file, flag, out] if flag == "-o" => (file, Some(out)),
        _ => return usage_error("`doc` needs one file, and optionally `-o <out.md>`"),
    };
    let src = match read_source(file) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let title = std::path::Path::new(file)
        .file_name()
        .map_or_else(|| file.clone(), |n| n.to_string_lossy().into_owned());
    let page = match mundivar_runtime::doc::document(&src, &title) {
        Ok(p) => p,
        Err(d) => {
            eprint!("{}", d.render(&src, file));
            return ExitCode::from(1);
        }
    };
    match out {
        None => print!("{page}"),
        Some(path) => {
            if let Err(e) = std::fs::write(path, &page) {
                eprintln!("error: cannot write `{path}`: {e}");
                return ExitCode::from(1);
            }
            println!("wrote {path}");
        }
    }
    ExitCode::SUCCESS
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

/// The integer after `"<key>": ` in a pretty-printed evidence file.
fn evidence_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\": ");
    let rest = &text[text.find(&pat)? + pat.len()..];
    let end = rest.find([',', '\n']).unwrap_or(rest.len());
    Some(rest[..end].trim().trim_matches('"'))
}

fn cmd_replay(args: &[String]) -> ExitCode {
    let [file, evidence] = args else {
        return usage_error("usage: mundivar replay <file.mdv> <evidence.json>");
    };
    let recorded = match read_source(evidence) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let Some(seed) = evidence_field(&recorded, "seed").and_then(|s| s.parse::<i64>().ok()) else {
        eprintln!(
            "error: `{evidence}` has no seed; it was not written by `mundivar run --evidence` (version 2 or later)"
        );
        return ExitCode::from(1);
    };
    let src = match read_source(file) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let now = format!("{:016x}", mundivar_runtime::hash::source_hash(&src));
    if let Some(then) = evidence_field(&recorded, "source_fnv64") {
        if then != now {
            println!("note: `{file}` has changed since the evidence was recorded (source hash {then} -> {now})");
        }
    }
    let it = match execute(file, seed, true) {
        Ok(it) => it,
        Err(c) => return c,
    };
    let fresh = it.evidence_json().pretty();
    let (a, b): (Vec<&str>, Vec<&str>) = (
        recorded.trim_end().lines().collect(),
        fresh.trim_end().lines().collect(),
    );
    match a
        .iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .or(if a.len() != b.len() {
            Some(a.len().min(b.len()))
        } else {
            None
        }) {
        None => {
            println!("reproduced: {} evidence lines identical (seed {seed})", a.len());
            ExitCode::SUCCESS
        }
        Some(i) => {
            println!("NOT reproduced: first difference at line {} of the evidence", i + 1);
            println!("  recorded: {}", a.get(i).copied().unwrap_or("(end of file)"));
            println!("  now:      {}", b.get(i).copied().unwrap_or("(end of file)"));
            ExitCode::from(1)
        }
    }
}

fn cmd_world(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("list") => {
            let (file, json) = match args {
                [_, file] => (file, false),
                [_, file, flag] if flag == "--json" => (file, true),
                [_, flag, file] if flag == "--json" => (file, true),
                _ => return usage_error("usage: mundivar world list <file> [--json]"),
            };
            let it = match execute(file, 0, true) {
                Ok(it) => it,
                Err(c) => return c,
            };
            if json {
                println!("{}", it.worlds_json().pretty());
                return ExitCode::SUCCESS;
            }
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
                return usage_error("usage: mundivar world compare <file> <a> <b>");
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

/// Net `{`/`(`/`[` depth outside strings and comments; used with the
/// block rule in `cmd_repl` to decide when a REPL entry is complete.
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
        "mundivar {} repl — enter statements; :quit to leave",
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
        // Keep reading inside brackets, and inside an indented block until
        // a blank line ends it.
        let in_block = buf.lines().any(|l| l.trim_end().ends_with(':'));
        if open_depth(&buf) > 0 || (in_block && !line.trim().is_empty()) {
            continue;
        }
        let src = std::mem::take(&mut buf);
        match mundivar_syntax::parse(&src) {
            Ok(prog) => match it.run_repl(&prog) {
                Ok(Some(v)) if !matches!(v.plain(), mundivar_runtime::Value::None) => println!("{}", v.repr()),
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
        Some("fmt") => cmd_fmt(rest),
        Some("doc") => cmd_doc(rest),
        Some("lsp") => cmd_lsp(rest),
        Some("mcp") => cmd_mcp(rest),
        Some("explain") => cmd_explain(rest),
        Some("world") => cmd_world(rest),
        Some("replay") => cmd_replay(rest),
        Some("repl") => cmd_repl(),
        Some("version" | "--version" | "-V") => {
            println!("mundivar {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("help" | "--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(file) if file.ends_with(".mdv") => {
            eprintln!("error: unknown command `{file}`\n  = hint: to run a program, write `mundivar run {file}`");
            ExitCode::from(2)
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
