//! The model graph as the node canvas shows it (ADR 0042, ADR 0043): one
//! level at a time (the model, or a subsystem's inside), with its blocks,
//! subsystem instances and, inside a subsystem, nodes for its inputs and
//! outputs; wires; positions (saved as `at`, or laid out left to right by
//! signal flow); and the edits the canvas makes, as changes to the model
//! file. Shared by the app and headless rendering.

use serde_json::Value;
use simsandbox_core::block::{Causality, Shape};
use simsandbox_core::registry::Registry;
use simsandbox_file::{
    BlockEntry, ConnectionEntry, InputPort, ModelFile, OutputPort, ParamDecl, ParamValue, Subsystem,
};
use std::collections::{BTreeMap, BTreeSet};

/// Node size in canvas units.
pub const NODE_WIDTH: f64 = 170.0;
pub const HEADER: f64 = 40.0;
pub const ROW: f64 = 20.0;
/// A parameter value's row on a node (ADR 0053).
pub const VALUE_ROW: f64 = 16.0;
/// Space between automatically placed nodes.
const GAP_X: f64 = 90.0;
const GAP_Y: f64 = 40.0;

/// Which level of the model a diagram shows: the model's own. (The inside
/// of a used model is shown from its own file or definition, ADR 0068.)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Model,
}

/// One port on a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    pub unit: String,
    pub shape: Shape,
    /// The group its block type gives it (ADR 0109 point 3): what a bundle
    /// of wires is named by.
    pub group: Option<String>,
}

/// What a node stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeKind {
    #[default]
    Block,
    /// A filter on the data layer (ADR 0050): reads recorded data.
    Filter,
    /// A view on the data layer: where data is shown.
    View,
    /// A probe on the data layer (ADR 0062): what is recorded, when, and
    /// the file it writes.
    Probe,
    /// The recorder (ADR 0064): with it, the model can be rewound.
    Recorder,
    /// A use of a model file (ADR 0066): its input blocks as inputs, its
    /// outputs by `block.port`, titled with its clock.
    Use,
}

/// One node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub kind: NodeKind,
    /// The block type, or the subsystem's name; `input` or `output`.
    pub type_name: String,
    pub method: String,
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
    /// Top-left corner in canvas units.
    pub at: [f64; 2],
    /// Whether `at` comes from the file (else it was laid out).
    pub placed: bool,
    /// Why the block cannot be built, if it cannot.
    pub error: Option<String>,
    /// On the data layer: what it reads that has no port on this level
    /// (`t`, parameters, signals inside subsystems), as `slot: signal`.
    pub unreached: Vec<String>,
    /// On the model level: its parameter values (a use's own parameters),
    /// other values first, starting values last; not those set by formulas
    /// (ADR 0053).
    pub values: Vec<NodeValue>,
    /// Its values are shown, below its ports (opened on the canvas).
    pub open: bool,
    /// The block's text settings, such as a conversion's units.
    pub settings: BTreeMap<String, String>,
    /// A used model's ports not shown on its node (ADR 0066 step 4b),
    /// reachable by path from its list: `true` for an input.
    pub reachable: Vec<(bool, Port)>,
    /// What the run says of it now: an activated use held, or how often
    /// it started again (ADR 0088).
    pub status: Option<String>,
    /// It has states or tables (a used model counts as having them).
    pub stateful: bool,
    /// What it does, as the card names it ([`role`]); empty off the model's
    /// blocks.
    pub role: &'static str,
    /// Only its wired ports are drawn (the Structure lens, ADR 0108); the
    /// rest on demand. Set by [`Diagram::fold`].
    pub folded: bool,
    /// Which inputs and which outputs have a wire, as [`Diagram::fold`]
    /// found them.
    pub wired: [Vec<bool>; 2],
    /// Which inputs and outputs the model shows on the node (ADR 0115
    /// point 5): its `show`, else its type's suggestion, and every wired
    /// one. Empty is every port (data-layer nodes, uses).
    pub shown: [Vec<bool>; 2],
    /// What is wrong with it (ADR 0125), and at which of its ports or
    /// parameters; `error` is why it cannot be built.
    pub problems: Vec<(Option<String>, String)>,
    /// Ports a wire names that it does not have, kept so the wire can be
    /// seen and dropped elsewhere.
    pub missing: Vec<(Causality, String)>,
}

/// A parameter value shown on a node.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeValue {
    /// `"block.param"`, or a use's `"use.param"`, as parameter keys go.
    pub key: String,
    pub name: String,
    pub value: f64,
    /// The formula setting it, if one does: shown, not edited.
    pub formula: Option<String>,
    pub unit: String,
    /// A starting value (applies on Restart).
    pub initial: bool,
    /// Inside a subsystem, where the value is every use's default: the
    /// uses that set their own.
    pub overridden: Vec<String>,
    /// Exposed as the model's parameter of this name (ADR 0074): shown
    /// with the model's value, set by each use or study.
    pub exposed: Option<String>,
    /// The signal driving it (ADR 0075), `node.port`: shown instead of a
    /// number; the value is the signal's.
    pub driven: Option<String>,
    /// An input with a default (ADR 0115): a wire may feed it.
    pub input: bool,
}

impl Node {
    /// Whether port `k` on this side is drawn: all are unless folded, then
    /// only the wired ones and those something is wrong at.
    pub fn shows(&self, causality: Causality, k: usize) -> bool {
        let side = match causality {
            Causality::Input => 0,
            Causality::Output => 1,
        };
        let shown = self.shown[side].get(k).copied().unwrap_or(true);
        // Where something is wrong, and what a broken wire could go to.
        let needed = || !self.missing.is_empty() || self.wrong_at(causality, k);
        shown && (!self.folded || self.wired[side].get(k).copied().unwrap_or(false) || needed())
    }

    /// The row port `k` is drawn in, among the ports drawn on its side.
    pub fn row_of(&self, causality: Causality, k: usize) -> Option<usize> {
        self.shows(causality, k)
            .then(|| (0..k).filter(|&j| self.shows(causality, j)).count())
    }

    /// How many ports are drawn on a side.
    pub fn rows_on(&self, causality: Causality) -> usize {
        let n = match causality {
            Causality::Input => self.inputs.len(),
            Causality::Output => self.outputs.len(),
        };
        (0..n).filter(|&k| self.shows(causality, k)).count()
    }

    /// How many ports are not drawn (folded away).
    /// How many of the ports the model shows are folded away (unwired, at
    /// middle zoom); the ports the model does not show are not counted.
    pub fn hidden(&self) -> usize {
        let count = |side: usize, n: usize, c: Causality| {
            (0..n)
                .filter(|&k| self.shown[side].get(k).copied().unwrap_or(true) && !self.shows(c, k))
                .count()
        };
        count(0, self.inputs.len(), Causality::Input)
            + count(1, self.outputs.len(), Causality::Output)
    }

    /// The rows of ports drawn, and below them, on a folded node with
    /// ports folded away, one saying how many.
    pub fn port_rows(&self) -> usize {
        let rows = self
            .rows_on(Causality::Input)
            .max(self.rows_on(Causality::Output));
        if self.folded && self.hidden() > 0 {
            rows + 1
        } else {
            rows.max(1)
        }
    }

    /// The height of the port rows under the header.
    fn ports_height(&self) -> f64 {
        HEADER + ROW * self.port_rows() as f64
    }

    pub fn height(&self) -> f64 {
        let ports = self.ports_height();
        match self.value_rows() {
            0 => ports,
            n => ports + 4.0 + VALUE_ROW * n as f64,
        }
    }

    /// Rows of values drawn: all of them while the node is open, else
    /// the driven ones, which come first (their wires end there, ADR 0075).
    pub fn value_rows(&self) -> usize {
        // Values leave the node (ADR 0115 point 6): they are in the
        // Inspector, the Controls and the Definitions pane.
        0
    }

    /// Where a wire driving value `k` attaches: the left of its row.
    pub fn value_port(&self, k: usize) -> [f64; 2] {
        let [x, y] = self.value_at(k);
        [x, y + VALUE_ROW / 2.0]
    }

    /// Where value row `k` starts (its top), in canvas units.
    pub fn value_at(&self, k: usize) -> [f64; 2] {
        let ports = self.ports_height();
        [self.at[0], self.at[1] + ports + 2.0 + VALUE_ROW * k as f64]
    }

    /// Where a port's wire attaches, in canvas units: in its row, or for
    /// a port folded away, at the side of the header.
    pub fn port_at(&self, causality: Causality, index: usize) -> [f64; 2] {
        let y = match self.row_of(causality, index) {
            Some(row) => self.at[1] + HEADER + ROW * (row as f64 + 0.5),
            None => self.at[1] + HEADER / 2.0,
        };
        match causality {
            Causality::Input => [self.at[0], y],
            Causality::Output => [self.at[0] + NODE_WIDTH, y],
        }
    }

    pub fn ports_on(&self, c: Causality) -> &[Port] {
        match c {
            Causality::Input => &self.inputs,
            Causality::Output => &self.outputs,
        }
    }

    /// Whether it stands for a block that wires name and the model does
    /// not have ([`Diagram::keep_broken`]).
    pub fn gone(&self) -> bool {
        self.type_name == GONE
    }

    /// Whether something is wrong at port `k` of this side.
    pub fn wrong_at(&self, c: Causality, k: usize) -> bool {
        let name = &self.ports_on(c)[k].name;
        self.problems
            .iter()
            .any(|(item, _)| item.as_ref() == Some(name))
            || (self.error.is_none() && self.missing.iter().any(|(mc, m)| *mc == c && m == name))
    }

    /// Why it cannot be built and what else is wrong with it, for its
    /// hover; `None` if nothing is.
    pub fn wrong(&self) -> Option<String> {
        let mut all: Vec<String> = self.error.iter().cloned().collect();
        for (item, m) in &self.problems {
            // Building it says the same, without where.
            if self.error.as_ref().is_some_and(|e| m.contains(e.as_str())) {
                continue;
            }
            all.push(match item {
                Some(i) if !m.contains(i.as_str()) => format!("{i}: {m}"),
                _ => m.clone(),
            });
        }
        (!all.is_empty()).then(|| all.join("\n"))
    }

    /// Whether it is one of the model's blocks or instances (not a port
    /// node), so it can be grouped.
    pub fn is_block(&self) -> bool {
        matches!(self.kind, NodeKind::Block | NodeKind::Use)
    }

    /// Whether it is on the data layer (ADR 0050).
    pub fn is_observer(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::Filter | NodeKind::View | NodeKind::Probe | NodeKind::Recorder
        )
    }
}

/// The type a node has that stands for a block that is not there.
const GONE: &str = "missing";

/// A connection, by node and port index.
#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    pub from: (usize, usize),
    pub to: (usize, usize),
    /// `"node.port"` as the canvas names it.
    pub from_name: String,
    pub to_name: String,
    /// On the data layer: the recorded signal it carries (empty for a
    /// model wire, which carries current values each step).
    pub signal: String,
    /// It drives a parameter (ADR 0075): `to.1` is the value's index in
    /// its node's `values`, not an input.
    pub param: bool,
}

impl Wire {
    /// Whether it reads recorded data (ADR 0050).
    pub fn is_data(&self) -> bool {
        !self.signal.is_empty()
    }

    /// How a selection names it: the input for a model wire (one per
    /// input), the input and signal for a data wire.
    pub fn key(&self) -> String {
        if self.is_data() {
            format!("{}<{}", self.to_name, self.signal)
        } else {
            self.to_name.clone()
        }
    }
}

/// One level of the graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagram {
    pub scope: Scope,
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
    /// Connections that name a block or port that does not exist, from and
    /// to; drawn once [`Diagram::keep_broken`] has given them ends.
    pub dangling: Vec<(String, String)>,
    /// The wires that do not work and why, by [`Wire::key`].
    pub broken: BTreeMap<String, String>,
    /// The inputs whose wires are held over each step, by name
    /// ([`Diagram::mark_held`]).
    pub held: std::collections::BTreeSet<String>,
    /// The models defined in the file (ADR 0068), which can be added like
    /// block types.
    pub subsystems: Vec<String>,
    /// The blocks and models its plugins offer (`sat.sgp4`, ADR 0123),
    /// each with its summary, added the same way.
    pub plugin_offers: Vec<(String, String)>,
    /// The outputs the model offers to models using it: name and
    /// `block.port` (ADR 0066 step 4b).
    pub offered: Vec<(String, String)>,
    /// View types that can be added on the data layer: name and label.
    pub view_types: Vec<(String, String)>,
    /// Data-layer slots that take several signals, as `view:K.slot`.
    pub many: BTreeSet<String>,
    /// Uses expanded in place (ADR 0066 step 4d), outermost first.
    pub outlines: Vec<crate::expand::Outline>,
    /// Nodes pushed aside on screen by an expanded use, by name: what to
    /// take off their place before it is saved.
    pub shifted: BTreeMap<String, [f64; 2]>,
    /// The inside of a used model, open on the canvas: its blocks can offer
    /// outputs to the models using it (ADR 0073).
    pub inside: bool,
    /// What the model exposes (ADR 0074), by node name: `in:block.port`,
    /// `out:block.port` and `par:block.param`, each to the name its users
    /// see.
    pub exposed: BTreeMap<String, String>,
}

/// What a block of a model does, as the card and the Structure lens name
/// it (ADR 0107, ADR 0108): `interaction` (set from outside), `study`,
/// `system` (has states), `controller` (reads a system and drives one),
/// else `formulas`. A used model is a `model`.
pub fn role(
    type_name: &str,
    stateful: bool,
    reads_system: bool,
    drives_system: bool,
) -> &'static str {
    if type_name.starts_with("input.") {
        "interaction"
    } else if type_name == simsandbox_file::STUDY {
        "study"
    } else if stateful {
        "system"
    } else if reads_system && drives_system {
        "controller"
    } else {
        "formulas"
    }
}

/// The role of each block and use of the model's own level, by name, from
/// the file alone (each block built by itself, so a model that cannot run
/// still has them), as its diagram gives them. A used model with states is
/// a `model`, a system for what reads and drives it; one without takes its
/// role from its wiring, as a block does (a grab spring reading the plant
/// and driving it is a `controller`).
pub fn roles(file: &ModelFile, registry: &Registry) -> BTreeMap<String, &'static str> {
    Diagram::new(file, registry)
        .nodes
        .into_iter()
        .filter(|n| n.is_block())
        .map(|n| (n.name, n.role))
        .collect()
}

/// [`roles`], given which blocks have states.
fn roles_of(
    blocks: &[BlockEntry],
    connections: &[ConnectionEntry],
    system: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, &'static str> {
    let node_of = |key: &str| -> String {
        let n = key.split_once('.').map_or(key, |(n, _)| n);
        n.split('/').next().unwrap_or(n).to_string()
    };
    blocks
        .iter()
        .map(|b| {
            // A used model with states is a model of the plant; one without
            // takes its role from its wiring (a controller, formulas).
            if b.is_use() && system(&b.name) {
                return (b.name.clone(), "model");
            }
            let wires = connections.iter().filter(|c| !c.from.starts_with("probe:"));
            let reads = wires
                .clone()
                .any(|c| node_of(&c.to) == b.name && system(&node_of(&c.from)));
            let drives = wires
                .clone()
                .any(|c| node_of(&c.from) == b.name && system(&node_of(&c.to)));
            (
                b.name.clone(),
                role(&b.type_name, system(&b.name), reads, drives),
            )
        })
        .collect()
}

/// "Arrange by role" (the Structure lens, ADR 0108 point 3): a place for
/// each node of this level, as moves a person applies and can undo.
/// Interaction on the left; formulas feeding the plant next; the plant
/// (systems and used models) in the middle; controllers below the plant
/// and left of it, so their loop is drawn as a loop (out of the plant,
/// round underneath, back in), the plant itself by its signal flow; what
/// only reads the plant (formulas,
/// studies) to its right; the data layer last. Controllers start below the
/// plant's header. Within a column nodes keep
/// their order from top to bottom. Without a plant, laid out by signal
/// flow instead. Nodes of expanded uses stay where they are.
pub fn arrange(d: &Diagram, roles: &BTreeMap<String, &'static str>) -> Vec<Edit> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Column {
        Interaction,
        Feed,
        Plant,
        After,
        Data,
    }
    let ours: Vec<usize> = (0..d.nodes.len())
        .filter(|&i| !d.nodes[i].name.contains('/'))
        .collect();
    let role = |i: usize| roles.get(&d.nodes[i].name).copied().unwrap_or("formulas");
    // A used model with states is plant; one without has its wiring's
    // role (ADR 0115).
    let plant = |i: usize| matches!(role(i), "system" | "model");
    let moves = |nodes: &[Node]| -> Vec<Edit> {
        ours.iter()
            .map(|&i| Edit::Move {
                block: nodes[i].name.clone(),
                at: nodes[i].at,
            })
            .collect()
    };
    if !ours.iter().any(|&i| plant(i)) {
        let mut nodes = d.nodes.clone();
        for &i in &ours {
            nodes[i].placed = false;
        }
        layout(&mut nodes, &d.wires);
        return moves(&nodes);
    }
    let feeds_plant = |i: usize| d.wires.iter().any(|w| w.from.0 == i && plant(w.to.0));
    let mut columns: BTreeMap<Column, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for &i in &ours {
        let n = &d.nodes[i];
        let (column, below) = if n.is_observer() && !n.settings.contains_key("feeds") {
            (Column::Data, false)
        } else if n.is_observer() || role(i) == "interaction" {
            (Column::Interaction, false)
        } else if plant(i) {
            (Column::Plant, false)
        } else if role(i) == "controller" {
            (Column::Feed, true)
        } else if role(i) == "formulas" && feeds_plant(i) {
            (Column::Feed, false)
        } else {
            (Column::After, false)
        };
        let entry = columns.entry(column).or_default();
        if below {
            entry.1.push(i);
        } else {
            entry.0.push(i);
        }
    }
    let mut nodes = d.nodes.clone();
    let by_height = |v: &mut Vec<usize>, nodes: &[Node]| {
        v.sort_by(|&a, &b| nodes[a].at[1].total_cmp(&nodes[b].at[1]).then(a.cmp(&b)));
    };
    let stack = |v: &[usize], x: f64, mut y: f64, nodes: &mut [Node]| -> f64 {
        for &i in v {
            nodes[i].at = [x, y];
            y += nodes[i].height() + GAP_Y;
        }
        y
    };
    // Controllers start below the plant's first header, so they are below
    // it whether nodes are drawn whole or as components.
    let plant_bottom = HEADER + GAP_Y;
    let mut x = 0.0;
    for (column, (top, below)) in columns.iter_mut() {
        by_height(top, &nodes);
        by_height(below, &nodes);
        if *column == Column::Plant {
            // The plant by its own signal flow: a chain left to right, a
            // loop's back wire underneath.
            let ranks = flow_ranks(top, &d.wires);
            let width = ranks.iter().max().map_or(0, |r| r + 1);
            for r in 0..width {
                let here: Vec<usize> = top
                    .iter()
                    .zip(&ranks)
                    .filter(|(_, &k)| k == r)
                    .map(|(&i, _)| i)
                    .collect();
                stack(&here, x, 0.0, &mut nodes);
                x += NODE_WIDTH + GAP_X;
            }
            continue;
        }
        let end = stack(top, x, 0.0, &mut nodes);
        stack(below, x, end.max(plant_bottom), &mut nodes);
        x += NODE_WIDTH + GAP_X;
    }
    moves(&nodes)
}

/// For nodes `v` (in this order), each one's column by signal flow among
/// them: the longest chain of wires leading to it, wires that close a loop
/// left out (found depth first in this order).
fn flow_ranks(v: &[usize], wires: &[Wire]) -> Vec<usize> {
    let at = |i: usize| v.iter().position(|&n| n == i);
    let n = v.len();
    let mut succ: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for w in wires {
        if let (Some(a), Some(b)) = (at(w.from.0), at(w.to.0)) {
            if a != b {
                succ[a].insert(b);
            }
        }
    }
    // Depth first: an edge to a node on the stack closes a loop.
    fn visit(a: usize, succ: &[BTreeSet<usize>], state: &mut [u8], keep: &mut Vec<(usize, usize)>) {
        state[a] = 1;
        for &b in &succ[a] {
            match state[b] {
                0 => {
                    keep.push((a, b));
                    visit(b, succ, state, keep);
                }
                2 => keep.push((a, b)),
                _ => {}
            }
        }
        state[a] = 2;
    }
    let (mut state, mut keep) = (vec![0u8; n], Vec::new());
    for a in 0..n {
        if state[a] == 0 {
            visit(a, &succ, &mut state, &mut keep);
        }
    }
    let mut rank = vec![0usize; n];
    for _ in 0..n {
        for &(a, b) in &keep {
            rank[b] = rank[b].max(rank[a] + 1);
        }
    }
    rank
}

/// "Arrange by role" applied to the model's own level of a file: every
/// block and use placed (`at`) as [`arrange`] places it. How many moved.
pub fn arrange_file(file: &mut ModelFile, registry: &Registry) -> Result<usize, String> {
    let d = Diagram::new(file, registry);
    let mut moved = 0;
    for e in arrange(&d, &roles(file, registry)) {
        if let Edit::Move { block, at } = &e {
            if d.node(block).map(|i| d.nodes[i].at) != Some(*at) {
                moved += 1;
            }
            apply(file, registry, &e)?;
        }
    }
    Ok(moved)
}

/// Each node placed as [`arrange`] places it, in place: what a drawing
/// shows before the moves are applied.
pub fn place_arranged(d: &mut Diagram, roles: &BTreeMap<String, &'static str>) {
    for e in arrange(d, roles) {
        if let Edit::Move { block, at } = e {
            if let Some(i) = d.node(&block) {
                d.nodes[i].at = at;
                d.nodes[i].placed = true;
            }
        }
    }
}

/// The wires from one node to another, drawn as one on the Structure
/// lens's components (ADR 0109 point 3, ADR 0108).
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub from: usize,
    pub to: usize,
    /// The wires it holds, by index in [`Diagram::wires`].
    pub wires: Vec<usize>,
    /// What it is named by: the group its outputs share, else the group
    /// its inputs share, else its one wire's ports, else how many.
    pub label: String,
    /// On the data layer (dashed).
    pub data: bool,
}

/// Every wire between the same two nodes, in one direction and on one
/// layer, as one bundle, in the order of their first wires.
pub fn bundles(d: &Diagram) -> Vec<Bundle> {
    let mut out: Vec<Bundle> = Vec::new();
    for (k, w) in d.wires.iter().enumerate() {
        let (from, to, data) = (w.from.0, w.to.0, w.is_data());
        match out
            .iter_mut()
            .find(|b| b.from == from && b.to == to && b.data == data)
        {
            Some(b) => b.wires.push(k),
            None => out.push(Bundle {
                from,
                to,
                wires: vec![k],
                label: String::new(),
                data,
            }),
        }
    }
    for b in &mut out {
        let shared = |groups: Vec<Option<&String>>| -> Option<String> {
            let first = groups.first().copied().flatten()?;
            groups
                .iter()
                .all(|g| *g == Some(first))
                .then(|| first.clone())
        };
        let outputs: Vec<Option<&String>> = b
            .wires
            .iter()
            .map(|&k| {
                let w = &d.wires[k];
                d.nodes[w.from.0]
                    .outputs
                    .get(w.from.1)
                    .and_then(|p| p.group.as_ref())
            })
            .collect();
        let inputs: Vec<Option<&String>> = b
            .wires
            .iter()
            .map(|&k| {
                let w = &d.wires[k];
                (!w.param)
                    .then(|| d.nodes[w.to.0].inputs.get(w.to.1))
                    .flatten()
                    .and_then(|p| p.group.as_ref())
            })
            .collect();
        b.label = shared(outputs)
            .or_else(|| shared(inputs))
            .unwrap_or_else(|| match b.wires.as_slice() {
                [one] => {
                    let w = &d.wires[*one];
                    // `block.port`, or a use's `use/port`.
                    let port =
                        |name: &str| name.rsplit(['.', '/']).next().unwrap_or(name).to_string();
                    let (a, z) = (port(&w.from_name), port(&w.to_name));
                    if a == z {
                        a
                    } else {
                        format!("{a} to {z}")
                    }
                }
                many if many.iter().all(|&k| d.wires[k].param) => {
                    format!("{} drives", many.len())
                }
                many => format!("{} wires", many.len()),
            });
    }
    out
}

