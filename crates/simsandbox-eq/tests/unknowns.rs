//! Equations solved for unknowns (ADR 0127 points 1 to 3), against known
//! solutions: what is found, from where, in any units, how it is used by
//! rates, methods and fused groups, that a run rewound gives the same
//! bits, and each way to fail.

use simsandbox_core::graph::{BlockId, Model};
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_core::sim::Simulator;
use simsandbox_eq::integrators::{GroupIntegrator, Integrator};
use simsandbox_eq::{EquationSet, OdeSystem};

fn config(lines: &[&str], method: MethodSettings) -> BlockConfig {
    BlockConfig {
        method,
        definition: lines.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    }
}

fn by_default() -> MethodSettings {
    MethodSettings::new("")
}

/// A model of one block of these lines.
fn one(lines: &[&str], method: MethodSettings) -> Result<(Simulator, BlockId), String> {
    let mut r = Registry::new();
    simsandbox_eq::register(&mut r).unwrap();
    let block = r
        .build("eq.equations", "b", &config(lines, method))
        .map_err(|e| e.to_string())?;
    let mut m = Model::new();
    let b = m.add(block);
    Ok((Simulator::new(m, 0.0).map_err(|e| e.to_string())?, b))
}

fn refused(lines: &[&str]) -> String {
    match one(lines, by_default()) {
        Ok(_) => panic!("accepted: {lines:?}"),
        Err(e) => e,
    }
}

fn value(s: &Simulator, b: BlockId, port: &str) -> f64 {
    s.output(b, port).unwrap()[0]
}

const KEPLER: [&str; 7] = [
    "param e = 0.5",
    "param P [s] = 2",
    "param n [1/s] = 3.141592653589793",
    "unknown E [rad] = 1",
    "M = n*t",
    "M1 = M",
    "0 = E - e*sin(E) - M1",
];

/// Kepler's equation by its series in Bessel functions, each by its
/// integral (the trapezoidal rule is exact for it up to rounding).
fn kepler_series(e: f64, m: f64) -> f64 {
    let bessel = |k: usize, x: f64| {
        let n = 400;
        let f = |j: usize| {
            let a = std::f64::consts::PI * j as f64 / n as f64;
            (k as f64 * a - x * a.sin()).cos()
        };
        (0.5 * (f(0) + f(n)) + (1..n).map(f).sum::<f64>()) / n as f64
    };
    m + (1..80)
        .map(|k| 2.0 / k as f64 * bessel(k, k as f64 * e) * (k as f64 * m).sin())
        .sum::<f64>()
}

#[test]
fn keplers_equation_agrees_with_its_series() {
    for jacobian in ["exact", "differences"] {
        let method = MethodSettings::new("evaluate").with("jacobian", jacobian);
        let (mut s, b) = one(&KEPLER, method).unwrap();
        assert!(s.model().block(b).unwrap().spec().states.is_empty());
        for _ in 0..300 {
            s.step(0.02).unwrap();
            let want = kepler_series(0.5, std::f64::consts::PI * s.time());
            let got = value(&s, b, "E");
            assert!((got - want).abs() < 1e-12 * want.max(1.0), "{got} {want}");
        }
    }
}

#[test]
fn it_holds_when_nearly_parabolic_too() {
    // e = 0.99, where a fixed start jumps about and the last solution
    // follows; checked by putting E back into the equation.
    let mut lines = KEPLER;
    lines[0] = "param e = 0.99";
    let (mut s, b) = one(&lines, by_default()).unwrap();
    let mut before = 0.0;
    for _ in 0..400 {
        s.step(0.01).unwrap();
        let (e, m) = (value(&s, b, "E"), value(&s, b, "M"));
        assert!((e - 0.99 * e.sin() - m).abs() < 1e-14 * m.max(10.0));
        assert!(e > before, "E grows all the time: {before} {e}");
        before = e;
    }
}

