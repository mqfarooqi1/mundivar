# Aevora language specification (v0.1)

This document specifies the language as implemented in this repository. Where
the implementation and this text disagree, that is a bug in one of them;
please report it. Formal semantics of worlds are in [WORLD_ALGEBRA.md](WORLD_ALGEBRA.md).

## 1. Lexical structure

- Source is UTF-8, at most 16 MiB.
- Comments run from `#` to the end of the line.
- Integers: `42`, `1_000_000` (64-bit signed). Floats: `3.5`, `1e-3`, `2_500.75`.
- Strings: `"..."` with escapes `\n`, `\t`, `\"`, `\\`.
- Identifiers: a letter or `_`, then letters, digits or `_`.
- Keywords: `fn return if else while for in world metric compare explain track
  fork assume verify require eval and or not true false none break continue`.
- Contextual words (keywords only in their position; otherwise ordinary names):
  `extends across on between change attribute intervene allow asof seed show group`.
- A statement ends at a newline, `;`, `}` or end of file. A `(` or `[` that
  begins a new line starts a new statement rather than continuing a call or index.

## 2. Values

| Type | Examples | Notes |
|---|---|---|
| `int` | `3`, `-7` | 64-bit; overflow is an error (E0201) |
| `float` | `0.5`, `1e9` | IEEE-754 double; display rounds to 12 significant digits, computation does not |
| `bool` | `true`, `false` | |
| `none` | `none` | absence of a value |
| `str` | `"north"` | immutable |
| `list` | `[1, 2, 3]` | immutable; `+` concatenates |
| `record` | `{region: "n", orders: 3}` | immutable; fields sorted by name |
| `fn` | `fn(x) { return x }` | closures capture their defining scope |
| `world` | `baseline` | a handle to a world |
| tracked | `track e` | a value with an evidence record attached; behaves as its value |

`1 == 1.0` is true. `/` always yields a float; `//` and `%` follow floor
semantics (the sign of `%` follows the divisor). Division by zero is E0202.

## 3. Expressions

Precedence, lowest first:

| Level | Operators |
|---|---|
| pipe | `a |> f(b)` means `f(a, b)`; `a |> f` means `f(a)` |
| or | `or` (short-circuit) |
| and | `and` (short-circuit) |
| not | `not e` |
| comparison | `== != < <= > >=` (not chainable: `a < b < c` is E0103) |
| additive | `+ -` |
| multiplicative | `* / // %` |
| unary | `-e` |
| postfix | call `f(x)`, index `xs[i]`, field `r.k` |

Special forms:

- `fn (params) { body }` — anonymous function.
- `track e` — evaluate `e` and attach evidence (section 7).
- `fork base { items }` — a new world derived from `base` (section 5).
- `eval e in w` — evaluate `e` with free names resolved in world `w`.
- `w.name` on a world evaluates `name` in `w`. `rows.col` on a list of records
  projects the column into a list.

`and`, `or`, `not`, `if` and `while` require booleans (E0203); there is no
truthiness.

## 4. Statements

```
x = expr                         # assignment (creates or rebinds in the current scope)
fn name(a, b) { ... }            # function declaration
return expr                      # inside a function
if c { ... } else if d { ... } else { ... }
while c { ... }
for x in list_or_string { ... }
break / continue
show expr                        # print a value
world name [extends parent] { items }
metric name = expr               # a named definition usable in any world
group name = [a, b, c]           # names attributed together
compare target across { w1, w2, ... }
compare w1, w2 on target         # same, alternative spelling
explain expr
explain change target between w1 and w2 [attribute [g1, x, ...]]
assume expr                      # top level: checked once
verify expr
require { e1, e2, ... }
```

## 5. Worlds

World items are separated by newlines, `,`, `;` or simply juxtaposed on one line:

| Item | Meaning |
|---|---|
| `name = expr` | a lazy definition, evaluated in whichever world reads it |
| `intervene name = expr` | `expr` is evaluated once in the parent; the result replaces `name` (do-style) |
| `assume expr` | an assumption checked whenever the world (or a descendant) is used |
| `allow fs_read, fs_write` | capabilities granted to code running in this world and its descendants |
| `asof expr` | the value `now()` returns in this world |
| `seed expr` | seed of this world's random stream |

Name resolution inside a world: local variables of the running function, then
the world's definitions (walking up `extends`), then global variables, then
builtins. A definition that refers to its own name (`price = price * 1.1`)
reads the definition it overrides in the parent.

`compare f across {...}` where `f` is a global function fills each parameter
from the world definition of the same name (E0311 if one is missing).
Otherwise the target is evaluated as an expression in each world.

A `fork` assigned to a variable takes the variable's name.

## 6. Contracts

`assume`, `verify` and `require` evaluate a boolean expression.

- false → E0401 / E0403 / E0404 with the values the expression read;
- not a boolean → E0402;
- every outcome is logged with status `runtime_validated` or `violated` and
  `"proof": "none: checked by evaluation at run time, not proven"`.

World assumptions are checked the first time a world (or any world inheriting
the assumption) is evaluated, against that world's own definitions.

## 7. Evidence

A tracked value's evidence records: the expression and line, the world, the
definitions read (name, value, defining world, kind: input / derived /
intervention / metric), effects performed, functions called, checks run, data
sources (path, FNV-1a 64-bit hash, bytes, rows), and the evidence of tracked
values it was derived from. Arithmetic on tracked values yields tracked values.

`aevora run --evidence out.json` writes `{"aevora_evidence_version": 1,
"records": [...]}`. `compare` records separate the `recorded` dependencies
(observed during evaluation) from the `inferred` change summary (derived by
comparing recordings).

## 8. Attribution

`explain change m between a and b` finds the definitions that differ between
`a` and `b` (or the groups named by `attribute`; unclaimed definitions form
`other`), builds hybrid worlds that take each subset of them from `b` and the
rest from `a`, evaluates `m` in each, and reports Shapley values. Exact for up
to 12 factors (2^n evaluations); above that, 256 sampled permutations with a
fixed seed and a standard error. Contributions sum to the total change
(efficiency). JSON output carries `"causal_claim": false`.

## 9. Effects

| Effect | Builtins | Inside a world | Top level |
|---|---|---|---|
| console | `print` | allowed, recorded | allowed |
| fs_read | `read_file`, `load_csv` | needs `allow fs_read` (E0601) | allowed |
| fs_write | `write_file` | needs `allow fs_write` (E0601) | allowed |
| random | `random` | needs `seed` (E0601) | deterministic stream, `seed(n)` |
| clock | `now` | returns `asof`; E0602 without it | real UTC time |

Results that performed effects are never reused from cache.

## 10. Builtins

`print len sum mean min max abs round sqrt floor ceil range map filter reduce
sort reverse keys values str int float type push join contains read_file
write_file load_csv random now seed semantic_id worlds`.

## 11. Diagnostics

Errors are rendered as `error[CODE]: message`, the file position, the source
line with a caret, and a hint where one helps. Codes by range:

| Range | Area |
|---|---|
| E0001–E0005 | lexing (source too large, bad number, unterminated string, unknown escape, unexpected character) |
| E0101–E0107 | parsing (unexpected token, unclosed bracket, chained comparison, nesting too deep, duplicates) |
| E0201–E0207 | values and operators (overflow, division by zero, type errors) |
| E0301–E0341 | names, worlds, calls (unknown name, cycles, duplicate worlds, arity, recursion depth) |
| E0401–E0404 | contracts |
| E0501–E0504 | attribution |
| E0601–E0603 | effects |
| E0701–E0707 | builtins and data |
| W0301 | `aevora check`: a name never defined anywhere |

## 12. Limits

Nesting depth 64 in the parser; call/evaluation depth 300; `range` at most
10,000,000 items; exact attribution up to 12 factors, at most 63 factors.