/// The blocks and wires of one level.
struct Level<'a> {
    blocks: &'a [BlockEntry],
    connections: &'a [ConnectionEntry],
}

fn level<'a>(file: &'a ModelFile, scope: &Scope) -> Option<Level<'a>> {
    match scope {
        Scope::Model => Some(Level {
            blocks: &file.blocks,
            connections: &file.connections,
        }),
    }
}

impl Diagram {
    /// The model level of a file.
    pub fn new(file: &ModelFile, registry: &Registry) -> Self {
        Self::of(file, &Scope::Model, registry)
    }

    /// One level of a file, each block built alone so one that fails
    /// still shows (with its error and no ports).
    pub fn of(file: &ModelFile, scope: &Scope, registry: &Registry) -> Self {
        // With its plugins' block types (ADR 0123).
        let registry = &*simsandbox_file::packages::types_of(registry, file);
        let Some(l) = level(file, scope) else {
            return Self {
                scope: scope.clone(),
                ..Self::default()
            };
        };
        let mut nodes: Vec<Node> = l
            .blocks
            .iter()
            .map(|b| {
                if b.is_use() {
                    use_node(b, registry, file.folder.as_deref(), 0, l.connections)
                } else {
                    node(b, registry, file.folder.as_deref(), &file.params)
                }
            })
            .collect();
        reveal_wired(&mut nodes, file);
        let index: BTreeMap<String, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.name.clone(), i))
            .collect();
        let find = |key: &str, causality: Causality, nodes: &[Node]| {
            // Inside a use of a model file: the rest of the path is its
            // port (`plant/car.v`, `controller/speed`).
            if let Some((u, rest)) = key.split_once('/') {
                if let Some(&n) = index.get(u).filter(|&&n| nodes[n].kind == NodeKind::Use) {
                    let ports = match causality {
                        Causality::Input => &nodes[n].inputs,
                        Causality::Output => &nodes[n].outputs,
                    };
                    return Some((n, ports.iter().position(|q| q.name == rest)?));
                }
            }
            let (b, p) = key.split_once('.')?;
            let &n = index.get(b)?;
            let ports = match causality {
                Causality::Input => &nodes[n].inputs,
                Causality::Output => &nodes[n].outputs,
            };
            Some((n, ports.iter().position(|q| q.name == p)?))
        };
        // Probes feeding blocks are drawn with the data layer (ADR 0063).
        let links: Vec<(String, String)> = l
            .connections
            .iter()
            .filter(|c| !c.from.starts_with("probe:"))
            .map(|c| (c.from.clone(), c.to.clone()))
            .collect();
        let mut wires = Vec::new();
        let mut dangling = Vec::new();
        for (from, to) in links {
            match (
                find(&from, Causality::Output, &nodes),
                find(&to, Causality::Input, &nodes),
            ) {
                (Some(f), Some(t)) => wires.push(Wire {
                    from: f,
                    to: t,
                    from_name: from,
                    to_name: to,
                    signal: String::new(),
                    param: false,
                }),
                // Into a parameter: it is driven (ADR 0075).
                (Some(f), None) => match value_of(&nodes, &index, &to) {
                    Some(t) => wires.push(Wire {
                        from: f,
                        to: t,
                        from_name: from,
                        to_name: to,
                        signal: String::new(),
                        param: true,
                    }),
                    None => dangling.push((from, to)),
                },
                _ => dangling.push((from, to)),
            }
        }
        drive_values(&mut nodes, &mut wires);
        driven_to_ports(&mut nodes, &mut wires);
        show_wired(&mut nodes, &wires);
        // What each block does (the card's roles, ADR 0108).
        let stateful: BTreeMap<String, bool> =
            nodes.iter().map(|n| (n.name.clone(), n.stateful)).collect();
        let roles = roles_of(l.blocks, l.connections, &|n| {
            stateful.get(n).copied().unwrap_or(false)
        });
        for n in &mut nodes {
            n.role = roles.get(&n.name).copied().unwrap_or("");
        }
        layout(&mut nodes, &wires);
        Self {
            scope: scope.clone(),
            nodes,
            wires,
            dangling,
            held: Default::default(),
            subsystems: file.models.keys().cloned().collect(),
            plugin_offers: plugin_offers(file),
            offered: file
                .outputs
                .iter()
                .map(|o| (o.name.clone(), o.from.clone()))
                .collect(),
            exposed: exposed(file),
            ..Self::default()
        }
    }

    /// Draw the wires that name a port or block that is not there, marked
    /// broken (ADR 0125 point 3): a missing port is added to its node, a
    /// missing block stands beside what it was wired to.
    pub fn keep_broken(&mut self) {
        for (from, to) in std::mem::take(&mut self.dangling) {
            let (Some(a), Some(b)) = (
                self.end(&from, Causality::Output),
                self.end(&to, Causality::Input),
            ) else {
                continue;
            };
            let at = |d: &Self, i: usize, dx: f64| {
                let [x, y] = d.nodes[i].at;
                [x + dx, y]
            };
            let aside = NODE_WIDTH + GAP_X;
            // New ones go beside the other end.
            for (gone, other, dx) in [(a.0, b.0, -aside), (b.0, a.0, aside)] {
                if self.nodes[gone].at == [f64::MAX; 2] {
                    let mut p = match self.nodes[other].at == [f64::MAX; 2] {
                        true => [0.0, 0.0],
                        false => at(self, other, dx),
                    };
                    // Below what stands there.
                    let on = |p: [f64; 2]| {
                        self.nodes.iter().find_map(|n| {
                            let near = (n.at[0] - p[0]).abs() < NODE_WIDTH
                                && n.at[1] < p[1] + 80.0
                                && p[1] < n.at[1] + n.height();
                            near.then(|| n.at[1] + n.height() + GAP_Y)
                        })
                    };
                    while let Some(y) = on(p) {
                        p[1] = y;
                    }
                    self.nodes[gone].at = p;
                }
            }
            let why = [(&from, a, Causality::Output), (&to, b, Causality::Input)]
                .into_iter()
                .filter_map(|(end, (n, k), c)| {
                    let n = &self.nodes[n];
                    let name = &n.ports_on(c)[k].name;
                    let gone = n.missing.iter().any(|(mc, m)| *mc == c && m == name);
                    // Of a block that cannot be built nothing is known.
                    let unknown = n.error.is_some() && !n.gone();
                    (gone && !unknown).then(|| match c {
                        Causality::Output => format!("there is no output {end}"),
                        Causality::Input => format!("there is no input {end}"),
                    })
                })
                .collect::<Vec<_>>();
            let wire = Wire {
                from: a,
                to: b,
                from_name: from,
                to_name: to,
                signal: String::new(),
                param: false,
            };
            if !why.is_empty() {
                self.broken.insert(wire.key(), why.join("; "));
            }
            self.wires.push(wire);
        }
        show_wired(&mut self.nodes, &self.wires);
        // What a wire of it could go to instead.
        for n in self.nodes.iter_mut().filter(|n| !n.missing.is_empty()) {
            n.shown.iter_mut().flatten().for_each(|s| *s = true);
        }
    }

    /// The node and port `key` names, added if they are not there.
    fn end(&mut self, key: &str, c: Causality) -> Option<(usize, usize)> {
        let used = key.split_once('/').and_then(|(u, rest)| {
            let n = self
                .node(u)
                .filter(|&n| self.nodes[n].kind == NodeKind::Use);
            n.map(|n| (n, rest))
        });
        let (n, port) = match used {
            Some(end) => end,
            None => {
                let (b, p) = key.split_once(['.', '/'])?;
                let n = self.node(b).unwrap_or_else(|| {
                    self.nodes.push(Node {
                        name: b.to_string(),
                        type_name: GONE.into(),
                        error: Some(format!(
                            "There is no block '{b}': wires name it. Drop them on another \
                             block, or delete this to remove them"
                        )),
                        at: [f64::MAX; 2],
                        ..Default::default()
                    });
                    self.nodes.len() - 1
                });
                (n, p)
            }
        };
        let node = &mut self.nodes[n];
        if let Some(k) = node.ports_on(c).iter().position(|p| p.name == port) {
            return Some((n, k));
        }
        node.missing.push((c, port.to_string()));
        let (ports, shown) = match c {
            Causality::Input => (&mut node.inputs, &mut node.shown[0]),
            Causality::Output => (&mut node.outputs, &mut node.shown[1]),
        };
        ports.push(Port {
            name: port.to_string(),
            unit: String::new(),
            shape: Shape::Scalar,
            group: None,
        });
        if !shown.is_empty() {
            shown.push(true);
        }
        Some((n, ports.len() - 1))
    }

    /// Give blocks that cannot be built the ports `last` says they had, by
    /// name: inputs and outputs. Call it before [`Diagram::keep_broken`].
    pub fn keep_ports(&mut self, last: &dyn Fn(&str) -> Option<[Vec<Port>; 2]>) {
        for n in &mut self.nodes {
            if n.error.is_none() || !n.inputs.is_empty() || !n.outputs.is_empty() {
                continue;
            }
            if let Some([inputs, outputs]) = last(&n.name) {
                n.shown = [vec![true; inputs.len()], vec![true; outputs.len()]];
                (n.inputs, n.outputs) = (inputs, outputs);
            }
        }
    }

    /// Mark `problems` where they are, seen from the model at `path`
    /// (empty for the model itself): on their node, port or wire; one
    /// inside a used model on its use.
    pub fn mark_problems(&mut self, path: &[String], problems: &[crate::problems::Problem]) {
        use crate::problems::At;
        for p in problems {
            let Some(rest) = p.inside.strip_prefix(path) else {
                continue;
            };
            // Inside a use drawn as a node: marked there; drawn expanded in
            // place, its nodes and wires are named by path.
            let closed = (1..=rest.len()).find_map(|k| Some((k, self.node(&rest[..k].join("/"))?)));
            if let Some((k, n)) = closed {
                let said = format!("Inside: {}", p.within(path.len() + k));
                self.nodes[n].problems.push((None, said));
                continue;
            }
            let full = |name: &str| match rest {
                [] => name.to_string(),
                _ => format!("{}/{name}", rest.join("/")),
            };
            match &p.at {
                At::Model => {}
                At::Block { name, item } => {
                    if let Some(n) = self.node(&full(name)) {
                        self.nodes[n]
                            .problems
                            .push((item.clone(), p.message.clone()));
                    }
                }
                At::Wire { from, to } => {
                    let same =
                        |a: &str, b: &str| a.replacen('/', ".", 1) == b.replacen('/', ".", 1);
                    let keys: Vec<String> = self
                        .wires
                        .iter()
                        .filter(|w| same(&w.from_name, from) && same(&w.to_name, to))
                        .map(Wire::key)
                        .collect();
                    for key in keys {
                        self.broken.insert(key, p.message.clone());
                    }
                }
            }
        }
        for n in &mut self.nodes {
            for (item, _) in &n.problems {
                let side = [(0, &n.inputs), (1, &n.outputs)];
                for (s, ports) in side {
                    let k = ports.iter().position(|p| Some(&p.name) == item.as_ref());
                    if let Some(shown) = k.and_then(|k| n.shown[s].get_mut(k)) {
                        *shown = true;
                    }
                }
            }
        }
    }

    /// The canvas area the nodes cover: `[min_x, min_y, max_x, max_y]`.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        self.bounds_at(false)
    }

    /// Fold the model's blocks and uses to their wired ports (the
    /// Structure lens, ADR 0108), except the nodes `unfold` names, which
    /// show all of theirs. Data-layer nodes always show theirs.
    pub fn fold(&mut self, unfold: impl Fn(&str) -> bool) {
        for n in &mut self.nodes {
            n.wired = [vec![false; n.inputs.len()], vec![false; n.outputs.len()]];
        }
        for w in &self.wires {
            if let Some(o) = self.nodes[w.from.0].wired[1].get_mut(w.from.1) {
                *o = true;
            }
            if !w.param {
                if let Some(i) = self.nodes[w.to.0].wired[0].get_mut(w.to.1) {
                    *i = true;
                }
            }
        }
        for n in &mut self.nodes {
            n.folded = n.is_block() && !unfold(&n.name);
        }
        // What the data layer reads is shown too.
        show_wired(&mut self.nodes, &self.wires);
    }

    /// [`Diagram::bounds`], with nodes drawn as their headers if `compact`
    /// (the Structure lens's components).
    pub fn bounds_at(&self, compact: bool) -> Option<[f64; 4]> {
        let height = |n: &Node| if compact { HEADER } else { n.height() };
        let mut it = self.nodes.iter();
        let first = it.next()?;
        let mut b = [
            first.at[0],
            first.at[1],
            first.at[0] + NODE_WIDTH,
            first.at[1] + height(first),
        ];
        for n in it {
            b[0] = b[0].min(n.at[0]);
            b[1] = b[1].min(n.at[1]);
            b[2] = b[2].max(n.at[0] + NODE_WIDTH);
            b[3] = b[3].max(n.at[1] + height(n));
        }
        Some(b)
    }

    pub fn node(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == name)
    }

    /// Whether node `i`'s ports and parameters can be exposed (ADR 0074):
    /// a block at any level, the top level included (so the model open can
    /// be used elsewhere), inside a model open or expanded in place.
    pub fn exposable(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        n.kind == NodeKind::Block && n.type_name != simsandbox_file::STUDY
    }

    /// The name node `i`'s port or parameter is exposed as, if it is:
    /// `kind` is `in`, `out` or `par`.
    pub fn exposed_as(&self, i: usize, kind: &str, item: &str) -> Option<&str> {
        self.exposed
            .get(&format!("{kind}:{}.{item}", self.nodes[i].name))
            .map(String::as_str)
    }

    /// The edit that exposes node `i`'s port or parameter, or hides it if
    /// it is exposed (ADR 0074).
    pub fn toggle_exposed(&self, i: usize, kind: &str, item: &str) -> Edit {
        let at = format!("{}.{item}", self.nodes[i].name);
        let shown = self.exposed_as(i, kind, item).is_some();
        match (kind, shown) {
            ("in", false) => Edit::ExposeInput { input: at },
            ("in", true) => Edit::HideInput { input: at },
            ("out", false) => Edit::DeclareOutput {
                name: String::new(),
                from: at,
            },
            ("out", true) => Edit::HideOutput { from: at },
            (_, false) => Edit::ExposeParam {
                block: self.nodes[i].name.clone(),
                param: item.to_string(),
            },
            (_, true) => Edit::HideParam {
                block: self.nodes[i].name.clone(),
                param: item.to_string(),
            },
        }
    }
}

fn ports(spec: &simsandbox_core::block::BlockSpec, c: Causality) -> Vec<Port> {
    spec.ports
        .iter()
        .filter(|p| p.causality == c)
        .map(|p| Port {
            name: p.name.clone(),
            unit: p.unit.to_string(),
            shape: p.shape,
            group: p.group.clone(),
        })
        .collect()
}

fn build(
    b: &BlockEntry,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Result<Box<dyn simsandbox_core::block::Block>, String> {
    let config = b.config(folder);
    registry
        .build(&b.type_name, &b.name, &config)
        .map_err(|e| e.to_string())
}

/// Show on a used model's node the ports something reaches by path
/// (ADR 0066 step 4b): wires and links into and out of it, what probes
/// record, what views and filters read.
fn reveal_wired(nodes: &mut [Node], file: &ModelFile) {
    let mut ends: Vec<(bool, String)> = Vec::new();
    for c in &file.connections {
        let from = c
            .from
            .strip_prefix("probe:")
            .and_then(|r| r.split_once('.'))
            .map_or(c.from.as_str(), |(_, s)| s);
        ends.push((false, from.to_string()));
        ends.push((true, c.to.clone()));
    }
    for p in &file.controls.probes {
        ends.extend(p.record.iter().map(|r| (false, r.clone())));
    }
    for v in &file.controls.views {
        for b in v.bind.values() {
            ends.extend(b.signals().into_iter().map(|s| (false, s)));
        }
    }
    for f in &file.controls.filters {
        ends.extend(
            crate::observers::filter_reads(f)
                .into_iter()
                .map(|s| (false, s)),
        );
    }
    for (input, end) in ends {
        let Some((u, rest)) = end.split_once('/') else {
            continue;
        };
        let Some(n) = nodes
            .iter_mut()
            .find(|n| n.kind == NodeKind::Use && n.name == u)
        else {
            continue;
        };
        let shown = if input { &n.inputs } else { &n.outputs };
        if shown.iter().any(|p| p.name == rest)
            || (!input
                && n.settings
                    .iter()
                    .any(|(k, v)| k.starts_with("output.") && v == rest))
        {
            continue;
        }
        if let Some(k) = n
            .reachable
            .iter()
            .position(|(i, p)| *i == input && p.name == rest)
        {
            let (_, port) = n.reachable.remove(k);
            if input {
                n.inputs.push(port);
            } else {
                n.outputs.push(port);
            }
        }
    }
}

/// A use of a model file (ADR 0066): read from `folder` (or the thread's,
/// `in_folder`); its input blocks are its inputs, the outputs of its
/// blocks and of the uses inside it (`engine/x.y`) its outputs. Shown
/// with its clock; an error if the file cannot be read.
fn use_node(
    b: &BlockEntry,
    registry: &Registry,
    folder: Option<&std::path::Path>,
    depth: usize,
    connections: &[ConnectionEntry],
) -> Node {
    use simsandbox_file::{compose, UseClock};
    let wired = compose::wired(connections, &b.name);
    let fed = compose::fed(connections, &b.name);
    let file_name = match (&b.file, &b.model) {
        (Some(f), _) => f.clone(),
        // A plugin's model by its name alone (`sat.tracking`).
        (None, Some(m)) if b.definition_name().is_none() => m.clone(),
        (None, Some(m)) => format!("model {m}"),
        (None, None) => String::new(),
    };
    let mut n = Node {
        name: b.name.clone(),
        kind: NodeKind::Use,
        type_name: file_name.clone(),
        method: String::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        at: b.canvas.unwrap_or_default(),
        placed: b.canvas.is_some(),
        error: None,
        unreached: Vec::new(),
        values: Vec::new(),
        open: false,
        reachable: Vec::new(),
        status: None,
        settings: Default::default(),
        stateful: true,
        ..Default::default()
    };
    let folder = folder
        .map(std::path::Path::to_path_buf)
        .or_else(simsandbox_core::reading::current_folder);
    // As the run reads it: edited files and replacements (ADR 0066 4c).
    let read = simsandbox_file::compose::used_model(b, folder.as_deref());
    let (mut model, inner_folder) = match read {
        Ok((m, _, inner)) if depth < 8 => (m, inner),
        Ok(_) => {
            n.error = Some("model files used too deeply (or using themselves)".into());
            return n;
        }
        Err(e) => {
            n.error = Some(e);
            return n;
        }
    };
    // Its own plugins' types, under its own names for them.
    let registry =
        &*simsandbox_file::packages::types(registry, &model.plugins, inner_folder.as_deref());
    // Its exposed inputs are ports, as input blocks are (ADR 0074); so
    // are its activation signals (ADR 0088).
    // Those first, the mode beside `activate`.
    simsandbox_file::compose::expose_inputs(&mut model);
    for (name, on) in [("restart", b.restart), ("activate", b.activate.is_some())] {
        if on {
            model.blocks.insert(
                0,
                BlockEntry {
                    name: name.into(),
                    type_name: simsandbox_eq::input::VALUE.into(),
                    ..Default::default()
                },
            );
        }
    }
    if let Some(mode) = &b.activate {
        n.settings.insert("activate".into(), mode.clone());
    }
    let mut has_states = false;
    let mut reads_t = false;
    // Every input and output it has, by path; the node shows its
    // interface and keeps the rest reachable (ADR 0066 step 4b).
    let mut all_inputs: Vec<Port> = Vec::new();
    let mut all_outputs: Vec<Port> = Vec::new();
    let mut own_inputs: Vec<Port> = Vec::new();
    for e in &model.blocks {
        if e.is_use() {
            let folder = inner_folder.as_deref();
            let inner = use_node(e, registry, folder, depth + 1, &model.connections);
            has_states |= !inner.method.contains("new data");
            let prefixed = |p: Port| Port {
                name: format!("{}/{}", e.name, p.name),
                ..p
            };
            all_inputs.extend(inner.inputs.into_iter().map(prefixed));
            all_outputs.extend(inner.outputs.into_iter().map(prefixed));
            for (input, p) in inner.reachable {
                if input {
                    all_inputs.push(prefixed(p));
                } else {
                    all_outputs.push(prefixed(p));
                }
            }
            continue;
        }
        if e.type_name == simsandbox_eq::input::VALUE {
            // An input block is an input; its own `y` is not an output.
            let unit = e.settings.get("unit").cloned().unwrap_or_default();
            own_inputs.push(Port {
                name: e.name.clone(),
                unit,
                shape: Shape::Scalar,
                group: None,
            });
            continue;
        }
        let ports: Vec<Port> = {
            match build(e, registry, inner_folder.as_deref()) {
                Ok(block) => {
                    let spec = block.spec();
                    has_states |= !spec.states.is_empty() || !spec.tables.is_empty();
                    reads_t |= spec.reads_t();
                    ports(spec, Causality::Output)
                }
                Err(_) => Vec::new(),
            }
        };
        all_outputs.extend(ports.into_iter().map(|p| Port {
            name: format!("{}.{}", e.name, p.name),
            ..p
        }));
    }
    // Declared outputs, shaped like what they stand for.
    let declared: Vec<Port> = model
        .outputs
        .iter()
        .map(|o| {
            let source = all_outputs.iter().find(|p| p.name == o.from);
            Port {
                name: o.name.clone(),
                unit: source.map(|p| p.unit.clone()).unwrap_or_default(),
                shape: source.map_or(Shape::Scalar, |p| p.shape),
                group: None,
            }
        })
        .collect();
    // The values of this use: its model's declared parameters, as this
    // use sets them; those a formula sets are not listed (ADR 0068).
    for (name, decl) in &model.params {
        let value = match b.params.get(name) {
            Some(simsandbox_file::ParamValue::Formula(_)) => continue,
            Some(simsandbox_file::ParamValue::Number(x)) => *x,
            None => decl.value,
        };
        n.values.push(NodeValue {
            key: format!("{}.{name}", b.name),
            name: name.clone(),
            value,
            formula: None,
            unit: decl.unit.clone(),
            initial: false,
            overridden: Vec::new(),
            exposed: None,
            driven: None,
            input: false,
        });
    }
    // What each declared output shows, so a signal named by it is drawn
    // from that port (`car1/car.v` from `v`).
    for o in &model.outputs {
        n.settings
            .insert(format!("output.{}", o.name), o.from.clone());
    }
    n.inputs = own_inputs;
    // A signal a declared output shows is reached by that name only
    // (ADR 0073).
    let shown: Vec<&str> = model.outputs.iter().map(|o| o.from.as_str()).collect();
    n.reachable = all_inputs
        .into_iter()
        .map(|p| (true, p))
        .chain(
            all_outputs
                .into_iter()
                .filter(|p| !shown.contains(&p.name.as_str()))
                .map(|p| (false, p)),
        )
        .collect();
    n.outputs = declared;
    n.method = match &b.clock {
        Some(UseClock::Step(dt)) => format!("every {dt} s"),
        Some(UseClock::Shared) => "shared clock".into(),
        Some(UseClock::Times(t)) => format!("at {} listed times", t.len()),
        // ADR 0068: wired and with no step of its own, it shares.
        None if wired && !model.run.dt_written => "shared clock".into(),
        // Formulas of the time nothing feeds (ADR 0124).
        None if has_states || (reads_t && !fed) => format!("every {} s", model.run.dt),
        None => "on new data".into(),
    };
    // A used model without states (a law, a spring) takes its role from
    // its wiring, as a block does (ADR 0115).
    n.stateful = has_states;
    n
}

/// The value a wire into `to` drives (ADR 0075): `block.param`, or a
/// used model's `use/param`; node and value index.
fn value_of(nodes: &[Node], index: &BTreeMap<String, usize>, to: &str) -> Option<(usize, usize)> {
    let (n, param) = match to.split_once('/') {
        Some((u, p)) if !p.contains(['.', '/']) => (*index.get(u)?, p),
        _ => {
            let (b, p) = to.split_once('.')?;
            (*index.get(b)?, p)
        }
    };
    let k = nodes[n].values.iter().position(|v| v.name == param)?;
    Some((n, k))
}

/// A wire into a value (a used model's declared parameter acting as its
/// input, ADR 0115) ends at an input port of that name, added to the node,
/// since values are not drawn.
fn driven_to_ports(nodes: &mut [Node], wires: &mut [Wire]) {
    for w in wires.iter_mut().filter(|w| w.param) {
        let n = &mut nodes[w.to.0];
        let Some(v) = n.values.get(w.to.1).cloned() else {
            continue;
        };
        let k = match n.inputs.iter().position(|p| p.name == v.name) {
            Some(k) => k,
            None => {
                n.inputs.push(Port {
                    name: v.name.clone(),
                    unit: v.unit.clone(),
                    shape: Shape::Scalar,
                    group: None,
                });
                if !n.shown[0].is_empty() {
                    n.shown[0].push(true);
                }
                n.inputs.len() - 1
            }
        };
        w.to.1 = k;
        w.param = false;
    }
}

/// Every wired port is shown, whatever the model says (ADR 0115 point 5).
fn show_wired(nodes: &mut [Node], wires: &[Wire]) {
    for w in wires {
        if let Some(s) = nodes[w.from.0].shown[1].get_mut(w.from.1) {
            *s = true;
        }
        if !w.param {
            if let Some(s) = nodes[w.to.0].shown[0].get_mut(w.to.1) {
                *s = true;
            }
        }
    }
}

/// Mark the values wires drive and list them first on their nodes, so a
/// closed node still shows where its wires end; wires follow the values.
pub(crate) fn drive_values(nodes: &mut [Node], wires: &mut [Wire]) {
    for w in wires.iter().filter(|w| w.param) {
        if let Some(v) = nodes[w.to.0].values.get_mut(w.to.1) {
            v.driven = Some(w.from_name.clone());
        }
    }
    for (i, n) in nodes.iter_mut().enumerate() {
        if n.values.iter().all(|v| v.driven.is_none()) {
            continue;
        }
        let before: Vec<String> = n.values.iter().map(|v| v.name.clone()).collect();
        n.values.sort_by_key(|v| v.driven.is_none());
        for w in wires.iter_mut().filter(|w| w.param && w.to.0 == i) {
            let name = &before[w.to.1];
            w.to.1 = n.values.iter().position(|v| &v.name == name).unwrap_or(0);
        }
    }
}

/// What `file` exposes to its users (ADR 0074), as [`Diagram::exposed`]
/// lists it.
fn exposed(file: &ModelFile) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for i in &file.inputs {
        for t in &i.to {
            out.insert(format!("in:{t}"), i.name.clone());
        }
    }
    for o in &file.outputs {
        out.insert(format!("out:{}", o.from), o.name.clone());
    }
    for b in &file.blocks {
        for (p, v) in &b.params {
            if let ParamValue::Formula(f) = v {
                if file.params.contains_key(f.trim()) {
                    out.insert(format!("par:{}.{p}", b.name), f.trim().to_string());
                }
            }
        }
    }
    out
}

