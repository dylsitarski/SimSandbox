//! A view written in Rust: a globe with the orbit of a position around it,
//! what lies behind the globe drawn faintly. It returns a list of numbers.
use std::cell::RefCell;

thread_local! { static ROOM: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn simsandbox_memory(n: i32) -> *mut f64 {
    ROOM.with_borrow_mut(|r| {
        r.resize(r.len().max(n as usize), 0.0);
        r.as_mut_ptr()
    })
}

const LINE: f64 = 1.0;
const DISC: f64 = 2.0;

/// Seen from longitude 40°, latitude 25°: right, up, towards the eye.
fn turn(p: [f64; 3]) -> [f64; 3] {
    let ((sl, cl), (sb, cb)) = (0.7f64.sin_cos(), 0.44f64.sin_cos());
    let (a, b) = (-sl * p[0] + cl * p[1], cl * p[0] + sl * p[1]);
    [a, cb * p[2] - sb * b, cb * b + sb * p[2]]
}

/// `signals`: x, y, z, each `n` samples, one after another. Writes at most
/// `room` numbers to `out` and returns how many.
#[no_mangle]
pub unsafe extern "C" fn orbit_draw(
    w: f64, h: f64, signals: *const f64, count: i32, n: i32, out: *mut f64, room: i32,
) -> i32 {
    let n = n as usize;
    if count != 3 || n == 0 {
        return 0;
    }
    let s = std::slice::from_raw_parts(signals, 3 * n);
    let out = std::slice::from_raw_parts_mut(out, room as usize);
    const EARTH: f64 = 6378.135;
    let at = |k: usize| [s[k], s[n + k], s[2 * n + k]];
    let far = (0..n).map(|k| at(k).iter().map(|v| v * v).sum::<f64>().sqrt()).fold(EARTH, f64::max);
    let scale = 0.45 * w.min(h) / far;
    let screen = |p: [f64; 3]| [w / 2.0 + scale * p[0], h / 2.0 - scale * p[1]];
    let mut len = 0;
    let mut put = |v: &[f64]| {
        if len + v.len() <= out.len() {
            out[len..len + v.len()].copy_from_slice(v);
            len += v.len();
        }
    };
    let c = screen([0.0; 3]);
    put(&[DISC, 0.16, 0.36, 0.62, 1.0, c[0], c[1], EARTH * scale]);
    let mut segment = |a: [f64; 3], b: [f64; 3], colour: [f64; 4], width: f64| {
        let (p, q) = (screen(a), screen(b));
        put(&[LINE, colour[0], colour[1], colour[2], colour[3], width, 2.0, p[0], p[1], q[0], q[1]]);
    };
    // Meridians and parallels, the near side.
    let on = |lat: f64, lon: f64| turn([EARTH * lat.cos() * lon.cos(), EARTH * lat.cos() * lon.sin(), EARTH * lat.sin()]);
    let step = std::f64::consts::PI / 36.0;
    for line in 0..12 {
        for k in 0..72 {
            let (a, b) = (k as f64 * step, (k + 1) as f64 * step);
            let fixed = line as f64 * 6.0 * step;
            let mut sides = vec![(on(a, fixed), on(b, fixed))];
            if (1..6).contains(&line) {
                let lat = fixed - 18.0 * step;
                sides.push((on(lat, a), on(lat, b)));
            }
            for (p, q) in sides {
                if p[2] > 0.0 && q[2] > 0.0 {
                    segment(p, q, [1.0, 1.0, 1.0, 0.25], 1.0);
                }
            }
        }
    }
    for k in 1..n {
        let (a, b) = (turn(at(k - 1)), turn(at(k)));
        let hidden = b[2] < 0.0 && b[0].hypot(b[1]) < EARTH;
        segment(a, b, [1.0, 0.62, 0.2, if hidden { 0.15 } else { 1.0 }], 2.0);
    }
    let last = screen(turn(at(n - 1)));
    put(&[DISC, 1.0, 0.3, 0.25, 1.0, last[0], last[1], 5.0]);
    len as i32
}
