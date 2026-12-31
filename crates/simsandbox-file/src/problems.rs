//! Every problem of a model that does not work, each at its place
//! (ADR 0125 point 3): for `check`, and for the app to mark.
//!
//! What is wrong is only ever judged by loading. A load stops at the first
//! problem, so what has it is set aside and the rest is loaded again, until
//! nothing is wrong. What only follows from something set aside (a wire to
//! it, the input that wire fed) is not reported. A model it uses is looked
//! through first, on its own, and set aside if it has problems.

use crate::compose::INPUT_VALUE;
use crate::{compose, BlockEntry, ConnectionEntry, FileError, InputPort, ModelFile};
use simsandbox_core::registry::Registry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// How many problems are looked for: each is another load.
const MOST: usize = 50;

/// Used models are looked into this deep.
const DEPTH: usize = 8;

/// Something wrong in a model, and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    /// Where it is written, as `check` gives it (`blocks[2].equations`,
    /// `models.car.connections[0]`); empty if it is of the whole model.
    pub path: String,
    pub message: String,
    /// The uses leading to the model it is in, empty for the model itself.
    pub inside: Vec<String>,
    /// What it is of there.
    pub at: At,
}

/// What of a model a [`Problem`] is of.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum At {
    /// The model: its run settings, its declarations, all of it together.
    #[default]
    Model,
    /// A block or a use, and the input or parameter of it, if it is of one.
    Block { name: String, item: Option<String> },
    /// The wire between these ends.
    Wire { from: String, to: String },
}

impl Problem {
    /// Where it is, as a person names it; empty for the model itself.
    pub fn place(&self) -> String {
        self.place_from(0)
    }

    /// It, as said `depth` used models down.
    pub fn within(&self, depth: usize) -> String {
        match self.place_from(depth) {
            p if p.is_empty() => self.message.clone(),
            p => format!("{p}: {}", self.message),
        }
    }

    fn place_from(&self, depth: usize) -> String {
        let here = match &self.at {
            At::Model => String::new(),
            At::Block { name, item: None } => name.clone(),
            At::Block {
                name,
                item: Some(item),
            } => format!("{name}.{item}"),
            At::Wire { from, to } => format!("{from} -> {to}"),
        };
        let mut parts: Vec<String> = self.inside.iter().skip(depth).cloned().collect();
        if !here.is_empty() {
            parts.push(here);
        }
        parts.join(" › ")
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.place() {
            p if p.is_empty() && self.path.is_empty() => write!(f, "{}", self.message),
            p if p.is_empty() => write!(f, "{}: {}", self.path, self.message),
            p => write!(f, "{p}: {}", self.message),
        }
    }
}

/// Every problem that keeps `file` (from `folder`) from being built; none
/// if it is built. What shows only once it is built (an algebraic loop) is
/// for the caller.
pub fn problems(file: &ModelFile, registry: &Registry, folder: Option<&Path>) -> Vec<Problem> {
    within(folder, |f| level(file, registry, f, 0))
}

/// `look` from the model's `folder`; that itself may be wrong.
fn within(folder: Option<&Path>, look: impl FnOnce(Option<&Path>) -> Vec<Problem>) -> Vec<Problem> {
    crate::in_model_folder(folder, |f| Ok(look(f))).unwrap_or_else(|e| {
        let (path, message) = parts(e);
        vec![Problem {
            path,
            message,
            ..Default::default()
        }]
    })
}

fn load(
    file: &ModelFile,
    registry: &Registry,
    folder: Option<&Path>,
) -> Result<crate::Loaded, FileError> {
    let text = file.to_json();
    if compose::is_composition(&text) {
        compose::load_merged(&text, registry, folder)
    } else {
        crate::load_in(&text, registry, folder)
    }
}