fn node(
    b: &BlockEntry,
    registry: &Registry,
    folder: Option<&std::path::Path>,
    declared: &BTreeMap<String, simsandbox_file::ParamDecl>,
) -> Node {
    let mut method = b.method.name.clone();
    let mut values = Vec::new();
    let mut stateful = false;
    let mut shown = [Vec::new(), Vec::new()];
    // A plugin's block whose code cannot be had still shows what its
    // manifest says (ADR 0123 point 3).
    let built = build(b, registry, folder);
    let offered = registry
        .info(&b.type_name)
        .and_then(|i| i.plugin.as_ref())
        .and_then(|p| p.spec.as_ref());
    let (spec, error) = match (&built, offered) {
        (Ok(block), _) => (Some(block.spec()), None),
        (Err(e), s) => (s, Some(e.clone())),
    };
    let (mut inputs, outputs) = match spec {
        Some(spec) => {
            stateful = !spec.states.is_empty() || !spec.tables.is_empty();
            if let (true, Ok(block)) = (method.is_empty(), &built) {
                method = block.method().name.clone();
            }
            // Its parameters as the file gives them, else their defaults.
            for p in &spec.params {
                let (value, exposed) = match b.params.get(&p.name) {
                    Some(ParamValue::Number(v)) => (*v, None),
                    // Exposed as the model's parameter: its value.
                    Some(ParamValue::Formula(f)) => match declared.get(f.trim()) {
                        Some(d) => (d.value, Some(f.trim().to_string())),
                        // Set by a formula: not listed.
                        None => continue,
                    },
                    None => (p.default, None),
                };
                values.push(NodeValue {
                    key: format!("{}.{}", b.name, p.name),
                    name: p.name.clone(),
                    value,
                    formula: None,
                    unit: unit_text(&p.unit),
                    initial: p.initial_condition(),
                    overridden: Vec::new(),
                    exposed,
                    driven: None,
                    input: p.input || b.inputs.contains(&p.name),
                });
            }
            values.sort_by_key(|v| v.initial);
            // Its inputs with defaults are input ports (ADR 0115), after
            // its own; they are not values.
            let made = |name: &str| b.inputs.iter().any(|i| i == name);
            values.retain(|v| {
                !spec
                    .params
                    .iter()
                    .any(|p| p.name == v.name && (p.input || made(&p.name)))
            });
            let mut inputs = ports(spec, Causality::Input);
            let mut shown_in: Vec<bool> = spec.inputs().map(|p| p.shown).collect();
            for p in spec.params.iter().filter(|p| p.input || made(&p.name)) {
                inputs.push(Port {
                    name: p.name.clone(),
                    unit: unit_text(&p.unit),
                    shape: Shape::Scalar,
                    group: None,
                });
                shown_in.push(p.shown || made(&p.name));
            }
            let outputs = ports(spec, Causality::Output);
            let mut shown_out: Vec<bool> = spec.outputs().map(|p| p.shown).collect();
            // What the model shows, where it says (ADR 0115 point 5).
            if !b.show.is_empty() {
                for (k, p) in inputs.iter().enumerate() {
                    shown_in[k] = b.show.contains(&p.name);
                }
                for (k, p) in outputs.iter().enumerate() {
                    shown_out[k] = b.show.contains(&p.name);
                }
            }
            shown = [shown_in, shown_out];
            (inputs, outputs)
        }
        None => (Vec::new(), Vec::new()),
    };
    // An activated study's `activate` first, its mode beside it (ADR 0088).
    let mut settings = b.settings.clone();
    if let Some(mode) = &b.activate {
        if let Some(k) = inputs.iter().position(|p| p.name == "activate") {
            let port = inputs.remove(k);
            inputs.insert(0, port);
            if k < shown[0].len() {
                let s = shown[0].remove(k);
                shown[0].insert(0, s);
            }
        }
        settings.insert("activate".into(), mode.clone());
    }
    // A conversion says what it converts (ADR 0045).
    if let (Some(from), Some(to)) = (b.settings.get("from"), b.settings.get("to")) {
        method = format!("{from} to {to}");
    }
    // A study says what it studies and how many runs it makes (ADR 0070).
    if b.type_name == crate::study::STUDY {
        let what = b.model.as_deref().or(b.file.as_deref()).unwrap_or("?");
        method = match outputs.first() {
            Some(p) => format!("of {what} · {} runs", p.shape.len()),
            None => format!("of {what}"),
        };
    }
    Node {
        name: b.name.clone(),
        kind: NodeKind::Block,
        type_name: b.type_name.clone(),
        method,
        inputs,
        outputs,
        at: b.canvas.unwrap_or_default(),
        placed: b.canvas.is_some(),
        error,
        unreached: Vec::new(),
        values,
        open: false,
        reachable: Vec::new(),
        status: None,
        settings,
        stateful,
        shown,
        ..Default::default()
    }
}

/// A unit as nodes show it: none for dimensionless.
fn unit_text(u: &simsandbox_core::units::Unit) -> String {
    if *u == simsandbox_core::units::Unit::DIMENSIONLESS {
        String::new()
    } else {
        u.to_string()
    }
}

impl Diagram {
    /// Say on each activated use's node what the run says of it now
    /// (ADR 0088): `held`, or how often it started again. `activations`
    /// are by path, as [`crate::session::Session::activations`] gives
    /// them.
    pub fn live_activations(&mut self, activations: &[(String, bool, u64)]) {
        if self.scope != Scope::Model {
            return;
        }
        for n in &mut self.nodes {
            n.status = activations
                .iter()
                .find(|(name, ..)| *name == n.name)
                .and_then(|&(_, held, starts)| match (held, starts) {
                    (true, _) => Some("held".to_string()),
                    (false, 0) => None,
                    (false, 1) => Some("started again once".to_string()),
                    (false, k) => Some(format!("started again {k} times")),
                });
        }
    }

    /// Show these current values (as the inspector lists them, ADR 0053)
    /// on the model level's nodes in place of the file's.
    pub fn live_values(&mut self, rows: &[crate::session::ParamRow]) {
        if self.scope != Scope::Model {
            return;
        }
        // Wires into values follow them by name (ADR 0075).
        let names: Vec<(usize, String)> = self
            .wires
            .iter()
            .map(|w| match self.nodes[w.to.0].values.get(w.to.1) {
                Some(v) if w.param => (w.to.0, v.name.clone()),
                _ => (usize::MAX, String::new()),
            })
            .collect();
        for n in self.nodes.iter_mut().filter(|n| n.is_block()) {
            // Values formulas set are not listed, but for exposed and
            // driven ones.
            n.values.retain(|v| {
                v.exposed.is_some()
                    || v.driven.is_some()
                    || rows
                        .iter()
                        .find(|r| r.key == v.key)
                        .is_none_or(|r| r.formula.is_none())
            });
            for v in &mut n.values {
                let key = v.exposed.as_ref().unwrap_or(&v.key);
                if let Some(r) = rows.iter().find(|r| &r.key == key) {
                    v.value = r.value;
                }
            }
        }
        for (w, (node, name)) in self.wires.iter_mut().zip(names) {
            if node != usize::MAX {
                w.to.1 = self.nodes[node]
                    .values
                    .iter()
                    .position(|v| v.name == name)
                    .unwrap_or(0);
            }
        }
    }
}

/// Place nodes without a saved position: in columns by the longest chain
/// of wires leading to them (wires that close a loop are ignored), each
/// column ordered by where its sources sit. If some nodes are placed,
/// the new ones go to the right of them.
fn layout(nodes: &mut [Node], wires: &[Wire]) {
    let n = nodes.len();
    if nodes.iter().all(|n| n.placed) {
        return;
    }
    // Edges between distinct nodes, without those closing a cycle (found
    // by depth-first search in file order).
    let mut succ: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for w in wires {
        if w.from.0 != w.to.0 {
            succ[w.from.0].insert(w.to.0);
        }
    }
    let mut state = vec![0u8; n]; // 0 new, 1 on the stack, 2 done
    let mut forward: Vec<Vec<usize>> = vec![Vec::new(); n];
    fn visit(v: usize, succ: &[BTreeSet<usize>], state: &mut [u8], forward: &mut [Vec<usize>]) {
        state[v] = 1;
        for &w in &succ[v] {
            match state[w] {
                0 => {
                    forward[v].push(w);
                    visit(w, succ, state, forward);
                }
                2 => forward[v].push(w),
                _ => {} // closes a loop
            }
        }
        state[v] = 2;
    }
    for v in 0..n {
        if state[v] == 0 {
            visit(v, &succ, &mut state, &mut forward);
        }
    }
    // Longest path layering over the acyclic edges.
    let mut column = vec![0usize; n];
    let mut changed = true;
    while changed {
        changed = false;
        for v in 0..n {
            for &w in &forward[v] {
                if column[w] < column[v] + 1 {
                    column[w] = column[v] + 1;
                    changed = true;
                }
            }
        }
    }
    let columns = column.iter().max().map_or(0, |c| c + 1);
    let mut rank = vec![0.0f64; n];
    let left = nodes
        .iter()
        .filter(|n| n.placed)
        .map(|n| n.at[0] + NODE_WIDTH + GAP_X)
        .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
        .unwrap_or(0.0);
    let top = nodes
        .iter()
        .filter(|n| n.placed)
        .map(|n| n.at[1])
        .fold(None, |m: Option<f64>, y| Some(m.map_or(y, |m| m.min(y))))
        .unwrap_or(0.0);
    for c in 0..columns {
        let mut members: Vec<usize> = (0..n).filter(|&v| column[v] == c).collect();
        // Order by the mean rank of sources in earlier columns, then file
        // order.
        let key = |v: usize| {
            let src: Vec<f64> = (0..n)
                .filter(|&u| forward[u].contains(&v))
                .map(|u| rank[u])
                .collect();
            if src.is_empty() {
                v as f64
            } else {
                src.iter().sum::<f64>() / src.len() as f64
            }
        };
        members.sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
        let mut y = top;
        for (k, &v) in members.iter().enumerate() {
            rank[v] = k as f64;
            if !nodes[v].placed {
                nodes[v].at = [left + c as f64 * (NODE_WIDTH + GAP_X), y];
                y += nodes[v].height() + GAP_Y;
            }
        }
    }
}

/// A change the canvas makes to the model, at one level.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Only the layout: never restarts the run. Also moves port nodes.
    Move { block: String, at: [f64; 2] },
    /// A registered type or one of the file's subsystems.
    Add { type_name: String, at: [f64; 2] },
    /// A use of a model file (ADR 0066), named after it, on its own clock;
    /// the path is kept relative to the model's folder when inside it.
    AddUse { file: String, at: [f64; 2] },
    /// List the plugin package in this folder (a full path, or found from
    /// the model's) under a short name made from its own (ADR 0123).
    AddPlugin { folder: String },
    /// A block, or a port node (removing the port).
    Delete { block: String },
    /// Copies of these blocks or uses, with their values and the wires
    /// among them, beside the originals (ADR 0069); edited apart after.
    Duplicate { blocks: Vec<String> },
    /// A study block beside a used model, of the same model (ADR 0070):
    /// a grid of 20 points over its first parameter, its inputs fed as
    /// the use's are.
    Study { block: String },
    /// Study the whole model open (ADR 0071): its blocks move into a new
    /// definition used in their place ("Make model"), with a study of it
    /// beside the use ("Study this model").
    StudyModel,
    /// A study's `sample` (ADR 0070), as JSON.
    SetSample { block: String, sample: String },
    /// When a study runs or a used model acts (ADR 0088): a mode (`rise`,
    /// `fall`, `change`, `while`), or none. Without one, its `activate`
    /// input and the wire into it go.
    SetActivate { block: String, mode: Option<String> },
    /// Whether a used model has a `restart` input (ADR 0088); without one,
    /// the wire into it goes too.
    SetRestart { block: String, on: bool },
    /// A strategy driving a study (ADR 0078 point 7, "Search…"): the
    /// strategy as JSON (`crate::strategies::Strategy`), written by
    /// `crate::strategies::write`.
    Search { study: String, strategy: String },
    /// A block, or a port node (renaming the port).
    Rename { from: String, to: String },
    /// `"node.port"` to `"node.port"`; replaces whatever fed the input.
    Connect { from: String, to: String },
    /// Remove the wire into this input.
    Disconnect { to: String },
    /// Move these blocks into a new model defined in the file and use it
    /// in their place (ADR 0068): crossing wires become its input blocks
    /// and declared outputs.
    GroupModel { blocks: Vec<String> },
    /// Offer an output to models using this one (ADR 0066 step 4b): a
    /// declared output `name` showing `from` (`block.port`).
    DeclareOutput { name: String, from: String },
    /// Stop offering `from` (`block.port`) to models using this one
    /// (ADR 0074): the declared outputs showing it go.
    HideOutput { from: String },
    /// Expose a block's parameter as the model's (ADR 0074): a declared
    /// parameter of its name with its value and unit, which the block's
    /// parameter is then set to.
    ExposeParam { block: String, param: String },
    /// Stop exposing it: the block keeps the value, the declaration goes
    /// when nothing else reads it.
    HideParam { block: String, param: String },
    /// Expose a block's input (`block.port`) as the model's input (ADR
    /// 0074): a signal its users wire.
    ExposeInput { input: String },
    /// Stop exposing the block input `block.port`.
    HideInput { input: String },
    /// Stop offering the declared output `name`.
    RemoveOutput { name: String },
    /// What reads `signal` inside a used model by path (`car1/car.v`)
    /// reads an output that model offers instead (`car1/v`), offered now
    /// if it was not (ADR 0110 point 4). For a model defined in the file.
    OfferAsOutput { signal: String },
    /// A value inside a use of a model defined in the file (`car1/car.c`)
    /// becomes a parameter that model declares, settable per use; what set
    /// it by path at this level (the schedule, pinned controls) sets that
    /// (ADR 0110 point 6, ADR 0112 point 4).
    ExposeInside { key: String },
    /// A value inside a use of a model defined in the file, changed in
    /// that model: for every use (ADR 0110 point 6).
    SetInside { key: String, value: f64 },
    /// A view file's templates and views added to the model's (ADR 0113
    /// point 8): `text` is the view file.
    AddViews { text: String },
    /// Rename a model defined in the file (ADR 0068): its uses follow.
    RenameModel { from: String, to: String },
    /// A typed-equation block's equations, one per line (ADR 0017): the
    /// parameters it no longer has are dropped, and its method follows
    /// its kind.
    SetEquations {
        block: String,
        equations: Vec<String>,
    },
    /// Data layer (ADR 0050): show the signal an output carries in a
    /// view's slot (`to` is `view:K.slot`), added to the slot's signals if
    /// it takes several (`many`), else in place of its signal.
    Bind {
        from: String,
        to: String,
        many: bool,
    },
    /// Data layer: stop a filter or view input reading a signal.
    Unbind { to: String, signal: String },
    /// Data layer: a new expression filter.
    AddFilter { at: [f64; 2] },
    /// Data layer: a new view of a type (bound from its first preset when
    /// the app shows it).
    AddView { type_name: String, at: [f64; 2] },
    /// Data layer: whether a filter with inputs from probes runs whenever
    /// one of them records (`any`), or where their times pair (ADR 0063).
    SetFilterWhen { filter: String, any: bool },
    /// Data layer: add the recorder, so the model can be rewound (ADR 0064).
    AddRecorder { at: [f64; 2] },
    /// Data layer: the recorder's settings.
    SetRecorder {
        recorder: simsandbox_file::RecorderEntry,
    },
    /// Data layer: a new probe recording nothing yet (ADR 0062).
    AddProbe { at: [f64; 2] },
    /// Data layer: a probe's settings (what, when, how long, its file),
    /// replacing the probe of the same name.
    SetProbe { probe: simsandbox_file::ProbeEntry },
    /// Turn an expression filter into a formula block, so it can feed the
    /// model (ADR 0032).
    Promote { filter: String },
    /// Promote a filter and connect its block to a model input.
    PromoteConnect { filter: String, to: String },
    /// A block's parameter value, written in the file (for a block not yet
    /// in the running model; running values change without an edit).
    SetParam {
        block: String,
        param: String,
        value: f64,
    },
    /// A block's parameter set by a formula of the declared parameters in
    /// scope (ADR 0043, ADR 0056).
    SetFormula {
        block: String,
        param: String,
        formula: String,
    },
    /// Declare a parameter of the model itself, for formulas to read
    /// (ADR 0056).
    DeclareParam {
        name: String,
        value: f64,
        unit: String,
    },
    /// Remove a declared parameter of the model.
    RemoveParam { name: String },
    /// A mechanism's rows and settings (ADR 0105), with bodies and joints
    /// renamed old to new (`renames`): the ports and parameters their
    /// names make follow, and wires, parameter values, settings and views
    /// with them; wires to ports that no longer exist go.
    SetMechanism {
        block: String,
        bodies: Vec<serde_json::Map<String, Value>>,
        settings: BTreeMap<String, String>,
        renames: Vec<(String, String)>,
    },
    /// A uniform body's mass properties from its shape (ADR 0116 point 2),
    /// written once into its row: the centre of mass, the moment of inertia
    /// and, given a density per area of the plane (kg/m²), the mass. Values
    /// set beside the rows for those numbers go, so the row's are used.
    MassFromShape {
        block: String,
        body: String,
        density: Option<f64>,
    },
    /// A handle of a mechanism's sketch dragged to a point in the world
    /// (ADR 0116 point 4): the column it changes written into its row, as
    /// one [`Edit::SetMechanism`]. Values set beside the rows for that
    /// column go, so the row's are used. The sketch is made from the file:
    /// its rows and the numbers its `params` set.
    SketchDrag {
        block: String,
        handle: simsandbox_mech::sketch::Handle,
        to: [f64; 2],
    },
    /// A body drawn in a mechanism's sketch (ADR 0116 point 5): a new row
    /// joined where the drag started, as one [`Edit::SetMechanism`]. The
    /// sketch is made from the file, as for [`Edit::SketchDrag`].
    SketchDraw {
        block: String,
        draw: simsandbox_mech::drawing::Draw,
    },
    /// Repeat ×n (ADR 0116 point 7): `n` copies of a mechanism's body, each
    /// hanging from the one before.
    RepeatBody {
        block: String,
        body: String,
        n: usize,
    },
    /// A mechanism's body removed (ADR 0116 point 5): with the bodies
    /// hanging from it (`children`), or with them hung from its parent.
    RemoveBody {
        block: String,
        body: String,
        children: bool,
    },
    /// A person reviewed what an agent made (ADR 0107): the block's mark
    /// and those of the wires into it are cleared; an empty `block` is
    /// the model's own mark.
    Review { block: String },
    /// A block's text setting, such as a conversion's `from` or `to` unit
    /// (ADR 0045).
    SetSetting {
        block: String,
        key: String,
        text: String,
    },
    /// "Make it an input" (ADR 0115 point 4): the parameter `block.param`
    /// becomes an input with its value as default; in typed equations its
    /// `param` line becomes `input`, else it is listed in `inputs`.
    MakeInput { key: String },
    /// "Make it a parameter": the reverse, refused while a wire feeds it.
    MakeParameter { key: String },
    /// What names `block`'s port `from`, which is gone, names `to` instead:
    /// wires, filters, views, probes, outputs (ADR 0125 point 7).
    MovePort {
        block: String,
        from: String,
        to: String,
    },
    /// Put a conversion between these units in the wire from `from` to `to`
    /// (ADR 0125 point 7).
    Convert {
        from: String,
        to: String,
        units: [String; 2],
    },
    /// Give the input `to` a value: a new input block `name`, in `unit`
    /// (ADR 0125 point 7).
    Feed {
        to: String,
        name: String,
        unit: String,
    },
    /// The ports block `block`'s node shows (ADR 0115 point 5): its `show`.
    /// Empty shows what its type suggests. Only the layout: never restarts
    /// the run.
    ShowPorts { block: String, ports: Vec<String> },
}

impl Edit {
    /// The block whose content a person changes with this edit, whose
    /// agent mark it then clears (ADR 0107); `None` for edits that only
    /// place, wire or remove.
    pub fn edited_block(&self) -> Option<&str> {
        match self {
            Edit::SetParam { block, .. }
            | Edit::SetEquations { block, .. }
            | Edit::SetMechanism { block, .. }
            | Edit::MassFromShape { block, .. }
            | Edit::SketchDrag { block, .. }
            | Edit::SketchDraw { block, .. }
            | Edit::RemoveBody { block, .. }
            | Edit::RepeatBody { block, .. }
            | Edit::SetSetting { block, .. }
            | Edit::SetActivate { block, .. }
            | Edit::SetRestart { block, .. } => Some(block),
            Edit::Rename { to, .. } => Some(to),
            _ => None,
        }
    }

    /// Whether the edit changes the model (and so rebuilds and restarts).
    pub fn changes_model(&self) -> bool {
        !matches!(self, Edit::Move { .. } | Edit::ShowPorts { .. }) && !self.data_only()
    }

    /// Whether the edit changes only filters and views, which apply to the
    /// running model without a restart (ADR 0050).
    pub fn data_only(&self) -> bool {
        let observer = crate::observers::is_observer;
        let node = |key: &str| key.split_once('.').map_or(key, |(n, _)| n).to_string();
        match self {
            Edit::Bind { .. }
            | Edit::Unbind { .. }
            | Edit::AddFilter { .. }
            | Edit::AddView { .. }
            | Edit::AddProbe { .. }
            | Edit::SetProbe { .. }
            | Edit::SetFilterWhen { .. }
            | Edit::AddRecorder { .. }
            | Edit::SetRecorder { .. } => true,
            Edit::Connect { to, .. } | Edit::Disconnect { to } => observer(&node(to)),
            Edit::Delete { block } => observer(block),
            Edit::Rename { from, .. } => observer(from),
            _ => false,
        }
    }
}

