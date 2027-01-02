//! Random numbers, `dt` and `mod` in typed equations (ADR 0128 step 1):
//! the draws' moments and independence, a random walk against its known
//! spread, that a run replays to the same bits, that a draw is its own
//! line's and row's, and where none may stand.

use simsandbox_core::graph::{BlockId, Clock, Model};
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_core::sim::Simulator;

fn model(lines: &[&str], seed: u64, dt: f64) -> Result<(Model, BlockId), String> {
    let mut r = Registry::new();
    simsandbox_eq::register(&mut r).unwrap();
    let config = BlockConfig {
        method: MethodSettings::new(""),
        definition: lines.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    };
    let block = r
        .build("eq.equations", "b", &config)
        .map_err(|e| e.to_string())?;
    let mut m = Model::new();
    m.set_seed(seed);
    m.set_step(dt);
    let b = m.add(block);
    Ok((m, b))
}

fn run(lines: &[&str], seed: u64, dt: f64) -> (Simulator, BlockId) {
    let (m, b) = model(lines, seed, dt).unwrap();
    (Simulator::new(m, 0.0).unwrap(), b)
}

fn refused(lines: &[&str]) -> String {
    model(lines, 1, 0.1).err().expect("refused")
}

/// A port's values; a rows port's without its frame's head.
fn values(s: &Simulator, b: BlockId, port: &str) -> Vec<f64> {
    let v = s.output(b, port).unwrap();
    let spec = s.model().block(b).unwrap().spec();
    let variable = spec
        .outputs()
        .any(|p| p.name == port && p.shape.is_variable());
    match variable {
        true => v[2 + v[1] as usize..].to_vec(),
        false => v.to_vec(),
    }
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// The correlation of two lists of equal length.
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    let of = |x: &[f64], mx: f64, y: &[f64], my: f64| {
        mean(
            &x.iter()
                .zip(y)
                .map(|(p, q)| (p - mx) * (q - my))
                .collect::<Vec<_>>(),
        )
    };
    of(a, ma, b, mb) / (of(a, ma, a, ma) * of(b, mb, b, mb)).sqrt()
}

/// Every bound here is at least five standard errors.
#[test]
fn draws_have_their_moments_and_are_independent() {
    let n = 100_000;
    let (mut s, b) = run(
        &[
            "grid k = 100000",
            "state u[k] = uniform(k)",
            "state z[k] = normal(k)",
            "u[n+1] = uniform(k)",
            "z[n+1] = normal(k)",
            "two = uniform(k)",
            "pair = two + 10*uniform(k)",
        ],
        1,
        0.1,
    );
    let se = 1.0 / (n as f64).sqrt();
    let mut all = Vec::new();
    for _ in 0..3 {
        let (u, z) = (values(&s, b, "u"), values(&s, b, "z"));
        assert!(u.iter().all(|x| (0.0..1.0).contains(x)));
        assert!((mean(&u) - 0.5).abs() < 5.0 * se * (1.0f64 / 12.0).sqrt());
        let squares = |v: &[f64], m: f64, p: i32| {
            mean(&v.iter().map(|x| (x - m).powi(p)).collect::<Vec<_>>())
        };
        assert!((squares(&u, 0.5, 2) - 1.0 / 12.0).abs() < 5.0 * se * 0.0746);
        assert!(mean(&z).abs() < 5.0 * se);
        assert!((squares(&z, 0.0, 2) - 1.0).abs() < 5.0 * se * 2f64.sqrt());
        assert!((squares(&z, 0.0, 4) - 3.0).abs() < 5.0 * se * 96f64.sqrt());
        // Two draws in two lines, and the second draw of one line.
        let two = values(&s, b, "two");
        let second: Vec<f64> = (values(&s, b, "pair").iter().zip(&two))
            .map(|(p, t)| (p - t) / 10.0)
            .collect();
        all.extend([u, z, two, second]);
        s.step(0.1).unwrap();
    }
    // Lines, places in a line and steps among each other.
    for i in 0..all.len() {
        for j in 0..i {
            let c = correlation(&all[i], &all[j]);
            assert!(c.abs() < 5.0 * se, "{j} and {i}: {c}");
        }
        // And neighbours.
        let c = correlation(&all[i][1..], &all[i][..n - 1]);
        assert!(c.abs() < 5.0 * se, "{i}: {c}");
    }
}

