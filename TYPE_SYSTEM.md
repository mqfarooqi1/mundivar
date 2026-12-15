# Type system

## Current state (v0.1): dynamic, checked at run time

Aevora v0.1 is dynamically typed. Every value carries its type (section 2 of
the specification) and every operator and builtin checks the types it
receives, failing with a coded error rather than coercing:

- no truthiness: `if 1 {}` is E0203;
- no implicit string conversion: `"a" + 1` is E0205;
- `int` arithmetic is checked for overflow (E0201); `int` and `float` mix
  by promotion to `float`;
- comparisons between unrelated types are E0206 rather than `false`.

`aevora check` adds one static check today: names that are never defined
anywhere in the program (W0301), plus unknown and duplicate parent worlds.

Tracked values are a wrapper, not a separate type: `type(track 3)` is `"int"`.

## Not claimed

There is no static type checker, no soundness theorem and no inference. The
statements above describe runtime checks, which the test-suite exercises.

## Planned design (not implemented)

The intended static layer, in priority order:

1. **Base types and inference** for `int float bool str none list[T]
   record{…} fn(T…) -> U`, Hindley–Milner style with records as rows.
2. **World types.** A world's type is the record of its definitions' types.
   `extends` is record extension; an override must keep the overridden type
   (so a child cannot silently turn a number into a string). `compare` then
   type-checks the target once against the common shape of its worlds.
3. **Effect rows.** Functions carry the effects they may perform
   (`console`, `fs_read`, …), in the spirit of Koka's row-polymorphic
   effects, so that "this world may not write files" becomes a compile-time
   error rather than E0601 at run time.
4. **Units** for numeric definitions (currency, counts, rates), since most
   comparison programs are unit-bearing arithmetic.

Each step will be specified here, with tests, before it is described as
implemented.
