# 2026-12-29 — ADRs compared with STATUS.md; the bodies table removed; the order of work; four checks; what a model may read; Definitions inside used models; labels where results are read

- **Who:** the owner and an agent (Claude Code)
- **Goal:** check that the ADRs and STATUS.md agree, and that whatever an ADR leaves unbuilt is listed in STATUS.md; then remove the table of all bodies and place the work found

## Done

- All 119 ADRs read against STATUS.md, the roadmap, the open questions and the code.
- STATUS.md: what accepted ADRs leave unbuilt, in **Next up** or **Accepted, waiting**; the plugin interface's item cut to what is left; stale statements corrected (study vectors over two parameters, remembered study points, parameters over rows, who sends the pointer, units as written, nodes without values, counts of tests and examples); scenes, mechanisms, tables and meshes added to What works.
- ADR status lines and the index name the later ADRs that amend them. The text of decisions is unchanged.
- Roadmap: probes ticked; acausal connections replaced by FMI import (ADR 0084). Open questions Q58 and Q60, the glossary and the block contract corrected.

- The table of all bodies removed from Definitions (ADR 0119's last part): links between a joint, its body and the body it hangs from; a refused change's reason under the sketch.

- The four small checks that were first in Next up: `check --agent` on separate files (ADR 0110), template inputs' units (ADR 0113), the step-size warning (ADR 0060), `--native` and `native=True` (ADR 0089). Each ADR says how it was built.
- What a model may read (ADR 0092), in full: the load context `simsandbox_core::reading`, the project marker, `--allow-read`, `SIMSANDBOX_READ`, `allow_read`, the app's question and **Files…** menu, `reads` in `check`.
- A used model's study of a model defined in its own file: the definition now goes with it when the used file is put in place. First noted as a matter of folders only; it failed in one folder too.
- Definitions for blocks inside used models (ADR 0118, "Blocks inside used models"): blocks by their path, `app/place.rs`; the equation window removed; three bugs fixed on the way, listed there. A built-in example's files are now put in place whole: two tests opening one at once met a file half written.
- Labels where results are read (ADR 0121): what sets each limit and the held wires, on views, exports and the diagram.
- The plugin interface compared, with measurements (`spikes/plugin-routes`): [report](../research/2026-12-29-plugin-interface.md).
- Its spike (`spikes/wasm-plugin`), after the owner accepted the recommendations: [ADR 0122](../decisions/0122-plugins-packages-webassembly-processes.md).

## Decided

- [ADR 0120](../decisions/0120-order-of-work-after-the-audit.md): where each piece of work found goes. The owner asked the agent to decide.
- Made while building the checks, by the agent:
  - Reaching inside a file is a problem only on parts marked as an agent's; the ADR did not say.
  - The step warning speaks of decay only, since there an implicit method keeps the answer.
  - `--native` waits for the build, since a short run would end before it.

- Made while building ADR 0092, by the agent: see its "Built" section (a model not saved reads only what is granted; used models' folders give no rights).

## Left open

- Next: the plugin interface, now first in STATUS's Next up; [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md), proposed, has the manifest and the contract and waits for the owner's review.
- Definitions inside used models: tried by tests and screenshots only. ADR 0118 lists what is not included.
- The question about reading outside the project has been tried by tests only, not in the window.
- The panel under the sketch has not been tried by the owner in the window.

## Notes for the next session

- Bodies of older ADRs still describe the Inspector, the parts runner and other removed things as they were when written; the status line says what replaced them.
- Absence in the code was found by searching for names, so a feature built under another name could be listed as missing. Smaller items rest on the ADR's own "not yet" note.
- The audit first said that only the table could put a body back on the ground, from ADR 0116's note. The joint's settings could already (**joins it to**). Check an old "not yet" against the code before planning on it.
- A template input takes a dimensionless signal only if it declares no unit (or `rad`, `1`), as a wire's end does. The history now tells "no unit" from "not known" (`History::known_unit`).
- The test counts in STATUS come from a cloud session on Linux, 2026-12-29; CI has not run them yet.
