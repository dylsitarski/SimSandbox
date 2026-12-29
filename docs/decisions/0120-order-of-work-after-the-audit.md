# 0120 — Where the work the audit found goes in the order

- **Status:** Accepted (agent, 2026-12-29: the owner asked for the places to be determined and decided)
- **Date:** 2026-12-29
- **Amends:** [ADR 0057](0057-phase-2-plan.md) (four small items come before item 4, the plugin interface)

## Context

Every ADR was compared with the code on 2026-12-29 ([session note](../sessions/2026-12-29-adr-status-audit.md)). That gave a list of accepted work that was built nowhere and scheduled nowhere: some promised outright, some waiting for a condition. The order so far was the plugin interface, agents as models, 3D scenes, the language reference, then an MCP server.

The owner put one item first, the table of all bodies ([ADR 0119](0119-mechanism-editor-shows-the-selection.md)), removed the same day, and left the rest to be placed.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| A. The plugin interface first, as ADR 0057 has it; the rest after | the largest gain soonest | plugins would travel in shared models while a model may still read any path; outside blocks of unknown accuracy would arrive before results show their labels |
| B. Everything promised first | no promise left open | delays plugins by work that nothing depends on (steady states, views of many axes) |
| **C. Before plugins only what plugins need or what is small and wrong today; the rest where it is first used** | each item lands next to what uses it | the list must say what each waits for |

## Decision

C. The rules:

1. **First, checks that say less than they promise:** small, no design left, and people and agents rely on them now.
2. **Before the plugin interface, what it makes worse if missing:** what a model may read, one place to edit any block, and labels where results are read.
3. **After it, the owner's order stands** (agents as models, 3D scenes, the language reference, MCP). New items go between by what they need, never moving those past each other.
4. **What waits for a condition is tied to the work that meets it,** so it is taken up there and not on its own.

| Work | Place | Why there |
| --- | --- | --- |
| `check --agent` on values reaching inside a separate file (0110), a template input's unit (0113), the stiff-grid warning (0060), `--native` and `native=True` (0089) | 1 | rule 1 |
| What a model may read (0092) | 2 | a plugin is one more file a model names; the load context it needs also replaces the registry's thread-local folder, which the plugin interface meets next |
| Definitions edits blocks inside used models (0118) | 3 | plugins supply their own definitions; they should have one place to appear, not a pane and an old window |
| Labels on plots and exports, and connections across domains flagged (0004, 0002) | 4 | plugins bring blocks whose accuracy only a label tells |
| The plugin interface (0057 item 4), with loop solving moved out of the kernel (0070) and what 0098 left | 5 | as before |
| Steady states and implicit equations (0019), with symbolic Jacobians and the method choice between them and finite differences (0020) | 6 | uses the Newton solver that exists; a choice of Jacobian means something only once there are two; useful to every audience, and to Phase 3's published results |
| Agents as models (0079 stage 5), with `activate` on studies over rows (0088) | 7 | as before |
| 3D scenes, with the scene layers not built (0093, 0101) | 8 | as before; a layer's form should be settled for 2D and 3D once |
| The language reference (0111), then the ADRs it and 0110 ask for (extension, contracts) | 9 | as before; those decisions need the semantics written down |
| Scatter matrix, parallel coordinates (0081), an axis slot bound by name (0086) | 10 | nothing waits for them; ML blocks and uncertainty quantification will use them most |
| Exactness levels (0082) | in 5 if the route chosen admits blocks that are not exact, else with the first such block | the ADR's own condition |
| The coupling error's estimate (0002) and run-ahead for models linked one way (0090) | with the adaptive master | both change how the master steps |
| The convergence check (0061) | first in Phase 3 | its gate, a published result, needs a case that earns Verified |

The rest waits for a model that needs it, listed in [STATUS](../STATUS.md).

## Consequences

- The plugin interface starts four items later. Those are small beside it; only ADR 0092 touches the loader broadly.
- [STATUS](../STATUS.md)'s **Next up** follows this order and stays the place to read it; the [roadmap](../roadmap.md) names what goes with the later phases' items.
- The owner may reorder by editing STATUS; no new ADR is needed unless a rule above changes.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none.
