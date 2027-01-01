//! A model's views, or its diagram, drawn to an image without a window
//! (ADR 0039): the tiles or the node canvas the app would show, painted
//! by egui and rasterised on the CPU ([`crate::raster`]), then encoded as
//! PNG.

use crate::raster::{Canvas, Image, Textures};
use crate::session::Replayed;
use crate::views::{grid, Views};
use crate::Session;
use simsandbox_core::registry::Registry;
use simsandbox_views::Recorded;
use simsandbox_views::ViewRegistry;

/// How to render.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// Image size in points.
    pub width: f32,
    pub height: f32,
    /// Pixels per point (2 for a sharper, larger image).
    pub scale: f32,
    /// Only this tile (0-based, in `controls.views` order); all if `None`.
    pub view: Option<usize>,
    pub light: bool,
    /// For the diagram: the inside of the use at this path (`plant`,
    /// `vehicle/plant`) instead of the model (ADR 0068).
    pub inside: Option<String>,
    /// For the diagram: uses expanded in place, by path, besides those
    /// the file lists in `controls.expand` (ADR 0066 step 4d).
    pub expand: Vec<String>,
    /// For the model's diagram: draw the data layer, its filters and views
    /// (ADR 0050).
    pub data: bool,
    /// For the diagram: show every node's values, not only those the file
    /// opens (`controls.open`, ADR 0055).
    pub values: bool,
    /// For the diagram: components, each node its header and the wires
    /// between two nodes one labelled bundle (the Structure lens, ADR
    /// 0108), not ports.
    pub components: bool,
    /// For the model's diagram: its nodes placed by role (the Structure
    /// lens's "Arrange by role", ADR 0108), the file unchanged.
    pub arrange: bool,
    /// For the diagram: each block's wired ports only (the Structure lens,
    /// ADR 0108), the rest counted.
    pub wired: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 800.0,
            scale: 1.0,
            view: None,
            light: false,
            inside: None,
            expand: Vec::new(),
            data: true,
            values: false,
            components: false,
            arrange: false,
            wired: false,
        }
    }
}

/// Draw the session's views as they are now. Returns the image and
/// warnings about saved views that cannot be shown.
pub fn render(
    s: &Session,
    registry: ViewRegistry,
    o: &RenderOptions,
) -> Result<(Image, Vec<String>), String> {
    check(o)?;
    let h = s.signals();
    let available = s.available(&h);
    let mut views = Views::new(registry);
    views.of_model(&s.file);
    views.templates = s.templates();
    let mut warnings = views.open(&available, &s.file.controls.views);
    if let Some(k) = o.view {
        let n = views.tiles.len();
        if k >= n {
            return Err(format!(
                "there is no view {k}: the model has {n} (0 to {})",
                n.max(1) - 1
            ));
        }
        let keep = views.tiles.remove(k);
        views.tiles = vec![keep];
    }

    // Bindings from a probe draw what it recorded (ADR 0063).
    let shared: Vec<(&str, crate::session::SharedHistory)> = s
        .probe_names()
        .into_iter()
        .filter_map(|n| s.probe(n).map(|h| (n, h)))
        .collect();
    let guards: Vec<_> = shared.iter().map(|(n, h)| (*n, h.read())).collect();
    let probes: Vec<(&str, &simsandbox_views::History)> =
        guards.iter().map(|(n, g)| (*n, &**g)).collect();
    // Outputs of filters with clocks of their own, from their recordings.
    let derived_shared = s.derived_histories();
    let derived_guards: Vec<_> = derived_shared.iter().map(|(_, h)| h.read()).collect();
    let derived: Vec<&simsandbox_views::History> = derived_guards.iter().map(|g| &**g).collect();
    let recorded = Recorded {
        all: &h,
        probes: &probes,
        derived: &derived,
    };
    let labels = s.labels();
    // One view alone, or as the saved arrangement places them.
    let layout = s.file.controls.layout.as_ref().filter(|_| o.view.is_none());
    let image = paint(o, |ui| match layout {
        Some(l) => arranged(ui, &mut views, (&recorded, labels.as_ref()), l),
        None => tiles(ui, &mut views, (&recorded, labels.as_ref())),
    });
    // What a view found wrong only as it drew (a plugin's).
    for (k, t) in views.tiles.iter().enumerate() {
        if let Some(e) = t.state.problem() {
            if !warnings.iter().any(|w| w.contains(e)) {
                let k = o.view.unwrap_or(k);
                warnings.push(format!("controls.views[{k}]: {e}; not drawn"));
            }
        }
    }
    Ok((image, warnings))
}

