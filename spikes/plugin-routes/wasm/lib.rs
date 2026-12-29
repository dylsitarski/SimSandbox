#[path = "../src/kernel.rs"]
mod kernel;
#[no_mangle]
pub extern "C" fn room(n: usize) -> *mut f64 {
    let mut v = vec![0.0f64; n];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}
#[no_mangle]
pub unsafe extern "C" fn small(x: *mut f64, u: f64, dt: f64) {
    kernel::small(std::slice::from_raw_parts_mut(x, 4), u, dt)
}
#[no_mangle]
pub unsafe extern "C" fn grid(x: *const f64, y: *mut f64, n: usize) {
    kernel::grid(
        std::slice::from_raw_parts(x, n * n),
        std::slice::from_raw_parts_mut(y, n * n),
        n,
    )
}