/// The problems of one model, and of those it uses.
fn level(
    file: &ModelFile,
    registry: &Registry,
    folder: Option<&Path>,
    depth: usize,
) -> Vec<Problem> {
    let first = match load(file, registry, folder) {
        Ok(loaded) => {
            let mut w = Rest::new(file);
            w.unconnected(&loaded);
            return w.found;
        }
        Err(e) => e,
    };
    let mut w = Rest::new(file);
    if depth < DEPTH {
        w.used(registry, folder, depth);
    }
    while w.found.len() < MOST {
        match load(&w.file, registry, folder) {
            Ok(loaded) => {
                w.unconnected(&loaded);
                w.loose_ends(&loaded);
                break;
            }
            Err(e) => {
                if !w.set_aside(e) {
                    break;
                }
            }
        }
    }
    if w.found.is_empty() {
        let (path, message) = parts(first);
        w.found.push(Problem {
            path,
            message,
            ..Default::default()
        });
    }
    w.found
}

fn parts(e: FileError) -> (String, String) {
    match e {
        FileError::Invalid { path, message } => (path, message),
        e => (String::new(), e.to_string()),
    }
}

/// `blocks[3].params.k` as `blocks`, 3 and `params.k`.
fn item(path: &str) -> Option<(&str, usize, &str)> {
    let (list, rest) = path.split_once('[')?;
    let (k, tail) = rest.split_once(']')?;
    Some((list, k.parse().ok()?, tail.trim_start_matches('.')))
}

/// What is left of a model as what has a problem is set aside.
struct Rest<'a> {
    whole: &'a ModelFile,
    file: ModelFile,
    /// Where what is left stands in the whole, `None` for what was put in
    /// to feed an input whose wire was set aside.
    blocks: Vec<Option<usize>>,
    connections: Vec<Option<usize>>,
    outputs: Vec<usize>,
    inputs: Vec<usize>,
    /// Inputs whose wire was set aside: that nothing feeds them follows.
    unfed: BTreeSet<String>,
    /// The exposed inputs of each model used, and their units.
    exposed: BTreeMap<String, Vec<InputPort>>,
    found: Vec<Problem>,
}

impl<'a> Rest<'a> {
    fn new(whole: &'a ModelFile) -> Self {
        Self {
            whole,
            file: whole.clone(),
            blocks: (0..whole.blocks.len()).map(Some).collect(),
            connections: (0..whole.connections.len()).map(Some).collect(),
            outputs: (0..whole.outputs.len()).collect(),
            inputs: (0..whole.inputs.len()).collect(),
            unfed: BTreeSet::new(),
            exposed: BTreeMap::new(),
            found: Vec::new(),
        }
    }

    fn block(name: &str, item: Option<&str>) -> At {
        At::Block {
            name: name.to_string(),
            item: item.map(str::to_string),
        }
    }

    /// Look through each model used, on its own, setting its uses aside if
    /// it has problems; then say which of its inputs nothing feeds.
    fn used(&mut self, registry: &Registry, folder: Option<&Path>, depth: usize) {
        // The same model used twice has the same problems, said once.
        let mut seen: BTreeMap<String, bool> = BTreeMap::new();
        for (k, b) in self.whole.blocks.iter().enumerate() {
            if !b.is_use() {
                continue;
            }
            let Ok((mut model, at, inner)) = compose::used_model(b, folder) else {
                continue; // The load says why.
            };
            self.exposed.insert(b.name.clone(), model.inputs.clone());
            let key = format!("{:?} {:?} {:?} {:?}", b.file, b.model, b.files, b.starts);
            let sound = match seen.get(&key) {
                Some(sound) => *sound,
                None => {
                    let own: BTreeSet<String> = model.models.keys().cloned().collect();
                    borrow(&mut model, &self.whole.models);
                    // As its users have it: its inputs wired.
                    let written = model.connections.len();
                    let blocks = model.blocks.len();
                    compose::expose_inputs(&mut model);
                    let inner = within(inner.as_deref(), |f| level(&model, registry, f, depth + 1));
                    let sound = inner.is_empty();
                    for mut p in inner {
                        // Of an input it exposes: written in `inputs`.
                        if let Some((list, i, _)) = item(&p.path) {
                            let own = match list {
                                "connections" => i >= written,
                                "blocks" => i >= blocks,
                                _ => false,
                            };
                            if own {
                                p.path = "inputs".into();
                            }
                        }
                        p.inside.insert(0, b.name.clone());
                        // Of a definition of this file it uses in turn.
                        let borrowed = p.path.strip_prefix("models.").is_some_and(|r| {
                            let d = r.split('.').next().unwrap_or_default();
                            !own.contains(d) && self.whole.models.contains_key(d)
                        });
                        p.path = match (b.definition_name(), &at) {
                            _ if borrowed => p.path,
                            (Some(d), _) if p.path.is_empty() => format!("models.{d}"),
                            (Some(d), _) => format!("models.{d}.{}", p.path),
                            (None, at) => {
                                let shown = at.as_ref().map(|a| a.display().to_string());
                                let shown = shown.unwrap_or_default();
                                p.message = match p.path.is_empty() {
                                    true => format!("{shown}: {}", p.message),
                                    false => format!("{shown}: {}: {}", p.path, p.message),
                                };
                                format!("blocks[{k}]")
                            }
                        };
                        let said = |q: &Problem| q.path == p.path && q.message == p.message;
                        if !self.found.iter().any(said) {
                            self.found.push(p);
                        }
                    }
                    seen.insert(key, sound);
                    sound
                }
            };
            if !sound {
                self.drop_named(&b.name);
                continue;
            }
            let inputs: Vec<String> = self.exposed[&b.name]
                .iter()
                .map(|i| i.name.clone())
                .collect();
            for i in compose::unwired(&inputs, &b.name, &self.whole.connections) {
                self.found.push(Problem {
                    path: format!("blocks[{k}]"),
                    message: compose::not_wired(&b.name, i),
                    inside: Vec::new(),
                    at: Self::block(&b.name, Some(i)),
                });
                self.feed(&format!("{}.{i}", b.name));
            }
        }
    }