/// Run a model file and draw its views, as every headless interface does:
/// load `text`, replay `track` if there is any (a run file's recorded
/// input), run to `t_end` (the file's if not given, else
/// [`DEFAULT_T_END`](crate::run::DEFAULT_T_END)) and [`render`] with the
/// built-in views. Warnings are added to `warnings` as they arise, the
/// model's before the views', so a caller can show them even when a later
/// step fails. `title` names the model in the session and in a replay
/// error.
pub fn render_run(
    title: &str,
    text: &str,
    registry: &Registry,
    t_end: Option<f64>,
    recorded: impl Into<Replayed>,
    o: &RenderOptions,
    warnings: &mut Vec<String>,
) -> Result<Image, String> {
    let mut s = Session::load(title, text, registry)?;
    let recorded = recorded.into();
    if recorded != Replayed::default() {
        s.replay(recorded).map_err(|e| format!("{title}: {e}"))?;
    }
    warnings.extend(s.warnings.iter().cloned());
    let t_end = t_end
        .or(s.file.run.t_end)
        .unwrap_or(crate::run::DEFAULT_T_END);
    s.run_until(t_end).map_err(|e| e.to_string())?;
    s.end_replay();
    warnings.extend(s.take_compared().filter(|c| !c.same).map(|c| c.text));
    let (image, more) = render(&s, crate::examples::view_registry(), o)?;
    warnings.extend(more);
    Ok(image)
}

/// Draw a block's own pictures at the start (ADR 0116 point 8): a
/// mechanism's bodies true to size, at their start pose. Only the block's
/// pictures are drawn, in one scene per length unit, whatever views the
/// model writes, at t = 0. A block without a picture is refused,
/// pointing to its definition as text.
pub fn render_definition(
    title: &str,
    text: &str,
    registry: &Registry,
    block: &str,
    o: &RenderOptions,
) -> Result<Image, String> {
    check(o)?;
    // Loaded once for the block's pictures, then again with them as the
    // only views, so the session records what they read from the start.
    let first = Session::load(title, text, registry)?;
    // A mechanism as its sketch at the start pose, with names (ADR 0116
    // point 3).
    let d = crate::definition::definition(&first, block)?;
    if d["kind"] == "bodies" {
        if let Some(e) = d["sketch_error"].as_str() {
            return Err(format!("'{block}' has no sketch: {e}"));
        }
        let sketch = serde_json::from_value(d["sketch"].clone()).map_err(|e| e.to_string())?;
        return Ok(paint(o, |ui| crate::sketch_paint::show(ui, &sketch)));
    }
    let prefix = format!("{block}/");
    let own: std::collections::BTreeMap<String, serde_json::Value> = first
        .templates()
        .into_iter()
        .filter(|(name, _)| name.starts_with(&prefix))
        .collect();
    let entries = crate::views::default_pictures(&own);
    if entries.is_empty() {
        return Err(format!(
            "'{block}' offers no picture; its definition is text: explain --definition {block}"
        ));
    }
    let mut file = first.file.clone();
    file.controls.views = entries;
    file.controls.layout = None;
    let mut s = Session::load(title, &file.to_json(), registry)?;
    // The start, recorded.
    s.run_until(0.0).map_err(|e| e.to_string())?;
    let (image, _) = render(&s, crate::examples::view_registry(), o)?;
    Ok(image)
}

/// Draw a model file's diagram, as the node canvas shows it, fitted to
/// the image (ADR 0042). Works for files that do not load: blocks that
/// cannot be built show their error.
pub fn render_diagram(
    file: &simsandbox_file::ModelFile,
    registry: &simsandbox_core::registry::Registry,
    o: &RenderOptions,
) -> Result<Image, String> {
    check(o)?;
    // The inside of a use, by its path (ADR 0068), or the model.
    let top = file;
    let inner;
    let file = match &o.inside {
        None => file,
        Some(path) => {
            let names: Vec<String> = path.split('/').map(str::to_string).collect();
            let folder = file
                .folder
                .clone()
                .or_else(simsandbox_core::reading::current_folder);
            inner = crate::edit_use::model_at(file, folder.as_deref(), &names)?;
            &inner
        }
    };
    let mut d = crate::diagram::Diagram::new(file, registry);
    d.keep_broken();
    // Inside a used model its ports and parameters can be exposed
    // (ADR 0074).
    d.inside = o.inside.is_some();
    let expanded: Vec<String> = file
        .controls
        .expand
        .iter()
        .chain(&o.expand)
        .cloned()
        .collect();
    // Without the data layer, probes feeding blocks still show: they are
    // part of the model (ADR 0063).
    let observed = if o.data {
        file.clone()
    } else {
        crate::observers::model_part(file)
    };
    let views = crate::plugins::view_types(&crate::examples::view_registry(), file);
    d.observe(&observed, &views);
    if o.data && o.inside.is_none() {
        d.mark_views(&scene_problems(file, registry));
    }
    let path: Vec<String> = match &o.inside {
        None => Vec::new(),
        Some(p) => p.split('/').map(str::to_string).collect(),
    };
    // What keeps the model from running, at its place (ADR 0125).
    let problems = crate::problems::problems(top, registry, top.folder.as_deref());
    if !expanded.is_empty() {
        d.expand(file, registry, &expanded);
    }
    d.mark_problems(&path, &problems);
    let held = crate::labels::held_inside(&held_wires(top, registry), &path);
    let folder = file
        .folder
        .clone()
        .or_else(simsandbox_core::reading::current_folder);
    d.mark_held(file, folder.as_deref(), &held);
    // The nodes the file opens, or all.
    crate::diagram_paint::open_nodes(&mut d, |key| {
        o.values || file.controls.open.iter().any(|open| open == key)
    });
    d.fold(|_| !o.wired);
    if o.arrange && o.inside.is_none() {
        crate::diagram::place_arranged(&mut d, &crate::diagram::roles(file, registry));
    }
    let detail = if o.components {
        crate::diagram_paint::Detail::Components
    } else {
        crate::diagram_paint::Detail::Ports
    };
    Ok(paint(o, |ui| crate::diagram_paint::show_at(ui, &d, detail)))
}

