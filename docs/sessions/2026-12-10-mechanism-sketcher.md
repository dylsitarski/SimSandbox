# 2026-12-10 — The mechanism sketcher, step 1: shapes

- **Who:** owner and an agent (Claude Code)
- **Goal:** accept [ADR 0116](../decisions/0116-mechanism-sketcher.md) and build its step 1.

## Done

- ADR 0116 accepted (owner). Q68 resolved by it; Q69 (mounting mechanisms) stays open.
- **Step 1, as the ADR's Built section lists:**
  - bodies' shapes (rod, box, disc), checked, their sizes geometry parameters only when given;
  - the scene's `rods` primitive, and the `bodies` picture drawn true to size;
  - Mass from shape (`rows::mass_from_shape`, `Edit::MassFromShape`, the bodies table, Python);
  - `render --definition BLOCK`;
  - the cart-pole's shapes, with its run the same bytes.

## Decided

- The CLI stays without editing commands: point 8's "Mass from shape in `simsandbox`" is Python's `Model.mass_from_shape`.
- A shape's mass properties are written once, not linked. The edit also drops values set beside the rows for mass, inertia and centre, so the written numbers take effect.
- Density is per area of the plane (kg/m²), as a 2D body has no depth.

## Left open

- Names on `render --definition`: they come with the sketcher (step 2).
- Each body could have a colour of its own in the picture; today all are the picture's `colour`.

## Notes for the next session

- A session records only what its views read when it loads. `render_definition` therefore loads twice: once to find the block's pictures, then with them as its only views. Changing `controls.views` after loading draws an empty scene.
- The cart's box is drawn over the pole's foot, because the hinge is at the cart's origin (`at` [0, 0]). That is the model's real geometry.
- Next: step 2, the sketcher as a view in the Definitions pane (the `Editor` capability, the sketch at the start pose, one selection).
