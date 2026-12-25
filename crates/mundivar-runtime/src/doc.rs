//! `mundivar doc`: a page describing a program, written without running it.
//!
//! The page lists the program's worlds and, for each derived world, what it
//! changes from its parent; the functions with their inferred units and
//! declared effects; metrics, units and bundles; the questions the program
//! asks (`compare`, `explain`, `sensitivity`) and the checks it makes; and
//! what `mundivar check` would warn about. A comment directly above a world,
//! definition or function becomes its description, and a comment block at the
//! top of the file becomes the page's introduction.

use crate::check;
use mundivar_syntax::ast::*;
use mundivar_syntax::printer::Printer;
use mundivar_syntax::Diagnostic;
use std::collections::HashMap;

struct WorldDoc<'a> {
    name: String,
    parent: Option<String>,
    items: &'a [WorldItem],
    line: u32,
}

struct Doc<'a> {
    p: Printer<'a>,
    /// comments on a line of their own, by line
    comments: HashMap<u32, String>,
    /// comments ending a line of code, by line
    trailing: HashMap<u32, String>,
    out: String,
}

/// The Markdown page for `src`, titled `title` (usually the file name).
pub fn document(src: &str, title: &str) -> Result<String, Diagnostic> {
    let prog = mundivar_syntax::parse(src)?;
    let (comments, trailing) = comment_lines(src)?;
    let mut d = Doc {
        p: Printer::with_source(src),
        comments,
        trailing,
        out: String::new(),
    };
    d.page(&prog, title);
    Ok(d.out)
}

/// Comments by line: those on a line of their own, and those ending a line
/// of code. Test directives (`expect-check:`) are left out.
pub(crate) type Lines = HashMap<u32, String>;

pub(crate) fn comment_lines(src: &str) -> Result<(Lines, Lines), Diagnostic> {
    let mut own_line = HashMap::new();
    let mut trailing = HashMap::new();
    for (line, text, own) in mundivar_syntax::format::line_comments(src)? {
        if text.starts_with("expect-check:") {
            continue;
        }
        if own {
            own_line.insert(line, text);
        } else {
            trailing.insert(line, text);
        }
    }
    Ok((own_line, trailing))
}