    /// Inputs of blocks that nothing feeds, in the model as built.
    fn unconnected(&mut self, loaded: &crate::Loaded) {
        for (id, port) in loaded.model.unconnected() {
            let Some((name, _)) = loaded.ids.iter().find(|(_, i)| **i == id) else {
                continue;
            };
            if self.unfed.contains(&format!("{name}.{port}")) {
                continue;
            }
            // Inside a used model: said where it was looked through, or it
            // is an input of the use.
            let own = name.split('/').next().unwrap_or_default();
            let Some(k) = self.whole.blocks.iter().position(|b| b.name == own) else {
                continue;
            };
            if self.unfed.iter().any(|u| u.starts_with(&format!("{own}/"))) {
                continue;
            }
            self.found.push(Problem {
                path: format!("blocks[{k}]"),
                message: simsandbox_core::error::SimError::UnconnectedInput(format!(
                    "{name}.{port}"
                ))
                .to_string(),
                inside: Vec::new(),
                at: Self::block(own, (own == *name).then_some(port.as_str())),
            });
        }
    }

    /// Wires that went with the block at one end: whether the other end is
    /// there, on the blocks as built.
    fn loose_ends(&mut self, loaded: &crate::Loaded) {
        let mut found = Vec::new();
        for (k, c) in self.whole.connections.iter().enumerate() {
            let mut path = format!("connections[{k}]");
            let said = |p: &Problem| p.path.starts_with(&path);
            if self.connections.contains(&Some(k)) || self.found.iter().any(said) {
                continue;
            }
            // Said as the loader does.
            let gone = [("from", &c.from), ("to", &c.to)]
                .into_iter()
                .find(|(_, end)| {
                    !end.starts_with("probe:")
                        && !self.whole.blocks.iter().any(|b| b.name == owner(end))
                });
            let missing = |end: &str, output: bool| {
                let (b, port) = end.split_once('.')?;
                let has = match (self.exposed.get(b), loaded.ids.get(b)) {
                    (Some(inputs), _) => output || inputs.iter().any(|i| i.name == port),
                    (None, Some(id)) => {
                        let spec = loaded.model.block(*id).ok()?.spec();
                        let port = port.split('[').next().unwrap_or(port);
                        match output {
                            true => spec.outputs().any(|p| p.name == port),
                            false => {
                                spec.inputs().any(|p| p.name == port)
                                    || spec.params.iter().any(|p| p.name == port)
                            }
                        }
                    }
                    (None, None) => true,
                };
                (!has).then(|| {
                    let why = format!("'{b}' has no port '{port}'");
                    simsandbox_core::error::SimError::BadConnection(why).to_string()
                })
            };
            let message = match gone {
                Some((side, end)) => {
                    path = format!("{path}.{side}");
                    Some(format!("no block named '{}'", owner(end)))
                }
                None => missing(&c.from, true).or_else(|| missing(&c.to, false)),
            };
            if let Some(message) = message {
                found.push(Problem {
                    path,
                    message,
                    inside: Vec::new(),
                    at: At::Wire {
                        from: c.from.clone(),
                        to: c.to.clone(),
                    },
                });
            }
        }
        self.found.extend(found);
    }

