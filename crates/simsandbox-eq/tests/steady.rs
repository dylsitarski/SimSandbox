//! Blocks whose states are where they come to rest (ADR 0127 point 4),
//! against known solutions: alone, from the last solution or `x0`, wired
//! together as one system, beside blocks that move, that a run rewound
//! gives the same bits, and each way to fail.

use simsandbox_core::graph::{BlockId, Model};
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_core::sim::Simulator;
use simsandbox_eq::integrators::{GroupIntegrator, Integrator};

fn steady() -> MethodSettings {
    MethodSettings::new("steady")
}

/// A model of `blocks` (name, method, lines) wired by `wires` and with
/// parameters driven by `drives`.
fn built(
    blocks: &[(&str, MethodSettings, &[&str])],
    wires: &[(&str, &str)],
    drives: &[(&str, &str)],
) -> Result<Model, String> {
    let mut r = Registry::new();
    simsandbox_eq::register(&mut r).unwrap();
    let mut m = Model::new();
    m.set_loop_solver(r.loop_solvers().first().cloned());
    for (name, method, lines) in blocks {
        let c = BlockConfig {
            method: method.clone(),
            definition: lines.iter().map(|l| l.to_string()).collect(),
            ..Default::default()
        };
        let b = r.build("eq.equations", name, &c);
        m.add(b.map_err(|e| e.to_string())?);
    }
    let of = |end: &str| {
        let (b, p) = end.split_once('.').unwrap();
        let k = blocks.iter().position(|(n, ..)| *n == b).unwrap();
        (BlockId(k), p.to_string())
    };
    for (a, b) in wires {
        let ((a, p), (b, q)) = (of(a), of(b));
        m.connect((a, &p), (b, &q)).map_err(|e| e.to_string())?;
    }
    for (a, b) in drives {
        let ((a, p), (b, q)) = (of(a), of(b));
        m.drive((a, &p), (b, &q)).map_err(|e| e.to_string())?;
    }
    Ok(m)
}

fn run(
    blocks: &[(&str, MethodSettings, &[&str])],
    wires: &[(&str, &str)],
) -> Result<Simulator, String> {
    Simulator::new(built(blocks, wires, &[])?, 0.0).map_err(|e| e.to_string())
}

fn value(s: &Simulator, block: usize, port: &str) -> f64 {
    s.output(BlockId(block), port).unwrap()[0]
}

fn near(got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within * want.abs().max(1e-300),
        "{got}, not {want}"
    );
}

/// dx/dt = r + x - x^3: three states between the folds, one beyond. The
/// largest, by the cubic's closed form.
fn upper(r: f64) -> f64 {
    let fold = 2.0 / 27f64.sqrt();
    if r.abs() <= fold {
        2.0 / 3f64.sqrt() * ((r / fold).acos() / 3.0).cos()
    } else {
        2.0 / 3f64.sqrt() * ((r / fold).acosh() / 3.0).cosh()
    }
}

const CUBIC: [&str; 3] = ["param r = 0", "state x = 1", "dx/dt = r + x - x^3"];

#[test]
fn the_cubics_states_up_to_the_folds() {
    let fold = 2.0 / 27f64.sqrt();
    for jacobian in ["exact", "differences"] {
        for r in [-fold + 1e-6, -0.38, -0.2, 0.0, 0.2, 0.38, 0.5, 10.0, 1e6] {
            let m = built(
                &[("b", steady().with("jacobian", jacobian), &CUBIC)],
                &[],
                &[],
            );
            let mut m = m.unwrap();
            let b = BlockId(0);
            m.set_param(b, "r", r).unwrap();
            let s = Simulator::new(m, 0.0).unwrap();
            assert!(s.model().block(b).unwrap().spec().states.is_empty());
            near(value(&s, 0, "x"), upper(r), 1e-9);
            // Below the fold the run from the same start falls to the other.
        }
    }
    let mut m = built(&[("b", steady(), &CUBIC)], &[], &[]).unwrap();
    let b = BlockId(0);
    m.set_param(b, "r", -0.4).unwrap();
    let s = Simulator::new(m, 0.0).unwrap();
    near(value(&s, 0, "x"), -upper(0.4), 1e-9);
}

