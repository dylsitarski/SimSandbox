# 0117 — Joint limits as hard stops, located within a step

- **Status:** Accepted (owner, 2026-12-10: limits are hard stops; the cart-pole's scene draws the mechanism's picture)
- **Date:** 2026-12-10

## Context

A slider on a real track ends somewhere; a hinge often has a stop. The owner asked (2026-12-10) for optional limits on a slider, shown in the sketcher ([ADR 0116](0116-mechanism-sketcher.md)), and chose hard stops over stiff springs or limits that are only drawn.

A hard stop is a discontinuity: the rate changes at the instant the joint reaches its limit. To be right to the method's order, that instant must be found inside the step and the step cut there. [ADR 0088](0088-activation.md) point 7 kept "events within a step" for when a model needs them, as a capability of the part that can locate its own crossing. This is the first such model. Contacts between bodies stay with Rapier ([ADR 0103](0103-rigid-body-engine.md)); a joint limit is a one-coordinate contact inside the tree, which the mechanism can handle itself.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| Clamp at the end of each step | Simple | The impact's time is off by up to a step; energy is lost or gained by step size; results depend on `dt` more than the method's order says |
| Stiff spring and damper past the limit | No kernel change; smooth | Overshoots; stiff, so explicit methods need tiny steps; a stop that is not a stop |
| **Events located within a step, by the kernel, for any block that declares guards; the mechanism's stops as guards, impulses and a held joint while pushed against a stop** | Impacts at their instant; the same capability serves later events (relays, thermostats, ADR 0088 point 7); the held stop is smooth | A kernel capability to build; a step with an event costs several re-advances |

## Decision

1. **Columns** (ADR 0105 amended): a revolute or prismatic row may have `limits: [lower, upper]` (rad or m; either may be `null`, no stop on that side) and `restitution` (0 to 1, default 0, only with limits). Each given bound is a parameter, `<joint>_lower` and `<joint>_upper` (role geometry), and `restitution` is `<joint>_restitution` (role property), present only when given. `check` refuses limits on a fixed joint, `lower ≥ upper`, a start outside the limits, and a restitution outside [0, 1] or without limits.
2. **An impact** is an impulse on the joint alone: its rate becomes −e times its rate, and every other joint answers through the mechanism's inertia (`Δq̇ = M⁻¹ eₖ λ`, the column found by one articulated-body pass with no velocity, gravity or load). The coordinate is set on the limit. An impact slower than 10⁻⁴ (m/s or rad/s) is plastic, so bounces do not go on forever.
3. **Against a stop**: while a joint is at rest on its limit and pushed into it, the right-hand side holds it there. A constraint force on that joint alone makes its acceleration 0, and the other joints feel it through the same column. It leaves as soon as it is pulled away. This is part of the dynamics, so every method integrates it smoothly.
4. **The kernel locates events** (`Events`, a new optional block capability; ADR 0088 point 7 built for blocks' own states):
   - A block gives guards, functions of its state and parameters, positive or zero where it may be. A guard that goes from ≥ 0 at a step's start to < 0 at its end is an event.
   - The kernel (for fused groups) and the block's own stepping find the first instant a guard crosses by regula falsi (Illinois) on the time, advancing again from the step's start each try. It applies the block's `jump` just past the crossing, then advances the rest of the step. Results stay deterministic.
   - At most 32 events per step per group. Past that, the remaining step is advanced and the block's `jump` puts its state back within its guards.
   - A step without a crossing costs one guard evaluation at its end, and its results are unchanged, bit for bit.
5. **Seen and edited:**
   - The sketcher draws a slider's limits as stops across its track, and a hinge's as a capped ray from its pin along the angle its body stops at. The selected joint's stops are handles (`lower`, `upper`).
   - The table shows the columns.
   - The picture's track runs between the stops when both are given.
6. **Headless:** the columns are in the schema, `describe` and `check`. `explain --definition` gives them in the sketch's joints. Python writes them in rows like any column.

## Consequences

- Mechanisms can model tracks and hinges that end, with impacts at their instant. The cart-pole's track gets limits at ±2.4 m. The LQR keeps the cart far from them, so its results stay the same bytes.
- The kernel gains its first located events. ADR 0088's activation by an event output can use the same location later.
- A step with an impact costs several advances. A model whose joint rests on a stop costs one extra articulated-body pass per evaluation.
- Documents: the [mechanisms reference](../reference/mechanisms.md), the [block contract](../architecture/block-contract.md) (`Events`), the schema, ADR 0105's row and ADR 0088's point 7.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none for a person. Limits are columns of a mechanism's table. `Events` is a block capability, not a concept a person learns.

**Order of work:**

1. The kernel's `Events` and located stepping, tested with a block of its own (a ball bouncing on a floor, against its closed form).
2. The mechanism's columns, parameters, checks, guards, impulses and held stops. Tests: a slider hitting a stop at a known instant and rebounding with `e`; a drop on a vertical track bouncing to `e²` of its height; a pendulum held on a stop; the cart-pole the same bytes with its limits.
3. The sketcher's stops and their handles, the picture's track between the stops, and the table.
4. Docs.

## Built (2026-12-10)

All four steps, as decided, with these details:

- **Held only at rest** (point 3): a joint is held only when its rate is exactly 0 (an impact leaves it so) and it is pushed into the stop. A joint still moving into its stop is not held: during the search for the crossing, the trial steps past it then keep the free motion the crossing is found on. Holding a joint that was still moving would bend that motion, and the drop test missed `e²` by 4·10⁻³.
- **The first advance of a step is `dt` itself**, not `(t + dt) − t`, which can round differently. This keeps a model whose stops are never reached the same bytes (the cart-pole's run with `limits: [-2.4, 2.4]`, compared with `cmp`). The test `stops_never_reached_change_nothing` swings a pendulum, so it would catch a rounded step.
- **A hinge's stop** in the sketch is a dashed ray from the pin, capped by a bar, not a wedge. The scene picture draws only a slider's stops; a hinge's would need the template to compute an angle's cosine.
- **Handles:** `lower` and `upper` at the end of each stop's mark. A stop may not be dragged past the start or its other stop. Dragging a body keeps its start within its stops.
- **The table:** the row's details have two fields for the stops (empty for none) and, with stops, a restitution. Clearing both stops removes the restitution in the same edit.
- **Tests:**
  - the kernel: `events` (a bouncing ball against its closed form, a step without a crossing, Zeno-like bounces ending);
  - the mechanism: `tests/limits.rs` (a slider rebounding at the instant it arrives, a drop bouncing to `e²`, slow bounces ending at rest, an arm held on its stop and lifted off, the cart stopped while its pole keeps its momentum, stops never reached, the checks, the picture's track);
  - the sketch: `tests/sketch.rs` `stops`;
  - the app: `the_bodies_table_sets_and_clears_a_joint_s_stops`.
