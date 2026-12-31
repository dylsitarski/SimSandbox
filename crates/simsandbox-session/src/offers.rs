//! Offers beside a problem of a model (ADR 0125 point 7): the usual ways to
//! put it right, each one edit a person takes with a button. They are never
//! made unasked. Here too is what the edits made for them do.

use crate::diagram::{apply_in, free_name, Diagram, Edit, Node, NODE_WIDTH};
use crate::edit_use::{level_at, Edited};
use crate::problems::{At, Problem};
use crate::renames::Renames;
use serde_json::Value;
use simsandbox_core::block::{Causality, Shape};
use simsandbox_core::registry::Registry;
use simsandbox_core::units::Unit;
use simsandbox_eq::{convert::CONVERT, input::VALUE, registry::EQUATIONS};
use simsandbox_file::{compose, BlockEntry, MethodEntry, ModelFile, ParamDecl, ParamValue};
use std::collections::BTreeMap;
use std::path::Path;

/// A way to put a problem right.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// What it does, as its button says it.
    pub label: String,
    /// What comes of it, for the hover text.
    pub hint: String,
    /// The edits, in the model the problem is in.
    pub edits: Vec<Edit>,
    /// The block to select then, if the person will want to set it.
    pub select: Option<String>,
}

/// The version running, to tell what an edit removed and what it added.
pub struct Running<'a> {
    pub file: &'a ModelFile,
    /// The used files as it was made with them.
    pub edited: &'a Edited,
    /// What the document's blocks are called in it.
    pub renames: &'a Renames,
}

/// The offers for each of `problems` of `file` (from `folder`), in order.
/// `run` is the version running, if there is one.
pub fn offers(
    file: &ModelFile,
    problems: &[Problem],
    registry: &Registry,
    folder: Option<&Path>,
    run: Option<Running>,
) -> Vec<Vec<Offer>> {
    let mut l = Looking {
        registry,
        folder,
        file,
        run,
        levels: BTreeMap::new(),
        before: BTreeMap::new(),
    };
    problems
        .iter()
        .map(|p| l.of(p).unwrap_or_default())
        .collect()
}

/// A model at some depth, with its diagram.
#[derive(Clone)]
struct Level {
    model: ModelFile,
    d: Diagram,
}

struct Looking<'a> {
    registry: &'a Registry,
    folder: Option<&'a Path>,
    file: &'a ModelFile,
    run: Option<Running<'a>>,
    levels: BTreeMap<Vec<String>, Option<Level>>,
    before: BTreeMap<Vec<String>, Option<Level>>,
}

