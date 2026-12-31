//! A block and a view. README.md says how to build and test them.

mod simsandbox_plugin;
use simsandbox_plugin::{At, Call};

// The block "cooling" of plugin.json. Each list is in the order written
// there: c.p() parameters, c.u() inputs, c.x() states, c.y() outputs.

/// The states at the start.
#[no_mangle]
extern "C" fn cooling_init(c: &mut Call) {
    let t0 = c.p()[1];
    c.x()[0] = t0;
}

/// How fast each state changes, per second.
#[no_mangle]
extern "C" fn cooling_rhs(c: &mut Call) {
    let (k, room, t) = (c.p()[0], c.u()[0], c.x()[0]);
    if k < 0.0 {
        return c.fail(c"k is negative: the body would run away from the room");
    }
    c.dx()[0] = k * (room - t);
}

/// The outputs, from the states.
#[no_mangle]
extern "C" fn cooling_outputs(c: &mut Call) {
    let t = c.x()[0];
    c.y()[0] = t;
}

/// The view "thermometer": c.view() has the area, in points from its top
/// left corner, and the signals; c.p() its style.
#[no_mangle]
extern "C" fn thermometer_draw(c: &mut Call) {
    let (low, high) = (c.p()[0], c.p()[1]);
    let v = c.view();
    // Slot 0, its first signal, the last sample.
    let now = v.signal(0, 0)[v.n() - 1];
    let full = ((now - low) / (high - low)).max(0.0).min(1.0);
    let (x, top, bottom) = (v.width / 2.0, 0.1 * v.height, 0.8 * v.height);
    let level = bottom - full * (bottom - top);
    let tube = |from: f64| {
        [
            [x - 10.0, from],
            [x + 10.0, from],
            [x + 10.0, bottom],
            [x - 10.0, bottom],
        ]
    };
    let (glass, red) = ([0.5, 0.5, 0.5, 0.3], [0.9, 0.3, 0.25, 1.0]);
    v.fill(glass, &tube(top));
    v.fill(red, &tube(level));
    v.disc(red, x, bottom + 12.0, 20.0);
    let text = format!("{:.1} °C", now - 273.15);
    v.text(v.text, x + 24.0, level, 16.0, At::Start, &text);
}
