# 0116 — Bodies and joints as parts, joined physically and assembled into one mechanism

- **Status:** Proposed
- **Date:** 2026-12-08

## Context

[Q68](../open-questions.md), left out of [ADR 0115](0115-parameters-are-set-inputs-are-wired.md) by the owner (2026-11-29) and visited now that 0115 is built.

The owner's principle: **one node does one digestible thing**, and the details are found by looking inside a node.

A mechanism today is one `mech.planar` block ([ADR 0103](0103-rigid-body-engine.md), [ADR 0105](0105-mechanism-file-form.md)):

- Its bodies and joints are rows of a `bodies` table, one row per body together with the joint to its parent.
- Every number of a row is a parameter (`pole_mass`, `hinge_damping`).
- Its ports are named from the rows (`hinge_angle`, `slider_force`, `pole_fx`).
- The Definitions pane shows its bodies as a tree since ADR 0115 step 5, but only as a picture of the table, not as parts a person builds with.

As bodies are added, the one node grows: about ten parameters and several ports per body. This is what the owner named in the 2026-11-29 review.

**Why one solver per tree stays** (ADR 0103 point 1, a physical reason): every joint's acceleration depends on the whole tree. Joints in separate blocks would exchange constraint forces through an algebraic loop, or a step late. So bodies and joints can be parts on the diagram only if the parts are **assembled** into one solver when the model loads.

Fusion ([ADR 0023](0023-automatic-fusion.md)) does the same for equation blocks: separate blocks in the file, one system in the run, names unchanged.

**What a part-wise mechanism needs that wires cannot give:**

- **An acausal connection.** Attaching a joint to a body is not a signal from an output to an input. Neither side computes the other. The pose flows one way, the constraint force the other, and both are solved together.
  - A wire is checked for direction, one source per input, feedthrough and algebraic loops. None of these apply here.
  - Modelica's `connect` between frame connectors is the established form.
- **Assembly.** The connected parts must form a tree from a ground, and must be turned into the solver's bodies table in a fixed order, so results are bit for bit the same.

Constraints:

