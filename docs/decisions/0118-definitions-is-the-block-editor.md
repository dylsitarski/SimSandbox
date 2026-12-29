# 0118 — Definitions is where a block is edited; the Inspector retires

- **Status:** Accepted (owner, 2026-12-11). Point 3 was rewritten at acceptance: the mechanism's other information is not a tree, and how to show it is [Q70](../open-questions.md), answered by [ADR 0119](0119-mechanism-editor-shows-the-selection.md). Point 6's layout was changed: Controls and Definitions share the left dock as tabs.
- **Date:** 2026-12-11

## Context

A block is edited in several places today:

- the Definitions pane: the mechanism's sketch, tree, table and ports, the equation sheet and the study's design ([ADR 0116](0116-mechanism-sketcher.md), [ADR 0115](0115-parameters-are-set-inputs-are-wired.md));
- the Inspector: the selected block's intent, key parameters, interface menus and bodies table, then every block's parameters in groups, the model's own parameters, uses tables, a selected scene's layers and drafts ([ADR 0108](0108-interface-synchronized-projections.md));
- windows opened by a double-click on the diagram: the equation editor for typed equations, Data… for a filter, and a probe's or the recorder's settings. A used model or a study is entered instead.

The owner (2026-12-11) asked for these changes:

- a double-click on a node opens the Definitions editor;
- Definitions becomes the main way to edit within a block type, so the equation editor and the other editors move there;
- the mechanism editor shows what the picture does not more compactly;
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
3. **A mechanism's editor is the sketch, with its other information kept focused** (owner). What the picture does not show (joint settings, masses, stops, ports) must be shown more compactly than today's tree graph, bodies table and ports list. It is **not** a tree grouping each body with its joint (owner, 2026-12-11):
   - bodies and joints are separate things, and a body may carry several joints;
   - a tree cannot show closed loops, which a mechanism must be able to hold later ([ADR 0103](0103-rigid-body-engine.md) point 5).

   How to show it is [Q70](../open-questions.md). Until it is answered, the sketch, the tree graph, the table and the ports list stay as ADR 0116 built them.
4. **With nothing selected, Definitions shows the model itself.** It lists the model's own parameters and the form to declare one. It also lists the outputs the model offers to models that use it, and its uses tables. A selected view shows its layers and bindings, now the Inspector's scene section. A draft shows what it waits for.
5. **What the Inspector alone does moves out:**
   - **Pinning:** every value row has a pin, wherever it is drawn: Definitions and the Overview. Controls stays as the run's panel of pinned values. It is the dashboard, not an editor.
   - **Search:** a field in the top bar finds any parameter, input or block by name. Choosing one selects its block, opens its definition and scrolls to the row.
   - **Seeing every parameter at once:** the Overview's card already lists the parts' parameters by role, and stays the place for that.
6. **The Inspector is removed when it is empty.** Until then it shrinks step by step: each part removed once its home is built. In the default layout, **Controls and Definitions are tabs of the left dock** (owner, 2026-12-11), so a double-click brings Definitions to the front beside the diagram, at the dock's full height. Docking Definitions under Controls, where the Inspector is, was rejected: Controls is narrow, so Definitions would be squashed both ways. The dock can be widened, and Definitions popped out or moved like any pane.

Headless is unchanged: `explain --definition BLOCK` already gives a block's definition. With no block given, it gives the model's own (point 4). This follows [ADR 0039](0039-ai-agent-access.md).

## Consequences

- One block is edited in one place. The diagram is for structure and Definitions for contents.
- The equation editor, Data…, the probe editor and the recorder editor stop being separate windows; their code moves into Definitions' sections.
- The mechanism's compact display waits for Q70; it may need a file form with joints apart from bodies ([ADR 0105](0105-mechanism-file-form.md) has one row per body and its joint).
- Tests that drive the Inspector move to Definitions as each part moves.
- The interface report's "Inspector by intent" ([ADR 0108](0108-interface-synchronized-projections.md)) is kept as the order of Definitions' rows, not as a panel. ADR 0108 is amended, not superseded: its projections stay.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): removes the Inspector as a panel. Nothing is added: Definitions exists, and the model shown there is the model itself.

**Order of work:**

1. Double-click opens Definitions (point 1) for blocks, studies and used models' interfaces; the default layout puts Controls and Definitions as tabs of the left dock.
2. Definitions shows the block's intent, parameters and interface (point 2); the Inspector's selected section goes.
3. Equations edited in place; the equation editor window goes.
4. The mechanism's compact display, once Q70 is answered (point 3).
5. The model's own definition and a view's (point 4); pins on every value row and the search field (point 5).
6. Filters, probes and the recorder in Definitions; the Inspector removed (point 6).

## Built

