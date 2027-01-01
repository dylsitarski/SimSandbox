use super::*;
use crate::{EquationSet, Integrator, OdeSystem};
use simsandbox_core::block::{At, Changes, Equations};

/// A system, a long enough run of it, and where to start from.
struct Case {
    name: &'static str,
    f: fn(&[f64], &mut [f64]),
    /// The same as typed.
    lines: &'static [&'static str],
    run: f64,
    starts: Vec<Vec<f64>>,
}

/// `n` starts spread evenly over the box, the same each time.
fn spread(n: usize, ranges: &[(f64, f64)]) -> Vec<Vec<f64>> {
    const BY: [f64; 3] = [0.754_877_666_246_69, 0.569_840_290_998_05, 0.438_579_021_7];
    (1..=n)
        .map(|k| {
            let at = |(d, &(a, b)): (usize, &(f64, f64))| a + (b - a) * (k as f64 * BY[d]).fract();
            ranges.iter().enumerate().map(at).collect()
        })
        .collect()
}

fn cases() -> Vec<Case> {
    let case = |name, f, lines, run, starts| Case {
        name,
        f,
        lines,
        run,
        starts,
    };
    vec![
        case(
            "bistable",
            |x, f| f[0] = 0.1 + x[0] - x[0].powi(3),
            &["dx/dt = 0.1 + x - x^3"],
            200.0,
            spread(40, &[(-3.0, 3.0)]),
        ),
        case(
            "lorenz at 10",
            |x, f| {
                f[0] = 10.0 * (x[1] - x[0]);
                f[1] = x[0] * (10.0 - x[2]) - x[1];
                f[2] = x[0] * x[1] - 8.0 / 3.0 * x[2];
            },
            &[
                "dx/dt = 10*(y - x)",
                "dy/dt = x*(10 - z) - y",
                "dz/dt = x*y - 8/3*z",
            ],
            200.0,
            spread(60, &[(-15.0, 15.0), (-15.0, 15.0), (0.0, 25.0)]),
        ),
        case(
            "switch",
            |x, f| {
                f[0] = 4.0 / (1.0 + x[1].powi(2)) - x[0];
                f[1] = 4.0 / (1.0 + x[0].powi(2)) - x[1];
            },
            &["dx/dt = 4/(1 + y^2) - x", "dy/dt = 4/(1 + x^2) - y"],
            400.0,
            spread(56, &[(0.0, 5.0), (0.0, 5.0)]),
        ),
        case(
            "reactor",
            // Conversion and temperature, with three states of rest.
            |x, f| {
                let r = 0.072 * (1.0 - x[0]) * (x[1] / (1.0 + x[1] / 20.0)).exp();
                f[0] = -x[0] + r;
                f[1] = -x[1] + 8.0 * r - 0.3 * x[1];
            },
            &[
                "r = 0.072*(1 - x)*exp(T/(1 + T/20))",
                "dx/dt = -x + r",
                "dT/dt = -T + 8*r - 0.3*T",
            ],
            400.0,
            spread(50, &[(0.0, 1.0), (0.0, 8.0)]),
        ),
        case(
            "closed chain",
            |x, f| {
                let (a, b, c) = (2.0 * x[0], 0.5 * x[1], 1.0 * x[2]);
                f[0] = c - a;
                f[1] = a - b;
                f[2] = b - c;
            },
            &[
                "da/dt = c - 2*a",
                "db/dt = 2*a - 0.5*b",
                "dc/dt = 0.5*b - c",
            ],
            200.0,
            spread(40, &[(0.0, 3.0), (0.0, 3.0), (0.0, 3.0)]),
        ),
        case(
            "predators",
            |x, f| {
                let eaten = x[0] * x[1] / (1.0 + 0.5 * x[0]);
                f[0] = x[0] * (1.0 - x[0] / 2.0) - eaten;
                f[1] = 0.8 * eaten - 0.5 * x[1];
            },
            &[
                "eaten = x*y/(1 + 0.5*x)",
                "dx/dt = x*(1 - x/2) - eaten",
                "dy/dt = 0.8*eaten - 0.5*y",
            ],
            1000.0,
            spread(50, &[(0.05, 3.0), (0.05, 3.0)]),
        ),
        case(
            "pendulum",
            |x, f| {
                f[0] = x[1];
                f[1] = -9.81 * x[0].sin() - 0.5 * x[1];
            },
            &["da/dt = w", "dw/dt = -9.81*sin(a) - 0.5*w"],
            200.0,
            spread(60, &[(-3.0, 3.0), (-6.0, 6.0)]),
        ),
    ]
}

