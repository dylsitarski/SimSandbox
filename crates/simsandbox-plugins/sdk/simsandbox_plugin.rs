//! SimSandbox plugins in Rust: contract 1 (ADR 0123). Put this file beside
//! your `lib.rs`:
//!
//! ```ignore
//! mod simsandbox_plugin;
//! use simsandbox_plugin::Call;
//!
//! #[no_mangle]
//! extern "C" fn noise_step(c: &mut Call) {
//!     let kick = c.unit(0, 0) - 0.5;
//!     c.x()[0] += kick * c.p()[0] * c.dt;
//! }
//! ```
//!
//! `simsandbox_plugin.h` says which functions a block needs and what they
//! must not do.
//!
//! ```sh
//! rustc --edition 2021 -O -C strip=symbols --crate-type cdylib \
//!       --target wasm32-unknown-unknown lib.rs -o noise.wasm
//! ```
#![allow(dead_code)]

use core::slice;

/// What a function is given. Later versions add fields at the end only.
#[repr(C)]
pub struct Call {
    size: u32,
    failure: *const u8,
    /// The time, in seconds.
    pub t: f64,
    /// In `step`: how far to go.
    pub dt: f64,
    /// In `step`: the steps taken before this one.
    pub step: u64,
    /// In `step`: the block's random stream.
    pub stream: u64,
    p: *const f64,
    u: *const f64,
    x: *mut f64,
    dx: *mut f64,
    y: *mut f64,
    n_p: u32,
    n_u: u32,
    n_x: u32,
    n_y: u32,
}

// SimSandbox gives each list its length, and no two overlap.
impl Call {
    /// Parameters, in the manifest's order, as every list.
    pub fn p<'a>(&self) -> &'a [f64] {
        unsafe { slice::from_raw_parts(self.p, self.n_p as usize) }
    }
    /// Inputs.
    pub fn u<'a>(&self) -> &'a [f64] {
        unsafe { slice::from_raw_parts(self.u, self.n_u as usize) }
    }
    /// States: written by `init` and `step`, else only read.
    pub fn x(&mut self) -> &mut [f64] {
        unsafe { slice::from_raw_parts_mut(self.x, self.n_x as usize) }
    }
    /// In `rhs`: their rates, to write.
    pub fn dx(&mut self) -> &mut [f64] {
        unsafe { slice::from_raw_parts_mut(self.dx, self.n_x as usize) }
    }
    /// In `outputs`: the outputs, to write.
    pub fn y(&mut self) -> &mut [f64] {
        unsafe { slice::from_raw_parts_mut(self.y, self.n_y as usize) }
    }

    /// The step fails, giving this reason; return after it.
    pub fn fail(&mut self, reason: &'static core::ffi::CStr) {
        self.failure = reason.as_ptr().cast();
    }

    /// 64 random bits: the same for the same block, step, id (which
    /// agent, cell or sample) and purpose (which draw), so that a run,
    /// rewound, draws them again. They are SimSandbox's own.
    pub fn bits(&self, id: u64, purpose: u64) -> u64 {
        let at = mix(mix(self.stream ^ mix(self.step)) ^ mix(id ^ 0x5851_F42D_4C95_7F2D));
        mix(at ^ mix(purpose.wrapping_add(0x2545_F491_4F6C_DD1D)))
    }

    /// Uniform from 0 to 1, 1 excluded.
    pub fn unit(&self, id: u64, purpose: u64) -> f64 {
        (self.bits(id, purpose) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A whole number from 0 to `n`, `n` excluded (0 if `n` is 0).
    pub fn below(&self, id: u64, purpose: u64, n: u32) -> u32 {
        ((u128::from(self.bits(id, purpose)) * u128::from(n)) >> 64) as u32
    }
}

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Room for the call and its lists, in numbers; more if SimSandbox says so.
const ROOM: usize = 1024;
static mut NUMBERS: [f64; ROOM] = [0.0; ROOM];

#[no_mangle]
extern "C" fn simsandbox_memory(bytes: u32) -> *mut f64 {
    match bytes as usize <= 8 * ROOM {
        true => &raw mut NUMBERS as *mut f64,
        false => core::ptr::null_mut(),
    }
}
