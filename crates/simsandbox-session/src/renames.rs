//! What blocks and states were called before an edit (ADR 0125 point 4), so
//! that a run going on through it keeps the value of one that is only
//! called otherwise now. Found by comparing the model before and after
//! each edit: something gone and something new, the same but for the name.

use crate::undo::written_at;
use simsandbox_file::{BlockEntry, ModelFile};
use std::collections::{BTreeMap, BTreeSet};

/// The renames of the edits made since a run took its model, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Renames(Vec<Step>);

/// Those of one edit, each from the name now to the one before.
#[derive(Debug, Clone, Default, PartialEq)]
struct Step {
    /// By path: a block, or a use, whose blocks go with it.
    blocks: BTreeMap<String, String>,
    /// By block, by the names now.
    states: BTreeMap<String, BTreeMap<String, String>>,
}

impl Renames {
    /// Add the renames an edit made of `before` into `after`.
    pub fn follow(&mut self, before: &ModelFile, after: &ModelFile) {
        let mut step = Step::default();
        between(&before.blocks, &after.blocks, "", &mut step);
        if step != Step::default() {
            self.0.push(step);
        }
    }

    /// What block `now` (by path, `car1/body`) was called at first; `None`
    /// for a new one that took the name of one renamed.
    pub fn block(&self, now: &str) -> Option<String> {
        let mut name = now.to_string();
        for s in self.0.iter().rev() {
            name = s.block(&name)?;
        }
        Some(name)
    }

    /// The key now, in `file`, of a value that was called `key` at first.
    pub fn key_now(&self, file: &ModelFile, key: &str) -> Option<String> {
        let Some((block, rest)) = written_at(key) else {
            return Some(key.to_string());
        };
        let is = |b: &&BlockEntry| self.block(&b.name).as_deref() == Some(block);
        let b = file.blocks.iter().find(is)?;
        Some(format!(
            "{}{}{rest}",
            b.name,
            &key[block.len()..=block.len()]
        ))
    }

    /// What `state` of block `now` was called at first.
    pub fn state(&self, now: &str, state: &str) -> String {
        let (mut block, mut state) = (now.to_string(), state.to_string());
        for s in self.0.iter().rev() {
            if let Some(was) = s.states.get(&block).and_then(|m| m.get(&state)) {
                state.clone_from(was);
            }
            match s.block(&block) {
                Some(b) => block = b,
                None => break,
            }
        }
        state
    }
}

impl Step {
    fn block(&self, now: &str) -> Option<String> {
        // The longest part of the path that was renamed.
        let mut end = now.len();
        loop {
            let (head, tail) = now.split_at(end);
            if let Some(was) = self.blocks.get(head) {
                return Some(format!("{was}{tail}"));
            }
            if self.blocks.values().any(|was| was == head) {
                return None;
            }
            match head.rfind('/') {
                Some(k) => end = k,
                None => return Some(now.to_string()),
            }
        }
    }
}

/// A block's definition without its name, its place, what is said of it
/// and the values it is given.
pub(crate) fn form(b: &BlockEntry) -> BlockEntry {
    BlockEntry {
        name: String::new(),
        canvas: None,
        agent: false,
        notes: Default::default(),
        show: Vec::new(),
        start: None,
        starts: Default::default(),
        params: Default::default(),
        ..b.clone()
    }
}

/// Which of `gone` each of `fresh` was, by place: the only one of the same
/// definition and values, or of the same definition.
pub(crate) fn matches(gone: &[&BlockEntry], fresh: &[&BlockEntry]) -> Vec<(usize, usize)> {
    let forms = |v: &[&BlockEntry]| -> Vec<BlockEntry> { v.iter().map(|b| form(b)).collect() };
    let (g, f) = (forms(gone), forms(fresh));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for values in [true, false] {
        let fits =
            |i: usize, j: usize| g[i] == f[j] && (!values || gone[i].params == fresh[j].params);
        let left: Vec<usize> = (0..g.len())
            .filter(|i| !pairs.iter().any(|p| p.0 == *i))
            .collect();
        let right: Vec<usize> = (0..f.len())
            .filter(|j| !pairs.iter().any(|p| p.1 == *j))
            .collect();
        for &i in &left {
            let mut to = right.iter().filter(|&&j| fits(i, j));
            if let (Some(&j), None) = (to.next(), to.next()) {
                if left.iter().filter(|&&k| fits(k, j)).count() == 1 {
                    pairs.push((i, j));
                }
            }
        }
    }
    pairs
}

fn between(before: &[BlockEntry], after: &[BlockEntry], at: &str, step: &mut Step) {
    let named = |v: &[BlockEntry], n: &str| v.iter().any(|b| b.name == n);
    let gone: Vec<&BlockEntry> = before.iter().filter(|b| !named(after, &b.name)).collect();
    let fresh: Vec<&BlockEntry> = after.iter().filter(|b| !named(before, &b.name)).collect();
    let pairs = matches(&gone, &fresh);
    for &(i, j) in &pairs {
        step.blocks.insert(
            format!("{at}{}", fresh[j].name),
            format!("{at}{}", gone[i].name),
        );
    }
    // Blocks that stay: their states, and what a use holds.
    for b in after {
        let Some(a) = before.iter().find(|a| a.name == b.name) else {
            continue;
        };
        let path = format!("{at}{}", b.name);
        if let (Some(x), Some(y)) = (&a.resolved, &b.resolved) {
            if x != y {
                between(&x.blocks, &y.blocks, &format!("{path}/"), step);
            }
        }
        if a.type_name == b.type_name && a.equations != b.equations {
            let renamed = states_between(&a.equations, &b.equations);
            if !renamed.is_empty() {
                step.states.insert(path, renamed);
            }
        }
    }
}

