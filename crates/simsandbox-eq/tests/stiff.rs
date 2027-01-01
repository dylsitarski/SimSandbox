//! The implicit methods' Jacobians and tolerances (ADR 0127 point 5),
//! against known solutions: states of very different sizes, settled
//! states, groups, and each way to take the Jacobian.

use simsandbox_core::block::{Block, BlockSpec, Domain, Equations, PortSpec, Shape};
use simsandbox_core::graph::Model;
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_core::sim::Simulator;
use simsandbox_core::units::Unit;
use simsandbox_core::Result;
use simsandbox_eq::integrators::GroupIntegrator;
use simsandbox_eq::ode::{OdeBlock, OdeSystem};
use simsandbox_eq::Integrator;

fn build(name: &str, lines: &[&str], method: &MethodSettings) -> Box<dyn Block> {
    let mut r = Registry::new();
    simsandbox_eq::registry::register(&mut r).unwrap();
    let c = BlockConfig {
        method: method.clone(),
        definition: lines.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    };
    r.build(simsandbox_eq::registry::EQUATIONS, name, &c)
        .unwrap()
}

/// The states after `steps` steps of `dt`.
fn run(lines: &[&str], method: &MethodSettings, dt: f64, steps: usize) -> Result<Vec<f64>> {
    let mut m = Model::new();
    let id = m.add(build("b", lines, method));
    let mut s = Simulator::new(m, 0.0).unwrap();
    for _ in 0..steps {
        s.step(dt)?;
    }
    Ok(s.state(id).to_vec())
}

const METHODS: [&str; 2] = ["backward_euler", "trbdf2"];

/// Each method, by exact derivatives and by differences.
fn methods() -> Vec<MethodSettings> {
    METHODS
        .iter()
        .flat_map(|m| ["exact", "differences"].map(|j| MethodSettings::new(m).with("jacobian", j)))
        .collect()
}

/// A trace of 1e-12 made at a fixed rate and lost by a second-order
/// reaction whose speed depends on a temperature of 300 to 400. Its loss
/// takes some 0.04 s at the start and 0.6 s at the end, so it follows the
/// temperature: `y = √(1e-12 / k(T))`, less 1% for its lag.
fn trace(rate: &str, k: &str, y0: &str) -> Vec<String> {
    vec![
        "param T0 = 400".into(),
        format!("param y0 = {y0}"),
        "dT/dt = -0.1*(T - 300)".into(),
        format!("dy/dt = {rate} - {k}*y^2*exp(10 - 3000/T)"),
    ]
}

fn balance(t: f64, rate: f64, k: f64) -> f64 {
    (rate / (k * (10.0 - 3000.0 / t).exp())).sqrt()
}

/// Before 2027-01-01 these gave values up to 46 times too large: the
/// trace's corrections were compared with the temperature.
#[test]
fn a_trace_beside_a_temperature_is_solved_as_well_as_the_temperature() {
    let lines = trace("1e-12", "1e12", "1e-12");
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    for m in methods() {
        for (dt, steps) in [(0.1, 200), (0.01, 2000)] {
            let x = run(&lines, &m, dt, steps).unwrap();
            let want = balance(x[0], 1e-12, 1e12);
            assert!(
                (x[1] / want - 1.0).abs() < 0.02,
                "{m:?} dt {dt}: {} at T = {}, balance {want}",
                x[1],
                x[0]
            );
        }
    }
}

/// The same system with the trace in units a thousand million times
/// smaller and larger gives the same trace.
#[test]
fn other_units_give_the_same_trace() {
    for m in methods() {
        let of = |rate: &str, k: &str, y0: &str| {
            let lines = trace(rate, k, y0);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            run(&lines, &m, 0.01, 1000).unwrap()[1]
        };
        let y = of("1e-12", "1e12", "1e-12");
        for (scale, other) in [
            (1e9, of("1e-3", "1e3", "1e-3")),
            (1e-9, of("1e-21", "1e21", "1e-21")),
        ] {
            let ratio = other / scale / y;
            assert!((ratio - 1.0).abs() < 1e-8, "{m:?}: {ratio}");
        }
    }
}

/// A stage without a solution is an error, not the value it stopped at:
/// TR-BDF2's first stage where the trace falls a thousand times faster
/// than the step leaves `a·y² + y + c = 0` without a real root. Backward
/// Euler's has one, and comes to the balance.
#[test]
fn a_stage_without_a_solution_is_an_error() {
    let lines = trace("1e-12", "1e12", "1e-9");
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    for jacobian in ["exact", "differences"] {
        let m = MethodSettings::new("trbdf2").with("jacobian", jacobian);
        let e = run(&lines, &m, 0.1, 1).unwrap_err().to_string();
        assert!(e.contains("did not converge"), "{jacobian}: {e}");
        assert!(e.contains("backward_euler"), "{jacobian}: {e}");
        let m = MethodSettings::new("backward_euler").with("jacobian", jacobian);
        let x = run(&lines, &m, 0.1, 200).unwrap();
        let off = x[1] / balance(x[0], 1e-12, 1e12) - 1.0;
        assert!(off.abs() < 0.02, "{jacobian}: {x:?}");
    }
}

