//! The block-type registry: builds Blocks from a type name and method
//! settings, so models can be loaded from files (ADR 0007).
//!
//! Domain crates register their types; the kernel only stores factories and
//! knows nothing about file formats.

use crate::block::{Block, Domain};
use crate::fusion::GroupSolver;
use crate::loops::LoopSolver;
use crate::{Result, SimError};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The method a Block should run, as written in a model file: a method name
/// plus options, e.g. `rk4` with `substeps = 4`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MethodSettings {
    pub name: String,
    pub options: BTreeMap<String, MethodOption>,
}

/// A method option's value: a number, or for a choice its name.
#[derive(Debug, Clone, PartialEq)]
pub enum MethodOption {
    Number(f64),
    Choice(String),
}

impl From<f64> for MethodOption {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}

impl From<&str> for MethodOption {
    fn from(v: &str) -> Self {
        Self::Choice(v.into())
    }
}

impl std::fmt::Display for MethodOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(v) => write!(f, "{v}"),
            Self::Choice(v) => write!(f, "'{v}'"),
        }
    }
}

impl MethodSettings {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            options: BTreeMap::new(),
        }
    }

    pub fn with(mut self, option: &str, value: impl Into<MethodOption>) -> Self {
        self.options.insert(option.into(), value.into());
        self
    }
}

/// What a model file says about one Block besides its name and type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockConfig {
    pub method: MethodSettings,
    /// Domain-specific lines that define the Block, e.g. the equations of an
    /// `eq.equations` block (ADR 0017). Empty for fixed types such as
    /// `eq.lorenz`.
    pub definition: Vec<String>,
    /// The order agents act in within a step (ADR 0034), for agent types:
    /// e.g. `random_order`. `None` takes the type's default.
    pub update: Option<String>,
    /// Named text settings, e.g. a unit conversion's `from` and `to`
    /// (ADR 0045). A type rejects settings it does not have.
    pub settings: BTreeMap<String, String>,
    /// The folder file names in settings are read from: the model file's
    /// (ADR 0063). `None` for a model not saved in a folder.
    pub folder: Option<PathBuf>,
}

impl BlockConfig {
    /// Where the file named in a setting is, from [`BlockConfig::folder`]
    /// or the thread's folder; an error if the model may not read it (see
    /// [`crate::reading`]).
    pub fn file(&self, setting: &str) -> Option<Result<PathBuf>> {
        let name = self.settings.get(setting)?;
        Some(
            crate::reading::find(name, self.folder.as_deref()).map_err(|reason| {
                SimError::InvalidSetting {
                    setting: format!("settings.{setting}"),
                    reason,
                }
            }),
        )
    }
}

/// What a block type is and how it is configured, for discovery by people
/// and AI agents (ADR 0039): shown by `simsandbox describe`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypeInfo {
    /// One or two sentences on what the type models.
    pub summary: String,
    /// The methods it accepts, the default first, each with the names of
    /// its options.
    pub methods: Vec<(String, Vec<String>)>,
    /// For types defined by lines (typed equations), an example definition;
    /// `None` for fixed types.
    pub definition: Option<Vec<String>>,
    /// Named settings and their choices, e.g. `update`.
    pub settings: Vec<(String, Vec<String>)>,
    /// Settings that name files (ADR 0063): read from the model's folder,
    /// and part of a run's model hash by their contents.
    pub files: Vec<String>,
    /// For a type with a language of its own (typed equations), its whole
    /// reference as text, so that it is found from `describe` alone
    /// (ADR 0039).
    pub reference: Option<String>,
    /// The block's own editor, by a name the app knows (ADR 0116 point 1):
    /// `equations`, `mechanism`. A name, never UI code, so the kernel stays
    /// free of the app; a type's, not a built block's, so a draft that does
    /// not build still opens in it. `None`: its parameters.
    pub editor: Option<String>,
    /// For a type a plugin offers (ADR 0123): what it is made of.
    pub plugin: Option<PluginType>,
}

