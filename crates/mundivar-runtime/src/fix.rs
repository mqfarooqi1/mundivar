//! Fixes for `mundivar check` findings: edits to the source that resolve a
//! finding, offered only where the change is clear from the program itself.
//!
//! | finding | fix |
//! |---|---|
//! | W0301, a name never defined | the one defined name (or builtin) a typo away |
//! | W0601, a file effect a world does not permit | `allow fs_read` / `allow fs_write` in that world |
//! | W0601, `random` in a world without a seed | `seed 42` in that world |
//! | W0604, an effect missing from a `uses` list | the effect added to the list |
//! | W0313, an override that drops its unit | the unit after the number |
//!
//! A fix changes what the program means, so it is a proposal: `mundivar check`
//! shows it, and `mundivar check --fix` applies it and checks again.

use crate::builtins::BUILTINS;
use crate::check;
use mundivar_syntax::ast::{ExprKind, FnDef, Program, StmtKind, WorldItem};
use mundivar_syntax::{Diagnostic, Edit, Fix, Span};

/// The findings of `mundivar check`, each with a fix where one is clear.
pub fn check_with_fixes(src: &str, prog: &Program) -> Vec<Diagnostic> {
    let mut found = check::check(prog);
    let names = check::defined_names(prog);
    for d in &mut found {
        d.fix = fix_for(src, prog, &names, d).map(Box::new);
    }
    found
}

/// Apply every fix that does not overlap one applied before it. Returns the
/// new source and how many findings were fixed.
pub fn apply(src: &str, found: &[Diagnostic]) -> (String, usize) {
    let mut edits: Vec<&Edit> = Vec::new();
    let mut fixed = 0;
    for f in found.iter().filter_map(|d| d.fix.as_ref()) {
        let fresh: Vec<&Edit> = f.edits.iter().filter(|e| !edits.contains(e)).collect();
        let clash = fresh.iter().any(|e| {
            edits
                .iter()
                .any(|o| e.start < o.end.max(o.start + 1) && o.start < e.end.max(e.start + 1))
        });
        if clash {
            continue;
        }
        edits.extend(fresh);
        fixed += 1;
    }
    edits.sort_by(|a, b| b.start.cmp(&a.start).then(b.end.cmp(&a.end)));
    let mut out = src.to_string();
    for e in edits {
        out.replace_range(e.start..e.end, &e.text);
    }
    (out, fixed)
}

fn fix_for(src: &str, prog: &Program, names: &[String], d: &Diagnostic) -> Option<Fix> {
    let span = d.span?;
    match d.code {
        "W0301" => {
            let name = src.get(span.start..span.end)?;
            if names.iter().any(|n| n == name) {
                return None; // spelled right, but only worlds define it
            }
            let to = closest(name, names.iter().map(String::as_str).chain(BUILTINS.iter().copied()))?;
            Some(Fix {
                label: format!("rename `{name}` to `{to}`"),
                edits: vec![Edit {
                    start: span.start,
                    end: span.end,
                    text: to.to_string(),
                }],
            })
        }
        "W0601" => {
            let world = between(&d.message, "in world `", "`")?;
            let line = if d.message.contains("effect `random`") {
                "seed 42".to_string()
            } else {
                let kind = ["fs_read", "fs_write"]
                    .into_iter()
                    .find(|k| d.message.contains(&format!("effect `{k}`")))?;
                format!("allow {kind}")
            };
            let at = first_item(prog, world)?;
            let start = line_start(src, at.start);
            let indent: String = src[start..at.start].chars().take_while(|c| *c == ' ').collect();
            Some(Fix {
                label: format!("add `{line}` to world `{world}`"),
                edits: vec![Edit {
                    start,
                    end: start,
                    text: format!("{indent}{line}\n"),
                }],
            })
        }
        "W0604" => {
            let fname = between(&d.message, "`", "`")?;
            let kind = d.message.rsplit("reaches `").next()?.split('`').next()?;
            find_fn(prog, fname)?;
            // the `uses` list sits on the header line, after the name
            let line_end = src[span.end..].find('\n').map_or(src.len(), |i| span.end + i);
            let header = &src[span.end..line_end];
            let u = word_at(header, "uses")?;
            let list_start = span.end + u + "uses".len();
            let rest = &src[list_start..line_end];
            let lead = rest.len() - rest.trim_start().len();
            let mut end = list_start + lead;
            let first = ident_len(&src[end..]);
            if &src[end..end + first] == "none" {
                return Some(Fix {
                    label: format!("declare `uses {kind}` on `{fname}`"),
                    edits: vec![Edit {
                        start: end,
                        end: end + first,
                        text: kind.to_string(),
                    }],
                });
            }
            end += first;
            // further names: `, name`
            loop {
                let after = &src[end..line_end];
                let t = after.trim_start();
                let Some(t2) = t.strip_prefix(',') else { break };
                let t3 = t2.trim_start();
                let n = ident_len(t3);
                if n == 0 {
                    break;
                }
                end += (after.len() - t3.len()) + n;
            }
            Some(Fix {
                label: format!("add `{kind}` to the `uses` list of `{fname}`"),
                edits: vec![Edit {
                    start: end,
                    end,
                    text: format!(", {kind}"),
                }],
            })
        }
        "W0313" => {
            if !d.message.contains("but a plain number here") {
                return None;
            }
            let unit = between(&d.message, " is `", "` in `")?;
            let lit = src.get(span.start..span.end)?;
            if lit.replace('_', "").parse::<f64>().is_err() {
                return None;
            }
            let text = if unit.chars().all(|c| c.is_alphanumeric() || c == '_') {
                format!(" {unit}")
            } else {
                format!(" [{unit}]")
            };
            Some(Fix {
                label: format!("give `{lit}` the unit `{unit}`"),
                edits: vec![Edit {
                    start: span.end,
                    end: span.end,
                    text,
                }],
            })
        }
        _ => None,
    }
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let i = s.find(open)? + open.len();
    let j = s[i..].find(close)?;
    Some(&s[i..i + j])
}