/// Apply an edit at the model level; see [`apply_in`].
pub fn apply(file: &mut ModelFile, registry: &Registry, edit: &Edit) -> Result<String, String> {
    apply_in(file, &Scope::Model, registry, edit)
}

/// Apply an edit at one level of a model file. Returns a note for the
/// log. The file may still fail to load (e.g. a wire between mismatched
/// units); loading reports that.
pub fn apply_in(
    file: &mut ModelFile,
    scope: &Scope,
    registry: &Registry,
    edit: &Edit,
) -> Result<String, String> {
    let registry = &*simsandbox_file::packages::types_of(registry, file);
    let note = apply_in_level(file, scope, registry, edit)?;
    // A study names its model by `model`: found again (ADR 0070).
    if matches!(
        edit,
        Edit::Study { .. } | Edit::StudyModel | Edit::SetSetting { .. } | Edit::Duplicate { .. }
    ) {
        file.resolve_models().map_err(|e| e.to_string())?;
    }
    Ok(note)
}

fn apply_in_level(
    file: &mut ModelFile,
    scope: &Scope,
    registry: &Registry,
    edit: &Edit,
) -> Result<String, String> {
    if let Edit::AddPlugin { folder } = edit {
        return add_plugin(file, folder);
    }
    if let Edit::AddUse { file: path, at } = edit {
        return add_use(file, scope, path, *at);
    }
    match edit {
        Edit::MovePort { block, from, to } => {
            return crate::offers::move_port(file, block, from, to)
        }
        Edit::Convert { from, to, units } => {
            return crate::offers::convert(file, registry, (from, to), units)
        }
        Edit::Feed { to, name, unit } => {
            return crate::offers::feed(file, registry, to, name, unit)
        }
        _ => {}
    }
    // Wires to and from used models (ADR 0066 step 4c).
    if *scope == Scope::Model {
        match edit {
            Edit::Connect { from, to }
                if use_end(file, from).is_some() || use_end(file, to).is_some() =>
            {
                return connect_uses(file, scope, registry, from, to);
            }
            Edit::Disconnect { to } if use_end(file, to).is_some() => {
                let to = use_end(file, to).expect("checked");
                return disconnect_use(file, &to);
            }
            _ => {}
        }
    }
    if let Some(result) = crate::observers::apply(file, scope, registry, edit) {
        return result;
    }
    match edit {
        Edit::DeclareOutput { name, from } => return declare_output(file, name, from),
        Edit::ExposeParam { block, param } => return expose_param(file, registry, block, param),
        Edit::OfferAsOutput { signal } => return offer_as_output(file, signal),
        Edit::ExposeInside { key } => return expose_inside(file, registry, key),
        Edit::SetInside { key, value } => return set_inside(file, key, *value),
        Edit::AddViews { text } => return add_views(file, text),
        Edit::HideParam { block, param } => return hide_param(file, block, param),
        Edit::ExposeInput { input } => return expose_input(file, registry, input),
        Edit::HideInput { input } => {
            let before: usize = file.inputs.iter().map(|i| i.to.len()).sum();
            for i in &mut file.inputs {
                i.to.retain(|t| t != input);
            }
            file.inputs.retain(|i| !i.to.is_empty());
            let after: usize = file.inputs.iter().map(|i| i.to.len()).sum();
            return if after < before {
                Ok(format!("{input} is no longer an input of the model"))
            } else {
                Err(format!("{input} is not an input of the model"))
            };
        }
        Edit::HideOutput { from } => {
            let before = file.outputs.len();
            file.outputs.retain(|o| &o.from != from);
            return if file.outputs.len() < before {
                Ok(format!("{from} is no longer an output of the model"))
            } else {
                Err(format!("{from} is not an output of the model"))
            };
        }
        Edit::RemoveOutput { name } => {
            let before = file.outputs.len();
            file.outputs.retain(|o| &o.name != name);
            return if file.outputs.len() < before {
                Ok(format!("No longer offers {name}"))
            } else {
                Err(format!("it offers no output '{name}'"))
            };
        }
        Edit::RenameModel { from, to } => return rename_model(file, from, to),
        _ => {}
    }
    if let Edit::GroupModel { blocks } = edit {
        return group_model(file, scope, blocks);
    }
    if let Edit::StudyModel = edit {
        return study_model(file, scope, registry);
    }
    if let Edit::Search { study, strategy } = edit {
        if *scope != Scope::Model {
            return Err(
                "a strategy drives a study of the model open, not inside a subsystem".into(),
            );
        }
        let spec: crate::strategies::Strategy =
            serde_json::from_str(strategy).map_err(|e| e.to_string())?;
        return crate::strategies::write(file, registry, Some(study), &spec);
    }
    match edit {
        Edit::DeclareParam { name, value, unit } => {
            let name = name.trim();
            if !simsandbox_file::subsystems::valid_name(name) || simsandbox_expr::is_reserved(name)
            {
                return Err(format!(
                    "'{name}': a parameter's name is letters, digits and '_', not a function \
                     or 'pi'"
                ));
            }
            if file.params.contains_key(name) {
                return Err(format!("the model already has a parameter '{name}'"));
            }
            if !value.is_finite() {
                return Err(format!("{name}: the value must be a finite number"));
            }
            file.params.insert(
                name.to_string(),
                ParamDecl {
                    value: *value,
                    unit: unit.trim().to_string(),
                    description: String::new(),
                    range: None,
                },
            );
            return Ok(format!("Declared the parameter {name}"));
        }
        Edit::RemoveParam { name } => {
            file.params
                .remove(name)
                .ok_or_else(|| format!("the model has no parameter '{name}'"))?;
            file.controls.params.remove(name);
            return Ok(format!("Removed the parameter {name}"));
        }
        _ => {}
    }
    // Which nodes are open follows renames and deletions (ADR 0055).
    let open = |file: &mut ModelFile| match edit {
        Edit::Delete { block } => {
            let key = crate::diagram_paint::open_key(scope, block);
            file.controls.open.retain(|k| *k != key);
        }
        Edit::Rename { from, to } => {
            let key = crate::diagram_paint::open_key(scope, from);
            for k in &mut file.controls.open {
                if *k == key {
                    *k = crate::diagram_paint::open_key(scope, to);
                }
            }
        }
        _ => {}
    };
    let result = apply_level(file, scope, registry, edit);
    if result.is_ok() {
        open(file);
    }
    result
}

/// [`apply_in`] for edits within one level.
fn apply_level(
    file: &mut ModelFile,
    scope: &Scope,
    registry: &Registry,
    edit: &Edit,
) -> Result<String, String> {
    match scope {
        Scope::Model => {
            let mut def = Subsystem {
                blocks: std::mem::take(&mut file.blocks),
                connections: std::mem::take(&mut file.connections),
                ..Subsystem::default()
            };
            // A mechanism's names before its rows change (ADR 0105).
            let names = match edit {
                Edit::SetMechanism { block, .. } => def
                    .blocks
                    .iter()
                    .find(|b| b.name == *block)
                    .map(|b| mechanism_names(registry, b, edit)),
                _ => None,
            };
            let result = edit_level(&mut def, file, registry, edit);
            file.blocks = def.blocks;
            file.connections = def.connections;
            let note = result?;
            // References outside the level: sweeps, controls, groups.
            match edit {
                Edit::Delete { block } => forget_block(file, block),
                Edit::Rename { from, to } => rename_refs_in_file(file, from, to)?,
                Edit::SetMechanism { .. } => {
                    if let Some(names) = &names {
                        rename_keys_in_file(file, names)?;
                    }
                }
                Edit::Review { block } if block.is_empty() => file.agent = false,
                _ => {}
            }
            Ok(note)
        }
    }
}

/// What a study of `model` can vary (ADR 0070): its declared parameters,
/// then each block parameter (`car.m`), with a range around its value (the
/// declared or suggested range where there is one) and whether it is an
/// initial condition. Input blocks are the study's inputs, not listed.
pub fn study_parameters(
    model: &ModelFile,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Vec<(String, [f64; 2], bool)> {
    let around = |v: f64| {
        if v == 0.0 {
            [0.0, 1.0]
        } else {
            let [a, b] = [v / 2.0, v * 2.0];
            [a.min(b), a.max(b)]
        }
    };
    let registry = &*simsandbox_file::packages::types(registry, &model.plugins, folder);
    let mut out: Vec<(String, [f64; 2], bool)> = model
        .params
        .iter()
        .map(|(k, d)| (k.clone(), d.range.unwrap_or_else(|| around(d.value)), false))
        .collect();
    for b in &model.blocks {
        if b.is_use() || b.type_name == simsandbox_eq::input::VALUE {
            continue;
        }
        let Ok(block) = registry.build(&b.type_name, &b.name, &b.config(folder)) else {
            continue;
        };
        for p in &block.spec().params {
            let value = match b.params.get(&p.name) {
                Some(ParamValue::Number(v)) => *v,
                _ => p.default,
            };
            let range = if p.suggested_min < p.suggested_max && !b.params.contains_key(&p.name) {
                [p.suggested_min, p.suggested_max]
            } else {
                around(value)
            };
            out.push((
                format!("{}.{}", b.name, p.name),
                range,
                p.initial_condition(),
            ));
        }
    }
    out
}

/// The parameter "Study this model" varies first: the first declared
/// parameter, else the first block parameter that is not an initial
/// condition.
fn study_parameter(
    model: &ModelFile,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Option<(String, [f64; 2])> {
    let all = study_parameters(model, registry, folder);
    let declared = model.params.len();
    all.iter()
        .enumerate()
        .find(|(k, (_, _, ic))| *k < declared || !ic)
        .map(|(_, (key, range, _))| (key.clone(), *range))
}

/// Edit one level's blocks and wires.
fn edit_level(
    l: &mut Subsystem,
    file: &ModelFile,
    registry: &Registry,
    edit: &Edit,
) -> Result<String, String> {
    let has = |l: &Subsystem, name: &str| l.blocks.iter().any(|b| b.name == name);
    let port_of = |node: &str| -> Option<(bool, String)> {
        let (kind, rest) = node.split_once(':')?;
        Some((kind == "in", rest.to_string()))
    };
    match edit {
        Edit::SetParam {
            block,
            param,
            value,
        } => {
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .ok_or_else(|| format!("no block '{block}'"))?;
            b.params.insert(param.clone(), ParamValue::Number(*value));
            Ok(format!(
                "{block}.{param} is now {}",
                crate::diagram_paint::format_number(*value)
            ))
        }
        Edit::SetFormula {
            block,
            param,
            formula,
        } => {
            let formula = formula.trim().trim_start_matches('=').trim();
            if formula.is_empty() {
                return Err("an empty formula: type a number or '= expression'".into());
            }
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .ok_or_else(|| format!("no block '{block}'"))?;
            b.params
                .insert(param.clone(), ParamValue::Formula(formula.to_string()));
            Ok(format!("{block}.{param} = {formula}"))
        }
        Edit::SetSample { block, sample } => {
            let parsed: simsandbox_file::Sampling =
                serde_json::from_str(sample).map_err(|e| format!("{block}'s sample: {e}"))?;
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block && b.type_name == simsandbox_file::STUDY)
                .ok_or_else(|| format!("no study '{block}'"))?;
            b.sample = Some(parsed);
            Ok(format!("{block}: sample changed"))
        }
        Edit::SetActivate { block, mode } => {
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block && (b.type_name == simsandbox_file::STUDY || b.is_use()))
                .ok_or_else(|| format!("no study or used model '{block}'"))?;
            b.activate.clone_from(mode);
            if mode.is_none() {
                // A study's input, or a used model's (a path).
                let ports = [format!("{block}.activate"), format!("{block}/activate")];
                l.connections.retain(|c| !ports.contains(&c.to));
            }
            Ok(match mode {
                Some(m) => format!("{block} runs on its activate input ({m})"),
                None => format!("{block} runs when its inputs change"),
            })
        }
        Edit::SetRestart { block, on } => {
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block && b.is_use())
                .ok_or_else(|| format!("no used model '{block}'"))?;
            b.restart = *on;
            if !on {
                let port = format!("{block}/restart");
                l.connections.retain(|c| c.to != port);
            }
            Ok(if *on {
                format!("{block} starts again when its restart input rises")
            } else {
                format!("{block} has no restart input")
            })
        }
        Edit::MakeInput { key } => make_input(l, key),
        Edit::MakeParameter { key } => make_parameter(l, key),
        Edit::ShowPorts { block, ports } => {
            let entry = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .ok_or_else(|| format!("no block '{block}'"))?;
            entry.show.clone_from(ports);
            Ok(String::new())
        }
        Edit::Review { block } => {
            if block.is_empty() {
                return Ok("Reviewed the model".into());
            }
            // Not at this level (a block inside a use): nothing to clear.
            let Some(entry) = l.blocks.iter_mut().find(|b| b.name == *block) else {
                return Ok(String::new());
            };
            entry.agent = false;
            let prefix = format!("{block}.");
            for c in l
                .connections
                .iter_mut()
                .filter(|c| c.to.starts_with(&prefix))
            {
                c.agent = false;
            }
            Ok(format!("Reviewed {block}"))
        }
        Edit::SetMechanism {
            block,
            bodies,
            settings,
            renames,
        } => {
            let entry = l
                .blocks
                .iter()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let names = mechanism_names(registry, entry, edit);
            let renamed = |key: &str| names.iter().find(|(k, _)| k == key).map(|(_, n)| n.clone());
            let entry = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .expect("found above");
            entry.bodies.clone_from(bodies);
            entry.settings.clone_from(settings);
            // The settings list bodies and joints by name.
            for list in entry.settings.values_mut() {
                let words: Vec<String> = list
                    .split([',', ' '])
                    .filter(|w| !w.is_empty())
                    .map(|w| {
                        renames
                            .iter()
                            .find(|(o, _)| o == w)
                            .map_or(w.to_string(), |(_, n)| n.clone())
                    })
                    .collect();
                *list = words.join(", ");
            }
            entry.settings.retain(|_, v| !v.is_empty());
            // Parameter values set beside the rows follow their names.
            let params = std::mem::take(&mut entry.params);
            for (k, v) in params {
                match renamed(&format!("{block}.{k}")) {
                    Some(Some(n)) => {
                        let n = n.split_once('.').map_or(n.as_str(), |(_, p)| p).to_string();
                        entry.params.insert(n, v);
                    }
                    Some(None) => {}
                    None => {
                        entry.params.insert(k, v);
                    }
                }
            }
            // Wires follow the ports; those to ports that went, go.
            l.connections.retain_mut(|c| {
                for end in [&mut c.from, &mut c.to] {
                    match renamed(end) {
                        Some(Some(n)) => *end = n,
                        Some(None) => return false,
                        None => {}
                    }
                }
                true
            });
            Ok(format!("Changed the bodies of {block}"))
        }
        Edit::MassFromShape {
            block,
            body,
            density,
        } => {
            let entry = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let mut bodies = entry.bodies.clone();
            let row = bodies
                .iter_mut()
                .find(|r| r.get("name").and_then(Value::as_str) == Some(body.as_str()))
                .ok_or_else(|| format!("{block} has no body '{body}'"))?;
            let note = simsandbox_mech::rows::mass_from_shape(row, *density)?;
            for col in ["mass", "inertia", "centre_x", "centre_y"] {
                entry.params.remove(&format!("{body}_{col}"));
            }
            let set = Edit::SetMechanism {
                block: block.clone(),
                bodies,
                settings: entry.settings.clone(),
                renames: Vec::new(),
            };
            edit_level(l, file, registry, &set)?;
            Ok(format!("{block}: {note}"))
        }
        Edit::SketchDrag { block, handle, to } => {
            let entry = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let numbers = entry.params.clone();
            let sketch = crate::definition::sketch(block, &entry.bodies, |name| {
                numbers.get(name).and_then(|v| v.number())
            })?;
            let mut bodies = entry.bodies.clone();
            let dragged = sketch.drag(&mut bodies, *handle, *to)?;
            for p in &dragged.params {
                entry.params.remove(p);
            }
            let set = Edit::SetMechanism {
                block: block.clone(),
                bodies,
                settings: entry.settings.clone(),
                renames: Vec::new(),
            };
            edit_level(l, file, registry, &set)?;
            Ok(format!("{block}: {}", dragged.note))
        }
        Edit::SketchDraw { block, draw } => {
            let entry = l
                .blocks
                .iter()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let numbers = entry.params.clone();
            let sketch = crate::definition::sketch(block, &entry.bodies, |name| {
                numbers.get(name).and_then(|v| v.number())
            })?;
            let mut bodies = entry.bodies.clone();
            let drawn = sketch.draw(&mut bodies, draw)?;
            let set = Edit::SetMechanism {
                block: block.clone(),
                bodies,
                settings: entry.settings.clone(),
                renames: Vec::new(),
            };
            edit_level(l, file, registry, &set)?;
            Ok(format!("{block}: {}", drawn.note))
        }
        Edit::RemoveBody {
            block,
            body,
            children,
        } => {
            let entry = l
                .blocks
                .iter()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let mut bodies = entry.bodies.clone();
            let row = bodies
                .iter()
                .position(|r| r.get("name").and_then(Value::as_str) == Some(body.as_str()))
                .ok_or_else(|| format!("{block} has no body '{body}'"))?;
            let note = simsandbox_mech::drawing::remove(&mut bodies, row, *children)?;
            let set = Edit::SetMechanism {
                block: block.clone(),
                bodies,
                settings: entry.settings.clone(),
                renames: Vec::new(),
            };
            edit_level(l, file, registry, &set)?;
            Ok(format!("{block}: {note}"))
        }
        Edit::RepeatBody { block, body, n } => {
            let entry = l
                .blocks
                .iter()
                .find(|b| b.name == *block)
                .filter(|b| b.type_name.starts_with("mech."))
                .ok_or_else(|| format!("no mechanism '{block}'"))?;
            let mut bodies = entry.bodies.clone();
            let row = bodies
                .iter()
                .position(|r| r.get("name").and_then(Value::as_str) == Some(body.as_str()))
                .ok_or_else(|| format!("{block} has no body '{body}'"))?;
            let note = simsandbox_mech::drawing::repeat(&mut bodies, row, *n)?;
            let set = Edit::SetMechanism {
                block: block.clone(),
                bodies,
                settings: entry.settings.clone(),
                renames: Vec::new(),
            };
            edit_level(l, file, registry, &set)?;
            Ok(format!("{block}: {note}"))
        }
        Edit::SetSetting { block, key, text } => {
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.name == *block)
                .ok_or_else(|| format!("no block '{block}'"))?;
            if text.trim().is_empty() {
                b.settings.remove(key);
                return Ok(format!("{block}: {key} cleared"));
            }
            b.settings.insert(key.clone(), text.trim().to_string());
            Ok(format!("{block}: {key} is now {}", text.trim()))
        }
        Edit::Move { block, at } => {
            let at = Some(at.map(tidy));
            match port_of(block) {
                Some((true, p)) => {
                    let q = l
                        .inputs
                        .iter_mut()
                        .find(|q| q.name == p)
                        .ok_or("no such input")?;
                    q.canvas = at;
                }
                Some((false, p)) => {
                    let q = l
                        .outputs
                        .iter_mut()
                        .find(|q| q.name == p)
                        .ok_or("no such output")?;
                    q.canvas = at;
                }
                None => {
                    let b = l
                        .blocks
                        .iter_mut()
                        .find(|b| &b.name == block)
                        .ok_or_else(|| format!("no block '{block}'"))?;
                    b.canvas = at;
                }
            }
            Ok(String::new())
        }
        Edit::SetEquations { block, equations } => {
            let entry = l
                .blocks
                .iter_mut()
                .find(|b| &b.name == block)
                .ok_or_else(|| format!("no block '{block}'"))?;
            // Files the equations start from are read from the thread's
            // folder: the app applies edits in the model's.
            let set = match simsandbox_eq::EquationSet::parse(block, equations) {
                Ok(set) => set,
                // A mistake is kept as typed (ADR 0125): the model does
                // not load until it is put right, and what the block had
                // is there when it is.
                Err(_) => {
                    entry.equations.clone_from(equations);
                    return Ok(format!("Changed the equations of {block}"));
                }
            };
            let keep: Vec<String> = simsandbox_eq::OdeSystem::spec(&set)
                .params
                .iter()
                .map(|p| p.name.clone())
                .collect();
            entry.equations.clone_from(equations);
            entry.params.retain(|name, _| keep.contains(name));
            let method = entry.method.name.as_str();
            let compatible = match set.kind() {
                simsandbox_eq::Kind::Continuous => !matches!(method, "iterate" | "evaluate"),
                simsandbox_eq::Kind::Map => method == "iterate",
                simsandbox_eq::Kind::Formulas => method == "evaluate",
            };
            if !compatible {
                entry.method = set.kind().default_method().into();
            }
            Ok(format!("Changed the equations of {block}"))
        }
        Edit::Study { block } => {
            let u = l
                .blocks
                .iter()
                .find(|b| &b.name == block)
                .filter(|b| b.is_use())
                .cloned()
                .ok_or_else(|| format!("'{block}' is not a used model"))?;
            let (model, _, inner) =
                simsandbox_file::compose::used_model(&u, file.folder.as_deref())?;
            let (key, range) = study_parameter(&model, registry, inner.as_deref())
                .ok_or_else(|| format!("{block}'s model has no parameter to vary"))?;
            let base = format!("{block}_study");
            let name = if has(l, &base) {
                free_name(&format!("{base}_"), |n| has(l, n))
            } else {
                base
            };

            let sample: simsandbox_file::Sampling = serde_json::from_value(serde_json::json!({
                "design": "grid", "params": [{"param": key, "range": range, "points": 20}]}))
            .map_err(|e| e.to_string())?;
            // Its inputs fed as the use's input blocks are.
            let fed: Vec<ConnectionEntry> = l
                .connections
                .iter()
                .filter_map(|c| {
                    let input = c.to.strip_prefix(&format!("{block}/"))?;
                    (!input.contains(['/', '.']) && format!("{input}.y") != key).then(|| {
                        ConnectionEntry {
                            from: c.from.clone(),
                            to: format!("{name}.{input}"),
                            agent: false,
                        }
                    })
                })
                .collect();
            l.blocks.push(BlockEntry {
                name: name.clone(),
                type_name: simsandbox_file::STUDY.into(),
                // The same model, named as the use names it.
                model: u.model.clone(),
                file: u.file.clone(),
                package: u.package.clone(),
                sample: Some(sample),
                // The use's values of its model's parameters (ADR 0074).
                params: u.params.clone(),
                canvas: u.canvas.map(|[x, y]| [x + 260.0, y]),
                ..Default::default()
            });
            l.connections.extend(fed);
            Ok(format!(
                "Added {name}, a study of {block}'s model over {key}"
            ))
        }
        Edit::Duplicate { blocks } => {
            let mut renamed: BTreeMap<String, String> = BTreeMap::new();
            for name in blocks {
                let entry = l
                    .blocks
                    .iter()
                    .find(|b| &b.name == name)
                    .cloned()
                    .ok_or_else(|| format!("no block '{name}'"))?;
                // `car1` → `car2`, or the next number free.
                let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
                let stem = if stem.is_empty() { name.as_str() } else { stem };
                let new = free_name(stem, |n| has(l, n) || renamed.values().any(|r| r == n));
                let mut copy = entry;
                copy.name.clone_from(&new);
                copy.canvas = copy.canvas.map(|[x, y]| [x + 40.0, y + 60.0]);
                l.blocks.push(copy);
                renamed.insert(name.clone(), new);
            }
            // Wires among the copied, copied too; a copy's input fed from
            // outside them is fed as its original's (an input has no
            // default, ADR 0074).
            let end = |e: &str| -> Option<String> {
                let i = e.find(['.', '/'])?;
                renamed.get(&e[..i]).map(|n| format!("{n}{}", &e[i..]))
            };
            let copies: Vec<ConnectionEntry> = l
                .connections
                .iter()
                .filter_map(|c| {
                    Some(ConnectionEntry {
                        to: end(&c.to)?,
                        from: end(&c.from).unwrap_or_else(|| c.from.clone()),
                        agent: false,
                    })
                })
                .collect();
            l.connections.extend(copies);
            // A copy of a use keeps its original's clock, wired or not.
            for (orig, new) in &renamed {
                let shared = l.blocks.iter().find(|b| &b.name == orig).is_some_and(|b| {
                    b.is_use()
                        && simsandbox_file::compose::runs_shared(
                            b,
                            file.folder.as_deref(),
                            simsandbox_file::compose::wired(&l.connections, orig),
                        )
                });
                let wired = simsandbox_file::compose::wired(&l.connections, new);
                if let Some(c) = l.blocks.iter_mut().find(|b| &b.name == new) {
                    if shared && !wired && c.clock.is_none() {
                        c.clock = Some(simsandbox_file::UseClock::Shared);
                    }
                }
            }
            let names: Vec<&str> = renamed.values().map(String::as_str).collect();
            Ok(format!("Duplicated as {}", names.join(", ")))
        }
        Edit::Add { type_name, at } => {
            // A model defined in the file is added as a use of it
            // (ADR 0068), and so is a plugin's (ADR 0123).
            let package = simsandbox_file::packages::split(type_name)
                .filter(|_| registry.info(type_name).is_none())
                .and_then(|(alias, _)| file.plugins.get(alias));
            let entry = if package.is_some() || file.models.contains_key(type_name) {
                let base = type_name
                    .rsplit('.')
                    .next()
                    .unwrap_or(type_name)
                    .to_lowercase();
                let name = free_name(&base, |n| has(l, n));
                BlockEntry {
                    name,
                    model: Some(type_name.clone()),
                    package: package.cloned(),
                    canvas: Some(at.map(tidy)),
                    ..Default::default()
                }
            } else {
                let info = registry
                    .info(type_name)
                    .ok_or_else(|| format!("unknown block type '{type_name}'"))?;
                let base = type_name.rsplit('.').next().unwrap_or(type_name);
                let name = free_name(base, |n| has(l, n));
                let method = info
                    .methods
                    .first()
                    .map(|(m, _)| m.clone())
                    .ok_or_else(|| format!("'{type_name}' lists no method"))?;
                BlockEntry {
                    name,
                    type_name: type_name.clone(),
                    method: simsandbox_file::MethodEntry {
                        name: method,
                        options: BTreeMap::new(),
                    },
                    equations: info.definition.clone().unwrap_or_default(),
                    canvas: Some(at.map(tidy)),
                    ..Default::default()
                }
            };
            let note = format!("Added {} ({type_name})", entry.name);
            l.blocks.push(entry);
            Ok(note)
        }
        Edit::Delete { block } => {
            if let Some((input, p)) = port_of(block) {
                if input {
                    l.inputs.retain(|q| q.name != p);
                } else {
                    l.outputs.retain(|q| q.name != p);
                }
                return Ok(format!(
                    "Removed the {} {p}",
                    if input { "input" } else { "output" }
                ));
            }
            let mine = |key: &str| key.split_once('.').is_some_and(|(b, _)| b == block);
            // One that is gone already, but which wires still name.
            let named = l.connections.iter().any(|c| mine(&c.from) || mine(&c.to));
            if !has(l, block) && !named {
                return Err(format!("no block '{block}'"));
            }
            l.blocks.retain(|b| &b.name != block);
            l.connections.retain(|c| !mine(&c.from) && !mine(&c.to));
            for q in &mut l.inputs {
                q.to.retain(|t| !mine(t));
            }
            // An output whose source is gone waits for a new one.
            for q in &mut l.outputs {
                if mine(&q.from) {
                    q.from.clear();
                }
            }
            Ok(format!("Deleted {block}"))
        }
        Edit::Rename { from, to } => {
            if !simsandbox_file::subsystems::valid_name(to) {
                return Err(format!(
                    "'{to}': names are letters, digits and '_' (no '.', '/' or spaces)"
                ));
            }
            if let Some((input, p)) = port_of(from) {
                let taken = if input {
                    l.inputs.iter().any(|q| &q.name == to)
                } else {
                    l.outputs.iter().any(|q| &q.name == to)
                };
                if taken {
                    return Err(format!("there is already a port named '{to}'"));
                }
                if input {
                    if let Some(q) = l.inputs.iter_mut().find(|q| q.name == p) {
                        q.name = to.clone();
                    }
                } else if let Some(q) = l.outputs.iter_mut().find(|q| q.name == p) {
                    q.name = to.clone();
                }
                return Ok(format!("Renamed the port {p} to {to}"));
            }
            if !has(l, from) {
                return Err(format!("no block '{from}'"));
            }
            if has(l, to) {
                return Err(format!("there is already a block named '{to}'"));
            }
            for b in &mut l.blocks {
                if &b.name == from {
                    b.name = to.clone();
                }
            }
            for c in &mut l.connections {
                c.from = rename_refs(&c.from, from, to);
                c.to = rename_refs(&c.to, from, to);
            }
            for q in &mut l.inputs {
                for t in &mut q.to {
                    *t = rename_refs(t, from, to);
                }
            }
            for q in &mut l.outputs {
                q.from = rename_refs(&q.from, from, to);
            }
            Ok(format!("Renamed {from} to {to}"))
        }
        Edit::Connect { from, to } => {
            let src = port_of(from.split_once('.').map_or(from.as_str(), |(n, _)| n));
            let dst = port_of(to.split_once('.').map_or(to.as_str(), |(n, _)| n));
            for (key, port) in [(from, &src), (to, &dst)] {
                if port.is_none() {
                    let (b, _) = key
                        .split_once('.')
                        .ok_or_else(|| format!("'{key}' is not 'block.port'"))?;
                    if !has(l, b) {
                        return Err(format!("no block '{b}'"));
                    }
                }
            }
            match (src, dst) {
                (Some(_), Some(_)) => {
                    Err("a subsystem's input cannot feed its output directly".into())
                }
                (Some((true, p)), None) => {
                    unfeed(l, to);
                    let q = l
                        .inputs
                        .iter_mut()
                        .find(|q| q.name == p)
                        .ok_or("no such input")?;
                    q.to.push(to.clone());
                    Ok(format!("Connected input {p} -> {to}"))
                }
                (None, Some((false, p))) => {
                    let q = l
                        .outputs
                        .iter_mut()
                        .find(|q| q.name == p)
                        .ok_or("no such output")?;
                    q.from = from.clone();
                    Ok(format!("Connected {from} -> output {p}"))
                }
                (None, None) => {
                    unfeed(l, to);
                    l.connections.push(ConnectionEntry {
                        from: from.clone(),
                        to: to.clone(),
                        agent: false,
                    });
                    Ok(format!("Connected {from} -> {to}"))
                }
                _ => Err("wires run from an output to an input".into()),
            }
        }
        Edit::Disconnect { to } => {
            if let Some((false, p)) = port_of(to.split_once('.').map_or(to.as_str(), |(n, _)| n)) {
                let q = l
                    .outputs
                    .iter_mut()
                    .find(|q| q.name == p)
                    .ok_or("no such output")?;
                q.from.clear();
                return Ok(format!("Disconnected output {p}"));
            }
            if !unfeed(l, to) {
                return Err(format!("nothing is connected to '{to}'"));
            }
            Ok(format!("Disconnected {to}"))
        }
        Edit::GroupModel { .. }
        | Edit::StudyModel
        | Edit::Search { .. }
        | Edit::DeclareOutput { .. }
        | Edit::RemoveOutput { .. }
        | Edit::HideOutput { .. }
        | Edit::ExposeParam { .. }
        | Edit::OfferAsOutput { .. }
        | Edit::ExposeInside { .. }
        | Edit::SetInside { .. }
        | Edit::AddViews { .. }
        | Edit::HideParam { .. }
        | Edit::ExposeInput { .. }
        | Edit::HideInput { .. }
        | Edit::RenameModel { .. }
        | Edit::DeclareParam { .. }
        | Edit::RemoveParam { .. } => unreachable!("handled before"),
        // Data-layer edits are handled by `observers::apply` first.
        Edit::Bind { .. }
        | Edit::Unbind { .. }
        | Edit::AddFilter { .. }
        | Edit::AddView { .. }
        | Edit::AddProbe { .. }
        | Edit::SetProbe { .. }
        | Edit::SetFilterWhen { .. }
        | Edit::AddRecorder { .. }
        | Edit::SetRecorder { .. }
        | Edit::Promote { .. }
        | Edit::PromoteConnect { .. }
        | Edit::AddPlugin { .. }
        | Edit::MovePort { .. }
        | Edit::Convert { .. }
        | Edit::Feed { .. }
        | Edit::AddUse { .. } => unreachable!("handled before"),
    }
}

