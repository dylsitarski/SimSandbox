//! A plugin's views as view types (ADR 0123 point 10): the module is given
//! the recorded signals and the area, and returns shapes, drawn here.

use crate::host::{compile, Drawing, Instance};
use crate::limits;
use egui::{pos2, Align2, Color32, FontId, Pos2, Sense, Shape, Stroke, Ui, Vec2};
use simsandbox_file::packages::views::ViewDef;
use simsandbox_file::packages::{found, Manifest};
use simsandbox_views::history::{paired, split_source, TIME};
use simsandbox_views::view::{
    always, Available, Bindings, Preset, Settings, Slot, SlotKind, StyleProperty, View, ViewInput,
    ViewType,
};
use simsandbox_views::view3d::{hint, Camera};
use simsandbox_views::ViewRegistry;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

/// The most samples of each signal a view is given.
const SAMPLES: usize = 8192;

/// A view type of a package: what its manifest says, and its code.
struct Type {
    /// Its function is named after it: `orbit_draw`.
    name: String,
    def: ViewDef,
    module: PathBuf,
    slots: Vec<Slot>,
    style: Vec<StyleProperty>,
}

/// Add to `r` the view types of the packages a model lists as `plugins`,
/// found from `folder`, else the thread's. A package that cannot be read
/// adds none; loading the model says why.
pub fn register(r: &mut ViewRegistry, plugins: &BTreeMap<String, String>, folder: Option<&Path>) {
    for (alias, at) in found(plugins, folder) {
        let Ok(m) = Manifest::of(&at.to_string_lossy(), Some(&at)) else {
            continue;
        };
        let Some(module) = m.code.as_ref().and_then(|c| c.wasm.as_ref()) else {
            continue;
        };
        for (name, def) in &m.views {
            let shown = format!("{alias}.{name}");
            r.replace(view_type(&shown, name, def, at.join(module)));
        }
    }
}

/// The view type `shown`. Its texts are kept for as long as the program
/// runs, once for each version of its manifest seen, as a unit's name is.
fn view_type(shown: &str, name: &str, def: &ViewDef, module: PathBuf) -> ViewType {
    static KEPT: OnceLock<Mutex<HashMap<String, ViewType>>> = OnceLock::new();
    let entry = serde_json::to_string(def).expect("a manifest's view serializes");
    let key = format!("{shown}\n{}\n{entry}", module.display());
    let mut kept = KEPT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    *kept.entry(key).or_insert_with(|| {
        let slots = def.slots.iter().map(|s| Slot {
            name: keep(&s.name),
            kind: SlotKind::Scalar,
            of: None,
            applies: always,
            many: s.many,
            required: !s.optional,
            unit: s.unit.as_deref().map(keep),
            description: keep(&s.description),
        });
        let style = def.style.iter().map(|p| StyleProperty {
            name: keep(&p.name),
            default: p.default,
            suggested: p.range,
            unit: keep(&p.unit),
            description: keep(&p.description),
            applies: always,
        });
        let ty: &'static Type = Box::leak(Box::new(Type {
            name: name.into(),
            def: def.clone(),
            module,
            slots: slots.collect(),
            style: style.collect(),
        }));
        ViewType {
            name: keep(shown),
            label: keep(shown),
            description: &ty.def.summary,
            slots: &ty.slots,
            style: &ty.style,
            applies_to: &[],
            swap: None,
            presets: Box::leak(Box::new([Preset {
                label: keep(shown),
                description: &ty.def.summary,
                bindings: Box::leak(Box::new(move |a: &Available<'_>| first(ty, a))),
            }])),
            create: Box::leak(Box::new(move || -> Box<dyn View> {
                Box::new(PluginView::new(ty))
            })),
            settings: None,
        }
    })
}

fn keep(text: &str) -> &'static str {
    Box::leak(text.to_string().into_boxed_str())
}

/// The model's first signals in the units the slots take, each once.
fn first(ty: &Type, a: &Available<'_>) -> Option<Bindings> {
    let mut left: Vec<&String> = a.scalars.iter().collect();
    let mut out = Bindings::new();
    for s in ty.slots.iter().filter(|s| s.required) {
        let fits = |n: &&String| s.factor(a.unit_of(n).as_deref()).is_ok();
        let k = left.iter().position(fits)?;
        out.insert(s.name.into(), vec![left.remove(k).clone()]);
    }
    Some(out)
}

/// One view on screen.
struct PluginView {
    ty: &'static Type,
    /// Its module, or why it cannot be had; read when it is first needed.
    code: Option<Result<Instance, String>>,
    camera: Camera,
    /// What was last asked for and the picture it gave: asked for again
    /// only when something changed.
    last: Option<(Drawing, Result<Vec<Mark>, String>)>,
    /// Whether the last picture took too long, or was stopped: not asked
    /// for again unless the user says so.
    stopped: bool,
    problem: Option<String>,
}