/// The names of the states of typed equations, in order; none if they
/// cannot be read.
fn states(equations: &[String]) -> Vec<String> {
    let Ok(set) = simsandbox_eq::EquationSet::parse("block", equations) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for s in &simsandbox_eq::OdeSystem::spec(&set).states {
        let base = s.split_once('[').map_or(s.as_str(), |(b, _)| b);
        if out.last().is_none_or(|l| l != base) {
            out.push(base.to_string());
        }
    }
    out
}

/// States of `before` called otherwise in `after`, by the new name: where
/// putting the new names for the old gives the same equations.
fn states_between(before: &[String], after: &[String]) -> BTreeMap<String, String> {
    let (old, new) = (states(before), states(after));
    let set = |v: &[String]| v.iter().cloned().collect::<BTreeSet<String>>();
    let (had, has) = (set(&old), set(&new));
    let gone: Vec<&String> = old.iter().filter(|s| !has.contains(*s)).collect();
    let fresh: Vec<&String> = new.iter().filter(|s| !had.contains(*s)).collect();
    if gone.is_empty() || gone.len() != fresh.len() {
        return BTreeMap::new();
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (g, f) in gone.iter().zip(&fresh) {
        names.insert(g.to_string(), f.to_string());
        // Its rate and its starting value.
        names.insert(format!("d{g}"), format!("d{f}"));
        names.insert(format!("{g}0"), format!("{f}0"));
    }
    let put = |line: &String| -> Vec<String> {
        words(line)
            .into_iter()
            .map(|w| names.get(&w).cloned().unwrap_or(w))
            .collect()
    };
    let same =
        before.len() == after.len() && before.iter().map(put).eq(after.iter().map(|l| words(l)));
    if !same {
        return BTreeMap::new();
    }
    fresh
        .iter()
        .zip(&gone)
        .map(|(f, g)| (f.to_string(), g.to_string()))
        .collect()
}

/// A line's names, numbers and signs, without its spaces.
fn words(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut inside = false;
    for c in line.chars() {
        let word = c.is_alphanumeric() || c == '_';
        match out.last_mut().filter(|_| word && inside) {
            Some(w) => w.push(c),
            None if c.is_whitespace() => {}
            None => out.push(c.to_string()),
        }
        inside = word;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(blocks: &[(&str, &[&str])]) -> ModelFile {
        let blocks: Vec<serde_json::Value> = blocks
            .iter()
            .map(|(name, eq)| {
                serde_json::json!({"name": name, "type": "eq.equations", "equations": eq})
            })
            .collect();
        let text = serde_json::json!({"format": 1, "blocks": blocks}).to_string();
        ModelFile::as_written(&text).unwrap()
    }

    #[test]
    fn a_renamed_block_and_state_are_followed_through_several_edits() {
        let x: &[&str] = &["param k = 1", "state x = 2", "dx/dt = -k*x"];
        let a = model(&[("a", x), ("other", &["state y", "dy/dt = 1"])]);
        let b = model(&[("b", x), ("other", &["state y", "dy/dt = 1"])]);
        // Its state renamed, and then the block again.
        let r: &[&str] = &["param k = 1", "state r = 2", "dr/dt = -k * r"];
        let c = model(&[("b", r), ("other", &["state y", "dy/dt = 1"])]);
        let d = model(&[("d", r), ("other", &["state y", "dy/dt = 1"]), ("a", x)]);
        let mut names = Renames::default();
        for (from, to) in [(&a, &b), (&b, &c), (&c, &d)] {
            names.follow(from, to);
        }
        assert_eq!(names.block("d").as_deref(), Some("a"));
        assert_eq!(names.state("d", "r"), "x");
        assert_eq!(names.block("other").as_deref(), Some("other"));
        assert_eq!(names.block("a"), None, "a new block of an old name");
        assert_eq!(names.block("d/inner").as_deref(), Some("a/inner"));
    }

    #[test]
    fn what_changed_otherwise_too_is_not_a_rename() {
        let a = model(&[("a", &["state x", "dx/dt = -x"])]);
        let mut names = Renames::default();
        names.follow(&a, &model(&[("b", &["state x", "dx/dt = -2*x"])]));
        names.follow(&a, &model(&[("a", &["state r", "dr/dt = -2*r"])]));
        // Two that could be it.
        names.follow(
            &a,
            &model(&[
                ("b", &["state x", "dx/dt = -x"]),
                ("c", &["state x", "dx/dt = -x"]),
            ]),
        );
        assert_eq!(names, Renames::default());
    }
}
