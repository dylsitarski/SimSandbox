//! Going on from another run's point (ADR 0125 point 4): states by name,
//! and what is refused.

use simsandbox_core::block::Shape;
use simsandbox_core::block::{
    AccuracyClass, Block, BlockSpec, Domain, MethodSpec, PortSpec, SpeedClass, StepContext, StepIo,
};
use simsandbox_core::graph::Model;
use simsandbox_core::sim::{Origin, Simulator};
use simsandbox_core::units::Unit;
use simsandbox_core::Result;

/// Each state decays by Euler from 1, and is an output of its name.
struct Decays {
    spec: BlockSpec,
    method: MethodSpec,
}

impl Decays {
    fn new(name: &str, states: &[(&str, Unit)]) -> Self {
        let mut spec = BlockSpec::new(name, Domain::Equations);
        for (k, (s, unit)) in states.iter().enumerate() {
            spec = spec
                .port(PortSpec::output(s, *unit, Shape::Scalar).from_state(k))
                .state(s);
        }
        Self {
            spec,
            method: MethodSpec::new("euler", SpeedClass::RealTime, AccuracyClass::Qualitative),
        }
    }
}

impl Block for Decays {
    fn spec(&self) -> &BlockSpec {
        &self.spec
    }
    fn method(&self) -> &MethodSpec {
        &self.method
    }
    fn init(&mut self, _params: &[f64], state: &mut [f64]) -> Result<()> {
        state.fill(1.0);
        Ok(())
    }
    fn do_step(&mut self, ctx: StepContext, io: StepIo<'_>) -> Result<()> {
        io.state.iter_mut().for_each(|x| *x -= ctx.dt * *x);
        self.compute_outputs(ctx.t + ctx.dt, io)
    }
    fn compute_outputs(&self, _t: f64, io: StepIo<'_>) -> Result<()> {
        io.outputs.copy_from_slice(io.state);
        Ok(())
    }
}

const NONE: Unit = Unit::DIMENSIONLESS;

fn simulator(blocks: &[(&str, &[(&str, Unit)])]) -> Simulator {
    let mut model = Model::new();
    for (name, states) in blocks {
        model.add(Box::new(Decays::new(name, states)));
    }
    Simulator::new(model, 0.0).unwrap()
}

fn origin(block: &str, unchanged: bool, states: &[(&str, &str)]) -> Option<Origin> {
    Some(Origin {
        block: block.into(),
        unchanged,
        states: states
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    })
}

#[test]
fn states_go_on_by_name_and_new_ones_start() {
    let metre = Unit::parse("m").unwrap();
    let mut old = simulator(&[
        ("a", &[("x", NONE), ("y", NONE), ("z", NONE)]),
        ("gone", &[("q", NONE)]),
    ]);
    for _ in 0..5 {
        old.step(0.1).unwrap();
    }
    let was = old.point().unwrap();
    let v = was.blocks[0].state[0];
    // Another order, one renamed, one in another unit, one new; a block
    // renamed and one new.
    let mut new = simulator(&[
        ("b", &[("n", NONE), ("y", metre), ("w", NONE), ("x", NONE)]),
        ("c", &[("p", NONE)]),
    ]);
    let from = |name: &str| {
        (name == "b")
            .then(|| origin("a", false, &[("z", "w")]))
            .flatten()
    };
    let went = new.go_on_from(&was, &from, true).unwrap();
    assert_eq!(went.started, ["b.n", "b.y", "c"]);
    let now = new.point().unwrap();
    assert_eq!((now.t, now.step), (was.t, was.step));
    assert_eq!(now.blocks[0].state, [1.0, 1.0, v, v]);
    assert_eq!(now.blocks[0].outputs, now.blocks[0].state);
    assert_eq!(now.blocks[1].state, [1.0]);
}

#[test]
fn a_point_of_the_same_model_goes_on_bit_for_bit() {
    let blocks: &[(&str, &[(&str, Unit)])] = &[("a", &[("x", NONE)]), ("b", &[("y", NONE)])];
    let (mut old, mut new) = (simulator(blocks), simulator(blocks));
    old.step(0.1).unwrap();
    let from = |name: &str| origin(name, true, &[]);
    let went = new.go_on_from(&old.point().unwrap(), &from, false).unwrap();
    assert!(went.started.is_empty());
    for _ in 0..3 {
        old.step(0.1).unwrap();
        new.step(0.1).unwrap();
    }
    assert_eq!(old.point().unwrap(), new.point().unwrap());
}
