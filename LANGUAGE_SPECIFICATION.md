# Mundivar language specification (1.0, frozen)

This specification is frozen for 1.x. What a program can rely on across
1.x releases is set out in COMPATIBILITY.md; changes after 1.0.0 are
additions it allows or listed bug fixes.

This document specifies the language as implemented in this repository. Where
the implementation and this text disagree, that is a bug in one of them;
please report it. The semantics of worlds are in [WORLD_ALGEBRA.md](WORLD_ALGEBRA.md).

Mundivar source files use the extension `.mdv`.

## 1. Writing style

Mundivar borrows its look from three languages its users already read:

| From | What Mundivar takes |
|---|---|
| Python | blocks by indentation after `:`; no braces, no semicolons |
| SQL | queries as expressions: `from rows where … select … order by … limit …` |
| R / spreadsheets | vectorised uncertain values; definitions that recompute when inputs change |

and adds its own: **worlds** as the unit of "what if", units on numbers, and
`mean +- sd` as a literal for an uncertain quantity.

```
world baseline:
    price = 100 usd
    demand = 20_000 +- 3_000
    profit = (price - 55 usd) * demand - 600_000 usd

world discount from baseline:
    price = 90 usd

compare profit across baseline, discount
sensitivity profit in baseline by 10%
```

`mundivar fmt` lays a program out in this style: four-space blocks, one
statement per line, single spaces around operators and after commas, a blank
line around every top-level block, at most one blank line in a row, and a
query written over several lines (or longer than 88 characters) one clause
per line. Comments are kept; literals are kept as written. The output is
parsed again and must be the same program, or the file is left unchanged
(E0901). A multi-line function written inside an expression is not laid out
yet (E0902).

## 2. Lexical structure

- Source is UTF-8, at most 16 MiB; a byte order mark at the start is skipped,
  as it is in files read by `load_csv` and `load_json`. Comments run from `#` to the end of the line.
- Integers: `42`, `1_000_000` (64-bit signed). Floats: `3.5`, `1e-3`.
- **Percent literal:** a number immediately followed by `%`, with no operand
  after it, is a fraction: `10%` is `0.1`. `7 % 2` (with an operand) is the
  remainder operator.
- Strings: `"..."` with escapes `\n`, `\t`, `\"`, `\\`. A string containing
  `{expr}` is an **interpolated string**; write `{{` and `}}` for literal braces.
- Identifiers: a letter or `_`, then letters, digits or `_`.
- Reserved words: `fn return if elif else while for in world metric compare
  explain track assume verify require and or not true false none break
  continue from where select order by limit group with at do`.
- Contextual words (meaningful only in their position, otherwise ordinary
  names): `show bundle sensitivity unit publish as across to then allow asof seed desc asc`.

### Layout

- A block starts with `:` at the end of a line; its lines are indented further
  (spaces only; a tab in indentation is E0006). It ends when a line returns to
  an enclosing indentation; a line that matches no enclosing level is E0007.
- A `:` followed by a statement on the same line is a one-statement block:
  `if x > 3: break`.
- Line breaks are ignored inside `( )`, `[ ]` and `{ }`.
- A line that ends with an operator, `,`, or one of `and or not in with at by
  from` continues on the next line.
- A line that starts with a query clause (`where select order group limit`)
  continues the previous line, unless it is an assignment such as `limit = 3`.

## 3. Values

| Type | Examples | Notes |
|---|---|---|
| `int` | `3`, `-7` | 64-bit; overflow is an error (E0201) |
| `float` | `0.5`, `12%` | IEEE-754 double; display rounds to 12 significant digits but never rounds the whole part below 2^53; computation does not round |
| `bool` | `true`, `false` | |
| `none` | `none` | absence of a value |
| `str` | `"north"`, `"p = {p}"` | immutable |
| `list` | `[1, 2, 3]` | immutable; `+` concatenates |
| `record` | `{region: "n", orders: 3}` | immutable; fields sorted by name |
| `function` | `x => x * 2`, `fn(a, b) = a + b` | closures capture their defining scope |
| `world` | `baseline` | a handle to a world |
| `quantity` | `100 usd`, `9.8 [m/s^2]` | a number or distribution with a unit (section 6) |
| `distribution` | `100 +- 10`, `uniform(1, 2)` | an uncertain value as 2,000 samples (section 7) |
| tracked | `track e` | a value with an evidence record attached; behaves as its value |