fn search(nearest: bool) -> Search {
    Search {
        nearest,
        rtol: 1e-10,
        jacobian: Jacobian::Differences,
    }
}

/// Every rate reading every state.
fn dense(n: usize) -> Pattern {
    pattern(vec![(0..n).collect(); n])
}

/// As in the ADR's table: where the search ends beside where a run does,
/// with exact derivatives, as typed equations have, and by differences;
/// and what that costs.
#[test]
fn the_search_ends_where_a_run_settles() {
    let run = Integrator::Dopri5 {
        rtol: 1e-9,
        atol: 1e-12,
    };
    let (mut all, mut same) = (0, [0; 2]);
    for c in cases() {
        let lines: Vec<String> = c.lines.iter().map(|l| l.to_string()).collect();
        let set = EquationSet::parse("b", &lines).unwrap();
        let p = vec![1.0; OdeSystem::spec(&set).params.len()];
        let structure = pattern(set.sparsity().unwrap());
        let calls = [(); 2].map(|()| std::cell::Cell::new(0));
        let rates = |x: &[f64], f: &mut [f64]| {
            calls[0].set(calls[0].get() + 1);
            set.rhs(0.0, x, &[], &p, f);
        };
        let along = |x: &[f64], by: &[Lanes], f: &mut [Lanes]| {
            calls[1].set(calls[1].get() + 1);
            let at = At {
                t: 0.0,
                x,
                u: &[],
                p: &p,
            };
            let by = Changes {
                x: by,
                ..Default::default()
            };
            set.as_derivatives().unwrap().rhs_along(at, by, f);
            true
        };
        let m = Moving {
            rates: &rates,
            along: Some(&along),
        };
        let ends: Vec<Vec<f64>> = c
            .starts
            .iter()
            .map(|start| {
                let mut end = start.clone();
                run.advance(&|_, x, f| (c.f)(x, f), 0.0, c.run, &mut end)
                    .unwrap();
                end
            })
            .collect();
        for (k, jacobian) in [Jacobian::Exact, Jacobian::Differences]
            .into_iter()
            .enumerate()
        {
            calls.iter().for_each(|c| c.set(0));
            let how = Search {
                jacobian,
                ..search(false)
            };
            let agrees = |(start, end): &(&Vec<f64>, &Vec<f64>)| {
                let mut x = start.to_vec();
                find(&m, &structure, how, &mut x).is_ok()
                    && x.iter().zip(*end).all(|(a, b)| (a - b).abs() < 1e-4)
            };
            let n = c.starts.len();
            let agree = c.starts.iter().zip(&ends).filter(agrees).count();
            let [f, d] = calls.each_ref().map(|c| c.get() / n);
            println!(
                "{}, {jacobian:?}: {agree} of {n}, {f} rates and {d} derivatives each",
                c.name
            );
            assert!(k == 1 || f + d < 250, "{}: {f} and {d}", c.name);
            same[k] += agree;
        }
        all += c.starts.len();
    }
    println!("{same:?} of {all}");
    assert!(
        same.iter().all(|s| s * 100 >= all * 96),
        "{same:?} of {all}"
    );
}

/// A system's rates.
type F = fn(&[f64], &mut [f64]);

