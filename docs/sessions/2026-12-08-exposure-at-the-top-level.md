# 2026-12-08 — Exposure at the top level

- **Who:** owner and an agent (Claude Code)
- **Goal:** the owner reported rings around the cart-pole block's ports that could not be removed.

## Done

- The rings marked ADR 0074's exposure. The cart-pole model offers `x` and `theta`, from `slider_position` and `hinge_angle`. A click toggled exposure only inside a model (opened or expanded), so at the top level the rings could be seen but not changed.
- First the rings and the click toggle were removed (commit "Diagram: drop port rings…"). The owner then clarified that they are wanted, and that commit was reverted.
- `Diagram::exposable` now holds for any block that is not a study, at any level. A click on a top-level block's port exposes it or hides it, through the same edits as inside (`ExposeInput`, `DeclareOutput`, `HideOutput`, …), which apply to the open file. Uses stay unexposable: their ports are their model's interface. Tested in `ports_and_parameters_are_exposed_and_hidden_inside_a_model`.

- Q68 started: [ADR 0116](../decisions/0116-mechanism-sketcher.md) drafted (proposed). A first draft made bodies, joints and a ground into diagram nodes joined by acausal `joins` and assembled into one solver. Asked whether it would be cluttered, the honest answer was yes (five nodes and four joins for the cart-pole's two bodies; geometry hidden in numbers; two kinds of line). The owner asked for it to be rewritten as a mechanism sketcher: the mechanism stays one node, its block's own editor draws it true to size and builds it by drawing; bodies gain an optional `shape`; an `Editor` capability names a type's editor. Q69 (mounting mechanisms on each other) raised.

## Decided

- [ADR 0074](../decisions/0074-model-interfaces.md) point 4 amended (owner): exposure is edited at the top level too, so the model being built can be used elsewhere.

## Left open

- ADR 0116 awaits the owner's acceptance; [Q69](../open-questions.md) is open.
- Whether a use's ports at the top level should also be exposable (exposing a used model's output onward) is not decided. Next per [STATUS](../STATUS.md): Q68, then the plugin interface.

## Notes for the next session

- `render --diagram --inside PATH` shows the inside of a used model, useful for checking how exposure is drawn.
