# 0124 — Formulas of the time run in time

- **Status:** Accepted (owner, 2026-12-30)
- **Date:** 2026-12-30
- **Amends:** [ADR 0072](0072-models-with-nothing-in-time.md) decision 1, [ADR 0067](0067-experiments-and-time-from-data.md) (which models run on new data)
- **Builds on:** [ADR 0083](0083-rounds-are-not-seconds.md) (a block says whether it reads `t`), [ADR 0123](0123-plugin-manifest-and-contract.md)

## Context

The owner opened the satellite example and it did not move: the app said "Evaluated, not run in time". SGP4 gives a position directly from the time, so its block has no states, and ADR 0072 calls a model without states, tables, data, clocks and schedule one with nothing in time. The same held for typed equations such as `y = sin(w*t)`. Two more places used the same test:

- **Studies** evaluated each point of such a model once, at t = 0, so its final values and reductions were those of t = 0. Wrong numbers, with no warning.
- **Used models** without states run on new data: they are evaluated at the start and when a link delivers. With no link into it, a formula of `t` was recorded at t = 0 only.

`simsandbox run` of the model itself was right, and so was what other models read from such a used model.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| **A block that reads `t` runs in time** | Right in every case; typed equations already say whether they read it | Blocks that cannot be looked into must say |
| Give such a block a state (a clock) | No rule changes | Every author must know; existing models stay wrong |
| Run every model in time, as before ADR 0072 | One rule | Time and rewind that mean nothing for studies and plain formulas, which ADR 0072 removed |

## Decision

1. A block **follows the time** if it has states or tables, or reads `t` (`BlockSpec::follows_time`). A model has **nothing in time** when no block follows the time or reads recorded data, and it has no clocks and no scheduled inputs. The app, studies and `run` all ask this one function.
2. **A block that does not say whether it reads `t` is taken to.** Running a model that does not change costs some steps; not running one that does gives wrong results. An input block set by a pointer is the exception: its values come from outside.
3. **Plugins:** a block without states is taken to read the time, since its code does not show it. `"reads_time": false` in its manifest says that it does not; `check` and `plugin test` compare its outputs at several times.
4. **A used model** that reads `t`, that no link feeds and that has no clock given runs at its file's `run.dt`, as one with states does. One that a link feeds still runs on new data: it is recorded when the link delivers, and other models read it as it is at each of their steps. One that reads recorded data is still evaluated at its samples.

## Consequences

- A study of a model with formulas of `t` and no states now runs every point to its end: other results than before, and slower. Models with states, and formulas without `t`, are unchanged.
- The satellite example plays at 1,800 times real time: at 1× a step of 60 s takes a minute.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none.