`1 == 1.0` is true. `/` always yields a float; `//` and `%` follow floor
semantics. Division by zero is E0202.

## 4. Expressions

Precedence, lowest first:

| Level | Form |
|---|---|
| lambda, conditional | `x => e`, `(a, b) => e`, `if c then a else b` |
| at | `e at w` — evaluate `e` in world `w` |
| with | `w with x = 1, do y = 2` — derive a world |
| pipe | `a |> f(b)` means `f(a, b)`; `a |> f` means `f(a)` |
| or, and, not | short-circuit, booleans only |
| comparison | `== != < <= > >=` (not chainable: `a < b < c` is E0103) |
| conversion | `d as km`, `v as [km/h]` — magnitude in another unit, as a plain number |
| uncertainty | `mean +- sd` (also `±`) |
| additive | `+ -` |
| multiplicative | `* / // %` |
| unary | `-e` |
| power | `a ^ b`, right-associative: `2 ^ 3 ^ 2 = 512`; `-x ^ 2 = -(x ^ 2)` |
| unit | `100 usd`, `3 m^2`, `9.8 [m/s^2]` |
| postfix | call `f(x)`, index `xs[i]`, field `r.k` |

Other expression forms:

- `fn(params) = e` — anonymous function with a one-line body.
- `track e` — evaluate `e` and attach evidence (section 10).
- `from src where … group by … select … order by … limit …` — a query (section 8).
- `w.name` on a world evaluates `name` in `w`; `rows.col` on a list of records
  projects the column into a list.

Conditions (`if`, `while`, `where`, `and`, `or`, `not`) need booleans (E0203);
there is no truthiness. An uncertain condition is E0212 (section 7).

## 5. Statements

```
x = expr                          # assignment
fn name(a, b) = expr              # one-line function
fn name(a, b):                    # block function
    ...
    return expr
fn speed(d: km, t: h) -> [km/h] = d / t   # declared units (E0217)
if c:  / elif d:  / else:         # blocks
while c:
for x in list_or_string:
break / continue
show expr                         # print a value
show expr in km                   # print a quantity in a chosen unit (E0216 across dimensions)
publish w to "file.json"          # write a world to a file (section 9)
world name:                       # a root world
world name from parent:           # a derived world
world name = expr                 # bind a world value, e.g. `world e = b with q = 3`
metric name = expr                # a named definition usable in any world
bundle name = [a, b, c]           # names attributed together
compare target across w1, w2, ...
explain expr                      # print a tracked value's evidence
explain target from w1 to w2 [by f1, f2, ...]
sensitivity target in w [by 10% | by variance]
assume expr                       # top level: checked once
verify expr
require: e1, e2                   # or an indented list of conditions
```

## 6. Worlds

World items, one per line in the block (or `;`-separated on one line):

| Item | Meaning |
|---|---|
| `name = expr` | a lazy definition, evaluated in whichever world reads it |
| `do name = expr` | an intervention: `expr` is evaluated once in the parent and pins `name` |
| `assume expr` | an assumption checked whenever the world (or a descendant) is used |
| `allow fs_read, fs_write` | capabilities for code running in this world and its descendants |
| `asof expr` | the value `now()` returns in this world |
| `seed expr` | seed of this world's `random()` stream |

`base with x = 1, do y = 2` derives an unnamed world; assigned to a variable
it takes the variable's name. `merge(a, b)` derives a child of `a` that also
carries what `b` changed since their common ancestor; a name changed
differently on both sides is E0350. The merged world has a file permission
only if both `a` and `b` have it; a world derived from it can `allow` it again.

Name resolution inside a world: local variables of the running function, then
the world's definitions (walking up to the root), then global variables, then
builtins. A definition that refers to its own name (`price = price * 1.1`)
reads the definition it overrides in the parent.

A function reads names where it is written, not where it is called. One
written at top level does not see the names of a world that calls it: pass
them as parameters. A function written in a world definition reads that
world's names, and a derived world that inherits the definition gets a
function that reads the derived world's.

