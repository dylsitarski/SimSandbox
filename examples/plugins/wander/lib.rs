//! A particle that wanders: one in Rust, with a method of its own and
//! random numbers that are the same each time the run is made.

#[path = "../../../crates/simsandbox-plugins/sdk/simsandbox_plugin.rs"]
mod simsandbox_plugin;
use simsandbox_plugin::{At, Call};

#[no_mangle]
extern "C" fn wander_init(c: &mut Call) {
    c.x().fill(0.0);
}

/// Euler-Maruyama: each step adds a normal draw of variance 2 D dt.
#[no_mangle]
extern "C" fn wander_step(c: &mut Call) {
    let d = c.p()[0];
    if d < 0.0 {
        return c.fail(c"the diffusion coefficient D is negative");
    }
    let spread = (2.0 * d * c.dt).sqrt();
    for axis in 0..2 {
        // Twelve uniforms, less their mean, are close to one normal draw,
        // and need no logarithm or cosine.
        let mut sum = -6.0;
        for k in 0..12 {
            sum += c.unit(axis, k);
        }
        c.x()[axis as usize] += spread * sum;
    }
}

#[no_mangle]
extern "C" fn wander_outputs(c: &mut Call) {
    let (x, y) = (c.x()[0], c.x()[1]);
    c.y()[0] = x;
    c.y()[1] = y;
}

/// The path so far, and how far it has led.
#[no_mangle]
extern "C" fn walk_draw(c: &mut Call) {
    let fade = c.p()[0];
    let v = c.view();
    let (x, y) = (v.signal(0, 0), v.signal(1, 0));
    let far = x.iter().chain(y).fold(1e-9, |m: f64, a| m.max(a.abs()));
    let scale = 0.45 * v.width.min(v.height) / far;
    let (across, down) = (v.width / 2.0, v.height / 2.0);
    let path: Vec<[f64; 2]> = x
        .iter()
        .zip(y)
        .map(|(x, y)| [across + scale * x, down - scale * y])
        .collect();
    // Older steps are fainter, in ten pieces.
    let piece = path.len().div_ceil(10);
    for from in (0..path.len()).step_by(piece) {
        let to = (from + piece + 1).min(path.len());
        let age = 1.0 - to as f64 / path.len() as f64;
        v.line([0.3, 0.6, 0.9, 1.0 - fade * age], 1.5, &path[from..to]);
    }
    let start = [across, down];
    let last = path[path.len() - 1];
    v.line(v.text, 1.0, &[start, last]);
    v.disc(v.text, start[0], start[1], 3.0);
    v.disc([0.9, 0.35, 0.25, 1.0], last[0], last[1], 5.0);
    let away = x[x.len() - 1].hypot(y[y.len() - 1]);
    let text = format!("{away:.2} m from its start");
    v.text(v.text, 10.0, 16.0, 13.0, At::Start, &text);
}
