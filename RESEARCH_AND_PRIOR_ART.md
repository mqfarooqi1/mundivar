# Research and prior art

Each reference is marked **[verified]** (bibliographic details checked against
a publisher or index page during this project, December 2026), **[indexed]**
(details taken from publisher, index, author or vendor pages returned by web
searches on 2026-12-16; the full text was not read, so descriptions rest on
abstracts and documentation) or **[known]** (well-established work cited from
general knowledge; details not re-checked). No reference here was invented;
if you find an error, please open an issue.

## 1. Closest prior art: first-class worlds

**Warth, Ohshima, Kaehler, Kay. "Worlds: Controlling the Scope of Side
Effects." ECOOP 2011, LNCS 6813, pp. 179–203. DOI 10.1007/978-3-642-22655-7_9.**
[verified]

Worlds/JS and Worlds/Squeak make the program state a first-class value:
`sprout` creates a child world whose reads fall through to the parent and
whose writes stay local, and `commit` propagates them back. This is the most
direct ancestor of Mundivar's worlds. Differences:

- Warth et al. scope **mutable state** (side effects in imperative code);
  Mundivar's worlds are immutable sets of **lazy definitions**, re-evaluated per
  world (spreadsheet semantics), and have no `commit`.
- Mundivar adds comparison, recorded dependencies, change attribution, per-world
  effect permissions and contracts as language constructs.

Anyone describing Mundivar should cite this paper.

## 2. Context-oriented programming

**Hirschfeld, Costanza, Nierstrasz. "Context-oriented Programming."
Journal of Object Technology 7(3):125–151, 2008. DOI 10.5381/jot.2008.7.3.a4.**
[verified]

Layers activate variations of behaviour depending on context. Mundivar's worlds
are similar in spirit (variation selected by a context) but vary *data
definitions* and are compared side by side rather than activated dynamically.

## 3. Provenance and lineage

**Green, Karvounarakis, Tannen. "Provenance Semirings." PODS 2007, pp. 31–40.
DOI 10.1145/1265530.1265535.** [verified]

**Widom. "Trio: A System for Integrated Management of Data, Accuracy, and
Lineage." CIDR 2005, pp. 262–276.** [verified]

Database provenance records how query results derive from input tuples.
Mundivar's evidence records are a much simpler, operational form of
why-provenance for program values (which definitions and sources were read),
not an algebraic provenance semiring.

## 4. Incremental computation

**Hammer, Khoo, Hicks, Foster. "Adapton: Composable, Demand-Driven
Incremental Computation." PLDI 2014, pp. 156–166. DOI 10.1145/2594291.2594324.**
[verified]

Related: Acar's line of work on self-adjusting computation [known]; the Salsa
framework used by rust-analyzer [known]; build systems with recorded
dependencies. Mundivar's reuse is a narrow case: a child world reuses an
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

Mundivar's `explain change` is the Shapley/Shorrocks decomposition of a
difference in a deterministic function's output over changed inputs. It is
standard; Mundivar's contribution is only exposing it as a language statement
over world definitions.

## 6. Causal inference (what Mundivar does *not* do)

**Pearl. Causality: Models, Reasoning, and Inference. 2nd ed., Cambridge
University Press, 2009.** [known]

`do x = e` borrows the *shape* of the do-operator (replace a definition by a
fixed value, cutting it off from its own causes) within the program. Mundivar
does not identify causal effects from data, does not estimate anything, and
its attribution output states that it makes no causal claim.

## 7. Effects

**Leijen. "Koka: Programming with Row-Polymorphic Effect Types." MSFP 2014.**
[known] Effect systems that track what a function may do. Mundivar enforces
effects dynamically per world, and `mundivar check` infers the effects a world
definition reaches through named functions (W0601, W0602). There are no
effect types or row polymorphism yet.

## 8. Versioned data and code