`compare f across ...` where `f` is a global function fills each parameter
from the world definition of the same name (E0311 if one is missing).
Otherwise the target is evaluated as an expression in each world.

### Units

A number followed directly by a name is a quantity: `100 usd`, `3 m^2`. A
compound unit goes in brackets: `9.8 [m/s^2]`, `4 [kg*m/s^2]`.

- `+`, `-`, `%`, `//` and comparisons need equal units (E0210 otherwise).
  `//` says how many times one goes into the other, so its result is a plain
  number: `(7 usd) // (2 usd)` is `3`.
  `1 usd + 1` is an error: a plain number is not silently a currency.
- `*` and `/` combine units; units that cancel disappear: `(6 usd) / (2 usd)` is `3`.
- `^` needs a plain, whole exponent when the base has a unit (E0211).
- `==` between different units is `false`.
- A unit can be defined by its size in other units, before it is used:
  `unit km = 1000 m`, `unit h = 3600 s`, `unit dozen = 12`. A quantity
  written in a defined unit is stored in base units, so `42 km + 195 m` is
  `42195 m` and `1.5 km == 1500 m` is `true`. The value must be a positive
  number, plain or with a unit; anything else, or defining a unit twice, is
  E0215.
- `e as u` gives the magnitude of `e` in unit `u` as a plain number:
  `42195 m as km` is `42.195`, and `trip.distance / trip.time as [km/h]`
  converts a speed. If the dimensions differ, it is E0216.
- A parameter or result may declare a unit: `fn f(d: km, t: h) -> [km/h]`.
  When the function runs, each annotated argument and the result must be a
  number whose unit has the declared dimension (`km` accepts `m`), else
  E0217; a plain number does not match a declared unit. Anonymous `fn(…)`
  functions take annotations too; `x => e` lambdas do not.
- A function may declare the effects it performs, after any result unit:
  `fn roll() uses random = random()`, `fn load(p) -> usd uses fs_read:`,
  `fn double(x) uses none = x * 2`. The effects are `random`, `clock`,
  `fs_read` and `fs_write` (section 11); anything else is E0112. A function
  with no `uses` clause declares nothing and is not limited.
- A unit variable `'u` stands for whatever unit the call supplies, the same
  everywhere it appears in that call: `fn add(a: 'u, b: 'u) -> 'u`,
  `fn rate(t: 'u, d: s) -> ['u/s]`, `fn area(x: 'u) -> 'u^2`. A variable may
  stand for no unit (a plain number). Arguments that give a variable two
  different units, a result that does not match, and variables that the
  arguments cannot separate (`['a*'b]` alone) are E0217. A variable in the
  result must appear in a parameter (E0111); variables are written only in
  signatures.
- Results display in base units unless shown with `show e in km`, which
  prints the converted value with that unit. Undefined unit names are unrelated to each
  other: `km` and `m` are only connected by a `unit` definition.

### Uncertainty

`mean +- sd` (or `normal(mean, sd)`, `uniform(lo, hi)`,
`triangular(lo, mode, hi)`, `lognormal(mu, sigma)`) is a distribution of
2,000 samples. Arithmetic and comparisons work sample by sample, with plain
numbers broadcast; a comparison yields a probability (a boolean distribution).

- Samples are seeded from the program seed and the source position of the
  expression that made them, so runs are reproducible, and an uncertain input
  that a child world inherits gives the same samples in both worlds (common
  random numbers). The difference between the worlds then carries no sampling
  noise from that input.
- Using an uncertain value as a condition is E0212; decide on a probability
  (`prob(profit > 0) > 0.95`) or a summary (`mean(profit) > 0`).
- Summaries: `mean sd quantile(x, q) prob samples`.
- Inputs that move together: `correlate(x, y, rho)` returns `y` with its
  samples reordered so that their rank (Spearman) correlation with `x` is
  close to `rho`, between -1 and 1 (E0214 outside). Every value of `y` is
  kept, so its distribution, mean and spread are unchanged; only how it pairs
  with `x` changes (the Iman–Conover method, through a Gaussian copula).
  `corr(x, y)` measures the rank correlation of two uncertain numbers. Both
  need uncertain numbers, not booleans (E0207). The result keeps `y`'s unit.
