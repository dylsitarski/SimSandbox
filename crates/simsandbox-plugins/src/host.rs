//! One plugin module running in Wasmtime (ADR 0123 point 4): numbers in,
//! numbers out, nothing else. It is offered no functions of ours, no
//! clock, files or randomness (what it prints is dropped), and its memory
//! and time are bounded.

use crate::limits;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use wasmtime::*;

type Result<T> = std::result::Result<T, String>;

/// The functions a block may have, `BLOCK_init` and so on, and a view's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Init,
    Rhs,
    Step,
    Outputs,
    Draw,
}

impl Function {
    pub(crate) const ALL: [Function; 5] =
        [Self::Init, Self::Rhs, Self::Step, Self::Outputs, Self::Draw];

    pub fn name(self) -> &'static str {
        ["init", "rhs", "step", "outputs", "draw"][self as usize]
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
    /// Pointer to a view's part, 0 for a block.
    pub const VIEW: usize = 76;
    pub const END: usize = 80;

    /// `struct simsandbox_view`: size and dark; width, height, the axes,
    /// zoom and the text's colour; then lengths and pointers.
    pub const VIEW_NUMBERS: usize = 8;
    pub const VIEW_LISTS: usize = 136;
    pub const VIEW_DRAWN: usize = 164;
    pub const VIEW_END: usize = 168;
}

/// The most numbers a picture may be.
pub const PICTURE: usize = 1 << 17;

/// What a view is given to draw.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawing {
    /// Its width and height, where the axes of space lie on screen
    /// (right, up, toward), the zoom and the text's colour.
    pub numbers: [f64; 16],
    pub dark: bool,
    pub style: Vec<f64>,
    /// Signals in each slot.
    pub counts: Vec<u32>,
    pub t: Vec<f64>,
    /// One signal after another, each as long as `t`.
    pub signals: Vec<f64>,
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

