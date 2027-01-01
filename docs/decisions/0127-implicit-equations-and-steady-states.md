# 0127 — Implicit equations and steady states

- **Status:** Accepted (owner, 2027-01-01: all five recommendations, the stiff methods first). Built, all four steps ([as built](#as-built))
- **Date:** 2027-01-01
- **Builds on:** [ADR 0019](0019-equations-without-time.md) (implicit equations and steady states come, by Newton's method), [ADR 0020](0020-methods-for-approximations.md) (derivatives for Jacobians are a method choice), [ADR 0040](0040-feedthrough-and-algebraic-loops.md) (loops), [ADR 0097](0097-implicit-steps-relative-tolerances-and-fallback.md) (relative tolerances)
- **Amends:** ADR 0019 (how a steady state is searched for), [ADR 0097](0097-implicit-steps-relative-tolerances-and-fallback.md) points 1 and 6 (each state its own tolerance), [ADR 0070](0070-studies-are-blocks.md) point 6 (loop solving leaves the kernel, here)

## Context

Two things cannot be written today:

- **An implicit equation:** a value known only by an equation it satisfies. Kepler's `M = E - e*sin(E)`, the friction factor of a pipe, how a linkage closes, a chemical equilibrium that is fast beside everything else.
- **A steady state:** where `dx/dt = f(x)` comes to rest, without running there. It is what one plots against a parameter.

ADR 0019 decided that both come, solved by Newton's method. It left open how they are written, which solution is taken where there are several, and what happens when none is found.

**What works today:**

- **Wiring a block to itself.** `E = M + e*sin(Ei)` with a wire from `E` to `Ei` is an algebraic loop, and Newton's method solves it: tried for e = 0.3 to 0.99, the equation holds to 1e-9. But nobody would guess it, and the block alone is not what it says.
- **Running until it settles.** The continuation example runs 50 s for each parameter value, and is less exact near a fold, where settling is slow.

### Measured

**Which steady state is found?** Seven systems with several starts each: a bistable state, the Lorenz system at ρ = 10, a genetic switch, a reactor that heats itself, a closed chain of reactions, predators and prey, and a damped pendulum. All 356 starts settle in a long run. Each search was given the same start:

| Search | The state the run settles at | Another one | None |
| --- | --- | --- | --- |
| Newton's method | 179 (50%) | 171 | 6 |
| Newton's method, damped | 184 (52%) | 165 | 7 |
| **Following the run** in growing steps, which end as Newton's | **343 (96%)** | 13 | 0 |

Newton's method goes to any solution near, often one the system would leave at once, such as a pendulum standing on its head. On the closed chain it never found the right one: what is there at the start decides where it ends, and Newton's method does not keep it. Following costs 35 to 90 evaluations, where Newton's method takes 10 to 35 and a run tens of thousands.

**Where should an implicit equation's search start?** Kepler's equation at 801 times over four turns, and a four-bar linkage turned twice:

| Start | Kepler, e = 0.99, plain | Kepler, e = 0.99, damped | Linkage, damped |
| --- | --- | --- | --- |
| A fixed guess | 134 to 534 of 801 wrong or none | none wrong, 7 to 8 iterations | with 1 guess of 4 it jumps between the two ways to close, 68 times |
| **The last solution** | none wrong, 3.6 iterations | none wrong, 3.6 iterations | never jumps |

**Do exact derivatives matter to the stiff methods?** Backward Euler with exact derivatives and with today's differences, in a prototype that repeats `implicit.rs`:

| Problem | Iterations a step, both | Results |
| --- | --- | --- |
| Robertson's reactions | 3.28 | agree to 12 digits |
| Van der Pol's oscillator, stiffness 1000 | 2.51 | agree to 12 digits |
| A trace amount (1e-12) that decays by pairs, beside a temperature (300) | 2.00 | trace: 7.97e-13 exact, **3.68e-11 by differences** |

In the last, the two sides of the trace's equation balance at 8.0e-13. SimSandbox itself gives 3.68e-11 today at a step of 0.1 s, **46 times too much, without a word,** and with TR-BDF2 1.24e-11. Two things cause it. The state is perturbed as if it were of size 1, far more than it holds, so the matrix is wrong for it. And a step counts as converged when its correction is small beside the largest state, here the temperature, so nothing notices (left open in ADR 0097 point 6).

## Options considered

**How an implicit equation is written**

| Option | Pros | Cons |
| --- | --- | --- |
| **Declare the unknown, write the equation as it stands:** `unknown E = 1`, `M = E - e*sin(E)` | Reads as in a book; several unknowns together; units are checked as in any line | A new word in the language |
| A function: `E = root(E - e*sin(E) - M, E, 1)` | No new kind of line | One unknown only; a name that exists inside one call |
| Any name used in its own definition is an unknown | Nothing to learn | A slip (`x = x + 1`) becomes an equation without a solution instead of an error |

**How a steady state is asked for**

| Option | Pros | Cons |
| --- | --- | --- |
| **A method of the block,** `"method": "steady"`, in place of `rk4` | The equations stay as they are; switching is one click; works in studies, so a plot against a parameter needs nothing else | The block no longer moves in time |
| A new design of study | Separate from running; a study can already feed a moving block, and runs again when its inputs change | A model of its own and arrays by point, for what is one block's value; its states cannot be solved together with the blocks they are wired to |
| An action, "find the steady state" | Simple | Nothing in the model file: not repeatable, no studies |

## Proposal

### 1. Implicit equations

```text
unknown E [rad] = 1          # where the first search starts; 1 if not given
M = E - e*sin(E)
x = a*(cos(E) - e)
```

- `unknown NAME [axes] [unit] [= number]` declares a value that equations determine. Like a state's `x0`, its start is a parameter, `E0`, with the role `start`.
- `unknown NAME [axes] [unit] from EXPRESSION` starts every search there instead ([point 2](#2-which-solution)).
- In a block with unknowns, **a line is an equation if its left side is anything but a new name:** `M = E - e*sin(E)` with `M` a parameter or input, `x^2 + y^2 = L^2`, `0 = …`, or an unknown itself, `f = g(f)`. A new name on the left is a formula, as now. Both sides must have the same dimension.
- There must be as many equations as unknown values. Else the error says how many there are of each. An array's equations count one for each cell.
- An unknown is an output. Formulas, rates and a map's lines may use it; equations may use states, inputs, `t` and other unknowns. So a moving system with constraints that determine its unknowns can be written (an index-1 DAE). One whose constraints do not (a pendulum in `x` and `y` with its tension) is refused as singular, as [ADR 0084](0084-where-typed-equations-stop.md) leaves it to Modelica.
- `E = M + e*sin(E)` without the declaration stays an error, which then says: "declare it: `unknown E`".

### 2. Which solution

- **By default, in a run, the search starts from the last solution,** the first from `E0`. The solution follows its branch, and does not jump to another one that is nearer to a fixed guess.
- The last solution is kept with the block's state and saved with it. All evaluations within a step start from the one at the step's beginning. So rewinding, replaying and going on give the same bits.
- **`from` starts every search at a value the model gives:** `from 1` or `from E_guess`, a parameter, is a fixed guess; `from M` an input or a formula, such as an approximation one knows. It may use whatever the equations may, except unknowns. The solution then depends only on the values at that instant, not on what came before, and nothing is kept. It may jump where another solution comes nearer.
- **Which to take:** the last solution where something moves continuously (a linkage, an orbit). `from` where there is a good approximation, where the inputs jump, or where the same inputs must always give the same answer.
- **In a model with nothing in time,** and at each point of a study, it starts from `E0`. To find other solutions, study `E0`.
- A block whose only memory is this still counts as having no states, so a model of formulas and unknowns is evaluated, not run ([ADR 0124](0124-formulas-of-time-run-in-time.md)).

### 3. The solver

- **Newton's method, damped:** a step that does not bring the equations closer is halved. Where full steps do, as is usual, it is plain Newton.
- **Converged** when the last correction is below 1e-10 of each unknown's size (option `rtol`), whatever its unit, as ADR 0097 has it for implicit steps.
- **No solution is an error, never a number:** it names the block, the unknown, the time and how far the equations are from holding. The reason is one of: no convergence, singular (the equations do not determine the unknowns there), or not a number.

### 4. Steady states

- `"method": "steady"` on a block with `dx/dt` lines: its states are where it comes to rest with its inputs, parameters and `t` as they are at that instant. `x0` is where the search starts.
- **The search follows the run:** backward Euler steps, each grown while it stays true to the run, until they are so long that they are Newton's steps. This is the implicit methods' code that exists, with their sparse matrices, so a grid of a diffusion works too. ADR 0019 said Newton's method; the table above is why not.
- `{"name": "steady", "search": "nearest"}` takes damped Newton instead. It also finds states that are not stable, which a continuation over a fold's far side needs.
- **The block is then like a formula:** its outputs depend on its inputs at the same instant. Blocks with `steady` that are wired together are solved as one system, as blocks with any same method are. In a run it starts from its last solution. With the option `"from": "x0"` it starts each time from `x0`, which can be made an input and wired.
- Where nothing is at rest (an oscillation, growth), the error says so and suggests a run.
- Results are labelled quantitative, and responsive in speed. `describe` and the guide say that the state found is where the run from `x0` most likely settles, not that it is the only one or that it is stable.

### 5. Derivatives

- **Exact derivatives** come from the compiled equations: each instruction also carries its derivative along. Typed equations can always give them; blocks in code and plugins cannot, and use differences.
- They are the **default for unknowns and `steady`,** with `"jacobian": "differences"` as the other choice, as ADR 0020 asks.
- **`backward_euler` and `trbdf2` take them by default too,** with the same option. A group with a block that cannot give them takes differences for that block.
- **With it, each state gets its own tolerance:** a step has converged when every state's correction is small beside that state, not beside the largest. Exact derivatives alone give the trace above rightly, but nothing would say so if they did not. A state that passes through 0 needs a least size to compare with: the largest it had in the step, or the option `atol`.
- Perturbations by differences, where they stay, follow each state's own size as well.
- **Runs with these two methods change once:** in their last digits, and by more where they were wrong as above. Explicit methods are not touched, and no example uses an implicit one. Their speed is measured before and after; whether exact derivatives are faster is not known yet.

### 6. Loops

- The solver of `run.loops` moves out of the kernel, which ADR 0070 asked for when it is next changed. The kernel keeps finding loops and the order of outputs, and is given a solver by `simsandbox-eq`, which then has one Newton for all three uses.
- `run.loops` keeps its names and results, bit for bit where they converge today. Damping only acts where the plain method fails.
- A model with a loop shows the solver's labels with the others.

### 7. Left out

- **Whether a steady state is stable,** as an output. It needs eigenvalues, which [ADR 0080](0080-named-axes.md) leaves until a model needs them.
- **Following a branch round a fold** (pseudo-arclength). With unknowns a model can state it itself: the parameter becomes an unknown, and the distance along the branch an equation. It can become an example.
- Bounds on unknowns, complementarity, fixed points of maps, constraints that need differentiating.

## Order of building

1. **Unknowns:** the lines, the damped solver with differences, the last solution kept; Kepler's equation as an example.
2. **`steady`:** the search, fused groups, studies over it; the bistable state's plot against its parameter as an example.
3. **Exact derivatives,** the option, and a tolerance for each state, in the stiff methods too.
4. **Loops** moved onto the same solver.

Tests against known solutions ([verification policy](../guides/verification-policy.md)): Kepler's equation against its series; a linkage against its closed form; the cubic's roots up to the fold; a rod's steady temperature; the trace beside a temperature; the closed reaction chain; the same in units 1e9 apart; each way to fail; a rewind and a replay to the same bits; `run.loops` unchanged on every example.

## Consequences

- A plot of steady states against a parameter takes about a hundred evaluations a point ([as built](#as-built)), not a run.
- Two searches can land on different solutions, and the one that is found depends on the start. The start is therefore a visible parameter, and the guide says so.
- A block with unknowns costs several evaluations for one. In RK4 that is four solves a step.
- Documents to update when built: the [typed equations reference](../reference/typed-equations.md), [method classification](../architecture/method-classification.md), [block contract](../architecture/block-contract.md), the [headless guide](../guides/headless.md), [adding an integrator](../guides/adding-an-integrator.md).

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none. An unknown is a kind of line in typed equations, beside states and formulas; `steady` is a method.

## Choices for the owner

1. **`unknown NAME`, then the equation as it stands** (point 1). Recommended. The alternative is a `root(…)` function: nothing new to declare, but one unknown at a time.
2. **Follow the last solution by default, and `from` for a fixed or computed guess** (point 2; the owner's suggestion, 2027-01-01). Recommended.
3. **A steady state is a method of the block** (point 4). Recommended. The alternative is a design of study, which could feed moving blocks too, as an array and apart from them.
4. **`steady` follows the run by default, and the nearest solution is the option** (point 4). Recommended by the measurement: 96% against 50%.
5. **The stiff methods switch to exact derivatives, with a tolerance for each state** (point 5). Recommended: it corrects wrong results. The owner accepts that runs change once (2027-01-01).

## As built

**Unknowns** (step 1, 2027-01-01), with exact derivatives from the start. The language is in the [reference](../reference/typed-equations.md#unknown); the solver in `crates/simsandbox-eq/src/newton.rs`; the example is `examples/kepler.ssbx.json`.

- **Where the last solution is kept.** It is the block's own output, so nothing is stored twice. The kernel hands a block its outputs at the step's beginning through the capability `Unknowns` ([block contract](../architecture/block-contract.md)), and keeps them in snapshots, where outputs are otherwise computed again. A changed model goes on from them, and **start from now** sets `E0` from them.
- **The first evaluation with inputs not there yet.** When a run starts, blocks are evaluated once before their inputs have arrived. A search that fails then is not an error: it is repeated with the inputs, and only that one counts.
- **A block's equations are solved together,** with a sparse matrix. Each unknown is first matched to an equation that holds it; if that cannot be done for all, the model is refused when it is read. Every unknown counts as depending at the same instant on every input its block's equations read.
- **Converged,** more exactly: the last correction is below `rtol` of each unknown's size, or the equations hold to rounding. Corrections below 1e-9 are taken whole, without asking whether they bring the equations closer: in units far apart, the rounding of large values hides the progress of small ones.
- **Options.** `rtol` and `jacobian` go beside any method of a block with unknowns. `dopri5` already has an `rtol`, for its steps; the unknowns then take the smaller of it and 1e-10.
- **Derivatives through unknowns.** A stiff method gets them exactly, by solving the equations' own matrix for the changes.
- **`unknown f[x] = number`** has one parameter, `f0`, for all its cells.
- **Left out:** unknowns in blocks with tables, which are refused with a message.

**Steady states** (step 2, 2027-01-01). The options are in the [reference](../reference/typed-equations.md#at-rest-the-method-steady); the search is in `crates/simsandbox-eq/src/steady.rs`, the block in `steady/block.rs` beside it; the example is `examples/bistable-steady.ssbx.json`. In a model file the method is written `{"name": "steady"}`, as any other.

- **How the search stays true to the run.** Each backward Euler step's error is estimated from the change of the rates; a step more than about a tenth of a state's size off is taken again, shorter. So is one after which the rates point back. Once a step moves no state by more than a thousandth, Newton's method finishes, if it ends that near.
- **What the run keeps.** Where the rates do not determine the state (a closed chain's total), the steps themselves end the search. Their length is then limited, so that rounding does not move the total.
- **Where it ends is looked at.** Backward Euler damps what swings, so a system that swings for ever would seem to rest. Up to 48 states, the eigenvalues at the end tell; a start that ended where the run would not stay is followed again more closely, up to twice. Above 48 states this is not done.
- **Agreement with long runs:** 345 of 356 starts on seven systems (97%); the rest are all of the Lorenz system at ρ = 10, from starts near the border of its two states. A search took, on average by system, 39 to 128 evaluations of the rates and 32 to 92 of their exact derivatives; with derivatives by differences 129 to 765 of the rates. More than the 35 to 90 expected above, and far fewer than a run.
- **Each step's equations are solved to 1e-6** with exact derivatives, though only the end decides the answer. Just past a fold a run lingers where the state was, then goes on to the other; steps solved less closely get stuck there, nearer to the fold than about the square of the tolerance (as a part of the parameter's value). At 1e-3, as first built, that was within 1e-6 of the fold; 0.03, tried to save evaluations, already broke the example at r = -0.385. It costs 4 to 32% more evaluations than 1e-3 on six of the seven systems, and 21% fewer on Lorenz. At 1e-6 all of 1375 starts down to about 1e-12 past a fold are right (`just_past_a_fold_the_search_goes_on_to_the_other_state`).
- **A solution given as the start is returned as it is,** bit for bit, so held inputs cost one evaluation and its derivatives.
- **Wired together.** The kernel makes one system of the `steady` blocks of one method (options included) that are wired to each other, with the formulas between, through the capability `Steady` ([block contract](../architecture/block-contract.md)). It is not an algebraic loop, so `run.loops` does not apply. With different options each is at rest by itself, and a cycle between them is a loop. Large joined systems find their structure by probing, as fused groups do.
- **Beside blocks that move** it joins their fused group as a formula does, and is solved at every evaluation of the group's method. That suits a fast part beside a slow one.
- **Derivatives through it** are exact for a stiff method, by the implicit function theorem; a system of several joined takes differences, and so does one that keeps a total.
- **Start from now** sets `x0` from the state found, for scalar states; a grid's search starts from its initial values again.
- **Only typed equations** have it. Blocks with tables are refused, and the built-in types (`eq.lorenz`, mechanisms) do not list it.

**Loops** (step 4, 2027-01-01). The kernel finds loops and the order of outputs (`crates/simsandbox-core/src/loops.rs`) and has no solver; the methods are in `crates/simsandbox-eq/src/loops.rs`.

- **The kernel is given a `LoopSolver`** (`Model::set_loop_solver`), registered by name as blocks are (`Registry::register_loop_solver`); the first registered is the default, and `run.loops` takes the registered names and `refuse`. A model built in code has none until it is given one, and is then refused if it has a loop. So is one with a loop inside a system of `steady` blocks.
- **Plain Newton first, as before; the damped solver after.** The one Newton of unknowns and steady states takes other steps, so its last digits differ. To keep results bit for bit, `newton` is still the plain iteration, and the damped one searches again from the same start where it fails. So there are two iterations, not the one point 6 foresaw.
- **Running off is not converging.** The plain iteration could call values that grow without end a solution, since what is left of a loop is small beside them (`v = v + 1` ended near 1e10). Values over 1000 times the start's are now a solution only if the next correction is small beside them.
- **Labels** of the solver are in the note on each loop (`check`, `run`, the app's warnings). Both methods are real-time and quantitative, so a model's own labels do not change.
- **Exact derivatives go through a loop** in a fused group: a pass is taken with each of the loop's values moved, and the changes solve the loop's linear equations.
- **Checked** by running every example for 1 s, and seven models with loops (top level and fused, both methods) for 5 s, before and after: the same output to the byte, but for the steady example, whose values moved by at most 4e-16 with the tolerance above.

**Exact derivatives and a tolerance for each state in `backward_euler` and `trbdf2`** (step 3, built first, 2027-01-01).

- **Derivatives.** The compiled equations carry changes along with values, four directions at once (`Program::along` in `simsandbox-expr`), and the block gives them through the capability trait `Derivatives` ([block contract](../architecture/block-contract.md)). At a kink (`abs(0)`, `max` of equals) one side's derivative is taken. Where a derivative does not exist (`sqrt` at 0), that column of the Jacobian is taken by differences.
- **Fused groups** carry changes through their wires and formulas. A member that cannot give its derivatives takes differences for itself only. A group with an algebraic loop inside has them too since step 4; one with several `steady` blocks solved as one system takes differences as a whole.
- **Options:** `"jacobian": "exact"` (the default) or `"differences"`; `"atol"`, one number for all states of the block or group (default 0).
- **Converged** means every state's last correction is below 1e-10 of that state's largest size in the step, or below `atol`, or within what rounding leaves. Where corrections stop shrinking above that, the step is accepted only if the rates are seen to move in steps of their rounding there; otherwise it is an error. Fresh Jacobians are taken up to 50 times (20 before).
- **Everything at rest at 0.** Where all states go to 0 and the rates hold large numbers that cancel (`(x + 7.3) - 7.3`), nothing in the model says how small is near enough. Such a run can stop with "did not converge", as it did before; the message names `atol`.
- **A stage without a solution is an error.** The first stage of TR-BDF2 can have none for a state that falls far faster than the step: `dy/dt = a - b*y^2` from far above its balance. Such runs went on before, with a wrong value. The message names shorter steps and `backward_euler`.

Measured on the trace beside a temperature ([Measured](#measured)), whose balance is 8e-13: `backward_euler` at dt 0.1 now gives 7.97e-13, before 3.68e-11. Speed is in [performance](../design/performance.md#exact-derivatives-in-the-stiff-methods-2027-01-01).
