# Type system

## Current state (v0.2): dynamic, checked at run time

Weltra is dynamically typed. Every value carries its type (specification
section 3) and every operator and builtin checks the types it receives,
failing with a coded error rather than coercing:

- no truthiness: `if 1:` is E0203;
- no implicit string conversion: `"a" + 1` is E0205;
- `int` arithmetic is checked for overflow (E0201); `int` and `float` mix by
  promotion to `float`;
- comparisons between unrelated types are E0206 rather than `false`.

### Units (v0.2, checked at run time)

A quantity carries a unit: a product of named base units with integer
exponents, kept sorted, with zero exponents removed. The rules are those of
dimensional analysis over *named* units:

| Operation | Rule |
|---|---|
| `a + b`, `a - b`, `a % b`, `a // b`, `a < b` … | units must be equal, else E0210 |
| `a * b` | exponents add |
| `a / b` | exponents subtract; an empty unit gives a plain number |
| `a ^ n` | `n` must be a plain whole number if `a` has a unit (E0211) |
| `a == b` | `false` if units differ |

Units are opaque names: `km` and `m` are different units, not related by a
factor. There are no conversions yet.

### Distributions (v0.2)

A distribution is a value, not a type constructor over other types: it is
always a vector of 2,000 floats, optionally inside a quantity
(`(…) usd`). A comparison of distributions yields a boolean distribution
(a probability). Using one as a condition is E0212.

Defined units (`unit km = 1000 m`) are converted to base units when a
quantity is written, so `km` and `m` mix freely once related; `e as km`
converts back out (E0216 across dimensions).

### Static units in `weltra check` (v0.2, unreleased)

`weltra check` infers units without running the program. It is an abstract
interpretation over two values: *a number with a known unit* (empty for
plain numbers) and *unknown*. Literals, quantities, `+-`, arithmetic,
powers with literal exponents, `if … then … else` with agreeing branches,
functions, `w.name`, `e at w`, `with` worlds, `do` interventions and `unit`
definitions propagate known units; everything else is unknown.

Function calls are inferred by following the body with the argument units,
for `fn` definitions and for lambdas assigned once at top level
(`double = x => x * 2`). In a block function, assignments update local
units; a local that holds different units on the two branches of an `if`,
or is assigned inside a loop, becomes unknown; the result is known only
when the body ends in `return` and every `return` gives the same unit.

A list whose elements share a unit carries it: indexing, `sum`, `mean`,
`min`, `max`, `sort` and `reverse` keep it, and `map(xs, f)`,
`filter(xs, f)` and `reduce(xs, init, f)` follow `f` (a lambda, which sees
the caller's locals, or a named function) with the element unit. A `reduce`
result is known only when one step keeps the accumulator's unit.

Declared units, `fn f(d: km) -> [km/h]`, are checked at every call (W0217)
and stand in for the argument inside the body, so a function's result is
known even when called with data whose unit is not. The declared result unit
is the call's unit; a body that would return another unit is W0217.

Unit variables (`fn add(a: 'u, b: 'u) -> 'u`) are solved per call from the
arguments whose unit is known. Units with integer exponents form a free
abelian group, so each pattern is a fixed part times variables; a pattern
with one unknown variable `'u^k` fixes it when the remaining exponents
divide by `k`, and patterns are revisited until nothing more is learnt (the
same procedure runs when the function is called). A variable fixed by no
known argument leaves its parameter, and a result that uses it, unknown.
The body is followed once per call with the solved units. In addition, each
function that declares unit variables is followed once with every variable
as an opaque unit, as if called with all units at once: a clash that involves
a variable (`a + 1 usd` with `a: 'u`, `x * x` declared `-> 'u`) means the
function holds only for some units, and is W0219. Unlike W0210–W0217, W0219
does not predict that a particular line fails: the program fails only if it
calls the function with a unit that clashes. Clashes that involve no
variable are left to real calls.
Every world definition is inferred in every world that inherits it, so an
override in a child world that breaks an inherited formula is reported
against that child (W0210).

A warning is issued only when both operands are known, so it should be an
error the runtime raises if the line runs (W0210 → E0210, W0211 → E0211,
W0216 → E0216). A test runs each warned program and checks for the
predicted runtime error; this is evidence for the design, not a proof.

`weltra check` also reports names never defined anywhere (W0301), unknown
and duplicate parent worlds, compared functions whose parameters a world
lacks (W0311), and non-worlds used as worlds (W0312).

Tracked values are a wrapper, not a separate type: `type(track 3)` is `"int"`.

## Not claimed

There is no static type checker beyond the unit inference above, and no
soundness theorem. Statements about runtime checks are exercised by the
test-suite.

## Planned design (not implemented)

1. **Inferred unit signatures.** *Done for display:* `weltra check
   --signatures` infers each function's units by solving the equations its
   body demands, in the spirit of F# units of measure (Kennedy, see
   RESEARCH_AND_PRIOR_ART.md). Calls are still checked by following the body
   with each call's units, which is at least as precise. Still to do: using
   inferred signatures in hover and `weltra doc`.
2. **Base types and inference** for `int float bool str none list[T]
   record{…} fn(T…) -> U`, Hindley–Milner style with records as rows.
   *First slice done:* the checker's abstract values now know "certainly a
   string" besides "certainly a number" and "certainly a list", and warn
   when such a value meets an operator, condition or loop that rejects it
   (W0203–W0206). Each warning is matched against the runtime error it
   predicts by the static/runtime agreement test. Values of unknown type are
   still accepted silently; full inference with type variables remains.
3. **World types.** A world's type is the record of its definitions' types;
   an override must keep the overridden type and unit.
   *Done as a warning:* `weltra check` compares each override with the
   definition it replaces, in the parent world, and reports a change of type
   or unit (W0313). Another unit of the same dimension keeps the type. It is
   a warning, not an error, while the rule meets real programs.
4. **Effect rows.** *Declarations done:* `fn f() uses random, fs_read`
   limits a function to those effects at run time (E0604) and `weltra
   check` verifies the body against them (W0604). Functions carry the effects they may perform, in the
   spirit of Koka, so that "this world may not write files" becomes a
   check-time error rather than E0601 at run time. *First step done:*
   `weltra check` computes the effects a world definition reaches through
   named functions and warns (W0601, W0602; LANGUAGE_SPECIFICATION.md §11).
   It also follows functions held in world definitions, metrics, and the
   expressions the top level evaluates in a world (`e at w`, `compare`,
   `sensitivity`, `explain`). Still to do: functions stored in lists or
   records, written effect annotations on `fn`, and making the check an
   error rather than a warning.

Each step will be specified here, with tests, before it is described as
implemented.