- Display: `298100 ± 130000 [90%: 79400 … 523000]` — mean ± standard
  deviation and the 5th–95th percentile range, rounded for display only.
- A change, attribution or swing smaller than 0.001 is shown with six
  significant digits; one below 1e-12 of the values compared is shown as 0.
- `compare` reports a change between uncertain results as mean ± sd and
  `P(increase)`. Attribution and sensitivity use means.

## 7. Queries

```
from rows
    where region != "east"
    select region, revenue = orders * price
    order by revenue desc
    limit 2
```

- `rows` must be a list of records (E0360). Inside the clauses, each row's
  fields are plain names, and `row` is the whole record.
- `where` keeps rows whose condition is true.
- `select a, b = e` builds the output records; without `select`, rows pass through.
- `group by k1, k2` groups rows; inside `select`, `k1` is the group's key and
  every other field is the list of that field's values, so `sum(orders)` and
  `len(rows)` work. A row without a group field is E0361.
- `order by e [desc]` sorts stably by output fields (several keys allowed);
  `limit n` keeps the first `n` (E0362 if `n` is not a whole number ≥ 0).

Queries are expressions: they can be world definitions, and are then
re-evaluated per world like any other definition.

## 8. Contracts

`assume`, `verify` and `require` evaluate a boolean expression.

- false → E0401 / E0403 / E0404 with the values the expression read;
- not a boolean → E0402;
- every outcome is logged with status `runtime_validated` or `violated` and
  `"proof": "none: checked by evaluation at run time, not proven"`.

## 9. Evidence and replay

A tracked value's evidence records the expression and line, the world, the
definitions read (name, value, defining world, kind), effects, functions
called, checks, data sources (path, FNV-1a hash, size, rows) and the evidence
of tracked values it was derived from.

`mundivar run --evidence out.json` writes
`{"mundivar_evidence_version": 2, "seed": n, "source_fnv64": "…", "records": [...]}`.
`compare` records separate `recorded` dependencies from the `inferred` change
summary. `mundivar replay file.mdv out.json` re-runs with the recorded seed and
reports whether every evidence line is reproduced, and whether the source
changed since.

### Publishing worlds

`publish w to "plan.json"` writes world `w` and its ancestors to a file:
each world's definitions as canonical expressions (with the source positions
that seed their samples), its `do` values as data, its assumptions,
permissions, time and seed, its semantic id, the `unit` definitions in force,
and the names the definitions need from the program (functions, globals,
metrics). A definition that cannot be written back as one expression, or a
`do` value that is a function or builtin, is E0721.

`load_world("plan.json")` rebuilds the chain as new worlds and returns the
last one; `world plan = load_world("plan.json")` names it. Loading:

- adds the file's unit definitions; a different definition of the same unit
  in the loading program is E0722;
- requires every name in the file's `requires` list to be defined first
  (E0723): a published world carries its definitions, not the functions they
  call;
- recomputes the semantic id of every world in the chain and refuses the file
  if one differs from the recorded id (E0724), so hand edits are caught;
- refuses worlds that grant `allow fs_read` or `fs_write` unless the call
  is `load_world(path, true)` (E0725), because their definitions would gain
  that file access;
- refuses anything else that is not a published world (E0720).

Under the same program seed, a reloaded world gives the same results as the
original, uncertain inputs included. Ancestors are named `name@file`; reading
the file is an `fs_read` effect recorded as a data source.

## 10. Attribution and sensitivity

`explain t from a to b [by f1, f2]` finds the definitions that differ
between `a` and `b` (or the bundles and names listed after `by`; unclaimed
definitions form `other`), builds hybrid worlds taking each subset from `b`
and the rest from `a`, and reports Shapley values. Definitions are taken over,
not their results, so a changed formula is not credited with the effect of a
changed input it reads. Names only one world has are listed and counted with
the definitions that read them; changes that form a cycle when taken one at a
time are E0502 and need a `bundle`. The values are exact up to 12 factors,
256 sampled permutations with a fixed seed and standard errors above that.
Contributions sum to the total change. JSON output carries
`"causal_claim": false`.

