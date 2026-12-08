# 2026-12-08 — Port rings removed

- **Who:** owner and an agent (Claude Code)
- **Goal:** the owner reported rings still drawn around ports on the cart-pole block and inside used models.

## Done

- The rings were not stale. They marked ADR 0074's exposure: the cart-pole model offers `x` and `theta` (from `slider_position` and `hinge_angle`), and `grab_spring` exposes its inputs and offers its outputs. Once nodes show only their chosen interface (ADR 0115), they read as clutter.
- `diagram_paint.rs` no longer draws them. A click on a port no longer toggles exposure (`Canvas::toggle_under` keeps only values' rings, which ADR 0115 left without rows).
- A block inside a model (opened or expanded) has **Models using this one see** in its menu: a checkbox per input and output, `name as exposed` where the names differ, each tick a `Diagram::toggle_exposed` edit (`canvas.rs`, `exposure_items`).
- A port's hover text names what it is exposed as, at any level. A refused wire across an outline names the menu.

## Decided

- [ADR 0074](../decisions/0074-model-interfaces.md) point 4 amended (owner's report): exposed ports are drawn like the others.

## Left open

- Nothing new. Next per [STATUS](../STATUS.md): Q68, then the plugin interface.

## Notes for the next session

- `render --diagram --inside PATH` shows the inside of a used model, useful for checking how exposure is drawn.
