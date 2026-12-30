//! A plugin's blocks as the kernel's (ADR 0123 point 3): equations solved
//! with their neighbours, formulas, or a method of their own.

use crate::host::{compile, Call, Function, Instance, Sizes, State};
use simsandbox_core::block::*;
use simsandbox_core::registry::{BlockConfig, PluginType, Registry, TypeInfo};
use simsandbox_core::{Result, SimError};
use simsandbox_eq::{Integrator, OdeBlock, OdeSystem};
use simsandbox_file::packages::blocks::{BlockDef, Kind};
use simsandbox_file::packages::Manifest;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

/// The method of a block of formulas, as typed equations name it.
const EVALUATE: &str = simsandbox_eq::symbolic::EVALUATE;

fn bad(reason: impl Into<String>) -> SimError {
    SimError::InvalidDefinition(reason.into())
}

/// A block type of a package: what its manifest says, and its code.
struct Type {
    /// `sat.sgp4`, for messages.
    shown: String,
    /// Its functions are named after it: `sgp4_outputs`.
    name: String,
    def: BlockDef,
    /// Its own method, with the labels it has earned.
    method: Option<MethodSpec>,
    module: PathBuf,
}

/// Register the block types of the package in `folder` as `alias.NAME`: the
/// [`PluginLoader`](simsandbox_core::registry::PluginLoader) of a registry.
/// The module is read when a block is built, so that the types are known
/// where it is missing.
pub fn load(r: &mut Registry, alias: &str, folder: &Path) -> Result<()> {
    let m = Manifest::of(&folder.to_string_lossy(), None).map_err(bad)?;
    let Some(code) = &m.code else {
        return Ok(());
    };
    for (name, def) in &m.blocks {
        let shown = format!("{alias}.{name}");
        let mut notices = Vec::new();
        let tested = def.claims_quantitative() && m.tests_block(name, folder);
        if def.claims_quantitative() && !tested {
            notices.push(format!(
                "counts as qualitative: no test of {} compares it with a known solution",
                m.name
            ));
        }
        let ty = Type {
            shown: shown.clone(),
            name: name.clone(),
            def: def.clone(),
            method: def.method_spec(tested),
            module: folder.join(&code.wasm),
        };
        let info = info(&ty, &m, notices)?;
        r.register(&shown, move |name, c| build(&ty, name, c))?;
        r.describe(&shown, info)?;
    }
    Ok(())
}

fn info(ty: &Type, m: &Manifest, notices: Vec<String>) -> Result<TypeInfo> {
    let mut info = match ty.def.kind() {
        Kind::Equations => simsandbox_eq::registry::ode(&ty.def.summary),
        Kind::Formulas => TypeInfo::new(&ty.def.summary).method(EVALUATE, &[]),
        Kind::Own => {
            let method = ty.def.method.as_ref().map_or("", |m| m.name.as_str());
            TypeInfo::new(&ty.def.summary).method(method, &[])
        }
    };
    info.reference.clone_from(&ty.def.reference);
    info.plugin = Some(PluginType {
        package: format!("{} {}", m.name, m.version),
        module: ty.module.clone(),
        entry: ty.def.without_words(),
        spec: Some(ty.def.spec("example").map_err(bad)?),
        method: match ty.def.kind() {
            Kind::Equations => None,
            _ => Some(method(ty)),
        },
        notices,
    });
    Ok(info)
}

/// Its own method, or that of its formulas.
fn method(ty: &Type) -> MethodSpec {
    ty.method.clone().unwrap_or_else(|| {
        // Like a formula of typed equations: nothing is approximated.
        let mut m = MethodSpec::new(
            "Evaluate the formulas",
            SpeedClass::RealTime,
            AccuracyClass::Quantitative,
        );
        m.stated = true;
        m
    })
}