impl State<'_> {
    pub(crate) fn read(&self) -> &[f64] {
        match self {
            State::Read(x) => x,
            State::Changed(x) => x,
        }
    }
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
    let asked = m
        .imports()
        .find(|i| i.module() != WASI || !QUIET.contains(&i.name()));
    if let Some(i) = asked {
        return Err(format!(
            "the module asks for '{}' from '{}'; a plugin is given no files, clock, network \
             or randomness: leave out the code that uses them",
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

/// The C library's name for the system it runs on.
const WASI: &str = "wasi_snapshot_preview1";

/// What a C library asks of a system to print and to end the program: code
/// that exists does both, and the C++ library does as it fails. These are
/// answered here, the same each time, and reach nothing: what is printed is
/// dropped, and ending the program fails the call.
const QUIET: [&str; 5] = [
    "fd_write",
    "fd_close",
    "fd_seek",
    "fd_fdstat_get",
    "proc_exit",
];

/// The answers to what `module` asks for, all of it in [`QUIET`].
fn quiet(store: &mut Store<Watch>, module: &Module) -> Vec<Extern> {
    const BAD_FILE: i32 = 8;
    const NOT_SEEKABLE: i32 = 29;
    module
        .imports()
        .map(|i| {
            let f = match i.name() {
                "fd_write" => Func::wrap(&mut *store, dropped),
                "fd_close" => Func::wrap(&mut *store, |_: i32| 0i32),
                "fd_seek" => Func::wrap(&mut *store, |_: i32, _: i64, _: i32, _: i32| NOT_SEEKABLE),
                "fd_fdstat_get" => Func::wrap(&mut *store, |_: i32, _: i32| BAD_FILE),
                _ => Func::wrap(&mut *store, |code: i32| -> wasmtime::Result<()> {
                    Err(Error::msg(format!(
                        "it ended the program: exit({code}), or an error its library does not \
                         return from"
                    )))
                }),
            };
            f.into()
        })
        .collect()
}

/// Says that all `n` pieces listed at `parts` were written.
fn dropped(mut c: Caller<'_, Watch>, _: i32, parts: u32, n: u32, written: u32) -> i32 {
    const BAD_ADDRESS: i32 = 21;
    let Some(Extern::Memory(memory)) = c.get_export("memory") else {
        return BAD_ADDRESS;
    };
    let mut sum = 0u32;
    for k in 0..n as usize {
        let mut size = [0; 4];
        let at = parts as usize + 8 * k + 4;
        if memory.read(&c, at, &mut size).is_err() {
            return BAD_ADDRESS;
        }
        sum = sum.wrapping_add(u32::from_le_bytes(size));
    }
    match memory.write(&mut c, written as usize, &sum.to_le_bytes()) {
        Ok(()) => 0,
        Err(_) => BAD_ADDRESS,
    }
}

/// A lock whose holder panicked is as good as any here: what it guards is
/// written whole before each use.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Running {
    store: Store<Watch>,
    memory: Memory,
    functions: [Option<TypedFunc<u32, ()>>; Function::ALL.len()],
    /// Where the plugin takes the call and its numbers, and their bytes:
    /// room of its own for a block, added to its memory for a view.
    room: usize,
    bytes: usize,
}

/// A block's or a view's own copy of a module, with a memory of its own.
pub struct Instance {
    module: Module,
    /// The block's or the view's name.
    block: String,
    /// `None` for a view, whose lists change with the recording.
    sizes: Option<Sizes>,
    /// `None` after a call that did not end: what it left behind is not
    /// used again.
    running: Mutex<Option<Running>>,
}

fn text(e: &Error) -> String {
    e.root_cause().to_string()
}

impl Running {
    fn new(module: &Module, block: &str, sizes: Option<Sizes>) -> Result<Self> {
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
        begin(&mut store, limits::allowed());
        let given = quiet(&mut store, module);
        let i = wasmtime::Instance::new(&mut store, module, &given).map_err(|e| text(&e))?;
        // Sets up what a program does before it starts: C++'s global
        // objects.
        if let Ok(f) = i.get_typed_func::<(), ()>(&mut store, "_initialize") {
            f.call(&mut store, ()).map_err(|e| text(&e))?;
        }
        let memory = i
            .get_memory(&mut store, "memory")
            .ok_or("the module exports no memory")?;
        let (mut room, mut bytes) = (0, 0);
        if let Some(sizes) = sizes {
            bytes = sizes.places()[5];
            room = Self::own_room(&mut store, &i, &memory, bytes)?;
        }
        let mut functions = [const { None }; Function::ALL.len()];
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
            room,
            bytes,
        })
    }

    /// The `need` bytes the module sets aside for a block's call.
    fn own_room(
        store: &mut Store<Watch>,
        i: &wasmtime::Instance,
        memory: &Memory,
        need: usize,
    ) -> Result<usize> {
        let room: TypedFunc<u32, u32> = i
            .get_typed_func(&mut *store, "simsandbox_memory")
            .map_err(|_| {
                "the module has no function 'simsandbox_memory', which simsandbox_plugin.h gives"
                    .to_string()
            })?;
        let need32 = u32::try_from(need).map_err(|_| "too many numbers for a module")?;
        let at = room.call(&mut *store, need32).map_err(|e| text(&e))? as usize;
        if at == 0 {
            return Err(format!(
                "the module has less room than its {need} bytes of numbers: define \
                 SIMSANDBOX_ROOM as {} or more before including simsandbox_plugin.h",
                need.div_ceil(8)
            ));
        }
        let inside = at.is_multiple_of(8)
            && (at.checked_add(need)).is_some_and(|end| end <= memory.data_size(&*store));
        if !inside {
            return Err("the room the module gives is not in its memory".into());
        }
        Ok(at)
    }

    /// Have `need` bytes for a view's call: pages added at the end of the
    /// module's memory, which nothing of its own uses.
    fn added_room(&mut self, need: usize) -> Result<()> {
        if need <= self.bytes {
            return Ok(());
        }
        // Some more, since a recording grows a little each frame.
        let page = self.memory.page_size(&self.store) as usize;
        let pages = (need + need / 2).div_ceil(page);
        let from = self.memory.grow(&mut self.store, pages as u64);
        let from = from.map_err(|_| "the module's memory has no room for the picture")?;
        self.room = from as usize * page;
        self.bytes = pages * page;
        Ok(())
    }
}

