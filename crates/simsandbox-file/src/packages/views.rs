//! The views a plugin package offers, as its manifest states them (ADR
//! 0123 points 3 and 10): what each takes; its module draws it.

use super::blocks::{plain, unit};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One view type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewDef {
    pub summary: String,
    /// The signals it draws.
    pub slots: Vec<SlotDef>,
    /// Settings some models need to stay readable (ADR 0015), a view's
    /// `style` in a model file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub style: Vec<StyleDef>,
    /// Drawn in space: SimSandbox turns it by dragging and saves how it
    /// is turned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub camera: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotDef {
    pub name: String,
    /// The unit it draws in; signals are converted to it. Absent, they
    /// come as they are, whatever their unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Takes a list of signals instead of one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub many: bool,
    /// May be left without a signal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleDef {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    pub default: f64,
    /// The slider's first range; any finite value is accepted.
    pub range: [f64; 2],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl ViewDef {
    /// What is wrong with it, at its place in the manifest's entry.
    pub(super) fn check(&self) -> Result<(), String> {
        if self.summary.trim().is_empty() {
            return Err("summary: is empty".into());
        }
        if self.slots.is_empty() {
            return Err("slots: a view draws at least one signal".into());
        }
        let mut seen = BTreeSet::new();
        for (k, s) in self.slots.iter().enumerate() {
            let at = format!("slots[{k}]");
            plain(&at, &s.name)?;
            if !seen.insert(&s.name) {
                return Err(format!("{at}.name: '{}' is there twice", s.name));
            }
            if let Some(u) = &s.unit {
                unit(&at, u)?;
            }
        }
        let mut seen = BTreeSet::new();
        for (k, p) in self.style.iter().enumerate() {
            let at = format!("style[{k}]");
            plain(&at, &p.name)?;
            if !seen.insert(&p.name) {
                return Err(format!("{at}.name: '{}' is there twice", p.name));
            }
            unit(&at, &p.unit)?;
            let [from, to] = p.range;
            if ![p.default, from, to].iter().all(|v| v.is_finite()) || from >= to {
                return Err(format!(
                    "{at}: needs a finite default and a range from low to high"
                ));
            }
        }
        Ok(())
    }
}
