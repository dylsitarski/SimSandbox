//! The same blocks in another process: states in on stdin, out on stdout.
#[path = "../kernel.rs"]
mod kernel;
use std::io::*;
fn main() {
    let n: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let (mut i, mut o) = (stdin().lock(), stdout().lock());
    let len = if n == 0 { 6 } else { n * n };
    let mut y = vec![0.0; len];
    let mut x = vec![0.0f64; len];
    fn by(x: &mut [f64]) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(x.as_mut_ptr() as *mut u8, x.len() * 8) }
    }
    while i.read_exact(by(&mut x)).is_ok() {
        if n == 0 {
            let (u, dt) = (x[4], x[5]);
            kernel::small(&mut x, u, dt)
        } else {
            kernel::grid(&x, &mut y, n);
            std::mem::swap(&mut x, &mut y)
        }
        o.write_all(by(&mut x)).unwrap();
        o.flush().unwrap();
    }
}