impl Looking<'_> {
    fn level(&self, top: &ModelFile, path: &[String]) -> Option<Level> {
        let model = match path {
            [] => {
                let mut m = top.clone();
                m.folder = self.folder.map(Path::to_path_buf).or(m.folder);
                m
            }
            _ => level_at(top, self.folder, path).ok()?.0,
        };
        let d = Diagram::new(&model, self.registry);
        Some(Level { model, d })
    }

    /// The block at `path` in the version running.
    fn ran(&mut self, inside: &[String], name: &str) -> Option<Node> {
        let run = self.run.as_ref()?;
        let mut path: Vec<String> = inside.to_vec();
        path.push(name.to_string());
        let then = run.renames.block(&path.join("/"))?;
        let mut path: Vec<String> = then.split('/').map(str::to_string).collect();
        let name = path.pop()?;
        if !self.before.contains_key(&path) {
            let now = compose::edited();
            compose::set_edited(run.edited.clone());
            let level = self.level(run.file, &path);
            compose::set_edited(now);
            self.before.insert(path.clone(), level);
        }
        let l = self.before.get(&path)?.as_ref()?;
        Some(l.d.nodes[l.d.node(&name)?].clone())
    }

    fn of(&mut self, p: &Problem) -> Option<Vec<Offer>> {
        if !self.levels.contains_key(&p.inside) {
            let level = self.level(self.file, &p.inside);
            self.levels.insert(p.inside.clone(), level);
        }
        let l = self.levels.get(&p.inside)?.clone()?;
        let mut out = Vec::new();
        match &p.at {
            At::Model => {}
            At::Wire { from, to } => {
                for (end, side) in [(from, Causality::Output), (to, Causality::Input)] {
                    out.extend(self.moved(&l, &p.inside, end, side));
                }
                out.extend(converted(&l, from, to));
            }
            At::Block {
                name,
                item: Some(item),
            } => {
                let key = format!("{name}.{item}");
                if p.path.contains(&format!(".params.{item}")) {
                    out.extend(self.declared(&l, &p.inside, name, item));
                } else if p.path.contains("outputs[") {
                    out.extend(self.moved(&l, &p.inside, &key, Causality::Output));
                } else {
                    out.extend(fed(&l, name, item));
                }
            }
            At::Block { item: None, .. } => {}
        }
        Some(out)
    }

    /// `end` names a port that is gone: the one new port it can be now.
    fn moved(&mut self, l: &Level, inside: &[String], end: &str, side: Causality) -> Option<Offer> {
        let (n, port) = split(&l.d, end)?;
        let node = &l.d.nodes[n];
        let here = node.ports_on(side);
        let is_value = side == Causality::Input
            && (node.values.iter().any(|v| v.name == port)
                || entry(&l.model, &node.name)?.params.contains_key(port));
        if node.error.is_some() || is_value || here.iter().any(|q| q.name == port) {
            return None;
        }
        let ran = self.ran(inside, &node.name);
        let had = ran
            .as_ref()
            .map(|r| r.ports_on(side))
            .filter(|had| had.iter().any(|q| q.name == port));
        // What it was measured in: as it ran, else as what it is wired to.
        let known = had.and_then(|had| {
            let q = had.iter().find(|q| q.name == port)?;
            Some((unit(&q.unit)?, Some(q.shape)))
        });
        let (was, shape) = known.or_else(|| Some((self.other_end(l, end, side)?, None)))?;
        let fits = here.iter().filter(|q| {
            let new = match had {
                Some(had) => !had.iter().any(|o| o.name == q.name),
                None => !names(&l.model, &node.name, &q.name),
            };
            let wired = l.model.connections.iter().any(|c| {
                side == Causality::Input && {
                    let to = split(&l.d, &c.to);
                    to == Some((n, q.name.as_str()))
                }
            });
            new && !wired
                && unit(&q.unit).is_some_and(|u| u.same_as(&was))
                && shape.is_none_or(|s| s == q.shape)
        });
        let [q] = fits.collect::<Vec<_>>()[..] else {
            return None; // None, or more than one it could be.
        };
        let sep = if end.contains(&format!("{}/{port}", node.name)) {
            '/'
        } else {
            '.'
        };
        Some(Offer {
            label: format!("Use {0}{sep}{1} for {0}{sep}{port}", node.name, q.name),
            hint: format!(
                "Everything that names {}{sep}{port} names {} instead: wires, filters, views, \
                 probes and the model's outputs",
                node.name, q.name
            ),
            edits: vec![Edit::MovePort {
                block: node.name.clone(),
                from: port.to_string(),
                to: q.name.clone(),
            }],
            select: None,
        })
    }

    /// The unit all that is wired to `end` has, on the other side.
    fn other_end(&self, l: &Level, end: &str, side: Causality) -> Option<Unit> {
        let at = split(&l.d, end)?;
        let mut units = l.model.connections.iter().filter_map(|c| {
            let (this, other, far) = match side {
                Causality::Output => (&c.from, &c.to, Causality::Input),
                Causality::Input => (&c.to, &c.from, Causality::Output),
            };
            (split(&l.d, this) == Some(at)).then(|| unit_at(&l.d, other, far))?
        });
        let first = units.next()?;
        units.all(|u| u.same_as(&first)).then_some(first)
    }

    /// The formula of `block`'s parameter names one that is not declared.
    fn declared(
        &mut self,
        l: &Level,
        inside: &[String],
        block: &str,
        param: &str,
    ) -> Option<Offer> {
        let b = entry(&l.model, block)?;
        let Some(ParamValue::Formula(formula)) = b.params.get(param) else {
            return None;
        };
        let ast = simsandbox_expr::parse(formula).ok()?;
        let (name, _) = ast.names().into_iter().find(|(n, _)| {
            !l.model.params.contains_key(n)
                && !simsandbox_expr::is_reserved(n)
                && simsandbox_file::subsystems::valid_name(n)
        })?;
        // The block alone, without the formula: the parameter's own value.
        let mut alone = ModelFile {
            blocks: vec![b.clone()],
            connections: Vec::new(),
            ..l.model.clone()
        };
        alone.outputs.clear();
        alone.inputs.clear();
        alone.groups.clear();
        alone.controls = Default::default();
        alone.run = Default::default();
        alone.blocks[0].params.remove(param);
        let measured = |n: &Node| {
            let v = n.values.iter().find(|v| v.name == param)?;
            Some((v.value, v.unit.clone()))
        };
        let own = measured(Diagram::new(&alone, self.registry).nodes.first()?);
        let of_param = own
            .as_ref()
            .map(|(_, u)| u.clone())
            .filter(|u| !u.is_empty());
        let same = formula.trim() == name;
        let (value, unit) = if same {
            // The formula is the name: the value the parameter had.
            let ran = self.ran(inside, block).and_then(|n| measured(&n));
            let had = ran.filter(|(_, u)| own.as_ref().is_none_or(|(_, o)| o == u));
            had.or(own).unwrap_or((1.0, String::new()))
        } else {
            // Measured as the parameter if the formula then balances.
            alone.blocks[0] = b.clone();
            let balances = |u: &String| {
                let mut m = alone.clone();
                m.params.insert(name.clone(), decl(1.0, u));
                let at = format!("blocks[0].params.{param}");
                !crate::problems::problems(&m, self.registry, m.folder.as_deref())
                    .iter()
                    .any(|p| p.path.starts_with(&at) && !p.message.contains("unknown name"))
            };
            (1.0, of_param.filter(balances).unwrap_or_default())
        };
        let shown = crate::diagram_paint::format_number(value);
        let measure = match unit.as_str() {
            "" => String::new(),
            u => format!(" [{u}]"),
        };
        Some(Offer {
            label: format!("Declare {name}{measure} = {shown}"),
            hint: "A parameter of this model, which formulas can read; its value is set in \
                   Definitions"
                .into(),
            edits: vec![Edit::DeclareParam { name, value, unit }],
            select: None,
        })
    }
}

