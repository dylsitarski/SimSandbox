//! What a plugin's code may take (ADR 0123 point 9): memory, and time per
//! call. Reaching a limit always ends in an error, never in a result, so
//! no limit changes what a model computes.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Seconds one call may take, 0 for no limit.
pub const TIME_VARIABLE: &str = "SIMSANDBOX_PLUGIN_TIME";
/// Megabytes (2^20 bytes) one block's code may have.
pub const MEMORY_VARIABLE: &str = "SIMSANDBOX_PLUGIN_MEMORY";

/// The limits, unless the user says otherwise.
pub const SECONDS: f64 = 10.0;
pub const MEGABYTES: usize = 256;

/// What one drawing of a view may take where it holds up the window.
pub const VIEW_SECONDS: f64 = 0.2;

/// How often running calls are looked at.
pub(crate) const TICK: Duration = Duration::from_millis(100);

/// The time limit in ticks; 0 for none.
fn ticks() -> &'static AtomicU32 {
    static TICKS: OnceLock<AtomicU32> = OnceLock::new();
    TICKS.get_or_init(|| {
        let given = std::env::var(TIME_VARIABLE).ok();
        let given = given.and_then(|v| v.parse().ok());
        GIVEN.store(given.is_some(), Relaxed);
        AtomicU32::new(to_ticks(given.unwrap_or(SECONDS)))
    })
}

/// Whether the user said how long a call may take.
static GIVEN: AtomicBool = AtomicBool::new(false);

fn bytes() -> &'static AtomicUsize {
    static BYTES: OnceLock<AtomicUsize> = OnceLock::new();
    BYTES.get_or_init(|| {
        let given = std::env::var(MEMORY_VARIABLE).ok();
        AtomicUsize::new(given.and_then(|v| v.parse().ok()).unwrap_or(MEGABYTES) << 20)
    })
}

fn to_ticks(seconds: f64) -> u32 {
    if seconds <= 0.0 {
        return 0;
    }
    (seconds / TICK.as_secs_f64())
        .ceil()
        .clamp(1.0, f64::from(u32::MAX)) as u32
}

/// Let each call take up to `seconds`, to a tenth; 0 for as long as it
/// needs ([`stop`] still ends it).
pub fn set_time(seconds: f64) {
    ticks().store(to_ticks(seconds), Relaxed);
    GIVEN.store(true, Relaxed);
}

/// The seconds a call of a program may take that asks for `asked`, unless
/// the user said; 0 for no limit (ADR 0126 point 7).
pub(crate) fn allowed_program(asked: Option<f64>) -> f64 {
    let all = allowed();
    let cap = CAP.with(Cell::get);
    match asked {
        Some(s) if !GIVEN.load(Relaxed) => match cap {
            0 => s,
            c => s.min(f64::from(c) * TICK.as_secs_f64()),
        },
        _ => f64::from(all) * TICK.as_secs_f64(),
    }
}

/// Let each block's code have up to `megabytes` of memory, from the next
/// one built.
pub fn set_memory(megabytes: usize) {
    bytes().store(megabytes << 20, Relaxed);
}

pub(crate) fn memory() -> usize {
    bytes().load(Relaxed)
}

thread_local! {
    static CAP: Cell<u32> = const { Cell::new(0) };
}

/// On this thread, let no call take longer than `seconds` whatever the
/// limit: for the app's window, which waits for it.
pub fn cap_this_thread(seconds: f64) {
    CAP.with(|c| c.set(to_ticks(seconds)));
}

/// The ticks a call started on this thread may take; 0 for no limit.
pub(crate) fn allowed() -> u32 {
    match (ticks().load(Relaxed), CAP.with(Cell::get)) {
        (0, c) => c,
        (t, 0) => t,
        (t, c) => t.min(c),
    }
}

/// The ticks a view may take to draw, 0 for no limit of its own.
static VIEW: AtomicU32 = AtomicU32::new(0);

/// Let no view take longer than `seconds` to draw: for the app, whose
/// window waits for it. Elsewhere it may take as long as any call.
pub fn cap_views(seconds: f64) {
    VIEW.store(to_ticks(seconds), Relaxed);
}

pub(crate) fn allowed_view() -> u32 {
    match (allowed(), VIEW.load(Relaxed)) {
        (0, v) => v,
        (a, 0) => a,
        (a, v) => a.min(v),
    }
}

/// How often [`stop`] was called.
static STOPS: AtomicU64 = AtomicU64::new(0);

/// Stop every call running now, on any thread; each fails, saying so.
pub fn stop() {
    STOPS.fetch_add(1, Relaxed);
}

pub(crate) fn stops() -> u64 {
    STOPS.load(Relaxed)
}

/// When a call was last seen running, in milliseconds since [`start`],
/// and for how many ticks it had.
static SEEN: AtomicU64 = AtomicU64::new(0);
static SEEN_TICKS: AtomicU32 = AtomicU32::new(0);

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

pub(crate) fn seen(ticks: u32) {
    let now = (start().elapsed().as_millis() as u64).max(1);
    SEEN_TICKS.store(ticks, Relaxed);
    SEEN.store(now, Relaxed);
}

/// How long a call running now has taken, in seconds, if one has taken
/// more than a tenth of one: for the app to offer to stop it.
pub fn running() -> Option<f64> {
    let seen = SEEN.load(Relaxed);
    let now = start().elapsed().as_millis() as u64;
    (seen > 0 && now.saturating_sub(seen) < 3 * TICK.as_millis() as u64)
        .then(|| f64::from(SEEN_TICKS.load(Relaxed)) * TICK.as_secs_f64())
}