/// A four-bar linkage: the crank turns, and the coupler's and rocker's
/// angles close the loop. Closed form by the diagonal's two triangles.
#[test]
fn a_linkage_agrees_with_its_closed_form() {
    let lines = [
        "param a [m] = 1",
        "param b [m] = 3",
        "param c [cm] = 250",
        "param d [m] = 3",
        "param w [rad/s] = 2",
        "unknown p [rad] = 0.5",
        "unknown q [deg] = 100",
        "th = w*t",
        "a*cos(th) + b*cos(p) = d + c*cos(q)",
        "a*sin(th) + b*sin(p) = c*sin(q)",
    ];
    let (mut s, k) = one(&lines, by_default()).unwrap();
    let (a, b, c, d) = (1.0f64, 3.0f64, 2.5f64, 3.0f64);
    for _ in 0..700 {
        s.step(0.01).unwrap();
        let th = 2.0 * s.time();
        // From the crank's end to the rocker's foot.
        let (x, y) = (d - a * th.cos(), -a * th.sin());
        let f = x.hypot(y);
        let inner = ((b * b + f * f - c * c) / (2.0 * b * f)).acos();
        let p = y.atan2(x) + inner;
        let q = (a * th.sin() + b * p.sin()).atan2(a * th.cos() + b * p.cos() - d);
        assert!((value(&s, k, "p") - p).abs() < 1e-12, "at {th}");
        let deg = value(&s, k, "q");
        assert!((deg - q.to_degrees()).abs() < 1e-10, "{deg} at {th}");
    }
}

/// x³ − x = −h has the root near 1 until h = 2/(3√3), where it meets
/// another and both end: an error there, not a jump to the third.
#[test]
fn a_root_is_followed_to_the_fold_and_no_further() {
    let lines = ["param k [1/s] = 0.1", "unknown x = 1", "0 = x^3 - x + k*t"];
    let (mut s, b) = one(&lines, by_default()).unwrap();
    let fold = 2.0 / (3.0 * 3.0f64.sqrt());
    loop {
        match s.step(0.01) {
            Ok(()) => {
                let (x, h) = (value(&s, b, "x"), 0.1 * s.time());
                assert!(h <= fold * (1.0 + 1e-12), "{x} at {h}, after the fold");
                let third = (1.5 * 3.0f64.sqrt() * -h).acos() / 3.0;
                let want = 2.0 / 3.0f64.sqrt() * third.cos();
                assert!((x - want).abs() < 1e-9, "{x} {want} at {h}");
            }
            Err(e) => {
                let e = e.to_string();
                assert!(s.time() * 0.1 > fold - 1.1e-3, "too soon: {e}");
                for part in ["b: no solution for x at t = 3.8", "line 3", "apart"] {
                    assert!(e.contains(part), "{e}");
                }
                break;
            }
        }
    }
}

/// A chain of reactions A ⇌ B ⇌ C held at equilibrium in a closed
/// vessel, in moles and in a unit 1e9 times smaller: the same solution.
#[test]
fn a_closed_chain_in_units_far_apart() {
    for (unit, scale) in [("mol", 1.0), ("nmol", 1e9)] {
        let lines = [
            format!("unknown A [{unit}] = 1"),
            format!("unknown B [{unit}] = 1"),
            format!("unknown C [{unit}] = 1"),
            format!("param T [{unit}] = {}", 3.0 * scale),
            "param K = 1e-6".to_string(),
            "param q = 1e-7".to_string(),
            "B = K*A".to_string(),
            "C = q*B".to_string(),
            "A + B + C = T".to_string(),
        ];
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (s, b) = one(&lines, by_default()).unwrap();
        let a = 3.0 / (1.0 + 1e-6 + 1e-13);
        for (port, want) in [("A", a), ("B", a * 1e-6), ("C", a * 1e-13)] {
            let got = value(&s, b, port) / scale;
            assert!((got / want - 1.0).abs() < 1e-10, "{port} {got} in {unit}");
        }
    }
}