/// A walk in the plane with steps of variance `2*D*dt` along each axis
/// spreads as `<r^2> = 4*D*t`, whatever the step.
#[test]
fn a_random_walk_spreads_as_diffusion_does() {
    for dt in [0.05, 0.2] {
        let (mut s, b) = run(
            &[
                "param D [m^2/s] = 2",
                "table pts",
                "start pts = 20000",
                "state x[pts] [m] = 0",
                "state y[pts] [m] = 0",
                "stride = sqrt(2*D*dt)",
                "x[n+1] = x + stride*normal(pts)",
                "y[n+1] = y + stride*normal(pts)",
                "r2 = mean(x^2 + y^2)",
                "x4 = mean(x^4)",
            ],
            3,
            dt,
        );
        for _ in 0..(10.0 / dt) as usize {
            s.step(dt).unwrap();
        }
        // r^2 is exponential: its standard deviation is its mean.
        let expected = 4.0 * 2.0 * 10.0;
        let r2 = values(&s, b, "r2")[0];
        let se = expected / 20_000f64.sqrt();
        assert!((r2 - expected).abs() < 5.0 * se, "{r2} at dt {dt}");
        // Normal: <x^4> = 3 <x^2>^2.
        let (x4, want) = (values(&s, b, "x4")[0], 3.0 * (expected / 2.0).powi(2));
        assert!((x4 / want - 1.0).abs() < 5.0 * (96f64.sqrt() / 3.0) / 20_000f64.sqrt());
    }
}

const ANIMALS: [&str; 11] = [
    "table a",
    "start a = 50",
    "state e[a] = 2*uniform(a)",
    "state x[a] = uniform(a)",
    "luck = uniform(a)",
    "e[n+1] = e + 0.2*normal(a)",
    "x[n+1] = mod(x + 0.1*normal(a), 1)",
    "total = sum(luck)",
    "one = uniform()",
    "add a from a where luck < 0.05: e = e/2, x = uniform(a)",
    "remove a where uniform(a) < 0.05",
];

#[test]
fn a_run_rewinds_and_replays_to_the_same_bits() {
    let (mut s, b) = run(&ANIMALS, 7, 0.1);
    let all = |s: &Simulator| -> Vec<u64> {
        let ports = ["e", "x", "luck", "total", "one"];
        ports.iter().flat_map(|p| bits(&values(s, b, p))).collect()
    };
    let start = all(&s);
    let mut shots = Vec::new();
    let mut seen = Vec::new();
    for _ in 0..40 {
        shots.push(s.snapshot());
        seen.push(all(&s));
        s.step(0.1).unwrap();
    }
    for k in [25, 3, 39, 0] {
        s.restore(&shots[k]);
        for want in &seen[k..] {
            assert!(all(&s) == *want);
            s.step(0.1).unwrap();
        }
    }
    s.restart(0.0).unwrap();
    assert_eq!(all(&s), start);
    // Another seed, another run; and a replicate's salt is one.
    let (other, c) = run(&ANIMALS, 8, 0.1);
    assert_ne!(bits(&values(&other, c, "e")), bits(&values(&s, b, "e")));
    s.reseed(Some(1));
    s.restart(0.0).unwrap();
    assert_ne!(all(&s), start);
    s.reseed(None);
    s.restart(0.0).unwrap();
    assert_eq!(all(&s), start);
}