`sensitivity t in w [by 10%]` moves each input that `t` read in `w` down and
up by the fraction (default 10%), one at a time, in hypothetical child worlds,
and lists the inputs by the swing of `t`. It shows no interactions, and an
input that is 0 is marked as not tried, because a percentage of 0 is 0. An input
drawn with a builtin (`normal(100, 10)`) counts as an input, and so does a
top-level value that the world's definitions read; it is moved for `w` only.
Top-level values that only a function's body reads are not listed. A definition
that builds only on its own earlier value (`price = price * 1.1`) is an input;
one that also reads other names is named as not moved.

`sensitivity t in w by variance` splits the variance of an uncertain `t`
between the uncertain inputs it reads: for each, the share that input explains
on its own, `Var(E[t | x]) / Var(t)` (the first-order Sobol index). It is
estimated from the samples already drawn, with no extra runs: the samples are
sorted by the input, cut into 20 bins, and the spread of `t`'s bin means is
compared with its whole spread, less the noise the bins add on their own.
Shares summing to less than 100% leave the rest to inputs acting together;
correlated inputs can share credit, so shares can sum to more. An input is an
uncertain definition that reads no other uncertain definition, or the result
of `correlate`, which then stands in for the input it reorders. A result
that is not uncertain is E0506. `variance` here is a word of the statement;
to move inputs by a value named `variance`, write an expression such as
`by variance * 1`.

## 11. Effects

| Effect | Builtins | Inside a world | Top level |
|---|---|---|---|
| console | `print` | allowed, recorded | allowed |
| fs_read | `read_file`, `load_csv`, `load_json` | needs `allow fs_read` (E0601) | allowed |
| fs_write | `write_file` | needs `allow fs_write` (E0601) | allowed |
| random | `random` | needs `seed` (E0601) | deterministic stream, `seed(n)` |
| clock | `now` | returns `asof`; E0602 without it | real UTC time |

The made-up worlds that `explain` and `sensitivity` evaluate never write a file,
whatever they allow (E0606).

Distributions are not an effect: their samples are a deterministic function
of the program seed and source position.

`mundivar check` finds these failures before the program runs. For each
world's own definitions it collects the effects they can reach, through
named functions at any depth, and warns when the world (with its ancestors)
does not grant them: W0601 predicts E0601 and W0602 predicts E0602. A
definition whose value is a function is skipped, since defining it runs
nothing, but a call to it from another definition follows its body; a metric
read in a world is followed the same way; `do x = e` is checked against the
parent world, where it runs. Top-level expressions evaluated in a world are
checked against that world: `e at w`, `w.m`, and the targets of `compare`,
`explain … from … to` and `sensitivity`. Not covered: functions that reach a
world only through a local variable, list or record.

A function that declares its effects with `uses` is limited to them while it
runs, including through the functions it calls: reaching another effect is
E0604, reported for the innermost declaring function. `uses none` declares a
pure function. Reading `now()` counts as `clock` even in a world with a fixed
`asof` time. `print` and `show` are not limited. `mundivar check` compares each
declaration with the effects the body can reach (W0604, predicting E0604), so
a declaration is a checked part of the function's signature, and a world's
permission and a function's declaration are checked independently.

## 12. Builtins

`print len sum mean min max abs round sqrt floor ceil range map filter reduce
sort reverse keys values str int float type push join contains read_file
write_file load_csv load_json random now seed semantic_id worlds normal uniform
triangular lognormal correlate corr prob sd quantile samples magnitude unit merge
load_world`.

`sum`, `mean`, `min` and `max` accept quantities with one unit; `mean` and
`sd` accept distributions.

`sum(xs)` of an empty list is the plain number `0`, because an empty list
has no unit to give. `sum(xs, start)` adds the values to `start`, a number,
quantity or distribution, so `sum(xs, 0 usd)` is in `usd` whatever `xs`
holds.

