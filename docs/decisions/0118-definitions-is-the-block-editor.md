# 0118 — Definitions is where a block is edited; the Inspector retires

- **Status:** Proposed. Points 1–3 are the owner's direction (2026-12-11). Points 4–6, which retire the Inspector, are the agent's recommendation and wait for the owner.
- **Date:** 2026-12-11

## Context

A block is edited in several places today:

- the Definitions pane: the mechanism's sketch, tree, table and ports, the equation sheet and the study's design ([ADR 0116](0116-mechanism-sketcher.md), [ADR 0115](0115-parameters-are-set-inputs-are-wired.md));
- the Inspector: the selected block's intent, key parameters, interface menus and bodies table, then every block's parameters in groups, the model's own parameters, uses tables, a selected scene's layers and drafts ([ADR 0108](0108-interface-synchronized-projections.md));
- windows opened by a double-click on the diagram: the equation editor for typed equations, Data… for a filter, and a probe's or the recorder's settings. A used model or a study is entered instead.

The owner (2026-12-11) asked for these changes:

- a double-click on a node opens the Definitions editor;
- Definitions becomes the main way to edit within a block type, so the equation editor and the other editors move there;
- the mechanism editor unifies what the picture does not show into one tree;
- the owner asked whether Definitions should replace the Inspector. The Inspector shows every block at once, which is unfocused clutter. But it also holds model-level things, such as pinning controls, that need a home.

What the Inspector holds, by scope:

| Scope | What | Home proposed |
| --- | --- | --- |
| The selected block | intent ("what it does", Plot, Draw, Wire into it…), key parameters, the rest by role, On the node, Make an input or parameter, the bodies table | Definitions of that block (point 2) |
| Every block | each block's parameters in a group | Definitions of each block; reached by search (point 5) |
| The model | its own parameters, declaring one, the outputs it offers (ADR 0073), uses tables (a subsystem × n) | Definitions of the model itself (point 4) |
| A view | a selected scene's layers and bindings | Definitions of the view (point 4) |
| Drafts | blocks added on the diagram that wait for the model to load | Definitions of the draft; it already opens a block that does not build |
| Search | a search over every parameter | a search field that jumps to the parameter's definition (point 5) |
| Pinning | the pin button that puts a value in Controls | on every value row wherever it is shown (point 5) |

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| A. Definitions edits blocks; the Inspector stays for the model and search | smallest change | two panels show the same block's parameters; the clutter stays |
| B. Definitions edits whatever is selected, the model included; the Inspector retires | one place to edit one thing; nothing shown that was not chosen; the model is edited like a block, as a used model is already a part (ADR 0110) | everything in the Inspector must move first; no view of every parameter at once except search and the Overview |
| C. Keep both as now | no work | the owner's complaint stands |

Recommended: **B**, in steps, removing the Inspector only when nothing is left in it.

## Decision

1. **A double-click on a node opens its definition** (owner): it selects the node and brings Definitions to the front. This covers a block of any type, a filter, a probe, the recorder and a view. A used model still opens at its own level, because its definition is its diagram (ADR 0110). Its interface shows in Definitions when it is selected. A study opens its design in Definitions, no longer the model it studies; a button there enters that model.
2. **Definitions is where a block is edited** (owner). For the selected block it shows, top to bottom:
   - its intent, now in the Inspector: what it does, Plot, Draw and Wire into it…;
   - its type's editor: the sketcher, the equation sheet or the study design;
   - its parameters and inputs with values, key ones first, then by role, as `inspector/intent.rs` orders them;
   - its interface: On the node, Make an input or parameter.

   The equation editor window retires: the equations are edited as text in place in the sheet, with the syntax help and errors at their line. Data…, probe and recorder settings move to their nodes' definitions in later steps. The editor registry (`Editor` on `TypeInfo`, ADR 0116 point 1) names which one opens, so a plugin's type can bring its own.
3. **A mechanism's editor is the sketch and one tree** (owner). This is the agent's reading of "a pipeline tree", to confirm. Today the tree graph, the bodies table and the selected body's ports are three things. They become one tree from the ground. Each node is a body and the joint it hangs by, named and typed on one line. It opens to:
   - the joint: kind, `at`, `turn`, `start`, rate, stops, damping and stiffness;
   - the body: shape and sizes, mass, centre, inertia and Mass from shape;
   - the ports, each with On the node.

   The sketch and the tree share one selection. Drag in the tree to reparent, as a pin dropped on a body does in the sketch. Rows stay in tree order (ADR 0116 step 4). The flat table goes from Definitions; it stays in the file and headless.
4. **With nothing selected, Definitions shows the model itself** (recommended). It lists the model's own parameters and the form to declare one. It also lists the outputs the model offers to models that use it, and its uses tables. A selected view shows its layers and bindings, now the Inspector's scene section. A draft shows what it waits for.
5. **What the Inspector alone does moves out** (recommended):
   - **Pinning:** every value row has a pin, wherever it is drawn: Definitions and the Overview. Controls stays as the run's panel of pinned values. It is the dashboard, not an editor.
   - **Search:** a field in the top bar finds any parameter, input or block by name. Choosing one selects its block, opens its definition and scrolls to the row.
   - **Seeing every parameter at once:** the Overview's card already lists the parts' parameters by role, and stays the place for that.
6. **The Inspector is removed when it is empty** (recommended). Until then it shrinks step by step: each part removed once its home is built. The default layout puts Definitions beside the Diagram, docked side by side, where the Inspector was. A double-click then edits without hiding the diagram. Definitions can still be popped out or made a tab.

Headless is unchanged: `explain --definition BLOCK` already gives a block's definition. With no block given, it gives the model's own (point 4). This follows [ADR 0039](0039-ai-agent-access.md).

## Consequences

- One block is edited in one place. The diagram is for structure and Definitions for contents.
- The equation editor, Data…, the probe editor and the recorder editor stop being separate windows; their code moves into Definitions' sections.
- The mechanism's three lists become one tree, and its table leaves the app.
- Tests that drive the Inspector move to Definitions as each part moves.
- The interface report's "Inspector by intent" ([ADR 0108](0108-interface-synchronized-projections.md)) is kept as the order of Definitions' rows, not as a panel. ADR 0108 is amended, not superseded: its projections stay.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): removes the Inspector as a panel. Nothing is added: Definitions exists, and the model shown there is the model itself.

**Order of work:**

1. Double-click opens Definitions (point 1) for blocks, studies and used models' interfaces; the default layout docks it beside the Diagram.
2. Definitions shows the block's intent, parameters and interface (point 2); the Inspector's selected section goes.
3. Equations edited in place; the equation editor window goes.
4. The mechanism's one tree (point 3); its table, tree graph and ports list go from Definitions.
5. The model's own definition and a view's (point 4); pins on every value row and the search field (point 5).
6. Filters, probes and the recorder in Definitions; the Inspector removed (point 6).