/// Outputs over rows by id, step by step.
fn by_id(lines: &[&str], port: &str, steps: usize) -> Vec<std::collections::BTreeMap<u64, u64>> {
    let (mut s, b) = run(lines, 5, 0.1);
    (0..steps)
        .map(|_| {
            let v = s.output(b, port).unwrap();
            let n = v[1] as usize;
            let of = v[2..2 + n].iter().zip(&v[2 + n..]);
            let now = of.map(|(id, x)| (*id as u64, x.to_bits())).collect();
            s.step(0.1).unwrap();
            now
        })
        .collect()
}

#[test]
fn a_draw_is_its_own_lines_and_rows() {
    let all: Vec<&str> = ANIMALS.to_vec();
    let luck = by_id(&all, "luck", 20);
    // Other lines edited, removed and put in another order.
    let mut edited = all.clone();
    edited[5] = "e[n+1] = e + 0.1*normal(a)*uniform(a) + uniform()";
    edited[8] = "another = normal(a) + uniform(a)";
    edited.swap(5, 6);
    edited.pop();
    edited[9] = "add a from a where uniform(a) < 0.5*(t > 0.5): e = 1, x = 0";
    let after = by_id(&edited, "luck", 20);
    let mut shared = 0;
    for (a, b) in luck.iter().zip(&after) {
        for (id, x) in a {
            if let Some(y) = b.get(id) {
                assert_eq!(x, y, "row {id}");
                shared += 1;
            }
        }
    }
    assert!(shared > 500, "{shared}");
    // Its own line's first draw stays when a second follows it.
    let one = by_id(&all, "luck", 3);
    let mut longer = all.clone();
    longer[4] = "luck = uniform(a) + 0*uniform(a)";
    assert_eq!(one, by_id(&longer, "luck", 3));
}

/// What a formula shows is what the next step uses: in the state's line
/// and in the rules.
#[test]
fn a_formula_shows_the_draw_the_next_step_uses() {
    let (mut s, b) = run(
        &[
            "table a",
            "start a = 200",
            "state last[a] = 0",
            "r = uniform(a)",
            "last[n+1] = r",
            "remove a where r < 0.1",
        ],
        2,
        0.1,
    );
    for _ in 0..10 {
        let mut kept = values(&s, b, "r");
        kept.retain(|r| *r >= 0.1);
        s.step(0.1).unwrap();
        assert_eq!(bits(&values(&s, b, "last")), bits(&kept));
    }
}

#[test]
fn starting_values_of_rates_are_drawn_too() {
    let lines = ["grid k = 1000", "state x[k] = normal(k)", "dx/dt = -x"];
    for method in ["rk4", "trbdf2"] {
        let mut r = Registry::new();
        simsandbox_eq::register(&mut r).unwrap();
        let config = BlockConfig {
            method: MethodSettings::new(method),
            definition: lines.iter().map(|l| l.to_string()).collect(),
            ..Default::default()
        };
        let mut m = Model::new();
        let b = m.add(r.build("eq.equations", "b", &config).unwrap());
        let mut s = Simulator::new(m, 0.0).unwrap();
        let x0 = values(&s, b, "x");
        assert!(mean(&x0).abs() < 5.0 / 1000f64.sqrt());
        assert!(x0.iter().any(|x| *x > 1.0) && x0.iter().any(|x| *x < -1.0));
        s.step(0.1).unwrap();
        for (x, x0) in values(&s, b, "x").iter().zip(&x0) {
            assert!((x - x0 * (-0.1f64).exp()).abs() < 1e-3 * x0.abs());
        }
    }
}

