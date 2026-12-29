//! One plugin module running in Wasmtime: numbers in, numbers out, nothing
//! else. It is offered no functions of ours, no clock, files or randomness,
//! a bounded memory, and a bounded time per call.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use wasmtime::*;

/// The most memory a plugin may have.
const MEMORY: usize = 64 << 20;
/// How long one call may take before it is stopped, in ticks.
const TICKS: u64 = 20;
const TICK: Duration = Duration::from_millis(100);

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
        std::thread::spawn(move || loop {
            std::thread::sleep(TICK);
            match clock.upgrade() {
                Some(e) => e.increment_epoch(),
                None => return,
            }
        });
        engine
    })
}

/// A module compiled once however many blocks use it.
pub fn compile(bytes: &[u8]) -> std::result::Result<Module, String> {
    static KEPT: OnceLock<Mutex<HashMap<Vec<u8>, Module>>> = OnceLock::new();
    let mut kept = KEPT.get_or_init(Default::default).lock().unwrap();
    if let Some(m) = kept.get(bytes) {
        return Ok(m.clone());
    }
    let m = Module::new(engine(), bytes).map_err(|e| format!("not a WebAssembly module: {e:#}"))?;
    if let Some(i) = m.imports().next() {
        return Err(format!(
            "the module asks for '{}' from '{}'; a plugin is given nothing",
            i.name(),
            i.module()
        ));
    }
    kept.insert(bytes.to_vec(), m.clone());
    Ok(m)
}

struct Running {
    store: Store<StoreLimits>,
    memory: Memory,
    functions: HashMap<String, Func>,
    /// Where the plugin takes numbers, and how many fit.
    room: usize,
    len: usize,
}

/// A module with a memory of its own.
pub struct Instance {
    module: Module,
    running: Mutex<Running>,
}

/// An argument: a number, a count, or a list (its numbers handed in, and
/// read back after the call if it is written).
pub enum Arg<'a> {
    Num(f64),
    Count(usize),
    In(&'a [f64]),
    Out(&'a mut [f64]),
}

fn text(e: Error) -> String {
    match e.downcast_ref::<Trap>() {
        Some(Trap::Interrupt) => format!(
            "stopped after {} s in one call",
            (TICK * TICKS as u32).as_secs()
        ),
        _ => format!("{:#}", e.root_cause()),
    }
}

impl Instance {
    /// `room`: the most numbers a call hands over.
    pub fn new(module: &Module, room: usize) -> std::result::Result<Self, String> {
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY).build();
        let mut store = Store::new(engine(), limits);
        store.limiter(|l| l);
        store.set_epoch_deadline(TICKS);
        let i = wasmtime::Instance::new(&mut store, module, &[]).map_err(text)?;
        let memory = i
            .get_memory(&mut store, "memory")
            .ok_or("the module exports no memory")?;
        let at: TypedFunc<i32, i32> = i
            .get_typed_func(&mut store, "simsandbox_memory")
            .map_err(text)?;
        let at = at.call(&mut store, room as i32).map_err(text)?;
        if at == 0 {
            return Err(format!("the module has no room for {room} numbers"));
        }
        let functions = module
            .exports()
            .filter_map(|e| Some((e.name().to_string(), i.get_func(&mut store, e.name())?)))
            .collect();
        Ok(Self {
            module: module.clone(),
            running: Mutex::new(Running {
                store,
                memory,
                functions,
                room: at as u32 as usize,
                len: room,
            }),
        })
    }

    pub fn has(&self, function: &str) -> bool {
        self.running
            .lock()
            .unwrap()
            .functions
            .contains_key(function)
    }

    /// A fresh copy, remembering nothing.
    pub fn fresh(&self) -> std::result::Result<Self, String> {
        let len = self.running.lock().unwrap().len;
        Self::new(&self.module, len)
    }

    /// Everything the module remembers: its memory.
    pub fn snapshot(&self) -> Vec<u8> {
        let r = self.running.lock().unwrap();
        r.memory.data(&r.store).to_vec()
    }

    pub fn restore(&self, memory: &[u8]) {
        let r = &mut *self.running.lock().unwrap();
        r.memory.data_mut(&mut r.store)[..memory.len()].copy_from_slice(memory);
    }

    /// Call `function`; what it returns, if it returns a count.
    pub fn call(&self, function: &str, args: &mut [Arg]) -> std::result::Result<usize, String> {
        let r = &mut *self.running.lock().unwrap();
        let f = *r
            .functions
            .get(function)
            .ok_or_else(|| format!("the module has no function '{function}'"))?;
        let mut at = r.room;
        let mut values = Vec::with_capacity(args.len());
        let data = r.memory.data_mut(&mut r.store);
        for a in args.iter() {
            let list: &[f64] = match a {
                Arg::Num(v) => {
                    values.push(Val::F64(v.to_bits()));
                    continue;
                }
                Arg::Count(n) => {
                    values.push(Val::I32(*n as i32));
                    continue;
                }
                Arg::In(l) => l,
                Arg::Out(l) => l,
            };
            values.push(Val::I32(at as u32 as i32));
            let place = data
                .get_mut(at..at + 8 * list.len())
                .filter(|_| at + 8 * list.len() <= r.room + 8 * r.len)
                .ok_or("the module's room lies outside its memory")?;
            for (b, v) in place.as_chunks_mut::<8>().0.iter_mut().zip(list) {
                b.copy_from_slice(&v.to_le_bytes());
            }
            at += 8 * list.len();
        }
        let returns = f.ty(&r.store).results().len();
        let mut result = [Val::I32(0)];
        r.store.set_epoch_deadline(TICKS);
        f.call(&mut r.store, &values, &mut result[..returns.min(1)])
            .map_err(|e| format!("{function}: {}", text(e)))?;
        let data = r.memory.data(&r.store);
        let mut at = r.room;
        for a in args.iter_mut() {
            match a {
                Arg::In(l) => at += 8 * l.len(),
                Arg::Out(l) => {
                    for (b, v) in data[at..].as_chunks::<8>().0.iter().zip(l.iter_mut()) {
                        *v = f64::from_le_bytes(*b);
                        // The bits of a NaN may differ between machines.
                        if v.is_nan() {
                            *v = f64::NAN;
                        }
                    }
                    at += 8 * l.len();
                }
                _ => {}
            }
        }
        Ok(result[0].i32().unwrap_or(0).max(0) as usize)
    }
}