/// A plug of fluid in a pipe with friction that depends on its speed: the
/// rate uses an unknown, and every method agrees with one without it.
#[test]
fn rates_through_an_unknown_by_every_method() {
    // y + y³ = x has y = the real root; dx/dt = -k y.
    let with = [
        "param k = 50",
        "state x = 2",
        "unknown y = 1",
        "y + y^3 = x",
        "dx/dt = -k*y",
    ];
    let root = "((x/2 + sqrt(x^2/4 + 1/27))^(1/3) - (sqrt(x^2/4 + 1/27) - x/2)^(1/3))";
    let rate = format!("dx/dt = -k*{root}");
    let without = ["param k = 50", "state x = 2", &rate];
    for name in ["euler", "rk4", "dopri5", "backward_euler", "trbdf2"] {
        let run = |lines: &[&str], m: MethodSettings| {
            let (mut s, b) = one(lines, m).unwrap();
            (0..40).for_each(|_| s.step(0.005).unwrap());
            value(&s, b, "x")
        };
        let m = || MethodSettings::new(name);
        let want = run(&without, m());
        let got = run(&with, m());
        assert!((got / want - 1.0).abs() < 1e-8, "{name}: {got} {want}");
        let other = run(&with, m().with("jacobian", "differences"));
        assert!((other / want - 1.0).abs() < 1e-8, "{name}: {other} {want}");
    }
}