fn decl(value: f64, unit: &str) -> ParamDecl {
    ParamDecl {
        value,
        unit: unit.to_string(),
        description: String::new(),
        range: None,
    }
}

fn entry<'a>(model: &'a ModelFile, name: &str) -> Option<&'a BlockEntry> {
    model.blocks.iter().find(|b| b.name == name)
}

fn unit(text: &str) -> Option<Unit> {
    Unit::parse(text).ok()
}

/// The node and the port `end` names: `a.x`, `car/v`, `probe:p.a.x`, and
/// `a.x` for one element of it, `a.x[2]`.
fn split<'a>(d: &Diagram, end: &'a str) -> Option<(usize, &'a str)> {
    let end = end
        .strip_prefix("probe:")
        .and_then(|r| r.split_once('.'))
        .map_or(end, |(_, signal)| signal);
    let (b, port) = end.split_once(['.', '/'])?;
    Some((d.node(b)?, port.split('[').next().unwrap_or(port)))
}

/// The unit at an end of a wire, a port's or a driven value's.
fn unit_at(d: &Diagram, end: &str, side: Causality) -> Option<Unit> {
    let (n, port) = split(d, end)?;
    let n = &d.nodes[n];
    let of_port = n.ports_on(side).iter().find(|p| p.name == port);
    let text = match of_port {
        Some(p) => &p.unit,
        None if side == Causality::Input => &n.values.iter().find(|v| v.name == port)?.unit,
        None => return None,
    };
    unit(text)
}