#[test]
fn nearest_finds_the_state_no_run_stays_at() {
    let lines = ["param r = 0.1", "state x = -0.2", "dx/dt = r + x - x^3"];
    let s = run(&[("b", steady().with("search", "nearest"), &lines)], &[]).unwrap();
    let x = value(&s, 0, "x");
    assert!((0.1 + x - x.powi(3)).abs() < 1e-14 && x.abs() < 0.2, "{x}");
    let s = run(&[("b", steady(), &lines)], &[]).unwrap();
    near(value(&s, 0, "x"), -upper(-0.1), 1e-9);
}

/// A rod heated along its length between held ends: the parabola, exact
/// on a grid of equal cells for its second differences; and what flows
/// out is what is put in.
#[test]
fn a_rods_steady_temperature() {
    for (n, jacobian) in [(40, "exact"), (400, "exact"), (400, "differences")] {
        let grid = format!("grid x [m] = 0 .. 2, {n}");
        let lines = [
            grid.as_str(),
            "param D [m^2/s] = 1e-4",
            "param q [K/s] = 0.01",
            "state T[x] [K] = 300",
            "dT/dt = D*lap(T) + q",
            "edge T: x- = 300, x+ = 300",
        ];
        let s = run(&[("rod", steady().with("jacobian", jacobian), &lines)], &[]).unwrap();
        let t = s.output(BlockId(0), "T").unwrap();
        let h = 2.0 / n as f64;
        // Ghost cells hold the ends' value half a cell out: off by q h^2/8D.
        let at = |k: usize| {
            let x = (k as f64 + 0.5) * h;
            300.0 + 0.01 / 2e-4 * x * (2.0 - x)
        };
        let worst = t
            .iter()
            .enumerate()
            .map(|(k, t)| (t - at(k)).abs())
            .fold(0.0, f64::max);
        assert!(worst <= 0.01 * h * h / 8e-4 * 1.01 + 1e-7, "{n}: {worst}");
    }
}

/// a -> b -> c -> a keeps its total, which the rates alone do not give.
#[test]
fn a_closed_chain_keeps_its_total() {
    let chain = [
        "state a = 3",
        "state b = 0.3",
        "state c = 0.1",
        "da/dt = c - 2*a",
        "db/dt = 2*a - 0.5*b",
        "dc/dt = 0.5*b - c",
    ];
    let mut s = run(&[("b", steady(), &chain)], &[]).unwrap();
    for _ in 0..5 {
        for (port, share) in [("a", 0.5), ("b", 2.0), ("c", 1.0)] {
            near(value(&s, 0, port), 3.4 * share / 3.5, 1e-8);
        }
        s.step(0.1).unwrap();
    }
    // By Newton's method alone nothing tells which total.
    let e = run(&[("b", steady().with("search", "nearest"), &chain)], &[])
        .err()
        .unwrap();
    assert!(e.contains("singular") && e.contains("settle"), "{e}");
}