Datomic (database values with as-of queries) [known]; Dolt (a SQL database
with Git-style branches) [known]; Unison (content-addressed code) [known];
spreadsheets with scenario managers [known]. These version or address data
or code by content; Mundivar's semantic world id is a lightweight analogue for
sets of definitions.

## 9. Units of measure

**Kennedy. "Types for Units-of-Measure: Theory and Practice." Central European
Functional Programming School (CEFP 2009), Revised Selected Papers, LNCS 6299,
Springer, 2010, pp. 268–305. DOI 10.1007/978-3-642-17685-2_8.** [indexed]
The design behind F#'s units of measure: units checked statically, with
inference and unit polymorphism. Mundivar applies the same dimensional rules
(equal units for `+`, exponents add under `*`) at run time, and `mundivar
check` infers units per world without running the program. Its unit
variables (`fn add(a: 'u, b: 'u) -> 'u`) follow Kennedy's idea that units
form a free abelian group, but are solved per call rather than by
type inference over the whole program.

**Chambers, Erwig. "Automatic detection of dimension errors in
spreadsheets." Journal of Visual Languages and Computing 20(4):269–283,
2009.** [indexed] Dimension inference over spreadsheet formulas, the closest
precedent for checking units in a spreadsheet-like, definition-based model.

**McKeever, Bennich-Björkman, Salah. "Unit of measurement libraries, their
popularity and suitability." Software: Practice and Experience 51(4), 2021.
DOI 10.1002/spe.2926.** [indexed] A survey of 38 open-source unit libraries
and 91 practitioners; it argues that units see little use unless the
language or IDE supports them, which is the case Mundivar makes by building
them in.

The Frink language and the Python library Pint [known] attach units to
values at run time and convert between them, as Mundivar's `unit` definitions
and `as` do.

## 10. Uncertain values

Monte Carlo spreadsheets and estimation tools such as Guesstimate and the
Squiggle language [known] let users write `5 to 10`-style uncertain inputs and
propagate them by sampling. Probabilistic programming languages such as Stan
and Church [known] go further (inference, conditioning), which Mundivar does
not attempt: Mundivar only propagates samples forward.

**Common random numbers** — reusing the same random draws when comparing
alternatives, to reduce the variance of the difference — is a standard
technique in simulation output analysis (e.g. Law, *Simulation Modeling and
Analysis*, McGraw-Hill) [known]. Mundivar gets it from its world semantics: an
inherited definition is the same expression, so it gets the same samples.

One-at-a-time sensitivity ("tornado") tables are standard in decision
analysis; variance-based (Sobol) indices are the usual global alternative
[known]. Mundivar implements only the former.

## 11. Surface syntax

