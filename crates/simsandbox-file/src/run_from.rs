//! Where a run went on from after an edit (ADR 0125 point 4), as its run
//! file holds it: the time, and by block its state, tables, outputs and
//! memory then, so that a replay gives the same bits from there on.

use serde::{Deserialize, Serialize};
use simsandbox_core::sim::{BlockPoint, PartPoint, Point, TablePoint};
use simsandbox_core::table::Table;
use std::collections::BTreeMap;

/// Numbers, among them those JSON has none for: `"nan"`, `"inf"` and
/// `"-inf"`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values(pub Vec<f64>);

impl Values {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Value {
    Number(f64),
    Name(String),
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        match v {
            v if v.is_finite() => Value::Number(v),
            v if v.is_nan() => Value::Name("nan".into()),
            v if v > 0.0 => Value::Name("inf".into()),
            _ => Value::Name("-inf".into()),
        }
    }
}

impl TryFrom<Value> for f64 {
    type Error = String;

    fn try_from(v: Value) -> Result<f64, String> {
        match v {
            Value::Number(v) => Ok(v),
            Value::Name(n) => match n.as_str() {
                "nan" => Ok(f64::NAN),
                "inf" => Ok(f64::INFINITY),
                "-inf" => Ok(f64::NEG_INFINITY),
                _ => Err(format!("'{n}' is no number")),
            },
        }
    }
}

/// One number, written as [`Values`] writes its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number(pub f64);

impl Serialize for Number {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Value::from(self.0).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = f64::try_from(Value::deserialize(d)?);
        v.map(Self).map_err(serde::de::Error::custom)
    }
}

impl Serialize for Values {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(|&v| Value::from(v)))
    }
}

impl<'de> Deserialize<'de> for Values {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let values = Vec::<Value>::deserialize(d)?;
        let number = |v: Value| f64::try_from(v).map_err(serde::de::Error::custom);
        Ok(Self(
            values.into_iter().map(number).collect::<Result<_, _>>()?,
        ))
    }
}

/// The time and state a run went on from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunFrom {
    pub t: f64,
    /// Steps taken by then.
    pub step: u64,
    /// With several clocks: each one's time and steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<(f64, u64)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocks: BTreeMap<String, BlockFrom>,
    /// Activated uses (ADR 0088), by path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activated: BTreeMap<String, PartFrom>,
}

/// One block then; its state, outputs and inputs in its own order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockFrom {
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub state: Values,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableFrom>,
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub outputs: Values,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub population_outputs: Vec<Values>,
    /// With several clocks: its inputs as it last took them.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    pub inputs: Values,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub population_inputs: Vec<Values>,
    /// What a plugin's block keeps beside its state (ADR 0123 point 5), in
    /// hexadecimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// A table's rows then: their ids, and a list of values per column.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableFrom {
    pub ids: Vec<u64>,
    pub next_id: u64,
    /// How often its rows changed (ADR 0079).
    pub version: u64,
    pub columns: BTreeMap<String, Values>,
}

/// An activated use then: its signals as last read, how often it started
/// again and whether it is held.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartFrom {
    pub signals: Values,
    #[serde(default)]
    pub starts: u64,
    #[serde(default)]
    pub held: bool,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    let pairs = digits.chunks(2);
    pairs
        .map(|p| (p.len() == 2).then(|| p[0] << 4 | p[1]))
        .collect()
}

