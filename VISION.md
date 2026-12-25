# Vision

Much everyday computation is comparative: a budget under two plans, a metric
this quarter against last, a model under a changed assumption. In most
languages the alternatives are copies — duplicated spreadsheet tabs, edited
config files, re-run notebooks — and the explanation of a difference is
reconstructed by hand afterwards.

Mundivar makes the alternatives and the explanation part of the program:

1. **Alternatives are values.** A world is a named, immutable set of
   definitions. Deriving one from another states exactly what differs.
2. **Comparison is a primitive.** Running the same computation across worlds
   and reporting the inputs that changed is one statement, not a script.
3. **Results carry their evidence.** A tracked value knows which definitions,
   worlds, data files, effects and checks produced it, in a form a machine can
   read and a person can audit.
4. **Hypotheticals are safe.** Evaluating in a world cannot write files or read
   the clock unless the world says so.
5. **Claims stay honest.** The runtime distinguishes what it observed from what
   it inferred, attribution from causation, and checking from proof, and its
   output says which is which.

## Who it is for

Analysts and engineers who build models of plans, prices, capacities or
metrics and need to answer "what changed, and by how much because of what?"
reproducibly — and people who must audit those answers later.

## What it is not

- Not a causal-inference system. Attribution decomposes a change in a
  *program's* output over the program's changed definitions. Whether those
  definitions model the real world is outside the language.
- Not a theorem prover. Contracts are checked at run time.
- Not a fast general-purpose language. The interpreter favours clarity and
  traceability; see [BENCHMARKS.md](BENCHMARKS.md).

## Direction

The near-term goal is a small, well-specified core whose behaviour is covered
by tests. Longer-term directions — static types for worlds, persistent
content-addressed caches, data connectors, a language server — are listed in
[ROADMAP.md](ROADMAP.md) without commitments to dates.