- **Same results.** The cart-pole as parts must give the same bytes as the cart-pole as a table. This is the gate's example, with platform hashes pinned on a frozen copy.
- **Long chains.** A 50- or 200-link chain (ADR 0105's cases) must stay writable without 400 nodes.
- **Composition.** The model language stays declarative ([ADR 0111](0111-a-declarative-modelling-language.md)), and parts must work inside models used as one node ([ADR 0110](0110-encapsulated-models.md)).
- **Headless.** Every part, connection and assembly is in the file, `describe`d, `check`ed and buildable from Python ([ADR 0039](0039-ai-agent-access.md)).

## Options considered

**Whether, and how widely** (Q68's options)

| Option | Pros | Cons |
| --- | --- | --- |
| (a) No: a mechanism stays one block, its bodies drawn inside it (the Definitions tree) | Nothing new; the table is compact | The node keeps growing with bodies; the tree is a picture, not a place to build; the owner's principle is met only by hiding |
| **(b) Yes, for mechanisms: body and joint parts, joined physically, assembled into a `mech.planar` solver** | One node, one thing; built where models are built; the solver and its verification unchanged | A new kind of connection; a second form of a mechanism beside the table |
| (c) Yes, as a general physical connection for every domain (mechanical, electrical, thermal), each with its assembler | One concept for all physical networks | Designs electrical and thermal networks before anyone models one; each needs its own solver and verification |

**What is a node**

| Option | Pros | Cons |
| --- | --- | --- |
| A body node carrying the joint to its parent (as a table row does) | Half the nodes; maps one to one onto rows | Two things in one node; a joint's ports (angle, force) sit on a body; a closed loop's extra joint has no body to live on |
| **Bodies and joints as separate nodes, and a ground node** | One thing per node; a joint's coordinate and force live on the joint, where a controller reaches them; closed loops (later) are one more joint; the usual form (Modelica, Simscape) | Twice the nodes: the cart-pole is ground, slider, cart, hinge, pole |
| A joint drawn as the connection itself (a wire with a kind and parameters) | Fewest nodes | A wire with parameters and ports is a new kind of wire; a controller cannot wire to a connection |

**How a physical connection is written**

| Option | Pros | Cons |
| --- | --- | --- |
| In `connections`, between frame ports, in either order | One list; the canvas's wiring gesture works unchanged | Every reader of `connections` (units, feedthrough, loops, bundles, `sources`) must skip frame ports; `from` and `to` mean nothing |
| **A separate list, `joins`: pairs of frame ports, unordered** | Plainly acausal; signal checks untouched; a reader that does not know `joins` misses nothing it relies on | One more list in the file and in models' definitions |

**Which form a mechanism is stored in**

| Option | Pros | Cons |
| --- | --- | --- |
| Parts only; the table converted on reading | One form | Long chains become hundreds of nodes; generated mechanisms (a chain of n links) lose their compact form |
| **Both: parts are the form a person builds with; the table stays for long or generated chains; one edit converts either way** | Each form where it is best; the table's tests and Python form unchanged | Two forms of one thing, kept equivalent by a test |
| Table only, parts as an editable view of it | One stored form | The diagram's parts are not in the file; edits on the diagram rewrite a table the person never sees |

## Decision (proposed)

Option (b): bodies and joints as separate parts, `joins` as a separate list, and both forms kept. The physical connection is named so that option (c) later adds domains, not concepts.

1. **Part types** in `simsandbox-mech`, registered as block types:
   - `mech.ground`: a fixed frame. Parameters: `at` (m), `turn` (rad). One frame port, `frame`.
   - `mech.body`: a rigid body. Parameters: `mass`, `centre`, `inertia`, as ADR 0105's columns.
     - Outputs: `x`, `y`, `angle`, `vx`, `vy`, `omega`.
     - Inputs with defaults 0 (ADR 0115 point 3): `fx`, `fy`, `torque`.
     - One frame port, `frame`, at its joint (ADR 0105: a body's origin is at its joint).
   - `mech.revolute`, `mech.prismatic`, `mech.weld`: joints. Parameters: `at`, `turn`, `damping`, `stiffness`, `rest`, `start`, as ADR 0105's columns.
     - Outputs: the coordinate and rate (`angle`, `rate` or `position`, `speed`).
     - Input with default 0: `torque` or `force`.
     - Two frame ports: `a` (the parent side) and `b` (the child side).
     - A weld has neither coordinate nor force.
   - Part names follow the parts (`hinge.angle`, `pole.x`), not the table's `hinge_angle`, so that a node reads as one thing.
   - A part is not a block on its own. Built alone, it is refused, saying that it is assembled into a mechanism.

2. **Physical connections: `joins`.**
   - Each join is an unordered pair of frame ports: `"joins": [["ground.frame", "slider.a"], ["slider.b", "cart.frame"], …]`.
   - A frame port is a port of **kind** `frame2d`. That is a new port kind beside input and output, with no unit, carrying a pose one way and a force the other.
   - A frame port joins only frame ports. A wire to or from one is refused, and so is a join between signal ports.
   - One frame port may be joined to several others. A body's `frame` can carry several joints, which is how a tree branches.
   - Models defined in the file may hold `joins` too. Exposing a frame port across a model's boundary is point 7.

3. **Assembly** (in the loader, as fusion is):
   - The parts joined together form one **assembly**. It must be a tree from exactly one ground:
     - each joint has its `a` on the ground or a body, and its `b` on a body;
     - each body is reached by exactly one joint.
   - `check` refuses anything else, naming the part and the fix. Refused:
     - a closed loop, citing ADR 0103 point 5;
     - a body with no path to a ground;
     - a joint with a side left free;
     - two grounds in one tree.
   - The assembly becomes one `mech.planar` solver, with its rows in **tree order**: depth first from the ground, children in the order the file lists the joints. Results are therefore fixed by the file.
   - Parameters and ports keep the parts' names (`pole.mass`, `hinge.angle`) through a map, as a fused group keeps its members'. Sliders, studies, wires, views and probes see the parts.
   - An assembly fuses with typed equations as `mech.planar` does now.
   - `check` lists assemblies as it lists fused groups: `assemblies: [{"parts": [...], "bodies": n, "method": …}]`. The app shows "ground, slider, cart, hinge, pole: one mechanism, RK4".

4. **Both forms, converted either way.**
   - The `mech.planar` table stays for long or generated chains.
   - **Show as parts** and **Collapse into a table** are one edit each, in the app, the CLI and Python. Names map row to parts and back (`hinge_angle` and `hinge.angle`), and wires and references are renamed.
   - A test runs every mechanism example in both forms and requires the same bytes.

5. **On the diagram.**
   - Frame ports are drawn as small squares on a node's top and bottom edges, apart from the signal ports on its sides.
   - Joins are drawn as solid, undirected lines in their own colour. They are dragged between frame ports as wires are; a join is never offered between signal ports.
   - Arrange places an assembly as its tree: the ground on top, children below their joint.
   - Connecting by intent lists frame ports only against frame ports.
   - The Definitions pane's tree (ADR 0115 step 5) remains for the table form. For parts, the diagram is the tree.

6. **The cart-pole example.**
   - Its mechanism becomes a model defined in the file, `cartpole`, holding ground, slider, cart, hinge and pole. It is used as one node, which shows the joints' coordinates and forces it exposes.
   - Opening or expanding the node shows the parts. One node does one thing at each level.
   - Results bit for bit as now. The frozen copy for the platform hashes stays as it is.

7. **Later, not in this order of work:**
   - Frame ports exposed across a model's boundary, so a pendulum model can be hung on a cart defined elsewhere. This needs assembly after the merge, through exposed frame ports.
   - Closed loops (ADR 0103 point 5).
   - Other domains (option (c)): an electrical network's pins, a thermal network's nodes. Each is a port kind with its own assembler and verification. The concept "physical connection" is already the one this ADR adds.

8. **Headless** ([ADR 0039](0039-ai-agent-access.md)):
   - `describe` lists the part types and their frame ports.
   - `check` lists assemblies and refuses bad trees with the fix.
   - `schema` covers `joins`.
   - Python gains `Model.join(a, b)`, `Model.as_parts(block)` and `Model.as_table(parts)`. `add_block` makes parts.

**Decisions for the owner:**

- A. Option (b), parts for mechanisms only, as above; or (a), or (c) now.
- B. Joints as their own nodes, as above; or joints carried by bodies.
- C. `joins` as a separate list, as above; or inside `connections`.
- D. Both forms, the table kept, as above; or parts only.

## Consequences

- The diagram becomes the place a mechanism is built, part by part, in line with ADR 0115.
- The solver, its verification tests and its labels do not change. Assembly is checked by the both-forms test.
- **Costs:**
  - A port kind, a list in the file, an assembler with its refusals, the drawing of joins, and two conversion edits.
  - Every tool that walks a model's graph (Arrange, bundles, the card, `explain`) must know joins.
- **Harder:** a mechanism now has two forms. The conversion edits and the both-forms test keep them one in meaning.
- **Documents to update when built:**
  - the [mechanisms reference](../reference/mechanisms.md);
  - the [block contract](../architecture/block-contract.md) (the frame port kind);
  - the model file schema, the [headless guide](../guides/headless.md), the [interaction design](../design/interaction.md);
  - ADR 0105 (amended: parts beside the table);
  - [changing the file format](../guides/changing-the-file-format.md) (`joins` is optional, so older files are unchanged).

**Order of work:**

1. The part types, `joins` in the file and schema, frame ports, assembly with its refusals and name map, and `check`/`describe`. Tested by the cart-pole and the double pendulum as parts against their tables, bit for bit, and by each refusal.
2. Conversion either way (edit, CLI, Python), and the both-forms test over every mechanism example.
3. The diagram: frame ports, joins drawn and dragged, Arrange by tree, connecting by intent. The cart-pole's mechanism as a model of parts (point 6).
4. Docs.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)):

- **Added: Physical connection.** A join between frame ports, unordered and acausal. Joined parts are assembled into one solver.
  - A Connection cannot express it, because a connection has a direction, one source per input and a unit. A join has none of these.
  - A fused group is not a new concept, being only how connected blocks are solved, and an assembly is the same idea for joins. So "assembly" is named in Physical connection's entry, not added as its own concept.
- **Removed:** none.
