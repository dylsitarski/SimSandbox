//! Events located within a step (ADR 0117; ADR 0088 point 7 for blocks'
//! own states): a block declares guards on its state, and a step in which
//! one crosses below zero is cut at the crossing, the block's `jump`
//! applied there, and the rest of the step advanced. The kernel uses this
//! for fused groups; a block stepping itself calls [`advance_located`].

use crate::Result;

/// Capability: guards on a block's state, and what happens when one is
/// crossed (an impact, a switch). No physics: the block says what.
pub trait Events {
    /// How many guards it has.
    fn guards(&self) -> usize;
    /// Each guard at the state `x` with parameters `p`: 0 or more where
    /// the state may be; going below 0 within a step is an event.
    fn guard(&self, x: &[f64], p: &[f64], g: &mut [f64]);
    /// At an event, just past the crossing: change the state. `fired`
    /// marks the guards below 0 there.
    fn jump(&self, x: &mut [f64], p: &[f64], fired: &[bool]);
}

/// The most events located in one step; past it, the rest of the step is
/// advanced and each block's `jump` puts its state back within its guards.
pub const MAX_EVENTS: usize = 32;

/// A block with guards, its part of a combined state.
pub struct Guarded<'a> {
    pub events: &'a dyn Events,
    pub params: &'a [f64],
    pub offset: usize,
    pub len: usize,
}