- **Step 1 (2026-12-11): the double-click and the layout.**
  - **Double-click:** at the model's own level, a double-click on a block or study node shows its definition (`SimApp::open_block` → `show_definition`), selected, with Definitions in front. A used model still opens at its level. Inside an expanded use (`use/path::block`), typed equations still open the equation editor window until step 3.
  - **Show definition:** every block that is not a use now shows in Definitions (`Shown::Parameters` for a block with no editor of its own), no longer on the diagram.
  - **A study** shows its design, with **Enter its model** (`Diagram::enter`), which opens the model it studies on the diagram.
  - **Layout:** `Dock::standard` makes the left a stack of tabs: Controls (in front), Definitions and the Inspector, at full height, 35 % of the width. The right is the Overview, the views and the Diagram. A saved arrangement without Definitions gains it behind the Controls, in their stack.
  - **Undo from any pane:** Ctrl+Z and Ctrl+Shift+Z (or Ctrl+Y) moved from the Diagram tab to the app's shortcuts (`SimApp::shortcuts` → `undo_step`). They are not taken while a field has the keyboard.
  - **Deviations:**
    - The Inspector joins the same stack as a third tab, rather than staying below the Controls, so Definitions has the full height. Controls and the Inspector are no longer seen together by default. The Inspector is being emptied (step 6), and either can be dragged out.
    - Filters, probes, the recorder and views keep their windows until step 6, as Definitions cannot show them yet.
  - **Tests:**
    - Opening a block, another block and a study, and entering the study's model.
    - The standard arrangement, and an older one gaining Definitions beside the Controls.
    - Ctrl+Z and Ctrl+Shift+Z through the app's shortcuts.
    - The dock still fitting itself to a small window without counting as an edit.
- **Step 2 (2026-12-22): the block's intent, parameters and interface in Definitions.**
  - **Definitions** draws, for one selected block of the model, under one heading with its type:
    - `SimApp::block_intent`: an agent's mark until reviewed, then what it does (`what_it_does`: its summary, Plot, Draw, Wire into it, On the node, Make an input, its method and labels). A study shows its interface menus; a use, nothing here.
    - its type's editor, as before: the equation sheet, the sketcher, the study's design or a use's level. Each lost its own heading.
    - `SimApp::block_parameters`: **Parameters and inputs**, by intent as the Inspector ordered them (`intent_rows`: key parameters, then by role), with the computed box, a conversion's units and a file reader's file.
  - **A block with no editor of its own** shows its parameters there; its read-only list of values (`parameters_definition`) is gone.
  - **The Inspector** shows "Selected: NAME" with **Edit in Definitions** for one block of the model, in place of its section. It keeps its section for what Definitions cannot show yet: several blocks, a block inside a used model or a study, and a draft waiting for the model to load (step 5).
  - **Deviation:** the interface (On the node, Make an input) is with what the block does, at the top, not last: they are buttons in one row with Plot and Draw.
  - **Tests:** what Definitions and the Inspector paint for typed equations (what it does before the equations, before its parameters), a block with no editor, and several blocks still in the Inspector.
