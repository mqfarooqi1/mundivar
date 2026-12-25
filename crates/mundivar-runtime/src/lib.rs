//! Mundivar runtime: values, worlds, evidence, attribution and the interpreter.

pub mod attribution;
pub mod builtins;
pub mod check;
pub mod doc;
pub mod evidence;
pub mod fix;
pub mod hash;
pub mod interp;
pub mod json;
pub mod lsp;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
pub mod numeric;
mod publish;
pub mod types;
pub mod value;

pub use interp::{Interp, Stats};
pub use json::Json;
pub use value::Value;

use mundivar_syntax::Diagnostic;
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

/// Stack size for the interpreter thread. Evaluation is recursive; the
/// interpreter also enforces `interp::MAX_DEPTH`, and this leaves ample room.
pub const STACK_BYTES: usize = 256 * 1024 * 1024;

/// A `Write` sink that collects output in memory.
#[derive(Clone, Default)]
pub struct SharedBuf(pub Rc<RefCell<Vec<u8>>>);

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SharedBuf {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }
}

#[derive(Debug, Clone)]
pub struct RunOutput {
    pub stdout: String,
    pub error: Option<Diagnostic>,
    pub evidence: Json,
    pub stats: Stats,
}

/// How a host runs a program: the seed, the step limit (0 for none) and the
/// effects it turns off everywhere.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub seed: i64,
    pub max_steps: u64,
    pub denied: Vec<&'static str>,
}

impl Default for RunOptions {
    fn default() -> RunOptions {
        RunOptions {
            seed: 0,
            max_steps: interp::DEFAULT_MAX_STEPS,
            denied: Vec::new(),
        }
    }
}

/// Like `run_source`, with the host's options.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_source_with(src: &str, opts: RunOptions) -> RunOutput {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || run_here(&src, &opts))
        .expect("spawn interpreter thread")
        .join()
        .expect("interpreter thread panicked")
}

/// Parse and run `src` on a dedicated thread, capturing output.
/// Used by the test-suite and by embedders.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_source(src: &str, seed: i64) -> RunOutput {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || run_source_here(&src, seed))
        .expect("spawn interpreter thread")
        .join()
        .expect("interpreter thread panicked")
}

/// In WebAssembly there are no threads: the program runs on the caller's
/// stack, whose size the embedding module sets at link time.
#[cfg(target_arch = "wasm32")]
pub fn run_source(src: &str, seed: i64) -> RunOutput {
    run_source_here(src, seed)
}

/// Parse and run `src` on the current thread, capturing output. The caller
/// needs a stack of about `STACK_BYTES` for deeply nested programs.
pub fn run_source_here(src: &str, seed: i64) -> RunOutput {
    run_here(
        src,
        &RunOptions {
            seed,
            ..RunOptions::default()
        },
    )
}

fn run_here(src: &str, opts: &RunOptions) -> RunOutput {
    let buf = SharedBuf::default();
    let mut it = Interp::new(Box::new(buf.clone()));
    it.set_seed(opts.seed);
    it.max_steps = opts.max_steps;
    it.host_denied = opts.denied.clone();
    it.source_fnv64 = Some(hash::source_hash(src));
    let error = match mundivar_syntax::parse(src) {
        Ok(prog) => it.run(&prog).err(),
        Err(d) => Some(d),
    };
    RunOutput {
        stdout: buf.text(),
        error,
        evidence: it.evidence_json(),
        stats: it.stats.clone(),
    }
}

/// A diagnostic as JSON, with the text `mundivar` prints for it.
pub fn diagnostic_json(d: &Diagnostic, src: &str, file: &str) -> Json {
    let mut fields = vec![
        ("code", Json::str(d.code)),
        ("message", Json::str(&d.message)),
        ("warning", Json::Bool(d.warning)),
        ("rendered", Json::str(d.render(src, file))),
    ];
    if let Some(h) = &d.hint {
        fields.push(("hint", Json::str(h)));
    }
    if let Some(s) = d.span {
        fields.push(("line", Json::Int(s.line as i64)));
        fields.push(("col", Json::Int(s.col as i64)));
        fields.push(("start", Json::Int(s.start as i64)));
        fields.push(("end", Json::Int(s.end as i64)));
    }
    if let Some(f) = &d.fix {
        let edits = f
            .edits
            .iter()
            .map(|e| {
                let (line, col) = line_col(src, e.start);
                Json::obj(vec![
                    ("start", Json::Int(e.start as i64)),
                    ("end", Json::Int(e.end as i64)),
                    ("line", Json::Int(line as i64)),
                    ("col", Json::Int(col as i64)),
                    ("text", Json::str(&e.text)),
                ])
            })
            .collect();
        fields.push((
            "fix",
            Json::obj(vec![("label", Json::str(&f.label)), ("edits", Json::Arr(edits))]),
        ));
    }
    Json::obj(fields)
}

/// Line and column (from 1, in characters) of a byte offset.
fn line_col(src: &str, at: usize) -> (usize, usize) {
    let before = &src[..at.min(src.len())];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

/// `mundivar check --fix`: apply the fixes of the current findings, then
/// check the result again (fixing one finding can reveal or resolve
/// another). Returns the new source and how many findings were fixed.
pub fn fix_source(src: &str) -> Result<(String, usize), Diagnostic> {
    let mut text = src.to_string();
    let mut total = 0;
    for _ in 0..4 {
        let prog = mundivar_syntax::parse(&text)?;
        let found = fix::check_with_fixes(&text, &prog);
        let (next, n) = fix::apply(&text, &found);
        if n == 0 || next == text {
            break;
        }
        total += n;
        text = next;
    }
    Ok((text, total))
}

/// What `mundivar check --json` prints: the findings, each function's
/// inferred signature, and the inferred type of every definition. A program
/// that does not parse has one finding, the parse error, and nothing else.
pub fn check_report(src: &str, file: &str) -> Json {
    let (found, signatures, defs) = match mundivar_syntax::parse(src) {
        Err(d) => (vec![d], Vec::new(), Vec::new()),
        Ok(prog) => {
            let inferred = types::infer_program(&prog);
            let defs = inferred
                .definitions
                .iter()
                .map(|(w, n, t)| {
                    Json::obj(vec![
                        ("world", w.as_ref().map_or(Json::Null, Json::str)),
                        ("name", Json::str(n)),
                        ("type", Json::str(types::type_text(t))),
                    ])
                })
                .collect();
            let sigs = inferred.functions.into_iter().map(|(_, s)| Json::str(s)).collect();
            (fix::check_with_fixes(src, &prog), sigs, defs)
        }
    };
    let errors = found.iter().filter(|d| !d.warning).count();
    Json::obj(vec![
        ("mundivar_check_version", Json::Int(1)),
        ("file", Json::str(file)),
        ("errors", Json::Int(errors as i64)),
        ("warnings", Json::Int((found.len() - errors) as i64)),
        (
            "diagnostics",
            Json::Arr(found.iter().map(|d| diagnostic_json(d, src, file)).collect()),
        ),
        ("signatures", Json::Arr(signatures)),
        ("types", Json::Arr(defs)),
    ])
}