/// In a run: from the last solution, so it stays on its branch until that
/// ends; or each time from `x0`.
#[test]
fn a_run_follows_its_branch_or_starts_from_x0() {
    let sweep = ["r = 1 - t"];
    let cubic = ["input r", "state x = 1", "dx/dt = r + x - x^3"];
    let sweep = ("r", MethodSettings::new("evaluate"), &sweep[..]);
    let model = |m: MethodSettings| run(&[sweep.clone(), ("b", m, &cubic)], &[("r.r", "b.r")]);
    let mut last = model(steady()).unwrap();
    let mut x0 = model(steady().with("from", "x0")).unwrap();
    let fold = 2.0 / 27f64.sqrt();
    for _ in 0..200 {
        last.step(0.01).unwrap();
        x0.step(0.01).unwrap();
        let r = 1.0 - last.time();
        if (r + fold).abs() < 1e-3 {
            continue;
        }
        let want = if r > -fold { upper(r) } else { -upper(-r) };
        near(value(&last, 1, "x"), want, 1e-9);
        near(value(&x0, 1, "x"), want, 1e-9);
    }
    // Back up again: the last solution stays below, x0 = 1 does not.
    let back = ["r = -1 + t"];
    let back = ("r", MethodSettings::new("evaluate"), &back[..]);
    let model = |m: MethodSettings| run(&[back.clone(), ("b", m, &cubic)], &[("r.r", "b.r")]);
    let mut last = model(steady()).unwrap();
    let mut x0 = model(steady().with("from", "x0")).unwrap();
    for _ in 0..100 {
        last.step(0.01).unwrap();
        x0.step(0.01).unwrap();
    }
    near(value(&last, 1, "x"), -1.0, 1e-9);
    near(value(&x0, 1, "x"), 1.0, 1e-9);
}

#[test]
fn x0_can_be_wired() {
    let guess = ["g = cos(pi*t)"];
    let blocks: [(&str, MethodSettings, &[&str]); 2] = [
        ("g", MethodSettings::new("evaluate"), &guess),
        ("b", steady().with("from", "x0"), &CUBIC),
    ];
    let m = built(&blocks, &[], &[("g.g", "b.x0")]).unwrap();
    let mut s = Simulator::new(m, 0.0).unwrap();
    near(value(&s, 1, "x"), 1.0, 1e-9);
    for k in 1..=10 {
        s.step(1.0).unwrap();
        near(value(&s, 1, "x"), if k % 2 == 0 { 1.0 } else { -1.0 }, 1e-9);
    }
}

/// Two tanks, each filled by what the other loses, in two blocks: one
/// system, whichever way they are wired, and with a formula between.
#[test]
fn steady_blocks_wired_together_are_one_system() {
    // x and y feed back on each other: a switch with two states, and
    // which one comes is decided by both starts together.
    let x = ["input y", "state x = 2", "dx/dt = 4/(1 + y^2) - x"];
    let y = ["input x", "state y = 1", "dy/dt = 4/(1 + x^2) - y"];
    let whole = [
        "state x = 2",
        "state y = 1",
        "dx/dt = 4/(1 + y^2) - x",
        "dy/dt = 4/(1 + x^2) - y",
    ];
    let same = ["input u", "v = 2*u/2"];
    let one = run(&[("w", steady(), &whole)], &[]).unwrap();
    let (wx, wy) = (value(&one, 0, "x"), value(&one, 0, "y"));
    assert!(wx > 3.0 && wy < 1.0);
    let wires = [("x.x", "y.x"), ("y.y", "x.y")];
    let two = run(&[("x", steady(), &x), ("y", steady(), &y)], &wires).unwrap();
    near(value(&two, 0, "x"), wx, 1e-9);
    near(value(&two, 1, "y"), wy, 1e-9);
    assert!(two.loops().is_empty(), "a system, not a loop to be solved");
    let wires = [("x.x", "f.u"), ("f.v", "y.x"), ("y.y", "x.y")];
    let f = ("f", MethodSettings::new("evaluate"), &same[..]);
    let mut three = run(&[("x", steady(), &x), ("y", steady(), &y), f], &wires).unwrap();
    for _ in 0..3 {
        near(value(&three, 0, "x"), wx, 1e-9);
        near(value(&three, 1, "y"), wy, 1e-9);
        near(value(&three, 2, "v"), wx, 1e-9);
        three.step(0.1).unwrap();
    }
    // With different options each is at rest by itself, the loop between
    // them solved as any other.
    let other = steady().with("rtol", 1e-9);
    let wires = [("x.x", "y.x"), ("y.y", "x.y")];
    let two = run(&[("x", steady(), &x), ("y", other, &y)], &wires).unwrap();
    let (x, y) = (value(&two, 0, "x"), value(&two, 1, "y"));
    near(x, 4.0 / (1.0 + y * y), 1e-8);
    near(y, 4.0 / (1.0 + x * x), 1e-8);
    assert_eq!(two.loops().len(), 1);
}