/// The model as its diagram needs it: no study and no program runs.
fn loaded_to_draw(
    file: &simsandbox_file::ModelFile,
    registry: &Registry,
) -> Result<Session, String> {
    simsandbox_core::reading::computing(false, || {
        crate::study::without_running_studies(|| {
            Session::load_in("diagram", &file.to_json(), registry, file.folder.as_deref())
        })
    })
}

/// The model's scenes that do not check, by place in `controls.views`,
/// and why (ADR 0093): what the window marks their nodes with. Checked
/// against the model loaded, its studies not run; none if it does not
/// load (its blocks show why) or has no scene.
fn held_wires(
    file: &simsandbox_file::ModelFile,
    registry: &Registry,
) -> Vec<simsandbox_core::labels::HeldWire> {
    let loaded = loaded_to_draw(file, registry);
    let labels = loaded.ok().and_then(|s| s.labels());
    labels.map(|l| l.held).unwrap_or_default()
}

fn scene_problems(file: &simsandbox_file::ModelFile, registry: &Registry) -> Vec<(usize, String)> {
    let scene = simsandbox_views::scene::SCENE;
    if !file.controls.views.iter().any(|v| v.type_name == scene) {
        return Vec::new();
    }
    let loaded = loaded_to_draw(file, registry);
    let Ok(s) = loaded else {
        return Vec::new();
    };
    let h = s.signals();
    let available = s.available(&h);
    let templates = s.templates();
    file.controls
        .views
        .iter()
        .enumerate()
        .filter(|(_, v)| v.type_name == scene)
        .filter_map(|(k, v)| {
            // As it draws, its templates put in place (ADR 0113).
            let unit_of = |n: &str| available.unit_of(n);
            let shown = match simsandbox_file::templates::expand_checked(v, &templates, &unit_of) {
                Ok(shown) => shown,
                Err(e) => return Some((k, e)),
            };
            let e =
                simsandbox_views::scene::Scene::check(&shown.scene.to_map(), &available).err()?;
            Some((k, e))
        })
        .collect()
}

fn check(o: &RenderOptions) -> Result<(), String> {
    if o.width >= 1.0 && o.height >= 1.0 && o.scale > 0.0 && o.scale <= 8.0 {
        Ok(())
    } else {
        Err("the size must be at least 1 × 1 and the scale in (0, 8]".into())
    }
}

/// Run egui headless for a few frames with `draw` filling a central
/// panel, and rasterise the last frame.
pub fn paint(o: &RenderOptions, mut draw: impl FnMut(&mut egui::Ui)) -> Image {
    let ctx = egui::Context::default();
    let theme = if o.light {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    };
    ctx.set_theme(theme);
    let mut textures = Textures::default();
    let size = egui::vec2(o.width, o.height);
    let mut last = None;
    // Plots settle their bounds and layouts over a few frames.
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            viewport_id: egui::ViewportId::ROOT,
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(o.scale),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            egui::Frame::central_panel(ui.style()).show(ui, |ui| draw(ui));
        });
        textures.update(out.textures_delta);
        last = Some((out.shapes, out.pixels_per_point));
    }
    let (shapes, ppp) = last.expect("ran at least one frame");
    let primitives = ctx.tessellate(shapes, ppp);
    let (w, hgt) = (
        (o.width * ppp).round() as usize,
        (o.height * ppp).round() as usize,
    );
    let mut canvas = Canvas::new(w, hgt, ctx.style_of(theme).visuals.panel_fill);
    canvas.paint(&primitives, &textures, ppp);
    canvas.image()
}

/// What the tiles draw, and how far it is to be trusted.
type Results<'a> = (
    &'a Recorded<'a>,
    Option<&'a simsandbox_core::labels::ModelLabels>,
);

/// The tiles in a grid, each with its type's name as a title, as in the
/// app (without its controls).
fn tiles(ui: &mut egui::Ui, views: &mut Views, results: Results<'_>) {
    let area = ui.available_rect_before_wrap();
    let all: Vec<usize> = (0..views.tiles.len()).collect();
    grid_in(ui, views, results, &all, area);
    ui.allocate_rect(area, egui::Sense::hover());
}

/// Draw the views as the saved arrangement places them (ADR 0053): each
/// stack shows its front tab, and parts without views (the inspector, the
/// diagram) give their space to the rest.
fn arranged(
    ui: &mut egui::Ui,
    views: &mut Views,
    results: Results<'_>,
    layout: &simsandbox_file::layout::Layout,
) {
    let area = ui.available_rect_before_wrap();
    // Each saved view's place among the tiles.
    let ids: Vec<u64> = views.tiles.iter().map(|t| t.id).collect();
    let place: Vec<Option<usize>> = views
        .opened
        .iter()
        .map(|id| id.and_then(|id| ids.iter().position(|t| *t == id)))
        .collect();
    for (shown, rect) in view_areas(layout, area) {
        let tiles: Vec<usize> = shown
            .into_iter()
            .filter_map(|k| place.get(k).copied().flatten())
            .collect();
        grid_in(ui, views, results, &tiles, rect);
    }
    ui.allocate_rect(area, egui::Sense::hover());
}