/// The wire's ends measure the same in different units: a conversion, or
/// the reading block's input in the other unit.
fn converted(l: &Level, from: &str, to: &str) -> Vec<Offer> {
    let (Some(a), Some(b)) = (
        unit_at(&l.d, from, Causality::Output),
        unit_at(&l.d, to, Causality::Input),
    ) else {
        return Vec::new();
    };
    if !a.compatible(&b) || a.same_as(&b) || from.starts_with("probe:") {
        return Vec::new();
    }
    let shape = |end: &str, side: Causality| {
        let (n, port) = split(&l.d, end)?;
        let ports = l.d.nodes[n].ports_on(side);
        ports.iter().find(|p| p.name == port).map(|p| p.shape)
    };
    let scalar = shape(from, Causality::Output) == Some(Shape::Scalar)
        && shape(to, Causality::Input).is_none_or(|s| s == Shape::Scalar);
    // Dimensionless is written as `1`.
    let text = |u: &Unit| match u.to_string() {
        t if t.is_empty() => "1".to_string(),
        t => t,
    };
    let (a, b) = (text(&a), text(&b));
    let mut out = Vec::new();
    if scalar {
        out.push(Offer {
            label: format!("Convert {a} to {b}"),
            hint: format!("Put a units.convert block in the wire {from} -> {to}"),
            edits: vec![Edit::Convert {
                from: from.to_string(),
                to: to.to_string(),
                units: [a.clone(), b],
            }],
            select: None,
        });
    }
    out.extend(measured_in(l, to, &a));
    out
}

/// The typed equations at `to` with that input declared in `unit`, if they
/// still balance and no default is written in the unit before.
fn measured_in(l: &Level, to: &str, text: &str) -> Option<Offer> {
    let (n, port) = split(&l.d, to)?;
    let b = entry(&l.model, &l.d.nodes[n].name).filter(|b| b.type_name == EQUATIONS)?;
    let k = crate::diagram::declaring_line(&b.equations, "input", port)?;
    let line = &b.equations[k];
    let (code, note) = match line.find('#') {
        Some(i) => line.split_at(i),
        None => (line.as_str(), ""),
    };
    if code.contains('=') {
        return None;
    }
    // The unit is the last bracket, apart from the name's axes.
    let head = match code.rfind(" [") {
        Some(i) => &code[..i],
        None => code.trim_end(),
    };
    let mut equations = b.equations.clone();
    equations[k] = format!("{head} [{text}]");
    if !note.is_empty() {
        equations[k] += &format!("  {note}");
    }
    let set = simsandbox_core::reading::in_folder(l.model.folder.as_deref(), || {
        simsandbox_eq::EquationSet::parse(&b.name, &equations).ok()
    })?;
    let now = simsandbox_eq::OdeSystem::spec(&set);
    let is = now.inputs().find(|p| p.name == port)?.unit;
    if !is.same_as(&unit(text)?) {
        return None;
    }
    Some(Offer {
        label: format!("Take {}.{port} in {text}", b.name),
        hint: format!("Change the unit of that input in {}'s equations", b.name),
        edits: vec![Edit::SetEquations {
            block: b.name.clone(),
            equations,
        }],
        select: None,
    })
}

