# 0115 — Parameters are set, inputs are wired; a node shows its interface

- **Status:** Accepted (owner, 2026-11-29); built; Q68 answered no by [0116](0116-mechanism-sketcher.md); the mechanism's tree removed from the app by [0119](0119-mechanism-editor-shows-the-selection.md)
- **Date:** 2026-11-29
- **Answers:** [Q67](../open-questions.md) (owner, 2026-11-29), in part: what this ADR covers.
- **Supersedes:**
  - [ADR 0075](0075-parameters-are-inputs-with-defaults.md) points 1, 2 and 5 (every parameter may be wired; value rows with ports);
  - [ADR 0106](0106-mechanism-forces-are-parameters.md) (the mechanism's forces are parameters);
  - [ADR 0053](0053-docked-panes-inspector-and-node-values.md)'s values on nodes and [ADR 0055](0055-open-nodes-subsystem-values-deferred-windows.md)'s `controls.open`;
  - the `drive` role of [ADR 0109](0109-parameter-roles-key-parameters-port-groups.md).
- **Amends:** [ADR 0105](0105-mechanism-file-form.md) point 4 (which ports a mechanism has on its node).
- **Block contract:** `PortSpec` gains an optional default ([block contract](../architecture/block-contract.md)); the `Block` trait is unchanged.

## Context

The owner wants the diagram to be the main place a person builds a model (2026-11-29), and found three problems with it:

- **Too many values on a node.** The cart-pole's mechanism alone shows 33 values and 11 outputs.
- **Nodes that do several things.** The cart-pole's controller holds both the balancing law and the grab spring. A mechanism grows a row of values and ports with every body.
- **Parameters crowd nodes because they can be wired.** [ADR 0075](0075-parameters-are-inputs-with-defaults.md) made every parameter an input with a default, so every value needs a row with a port, in case it is driven. [ADR 0106](0106-mechanism-forces-are-parameters.md) then made the mechanism's forces parameters.

The owner's principle: **one node does one digestible thing**. Detail is found by looking inside a node: in a deeper level of the diagram (ADR 0110), or in its block's own editor (the Definitions pane, ADR 0108).

The root of all three is that a node's face shows everything the block contains. Folding unwired ports by zoom (the Structure lens, step 3) hides the crowding but does not remove it.

In the examples today, only the cart-pole drives parameters: its three force wires into the mechanism.

## Options considered

**What a wire may feed**

| Option | Pros | Cons |
| --- | --- | --- |
| A. As now: every parameter may be wired (ADR 0075) | Anything can be driven without planning | Every value needs a row and a port; nodes crowd; what is meant to be driven is not said |
| **B. Parameters are set, not wired; inputs are wired and may have a default** | A node shows only what is meant to be fed; a block says which values it expects to be driven | Driving a value nobody expected needs one step ("Make it an input"); an older file's driven parameters convert |
| C. Every parameter wireable, but hidden until wired | Nothing to convert | Hidden targets cannot be wired by dragging; the model still does not say what it expects |

**What a node shows**

| Option | Pros | Cons |
| --- | --- | --- |
| **A. The ports the model chooses for each block; a block type suggests them; wired ports always shown** | The node is the block's interface in this model; a mechanism with ten bodies can show two ports | One more field per block |
| B. Every port, with groups collapsed | Nothing to choose | Still grows with every body; a collapsed group must be opened to wire |

## Decision

**B, then A.**

1. **A parameter is set; it is not wired.** A person, a slider, a pin, a study, a run's schedule or a formula of declared parameters sets it. A connection may not end on a parameter. `check` refuses one, saying "make it an input" and how.
2. **An input is what a wire feeds, and it may have a default.**
   - A block type may give a scalar input a default (`PortSpec::default`).
   - Unwired, an input with a default reads its value. That value is written in the block's `params` under the input's name, as a parameter's is (ADR 0075 point 2's one namespace stays). It is set the way parameters are (slider, pin, schedule, study).
   - Wired, the wire replaces the value; lifting the wire gives the value back.
   - An unwired input without a default stays an error, as now.
   - What ADR 0075 decided about reading driven values (point 3: every evaluation, at the start for a starting value, at the study's run for a study) and about feedthrough (point 4) now applies to inputs with defaults.
3. **Built-in types offer inputs with defaults for what is expected, but not required, to be driven** (owner). The mechanism's joint forces and torques and its bodies' `fx`, `fy` and `torque` become inputs with default 0, under ADR 0105's names, so the cart-pole's wires stay as written. Each built-in type is reviewed for others.
4. **"Make it an input" is for values less expected to be driven** (owner).
   - **In typed equations** it rewrites the line: `param k [N/m] = 2` becomes `input k [N/m] = 2`. `input NAME [unit] = number` is the form of an input with a default.
   - **For other block types** it lists the parameter in the block's `inputs` field. The block then has an input of that name, with the parameter's value as its default. ADR 0075's machinery for driving a parameter is how this is done, so no block type needs changing.
   - **"Make it a parameter"** reverses either, when nothing is wired to it.
5. **A node shows the ports the model chooses** (owner).
   - A block's `show` field lists the inputs and outputs on its node.
   - Absent, the node shows what its type suggests (`PortSpec::shown`, true unless the type says otherwise).
   - A wired port is always shown: connecting adds it to `show`.
   - **The mechanism suggests its joints' coordinates and rates**: no force inputs, and no body rows. The model adds what it uses. Its pictures read the body rows whether they are shown or not.
   - An output that is not shown is still read by views, probes and filters by name: observing stays open (ADR 0110 point 4). A wire needs it shown.
6. **Values leave the node.**
   - A node shows no parameter rows: no value rows, ports on values or expander.
   - Values are in the Inspector, the Controls and the Definitions pane.
   - `controls.open` is read and ignored.
7. **One node, one thing** (the owner's principle), as guidance in the [interaction design](../design/interaction.md) and the examples:
   - The cart-pole's controller becomes two nodes: its balancing law, and a **grab spring**, a model defined in the file and used, so it can be used again (pointer and a body's position in, force out).
   - A mechanism's detail is its inside: the Definitions pane shows its picture and bodies today. Its bodies and joints as a small graph is a later step.
8. **Older files convert as they are read** ([changing the file format](../guides/changing-the-file-format.md)):
   - A connection into a built-in parameter that is now an input stays as written. This covers the cart-pole.
   - A connection into another parameter: in typed equations, the `param` line becomes an `input` line with its value as default; in another type, the parameter is listed in the block's `inputs`.
   - Into a declared parameter of a model defined in the file: that model gains an input of the same name, with the parameter's value as its default.
   - Into one of a separate model file: reported with the fix, and left as written (as ADR 0110 does).
   - A conversion note names this ADR.
9. **Roles.** The `drive` role retires: its parameters become inputs with defaults (point 3). The other roles stay.
10. **Discoverable** ([ADR 0039](0039-ai-agent-access.md)):
    - `describe` lists each input's default and whether its type shows it.
    - `check` lists what is shown, and refuses a wire into a parameter with the fix.
    - The card lists a block's inputs with defaults apart from those wired.
    - Python gains `Model.make_input(key)`, `Model.make_parameter(key)` and `Model.show(block, ports)`.
    - Agents follow the same rules.

**Not in this ADR** (owner, 2026-11-29): bodies and joints as nodes of the diagram joined by physical, acausal connections, assembled into one solver per tree. This is to be visited afterwards in its own ADR ([Q68](../open-questions.md)).

**Settled by the owner (2026-11-29):** accepted with the field names `inputs` (parameters made inputs) and `show` (ports on the node).

**Settled in step 3 (2026-11-29):** a node keeps no summary of its values; key values stay in the Inspector, the Controls and the Overview, so the node is its interface alone.

**Order of work:**

1. Kernel and file:
   - `PortSpec::default` and `PortSpec::shown`;
   - an unwired input with a default reads its value from `params`;
   - wires into parameters refused, with the fix;
   - a block's `inputs` (parameters made inputs) and `show`;
   - typed equations' `input NAME [unit] = number`;
   - the conversion, `describe`, `check` and Python.
2. The mechanism's forces as inputs with default 0, and what it suggests showing. The `drive` role retired; built-in types reviewed.
3. The diagram:
   - nodes show their chosen ports, with no value rows;
   - **Make it an input**, **Make it a parameter** and **Show on the node** in the Inspector and Definitions;
   - connecting by intent (`wiring.rs`) offers inputs only;
   - the Structure lens's folding is reviewed against shown ports.
4. The cart-pole example as three parts: the mechanism, its balancing law, and a grab spring used from a model defined in the file.
5. A mechanism's bodies and joints as a graph in the Definitions pane.

## Consequences

- **A node says what the block is for in this model:** what it expects to be fed and what the model reads from it.
- **Driving a value nobody expected takes one step,** "Make it an input". This is the cost of saying what is expected.
- **Smaller nodes make more of them affordable,** so models split into parts that each do one thing. Used models (ADR 0110) make a split part reusable.
- **Several things change or go:**
  - connecting by intent loses its parameter targets;
  - the Structure lens's value rows go;
  - folding to wired ports matters less once each block shows only its chosen ports.
- **Documents to update when built:**
  - the [block contract](../architecture/block-contract.md);
  - the [mechanism reference](../reference/mechanisms.md);
  - the [typed equations reference](../reference/typed-equations.md);
  - the [headless guide](../guides/headless.md);
  - the [interaction design](../design/interaction.md);
  - the model file schema.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)):
