# 2026-12-10 — Joint limits as hard stops; the cart-pole's scene from its mechanism

- **Who:** owner and an agent (Claude Code)
- **Goal:** answer why tilting the slider in the sketcher did not tilt the cart-pole's scene; give sliders optional limits, shown in the editor.

## Done

- **The scene:** the cart-pole's scene drew a hand-made template (`cartpole`) that put the cart at the slider's position along a level line. It now draws the mechanism's own picture, `cartpole/bodies`, which composes the joints' frames and so follows a turned track. A mechanism's picture draws each slider's track.
- **[ADR 0117](../decisions/0117-joint-limits-and-located-events.md) accepted and built, all four steps:**
  - the kernel's `Events` and `advance_located`;
  - the mechanism's `limits` and `restitution`, impulses, and the held stop;
  - the sketch's stops and their handles, the picture's track between the stops, the table's fields;
  - the cart-pole's ±2.4 m stops;
  - docs.
- **Fixed on the way:** the scene commit (c7a626c) was pushed with three tests broken, because the full workspace was not run after it:
  - `the_picture_draws_each_shape_true_to_size`: the track layer is a `boxes` draw, so its assertion now leaves the track out;
  - `a_template_layer_is_replaced_by_one_its_bindings_feed`: the hand-made rig layer it replaced is gone from the scene, so the test now writes it inline;
  - `a_mechanism_s_rows_change_and_its_names_follow`: the scene's layers moved up by one.
- `a_mechanism_s_definition_is_drawn_true_to_size_at_the_start` renders at 1200 points, because the stops widen the sketch.

## Decided

- Limits are hard stops (owner, over stiff springs or drawn-only limits), and the cart-pole's scene draws the mechanism's picture (owner): ADR 0117.

## Left open

- A hinge's stops are drawn in the sketch only: the scene picture's template cannot compute the ray's direction (no trigonometry in bindings).
- Events as outputs that cut other parts' steps (ADR 0088 point 7, as amended).

## Notes for the next session

- **Holding a stop applies only at rest** (rate exactly 0). The first try held any joint on or past a stop that was moving into it. That bent the trial steps the crossing is searched on, and a drop missed `e²` by 4·10⁻³.
- **`advance_located` steps by `dt` itself before any event.** `(t + dt) − t` rounds, and the cart-pole's run with stops differed from the one without by 10⁻¹⁴ until this was fixed. The never-reached test swings a pendulum so that it would catch this; a constant-speed slider did not.
- A slider's limit is where its body's origin stops, not its shape's edge.
- Next: ADR 0116 step 4, building by drawing.