- Indentation-defined blocks follow the "off-side rule" (Landin, "The Next 700
  Programming Languages", CACM 1966) [known] as popularised by Python and
  Haskell.
- Query expressions inside a general language: C#'s LINQ query syntax, R's
  dplyr verbs and PRQL's pipelined queries [known]. Mundivar's
  `from … where … select` order (source first) is closest to LINQ and PRQL.

## 12. Scenario and decision-modelling tools (survey, 2026-12-16)

**Analytica** (Lumina Decision Systems) [indexed: vendor documentation and
Wikipedia]. Models are influence diagrams of named variables with
definitions; uncertain inputs are propagated by Monte Carlo, Latin hypercube
or Sobol sampling; it offers parametric analysis, range sensitivity
(tornado) and *importance analysis* (how much output uncertainty each input
explains); each variable has a units attribute. This is the closest existing
tool to Mundivar's mix of definitions, uncertainty and sensitivity. Whether
Analytica *checks* units for consistency was not established.

**Causal** (causal.app) [indexed: vendor documentation]. A financial
modelling product where an input written as a range (`0 to 100`) makes the
whole model run as a Monte Carlo simulation, and scenarios are set up and
compared side by side.

**Vensim** [indexed: vendor documentation and an MIT course checklist] and
**Stella/iThink** [indexed: vendor documentation]. System-dynamics tools that
check equations for unit consistency; Vensim also runs Monte Carlo
("multivariate sensitivity") simulations over parameter ranges. So **unit
checking and Monte Carlo propagation in one modelling tool are prior art.**

**AIMMS** [indexed: language reference] checks unit consistency of
definitions in an algebraic modelling language. **GAMS GUSS** — Bussieck,
Ferris, Lohmann, "GUSS: Solving Collections of Data Related Models Within
GAMS", in Kallrath (ed.), *Algebraic Modeling Systems*, Springer, 2012,
pp. 35–56, DOI 10.1007/978-3-642-23592-4_3 [indexed] — solves a collection
of scenarios that share one model and differ in data, and stores chosen
results per scenario.

**Squiggle** (Quantified Uncertainty Research Institute) [indexed: project
repository and announcements] is an estimation language ("Guesstimate as a
programming language") for writing and combining distributions, explicitly
not an inference language — the same niche as Mundivar's `+-` and
distribution builtins.

What none of these was found to offer, from the documentation read: a
comparison that reports which changed definitions a result actually read,
Shapley attribution of a difference to changed definitions, or per-scenario
effect permissions. The survey read documentation, not the products
themselves.

Correction, 2026-12-25: this list also named scenarios that inherit from each
other. Other modelling tools do offer that; see §17.

## 13. Variation and multiverse analysis

**Erwig, Walkingshaw. "The Choice Calculus: A Representation for Software
Variation." ACM TOSEM 21(1), article 6, 2011.** [indexed] A formal language
for variation (choices between alternatives inside one artifact), proposed as
a lambda-calculus-like foundation for variation research.

**Meinicke, Wong, Kästner, Thüm, Saake. "On Essential Configuration
Complexity: Measuring Interactions in Highly-Configurable Systems." ASE
2016.** [indexed] and **Meinicke, Wong, Kästner, Saake. "Understanding
Differences among Executions with Variational Traces." arXiv 1807.03837,
2018.** [indexed] *Variational execution* runs many configurations at once,
sharing the common work, and explains how executions differ. This is close to
two Mundivar ideas — reuse across variants and explaining a difference between
runs — at the level of program configurations rather than model definitions.

**Liu, Kale, Althoff, Heer. "Boba: Authoring and Visualizing Multiverse
Analyses." IEEE TVCG, 2021 (IEEE VIS 2020). DOI
10.1109/TVCG.2020.3028985.** [indexed] A DSL in which an analysis is written
once with local alternatives; every combination is run and the results are
viewed together. Comparable to Mundivar's worlds as named alternatives, though
Boba enumerates combinations of decisions rather than deriving scenarios from
one another.

## 14. Uncertain values in a general-purpose language

**Bornholt, Mytkowicz, McKinley. "Uncertain<T>: A First-Order Type for
Uncertain Data." ASPLOS 2014, pp. 51–65. DOI 10.1145/2541940.2541958.**
[indexed] A type for probability distributions in an ordinary language,
evaluated lazily by sampling, with hypothesis tests deciding conditionals.
The closest precedent for Mundivar's uncertain values as ordinary values;
Mundivar uses a fixed sample count and does not test hypotheses.

**Goodman, Mansinghka, Roy, Bonawitz, Tenenbaum. "Church: a language for
generative models." UAI 2008, pp. 220–229.** [indexed] A probabilistic
programming language with inference (`query`), which Mundivar does not attempt.

## 15. Possible worlds and what-if in databases

**Huang, Antova, Koch, Olteanu. "MayBMS: a probabilistic database management
system." SIGMOD 2009 (demo), pp. 1071–1074.** [indexed] A probabilistic
database is a weighted set of possible worlds over one schema, stored
compactly. The word "world" is shared with Mundivar; the meaning differs
(MayBMS's worlds are alternatives with probabilities, queried together).

**Campbell, Arab, Glavic. "Efficient Answering of Historical What-if
Queries." SIGMOD 2022.** [indexed] (Mahif) answers "what if this past
transaction had been different?" by replaying a database's history, using
provenance and slicing to skip what cannot be affected — the same
question as `compare` asked of a transaction log.

## 16. Provenance in programming languages

**Acar, Ahmed, Cheney, Perera. "A Core Calculus for Provenance." Journal of
Computer Security 21:919–969, 2013 (earlier version at POST 2012).**
[indexed] Traces for a higher-order functional language that can be replayed
and sliced. Mundivar's evidence is a much shallower record (which definitions
and sources were read), without traces or slicing.

**Murta, Braganholo, Chirigati, Koop, Freire. "noWorkflow: Capturing and
Analyzing Provenance of Scripts." IPAW 2014, LNCS, Springer. DOI
10.1007/978-3-319-16462-5_6.** [indexed] Collects provenance of Python
scripts without changing them, and diffs provenance between runs; compare
`mundivar replay` and the evidence log.

## 17. Scenario inheritance and the tools first skipped (survey, 2026-12-25)

The first survey left out the tools below. Vendor pages marked **[read]** were
opened and read on 2026-12-25; no product was installed or run.

**Scenario inheritance is prior art.** Three products document scenarios that
form a hierarchy, where a child holds only its differences and a later change
to the parent reaches the child:

- **WEAP** (Stockholm Environment Institute), water planning [read: "Scenario
  Inheritance", weap.sei.org]. A scenario inherits default *expressions* from
  its parent and overrides them for chosen branches and variables, to any
  number of levels; editing the parent edits the family. This is very close to
  Mundivar's worlds of definitions. **LEAP**, from the same institute, describes
  a search order for inherited expressions that includes several parents
  [read: "Understanding Expression Inheritance", LEAP help].
- **Oracle Strategic Modeling** [read: "Performing What-If Analysis with
  Scenarios"]. A scenario inherits accounts, input values and forecast methods
  from one or more others, searched in order.
- **Bentley SewerCAD** [read: "Base and Child Scenarios"]. A child keeps a
  dynamic link to its parent and can override values for some elements.

**@RISK** (Lumivero, formerly Palisade) [read: "RiskSimtable", "Sampling
Settings", "Reproducibility"]. `RiskSimtable` gives a value for each of
several simulations, and the simulations can all use one seed, which the
documentation recommends for isolating the variation between two simulations.
So **common random numbers across scenarios are a documented setting** there.

**Oracle Crystal Ball** [read: Decision Table and Scenario Analysis pages, run
preferences, glossary]. The Decision Table tool runs one simulation for each
tested value of one or two decision variables; the Scenario Analysis tool
matches forecast values with the assumption values that produced them; a run
can reuse the same sequence of random numbers; sensitivity of a forecast to
its assumptions is computed.

**Excel Scenario Manager** [read: Microsoft Support]. A scenario is a named set
of up to 32 input values that Excel substitutes into the sheet; a summary
report puts the scenarios side by side. The page describes no inheritance
between scenarios.

**Modelica** [read: language specification 3.6, chapters 4, 7 and 19]. A model
extends another and modifies chosen declarations, so variants of a model by
inheritance and override are part of a published modelling language. `Real` has
a `unit` attribute with a defined syntax. Whether and how tools check units
was not established.

**Stochastic programming.** Valente, Mitra, Sadki, Fourer, "Extending Algebraic
Modelling Languages for Stochastic Programming", INFORMS Journal on Computing
21(1), 2009, pp. 107–122, DOI 10.1287/ijoc.1080.0282 [verified] extends AMPL
with scenarios for two-stage and multistage problems. Scenarios there are the
possible outcomes inside one optimisation, not alternative models to compare.

**Attribution between two states.** Budhathoki, Michailidis, Janzing,
"Explaining the root causes of unit-level changes", arXiv:2206.12986, 2022, and
Kwon, Lee, Pouliot, "Group Shapley Value and Counterfactual Simulations in a
Structural Model", arXiv:2410.06875, 2024 [indexed: abstracts] both use Shapley
values to attribute the change between two states to its inputs; the second
compares two sets of model parameters. **Shapley attribution of the difference
between two scenarios is therefore prior art as a method.** Sharma, Li, Jiao,
"The Counterfactual-Shapley Value: Attributing Change in System Metrics",
arXiv:2208.08399, 2022 [indexed: title and authors] is on the same subject.

**Analytica and units.** Its documentation says that the units of a
user-defined function are "not used in any calculation" [read: User-Defined
Functions], which suggests that units there are labels. A search of its
documentation for "Shapley" returned no pages. Neither point was tested in
the product.

## 18. Business planning products (survey, 2026-12-25)

Pages marked **[read]** were opened and read on 2026-12-25; no product was
installed or run.

**Valsight** is the closest product found so far [read: "Scenarios", "Scenario
Bridges", "Assumption Effects", "Grouping Assumption Effects in Bridges",
"Units"]. A driver model is a graph of nodes with formulas. A scenario is a set
of assumptions applied to a baseline. A *scenario bridge* splits the difference
between scenarios into one step for each assumption, line item or dimension.
The effect of an assumption is the scenario with it minus the scenario without
it, and the interactions between assumptions ("cross effects") are drawn as
one bar, as one bar each, or left out. The model check warns when a node's
unit differs from the unit its formula gives, and adding different units
fails. So **splitting a scenario difference by changed assumption, built into
a modelling tool that also checks units, is prior art.** What differs in
Mundivar: `explain change` uses Shapley values, so interactions are shared among
the inputs and the parts add up to the whole change.

**Bentley HAMMER** [read: "Scenario Comparison"] compares the input values of
two scenarios and marks the groups that differ. **Workday Adaptive Planning**
[read: "Download and Review Scenario Changes"] exports the accounts and
assumptions that changed, with the base value beside the scenario value. So
**listing the inputs that differ between two scenarios is prior art.** Neither
page describes limiting the list to the inputs a chosen result depends on.

**IBM Planning Analytics** [read: a post on IBM's community site, January
2026] has a variance analysis of two versions against two drivers, such as
price and quantity, with a generated text summary.

**Pigment** and **Causal** [read: their pages on comparing scenarios] show
scenarios side by side. The pages read describe no list of changed inputs and
no split of the difference by input.

What none of the documentation read in §12, §17 and §18 was found to
describe: a comparison that separates the changed inputs a result actually
read from those it did not, or permissions for effects that differ between scenarios.

### Still not covered

Anaplan's help page could not be read (it needs a browser), and no
documentation for Quantrix or Cube was found. All of these products are large,
and a feature may exist on a page that was not read. No product in this survey
was installed or run.

## Naming

The project has been called **Mundivar** (Latin *mundi*, of the world, and
*vary*) since 2026-12-26. It was Aevora until 2026-12-16 and Weltra after that.
This section keeps the checks in the order they were made; the ones for
Mundivar are under "Candidates for a new name".

The project was first called **Aevora**. Searches in December 2026 found USPTO
marks for **AEVORA** (serial 99086835 / registration 8038647, class 26;
registration 8102880, class 8; a pending application, serial 99738527)
[verified via USPTO search results], so the name was dropped.

The project was then called **Weltra** (German *Welt*, world, plus *trace*). Checks
done on 2026-12-16:

- crates.io, PyPI and npm: no package named `weltra` (each registry returned
  "not found").
- DNS: no records for `weltra.org` or `weltra.dev` (which suggests, but does
  not prove, that they are unregistered).
- Web search: no programming language, software product or trademark named
  Weltra was found.

Rejected on the way: *Orrery* (an existing Rust diagram language using the
`.orr` extension).

Checks repeated on 2026-12-20, before the 1.0 work:

- crates.io, PyPI and npm: still no package named `weltra` (HTTP 404 from
  each registry's API).
- DNS: no A record for `weltra.org`, `weltra.dev`, `weltra.io` or
  `weltra.com`; `weltra.it` resolves.
- Web search found three users of the name, none a programming language:
  **Weltra CRM** (weltracrm.com), a WhatsApp sales and messaging product,
  which is software; **Weltra**, a freight forwarding company in Genoa
  (weltra.it, per its Crunchbase profile); and a GitHub user `Weltra` with
  unrelated repositories. The 2026-12-16 note that no software product was
  found is therefore out of date.
- No trademark record for WELTRA turned up in the indexed results; the
  nearest marks were WELLRA (US, kitchen appliances), WELARA (US) and
  WELTRIXA (UK, class 21). The USPTO, EUIPO and WIPO databases were not
  searched directly.

Trademark registers searched on 2026-12-25 (USPTO Trademark Search, and
TMview, which covers the EU, UK, US, Australia, WIPO and other offices):

- **No live mark spelled WELTRA was found in class 9 or 42.** Exact matches
  are a live Indian mark in class 5 (2313703), an expired Hungarian one in
  classes 35, 36 and 42 (M9201081), and WELTRA SENIOR LIVING, abandoned in the
  US (78445132, class 35).
- **WELLTRA is a live US registration in class 9** (serial 98257183,
  registration 7750055, ABTEK GROUP INC), one letter away: "Downloadable
  computer application software for mobile phones, namely, software for health
  and wellness monitoring and vital signs measurement."
- **WULTRA is registered in classes 9, 35, 42 and 45** by Wultra s.r.o., which
  sells authentication and fraud-prevention software to banks: EU (017926644,
  018282648), UK and WIPO (1485411, 1584384, 1685985, 1896770), among others.
- Further away but live in class 9 or 42: VELTRA (Japan, Australia, Brazil),
  WELTRAP (Argentina, class 42), WELTA (US and others), CELTRA (US, class 42).
- WIPO's own Global Brand Database was not searched, because it asked for a
  human check. Unregistered use, such as Weltra CRM, gives no register entry.
- `weltra.ai` was registered by someone on 2026-11-27 and shows a parking
  page; `weltra.org`, `weltra.dev`, `weltra.io`, `weltra.com` and `weltra.app`
  still have no address record.

Whether WELLTRA or WULTRA is close enough to matter for a programming language
is a legal judgement that this search does not make.

### Candidates for a new name (2026-12-25)

About fifty coined or rare words were screened: crates.io, PyPI, npm and
GitHub account names, then address records for .com, .org, .dev and .io. The
survivors were searched in TMview for similar live marks in classes 9 and 42.
The owner chose Mundivar on
2026-12-26.

| Name | From | Similar live marks in classes 9 and 42 |
|---|---|---|
| **Mundivar** (chosen) | Latin *mundi*, of the world, and *vary* | MUNDIAR (Brazil, class 9) |
| Plurimund | Latin *plures* and *mundus*, many worlds | none found |
| Leibnar | Leibniz, who wrote of possible worlds | none found |
| Varldic | Swedish *värld*, world | none found |
| Verdivar | Norwegian *verden*, world, and *vary* | none found; VERDIVA is common in other classes |

Mundivar also has no US record (USPTO), no GitHub repository or account, no
web page found under the name, and no registration for its .com, .org, .dev or
.io domain (404 from each domain registry). In other classes the nearest marks
are MUNDIVER, MUNDIVA and MUNDIVAC.

Rejected: Altermund (ALTERMIND, class 42), Worldfork (GitHub projects on
counterfactual worlds already use it, and WorldForge is a game project),
Compossible (GitHub projects use it, and the .com is registered), Supposit
(reads as "suppository"), Jahanor and Mondiff (weaker fit).

GitHub's Linguist already assigns `.wlt` to another language; it lists no
language for `.mdv`.

These are searches, not a legal trademark clearance. Because another
software product uses the name, a formal clearance search, at least in
classes 9 and 42, is advisable before a public release.
