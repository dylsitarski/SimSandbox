use super::*;
use crate::Integrator;

/// A system, a long enough run of it, and where to start from.
struct Case {
    name: &'static str,
    f: fn(&[f64], &mut [f64]),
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
    let case = |name, f, run, starts| Case {
        name,
        f,
        run,
        starts,
    };
    vec![
        case(
            "bistable",
            |x, f| f[0] = 0.1 + x[0] - x[0].powi(3),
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
            200.0,
            spread(60, &[(-15.0, 15.0), (-15.0, 15.0), (0.0, 25.0)]),
        ),
        case(
            "switch",
            |x, f| {
                f[0] = 4.0 / (1.0 + x[1].powi(2)) - x[0];
                f[1] = 4.0 / (1.0 + x[0].powi(2)) - x[1];
            },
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
            1000.0,
            spread(50, &[(0.05, 3.0), (0.05, 3.0)]),
        ),
        case(
            "pendulum",
            |x, f| {
                f[0] = x[1];
                f[1] = -9.81 * x[0].sin() - 0.5 * x[1];
            },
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

/// As in the ADR's table: where the search ends beside where a run does.
#[test]
fn the_search_ends_where_a_run_settles() {
    let run = Integrator::Dopri5 {
        rtol: 1e-9,
        atol: 1e-12,
    };
    let (mut all, mut same, mut worst) = (0, 0, 0);
    for c in cases() {
        let n = c.starts[0].len();
        let p = dense(n);
        let (mut agree, mut none, mut count) = (0, 0, 0);
        for start in &c.starts {
            let calls = std::cell::Cell::new(0);
            let rates = |x: &[f64], f: &mut [f64]| {
                calls.set(calls.get() + 1);
                (c.f)(x, f)
            };
            let m = Moving {
                rates: &rates,
                along: None,
            };
            let mut x = start.clone();
            let found = find(&m, &p, search(false), &mut x);
            let mut end = start.clone();
            run.advance(&|_, x, f| (c.f)(x, f), 0.0, c.run, &mut end)
                .unwrap();
            count += calls.get();
            worst = worst.max(calls.get());
            match found {
                Ok(()) => {
                    let near = x.iter().zip(&end).all(|(a, b)| (a - b).abs() < 1e-4);
                    agree += usize::from(near);
                    if !near {
                        println!("{} {start:?}: {x:?}, the run {end:?}", c.name);
                    }
                }
                Err(e) => {
                    none += 1;
                    println!("{} {start:?}: {e:?}", c.name);
                }
            }
        }
        println!(
            "{}: {agree} of {} ({none} none), {} evaluations each",
            c.name,
            c.starts.len(),
            count / c.starts.len()
        );
        all += c.starts.len();
        same += agree;
    }
    println!("{same} of {all}, at most {worst} evaluations");
    assert!(same * 100 >= all * 96, "{same} of {all}");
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