/// [`Edit::AddPlugin`].
fn add_plugin(file: &mut ModelFile, package: &str) -> Result<String, String> {
    use simsandbox_file::packages::{Manifest, BUILT_IN};
    let m = Manifest::of(package, file.folder.as_deref())?;
    let full = std::path::PathBuf::from(package);
    let written = match &file.folder {
        Some(f) => full.strip_prefix(f).unwrap_or(&full).to_path_buf(),
        None => full,
    };
    // `/` on every system, so the model opens on any.
    let written = written.to_string_lossy().replace('\\', "/");
    if let Some((alias, _)) = file.plugins.iter().find(|(_, p)| **p == written) {
        return Err(format!("{} is listed already, as {alias}", m.name));
    }
    let alias = unique_name(&plain_name(&m.name, "plugin"), |n| {
        file.plugins.contains_key(n) || BUILT_IN.contains(&n)
    });
    file.plugins.insert(alias.clone(), written);
    let offers: Vec<String> = (m.blocks.keys().chain(m.models.keys()))
        .map(|k| format!("{alias}.{k}"))
        .collect();
    Ok(format!(
        "Listed the plugin {} as {alias}: it offers {}",
        m.name,
        if offers.is_empty() {
            "nothing".to_string()
        } else {
            offers.join(", ")
        }
    ))
}

/// The blocks and models `file`'s plugins offer, as the file names them
/// (`sat.sgp4`), each with its summary, in the order listed. A package that cannot be read offers none (loading says
/// why).
pub fn plugin_offers(file: &ModelFile) -> Vec<(String, String)> {
    file.plugins
        .iter()
        .filter_map(|(alias, package)| {
            let m =
                simsandbox_file::packages::Manifest::of(package, file.folder.as_deref()).ok()?;
            let blocks = (m.blocks.into_iter()).map(|(k, b)| (k, b.summary));
            // A model's own summary is in its file: not read for a menu.
            let models = m.models.into_keys().map(|k| (k, "A model".to_string()));
            let all: Vec<_> = blocks.chain(models).collect();
            Some(
                all.into_iter()
                    .map(move |(k, s)| (format!("{alias}.{k}"), s)),
            )
        })
        .flatten()
        .collect()
}

/// `text` as a name: letters, digits and `_`, with `prefix` before one
/// that is empty or starts with a digit.
fn plain_name(text: &str, prefix: &str) -> String {
    let base: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
        return format!("{prefix}_{base}");
    }
    base
}

/// Add a use of the model file at `path` (ADR 0066 step 4c).
fn add_use(
    file: &mut ModelFile,
    scope: &Scope,
    path: &str,
    at: [f64; 2],
) -> Result<String, String> {
    if *scope != Scope::Model {
        return Err("model files are used at a model's level, not inside a subsystem".into());
    }
    let full = std::path::PathBuf::from(path);
    let written = match &file.folder {
        Some(f) => full.strip_prefix(f).unwrap_or(&full).to_path_buf(),
        None => full.clone(),
    };
    let stem = full
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem.split('.').next().unwrap_or_default();
    let base = plain_name(stem, "model");
    let mut name = base.clone();
    let mut k = 2;
    while file.blocks.iter().any(|b| b.name == name) {
        name = format!("{base}_{k}");
        k += 1;
    }
    file.blocks.push(simsandbox_file::BlockEntry {
        name: name.clone(),
        file: Some(written.to_string_lossy().into_owned()),
        canvas: Some(at),
        ..Default::default()
    });
    Ok(format!("Added {name}, using {}", written.display()))
}

/// A wire end on a used model's node (`plant.car.v`, `controller.speed`)
/// as the file writes it (`plant/car.v`, `controller/speed`); `None` for
/// any other end.
fn use_end(file: &ModelFile, key: &str) -> Option<String> {
    let (node, rest) = key.split_once('.')?;
    file.blocks
        .iter()
        .any(|b| b.name == node && b.is_use())
        .then(|| format!("{node}/{rest}"))
}

/// The clock an end at the model's level runs on: a use's own, or the
/// model's (`None`) for its blocks and uses on a shared clock.
fn clock_of<'a>(file: &'a ModelFile, end: &str) -> Option<&'a str> {
    let (first, _) = end.split_once('/')?;
    file.blocks
        .iter()
        .find(|b| b.name == first && b.is_use())
        // As if wired: a model with no step of its own shares its user's
        // clock once a wire reaches it (ADR 0068).
        .filter(|b| !simsandbox_file::compose::runs_shared(b, file.folder.as_deref(), true))
        .map(|b| b.name.as_str())
}

/// Connect two ends of which one or both are in used models: a wire on
/// one clock, or across clocks a probe recording the output, linked into
/// the input block (ADR 0066 step 4c).
fn connect_uses(
    file: &mut ModelFile,
    scope: &Scope,
    registry: &Registry,
    from: &str,
    to: &str,
) -> Result<String, String> {
    let src = use_end(file, from).unwrap_or_else(|| from.to_string());
    let dst = use_end(file, to).unwrap_or_else(|| to.to_string());
    if clock_of(file, &src) == clock_of(file, &dst) {
        // One clock: a wire, as between blocks.
        file.connections.retain(|c| c.to != dst);
        file.connections.push(ConnectionEntry {
            from: src.clone(),
            to: dst.clone(),
            agent: false,
        });
        let _ = (scope, registry);
        return Ok(format!("Connected {src} -> {dst}"));
    }
    // Across clocks: into an input block only.
    let input = dst
        .split_once('/')
        .map(|(u, b)| (u, b.trim_end_matches(".u")));
    let into_input_block = match input {
        Some(_) => !dst.contains('.') || dst.ends_with(".u"),
        None => file.blocks.iter().any(|b| {
            Some(b.name.as_str()) == dst.split_once('.').map(|(n, _)| n)
                && b.type_name == simsandbox_eq::input::VALUE
        }),
    };
    if !into_input_block {
        return Err(format!(
            "{src} runs on another clock than {dst}: it reaches it through an input block \
             (an input.value) that takes its samples"
        ));
    }
    let dst = match dst.split_once('.') {
        // An input block of the model's own is fed by name.
        Some((b, _)) if !dst.contains('/') => b.to_string(),
        _ => dst.trim_end_matches(".u").to_string(),
    };
    // A probe already recording it, or a new one.
    let probe = match file
        .controls
        .probes
        .iter()
        .find(|p| p.record.iter().any(|r| r == &src))
    {
        Some(p) => p.name.clone(),
        None => {
            let base = format!("link_{}", src.replace(['/', '.'], "_"));
            let mut name = base.clone();
            let mut k = 2;
            while file.controls.probes.iter().any(|p| p.name == name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            file.controls.probes.push(simsandbox_file::ProbeEntry {
                name: name.clone(),
                record: vec![src.clone()],
                every: None,
                keep: None,
                to: None,
                stream: false,
                canvas: None,
            });
            name
        }
    };
    file.connections.retain(|c| c.to != dst);
    file.connections.push(ConnectionEntry {
        from: format!("probe:{probe}.{src}"),
        to: dst.clone(),
        agent: false,
    });
    Ok(format!(
        "Linked {src} -> {dst} through the probe {probe}: they run on different clocks, so {dst} \
         takes its samples, held between them"
    ))
}

/// Remove the wire or link into an input of a used model; a probe made
/// for a link and feeding nothing else goes too.
fn disconnect_use(file: &mut ModelFile, to: &str) -> Result<String, String> {
    let bare = to.trim_end_matches(".u");
    let before = file.connections.len();
    file.connections.retain(|c| c.to != to && c.to != bare);
    if file.connections.len() == before {
        return Err(format!("nothing is connected to '{to}'"));
    }
    let used: Vec<String> = file
        .connections
        .iter()
        .filter_map(|c| {
            c.from
                .strip_prefix("probe:")
                .and_then(|p| p.split_once('.'))
                .map(|(p, _)| p.to_string())
        })
        .collect();
    file.controls
        .probes
        .retain(|p| !p.name.starts_with("link_") || used.contains(&p.name));
    Ok(format!("Disconnected {bare}"))
}

/// Remove whatever feeds an input at this level. Returns whether anything
/// did.
fn unfeed(l: &mut Subsystem, to: &str) -> bool {
    let before = l.connections.len() + l.inputs.iter().map(|q| q.to.len()).sum::<usize>();
    l.connections.retain(|c| c.to != to);
    for q in &mut l.inputs {
        q.to.retain(|t| t != to);
    }
    let after = l.connections.len() + l.inputs.iter().map(|q| q.to.len()).sum::<usize>();
    after < before
}

/// `base` followed by the first number that makes a name not `taken`
/// (`car1`, `car2`, …).
pub fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|k| format!("{base}{k}"))
        .find(|n| !taken(n))
        .expect("some name is free")
}

/// Drop a deleted model-level block from controls and groups.
fn forget_block(file: &mut ModelFile, block: &str) {
    let mine = |key: &str| {
        key.split_once('.').is_some_and(|(b, _)| b == block)
            || key.split_once('/').is_some_and(|(b, _)| b == block)
    };
    for g in &mut file.groups {
        g.blocks.retain(|b| b != block);
    }
    file.groups.retain(|g| g.blocks.len() > 1);
    file.controls.params.retain(|k, _| !mine(k));
    // Nothing drives it or grabs with it any more (ADR 0058, ADR 0093).
    file.controls.inputs.remove(block);
    for v in &mut file.controls.views {
        for l in &mut v.scene.layers {
            if l.grab.as_deref() == Some(block) {
                l.grab = None;
            }
        }
    }
    // Views and filters that read it are dropped with a warning when the
    // model opens.
}

/// Positions are saved to a tenth of a unit.
pub(crate) fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Rename a model-level block in sweeps, controls (sliders, views,
/// filters) and groups: `old.` and `old/` become `new.` and `new/`
/// wherever a reference starts.
fn rename_refs_in_file(file: &mut ModelFile, from: &str, to: &str) -> Result<(), String> {
    let mut value: Value = serde_json::from_str(&file.to_json()).map_err(|e| e.to_string())?;
    let obj = value.as_object_mut().ok_or("a model file is an object")?;
    for (key, v) in obj.iter_mut() {
        if matches!(key.as_str(), "groups" | "sample" | "controls") {
            rename_in(v, from, to);
        }
    }
    let mut renamed = ModelFile::as_written(&value.to_string()).map_err(|e| e.to_string())?;
    // Where a block is named alone, not as the start of `old.port`: the
    // keys and views driving input blocks (ADR 0058), the blocks a
    // scene's layers grab with (ADR 0093), and groups' members.
    if let Some(b) = renamed.controls.inputs.remove(from) {
        renamed.controls.inputs.insert(to.to_string(), b);
    }
    for v in &mut renamed.controls.views {
        for l in &mut v.scene.layers {
            if l.grab.as_deref() == Some(from) {
                l.grab = Some(to.to_string());
            }
        }
    }
    for g in &mut renamed.groups {
        for b in &mut g.blocks {
            if b == from {
                *b = to.to_string();
            }
        }
    }
    *file = renamed;
    Ok(())
}

/// For a [`Edit::SetMechanism`] of `entry`: each of its ports and
/// parameters now (`block.name`) with what it becomes, `None` if it goes.
/// A name belongs to the body or joint whose name it starts with (the
/// longest, then `_`); renamed with it, and gone if the new rows do not
/// make it. If the new rows do not build, nothing is said to go (the edit
/// waits as a draft with their error).
fn mechanism_names(
    registry: &Registry,
    entry: &BlockEntry,
    edit: &Edit,
) -> Vec<(String, Option<String>)> {
    let Edit::SetMechanism {
        block,
        bodies,
        settings,
        renames,
    } = edit
    else {
        return Vec::new();
    };
    let names = |e: &BlockEntry| -> Option<Vec<String>> {
        let b = registry
            .build(&e.type_name, &e.name, &e.config(None))
            .ok()?;
        let spec = b.spec();
        Some(
            spec.ports
                .iter()
                .map(|p| p.name.clone())
                .chain(spec.params.iter().map(|p| p.name.clone()))
                .collect(),
        )
    };
    let Some(old) = names(entry) else {
        return Vec::new();
    };
    let mut next = entry.clone();
    next.bodies.clone_from(bodies);
    next.settings.clone_from(settings);
    for list in next.settings.values_mut() {
        *list = list
            .split([',', ' '])
            .filter(|w| !w.is_empty())
            .map(|w| {
                renames
                    .iter()
                    .find(|(o, _)| o == w)
                    .map_or(w, |(_, n)| n.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ");
    }
    let new = names(&next);
    let owners: Vec<&str> = entry
        .bodies
        .iter()
        .flat_map(|r| ["name", "joint"].map(|k| r.get(k).and_then(Value::as_str)))
        .flatten()
        .collect();
    old.into_iter()
        .filter_map(|name| {
            let owner = owners
                .iter()
                .filter(|o| name.starts_with(&format!("{o}_")))
                .max_by_key(|o| o.len());
            let now = match owner.and_then(|o| renames.iter().find(|(f, _)| f == o)) {
                Some((f, t)) => format!("{t}{}", &name[f.len()..]),
                None => name.clone(),
            };
            let gone = new.as_ref().is_some_and(|n| !n.contains(&now));
            let key = format!("{block}.{name}");
            match (gone, now == name) {
                (true, _) => Some((key, None)),
                (false, false) => Some((key, Some(format!("{block}.{now}")))),
                (false, true) => None,
            }
        })
        .collect()
}

/// [`mechanism_names`]' renames and removals in the file outside its
/// blocks and wires: views, sliders, scheduled inputs, probes, filters,
/// groups. A key that went is dropped where it is a key (a slider); in a
/// value it is left for `check` to report.
fn rename_keys_in_file(
    file: &mut ModelFile,
    names: &[(String, Option<String>)],
) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let mut value: Value = serde_json::from_str(&file.to_json()).map_err(|e| e.to_string())?;
    let obj = value.as_object_mut().ok_or("a model file is an object")?;
    for (key, v) in obj.iter_mut() {
        if !matches!(
            key.as_str(),
            "blocks" | "connections" | "models" | "subsystems" | "format"
        ) {
            rename_whole_keys(v, names);
        }
    }
    let renamed = ModelFile::as_written(&value.to_string()).map_err(|e| e.to_string())?;
    *file = renamed;
    Ok(())
}

fn rename_whole_keys(v: &mut Value, names: &[(String, Option<String>)]) {
    let swap = |s: &str| -> String {
        names.iter().fold(s.to_string(), |s, (from, to)| match to {
            Some(to) => replace_whole(&s, from, to),
            None => s,
        })
    };
    match v {
        Value::String(s) => *s = swap(s),
        Value::Array(items) => items.iter_mut().for_each(|i| rename_whole_keys(i, names)),
        Value::Object(map) => {
            let entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
            for (k, mut item) in entries {
                if names.iter().any(|(from, to)| to.is_none() && *from == k) {
                    continue;
                }
                rename_whole_keys(&mut item, names);
                map.insert(swap(&k), item);
            }
        }
        _ => {}
    }
}

/// `s` with each `from` that is a whole key (no name character, `.` or
/// `/` either side) replaced by `to`.
fn replace_whole(s: &str, from: &str, to: &str) -> String {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '/';
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut prev: Option<char> = None;
    while let Some(i) = rest.find(from) {
        let before = rest[..i].chars().last().or(prev);
        let after = rest[i + from.len()..].chars().next();
        out.push_str(&rest[..i]);
        if before.is_some_and(part) || after.is_some_and(part) {
            out.push_str(from);
        } else {
            out.push_str(to);
        }
        prev = from.chars().last();
        rest = &rest[i + from.len()..];
    }
    out.push_str(rest);
    out
}

fn rename_in(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) => *s = rename_refs(s, from, to),
        Value::Array(items) => items.iter_mut().for_each(|i| rename_in(i, from, to)),
        Value::Object(map) => {
            let entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
            for (k, mut item) in entries {
                rename_in(&mut item, from, to);
                map.insert(rename_refs(&k, from, to), item);
            }
        }
        _ => {}
    }
}

/// Replace references `from.` (and `from/`, a block inside it) by `to.`
/// (`to/`) where `from` is a whole name: at the start or after a
/// character that cannot be part of a name.
pub fn rename_refs(s: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut prev: Option<char> = None;
    loop {
        let next = [".", "/"]
            .iter()
            .filter_map(|sep| rest.find(&format!("{from}{sep}")).map(|i| (i, *sep)))
            .min();
        let Some((i, sep)) = next else {
            break;
        };
        let before = rest[..i].chars().last().or(prev);
        out.push_str(&rest[..i]);
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '/') {
            out.push_str(from);
        } else {
            out.push_str(to);
        }
        out.push_str(sep);
        prev = Some(sep.chars().next().unwrap());
        rest = &rest[i + from.len() + 1..];
    }
    out.push_str(rest);
    out
}