/// Start the clock of a call that may take `allowed` ticks.
fn begin(store: &mut Store<Watch>, allowed: u32) {
    let w = store.data_mut();
    w.ticks = 0;
    w.allowed = allowed;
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
        Self::made(module, block, Some(sizes))
    }

    /// A copy of `module` for its view `view`.
    pub fn view(module: &Module, view: &str) -> Result<Self> {
        let i = Self::made(module, view, None)?;
        match i.has(Function::Draw) {
            true => Ok(i),
            false => Err(format!("the module has no function '{view}_draw'")),
        }
    }

    fn made(module: &Module, block: &str, sizes: Option<Sizes>) -> Result<Self> {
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
        if memory.is_empty() {
            *running = None;
            return Err("its memory was not saved".into());
        }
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
        let n = self.sizes.ok_or("a view has no such function")?;
        let places = n.places();
        self.run(function, limits::allowed(), places[5], |room, base| {
            put(room, layout::T, &c.t.to_le_bytes());
            put(room, layout::DT, &c.dt.to_le_bytes());
            put(room, layout::STEP, &c.step.to_le_bytes());
            put(room, layout::STREAM, &c.stream.to_le_bytes());
            let pointers = places[..5].iter().map(|p| (base + p) as u32);
            let lengths = [n.p, n.u, n.x, n.y].into_iter().map(|n| n as u32);
            put_words(room, layout::LISTS, pointers.chain(lengths));
            let x: &[f64] = match &c.x {
                State::Read(x) => x,
                State::Changed(x) => x,
            };
            for (list, at) in [(c.p, places[0]), (c.u, places[1]), (x, places[2])] {
                put_list(room, at, list);
            }
            // Not known before the run starts: a 0 would look like one.
            if function == Function::Init {
                put_list(room, places[1], &vec![f64::NAN; n.u]);
            }
        })?;
        self.read(|room| {
            if let State::Changed(x) = &mut c.x {
                take_list(room, places[2], x);
            }
            take_list(room, places[3], c.dx);
            take_list(room, places[4], c.y);
        });
        Ok(())
    }

    /// Have the view draw: its picture's numbers, as `simsandbox_plugin.h`
    /// writes them.
    pub fn draw(&self, d: &Drawing) -> Result<Vec<f64>> {
        // The call, the view's part, its lists, then the picture.
        let view = layout::END;
        let mut at = view + layout::VIEW_END;
        let mut list = |bytes: usize| {
            let from = at;
            at += bytes.next_multiple_of(8);
            from
        };
        let counts = list(4 * d.counts.len());
        let [p, t, signals, picture] =
            [d.style.len(), d.t.len(), d.signals.len(), PICTURE].map(|n| list(8 * n));
        self.run(Function::Draw, limits::allowed_view(), at, |room, base| {
            let to = |at: usize| (base + at) as u32;
            put(room, layout::T, &d.t.last().unwrap_or(&0.0).to_le_bytes());
            put_words(room, layout::LISTS, [to(p)]);
            put_words(room, layout::LISTS + 20, [d.style.len() as u32]);
            put_words(room, layout::VIEW, [to(view)]);
            let v = &mut room[view..];
            put_words(v, 0, [layout::VIEW_END as u32, d.dark.into()]);
            put_list(v, layout::VIEW_NUMBERS, &d.numbers);
            let lists = [
                d.t.len() as u32,
                d.counts.len() as u32,
                to(counts),
                to(t),
                to(signals),
                to(picture),
                PICTURE as u32,
                0,
            ];
            put_words(v, layout::VIEW_LISTS, lists);
            put_words(room, counts, d.counts.iter().copied());
            for (l, at) in [(&d.style, p), (&d.t, t), (&d.signals, signals)] {
                put_list(room, at, l);
            }
        })?;
        let mut out = Vec::new();
        self.read(|room| {
            let drawn = word(room, view + layout::VIEW_DRAWN);
            out.resize(drawn.min(PICTURE + 1), 0.0);
            if drawn <= PICTURE {
                take_list(room, picture, &mut out);
            }
        });
        match out.len() > PICTURE {
            true => Err(format!("its picture is more than {PICTURE} numbers")),
            false => Ok(out),
        }
    }

    /// Call a function with `need` bytes `fill` writes, given where they
    /// are in the module's memory.
    fn run(
        &self,
        function: Function,
        allowed: u32,
        need: usize,
        fill: impl FnOnce(&mut [u8], usize),
    ) -> Result<()> {
        let mut running = lock(&self.running);
        if running.is_none() {
            *running = Some(Running::new(&self.module, &self.block, self.sizes)?);
        }
        let r = running.as_mut().expect("made above");
        let name = || format!("{}_{}", self.block, function.name());
        let f = r.functions[function as usize]
            .clone()
            .ok_or_else(|| format!("the module has no function '{}'", name()))?;
        r.added_room(need)?;
        let base = r.room;
        let room = &mut r.memory.data_mut(&mut r.store)[base..base + need];
        // Nothing of the last call is left to read.
        room.fill(0);
        put_words(room, layout::SIZE, [layout::END as u32]);
        fill(room, base);
        begin(&mut r.store, allowed);
        if let Err(e) = f.call(&mut r.store, base as u32) {
            let why = format!("{}: {}", name(), text(&e));
            *running = None;
            return Err(why);
        }
        let data = r.memory.data(&r.store);
        let failure = word(data, base + layout::FAILURE);
        if failure != 0 {
            let said = data.get(failure..).unwrap_or_default();
            let end = said.iter().take(1000).position(|b| *b == 0);
            let said = &said[..end.unwrap_or(said.len().min(1000))];
            return Err(String::from_utf8_lossy(said).into_owned());
        }
        Ok(())
    }

    /// Read what the last call wrote.
    fn read(&self, f: impl FnOnce(&[u8])) {
        if let Some(r) = &*lock(&self.running) {
            f(&r.memory.data(&r.store)[r.room..r.room + r.bytes]);
        }
    }
}

fn put_words(data: &mut [u8], at: usize, words: impl IntoIterator<Item = u32>) {
    for (k, w) in words.into_iter().enumerate() {
        put(data, at + 4 * k, &w.to_le_bytes());
    }
}

fn word(data: &[u8], at: usize) -> usize {
    data[at..]
        .first_chunk::<4>()
        .map_or(0, |b| u32::from_le_bytes(*b) as usize)
}
