// One block: `step` advances `x` by dt, RK4 (small) or Euler (grid).
#[inline(always)]
fn rhs(x: &[f64; 4], u: f64) -> [f64; 4] {
    // cart-pole
    let (s, c) = (sin(x[2]), cos(x[2]));
    let d = 1.0 + 0.1 * s * s;
    let a = (u + 0.1 * s * (0.5 * x[3] * x[3] - 9.81 * c)) / d;
    [x[1], a, x[3], (9.81 * s - a * c) / 0.5]
}
// The same polynomial everywhere, so only the route differs.
#[inline(always)]
fn sin(x: f64) -> f64 {
    let y = x * x;
    x * (1.0 - y / 6.0 * (1.0 - y / 20.0 * (1.0 - y / 42.0 * (1.0 - y / 72.0))))
}
#[inline(always)]
fn cos(x: f64) -> f64 {
    let y = x * x;
    1.0 - y / 2.0 * (1.0 - y / 12.0 * (1.0 - y / 30.0 * (1.0 - y / 56.0 * (1.0 - y / 90.0))))
}
pub fn small(x: &mut [f64], u: f64, dt: f64) {
    let mut a = [0.0; 4];
    a.copy_from_slice(&x[..4]);
    let add = |a: &[f64; 4], k: &[f64; 4], h: f64| {
        let mut r = [0.0; 4];
        for i in 0..4 {
            r[i] = a[i] + h * k[i]
        }
        r
    };
    let k1 = rhs(&a, u);
    let k2 = rhs(&add(&a, &k1, dt / 2.0), u);
    let k3 = rhs(&add(&a, &k2, dt / 2.0), u);
    let k4 = rhs(&add(&a, &k3, dt), u);
    for i in 0..4 {
        x[i] = a[i] + dt / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }
}
pub fn grid(x: &[f64], y: &mut [f64], n: usize) {
    // diffusion, edges copied
    y.copy_from_slice(x);
    for j in 1..n - 1 {
        let (a, b, c) = (
            &x[(j - 1) * n..j * n],
            &x[j * n..(j + 1) * n],
            &x[(j + 1) * n..(j + 2) * n],
        );
        let o = &mut y[j * n..(j + 1) * n];
        for i in 1..n - 1 {
            o[i] = b[i] + 0.1 * (a[i] + c[i] + b[i - 1] + b[i + 1] - 4.0 * b[i]);
        }
    }
}