`load_csv(path)` reads a file of comma-separated values as a list of records,
one per line after the header. Spaces around a cell are dropped, an empty
cell is `none`, and `true` and `false` are booleans. A cell is a number only
when that keeps what was written: `02139` and an integer beyond 64 bits stay
strings, and so do `NaN`, `inf`, `$5` and `1,200`. A cell in double quotes may
hold commas, doubled quotes and line breaks. Blank lines are skipped. A row
with a different number of cells than the header, two columns with one name,
an unclosed quote, and columns separated by semicolons or tabs are E0707.

`load_json(path)` reads a JSON file: `null` is `none`, a number without a
fraction or exponent is an `int` (beyond 64 bits it stays text) and any other
number a `float`, arrays are lists and objects are records. A file that is not
valid JSON, repeats a key in one object, or holds a number too large for a
`float` is E0708.

## 13. Diagnostics

Errors are rendered as `error[CODE]: message`, the file position, the source
line with a caret, and a hint where one helps.

| Range | Area |
|---|---|
| E0001–E0008 | lexing (size, numbers, strings, escapes, characters, tabs, indentation, interpolation) |
| E0101–E0112 | parsing (unexpected token, unclosed bracket, chained comparison, nesting, duplicates, missing block, bad unit, `group by` without `select`, a result unit variable no parameter fixes, an unknown effect after `uses`) |
| E0201–E0214 | values and operators (overflow, division by zero, types, units, uncertain conditions, distribution parameters) |
| E0301–E0362 | names, worlds, calls, queries, `merge` conflicts |
| E0399 | a listed builtin with no implementation: a bug in Mundivar, not in the program |
| E0401–E0404 | contracts |
| E0501–E0506 | attribution and sensitivity |
| E0601–E0606 | effects (E0604: a function reaches an effect its `uses` list does not declare; E0605: the host running the program turned the effect off everywhere, as `mundivar mcp` does for file access unless started with `--allow-read` or `--allow-write`) |
| E0701–E0708 | builtins and data |
| E0215–E0217 | unit definitions, `as` / `in` conversions, declared units |
| E0217 | an argument or result does not have its declared unit |
| E0720–E0725 | publishing and loading worlds |
| E0901, E0902 | `mundivar fmt`: the result would not be the same program (the file is left unchanged); a multi-line function inside an expression |
| W0301 | `mundivar check`: a name never defined anywhere, or one that only worlds define read where no world is (at top level or in a function written there); predicts E0301 |
| W0210, W0211, W0216, W0217 | `mundivar check`: a unit mismatch that fails with E0210, E0211, E0216 or E0217 if that line runs in that world |
| W0601 | `mundivar check`: a world definition reaches an effect (`read_file`, `write_file`, `random`) that the world does not permit; predicts E0601 |
| W0602 | `mundivar check`: a world definition reaches `now()` in a world without `asof`; predicts E0602 |
| W0604 | `mundivar check`: a function's body reaches an effect its `uses` list does not declare; predicts E0604 |
| W0203, W0204, W0205, W0206 | `mundivar check`: a value whose type is certain used where it fails: a number, string, list or record as a condition or beside `and`, `or`, `not` (E0203; E0212 for an uncertain value or comparison, even one that holds in every sample), a number or bool looped over (E0204), arithmetic on a string, list, record or bool, or `==` between a distribution and one of these other than `+` joining two strings or two lists (E0205; a bool beside a distribution is accepted, since it then counts as 1 or 0), ordering anything but two numbers or two strings (E0206) |
| W0207 | `mundivar check`: a builtin given a kind of value it always refuses, such as `sqrt(4 usd)`, `sum(3)`, `sum(["a"])` or `round(normal(5, 1))`; predicts E0207 |
| W0322, W0323, W0324 | `mundivar check`: a field that a record written in the program does not have (E0322), a field of a number, string or bool (E0323), or indexing a value that cannot be indexed that way (E0324) |
| W0313 | `mundivar check`: an override (`x = …` or `do x = …` in a world derived from another) that changes the type or unit of the definition it replaces; a world-type rule, not a prediction of a runtime error |
| W0321 | `mundivar check`: a call to a named function or builtin with a number of arguments it cannot take; predicts E0321 |
| W0219 | `mundivar check`: a function with unit variables whose body works only for some units (a signature problem; it fails at run time only for the units that clash) |
| W0311 | `mundivar check`: a function compared across a world that lacks one of its parameters (E0311 at run time) |
| W0312 | `mundivar check`: a function, metric, bundle or plain value used where a world is expected |