/// An implicit method takes steps no explicit one can, so its Jacobian
/// goes through the unknowns; and each cell's only through its own.
#[test]
fn an_array_s_cells_each_have_their_own_solution() {
    let n = 200;
    let grid = format!("grid c = 0 .. 1, {n}");
    let lines = [
        grid.as_str(),
        "param k = 1e6",
        "state x[c] = 1 + c",
        "unknown y[c] = 1",
        "y + y^3 = x",
        "dx/dt = -k*(y - 1)",
        "total = sum(y)",
    ];
    let (mut s, b) = one(&lines, MethodSettings::new("backward_euler")).unwrap();
    for _ in 0..30 {
        s.step(0.1).unwrap();
    }
    // Where y = 1, x is 2.
    for (x, y) in s
        .output(b, "x")
        .unwrap()
        .iter()
        .zip(s.output(b, "y").unwrap())
    {
        assert!((x - 2.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9, "{x} {y}");
    }
    assert!((value(&s, b, "total") - n as f64).abs() < 1e-6);
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let set = EquationSet::parse("b", &lines).unwrap();
    let deps = simsandbox_eq::OdeSystem::sparsity(&set).unwrap();
    assert!(deps.iter().enumerate().all(|(i, d)| *d == [i]));
}

/// A steady temperature in a rod as unknowns: as many as cells, linked.
/// The heating rises by steps of t, which the solution follows exactly.
#[test]
fn linked_cells_are_solved_together() {
    let lines = [
        "grid x [m] = 0 .. 1, 400",
        "param k [W/m/K] = 2",
        "param q [W/m^3/s] = 100",
        "unknown T[x] [K] = 300",
        "edge T: x- = 300, x+ = 300",
        "0 = k*lap(T) + q*t",
    ];
    let (mut s, b) = one(&lines, by_default()).unwrap();
    for _ in 0..3 {
        s.step(0.5).unwrap();
    }
    for (k, v) in s.output(b, "T").unwrap().iter().enumerate() {
        let x = (k as f64 + 0.5) / 400.0;
        // Edge values stand half a cell out, so the cells are off by the
        // same small amount throughout, of second order.
        let want = 300.0 + 150.0 / 4.0 * x * (1.0 - x);
        assert!((v - want).abs() < 2e-4, "{v} {want} at {x}");
    }
}

/// Two blocks, the unknown of one driving the other and back: on their
/// own, and fused into one system.
fn pair(fuse: Option<Integrator>) -> (Simulator, BlockId) {
    let mut r = Registry::new();
    simsandbox_eq::register(&mut r).unwrap();
    let mut m = Model::new();
    let rk4 = MethodSettings::new("rk4");
    let valve = [
        "input h",
        "unknown q = 1",
        "state s = 0",
        "q + q^3 = h",
        "ds/dt = q",
    ];
    let tank = ["input q", "state h = 2", "dh/dt = -q"];
    let a = m.add(
        r.build("eq.equations", "valve", &config(&valve, rk4.clone()))
            .unwrap(),
    );
    let b = m.add(
        r.build("eq.equations", "tank", &config(&tank, rk4))
            .unwrap(),
    );
    m.connect((b, "h"), (a, "h")).unwrap();
    m.connect((a, "q"), (b, "q")).unwrap();
    if let Some(i) = fuse {
        m.fuse(&[a, b], Box::new(GroupIntegrator::new(i))).unwrap();
    }
    (Simulator::new(m, 0.0).unwrap(), b)
}

#[test]
fn a_fused_group_goes_through_the_unknowns_of_its_members() {
    let run = |i: Integrator| {
        let (mut s, b) = pair(Some(i));
        (0..100).for_each(|_| s.step(0.01).unwrap());
        value(&s, b, "h")
    };
    // q + q³ = h and dh/dt = −q give ln q + 3q²/2 = 5/2 − 1 from q = 1:
    // t = ∫(1 + 3q²)/q dq, so ln(1/q) + 3(1 − q²)/2 = t.
    let (mut lo, mut hi) = (1e-3f64, 1.0f64);
    for _ in 0..200 {
        let q = 0.5 * (lo + hi);
        if (1.0 / q).ln() + 1.5 * (1.0 - q * q) > 1.0 {
            lo = q;
        } else {
            hi = q;
        }
    }
    let want = lo + lo.powi(3);
    let rk4 = run(Integrator::Rk4 { substeps: 1 });
    assert!((rk4 - want).abs() < 1e-10, "{rk4} {want}");
    let newton = Default::default();
    let tr = run(Integrator::TrBdf2 {
        substeps: 1,
        newton,
    });
    assert!((tr - want).abs() < 1e-5, "{tr} {want}");
}

#[test]
fn a_run_rewound_gives_the_same_bits() {
    let fused = || pair(Some(Integrator::Rk4 { substeps: 2 })).0;
    let alone = || pair(None).0;
    let mut lines = KEPLER;
    lines[0] = "param e = 0.97";
    let kepler = || one(&lines, by_default()).unwrap().0;
    let makes: [&dyn Fn() -> Simulator; 3] = [&fused, &alone, &kepler];
    for make in makes {
        let mut s = make();
        let bits = |s: &Simulator| -> Vec<u64> {
            s.model()
                .block_ids()
                .flat_map(|b| s.outputs_of(b).unwrap().iter().map(|v| v.to_bits()))
                .collect()
        };
        (0..20).for_each(|_| s.step(0.03).unwrap());
        let snap = s.snapshot();
        let mut first = vec![bits(&s)];
        for _ in 0..50 {
            s.step(0.03).unwrap();
            first.push(bits(&s));
        }
        // In this simulator, and in one that has run nothing.
        let mut fresh = make();
        for s in [&mut s, &mut fresh] {
            s.restore(&snap);
            assert_eq!(bits(s), first[0]);
            for want in &first[1..] {
                s.step(0.03).unwrap();
                assert_eq!(&bits(s), want);
            }
        }
        // And from the start again.
        s.restart(0.0).unwrap();
        (0..20).for_each(|_| s.step(0.03).unwrap());
        assert_eq!(bits(&s), first[0]);
    }
}

/// Which of two solutions: the one nearest where the search starts, the
/// last one in a run, and `from` an expression whatever came before.
#[test]
fn where_a_search_starts() {
    let root = |lines: &[&str]| {
        let (s, b) = one(lines, by_default()).unwrap();
        value(&s, b, "x")
    };
    assert!((root(&["unknown x = 1", "x^2 = 4"]) - 2.0).abs() < 1e-15);
    assert!((root(&["unknown x = -1", "x^2 = 4"]) + 2.0).abs() < 1e-15);
    assert!((root(&["param s = -3", "unknown x from 2*s", "x^2 = 4"]) + 2.0).abs() < 1e-15);
    // Without a number: a parameter like any other, 1 unless set.
    let (mut s, b) = one(&["unknown x", "x^2 = 4"], by_default()).unwrap();
    s.set_param(b, "x0", -5.0).unwrap();
    s.restart(0.0).unwrap();
    assert!((value(&s, b, "x") + 2.0).abs() < 1e-15);
    // In a run that moves on, from the last solution: x0 is then only for
    // the start, and `from` holds at every instant.
    let moving = |line: &str| {
        let lines = ["param g = 1", line, "x^2 = 4 + t"];
        let (mut s, b) = one(&lines, by_default()).unwrap();
        s.step(0.1).unwrap();
        let first = value(&s, b, "x");
        s.set_param(b, if line.contains("from") { "g" } else { "x0" }, -1.0)
            .unwrap();
        s.step(0.1).unwrap();
        (first, value(&s, b, "x"))
    };
    let (a, c) = moving("unknown x = 1");
    assert!(a > 2.0 && c > a);
    let (a, c) = moving("unknown x from g");
    assert!(a > 2.0 && c < -2.0);
}

/// A model with nothing in time gives the same for the same parameters,
/// whatever it was before.
#[test]
fn a_model_with_nothing_in_time_searches_afresh() {
    let (mut s, b) = one(
        &["param h = 0", "unknown x = 1", "x^3 - x = h"],
        by_default(),
    )
    .unwrap();
    let first = value(&s, b, "x");
    s.set_param(b, "h", -3.0).unwrap();
    s.refresh().unwrap();
    assert!(value(&s, b, "x") < -1.0);
    s.set_param(b, "h", 0.0).unwrap();
    s.refresh().unwrap();
    assert_eq!(value(&s, b, "x").to_bits(), first.to_bits());
}

#[test]
fn each_way_to_fail_is_an_error_saying_why() {
    let run = |lines: &[&str]| -> String {
        match one(lines, by_default()) {
            Err(e) => e,
            Ok((mut s, _)) => (0..1000)
                .find_map(|_| s.step(0.01).err())
                .expect("it fails")
                .to_string(),
        }
    };
    for (lines, parts) in [
        (
            vec!["unknown x = 1", "x^2 = -1"],
            vec!["no solution for x at t = 0", "line 2"],
        ),
        (
            vec!["unknown x = 0", "x^2 = 4"],
            vec!["singular", "at x = 0"],
        ),
        (
            vec!["unknown x = -1", "sqrt(x) = 2"],
            vec!["not numbers", "at x = -1", "line 2 has no value"],
        ),
        // Two equations that say the same.
        (
            vec!["unknown x", "unknown y", "x + y = 1", "2*x + 2*y = 2"],
            vec!["singular"],
        ),
        // In a rate: the step fails, and says so.
        (
            vec!["state s = 1", "unknown x = 1", "x^2 = s", "ds/dt = -1"],
            vec!["no solution for x at t = 1"],
        ),
        // And in a map's.
        (
            vec![
                "state s = 1",
                "unknown x = 1",
                "x^2 = s",
                "s[n+1] = s - 0.1",
            ],
            vec!["no solution for x"],
        ),
    ] {
        let e = run(&lines);
        for p in parts {
            assert!(e.contains(p), "{e}\n(wanted {p:?})");
        }
    }
}

#[test]
fn a_definition_that_cannot_be_solved_is_refused() {
    for (lines, parts) in [
        (
            vec!["E = M + e*sin(E)"],
            vec!["line 1, column 15", "'unknown E'"],
        ),
        (
            vec!["a = b + 1", "b = a/2"],
            vec!["b depends on itself here", "'unknown b'"],
        ),
        (vec!["x^2 = 4"], vec!["line 1", "'unknown y'"]),
        (
            vec!["unknown x", "unknown y", "x = 2*y"],
            vec!["2 unknowns (x, y) and 1 equation (line 3)"],
        ),
        (
            vec!["unknown x", "x = 1", "x = 2"],
            vec!["1 unknown (x) and 2 equations (lines 2, 3)"],
        ),
        // A name no line declares is defined, not an equation.
        (
            vec!["unknown E", "M = E - 0.1*sin(E)"],
            vec!["and 0 equations", "line 2 defines M", "'param M'"],
        ),
        (
            vec!["grid c = 0 .. 1, 5", "unknown f[c]", "sum(f) = 1"],
            vec!["5 unknowns (each cell of an array one) (f) and 1 equation"],
        ),
        // A constraint on states only leaves an unknown undetermined (ADR
        // 0084): an equation too few, in effect.
        (
            vec![
                "state x = 1",
                "state v = 0",
                "unknown F",
                "dx/dt = v",
                "dv/dt = F",
                "x^2 = 1",
            ],
            vec!["do not determine F", "line 6 holds no unknown"],
        ),
        (
            vec!["unknown x", "unknown y", "x = 1", "x^2 = 1"],
            vec!["do not determine y"],
        ),
        (
            vec!["unknown x [m]", "param a [s] = 1", "2*x = a"],
            vec![
                "line 3, column 6",
                "left side is in m but the right side is in s",
            ],
        ),
        (
            vec!["unknown x", "unknown y from x", "x = 1", "y = 2"],
            vec!["line 2", "this uses x"],
        ),
        (
            vec!["unknown x, y", "x = y"],
            vec!["a line for each unknown"],
        ),
        (
            vec!["unknown x", "state x = 1", "dx/dt = 1"],
            vec!["defined twice"],
        ),
        (
            vec!["unknown x = 1", "param x0 = 2", "x = 1"],
            vec!["line 1 gives it as the start of the search for x"],
        ),
        (
            vec![
                "table p",
                "state m[p] = 1",
                "unknown x",
                "x = 2",
                "dm/dt = 0",
            ],
            vec!["a block with a table (p) cannot have unknowns yet"],
        ),
    ] {
        let e = refused(&lines);
        for p in parts {
            assert!(e.contains(p), "{e}\n(wanted {p:?} for {lines:?})");
        }
    }
}

#[test]
fn the_interface_says_what_an_unknown_depends_on() {
    let lines: Vec<String> = [
        "# A valve",
        "input h",
        "param k = 2  # its size",
        "param loss = 1  # the loss",
        "unknown q = 0.5  # the flow through it",
        "loss = k*q^2 + h  # what it loses",
        "twice = 2*q",
    ]
    .map(String::from)
    .to_vec();
    let set = EquationSet::parse("v", &lines).unwrap();
    let spec = set.spec();
    let port = |n: &str| spec.ports.iter().find(|p| p.name == n).unwrap();
    for n in ["q", "twice"] {
        assert_eq!(port(n).feedthrough, ["h"], "{n}");
        assert_eq!(
            port(n).param_feedthrough.as_ref().unwrap(),
            &["k", "loss", "q0"]
        );
    }
    assert_eq!(port("q").description, "the flow through it");
    let param = |n: &str| spec.params.iter().find(|p| p.name == n).unwrap();
    assert_eq!(param("loss").description, "the loss");
    assert_eq!(param("q0").default, 0.5);
    assert!(param("q0").initial_condition());
}

#[test]
fn the_solver_s_options() {
    let lines = ["unknown x = 1", "x^2 = 2"];
    let m = |name: &str| MethodSettings::new(name);
    assert!(one(&lines, m("evaluate").with("rtol", 1e-6)).is_ok());
    for bad in [0.0, 2.0] {
        assert!(one(&lines, m("evaluate").with("rtol", bad)).is_err());
    }
    assert!(one(&lines, m("evaluate").with("substeps", 2.0)).is_err());
    assert!(one(&["y = 2"], m("evaluate").with("rtol", 1e-6)).is_err());
    let moving = ["unknown x = 1", "x^2 = 2 + s", "ds/dt = x"];
    for name in ["rk4", "dopri5", "trbdf2"] {
        let with = m(name).with("rtol", 1e-9).with("jacobian", "exact");
        assert!(one(&moving, with).is_ok(), "{name}");
    }
    assert!(one(&["ds/dt = 1"], m("rk4").with("rtol", 1e-9)).is_err());
}