/// Robertson's reactions, three states 1, 1e-5 and 1 apart: the values at
/// t = 40 of Hairer and Wanner's tables.
#[test]
fn robertsons_reactions() {
    let lines = [
        "state a = 1",
        "state b = 0",
        "state c = 0",
        "da/dt = -0.04*a + 1e4*b*c",
        "db/dt = 0.04*a - 1e4*b*c - 3e7*b^2",
        "dc/dt = 3e7*b^2",
    ];
    let want = [0.715_827_068_8, 9.185_534_765e-6, 0.284_163_745_7];
    for m in methods() {
        let within = if m.name == "trbdf2" { 1e-5 } else { 2e-3 };
        let x = run(&lines, &m, 0.01, 4000).unwrap();
        for (x, want) in x.iter().zip(want) {
            assert!((x / want - 1.0).abs() < within, "{m:?}: {x} against {want}");
        }
        // Nothing is made or lost.
        assert!((x.iter().sum::<f64>() - 1.0).abs() < 1e-9, "{m:?}: {x:?}");
    }
}

/// A spring that has come to rest: its speed should be 0 and is what the
/// rounding of its length leaves, smaller than any part of itself can be
/// solved to. It stays at rest and is no error, however long.
#[test]
fn settled_states_are_no_error() {
    let cases: [(&[&str], f64); 4] = [
        // About its length, 1.
        (
            &[
                "state x = 1.5",
                "state v = 0",
                "dx/dt = v",
                "dv/dt = -1000*(x - 1) - 80*v",
            ],
            1.0,
        ),
        // About 0, its force from ends far away.
        (
            &[
                "state x = 0.5",
                "state v = 0",
                "dx/dt = v",
                "dv/dt = -1000*((x + 7.3) - 7.3) - 80*v",
            ],
            0.0,
        ),
        // The same beside a temperature.
        (
            &[
                "state x = 0.5",
                "state v = 0",
                "state T = 400",
                "dx/dt = v",
                "dv/dt = -1000*((x + 7.3) - 7.3) - 80*v",
                "dT/dt = 300 - T",
            ],
            1e-300,
        ),
        // Two forces that cancel.
        (
            &[
                "state x = 0.5",
                "state v = 0",
                "dx/dt = v",
                "dv/dt = 1e6*(1.1 - x) - 1e6*(x + 0.7) - 800*v",
            ],
            0.2,
        ),
    ];
    for m in methods() {
        for (lines, rest) in &cases {
            // All at rest at 0: only the model knows how near is enough.
            let m = match rest {
                0.0 => m.clone().with("atol", 1e-13),
                _ => m.clone(),
            };
            let x = run(lines, &m, 0.01, 5000).unwrap_or_else(|e| panic!("{m:?} {lines:?}: {e}"));
            assert!((x[0] - rest).abs() < 1e-12, "{m:?} {lines:?}: {x:?}");
            assert!(x[1].abs() < 1e-9, "{m:?} {lines:?}: {x:?}");
        }
    }
}

/// `atol`: corrections under it count as 0. Options are checked.
#[test]
fn options_are_read_and_checked() {
    let of = |m: MethodSettings| Integrator::from_settings(&m);
    for m in METHODS {
        let m = MethodSettings::new(m);
        let plain = of(m.clone()).unwrap();
        assert_eq!(plain, of(m.clone().with("jacobian", "exact")).unwrap());
        let other = of(m
            .clone()
            .with("jacobian", "differences")
            .with("atol", 1e-15))
        .unwrap();
        assert_eq!(of(other.settings()).unwrap(), other);
        // Blocks are solved together only with the same options.
        assert_ne!(plain.method_spec().name, other.method_spec().name);
        for bad in [
            m.clone().with("jacobian", "guess"),
            m.clone().with("jacobian", 1.0),
            m.clone().with("atol", 0.0),
            m.clone().with("atol", "small"),
            m.clone().with("rtol", 1e-6),
        ] {
            assert!(of(bad.clone()).is_err(), "{bad:?}");
        }
    }
    assert!(of(MethodSettings::new("rk4").with("jacobian", "exact")).is_err());
    let lines = ["state x = 1", "dx/dt = -x^3"];
    let x = run(
        &lines,
        &MethodSettings::new("trbdf2").with("atol", 1e-3),
        0.1,
        10,
    )
    .unwrap();
    assert!((x[0] - 1.0 / 3.0f64.sqrt()).abs() < 1e-2, "{x:?}");
}

