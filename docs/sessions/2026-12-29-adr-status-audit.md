# 2026-12-29 — ADRs compared with STATUS.md

- **Who:** the owner and an agent (Claude Code)
- **Goal:** check that the ADRs and STATUS.md agree, and that whatever an ADR leaves unbuilt is listed in STATUS.md

## Done

- All 119 ADRs read against STATUS.md, the roadmap, the open questions and the code. Documentation only: no code changed.
- STATUS.md: a new section, **Accepted, not fully built**; ADR 0092 made an item of Next up; the plugin interface's item cut to what is left; stale statements corrected (study vectors over two parameters, remembered study points, parameters over rows, who sends the pointer, units as written, nodes without values, counts of tests and examples); scenes, mechanisms, tables and meshes added to What works.
- ADR status lines and the index name the later ADRs that amend them. The text of decisions is unchanged.
- Roadmap: probes ticked; acausal connections replaced by FMI import (ADR 0084). Open questions Q58 and Q60, the glossary and the block contract corrected.

## Decided

- Nothing.

## Left open

- When the first group of **Accepted, not fully built** is to be built, and where ADR 0092 goes in the order: the owner's to choose.

## Notes for the next session

- Bodies of older ADRs still describe the Inspector, the parts runner and other removed things as they were when written; the status line says what replaced them.
- Absence in the code was found by searching for names, so a feature built under another name could be listed as missing. Smaller items rest on the ADR's own "not yet" note.
- Test counts come from CI's log of 2026-12-24; nothing was run locally but the docs check.