fn settle(f: F, x: &[f64]) -> Result<Vec<f64>, Restless> {
    let m = Moving {
        rates: &|x, g| f(x, g),
        along: None,
    };
    let mut x = x.to_vec();
    find(&m, &dense(x.len()), search(false), &mut x).map(|()| x)
}

fn near(got: &[f64], want: &[f64], within: f64) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= within * w.abs(), "{got:?}, not {want:?}");
    }
}

#[test]
fn what_does_not_rest_is_not_given_a_state() {
    // Swings for ever, about 0.
    let e = settle(
        |x, f| {
            f[0] = x[1];
            f[1] = -x[0].sin();
        },
        &[1.0, 0.0],
    );
    assert!(matches!(e, Err(Restless::Swings { .. })), "{e:?}");
    // Van der Pol's oscillator: leaves 0, and goes round.
    let e = settle(
        |x, f| {
            f[0] = x[1];
            f[1] = (1.0 - x[0] * x[0]) * x[1] - x[0];
        },
        &[0.5, 0.0],
    );
    assert!(
        matches!(e, Err(Restless::Moving { .. } | Restless::Swings { .. })),
        "{e:?}"
    );
    // Lorenz's system where it is chaotic.
    let e = settle(
        |x, f| {
            f[0] = 10.0 * (x[1] - x[0]);
            f[1] = x[0] * (28.0 - x[2]) - x[1];
            f[2] = x[0] * x[1] - 8.0 / 3.0 * x[2];
        },
        &[1.0, 1.0, 1.0],
    );
    assert!(
        matches!(e, Err(Restless::Moving { .. } | Restless::Swings { .. })),
        "{e:?}"
    );
    // Growth: by itself, steadily, and beyond all numbers in a finite time.
    let fs: [F; 3] = [
        |x, f| f[0] = 0.5 * x[0],
        |_, f| f[0] = 1.0,
        |x, f| f[0] = x[0] * x[0],
    ];
    for f in fs {
        let e = settle(f, &[1.0]);
        assert!(matches!(e, Err(Restless::Grows { .. })), "{e:?}");
    }
    // Not a number.
    let e = settle(|x, f| f[0] = x[0].sqrt(), &[-1.0]);
    assert!(matches!(e, Err(Restless::NotANumber { state: 0 })), "{e:?}");
}

/// What the run keeps is kept, whatever units each state is in.
#[test]
fn a_closed_chain_keeps_its_total_in_any_units() {
    // a -> b -> c -> a at 2, 0.5 and 1: shares 1/2, 2 and 1 of 3.5.
    let chain = |units: [f64; 3]| {
        let rates = move |x: &[f64], f: &mut [f64]| {
            let (a, b, c) = (
                2.0 * x[0] / units[0],
                0.5 * x[1] / units[1],
                x[2] / units[2],
            );
            f[0] = (c - a) * units[0];
            f[1] = (a - b) * units[1];
            f[2] = (b - c) * units[2];
        };
        let m = Moving {
            rates: &rates,
            along: None,
        };
        let mut x = vec![3.0 * units[0], 0.3 * units[1], 0.1 * units[2]];
        find(&m, &dense(3), search(false), &mut x).unwrap();
        let share = |k: usize, of: f64| 3.4 * of / 3.5 * units[k];
        near(&x, &[share(0, 0.5), share(1, 2.0), share(2, 1.0)], 1e-9);
    };
    chain([1.0; 3]);
    chain([1e9, 1.0, 1e-9]);
    chain([1e-12, 1e6, 300.0]);
}