impl RunFrom {
    pub fn of(p: &Point) -> Self {
        let all = |v: &[Vec<f64>]| v.iter().cloned().map(Values).collect::<Vec<_>>();
        let block = |b: &BlockPoint| BlockFrom {
            state: Values(b.state.clone()),
            tables: b
                .tables
                .iter()
                .map(|t| {
                    let column =
                        |(k, c): (usize, &String)| (c.clone(), Values(t.table.column(k).to_vec()));
                    let from = TableFrom {
                        ids: t.table.ids().to_vec(),
                        next_id: t.table.next_id(),
                        version: t.table.version(),
                        columns: t.columns.iter().enumerate().map(column).collect(),
                    };
                    (t.name.clone(), from)
                })
                .collect(),
            outputs: Values(b.outputs.clone()),
            population_outputs: all(&b.population_outputs),
            inputs: Values(b.inputs.clone()),
            population_inputs: all(&b.population_inputs),
            memory: b.memory.as_deref().map(hex),
        };
        Self {
            t: p.t,
            step: p.step,
            clocks: p.clocks.iter().map(|&(t, n)| (t, n as u64)).collect(),
            blocks: p
                .blocks
                .iter()
                .map(|b| (b.name.clone(), block(b)))
                .collect(),
            activated: p
                .parts
                .iter()
                .map(|a| {
                    let from = PartFrom {
                        signals: Values(a.signals.to_vec()),
                        starts: a.starts,
                        held: a.held,
                    };
                    (a.name.clone(), from)
                })
                .collect(),
        }
    }

    /// What does not fit together in it, if anything.
    pub fn problem(&self) -> Option<String> {
        if !(self.t.is_finite() && self.t >= 0.0) {
            return Some("t: must be 0 or more".into());
        }
        for (name, b) in &self.blocks {
            for (table, t) in &b.tables {
                let fits = t.columns.values().all(|c| c.0.len() == t.ids.len())
                    && t.ids.iter().all(|&i| i < t.next_id);
                if !fits {
                    return Some(format!(
                        "blocks.{name}.tables.{table}: a value per row in each column, \
                         and ids below next_id"
                    ));
                }
            }
            if b.memory.as_deref().is_some_and(|m| unhex(m).is_none()) {
                return Some(format!("blocks.{name}.memory: not hexadecimal"));
            }
        }
        let two = |a: &PartFrom| a.signals.0.len() == 2;
        self.activated
            .iter()
            .find(|(_, a)| !two(a))
            .map(|(n, _)| format!("activated.{n}.signals: two values"))
    }

    /// As the kernel goes on from it.
    pub fn point(&self) -> Point {
        let all = |v: &[Values]| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
        let table = |(name, t): (&String, &TableFrom)| {
            let values = t.columns.values().map(|c| c.0.clone()).collect();
            Some(TablePoint {
                name: name.clone(),
                columns: t.columns.keys().cloned().collect(),
                table: Table::from_parts(t.ids.clone(), values, t.next_id, t.version)?,
            })
        };
        Point {
            t: self.t,
            step: self.step,
            dt: f64::NAN,
            clocks: self.clocks.iter().map(|&(t, n)| (t, n.into())).collect(),
            defined: Vec::new(),
            blocks: self
                .blocks
                .iter()
                .map(|(name, b)| BlockPoint {
                    name: name.clone(),
                    state: b.state.0.clone(),
                    tables: b.tables.iter().filter_map(table).collect(),
                    outputs: b.outputs.0.clone(),
                    population_outputs: all(&b.population_outputs),
                    inputs: b.inputs.0.clone(),
                    population_inputs: all(&b.population_inputs),
                    memory: b.memory.as_deref().and_then(unhex),
                    ..BlockPoint::default()
                })
                .collect(),
            parts: self
                .activated
                .iter()
                .map(|(name, a)| PartPoint {
                    name: name.clone(),
                    signals: [0, 1].map(|k| a.signals.0.get(k).copied().unwrap_or(f64::NAN)),
                    starts: a.starts,
                    held: a.held,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_comes_back() {
        let v = Values(vec![
            0.1,
            -0.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e-320,
        ]);
        let text = serde_json::to_string(&v).unwrap();
        assert_eq!(text, r#"[0.1,-0.0,"nan","inf","-inf",1e-320]"#);
        let back: Values = serde_json::from_str(&text).unwrap();
        let bits = |v: &Values| v.0.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&back), bits(&v));
        assert_eq!(unhex(&hex(&[0, 17, 255])), Some(vec![0, 17, 255]));
        assert_eq!(unhex("f"), None);
    }
}