/// The views each stack shows at the front, and where, in `area`.
pub fn view_areas(
    layout: &simsandbox_file::layout::Layout,
    area: egui::Rect,
) -> Vec<(Vec<usize>, egui::Rect)> {
    use simsandbox_file::layout::{Layout, SplitKind};
    fn front(l: &Layout) -> Vec<usize> {
        match l {
            Layout::Tabs { tabs, active } => {
                tabs.get(*active).map(|p| p.views()).unwrap_or_default()
            }
            Layout::Split { first, second, .. } => {
                let mut v = front(first);
                v.extend(front(second));
                v
            }
        }
    }
    match layout {
        Layout::Tabs { .. } => {
            let v = front(layout);
            if v.is_empty() {
                Vec::new()
            } else {
                vec![(v, area)]
            }
        }
        Layout::Split {
            split,
            fraction,
            first,
            second,
        } => match (front(first).is_empty(), front(second).is_empty()) {
            (true, true) => Vec::new(),
            (true, false) => view_areas(second, area),
            (false, true) => view_areas(first, area),
            (false, false) => {
                let f = *fraction as f32;
                let (a, b) = match split {
                    SplitKind::LeftRight => {
                        let x = area.min.x + area.width() * f;
                        (
                            egui::Rect::from_min_max(area.min, egui::pos2(x, area.max.y)),
                            egui::Rect::from_min_max(egui::pos2(x, area.min.y), area.max),
                        )
                    }
                    SplitKind::TopBottom => {
                        let y = area.min.y + area.height() * f;
                        (
                            egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, y)),
                            egui::Rect::from_min_max(egui::pos2(area.min.x, y), area.max),
                        )
                    }
                };
                let mut out = view_areas(first, a);
                out.extend(view_areas(second, b));
                out
            }
        },
    }
}

/// Some tiles (by place) in an automatic grid filling `area`.
fn grid_in(
    ui: &mut egui::Ui,
    views: &mut Views,
    results: Results<'_>,
    shown: &[usize],
    area: egui::Rect,
) {
    if shown.is_empty() {
        return;
    }
    let (history, labels) = results;
    let (cols, rows) = grid(shown.len());
    for (k, &i) in shown.iter().enumerate() {
        let tile = &mut views.tiles[i];
        let Some(t) = views.registry.get(&tile.state.type_name) else {
            continue;
        };
        let (c, r) = (k % cols, k / cols);
        let w = area.width() / cols as f32;
        let h = area.height() / rows as f32;
        let cell = egui::Rect::from_min_size(
            area.min + egui::vec2(c as f32 * w, r as f32 * h),
            egui::vec2(w, h),
        )
        .shrink(3.0);
        let builder = egui::UiBuilder::new()
            .id_salt(("tile", tile.id))
            .max_rect(cell);
        ui.scope_builder(builder, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t.label).strong());
                    // How far to trust it (ADR 0121).
                    if let Some(l) = labels {
                        crate::labels::show(ui, l);
                    }
                });
                tile.state.show(ui, t, *history);
            });
        });
    }
}