#[test]
fn dt_is_the_blocks_step() {
    let lines = [
        "state x [m] = 0",
        "param v [m/s] = 3",
        "h = dt",
        "x[n+1] = x + v*dt",
    ];
    // Told before the first step, in the unit of t.
    let (mut s, b) = run(&lines, 1, 0.25);
    assert_eq!(values(&s, b, "h"), [0.25]);
    s.step(0.25).unwrap();
    assert_eq!(values(&s, b, "x"), [0.75]);
    // Another step: its own length, and what was shown follows.
    s.step(0.5).unwrap();
    assert_eq!(values(&s, b, "x"), [2.25]);
    assert_eq!(values(&s, b, "h"), [0.5]);
    // A start written with it (the position a step earlier).
    let (s, b) = run(&["grid k = 1", "state p[k] = -3*dt", "p[n+1] = p"], 1, 0.25);
    assert_eq!(values(&s, b, "p"), [-0.75]);
    // In a block with rates, its rules have it.
    let (mut s, b) = run(
        &[
            "table a",
            "start a = 3",
            "state x[a] = id(a)",
            "dx/dt = 0",
            "remove a where x < 2*dt",
        ],
        1,
        0.5,
    );
    s.step(0.5).unwrap();
    assert_eq!(values(&s, b, "x"), [1.0, 2.0]);
    // One declared is the block's own.
    for own in ["param dt = 7", "input dt = 7"] {
        let (s, b) = run(&[own, "h = dt", "x[n+1] = x"], 1, 0.25);
        assert_eq!(values(&s, b, "h"), [7.0], "{own}");
    }
    let (s, b) = run(&["dt = 7", "h = dt", "x[n+1] = x"], 1, 0.25);
    assert_eq!(values(&s, b, "h"), [7.0]);
}

/// On clocks of their own, blocks have each its clock's step; listed
/// instants are as far apart as they are.
#[test]
fn dt_is_the_step_of_the_blocks_clock() {
    let lines = ["h = dt", "r = uniform()", "state x = 0", "x[n+1] = x + dt"];
    let (mut m, b) = model(&lines, 1, 0.1).unwrap();
    let times = vec![(1, 0.1), (3, 0.3), (10, 1.0)];
    let clock = Clock {
        dt: 0.1,
        times,
        ..Default::default()
    };
    m.set_clocks(vec![clock], vec![0]).unwrap();
    let mut s = Simulator::new(m, 0.0).unwrap();
    let mut shots = Vec::new();
    for want in [0.1, 0.2, 0.7, 0.7] {
        let h = values(&s, b, "h")[0];
        assert!((h - want).abs() < 1e-15, "{h}");
        shots.push((s.snapshot(), bits(&values(&s, b, "h")), values(&s, b, "r")));
        s.step(0.0).unwrap();
    }
    assert!((values(&s, b, "x")[0] - 1.0).abs() < 1e-15);
    for (shot, h, r) in &shots {
        s.restore(shot);
        assert_eq!(
            (bits(&values(&s, b, "h")), values(&s, b, "r")),
            (h.clone(), r.clone())
        );
    }
}

#[test]
fn mod_wraps_and_is_never_negative() {
    let (s, b) = run(
        &[
            "grid k = 7",
            "param a[k] [m] = 0",
            "param size [m] = 40",
            "w = mod(a, size)",
            "back = mod(a, -size)",
        ],
        1,
        0.1,
    );
    let mut s = s;
    let cases = [
        (0.0, 0.0),
        (39.5, 39.5),
        (40.0, 0.0),
        (81.0, 1.0),
        (-0.5, 39.5),
        (-80.0, 0.0),
        (-1e-20, 0.0),
    ];
    for (k, (a, _)) in cases.iter().enumerate() {
        s.set_param(b, &format!("a[{k}]"), *a).unwrap();
    }
    s.refresh().unwrap();
    let want = cases.map(|c| c.1);
    assert_eq!(bits(&values(&s, b, "w")), bits(&want));
    assert_eq!(bits(&values(&s, b, "back")), bits(&want));
    let e = refused(&["param a [m] = 1", "w = mod(a, 2)"]);
    assert!(e.contains("two arguments are in m and"), "{e}");
}