/// Every part's guards at `x`, concatenated.
fn guards(parts: &[Guarded<'_>], x: &[f64], g: &mut Vec<f64>) {
    g.clear();
    for p in parts {
        let at = g.len();
        g.resize(at + p.events.guards(), 0.0);
        p.events
            .guard(&x[p.offset..p.offset + p.len], p.params, &mut g[at..]);
    }
}

/// The smallest guard of those `watched`: what must stay at 0 or more.
fn lowest(g: &[f64], watched: &[bool]) -> f64 {
    g.iter()
        .zip(watched)
        .filter(|(_, w)| **w)
        .map(|(v, _)| *v)
        .fold(f64::INFINITY, f64::min)
}

/// Advances a state from a time by a step: `(t, h, x)`.
pub type Advance<'a> = dyn FnMut(f64, f64, &mut [f64]) -> Result<()> + 'a;

/// Advance `x` from `t` over `dt` with `advance`, cutting the step at
/// each guard crossing: located by regula falsi (Illinois) on the time,
/// advancing again from the last cut each try, then the parts' `jump`
/// applied just past it. Returns how many events there were. Without a
/// crossing it is one advance and one evaluation of the guards.
pub fn advance_located(
    advance: &mut Advance<'_>,
    parts: &[Guarded<'_>],
    t: f64,
    dt: f64,
    x: &mut [f64],
) -> Result<usize> {
    if parts.is_empty() {
        advance(t, dt, x)?;
        return Ok(0);
    }
    let end = t + dt;
    let mut start = t;
    let mut x0 = x.to_vec();
    let (mut g0, mut g) = (Vec::new(), Vec::new());
    let mut events = 0;
    loop {
        // Before any event the step is `dt` itself: `(t + dt) - t` may
        // round, and a model whose stops are never reached steps as one
        // without them, bit for bit.
        let h = if events == 0 { dt } else { end - start };
        x.copy_from_slice(&x0);
        advance(start, h, x)?;
        guards(parts, &x0, &mut g0);
        guards(parts, x, &mut g);
        // Guards that may cross: those at 0 or more at the cut.
        let watched: Vec<bool> = g0.iter().map(|v| *v >= 0.0).collect();
        let crossed = lowest(&g, &watched) < 0.0;
        if !crossed {
            break;
        }
        if events == MAX_EVENTS {
            jump_all(parts, x, &g);
            break;
        }
        // The crossing, bracketed in (a, b].
        let (mut a, mut ga) = (0.0, lowest(&g0, &watched));
        let (mut b, mut gb) = (h, lowest(&g, &watched));
        let mut xb = x.to_vec();
        let mut xc = x.to_vec();
        let mut side = 0;
        for _ in 0..100 {
            if b - a <= 1e-12 * h.max(f64::MIN_POSITIVE) {
                break;
            }
            let mut c = (a * gb - b * ga) / (gb - ga);
            if !(c > a && c < b) {
                c = 0.5 * (a + b);
            }
            xc.copy_from_slice(&x0);
            advance(start, c, &mut xc)?;
            guards(parts, &xc, &mut g);
            let gc = lowest(&g, &watched);
            if gc < 0.0 {
                b = c;
                gb = gc;
                xb.copy_from_slice(&xc);
                if side == -1 {
                    ga *= 0.5;
                }
                side = -1;
            } else {
                a = c;
                ga = gc;
                if side == 1 {
                    gb *= 0.5;
                }
                side = 1;
            }
        }
        x.copy_from_slice(&xb);
        guards(parts, x, &mut g);
        jump_all(parts, x, &g);
        events += 1;
        start += b;
        x0.copy_from_slice(x);
        if end - start <= 0.0 {
            break;
        }
    }
    Ok(events)
}

/// Each part's `jump` with the guards below 0 in `g` marked.
fn jump_all(parts: &[Guarded<'_>], x: &mut [f64], g: &[f64]) {
    let mut at = 0;
    for p in parts {
        let n = p.events.guards();
        let fired: Vec<bool> = g[at..at + n].iter().map(|v| *v < 0.0).collect();
        at += n;
        if fired.iter().any(|f| *f) {
            p.events
                .jump(&mut x[p.offset..p.offset + p.len], p.params, &fired);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ball over a floor: state `[height, velocity]`, falling at `g`;
    /// at the floor its velocity becomes `−e` times itself.
    struct Ball {
        e: f64,
    }

    impl Events for Ball {
        fn guards(&self) -> usize {
            1
        }
        fn guard(&self, x: &[f64], _: &[f64], g: &mut [f64]) {
            g[0] = x[0];
        }
        fn jump(&self, x: &mut [f64], _: &[f64], fired: &[bool]) {
            if fired[0] {
                x[0] = 0.0;
                x[1] *= -self.e;
            }
        }
    }

    const G: f64 = 9.81;

    /// Exact free fall over `h` from `x`: what any exact method gives.
    fn fall(_: f64, h: f64, x: &mut [f64]) -> Result<()> {
        x[0] += x[1] * h - 0.5 * G * h * h;
        x[1] -= G * h;
        Ok(())
    }

    #[test]
    fn a_ball_bounces_at_the_instant_it_reaches_the_floor() {
        // Dropped from 1 m: it lands at √(2/g) with speed √(2g), leaves
        // with e times that, and is at the top again after as long again
        // times e, at e² metres.
        let e = 0.8;
        let ball = Ball { e };
        let parts = [Guarded {
            events: &ball,
            params: &[],
            offset: 0,
            len: 2,
        }];
        let land = (2.0 / G).sqrt();
        let v = (2.0 * G).sqrt();
        let top = land + e * v / G;
        let mut x = [1.0, 0.0];
        let (mut t, dt) = (0.0, 0.05);
        let mut n = 0;
        while t + dt <= top + 1e-12 {
            n += advance_located(&mut fall, &parts, t, dt, &mut x).unwrap();
            t += dt;
        }
        // To the top exactly.
        let rest = top - t;
        n += advance_located(&mut fall, &parts, t, rest, &mut x).unwrap();
        assert_eq!(n, 1);
        assert!((x[0] - e * e).abs() < 1e-9, "{x:?}");
        assert!(x[1].abs() < 1e-9, "{x:?}");
    }

    #[test]
    fn a_step_without_a_crossing_is_one_advance() {
        let ball = Ball { e: 0.5 };
        let parts = [Guarded {
            events: &ball,
            params: &[],
            offset: 0,
            len: 2,
        }];
        let mut calls = 0;
        let mut x = [1.0, 0.0];
        let mut adv = |t: f64, h: f64, x: &mut [f64]| {
            calls += 1;
            fall(t, h, x)
        };
        assert_eq!(
            advance_located(&mut adv, &parts, 0.0, 0.1, &mut x).unwrap(),
            0
        );
        assert_eq!(calls, 1);
        let mut y = [1.0, 0.0];
        fall(0.0, 0.1, &mut y).unwrap();
        assert_eq!(x, y);
    }

    #[test]
    fn bounces_that_shrink_end_within_the_limit_of_events() {
        // e = 0.5 over 10 s: the bounces' times sum to a finite instant,
        // and the step's events stop at the limit with the ball put back
        // on the floor, never below it.
        let ball = Ball { e: 0.5 };
        let parts = [Guarded {
            events: &ball,
            params: &[],
            offset: 0,
            len: 2,
        }];
        let mut x = [1.0, 0.0];
        let mut t = 0.0;
        for _ in 0..100 {
            advance_located(&mut fall, &parts, t, 0.1, &mut x).unwrap();
            t += 0.1;
            assert!(x[0] >= -1e-9, "{x:?} at {t}");
        }
    }
}