/// What one passes on, the next gets at the same instant, in a chain too
/// (where each on its own would do), and its own `t`.
#[test]
fn a_chain_is_at_rest_at_each_instant() {
    let a = ["state x = 0", "dx/dt = 3 + sin(t) - x"];
    let b = ["input u", "state y = 0", "dy/dt = u - 2*y", "twice = 2*y"];
    let mut s = run(
        &[("b", steady(), &b), ("a", steady(), &a)],
        &[("a.x", "b.u")],
    )
    .unwrap();
    for _ in 0..50 {
        s.step(0.1).unwrap();
        let want = 3.0 + s.time().sin();
        near(value(&s, 1, "x"), want, 1e-9);
        near(value(&s, 0, "twice"), want, 1e-9);
    }
}

/// A slow state beside a fast one taken as at rest: x = 1/(1 + s), which
/// ds/dt = -x then has in closed form: s + s^2/2 falls by t.
#[test]
fn beside_a_moving_block_in_its_group() {
    let fast = ["input s", "state x = 1", "dx/dt = 1000*(1 - x*(1 + s))"];
    let slow = ["input x", "state s = 2", "ds/dt = -x"];
    for i in [
        Integrator::from_settings(&MethodSettings::new("rk4")),
        Integrator::from_settings(&MethodSettings::new("trbdf2")),
    ] {
        let i = i.unwrap();
        let blocks: [(&str, MethodSettings, &[&str]); 2] =
            [("fast", steady(), &fast), ("slow", i.settings(), &slow)];
        let wires = [("slow.s", "fast.s"), ("fast.x", "slow.x")];
        let mut m = built(&blocks, &wires, &[]).unwrap();
        let ids = [0, 1].map(BlockId);
        m.fuse(&ids, Box::new(GroupIntegrator::new(i))).unwrap();
        let mut s = Simulator::new(m, 0.0).unwrap();
        for _ in 0..100 {
            s.step(0.01).unwrap();
            let want = (1.0 + 2.0 * (4.0 - s.time())).sqrt() - 1.0;
            near(value(&s, 1, "s"), want, 1e-5);
            near(value(&s, 0, "x"), 1.0 / (1.0 + value(&s, 1, "s")), 1e-9);
        }
    }
}

/// Two at rest together, both within one group that moves.
#[test]
fn a_system_at_rest_within_a_group() {
    let x = ["input y, s", "state x = 1", "dx/dt = s - x - y"];
    let y = ["input x", "state y = 1", "dy/dt = x - 2*y"];
    let slow = ["input x", "state s = 3", "ds/dt = -x"];
    let blocks: [(&str, MethodSettings, &[&str]); 3] = [
        ("x", steady(), &x),
        ("y", steady(), &y),
        ("s", MethodSettings::new("rk4"), &slow),
    ];
    let wires = [
        ("x.x", "y.x"),
        ("y.y", "x.y"),
        ("s.s", "x.s"),
        ("x.x", "s.x"),
    ];
    let mut m = built(&blocks, &wires, &[]).unwrap();
    let ids = [0, 1, 2].map(BlockId);
    let rk4 = Integrator::Rk4 { substeps: 1 };
    m.fuse(&ids, Box::new(GroupIntegrator::new(rk4))).unwrap();
    let mut s = Simulator::new(m, 0.0).unwrap();
    for _ in 0..100 {
        s.step(0.02).unwrap();
    }
    // x = 2s/3, so s falls as exp(-2t/3).
    near(value(&s, 2, "s"), 3.0 * (-4.0f64 / 3.0).exp(), 1e-8);
    near(value(&s, 1, "y"), value(&s, 2, "s") / 3.0, 1e-9);
}