/// The run of comment lines directly above `line`, joined.
pub(crate) fn comment_above(comments: &Lines, line: u32) -> Option<String> {
    let mut lines = Vec::new();
    let mut l = line.checked_sub(1)?;
    while l > 0 {
        match comments.get(&l) {
            Some(t) => lines.push(t.as_str()),
            None => break,
        }
        l -= 1;
    }
    lines.reverse();
    let text = lines.join(" ").trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Text for a Markdown table cell or inline code span.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn code(s: &str) -> String {
    format!("`{}`", cell(s))
}

fn item_line(it: &WorldItem) -> u32 {
    match it {
        WorldItem::Bind { span, .. } | WorldItem::Intervene { span, .. } | WorldItem::Allow(_, span) => span.line,
        WorldItem::Assume(e) | WorldItem::Asof(e) | WorldItem::Seed(e) => e.span.line,
    }
}

impl Doc<'_> {
    fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn e(&self, x: &Expr) -> String {
        self.p.expr(x)
    }

    /// The comment lines directly above `line`, joined; `None` if there are none.
    fn about(&self, line: u32) -> Option<String> {
        comment_above(&self.comments, line)
    }

    /// A description for code on `line`: the comments above it, else the
    /// comment ending that line.
    fn note(&self, line: u32) -> Option<String> {
        self.about(line).or_else(|| self.trailing.get(&line).cloned())
    }

    /// The comment block that opens the file, if it is not directly above
    /// the first statement's own description (a blank line separates them)
    /// or the file has nothing else to describe it.
    fn intro(&self, first_line: u32) -> (Option<String>, u32) {
        let mut lines = Vec::new();
        let mut l = 1;
        while let Some(t) = self.comments.get(&l) {
            lines.push(t.as_str());
            l += 1;
        }
        let text = lines.join(" ").trim().to_string();
        if text.is_empty() {
            return (None, 0);
        }
        // the intro's lines are not also the first statement's description
        let used = if l == first_line { l - 1 } else { 0 };
        (Some(text), used)
    }

    fn page(&mut self, prog: &Program, title: &str) {
        self.line(&format!("# {title}"));
        self.line("");
        let first = prog.stmts.first().map_or(0, |s| s.span.line);
        let (intro, intro_end) = self.intro(first);
        if let Some(t) = intro {
            self.line(&t);
            self.line("");
        }
        // comments used as the intro are not repeated as a description
        for l in 1..=intro_end {
            self.comments.remove(&l);
        }

        let worlds = collect_worlds(prog);
        let merges = collect_merges(prog);
        if !worlds.is_empty() || !merges.is_empty() {
            self.worlds(&worlds, &merges);
        }
        self.functions(prog);
        self.definitions(prog);
        self.questions(prog);
        self.warnings(prog);
        while self.out.ends_with("\n\n") {
            self.out.pop();
        }
    }

    fn worlds(&mut self, worlds: &[WorldDoc], merges: &[(String, Vec<String>, u32)]) {
        self.line("## Worlds");
        self.line("");
        let mut names: Vec<String> = worlds
            .iter()
            .map(|w| match &w.parent {
                Some(p) => format!("{} (from {})", code(&w.name), code(p)),
                None => code(&w.name),
            })
            .collect();
        for (m, from, _) in merges {
            let from: Vec<String> = from.iter().map(|f| code(f)).collect();
            names.push(format!("{} (merging {})", code(m), from.join(" and ")));
        }
        self.line(&format!("{} in all: {}.", names.len(), names.join(", ")));
        self.line("");
        for w in worlds {
            self.world(w, worlds);
        }
        for (m, from, line) in merges {
            let from: Vec<String> = from.iter().map(|f| code(f)).collect();
            self.line(&format!("### {}, merging {}", code(m), from.join(" and ")));
            self.line("");
            if let Some(t) = self.note(*line) {
                self.line(&t);
                self.line("");
            }
            self.line("Takes the changes of each world it merges; refused if two of them change the same definition differently.");
            self.line("");
        }
    }

    /// The definition of `name` that world `w` inherits or holds, as text.
    fn definition_in(&self, w: Option<&str>, name: &str, worlds: &[WorldDoc]) -> Option<(String, bool)> {
        let mut cur = w.map(str::to_string);
        let mut steps = 0;
        while let Some(c) = cur {
            let wd = worlds.iter().find(|x| x.name == c)?;
            for it in wd.items {
                match it {
                    WorldItem::Bind { name: n, expr, .. } if n == name => return Some((self.e(expr), false)),
                    WorldItem::Intervene { name: n, expr, .. } if n == name => return Some((self.e(expr), true)),
                    _ => {}
                }
            }
            cur = wd.parent.clone();
            steps += 1;
            if steps > 1000 {
                break;
            }
        }
        None
    }

    /// Every name defined in `w` or its ancestors.
    fn all_names(w: &str, worlds: &[WorldDoc]) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = Some(w.to_string());
        let mut steps = 0;
        while let Some(c) = cur {
            let Some(wd) = worlds.iter().find(|x| x.name == c) else {
                break;
            };
            for it in wd.items {
                if let WorldItem::Bind { name, .. } | WorldItem::Intervene { name, .. } = it {
                    if !out.contains(name) {
                        out.push(name.clone());
                    }
                }
            }
            cur = wd.parent.clone();
            steps += 1;
            if steps > 1000 {
                break;
            }
        }
        out
    }

    fn world(&mut self, w: &WorldDoc, worlds: &[WorldDoc]) {
        let heading = match &w.parent {
            Some(p) => format!("### {}, from {}", code(&w.name), code(p)),
            None => format!("### {}", code(&w.name)),
        };
        self.line(&heading);
        self.line("");
        if let Some(t) = self.about(w.line) {
            self.line(&t);
            self.line("");
        }
        // items written on the world's own line share its description
        let notes: Vec<Option<String>> = w
            .items
            .iter()
            .map(|it| {
                let l = item_line(it);
                if l == w.line {
                    None
                } else {
                    self.note(l)
                }
            })
            .collect();
        let with_notes = notes.iter().any(Option::is_some);
        let mut rows = Vec::new();
        let mut own = Vec::new();
        for (it, note) in w.items.iter().zip(&notes) {
            let (name, expr, is_do) = match it {
                WorldItem::Bind { name, expr, .. } => (name, expr, false),
                WorldItem::Intervene { name, expr, .. } => (name, expr, true),
                _ => continue,
            };
            own.push(name.clone());
            let now = if is_do {
                format!("held at {} (`do`)", code(&self.e(expr)))
            } else {
                code(&self.e(expr))
            };
            let mut row = vec![code(name), now];
            if let Some(p) = &w.parent {
                row.push(match self.definition_in(Some(p), name, worlds) {
                    Some((t, true)) => format!("held at {}", code(&t)),
                    Some((t, false)) => code(&t),
                    None => "new".to_string(),
                });
            }
            if with_notes {
                row.push(note.clone().map(|n| cell(&n)).unwrap_or_default());
            }
            rows.push(row);
        }
        if !rows.is_empty() {
            let mut head = vec!["Name".to_string(), "Definition".to_string()];
            if let Some(p) = &w.parent {
                head.push(format!("Was, in {}", code(p)));
            }
            if with_notes {
                head.push("Note".into());
            }
            self.line(&format!("| {} |", head.join(" | ")));
            self.line(&format!("|{}", "---|".repeat(head.len())));
            for r in rows {
                self.line(&format!("| {} |", r.join(" | ")));
            }
            self.line("");
        }
        if let Some(p) = &w.parent {
            let inherited = Self::all_names(p, worlds)
                .into_iter()
                .filter(|n| !own.contains(n))
                .count();
            if inherited > 0 {
                let s = if inherited == 1 { "" } else { "s" };
                self.line(&format!(
                    "Inherits {inherited} other definition{s} from {} unchanged.",
                    code(p)
                ));
                self.line("");
            }
        }
        let mut settings = Vec::new();
        for it in w.items {
            match it {
                WorldItem::Allow(caps, _) => settings.push(format!(
                    "permits {}",
                    caps.iter().map(|c| code(c)).collect::<Vec<_>>().join(", ")
                )),
                WorldItem::Seed(e) => settings.push(format!("random seed {}", code(&self.e(e)))),
                WorldItem::Asof(e) => settings.push(format!("as of {}", code(&self.e(e)))),
                WorldItem::Assume(e) => settings.push(format!("assumes {}", code(&self.e(e)))),
                _ => {}
            }
        }
        if !settings.is_empty() {
            let mut s = settings.join("; ");
            s.replace_range(..1, &s[..1].to_uppercase());
            self.line(&format!("{s}."));
            self.line("");
        }
    }

    fn functions(&mut self, prog: &Program) {
        let sigs: HashMap<String, String> = crate::types::signatures(prog)
            .into_iter()
            .filter_map(|s| {
                let body = s.strip_prefix("fn ")?;
                let name = body.split('(').next()?.to_string();
                Some((name, body.to_string()))
            })
            .collect();
        let mut rows = Vec::new();
        for s in &prog.stmts {
            let (name, f) = match &s.kind {
                StmtKind::Fn(f) => match &f.name {
                    Some(n) => (n.clone(), f),
                    None => continue,
                },
                StmtKind::Assign { name, value } => match &value.kind {
                    ExprKind::Lambda(f) => (name.clone(), f),
                    _ => continue,
                },
                _ => continue,
            };
            let units = sigs
                .get(&name)
                .map(|t| code(t))
                .unwrap_or_else(|| code(&format!("{name}({})", f.params.join(", "))));
            let effects = match f.uses.as_deref() {
                Some([]) => "none (pure)".to_string(),
                Some(list) => list.iter().map(|e| code(e)).collect::<Vec<_>>().join(", "),
                None => "not declared".to_string(),
            };
            rows.push((units, effects, self.note(s.span.line).map(|n| cell(&n))));
        }
        if rows.is_empty() {
            return;
        }
        let with_notes = rows.iter().any(|r| r.2.is_some());
        self.line("## Functions");
        self.line("");
        self.line(
            "Types and units are inferred from each body: `T` and `U` stand for any type, `'a` and `'b` for any unit, \
             and `1` for a plain number; a parameter shown without a type can be anything.",
        );
        self.line("");
        if with_notes {
            self.line("| Function and units | Effects | Note |");
            self.line("|---|---|---|");
        } else {
            self.line("| Function and units | Effects |");
            self.line("|---|---|");
        }
        for (units, effects, note) in rows {
            match (with_notes, note) {
                (true, n) => self.line(&format!("| {units} | {effects} | {} |", n.unwrap_or_default())),
                (false, _) => self.line(&format!("| {units} | {effects} |")),
            }
        }
        self.line("");
    }

    fn definitions(&mut self, prog: &Program) {
        let mut metrics = Vec::new();
        let mut units = Vec::new();
        let mut bundles = Vec::new();
        for s in &prog.stmts {
            let note = self.note(s.span.line).map(|n| format!(": {n}")).unwrap_or_default();
            match &s.kind {
                StmtKind::Metric { name, expr } => {
                    metrics.push(format!("- {} = {}{note}", code(name), code(&self.e(expr))))
                }
                StmtKind::UnitDef { name, value } => {
                    units.push(format!("- {} = {}{note}", code(name), code(&self.e(value))))
                }
                StmtKind::Group { name, members } => bundles.push(format!(
                    "- {} attributes {} together{note}",
                    code(name),
                    members.iter().map(|m| code(m)).collect::<Vec<_>>().join(", ")
                )),
                _ => {}
            }
        }
        for (title, list) in [("Metrics", metrics), ("Units", units), ("Bundles", bundles)] {
            if list.is_empty() {
                continue;
            }
            self.line(&format!("## {title}"));
            self.line("");
            for l in list {
                self.line(&l);
            }
            self.line("");
        }
    }

    fn questions(&mut self, prog: &Program) {
        let mut asks = Vec::new();
        let mut checks = Vec::new();
        for s in &prog.stmts {
            match &s.kind {
                StmtKind::Compare { target, worlds } if worlds.len() == 1 => asks.push(format!(
                    "- What is {} in {}?",
                    code(&self.e(target)),
                    code(&self.e(&worlds[0]))
                )),
                StmtKind::Compare { target, worlds } => asks.push(format!(
                    "- How does {} differ across {}?",
                    code(&self.e(target)),
                    worlds.iter().map(|w| code(&self.e(w))).collect::<Vec<_>>().join(", ")
                )),
                StmtKind::ExplainChange {
                    target,
                    from,
                    to,
                    attribute,
                } => {
                    let by = attribute
                        .as_ref()
                        .map(|a| {
                            format!(
                                ", attributed to {}",
                                a.iter().map(|n| code(n)).collect::<Vec<_>>().join(", ")
                            )
                        })
                        .unwrap_or_default();
                    asks.push(format!(
                        "- Why does {} change from {} to {}{by}?",
                        code(&self.e(target)),
                        code(&self.e(from)),
                        code(&self.e(to))
                    ))
                }
                StmtKind::Explain(e) => asks.push(format!("- Where does {} come from?", code(&self.e(e)))),
                StmtKind::Sensitivity {
                    target,
                    world,
                    by,
                    variance,
                } => {
                    let by = by
                        .as_ref()
                        .map(|b| format!(" when each input moves by {}", code(&self.e(b))))
                        .unwrap_or_default();
                    let what = if *variance { "uncertain inputs" } else { "inputs" };
                    asks.push(format!(
                        "- Which {what} of {} in {} matter most{by}?",
                        code(&self.e(target)),
                        code(&self.e(world))
                    ))
                }
                StmtKind::Verify(e) => checks.push(format!("- verifies {}", code(&self.e(e)))),
                StmtKind::Assume(e) => checks.push(format!("- assumes {}", code(&self.e(e)))),
                StmtKind::Require(es) => {
                    for e in es {
                        checks.push(format!("- requires {}", code(&self.e(e))));
                    }
                }
                _ => {}
            }
        }
        if !asks.is_empty() {
            self.line("## Questions asked");
            self.line("");
            for a in asks {
                self.line(&a);
            }
            self.line("");
        }
        if !checks.is_empty() {
            self.line("## Checks");
            self.line("");
            for c in checks {
                self.line(&c);
            }
            self.line("");
        }
    }

    fn warnings(&mut self, prog: &Program) {
        let found = check::check(prog);
        if found.is_empty() {
            self.line("`mundivar check` finds nothing to report.");
            self.line("");
            return;
        }
        self.line("## What `mundivar check` reports");
        self.line("");
        for d in found {
            let at = d.span.map(|s| format!(" (line {})", s.line)).unwrap_or_default();
            let kind = if d.warning { "warning" } else { "error" };
            self.line(&format!("- {kind} {}{at}: {}", d.code, d.message));
        }
        self.line("");
    }
}

