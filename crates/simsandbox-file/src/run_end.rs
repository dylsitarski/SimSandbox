//! Where a run ended whose replay may end elsewhere (ADR 0126 point 6):
//! its level, what it was made on, and each single-number output then, so
//! that a replay can say how far from it it ends.

use crate::run_from::Number;
use serde::{Deserialize, Serialize};
use simsandbox_core::block::Exactness;
use std::collections::BTreeMap;

/// The level of a model that is not exact (ADR 0082).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Bit for bit, on the machine that recorded it.
    Here,
    Approximate,
}

impl Level {
    /// The level, unless it is exact.
    pub fn of(e: Exactness) -> Option<Self> {
        match e {
            Exactness::Exact => None,
            Exactness::ExactHere => Some(Self::Here),
            Exactness::Approximate => Some(Self::Approximate),
        }
    }
}

/// Where a run ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunEnd {
    pub exactness: Level,
    /// The system and the processor's kind, as Rust names them: `linux`,
    /// `x86_64`.
    pub system: String,
    pub processor: String,
    /// By plugin, its name and version: what its program said it runs, by
    /// name, in which version.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, BTreeMap<String, String>>,
    pub t: f64,
    /// Each single-number output then, as `block.output`.
    pub outputs: BTreeMap<String, Number>,
}

/// How a replay's end compares with the recorded one.
#[derive(Debug, Clone, PartialEq)]
pub struct Compared {
    pub text: String,
    /// Every output ended at the recorded value, bit for bit.
    pub same: bool,
}

fn shown(v: f64) -> String {
    format!("{v:?}")
}

/// A time, without what adding up steps did to its last digits.
fn time(t: f64) -> f64 {
    format!("{t:.9e}").parse().unwrap_or(t)
}

impl RunEnd {
    /// A problem, in words, if it cannot be a run's.
    pub fn problem(&self) -> Option<String> {
        (!(self.t.is_finite() && self.t >= 0.0)).then(|| "t: 0 or more".into())
    }

    /// What it was made on, as against `now`; empty if on the same.
    fn elsewhere(&self, now: &Self) -> String {
        let on = |e: &Self| format!("{} {}", e.system, e.processor);
        let mut then = Vec::new();
        if on(self) != on(now) {
            then.push(format!("on {}, now {}", on(self), on(now)));
        }
        for (plugin, runs) in &self.programs {
            let Some(here) = now.programs.get(plugin) else {
                continue;
            };
            let names: std::collections::BTreeSet<&String> =
                runs.keys().chain(here.keys()).collect();
            for n in names {
                let v = |r: &BTreeMap<String, String>| r.get(n).map_or("none", |v| v).to_string();
                if v(runs) != v(here) {
                    then.push(format!("with {n} {}, now {}", v(runs), v(here)));
                }
            }
        }
        match then.is_empty() {
            true => String::new(),
            false => format!(". It was recorded {}", then.join("; ")),
        }
    }

    /// How far `now`, a replay's end at the same time, is from it.
    pub fn compare(&self, now: &Self) -> Compared {
        let at = time(self.t);
        let both: Vec<(&String, f64, f64)> = (self.outputs.iter())
            .filter_map(|(n, v)| Some((n, v.0, now.outputs.get(n)?.0)))
            .collect();
        if both.is_empty() {
            return Compared {
                text: format!("the replay at t = {at} has none of the outputs recorded"),
                same: false,
            };
        }
        let same = |a: f64, b: f64| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
        // Relative, as they are of different kinds.
        let far = |a: f64, b: f64| match (a - b).abs() / a.abs().max(b.abs()) {
            _ if same(a, b) || a == b => 0.0,
            d if d.is_nan() => f64::INFINITY,
            d => d,
        };
        let other: Vec<_> = both.iter().filter(|(_, a, b)| !same(*a, *b)).collect();
        let most = other
            .iter()
            .max_by(|(_, a, b), (_, c, d)| far(*a, *b).total_cmp(&far(*c, *d)));
        let elsewhere = self.elsewhere(now);
        let Some((name, was, is)) = most else {
            return Compared {
                text: format!(
                    "the replay ended at the recorded values at t = {at}, bit for bit{elsewhere}"
                ),
                same: true,
            };
        };
        let n = both.len();
        Compared {
            text: format!(
                "the replay ended at other values than recorded at t = {at}, in {} of {n} output{}; \
                 furthest off is {name}: {} recorded, {} now, a relative difference of {:.1e}{elsewhere}",
                other.len(),
                if n == 1 { "" } else { "s" },
                shown(*was),
                shown(*is),
                far(*was, *is),
            ),
            same: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(outputs: &[(&str, f64)]) -> RunEnd {
        RunEnd {
            exactness: Level::Here,
            system: "linux".into(),
            processor: "x86_64".into(),
            programs: BTreeMap::from([(
                "rod 1".to_string(),
                BTreeMap::from([("numpy".to_string(), "2.5".to_string())]),
            )]),
            t: 2.0,
            outputs: (outputs.iter())
                .map(|(n, v)| (n.to_string(), Number(*v)))
                .collect(),
        }
    }

    #[test]
    fn it_says_how_far_a_replay_ended() {
        let was = end(&[("a.x", 1.0), ("a.y", 200.0), ("a.z", f64::NAN)]);
        let text = serde_json::to_string(&was).unwrap();
        let read: RunEnd = serde_json::from_str(&text).unwrap();
        let c = read.compare(&was);
        assert!(c.same, "{}", c.text);
        assert!(c.text.ends_with("t = 2, bit for bit"), "{}", c.text);
        let mut now = end(&[("a.x", 1.1), ("a.y", 201.0), ("a.z", f64::NAN)]);
        now.processor = "aarch64".into();
        now.programs
            .get_mut("rod 1")
            .unwrap()
            .insert("numpy".into(), "2.6".into());
        let c = was.compare(&now);
        assert!(!c.same);
        for part in [
            "in 2 of 3 outputs",
            "a.x: 1.0 recorded, 1.1 now, a relative difference of 9.1e-2",
            "on linux x86_64, now linux aarch64; with numpy 2.5, now 2.6",
        ] {
            assert!(c.text.contains(part), "{part}: {}", c.text);
        }
        // A zero of the other sign is another bit, and no distance.
        let c = end(&[("a", 0.0)]).compare(&end(&[("a", -0.0)]));
        assert!(!c.same && c.text.contains("0.0e0"), "{}", c.text);
        assert!(!was.compare(&end(&[("b.x", 1.0)])).same);
    }
}