#[test]
fn draws_and_dt_stand_only_where_they_mean_something() {
    for (lines, line, says) in [
        (
            &["dx/dt = normal()"][..],
            1,
            "noise in a rate needs a method",
        ),
        (&["f = uniform()", "dx/dt = f"], 1, "noise in a rate"),
        (
            &["y = 2*uniform()"],
            1,
            "a block without states does not draw",
        ),
        (
            &[
                "grid k = 3",
                "unknown f[k]",
                "x[n+1] = x",
                "f*f = uniform(k)",
            ],
            4,
            "draw them in a line above",
        ),
        (
            &[
                "table a",
                "state e[a]",
                "de/dt = 0",
                "remove a where uniform(a) < 0.1",
            ],
            4,
            "only for starting values",
        ),
        (
            &["grid k = 0 .. uniform(), 4", "state e[k]", "e[n+1] = e"],
            1,
            "not drawn here",
        ),
        (
            &[
                "grid k = 0 .. 1, 4",
                "state e[k]",
                "e[n+1] = e",
                "edge e: k- = normal()",
            ],
            4,
            "not drawn here",
        ),
        (
            &["x[n+1] = uniform(y)"],
            1,
            "takes what it gives a number for each of",
        ),
        (
            &["grid k = 3", "x[n+1] = sum(normal(2*k))"],
            2,
            "takes what it gives",
        ),
        (
            &[
                "grid k = 3",
                "table a",
                "state e[a]",
                "e[n+1] = sum(uniform(a, k))",
            ],
            4,
            "not of both",
        ),
        (&["y = x*dt", "dx/dt = 1"], 1, "'dt' is the step of maps"),
        (&["param k = 2", "y = k*dt"], 2, "'param dt = 1'"),
        // In metres, and a draw is a number.
        (
            &["state x [m] = 0", "x[n+1] = x + normal()"],
            2,
            "cannot add m and 1",
        ),
    ] {
        let e = refused(lines);
        assert!(e.contains(says), "{lines:?}: {e}");
        assert!(
            e.contains(&format!("line {line}, column ")),
            "{lines:?}: {e}"
        );
    }
}

/// The same bits whichever way the programs run.
#[test]
fn machine_code_draws_the_same_bits() {
    let at = |cells: usize| {
        let grid = format!("grid k = {cells}");
        let lines = [
            grid.as_str(),
            "state x[k] = uniform(k)",
            "r = mod(x + normal(k), 1)*dt",
            "x[n+1] = mod(r + uniform(k) + 0.1*normal(k), 1)",
        ];
        let (mut s, b) = run(&lines, 4, 0.1);
        for _ in 0..5 {
            s.step(0.1).unwrap();
        }
        [values(&s, b, "x"), values(&s, b, "r")]
    };
    // Few cells are interpreted, many compiled; a cell's draws are its own.
    let (few, many) = (at(20), at(20_000));
    for (f, m) in few.iter().zip(&many) {
        assert_eq!(bits(f), bits(&m[..20]));
    }
}

/// A model changed on the way goes on with the draws and the step it is at.
#[test]
fn going_on_keeps_the_step_and_takes_the_new_length() {
    use simsandbox_core::sim::Origin;
    let lines = ["h = dt", "r = uniform()", "x[n+1] = x + normal()"];
    let (mut old, b) = run(&lines, 6, 0.1);
    for _ in 0..7 {
        old.step(0.1).unwrap();
    }
    let was = old.point().unwrap();
    let same = |name: &str| {
        Some(Origin {
            block: name.into(),
            unchanged: true,
            states: Vec::new(),
        })
    };
    for dt in [0.1, 0.2] {
        let (mut new, c) = run(&lines, 6, dt);
        new.go_on_from(&was, &same, false).unwrap();
        assert_eq!(values(&new, c, "h"), [dt]);
        for port in ["r", "x"] {
            assert_eq!(bits(&values(&new, c, port)), bits(&values(&old, b, port)));
        }
        let back = old.snapshot();
        for _ in 0..3 {
            new.step(dt).unwrap();
            old.step(0.1).unwrap();
            assert_eq!(bits(&values(&new, c, "x")), bits(&values(&old, b, "x")));
        }
        old.restore(&back);
    }
}