/// The image as PNG.
pub fn png(image: &Image) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut bytes, image.width as u32, image.height as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&image.rgba).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::examples::{registry, view_registry, EXAMPLES};

    #[test]
    fn every_example_renders_its_views() {
        for e in EXAMPLES {
            let mut s =
                Session::load_in(e.name, e.text, &registry(), e.folder().as_deref()).unwrap();
            s.run_until(s.dt * 50.0).unwrap();
            let o = RenderOptions {
                width: 400.0,
                height: 300.0,
                ..Default::default()
            };
            let (img, warnings) = render(&s, view_registry(), &o).unwrap();
            assert!(warnings.is_empty(), "{}: {warnings:?}", e.name);
            assert_eq!((img.width, img.height), (400, 300));
            // Something besides the background was drawn: titles, axes,
            // data.
            let first = &img.rgba[..4];
            let differing = img.rgba.chunks(4).filter(|p| p != &first).count();
            assert!(differing > 2000, "{}: {differing} pixels drawn", e.name);
            let bytes = png(&img).unwrap();
            assert_eq!(&bytes[1..4], b"PNG");
        }
    }

    #[test]
    fn every_example_renders_its_diagram() {
        for e in EXAMPLES {
            let (f, _) = simsandbox_file::ModelFile::from_json(e.text).unwrap();
            let o = RenderOptions {
                width: 500.0,
                height: 300.0,
                ..Default::default()
            };
            let img = simsandbox_core::reading::in_folder(e.folder().as_deref(), || {
                render_diagram(&f, &registry(), &o)
            })
            .unwrap();
            let first = &img.rgba[..4];
            let differing = img.rgba.chunks(4).filter(|p| p != &first).count();
            assert!(differing > 3000, "{}: {differing} pixels drawn", e.name);
        }
    }

    #[test]
    fn one_view_at_a_scale_and_bad_choices_are_errors() {
        let e = &EXAMPLES[0];
        let mut s = Session::load(e.name, e.text, &registry()).unwrap();
        s.run_until(1.0).unwrap();
        let o = RenderOptions {
            width: 200.0,
            height: 100.0,
            scale: 2.0,
            view: Some(0),
            light: true,
            inside: None,
            expand: Vec::new(),
            data: false,
            values: false,
            components: false,
            arrange: false,
            wired: false,
        };
        let (img, _) = render(&s, view_registry(), &o).unwrap();
        assert_eq!((img.width, img.height), (400, 200));
        // A light background.
        assert!(img.rgba[0] > 200);
        let o = RenderOptions {
            view: Some(99),
            ..Default::default()
        };
        assert!(render(&s, view_registry(), &o)
            .unwrap_err()
            .contains("no view 99"));
    }

    #[test]
    fn a_file_run_and_rendered_in_one_call_is_the_session_drawn() {
        let e = &EXAMPLES[0];
        let o = RenderOptions {
            width: 200.0,
            height: 100.0,
            ..Default::default()
        };
        let mut warnings = Vec::new();
        let img = render_run(
            "m",
            e.text,
            &registry(),
            Some(1.0),
            Vec::new(),
            &o,
            &mut warnings,
        )
        .unwrap();
        let mut s = Session::load("m", e.text, &registry()).unwrap();
        s.run_until(1.0).unwrap();
        let (by_hand, more) = render(&s, view_registry(), &o).unwrap();
        assert_eq!(img.rgba, by_hand.rgba);
        let expected: Vec<String> = s.warnings.iter().cloned().chain(more).collect();
        assert_eq!(warnings, expected);
        // Recorded input that does not apply is an error naming the model.
        let track = vec![crate::session::InputEvent {
            t: 0.5,
            key: "nope.y".into(),
            value: 1.0,
        }];
        let e = render_run(
            "m",
            e.text,
            &registry(),
            Some(1.0),
            track,
            &o,
            &mut warnings,
        )
        .unwrap_err();
        assert!(e.starts_with("m: "), "{e}");
    }

    /// A field over three axes drawn by a heat map, a surface and a
    /// contour (two kept, the third picked, reduced or faceted), and a
    /// profile of a 2D grid along one axis (ADR 0086).
    #[test]
    fn fields_of_any_rank_are_drawn_with_axes_left_over() {
        let model = |views: serde_json::Value| {
            serde_json::json!({"format": 1, "run": {"dt": 1, "t_end": 2},
                "blocks": [{"name": "m", "type": "eq.equations", "equations": [
                    "grid i = 4", "grid j = 3", "grid k = 5", "state c = 0", "c[n+1] = c + 1",
                    "q = i + 10*j + 100*k + c", "p = i + 10*j"]}],
                "controls": {"views": views}})
            .to_string()
        };
        let draw = |views: serde_json::Value| {
            let mut s = Session::load("m", &model(views), &registry()).unwrap();
            s.run_until(2.0).unwrap();
            let o = RenderOptions {
                width: 400.0,
                height: 300.0,
                ..Default::default()
            };
            let (img, warnings) = render(&s, view_registry(), &o).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            img.rgba
        };
        let heat = |sel: serde_json::Value| {
            draw(
                serde_json::json!([{"type": "plot.heatmap", "bind": {"field": "m.q"}, "selection": sel}]),
            )
        };
        let first = heat(serde_json::json!({}));
        let picked = heat(serde_json::json!({"pick": {"k": 3}}));
        let reduced = heat(serde_json::json!({"reduce": {"k": "mean"}}));
        let faceted = heat(serde_json::json!({"facet": "k"}));
        let differ =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
        let drawn = |a: &[u8]| a.chunks(4).filter(|p| p != &&a[..4]).count();
        eprintln!(
            "drawn {} {} {} {}",
            drawn(&first),
            drawn(&picked),
            drawn(&reduced),
            drawn(&faceted)
        );
        assert!(differ(&first, &picked) > 0, "picked");
        assert!(differ(&first, &faceted) > 1000, "faceted");
        assert!(differ(&picked, &reduced) > 0, "reduced");
        for t in ["plot.surface", "plot.contour"] {
            draw(
                serde_json::json!([{"type": t, "bind": {"field": "m.q"}, "selection": {"pick": {"k": 4}}}]),
            );
        }
        let profile = |sel: serde_json::Value| {
            draw(
                serde_json::json!([{"type": "plot.profile", "bind": {"y": ["m.p"]}, "selection": sel}]),
            )
        };
        let plain = profile(serde_json::json!({}));
        assert!(
            differ(&plain, &profile(serde_json::json!({"pick": {"j": 2}}))) > 0,
            "profile pick"
        );
        assert!(
            differ(&plain, &profile(serde_json::json!({"facet": "j"}))) > 0,
            "profile facets"
        );
    }

    /// A quantity over a table's rows drawn by a profile against another
    /// over the same table, paired by id (ADR 0086 step 4b).
    #[test]
    fn rows_are_drawn_against_rows_of_the_same_table() {
        let model = serde_json::json!({"format": 1, "run": {"dt": 1, "t_end": 6},
            "blocks": [{"name": "m", "type": "eq.equations", "equations": [
                "table pts max 200", "start pts = 5", "state x[pts] = id(pts)/4",
                "state y[pts] = (id(pts)/4)^2", "x[n+1] = x", "y[n+1] = x^2",
                "edges segs of pts", "start segs = chain",
                "len = to_end(x, segs) - from_end(x, segs)",
                "split segs where len > 0.05: x = mean"]}],
            "controls": {"views": [{"type": "plot.profile", "bind": {"y": ["m.y"], "x": "m.x"}}]}})
        .to_string();
        let mut s = Session::load("m", &model, &registry()).unwrap();
        let h = s.signals();
        let a = s.available(&h);
        assert!(a.rows.contains(&"m.y".to_string()));
        assert_eq!(a.axis_of("m.y", "m.x"), Ok(Some(0)));
        drop(h);
        s.run_until(6.0).unwrap();
        let o = RenderOptions {
            width: 400.0,
            height: 300.0,
            ..Default::default()
        };
        let (img, warnings) = render(&s, view_registry(), &o).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let drawn = img.rgba.chunks(4).filter(|p| p != &&img.rgba[..4]).count();
        assert!(drawn > 2000, "{drawn}");
    }

    /// Meshes reach views through their ports (ADR 0086 step 4c): a
    /// refining 2D mesh and a 3D mesh, each opened on a mesh view of the
    /// value over its cells, which reads each cell's own state.
    #[test]
    fn meshes_are_drawn_from_their_ports() {
        for (shape, grid, coords) in [
            ("triangle", "x 0 .. 1 by 4, y 0 .. 1 by 4", "x, y"),
            (
                "hexa",
                "x 0 .. 1 by 2, y 0 .. 1 by 2, z 0 .. 1 by 2",
                "x, y, z",
            ),
        ] {
            let names: Vec<&str> = coords.split(", ").collect();
            let mut eqs = vec!["table pts max 10000".to_string()];
            for n in &names {
                eqs.push(format!("state {n}[pts]"));
                eqs.push(format!("{n}[n+1] = {n}"));
            }
            eqs.extend([
                format!("cells c of pts max 10000: {shape}"),
                format!("start c = grid {grid}"),
                "state u[c] = 1 + id(c)".into(),
                "u[n+1] = u".into(),
                "split c where id(c) < 1".into(),
            ]);
            let model = serde_json::json!({"format": 1, "run": {"dt": 1, "t_end": 2},
                "blocks": [{"name": "m", "type": "eq.equations", "equations": eqs}]})
            .to_string();
            let mut s = Session::load("m", &model, &registry()).unwrap();
            let h = s.signals();
            let a = s.available(&h);
            assert_eq!(a.meshes.len(), 1, "{shape}");
            let m = &a.meshes[0];
            assert_eq!(m.cells, "m.c");
            assert_eq!(m.over_cells, ["m.u"]);
            let want: Vec<String> = names.iter().map(|n| format!("m.{n}")).collect();
            assert_eq!(m.coordinates, want);
            drop(h);
            s.run_until(2.0).unwrap();
            // The cells' own values, not their corners (a fix with ADR
            // 0086: rows outputs of states over cells read past the
            // corners).
            let h = s.signals();
            let u = h.resolve("m.u");
            let Some(simsandbox_views::SignalRef::Field(f)) = u else {
                panic!("m.u recorded")
            };
            let (_, ids, values) = h.fields()[f].rows(h.len() - 1).unwrap();
            for (i, v) in ids.iter().zip(values) {
                assert!(*v == 1.0 + i || *i >= 8.0, "{shape}: cell {i} holds {v}");
            }
            drop(h);
            let o = RenderOptions {
                width: 400.0,
                height: 300.0,
                ..Default::default()
            };
            let (img, warnings) = render(&s, view_registry(), &o).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            let drawn = img.rgba.chunks(4).filter(|p| p != &&img.rgba[..4]).count();
            assert!(drawn > 10000, "{shape}: {drawn}");
        }
    }

    /// A cut through a 3D mesh (its section drawn flat) and a scatter of
    /// rows against rows by id, saved with their views (ADR 0086).
    #[test]
    fn cuts_and_rows_scatters_render_from_their_selections() {
        let model = |views: serde_json::Value| {
            serde_json::json!({"format": 1, "run": {"dt": 1, "t_end": 2},
                "blocks": [{"name": "m", "type": "eq.equations", "equations": [
                    "table pts max 10000", "state x[pts]", "state y[pts]", "state z[pts]",
                    "x[n+1] = x", "y[n+1] = y", "z[n+1] = z",
                    "cells c of pts max 10000: hexa",
                    "start c = grid x 0 .. 1 by 2, y 0 .. 1 by 2, z 0 .. 1 by 2",
                    "state u[c] = (id(c) - 2.5)^2", "u[n+1] = u", "w = x*y"]}],
                "controls": {"views": views}})
            .to_string()
        };
        let draw = |views: serde_json::Value| {
            let mut s = Session::load("m", &model(views), &registry()).unwrap();
            s.run_until(2.0).unwrap();
            let o = RenderOptions {
                width: 400.0,
                height: 300.0,
                ..Default::default()
            };
            let (img, warnings) = render(&s, view_registry(), &o).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            img.rgba
        };
        let mesh = |sel: serde_json::Value| {
            draw(serde_json::json!([{"type": "plot.mesh", "selection": sel,
                "bind": {"value": "m.u", "mesh": "m.c", "x": "m.x", "y": "m.y", "z": "m.z"}}]))
        };
        let differ =
            |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
        let whole = mesh(serde_json::json!({}));
        let low = mesh(serde_json::json!({"cut": {"normal": [0, 0, 1], "at": 0.25}}));
        let high = mesh(serde_json::json!({"cut": {"normal": [0, 0, 1], "at": 0.75}}));
        assert!(differ(&whole, &low) > 1000 && differ(&low, &high) > 1000);
        let scatter =
            draw(serde_json::json!([{"type": "plot.xy", "bind": {"x": "m.x", "y": ["m.w"]}}]));
        let drawn = scatter.chunks(4).filter(|p| p != &&scatter[..4]).count();
        assert!(drawn > 2000, "{drawn}");
    }

    /// A scene rendered headless against a known picture (ADR 0093
    /// Verification): a red square up and left, a blue disc down and right,
    /// drawn with equal scales; exact colours inside each, neither between
    /// them. A third layer draws a table's rows, one dot a row.
    #[test]
    fn a_mechanism_s_definition_is_drawn_true_to_size_at_the_start() {
        // The cart-pole's sketch: a 0.4 × 0.2 m cart about its joint, a 1 m pole
        // from it leaning 0.1 rad (ADR 0116 point 8).
        let text = include_str!("../../../examples/cartpole.ssbx.json");
        // Large enough that the cart, small beside its 4.8 m track between
        // the stops, spans many pixels.
        let o = RenderOptions {
            width: 1200.0,
            height: 1200.0,
            ..Default::default()
        };
        let img = render_definition("cartpole", text, &registry(), "cartpole", &o).unwrap();
        // Each body's fill by its hue: the cart's blue, the pole's orange
        // (drawn over the cart where they cross, so it shows from the
        // cart's top).
        let extent = |row: usize| {
            let (mut lo, mut hi, mut n) = ([usize::MAX; 2], [0; 2], 0);
            for y in 0..img.height {
                for x in 0..img.width {
                    let i = 4 * (y * img.width + x);
                    let (r, b) = (img.rgba[i] as i32, img.rgba[i + 2] as i32);
                    let hue = if row == 0 { b - r } else { r - b };
                    if hue > 20 {
                        lo = [lo[0].min(x), lo[1].min(y)];
                        hi = [hi[0].max(x), hi[1].max(y)];
                        n += 1;
                    }
                }
            }
            assert!(n > 100, "body {row} not drawn");
            (lo, hi)
        };
        let (cart_lo, cart_hi) = extent(0);
        let (pole_lo, _) = extent(1);
        // From the cart's bottom (-0.1 m) to the pole's top (cos 0.1 m),
        // against the cart's 0.4 m across: true to size.
        let ratio = (cart_hi[1] - pole_lo[1]) as f64 / (cart_hi[0] - cart_lo[0]) as f64;
        let exact = (0.1 + 0.1_f64.cos()) / 0.4;
        assert!(
            (ratio / exact - 1.0).abs() < 0.05,
            "{ratio} against {exact}"
        );
        // Refused: a block without a picture, and no block.
        let e = render_definition("cartpole", text, &registry(), "control", &o).unwrap_err();
        assert!(e.contains("offers no picture"), "{e}");
        let e = render_definition("cartpole", text, &registry(), "nope", &o).unwrap_err();
        assert!(e.contains("no block 'nope'"), "{e}");
    }

    #[test]
    fn a_scene_renders_its_known_picture() {
        use simsandbox_views::scene::spec::palette;
        let model = serde_json::json!({"format": 1, "run": {"dt": 1, "t_end": 2},
            "blocks": [{"name": "m", "type": "eq.equations", "equations": [
                "table pts max 20", "start pts = 5", "state x[pts] = id(pts)/8 - 0.3",
                "x[n+1] = x"]}],
            "controls": {"views": [{"type": "plot.scene", "extent": {"x": [-1, 1], "y": [-1, 1]},
                "layers": [
                    {"draw": "boxes", "bind": {"x": -0.5, "y": 0.5, "width": 0.9, "height": 0.9, "colour": "red"}},
                    {"draw": "discs", "bind": {"x": 0.5, "y": -0.5, "radius": 0.45, "colour": "blue"}},
                    {"draw": "points", "bind": {"x": "m.x", "y": -0.98, "size": 4, "colour": "green"}}]}]}})
        .to_string();
        let mut s = Session::load("m", &model, &registry()).unwrap();
        s.run_until(2.0).unwrap();
        let o = RenderOptions {
            width: 500.0,
            height: 400.0,
            ..Default::default()
        };
        let (img, warnings) = render(&s, view_registry(), &o).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let pixel = |x: usize, y: usize| {
            let i = 4 * (y * img.width + x);
            egui::Color32::from_rgb(img.rgba[i], img.rgba[i + 1], img.rgba[i + 2])
        };
        // The box holding every pixel of exactly this colour.
        let extent = |c: egui::Color32| {
            let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
            let mut n = 0;
            for y in 0..img.height {
                for x in 0..img.width {
                    if pixel(x, y) == c {
                        lo = [lo[0].min(x), lo[1].min(y)];
                        hi = [hi[0].max(x), hi[1].max(y)];
                        n += 1;
                    }
                }
            }
            assert!(n > 0, "no {c:?} drawn");
            (lo, hi, n)
        };
        let (red, blue, green) = (
            palette("red").unwrap(),
            palette("blue").unwrap(),
            palette("green").unwrap(),
        );
        let (rlo, rhi, _) = extent(red);
        let (blo, bhi, _) = extent(blue);
        let size =
            |lo: [usize; 2], hi: [usize; 2]| [(hi[0] - lo[0]) as f64, (hi[1] - lo[1]) as f64];
        let centre = |lo: [usize; 2], hi: [usize; 2]| [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
        let (r, b) = (size(rlo, rhi), size(blo, bhi));
        // Equal scales: the square is square, the disc as wide as it.
        assert!((r[0] - r[1]).abs() <= 2.0, "{r:?}");
        assert!(
            (b[0] - r[0]).abs() <= 2.0 && (b[1] - r[1]).abs() <= 2.0,
            "{r:?} {b:?}"
        );
        assert!(r[0] > 100.0, "{r:?}");
        // y is up: the disc is right of and below the square, one unit
        // (r / 0.9 pixels) each way.
        let (rc, bc) = (centre(rlo, rhi), centre(blo, bhi));
        let unit = r[0] / 0.9;
        assert!(
            ((bc[0] - rc[0]) as f64 - unit).abs() <= 2.0,
            "{rc:?} {bc:?}"
        );
        assert!(
            ((bc[1] - rc[1]) as f64 - unit).abs() <= 2.0,
            "{rc:?} {bc:?}"
        );
        assert_eq!(pixel(rc[0], rc[1]), red);
        assert_eq!(pixel(bc[0], bc[1]), blue);
        let between = pixel((rc[0] + bc[0]) / 2, (rc[1] + bc[1]) / 2);
        assert!(between != red && between != blue, "{between:?}");
        // The disc is round: its bounding box's corner is not blue.
        assert_ne!(pixel(blo[0] + 3, blo[1] + 3), blue);
        // Five rows, five dots along the bottom.
        let (glo, ghi, _) = extent(green);
        assert!(
            glo[1] > bhi[1] && ghi[0] > glo[0] + 3 * (unit / 8.0) as usize,
            "{glo:?} {ghi:?}"
        );
        let h = s.signals();
        let scene = simsandbox_views::scene::Scene::check(
            &s.file.controls.views[0].scene.to_map(),
            &s.available(&h),
        )
        .unwrap();
        let placed = scene.place(&simsandbox_views::Recorded::single(&h));
        assert_eq!(placed.iter().filter(|p| p.layer == 2).count(), 5);
    }

    /// A scene that does not check marks its node in the headless
    /// diagram, as the window does (ADR 0093).
    #[test]
    fn a_scene_that_does_not_check_is_marked_on_the_diagram() {
        let text = EXAMPLES
            .iter()
            .find(|e| e.name.starts_with("Pendulum (with its own view)"))
            .unwrap()
            .text;
        let r = registry();
        let file = |t: &str| simsandbox_file::ModelFile::from_json(t).unwrap().0;
        assert!(scene_problems(&file(text), &r).is_empty());
        let broken = text.replace("\"angle\": \"bob.angle\"", "\"angle\": \"bob.angel\"");
        assert_eq!(
            scene_problems(&file(&broken), &r),
            [(
                1,
                "frames.rod.angle: no signal or parameter 'bob.angel'".to_string()
            )]
        );
        let o = RenderOptions {
            width: 600.0,
            height: 300.0,
            ..Default::default()
        };
        assert_ne!(
            render_diagram(&file(&broken), &r, &o).unwrap(),
            render_diagram(&file(text), &r, &o).unwrap()
        );
    }

    #[test]
    fn the_arrangement_places_the_views_and_drops_the_rest() {
        let l: simsandbox_file::layout::Layout = serde_json::from_str(
            r#"{"split": "left_right", "fraction": 0.25,
                "first": {"tabs": ["inspector"]},
                "second": {"split": "top_bottom", "fraction": 0.5,
                    "first": {"tabs": [{"views": [0, 2]}, "diagram"]},
                    "second": {"tabs": ["diagram", "view:1"], "active": 1}}}"#,
        )
        .unwrap();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let a = view_areas(&l, area);
        // The inspector gives its quarter to the views.
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].0, [0, 2]);
        assert_eq!(
            a[0].1,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(400.0, 100.0))
        );
        assert_eq!(a[1].0, [1]);
        assert_eq!(a[1].1.min, egui::pos2(0.0, 100.0));
    }
}
