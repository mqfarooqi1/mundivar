# Novelty assessment

This assessment is deliberately conservative. It does **not** claim that
Mundivar is the first language of its kind.

## What is not new

| Feature | Prior art |
|---|---|
| First-class worlds with inheritance | Warth et al., *Worlds*, ECOOP 2011 |
| Named scenarios that inherit definitions from a parent and override some | WEAP and LEAP; Oracle Strategic Modeling; Bentley SewerCAD |
| Variants of a model by inheritance and modification | Modelica |
| Context-dependent variation | Context-oriented programming (Hirschfeld et al. 2008) |
| Lazy definitions re-evaluated per scenario | Spreadsheets and their scenario managers |
| Recording what a result was derived from | Database provenance and lineage (Green et al. 2007; Widom 2005) |
| Reusing results whose inputs did not change | Incremental computation (Adapton 2014; self-adjusting computation; build systems) |
| Shapley decomposition of a change | Shapley 1953; Shorrocks 2013; SHAP (Lundberg & Lee 2017) |
| Splitting the difference between two scenarios by changed assumption, built into a tool | Valsight scenario bridges |
| Shapley attribution of the change between two sets of inputs | Budhathoki et al. 2022; Kwon et al. 2024 |
| Listing the inputs that differ between two scenarios | Bentley HAMMER; Workday Adaptive Planning |
| do-style intervention | Pearl's do-operator |
| Effect tracking | Effect systems such as Koka |
| Content-derived identity | Unison, Git, content-addressed storage |
| Units of measure with dimension rules | F# units of measure (Kennedy); Frink; Pint |
| Unit checking of model definitions | Spreadsheet dimension inference (Chambers & Erwig 2009); Vensim, Stella, AIMMS, Valsight |
| Unit checking together with Monte Carlo in one modelling tool | Vensim |
| Uncertain inputs propagated by sampling | Guesstimate, Squiggle, Causal, Analytica; Monte Carlo add-ins |
| Uncertain values as ordinary values in a language | Uncertain<T> (Bornholt et al. 2014) |
| Definitions + uncertainty + sensitivity/importance in one tool | Analytica |
| Scenarios compared side by side in a model | Causal; GAMS GUSS; spreadsheet scenario managers |
| Running alternatives together and explaining their differences | Variational execution (Meinicke et al. 2016, 2018); multiverse analysis (Boba, 2021) |
| Possible worlds as a data model | Probabilistic databases (MayBMS) |
| What-if questions answered by replay with provenance | Mahif (Campbell et al. 2022) |
| Common random numbers when comparing alternatives | Standard simulation practice (e.g. Law); a documented setting in @RISK |
| Query expressions in a general language | LINQ, dplyr, PRQL |
| Indentation-defined blocks | Landin's off-side rule; Python, Haskell |
| One-at-a-time sensitivity tables | Decision analysis ("tornado" diagrams) |

## What may be distinctive

The **combination** in one small language, with these as core statements
rather than libraries:

1. `compare` that separates the *changed inputs that the result actually
   read* (dynamic dependencies) from those it did not. Listing every input
   that differs is prior art, and so are the worlds it compares, named definitions that inherit and
   override (WEAP);
2. per-world **effect permissions** that make hypothetical evaluation safe by
   default;
3. attribution whose parts add up to the whole change (Shapley values), as a
   language statement that says whether the values are exact or sampled and
   that they are not causal. Both the method and a built-in split of a
   scenario difference by assumption are prior art, so this is a difference
   in detail, not a new idea;
4. evidence that separates **recorded** from **inferred** facts and labels
   checks `runtime_validated`, never `proven`;
5. a semantic world identity separate from names, execution and cache keys.
6. uncertainty that follows the world semantics: an inherited uncertain
   definition is the same expression and therefore gets the same samples in
   parent and child, so common random numbers come from inheritance rather
   than from a separate setting, and `compare` reports P(increase).
   (Array-based tools such as Analytica may give the same effect by
   evaluating scenarios over one sample; this was not checked.)

Units checked together with uncertainty were listed here before the survey
of 2026-12-16; Vensim does both, so that is now prior art. What remains is
narrower: unit checking **per world** (an override in a child world is
checked against inherited formulas), with each static warning tested to
predict the error the program raises.

Scenario inheritance was part of point 1 before the survey of 2026-12-25;
WEAP, LEAP, Oracle Strategic Modeling and Bentley SewerCAD all document it.
Point 3 was narrowed the same day, when Valsight was found to split scenario
differences by assumption.

## Evidence status

- A second documentation survey on 2026-12-25 covered the tools the first one
  skipped (@RISK, Crystal Ball, Excel scenarios, Modelica, stochastic
  programming) and found scenario inheritance in tools neither had listed.
- A third, on the same day, covered business planning products (§18). Valsight
  is the closest product found: driver models, scenarios over a baseline,
  scenario differences split by assumption, and unit checks. Anaplan,
  Quantrix and Cube could not be examined.
- Each of the three surveys moved a claimed point to prior art, so another may
  do the same. Point 2 and what is left of point 1 were not found in any of
  them; that is absence of evidence in documentation, not evidence of novelty.
- A documentation-level survey of scenario-modelling and uncertainty tools
  (Analytica, Causal, Vensim, Stella, AIMMS, GAMS, Squiggle) and of related
  research (variational execution, multiverse analysis, Uncertain<T>,
  probabilistic databases, historical what-if queries, provenance calculi)
  was done on 2026-12-16; see RESEARCH_AND_PRIOR_ART.md §12–16 for what it
  read and what it did not cover. It moved one claimed point (units with
  uncertainty) to prior art and found close precedents for others. The
  honest claim remains: *Mundivar is an integration of known ideas whose
  combination we have not found elsewhere in the sources listed in
  RESEARCH_AND_PRIOR_ART.md.* It is not "the first" of anything.
- No user study supports any usability benefit.
- Performance claims are limited to the measurements in BENCHMARKS.md.

## What would change this assessment

- Finding a tool, a business planning product for example, that reports which
  changed inputs a result read → reclassify point 1.
- Running the tools named in §12, §17 and §18 instead of reading their documentation.
- A formal semantics with mechanised proofs of the invariants in
  WORLD_ALGEBRA.md → those could then be called proven.