/// Move `names` (blocks of one level) into a new subsystem and use it in
/// their place. Wires crossing the boundary become its ports; declared
/// parameters the moved formulas use are passed in as its parameters.
/// Offer `from` (`block.port`) as the declared output `name`.
/// With no name, the port's own, made unique (ADR 0074).
fn declare_output(file: &mut ModelFile, name: &str, from: &str) -> Result<String, String> {
    let chosen;
    let name = match name.trim() {
        "" => {
            let port = from.rsplit(['.', '/']).next().unwrap_or(from);
            let taken = |n: &str| {
                file.outputs.iter().any(|o| o.name == n)
                    || file.inputs.iter().any(|i| i.name == n)
                    || file.blocks.iter().any(|b| b.name == n)
            };
            chosen = unique_name(port, taken);
            chosen.as_str()
        }
        n => n,
    };
    if !simsandbox_file::subsystems::valid_name(name) {
        return Err(format!(
            "'{name}': an output's name is letters, digits and '_'"
        ));
    }
    if file.outputs.iter().any(|o| o.name == name)
        || file
            .blocks
            .iter()
            .any(|b| b.name == name && b.type_name == "input.value")
    {
        return Err(format!(
            "'{name}' is already an output or an input block's name"
        ));
    }
    file.outputs.push(OutputPort {
        name: name.to_string(),
        from: from.to_string(),
        canvas: None,
    });
    Ok(format!("Offers {from} as the output {name}"))
}

/// A name based on `base` that `taken` does not hold: `base`, or
/// `base` followed by a number.
fn unique_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if taken(base) {
        free_name(base, taken)
    } else {
        base.to_string()
    }
}

/// What reads `signal` inside a use of a model defined in the file reads
/// an output it offers instead (ADR 0110 point 4): views, filters and
/// probes at this level, every reference to that exact signal.
fn offer_as_output(file: &mut ModelFile, signal: &str) -> Result<String, String> {
    let (u, rest) = signal
        .split_once('/')
        .filter(|(_, r)| r.contains('.') || r.contains('/'))
        .ok_or_else(|| format!("'{signal}' does not read inside a used model"))?;
    let entry = file
        .blocks
        .iter()
        .find(|b| b.name == u && b.is_use())
        .ok_or_else(|| format!("no used model '{u}'"))?;
    let Some(model) = entry.definition_name().map(str::to_string) else {
        return Err(format!(
            "'{u}' uses the model file {}: open it and offer {rest} as an output there",
            entry
                .file
                .as_ref()
                .or(entry.model.as_ref())
                .map_or("", String::as_str)
        ));
    };
    let folder = file.folder.clone();
    let (text, name) =
        simsandbox_file::encapsulate::offer_output(&file.to_json(), Some(&model), rest, None)?;
    let mut changed = ModelFile::as_written(&text).map_err(|e| e.to_string())?;
    changed.folder = folder;
    let new = format!("{u}/{name}");
    let mut controls = serde_json::to_value(&changed.controls).map_err(|e| e.to_string())?;
    replace_signal(&mut controls, signal, &new);
    changed.controls = serde_json::from_value(controls).map_err(|e| e.to_string())?;
    *file = changed;
    Ok(format!(
        "{model} offers {rest} as '{name}'; what read {signal} reads {new}"
    ))
}

/// The use and the model defined in the file that a key inside a use
/// (`car1/car.c`) reaches into, with the rest (`car.c`).
fn inside_of<'a>(file: &ModelFile, key: &'a str) -> Result<(&'a str, String, &'a str), String> {
    let (u, rest) = key
        .split_once('/')
        .filter(|(_, r)| r.contains('.') || r.contains('/'))
        .ok_or_else(|| format!("'{key}' is not a value inside a used model"))?;
    let entry = file
        .blocks
        .iter()
        .find(|b| b.name == u && b.is_use())
        .ok_or_else(|| format!("no used model '{u}'"))?;
    match entry.definition_name() {
        Some(m) => Ok((u, m.to_string(), rest)),
        None => Err(format!(
            "'{u}' uses the model file {}: open it to change what is inside",
            entry
                .file
                .as_ref()
                .or(entry.model.as_ref())
                .map_or("", String::as_str)
        )),
    }
}

/// [`Edit::ExposeInside`].
fn expose_inside(file: &mut ModelFile, registry: &Registry, key: &str) -> Result<String, String> {
    let (u, model, rest) = inside_of(file, key)?;
    let folder = file.folder.clone();
    let (text, name) = simsandbox_file::encapsulate::expose(
        &file.to_json(),
        registry,
        folder.as_deref(),
        Some(&model),
        rest,
        None,
    )?;
    let mut changed = ModelFile::as_written(&text).map_err(|e| e.to_string())?;
    changed.folder = folder;
    // What set it by path in any use of that model sets it by name.
    let uses: Vec<String> = changed
        .blocks
        .iter()
        .filter(|b| b.model.as_deref() == Some(model.as_str()))
        .map(|b| b.name.clone())
        .collect();
    for v in &uses {
        let (old, new) = (format!("{v}/{rest}"), format!("{v}.{name}"));
        for c in &mut changed.run.inputs {
            if c.set == old {
                c.set.clone_from(&new);
            }
        }
        if let Some(c) = changed.controls.params.remove(&old) {
            changed.controls.params.insert(new, c);
        }
    }
    *file = changed;
    Ok(format!(
        "{model} declares {rest} as its parameter '{name}': {u} sets it as {u}.{name}, as each use does"
    ))
}

/// [`Edit::AddViews`].
fn add_views(file: &mut ModelFile, text: &str) -> Result<String, String> {
    let views = simsandbox_file::templates::read_view_file(text)?;
    let folder = file.folder.clone();
    let merged = simsandbox_file::templates::apply_views(&file.to_json(), &views, false)?;
    let mut changed = ModelFile::as_written(&merged).map_err(|e| e.to_string())?;
    changed.folder = folder;
    *file = changed;
    Ok(format!(
        "Added {} views and {} templates",
        views.views.len(),
        views.templates.len()
    ))
}

/// [`Edit::SetInside`].
fn set_inside(file: &mut ModelFile, key: &str, value: f64) -> Result<String, String> {
    let (_, model, rest) = inside_of(file, key)?;
    let folder = file.folder.clone();
    let text = simsandbox_file::encapsulate::set_inside(&file.to_json(), &model, rest, value)?;
    let mut changed = ModelFile::as_written(&text).map_err(|e| e.to_string())?;
    changed.folder = folder;
    *file = changed;
    Ok(format!(
        "{rest} is {} in {model}, for every use",
        crate::diagram_paint::format_number(value)
    ))
}