/// An input nothing is wired to: a value of its own.
fn fed(l: &Level, block: &str, port: &str) -> Option<Offer> {
    let n = l.d.node(block)?;
    let q = l.d.nodes[n].inputs.iter().find(|q| q.name == port)?;
    let wired = l
        .model
        .connections
        .iter()
        .any(|c| split(&l.d, &c.to) == Some((n, port)));
    if wired || q.shape != Shape::Scalar || unit(&q.unit).is_none() {
        return None;
    }
    let taken = |n: &str| entry(&l.model, n).is_some();
    let name = match port {
        p if simsandbox_file::subsystems::valid_name(p) && !taken(p) => p.to_string(),
        _ => free_name("value", taken),
    };
    Some(Offer {
        label: format!("Give {block}.{port} a value"),
        hint: format!("Add the input block {name}, wired to it: 0 until you set it"),
        edits: vec![Edit::Feed {
            to: format!("{block}.{port}"),
            name: name.clone(),
            unit: q.unit.clone(),
        }],
        select: Some(name),
    })
}

/// `s` with each `old` that stands alone, or after a probe's name
/// (`probe:P.old`), replaced by `new`.
fn swap(s: &str, old: &str, new: &str) -> String {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '/');
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
        if end == 0 {
            let c = rest.chars().next().expect("not empty");
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let word = &rest[..end];
        let probe = match word.split_once('.') {
            Some((p, _)) if out.ends_with("probe:") => p.len() + 1,
            _ => 0,
        };
        out.push_str(&word[..probe]);
        out.push_str(if &word[probe..] == old {
            new
        } else {
            &word[probe..]
        });
        rest = &rest[end..];
    }
    out
}

fn swap_in(v: &mut Value, old: &str, new: &str) {
    match v {
        Value::String(s) => *s = swap(s, old, new),
        Value::Array(a) => a.iter_mut().for_each(|x| swap_in(x, old, new)),
        Value::Object(map) => {
            for (k, mut x) in std::mem::take(map) {
                swap_in(&mut x, old, new);
                map.insert(swap(&k, old, new), x);
            }
        }
        _ => {}
    }
}

/// In the file `v`, what names `block`'s port `from`, outside its blocks and
/// the models defined in it, names `to`.
fn rename_port(v: &mut Value, block: &str, from: &str, to: &str) {
    for (key, v) in v.as_object_mut().into_iter().flatten() {
        if !matches!(key.as_str(), "blocks" | "models" | "plugins" | "format") {
            // A used model's port is named either way.
            for sep in ['.', '/'] {
                let name = |p: &str| format!("{block}{sep}{p}");
                swap_in(v, &name(from), &name(to));
            }
        }
    }
}

/// Whether anything names `block`'s port `port`.
fn names(file: &ModelFile, block: &str, port: &str) -> bool {
    let Ok(before) = serde_json::from_str::<Value>(&file.to_json()) else {
        return false;
    };
    let mut after = before.clone();
    rename_port(&mut after, block, port, "?");
    after != before
}

/// [`Edit::MovePort`].
pub(crate) fn move_port(
    file: &mut ModelFile,
    block: &str,
    from: &str,
    to: &str,
) -> Result<String, String> {
    if entry(file, block).is_none() {
        return Err(format!("no block '{block}'"));
    }
    let mut v: Value = serde_json::from_str(&file.to_json()).map_err(|e| e.to_string())?;
    rename_port(&mut v, block, from, to);
    let mut now = ModelFile::as_written(&v.to_string()).map_err(|e| e.to_string())?;
    now.folder.clone_from(&file.folder);
    *file = now;
    let b = file.blocks.iter_mut().find(|b| b.name == block);
    for shown in b.into_iter().flat_map(|b| &mut b.show) {
        if shown == from {
            *shown = to.to_string();
        }
    }
    Ok(format!(
        "What named {block}'s port {from} names {to} instead"
    ))
}

/// The gap to a block added beside another.
const BESIDE: f64 = 60.0;