impl PluginView {
    fn new(ty: &'static Type) -> Self {
        Self {
            ty,
            code: None,
            camera: Camera::default(),
            last: None,
            stopped: false,
            problem: None,
        }
    }

    fn code(&mut self) -> Result<&Instance, String> {
        let ty = self.ty;
        self.code
            .get_or_insert_with(|| {
                let bytes = std::fs::read(&ty.module)
                    .map_err(|e| format!("{}: {e}", ty.module.display()))?;
                Instance::view(&compile(&bytes)?, &ty.name)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Its slots' samples at the times all of them were recorded, in the
    /// slots' units.
    fn drawing(&self, ui: &Ui, input: &ViewInput<'_>, size: Vec2) -> Result<Drawing, String> {
        let mut counts = Vec::new();
        let mut bound = Vec::new();
        for s in &self.ty.slots {
            let of = input.many_any(s.name);
            if s.required && of.is_empty() {
                return Err(format!("slot '{}' has no signal", s.name));
            }
            counts.push(of.len() as u32);
            for b in of {
                let signal = split_source(b.name).1;
                let unit = match signal {
                    TIME => Some("s"),
                    n => b.history.known_unit(n),
                };
                let factor = s
                    .factor(unit)
                    .map_err(|e| format!("slot '{}': '{}': {e}", s.name, b.name))?;
                bound.push(((b.history, b.signal), factor));
            }
        }
        let sources: Vec<_> = bound.iter().map(|(s, _)| *s).collect();
        let all = paired(&sources);
        let kept = thinned(all.t.len());
        let camera = match self.ty.def.camera {
            true => self.camera,
            false => Camera {
                yaw: 0.0,
                pitch: 0.0,
                zoom: 1.0,
            },
        };
        let text = ui.visuals().text_color().to_srgba_unmultiplied();
        let numbers = [size.x, size.y]
            .into_iter()
            .chain(camera.axes().into_iter().flatten())
            .chain([camera.zoom])
            .map(f64::from)
            .chain(text.map(|c| f64::from(c) / 255.0));
        let mut d = Drawing {
            dark: ui.visuals().dark_mode,
            style: self.ty.style.iter().map(|p| input.style(p.name)).collect(),
            counts,
            t: kept.iter().map(|&k| all.t[k]).collect(),
            signals: Vec::with_capacity(kept.len() * bound.len()),
            ..Default::default()
        };
        for (to, v) in d.numbers.iter_mut().zip(numbers) {
            *to = v;
        }
        for (column, (_, factor)) in all.columns.iter().zip(&bound) {
            d.signals.extend(kept.iter().map(|&k| column[k] * factor));
        }
        Ok(d)
    }

    fn picture(&mut self, d: Drawing) -> Result<Vec<Mark>, String> {
        let known = self.last.as_ref();
        if let Some((_, marks)) = known.filter(|(was, _)| self.stopped || *was == d) {
            return marks.clone();
        }
        let began = Instant::now();
        // Before anything is recorded there is nothing to draw.
        let picture = match d.t.is_empty() {
            true => Ok(Vec::new()),
            false => self.code()?.draw(&d).and_then(|p| marks(&p)),
        };
        let lost = matches!(&self.code, Some(Ok(i)) if i.lost());
        self.stopped = picture.is_err() && lost && began.elapsed() >= limits::TICK;
        self.last = Some((d, picture.clone()));
        picture
    }
}

/// Which of `n` samples are given: all, or every second, fourth and so on,
/// so that those chosen stay the same as a run goes on, and the last.
fn thinned(n: usize) -> Vec<usize> {
    let mut by = 1;
    while n.div_ceil(by) >= SAMPLES {
        by *= 2;
    }
    let mut kept: Vec<usize> = (0..n).step_by(by).collect();
    if n > 0 && kept.last() != Some(&(n - 1)) {
        kept.push(n - 1);
    }
    kept
}

impl View for PluginView {
    fn show(&mut self, ui: &mut Ui, input: &ViewInput<'_>) {
        let sense = match self.ty.def.camera {
            true => Sense::click_and_drag(),
            false => Sense::hover(),
        };
        let (area, response) = ui.allocate_exact_size(ui.available_size(), sense);
        if self.ty.def.camera {
            self.camera.follow(ui, &response);
        }
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
        let picture = self
            .drawing(ui, input, area.size())
            .and_then(|d| self.picture(d));
        match picture {
            Ok(marks) => {
                for m in marks {
                    m.paint(&painter, area.min.to_vec2());
                }
                if self.ty.def.camera {
                    hint(&painter, area, ui.visuals());
                }
                self.problem = None;
            }
            Err(e) => {
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink(8.0)));
                inner.colored_label(ui.visuals().warn_fg_color, &e);
                if self.stopped && inner.button("Draw again").clicked() {
                    self.stopped = false;
                    self.last = None;
                }
                self.problem = Some(e);
            }
        }
    }

    fn camera(&self) -> Option<[f64; 3]> {
        let c = self.camera;
        (self.ty.def.camera).then(|| [c.yaw, c.pitch, c.zoom].map(f64::from))
    }

    fn set_camera(&mut self, camera: [f64; 3]) {
        let [yaw, pitch, zoom] = camera.map(|v| v as f32);
        self.camera = Camera { yaw, pitch, zoom };
    }

    /// It takes none; its module is read here, so that one that cannot be
    /// had is known when the model is opened or checked.
    fn set_settings(&mut self, settings: &Settings, _: &Available<'_>) -> Result<(), String> {
        if let Some(k) = settings.keys().next() {
            return Err(format!("this view takes no setting '{k}'"));
        }
        self.code().map(|_| ())
    }

    /// Kept without its module, saying why it is not drawn.
    fn hold_settings(&mut self, settings: &Settings, error: &str) -> bool {
        self.problem = Some(error.into());
        settings.is_empty()
    }

    fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}

/// How an error about the picture itself starts.
const BAD: &str = "its picture";

/// One thing a picture holds, from the area's corner.
#[derive(Clone)]
enum Mark {
    Shape(Shape),
    Text {
        at: Pos2,
        align: Align2,
        height: f32,
        text: String,
        colour: Color32,
    },
}

impl Mark {
    fn paint(self, painter: &egui::Painter, corner: Vec2) {
        match self {
            Self::Shape(mut s) => {
                s.translate(corner);
                painter.add(s);
            }
            Self::Text {
                at,
                align,
                height,
                text,
                colour,
            } => {
                painter.text(
                    at + corner,
                    align,
                    text,
                    FontId::proportional(height),
                    colour,
                );
            }
        }
    }
}

/// A point of a picture, if it is one: no farther than a painter takes.
fn point(x: f64, y: f64) -> Option<Pos2> {
    const FAR: f64 = 1e6;
    (x.is_finite() && y.is_finite())
        .then(|| pos2(x.clamp(-FAR, FAR) as f32, y.clamp(-FAR, FAR) as f32))
}

fn length(v: f64) -> f32 {
    match v.is_finite() {
        true => v.clamp(0.0, 1e4) as f32,
        false => 0.0,
    }
}

/// A picture's numbers, as `simsandbox_plugin.h` writes them.
struct Numbers<'a>(&'a [f64]);

