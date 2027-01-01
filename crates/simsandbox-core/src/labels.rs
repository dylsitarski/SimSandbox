//! How far a model's results are to be trusted (ADR 0004): its speed and
//! accuracy, the blocks that set each limit, and the wires whose value is
//! held over the step, an error the accuracy label does not show
//! (ADR 0002).

use crate::block::{AccuracyClass, Exactness, MethodLabels, SpeedClass, TimeSemantics};
use crate::graph::{BlockId, Connection, Model};

/// A block that sets a limit, and the method it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limit {
    pub block: String,
    pub method: String,
}

/// A wire between parts stepped apart whose value changes within the
/// step: its end reads it as it was at the start of the step, an error of
/// the order of the step whatever the methods' own accuracy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldWire {
    /// `block.port`, by the blocks' full names.
    pub from: String,
    pub to: String,
}

/// The labels of a model, or of some of its blocks, and what sets them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelLabels {
    pub labels: MethodLabels,
    /// The blocks as slow as the model. Empty when it is real-time:
    /// nothing limits it.
    pub speed: Vec<Limit>,
    /// The blocks as inaccurate as the model. Empty at the most a method
    /// may declare ([`AccuracyClass::Quantitative`], ADR 0061).
    pub accuracy: Vec<Limit>,
    /// Its least exact block's (ADR 0082), and the blocks that are. None
    /// when all are exact.
    pub exactness: Exactness,
    pub inexact: Vec<Limit>,
    pub held: Vec<HeldWire>,
    /// The blocks whose labels are what their plugins' authors say (ADR
    /// 0123 point 11).
    pub stated: Vec<String>,
}

impl ModelLabels {
    /// The same with every block's name as `f` gives it: as a model names
    /// its own blocks, for a model used by another. Wires with an end `f`
    /// does not know are left out.
    pub fn named(mut self, f: impl Fn(&str) -> Option<String>) -> Self {
        let limits = self.speed.iter_mut().chain(&mut self.accuracy);
        for l in limits.chain(&mut self.inexact) {
            if let Some(n) = f(&l.block) {
                l.block = n;
            }
        }
        for s in &mut self.stated {
            if let Some(n) = f(s) {
                *s = n;
            }
        }
        self.held = self
            .held
            .iter()
            .filter_map(|w| {
                Some(HeldWire {
                    from: f(&w.from)?,
                    to: f(&w.to)?,
                })
            })
            .collect();
        self
    }
}

impl Model {
    /// The labels of the whole model.
    pub fn labels(&self) -> Option<ModelLabels> {
        self.labels_of(|_| true)
    }

    /// The labels of the blocks `of` accepts. A block in a fused group
    /// counts with the group's method instead of its own, but for one that
    /// gives where a system comes to rest: it searches within the group's
    /// steps.
    pub fn labels_of(&self, of: impl Fn(BlockId) -> bool) -> Option<ModelLabels> {
        let blocks: Vec<(BlockId, MethodLabels, &str)> = self
            .block_ids()
            .filter(|&id| of(id))
            .map(|id| {
                let steady = self.blocks[id.0].as_steady().is_some();
                let method = match self.group_of(id) {
                    Some(g) if !steady => self.groups[g].method(),
                    _ => self.blocks[id.0].method(),
                };
                (id, method.labels, method.name.as_str())
            })
            .collect();
        let labels = MethodLabels::combine(blocks.iter().map(|b| b.1))?;
        let limits = |sets: &dyn Fn(MethodLabels) -> bool| -> Vec<Limit> {
            blocks
                .iter()
                // A formula in a fused group does not decide its method.
                .filter(|(id, l, _)| {
                    let formula = self.is_algebraic(*id) && self.blocks[id.0].as_steady().is_none();
                    sets(*l) && !(self.group_of(*id).is_some() && formula)
                })
                .map(|(id, _, method)| Limit {
                    block: self.name_of(*id),
                    method: (*method).to_string(),
                })
                .collect()
        };
        let exact = |id: BlockId| self.blocks[id.0].spec().exactness;
        let exactness = blocks.iter().map(|b| exact(b.0)).max().unwrap_or_default();
        Some(ModelLabels {
            exactness,
            inexact: blocks
                .iter()
                .filter(|(id, _, _)| exactness > Exactness::Exact && exact(*id) == exactness)
                .map(|(id, _, method)| Limit {
                    block: self.name_of(*id),
                    method: (*method).to_string(),
                })
                .collect(),
            labels,
            speed: match labels.speed {
                SpeedClass::RealTime => Vec::new(),
                s => limits(&|l| l.speed == s),
            },
            accuracy: match labels.accuracy {
                AccuracyClass::Qualitative => limits(&|l| l.accuracy == labels.accuracy),
                _ => Vec::new(),
            },
            stated: self
                .block_ids()
                .filter(|&id| of(id) && self.blocks[id.0].method().stated)
                .map(|id| self.name_of(id))
                .collect(),
            held: self
                .held_wires()
                .into_iter()
                .filter(|c| of(c.from.block) && of(c.to.block))
                .map(|c| HeldWire {
                    from: format!("{}.{}", self.name_of(c.from.block), c.from.port),
                    to: format!("{}.{}", self.name_of(c.to.block), c.to.port),
                })
                .collect(),
        })
    }

    fn name_of(&self, id: BlockId) -> String {
        self.blocks[id.0].spec().name.clone()
    }

    /// The wires between parts stepped apart (ADR 0002) that are held over
    /// each step while their value changes within it, driven parameters
    /// (ADR 0075) included. Not one from a value that only changes between
    /// steps (an input, a map), nor one into a block that only reads it at
    /// an instant (a formula, a map, a study).
    pub fn held_wires(&self) -> Vec<&Connection> {
        let mut changes = vec![None; self.len()];
        self.connections()
            .iter()
            .chain(self.drives())
            .filter(|c| {
                let (a, b) = (c.from.block, c.to.block);
                let together = self.group_of(a).is_some() && self.group_of(a) == self.group_of(b);
                let steps = self.group_of(b).is_some()
                    || matches!(
                        self.blocks[b.0].spec().time,
                        TimeSemantics::Continuous | TimeSemantics::FixedStep { .. }
                    );
                a != b && !together && steps && self.changes_within_a_step(a, &mut changes)
            })
            .collect()
    }

    /// Whether a block's outputs change within a step: it advances in
    /// time itself, or is computed from time or from one that does.
    fn changes_within_a_step(&self, id: BlockId, known: &mut Vec<Option<bool>>) -> bool {
        if let Some(k) = known[id.0] {
            return k;
        }
        // Around an algebraic loop, by the rest of it.
        known[id.0] = Some(false);
        let spec = self.blocks[id.0].spec();
        let changes = match spec.time {
            TimeSemantics::Continuous | TimeSemantics::FixedStep { .. } => true,
            TimeSemantics::DiscreteEvent => false,
            TimeSemantics::Stateless => {
                let fed: Vec<BlockId> = self
                    .connections()
                    .iter()
                    .chain(self.drives())
                    .filter(|c| c.to.block == id)
                    .map(|c| c.from.block)
                    .collect();
                spec.reads_t() || fed.iter().any(|&b| self.changes_within_a_step(b, known))
            }
        };
        known[id.0] = Some(changes);
        changes
    }
}
