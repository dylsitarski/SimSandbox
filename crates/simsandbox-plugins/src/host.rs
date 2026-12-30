//! One plugin module running in Wasmtime (ADR 0123 point 4): numbers in,
//! numbers out, nothing else. It is offered no functions of ours, no
//! clock, files or randomness, and its memory and time are bounded.

use crate::limits;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use wasmtime::*;

type Result<T> = std::result::Result<T, String>;

/// The functions a block may have, `BLOCK_init` and so on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Init,
    Rhs,
    Step,
    Outputs,
}

impl Function {
    const ALL: [Function; 4] = [Self::Init, Self::Rhs, Self::Step, Self::Outputs];

    pub fn name(self) -> &'static str {
        ["init", "rhs", "step", "outputs"][self as usize]
    }
}

/// How many numbers of each kind a block takes and gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sizes {
    pub p: usize,
    pub u: usize,
    pub x: usize,
    pub y: usize,
}

/// `struct simsandbox_call` of contract 1, as `simsandbox_plugin.h`
/// declares it: where each field is, in bytes. New ones go at the end.
mod layout {
    pub const SIZE: usize = 0;
    pub const FAILURE: usize = 4;
    pub const T: usize = 8;
    pub const DT: usize = 16;
    pub const STEP: usize = 24;
    pub const STREAM: usize = 32;
    /// Pointers to `p`, `u`, `x`, `dx`, `y`, then the lengths of `p`, `u`,
    /// `x`, `y`.
    pub const LISTS: usize = 40;
    pub const END: usize = 80;
}

impl Sizes {
    /// Where each list starts after the call, in bytes: p, u, x, dx, y;
    /// then where all of it ends.
    fn places(self) -> [usize; 6] {
        let mut at = layout::END;
        let mut out = [0; 6];
        for (o, n) in out.iter_mut().zip([self.p, self.u, self.x, self.x, self.y]) {
            *o = at;
            at += 8 * n;
        }
        out[5] = at;
        out
    }
}

/// What is handed over in a call. Lists not given are zeros; `dx` and `y`
/// are read back, and `x` where it is [`State::Changed`].
pub struct Call<'a> {
    pub t: f64,
    pub dt: f64,
    pub step: u64,
    pub stream: u64,
    pub p: &'a [f64],
    pub u: &'a [f64],
    pub x: State<'a>,
    pub dx: &'a mut [f64],
    pub y: &'a mut [f64],
}

pub enum State<'a> {
    Read(&'a [f64]),
    Changed(&'a mut [f64]),
}

/// What a store keeps while its module runs.
struct Watch {
    limits: StoreLimits,
    /// Ticks this call has run and may run (0: no limit), and the
    /// stops asked for when it began.
    ticks: u32,
    allowed: u32,
    stops: u64,
}

/// One engine for every module; its clock is what stops a call.
fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut c = Config::new();
        // Exact on every machine: no instruction whose result may differ.
        // NaNs are made one as they leave (`Instance::call`).
        c.wasm_relaxed_simd(false).epoch_interruption(true);
        let engine = Engine::new(&c).expect("the engine's settings are valid");
        let clock = engine.weak();
        std::thread::Builder::new()
            .name("plugin clock".into())
            .spawn(move || loop {
                std::thread::sleep(limits::TICK);
                match clock.upgrade() {
                    Some(e) => e.increment_epoch(),
                    None => return,
                }
            })
            .expect("a thread starts");
        engine
    })
}

/// A module, compiled once however many blocks use it.
pub fn compile(bytes: &[u8]) -> Result<Module> {
    /// So many are kept: an author tries one version after another.
    const KEPT: usize = 32;
    static CACHE: OnceLock<Mutex<HashMap<Vec<u8>, Module>>> = OnceLock::new();
    let mut kept = lock(CACHE.get_or_init(Default::default));
    if let Some(m) = kept.get(bytes) {
        return Ok(m.clone());
    }
    let m = Module::new(engine(), bytes)
        .map_err(|e| format!("not a WebAssembly module: {}", e.root_cause()))?;
    if let Some(i) = m.imports().next() {
        return Err(format!(
            "the module asks for '{}' from '{}'; a plugin is given nothing",
            i.name(),
            i.module()
        ));
    }
    if kept.len() >= KEPT {
        kept.clear();
    }
    kept.insert(bytes.to_vec(), m.clone());
    Ok(m)
}