/// A type whose code is a plugin's (ADR 0123 point 7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginType {
    /// The package's name and version.
    pub package: String,
    /// The file its code is, part of a run's model hash by its contents.
    pub module: PathBuf,
    /// What its package's manifest says of the type, which is part of the
    /// hash too.
    pub entry: String,
    /// Its interface as the manifest states it, had without running or
    /// even finding the code.
    pub spec: Option<crate::block::BlockSpec>,
    /// Its method, or `None` for equations, which any of SimSandbox's
    /// integrates.
    pub method: Option<crate::block::MethodSpec>,
    /// Said by `check` of a model that uses it.
    pub notices: Vec<String>,
    /// For a code that runs as a program of the machine (ADR 0126): the
    /// files of its package that may bear on what it computes, by their
    /// paths in it. `module` is then the package's folder.
    pub program: Option<Vec<String>>,
}

impl TypeInfo {
    pub fn new(summary: &str) -> Self {
        Self {
            summary: summary.into(),
            ..Self::default()
        }
    }

    pub fn method(mut self, name: &str, options: &[&str]) -> Self {
        self.methods
            .push((name.into(), options.iter().map(|o| o.to_string()).collect()));
        self
    }

    pub fn editor(mut self, name: &str) -> Self {
        self.editor = Some(name.into());
        self
    }

    pub fn reference(mut self, text: &str) -> Self {
        self.reference = Some(text.into());
        self
    }

    pub fn definition(mut self, lines: &[&str]) -> Self {
        self.definition = Some(lines.iter().map(|l| l.to_string()).collect());
        self
    }

    pub fn setting(mut self, name: &str, choices: &[&str]) -> Self {
        self.settings
            .push((name.into(), choices.iter().map(|c| c.to_string()).collect()));
        self
    }

    /// A setting that names a file.
    pub fn file(mut self, name: &str) -> Self {
        self.files.push(name.into());
        self
    }
}

/// Builds a Block named `name` from its configuration.
pub type BlockFactory = Arc<dyn Fn(&str, &BlockConfig) -> Result<Box<dyn Block>> + Send + Sync>;

/// Registers the types of the plugin package in a folder, each as
/// `NAME.TYPE` with the short name given (ADR 0123 point 7).
pub type PluginLoader = fn(&mut Registry, name: &str, folder: &Path) -> Result<()>;

/// Builds the method that advances a fused group (ADR 0023).
pub type GroupSolverFactory = fn(method: &MethodSettings) -> Result<Box<dyn GroupSolver>>;

/// Maps type names (namespaced by domain, e.g. `eq.lorenz`) to factories,
/// and domains to the methods that solve their fused groups.
///
/// Cheap to clone: a model that lists plugins has its types in a copy of
/// its own (ADR 0123 point 7).
#[derive(Default, Clone)]
pub struct Registry {
    factories: BTreeMap<String, BlockFactory>,
    info: BTreeMap<String, Arc<TypeInfo>>,
    group_solvers: Vec<(Domain, GroupSolverFactory)>,
    loop_solvers: Vec<Arc<dyn LoopSolver>>,
    plugins: Option<PluginLoader>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a type. Registering the same name twice is an error.
    pub fn register(
        &mut self,
        type_name: &str,
        factory: impl Fn(&str, &BlockConfig) -> Result<Box<dyn Block>> + Send + Sync + 'static,
    ) -> Result<()> {
        if self.factories.contains_key(type_name) {
            return Err(SimError::DuplicateBlockType(type_name.into()));
        }
        self.factories.insert(type_name.into(), Arc::new(factory));
        Ok(())
    }

    /// How plugins' types are registered; without it a package's blocks are
    /// unknown types.
    pub fn set_plugin_loader(&mut self, loader: PluginLoader) {
        self.plugins = Some(loader);
    }

    /// Add the types of the plugin package in `folder`, as `NAME.TYPE`.
    pub fn add_plugin(&mut self, name: &str, folder: &Path) -> Result<()> {
        match self.plugins {
            Some(load) => load(self, name, folder),
            None => Ok(()),
        }
    }

    /// Describe a registered type (ADR 0039).
    pub fn describe(&mut self, type_name: &str, info: TypeInfo) -> Result<()> {
        if !self.factories.contains_key(type_name) {
            return Err(SimError::UnknownBlockType(type_name.into()));
        }
        self.info.insert(type_name.into(), Arc::new(info));
        Ok(())
    }