    /// Note the problem `e` and set aside what has it; `false` if it cannot
    /// be told what that is.
    fn set_aside(&mut self, e: FileError) -> bool {
        let (path, message) = parts(e);
        let mut problem = Problem {
            path: path.clone(),
            message,
            ..Default::default()
        };
        if let Some(rest) = path.strip_prefix("models.") {
            // A definition that cannot be read: its uses go with it.
            let def = rest.split('.').next().unwrap_or_default().to_string();
            // Said where it was looked through, if it is used.
            let said = |p: &Problem| p.path.starts_with(&format!("models.{def}"));
            if !self.found.iter().any(said) {
                self.found.push(problem);
            }
            let uses: Vec<String> = self
                .file
                .blocks
                .iter()
                .filter(|b| b.model.as_deref() == Some(&def))
                .map(|b| b.name.clone())
                .collect();
            for u in &uses {
                self.drop_named(u);
            }
            return self.file.models.remove(&def).is_some() || !uses.is_empty();
        }
        if path.starts_with("run.") && self.file.run != Default::default() {
            self.file.run = Default::default();
            self.found.push(problem);
            return true;
        }
        let Some((list, k, tail)) = item(&path) else {
            self.found.push(problem);
            return false;
        };
        let place = |k: Option<usize>| match k {
            Some(k) => format!(
                "{list}[{k}]{}",
                &path[path.find(']').map_or(0, |i| i + 1)..]
            ),
            None => String::new(),
        };
        match list {
            "blocks" if k < self.file.blocks.len() => {
                let Some(whole) = self.blocks[k] else {
                    // What was put in does not fit: nothing more is known
                    // of what it feeds.
                    let fed = self.file.connections.iter().find_map(|c| {
                        (c.from == format!("{}.y", self.file.blocks[k].name)).then(|| c.to.clone())
                    });
                    self.drop_block(k);
                    if let Some(to) = fed {
                        self.drop_named(owner(&to));
                    }
                    return true;
                };
                problem.path = place(Some(whole));
                let name = self.file.blocks[k].name.clone();
                let param = tail.strip_prefix("params.").map(str::to_string);
                problem.at = Self::block(&name, param.as_deref());
                self.found.push(problem);
                // A value goes alone: the rest of the block is looked at.
                let removed =
                    param.is_some_and(|p| self.file.blocks[k].params.remove(&p).is_some());
                if !removed {
                    self.drop_block(k);
                }
            }
            "connections" if k < self.file.connections.len() => {
                let c = self.file.connections[k].clone();
                match self.connections[k] {
                    Some(whole) => {
                        problem.path = place(Some(whole));
                        problem.at = At::Wire {
                            from: c.from.clone(),
                            to: c.to.clone(),
                        };
                        self.found.push(problem);
                        self.drop_wire(k);
                    }
                    None => {
                        self.drop_wire(k);
                        self.drop_named(owner(&c.to));
                    }
                }
            }
            "outputs" if k < self.outputs.len() => {
                problem.path = place(Some(self.outputs.remove(k)));
                let from = &self.file.outputs[k].from;
                if let Some((b, p)) = from.split_once('.') {
                    if self.whole.blocks.iter().any(|e| e.name == b) {
                        problem.at = Self::block(b, Some(p));
                    }
                }
                self.file.outputs.remove(k);
                self.found.push(problem);
            }
            "inputs" if k < self.inputs.len() => {
                problem.path = place(Some(self.inputs.remove(k)));
                self.file.inputs.remove(k);
                self.found.push(problem);
            }
            "groups" if k < self.file.groups.len() => {
                // The groups before it stand: those after are not looked at.
                self.file.groups.truncate(k);
                self.found.push(problem);
            }
            _ => {
                self.found.push(problem);
                return false;
            }
        }
        true
    }

