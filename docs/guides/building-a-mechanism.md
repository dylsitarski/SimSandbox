# Building a mechanism by sketching

How to build a planar mechanism (`mech.planar`) by drawing it in its sketcher, try it, choose what its node shows, and do the same headless. What each column and port means is in the [mechanisms reference](../reference/mechanisms.md). Why it works this way is in [ADR 0116](../decisions/0116-mechanism-sketcher.md).

## Open the sketcher

Add a block of type `mech.planar` on the diagram and double-click it: its sketcher opens in **Definitions**, a tab beside the Controls on the left. To open a file there directly:

```bash
simsandbox-app FILE --view definitions --select BLOCK
```

The sketch is the mechanism at its start pose, true to size, y up, on a grid with a scale bar. A mechanism with no bodies shows the ground, ready for the first body. Below the sketch is what is selected in it: a body's settings and loads, or a joint's settings and ports, or with nothing selected the mechanism's own parameters ([ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md)). Press a body's shape to select the body, a joint's pin (a slider's block, a weld's square) to select the joint. A part covered by others is reached from its neighbour: the names under the sketch are links.

## Example: a cart and a pole

1. **The track.** Choose **Track** and drag along x where the cart should run. The track waits, dashed, for the body that slides on it. Esc drops it.
2. **The cart.** Choose **Box** and drag from the cart's centre to a corner. The box slides on the track. Its stops are at the track's ends, and it starts where you pressed.
3. **The pole.** Choose **Rod**, press on the cart where the pole is hinged, and drag to the pole's tip. Pressed on a body, the rod is pinned to that body; pressed on empty space, it is pinned to the ground.
4. **Names and masses.** A drawn body is named from its shape (`box1`, `rod1`) and its joint from its kind (`slide1`, `pin1`). It weighs 1 kg, with a uniform body's centre and inertia. Select it, then rename it and type its mass below the sketch. **Mass from shape** there writes its centre and inertia again from the new mass. Its joint's name is the joint's: press the pin. The renamed ports, parameters and wires follow.
5. **Adjust by handles.** Each part shows its own handles when it is selected:
   - a body: a rod's tip, a box's corners and a disc's rim resize it;
   - a joint: its pin moves where it joins (dropped on another body, it hangs from that one), the arrow at its track's end turns the track, and a stop's square moves the stop;
   - dragging a body itself, selected or not, sets where it starts.

   Hold Ctrl to snap onto other points and the grid.
6. **Try it.** Press **Try**. The mechanism falls under gravity for 3 s, alone, with nothing wired, and then returns to the start. Nothing is recorded. If it stops early, the line under the tools says why.
7. **Choose its ports.** Select the pole's joint: **Ports of pin1** lists its angle, rate and torque. Select the pole: **Loads on rod1** lists its forces and torque. With nothing selected, **Every body's pose** is the pose rows. Tick **On the node** for each port the diagram node should show, such as the cart's slider's position and force or the pole's joint's angle and rate. The sketch tags the ports shown. Then wire them on the diagram: a controller reading the angle, its output into the cart's force.

Hold Shift while drawing to make a body slide along x rather than turn, and Alt to weld it to what it is drawn on. Every drawing, drag, Repeat and Remove is one edit of the model, undone as one: Ctrl+Z (⌘Z), from any pane.

## Example: a chain

Draw one link with **Rod**. Select it, set **×n** to 9 and press **Repeat**:

- nine copies are added, each pinned to the previous one's tip, named `link2` … `link10` with joints `pin2` … `pin10`;
- each copy keeps every column of the original, its start angle included, so give the first link its start before repeating, or set the copies' starts after;
- Repeat makes up to 1000 copies at once, as one edit.

## Headless

An agent writes the rows instead of drawing them ([ADR 0039](../decisions/0039-ai-agent-access.md)), with the same edits behind the same names:

```python
import simsandbox as ss

m = ss.Model()
m.add_block(
    "chain", "mech.planar",
    bodies=[{"name": "link1", "parent": "ground", "joint": "pin1", "kind": "revolute",
             "mass": 0.1, "centre": [0.05, 0], "inertia": 1e-4,
             "shape": "rod", "end": [0.1, 0], "width": 0.01}],
)
m.mass_from_shape("chain", "link1")   # a uniform rod's centre and inertia
m.repeat_body("chain", "link1", 9)    # "chain: repeated link1 9 times: link2 to link10"
m.show("chain", ["pin1_angle", "pin10_angle"])
assert ss.check(m)["ok"]
d = m.definition("chain")             # "sketch", "ports", "show", "graph"
m.save("chain.ssbx.json")
```

A turning joint needs something to turn: a mass off its pin or an inertia. `add_block` refuses a row with neither.

To see it, draw the sketch with names:

```bash
simsandbox render chain.ssbx.json --out chain.png --definition chain
```

`simsandbox explain chain.ssbx.json --definition chain` gives the same JSON as `Model.definition`: the sketch's outlines, joints and handles, each row's ports and the ports shown. Try has no command: run the model (`simsandbox run`) to see it move.

## What it cannot do yet

- **Closed loops:** a rod whose tip lands on another joint is refused, as it would join a body twice ([ADR 0103](../decisions/0103-rigid-body-engine.md) point 5). When loops are built, the joint that closes one will be a row of its own naming the two bodies it joins ([ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md)).
- **Contacts between bodies:** bodies pass through each other; only a joint's stops stop it.
- **Mounting one mechanism on another** defined elsewhere: [Q69](../open-questions.md).