fn build(ty: &Type, name: &str, c: &BlockConfig) -> Result<Box<dyn Block>> {
    if let Some(k) = c.settings.keys().next() {
        return Err(SimError::InvalidSetting {
            setting: format!("settings.{k}"),
            reason: "this type has no settings".into(),
        });
    }
    if c.update.is_some() {
        return Err(SimError::InvalidSetting {
            setting: "update".into(),
            reason: "only agent blocks have an update order".into(),
        });
    }
    if !c.definition.is_empty() {
        return Err(bad(format!("{} is not defined by equations", ty.shown)));
    }
    let kind = ty.def.kind();
    let code = Code::new(ty, name)?;
    if kind == Kind::Equations {
        let mut m = c.method.clone();
        if m.name.is_empty() {
            m.name = "rk4".into();
        }
        return Ok(Box::new(OdeBlock::new(
            code,
            Integrator::from_settings(&m)?,
        )));
    }
    let method = method(ty);
    let own = match kind {
        Kind::Own => method.name.as_str(),
        _ => EVALUATE,
    };
    if !(c.method.name.is_empty() || c.method.name == own) || !c.method.options.is_empty() {
        return Err(SimError::InvalidMethod(format!(
            "{} has one method, '{own}', with no options",
            ty.shown
        )));
    }
    let formulas = kind == Kind::Formulas;
    Ok(Box::new(Stepped {
        code,
        method,
        formulas,
    }))
}

/// A block's code: its own copy of the module.
struct Code {
    spec: BlockSpec,
    pictures: Vec<Picture>,
    instance: Instance,
    /// Whether it keeps its memory between calls.
    remembers: bool,
    /// Why a call failed that could not say so ([`Equations::failure`]);
    /// none is made after it until the kernel has asked.
    failed: AtomicBool,
    why: Mutex<Option<String>>,
}

impl Code {
    fn new(ty: &Type, name: &str) -> Result<Self> {
        let spec = ty.def.spec(name).map_err(bad)?;
        let bytes = simsandbox_core::reading::read(&ty.module, None).map_err(bad)?;
        let shown = |e: String| bad(format!("{}: {e}", ty.module.display()));
        let module = compile(&bytes).map_err(shown)?;
        let sizes = Sizes {
            p: spec.params.len(),
            u: spec.input_len(),
            x: spec.states.len(),
            y: spec.output_len(),
        };
        let instance = Instance::new(&module, &ty.name, sizes).map_err(shown)?;
        let kind = ty.def.kind();
        let states = !spec.states.is_empty();
        for (needed, f) in [
            (states, Function::Init),
            (kind == Kind::Equations, Function::Rhs),
            (kind == Kind::Own && states, Function::Step),
            (true, Function::Outputs),
        ] {
            if needed && !instance.has(f) {
                return Err(shown(format!(
                    "the module has no function '{}_{}'",
                    ty.name,
                    f.name()
                )));
            }
        }
        let pictures = (ty.def.pictures.iter())
            .map(|(name, t)| Picture {
                name: name.clone(),
                description: t["description"].as_str().unwrap_or_default().into(),
                template: t.to_string(),
            })
            .collect();
        Ok(Self {
            spec,
            pictures,
            instance,
            remembers: ty.def.memory.is_some(),
            failed: AtomicBool::new(false),
            why: Mutex::new(None),
        })
    }

    fn call(&self, f: Function, c: &mut Call) -> std::result::Result<(), String> {
        if self.remembers && self.instance.lost() {
            return Err(format!(
                "{}: its memory was lost as its last call did not end; restart, or rewind",
                self.spec.name
            ));
        }
        self.instance
            .call(f, c)
            .map_err(|e| format!("{}: {e}", self.spec.name))
    }

    fn init(&self, p: &[f64], x: &mut [f64]) -> std::result::Result<(), String> {
        if self.remembers {
            self.instance.renew()?;
        }
        if x.is_empty() {
            return Ok(());
        }
        x.fill(0.0);
        self.call(
            Function::Init,
            &mut Call {
                x: State::Changed(x),
                ..at(0.0, p, &[])
            },
        )
    }

    fn outputs(
        &self,
        t: f64,
        p: &[f64],
        u: &[f64],
        x: &[f64],
        y: &mut [f64],
    ) -> std::result::Result<(), String> {
        self.call(
            Function::Outputs,
            &mut Call {
                x: State::Read(x),
                y,
                ..at(t, p, u)
            },
        )
    }

