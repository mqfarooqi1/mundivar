# Computational world algebra

This note defines the world operations of Aevora precisely enough to test
against. It describes the implementation in `crates/aevora-runtime/src/interp.rs`.
Statements are labelled **(tested)** where an automated test in
`crates/aevora-runtime/tests/semantics.rs` exercises them. Nothing here is
machine-proven.

## 1. Objects

- **Expressions** `e`, from the grammar in the language specification.
- **Definition** `d ::= Def(e) | Fixed(v)` — a lazy expression or a pinned value.
- **World** `W = (id, parent, D, A, cap, asof, seed)` where `D : Name ⇀ d` is a
  finite map of definitions, `A` a list of assumption expressions, `cap` a set
  of capabilities. `parent` is a world or `⊥`. The parent relation is acyclic
  by construction (a world can only extend one declared before it).

Worlds are immutable after construction. Every operation below creates a new
world; none modifies an existing one.

## 2. Lookup

`def(W, x)` is the first definition of `x` found walking `W, parent(W), …`.
`owner(W, x)` is the world in which it was found.

## 3. Evaluation

`⟦x⟧W` (the value of name `x` in world `W`):

- if `def(W, x) = Fixed(v)`: `v`;
- if `def(W, x) = Def(e)`: evaluate `e` with free names resolved in `W`,
  except that `x` itself inside `e` resolves to `def(parent(owner(W,x)), x)`
  (*super* reference);
- undefined otherwise (falls through to globals and builtins).

This is spreadsheet semantics: a definition inherited from a parent is
re-evaluated against the child's other definitions. **(tested:
`definitions_are_lazy_and_inherited`, `self_reference_reads_parent_definition`)**

A cycle in definitions (`x` requires `x` in the same world without a super
reference) is an error E0310. **(tested)**

## 4. Operations

| Operation | Syntax | Definition |
|---|---|---|
| world | `world W { items }` | `parent = ⊥`, `D` from items |
| extend | `world C extends P { items }` | `parent = P`, `D` from items (shadowing `P`) |
| fork | `fork P { items }` | anonymous `extend` |
| assume | item `assume e` | adds `e` to `A`; checked in every world that inherits it |
| intervene | item `intervene x = e` | `D(x) = Fixed(⟦e⟧P)`: evaluated once in the parent, not re-evaluated in descendants |
| compare | `compare t across {W1..Wn}` | `[(Wi, ⟦t⟧Wi)]` plus, for `i>1`, the changed-input set `Δ(W1, Wi, t)` |
| explain | `explain change t between A and B` | Shapley decomposition of `⟦t⟧B − ⟦t⟧A` over `Δdefs(A, B)` |
| verify | `verify e` / `require {…}` | evaluate; error if false |
| replay | re-running a program | same source + same seed ⇒ same output (see §6) |

**Invariant 1 (parent immutability).** For every program, after
`world C extends P {…}` or `fork P {…}`, `⟦x⟧P` is unchanged for all `x`.
**(tested, including a randomized property test)**

**Invariant 2 (intervention).** If `C` intervenes on `x`, then `⟦x⟧C` equals
the parent's value at intervention time, whatever other definitions `C`
changes. **(tested)**

## 5. Changed inputs

`Δ(A, B, t)` is the set of names `x` that the evaluation of `t` read in `A` or in
`B` (recorded dependencies, not static analysis) such that `⟦x⟧A ≠ ⟦x⟧B`.
Names that differ but were not read are reported separately as "changed but
not used". Because dependencies are recorded dynamically, a name read only on a
branch not taken in either world is not reported.

## 6. Identity

Aevora separates four identities:

| Identity | What it is | Where |
|---|---|---|
| name | the user's label (`baseline`) | source |
| semantic | hash of the effective definitions: for each name visible in the world, its defining expression's canonical text (and, for super references, the parent chain), plus assumptions, capabilities, `asof` and `seed` | `semantic_id(w)`, evidence JSON |
| execution | the interpreter's world index | internal |
| cache | `(world index, name, start world)` for definitions; `(closure, argument hash, assignment epoch)` for function targets | internal |

Two worlds with different names but identical effective definitions have the
same semantic id. **(tested)** The hash is FNV-1a 64-bit: fast and stable, not
collision-resistant against adversaries.

## 7. Reuse

When `⟦x⟧C` is needed and an ancestor `P` already has a cached result for `x`
whose recorded dependencies all resolve to the *same definitions* from `C` as
from `P`, and whose evaluation performed no effects, the cached value is reused
(`inherited_reuses` in `--stats`). **(tested)** Function-target results are
cached per closure, argument values and assignment epoch; any global
assignment advances the epoch and invalidates them. **(tested)**

## 8. Attribution

For changed factors `N = {1..n}` (definitions or groups), let `h(S)` be the
world taking factors in `S` from `B` and the rest from `A` (factors pinned as
values computed in their source world). With `v(S) = ⟦t⟧h(S)`, the reported
contribution of factor `i` is the Shapley value

    φ_i = Σ_{S ⊆ N∖{i}} |S|! (n−|S|−1)! / n! · (v(S ∪ {i}) − v(S))

computed exactly for `n ≤ 12` and estimated from 256 seeded random permutations
otherwise. Efficiency `Σ φ_i = v(N) − v(∅)` holds exactly in the exact case and
by construction of the permutation estimator in the sampled case. **(tested,
property test over random inputs)** Also reported: each factor's
one-at-a-time effect `v({i}) − v(∅)` and the interaction residual.

This is a decomposition of a deterministic function of the program's
definitions. It carries no causal claim about the system being modelled.

## 9. Not yet defined

`merge` of two sibling worlds, `publish` of a world to persistent storage,
and stability analysis (sensitivity of a result to perturbations) are part of
the intended algebra but are not implemented; see [ROADMAP.md](ROADMAP.md).