## 14. Static checks

`mundivar check file.mdv` parses a program and reports, without running it:
undefined names (W0301), unknown or duplicate parent worlds (E0318, E0314),
the compare and world-name warnings above, calls with the wrong number of
arguments (W0321; names a function, parameter or local has redefined are
left alone), unit mismatches, type errors certain to happen (W0203–W0207, W0322–W0324:
a function that the program never calls is checked for what fails whatever
its arguments are; only values whose kind the checker knows are judged;
anything unknown is accepted), overrides that change a definition's type or
unit (W0313), and effects (section 11).

Some findings carry a fix, an edit to the source shown as `= fix: …` and
in `--json` as `fix: {label, edits: [{start, end, line, col, text}]}`
(byte offsets; line and column from 1). Fixes are offered only where the
program itself settles the change: W0301 renamed to the one defined name or
builtin within one edit (two for names longer than four characters), with
no tie; W0601 resolved by adding `allow fs_read` / `allow fs_write`, or
`seed 42` for `random`, as the first line of the world named in the
finding; W0604 by adding the effect to the function's `uses` list
(replacing `none`); W0313 by giving a plain number the unit of the
definition it overrides. A fix changes what the program means, so it is a
proposal: `mundivar check --fix` applies every fix that does not overlap
another, checks again (up to four rounds), and writes the file.

A world's type is the record of its definitions' types and units. A world
derived with `from` keeps that record for every name it overrides: `cost =
50 eur` replacing `cost = 55 usd` is reported, because the two worlds would
no longer answer the same question in the same terms (`compare` prints no
change between different units, and `do price = 12` replacing `10 usd`
silently drops the unit from everything computed from it). Another unit of
the same dimension (`3000 m` for `5 km`) keeps the type. New names are free.

`mundivar check --signatures` also prints each function's unit signature,
inferred from its body: every parameter without a declared unit gets a unit
variable, the equal units that `+`, `-`, comparisons and differing `return`
values demand become equations, and the equations are solved over unit
exponents. `fn speed(d, t) = d / t` gives `fn speed(d: 'a, t: 'b) ->
['a/'b]`; `1` stands for a plain number; a parameter never used as a number
has no annotation; a body whose units contradict each other gives "units
could not be inferred". Signatures are information only: they add no
warnings.

The same signatures carry types for everything that is not a number,
inferred with type variables (TYPE_SYSTEM.md, "Static types"):
`fn largest(xs) = max(xs)` gives `fn largest(xs: list[T]) -> T`,
`fn twice(f, x) = f(f(x))` gives `fn twice(f: fn(T) -> T, x: T) -> T`, and
`fn add(x, y) = x + y` gives `fn add(x: T, y: T) -> T`, because `+` also
joins strings and lists. A number is still shown by its unit. Hover in
`mundivar lsp` and `mundivar doc` show the same signatures.

The unit check follows every world definition in every world that inherits
it, through calls to named functions and top-level lambdas, one-line or
block (including functions compared across worlds), functions passed to
`map`, `filter` and `reduce`, list elements, declared function units,
`with` worlds, `do` interventions, `w.name`, `e at w`, the
distribution builtins and `unit` definitions. A value whose unit cannot be
known without running the program (data from files, values assigned more
than once, results of most builtins, lists with mixed units, functions held
in locals, block-function locals that differ by branch or change in a loop)
is treated as unknown
and never warned about. The check is designed so that every warning is an
error the program would raise if the line ran in that world; this is tested
on examples, not proven.

## 15. Limits

Parser nesting depth 32; at most 4,096 operators, calls, fields and indexes
chained along one path through a statement (E0104, like nesting: a chain
such as `1 + 1 + ... + 1` makes a tree as deep as it is long); call and
evaluation depth 300; 10,000,000 steps,
where a step is one loop iteration or one function call (E0331; `mundivar run
--max-steps n` changes the limit, 0 removes it; a count, not a time, so a
program stops at the same place on every machine); `range` at most
10,000,000 items; exact attribution up to 12 factors, at most 63; 2,000
samples per distribution.
