//! A particle that wanders: one in Rust, with a method of its own and
//! random numbers that are the same each time the run is made.

#[path = "../../../crates/simsandbox-plugins/sdk/simsandbox_plugin.rs"]
mod simsandbox_plugin;
use simsandbox_plugin::Call;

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
