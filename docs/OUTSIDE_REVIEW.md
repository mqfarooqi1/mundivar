# Guide for an outside reviewer

Mundivar claims very little novelty, and those claims rest on reading
documentation. This guide helps someone outside the project try to prove them
wrong. A review that finds prior art is as useful as one that does not.

About an hour covers part A. Part B takes longer and needs one of the tools.

## A. Read and object

Read [NOVELTY_ASSESSMENT.md](../NOVELTY_ASSESSMENT.md), then answer:

1. Do you know a tool or language that compares two scenarios and separates
   the changed inputs a result read from the ones it did not? (Point 1.)
2. Do you know one where each scenario has its own permission to write files,
   use the network or read the clock? (Point 2.)
3. Is anything in the table "What is not new" credited to the wrong work, or
   missing an earlier one?
4. Does any sentence on the website or in the README claim more than the
   assessment supports?

For each answer, please give a link, a paper or a screenshot, and the version
of the tool.

## B. Build the same model elsewhere

### The model

[examples/unread_input.mdv](../examples/unread_input.mdv):

| Name | Unit | Base | Plan |
|---|---|---|---|
| `price` | usd | 10 | 12 |
| `volume` | none | 100 | 90 |
| `unit_cost` | usd | 6 | 6 |
| `rent` | usd | 200 | 200 |
| `staff` | none | 5 | 6 |
| `profit` | usd | `(price - unit_cost) * volume - rent` | same formula |
| `output_per_person` | none | `volume / staff` | same formula |

`staff` changes, but `profit` does not depend on it. That is the point of the
model.

### What Mundivar prints

    mundivar run examples/unread_input.mdv

- Profit is 200 usd in `base` and 340 usd in `plan`, a change of +140 usd.
- Changed inputs: `price` and `volume`. Changed but not used by this result:
  `staff`.
- Shapley parts: `price` +190, `volume` -50, `staff` 0. They add up to +140.
- One at a time from `base`: `price` +200, `volume` -40, interaction -20.

A tool that measures each effect as *plan with the change* minus *plan without
it* should give `price` +180, `volume` -60 and a cross effect of +20. These
figures were worked out by hand from the formulas, not seen in any product.

### Questions to answer in the tool

| # | Question | Tests |
|---|---|---|
| 1 | Can `plan` be stored as only its three differences from `base`? | known prior art |
| 2 | When the two are compared for `profit`, does the tool list what changed? | known prior art |
| 3 | Does that list treat `staff` differently, without being told to? | point 1 |
| 4 | Does it split the +140 by input? What are the numbers? | point 3 |
| 5 | Give `unit_cost` the unit `eur`. Is there an error or a warning? When? | unit checks |
| 6 | Make `volume` uncertain (mean 100, sd 20) in both and change only `price`. Do both scenarios use the same draws, and did you have to ask for that? | point 6 |
| 7 | Can one scenario be forbidden to write a file while the other may? | point 2 |

Question 3 matters most. If the answer is yes in any tool, point 1 is prior
art and will be moved.

### Where to get the tools

Checked on the vendors' pages on 2026-12-25; terms can change.

- **Analytica**: the Free edition does not expire and allows 101 user objects,
  which is enough for this model.
- **Vensim**: Vensim PLE is free for personal and educational use; commercial
  use may be evaluated for up to 90 days. Monte Carlo simulation may need a
  paid edition, so question 6 may have to be skipped.
- **Valsight**: a commercial product. No free edition was found, so this needs
  a demo from the vendor or someone who already uses it.

## Reporting back

Open an issue with
[This already exists](https://github.com/mqfarooqi1/mundivar/issues/new?template=prior-art.yml),
or send your answers to whoever asked you.

For each question: the tool and its version, yes or no, and a screenshot or
the steps. "Could not find out" is a useful answer. Findings go into
RESEARCH_AND_PRIOR_ART.md with the reviewer's name only if they agree.
