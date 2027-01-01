//! What a plugin's block may not do and its manifest cannot show (ADR
//! 0123 points 3 and 5): remember more than its state, and read an input
//! at an instant, or the time, against what it says. Found by running it, so
//! what is not met in these few steps is not found.

use crate::process::carried;
use simsandbox_core::block::{Block, Causality, StepContext, StepIo};
use simsandbox_core::random;
use simsandbox_core::registry::{BlockConfig, Registry};

const STARTS_FROM_INPUT: &str = "its init leaves a state NaN, not a number: inputs are not \
     known yet in init and read as NaN; start from a parameter with \"role\": \"start\"";
const IF_INIT: &str = "if its init uses an input, which is not known yet and reads as NaN, \
     start from a parameter with \"role\": \"start\" instead";

/// How many steps are repeated.
const STEPS: u64 = 20;

/// Values to try a block with.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub params: Vec<f64>,
    pub inputs: Vec<f64>,
    pub dt: f64,
}

/// A block with its values, as the kernel holds them.
struct Held<'a> {
    block: Box<dyn Block>,
    trial: &'a Trial,
    x: Vec<f64>,
    y: Vec<f64>,
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|v| v.to_bits()).collect()
}

impl<'a> Held<'a> {
    fn new(r: &Registry, name: &str, c: &BlockConfig, trial: &'a Trial) -> Result<Self, String> {
        // Of its own: a program that another block used before it could
        // remember that one.
        let block = crate::process::fresh(|| r.build(name, name, c)).map_err(|e| e.to_string())?;
        let spec = block.spec();
        let (x, y) = (vec![0.0; spec.states.len()], vec![0.0; spec.output_len()]);
        let mut h = Self { block, trial, x, y };
        h.init()?;
        Ok(h)
    }

    fn init(&mut self) -> Result<(), String> {
        self.block
            .init(&self.trial.params, &mut self.x)
            .map_err(|e| e.to_string())
    }

    /// Inputs that change from step to step, so what depends on earlier
    /// ones shows.
    fn inputs(&self, k: u64) -> Vec<f64> {
        let by = 1.0 + 0.01 * k as f64;
        self.trial.inputs.iter().map(|u| u * by).collect()
    }

    fn step(&mut self, k: u64) -> Result<(), String> {
        let context = StepContext {
            t: k as f64 * self.trial.dt,
            dt: self.trial.dt,
            step: k,
            seed: random::stream(1, "check"),
        };
        let inputs = self.inputs(k);
        let io = StepIo {
            params: &self.trial.params,
            inputs: &inputs,
            state: &mut self.x,
            outputs: &mut self.y,
            tables: &mut [],
            population_inputs: &[],
            population_outputs: &mut [],
        };
        self.block.do_step(context, io).map_err(|e| e.to_string())
    }

    fn outputs(&mut self, t: f64, inputs: &[f64]) -> Result<Vec<f64>, String> {
        let io = StepIo {
            params: &self.trial.params,
            inputs,
            state: &mut self.x,
            outputs: &mut self.y,
            tables: &mut [],
            population_inputs: &[],
            population_outputs: &mut [],
        };
        self.block
            .compute_outputs(t, io)
            .map_err(|e| e.to_string())?;
        Ok(self.y.clone())
    }

    /// Its state and outputs, bit for bit.
    fn bits(&self) -> (Vec<u64>, Vec<u64>) {
        (bits(&self.x), bits(&self.y))
    }
}

/// What the type `name` does that it may not, tried with each of `trials`
/// until one runs. `Err`: none did, and why, so nothing could be checked.
pub fn problems(
    r: &Registry,
    name: &str,
    c: &BlockConfig,
    trials: &[Trial],
) -> Result<Vec<String>, String> {
    let mut why = String::from("no values to try it with");
    for t in trials {
        match tried(r, name, c, t) {
            Ok(found) => return Ok(found),
            Err(e) => why = e,
        }
    }
    Err(why)
}

