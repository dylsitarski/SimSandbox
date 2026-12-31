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
//! must not do. A view is one function, which draws a picture of recorded
//! signals:
//!
//! ```ignore
//! #[no_mangle]
//! extern "C" fn ball_draw(c: &mut Call) {
//!     let v = c.view();
//!     let x = v.signal(0, 0)[v.n() - 1];
//!     v.disc([0.9, 0.3, 0.2, 1.0], v.width / 2.0 + 100.0 * x, v.height / 2.0, 8.0);
//! }
//! ```
//!
//! ```sh
//! rustc --edition 2021 -O -C strip=symbols --crate-type cdylib \
//!       --target wasm32-unknown-unknown lib.rs -o noise.wasm
//! ```
//!
//! `simsandbox plugin new FOLDER rust` makes a plugin to start from.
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
    view: *mut View,
}

/// A colour as screens take it: red, green, blue and opacity, 0 to 1.
pub type Colour = [f64; 4];

/// What a view's draw function is given. Lengths are in points, x to the
/// right and y down from the area's top left corner.
#[repr(C)]
pub struct View {
    size: u32,
    dark: u32,
    pub width: f64,
    pub height: f64,
    /// Where the axes of space lie on screen as the view is turned
    /// (`"camera": true`): a point `p` is `p.right` to the right, `p.up`
    /// up and `p.toward` nearer.
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub toward: [f64; 3],
    /// 1 unless zoomed: multiply lengths by it.
    pub zoom: f64,
    /// Readable on the background.
    pub text: Colour,
    n: u32,
    n_slots: u32,
    counts: *const u32,
    t: *const f64,
    signals: *const f64,
    picture: *mut f64,
    room: u32,
    drawn: u32,
}

/// Where a text lies at its x: it starts there, is centred, or ends there.
#[derive(Clone, Copy)]
pub enum At {
    Start,
    Centre,
    End,
}

// SimSandbox gives each list its length, and no two overlap.
impl Call {
    /// In `draw`: what a view is given.
    pub fn view<'a>(&mut self) -> &'a mut View {
        unsafe { &mut *self.view }
    }
    /// Parameters, in the manifest's order, as every list; a view's style.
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

    /// The step, or the picture, fails, giving this reason; return after
    /// it.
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

impl View {
    pub fn dark(&self) -> bool {
        self.dark != 0
    }
    /// Samples of each signal, 1 or more.
    pub fn n(&self) -> usize {
        self.n as usize
    }
    /// The samples' times.
    pub fn t<'a>(&self) -> &'a [f64] {
        unsafe { slice::from_raw_parts(self.t, self.n()) }
    }
    /// How many signals a slot has, slots in the manifest's order.
    pub fn count(&self, slot: usize) -> usize {
        let counts = unsafe { slice::from_raw_parts(self.counts, self.n_slots as usize) };
        counts.get(slot).map_or(0, |n| *n as usize)
    }
    /// The samples, oldest first, of the `k`-th signal in a slot (both
    /// from 0); empty if there is none. A value may be NaN.
    pub fn signal<'a>(&self, slot: usize, k: usize) -> &'a [f64] {
        if k >= self.count(slot) {
            return &[];
        }
        let before: usize = (0..slot).map(|s| self.count(s)).sum();
        unsafe { slice::from_raw_parts(self.signals.add((before + k) * self.n()), self.n()) }
    }

    /// One shape: its kind, its colour and the rest. A picture that is
    /// full takes no more, which the view then says.
    fn shape(&mut self, kind: f64, colour: Colour, rest: &[&[f64]]) {
        let (at, room) = (self.drawn as usize, self.room as usize);
        let need = 5 + rest.iter().map(|r| r.len()).sum::<usize>();
        if at > room || room - at < need {
            self.drawn = self.room + 1;
            return;
        }
        let picture = unsafe { slice::from_raw_parts_mut(self.picture, room) };
        let mut to = at;
        for part in [&[kind][..], &colour].iter().chain(rest) {
            picture[to..to + part.len()].copy_from_slice(part);
            to += part.len();
        }
        self.drawn = to as u32;
    }

    /// A line through `points`. What is drawn later lies over it. A point
    /// that is not finite leaves a gap.
    pub fn line(&mut self, colour: Colour, width: f64, points: &[[f64; 2]]) {
        let n = points.len() as f64;
        self.shape(1.0, colour, &[&[width, n], points.as_flattened()]);
    }
    /// A filled shape with these corners. It must be convex: cut others
    /// into triangles.
    pub fn fill(&mut self, colour: Colour, corners: &[[f64; 2]]) {
        let n = corners.len() as f64;
        self.shape(2.0, colour, &[&[n], corners.as_flattened()]);
    }
    pub fn disc(&mut self, colour: Colour, x: f64, y: f64, radius: f64) {
        self.shape(3.0, colour, &[&[x, y, radius]]);
    }
    /// Text, `height` points high (13 is usual), centred on its y.
    pub fn text(&mut self, colour: Colour, x: f64, y: f64, height: f64, at: At, text: &str) {
        let bytes: Vec<f64> = text.bytes().map(f64::from).collect();
        let n = bytes.len() as f64;
        self.shape(4.0, colour, &[&[x, y, height, at as u8 as f64, n], &bytes]);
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