/// Replace every string equal to `old` under `v`, and `old` after a
/// probe's name (`probe:P.old`), by `new`.
fn replace_signal(v: &mut serde_json::Value, old: &str, new: &str) {
    match v {
        serde_json::Value::String(s) => {
            if s == old {
                *s = new.to_string();
            } else if let Some((p, sig)) = s
                .strip_prefix("probe:")
                .and_then(|r| r.split_once('.'))
                .filter(|(_, sig)| *sig == old)
            {
                let _ = sig;
                *s = format!("probe:{p}.{new}");
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| replace_signal(x, old, new)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| replace_signal(x, old, new)),
        _ => {}
    }
}

/// Expose `block.param` as a parameter of the model (ADR 0074).
fn expose_param(
    file: &mut ModelFile,
    registry: &Registry,
    block: &str,
    param: &str,
) -> Result<String, String> {
    let folder = file.folder.clone();
    let b = file
        .blocks
        .iter()
        .find(|b| b.name == block)
        .ok_or_else(|| format!("no block named '{block}'"))?;
    if let Some(ParamValue::Formula(f)) = b.params.get(param) {
        return Err(format!("{block}.{param} is set by '{f}' already"));
    }
    let built = build(b, registry, folder.as_deref())?;
    let spec = built
        .spec()
        .params
        .iter()
        .find(|p| p.name == param)
        .ok_or_else(|| format!("{block} has no parameter '{param}'"))?
        .clone();
    let value = match b.params.get(param) {
        Some(ParamValue::Number(v)) => *v,
        _ => spec.default,
    };
    let taken = |n: &str| {
        file.params.contains_key(n)
            || file.blocks.iter().any(|b| b.name == n)
            || simsandbox_expr::is_reserved(n)
    };
    let name = unique_name(param, taken);
    let unit = if spec.unit == simsandbox_core::units::Unit::DIMENSIONLESS {
        String::new()
    } else {
        spec.unit.to_string()
    };
    file.params.insert(
        name.clone(),
        simsandbox_file::ParamDecl {
            value,
            unit,
            description: spec.description.clone(),
            range: (spec.suggested_min < spec.suggested_max)
                .then_some([spec.suggested_min, spec.suggested_max]),
        },
    );
    let b = file
        .blocks
        .iter_mut()
        .find(|b| b.name == block)
        .expect("found above");
    b.params
        .insert(param.to_string(), ParamValue::Formula(name.clone()));
    Ok(format!(
        "{block}.{param} is the model's parameter {name}: each use or study sets its own"
    ))
}

/// Stop exposing `block.param`: it keeps the model's value.
fn hide_param(file: &mut ModelFile, block: &str, param: &str) -> Result<String, String> {
    let b = file
        .blocks
        .iter()
        .find(|b| b.name == block)
        .ok_or_else(|| format!("no block named '{block}'"))?;
    let Some(ParamValue::Formula(name)) = b.params.get(param).cloned() else {
        return Err(format!("{block}.{param} is not the model's parameter"));
    };
    let decl = file.params.get(&name).cloned().ok_or_else(|| {
        format!("{block}.{param} is set by '{name}', not a parameter of the model")
    })?;
    let b = file
        .blocks
        .iter_mut()
        .find(|b| b.name == block)
        .expect("found above");
    b.params
        .insert(param.to_string(), ParamValue::Number(decl.value));
    // The declaration goes when nothing else reads it.
    let read = file.blocks.iter().any(|b| {
        b.params
            .values()
            .any(|v| matches!(v, ParamValue::Formula(f) if f.contains(name.as_str())))
    });
    if !read {
        file.params.remove(&name);
    }
    Ok(format!("{block}.{param} is the block's own again"))
}

/// Expose the block input `input` (`block.port`) as the model's (ADR 0074).
fn expose_input(file: &mut ModelFile, registry: &Registry, input: &str) -> Result<String, String> {
    let (block, port) = input
        .split_once('.')
        .ok_or_else(|| format!("'{input}': a block's input, block.port"))?;
    if file.connections.iter().any(|c| c.to == input) {
        return Err(format!(
            "{input} is wired inside the model: an exposed input is fed by its users"
        ));
    }
    if file.inputs.iter().any(|i| i.to.iter().any(|t| t == input)) {
        return Err(format!("{input} is an input of the model already"));
    }
    let folder = file.folder.clone();
    let b = file
        .blocks
        .iter()
        .find(|b| b.name == block)
        .ok_or_else(|| format!("no block named '{block}'"))?;
    let built = build(b, registry, folder.as_deref())?;
    let p = built
        .spec()
        .inputs()
        .find(|p| p.name == port)
        .ok_or_else(|| format!("{block} has no input '{port}'"))?;
    let unit = if p.unit == simsandbox_core::units::Unit::DIMENSIONLESS {
        String::new()
    } else {
        p.unit.to_string()
    };
    let taken = |n: &str| {
        file.inputs.iter().any(|i| i.name == n)
            || file.outputs.iter().any(|o| o.name == n)
            || file.blocks.iter().any(|b| b.name == n)
    };
    let name = unique_name(port, taken);
    file.inputs.push(simsandbox_file::InputPort {
        name: name.clone(),
        to: vec![input.to_string()],
        unit,
        canvas: None,
    });
    Ok(format!(
        "{input} is the model's input {name}: its users wire it"
    ))
}

/// Rename the model `from` defined in `file` to `to`; its uses in the
/// file and in its definitions (where the name is not defined again)
/// follow.
fn rename_model(file: &mut ModelFile, from: &str, to: &str) -> Result<String, String> {
    let to = to.trim();
    if !simsandbox_file::subsystems::valid_name(to) {
        return Err(format!("'{to}': a model's name is letters, digits and '_'"));
    }
    if file.models.contains_key(to) {
        return Err(format!("a model named '{to}' is already defined"));
    }
    let def = file
        .models
        .remove(from)
        .ok_or_else(|| format!("no model named '{from}' is defined here"))?;
    file.models.insert(to.to_string(), def);
    fn follow(m: &mut ModelFile, from: &str, to: &str) {
        for b in &mut m.blocks {
            if b.model.as_deref() == Some(from) {
                b.model = Some(to.to_string());
            }
        }
        for (name, v) in m.models.iter_mut() {
            if let Ok(mut d) = simsandbox_file::compose::read_definition(name, v) {
                if !d.models.contains_key(from) {
                    follow(&mut d, from, to);
                    *v = simsandbox_file::compose::as_definition(&d);
                }
            }
        }
    }
    follow(file, from, to);
    file.resolve_models().map_err(|e| e.to_string())?;
    Ok(format!("Renamed the model {from} to {to}"))
}

/// "Make model" (ADR 0068): the selection grouped as a subsystem would
/// be, then written as a model defined in the file, used in its place on
/// the same clock.
/// "Study this model" on the whole model (ADR 0071): "Make model" of
/// every block, then "Study this model" on the use made.
fn study_model(file: &mut ModelFile, scope: &Scope, registry: &Registry) -> Result<String, String> {
    let names: Vec<String> = file.blocks.iter().map(|b| b.name.clone()).collect();
    if names.is_empty() {
        return Err("the model has no blocks to study".into());
    }
    let before = file.clone();
    let made = group_model(file, scope, &names)?;
    let used = file
        .blocks
        .iter()
        .find(|b| !names.contains(&b.name))
        .map(|b| b.name.clone());
    let studied = used
        .ok_or_else(|| "the model was not made".to_string())
        .and_then(|block| apply_in_level(file, scope, registry, &Edit::Study { block }));
    match studied {
        Ok(note) => Ok(format!("{made}; {note}")),
        Err(e) => {
            *file = before;
            Err(e)
        }
    }
}

fn group_model(file: &mut ModelFile, scope: &Scope, names: &[String]) -> Result<String, String> {
    if *scope != Scope::Model {
        return Err("a model is made at a model's level, not inside a subsystem".into());
    }
    let sub = free_name("group", |n| file.subsystems.contains_key(n));
    let before = file.clone();
    group(file, scope, names)?;
    simsandbox_file::compose::convert_some_subsystems(file, std::slice::from_ref(&sub));
    let key = free_name("model", |n| file.models.contains_key(n));
    let def = file.models.remove(&sub).ok_or("the group was not made")?;
    file.models.insert(key.clone(), def);
    let Some(k) = file
        .blocks
        .iter()
        .position(|b| b.model.as_deref() == Some(sub.as_str()))
    else {
        *file = before;
        return Err("the group was not made".into());
    };
    file.blocks[k].model = Some(key.clone());
    let instance = file.blocks[k].name.clone();
    // On its user's clock, as the blocks were, wired or not.
    if !simsandbox_file::compose::wired(&file.connections, &instance) {
        file.blocks[k].clock = Some(simsandbox_file::UseClock::Shared);
    }
    file.resolve_models().map_err(|e| e.to_string())?;
    Ok(format!(
        "Made the model {key} of {} blocks (used as {instance})",
        names.len()
    ))
}

fn group(file: &mut ModelFile, scope: &Scope, names: &[String]) -> Result<String, String> {
    if names.is_empty() {
        return Err("select the blocks to group".into());
    }
    let def_name = free_name("group", |n| file.subsystems.contains_key(n));
    // The level's blocks and wires, and the parameters in scope there.
    let (mut l, scope_params): (Subsystem, BTreeMap<String, ParamDecl>) = match scope {
        Scope::Model => (
            Subsystem {
                blocks: std::mem::take(&mut file.blocks),
                connections: std::mem::take(&mut file.connections),
                ..Subsystem::default()
            },
            file.params.clone(),
        ),
    };
    let result = (|| {
        for n in names {
            if !l.blocks.iter().any(|b| &b.name == n) {
                return Err(format!("no block '{n}' here"));
            }
        }
        // `block.port`, or a path into a use (`car1/lead`, ADR 0068).
        let node_of = |key: &str| key.split(['.', '/']).next().unwrap_or(key).to_string();
        let port_of = |key: &str| {
            key.find(['.', '/'])
                .map_or(key.to_string(), |i| key[i + 1..].to_string())
        };
        let inside = |key: &str| names.iter().any(|n| *n == node_of(key));
        let instance = if l.blocks.iter().any(|b| b.name == def_name) {
            free_name(&def_name, |n| l.blocks.iter().any(|b| b.name == n))
        } else {
            def_name.clone()
        };
        let moved: Vec<BlockEntry> = l
            .blocks
            .iter()
            .filter(|b| names.contains(&b.name))
            .cloned()
            .collect();
        // Where the instance goes: the moved blocks' top-left.
        let at = moved
            .iter()
            .filter_map(|b| b.canvas)
            .fold(None, |m: Option<[f64; 2]>, p| {
                Some(m.map_or(p, |m| [m[0].min(p[0]), m[1].min(p[1])]))
            });
        let mut def = Subsystem {
            description: None,
            blocks: moved,
            ..Subsystem::default()
        };
        let mut outer = Vec::new();
        let unique = |taken: &dyn Fn(&str) -> bool, base: &str| {
            if !taken(base) {
                base.to_string()
            } else {
                free_name(base, taken)
            }
        };
        for c in std::mem::take(&mut l.connections) {
            match (inside(&c.from), inside(&c.to)) {
                (true, true) => def.connections.push(c),
                (false, false) => outer.push(c),
                (false, true) => {
                    // One input per outside source.
                    let existing = def.inputs.iter_mut().find(|q| {
                        outer.iter().any(|o: &ConnectionEntry| {
                            o.from == c.from && o.to == format!("{instance}.{}", q.name)
                        })
                    });
                    match existing {
                        Some(q) => q.to.push(c.to.clone()),
                        None => {
                            let base = port_of(&c.to).replace(['/', '.'], "_");
                            let name =
                                unique(&|n: &str| def.inputs.iter().any(|q| q.name == n), &base);
                            def.inputs.push(InputPort {
                                unit: String::new(),
                                name: name.clone(),
                                to: vec![c.to.clone()],
                                canvas: None,
                            });
                            outer.push(ConnectionEntry {
                                from: c.from.clone(),
                                to: format!("{instance}.{name}"),
                                agent: false,
                            });
                        }
                    }
                }
                (true, false) => {
                    // One output per inside source.
                    let name = match def.outputs.iter().find(|q| q.from == c.from) {
                        Some(q) => q.name.clone(),
                        None => {
                            let base = port_of(&c.from).replace(['/', '.'], "_");
                            let name =
                                unique(&|n: &str| def.outputs.iter().any(|q| q.name == n), &base);
                            def.outputs.push(OutputPort {
                                name: name.clone(),
                                from: c.from.clone(),
                                canvas: None,
                            });
                            name
                        }
                    };
                    outer.push(ConnectionEntry {
                        from: format!("{instance}.{name}"),
                        to: c.to.clone(),
                        agent: false,
                    });
                }
            }
        }
        // Ports of the level itself that fed moved blocks now feed the
        // instance; outputs that showed a moved block show the instance.
        for q in &mut l.inputs {
            let (into, rest): (Vec<String>, Vec<String>) = q.to.drain(..).partition(|t| inside(t));
            q.to = rest;
            if !into.is_empty() {
                let base = into[0].split_once('.').map_or("in", |(_, p)| p).to_string();
                let name = unique(&|n: &str| def.inputs.iter().any(|p| p.name == n), &base);
                def.inputs.push(InputPort {
                    unit: String::new(),
                    name: name.clone(),
                    to: into,
                    canvas: None,
                });
                q.to.push(format!("{instance}.{name}"));
            }
        }
        for q in &mut l.outputs {
            if inside(&q.from) {
                let base = q.from.split_once('.').map_or("out", |(_, p)| p).to_string();
                let name = unique(&|n: &str| def.outputs.iter().any(|p| p.name == n), &base);
                def.outputs.push(OutputPort {
                    name: name.clone(),
                    from: q.from.clone(),
                    canvas: None,
                });
                q.from = format!("{instance}.{name}");
            }
        }
        // Parameters the moved formulas use come in as the subsystem's own.
        let mut entry = BlockEntry {
            canvas: at,
            ..BlockEntry::instance(&instance, &def_name)
        };
        for b in &def.blocks {
            for v in b.params.values() {
                let ParamValue::Formula(text) = v else {
                    continue;
                };
                let Ok(ast) = simsandbox_expr::parse(text) else {
                    continue;
                };
                for (name, _) in ast.names() {
                    // With its unit, description and range (ADR 0045).
                    if let Some(decl) = scope_params.get(&name) {
                        def.params
                            .entry(name.clone())
                            .or_insert_with(|| decl.clone());
                        entry.params.insert(name.clone(), ParamValue::Formula(name));
                    }
                }
            }
        }
        l.blocks.retain(|b| !names.contains(&b.name));
        l.blocks.push(entry);
        l.connections = outer;
        Ok((instance, def))
    })();
    // Put the level back, changed or not.
    match scope {
        Scope::Model => {
            file.blocks = l.blocks;
            file.connections = l.connections;
        }
    }
    let (instance, def) = result?;
    let count = def.blocks.len();
    file.subsystems.insert(def_name.clone(), def);
    if *scope == Scope::Model {
        // Flat names change: `car.v` is now `group1/car.v`.
        for n in names {
            let mut c = serde_json::to_value(&file.controls).map_err(|e| e.to_string())?;
            rename_in(&mut c, n, &format!("{instance}/{n}"));
            file.controls = serde_json::from_value(c).map_err(|e| e.to_string())?;
            for g in &mut file.groups {
                g.blocks.retain(|b| b != n);
            }
        }
        file.groups.retain(|g| g.blocks.len() > 1);
    }
    Ok(format!(
        "Grouped {count} blocks into the subsystem {def_name} (used as {instance})"
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::examples::{registry, EXAMPLES};
    use simsandbox_file::ParamValue;

    fn file(part: &str) -> ModelFile {
        let e = EXAMPLES.iter().find(|e| e.name.contains(part)).unwrap();
        ModelFile::from_json(e.text).unwrap().0
    }

    #[test]
    fn nodes_carry_their_values_on_the_model_level() {
        let r = registry();
        let f = file("Cruise");
        let d = Diagram::new(&f, &r);
        let car = &d.nodes[d.node("car").unwrap()];
        let names: Vec<&str> = car.values.iter().map(|v| v.name.as_str()).collect();
        // Starting values last.
        assert_eq!(names, ["m", "c", "v0"]);
        assert!(car.values[2].initial);
        assert_eq!(
            (car.values[0].value, car.values[0].unit.as_str()),
            (1000.0, "kg")
        );
        // A use shows its own parameters, not those formulas set.
        let f = file("Platoon");
        let mut d = Diagram::new(&f, &r);
        let car1 = &d.nodes[d.node("car1").unwrap()];
        let names: Vec<&str> = car1.values.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["mass"]);
        // Values leave the node (ADR 0115 point 6): open or not, a node is
        // as tall as its ports.
        let closed: Vec<f64> = d.nodes.iter().map(Node::height).collect();
        for n in &mut d.nodes {
            n.open = true;
        }
        assert!(d.nodes.iter().zip(closed).all(|(n, h)| n.height() == h));
        // The running values replace the file's.
        let s = crate::Session::load("p", &f.to_json(), &r).unwrap();
        let mut rows = s.params();
        rows.iter_mut()
            .find(|r| r.key == "car2.mass")
            .unwrap()
            .value = 1234.0;
        let mut d = Diagram::new(&f, &r);
        d.live_values(&rows);
        let car2 = &d.nodes[d.node("car2").unwrap()];
        assert_eq!(
            car2.values.iter().find(|v| v.name == "mass").unwrap().value,
            1234.0
        );
    }

    #[test]
    fn unplaced_blocks_are_laid_out_left_to_right_by_signal_flow() {
        let r = registry();
        let d = Diagram::new(&file("Sheep"), &r);
        let grass = &d.nodes[d.node("grass").unwrap()];
        let sheep = &d.nodes[d.node("sheep").unwrap()];
        // A loop (grass ↔ sheep): one goes first, neither overlaps.
        assert_ne!(grass.at[0], sheep.at[0]);
        assert_eq!(d.wires.len(), 2);
        assert!(d.dangling.is_empty());
        // Ports and where wires attach.
        let w = &d.wires[0];
        let from = d.nodes[w.from.0].port_at(Causality::Output, w.from.1);
        assert_eq!(from[0], d.nodes[w.from.0].at[0] + NODE_WIDTH);

        // A chain a → b → c, plus a free block d: three columns.
        let mut f = ModelFile::new();
        for name in ["c", "a", "b", "d"] {
            apply(
                &mut f,
                &r,
                &Edit::Add {
                    type_name: "eq.equations".into(),
                    at: [0.0, 0.0],
                },
            )
            .unwrap();
            let last = f.blocks.last_mut().unwrap();
            last.name = name.into();
            last.canvas = None;
            last.equations = vec!["input u".into(), "dx/dt = u - x".into()];
        }
        for (from, to) in [("a.x", "b.u"), ("b.x", "c.u")] {
            apply(
                &mut f,
                &r,
                &Edit::Connect {
                    from: from.into(),
                    to: to.into(),
                },
            )
            .unwrap();
        }
        let d = Diagram::new(&f, &r);
        let x = |n: &str| d.nodes[d.node(n).unwrap()].at[0];
        assert!(x("a") < x("b") && x("b") < x("c"));
        assert_eq!(x("d"), x("a"));
        let y = |n: &str| d.nodes[d.node(n).unwrap()].at[1];
        assert_ne!(y("a"), y("d"));

        // Saved positions are kept; new blocks go to their right.
        f.blocks[0].canvas = Some([500.0, 100.0]);
        let d = Diagram::new(&f, &r);
        assert_eq!(d.nodes[0].at, [500.0, 100.0]);
        assert!(d.nodes[1..].iter().all(|n| n.at[0] > 500.0));
    }

    #[test]
    fn blocks_that_fail_to_build_still_show() {
        let r = registry();
        let mut f = file("Cruise");
        f.blocks[0].equations = vec!["dx/dt = ".into()];
        let d = Diagram::new(&f, &r);
        assert!(d.nodes[0].error.is_some());
        assert!(d.nodes[0].inputs.is_empty());
        // Its wires dangle.
        assert_eq!(d.wires.len(), 0);
        assert_eq!(d.dangling.len(), 2);
    }

    #[test]
    fn edits_change_the_file_and_the_result_loads() {
        let r = registry();
        let mut f = file("Cruise");
        let loads = |f: &ModelFile| crate::Session::load("t", &f.to_json(), &r).map(|_| ());

        apply(&mut f, &r, &Edit::Disconnect { to: "car.F".into() }).unwrap();
        assert!(
            loads(&f).unwrap_err().contains("car.F"),
            "an open input fails"
        );
        apply(
            &mut f,
            &r,
            &Edit::Connect {
                from: "cruise.F".into(),
                to: "car.F".into(),
            },
        )
        .unwrap();
        loads(&f).unwrap();
        // Connecting an input again replaces its source.
        apply(
            &mut f,
            &r,
            &Edit::Connect {
                from: "cruise.e".into(),
                to: "car.F".into(),
            },
        )
        .unwrap();
        assert_eq!(f.connections.iter().filter(|c| c.to == "car.F").count(), 1);
        // A speed into a force is refused when loading (ADR 0045); put the
        // force back.
        assert!(loads(&f).unwrap_err().contains("unit mismatch"));
        apply(
            &mut f,
            &r,
            &Edit::Connect {
                from: "cruise.F".into(),
                to: "car.F".into(),
            },
        )
        .unwrap();

        apply(
            &mut f,
            &r,
            &Edit::Rename {
                from: "cruise".into(),
                to: "pid".into(),
            },
        )
        .unwrap();
        assert!(f.connections.iter().any(|c| c.from == "pid.F"));
        assert!(f.controls.params.contains_key("pid.kp"));
        let bound = serde_json::to_string(&f.controls.views).unwrap();
        assert!(
            bound.contains("pid.F") && !bound.contains("cruise."),
            "{bound}"
        );
        loads(&f).unwrap();
        assert!(apply(
            &mut f,
            &r,
            &Edit::Rename {
                from: "pid".into(),
                to: "car".into()
            }
        )
        .is_err());
        assert!(apply(
            &mut f,
            &r,
            &Edit::Rename {
                from: "pid".into(),
                to: "a b".into()
            }
        )
        .is_err());

        let note = apply(
            &mut f,
            &r,
            &Edit::Add {
                type_name: "eq.lorenz".into(),
                at: [12.34567, 0.0],
            },
        )
        .unwrap();
        assert!(note.contains("lorenz1"));
        assert_eq!(f.blocks.last().unwrap().canvas, Some([12.3, 0.0]));
        loads(&f).unwrap();

        apply(
            &mut f,
            &r,
            &Edit::Delete {
                block: "pid".into(),
            },
        )
        .unwrap();
        assert!(f.connections.iter().all(|c| !c.from.starts_with("pid.")));
        assert!(!f.controls.params.keys().any(|k| k.starts_with("pid.")));
        // car.F is now open, so the model reports it.
        assert!(loads(&f).is_err());
        assert!(apply(
            &mut f,
            &r,
            &Edit::Delete {
                block: "pid".into()
            }
        )
        .is_err());
        assert!(apply(
            &mut f,
            &r,
            &Edit::Add {
                type_name: "eq.nope".into(),
                at: [0.0, 0.0]
            }
        )
        .is_err());
    }

    #[test]
    fn references_are_renamed_only_where_whole_names_start() {
        assert_eq!(
            rename_refs("a.x + ba.x + a.y", "a", "b"),
            "b.x + ba.x + b.y"
        );
        assert_eq!(rename_refs("grid.a.x", "a", "b"), "grid.a.x");
        assert_eq!(rename_refs("2*a.x", "a", "q"), "2*q.x");
        assert_eq!(rename_refs("t", "a", "b"), "t");
        assert_eq!(
            rename_refs("car1/car.v + car10/car.v", "car1", "lead"),
            "lead/car.v + car10/car.v"
        );
    }

    /// The final value of a recorded signal after `t` seconds.
    #[test]
    fn wires_into_values_drive_them_and_show_where_they_end() {
        let r = registry();
        let mut f = file("Forced spring");
        let d = Diagram::new(&f, &r);
        let shaken = d.node("shaken").unwrap();
        // The wire into the use's declared parameter, which acts as its
        // input (ADR 0115), ends at an input port of that name; values are
        // not drawn.
        let w = d.wires.iter().find(|w| w.to_name == "shaken/F").unwrap();
        assert!(!w.param);
        assert_eq!(w.to.0, shaken);
        assert_eq!(d.nodes[shaken].inputs[w.to.1].name, "F");
        let v = d.nodes[shaken]
            .values
            .iter()
            .find(|v| v.name == "F")
            .unwrap();
        assert_eq!(v.driven.as_deref(), Some("push.F"));
        assert_eq!(d.nodes[shaken].value_rows(), 0);
        assert!(d.dangling.is_empty(), "{:?}", d.dangling);
        // Wiring a value keeps its own, which applies again once the wire
        // is lifted (ADR 0075).
        f.blocks
            .iter_mut()
            .find(|b| b.name == "held")
            .unwrap()
            .params
            .insert("F".into(), ParamValue::Number(0.5));
        let note = apply(
            &mut f,
            &r,
            &Edit::Connect {
                from: "push.F".into(),
                to: "held.F".into(),
            },
        )
        .unwrap();
        assert!(note.contains("Connected"), "{note}");
        let held = f.blocks.iter().find(|b| b.name == "held").unwrap();
        assert_eq!(held.params["F"], ParamValue::Number(0.5));
        let d = Diagram::new(&f, &r);
        let h = d.node("held").unwrap();
        let v = d.nodes[h].values.iter().find(|v| v.name == "F").unwrap();
        assert_eq!(v.driven.as_deref(), Some("push.F"));
        assert!(crate::describe::check(&f.to_json(), &r)["ok"] == true);
        // Lifted, it has its own value again, kept all along.
        apply(
            &mut f,
            &r,
            &Edit::Disconnect {
                to: "held.F".into(),
            },
        )
        .unwrap();
        let d = Diagram::new(&f, &r);
        let h = d.node("held").unwrap();
        assert!(d.nodes[h].values.iter().all(|v| v.driven.is_none()));
        // Expanded, the wire ends at the inner input with a default the
        // parameter sets (`input F [N] = 1`, ADR 0115).
        let f = file("Forced spring");
        let mut d = Diagram::new(&f, &r);
        d.expand(&f, &r, &["shaken".into()]);
        let mass = d.node("shaken/mass").unwrap();
        let w = d
            .wires
            .iter()
            .find(|w| w.to.0 == mass && !w.param && w.from_name == "push.F")
            .unwrap();
        assert_eq!(d.nodes[mass].inputs[w.to.1].name, "F");
    }

    #[test]
    fn ports_and_parameters_are_exposed_and_hidden_inside_a_model() {
        let r = registry();
        let platoon = file("Platoon");
        let mut f =
            simsandbox_file::compose::read_definition("follower", &platoon.models["follower"])
                .unwrap();
        let mut d = Diagram::new(&f, &r);
        d.inside = true;
        // What the follower exposes, by node (ADR 0074).
        assert_eq!(d.exposed["in:control.lead"], "lead");
        assert_eq!(d.exposed["out:car.v"], "v");
        assert_eq!(d.exposed["par:car.m"], "mass");
        let car = d.node("car").unwrap();
        let control = d.node("control").unwrap();
        assert!(d.exposable(car));
        // An exposed parameter is listed with the model's value.
        let m = d.nodes[car].values.iter().find(|v| v.name == "m").unwrap();
        assert_eq!((m.exposed.as_deref(), m.value), (Some("mass"), 1000.0));
        let toggle = |f: &mut ModelFile, node: usize, kind: &str, item: &str| {
            let mut d = Diagram::new(f, &r);
            d.inside = true;
            let edit = d.toggle_exposed(node, kind, item);
            apply(f, &r, &edit)
        };
        // A parameter: declared with its value and unit, then the block's
        // own again.
        toggle(&mut f, car, "par", "c").unwrap();
        assert_eq!(f.params["c"].value, 50.0);
        assert_eq!(f.params["c"].unit, "N*s/m");
        let d = Diagram::new(&f, &r);
        let c = d.nodes[car].values.iter().find(|v| v.name == "c").unwrap();
        assert_eq!(c.exposed.as_deref(), Some("c"));
        toggle(&mut f, car, "par", "c").unwrap();
        assert!(!f.params.contains_key("c"));
        let b = f.blocks.iter().find(|b| b.name == "car").unwrap();
        assert_eq!(b.params["c"], ParamValue::Number(50.0));
        // An output: offered under its port's name, then not.
        toggle(&mut f, control, "out", "F").unwrap();
        assert!(f
            .outputs
            .iter()
            .any(|o| o.name == "F" && o.from == "control.F"));
        toggle(&mut f, control, "out", "F").unwrap();
        assert!(!f.outputs.iter().any(|o| o.from == "control.F"));
        // An input: hidden, then exposed again; one wired inside is not.
        toggle(&mut f, control, "in", "lead").unwrap();
        assert!(f.inputs.is_empty());
        toggle(&mut f, control, "in", "lead").unwrap();
        assert_eq!(f.inputs[0].name, "lead");
        assert_eq!(f.inputs[0].unit, "m/s");
        let refused = toggle(&mut f, car, "in", "F").unwrap_err();
        assert!(refused.contains("wired inside"), "{refused}");
        // At the top level a block is exposable too, so the model open
        // can be used elsewhere: its output offered, then not.
        let mut top = Diagram::new(&platoon, &r);
        let leader = top.node("leader").unwrap();
        assert!(top.exposable(leader));
        let mut p = platoon.clone();
        let port = top.nodes[leader].outputs[0].name.clone();
        apply(&mut p, &r, &top.toggle_exposed(leader, "out", &port)).unwrap();
        let from = format!("leader.{port}");
        assert!(p.outputs.iter().any(|o| o.from == from));
        let d = Diagram::new(&p, &r);
        assert!(d.exposed_as(leader, "out", &port).is_some());
        apply(&mut p, &r, &d.toggle_exposed(leader, "out", &port)).unwrap();
        assert!(!p.outputs.iter().any(|o| o.from == from));
        // Uses are not blocks: their ports are their model's interface.
        assert!(!top.exposable(top.node("car1").unwrap()));
        // Expanded in place, the follower's nodes are, with their exposure.
        top.expand(&platoon, &r, &["car1".into()]);
        let inner = top.node("car1/control").unwrap();
        assert!(top.exposable(inner));
        assert_eq!(top.exposed_as(inner, "in", "lead"), Some("lead"));
        assert_eq!(
            crate::expand::route(&top, &top.toggle_exposed(inner, "in", "lead"))
                .unwrap()
                .1,
            Edit::HideInput {
                input: "control.lead".into()
            }
        );
    }

    fn final_value(f: &ModelFile, signal: &str, t: f64) -> f64 {
        let text = f.to_json();
        if simsandbox_file::compose::is_composition(&text) {
            let r = crate::compose::run_composition(&text, &registry(), Some(t)).unwrap();
            return *r.values(signal).unwrap().last().unwrap();
        }
        let r = crate::run::run(&text, &registry(), Some(t), None).unwrap();
        let (block, port) = signal.split_once('.').unwrap();
        let _ = block;
        let o = r
            .outputs
            .iter()
            .find(|o| o.name == signal)
            .unwrap_or_else(|| panic!("no {signal} ({port})"));
        *o.values.last().unwrap()
    }

    #[test]
    fn a_used_models_port_list_holds_only_what_no_declared_output_shows() {
        // ADR 0073: the follower offers `v` (its car's `v`): the node shows
        // `v`, and `car.v` is not listed again.
        let d = Diagram::of(&file("Platoon"), &Scope::Model, &registry());
        let n = &d.nodes[d.node("car1").unwrap()];
        assert!(n.outputs.iter().any(|p| p.name == "v"), "{:?}", n.outputs);
        let listed: Vec<&str> = n.reachable.iter().map(|(_, p)| p.name.as_str()).collect();
        assert!(!listed.contains(&"car.v"), "{listed:?}");
        assert!(listed.contains(&"control.F"), "{listed:?}");
        // Only the inside of a used model offers outputs from its blocks.
        assert!(!d.inside);
    }

    #[test]
    fn the_whole_model_is_studied_through_a_definition() {
        // ADR 0071: "Study this model" on the canvas background.
        let r = registry();
        let mut f = file("Cruise control");
        let note = apply(&mut f, &r, &Edit::StudyModel).unwrap();
        assert!(note.contains("Made the model"), "{note}");
        let names: Vec<&str> = f.blocks.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let study = f.blocks.iter().find(|b| b.type_name == "study").unwrap();
        let def = &f.models[study.model.as_deref().unwrap()];
        assert_eq!(def["blocks"].as_array().unwrap().len(), 2);
        // It runs: the model as before, beside its study's 20 runs.
        let rows = crate::run::run(&f.to_json(), &r, Some(0.2), None).unwrap();
        let studied = rows
            .outputs
            .iter()
            .find(|o| o.name.starts_with(&format!("{}.", study.name)))
            .unwrap();
        assert_eq!(studied.shape.len(), 20);
        // Nothing to study in an empty model.
        let mut empty = ModelFile::new();
        assert!(apply(&mut empty, &r, &Edit::StudyModel).is_err());
    }

    #[test]
    fn a_study_of_a_used_model_is_added_set_and_follows_renames() {
        // ADR 0070 step 5: "Study this model" on a follower of the Platoon.
        let r = registry();
        let mut f = file("Platoon");
        let note = apply(
            &mut f,
            &r,
            &Edit::Study {
                block: "car1".into(),
            },
        )
        .unwrap();
        assert!(note.contains("car1_study") && note.contains("ki"), "{note}");
        let s = f
            .blocks
            .iter()
            .find(|b| b.name == "car1_study")
            .unwrap()
            .clone();
        assert_eq!(s.model.as_deref(), Some("follower"));
        let sample = serde_json::to_value(s.sample.as_ref().unwrap()).unwrap();
        assert_eq!(sample["params"][0]["param"], "ki");
        assert_eq!(
            sample["params"][0]["range"],
            serde_json::json!([20.0, 80.0])
        );
        assert_eq!(sample["params"][0]["points"], 20);
        // Its input fed as car1's: from the leader.
        assert!(f
            .connections
            .iter()
            .any(|c| c.from == "leader.v" && c.to == "car1_study.lead"));
        // The node says what it studies; it runs, 20 runs.
        let d = Diagram::of(&f, &Scope::Model, &r);
        let n = d.nodes.iter().find(|n| n.name == "car1_study").unwrap();
        assert!(n.error.is_none(), "{:?}", n.error);
        assert_eq!(n.method, "of follower · 20 runs");
        let run = |f: &ModelFile| crate::run::run(&f.to_json(), &r, Some(0.2), None).unwrap();
        let ki = run(&f)
            .outputs
            .into_iter()
            .find(|o| o.name == "car1_study.ki")
            .unwrap();
        assert_eq!(ki.shape.len(), 20);
        assert_eq!(ki.values[..2], [20.0, 20.0 + 60.0 / 19.0]);
        // Its sample set from JSON; bad JSON refused with why.
        apply(
            &mut f,
            &r,
            &Edit::SetSample {
                block: "car1_study".into(),
                sample: r#"{"design": "list", "params": [{"param": "mass"}], "values": [[800], [1600], [3200]],
                           "reduce": {"v_max": "max(car.v)"}}"#
                    .into(),
            },
        )
        .unwrap();
        let v = run(&f)
            .outputs
            .into_iter()
            .find(|o| o.name == "car1_study.v_max")
            .unwrap();
        assert_eq!(v.shape.len(), 3);
        let e = apply(
            &mut f,
            &r,
            &Edit::SetSample {
                block: "car1_study".into(),
                sample: "{design: grid".into(),
            },
        )
        .unwrap_err();
        assert!(e.contains("car1_study's sample"), "{e}");
        // Activated (ADR 0088): an 'activate' input on its node, wired from
        // a switch (high above 0.5; a speed is refused, being in m/s); off
        // again, the input and the wire go.
        f.blocks.push(
            serde_json::from_value(serde_json::json!(
                {"name": "go", "type": "input.value", "params": {"y": 1.0}}))
            .unwrap(),
        );
        let set = |f: &mut ModelFile, mode: Option<&str>| {
            apply(
                f,
                &r,
                &Edit::SetActivate {
                    block: "car1_study".into(),
                    mode: mode.map(String::from),
                },
            )
            .unwrap()
        };
        set(&mut f, Some("while"));
        apply(
            &mut f,
            &r,
            &Edit::Connect {
                from: "go.y".into(),
                to: "car1_study.activate".into(),
            },
        )
        .unwrap();
        let d = Diagram::of(&f, &Scope::Model, &r);
        let n = d.nodes.iter().find(|n| n.name == "car1_study").unwrap();
        assert!(n.inputs.iter().any(|p| p.name == "activate"));
        run(&f);
        set(&mut f, None);
        assert!(f.connections.iter().all(|c| c.to != "car1_study.activate"));
        assert!(f.blocks.iter().all(|b| b.activate.is_none()));
        run(&f);
        // Renaming the model renames what the study studies.
        apply(
            &mut f,
            &r,
            &Edit::RenameModel {
                from: "follower".into(),
                to: "chaser".into(),
            },
        )
        .unwrap();
        let s = f.blocks.iter().find(|b| b.name == "car1_study").unwrap();
        assert_eq!(s.model.as_deref(), Some("chaser"));
        // Still running: mass and v_max, three runs each.
        let outs: Vec<usize> = run(&f)
            .outputs
            .iter()
            .filter(|o| o.name.starts_with("car1_study."))
            .map(|o| o.shape.len())
            .collect();
        assert_eq!(outs, [3, 3]);
        // Only a used model is studied.
        assert!(apply(
            &mut f,
            &r,
            &Edit::Study {
                block: "leader".into()
            }
        )
        .is_err());
    }

    #[test]
    fn duplicated_blocks_and_uses_keep_their_values_and_wires_among_them() {
        let r = registry();
        let mut f = file("Platoon");
        let note = apply(
            &mut f,
            &r,
            &Edit::Duplicate {
                blocks: vec!["car3".into()],
            },
        )
        .unwrap();
        assert!(note.contains("car4"), "{note}");
        let car4 = f.blocks.iter().find(|b| b.name == "car4").unwrap();
        assert_eq!(car4.model.as_deref(), Some("follower"));
        assert_eq!(car4.params["mass"], ParamValue::Number(2500.0));
        // Its input is fed as car3's (ADR 0074); it runs on car3's clock.
        assert!(f
            .connections
            .iter()
            .any(|c| c.from == "car2/v" && c.to == "car4/lead"));
        let car3 = f.blocks.iter().find(|b| b.name == "car3").unwrap();
        assert_eq!(car4.clock, car3.clock);
        assert!(final_value(&f, "car4/car.v", 1.0).is_finite());
        // Two at once: the wire between them is copied, the ones from them
        // to the rest are not; car4's input is fed as car1's.
        let mut f = file("Platoon");
        apply(
            &mut f,
            &r,
            &Edit::Duplicate {
                blocks: vec!["car1".into(), "car2".into()],
            },
        )
        .unwrap();
        let names: Vec<&str> = f.blocks.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(&names[4..], ["car4", "car5"]);
        assert!(f
            .connections
            .iter()
            .any(|c| c.from == "car4/v" && c.to == "car5/lead"));
        assert!(f
            .connections
            .iter()
            .any(|c| c.from == "leader.v" && c.to == "car4/lead"));
        assert!(!f.connections.iter().any(|c| c.from == "car5/v"));
        // A block with equations.
        let mut f = file("Cruise");
        apply(
            &mut f,
            &r,
            &Edit::Duplicate {
                blocks: vec!["car".into()],
            },
        )
        .unwrap();
        let copy = f.blocks.iter().find(|b| b.name == "car1").unwrap();
        assert_eq!(copy.equations, f.blocks[0].equations);
    }

    #[test]
    fn a_review_clears_what_an_agent_marked() {
        // ADR 0107: a block's mark and those of the wires into it; the
        // model's with an empty name.
        let r = registry();
        let mut f = file("Cart-pole");
        f.agent = true;
        for b in &mut f.blocks {
            b.agent = true;
        }
        for c in &mut f.connections {
            c.agent = true;
        }
        let review = |f: &mut ModelFile, block: &str| {
            apply(
                f,
                &r,
                &Edit::Review {
                    block: block.into(),
                },
            )
            .unwrap();
        };
        review(&mut f, "control");
        let marked =
            |f: &ModelFile, name: &str| f.blocks.iter().find(|b| b.name == name).unwrap().agent;
        assert!(!marked(&f, "control") && marked(&f, "cartpole"));
        assert!(f
            .connections
            .iter()
            .filter(|c| c.to.starts_with("control."))
            .all(|c| !c.agent));
        assert!(f
            .connections
            .iter()
            .filter(|c| c.to.starts_with("cartpole."))
            .all(|c| c.agent));
        assert!(f.agent);
        review(&mut f, "");
        assert!(!f.agent);
        // A block not at this level: nothing to clear, and no error.
        review(&mut f, "nowhere");
        assert_eq!(
            Edit::SetParam {
                block: "b".into(),
                param: "p".into(),
                value: 1.0
            }
            .edited_block(),
            Some("b")
        );
        assert_eq!(
            Edit::Move {
                block: "b".into(),
                at: [0.0, 0.0]
            }
            .edited_block(),
            None
        );
    }

    #[test]
    fn a_mechanism_s_rows_change_and_its_names_follow() {
        // ADR 0105: renaming a joint and a body renames the ports and
        // parameters they make, and every wire, slider and scene binding
        // with them; a part that goes takes its wires (ADR 0106: forces
        // are parameters, driven by wires).
        use simsandbox_file::SceneValue;
        let r = registry();
        let mut f = file("Cart-pole");
        let entry = f
            .blocks
            .iter()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .clone();
        let mut bodies = entry.bodies.clone();
        bodies[0].insert("joint".into(), "rail".into());
        bodies[1].insert("name".into(), "arm".into());
        bodies[1].insert("parent".into(), "cart".into());
        apply(
            &mut f,
            &r,
            &Edit::SetMechanism {
                block: "cartpole".into(),
                bodies,
                settings: entry.settings.clone(),
                renames: vec![
                    ("slider".into(), "rail".into()),
                    ("pole".into(), "arm".into()),
                ],
            },
        )
        .unwrap();
        let wired = |f: &ModelFile, from: &str, to: &str| {
            f.connections.iter().any(|c| c.from == from && c.to == to)
        };
        assert!(wired(&f, "control.F", "cartpole.rail_force"));
        assert!(wired(&f, "cartpole.rail_position", "control.x"));
        assert!(wired(&f, "grab/fx", "cartpole.arm_fx"));
        assert!(f.controls.params.contains_key("cartpole.arm_mass"));
        // The scene draws the mechanism's own picture, which binds its
        // joints by name inside the block: nothing in the view to rename.
        let scene = &f.controls.views[0].scene;
        assert_eq!(scene.layers[0].other["template"], "cartpole/bodies");
        // The pose rows keep their names: they belong to no body.
        assert_eq!(
            scene.layers[2].bind["x"],
            SceneValue::Name("cartpole.x".into())
        );
        crate::Session::load("t", &f.to_json(), &r).unwrap();
        let text = f.to_json();
        assert!(
            !text.contains("cartpole.slider_") && !text.contains("cartpole.pole_"),
            "{text}"
        );
        // A body that goes takes the wires of what it made with it.
        let entry = f
            .blocks
            .iter()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .clone();
        apply(
            &mut f,
            &r,
            &Edit::SetMechanism {
                block: "cartpole".into(),
                bodies: entry.bodies[..1].to_vec(),
                settings: entry.settings,
                renames: Vec::new(),
            },
        )
        .unwrap();
        assert!(!f
            .connections
            .iter()
            .any(|c| c.to.starts_with("cartpole.arm_") || c.from.starts_with("cartpole.hinge_")));
        assert!(f.connections.iter().any(|c| c.to == "cartpole.rail_force"));
    }

    #[test]
    fn mass_from_shape_writes_a_uniform_body_s_numbers_into_its_row() {
        // ADR 0116 point 2: the cart-pole's rod pole, 1 m, 0.04 m wide.
        let r = registry();
        let mut f = file("Cart-pole");
        let entry = |f: &ModelFile| {
            f.blocks
                .iter()
                .find(|b| b.name == "cartpole")
                .unwrap()
                .clone()
        };
        // A value set beside the rows goes, so the row's is used.
        f.blocks
            .iter_mut()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .params
            .insert("pole_inertia".into(), ParamValue::Number(9.0));
        let note = apply(
            &mut f,
            &r,
            &Edit::MassFromShape {
                block: "cartpole".into(),
                body: "pole".into(),
                density: None,
            },
        )
        .unwrap();
        let pole = &entry(&f).bodies[1];
        let i = pole["inertia"].as_f64().unwrap();
        assert!(
            (i - 0.1 * (1.0 + 0.04 * 0.04) / 12.0).abs() < 1e-15,
            "{note}"
        );
        assert_eq!(pole["centre"], serde_json::json!([0.0, 0.5]));
        assert!(!entry(&f).params.contains_key("pole_inertia"));
        // With a density, the mass too: the cart's box, 0.4 × 0.2 m at
        // 25 kg/m², is 2 kg.
        apply(
            &mut f,
            &r,
            &Edit::MassFromShape {
                block: "cartpole".into(),
                body: "cart".into(),
                density: Some(25.0),
            },
        )
        .unwrap();
        let cart = &entry(&f).bodies[0];
        assert!((cart["mass"].as_f64().unwrap() - 2.0).abs() < 1e-12);
        // Refused: no such body, no such mechanism.
        let no = |block: &str, body: &str| {
            apply(
                &mut f.clone(),
                &r,
                &Edit::MassFromShape {
                    block: block.into(),
                    body: body.into(),
                    density: None,
                },
            )
            .unwrap_err()
        };
        assert!(no("cartpole", "wheel").contains("no body 'wheel'"));
        assert!(no("control", "pole").contains("no mechanism 'control'"));
    }

    #[test]
    fn repeat_copies_a_body_into_a_chain_as_one_edit() {
        // ADR 0116 point 7: the cart-pole's pole twice more, a triple
        // pendulum on the cart; it still loads and its definition lists
        // the new bodies' ports.
        let r = registry();
        let mut f = file("Cart-pole");
        let repeat = |f: &mut ModelFile, body: &str, n: usize| {
            apply(
                f,
                &r,
                &Edit::RepeatBody {
                    block: "cartpole".into(),
                    body: body.into(),
                    n,
                },
            )
        };
        let note = repeat(&mut f, "pole", 2).unwrap();
        assert!(
            note.contains("repeated pole 2 times: pole1 to pole2"),
            "{note}"
        );
        let rows = &f
            .blocks
            .iter()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .bodies;
        let parents: Vec<&str> = rows.iter().map(|b| b["parent"].as_str().unwrap()).collect();
        assert_eq!(parents, ["ground", "cart", "pole", "pole1"]);
        let s = crate::Session::load("t", &f.to_json(), &r).unwrap();
        let d = crate::definition::definition(&s, "cartpole").unwrap();
        let ports = d["ports"].as_array().unwrap();
        assert_eq!(ports.len(), 4);
        assert_eq!(ports[3][0]["names"], serde_json::json!(["hinge2_angle"]));
        // Refused: no such body, no copies.
        assert!(repeat(&mut f.clone(), "nope", 1)
            .unwrap_err()
            .contains("no body 'nope'"));
        assert!(repeat(&mut f, "pole", 0).is_err());
    }

    #[test]
    fn a_body_drawn_or_removed_in_the_sketch_is_one_edit() {
        // ADR 0116 point 5: a disc pinned on the cart's corner; the model
        // still checks, and the new body's ports and parameters exist.
        use simsandbox_mech::drawing::{Draw, Join, Tool};
        let r = registry();
        let mut f = file("Cart-pole");
        let note = apply(
            &mut f,
            &r,
            &Edit::SketchDraw {
                block: "cartpole".into(),
                draw: Draw {
                    tool: Tool::Disc,
                    from: [0.2, -0.1],
                    to: [0.25, -0.1],
                    join: Join::Pin,
                    tolerance: 0.01,
                },
            },
        )
        .unwrap();
        assert!(
            note.contains("drew disc1 on cart, turning on pin1"),
            "{note}"
        );
        let rows = |f: &ModelFile| {
            f.blocks
                .iter()
                .find(|b| b.name == "cartpole")
                .unwrap()
                .bodies
                .clone()
        };
        let names = |f: &ModelFile| -> Vec<String> {
            rows(f)
                .iter()
                .map(|b| b["name"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(names(&f), ["cart", "pole", "disc1"]);
        let s = crate::Session::load("t", &f.to_json(), &r).unwrap();
        assert!(s.params().iter().any(|p| p.key == "cartpole.disc1_radius"));
        // Removed again; then the pole with what hangs from it (nothing).
        let note = apply(
            &mut f,
            &r,
            &Edit::RemoveBody {
                block: "cartpole".into(),
                body: "disc1".into(),
                children: true,
            },
        )
        .unwrap();
        assert!(note.contains("removed disc1"), "{note}");
        assert_eq!(names(&f), ["cart", "pole"]);
        // Refused: a body that is not there, a drawing that is no body.
        let e = apply(
            &mut f.clone(),
            &r,
            &Edit::RemoveBody {
                block: "cartpole".into(),
                body: "nope".into(),
                children: false,
            },
        )
        .unwrap_err();
        assert!(e.contains("no body 'nope'"), "{e}");
        let e = apply(
            &mut f,
            &r,
            &Edit::SketchDraw {
                block: "cartpole".into(),
                draw: Draw {
                    tool: Tool::Rod,
                    from: [1.0, 1.0],
                    to: [1.0, 1.0],
                    join: Join::Pin,
                    tolerance: 0.01,
                },
            },
        )
        .unwrap_err();
        assert!(e.contains("far end"), "{e}");
    }

    #[test]
    fn a_sketch_drag_writes_its_column_as_one_edit() {
        // ADR 0116 point 4: the cart-pole's hinge dragged on the cart, a
        // value set beside the rows for it going.
        use simsandbox_mech::sketch::Handle;
        let r = registry();
        let mut f = file("Cart-pole");
        let mech = |f: &mut ModelFile| {
            f.blocks
                .iter_mut()
                .find(|b| b.name == "cartpole")
                .unwrap()
                .clone()
        };
        f.blocks
            .iter_mut()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .params
            .insert("hinge_at_y".into(), ParamValue::Number(0.3));
        let drag = |f: &mut ModelFile, handle: Handle, to: [f64; 2]| {
            apply(
                f,
                &r,
                &Edit::SketchDrag {
                    block: "cartpole".into(),
                    handle,
                    to,
                },
            )
        };
        let note = drag(&mut f, Handle::Pin { row: 1 }, [0.1, 0.05]).unwrap();
        assert!(note.contains("moved joint hinge"), "{note}");
        let e = mech(&mut f);
        assert_eq!(e.bodies[1]["at"], serde_json::json!([0.1, 0.05]));
        assert!(!e.params.contains_key("hinge_at_y"));
        // The cart slid to 0.25 at the start.
        drag(
            &mut f,
            Handle::Body {
                row: 0,
                from: [0.1, -0.05],
            },
            [0.35, -0.05],
        )
        .unwrap();
        assert_eq!(
            mech(&mut f).bodies[0]["start"],
            serde_json::json!([0.25, 0.0])
        );
        // Refused: no mechanism, no row.
        let e = drag(&mut f.clone(), Handle::Pin { row: 7 }, [0.0, 0.0]).unwrap_err();
        assert!(e.contains("no body in row 7"), "{e}");
        let e = apply(
            &mut f,
            &r,
            &Edit::SketchDrag {
                block: "control".into(),
                handle: Handle::Pin { row: 0 },
                to: [0.0, 0.0],
            },
        )
        .unwrap_err();
        assert!(e.contains("no mechanism"), "{e}");
    }

    #[test]
    fn renames_reach_names_standing_alone_scenes_and_inputs() {
        use simsandbox_file::SceneValue;
        let r = registry();
        let rename = |f: &mut ModelFile, from: &str, to: &str| {
            apply(
                f,
                &r,
                &Edit::Rename {
                    from: from.into(),
                    to: to.into(),
                },
            )
            .unwrap();
        };
        // A scene's bindings, its frames' poses (ADR 0093).
        let mut f = file("own view");
        rename(&mut f, "bob", "pend");
        let scene = &f.controls.views[1].scene;
        assert_eq!(
            scene.frames["rod"].angle,
            Some(SceneValue::Name("pend.angle".into()))
        );
        // A parameter it binds (ADR 0102), as the slider's key is.
        assert_eq!(
            scene.layers[1].bind["x2"],
            SceneValue::Name("pend.L".into())
        );
        assert!(f.controls.params.contains_key("pend.L"));
        crate::Session::load("t", &f.to_json(), &r).unwrap();
        // Its grabs and bindings, and the view a pointer is driven by
        // (`controls.inputs`, keyed by the bare block name).
        let mut f = file("Grab the bob");
        rename(&mut f, "hand", "pointer");
        rename(&mut f, "bob", "pend");
        let layers = &f.controls.views[0].scene.layers;
        assert_eq!(layers[3].grab.as_deref(), Some("pointer"));
        assert_eq!(layers[2].bind["x2"], SceneValue::Name("pointer.x".into()));
        assert_eq!(layers[3].bind["x"], SceneValue::Name("pend.x".into()));
        let text = f.to_json();
        assert!(
            !text.contains("\"hand") && !text.contains("\"bob"),
            "{text}"
        );
        let mut f = file("Drag the bob");
        assert!(f.controls.inputs.contains_key("hand"));
        rename(&mut f, "hand", "pointer");
        assert_eq!(f.controls.inputs.keys().collect::<Vec<_>>(), ["pointer"]);
        // A group's members are bare names too.
        let mut f = file("oscillators");
        f.groups = vec![simsandbox_file::GroupEntry {
            blocks: vec!["a".into(), "b".into()],
            method: Default::default(),
        }];
        rename(&mut f, "a", "first");
        assert_eq!(f.groups[0].blocks, ["first", "b"]);
        // Deleted, the pointer is driven by nothing and grabbed by no
        // layer.
        let mut f = file("Grab the bob");
        apply(
            &mut f,
            &r,
            &Edit::Delete {
                block: "hand".into(),
            },
        )
        .unwrap();
        assert!(f.controls.views[0]
            .scene
            .layers
            .iter()
            .all(|l| l.grab.is_none()));
        let mut f = file("Drag the bob");
        apply(
            &mut f,
            &r,
            &Edit::Delete {
                block: "hand".into(),
            },
        )
        .unwrap();
        assert!(f.controls.inputs.is_empty());
    }

    #[test]
    fn open_nodes_follow_renames_and_deletions() {
        let r = registry();
        let mut f = file("Platoon");
        f.controls.open = vec!["car1".into(), "car2".into()];
        let rename = Edit::Rename {
            from: "car1".into(),
            to: "first".into(),
        };
        apply(&mut f, &r, &rename).unwrap();
        apply(
            &mut f,
            &r,
            &Edit::Delete {
                block: "car2".into(),
            },
        )
        .unwrap();
        assert_eq!(f.controls.open, ["first"]);
    }

    #[test]
    fn grouping_blocks_keeps_the_model_and_its_numbers() {
        let r = registry();
        let before = file("Cruise");
        let v = final_value(&before, "car.v", 5.0);
        // The controller alone: crossing wires become an input block and a
        // declared output of the model made (ADR 0068).
        let mut f = before.clone();
        let note = apply(
            &mut f,
            &r,
            &Edit::GroupModel {
                blocks: vec!["cruise".into()],
            },
        )
        .unwrap();
        assert!(note.contains("model1"), "{note}");
        let def = simsandbox_file::compose::read_definition("model1", &f.models["model1"]).unwrap();
        assert!(def
            .blocks
            .iter()
            .any(|b| b.name == "v" && b.type_name == "input.value"));
        assert_eq!(def.outputs[0].name, "F");
        assert!(f
            .connections
            .iter()
            .any(|c| c.from == "car.v" && c.to == "group1/v"));
        assert!(f.controls.params.contains_key("group1/cruise.kp"));
        assert_eq!(final_value(&f, "car.v", 5.0), v);
        // Both blocks: no wires left, the same numbers.
        let mut f = before.clone();
        apply(
            &mut f,
            &r,
            &Edit::GroupModel {
                blocks: vec!["car".into(), "cruise".into()],
            },
        )
        .unwrap();
        assert!(f.connections.is_empty());
        assert_eq!(final_value(&f, "group1/car.v", 5.0), v);
        // Uses whose values are formulas of the model's parameters: they
        // come in as the new model's parameters.
        let mut p = file("Platoon");
        let v3 = final_value(&p, "car3/car.v", 5.0);
        apply(
            &mut p,
            &r,
            &Edit::GroupModel {
                blocks: vec!["car1".into(), "car2".into()],
            },
        )
        .unwrap();
        let def = simsandbox_file::compose::read_definition("model1", &p.models["model1"]).unwrap();
        assert!(def.params.contains_key("kp") && def.params.contains_key("ki"));
        assert_eq!(
            p.blocks.last().unwrap().params["kp"],
            ParamValue::Formula("kp".into())
        );
        assert_eq!(final_value(&p, "car3/car.v", 5.0), v3);
        // And a model can be renamed: its uses follow, inside others too.
        apply(
            &mut p,
            &r,
            &Edit::RenameModel {
                from: "follower".into(),
                to: "chaser".into(),
            },
        )
        .unwrap();
        assert!(p
            .blocks
            .iter()
            .any(|b| b.model.as_deref() == Some("chaser")));
        assert!(p.models["model1"].to_string().contains("chaser"));
        assert_eq!(final_value(&p, "car3/car.v", 5.0), v3);
        // Outputs offered and withdrawn.
        apply(
            &mut p,
            &r,
            &Edit::DeclareOutput {
                name: "speed".into(),
                from: "leader.v".into(),
            },
        )
        .unwrap();
        assert_eq!(p.outputs[0].from, "leader.v");
        assert!(apply(
            &mut p,
            &r,
            &Edit::DeclareOutput {
                name: "speed".into(),
                from: "leader.v".into()
            }
        )
        .is_err());
        apply(
            &mut p,
            &r,
            &Edit::RemoveOutput {
                name: "speed".into(),
            },
        )
        .unwrap();
        assert!(p.outputs.is_empty());
    }

    #[test]
    fn every_example_has_a_diagram_without_dangling_wires() {
        let r = registry();
        for e in EXAMPLES {
            let (f, _) = ModelFile::from_json(e.text).unwrap();
            let d =
                simsandbox_core::reading::in_folder(e.folder().as_deref(), || Diagram::new(&f, &r));
            assert_eq!(d.nodes.len(), f.blocks.len(), "{}", e.name);
            assert_eq!(d.wires.len(), f.connections.len(), "{}", e.name);
            assert!(d.nodes.iter().all(|n| n.error.is_none()), "{}", e.name);
            // No two nodes overlap.
            for (i, a) in d.nodes.iter().enumerate() {
                for b in &d.nodes[i + 1..] {
                    let apart = a.at[0] + NODE_WIDTH <= b.at[0]
                        || b.at[0] + NODE_WIDTH <= a.at[0]
                        || a.at[1] + a.height() <= b.at[1]
                        || b.at[1] + b.height() <= a.at[1];
                    assert!(apart, "{}: {} and {} overlap", e.name, a.name, b.name);
                }
            }
        }
    }
}

/// ADR 0110 step 3: a value inside a use, exposed or changed in its model.
#[cfg(test)]
mod inside_tests {
    use super::*;
    use crate::compose::run_composition;
    use crate::examples::{registry, EXAMPLES};
    use serde_json::json;

    fn platoon() -> serde_json::Value {
        let text = EXAMPLES
            .iter()
            .find(|e| e.name.starts_with("Platoon"))
            .unwrap()
            .text;
        serde_json::from_str(text).unwrap()
    }

    fn v_of(text: &str, signal: &str) -> Vec<u64> {
        run_composition(text, &registry(), Some(10.0))
            .unwrap()
            .values(signal)
            .unwrap()
            .iter()
            .map(|v| v.to_bits())
            .collect()
    }

    #[test]
    fn exposing_a_value_inside_keeps_what_set_it_by_path() {
        let mut v = platoon();
        v["run"]["inputs"] = json!([{"t": 5.0, "set": "car2/car.c", "to": 80.0}]);
        v["controls"]["params"]["car1/car.c"] = json!({"slider": true});
        let text = v.to_string();
        let (mut file, _) = ModelFile::from_json(&text).unwrap();
        let r = registry();
        let edit = Edit::ExposeInside {
            key: "car2/car.c".into(),
        };
        let note = apply_in(&mut file, &Scope::Model, &r, &edit).unwrap();
        assert!(note.contains("'c'"), "{note}");
        let def = file.blocks[1].resolved.as_ref().unwrap();
        assert_eq!(def.params["c"].value, 50.0);
        assert_eq!(file.run.inputs[0].set, "car2.c");
        assert!(file.controls.params.contains_key("car1.c"));
        assert!(!file.controls.params.contains_key("car1/car.c"));
        // The same run: the schedule sets car2's c at 5 s, by name now.
        let after = file.to_json();
        for s in ["car2/car.v", "car3/car.v"] {
            assert_eq!(v_of(&text, s), v_of(&after, s), "{s}");
        }
        // A block of the model itself is not inside a use.
        let bad = Edit::ExposeInside {
            key: "leader.T".into(),
        };
        assert!(apply_in(&mut file, &Scope::Model, &r, &bad).is_err());
    }

    #[test]
    fn changing_a_value_in_the_model_changes_every_use() {
        let text = platoon().to_string();
        let (mut file, _) = ModelFile::from_json(&text).unwrap();
        let r = registry();
        let edit = Edit::SetInside {
            key: "car1/car.c".into(),
            value: 80.0,
        };
        apply_in(&mut file, &Scope::Model, &r, &edit).unwrap();
        let after = file.to_json();
        let mut by_hand = platoon();
        let car = &mut by_hand["models"]["follower"]["blocks"][0];
        assert_eq!(car["name"], "car");
        car["params"]["c"] = json!(80.0);
        for s in ["car1/car.v", "car3/car.v"] {
            assert_eq!(v_of(&after, s), v_of(&by_hand.to_string(), s), "{s}");
            assert_ne!(v_of(&after, s), v_of(&text, s), "{s}");
        }
        // Set by a formula in the model: change that instead.
        let formula = Edit::SetInside {
            key: "car1/car.m".into(),
            value: 2.0,
        };
        let e = apply_in(&mut file, &Scope::Model, &r, &formula).unwrap_err();
        assert!(e.contains("set by 'mass'"), "{e}");
    }
}

/// The line of typed equations declaring `word name` (`param k …`).
pub(crate) fn declaring_line(lines: &[String], word: &str, name: &str) -> Option<usize> {
    lines.iter().position(|l| {
        l.trim_start()
            .strip_prefix(word)
            .and_then(|r| r.strip_prefix(' '))
            .and_then(|r| r.trim_start().strip_prefix(name))
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', '[', '=']))
    })
}

/// [`Edit::MakeInput`] at a level.
fn make_input(l: &mut Subsystem, key: &str) -> Result<String, String> {
    let (block, name) = key
        .split_once('.')
        .ok_or_else(|| format!("'{key}' is not 'block.param'"))?;
    let entry = l
        .blocks
        .iter_mut()
        .find(|b| b.name == block)
        .ok_or_else(|| format!("no block '{block}'"))?;
    if entry.type_name == simsandbox_eq::registry::EQUATIONS {
        let k = declaring_line(&entry.equations, "param", name)
            .ok_or_else(|| format!("{block} declares no 'param {name}' line"))?;
        let line = entry.equations[k].clone();
        let indent = line.len() - line.trim_start().len();
        entry.equations[k] = format!(
            "{}input {}",
            &line[..indent],
            &line[indent + "param ".len()..]
        );
        return Ok(format!(
            "{block}.{name} is an input with a default: wire it"
        ));
    }
    if !entry.inputs.iter().any(|i| i == name) {
        entry.inputs.push(name.to_string());
    }
    Ok(format!(
        "{block}.{name} is an input with a default: wire it"
    ))
}

/// [`Edit::MakeParameter`] at a level.
fn make_parameter(l: &mut Subsystem, key: &str) -> Result<String, String> {
    let (block, name) = key
        .split_once('.')
        .ok_or_else(|| format!("'{key}' is not 'block.input'"))?;
    if l.connections.iter().any(|c| c.to == key) {
        return Err(format!("a wire feeds {key}: remove it first"));
    }
    let entry = l
        .blocks
        .iter_mut()
        .find(|b| b.name == block)
        .ok_or_else(|| format!("no block '{block}'"))?;
    if entry.type_name == simsandbox_eq::registry::EQUATIONS {
        let k = declaring_line(&entry.equations, "input", name)
            .filter(|&k| entry.equations[k].contains('='))
            .ok_or_else(|| format!("{block} has no 'input {name} = …' line"))?;
        let line = entry.equations[k].clone();
        let indent = line.len() - line.trim_start().len();
        entry.equations[k] = format!(
            "{}param {}",
            &line[..indent],
            &line[indent + "input ".len()..]
        );
        return Ok(format!("{block}.{name} is a parameter"));
    }
    let before = entry.inputs.len();
    entry.inputs.retain(|i| i != name);
    if entry.inputs.len() == before {
        return Err(format!(
            "{key} is not an input this model made (a type's inputs stay inputs)"
        ));
    }
    entry.show.retain(|p| p != name);
    Ok(format!("{block}.{name} is a parameter"))
}