    fn drop_named(&mut self, name: &str) {
        if let Some(k) = self.file.blocks.iter().position(|b| b.name == name) {
            self.drop_block(k);
        }
    }

    /// Set a block aside with everything that names it.
    fn drop_block(&mut self, k: usize) {
        self.blocks.remove(k);
        let b = self.file.blocks.remove(k);
        if self.file.blocks.iter().any(|o| o.name == b.name) {
            return; // Another has the name.
        }
        let of = |end: &str| {
            let end = end
                .strip_prefix("probe:")
                .and_then(|r| r.split_once('.'))
                .map_or(end, |(_, signal)| signal);
            owner(end) == b.name
        };
        while let Some(c) = self
            .file
            .connections
            .iter()
            .position(|c| of(&c.from) || of(&c.to))
        {
            self.drop_wire(c);
        }
        while let Some(o) = self.file.outputs.iter().position(|o| of(&o.from)) {
            self.file.outputs.remove(o);
            self.outputs.remove(o);
        }
        for i in &mut self.file.inputs {
            i.to.retain(|t| !of(t));
        }
        while let Some(i) = self.file.inputs.iter().position(|i| i.to.is_empty()) {
            self.file.inputs.remove(i);
            self.inputs.remove(i);
        }
        self.file.groups.retain(|g| !g.blocks.contains(&b.name));
        self.file.run.inputs.retain(|i| !of(&i.set));
    }

    /// Set a wire aside: its input is not looked for, or, on a used model,
    /// fed by something else.
    fn drop_wire(&mut self, k: usize) {
        self.connections.remove(k);
        let c = self.file.connections.remove(k);
        self.feed(&c.to);
    }

    fn feed(&mut self, to: &str) {
        if !self.unfed.insert(to.to_string()) {
            return;
        }
        let Some((u, port)) = to.split_once(['.', '/']) else {
            return;
        };
        let unit = self
            .exposed
            .get(u)
            .and_then(|ports| ports.iter().find(|p| p.name == port))
            .map(|p| p.unit.clone());
        let here = self.file.blocks.iter().any(|b| b.name == u);
        let (Some(unit), true) = (unit, here) else {
            return;
        };
        let name = (1..)
            .map(|k| format!("unfed{k}"))
            .find(|n| {
                let taken = |f: &ModelFile| f.blocks.iter().any(|b| b.name == *n);
                !taken(self.whole) && !taken(&self.file)
            })
            .expect("some name is free");
        self.file.connections.push(ConnectionEntry {
            from: format!("{name}.y"),
            to: to.to_string(),
            agent: false,
        });
        self.connections.push(None);
        self.file.blocks.push(BlockEntry {
            name,
            type_name: INPUT_VALUE.into(),
            settings: (!unit.is_empty())
                .then(|| ("unit".to_string(), unit))
                .into_iter()
                .collect(),
            ..Default::default()
        });
        self.blocks.push(None);
    }
}

/// Give `model`, defined in a file, the other definitions of that file
/// (`outer`) that it uses, and that those use.
fn borrow(model: &mut ModelFile, outer: &BTreeMap<String, serde_json::Value>) {
    let mut wanted: Vec<String> = model
        .blocks
        .iter()
        .filter_map(|b| b.model.clone())
        .collect();
    while let Some(name) = wanted.pop() {
        let (false, Some(v)) = (model.models.contains_key(&name), outer.get(&name)) else {
            continue;
        };
        let blocks = v.get("blocks").and_then(|b| b.as_array());
        wanted.extend(
            blocks
                .into_iter()
                .flatten()
                .filter_map(|b| b.get("model")?.as_str().map(str::to_string)),
        );
        model.models.insert(name, v.clone());
    }
}

/// The block an end of a wire is on: `car` for `car.v` and `car/engine.v`.
fn owner(end: &str) -> &str {
    end.split(['.', '/']).next().unwrap_or(end)
}