#[test]
fn slow_fast_and_empty_systems_rest() {
    // Rates 1e9 apart, and a start at 0.
    let x = settle(
        |x, f| {
            f[0] = 1e6 * (2.0 - x[0]);
            f[1] = 1e-3 * (x[0] - x[1]);
        },
        &[0.0, 0.0],
    );
    near(&x.unwrap(), &[2.0, 2.0], 1e-10);
    // All goes, exponentially and slower than that.
    let x = settle(|x, f| f[0] = -3.0 * x[0], &[1.0]).unwrap();
    assert!(x[0].abs() < 1e-10, "{x:?}");
    let x = settle(|x, f| f[0] = -x[0] * x[0], &[1.0]).unwrap();
    assert!(x[0].abs() < 1e-10, "{x:?}");
    // Robertson's reactions: all ends as the third.
    let x = settle(
        |x, f| {
            let (a, b, c) = (0.04 * x[0], 1e4 * x[1] * x[2], 3e7 * x[1] * x[1]);
            f[0] = b - a;
            f[1] = a - b - c;
            f[2] = c;
        },
        &[1.0, 0.0, 0.0],
    )
    .unwrap();
    assert!((x[2] - 1.0).abs() < 1e-6, "{x:?}");
    // At rest from the start, if only just.
    let x = settle(|x, f| f[0] = x[0] - x[0].powi(3), &[0.0]).unwrap();
    assert_eq!(x, [0.0]);
    let x = settle(|x, f| f[0] = x[0] - x[0].powi(3), &[1e-9]).unwrap();
    near(&x, &[1.0], 1e-10);
}

/// Near a fold, where settling is slow: x^2 = r from above, r going to 0.
#[test]
fn up_to_a_fold_the_state_is_as_exact() {
    for r in [1e-2f64, 1e-6, 1e-10] {
        let rates = move |x: &[f64], f: &mut [f64]| f[0] = r - x[0] * x[0];
        let m = Moving {
            rates: &rates,
            along: None,
        };
        let mut x = vec![1.0];
        find(&m, &dense(1), search(false), &mut x).unwrap();
        near(&x, &[r.sqrt()], 1e-9);
    }
}

#[test]
fn nearest_takes_what_is_near_stable_or_not() {
    let m = Moving {
        rates: &|x, f| f[0] = x[0] - x[0].powi(3),
        along: None,
    };
    let mut x = vec![0.2];
    find(&m, &dense(1), search(true), &mut x).unwrap();
    assert!(x[0].abs() < 1e-12, "{x:?}");
    let mut x = vec![0.2];
    find(&m, &dense(1), search(false), &mut x).unwrap();
    near(&x, &[1.0], 1e-10);
}

/// Just past a fold the run lingers where the state was, then goes on to
/// the other: dx/dt = r + a x - x^3, beyond r = -2 (a/3)^(3/2).
#[test]
fn just_past_a_fold_the_search_goes_on_to_the_other_state() {
    let pattern = pattern(vec![vec![0]]);
    let (mut n, mut lost) = (0, Vec::new());
    for a in [0.3f64, 0.7, 1.0, 1.5, 4.0] {
        for k in 0..55 {
            let past = 10f64.powf(-1.0 - 0.2 * f64::from(k));
            let r = -2.0 * (a / 3.0).powf(1.5) * (1.0 + past);
            for start in [0.8, 1.3, 2.0, 7.0, 50.0] {
                let rates = |x: &[f64], f: &mut [f64]| f[0] = r + a * x[0] - x[0].powi(3);
                let along = |x: &[f64], by: &[Lanes], f: &mut [Lanes]| {
                    f[0] = by[0].map(|d| (a - 3.0 * x[0] * x[0]) * d);
                    true
                };
                let m = Moving {
                    rates: &rates,
                    along: Some(&along),
                };
                let exact = Search {
                    jacobian: Jacobian::Exact,
                    ..search(false)
                };
                n += 1;
                let mut x = vec![start];
                let found = find(&m, &pattern, exact, &mut x);
                let mut f = [0.0];
                rates(&x, &mut f);
                if found.is_err() || x[0] > 0.0 || f[0].abs() > 1e-8 {
                    lost.push((a, past, start, x[0]));
                }
            }
        }
    }
    assert!(lost.is_empty(), "{} of {n}: {:?}", lost.len(), lost[0]);
}
