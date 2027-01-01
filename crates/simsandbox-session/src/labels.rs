//! The labels shown where results are read (ADR 0121): a model's speed
//! and accuracy, the blocks that set each limit and the wires held over
//! the step, as a line for people, as JSON, beside an exported file, and
//! as the diagram's held wires.

use serde_json::{json, Value};
use simsandbox_core::block::{AccuracyClass, Exactness};
use simsandbox_core::labels::{HeldWire, Limit, ModelLabels};
use simsandbox_file::ModelFile;
use std::path::{Path, PathBuf};

/// The labels as JSON: `speed`, `accuracy`, `exactness`, `set_by` (the blocks that set
/// each limit, with their methods) and `held_wires`.
pub fn json(l: &ModelLabels) -> Value {
    let limits = |v: &[Limit]| -> Vec<Value> {
        v.iter()
            .map(|l| json!({"block": l.block, "method": l.method}))
            .collect()
    };
    let mut v = crate::describe::labels(l.labels);
    v["set_by"] = json!({"speed": limits(&l.speed), "accuracy": limits(&l.accuracy)});
    v["exactness"] = json!(format!("{:?}", l.exactness));
    if !l.inexact.is_empty() {
        v["set_by"]["exactness"] = json!(limits(&l.inexact));
    }
    v["held_wires"] = l
        .held
        .iter()
        .map(|w| json!({"from": w.from, "to": w.to}))
        .collect();
    if !l.stated.is_empty() {
        v["stated_by_plugins"] = json!(l.stated);
    }
    v
}

/// Names for a line: at most `most`, the rest counted.
fn few(names: &[&str], most: usize) -> String {
    let more = names.len().saturating_sub(most);
    let shown = names[..names.len() - more].join(", ");
    match more {
        0 => shown,
        n => format!("{shown} and {n} more"),
    }
}

/// `Responsive: lorenz · Qualitative: a, b and 3 more · 2 held wires`:
/// each label with the blocks that set it, where any limits it.
pub fn line(l: &ModelLabels) -> String {
    let shown = parts(l);
    let shown: Vec<&str> = (shown.iter().map(String::as_str))
        .filter(|p| !p.is_empty())
        .collect();
    shown.join(" · ")
}

/// The line's parts: the speed and the accuracy, each with what sets it,
/// where its results are the same bits (empty for anywhere) and the count
/// of held wires (empty for none).
pub fn parts(l: &ModelLabels) -> [String; 4] {
    let part = |class: String, by: &[Limit]| {
        let names: Vec<&str> = by.iter().map(|b| b.block.as_str()).collect();
        match names.is_empty() {
            true => class,
            false => format!("{class}: {}", few(&names, 2)),
        }
    };
    [
        part(format!("{:?}", l.labels.speed), &l.speed),
        part(format!("{:?}", l.labels.accuracy), &l.accuracy),
        match l.exactness {
            Exactness::Exact => String::new(),
            e => part(e.text().into(), &l.inexact),
        },
        match l.held.len() {
            0 => String::new(),
            1 => "1 held wire".into(),
            n => format!("{n} held wires"),
        },
    ]
}

/// What the line means, and everything it shortens.
pub fn help(l: &ModelLabels) -> String {
    let set_by = |by: &[Limit]| -> String {
        let each: Vec<String> = by
            .iter()
            .map(|b| format!("{} ({})", b.block, b.method))
            .collect();
        let each: Vec<&str> = each.iter().map(String::as_str).collect();
        match each.is_empty() {
            true => String::new(),
            false => format!("\n  set by {}", few(&each, 12)),
        }
    };
    let mut s = format!(
        "Speed: {:?}{}\nAccuracy: {:?}{}\n\n\
         RealTime keeps a live loop; Responsive takes seconds; Batch runs as a job.\n\
         Qualitative: right behaviour, numbers not to be trusted; Quantitative: \
         numerically controlled, not checked for this case; Verified: error estimated \
         for this case.",
        l.labels.speed,
        set_by(&l.speed),
        l.labels.accuracy,
        set_by(&l.accuracy),
    );
    let inexact = match l.exactness {
        Exactness::Exact => "",
        Exactness::ExactHere => {
            "\n\nRun again on this machine it gives the same bits; on another, or after what its \
             programs use is updated, it may not."
        }
        Exactness::Approximate => "\n\nRun again it may give other bits, also on this machine.",
    };
    if !inexact.is_empty() {
        s.push_str(&format!("{inexact}{}", set_by(&l.inexact)));
    }
    if !l.stated.is_empty() {
        let names: Vec<&str> = l.stated.iter().map(String::as_str).collect();
        s.push_str(&format!(
            "\n\nThe labels of {} are what their plugins' authors say, not checked by SimSandbox.",
            few(&names, 12)
        ));
    }
    if !l.held.is_empty() {
        let wires: Vec<String> = l
            .held
            .iter()
            .map(|w| format!("{} to {}", w.from, w.to))
            .collect();
        let wires: Vec<&str> = wires.iter().map(String::as_str).collect();
        s.push_str(&format!("\n\n{HELD}:\n  {}", few(&wires, 12)));
    }
    s
}

