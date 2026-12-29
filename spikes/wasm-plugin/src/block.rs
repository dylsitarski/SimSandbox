//! `wasm.block`: a block whose code is a plugin's.

use crate::host::{compile, Arg, Instance};
use crate::manifest::Manifest;
use simsandbox_core::block::*;
use simsandbox_core::registry::{BlockConfig, Registry, TypeInfo};
use simsandbox_core::{Result, SimError};
use simsandbox_eq::{Integrator, OdeBlock, OdeSystem};
use std::sync::Mutex;

pub const BLOCK: &str = "wasm.block";

fn bad(reason: impl Into<String>) -> SimError {
    SimError::InvalidDefinition(reason.into())
}

/// A plugin's block: its functions are named after it (`spring_rhs`).
pub struct Code {
    pub spec: BlockSpec,
    name: String,
    pub instance: Instance,
    /// Why its last call failed, where the contract lets it say nothing.
    failed: Mutex<Option<String>>,
}

impl Code {
    fn call(&self, function: &str, args: &mut [Arg]) -> Result<()> {
        if let Some(e) = &*self.failed.lock().unwrap() {
            return Err(SimError::Block(e.clone()));
        }
        self.instance
            .call(&format!("{}_{function}", self.name), args)
            .map(|_| ())
            .map_err(|e| {
                let e = format!("'{}': {e}", self.spec.name);
                *self.failed.lock().unwrap() = Some(e.clone());
                SimError::Block(e)
            })
    }

    fn init(&self, p: &[f64], x: &mut [f64]) -> Result<()> {
        if x.is_empty() {
            return Ok(());
        }
        self.call("init", &mut [Arg::In(p), Arg::Out(x)])
    }

    fn outputs(&self, t: f64, p: &[f64], u: &[f64], x: &[f64], y: &mut [f64]) -> Result<()> {
        let args = &mut [Arg::Num(t), Arg::In(p), Arg::In(u), Arg::In(x), Arg::Out(y)];
        self.call("outputs", args)
    }
}

/// `Equations` cannot fail, so a failed call gives NaN; what `do_step`
/// could report, a fused group cannot (a gap in the contract).
impl Equations for Code {
    fn rhs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], dx: &mut [f64]) {
        let args = &mut [
            Arg::Num(t),
            Arg::In(p),
            Arg::In(u),
            Arg::In(x),
            Arg::Out(dx),
        ];
        if self.call("rhs", args).is_err() {
            dx.fill(f64::NAN);
        }
    }

    fn outputs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], y: &mut [f64]) {
        if self.outputs(t, p, u, x, y).is_err() {
            y.fill(f64::NAN);
        }
    }
}

impl OdeSystem for Code {
    fn spec(&self) -> &BlockSpec {
        &self.spec
    }

    fn initial_state(&self, p: &[f64], x: &mut [f64]) {
        if self.init(p, x).is_err() {
            x.fill(f64::NAN);
        }
    }
}

/// A block that steps itself, or is a formula of time.
pub struct Stepped {
    pub code: Code,
    method: MethodSpec,
}

impl Block for Stepped {
    fn spec(&self) -> &BlockSpec {
        &self.code.spec
    }

    fn method(&self) -> &MethodSpec {
        &self.method
    }

    fn init(&mut self, p: &[f64], x: &mut [f64]) -> Result<()> {
        self.code.init(p, x)
    }

    fn do_step(&mut self, c: StepContext, io: StepIo<'_>) -> Result<()> {
        if !io.state.is_empty() {
            let args = &mut [
                Arg::Num(c.t),
                Arg::Num(c.dt),
                Arg::In(io.params),
                Arg::In(io.inputs),
                Arg::Out(io.state),
            ];
            self.code.call("step", args)?;
        }
        self.compute_outputs(c.t + c.dt, io)
    }

    fn compute_outputs(&self, t: f64, io: StepIo<'_>) -> Result<()> {
        self.code
            .outputs(t, io.params, io.inputs, io.state, io.outputs)
    }
}

