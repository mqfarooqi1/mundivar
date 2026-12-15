# Research and prior art

Each reference is marked **[verified]** (bibliographic details checked against
a publisher or index page during this project, December 2026) or **[known]**
(well-established work cited from general knowledge; details not re-checked).
No reference here was invented; if you find an error, please open an issue.

## 1. Closest prior art: first-class worlds

**Warth, Ohshima, Kaehler, Kay. "Worlds: Controlling the Scope of Side
Effects." ECOOP 2011, LNCS 6813, pp. 179–203. DOI 10.1007/978-3-642-22655-7_9.**
[verified]

Worlds/JS and Worlds/Squeak make the program state a first-class value:
`sprout` creates a child world whose reads fall through to the parent and
whose writes stay local, and `commit` propagates them back. This is the most
direct ancestor of Weltra's worlds. Differences:

- Warth et al. scope **mutable state** (side effects in imperative code);
  Weltra's worlds are immutable sets of **lazy definitions**, re-evaluated per
  world (spreadsheet semantics), and have no `commit`.
- Weltra adds comparison, recorded dependencies, change attribution, per-world
  effect permissions and contracts as language constructs.

Anyone describing Weltra should cite this paper.

## 2. Context-oriented programming

**Hirschfeld, Costanza, Nierstrasz. "Context-oriented Programming."
Journal of Object Technology 7(3):125–151, 2008. DOI 10.5381/jot.2008.7.3.a4.**
[verified]

Layers activate variations of behaviour depending on context. Weltra's worlds
are similar in spirit (variation selected by a context) but vary *data
definitions* and are compared side by side rather than activated dynamically.

## 3. Provenance and lineage

**Green, Karvounarakis, Tannen. "Provenance Semirings." PODS 2007, pp. 31–40.
DOI 10.1145/1265530.1265535.** [verified]

**Widom. "Trio: A System for Integrated Management of Data, Accuracy, and
Lineage." CIDR 2005, pp. 262–276.** [verified]

Database provenance records how query results derive from input tuples.
Weltra's evidence records are a much simpler, operational form of
why-provenance for program values (which definitions and sources were read),
not an algebraic provenance semiring.

## 4. Incremental computation

**Hammer, Khoo, Hicks, Foster. "Adapton: Composable, Demand-Driven
Incremental Computation." PLDI 2014, pp. 156–166. DOI 10.1145/2594291.2594324.**
[verified]

Related: Acar's line of work on self-adjusting computation [known]; the Salsa
framework used by rust-analyzer [known]; build systems with recorded
dependencies. Weltra's reuse is a narrow case: a child world reuses an
ancestor's cached result when the recorded dependencies resolve to the same
definitions. It does not do change propagation through a dependency graph.

## 5. Attribution

**Shorrocks. "Decomposition procedures for distributional analysis: a unified
framework based on the Shapley value." Journal of Economic Inequality
11(1):99–126, 2013. DOI 10.1007/s10888-011-9214-z.** [verified]

**Shapley. "A Value for n-Person Games." In Contributions to the Theory of
Games II, Annals of Mathematics Studies 28, Princeton University Press, 1953.**
[known]

**Lundberg, Lee. "A Unified Approach to Interpreting Model Predictions."
NeurIPS 2017.** [known]

Weltra's `explain change` is the Shapley/Shorrocks decomposition of a
difference in a deterministic function's output over changed inputs. It is
standard; Weltra's contribution is only exposing it as a language statement
over world definitions.

## 6. Causal inference (what Weltra does *not* do)

**Pearl. Causality: Models, Reasoning, and Inference. 2nd ed., Cambridge
University Press, 2009.** [known]

`do x = e` borrows the *shape* of the do-operator (replace a definition by a
fixed value, cutting it off from its own causes) within the program. Weltra
does not identify causal effects from data, does not estimate anything, and
its attribution output states that it makes no causal claim.

## 7. Effects

**Leijen. "Koka: Programming with Row-Polymorphic Effect Types." MSFP 2014.**
[known] Effect systems that track what a function may do. Weltra enforces
effects dynamically per world; a static effect system is on the roadmap.

## 8. Versioned data and code

Datomic (database values with as-of queries) [known]; Dolt (a SQL database
with Git-style branches) [known]; Unison (content-addressed code) [known];
spreadsheets with scenario managers [known]. These version or address data
or code by content; Weltra's semantic world id is a lightweight analogue for
sets of definitions.

## 9. Units of measure

**Kennedy. "Types for Units-of-Measure: Theory and Practice." Central European
Functional Programming School (CEFP 2009), LNCS 6299, Springer, 2010.** [known]
The design behind F#'s units of measure: units checked statically, with
inference. Weltra 0.2 applies the same dimensional rules (equal units for
`+`, exponents add under `*`) but only **at run time**; static inference is
on the roadmap.

The Frink language and the Python library Pint [known] attach units to
values at run time and also convert between them. Weltra does not convert.

## 10. Uncertain values

Monte Carlo spreadsheets and estimation tools such as Guesstimate and the
Squiggle language [known] let users write `5 to 10`-style uncertain inputs and
propagate them by sampling. Probabilistic programming languages such as Stan
and Church [known] go further (inference, conditioning), which Weltra does
not attempt: Weltra only propagates samples forward.

**Common random numbers** — reusing the same random draws when comparing
alternatives, to reduce the variance of the difference — is a standard
technique in simulation output analysis (e.g. Law, *Simulation Modeling and
Analysis*, McGraw-Hill) [known]. Weltra gets it from its world semantics: an
inherited definition is the same expression, so it gets the same samples.

One-at-a-time sensitivity ("tornado") tables are standard in decision
analysis; variance-based (Sobol) indices are the usual global alternative
[known]. Weltra implements only the former.

## 11. Surface syntax

- Indentation-defined blocks follow the "off-side rule" (Landin, "The Next 700
  Programming Languages", CACM 1966) [known] as popularised by Python and
  Haskell.
- Query expressions inside a general language: C#'s LINQ query syntax, R's
  dplyr verbs and PRQL's pipelined queries [known]. Weltra's
  `from … where … select` order (source first) is closest to LINQ and PRQL.

## 12. Gaps this project did not research

No systematic survey of scenario-modelling DSLs in finance and operations
research (e.g. algebraic modelling languages), or of uncertainty-aware
spreadsheet languages, was done. Such tools likely offer scenario comparison
and Monte Carlo propagation; a fair novelty claim needs that survey.

## Naming

The project was first called **Aevora**. Searches in December 2026 found USPTO
marks for **AEVORA** (serial 99086835 / registration 8038647, class 26;
registration 8102880, class 8; a pending application, serial 99738527)
[verified via USPTO search results], so the name was dropped.

The project is now **Weltra** (German *Welt*, world, plus *trace*). Checks
done on 2026-12-16:

- crates.io, PyPI and npm: no package named `weltra` (each registry returned
  "not found").
- DNS: no records for `weltra.org` or `weltra.dev` (which suggests, but does
  not prove, that they are unregistered).
- Web search: no programming language, software product or trademark named
  Weltra was found.

Rejected on the way: *Orrery* (an existing Rust diagram language using the
`.orr` extension).

These are searches, not a legal trademark clearance. A formal clearance
search is advisable before a public release.
