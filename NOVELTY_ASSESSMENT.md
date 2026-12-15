# Novelty assessment

This assessment is deliberately conservative. It does **not** claim that
Aevora is the first language of its kind.

## What is not new

| Feature | Prior art |
|---|---|
| First-class worlds with inheritance | Warth et al., *Worlds*, ECOOP 2011 |
| Context-dependent variation | Context-oriented programming (Hirschfeld et al. 2008) |
| Lazy definitions re-evaluated per scenario | Spreadsheets and their scenario managers |
| Recording what a result was derived from | Database provenance and lineage (Green et al. 2007; Widom 2005) |
| Reusing results whose inputs did not change | Incremental computation (Adapton 2014; self-adjusting computation; build systems) |
| Shapley decomposition of a change | Shapley 1953; Shorrocks 2013; SHAP (Lundberg & Lee 2017) |
| do-style intervention | Pearl's do-operator |
| Effect tracking | Effect systems such as Koka |
| Content-derived identity | Unison, Git, content-addressed storage |

## What may be distinctive

The **combination** in one small language, with these as core statements
rather than libraries:

1. worlds of lazy definitions + `compare` that reports *changed inputs that
   the result actually read* (dynamic dependencies), not a textual diff;
2. per-world **effect permissions** that make hypothetical evaluation safe by
   default;
3. Shapley attribution over **world definitions**, with exact/sampled method
   and the "not causal" disclaimer emitted by the runtime;
4. evidence that separates **recorded** from **inferred** facts and labels
   checks `runtime_validated`, never `proven`;
5. a semantic world identity separate from names, execution and cache keys.

## Evidence status

- No literature survey of scenario-modelling languages (finance, operations
  research, system dynamics) has been done. Such tools may already combine
  several of the points above. Until that survey is done, the honest claim is:
  *Aevora is an integration of known ideas whose combination we have not found
  elsewhere in the sources listed in RESEARCH_AND_PRIOR_ART.md.*
- No user study supports any usability benefit.
- Performance claims are limited to the measurements in BENCHMARKS.md.

## What would change this assessment

- Finding a language or DSL with first-class scenario comparison plus
  attribution → reclassify point 3 as prior art.
- A formal semantics with mechanised proofs of the invariants in
  WORLD_ALGEBRA.md → those could then be called proven.
