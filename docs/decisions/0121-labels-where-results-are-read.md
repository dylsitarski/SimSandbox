# 0121 — Labels where results are read

- **Status:** Accepted; carries out the labels of [0004](0004-method-classification.md) and the flag of [0002](0002-layered-block-contract.md)
- **Date:** 2026-12-29

## Context

[Method classification](../architecture/method-classification.md) promises both labels on the model, every plot and every export, with the block that sets each limit. They showed in the toolbar, the Overview, Definitions and JSON only, and never said which block. ADR 0002 also asks that connections carrying coupling error be flagged: the accuracy label is about methods, so it does not show that error.

Open points: which wires to flag (every built-in type but the agents and studies is in the equations domain, yet two equation blocks with different methods are stepped apart too), and how a CSV carries labels.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| Flag wires whose ends declare different domains | the letter of ADR 0002 | misses equation blocks stepped apart; flags inputs and studies whose values are exact |
| **Flag wires held over the step while their value changes within it** | exactly the wires with coupling error | must follow values through formulas |
| Labels as a `#` line in the CSV | one file | breaks plain readers of CSV, `input.file` among them |
| **Labels in a file beside the CSV** | the CSV stays plain | two files to keep together |

## Decision

1. **What sets a limit is named.** A model's labels list the blocks as slow, and as inaccurate, as the model, with their methods. Nothing is listed at the best a method may declare (real-time; Quantitative, [ADR 0061](0061-verified-is-earned-per-case.md)). A block in a fused group counts with the group's method, and a formula in one sets no limit.
2. **A held wire** joins two parts stepped apart, into one that advances in time, from a value that changes within the step (states, agents, time, or formulas of them). Its end reads the value from the start of the step: an error of the order of `run.dt`. Not held: inputs and maps, which change between steps only, and wires into formulas, maps and studies, which read at an instant.
3. **One line** says both wherever results are read, such as `RealTime · Qualitative: rough · 2 held wires`: on every view, in the app and in rendered images, the toolbar, the Overview, the card `explain` prints and `run`'s standard error. In the app all of it is on hover. It is coloured when accuracy is Qualitative or a wire is held.
4. **Exports:** JSON has `labels` with `speed`, `accuracy`, `set_by` and `held_wires`. Each probe's CSV has `<stem>.labels.json` beside it. `run`'s CSV goes to standard output and stays plain; its labels go to standard error.
5. **The diagram marks held wires** with two bars in a disc, on screen and in `render --diagram`, also between used models and inside them; hovering says what it means.

The labels are the whole model's on every view, not those of the blocks a view draws: what a block shows depends on what drives it.

## Consequences

- Code: `simsandbox_core::labels` (`Model::labels`, `labels_of`, `held_wires`) and `simsandbox_session::labels` (the line, JSON, the file beside, marking a diagram).
- Of the built-in examples only sheep grazing has held wires.
- A study's block is named, not the block inside its model that limits it; open the study's model to see that.
- The size of the coupling error is still not estimated; that waits for the adaptive master ([STATUS](../STATUS.md)).

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none; a held wire is a property of a wire.