/// `w = merge(a, b, …)` with worlds named directly.
fn collect_merges(prog: &Program) -> Vec<(String, Vec<String>, u32)> {
    let mut out = Vec::new();
    for s in &prog.stmts {
        let StmtKind::Assign { name, value } = &s.kind else {
            continue;
        };
        let ExprKind::Call(f, args) = &value.kind else { continue };
        if !matches!(&f.kind, ExprKind::Ident(n) if n == "merge") {
            continue;
        }
        let names: Option<Vec<String>> = args
            .iter()
            .map(|a| match &a.kind {
                ExprKind::Ident(n) => Some(n.clone()),
                _ => None,
            })
            .collect();
        if let Some(names) = names {
            out.push((name.clone(), names, s.span.line));
        }
    }
    out
}

fn collect_worlds(prog: &Program) -> Vec<WorldDoc<'_>> {
    let mut out = Vec::new();
    for s in &prog.stmts {
        match &s.kind {
            StmtKind::World { name, parent, items } => out.push(WorldDoc {
                name: name.clone(),
                parent: parent.clone(),
                items,
                line: s.span.line,
            }),
            StmtKind::Assign { name, value } => {
                if let ExprKind::Fork { base, items } = &value.kind {
                    if let ExprKind::Ident(b) = &base.kind {
                        out.push(WorldDoc {
                            name: name.clone(),
                            parent: Some(b.clone()),
                            items,
                            line: s.span.line,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::document;

    #[test]
    fn comments_become_descriptions_and_notes() {
        let src = "# A pricing study.\n\n# The plan as approved.\nworld base:\n    # list price\n    price = 10 usd\n    qty = 3  # units per order\n# Cheaper, held demand.\nsale = base with price = 8 usd\n";
        let page = document(src, "t.mdv").unwrap();
        assert!(page.starts_with("# t.mdv\n\nA pricing study.\n"), "{page}");
        assert!(page.contains("### `base`\n\nThe plan as approved.\n"), "{page}");
        assert!(page.contains("| `price` | `10 usd` | list price |"), "{page}");
        assert!(page.contains("| `qty` | `3` | units per order |"), "{page}");
        assert!(
            page.contains("### `sale`, from `base`\n\nCheaper, held demand.\n"),
            "{page}"
        );
        assert!(page.contains("| `price` | `8 usd` | `10 usd` |"), "{page}");
        assert!(
            page.contains("Inherits 1 other definition from `base` unchanged."),
            "{page}"
        );
    }

    #[test]
    fn functions_questions_and_warnings() {
        let src = "fn roll() uses random = random()\nfn speed(d, t) = d / t\nworld a:\n    x = 1\nworld b from a:\n    x = \"one\"\ncompare x across a, b\nsensitivity x in a\n";
        let page = document(src, "t.mdv").unwrap();
        assert!(page.contains("| `roll() -> 1` | `random` |"), "{page}");
        assert!(
            page.contains("| `speed(d: 'a, t: 'b) -> ['a/'b]` | not declared |"),
            "{page}"
        );
        assert!(page.contains("- How does `x` differ across `a`, `b`?"), "{page}");
        assert!(page.contains("- Which inputs of `x` in `a` matter most?"), "{page}");
        assert!(page.contains("- warning W0313 (line 6)"), "{page}");
    }
}