impl<'a> Numbers<'a> {
    fn take<const N: usize>(&mut self) -> Result<[f64; N], String> {
        let s = self.some(N as f64)?;
        Ok(std::array::from_fn(|k| s[k]))
    }

    fn some(&mut self, n: f64) -> Result<&'a [f64], String> {
        let (s, rest) = (n >= 0.0)
            .then(|| self.0.split_at_checked(n as usize))
            .flatten()
            .ok_or(format!("{BAD} ends in the middle of a shape"))?;
        self.0 = rest;
        Ok(s)
    }

    fn points(&mut self, n: f64) -> Result<Vec<Option<Pos2>>, String> {
        let xy = self.some(2.0 * n)?.as_chunks::<2>().0;
        Ok(xy.iter().map(|[x, y]| point(*x, *y)).collect())
    }
}

fn marks(p: &[f64]) -> Result<Vec<Mark>, String> {
    let mut p = Numbers(p);
    let mut out = Vec::new();
    while !p.0.is_empty() {
        let [kind, colour @ ..] = p.take::<5>()?;
        let [r, g, b, a] = colour.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let colour = Color32::from_rgba_unmultiplied(r, g, b, a);
        match kind {
            1.0 => {
                let [width, n] = p.take()?;
                let points = p.points(n)?;
                for run in points.split(Option::is_none).filter(|r| r.len() > 1) {
                    let run: Vec<Pos2> = run.iter().flatten().copied().collect();
                    let stroke = Stroke::new(length(width), colour);
                    out.push(Mark::Shape(Shape::line(run, stroke)));
                }
            }
            2.0 => {
                let [n] = p.take()?;
                let corners: Option<Vec<Pos2>> = p.points(n)?.into_iter().collect();
                if let Some(c) = corners.filter(|c| c.len() > 2) {
                    let s = Shape::convex_polygon(c, colour, Stroke::NONE);
                    out.push(Mark::Shape(s));
                }
            }
            3.0 => {
                let [x, y, radius] = p.take()?;
                if let Some(c) = point(x, y) {
                    let s = Shape::circle_filled(c, length(radius), colour);
                    out.push(Mark::Shape(s));
                }
            }
            4.0 | 5.0 => {
                let [x, y, height, at, n] = p.take()?;
                let text = if kind == 4.0 {
                    let bytes: Vec<u8> = p.some(n)?.iter().map(|b| *b as u8).collect();
                    String::from_utf8_lossy(&bytes).into_owned()
                } else {
                    let [decimals] = p.take()?;
                    format!("{n:.*}", decimals.clamp(0.0, 17.0) as usize)
                };
                let align = match at {
                    1.0 => Align2::CENTER_CENTER,
                    2.0 => Align2::RIGHT_CENTER,
                    _ => Align2::LEFT_CENTER,
                };
                if let Some(at) = point(x, y) {
                    out.push(Mark::Text {
                        at,
                        align,
                        height: length(height).clamp(1.0, 500.0),
                        text,
                        colour,
                    });
                }
            }
            k => return Err(format!("{BAD} holds an unknown shape, {k}")),
        }
    }
    Ok(out)
}