/// A lock whose holder panicked is as good as any here: what it guards is
/// written whole before each use.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Running {
    store: Store<Watch>,
    memory: Memory,
    functions: [Option<TypedFunc<u32, ()>>; 4],
    /// Where the plugin takes the call and its numbers.
    room: usize,
}

/// A block's own copy of a module, with a memory of its own.
pub struct Instance {
    module: Module,
    block: String,
    sizes: Sizes,
    /// `None` after a call that did not end: what it left behind is not
    /// used again.
    running: Mutex<Option<Running>>,
}

fn text(e: &Error) -> String {
    e.root_cause().to_string()
}

impl Running {
    fn new(module: &Module, block: &str, sizes: Sizes) -> Result<Self> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(limits::memory())
            .build();
        let watch = Watch {
            limits,
            ticks: 0,
            allowed: 0,
            stops: 0,
        };
        let mut store = Store::new(engine(), watch);
        store.limiter(|w| &mut w.limits);
        store.epoch_deadline_callback(|mut s| {
            let w = s.data_mut();
            w.ticks += 1;
            limits::seen(w.ticks);
            if w.stops != limits::stops() {
                return Err(Error::msg("stopped"));
            }
            if w.allowed > 0 && w.ticks > w.allowed {
                return Err(Error::msg(format!(
                    "stopped: one call took more than {} s ({} sets how long it may take)",
                    f64::from(w.allowed) * limits::TICK.as_secs_f64(),
                    limits::TIME_VARIABLE
                )));
            }
            Ok(UpdateDeadline::Continue(1))
        });
        begin(&mut store);
        let i = wasmtime::Instance::new(&mut store, module, &[]).map_err(|e| text(&e))?;
        let memory = i
            .get_memory(&mut store, "memory")
            .ok_or("the module exports no memory")?;
        let room: TypedFunc<u32, u32> = i.get_typed_func(&mut store, "simsandbox_memory").map_err(
            |_| {
                "the module has no function 'simsandbox_memory', which simsandbox_plugin.h gives"
                    .to_string()
            },
        )?;
        let need = sizes.places()[5];
        let need32 = u32::try_from(need).map_err(|_| "too many numbers for a module")?;
        let at = room.call(&mut store, need32).map_err(|e| text(&e))? as usize;
        if at == 0 {
            return Err(format!(
                "the module has less room than its {need} bytes of numbers: define \
                 SIMSANDBOX_ROOM as {} or more before including simsandbox_plugin.h",
                need.div_ceil(8)
            ));
        }
        let inside = at.is_multiple_of(8)
            && (at.checked_add(need)).is_some_and(|end| end <= memory.data_size(&store));
        if !inside {
            return Err("the room the module gives is not in its memory".into());
        }
        let mut functions = [const { None }; 4];
        for f in Function::ALL {
            let name = format!("{block}_{}", f.name());
            if i.get_func(&mut store, &name).is_some() {
                functions[f as usize] =
                    Some(i.get_typed_func(&mut store, &name).map_err(|_| {
                        format!("the module's function '{name}' does not take one call")
                    })?);
            }
        }
        Ok(Self {
            store,
            memory,
            functions,
            room: at,
        })
    }
}

/// Start the clock of a call.
fn begin(store: &mut Store<Watch>) {
    let w = store.data_mut();
    w.ticks = 0;
    w.allowed = limits::allowed();
    w.stops = limits::stops();
    store.set_epoch_deadline(1);
}

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

fn put_list(data: &mut [u8], at: usize, list: &[f64]) {
    let place = &mut data[at..at + 8 * list.len()];
    for (b, v) in place.as_chunks_mut::<8>().0.iter_mut().zip(list) {
        *b = v.to_le_bytes();
    }
}

fn take_list(data: &[u8], at: usize, list: &mut [f64]) {
    let place = &data[at..at + 8 * list.len()];
    for (b, v) in place.as_chunks::<8>().0.iter().zip(list) {
        *v = f64::from_le_bytes(*b);
        // The bits of a NaN may differ between machines.
        if v.is_nan() {
            *v = f64::NAN;
        }
    }
}

impl Instance {
    /// A copy of `module` for its block `block`.
    pub fn new(module: &Module, block: &str, sizes: Sizes) -> Result<Self> {
        let running = Running::new(module, block, sizes)?;
        Ok(Self {
            module: module.clone(),
            block: block.into(),
            sizes,
            running: Mutex::new(Some(running)),
        })
    }