fn tried(r: &Registry, name: &str, c: &BlockConfig, trial: &Trial) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut a = Held::new(r, name, c, trial)?;
    let saved = a.block.as_memory().is_some();
    let start = a.bits().0;
    if a.x.iter().any(|x| x.is_nan()) {
        return Ok(vec![STARTS_FROM_INPUT.into()]);
    }
    let mut before = Vec::new();
    let mut after = Vec::new();
    for k in 0..STEPS {
        let memory = match a.block.as_memory() {
            // What a program of its own starts from.
            Some(m) => Some(carried(&m.save().map_err(|e| e.to_string())?)?),
            None => None,
        };
        before.push((a.x.clone(), memory));
        a.step(k)?;
        after.push(a.bits());
        // Its memory may have taken an input's NaN as it started.
        if a.x.iter().chain(&a.y).any(|v| v.is_nan()) {
            return Ok(vec![format!(
                "step {} gives NaN, not a number; {IF_INIT}",
                k + 1
            )]);
        }
    }
    // Each step again, by a copy that has seen none before it: it knows
    // only what the kernel saves.
    // Some of them, for a program: each copy is one started.
    let program = !a.block.spec().programs.is_empty();
    let some = |k: &usize| !program || [0, 1, STEPS as usize - 1].contains(k);
    let first = (0..STEPS as usize).filter(some).find_map(|k| {
        let again = || -> Result<_, String> {
            let mut b = Held::new(r, name, c, trial)?;
            b.x.clone_from(&before[k].0);
            if let (Some(m), Some(bytes)) = (b.block.as_memory(), &before[k].1) {
                m.restore(bytes).map_err(|e| e.to_string())?;
            }
            b.step(k as u64)?;
            Ok(b.bits())
        };
        match again() {
            Ok(b) if b == after[k] => None,
            Ok(_) => Some((k, "gives other numbers".to_string())),
            Err(e) => Some((k, format!("fails ({e})"))),
        }
    });
    if let Some((k, what)) = first {
        found.push(format!(
            "it remembers more than {}: step {} repeated in a fresh copy {what}; {}",
            if saved { "its memory" } else { "its states" },
            k + 1,
            if saved && program {
                "what its save gives must be all it keeps, and given the same calls it must do \
                 the same"
            } else if saved {
                "keep it in the module's memory, not in its globals"
            } else if program {
                "make it a state, or say \"memory\": \"saved\" or \"replayed\""
            } else {
                "make it a state, or say \"memory\": \"saved\""
            }
        ));
    }
    // A restart is a fresh start.
    a.init()?;
    if a.bits().0 != start {
        found.push(
            "it does not start again as it first did: its init depends on what ran before".into(),
        );
    }
    found.extend(unlisted(&mut a)?);
    Ok(found)
}

/// The outputs that change with an input they do not list, or with the
/// time though they are said not to.
fn unlisted(h: &mut Held) -> Result<Vec<String>, String> {
    let spec = h.block.spec().clone();
    let u = h.inputs(0);
    let was = h.outputs(0.0, &u)?;
    let mut found = Vec::new();
    // Said not to read the time (ADR 0124): the same at any other.
    if spec.reads_time == Some(false) {
        for t in [0.7 * h.trial.dt, 1.0, 1234.5] {
            if h.outputs(t, &u).is_ok_and(|y| bits(&y) != bits(&was)) {
                found.push(
                    "its outputs change with the time, which \"reads_time\": false says they \
                     do not"
                        .into(),
                );
                break;
            }
        }
    }
    let mut at = 0;
    for i in spec
        .ports
        .iter()
        .filter(|p| p.causality == Causality::Input)
    {
        let n = i.shape.len();
        let mut other = u.clone();
        for v in &mut other[at..at + n] {
            *v = *v * 1.5 + 0.25;
        }
        at += n;
        // Not a value it takes: nothing is learnt.
        let Ok(now) = h.outputs(0.0, &other) else {
            continue;
        };
        let mut from = 0;
        for o in spec
            .ports
            .iter()
            .filter(|p| p.causality == Causality::Output)
        {
            let place = from..from + o.shape.len();
            from = place.end;
            if bits(&was[place.clone()]) != bits(&now[place]) && !o.feedthrough.contains(&i.name) {
                found.push(format!(
                    "its output {} changes at once with its input {}, which it does not list: \
                     add \"reads\": [\"{}\"] to {}",
                    o.name, i.name, i.name, o.name
                ));
            }
        }
    }
    Ok(found)
}