- **Step 3 (2026-12-23): equations edited in place.**
  - **Edit text** on the equation sheet turns it into the block's equations as text, in Definitions (`SimApp::equation_text`): Apply (or Ctrl+Enter in the text), Cancel, the syntax help folded, and a mistake shown under the text with its line and a mark under its column (`editors::error_at` reads `line N, column M` from the message). Applying keeps parameter values that still exist, as before (`apply_equations`). The Inspector's **Edit equations…** opens the same, selecting the block and bringing Definitions to the front.
  - **The window** (`equation_editor`) no longer opens for a block of the model.
  - **Deviation:** the window stays for a block inside a used model (`use/path::block`, edited in that model's file, ADR 0068) until Definitions reaches inside used models.
  - **New model (2026-12-23, the owner's decision):** **New model** no longer types equations in the window. It opens an empty, untitled model on the Diagram (asking first about unsaved changes), and blocks are added there like any other; an equations block is then edited in Definitions. The window's spring starter and `simsandbox-app --window equations` went. The equations block's default definition reads `input u = 0` (an input with a default, ADR 0115), so a block added alone runs instead of waiting as a draft for its input to be wired.
  - **Tests:** the sheet, then the text with Apply, Cancel and the help, not also in a window; a mistake kept and shown at its line; put right, applied; Ctrl+Enter applies; reading line and column from messages; New model empty, asking about unsaved changes, then an equations block added and edited.
- **Step 4 (2026-12-23): the mechanism editor shows the selection** ([ADR 0119](0119-mechanism-editor-shows-the-selection.md), its order of work 1–3).
  - **Selection:** `simsandbox_mech::sketch::Part` (`Body(row)` or `Joint(row)`); `Handle::part`; `Sketch::joint_at` and `part_at` (a press on a joint's drawn point selects the joint, a child's over its parent's, else the body under it); `grab` takes the selected part, so only its handles are grabbed; `sketch_paint::paint` marks the selected body or joint and `paint_handles` draws one part's. The app's `mech_open` holds a `Part`. A scene's pick of a joint's signal selects the joint (`definition::part_of`, was `body_row`).
  - **Under the sketch** (`SimApp::part_panel`, `mechanism::part_details`): a joint's name, kind, parent, `at`, `turn`, `start`, spring and stops, then **Ports of JOINT**; a body's name, ↑ ↓, mass, centre, inertia, shape, sizes, Mass from shape and density, then **Loads on BODY**; nothing: the mechanism's own parameters (`mechanism_own`, applied as typed) and **Every body's pose**. Remove, Repeat and Delete act on a selected body only.
  - **Gone from Definitions:** the tree graph (`bodies_graph`), the ports list of a body and its joint, and the table's opened row (its ✕ with `RowsEdit::Remove`: Remove above the sketch does it). **All bodies**, the table, stays, folded, until step 6; its `…` selects the body. Headless is unchanged: `explain --definition` still gives `graph`, `bodies` and `ports`.
  - **Tests:** pressing a pin selects the joint and a shape the body; a selected joint's pin is dragged and its body's end is not, and the reverse; the panel for a joint, a body and nothing; the mech crate's grab and press by part; a picked joint's signal selects the joint.
- **Step 5 (2026-12-23): the model's own definition, a view's and a draft's; pins; Find.**
  - **Nothing selected:** Definitions shows the model itself (`SimApp::model_definition`): its title, its own parameters with the form to declare one, the outputs it offers to models using it, and its uses tables ("Models it uses more than once"). The Inspector's Model section and uses tables draw from the same functions (`model_rows`, `uses_tables`) until step 6.
  - **A view:** selected on the diagram (`view:K`) or by its tab with nothing selected on the diagram, Definitions shows it (`view_definition`): a scene's layers and bindings (the Inspector's scene section), any other view's kind and what it reads. **The model** leaves it.
  - **A draft:** a selected block that waits, as a draft, for the model to load shows what it waits for (the draft's problem) and its values (`draft_definition`).
  - **Several selected, or inside a used model:** Definitions says so; the Inspector still shows them until step 6.
  - **Pins:** the Overview's value rows (key parameters, each part's parameters by role, each use's values) and the mechanism's own values under its sketch have the pin; Definitions' parameter rows had it already. A value a formula sets has none.
  - **Find** (`app/find.rs`): a field in the top bar. Typing lists the blocks, then the parameters and inputs, whose names hold the text (parameters also by description), at most 12; Enter takes the first. Choosing one selects its block and shows its definition (`show_definition`; a use's on the Overview), or with a parameter of the model's own, the model's definition. The row found is scrolled to and outlined for 3 s (`FoundRow` in egui's memory, read by `param_row`).
  - **Headless:** `definition(s, "")` is the model's own (`definition::model_definition`, `{"kind": "own"}`); `explain --definition ""` and Python `Model.definition()` give it.
  - **Deviation:** the Inspector keeps its own search field and every section until step 6; Find is the top bar's.
  - **Tests:** the model, a scene and a draft in Definitions; Find's matches, going to a block's row (scrolled to) and to the model's own; the Overview's pins; the model's own definition in the session, the CLI and Python.
- **Step 6 (2026-12-23): filters, probes and the recorder in Definitions; the Inspector removed.** Its order of work is done.
  - **The data layer's nodes:** a filter (`filter:NAME`), a probe (`probe:NAME`) or the recorder (`recorder`) selected shows its settings in Definitions (`SimApp::observer_definition`), as a form applied with **Apply** and set back with **Revert**. The form is made again when the settings in the running model differ from those it was made from. A probe's and the recorder's forms are the windows' contents (`ProbeEditor::form`, `RecorderEditor::form`), applied with `Edit::SetProbe` and `Edit::SetRecorder`. A filter's is its formula, or a cut's grid and lines (`data::cut_form`), applied among the model's filters in its place with `set_filters`; an expression filter also has **Remove**.
  - **Opening them:** a double-click on their node is `Request::Open`, which shows their definition (`show_definition`, `Shown::Settings`); their node menus say **Edit in Definitions**. The probe, recorder and Data windows are gone, and so is the app's `--window signals`. **Data…** is a menu: **Add a signal** (`signalN = t`), **Add a cut filter** (with a 2D grid; it opens a profile of its cuts, as before) and the filters, each opening in Definitions (`SimApp::add_filter`).
  - **What the Inspector alone still showed:** several blocks, a block inside a used model (its values in each use), a block inside a study (the studied model's values) are shown in Definitions by the Inspector's selected section (`SimApp::selection_definition`), with the computed box. A block of a use expanded in place (`shaken/mass`) is shown the same way.
  - **The Inspector removed:** `Pane::Inspector`, `param_panel`, its search, its groups of every block (`Organised::groups`, `nest`) and the studied model's tree. The left dock is Controls and Definitions. A saved arrangement's `inspector` tab is read as Definitions where it names none, else dropped; the file form keeps the name for older files. The layout check no longer drops saved `overview` and `definitions` tabs (a bug: they were dropped with a warning and added back in default places).
  - **Elsewhere:** the Overview's **Inspect** became **Select** on uses and went from blocks, which have **Definition**; a key parameter's link opens its block's definition. Hover texts that named the Inspector name Definitions.
  - **Headless:** `definition` answers a probe, a filter or the recorder by its node's name (`{"kind": "probe"|"filter"|"recorder"}` with its entry from the file); `explain --definition probe:NAME` and Python `Model.definition("filter:energy")` give it.
  - **Tests:** a probe, the recorder and a filter in Definitions (a formula applied in place, a mistake shown and not applied, removed; Data… adding a signal); several blocks and a block inside a used model; the dock reading an old `inspector`; the layout check keeping every named pane; headless definitions of the three; the CLI's `filter:energy`. Tests that painted the Inspector paint Definitions.
- **Tidy-up (2026-12-24):** the app modules that held the Inspector are renamed for what they hold now: `src/inspector.rs` is `src/params.rs` (organising, searching and selecting parameter rows), `app/inspector.rs` is `app/values.rs` and `app/inspector/intent.rs` is `app/values/intent.rs` (point 2's order of rows). Comments that named the Inspector name Definitions; the empty Controls pane says to pin a value in Definitions or the Overview.
- **Blocks inside used models (2026-12-29), step 3's deviation closed.** A block is named by its path from the model open, as the run names it (`car1/car`, `vehicle/plant/motor`), and Definitions shows it whole: what it does, its editor (sheet, sketcher or study design) with this use's values, its parameters and inputs, its interface.
  - **One place** (`app/place.rs`): `split` a path, `level` (the used model, as written), `entry_of`, `diagram_of`, `select_block`, `edit_block`. The sections of Definitions take a path and need not know at which level it is.
  - **Edits** go to the used model, by the edit question ([ADR 0066](0066-models-nest-as-blocks.md) step 4c, [ADR 0068](0068-one-kind-of-nested-model.md)). A line under the block's name says where they go. The question is the app's, asked whatever pane is shown (`SimApp::edit_question`); before, only the Diagram tab drew it. An edit that does not load is refused with its reason, not kept as a draft.
  - **Values:** a value typed here edits the model, for every use of it ([ADR 0110](0110-encapsulated-models.md) point 6), or a copy, as the question is answered; its name's menu has **Expose as a parameter of its model**. The table of a block's values in its use is gone from Definitions.
  - **Equations:** a mistake shows at its line before any question; while the question is open, and after Cancel or an answer whose result does not load, the text stays. **The window** (`equation_editor`) is removed.
  - **Opening them:** a double-click inside a used model or an expanded use; **Definition** on the Overview at every level; Find, for a value inside. The diagram opens at the block's level, unless its use is expanded in place. A study inside a used model opens its design, as at the top (point 1).
  - **One selection** ([ADR 0108](0108-interface-synchronized-projections.md)) reaches inside: a selected inner block's curves and shapes are marked in views that draw them (`simsandbox_views::comes_from`), and its part in the Overview at its level.
  - **Inside a study** the model does not run here, so values are as written.
  - **Headless:** `definition(s, "car1/car")`, `explain` and `render --definition car1/car`, and Python `Model.definition("car1/car")`, with `written` saying where the block is written (`inside`, `file`, `model`, `uses`). An input's line has `from`, the signal feeding it. `simsandbox-app --select` takes a path.
  - **Bugs fixed on the way:**
    - An answer to the question whose edit did not load was remembered, so a retry looked for a copy never made.
    - The simulation thread read used files edited and not saved from disk (the Overview's card of a used model was stale until Save).
    - Edits inside a used model in another folder looked for the files its equations name in the user's folder.
  - **Not included:** several blocks selected inside a used model still show the table of values; with nothing selected inside one, Definitions says to select a block, not that model's own definition; the **wire** drag handle is for the model's own level (**Wire into it…** works inside); a value typed on a node of the diagram inside a used model still sets it in the run, for that use, as before.
  - **Tests:** `app/place.rs` (a block's whole definition by its path, at its level and in an expanded use; equations through a mistake, Cancel, a copy that does not load, a copy, the next edit and Undo; a value, an input and a mechanism edited for every use; inside a study) and `a_block_inside_a_used_model_is_named_by_its_path` in the session.
