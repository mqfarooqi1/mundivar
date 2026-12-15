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

`weltra check` adds one static check: names that are never defined anywhere
in the program (W0301), plus unknown and duplicate parent worlds.

Tracked values are a wrapper, not a separate type: `type(track 3)` is `"int"`.

## Not claimed

There is no static type checker, no soundness theorem and no inference. The
statements above describe runtime checks, which the test-suite exercises.

## Planned design (not implemented)

1. **Static units.** Infer each definition's unit from its literals so that
   `weltra check` reports `usd + eur` before running, in the manner of F#
   units of measure (Kennedy, see RESEARCH_AND_PRIOR_ART.md).
2. **Base types and inference** for `int float bool str none list[T]
   record{…} fn(T…) -> U`, Hindley–Milner style with records as rows.
3. **World types.** A world's type is the record of its definitions' types;
   an override must keep the overridden type and unit.
4. **Effect rows.** Functions carry the effects they may perform, in the
   spirit of Koka, so that "this world may not write files" becomes a
   check-time error rather than E0601 at run time.

Each step will be specified here, with tests, before it is described as
implemented.