#[test]
fn a_run_rewound_gives_the_same_bits() {
    let u = ["u = sin(3*t)"];
    let x = ["input y, u", "state x = 2", "dx/dt = 4/(1 + y^2) - x + u/3"];
    let y = ["input x", "state y = 1", "dy/dt = 4/(1 + x^2) - y"];
    let mut s = run(
        &[
            ("u", MethodSettings::new("evaluate"), &u),
            ("x", steady(), &x),
            ("y", steady(), &y),
            (
                "alone",
                steady(),
                &["input u", "state z = 1", "dz/dt = u + z - z^3"],
            ),
        ],
        &[
            ("x.x", "y.x"),
            ("y.y", "x.y"),
            ("u.u", "x.u"),
            ("u.u", "alone.u"),
        ],
    )
    .unwrap();
    let bits = |s: &Simulator| -> Vec<u64> {
        [(1, "x"), (2, "y"), (3, "z")]
            .map(|(b, p)| value(s, b, p).to_bits())
            .to_vec()
    };
    for _ in 0..40 {
        s.step(0.05).unwrap();
    }
    let kept = s.snapshot();
    let mut first = vec![bits(&s)];
    for _ in 0..40 {
        s.step(0.05).unwrap();
        first.push(bits(&s));
    }
    s.restore(&kept);
    let mut again = vec![bits(&s)];
    for _ in 0..40 {
        s.step(0.05).unwrap();
        again.push(bits(&s));
    }
    assert_eq!(first, again);
    s.restart(0.0).unwrap();
    for _ in 0..40 {
        s.step(0.05).unwrap();
    }
    assert_eq!(bits(&s), first[0]);
}

#[test]
fn unknowns_within_it_are_found_too() {
    // Heat in, loss through a wall whose surface w is known by an equation.
    let lines = [
        "state T = 1",
        "unknown w = 1",
        "w + w^3 = T",
        "dT/dt = 10 - w",
    ];
    for m in [steady(), steady().with("from", "x0")] {
        let mut s = run(&[("b", m, &lines)], &[]).unwrap();
        for _ in 0..3 {
            near(value(&s, 0, "w"), 10.0, 1e-9);
            near(value(&s, 0, "T"), 1010.0, 1e-9);
            s.step(0.1).unwrap();
        }
    }
}

#[test]
fn what_does_not_rest_stops_and_says_why() {
    let failed = |lines: &[&str]| run(&[("b", steady(), lines)], &[]).err().unwrap();
    let e = failed(&["state x = 1", "state v = 0", "dx/dt = v", "dv/dt = -x"]);
    assert!(
        e.contains("b: does not come to rest") && e.contains("swinging"),
        "{e}"
    );
    let e = failed(&["state x = 1", "dx/dt = x"]);
    assert!(e.contains("x grows") && e.contains("run it in time"), "{e}");
    let e = failed(&["state x = -1", "dx/dt = sqrt(x)"]);
    assert!(e.contains("the rate of x is not a number"), "{e}");
    let x = ["input v", "state x = 1", "dx/dt = v"];
    let v = ["input x", "state v = 0", "dv/dt = -x"];
    let wires = [("x.x", "v.x"), ("v.v", "x.v")];
    let e = run(&[("x", steady(), &x), ("v", steady(), &v)], &wires)
        .err()
        .unwrap();
    assert!(e.contains("x.x") || e.contains("v.v"), "{e}");
}

#[test]
fn options_are_checked() {
    let of = |m: MethodSettings| run(&[("b", m, &CUBIC)], &[]).err().unwrap();
    assert!(of(steady().with("search", "far")).contains("'settle' or 'nearest'"));
    assert!(of(steady().with("from", 2.0)).contains("'last' or 'x0'"));
    assert!(of(steady().with("rtol", 2.0)).contains("between 0 and 1"));
    assert!(of(steady().with("substeps", 2.0)).contains("no option 'substeps'"));
    let e = run(&[("b", steady(), &["y = 2"])], &[]).err().unwrap();
    assert!(e.contains("evaluate"), "{e}");
}