    /// What a type is, if described.
    pub fn info(&self, type_name: &str) -> Option<&TypeInfo> {
        self.info.get(type_name).map(Arc::as_ref)
    }

    /// A Block of a described type built with its default method and
    /// example definition, to read its ports, parameters and labels.
    pub fn example(&self, type_name: &str) -> Result<Box<dyn Block>> {
        let info = self
            .info(type_name)
            .ok_or_else(|| SimError::UnknownBlockType(type_name.into()))?;
        let method = info
            .methods
            .first()
            .map_or_else(MethodSettings::default, |(m, _)| MethodSettings::new(m));
        let config = BlockConfig {
            method,
            definition: info.definition.clone().unwrap_or_default(),
            update: None,
            ..Default::default()
        };
        self.build(type_name, "example", &config)
    }

    /// Build a Block of a registered type.
    pub fn build(
        &self,
        type_name: &str,
        name: &str,
        config: &BlockConfig,
    ) -> Result<Box<dyn Block>> {
        let factory = self
            .factories
            .get(type_name)
            .ok_or_else(|| SimError::UnknownBlockType(type_name.into()))?;
        // No method given: the type's default, its first (ADR 0045). Types
        // defined by lines choose from what the lines describe.
        let fixed = self.info(type_name).filter(|i| i.definition.is_none());
        let block = match fixed.and_then(|i| i.methods.first()) {
            Some((m, _)) if config.method.name.is_empty() => {
                let config = BlockConfig {
                    method: MethodSettings::new(m),
                    ..config.clone()
                };
                factory(name, &config)?
            }
            _ => factory(name, config)?,
        };
        // A wire names a parameter as it names an input (ADR 0075): one set
        // of names.
        let spec = block.spec();
        if let Some(p) = spec
            .params
            .iter()
            .find(|p| spec.inputs().any(|i| i.name == p.name))
        {
            return Err(SimError::InvalidDefinition(format!(
                "'{type_name}' has an input and a parameter both named '{}'",
                p.name
            )));
        }
        Ok(block)
    }

    /// Register how a domain solves fused groups. Once per domain.
    pub fn register_group_solver(
        &mut self,
        domain: Domain,
        factory: GroupSolverFactory,
    ) -> Result<()> {
        if self.group_solvers.iter().any(|(d, _)| *d == domain) {
            return Err(SimError::DuplicateBlockType(format!(
                "group solver for {domain:?}"
            )));
        }
        self.group_solvers.push((domain, factory));
        Ok(())
    }

    /// The method for a fused group of this domain, or `None` if the
    /// domain cannot fuse.
    pub fn group_solver(
        &self,
        domain: Domain,
        method: &MethodSettings,
    ) -> Option<Result<Box<dyn GroupSolver>>> {
        self.group_solvers
            .iter()
            .find(|(d, _)| *d == domain)
            .map(|(_, f)| f(method))
    }

    /// Register a method for algebraic loops, by its name (`run.loops`).
    pub fn register_loop_solver(&mut self, solver: Arc<dyn LoopSolver>) -> Result<()> {
        let name = solver.name();
        if name == crate::loops::REFUSE || self.loop_solver(name).is_some() {
            return Err(SimError::DuplicateBlockType(format!(
                "loop solver '{name}'"
            )));
        }
        self.loop_solvers.push(solver);
        Ok(())
    }

    pub fn loop_solver(&self, name: &str) -> Option<Arc<dyn LoopSolver>> {
        self.loop_solvers.iter().find(|s| s.name() == name).cloned()
    }

    /// The methods for algebraic loops; the first is the default.
    pub fn loop_solvers(&self) -> &[Arc<dyn LoopSolver>] {
        &self.loop_solvers
    }

    pub fn contains(&self, type_name: &str) -> bool {
        self.factories.contains_key(type_name)
    }

    /// Registered type names, sorted.
    pub fn type_names(&self) -> impl Iterator<Item = &str> {
        self.factories.keys().map(String::as_str)
    }
}
