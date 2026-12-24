# 2026-12-10 — The mechanism sketcher, steps 1–5: shapes, the sketch, handles, drawing, ports, Try and Repeat

- **Who:** owner and an agent (Claude Code)
- **Goal:** accept [ADR 0116](../decisions/0116-mechanism-sketcher.md) and build its steps 1 to 5; outline the drawn shapes.

## Done

- ADR 0116 accepted (owner). Q68 resolved by it; Q69 (mounting mechanisms) stays open.
- **Step 1, as the ADR's Built section lists:**
  - bodies' shapes (rod, box, disc), checked, their sizes geometry parameters only when given;
  - the scene's `rods` primitive, and the `bodies` picture drawn true to size;
  - Mass from shape (`rows::mass_from_shape`, `Edit::MassFromShape`, the bodies table, Python);
  - `render --definition BLOCK`;
  - the cart-pole's shapes, with its run the same bytes.
- Outlines on boxes, rods and discs in scenes (owner's request); the `bodies` picture outlines in black.
- **Step 2, as the ADR's Built section lists:**
  - the editor named on the type's `TypeInfo`;
  - `simsandbox-mech`'s `sketch` (start-pose geometry, presses) and `simsandbox-session`'s `sketch_paint`;
  - the Definitions pane draws the sketch in place of the live picture, one selection with the tree and table;
  - `explain --definition` gives `sketch` and `editor`; `render --definition` draws the sketch with names.
- **Step 3, as the ADR's Built section lists:** handles (`pin`, `track`, `end`, `corner`, `rim`, the body), `Edit::SketchDrag`, the app's drag with a preview and Ctrl snapping.
- **Step 4, as the ADR's Built section lists** (after the joint limits, [session note](2026-12-10-joint-limits.md)):
  - `simsandbox-mech`'s `drawing` (draw, reattach, remove);
  - `Edit::SketchDraw` and `Edit::RemoveBody`;
  - the app's tools, preview and Remove;
  - `Sketch::empty`;
  - `--view definitions`.
- **Step 5, as the ADR's Built section lists:**
  - ports from the sketch (`drawing::ports_of`, the pane's list with On the node, tags);
  - Try (`trial`, `Sketch::moved`, the app's playback);
  - Repeat (`drawing::repeat`, `Edit::RepeatBody`, Python's `Model.repeat_body`).

## Decided

- The CLI stays without editing commands: point 8's "Mass from shape in `simsandbox`" is Python's `Model.mass_from_shape`.
- A shape's mass properties are written once, not linked. The edit also drops values set beside the rows for mass, inertia and centre, so the written numbers take effect.
- Density is per area of the plane (kg/m²), as a 2D body has no depth.
- Drawing (step 4), decided by the agent and recorded in ADR 0116's Built section, for the owner to review:
  - a box or disc is drawn from its centre, which is its joint;
  - a drawn body weighs 1 kg;
  - a drawn track becomes stops at its ends;
  - a pin dropped on its own descendant only moves;
  - reattaching to the ground is done in the table.
- Step 5, decided by the agent and recorded in ADR 0116's Built section, for the owner to review:
  - a rod's copy joins at the previous one's end; other shapes' copies at the original's `at`;
  - Try runs the block directly with its own method, not a scratch session;
  - the pose rows are one checkbox.

## Left open

- A body selected in the sketch is not marked in scenes (scenes outline the selected block, not a body).
- Each body could have a colour of its own in the picture; today all are the picture's `colour`.

## Notes for the next session

- A session records only what its views read when it loads. `render_definition` therefore loads twice: once to find the block's pictures, then with them as its only views. Changing `controls.views` after loading draws an empty scene.
- The cart's box is drawn over the pole's foot, because the hinge is at the cart's origin (`at` [0, 0]). That is the model's real geometry.
- The editor is a name on `TypeInfo`, not a block capability: a draft that does not build still opens in it. A session keeps no registry, so `definition()` writes the name by kind; a test holds it equal to `describe`'s.
- The hatched ground marks a joint fixed to the world, not a floor: it is drawn just beside a slider's track, through the cart (owner's choice, after a try that drew it below the cart).
- Handles show and grab only on the selected body; a press elsewhere selects and drags that body.
- `Edit::SketchDrag` remakes the sketch from the file's numbers, the app's preview from the values now; they differ only when a value is set by a formula or a model's declared parameter.
- A drawing's preview is the real result: the app applies the same `Sketch::draw` to a copy of the rows and draws the sketch of them, so what is shown while dragging is what the edit writes.
- A drawn track has stops at its ends (ADR 0117); a slide drawn without a track has none.
- Try's numbers are in `simsandbox-session/src/definition.rs` (`TRY_SECONDS`, `TRY_DT`, `TRY_KEEP`); Try runs once on the press, so a large mechanism blocks the frame while it runs (not measured).
- `interface::port_states` and `show_edit` are shared by the Inspector's On the node menu and the sketch's port list.
- 2026-12-11: the owner asked that a double-click open Definitions and that Definitions become where a block is edited, and asked whether it should replace the Inspector: drafted as [ADR 0118](../decisions/0118-definitions-is-the-block-editor.md) and accepted the same day. The owner rejected a tree grouping bodies with joints (bodies may share joints; closed loops must fit), so the mechanism's compact display is [Q70](../open-questions.md). The owner also moved Definitions to a tab beside Controls in the left dock, because under Controls it would be squashed.
- Next: step 6, the docs (a guide to building a mechanism by sketching), or ADR 0118's steps 1–3 and 5–6 (step 4 waits for Q70).