    /// `f`, writing NaN to `out` where it fails, for the kernel to ask why.
    fn quietly(
        &self,
        out: &mut [f64],
        f: impl FnOnce(&mut [f64]) -> std::result::Result<(), String>,
    ) {
        if self.failed.load(Relaxed) {
            out.fill(f64::NAN);
        } else if let Err(e) = f(out) {
            out.fill(f64::NAN);
            *self.why.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            self.failed.store(true, Relaxed);
        }
    }
}

/// A call at `t`, its lists not given empty.
fn at<'a>(t: f64, p: &'a [f64], u: &'a [f64]) -> Call<'a> {
    Call {
        t,
        dt: 0.0,
        step: 0,
        stream: 0,
        p,
        u,
        x: State::Read(&[]),
        dx: &mut [],
        y: &mut [],
    }
}

impl Equations for Code {
    fn rhs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], dx: &mut [f64]) {
        if dx.is_empty() {
            return;
        }
        self.quietly(dx, |dx| {
            self.call(
                Function::Rhs,
                &mut Call {
                    x: State::Read(x),
                    dx,
                    ..at(t, p, u)
                },
            )
        });
    }

    fn outputs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], y: &mut [f64]) {
        self.quietly(y, |y| Code::outputs(self, t, p, u, x, y));
    }

    fn failure(&self) -> Option<String> {
        if !self.failed.swap(false, Relaxed) {
            return None;
        }
        self.why.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl OdeSystem for Code {
    fn spec(&self) -> &BlockSpec {
        &self.spec
    }

    fn initial_state(&self, p: &[f64], x: &mut [f64]) {
        self.quietly(x, |x| self.init(p, x));
    }

    fn as_pictures(&self) -> Option<&dyn Pictures> {
        (!self.pictures.is_empty()).then_some(self)
    }
}

impl Pictures for Code {
    fn pictures(&self) -> Vec<Picture> {
        self.pictures.clone()
    }
}

impl Memory for Code {
    fn save(&self) -> Result<Vec<u8>> {
        self.instance.save().map_err(SimError::Block)
    }

    fn restore(&self, memory: &[u8]) -> Result<()> {
        self.instance.restore(memory).map_err(SimError::Block)
    }
}

/// A block with a method of its own, or formulas.
struct Stepped {
    code: Code,
    method: MethodSpec,
    /// Formulas are solved with their neighbours' equations (ADR 0051); a
    /// method of its own keeps its labels, so it stands apart.
    formulas: bool,
}

impl Block for Stepped {
    fn spec(&self) -> &BlockSpec {
        &self.code.spec
    }

    fn method(&self) -> &MethodSpec {
        &self.method
    }

    fn init(&mut self, p: &[f64], x: &mut [f64]) -> Result<()> {
        self.code.init(p, x).map_err(SimError::Block)
    }

    fn do_step(&mut self, c: StepContext, io: StepIo<'_>) -> Result<()> {
        if !io.state.is_empty() {
            let mut call = Call {
                dt: c.dt,
                step: c.step,
                stream: c.seed,
                x: State::Changed(io.state),
                ..at(c.t, io.params, io.inputs)
            };
            self.code
                .call(Function::Step, &mut call)
                .map_err(SimError::Block)?;
        }
        self.compute_outputs(c.t + c.dt, io)
    }

    fn compute_outputs(&self, t: f64, io: StepIo<'_>) -> Result<()> {
        self.code
            .outputs(t, io.params, io.inputs, io.state, io.outputs)
            .map_err(SimError::Block)
    }

    fn as_equations(&self) -> Option<&dyn Equations> {
        self.formulas.then_some(&self.code as &dyn Equations)
    }

    fn as_memory(&self) -> Option<&dyn Memory> {
        self.code.remembers.then_some(&self.code as &dyn Memory)
    }

    fn as_pictures(&self) -> Option<&dyn Pictures> {
        self.code.as_pictures()
    }
}

/// Blocks run plugins' code in this registry (ADR 0123 point 7).
pub fn register(r: &mut Registry) {
    r.set_plugin_loader(load);
}
