//! `wasm.view`: a view whose picture is a plugin's, as a list of numbers
//! drawn here.

use crate::host::{compile, Arg, Instance};
use crate::manifest::Manifest;
use egui::{pos2, Color32, Rgba, Sense, Shape, Stroke, Ui};
use simsandbox_views::view::{always, Slot, View, ViewInput};
use simsandbox_views::{SlotKind, ViewRegistry, ViewType};

pub const VIEW: &str = "wasm.view";
/// The most numbers a picture may be.
const PICTURE: usize = 1 << 18;
/// The most samples of each signal handed over, the last.
const SAMPLES: usize = 4096;

#[derive(Default)]
pub struct PluginView {
    /// `{"plugin": "FILE", "view": "NAME"}`. A view's entry has no place of
    /// its own for this (only a scene's keys), so it is its selection.
    given: Option<serde_json::Value>,
    code: Option<(String, usize, Instance)>,
    problem: Option<String>,
}

impl View for PluginView {
    fn selection(&self) -> Option<serde_json::Value> {
        self.given.clone()
    }

    fn set_selection(&mut self, given: &serde_json::Value) -> Result<(), String> {
        let text = |k: &str| given[k].as_str().ok_or(format!("the view needs '{k}'"));
        let (plugin, view) = (text("plugin")?, text("view")?);
        let path = simsandbox_core::reading::find(plugin, None)?;
        let (m, bytes) = Manifest::read(&path)?;
        let entry = m
            .views
            .get(view)
            .ok_or(format!("the plugin has no view '{view}'"))?;
        let room = SAMPLES * entry.signals.len() + PICTURE;
        let instance = Instance::new(&compile(&bytes)?, room)?;
        self.code = Some((format!("{view}_draw"), entry.signals.len(), instance));
        self.given = Some(given.clone());
        self.problem = None;
        Ok(())
    }

    fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn show(&mut self, ui: &mut Ui, input: &ViewInput<'_>) {
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let Some((function, count, instance)) = &self.code else {
            return;
        };
        let signals = input.many("signals");
        let h = input.history;
        let picture = if signals.len() == *count {
            let first = h.len().saturating_sub(SAMPLES);
            let values: Vec<f64> = signals
                .iter()
                .flat_map(|s| (first..h.len()).map(|k| h.value(*s, k)))
                .collect();
            draw(instance, function, area.size().into(), &values, *count)
        } else {
            Err(format!("the view takes {count} signals"))
        };
        match picture.and_then(|p| shapes(&p, area.min)) {
            Ok(shapes) => {
                self.problem = None;
                ui.painter().with_clip_rect(area).extend(shapes);
            }
            Err(e) => {
                ui.painter().text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    &e,
                    egui::FontId::proportional(13.0),
                    ui.visuals().warn_fg_color,
                );
                self.problem = Some(e);
            }
        }
    }
}

/// Ask the plugin for its picture.
pub fn draw(
    instance: &Instance,
    function: &str,
    size: [f32; 2],
    values: &[f64],
    count: usize,
) -> Result<Vec<f64>, String> {
    let mut out = vec![0.0; PICTURE];
    let args = &mut [
        Arg::Num(size[0] as f64),
        Arg::Num(size[1] as f64),
        Arg::In(values),
        Arg::Count(count),
        Arg::Count(values.len() / count.max(1)),
        Arg::Out(&mut out),
        Arg::Count(PICTURE),
    ];
    let n = instance.call(function, args)?;
    if n > PICTURE {
        return Err("the picture is too large".into());
    }
    out.truncate(n);
    Ok(out)
}

/// A picture's numbers as shapes, at `at`: `1 r g b a width n x y …`, a
/// line; `2 r g b a x y radius`, a disc.
pub fn shapes(p: &[f64], at: egui::Pos2) -> Result<Vec<Shape>, String> {
    const CUT: &str = "the plugin's picture ends in the middle of a shape";
    let mut shapes = Vec::new();
    let mut k = 0usize;
    let mut take = |n: usize| -> Result<&[f64], String> {
        let s = p.get(k..k.saturating_add(n)).ok_or(CUT)?;
        k += n;
        s.iter()
            .all(|v| v.is_finite())
            .then_some(s)
            .ok_or("the plugin's picture holds a number that is not finite".into())
    };
    let point = |x: f64, y: f64| pos2(at.x + x as f32, at.y + y as f32);
    while let Ok(kind) = take(1).map(|s| s[0]) {
        let c = take(4)?;
        let colour: Color32 =
            Rgba::from_rgba_unmultiplied(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32).into();
        if kind == 1.0 {
            let head = take(2)?;
            let (width, n) = (head[0] as f32, head[1].max(0.0) as usize);
            let points = take(n.saturating_mul(2))?;
            shapes.push(Shape::line(
                points
                    .as_chunks()
                    .0
                    .iter()
                    .map(|[x, y]| point(*x, *y))
                    .collect(),
                Stroke::new(width, colour),
            ));
        } else if kind == 2.0 {
            let d = take(3)?;
            shapes.push(Shape::circle_filled(point(d[0], d[1]), d[2] as f32, colour));
        } else {
            return Err(format!(
                "the plugin's picture holds an unknown shape, {kind}"
            ));
        }
    }
    Ok(shapes)
}

pub fn register(r: &mut ViewRegistry) -> Result<(), String> {
    r.register(ViewType {
        name: VIEW,
        label: "Plugin view",
        description: "A view drawn by a plugin, in WebAssembly",
        slots: &[Slot {
            name: "signals",
            kind: SlotKind::Scalar,
            of: None,
            applies: always,
            many: true,
            required: true,
            description: "What the plugin's view takes, in its order",
        }],
        style: &[],
        applies_to: &[],
        swap: None,
        presets: &[],
        create: || Box::<PluginView>::default(),
        settings: None,
    })
}