    pub fn has(&self, f: Function) -> bool {
        lock(&self.running)
            .as_ref()
            .is_some_and(|r| r.functions[f as usize].is_some())
    }

    /// Forget everything: as just made.
    pub fn renew(&self) -> Result<()> {
        *lock(&self.running) = Some(Running::new(&self.module, &self.block, self.sizes)?);
        Ok(())
    }

    /// Whether a call did not end, so its memory is gone.
    pub fn lost(&self) -> bool {
        lock(&self.running).is_none()
    }

    /// Everything the module remembers: its memory.
    pub fn save(&self) -> Result<Vec<u8>> {
        match &*lock(&self.running) {
            Some(r) => Ok(r.memory.data(&r.store).to_vec()),
            None => Err("its memory was lost as its last call did not end".into()),
        }
    }

    /// Put back what [`Instance::save`] gave.
    pub fn restore(&self, memory: &[u8]) -> Result<()> {
        let mut running = lock(&self.running);
        // A memory never shrinks: a larger one is made afresh, so that the
        // module finds the size it had.
        let same = running
            .as_ref()
            .is_some_and(|r| r.memory.data_size(&r.store) <= memory.len());
        if !same {
            *running = Some(Running::new(&self.module, &self.block, self.sizes)?);
        }
        let r = running.as_mut().expect("made above");
        let page = r.memory.page_size(&r.store);
        let more = (memory.len().saturating_sub(r.memory.data_size(&r.store)) as u64) / page;
        if more > 0 {
            r.memory.grow(&mut r.store, more).map_err(|e| text(&e))?;
        }
        r.memory.data_mut(&mut r.store)[..memory.len()].copy_from_slice(memory);
        Ok(())
    }

    /// Call `BLOCK_function`; an error is why it failed, in its own words
    /// if it said.
    pub fn call(&self, function: Function, c: &mut Call) -> Result<()> {
        let mut running = lock(&self.running);
        if running.is_none() {
            *running = Some(Running::new(&self.module, &self.block, self.sizes)?);
        }
        let r = running.as_mut().expect("made above");
        let f = r.functions[function as usize].clone().ok_or_else(|| {
            format!(
                "the module has no function '{}_{}'",
                self.block,
                function.name()
            )
        })?;
        let places = self.sizes.places();
        let base = r.room;
        let n = self.sizes;
        {
            let room = &mut r.memory.data_mut(&mut r.store)[base..base + places[5]];
            // Nothing of the last call is left to read.
            room.fill(0);
            put(room, layout::SIZE, &(layout::END as u32).to_le_bytes());
            put(room, layout::T, &c.t.to_le_bytes());
            put(room, layout::DT, &c.dt.to_le_bytes());
            put(room, layout::STEP, &c.step.to_le_bytes());
            put(room, layout::STREAM, &c.stream.to_le_bytes());
            let pointers = places[..5].iter().map(|p| (base + p) as u32);
            let lengths = [n.p, n.u, n.x, n.y].into_iter().map(|n| n as u32);
            for (k, v) in pointers.chain(lengths).enumerate() {
                put(room, layout::LISTS + 4 * k, &v.to_le_bytes());
            }
            let x: &[f64] = match &c.x {
                State::Read(x) => x,
                State::Changed(x) => x,
            };
            for (list, at) in [(c.p, places[0]), (c.u, places[1]), (x, places[2])] {
                put_list(room, at, list);
            }
        }
        begin(&mut r.store);
        if let Err(e) = f.call(&mut r.store, base as u32) {
            let why = format!("{}_{}: {}", self.block, function.name(), text(&e));
            *running = None;
            return Err(why);
        }
        let data = r.memory.data(&r.store);
        let room = &data[base..base + places[5]];
        let failure = room[layout::FAILURE..]
            .first_chunk::<4>()
            .map_or(0, |b| u32::from_le_bytes(*b) as usize);
        if failure != 0 {
            let said = data.get(failure..).unwrap_or_default();
            let end = said.iter().take(1000).position(|b| *b == 0);
            let said = &said[..end.unwrap_or(said.len().min(1000))];
            return Err(String::from_utf8_lossy(said).into_owned());
        }
        if let State::Changed(x) = &mut c.x {
            take_list(room, places[2], x);
        }
        take_list(room, places[3], c.dx);
        take_list(room, places[4], c.y);
        Ok(())
    }
}
