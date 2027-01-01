//! A plugin's blocks as the kernel's (ADR 0123 point 3): equations solved
//! with their neighbours, formulas, or a method of their own.

use crate::host::{compile, Call, Function, Instance, Sizes, State};
use crate::process::{Keeps, Program};
use crate::programs::Package;
use simsandbox_core::block::*;
use simsandbox_core::reading;
use simsandbox_core::registry::{BlockConfig, PluginType, Registry, TypeInfo};
use simsandbox_core::{Result, SimError};
use simsandbox_eq::{Integrator, OdeBlock, OdeSystem};
use simsandbox_file::packages::blocks::{BlockDef, Kind, MemoryUse, Repeats};
use simsandbox_file::packages::Manifest;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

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
    code: Source,
}

/// Where a type's code is.
#[derive(Clone)]
enum Source {
    Module(PathBuf),
    Program(Arc<Package>),
}

impl Type {
    fn spec(&self, name: &str) -> Result<BlockSpec> {
        let mut spec = self.def.spec(name).map_err(bad)?;
        if let Source::Program(p) = &self.code {
            spec.programs = vec![p.label.clone()];
        }
        Ok(spec)
    }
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
    let program = Package::of(&m, folder).map(Arc::new);
    let files = match &program {
        Some(_) => Some(m.program_files(folder).map_err(bad)?),
        None => None,
    };
    let source = match (program, &code.wasm) {
        (Some(p), _) => Source::Program(p),
        (None, Some(w)) => Source::Module(folder.join(w)),
        (None, None) => return Ok(()),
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
            code: source.clone(),
        };
        let mut info = info(&ty, &m, notices)?;
        if let Some(p) = &mut info.plugin {
            p.program.clone_from(&files);
        }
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
        module: match &ty.code {
            Source::Module(m) => m.clone(),
            Source::Program(p) => p.folder.clone(),
        },
        entry: match &ty.code {
            Source::Module(_) => ty.def.without_words(),
            Source::Program(p) => ty.def.without_words() + &p.process.without_words(),
        },
        program: None,
        spec: Some(ty.spec("example")?),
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

/// What a block's calls go to.
enum Runner {
    /// Its own copy of the module.
    Module(Box<Instance>),
    Program(Program),
}

/// The program of `package` for the block `name` of type `ty`, noted if it
/// cannot run here. In a model loaded to be run it is started, so that what
/// is wrong is said now; else when the block computes (ADR 0126 point 3).
fn program(
    package: &Arc<Package>,
    ty: &Type,
    name: &str,
    sizes: Sizes,
    needed: &[Function],
) -> std::result::Result<Runner, String> {
    if let Err(why) = package.permitted() {
        reading::note_unavailable(&package.label, &package.folder, &why, name);
    }
    let keeps = match ty.def.memory {
        None => Keeps::Nothing,
        Some(MemoryUse::Saved) => Keeps::Saved,
        Some(MemoryUse::Replayed) => Keeps::Replayed {
            exact: ty.def.exactness == Some(Repeats::Here),
        },
    };
    let p = Program::new(Arc::clone(package), (name, &ty.name), sizes, needed, keeps);
    if reading::is_computing() {
        p.start()?;
    }
    Ok(Runner::Program(p))
}

/// A block's code.
struct Code {
    spec: BlockSpec,
    pictures: Vec<Picture>,
    runner: Runner,
    /// Whether it keeps its memory between calls.
    remembers: bool,
    /// Why a call failed that could not say so ([`Equations::failure`]);
    /// none is made after it until the kernel has asked.
    failed: AtomicBool,
    why: Mutex<Option<String>>,
}

impl Code {
    fn new(ty: &Type, name: &str) -> Result<Self> {
        let spec = ty.spec(name)?;
        let sizes = Sizes {
            p: spec.params.len(),
            u: spec.input_len(),
            x: spec.states.len(),
            y: spec.output_len(),
        };
        let shown = |e: String| match &ty.code {
            Source::Module(m) => bad(format!("{}: {e}", m.display())),
            Source::Program(_) => bad(e),
        };
        let kind = ty.def.kind();
        let states = !spec.states.is_empty();
        let needed: Vec<Function> = [
            (states, Function::Init),
            (kind == Kind::Equations, Function::Rhs),
            (kind == Kind::Own && states, Function::Step),
            (true, Function::Outputs),
        ]
        .into_iter()
        .filter_map(|(needed, f)| needed.then_some(f))
        .collect();
        let runner = match &ty.code {
            Source::Module(at) => {
                let bytes = reading::read(at, None).map_err(bad)?;
                let module = compile(&bytes).map_err(shown)?;
                Runner::Module(Box::new(
                    Instance::new(&module, &ty.name, sizes).map_err(shown)?,
                ))
            }
            Source::Program(p) => program(p, ty, name, sizes, &needed).map_err(shown)?,
        };
        for f in needed {
            if matches!(&runner, Runner::Module(i) if !i.has(f)) {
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
            runner,
            remembers: ty.def.memory.is_some(),
            failed: AtomicBool::new(false),
            why: Mutex::new(None),
        })
    }

    fn call(&self, f: Function, c: &mut Call) -> std::result::Result<(), String> {
        match &self.runner {
            Runner::Module(i) if self.remembers && i.lost() => {
                Err("its memory was lost as its last call did not end; restart, or rewind".into())
            }
            Runner::Module(i) => i.call(f, c),
            // How it starts and what it gives then are not known where it
            // is only looked at; only a step asks for what cannot be had.
            Runner::Program(p) if p.is_looked_at() => match f {
                Function::Init | Function::Outputs => {
                    if let State::Changed(x) = &mut c.x {
                        x.fill(f64::NAN);
                    }
                    c.y.fill(f64::NAN);
                    Ok(())
                }
                _ => {
                    Err("its program was not started: the model was opened to be looked at".into())
                }
            },
            Runner::Program(p) => p.call(f, c),
        }
        .map_err(|e| format!("{}: {e}", self.spec.name))
    }

    fn init(&self, p: &[f64], x: &mut [f64]) -> std::result::Result<(), String> {
        match &self.runner {
            Runner::Module(i) if self.remembers => i.renew()?,
            Runner::Module(_) => {}
            Runner::Program(p) => p.starts(),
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

impl Code {
    fn failed_to(&self, why: String) -> SimError {
        SimError::Block(format!("{}: {why}", self.spec.name))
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
        match &self.runner {
            Runner::Module(i) => i.save().map_err(SimError::Block),
            Runner::Program(p) => p.save().map_err(|e| self.failed_to(e)),
        }
    }

    fn restore(&self, memory: &[u8]) -> Result<()> {
        match &self.runner {
            Runner::Module(i) => i.restore(memory).map_err(SimError::Block),
            Runner::Program(p) => p.restore(memory).map_err(|e| self.failed_to(e)),
        }
    }

    fn beside(&self, most: usize) -> usize {
        match &self.runner {
            Runner::Module(_) => 0,
            Runner::Program(p) => p.beside(most),
        }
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