/// What a held wire means.
pub const HELD: &str =
    "Held over each step (a held wire): these parts are stepped apart, so each reads the \
     other's value from the start of the step, an error of the order of run.dt \
     that the accuracy label does not show";

/// The line beside a view's title, cut to the room left, all of it on
/// hover; coloured where the numbers need care.
pub fn show(ui: &mut egui::Ui, l: &ModelLabels) -> egui::Response {
    let care = l.labels.accuracy == AccuracyClass::Qualitative || !l.held.is_empty();
    let text = egui::RichText::new(line(l)).small();
    let text = if care {
        text.color(ui.visuals().warn_fg_color)
    } else {
        text.weak()
    };
    ui.add(egui::Label::new(text).truncate())
        .on_hover_text(help(l))
}

/// Write the labels of what `csv` holds beside it, as
/// `<stem>.labels.json`, with the SimSandbox that made it.
pub fn write_beside(csv: &Path, l: &ModelLabels) -> std::io::Result<PathBuf> {
    let path = csv.with_extension("labels.json");
    let mut v = json(l);
    v["file"] = json!(csv.file_name().map(|n| n.to_string_lossy()));
    v["made_with"] = json!(simsandbox_file::runs::MADE_WITH);
    std::fs::write(&path, format!("{v:#}\n"))?;
    Ok(path)
}

/// The held wires of the model at the path of uses `path`, by its own
/// blocks' names.
pub fn held_inside(held: &[HeldWire], path: &[String]) -> Vec<HeldWire> {
    if path.is_empty() {
        return held.to_vec();
    }
    let prefix = format!("{}/", path.join("/"));
    held.iter()
        .filter_map(|w| {
            Some(HeldWire {
                from: w.from.strip_prefix(&prefix)?.to_string(),
                to: w.to.strip_prefix(&prefix)?.to_string(),
            })
        })
        .collect()
}

/// The blocks' ports that `key`, an end of a wire of `file`, stands for:
/// itself, or what a used model's port leads to (`car2/lead` to
/// `car2/control.lead`), at any depth.
fn ends(file: &ModelFile, folder: Option<&Path>, key: &str, input: bool) -> Vec<String> {
    let Some((name, port)) = key.split_once('/') else {
        return vec![key.to_string()];
    };
    let Some((model, _, at)) = file
        .blocks
        .iter()
        .find(|b| b.name == name && b.is_use())
        .and_then(|b| simsandbox_file::compose::used_model(b, folder).ok())
    else {
        return vec![key.to_string()];
    };
    let inner: Vec<String> = if port.contains(['.', '/']) {
        vec![port.to_string()]
    } else if input {
        // A declared input, or an input block: what each feeds.
        let from = format!("{port}.");
        let declared = model.inputs.iter().filter(|i| i.name == port);
        let fed = model
            .connections
            .iter()
            .filter(|c| c.from.starts_with(&from));
        declared
            .flat_map(|i| i.to.iter().cloned())
            .chain(fed.map(|c| c.to.clone()))
            .collect()
    } else {
        let declared = model.outputs.iter().filter(|o| o.name == port);
        declared.map(|o| o.from.clone()).collect()
    };
    inner
        .iter()
        .flat_map(|k| ends(&model, at.as_deref(), k, input))
        .map(|k| format!("{name}/{k}"))
        .collect()
}

impl crate::diagram::Diagram {
    /// Mark the wires held over each step (ADR 0002), given by the blocks'
    /// names in `file`, whose diagram this is: also a wire between used
    /// models, by the blocks inside that it joins.
    pub fn mark_held(&mut self, file: &ModelFile, folder: Option<&Path>, held: &[HeldWire]) {
        self.held.clear();
        if held.is_empty() {
            return;
        }
        let folder = file.folder.as_deref().or(folder);
        for w in self.wires.iter().filter(|w| !w.is_data()) {
            let from = ends(file, folder, &w.from_name, false);
            let to = ends(file, folder, &w.to_name, true);
            if held
                .iter()
                .any(|h| from.contains(&h.from) && to.contains(&h.to))
            {
                self.held.insert(w.to_name.clone());
            }
        }
    }

    /// Whether a wire is held over each step ([`Self::mark_held`]).
    pub fn is_held(&self, w: &crate::diagram::Wire) -> bool {
        !w.is_data() && self.held.contains(&w.to_name)
    }
}