/// What was found by having a view draw made-up signals: what is wrong,
/// and what may be.
#[derive(Debug, Default, PartialEq)]
pub struct Tried {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Have the view `name` of a package draw a few recordings: long, of one
/// sample, with a value that is not finite; each also in a fresh copy of
/// its module, whose picture must be the same, so that a rendered image is
/// what the app shows.
pub fn tried(module: &Path, name: &str, def: &ViewDef) -> Tried {
    let mut found = Tried::default();
    let code = std::fs::read(module)
        .map_err(|e| format!("{}: {e}", module.display()))
        .and_then(|b| compile(&b));
    let fresh = || code.clone().and_then(|c| Instance::view(&c, name));
    let one = match fresh() {
        Ok(i) => i,
        Err(e) => {
            found.errors.push(e);
            return found;
        }
    };
    for (what, d) in made_up(def) {
        let began = Instant::now();
        let picture = one.draw(&d).and_then(|p| marks(&p).map(|_| p));
        if began.elapsed().as_secs_f64() > limits::VIEW_SECONDS {
            found.warnings.push(format!(
                "{what} took {:.1} s to draw; the app stops a view after {} s",
                began.elapsed().as_secs_f64(),
                limits::VIEW_SECONDS
            ));
        }
        let picture = match picture {
            Ok(p) => p,
            // Values it does not take, in its own words.
            Err(e) if !one.lost() && !e.starts_with(BAD) => {
                found.warnings.push(format!("{what} was not drawn: {e}"));
                continue;
            }
            Err(e) => {
                found.errors.push(format!("{what} was not drawn: {e}"));
                continue;
            }
        };
        let again = fresh().and_then(|i| i.draw(&d));
        let bits = |p: &[f64]| p.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        if !again.is_ok_and(|p| bits(&p) == bits(&picture)) {
            found.errors.push(format!(
                "{what} is drawn otherwise by a fresh copy: it keeps something between pictures"
            ));
        }
    }
    found
}

fn made_up(def: &ViewDef) -> [(&'static str, Drawing); 3] {
    let counts: Vec<u32> = (def.slots.iter())
        .map(|s| match (s.many, s.optional) {
            (true, _) => 2,
            (false, optional) => (!optional).into(),
        })
        .collect();
    let of = |n: usize, size: [f64; 2]| {
        let axes = Camera::default().axes();
        let numbers = size
            .into_iter()
            .chain(axes.into_iter().flatten().map(f64::from))
            .chain([1.0, 0.8, 0.8, 0.8, 1.0]);
        let mut d = Drawing {
            dark: true,
            style: def.style.iter().map(|p| p.default).collect(),
            t: (0..n).map(|k| 0.1 * k as f64).collect(),
            signals: (0..counts.iter().sum::<u32>() as usize * n)
                .map(|k| 1.0 + 0.5 * (0.1 * k as f64).sin())
                .collect(),
            counts: counts.clone(),
            ..Default::default()
        };
        for (to, v) in d.numbers.iter_mut().zip(numbers) {
            *to = v;
        }
        d
    };
    let mut gap = of(50, [300.0, 200.0]);
    for v in gap.signals.iter_mut().skip(7).step_by(20) {
        *v = f64::NAN;
    }
    [
        ("a recording of 200 samples", of(200, [400.0, 300.0])),
        ("a recording of one sample", of(1, [40.0, 30.0])),
        ("a recording with values that are not finite", gap),
    ]
}