/// The trace's equation in code, without derivatives: a rate in, its loss.
struct Coded(BlockSpec);

impl Coded {
    fn new() -> Self {
        let one = Unit::DIMENSIONLESS;
        let y = PortSpec::output("y", one, Shape::Scalar).from_state(0);
        Self(
            BlockSpec::new("trace", Domain::Equations)
                .input("k", one, Shape::Scalar)
                .port(y)
                .state("y"),
        )
    }
}

impl Equations for Coded {
    fn rhs(&self, _: f64, x: &[f64], u: &[f64], _: &[f64], dx: &mut [f64]) {
        dx[0] = 1e-12 - u[0] * x[0] * x[0];
    }

    fn outputs(&self, _: f64, x: &[f64], _: &[f64], _: &[f64], y: &mut [f64]) {
        y[0] = x[0];
    }
}

impl OdeSystem for Coded {
    fn spec(&self) -> &BlockSpec {
        &self.0
    }

    fn initial_state(&self, _: &[f64], x0: &mut [f64]) {
        x0[0] = 1e-12;
    }
}

/// The trace in a fused group: a temperature, a formula giving the speed
/// of the loss from it, and the trace, in code (whose part is then by
/// differences) or typed, the speed an input or a driven parameter: the
/// same as the whole typed in one block. And back: the trace warms the
/// temperature a little through a second formula.
#[test]
fn a_group_solves_what_one_block_does() {
    let whole = [
        "param T0 = 400",
        "param y0 = 1e-12",
        "k = 1e12*exp(10 - 3000/T)",
        "dT/dt = -0.1*(T - 300) + 1e9*y",
        "dy/dt = 1e-12 - k*y^2",
    ];
    for m in methods() {
        // States in name order of writing: T, y.
        let want = run(&whole, &m, 0.01, 1000).unwrap();
        for trace in ["coded", "input", "parameter"] {
            let mut g = Model::new();
            let warm = g.add(build(
                "warm",
                &["input q", "param T0 = 400", "dT/dt = -0.1*(T - 300) + q"],
                &m,
            ));
            let evaluate = MethodSettings::new("evaluate");
            let speed = g.add(build(
                "speed",
                &["input T", "k = 1e12*exp(10 - 3000/T)"],
                &evaluate,
            ));
            let heat = g.add(build("heat", &["input y", "q = 1e9*y"], &evaluate));
            let y = match trace {
                "coded" => g.add(Box::new(OdeBlock::new(
                    Coded::new(),
                    Integrator::from_settings(&m).unwrap(),
                ))),
                "input" => g.add(build(
                    "trace",
                    &["input k", "param y0 = 1e-12", "dy/dt = 1e-12 - k*y^2"],
                    &m,
                )),
                _ => g.add(build(
                    "trace",
                    &["param k = 1", "param y0 = 1e-12", "dy/dt = 1e-12 - k*y^2"],
                    &m,
                )),
            };
            g.connect((warm, "T"), (speed, "T")).unwrap();
            if trace == "parameter" {
                g.drive((speed, "k"), (y, "k")).unwrap();
            } else {
                g.connect((speed, "k"), (y, "k")).unwrap();
            }
            g.connect((y, "y"), (heat, "y")).unwrap();
            g.connect((heat, "q"), (warm, "q")).unwrap();
            let solver = GroupIntegrator::new(Integrator::from_settings(&m).unwrap());
            g.fuse(&[warm, speed, heat, y], Box::new(solver)).unwrap();
            let mut s = Simulator::new(g, 0.0).unwrap();
            for _ in 0..1000 {
                s.step(0.01).unwrap();
            }
            for (x, want) in [(s.state(warm)[0], want[0]), (s.state(y)[0], want[1])] {
                assert!(
                    (x / want - 1.0).abs() < 1e-8,
                    "{m:?} {trace}: {x} against {want}"
                );
            }
        }
    }
}

/// A run put back to a saved point in a fresh block goes on to the same
/// bits, whichever way the Jacobian is taken.
#[test]
fn a_rewound_run_gives_the_same_bits() {
    let lines = trace("1e-12", "1e12", "1e-12");
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    for m in methods() {
        let start = || {
            let mut g = Model::new();
            let id = g.add(build("b", &lines, &m));
            (Simulator::new(g, 0.0).unwrap(), id)
        };
        let go = |s: &mut Simulator| (0..300).for_each(|_| s.step(0.01).unwrap());
        let (mut a, id) = start();
        go(&mut a);
        let at = a.snapshot();
        go(&mut a);
        let (mut b, _) = start();
        b.restore(&at);
        go(&mut b);
        let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(a.state(id)), bits(b.state(id)), "{m:?}");
    }
}
