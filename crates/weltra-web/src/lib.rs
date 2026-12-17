//! Weltra in the browser. The website's playground loads this crate built
//! for `wasm32-unknown-unknown` and calls one entry point, `weltra_call`,
//! with an operation number and the program's source. Every answer is a
//! JSON object, so the page needs no bindings generator.
//!
//! | op | does | answer |
//! |---|---|---|
//! | 0 | `weltra run` | `stdout`, `error`, `evidence` |
//! | 1 | `weltra check --signatures` | `diagnostics`, `signatures`, `types` |
//! | 2 | `weltra fmt` | `text` or `error` |
//! | 3 | `weltra doc` | `text` or `error` |
//!
//! The same functions run in the tests on the host, so what the playground
//! shows is what the command line prints.

use weltra_runtime::{check, doc, types, Json};
use weltra_syntax::Diagnostic;

pub const RUN: u32 = 0;
pub const CHECK: u32 = 1;
pub const FORMAT: u32 = 2;
pub const DOC: u32 = 3;

/// A diagnostic as JSON, with the text `weltra` prints for it.
fn diagnostic(d: &Diagnostic, src: &str) -> Json {
    let mut fields = vec![
        ("code", Json::str(d.code)),
        ("message", Json::str(&d.message)),
        ("warning", Json::Bool(d.warning)),
        ("rendered", Json::str(d.render(src, "playground.wlt"))),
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
    Json::obj(fields)
}

/// Answer one request from the page.
pub fn respond(op: u32, src: &str, seed: i64) -> Json {
    match op {
        RUN => {
            let out = weltra_runtime::run_source(src, seed);
            Json::obj(vec![
                ("stdout", Json::str(out.stdout)),
                ("error", out.error.map_or(Json::Null, |d| diagnostic(&d, src))),
                ("evidence", out.evidence),
            ])
        }
        CHECK => match weltra_syntax::parse(src) {
            Err(d) => Json::obj(vec![("diagnostics", Json::Arr(vec![diagnostic(&d, src)]))]),
            Ok(prog) => {
                let found = check::check(&prog);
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
                Json::obj(vec![
                    (
                        "diagnostics",
                        Json::Arr(found.iter().map(|d| diagnostic(d, src)).collect()),
                    ),
                    (
                        "signatures",
                        Json::Arr(inferred.functions.into_iter().map(|(_, s)| Json::str(s)).collect()),
                    ),
                    ("types", Json::Arr(defs)),
                ])
            }
        },
        FORMAT => match weltra_syntax::format::format(src) {
            Ok(text) => Json::obj(vec![("text", Json::str(text))]),
            Err(d) => Json::obj(vec![("error", diagnostic(&d, src))]),
        },
        DOC => match doc::document(src, "playground.wlt") {
            Ok(text) => Json::obj(vec![("text", Json::str(text))]),
            Err(d) => Json::obj(vec![("error", diagnostic(&d, src))]),
        },
        _ => Json::obj(vec![("error", Json::str(format!("unknown operation {op}")))]),
    }
}

#[cfg(target_arch = "wasm32")]
mod exports {
    use std::cell::RefCell;

    thread_local! {
        static ANSWER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    /// Reserve `len` bytes for the page to write the source into.
    #[no_mangle]
    pub extern "C" fn weltra_alloc(len: usize) -> *mut u8 {
        let mut buf = Vec::<u8>::with_capacity(len.max(1));
        let ptr = buf.as_mut_ptr();
        std::mem::forget(buf);
        ptr
    }

    /// Release bytes reserved by `weltra_alloc`.
    #[no_mangle]
    pub extern "C" fn weltra_free(ptr: *mut u8, len: usize) {
        // SAFETY: `ptr` and `len` come from one `weltra_alloc(len)` call.
        unsafe { drop(Vec::from_raw_parts(ptr, 0, len.max(1))) }
    }

    /// Run operation `op` on the UTF-8 source at `ptr..ptr+len`. Returns a
    /// pointer to the JSON answer; `weltra_answer_len` gives its length.
    /// The answer stays valid until the next call.
    #[no_mangle]
    pub extern "C" fn weltra_call(op: u32, ptr: *const u8, len: usize, seed: i64) -> *const u8 {
        // SAFETY: the page wrote `len` bytes at `ptr`, reserved by `weltra_alloc`.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let src = String::from_utf8_lossy(bytes);
        let answer = super::respond(op, &src, seed).compact().into_bytes();
        ANSWER.with(|a| {
            *a.borrow_mut() = answer;
            a.borrow().as_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn weltra_answer_len() -> usize {
        ANSWER.with(|a| a.borrow().len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MVP: &str = include_str!("../../../examples/mvp_profit.wlt");

    #[test]
    fn run_answers_with_the_printed_output_and_evidence() {
        let a = respond(RUN, MVP, 0);
        let out = a.get("stdout").and_then(Json::as_str).unwrap();
        assert!(out.contains("Change: +1000"), "{out}");
        assert_eq!(a.get("error"), Some(&Json::Null));
        assert!(a.get("evidence").is_some());
    }

    #[test]
    fn errors_carry_their_position_and_rendered_text() {
        let a = respond(RUN, "x = 1\nshow y\n", 0);
        let e = a.get("error").unwrap();
        assert_eq!(e.get("line").and_then(Json::as_i64), Some(2));
        assert!(e
            .get("rendered")
            .and_then(Json::as_str)
            .unwrap()
            .contains("playground.wlt:2"));
    }

    #[test]
    fn check_gives_signatures_and_types() {
        let a = respond(CHECK, "fn largest(xs) = max(xs)\nworld a:\n    n = 2\n", 0);
        assert!(a.compact().contains("fn largest(xs: list[T]) -> T"), "{}", a.compact());
        assert!(a.compact().contains(r#""name":"n","type":"num""#), "{}", a.compact());
    }

    #[test]
    fn format_and_doc_answer_text() {
        assert!(respond(FORMAT, "x=1\n", 0).get("text").is_some());
        assert!(respond(DOC, MVP, 0)
            .get("text")
            .and_then(Json::as_str)
            .unwrap()
            .contains("baseline"));
        assert!(respond(9, "", 0).get("error").is_some());
    }
}