- **Removed:** the driven parameter. A value is either set (a parameter) or fed (an input).
- **Added:** an input's default. Without it, every force a mechanism can take would need a wire, or would have to be a parameter, which is what crowded the nodes.
- **Added:** the ports a block shows, which a model chooses. A block type's full list of ports is not the interface the model uses. The existing interface concept (ADR 0074, 0110) is a model's, not a block's.

## Built so far

- **Step 1 (2026-11-29), kernel, file, typed equations, headless:**
  - **An input with a default is built as a parameter its type marks as an input,** `ParamSpec::input` (`as_input`), not as a `PortSpec` default. It behaves as point 2 says: set like a parameter while unwired, replaced by its wire while wired. ADR 0075's driving does this, so no block type changes how it reads values.
  - **Typed equations:** `input NAME [unit] = number [as ROLE]` declares one (`Names::input` reads it as a parameter marked as an input). A list with a default (`input F, G = 2`) or an array is refused at its line.
  - **The mechanism's forces and loads are inputs with default 0,** done in this step rather than step 2, so the cart-pole's wires stay as written.
  - **Blocks' `inputs` and `show`** are fields of a block entry, checked at `blocks[i].inputs[k]` and `blocks[i].show[k]` against the block's parameters and ports; in the schema.
  - **A wire into a parameter** that is not an input is refused by the loader (`add_connection`), with the fix. As ADR 0110's refusal, it is reached only where no conversion applies: every load converts first (`simsandbox_file::inputs::wired_parameters`, called by the loader and by `encapsulate`), and `check` lists each conversion.
    - In typed equations the `param` line becomes `input`, keeping its value.
    - In another type the parameter is listed in `inputs`.
    - A study's parameters (its model's declared ones) are listed in its `inputs`.
    - **A used model's declared parameter** (`shaken/F`): each block value inside that the parameter sets becomes an input. The declared parameter then acts as the model's input with a default, set per use. This is point 8's "the model gains an input" without a new kind of model input. ADR 0074's model inputs still have no default.
  - **Examples:** the forced spring's mass writes `input F [N] = 1` (its title now says so). The cart-pole is unchanged.
  - **Headless:**
    - `check` gives each parameter's `input`; `describe TYPE` gives each parameter's `input`.
    - The diagram's values carry `input`, and connecting by intent (`wiring.rs`, the Inspector's menu) offers only inputs.
    - Python: `Model.make_input`, `Model.make_parameter` (refused while wired), `Model.show`.
  - Tests (`simsandbox-session/tests/inputs_with_defaults.rs`, Python):
    - the default unwired, the wire's value wired, the value set;
    - each conversion (typed line, built-in type's `inputs`, a study, a used model's declared parameter in the forced spring);
    - a force needing none;
    - `inputs` and `show` checked by name;
    - a list with a default refused;
    - the mechanism's forces as inputs.
  - Not yet:
    - nodes showing their chosen ports, and value rows going (step 3);
    - the `drive` role retired, and `check` listing what each node shows: done in step 2.