/// A place at `p`, or below what stands there.
fn free_place(d: &Diagram, mut p: [f64; 2]) -> [f64; 2] {
    while let Some(y) = d.nodes.iter().find_map(|n| {
        let on = (n.at[0] - p[0]).abs() < NODE_WIDTH
            && n.at[1] < p[1] + 80.0
            && p[1] < n.at[1] + n.height();
        on.then(|| n.at[1] + n.height() + 20.0)
    }) {
        p[1] = y;
    }
    p
}

/// A wire's end as [`Edit::Connect`] names it.
fn drawn(end: &str) -> String {
    end.replacen('/', ".", 1)
}

fn connect(
    file: &mut ModelFile,
    registry: &Registry,
    from: String,
    to: String,
) -> Result<String, String> {
    let wire = Edit::Connect { from, to };
    apply_in(file, &Default::default(), registry, &wire)
}

/// [`Edit::Convert`].
pub(crate) fn convert(
    file: &mut ModelFile,
    registry: &Registry,
    (from, to): (&str, &str),
    [a, b]: &[String; 2],
) -> Result<String, String> {
    let wire = |c: &simsandbox_file::ConnectionEntry| c.from == from && c.to == to;
    if !file.connections.iter().any(wire) {
        return Err(format!("no wire {from} -> {to}"));
    }
    let mut changed = file.clone();
    let mut d = Diagram::new(file, registry);
    let place = |d: &Diagram, end: &str| {
        let n = &d.nodes[split(d, end)?.0];
        n.placed.then_some(n.at)
    };
    // Between them, what is right of there making room.
    if let (Some(p), Some(q)) = (place(&d, from), place(&d, to)) {
        let more = p[0] + 2.0 * (NODE_WIDTH + BESIDE) - q[0];
        if more > 0.0 && q[0] >= p[0] + NODE_WIDTH {
            for at in changed.blocks.iter_mut().filter_map(|b| b.canvas.as_mut()) {
                if at[0] >= q[0] {
                    at[0] += more;
                }
            }
            d = Diagram::new(&changed, registry);
        }
    }
    let canvas = place(&d, from)
        .zip(place(&d, to))
        .map(|(p, q)| free_place(&d, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]));
    let name = free_name("convert", |n| entry(file, n).is_some());
    changed.connections.retain(|c| !wire(c));
    changed.blocks.push(BlockEntry {
        name: name.clone(),
        type_name: CONVERT.into(),
        method: MethodEntry {
            name: simsandbox_eq::convert::EXACT.into(),
            ..Default::default()
        },
        settings: [("from".into(), a.clone()), ("to".into(), b.clone())].into(),
        canvas,
        ..Default::default()
    });
    connect(&mut changed, registry, drawn(from), format!("{name}.u"))?;
    connect(&mut changed, registry, format!("{name}.y"), drawn(to))?;
    *file = changed;
    Ok(format!("Converted {from} from {a} to {b} for {to}"))
}

/// [`Edit::Feed`].
pub(crate) fn feed(
    file: &mut ModelFile,
    registry: &Registry,
    to: &str,
    name: &str,
    unit: &str,
) -> Result<String, String> {
    if entry(file, name).is_some() {
        return Err(format!("there is a block '{name}' already"));
    }
    let d = Diagram::new(file, registry);
    let n = split(&d, to).map(|(n, _)| &d.nodes[n]);
    let canvas = n
        .filter(|n| n.placed)
        .map(|n| free_place(&d, [n.at[0] - NODE_WIDTH - BESIDE, n.at[1]]));
    let mut changed = file.clone();
    changed.blocks.push(BlockEntry {
        name: name.to_string(),
        type_name: VALUE.into(),
        method: MethodEntry {
            name: simsandbox_eq::input::HELD.into(),
            ..Default::default()
        },
        settings: (!unit.is_empty())
            .then(|| ("unit".to_string(), unit.to_string()))
            .into_iter()
            .collect(),
        canvas,
        ..Default::default()
    });
    connect(&mut changed, registry, format!("{name}.y"), to.to_string())?;
    *file = changed;
    Ok(format!("{to} has a value, {name}"))
}
