# 0128 — Agents in typed equations: draws, the grid under a row, neighbours

- **Status:** Accepted (owner, 2027-01-02: all five recommendations, with agents acting in turn as a planned step); step 1 built 2027-01-02
- **Date:** 2027-01-02
- **Resolves:** [Q26](../open-questions.md) (typed agent rules)
- **Builds on:** [ADR 0079](0079-tables-of-members.md) (tables; this is its stage 5), [ADR 0070](0070-studies-are-blocks.md) point 5 (an agent type is a model whose states are a table's columns), [ADR 0034](0034-agent-domain.md) (draws by place, update orders), [ADR 0085](0085-meshes-are-tables-of-cells.md) (rows that join rows)
- **Amends:** ADR 0034 (the `update` setting, populations as a shape of their own), ADR 0079 (`split` on any table; `sumover`), [ADR 0081](0081-shapes-are-lists-of-axes.md) stage 4 (finished by this)

## Context

Agents exist as one built-in type, `agents.grazers`, written in Rust. A user cannot write another, or change a rule of this one. ADR 0070 decided the form: an agent is a row of a table in typed equations, its states the columns. Only the syntax was left open (Q26).

**Most of it is there.** Tables with stable ids, a state per row, births (`add … from … where`) and deaths (`remove … where`), ports that carry rows by id, recording by id, studies over rows.

**What the grazing model still needs,** tried on 2027-01-02:

| Need | Today |
| --- | --- |
| Random draws | None in the language |
| The length of a step, for a walk of variance `2*D*dt` | `dt` is a parameter of value 1, as any name not declared |
| The grass under a sheep | `at` reads one cell, not one for each row |
| What all sheep in a cell eat | Nothing adds rows up into grid cells |
| A birth that halves the parent's energy | `split … : e = share` does just this, but only on edges and cells |
| The number at the start as a parameter | `start a = n0` is refused |
| Who is near whom (flocks, infections, hunting) | Nothing |

### Measured

**Does the order in which agents act matter?** ADR 0034 made it a setting of the block (`random_order`, `synchronous`, `id_order`), since sheep in one cell compete.
- In the grazing example the three give the same output to the byte over 300 s: no cell is ever asked for more than it holds.
- On a field of 10 m instead of 40, where cells do run short (12 seeds each): 24.1 ± 0.1, 24.2 ± 0.1 and 24.2 ± 0.1 sheep on average. No difference shows.

So sharing in proportion, which ordinary equations can write, does for quantities. Order matters where a thing cannot be shared: one prey, two hunters.

**Does the model written this way behave the same?** The lines of point 7 below as a prototype outside the repository, 48 seeds, means from 100 s to 300 s:

| | Sheep | Grass (kg) |
| --- | --- | --- |
| `agents.grazers` and `eq.grass` (the prototype gives the same run as SimSandbox, to 11 digits or more) | 355.8 ± 0.3 | 698.2 ± 0.7 |
| As proposed | 353.8 ± 0.3 | 702.6 ± 0.7 |

The difference, 0.6%, is real. Today the grass loses what was eaten one step later, so a sheep can eat again from a cell its last bite is still in. As proposed, what is eaten and what the grass loses belong to the same step. The gap closes only slowly with the step (about the same at 0.05 s) and is gone at 0.0125 s: 352.5 ± 0.3 against 352.1 ± 0.4 sheep (32 seeds).

**What does a changing number of rows cost?** A block compiles again for each number of rows it has not met lately. A table with three states that loses a row every step, ms a step:

| Rows | Number fixed | Changing | Changing, without machine code |
| --- | --- | --- | --- |
| 300 | 0.03 | 0.22 | 0.24 |
| 1000 | 0.08 | 0.46 | 0.46 |
| 3000 | 0.23 | **7.8** | 1.1 |
| 10 000 | 0.82 | **18.7** | 3.1 |

From some 2000 rows on, machine code is made for every new number of rows and thrown away after one step.

**Finding neighbours,** about 8 for each agent, by comparing all pairs and by sorting agents into cells first (the same pairs in the same order):

| Agents | All pairs | By cells |
| --- | --- | --- |
| 1000 | 9 ms | 1.3 ms |
| 10 000 | 529 ms | 5.0 ms |

## Options considered

**How an agent is written**

| Option | Pros | Cons |
| --- | --- | --- |
| **Equations over a table's rows, in a typed block** | Exists; units, checks, recording, studies; one language for fields and agents | Every agent of a table has the same rules |
| A small model for one agent, used once per row (`count` on a use) | An agent can hold several blocks and clocks | Births and deaths of whole blocks in the kernel; far slower; ADR 0070 left it until a model needs it |
| A rule language of its own (`ask sheep [ … ]`, as NetLogo) | Familiar to agent modellers; agents act one after another | A second language, with loops and side effects; order in the text becomes order of acting |
| Agents only in code (plugins, Python) | Nothing to build: plugins can hold tables | Not checked, not editable in the app, no units inside |

**How neighbours are written**

| Option | Pros | Cons |
| --- | --- | --- |
| **A table of pairs, kept by SimSandbox** (`pairs near of …`), read as edges are | The same words as for edges (`from_end`, `to_end`); any expression of both agents; can be recorded and drawn | One more kind of table |
| A function: `sumnear(expression, x, y, R)` | One line for the simplest case | No way to say "the other's" in the expression; each call searches again |

**Who wins where agents compete**

| Option | Pros | Cons |
| --- | --- | --- |
| **Written in the equations:** shares in proportion; or the smallest draw, id or distance wins | Nothing hidden; the reader sees the rule; the three old orders and others can be written | A line or two more |
| The block's `update` setting, and a function `take(want, stock)` that follows it | As now | Hidden in a setting; measured to change nothing for shared quantities |

## Proposal

**1. Draws.** `uniform(sheep)` (from 0 to 1) and `normal(sheep)` (mean 0, variance 1) give a new number for each row at each step; over a grid, `uniform(x, y)`; `uniform()` gives one.
- A draw depends on the seed, the block's name, the step, the row's id, and the line's left side with the draw's place in that line. So a run can be rewound and replayed, one agent's draws do not change when another is born, and editing a line leaves the draws of the others as they were.
- **Allowed in** blocks of maps (`x[n+1] = …`): their lines, formulas and rules; and in starting values of any block. A formula with a draw shows the one the next step will use, for which the kernel gives blocks the step's number with every evaluation. **Refused in** blocks without states and **in rates** (`dx/dt`): noise in a rate needs a method of its own (stochastic differential equations), and without one the result would depend on the step in ways nobody is told.

**2. `dt`** is the block's step, in seconds, in maps and rules. A block that declares `dt` itself keeps its own. One that uses it undeclared gets a parameter of value 1 today; that changes, and is in the changelog. `mod(a, b)` is added, never negative, for fields that wrap.

**3. Rows on a grid.**
- `under(grass, px, py)`: for each row, the value of the cell it is in. Outside the grid, the nearest cell's.
- `collect(ate, x = px, y = py)`: for each cell, the sum over the rows in it, in id order. Every row lands in one cell, so nothing is lost: the collected total is the rows' total, but for rounding. `collectmin` and `collectmax` are for contests.

**4. `split` and `start` on any table.** `split sheep where e >= birth_energy: e = share`: the row stays, a new one follows with the same values, and those marked `share` are halved in both. `start sheep = count0` may be an expression of parameters.

**5. Neighbours.** `pairs near of sheep at px, py within R wrap size` is a table with a row for each agent and each other one within `R`, so each pair is there both ways. It may join two tables: `pairs seen of wolves at wx, wy, sheep at px, py within R`.
- SimSandbox finds the pairs at the start of each step, after the rules, and orders them by id, so results are the same bits whatever the search does inside. In a block with rates the pairs stay as they are within a step, which its labels' help says.
- `from_end(v, near)` and `to_end(v, near)` are the agent's value and its neighbour's. `gap(px, near)` is how far the neighbour is along one coordinate, the short way round where it wraps.
- `sumover(F, near)` adds up over an agent's pairs; `minover` and `maxover` likewise. With a second table, `sumover(F, seen, sheep)` adds up for the sheep.

**6. Competition is written, and `update` goes.** In proportion, as the grazing below. One winner: `draw = uniform(wolves)`, `best = minover(from_end(draw, seen), seen, sheep)`, and the wolf whose draw that is gets the sheep. With `id(wolves)` in its place the oldest wins; with the distance, the nearest.

**7. The grazing model in the new form.** It replaces `agents.grazers`. The lines that need nothing new were run in SimSandbox with stand-ins for the rest: names, units and the wires to the grass fit.

```text
input grass[x, y] [kg/m^2]          # what grows in each cell
param size [m] = 40                 # side of the square field
param D [m^2/s] = 2                 # how fast they wander
param c [m^2/s] = 0.5               # area one clears in a second
param efficiency = 0.5              # energy from a kilogram of grass
param metabolism [kg/s] = 0.1       # energy spent
param birth_energy [kg] = 2         # at which one splits in two
param count0 = 30
param energy0 [kg] = 1
param energy_spread = 0.5
param tiny [kg] = 1e-12             # next to nothing: an empty cell, a starved sheep
grid x [m] = 0 .. size, 40
grid y [m] = 0 .. size, 40
table sheep
start sheep = count0
state px[sheep] [m] = size*uniform(sheep)
state py[sheep] [m] = size*uniform(sheep)
state e[sheep] [kg] = energy0*(1 + energy_spread*(2*uniform(sheep) - 1))

# Eating: each wants what it can clear; a cell short of grass is shared.
there = grass*spacing(x)*spacing(y)
want = c*under(grass, px, py)*dt
asked = collect(want, x = px, y = py)
part = min(1, there/max(asked, tiny))
ate = want*under(part, px, py)
grazing = collect(ate, x = px, y = py)/(max(there, tiny)*dt) [1/s]

# Moving, and the energy of it.
stride = sqrt(2*D*dt)
px[n+1] = mod(px + stride*normal(sheep), size)
py[n+1] = mod(py + stride*normal(sheep), size)
e[n+1] = e + efficiency*ate - metabolism*dt

split sheep where e >= birth_energy: e = share
remove sheep where e < tiny
```

**8. Populations become rows.** `Shape::Population` goes, with its own paths in the history, `run`'s output, Python and the views. A heat map's points are two rows quantities (`px`, `py`) in place of `position`. The crate `simsandbox-agents` and the type `agents.grazers` go; a file that names the type gets an error that points to the example. Its runs could not be kept in any case: the draws and the order within a step differ.

**9. Speed.** Machine code is made for a number of rows only once it has lasted some steps. By the table above that takes 10 000 changing agents from 19 to about 3 ms a step.

**10. Labels.** Rules are computed as written, so blocks of them stay real-time and quantitative, as maps are. That a model with draws is one run of many is said in `check` and on its card: "draws random numbers: another seed gives another run".

## Order of work

Each step ends with tests, docs and a push.

1. **Draws, `dt`, `mod`.** Useful by themselves: noise in maps, random starting fields. Tests: moments and independence of draws; a random walk's spread against `4*D*t`; rewind and replay to the same bits; the draws of a line kept when others are edited.
2. **Agents on grids:** points 3 and 4, and 9. The grazing model typed. Tests: each test `agents.grazers` has now; the herd's mean against the built-in type at a step of 0.0125 s, where the delay no longer shows, within the statistical error; grass lost equal to grass eaten.
3. **Populations out** (point 8), which finishes ADR 0081.
4. **Neighbours** (points 5 and 6), with an example. Tests: pairs against comparing all with all, wrapped and not; an infection in a well-mixed crowd against its equation; flocks turned and shifted give turned and shifted runs within rounding.
5. **Agents acting in turn:** lines marked to run one agent at a time, in an order the model names (random, oldest first, by a value), each seeing what those before it did. For models where that is the point: moving into what is free, trading, copying neighbours. Everything else in a step happens at once. Its syntax is settled then, in an amendment here. Test: Schelling's model of segregation, which needs neighbours too.
6. **`activate` on a study over rows** ([ADR 0088](0088-activation.md)), refused today.

## Left out

- **Noise in rates** (point 1): an ADR of its own when a model needs it.
- **Continuous states and maps in one block**, refused today. Agents that move smoothly and draw at random are maps with `dt`, or two blocks.
- **Agents made of several blocks** (ADR 0070 point 5).
- **Walls and obstacles** beyond what conditions can write.

## Decided by the owner

All five as recommended, 2027-01-02, and agents acting in turn added to the order of work: the measurement above shows that order does not matter for grazing, not that it never does.

1. **Agents as equations over rows** (point 7's form), not a rule language. *Recommended.*
2. **Drop the `update` setting** and have competition written out (point 6). It was your choice in ADR 0034; it has changed nothing measurable since. *Recommended.*
3. **Neighbours as a table of pairs** (point 5), not a function. *Recommended.*
4. **Remove `agents.grazers`** and its crate once the typed model passes its tests (point 8), with an error for files that name it. *Recommended.* The alternative keeps both, and with them the second way to carry agents.
5. **Refuse draws in rates** (point 1) until there is a method for them. *Recommended.*

## Consequences

- A user or an agent can write a model of agents in a file, with units, and change any rule of the grazing example.
- One way to carry members remains instead of two.
- The language grows by `uniform`, `normal`, `mod`, `dt`, `under`, `collect` (with `min` and `max`), `pairs`, `gap` and `sumover` (with `min` and `max`).
- Files with `agents.grazers` no longer open until rewritten.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none added: agents are **Members**. Removed: populations as a shape of their own, and the update order.

## As built

**Step 1, draws, `dt` and `mod` (2027-01-02),** as proposed. What was settled on the way:
- **The kernel** has a new optional capability, `Stepped` ([block contract](../architecture/block-contract.md)): the kernel tells a block which step its evaluations outside `do_step` are for. No signature of `Block` changed.
- **A draw is a quantity of its own** under a name no one can write (`symbolic/draws.rs`), filled in with the inputs, so derivatives, machine code and sparsity need nothing new.
- **Its place:** a rule has no left side, so its draws count by what it does to which table, and which of those it is ("remove sheep 1"). A starting value's line is its own, apart from the state's equation.
- **Starting values** that draw are those of arrays and rows; a single state starts from its parameter `x0`, as before.
- **`dt` undeclared in rates and in blocks without states is refused,** with the line to write. Left as a parameter of value 1 it would be the step in one block and not in the next.
- **A new length of step** acts at once: outputs that read `dt` are computed again before the step.
- `mod(a, b)` is never `b` either: just below 0, where the sum would round to `b`, it is 0.
- `check` lists the blocks that draw (`draws`), the card and the Overview say it.
- **Tests** (`simsandbox-eq/tests/draws.rs`): moments and correlations of 12 sets of 100 000 draws; `<r^2> = 4*D*t` and the fourth moment for 20 000 walkers at two steps; rewinds, restarts and replicates to the same bits with births and deaths; other lines edited, moved and removed; listed instants; each refusal.