fn line_start(src: &str, at: usize) -> usize {
    src[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn ident_len(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len())
}

/// Byte offset of `word` as a whole word in `s`.
fn word_at(s: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find(word) {
        let at = from + i;
        let before = s[..at].chars().next_back();
        let after = s[at + word.len()..].chars().next();
        let edge = |c: Option<char>| c.map_or(true, |c| !(c.is_alphanumeric() || c == '_'));
        if edge(before) && edge(after) {
            return Some(at);
        }
        from = at + word.len();
    }
    None
}

/// Where the first item of a world's body starts.
fn first_item(prog: &Program, world: &str) -> Option<Span> {
    prog.stmts.iter().find_map(|s| match &s.kind {
        StmtKind::World { name, items, .. } if name == world => items.iter().map(item_span).min_by_key(|s| s.start),
        _ => None,
    })
}

fn item_span(i: &WorldItem) -> Span {
    match i {
        WorldItem::Bind { span, .. } | WorldItem::Intervene { span, .. } | WorldItem::Allow(_, span) => *span,
        WorldItem::Assume(e) | WorldItem::Asof(e) | WorldItem::Seed(e) => e.span,
    }
}

fn find_fn<'a>(prog: &'a Program, name: &str) -> Option<&'a FnDef> {
    prog.stmts.iter().find_map(|s| match &s.kind {
        StmtKind::Fn(f) if f.name.as_deref() == Some(name) => Some(&**f),
        StmtKind::Assign { name: n, value, .. } if n == name => match &value.kind {
            ExprKind::Lambda(f) => Some(&**f),
            _ => None,
        },
        _ => None,
    })
}

/// The one candidate closest to `name` by edit distance, if it is close
/// (one edit for short names, two otherwise) and no other is as close.
fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = if name.chars().count() <= 4 { 1 } else { 2 };
    let mut best: Option<(&str, usize)> = None;
    let mut tie = false;
    for c in candidates {
        if c == name {
            return None;
        }
        let d = distance(name, c);
        if d > limit {
            continue;
        }
        match best {
            Some((b, bd)) if d == bd && b != c => tie = true,
            Some((_, bd)) if d >= bd => {}
            _ => {
                best = Some((c, d));
                tie = false;
            }
        }
    }
    if tie {
        None
    } else {
        best.map(|b| b.0)
    }
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_needs_one_clear_winner() {
        let c = ["revenue", "rev", "price", "prices"];
        assert_eq!(closest("revenu", c.iter().copied()), Some("revenue"));
        assert_eq!(closest("pric", c.iter().copied()), Some("price"));
        assert_eq!(closest("xyz", c.iter().copied()), None);
        // `prics` is one edit from both `price` and `prices`
        assert_eq!(closest("prics", c.iter().copied()), None);
    }
}