- **Step 2 (2026-11-29), built-in types and the `drive` role:**
  - **Suggestions:** `PortSpec::shown` and `ParamSpec::shown` (`hidden()`). The mechanism suggests its joints' coordinates and rates. Its forces and loads, its energy and its body rows are hidden until the model shows or wires them.
  - **`Session::shown_ports`** resolves what a node shows: the block's `show`, else its type's suggestion (and parameters the model made inputs), then every wired port; `check` lists it under `shown`. The cart-pole's mechanism shows 7 ports (four joint outputs, three wired forces), where it had 33 values and 11 outputs.
  - **Built-in types reviewed:**
    - the heat rod's end temperatures `left` and `right` are inputs with defaults, hidden;
    - the pendulum, Lorenz, coupled oscillators, orbits, grass and grazers have only properties and starting values, and already have the inputs they need;
    - input blocks' values are set from outside, not wired, and are now `property`.
  - **The `drive` role is retired:** `ParamRole::Drive` goes. In typed equations `param F … as drive` is converted on reading to `input F … = value` (with ` = 1` where no value was written).
  - **The Inspector, the Overview and the card** group inputs with defaults first ("inputs with defaults", the card's `input` group), then the roles. Inputs at 0 that nothing feeds are counted, not listed, as drive parameters were.
  - Tests: the `as drive` conversion; what the cart-pole's node shows, by suggestion, by `show` and by wire; the heat rod's ends; the card's group; the Inspector's groups.
- **Step 3 (2026-11-29), the diagram:**
  - **A node's ports** (`simsandbox-session/src/diagram.rs`). Its inputs with defaults (its type's, typed `input … = …` lines, those the model made) are input ports after its own, not values. `Node::shown` holds what the model shows: the block's `show`, else its type's suggestion and its made inputs, and every wired port (`show_wired`, also for what the data layer reads). The painter and the canvas draw and hit only those (`Node::shows`). The Structure lens's folding to wired ports at middle zoom works within them, and its hint counts only the ports the model shows.
  - **Values leave the node:** `Node::value_rows` is 0, so no value rows, ports on values or expander. A wire into a used model's declared parameter, which acts as its input, ends at an input port of that name on the use's node (`driven_to_ports`). Expanded in place, it reaches the inner inputs the parameter sets.
  - **Edits:**
    - `Edit::MakeInput` and `Edit::MakeParameter`: a typed line rewritten, else the block's `inputs`; refused while wired.
    - `Edit::ShowPorts`: the block's `show`. It changes only the layout: the app saves it through the session (`Session::set_show_in`) without restarting, as a node's place.
  - **In the app:** **On the node…** (a checkbox per port, wired ones fixed; "What its type suggests" clears `show`), **Make an input…** and **Make a parameter…**, in the Inspector under what the block does and atop the Definitions pane.
  - Connecting by intent offers inputs only, those with defaults among them. A port the model does not show is not a drop target while a wire is drawn: connect to it by intent, or show it.
  - Typing a value on a node, and the canvas's toggles exposing a value inside a used model (ADR 0074), go with the value rows. Values are changed in the Inspector, and exposed there or with **Expose** (ADR 0110).
  - Tests:
    - the cart-pole's node (its wired forces as input ports, its idle forces present but not shown, its joints, no value rows);
    - the edits (a typed line, a mechanism's `inputs`, refused while wired, `ShowPorts` changing no model);
    - the app saving what a node shows without a restart, and its menus drawing;
    - a wire dropped on and lifted off a force on the canvas;
    - the forced spring's wire into a use and expanded.

    The tests of values typed on nodes and wires dropped on values went with them.
- **Step 4 (2026-11-30), the cart-pole in three parts:**
  - `examples/cartpole.ssbx.json`:
    - `cartpole`, the mechanism;
    - `control`, the LQR law alone (the joints in, `F` out);
    - `grab`, a use of `grab_spring`, a model defined in the file. Its inputs are exposed: the joints, and the pointer's `hx`, `hy`, `down` and `picked`. It offers `fx`, `fy`, `held`, `cx` and `cy`. It declares `lh`, `ks` and `cs`, so a use can set them.
  - `hand` stays at the top level, so "Two balancing poles" still finds `left/hand`.
  - The scene binds `grab/cx` and `grab/cy`.
  - **The same numbers, bit for bit:** every column of the one-controller example, with the spring's columns now `grab/spring.*`, alone and grabbed (`the_cartpole_in_three_parts_runs_as_in_one`). The law, the spring and the mechanism are still fused into one ODE.
  - **The platform hashes** now run a frozen copy of the one-controller example (`crates/simsandbox-cli/tests/pinned/`), so the pins on every platform stand. The test above shows the example gives the same numbers.
  - **`check` of a model that uses models** now also gives the session's report: `fused_groups`, `shown`, `templates`, `pictures`, `params` with roles and inputs, `views`, `blocks` and `code`, with both reports' warnings. The cart-pole is such a model now. Before, it gave the composition's report alone, without these.
  - **Placed by Arrange** (after the fix below): the pointer on the left, the spring and the law in the column before the mechanism, below its header.
  - Tests updated for the three parts: the bundles (`pointer` into `grab`, the law's one wire and the spring's two into the mechanism, the joints back to both), what fits a force (`control.F`, `grab/fx`, `grab/fy`), the card's roles (`grab` a `model`), the CLI's runs (a model using models gives `models["."]`; replaying a run file gives the flat form).
- **Fixes (2026-11-30):**
  - **A used model's role by its states and wiring.** A used model's node now knows whether its model has states (`Node::stateful`). One with states is a `model`, part of the plant. One without takes its role from its wiring, as a block does: the grab spring reads the plant and drives it, so it is a `controller`. `diagram::roles` reads the diagram's roles, and Arrange places such a use beside the law, not in the plant. The card still names every use a `model`, saying what it is.
  - **One JSON shape for `run`:** a model using models run as one (with `--inputs`, a run file or probes) gives its JSON by model, under `models["."]`, as it does run alone (`Results::write_json_by_model`). Before, it gave it flat.
- **Step 5 (2026-11-30), a mechanism's bodies and joints as a graph:**
  - `definition::bodies_graph`: the ground and each body a node, with its depth in the tree and its place at that depth, each joint an edge from parent to body with its kind. It is part of a mechanism's definition (`explain --definition`, `Model.definition`).
  - In the Definitions pane, between the mechanism's picture and its table: the tree from the ground, each body a box with its mass, each joint a line labelled with its name and kind. The open row's body is outlined, and pressing a body opens its row.
  - Tests: the graph of a branching tree; pressing the pole's box gives its row; the pane painted.
  - **ADR 0115's order of work is done.** Next: [Q68](../open-questions.md), bodies and joints as nodes of the diagram joined by physical connections.