/// The plugin's block a configuration names.
pub fn code(name: &str, c: &BlockConfig) -> Result<(Code, Option<MethodSpec>)> {
    let path = c
        .file("plugin")
        .ok_or_else(|| bad("a wasm.block names its plugin: settings.plugin"))??;
    let (m, bytes) = Manifest::read(&path).map_err(bad)?;
    let wanted = c.settings.get("block").map_or("", String::as_str);
    let entry = m.blocks.get(wanted).ok_or_else(|| {
        let all: Vec<&str> = m.blocks.keys().map(String::as_str).collect();
        bad(format!(
            "settings.block: '{wanted}' is none of the plugin's blocks: {}",
            all.join(", ")
        ))
    })?;
    let method = entry.method.as_ref().map(|m| m.spec()).transpose();
    let method = method.map_err(bad)?;
    let spec = entry.spec(name, method.is_none()).map_err(bad)?;
    let room = spec.params.len() + spec.input_len() + 2 * spec.states.len() + spec.output_len();
    let module = compile(&bytes).map_err(bad)?;
    let instance = Instance::new(&module, room).map_err(bad)?;
    for (needed, f) in [
        (!spec.states.is_empty(), "init"),
        (method.is_none(), "rhs"),
        (method.is_some() && !spec.states.is_empty(), "step"),
        (true, "outputs"),
    ] {
        if needed && !instance.has(&format!("{wanted}_{f}")) {
            return Err(bad(format!("the module has no function '{wanted}_{f}'")));
        }
    }
    let code = Code {
        spec,
        name: wanted.into(),
        instance,
        failed: Mutex::new(None),
    };
    Ok((code, method))
}

pub fn register(r: &mut Registry) -> Result<()> {
    r.register(BLOCK, |name, c| {
        let (code, method) = code(name, c)?;
        match method {
            // Its own method: nothing to choose.
            Some(method) => Ok(Box::new(Stepped { code, method })),
            None => {
                let mut m = c.method.clone();
                if m.name.is_empty() {
                    m.name = "rk4".into();
                }
                Ok(Box::new(OdeBlock::new(
                    code,
                    Integrator::from_settings(&m)?,
                )))
            }
        }
    })?;
    r.describe(
        BLOCK,
        TypeInfo::new("A block whose code is a plugin's, in WebAssembly.")
            .setting("block", &[])
            .file("plugin"),
    )
}

/// Whether a block remembers anything but its state: `steps` steps, then
/// each again in a fresh copy from the state it started at. The first step
/// that differs, if one does.
pub fn remembers(name: &str, c: &BlockConfig, steps: u64, dt: f64) -> Result<Option<u64>> {
    let (code, method) = code(name, c)?;
    let (p, u) = (code.spec.default_params(), vec![0.0; code.spec.input_len()]);
    let mut x = vec![0.0; code.spec.states.len()];
    code.init(&p, &mut x)?;
    let once = |i: &Code, t: f64, x: &mut [f64]| -> Result<Vec<u64>> {
        let mut dx = vec![0.0; x.len()];
        if method.is_none() {
            i.call(
                "rhs",
                &mut [
                    Arg::Num(t),
                    Arg::In(&p),
                    Arg::In(&u),
                    Arg::In(x),
                    Arg::Out(&mut dx),
                ],
            )?;
            x.iter_mut().zip(&dx).for_each(|(x, d)| *x += dt * d);
        } else if !x.is_empty() {
            i.call(
                "step",
                &mut [
                    Arg::Num(t),
                    Arg::Num(dt),
                    Arg::In(&p),
                    Arg::In(&u),
                    Arg::Out(x),
                ],
            )?;
        }
        let mut y = vec![0.0; i.spec.output_len()];
        i.outputs(t + dt, &p, &u, x, &mut y)?;
        Ok(x.iter().chain(&y).map(|v| v.to_bits()).collect())
    };
    for k in 0..steps {
        let t = k as f64 * dt;
        let mut again = x.clone();
        let first = once(&code, t, &mut x)?;
        let fresh = Code {
            spec: code.spec.clone(),
            name: code.name.clone(),
            instance: code.instance.fresh().map_err(bad)?,
            failed: Mutex::new(None),
        };
        if once(&fresh, t, &mut again)? != first {
            return Ok(Some(k));
        }
    }
    Ok(None)
}
