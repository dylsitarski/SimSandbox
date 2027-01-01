use super::files::*;
use super::*;

#[test]
fn save_names_get_the_model_extension() {
    assert_eq!(
        default_file_name("Lorenz system"),
        "lorenz-system.ssbx.json"
    );
    assert_eq!(
        default_file_name("Coupled oscillators"),
        "coupled-oscillators.ssbx.json"
    );
    assert_eq!(default_file_name("my.ssbx.json"), "my.ssbx.json");
    assert_eq!(default_file_name("!!!"), "model.ssbx.json");
    assert_eq!(
        with_model_extension("a/b".into()),
        PathBuf::from("a/b.ssbx.json")
    );
    assert_eq!(
        with_model_extension("a/b.json".into()),
        PathBuf::from("a/b.json")
    );
    assert_eq!(
        with_model_extension("a/b.JSON".into()),
        PathBuf::from("a/b.JSON")
    );
}

#[test]
fn saving_an_example_then_reopening_it_keeps_the_path() {
    let dir = std::env::temp_dir().join(format!("simsandbox-app-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("lorenz.ssbx.json");

    let mut app = SimApp::new(None, None, None);
    // Without a file the app opens on its landing page.
    app.open_example(0);
    app.mark_saved();
    assert!(app.path.is_none(), "built-in examples have no path");
    app.save_to(&path);
    assert_eq!(app.error, None);
    assert_eq!(app.path.as_deref(), Some(path.as_path()));

    let mut reopened = SimApp::new(Some(path.to_string_lossy().into_owned()), None, None);
    assert_eq!(reopened.error, None);
    assert_eq!(reopened.path.as_deref(), Some(path.as_path()));
    assert_eq!(reopened.views.tiles[0].state.type_name, "plot.3d");

    // A failed open keeps the previous file as the save target.
    reopened.open_path(&dir.join("missing.ssbx.json").to_string_lossy());
    assert!(reopened.error.is_some());
    assert_eq!(reopened.path.as_deref(), Some(path.as_path()));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn editor(block: &str, text: &str) -> Option<Editor> {
    Some(Editor {
        text: text.into(),
        ..Editor::new(block, &[])
    })
}

/// A new, empty model with one equations block added, as the diagram adds
/// it: named `equations1`.
fn new_model_with_equations(app: &mut SimApp) {
    app.new_model();
    canvas_edits(
        app,
        vec![simsandbox_session::diagram::Edit::Add {
            type_name: simsandbox_eq::registry::EQUATIONS.into(),
            at: [0.0, 0.0],
        }],
    );
}

#[test]
fn a_new_model_is_empty_and_built_by_adding_blocks() {
    let mut app = SimApp::new(None, None, None);
    app.new_model();
    let live = app.session.as_ref().unwrap();
    assert_eq!(live.model().title, "Untitled");
    assert!(live.model().file.blocks.is_empty());
    assert!(app.path.is_none());
    assert!(!app.has_unsaved());
    assert_eq!(
        app.focus,
        Some(Focus::Pane(crate::dock::Pane::Diagram)),
        "blocks are added on the diagram"
    );
    // An equations block, then its equations edited in place.
    new_model_with_equations(&mut app);
    app.editor = editor(
        "equations1",
        "state x = 1\nstate v = 0\ndx/dt = v\ndv/dt = -k*x",
    );
    app.apply_equations();
    assert!(
        app.editor.is_none(),
        "{:?}",
        app.editor.as_ref().map(|e| &e.error)
    );
    let live = app.session.as_ref().unwrap();
    assert_eq!(live.history().names(), ["equations1.x", "equations1.v"]);
}

#[test]
fn fusion_can_be_switched_off_and_on_keeping_parameters() {
    let mut app = SimApp::new(None, None, None);
    let e = &EXAMPLES[1];
    assert!(e.name.contains("oscillators"));
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    assert_eq!(m.groups.len(), 1, "the example is fused by default");
    let id = live.call(|s, _| s.ids["a"]).unwrap();
    live.call(move |s, _| s.set_param(id, "kappa", 0.8))
        .unwrap()
        .unwrap();

    app.set_fusion(false);
    let m = app.session.as_ref().unwrap().model();
    assert!(m.groups.is_empty());
    assert_eq!(m.file.fusion, simsandbox_file::Fusion::Off);
    assert_eq!(
        m.params.iter().find(|r| r.key == "a.kappa").unwrap().value,
        0.8
    );
    assert!(app.error.is_none());

    app.set_fusion(true);
    assert_eq!(app.session.as_ref().unwrap().model().groups.len(), 1);
}

#[test]
fn new_maps_and_formulas_get_the_right_method() {
    let mut app = SimApp::new(None, None, None);
    new_model_with_equations(&mut app);
    app.editor = editor("equations1", "x[n+1] = r*x*(1 - x)");
    app.apply_equations();
    assert!(app.editor.is_none());
    let method = |app: &SimApp| {
        app.session.as_ref().unwrap().model().file.blocks[0]
            .method
            .name
            .clone()
    };
    assert_eq!(method(&app), "iterate");

    app.editor = editor("equations1", "y = a*x^2");
    app.apply_equations();
    assert_eq!(method(&app), "evaluate");

    // Editing a formula block into a continuous one switches the method.
    app.editor = editor("equations1", "dy/dt = -a*y");
    app.apply_equations();
    assert_eq!(method(&app), "rk4");
}

#[test]
fn mistakes_keep_the_editor_open_and_the_model_running() {
    let mut app = SimApp::new(None, None, None);
    // Without a file the app opens on its landing page.
    app.open_example(0);
    app.mark_saved();
    app.editor = editor("lorenz", "dx/dt = -k*");
    app.apply_equations();
    let e = app.editor.as_ref().unwrap().error.as_deref().unwrap();
    assert!(e.contains("line 1, column 12"), "{e}");
    assert_eq!(app.session.as_ref().unwrap().model().title, "Lorenz system");
    assert_eq!(app.error, None);
}

#[test]
fn editing_a_block_keeps_parameter_values_that_still_exist() {
    let mut app = SimApp::new(None, None, None);
    let (name, text) = (EXAMPLES[2].name, EXAMPLES[2].text);
    app.open_text(name, text);
    let live = app.session.as_ref().unwrap();
    let id = live.call(|s, _| s.ids["ecosystem"]).unwrap();
    live.call(move |s, _| s.set_param(id, "alpha", 2.0))
        .unwrap()
        .unwrap();

    let edited = "dprey/dt = alpha*prey - beta*prey*predators\n\
                  dpredators/dt = delta*prey*predators - gamma*predators";
    app.editor = editor("ecosystem", edited);
    app.apply_equations();
    assert!(
        app.editor.is_none(),
        "{:?}",
        app.editor.as_ref().map(|e| &e.error)
    );
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    assert_eq!(m.title, name);
    assert_eq!(
        m.params.iter().find(|r| r.name == "alpha").unwrap().value,
        2.0
    );
    assert_eq!(
        live.history().names(),
        ["ecosystem.prey", "ecosystem.predators"]
    );
    // Both saved views still fit.
    assert_eq!(app.views.tiles.len(), 2);
}

#[test]
fn sliders_apply_while_dragged_only_for_real_time_models() {
    // (changed, dragged, drag stopped)
    let dragging = (true, true, false);
    let released = (false, false, true);
    let clicked = (true, false, false);
    for (real_time, case, expected) in [
        (true, dragging, true),
        (true, released, false),
        (true, clicked, true),
        (false, dragging, false),
        (false, released, true),
        (false, clicked, true),
    ] {
        let (c, d, s) = case;
        assert_eq!(
            apply_now(real_time, c, d, s),
            expected,
            "{real_time} {case:?}"
        );
    }
    // The examples: the Lorenz system is real-time.
    let mut app = SimApp::new(None, None, None);
    // Without a file the app opens on its landing page.
    app.open_example(0);
    app.mark_saved();
    let live = app.session.as_ref().unwrap();
    assert!(live.model().real_time);
}

#[test]
fn agent_blocks_change_their_update_order() {
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("grazing"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.rebuild(
        |f| f.blocks[1].update = Some("synchronous".into()),
        "changed",
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    let m = app.session.as_ref().unwrap().model();
    assert_eq!(m.file.blocks[1].update.as_deref(), Some("synchronous"));
    // An unknown order is kept, naming where it is written, while the run
    // goes on; it can be undone, as the first change can.
    app.rebuild(|f| f.blocks[1].update = Some("bogus".into()), "changed");
    let problem = app.diagram.problem().unwrap();
    assert!(problem.contains("sheep: update"), "{problem}");
    let order = |app: &SimApp| {
        let m = app.session.as_ref().unwrap().model();
        m.file.blocks[1].update.clone()
    };
    assert_eq!(order(&app).as_deref(), Some("synchronous"));
    app.undo_step(true);
    assert!(app.diagram.problem().is_none());
    app.undo_step(true);
    assert_ne!(order(&app).as_deref(), Some("synchronous"));
}

#[test]
fn values_display_compactly() {
    assert_eq!(format_value(28.0), "28");
    assert_eq!(format_value(8.0 / 3.0), "2.66667");
    assert_eq!(format_value(-0.5), "-0.5");
    assert_eq!(format_value(0.0), "0");
    assert_eq!(format_value(123456.0), "123456");
    assert_eq!(format_value(1e-7), "1e-7");
    assert_eq!(format_value(2.5e9), "2.5e9");
}

/// Apply canvas edits to the open model as the Diagram tab does.
pub(super) fn canvas_edits(app: &mut SimApp, edits: Vec<simsandbox_session::diagram::Edit>) {
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    let (speed, views, layout) = (app.speed, app.views.entries(), app.layout());
    let current = || {
        let (views, layout) = (views.clone(), layout.clone());
        live.call(move |s, _| s.save_json_with(speed, Some(views), Some(layout)))?
    };
    let outcomes = app.diagram.handle(edits, &app.registry, &current);
    app.diagram_outcomes(&m, outcomes);
}

/// Undo (`back`) or redo a canvas edit, as Ctrl+Z and Ctrl+Shift+Z do.
pub(super) fn canvas_step(app: &mut SimApp, back: bool) {
    app.undo_step(back);
}

#[test]
fn the_arrangement_is_saved_and_survives_rebuilds() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("oscillators"))
        .unwrap();
    app.open_text(e.name, e.text);
    // The standard arrangement is not written.
    assert!(!app.saved_text().unwrap().contains("\"layout\""));
    let tiles = app.tile_ids();
    assert_eq!(tiles.len(), 3);
    // The second view in a tab of its own; the diagram in a window.
    app.dock.own_tab(tiles[1]);
    app.dock.pop_out(&Pane::Diagram);
    let text = app.saved_text().unwrap();
    let (f, _) = simsandbox_file::ModelFile::from_json(&text).unwrap();
    let l = f.controls.layout.clone().expect("saved");
    let panes: Vec<String> = l.panes().iter().map(|p| format!("{p:?}")).collect();
    assert!(panes.iter().any(|p| p.contains("view:1")), "{panes:?}");
    assert!(panes.iter().any(|p| p.contains("diagram")), "{panes:?}");
    // Drawn, the popped-out diagram is a window of its own (here, with
    // no native windows, one inside the app).
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1000.0, 700.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.docked(ui));
    out.textures_delta.clear();
    assert_eq!(app.dock.popped, [Pane::Diagram]);
    // A canvas edit rebuilds the model: the window and the tab stay.
    canvas_edits(
        &mut app,
        vec![Edit::Rename {
            from: "b".into(),
            to: "c".into(),
        }],
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(app.dock.popped, [Pane::Diagram]);
    assert!(app.dock.panes().iter().any(|p| matches!(p, Pane::View(_))));
    // Opened again, the view has its own tab and the diagram is docked.
    app.open_text("again", &text);
    assert!(app.dock.popped.is_empty());
    assert!(app.dock.panes().iter().any(|p| matches!(p, Pane::View(_))));
    assert!(app.dock.panes().contains(&Pane::Diagram));
}

/// Draw one frame of Definitions.
fn inspect(app: &mut SimApp) {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(500.0, 900.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.definitions_tab(ui));
    out.textures_delta.clear();
}

#[test]
fn a_studys_runs_are_counted_as_its_design_makes_them() {
    let s =
        |v: serde_json::Value| -> simsandbox_file::Sampling { serde_json::from_value(v).unwrap() };
    let one = serde_json::json!({"param": "a.x"});
    let two = serde_json::json!({"param": "a.y", "points": 3});
    assert_eq!(study_runs(&s(serde_json::json!({"params": [one]}))), 400);
    assert_eq!(
        study_runs(&s(serde_json::json!({"params": [one, two]}))),
        300
    );
    assert_eq!(
        study_runs(&s(
            serde_json::json!({"design": "sobol", "params": [one], "count": 64, "replicates": 2})
        )),
        128
    );
    assert_eq!(
        study_runs(&s(
            serde_json::json!({"design": "list", "params": [one], "values": [[1.0], [2.0]]})
        )),
        2
    );
}

#[test]
fn a_block_inside_a_study_shows_its_models_values() {
    // ADR 0070: open the tuning study, pick its car: the cruise
    // model's values, as written, in Definitions.
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Tuning"))
        .unwrap();
    app.open_text(e.name, e.text);
    let file = app.session.as_ref().unwrap().model().file.clone();
    let st = app.studied(&file, "tuning").unwrap();
    assert!(st.keys.iter().any(|(k, _, _)| k == "car.m"));
    app.diagram.inside = vec!["tuning".into()];
    let o = simsandbox_session::render::RenderOptions {
        width: 900.0,
        height: 600.0,
        ..Default::default()
    };
    simsandbox_session::render::paint(&o, |ui| app.diagram_tab(ui));
    let values = app
        .diagram
        .inside_values(&["tuning".to_string()], "car")
        .unwrap();
    assert!(values.iter().any(|v| v.name == "m"), "{values:?}");
    app.diagram.canvas.selected = Some(crate::canvas::Selection::Block("car".into()));
    // SIMSANDBOX_SHOT=FILE.png writes Definitions as drawn, to look at.
    if let Ok(path) = std::env::var("SIMSANDBOX_SHOT_INSIDE") {
        let o = simsandbox_session::render::RenderOptions {
            width: 520.0,
            height: 900.0,
            ..Default::default()
        };
        let image = simsandbox_session::render::paint(&o, |ui| app.definitions_tab(ui));
        std::fs::write(path, simsandbox_session::render::png(&image).unwrap()).unwrap();
    }
    inspect(&mut app);
    assert_eq!(
        app.picked,
        [(Some("tuning".to_string()), "car".to_string())]
    );
}

#[test]
fn a_study_selected_shows_its_form() {
    // ADR 0070: what it varies comes from its model's parameters.
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Tuning"))
        .unwrap();
    app.open_text(e.name, e.text);
    let file = app.session.as_ref().unwrap().model().file.clone();
    let keys = app.study_keys(&file, "tuning");
    let names: Vec<&str> = keys.iter().map(|(k, _, _)| k.as_str()).collect();
    assert!(
        names.contains(&"cruise.ki") && names.contains(&"car.m"),
        "{names:?}"
    );
    assert!(app.study_keys(&file, "best").is_empty());
    app.diagram.canvas.selected = Some(crate::canvas::Selection::Block("tuning".into()));
    // SIMSANDBOX_SHOT=FILE.png writes Definitions as drawn, to look at.
    if let Ok(path) = std::env::var("SIMSANDBOX_SHOT") {
        let o = simsandbox_session::render::RenderOptions {
            width: 520.0,
            height: 900.0,
            ..Default::default()
        };
        let image = simsandbox_session::render::paint(&o, |ui| app.definitions_tab(ui));
        std::fs::write(path, simsandbox_session::render::png(&image).unwrap()).unwrap();
    }
    inspect(&mut app);
    assert_eq!(app.picked, [(None, "tuning".to_string())]);
}

#[test]
fn a_study_of_points_from_inputs_shows_no_ranges() {
    // ADR 0078: its values arrive through its inputs; drawing its form
    // writes no range into it.
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Searching"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.diagram.canvas.selected = Some(crate::canvas::Selection::Block("trials".into()));
    let o = simsandbox_session::render::RenderOptions {
        width: 520.0,
        height: 900.0,
        ..Default::default()
    };
    let image = simsandbox_session::render::paint(&o, |ui| app.definitions_tab(ui));
    if let Ok(path) = std::env::var("SIMSANDBOX_SHOT_INPUTS") {
        std::fs::write(path, simsandbox_session::render::png(&image).unwrap()).unwrap();
    }
    let file = app.session.as_ref().unwrap().model().file.clone();
    let trials = file.blocks.iter().find(|b| b.name == "trials").unwrap();
    let sample = trials.sample.as_ref().unwrap();
    assert!(sample
        .params
        .iter()
        .all(|p| p.range.is_none() && p.points.is_none()));
}

#[test]
fn a_value_typed_on_a_node_applies_to_the_running_model() {
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(2.0)).unwrap().unwrap();
    let m = live.model();
    app.diagram_outcomes(
        &m,
        vec![Outcome::SetValue {
            key: "car.m".into(),
            value: 1500.0,
        }],
    );
    let live = app.session.as_ref().unwrap();
    live.sync();
    let m = live.model();
    let row = m.params.iter().find(|r| r.key == "car.m").unwrap();
    assert_eq!(row.value, 1500.0);
    // No restart.
    assert!(live.status().time > 1.9);
}

#[test]
fn blocks_added_on_the_diagram_are_set_in_definitions_before_they_run() {
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    // A conversion with nothing wired in does not load: a draft.
    for type_name in ["units.convert", "eq.pendulum"] {
        let add = Edit::Add {
            type_name: type_name.into(),
            at: [0.0, 0.0],
        };
        app.edit_at(Scope::Model, add);
    }
    assert!(app.diagram.problem().is_some());
    // Its units and the new pendulum's values go into the draft.
    app.edit_at(
        Scope::Model,
        Edit::SetSetting {
            block: "convert1".into(),
            key: "from".into(),
            text: "km/h".into(),
        },
    );
    app.edit_at(
        Scope::Model,
        Edit::SetParam {
            block: "pendulum1".into(),
            param: "L".into(),
            value: 2.0,
        },
    );
    let draft = &app.diagram.document().unwrap().file;
    let block = |name: &str| draft.blocks.iter().find(|b| b.name == name).unwrap();
    assert_eq!(block("convert1").settings["from"], "km/h");
    assert_eq!(
        block("pendulum1").params["L"],
        simsandbox_file::ParamValue::Number(2.0)
    );
    // Both selected: Definitions shows each, from the draft.
    app.diagram.canvas.selected = Some(Selection::Many(vec![
        "convert1".into(),
        "pendulum1".into(),
        "leader".into(),
    ]));
    inspect(&mut app);
    assert_eq!(app.picked.len(), 3);
}

#[test]
fn open_nodes_are_saved_and_inner_values_are_every_uses_default() {
    use simsandbox_session::edit_use::How;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    let m = app.session.as_ref().unwrap().model();
    let open = vec!["car1".to_string(), "leader".to_string()];
    app.diagram_outcomes(&m, vec![Outcome::Opened(open.clone())]);
    let text = app.saved_text().unwrap();
    let (file, _) = simsandbox_file::ModelFile::from_json(&text).unwrap();
    assert_eq!(file.controls.open, open);
    // Opened again, the diagram opens the same nodes.
    let mut again = SimApp::new(None, None, None);
    again.open_text("again", &text);
    assert_eq!(again.diagram.canvas.open, open.into_iter().collect());
    // Inside the model the cars use, a value changes every use.
    let e = Edit::SetParam {
        block: "car".into(),
        param: "c".into(),
        value: 80.0,
    };
    app.diagram.inside = vec!["car1".into()];
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    let text = app.saved_text().unwrap();
    let current = move || Ok(text.clone());
    let outcomes = app
        .diagram
        .answer(vec![e], How::Original, &app.registry, &current);
    app.diagram_outcomes(&m, outcomes);
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.sync();
    let m = live.model();
    for car in ["car1", "car2", "car3"] {
        let key = format!("{car}/car.c");
        let row = m.params.iter().find(|r| r.key == key).unwrap();
        assert_eq!(row.value, 80.0, "{key}");
    }
}

#[test]
fn values_take_formulas_and_the_model_declares_parameters() {
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    let row = |app: &SimApp, key: &str| {
        let m = app.session.as_ref().unwrap().model();
        m.params.iter().find(|r| r.key == key).unwrap().clone()
    };
    // Type into a row as Definitions does, then carry out file edits.
    let type_in = |app: &mut SimApp, key: &str, typed: Typed| {
        let r = row(app, key);
        let (mut changes, mut file) = (Vec::new(), Vec::new());
        app.error = None;
        apply_typed(&r, typed, &mut changes, &mut file, &mut app.error);
        app.apply_changes(changes);
        for (scope, e) in file {
            app.edit_at(scope, e);
        }
        app.session.as_ref().unwrap().sync();
    };
    let declare = Edit::DeclareParam {
        name: "tau".into(),
        value: 8.0,
        unit: "s".into(),
    };
    app.edit_at(Scope::Model, declare);
    assert_eq!(row(&app, "tau").value, 8.0);
    // A block's value reads it.
    type_in(&mut app, "leader.T", Typed::Formula("tau / 2".into()));
    let t = row(&app, "leader.T");
    assert_eq!((t.value, t.formula.as_deref()), (4.0, Some("tau / 2")));
    // A formula that does not work is kept, with why (ADR 0125); the run
    // goes on with the one before, and Definitions shows the one typed.
    type_in(&mut app, "leader.T", Typed::Formula("kp".into()));
    assert!(app.diagram.problem().is_some() && app.error.is_none());
    type_in(&mut app, "leader.T", Typed::Formula("nope".into()));
    assert!(app.diagram.problem().unwrap().contains("nope"));
    assert_eq!(row(&app, "leader.T").formula.as_deref(), Some("tau / 2"));
    app.select("leader");
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(shown.contains("= nope"), "{shown}");
    app.undo_step(true);
    app.undo_step(true);
    assert!(app.diagram.problem().is_none());
    assert_eq!(row(&app, "leader.T").formula.as_deref(), Some("tau / 2"));
    // A use's own value takes a formula too; the model's parameters and
    // values inside uses stay numbers.
    type_in(&mut app, "car3.mass", Typed::Formula("2*1000".into()));
    assert_eq!(row(&app, "car3.mass").value, 2000.0);
    type_in(&mut app, "kp", Typed::Formula("2".into()));
    assert!(app.error.as_deref().unwrap().contains("is a number"));
    type_in(&mut app, "car1/car.c", Typed::Formula("kp".into()));
    assert!(app.error.as_deref().unwrap().contains("open the subsystem"));
    app.error = None;
    // A parameter a formula reads goes too: the model waits for the
    // formula, which a number replaces.
    app.edit_at(Scope::Model, Edit::RemoveParam { name: "tau".into() });
    assert!(app.diagram.problem().unwrap().contains("tau"));
    assert_eq!(row(&app, "tau").value, 8.0);
    type_in(&mut app, "leader.T", Typed::Number(6.0));
    assert!(app.diagram.problem().is_none());
    let t = row(&app, "leader.T");
    assert_eq!((t.value, t.formula), (6.0, None));
    let m = app.session.as_ref().unwrap().model();
    assert!(m.params.iter().all(|r| r.key != "tau"));
}

#[test]
fn a_clicked_curve_selects_its_block_until_the_diagram_picks_another() {
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    inspect(&mut app);
    // A curve inside a subsystem use selects the use.
    app.inspect_signal("car2/car.v");
    assert_eq!(app.picked, [(None, "car2".to_string())]);
    assert_eq!(
        app.diagram.canvas.selected,
        Some(Selection::Block("car2".into()))
    );
    inspect(&mut app);
    assert_eq!(app.picked, [(None, "car2".to_string())]);
    // Selecting on the diagram takes over.
    app.diagram.canvas.selected = Some(Selection::Block("leader".into()));
    inspect(&mut app);
    assert_eq!(app.picked, [(None, "leader".to_string())]);
    // A filter's signal has none.
    app.inspect_signal("energy");
    assert_eq!(app.picked, [(None, "leader".to_string())]);
}

#[test]
fn a_block_picked_in_a_model_expanded_in_place_shows_its_values() {
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    inspect(&mut app);
    // car1 expanded: its car is named by path on the canvas.
    app.diagram.canvas.selected = Some(Selection::Block("car1/car".into()));
    inspect(&mut app);
    assert_eq!(app.picked, [(Some("car1".to_string()), "car".to_string())]);
    let m = app.session.as_ref().unwrap().model();
    let t =
        crate::params::selected(&m.params, &m.file, Some("car1"), "car").expect("the car's values");
    assert!(t.rows.iter().any(|(k, _)| k == "c"), "{:?}", t.rows);
    assert!(app.error.is_none(), "{:?}", app.error);
}

/// The text a frame of `draw` paints, in one string.
pub(super) fn painted(app: &mut SimApp, draw: impl Fn(&mut SimApp, &mut egui::Ui)) -> String {
    fn walk(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut text = String::new();
    // Two frames: the first lays out, collapsing headers open on it.
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 2000.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| draw(app, ui));
        out.textures_delta.clear();
        text.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut text);
        }
    }
    text
}

#[test]
fn equations_are_edited_in_place_in_definitions() {
    // ADR 0118 step 3: a block's equations as text in its definition, a
    // mistake shown at its line; not in a window.
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let (name, text) = (EXAMPLES[2].name, EXAMPLES[2].text);
    app.open_text(name, text);
    app.diagram.canvas.selected = Some(Selection::Block("ecosystem".into()));
    let sheet = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(sheet.contains("Edit text"), "{sheet}");
    app.editor = editor("ecosystem", "dprey/dt = alpha*prey -");
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    for said in [
        "Show as a sheet",
        "How to write equations",
        "dprey/dt = alpha*prey -",
    ] {
        assert!(shown.contains(said), "{said} not in:\n{shown}");
    }
    // A mistake: the text kept, the mistake shown at its line.
    app.apply_equations();
    let e = app.editor.as_ref().unwrap().error.clone().unwrap();
    assert!(super::editors::error_at(&e).is_some(), "{e}");
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(shown.contains("  1 | dprey/dt = alpha*prey -"), "{shown}");
    assert!(shown.contains('^'), "{shown}");
    // Looked at again, the text the model has: with its mistake.
    app.editor = None;
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(shown.contains("dprey/dt = alpha*prey -"), "{shown}");
    app.editor = editor("ecosystem", "");
    // Put right, it applies and the sheet is back.
    app.editor.as_mut().unwrap().text = "dprey/dt = alpha*prey - beta*prey*predators\n\
                                         dpredators/dt = delta*prey*predators - gamma*predators"
        .into();
    app.apply_equations();
    assert!(
        app.editor.is_none(),
        "{:?}",
        app.editor.as_ref().map(|e| &e.error)
    );
    // Ctrl+Enter in the text applies it.
    app.editor = editor(
        "ecosystem",
        "dprey/dt = alpha*prey - beta*prey*predators\n\
                                            dpredators/dt = delta*prey*predators - gamma*predators",
    );
    let ctx = egui::Context::default();
    let frame = |app: &mut SimApp, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 2000.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.definitions_tab(ui));
        out.textures_delta.clear();
    };
    frame(&mut app, vec![]);
    // Focused, as a click in the text would.
    ctx.memory_mut(|m| m.request_focus(egui::Id::new(super::editors::EQUATION_TEXT)));
    frame(&mut app, vec![]);
    let enter = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            ctrl: true,
            ..Default::default()
        },
    };
    frame(&mut app, vec![enter]);
    assert!(
        app.editor.is_none(),
        "{:?}",
        app.editor.as_ref().map(|e| (&e.text, &e.error))
    );
}

#[test]
fn a_mistake_is_found_at_its_line_and_column() {
    use super::editors::error_at;
    assert_eq!(
        error_at("parse error at line 3, column 12: expected"),
        Some((3, 12))
    );
    assert_eq!(error_at("line 2: unknown name"), Some((2, 1)));
    assert_eq!(error_at("no such block"), None);
}

#[test]
fn find_goes_to_a_blocks_row_or_the_models_own() {
    // ADR 0118 point 5: a block, parameter or input by name; choosing one
    // shows its definition at its row.
    use super::find::{found_id, matches, Found, FoundRow};
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_text(e.name, e.text);
    let m = app.session.as_ref().unwrap().model();
    let found = matches(&m, "POLE_MASS");
    assert_eq!(
        found.first(),
        Some(&Found::Row("cartpole.pole_mass".into()))
    );
    assert_eq!(
        matches(&m, "contr").first(),
        Some(&Found::Block("control".into()))
    );
    assert!(matches(&m, "  ").is_empty());
    drop(m);
    let ctx = egui::Context::default();
    app.go_to(&ctx, &Found::Row("cartpole.pole_mass".into()));
    assert_eq!(
        app.diagram.canvas.selected,
        Some(crate::canvas::Selection::Block("cartpole".into()))
    );
    assert_eq!(app.focus, Some(Focus::Pane(crate::dock::Pane::Definitions)));
    // Its row is drawn there, scrolled to and marked.
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 900.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.definitions_tab(ui))
            .textures_delta
            .clear();
    }
    let row: FoundRow = ctx.data(|d| d.get_temp(found_id())).unwrap();
    assert!(row.scrolled, "{row:?}");
    // A parameter of the model's own: the model's definition.
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.select("car1");
    app.go_to(&ctx, &Found::Row("kp".into()));
    assert_eq!(app.diagram.canvas.selected, None);
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(shown.contains("Its parameters"), "{shown}");
}

#[test]
fn the_overviews_values_have_pins() {
    // ADR 0118 point 5: a pin on every value row, wherever it is drawn.
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_text(e.name, e.text);
    let shown = painted(&mut app, |app, ui| app.overview_tab(ui));
    assert!(shown.matches('📌').count() >= 2, "{shown}");
}

#[test]
fn definitions_shows_the_model_a_view_or_a_draft() {
    // ADR 0118 point 4: nothing selected, the model itself; a view, its
    // layers; a block waiting as a draft, what it waits for.
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.diagram.canvas.selected = None;
    let model = painted(&mut app, |app, ui| app.definitions_tab(ui));
    for said in [
        "the model",
        "Its parameters",
        "kp",
        "ki",
        "Models it uses more than once",
        "follower × 3",
    ] {
        assert!(model.contains(said), "{said} not in:\n{model}");
    }
    // A scene, selected on the diagram.
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Grab the bob"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.select("view:0");
    let view = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(view.contains("a view") && view.contains("Layers"), "{view}");
    assert!(!view.contains("Its parameters"), "{view}");
    // Leaving it shows the model again.
    app.diagram.canvas.selected = None;
    app.inspected_view = None;
    let model = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(model.contains("Its parameters"), "{model}");
    // A conversion added alone waits for its input: a draft.
    canvas_edits(
        &mut app,
        vec![Edit::Add {
            type_name: simsandbox_eq::convert::CONVERT.into(),
            at: [0.0, 0.0],
        }],
    );
    let name = app
        .diagram
        .document()
        .and_then(|d| {
            d.file
                .blocks
                .iter()
                .find(|b| b.type_name == simsandbox_eq::convert::CONVERT)
        })
        .map(|b| b.name.clone())
        .expect("a draft with the conversion");
    app.select(&name);
    let draft = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(
        draft.contains("the run uses the version before") && draft.contains("As edited"),
        "{draft}"
    );
}

#[test]
fn the_mechanism_editor_shows_the_selected_joint_or_body_or_itself() {
    // ADR 0118 step 4, ADR 0119: beside the sketch, only what is selected.
    use crate::canvas::Selection;
    use simsandbox_session::sketch_paint::Part;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.diagram.canvas.selected = Some(Selection::Block("cartpole".into()));
    let shows = |app: &mut SimApp, part: Option<Part>| {
        app.mech_open = part.map(|p| ("cartpole".to_string(), p));
        painted(app, |app, ui| app.definitions_tab(ui))
    };
    let joint = shows(&mut app, Some(Part::Joint(1)));
    for said in [
        "Joint",
        "carries",
        "pole",
        "select",
        "joins it to",
        "stops (lower, upper), rad",
        "Ports of hinge",
        "hinge_angle",
    ] {
        assert!(joint.contains(said), "{said} not in:\n{joint}");
    }
    assert!(!joint.contains("Mass from shape"), "{joint}");
    let body = shows(&mut app, Some(Part::Body(1)));
    for said in [
        "Body",
        "hinge",
        "mass, kg",
        "inertia, kg·m²",
        "Mass from shape",
        "Loads on pole",
        "pole_fx",
    ] {
        assert!(body.contains(said), "{said} not in:\n{body}");
    }
    assert!(!body.contains("stops (lower, upper)"), "{body}");
    assert!(!body.contains("Ports of hinge"), "{body}");
    let itself = shows(&mut app, None);
    for said in ["Press a body or a joint", "g, m/s^2", "Every body's pose"] {
        assert!(itself.contains(said), "{said} not in:\n{itself}");
    }
    assert!(!itself.contains("Loads on"), "{itself}");
    // No table of every body (ADR 0119 point 1).
    assert!(!itself.contains("All bodies"), "{itself}");
    // A change that is refused says why, whatever is selected.
    let weld = {
        let m = app.session.as_ref().unwrap().model();
        let b = m.file.blocks.iter().find(|b| b.name == "cartpole").unwrap();
        let mut bodies = b.bodies.clone();
        bodies[0].insert("kind".into(), "fixed".into());
        simsandbox_session::diagram::Edit::SetMechanism {
            block: "cartpole".into(),
            bodies,
            settings: b.settings.clone(),
            renames: Vec::new(),
        }
    };
    canvas_edits(&mut app, vec![weld]);
    let refused = shows(&mut app, None);
    assert!(
        refused.contains("the run uses the version before")
            && refused.contains("bodies[0].damping"),
        "{refused}"
    );
}

#[test]
fn a_covered_body_is_selected_from_its_joint() {
    // ADR 0119: the panel's names are links, so a part that others cover
    // in the sketch is still reached.
    use crate::canvas::Selection;
    use simsandbox_session::sketch_paint::Part;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.diagram.canvas.selected = Some(Selection::Block("cartpole".into()));
    app.mech_open = Some(("cartpole".into(), Part::Joint(1)));
    // Its joint's panel, the joint's body, that body's joint again, and
    // the body the joint hangs from.
    for (link, to) in [
        ("pole", Part::Body(1)),
        ("hinge", Part::Joint(1)),
        ("select", Part::Body(0)),
    ] {
        press_text(&mut app, link, |app, ui| app.definitions_tab(ui));
        assert_eq!(app.mech_open, Some(("cartpole".to_string(), to)), "{link}");
    }
}

/// `draw` pressed on the last text painted that is exactly `label`.
pub(super) fn press_text(app: &mut SimApp, label: &str, draw: impl Fn(&mut SimApp, &mut egui::Ui)) {
    fn find(shape: &egui::Shape, label: &str, at: &mut Option<egui::Pos2>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                *at = Some(t.visual_bounding_rect().center());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, label, at)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut at = None;
    for frame in 0..5 {
        let events = match (frame, at) {
            (2, Some(p)) => vec![egui::Event::PointerMoved(p)],
            (3 | 4, Some(pos)) => vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: frame == 3,
                modifiers: egui::Modifiers::NONE,
            }],
            _ => Vec::new(),
        };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 2000.0),
            )),
            time: Some(frame as f64 * 0.05),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| draw(app, ui));
        out.textures_delta.clear();
        if frame < 2 {
            at = None;
            for c in &out.shapes {
                find(&c.shape, label, &mut at);
            }
            assert!(frame == 0 || at.is_some(), "no text '{label}'");
        }
    }
}

#[test]
fn a_selected_block_is_edited_in_definitions() {
    // ADR 0118 step 2: one block of the model shows what it does, its
    // editor, then its parameters in Definitions; several blocks, each
    // with its values (step 6).
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_text(e.name, e.text);
    app.diagram.canvas.selected = Some(Selection::Block("control".into()));
    let defined = painted(&mut app, |app, ui| app.definitions_tab(ui));
    for said in [
        "control",
        "Equations",
        "Plot",
        "On the node",
        "Parameters and inputs",
        "umax",
    ] {
        assert!(defined.contains(said), "{said} not in:\n{defined}");
    }
    let at = |s: &str| defined.find(s).unwrap();
    assert!(at("Plot") < at("Equations") && at("Equations") < at("Parameters and inputs"));

    // A block with no editor of its own: its parameters alone.
    app.diagram.canvas.selected = Some(Selection::Block("hand".into()));
    let defined = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(defined.contains("Parameters and inputs"), "{defined}");

    // Several: each with its values.
    app.diagram.canvas.selected = Some(Selection::Many(vec!["hand".into(), "control".into()]));
    let several = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(several.contains("Selected: 2 blocks"), "{several}");
    assert!(several.contains("umax"), "{several}");
}

#[test]
fn definitions_draws_a_use_and_a_block_inside_one_with_computed_values() {
    use crate::canvas::Selection;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    inspect(&mut app);
    app.diagram.canvas.selected = Some(Selection::Block("car2".into()));
    inspect(&mut app);
    app.show_computed = true;
    inspect(&mut app);
    // Inside a used model: the block's values in its use.
    app.diagram.inside = vec!["car1".into()];
    app.diagram.canvas.selected = Some(Selection::Block("car".into()));
    let inside = painted(&mut app, |app, ui| app.definitions_tab(ui));
    for said in ["car", "in car1", "used 3 times", "dv/dt = (F - c*v)/m"] {
        assert!(inside.contains(said), "{said} not in:\n{inside}");
    }
    assert!(app.error.is_none(), "{:?}", app.error);
}

#[test]
fn data_edits_apply_live_and_canvas_edits_undo() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(5.0)).unwrap().unwrap();
    let shown = |app: &SimApp| app.views.entries()[1].bind["y"].signals();

    // A data edit: the second view also shows the speed; the run goes
    // on.
    canvas_edits(
        &mut app,
        vec![Edit::Bind {
            from: "car.v".into(),
            to: "view:1.y".into(),
            many: true,
        }],
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(shown(&app), ["cruise.F", "car.v"]);
    assert!(app.session.as_ref().unwrap().status().time > 4.9);
    // A filter added and moved on the canvas, kept with the model.
    canvas_edits(&mut app, vec![Edit::AddFilter { at: [500.0, 300.0] }]);
    canvas_edits(
        &mut app,
        vec![Edit::Move {
            block: "filter:signal1".into(),
            at: [520.0, 310.0],
        }],
    );
    let live = app.session.as_ref().unwrap();
    live.sync();
    let filters = live.model().filters.clone();
    assert_eq!(filters[0].name, "signal1");
    let saved = app.saved_text().unwrap();
    assert!(
        saved.contains("\"canvas\": [\n            520.0") || saved.contains("520.0"),
        "{saved}"
    );
    assert!(app.session.as_ref().unwrap().status().time > 4.9);

    // Undo steps back through them without a restart.
    canvas_step(&mut app, true); // the move
    canvas_step(&mut app, true); // the filter
    let live = app.session.as_ref().unwrap();
    live.sync();
    assert!(live.model().filters.is_empty());
    canvas_step(&mut app, true); // the binding
    assert_eq!(shown(&app), ["cruise.F"]);
    assert!(app.session.as_ref().unwrap().status().time > 4.9);
    canvas_step(&mut app, false); // redo the binding
    assert_eq!(shown(&app), ["cruise.F", "car.v"]);

    // A model edit that does not load waits as a draft; undoing it
    // goes back to the running model.
    canvas_edits(
        &mut app,
        vec![Edit::Delete {
            block: "cruise".into(),
        }],
    );
    // Removing cruise leaves car.F open: a draft, the run goes on.
    assert!(app.diagram.problem().is_some());
    canvas_step(&mut app, true);
    assert!(
        app.diagram.problem().is_none(),
        "{:?}",
        app.diagram.problem()
    );
    let live = app.session.as_ref().unwrap();
    assert!(live.model().file.blocks.iter().any(|b| b.name == "cruise"));
    assert!(app.error.is_none(), "{:?}", app.error);
}

#[test]
fn a_probe_a_filter_and_the_recorder_are_edited_in_definitions() {
    // ADR 0118 point 6: their settings where they are defined, not in
    // windows; a double-click (Open) shows them there.
    use super::definitions::DataForm;
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    canvas_edits(
        &mut app,
        vec![
            Edit::AddProbe { at: [500.0, 300.0] },
            Edit::AddRecorder { at: [500.0, 400.0] },
            Edit::AddFilter { at: [500.0, 200.0] },
        ],
    );
    app.session.as_ref().unwrap().sync();
    assert!(app.error.is_none(), "{:?}", app.error);
    // The probe: its timing, keep and file, with Apply.
    app.show_definition("probe:probe1");
    assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
    let probe = painted(&mut app, |app, ui| app.definitions_tab(ui));
    for said in [
        "probe1",
        "probe",
        "Records nothing yet",
        "Every",
        "Keep",
        "File",
        "Apply",
    ] {
        assert!(probe.contains(said), "{said} not in:\n{probe}");
    }
    assert!(matches!(app.data_form, Some(DataForm::Probe(_))));
    // An edit to it elsewhere shows at once.
    let mut p = app.session.as_ref().unwrap().model().probes[0].clone();
    p.to = Some("out.csv".into());
    app.edit_at(Scope::Model, Edit::SetProbe { probe: p });
    app.session.as_ref().unwrap().sync();
    let probe = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(probe.contains("out"), "{probe}");
    // The recorder.
    app.show_definition("recorder");
    let recorder = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(
        recorder.contains("Recorder") && recorder.contains("Memory"),
        "{recorder}"
    );
    // The filter: its formula, applied in its place; then removed.
    app.show_definition("filter:signal1");
    let filter = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(
        filter.contains("signal1") && filter.contains("Its formula"),
        "{filter}"
    );
    let Some(DataForm::Filter(f)) = app.data_form.as_mut() else {
        panic!("a filter's form");
    };
    assert_eq!(f.expr, "t");
    f.expr = "2*car.v".into();
    app.apply_filter(false);
    let m = app.session.as_ref().unwrap().model();
    assert_eq!(m.filters[0].expr(), Some("2*car.v"));
    assert!(m.filters[0].canvas.is_some(), "keeps its place");
    drop(m);
    // A mistake is shown, not applied.
    painted(&mut app, |app, ui| app.definitions_tab(ui));
    if let Some(DataForm::Filter(f)) = app.data_form.as_mut() {
        f.expr = "2*nothing.here".into();
    }
    app.apply_filter(false);
    let Some(DataForm::Filter(f)) = &app.data_form else {
        panic!("the form stays");
    };
    assert!(!f.problems.is_empty());
    assert_eq!(
        app.session.as_ref().unwrap().model().filters[0].expr(),
        Some("2*car.v")
    );
    app.apply_filter(true);
    assert!(app.session.as_ref().unwrap().model().filters.is_empty());
    // Data… adds a signal and opens it in Definitions.
    let added = app.add_filter(None).unwrap();
    app.show_definition(&format!("filter:{added}"));
    assert_eq!(
        app.diagram.canvas.selected,
        Some(crate::canvas::Selection::Block(format!("filter:{added}")))
    );
}

#[test]
fn a_promoted_filter_becomes_a_block_feeding_the_model() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    canvas_edits(&mut app, vec![Edit::AddFilter { at: [500.0, 300.0] }]);
    let live = app.session.as_ref().unwrap();
    let entries = vec![simsandbox_file::FilterEntry::expression(
        "push",
        "cruise.F",
        Vec::new(),
    )];
    live.call(move |s, _| s.set_filters(entries))
        .unwrap()
        .unwrap();
    canvas_edits(
        &mut app,
        vec![
            Edit::Disconnect { to: "car.F".into() },
            Edit::PromoteConnect {
                filter: "push".into(),
                to: "car.F".into(),
            },
        ],
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(
        app.diagram.problem().is_none(),
        "{:?}",
        app.diagram.problem()
    );
    let m = app.session.as_ref().unwrap().model();
    assert!(m.file.blocks.iter().any(|b| b.name == "push"));
    assert!(m
        .file
        .connections
        .iter()
        .any(|c| c.from == "push.push" && c.to == "car.F"));
    assert!(m.filters.is_empty());
}

#[test]
fn a_dragged_run_is_saved_beside_the_model_and_replayed() {
    let dir = std::env::temp_dir().join(format!("simsandbox-runs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Drag the bob"))
        .unwrap();
    app.open_text(e.name, e.text);
    let model = dir.join("drag.ssbx.json");
    app.save_to(&model);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    live.call(|s, _| s.restart()).unwrap().unwrap();
    live.call(|s, _| s.run_until(0.5)).unwrap().unwrap();
    // The view's pointer, as the dock sends it; a repeat is not recorded.
    for [x, y, down] in [[1.0, 0.0, 1.0], [1.0, 0.0, 1.0]] {
        for (k, v) in [("x", x), ("y", y), ("down", down)] {
            app.send_input(format!("hand.{k}"), v);
        }
        app.session.as_ref().unwrap().sync();
    }
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(1.0)).unwrap().unwrap();
    app.send_input("hand.down".into(), 0.0);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(1.5)).unwrap().unwrap();
    let theta = |app: &SimApp| {
        app.session
            .as_ref()
            .unwrap()
            .call(|s, _| {
                let h = s.signals();
                let k = h.names().iter().position(|n| n == "bob.theta").unwrap();
                h.points(k)
                    .iter()
                    .map(|p| p.y.to_bits())
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    let reference = theta(&app);
    assert_eq!(live.call(|s, _| s.recorded().len()).unwrap(), 3);

    app.save_run("pull", "dragged right");
    let runs = runs::runs_beside(&model);
    assert_eq!(runs.len(), 1);
    let (path, run) = &runs[0];
    assert!(path.ends_with("drag.pull.run.json"));
    assert_eq!((run.name.as_str(), run.track.len()), ("pull", 3));
    assert!(runs::fits_disk(run, &model, &app.registry));
    // Opening it replays the drag bit for bit.
    app.open_run(path);
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    assert!(live.call(|s, _| s.replaying()).unwrap());
    live.call(|s, _| s.run_until(1.5)).unwrap().unwrap();
    assert_eq!(theta(&app), reference);
    // As the model's schedule, every run applies it.
    let run = run.clone();
    app.use_as_schedule(&run, "pull");
    let m = app.session.as_ref().unwrap().model();
    assert_eq!(m.file.run.inputs.len(), 3);
    assert!(runs::utc_now().ends_with('Z') && runs::utc_now().len() == 20);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Frames of the first scene tile, drawn from the live recording with
/// `events` each, as the dock draws it; what its grabs sent goes to the
/// session as the dock sends it.
fn grab_frames(app: &mut SimApp, ctx: &egui::Context, frames: Vec<Vec<egui::Event>>) {
    for events in frames {
        let sent = {
            let live = app.session.as_ref().unwrap();
            let h = live.history();
            let recorded = simsandbox_views::Recorded::single(&h);
            let views = &mut app.views;
            let t = views.registry.get("plot.scene").unwrap();
            let tile = views
                .tiles
                .iter_mut()
                .find(|t| t.state.type_name == "plot.scene")
                .unwrap();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| tile.state.show(ui, t, recorded));
            out.textures_delta.clear();
            tile.state.grabs()
        };
        for (block, p) in sent {
            app.send_pointer(&block, &p);
        }
        app.session.as_ref().unwrap().sync();
    }
}

#[test]
fn a_grabbed_run_is_saved_and_replayed_bit_for_bit_in_the_worker_and_headless() {
    let dir = std::env::temp_dir().join(format!("simsandbox-grab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Grab the bob"))
        .unwrap();
    // The bob made as large as the picture, so a press anywhere on the
    // plot lands on it.
    let text = e.text.replace("\"radius\": 0.1", "\"radius\": 5.0");
    assert_ne!(text, e.text);
    app.open_text(e.name, &text);
    assert!(app.error.is_none(), "{:?}", app.error);
    let model = dir.join("grab.ssbx.json");
    app.save_to(&model);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    live.call(|s, _| s.restart()).unwrap().unwrap();
    live.call(|s, _| s.run_until(0.5)).unwrap().unwrap();
    let ctx = egui::Context::default();
    let button = |p, pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let (a, b) = (egui::pos2(300.0, 300.0), egui::pos2(500.0, 250.0));
    // Drawn twice to settle, pressed on the bob, held while the model
    // runs, dragged, and let go.
    grab_frames(
        &mut app,
        &ctx,
        vec![
            vec![],
            vec![],
            vec![egui::Event::PointerMoved(a)],
            vec![button(a, true)],
        ],
    );
    let run = |app: &SimApp, t: f64| {
        let live = app.session.as_ref().unwrap();
        live.call(move |s, _| s.run_until(t)).unwrap().unwrap();
    };
    run(&app, 0.7);
    grab_frames(&mut app, &ctx, vec![vec![egui::Event::PointerMoved(b)]]);
    run(&app, 1.0);
    grab_frames(&mut app, &ctx, vec![vec![button(b, false)]]);
    run(&app, 1.5);
    let live = app.session.as_ref().unwrap();
    let track = live.call(|s, _| s.recorded().to_vec()).unwrap();
    let keys: Vec<&str> = track.iter().map(|e| e.key.as_str()).collect();
    // Pressed (x, y, down, picked), moved (x, y), let go (down, picked).
    assert_eq!(
        keys,
        [
            "hand.x",
            "hand.y",
            "hand.down",
            "hand.picked",
            "hand.x",
            "hand.y",
            "hand.down",
            "hand.picked"
        ],
        "{track:?}"
    );
    let value = |k: usize| track[k].value;
    assert_eq!(
        (value(2), value(3), value(6), value(7)),
        (1.0, 0.0, 0.0, -1.0)
    );
    // Moved right and up on screen: right and up in the scene.
    assert!(value(4) > value(0) && value(5) > value(1), "{track:?}");
    let signals = |app: &SimApp| {
        app.session
            .as_ref()
            .unwrap()
            .call(|s, _| {
                let h = s.signals();
                ["bob.theta", "bob.x", "hand.picked"].map(|n| {
                    let k = h.names().iter().position(|m| m == n).unwrap();
                    h.points(k)
                        .iter()
                        .map(|p| p.y.to_bits())
                        .collect::<Vec<_>>()
                })
            })
            .unwrap()
    };
    let reference = signals(&app);
    // The grab moved the bob: the run differs from one left alone.
    let alone = simsandbox_session::run::run(&text, &app.registry, Some(1.5), None).unwrap();
    let theta = |r: &simsandbox_session::run::Results| -> Vec<u64> {
        let o = r.outputs.iter().find(|o| o.name == "bob.theta").unwrap();
        o.values.iter().map(|x| x.to_bits()).collect()
    };
    assert_eq!(theta(&alone).len(), reference[0].len());
    assert_ne!(theta(&alone), reference[0]);

    // Saved as a run and opened: the worker replays it bit for bit.
    app.save_run("grab", "pulled right");
    let runs = runs::runs_beside(&model);
    let (path, saved) = &runs[0];
    assert_eq!(saved.track.len(), 8);
    app.open_run(path);
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    assert!(live.call(|s, _| s.replaying()).unwrap());
    live.call(|s, _| s.run_until(1.5)).unwrap().unwrap();
    assert_eq!(signals(&app), reference);
    // Headless, as `simsandbox run MODEL --inputs RUN` reads it.
    let replay = simsandbox_session::runs::model_and_track(
        &model.to_string_lossy(),
        Some(&path.to_string_lossy()),
        &app.registry,
    )
    .unwrap();
    let headless = simsandbox_session::run::run_with(
        &replay.text,
        &app.registry,
        Some(1.5),
        None,
        replay.recorded,
    )
    .unwrap();
    assert_eq!(theta(&headless), reference[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probes_added_on_the_canvas_record_and_save_their_files() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    let dir = std::env::temp_dir().join(format!("simsandbox-app-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    app.path = Some(dir.join("cruise.ssbx.json"));
    let live = app.session.as_ref().unwrap();
    // Paused: running live, a slow machine passes t = 2 before the
    // probe is wired.
    live.set_running(false);
    live.call(|s, _| s.run_until(1.0)).unwrap().unwrap();
    canvas_edits(&mut app, vec![Edit::AddProbe { at: [600.0, 0.0] }]);
    canvas_edits(
        &mut app,
        vec![Edit::Bind {
            from: "car.v".into(),
            to: "probe:probe1.record".into(),
            many: true,
        }],
    );
    let mut probe = app.session.as_ref().unwrap().model().probes[0].clone();
    assert_eq!(probe.record, ["car.v"]);
    probe.to = Some("speed.csv".into());
    canvas_edits(&mut app, vec![Edit::SetProbe { probe }]);
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    // Not restarted: the probe records from t = 1 on.
    assert!(live.status().time > 0.9);
    live.call(|s, _| s.run_until(2.0)).unwrap().unwrap();
    app.save_probe_data();
    assert!(app.error.is_none(), "{:?}", app.error);
    let csv = std::fs::read_to_string(dir.join("speed.csv")).unwrap();
    // From when it was wired, at every step since.
    let t: Vec<f64> = csv
        .lines()
        .skip(1)
        .map(|l| l.split(',').next().unwrap().parse().unwrap())
        .collect();
    assert!(t.len() > 2 && t[0] > 0.9, "{csv}");
    assert!(
        t.windows(2).all(|w| (w[1] - w[0] - 0.05).abs() < 1e-9),
        "{csv}"
    );
    // Saved with the model, and undone without a restart.
    assert!(app.saved_text().unwrap().contains("\"to\": \"speed.csv\""));
    canvas_step(&mut app, true);
    canvas_step(&mut app, true);
    canvas_step(&mut app, true);
    let live = app.session.as_ref().unwrap();
    live.sync();
    assert!(live.model().probes.is_empty());
    assert!(live.status().time > 1.9);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn canvas_edits_apply_when_the_model_loads_and_wait_as_a_draft_otherwise() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(5.0)).unwrap().unwrap();
    let id = live.call(|s, _| s.ids["cruise"]).unwrap();
    live.call(move |s, _| s.set_param(id, "kp", 900.0))
        .unwrap()
        .unwrap();

    // Moving only saves the layout: the run goes on.
    canvas_edits(
        &mut app,
        vec![Edit::Move {
            block: "car".into(),
            at: [10.0, 20.0],
        }],
    );
    let live = app.session.as_ref().unwrap();
    live.sync();
    assert!(live.status().time > 4.9);
    assert_eq!(live.model().file.blocks[0].canvas, Some([10.0, 20.0]));

    // Removing a wire leaves an input open: kept as a draft, the run
    // goes on.
    canvas_edits(&mut app, vec![Edit::Disconnect { to: "car.F".into() }]);
    let problem = app.diagram.problem().unwrap().to_string();
    assert!(problem.contains("car.F"), "{problem}");
    assert!(app.session.as_ref().unwrap().status().time > 4.9);
    // Wiring it again is what runs already: the run goes on.
    canvas_edits(
        &mut app,
        vec![Edit::Connect {
            from: "cruise.F".into(),
            to: "car.F".into(),
        }],
    );
    assert!(
        app.diagram.problem().is_none(),
        "{:?}",
        app.diagram.problem()
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.sync();
    let m = live.model();
    assert!(live.status().time > 4.9);
    assert!(m
        .file
        .connections
        .iter()
        .any(|c| c.from == "cruise.F" && c.to == "car.F"));
    assert_eq!(
        m.params
            .iter()
            .find(|r| r.key == "cruise.kp")
            .unwrap()
            .value,
        900.0
    );
    assert_eq!(m.file.blocks[0].canvas, Some([10.0, 20.0]));
    assert!(
        m.file.blocks.iter().all(|b| b.canvas.is_some()),
        "the layout is fixed"
    );
}

/// `a.x -> b.u`, `b.y -> c.w`: three blocks of typed equations.
const CHAIN: &str = r#"{"format": 1, "blocks": [
    {"name": "a", "type": "eq.equations", "equations":
        ["param k [1/s] = 1", "state x [m] = 1", "dx/dt = -k*x [m/s]"]},
    {"name": "b", "type": "eq.equations", "equations":
        ["input u [m]", "param g = 2", "y = g*u [m]"], "method": {"name": "evaluate"}},
    {"name": "c", "type": "eq.equations", "equations":
        ["input w [m]", "state z [m*s] = 0", "dz/dt = w [m]"]}],
    "connections": [{"from": "a.x", "to": "b.u"}, {"from": "b.y", "to": "c.w"}]}"#;

fn chain() -> SimApp {
    let mut app = SimApp::new(None, None, None);
    app.open_text("chain", CHAIN);
    assert!(app.error.is_none(), "{:?}", app.error);
    app.session.as_ref().unwrap().set_running(false);
    app.mark_saved();
    app
}

fn equations(block: &str, lines: &[&str]) -> Edit {
    Edit::SetEquations {
        block: block.into(),
        equations: lines.iter().map(|l| l.to_string()).collect(),
    }
}

fn wire(from: &str, to: &str) -> Edit {
    Edit::Connect {
        from: from.into(),
        to: to.into(),
    }
}

/// The model's blocks and wires as saved, places and order apart.
fn model_of(app: &SimApp) -> (Vec<serde_json::Value>, Vec<serde_json::Value>, String) {
    let v: serde_json::Value = serde_json::from_str(&app.saved_text().unwrap()).unwrap();
    let mut blocks = v["blocks"].as_array().unwrap().clone();
    for b in &mut blocks {
        b.as_object_mut().unwrap().remove("canvas");
    }
    let mut wires = v["connections"].as_array().unwrap().clone();
    wires.sort_by_key(|w| w.to_string());
    (blocks, wires, v["params"].to_string())
}

#[test]
fn edits_of_several_blocks_work_in_any_order() {
    // ADR 0125: each of these alone stops the model from working; together
    // they work, in whatever order they are made.
    let formula = Edit::SetFormula {
        block: "b".into(),
        param: "g".into(),
        formula: "2*gain".into(),
    };
    let declare = Edit::DeclareParam {
        name: "gain".into(),
        value: 3.0,
        unit: String::new(),
    };
    let cases: Vec<(&str, Vec<Edit>)> = vec![
        (
            "an output renamed",
            vec![
                equations(
                    "a",
                    &[
                        "param k [1/s] = 1",
                        "state pos [m] = 1",
                        "dpos/dt = -k*pos [m/s]",
                    ],
                ),
                wire("a.pos", "b.u"),
            ],
        ),
        (
            "another unit, along the chain",
            vec![
                equations(
                    "a",
                    &[
                        "param k [1/s] = 1",
                        "state x [kg] = 1",
                        "dx/dt = -k*x [kg/s]",
                    ],
                ),
                equations("b", &["input u [kg]", "param g = 2", "y = g*u [kg]"]),
                equations(
                    "c",
                    &["input w [kg]", "state z [kg*s] = 0", "dz/dt = w [kg]"],
                ),
            ],
        ),
        (
            "an input added",
            vec![
                equations(
                    "b",
                    &[
                        "input u [m]",
                        "input v [m]",
                        "param g = 2",
                        "y = g*u + v [m]",
                    ],
                ),
                wire("a.x", "b.v"),
            ],
        ),
        ("a formula of a new parameter", vec![formula, declare]),
        (
            "a wire moved",
            vec![
                Edit::Disconnect { to: "c.w".into() },
                equations("c", &["input u [m]", "state z [m*s] = 0", "dz/dt = u [m]"]),
                wire("b.y", "c.u"),
            ],
        ),
    ];
    for (what, edits) in cases {
        // A wire can only be drawn between ports of blocks there are: all
        // these are, so every order can be made.
        let mut orders = vec![(0..edits.len()).collect::<Vec<_>>()];
        orders.push((0..edits.len()).rev().collect());
        if edits.len() == 3 {
            orders.extend([vec![1, 0, 2], vec![1, 2, 0], vec![0, 2, 1], vec![2, 0, 1]]);
        }
        let mut whole = chain();
        let first = model_of(&whole);
        canvas_edits(&mut whole, edits.clone());
        assert!(
            whole.diagram.problem().is_none(),
            "{what}: {:?}",
            whole.diagram.problem()
        );
        assert_ne!(model_of(&whole), first, "{what}");
        let mut waited = 0;
        for order in orders {
            let mut app = chain();
            let said = format!("{what}, {order:?}");
            for k in &order {
                app.edit_at(Scope::Model, edits[*k].clone());
                assert!(app.error.is_none(), "{said}: {:?}", app.error);
                waited += usize::from(app.diagram.problem().is_some());
            }
            assert!(
                app.diagram.problem().is_none(),
                "{said}: {:?}",
                app.diagram.problem()
            );
            assert_eq!(model_of(&app), model_of(&whole), "{said}");
            // The run has them, and each is a step of its own to undo.
            let run = app.session.as_ref().unwrap().model().file.clone();
            assert_eq!(
                run.blocks[0].equations,
                whole.session.as_ref().unwrap().model().file.blocks[0].equations
            );
            for _ in &order {
                app.undo_step(true);
            }
            assert_eq!(model_of(&app), first, "{said}, undone");
            assert!(app.diagram.problem().is_none());
        }
        assert!(waited > 0, "{what}: nothing had to wait");
    }
}

#[test]
fn unfinished_edits_are_never_lost() {
    // ADR 0125: equations applied while other edits wait, values set on
    // the run, Save, undo and going back to the running version.
    let mut app = chain();
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(1.0)).unwrap().unwrap();
    app.edit_at(Scope::Model, Edit::Disconnect { to: "c.w".into() });
    assert!(app.diagram.problem().is_some());
    // Typed equations, with a mistake: both are kept.
    app.editor = editor("b", "input u [m]\nparam g = 2\ny = g*u + [m]");
    app.apply_equations();
    assert!(app.editor.as_ref().unwrap().error.is_some());
    let has = |app: &SimApp, wire: bool, line: &str| {
        let (f, _) = simsandbox_file::ModelFile::from_json(&app.saved_text().unwrap()).unwrap();
        assert_eq!(f.connections.iter().any(|c| c.to == "c.w"), wire);
        assert!(
            f.blocks[1].equations.iter().any(|l| l == line),
            "{:?}",
            f.blocks[1].equations
        );
    };
    has(&app, false, "y = g*u + [m]");
    // A value set on the run is the document's too; the run went on.
    let set = |app: &mut SimApp, key: &str, v: f64| {
        let m = app.session.as_ref().unwrap().model();
        let r = m.params.iter().find(|r| r.key == key).unwrap().clone();
        app.apply_changes(vec![(r, v)]);
        app.session.as_ref().unwrap().sync();
    };
    set(&mut app, "a.k", 0.5);
    let value = |app: &SimApp| app.diagram.document().unwrap().file.blocks[0].params["k"].number();
    assert_eq!(value(&app), Some(0.5));
    assert!(app.session.as_ref().unwrap().status().time > 0.9);
    // And one typed on the canvas goes to the run.
    app.edit_at(
        Scope::Model,
        Edit::SetParam {
            block: "a".into(),
            param: "k".into(),
            value: 0.25,
        },
    );
    app.session.as_ref().unwrap().sync();
    let m = app.session.as_ref().unwrap().model();
    assert_eq!(
        m.params.iter().find(|r| r.key == "a.k").unwrap().value,
        0.25
    );
    drop(m);
    // Saved as it is, and nothing is unsaved then.
    let dir = std::env::temp_dir().join(format!("simsandbox-waits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(app.has_unsaved());
    app.save_to(&dir.join("chain.ssbx.json"));
    assert!(app.error.is_none(), "{:?}", app.error);
    let saved = std::fs::read_to_string(dir.join("chain.ssbx.json")).unwrap();
    assert!(
        saved.contains("y = g*u + [m]") && !saved.contains("c.w"),
        "{saved}"
    );
    assert!(!app.has_unsaved());
    std::fs::remove_dir_all(&dir).unwrap();
    // Back to the running version, which goes on; Undo brings them back.
    app.through_diagram(|d, _, current| {
        d.back_to_run(current).unwrap();
        Vec::new()
    });
    assert!(app.diagram.problem().is_none());
    has(&app, true, "y = g*u [m]");
    app.undo_step(true);
    has(&app, false, "y = g*u + [m]");
    app.undo_step(true);
    app.undo_step(true);
    has(&app, true, "y = g*u [m]");
    assert!(app.diagram.problem().is_none());
    assert!(
        app.session.as_ref().unwrap().status().time > 0.9,
        "the run went on"
    );
}

#[test]
fn equations_left_by_picking_another_block_are_kept() {
    let mut app = chain();
    app.select("a");
    let type_in = "param k [1/s] = 1\nstate p [m] = 1\ndp/dt = -k*p [m/s]";
    let lines = app.entry_of("a").unwrap().equations;
    app.editor = Some(Editor::new("a", &lines));
    app.editor.as_mut().unwrap().text = type_in.into();
    assert!(app.has_unsaved());
    app.select("b");
    painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(app.editor.is_none(), "taken");
    assert_eq!(app.entry_of("a").unwrap().equations.join("\n"), type_in);
    // The sheet shows them, and says that the run does not have them.
    app.select("a");
    let shown = painted(&mut app, |app, ui| app.definitions_tab(ui));
    assert!(
        shown.contains("dp/dt") && shown.contains("the run uses the version before"),
        "{shown}"
    );
}

#[test]
fn start_from_here_restarts_at_the_current_state() {
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("grazing"))
        .unwrap();
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    live.call(|s, _| s.run_until(3.0)).unwrap().unwrap();
    let notes = live.call(|s, _| s.start_from_now()).unwrap().unwrap();
    assert!(notes.len() == 3, "{notes:?}");
    let m = live.model();
    assert!(m.file.blocks.iter().all(|b| b.start.is_some()));
    assert_eq!(live.status().time, 0.0);
}

#[test]
fn models_are_made_opened_and_edited_from_the_canvas() {
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
    app.open_text(e.name, e.text);
    // Make a model of both blocks: the file now defines and uses it.
    canvas_edits(
        &mut app,
        vec![Edit::GroupModel {
            blocks: vec!["car".into(), "cruise".into()],
        }],
    );
    assert!(app.error.is_none(), "{:?}", app.error);
    let m = app.session.as_ref().unwrap().model();
    assert!(m.file.models.contains_key("model1"));
    assert!(m.params.iter().any(|r| r.key == "group1/cruise.kp"));
    // Inside it (used once: no question), an edit changes the model.
    app.diagram.inside = vec!["group1".into()];
    let live = app.session.as_ref().unwrap();
    let text = app.saved_text().unwrap();
    let current = move || Ok(text.clone());
    let rename = Edit::Rename {
        from: "car".into(),
        to: "body".into(),
    };
    let outcomes = app
        .diagram
        .begin_edit(vec![rename], &app.registry, &current);
    app.diagram_outcomes(&live.model(), outcomes);
    assert!(app.error.is_none(), "{:?}", app.error);
    let m = app.session.as_ref().unwrap().model();
    assert!(m.params.iter().any(|r| r.key == "group1/body.m"));
    // And its equations are edited in Definitions (ADR 0118).
    app.show_definition("group1/body");
    let text = app.entry_of("group1/body").unwrap().equations.join("\n");
    let text = text.replace("(F - c*v)/m", "(F - drag2*c*v)/m");
    app.editor = editor("group1/body", &text);
    app.apply_equations();
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.editor.is_none(), "applied");
    let m = app.session.as_ref().unwrap().model();
    assert!(m.params.iter().any(|r| r.key == "group1/body.drag2"));
}

#[test]
fn conversions_change_their_units_from_the_panel() {
    let mut app = SimApp::new(None, None, None);
    let k = EXAMPLES
        .iter()
        .position(|e| e.name.starts_with("Units"))
        .unwrap();
    app.open_example(k);
    assert!(app.error.is_none(), "{:?}", app.error);
    let unit = |app: &SimApp, port: &str| {
        let m = app.session.as_ref().unwrap().model();
        m.file
            .blocks
            .iter()
            .find(|b| b.name == "b_cm")
            .unwrap()
            .settings[port]
            .clone()
    };
    let set = |app: &mut SimApp, text: &str| {
        let e = Edit::SetSetting {
            block: "b_cm".into(),
            key: "to".into(),
            text: text.into(),
        };
        app.edit_at(Scope::Model, e);
    };
    set(&mut app, "mm");
    assert!(app.error.is_none(), "{:?}", app.error);
    assert_eq!(unit(&app, "to"), "mm");
    // A different kind of quantity does not load: the edit waits as a
    // draft, and the running model stays.
    set(&mut app, "kg");
    let problem = app.diagram.problem().unwrap();
    assert!(problem.contains("measure different things"), "{problem}");
    assert_eq!(unit(&app, "to"), "mm");
}

#[test]
fn a_file_reader_added_on_the_canvas_reads_from_the_models_folder() {
    let dir = std::env::temp_dir().join(format!("simsandbox-app-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("push.csv"), "t,F [N]\n0,1\n1,3\n").unwrap();
    let model = dir.join("m.ssbx.json");
    std::fs::write(
        &model,
        r#"{"format": 1, "blocks": [{"name": "one", "type": "eq.equations",
                "equations": ["y = 1"]}]}"#,
    )
    .unwrap();
    let mut app = SimApp::new(None, None, None);
    app.open_path(&model.to_string_lossy());
    assert!(app.error.is_none(), "{:?}", app.error);
    // Added without a file it waits as a draft; naming one loads it.
    app.edit_at(
        Scope::Model,
        Edit::Add {
            type_name: simsandbox_eq::file_input::FILE.into(),
            at: [0.0, 0.0],
        },
    );
    let problem = app.diagram.problem().unwrap();
    assert!(problem.contains("settings.file"), "{problem}");
    let name = app.diagram.document().unwrap().file.blocks[1].name.clone();
    app.edit_at(
        Scope::Model,
        Edit::SetSetting {
            block: name.clone(),
            key: "file".into(),
            text: "push.csv".into(),
        },
    );
    assert!(
        app.diagram.problem().is_none(),
        "{:?}",
        app.diagram.problem()
    );
    let live = app.session.as_ref().unwrap();
    let key = format!("{name}.F");
    let f = live
        .call(move |s, _| {
            s.set_view_reads(vec![key.clone()]);
            s.restart().unwrap();
            s.run_until(1.0).unwrap();
            s.flush(true);
            let h = s.signals();
            h.values(h.resolve(&key).unwrap())
        })
        .unwrap();
    assert_eq!((f.first(), f.last()), (Some(&1.0), Some(&3.0)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_model_using_model_files_opens_and_runs() {
    let dir = std::env::temp_dir().join(format!("simsandbox-app-uses-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write =
        |name: &str, v: serde_json::Value| std::fs::write(dir.join(name), v.to_string()).unwrap();
    write(
        "count.ssbx.json",
        serde_json::json!({"format": 1, "run": {"dt": 0.1},
        "blocks": [{"name": "count", "type": "eq.equations", "method": {"name": "euler"},
                    "equations": ["state x", "dx/dt = 1"], "params": {"x0": 0}}],
        "outputs": [{"name": "x", "from": "count.x"}]}),
    );
    write(
        "hold.ssbx.json",
        serde_json::json!({"format": 1, "run": {"dt": 0.3},
        "blocks": [{"name": "u", "type": "input.value"},
                   {"name": "sum", "type": "eq.equations", "method": {"name": "euler"},
                    "equations": ["input u", "state z", "dz/dt = u"], "params": {"z0": 0}}],
        "connections": [{"from": "u.y", "to": "sum.u"}]}),
    );
    let model = dir.join("both.ssbx.json");
    write(
        "both.ssbx.json",
        serde_json::json!({"format": 1,
        "blocks": [{"name": "fast", "file": "count.ssbx.json"}, {"name": "slow", "file": "hold.ssbx.json"}],
        "connections": [{"from": "probe:p.fast/x", "to": "slow/u"}],
        "controls": {"probes": [{"name": "p", "record": ["fast/x"]}]}}),
    );
    let mut app = SimApp::new(None, None, None);
    app.open_path(&model.to_string_lossy());
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    let (t, u) = live
        .call(|s, _| {
            s.set_view_reads(vec!["slow/u.y".into(), "fast/x".into()]);
            s.restart().unwrap();
            s.run_until(0.6).unwrap();
            s.flush(true);
            let h = s.signals();
            // A declared output is recorded under its name.
            let x = h.values(h.resolve("fast/x").unwrap());
            assert!((x.last().unwrap() - 0.6).abs() < 1e-9, "{x:?}");
            (s.time(), h.values(h.resolve("slow/u.y").unwrap()))
        })
        .unwrap();
    assert!((t - 0.6).abs() < 1e-9, "{t}");
    // slow read fast's count at its own instants: 0 at the start,
    // about 0.3 from 0.3 s.
    assert_eq!(u[0], 0.0);
    assert!((u.last().unwrap() - 0.6).abs() < 1e-9, "{u:?}");
    // Opening a use reads its file, from the folder of the file using it.
    let (top, _) =
        simsandbox_file::ModelFile::from_json(&std::fs::read_to_string(&model).unwrap()).unwrap();
    let inside = crate::diagram::used_file(&top, Some(&dir), &["slow".into()]).unwrap();
    assert_eq!(inside.blocks[1].name, "sum");
    assert!(crate::diagram::used_file(&top, Some(&dir), &["nowhere".into()]).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_used_model_is_edited_from_the_model_using_it() {
    use simsandbox_session::edit_use::How;
    let dir = std::env::temp_dir().join(format!("simsandbox-app-edit-use-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write =
        |name: &str, v: serde_json::Value| std::fs::write(dir.join(name), v.to_string()).unwrap();
    write(
        "hold.ssbx.json",
        serde_json::json!({"format": 1, "run": {"dt": 0.1},
        "blocks": [{"name": "sum", "type": "eq.equations", "method": {"name": "euler"},
                    "equations": ["state z", "dz/dt = 1"], "params": {"z0": 0}}]}),
    );
    let model = dir.join("top.ssbx.json");
    write(
        "top.ssbx.json",
        serde_json::json!({"format": 1, "blocks": [{"name": "slow", "file": "hold.ssbx.json"}]}),
    );
    let hold = std::fs::read_to_string(dir.join("hold.ssbx.json")).unwrap();
    let start = |app: &SimApp| {
        app.session
            .as_ref()
            .unwrap()
            .call(|s, _| {
                s.set_view_reads(vec!["slow/sum.z".into()]);
                s.restart().unwrap();
                s.run_until(0.2).unwrap();
                s.flush(true);
                let h = s.signals();
                h.values(h.resolve("slow/sum.z").unwrap())[0]
            })
            .unwrap()
    };
    let z0 = |v: f64| {
        vec![simsandbox_session::diagram::Edit::SetParam {
            block: "sum".into(),
            param: "z0".into(),
            value: v,
        }]
    };
    let answer = |app: &mut SimApp, how: Option<How>, edits| {
        let live = app.session.as_ref().unwrap();
        let m = live.model();
        let text = app.saved_text().unwrap();
        let current = move || Ok(text.clone());
        let outcomes = match how {
            Some(how) => app.diagram.answer(edits, how, &app.registry, &current),
            None => {
                let t = app.diagram.choices[&app.diagram.inside].clone();
                app.diagram
                    .edit_inside(None, &t, edits, &app.registry, &current)
            }
        };
        app.diagram_outcomes(&m, outcomes);
        assert!(app.error.is_none(), "{:?}", app.error);
    };
    for how in [
        How::NewCopy(dir.join("hold-2.ssbx.json")),
        How::Original,
        How::LocalCopy,
    ] {
        let mut app = SimApp::new(None, None, None);
        app.open_path(&model.to_string_lossy());
        assert_eq!(start(&app), 0.0);
        app.diagram.inside = vec!["slow".into()];
        answer(&mut app, Some(how.clone()), z0(5.0));
        assert_eq!(start(&app), 5.0, "{how:?}");
        // The next edit goes to the same place without asking.
        answer(&mut app, None, z0(6.0));
        assert_eq!(start(&app), 6.0, "{how:?}");
        let saved = app.saved_text().unwrap();
        match &how {
            How::NewCopy(_) => assert!(saved.contains("hold-2.ssbx.json"), "{saved}"),
            How::Original => assert!(saved.contains("\"hold.ssbx.json\"")),
            How::LocalCopy => {
                assert!(saved.contains("\"model\"") && !saved.contains("hold.ssbx.json"))
            }
        }
        assert_eq!(app.diagram.edited.is_empty(), how == How::LocalCopy);
        assert!(app.has_unsaved());
        // Undo takes the edits back, used files included.
        canvas_step(&mut app, true);
        canvas_step(&mut app, true);
        assert_eq!(start(&app), 0.0, "{how:?} undone");
        assert!(app.diagram.edited.is_empty());
        canvas_step(&mut app, false);
        assert_eq!(start(&app), 5.0, "{how:?} redone");
        // Nothing on disk changes until saved; then every file is.
        assert_eq!(
            std::fs::read_to_string(dir.join("hold.ssbx.json")).unwrap(),
            hold
        );
        app.save_to(&model);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(app.diagram.edited.is_empty() && !app.has_unsaved());
        let reopened = {
            let mut again = SimApp::new(None, None, None);
            again.open_path(&model.to_string_lossy());
            start(&again)
        };
        assert_eq!(reopened, 5.0, "{how:?} reopened");
        // Undone after saving, the model is as it was before, and the
        // used file on disk has yet to follow (ADR 0125).
        canvas_step(&mut app, true);
        assert_eq!(start(&app), 0.0, "{how:?} undone after saving");
        assert!(app.has_unsaved(), "{how:?}");
        // Back to the start for the next answer.
        write("hold.ssbx.json", serde_json::from_str(&hold).unwrap());
        write(
            "top.ssbx.json",
            serde_json::json!({"format": 1, "blocks": [{"name": "slow", "file": "hold.ssbx.json"}]}),
        );
        let _ = std::fs::remove_file(dir.join("hold-2.ssbx.json"));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_model_defined_in_the_file_is_edited_for_every_use_or_one() {
    use simsandbox_session::edit_use::How;
    let counter = serde_json::json!({"blocks": [{"name": "c", "type": "eq.equations",
        "method": {"name": "euler"}, "equations": ["state x", "dx/dt = 1"], "params": {"x0": 0}}]});
    let text = serde_json::json!({"format": 1, "run": {"dt": 0.1}, "models": {"count": counter},
        "blocks": [{"name": "a", "model": "count"}, {"name": "b", "model": "count"}]})
    .to_string();
    let starts = |app: &SimApp| {
        app.session
            .as_ref()
            .unwrap()
            .call(|s, _| {
                s.set_view_reads(vec!["a/c.x".into(), "b/c.x".into()]);
                s.restart().unwrap();
                s.run_until(0.1).unwrap();
                s.flush(true);
                let h = s.signals();
                let first = |n: &str| h.values(h.resolve(n).unwrap())[0];
                (first("a/c.x"), first("b/c.x"))
            })
            .unwrap()
    };
    let x0 = |v: f64| {
        vec![simsandbox_session::diagram::Edit::SetParam {
            block: "c".into(),
            param: "x0".into(),
            value: v,
        }]
    };
    let edit = |app: &mut SimApp, how: Option<How>, edits| {
        let live = app.session.as_ref().unwrap();
        let m = live.model();
        let text = app.saved_text().unwrap();
        let current = move || Ok(text.clone());
        let outcomes = match how {
            Some(how) => app.diagram.answer(edits, how, &app.registry, &current),
            None => app.diagram.begin_edit(edits, &app.registry, &current),
        };
        app.diagram_outcomes(&m, outcomes);
        assert!(app.error.is_none(), "{:?}", app.error);
    };
    // Used twice: the question is asked; the definition changes both.
    let mut app = SimApp::new(None, None, None);
    app.open_text("defs", &text);
    assert_eq!(starts(&app), (0.0, 0.0));
    app.diagram.inside = vec!["a".into()];
    edit(&mut app, None, x0(2.0));
    assert!(app.diagram.asking.is_some(), "asked");
    assert_eq!(starts(&app), (0.0, 0.0));
    app.diagram.asking = None;
    edit(&mut app, Some(How::Original), x0(2.0));
    assert_eq!(starts(&app), (2.0, 2.0));
    assert!(app.diagram.edited.is_empty());
    // A local copy for one use: a new definition, the other unchanged.
    let mut app = SimApp::new(None, None, None);
    app.open_text("defs", &text);
    app.diagram.inside = vec!["b".into()];
    edit(&mut app, Some(How::LocalCopy), x0(3.0));
    assert_eq!(starts(&app), (0.0, 3.0));
    let saved = app.saved_text().unwrap();
    assert!(
        saved.contains("\"model\": \"b\"") && saved.contains("\"count\""),
        "{saved}"
    );
    // That copy is used once: the next edit goes to it without asking.
    app.diagram.choices.clear();
    edit(&mut app, None, x0(4.0));
    assert!(app.diagram.asking.is_none());
    assert_eq!(starts(&app), (0.0, 4.0));
}

#[test]
fn a_used_model_moves_into_the_file_and_back_out() {
    let dir = std::env::temp_dir().join(format!("simsandbox-app-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("count.ssbx.json"),
        serde_json::json!({"format": 1, "run": {"dt": 0.1}, "blocks": [{"name": "c",
            "type": "eq.equations", "method": {"name": "euler"}, "equations": ["state x", "dx/dt = 1"],
            "params": {"x0": 2}}]})
        .to_string(),
    )
    .unwrap();
    let model = dir.join("top.ssbx.json");
    std::fs::write(
        &model,
        serde_json::json!({"format": 1, "blocks": [{"name": "a", "file": "count.ssbx.json"}]})
            .to_string(),
    )
    .unwrap();
    let mut app = SimApp::new(None, None, None);
    app.open_path(&model.to_string_lossy());
    let mv = |app: &mut SimApp, to: Option<std::path::PathBuf>| {
        let live = app.session.as_ref().unwrap();
        let m = live.model();
        let text = app.saved_text().unwrap();
        let current = move || Ok(text.clone());
        let outcomes = app.diagram.move_use("a", to, &app.registry, &current);
        app.diagram_outcomes(&m, outcomes);
        assert!(app.error.is_none(), "{:?}", app.error);
    };
    let x0 = |app: &SimApp| {
        app.session
            .as_ref()
            .unwrap()
            .call(|s, _| {
                s.set_view_reads(vec!["a/c.x".into()]);
                s.restart().unwrap();
                s.run_until(0.1).unwrap();
                s.flush(true);
                let h = s.signals();
                h.values(h.resolve("a/c.x").unwrap())[0]
            })
            .unwrap()
    };
    mv(&mut app, None);
    let saved = app.saved_text().unwrap();
    assert!(
        saved.contains("\"model\": \"count\"") && saved.contains("\"models\""),
        "{saved}"
    );
    assert_eq!(x0(&app), 2.0);
    mv(&mut app, Some(dir.join("count-2.ssbx.json")));
    assert!(app.saved_text().unwrap().contains("count-2.ssbx.json"));
    assert!(app
        .diagram
        .edited
        .contains_key(&dir.join("count-2.ssbx.json")));
    assert_eq!(x0(&app), 2.0);
    // Undo brings the definition back and forgets the new file.
    canvas_step(&mut app, true);
    assert!(app.diagram.edited.is_empty());
    assert!(app.saved_text().unwrap().contains("\"model\": \"count\""));
    canvas_step(&mut app, false);
    app.save_to(&model);
    assert!(dir.join("count-2.ssbx.json").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn edits_inside_an_expanded_use_change_the_model_it_uses() {
    use simsandbox_session::diagram::{Diagram, Edit};
    use simsandbox_session::edit_use::How;
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    // Expanded, and saved so.
    let m = app.session.as_ref().unwrap().model();
    app.diagram.expanded = vec!["car1".into()];
    app.diagram_outcomes(&m, vec![Outcome::Expanded(vec!["car1".into()])]);
    let saved = app.saved_text().unwrap();
    assert!(saved.contains("\"expand\": [\n      \"car1\""), "{saved}");
    let draw = |app: &mut SimApp| {
        let m = app.session.as_ref().unwrap().model();
        let mut d = Diagram::new(&m.file, &app.registry);
        d.expand(&m.file, &app.registry, &app.diagram.expanded.clone());
        app.diagram.set_drawn(d.clone());
        d
    };
    let d = draw(&mut app);
    // A value set on the car inside the outline: the follower is used
    // three times, so the question is asked for car1.
    canvas_edits(
        &mut app,
        vec![Edit::SetParam {
            block: "car1/car".into(),
            param: "c".into(),
            value: 80.0,
        }],
    );
    let asked = app.diagram.asking.as_ref().expect("asked");
    assert_eq!(asked.path, ["car1"]);
    // Answered: every use changes.
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    let text = app.saved_text().unwrap();
    let current = move || Ok(text.clone());
    app.diagram.asking = None;
    app.diagram.inside = vec!["car1".into()];
    let edit = Edit::SetParam {
        block: "car".into(),
        param: "c".into(),
        value: 80.0,
    };
    let outcomes = app
        .diagram
        .answer(vec![edit], How::Original, &app.registry, &current);
    app.diagram.inside.clear();
    app.diagram_outcomes(&m, outcomes);
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.sync();
    let m = live.model();
    assert!(m
        .params
        .iter()
        .filter(|r| r.key.ends_with("/car.c"))
        .all(|r| r.value == 80.0));
    // A node pushed aside keeps its own place when moved.
    let _ = draw(&mut app);
    let car2 = d.nodes[d.node("car2").unwrap()].clone();
    let pushed = d.shifted["car2"];
    canvas_edits(
        &mut app,
        vec![Edit::Move {
            block: "car2".into(),
            at: [car2.at[0] + 10.0, car2.at[1]],
        }],
    );
    let saved = app.saved_text().unwrap();
    let (f, _) = simsandbox_file::ModelFile::from_json(&saved).unwrap();
    let at = f
        .blocks
        .iter()
        .find(|b| b.name == "car2")
        .unwrap()
        .canvas
        .unwrap();
    assert_eq!(at[0], car2.at[0] + 10.0 - pushed[0]);
    // Reopened, it opens expanded.
    let mut again = SimApp::new(None, None, None);
    again.open_text("again", &saved);
    assert_eq!(again.diagram.expanded, ["car1"]);
}

#[test]
fn model_parameters_set_every_block_using_them() {
    let mut app = SimApp::new(None, None, None);
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.contains("Platoon"))
        .unwrap();
    app.open_text(e.name, e.text);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.set_param_key("kp", 800.0))
        .unwrap()
        .unwrap();
    let m = live.model();
    for car in ["car1", "car2", "car3"] {
        let row = m
            .params
            .iter()
            .find(|r| r.key == format!("{car}/control.kp"))
            .unwrap();
        assert_eq!((row.value, row.formula.as_deref()), (800.0, Some("kp")));
    }
}

#[test]
fn ctrl_z_undoes_from_any_pane() {
    // ADR 0118: undo is the app's, not the diagram tab's, so it works
    // while Definitions is in front.
    use simsandbox_session::diagram::Edit;
    let mut app = SimApp::new(None, None, None);
    let k = EXAMPLES
        .iter()
        .position(|e| e.name.contains("Cruise"))
        .unwrap();
    app.open_example(k);
    canvas_edits(
        &mut app,
        vec![Edit::Move {
            block: "car".into(),
            at: [520.0, 310.0],
        }],
    );
    let at = |app: &SimApp| {
        let live = app.session.as_ref().unwrap();
        live.sync();
        let m = live.model();
        m.file
            .blocks
            .iter()
            .find(|b| b.name == "car")
            .unwrap()
            .canvas
    };
    assert_eq!(at(&app), Some([520.0, 310.0]));
    let key = |shift: bool| egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            command: true,
            ctrl: true,
            shift,
            ..Default::default()
        },
    };
    let ctx = egui::Context::default();
    let press = |app: &mut SimApp, shift: bool| {
        let input = egui::RawInput {
            events: vec![key(shift)],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.shortcuts(ui));
        out.textures_delta.clear();
    };
    press(&mut app, false);
    assert_ne!(at(&app), Some([520.0, 310.0]));
    press(&mut app, true);
    assert_eq!(at(&app), Some([520.0, 310.0]));
}

#[test]
fn the_dock_fitting_itself_to_the_window_is_not_an_edit() {
    let mut app = SimApp::new(None, None, None);
    let k = EXAMPLES
        .iter()
        .position(|e| e.name.contains("Cruise"))
        .unwrap();
    app.open_example(k);
    let frame = |app: &mut SimApp, ctx: &egui::Context, width: f32, height: f32| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.docked(ui));
        out.textures_delta.clear();
    };
    // A small window: the splits are fitted to the panes' contents.
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&mut app, &ctx, 300.0, 260.0);
    }
    assert!(app.dock_settled.is_some(), "the dock did not fit itself");
    assert!(!app.has_unsaved(), "fitting the dock is not an edit");
    // A real change still counts: a view in a tab of its own.
    let t = app.tile_ids()[0];
    app.dock.own_tab(t);
    assert!(app.has_unsaved());
}

#[test]
fn without_a_file_the_app_opens_on_its_landing_page() {
    let mut app = SimApp::new(None, None, None);
    assert!(app.session.is_none());
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1000.0, 700.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.docked(ui));
    out.textures_delta.clear();
    assert!(!example_description(0).is_empty());
    assert!(!app.has_unsaved());
}

#[test]
fn an_example_that_reads_files_opens_and_saves_with_them() {
    // ADR 0069 step 3: the bridge reads its nodes and wires from CSV
    // files built into the app with it.
    let mut app = SimApp::new(None, None, None);
    let k = EXAMPLES.iter().position(|e| !e.files.is_empty()).unwrap();
    app.open_example(k);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.path.is_none(), "an example has no path until saved");
    // The window's own builds (the diagram's nodes, Definitions) read
    // the files too.
    let m = app.session.as_ref().unwrap().model();
    let d = simsandbox_session::diagram::Diagram::new(&m.file, &app.registry);
    let n = &d.nodes[d.node("bridge").unwrap()];
    assert!(n.error.is_none(), "{:?}", n.error);
    assert!(
        n.values.iter().any(|v| v.name == "supply"),
        "its parameters"
    );
    for p in ["bridge.supply", "bridge.C"] {
        assert!(
            m.params.iter().any(|r| r.key.ends_with(p)),
            "{p} in Definitions"
        );
    }
    let live = app.session.as_ref().unwrap();
    assert!(live
        .call(|s, _| s.run_until(1.0).map_err(|e| e.to_string()))
        .unwrap()
        .is_ok());
    // Save as puts its files beside it, and it opens from there.
    let dir = std::env::temp_dir().join(format!("simsandbox-app-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bridge.ssbx.json");
    app.save_to(&path);
    assert!(app.error.is_none(), "{:?}", app.error);
    for (name, text) in EXAMPLES[k].files {
        assert_eq!(&std::fs::read_to_string(dir.join(name)).unwrap(), text);
    }
    assert!(app.example_folder.is_none());
    let mut again = SimApp::new(None, None, None);
    again.open_path(&path.to_string_lossy());
    assert!(again.error.is_none(), "{:?}", again.error);
    // Another example after it reads no folder of the first's.
    app.open_example(0);
    assert!(app.error.is_none() && app.example_folder.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn replacing_a_changed_model_asks_first() {
    let mut app = SimApp::new(None, None, None);
    assert!(!app.has_unsaved(), "a model just opened");
    // Opening something else needs no question yet.
    app.open_example(1);
    assert_eq!(app.modal, None);
    let live = app.session.as_ref().unwrap();
    let id = live.call(|s, _| s.ids["a"]).unwrap();
    live.call(move |s, _| s.set_param(id, "kappa", 0.7))
        .unwrap()
        .unwrap();
    assert!(app.has_unsaved());
    // Now it asks, and nothing is replaced until answered.
    let title = app.session.as_ref().unwrap().model().title.clone();
    app.open_example(0);
    assert_eq!(app.modal, Some(Modal::Unsaved(Discard::Example(0))));
    assert_eq!(app.session.as_ref().unwrap().model().title, title);
    // "Don't save": it goes ahead.
    app.modal = None;
    app.proceed(&egui::Context::default(), Discard::Example(0));
    assert_ne!(app.session.as_ref().unwrap().model().title, title);
    assert!(!app.has_unsaved());
    assert_ne!(app.modal, Some(Modal::Discarding));

    // Saving clears the question; canvas edits make changes too.
    let dir = std::env::temp_dir().join(format!("simsandbox-unsaved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cruise.ssbx.json");
    let k = EXAMPLES
        .iter()
        .position(|e| e.name.contains("Cruise"))
        .unwrap();
    app.open_example(k);
    canvas_edits(
        &mut app,
        vec![
            simsandbox_session::diagram::Edit::Disconnect { to: "car.F".into() },
            simsandbox_session::diagram::Edit::Connect {
                from: "cruise.F".into(),
                to: "car.F".into(),
            },
        ],
    );
    assert!(app.has_unsaved(), "rewired");
    app.save_to(&path);
    assert!(!app.has_unsaved());
    // The speed is saved with the model, so changing it counts.
    app.speed = 2.0;
    assert!(app.has_unsaved());
    // A new model asks too, and keeps the open one until answered.
    app.new_model();
    assert_eq!(app.modal, Some(Modal::Unsaved(Discard::NewModel)));
    assert!(!app.session.as_ref().unwrap().model().file.blocks.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One frame of `f` with `input`, as the window gives it.
fn frame(input: egui::RawInput, mut f: impl FnMut(&egui::Context)) {
    let ctx = egui::Context::default();
    ctx.run_ui(input, |ui| f(&ui.ctx().clone()))
        .textures_delta
        .clear();
}

/// A file dropped on the window, as the integration hands it over.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// While a question or form covers the window, a dropped file and the
/// file shortcuts do nothing; without one they act.
#[test]
fn a_modal_holds_dropped_files_and_shortcuts() {
    let dir = std::env::temp_dir().join(format!("simsandbox-modal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lorenz.ssbx.json");
    std::fs::write(&file, include_str!("../../../../examples/lorenz.ssbx.json")).unwrap();
    let drop = || egui::RawInput {
        dropped_files: vec![std::sync::Arc::new(Dropped(file.clone()))],
        ..Default::default()
    };
    let mut app = SimApp::new(None, None, None);
    app.modal = Some(Modal::SaveRun {
        name: "push".into(),
        note: String::new(),
    });
    frame(drop(), |ctx| app.handle_dropped_files(ctx));
    assert_eq!(app.path, None);
    assert!(matches!(app.modal, Some(Modal::SaveRun { .. })));
    // Ctrl+S taken, nothing saved: the form stays.
    let ctrl_s = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
        ..Default::default()
    };
    let ctx = egui::Context::default();
    ctx.run_ui(ctrl_s, |ui| {
        app.shortcuts(ui);
        assert!(!ui.input(|i| i.events.iter().any(|e| matches!(
            e,
            egui::Event::Key {
                key: egui::Key::S,
                ..
            }
        ))));
    })
    .textures_delta
    .clear();
    assert!(matches!(app.modal, Some(Modal::SaveRun { .. })));
    // Without the form, the dropped file opens.
    app.modal = None;
    frame(drop(), |ctx| app.handle_dropped_files(ctx));
    assert_eq!(app.path.as_deref(), Some(file.as_path()));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A close agreed to with unsaved changes is let through for a few
/// frames; a window still open after them asks again.
#[test]
fn a_close_that_never_comes_asks_again() {
    let mut app = SimApp::new(None, None, None);
    app.open_example(0);
    app.speed = 2.0;
    assert!(app.has_unsaved());
    let ctx = egui::Context::default();
    app.proceed(&ctx, Discard::Close);
    assert!(matches!(app.modal, Some(Modal::Closing(_))));
    // While the close is awaited, replacing the model does not ask.
    assert!(!app.ask_first(Discard::NewModel));
    for _ in 0..=CLOSING_FRAMES {
        frame(egui::RawInput::default(), |ctx| app.guard_close(ctx));
    }
    assert_eq!(app.modal, None);
    assert!(app.ask_first(Discard::NewModel));
    assert_eq!(app.modal, Some(Modal::Unsaved(Discard::NewModel)));
}

fn example_path(name: &str) -> String {
    format!("{}/../../examples/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn a_view_chosen_on_the_command_line_is_not_an_unsaved_change() {
    for view in ["time", "phase", "3d", "diagram"] {
        let mut app = SimApp::new(
            Some(example_path("predator-prey.ssbx.json")),
            Some(view),
            None,
        );
        assert!(app.error.is_none(), "{view}: {:?}", app.error);
        assert!(!app.has_unsaved(), "{view}");
        // Nor once the first frame has docked the views' tabs.
        let tiles = app.tile_ids();
        app.dock.sync(&tiles);
        assert!(!app.has_unsaved(), "{view}, docked");
    }
}

#[test]
fn a_screenshot_exits_even_with_unsaved_changes() {
    let path = std::env::temp_dir().join(format!("ssbx-shot-{}.ppm", std::process::id()));
    let request = ScreenshotRequest {
        path: path.clone(),
        after: 0.0,
    };
    let mut app = SimApp::new(Some(example_path("lorenz.ssbx.json")), None, Some(request));
    app.speed = 2.0;
    assert!(app.has_unsaved());
    let mut shot = egui::RawInput::default();
    shot.events.push(egui::Event::Screenshot {
        viewport_id: egui::ViewportId::ROOT,
        user_data: Default::default(),
        image: std::sync::Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::BLACK)),
    });
    frame(shot, |ctx| app.handle_screenshot(ctx));
    assert!(path.exists());
    let _ = std::fs::remove_file(&path);
    // The close it asked for comes; it is not held back by a question.
    let mut close = egui::RawInput::default();
    close
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    frame(close, |ctx| app.guard_close(ctx));
    assert!(
        matches!(app.modal, Some(Modal::Closing(_))),
        "{:?}",
        app.modal
    );
}

#[test]
fn arranging_by_role_is_one_edit_undone_at_once() {
    // The Structure lens (ADR 0108 point 3): "Arrange" moves every node in
    // one edit; Undo puts them all back. Cruise control, as written,
    // saves no places (the cart-pole is arranged already).
    let mut app = SimApp::new(None, None, None);
    let k = simsandbox_session::examples::EXAMPLES
        .iter()
        .position(|e| e.name.starts_with("Cruise control"))
        .unwrap();
    app.open_example(k);
    let live = app.session.as_ref().unwrap();
    let m = live.model();
    let before: Vec<Option<[f64; 2]>> = m.file.blocks.iter().map(|b| b.canvas).collect();
    let d = simsandbox_session::diagram::Diagram::new(&m.file, &app.registry);
    let roles = simsandbox_session::diagram::roles(&m.file, &app.registry);
    let moves = simsandbox_session::diagram::arrange(&d, &roles);
    app.diagram.set_drawn(d);
    let text = app.saved_text().unwrap();
    let current = move || Ok(text.clone());
    let outcomes = app.diagram.handle(moves, &app.registry, &current);
    app.diagram_outcomes(&m, outcomes);
    assert!(app.error.is_none(), "{:?}", app.error);
    let placed = |app: &SimApp| -> Vec<Option<[f64; 2]>> {
        // Positions reach the worker as messages.
        app.session.as_ref().unwrap().sync();
        simsandbox_file::ModelFile::from_json(&app.saved_text().unwrap())
            .unwrap()
            .0
            .blocks
            .iter()
            .map(|b| b.canvas)
            .collect()
    };
    assert_ne!(placed(&app), before);
    let text = app.saved_text().unwrap();
    let current = move || Ok(text.clone());
    let outcomes = app.diagram.step(true, &app.registry, &current);
    app.diagram_outcomes(&m, outcomes);
    assert_eq!(placed(&app), before, "one Undo puts every node back");
}

#[test]
fn choosing_what_a_node_shows_saves_it_without_a_restart() {
    // ADR 0115 point 5: "On the node…" is a layout edit.
    let mut app = SimApp::new(None, None, None);
    let k = simsandbox_session::examples::EXAMPLES
        .iter()
        .position(|e| e.name.starts_with("Cart-pole"))
        .unwrap();
    app.open_example(k);
    let live = app.session.as_ref().unwrap();
    live.send(None, |s, _| {
        s.run_until(0.5).unwrap();
    });
    live.sync();
    let before = live.status().time;
    app.edit_at(
        simsandbox_session::diagram::Scope::Model,
        simsandbox_session::diagram::Edit::ShowPorts {
            block: "cartpole".into(),
            ports: vec!["energy".into()],
        },
    );
    let live = app.session.as_ref().unwrap();
    live.sync();
    assert!(live.status().time >= before, "the run went on");
    let file = simsandbox_file::ModelFile::from_json(&app.saved_text().unwrap())
        .unwrap()
        .0;
    let cartpole = file.blocks.iter().find(|b| b.name == "cartpole").unwrap();
    assert_eq!(cartpole.show, ["energy"]);
    // The menus draw, as Definitions draws them.
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.interface_menus(ui, "cartpole")
    });
    out.textures_delta.clear();
}

/// A model naming a file outside its project folder asks before it opens
/// (ADR 0092): allowed, it opens, and the folder is kept in the app.
#[test]
fn a_model_reading_outside_its_folder_asks_first() {
    let root = std::env::temp_dir().join(format!("simsandbox-ask-read-{}", std::process::id()));
    std::fs::create_dir_all(root.join("models")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("data/wind.csv"), "t,v\n0,1\n1,3\n").unwrap();
    let path = root.join("models/m.ssbx.json");
    let text = r#"{"format": 1, "run": {"dt": 0.5, "t_end": 1}, "blocks": [
        {"name": "w", "type": "input.file", "settings": {"file": "../data/wind.csv"}}]}"#;
    std::fs::write(&path, text).unwrap();
    let path = path.to_str().unwrap();
    let data = simsandbox_core::reading::resolve(&root.join("data"));
    let ctx = egui::Context::default();

    let mut app = SimApp::new(None, None, None);
    app.open_example(1);
    let title = app.session.as_ref().unwrap().model().title.clone();
    app.open_path(path);
    let asked = Some(Modal::AllowReading {
        files: vec![data.join("wind.csv")],
        open: Some(path.into()),
    });
    assert_eq!(app.modal, asked);
    // The model open before stays until answered, and after a no.
    app.answer_reading(&ctx, false);
    assert_eq!(app.modal, None);
    assert_eq!(app.session.as_ref().unwrap().model().title, title);
    assert!(app.allowed_read().is_empty());
    // Opened again, it asks again; a yes opens it.
    app.open_path(path);
    assert_eq!(app.modal, asked);
    app.answer_reading(&ctx, true);
    assert_eq!((app.modal.clone(), app.error.clone()), (None, None));
    assert_eq!(app.path.as_deref(), Some(Path::new(path)));
    assert_eq!(app.allowed_read(), std::slice::from_ref(&data));
    // The worker reads by the same rule: a study run there reads the file.
    let live = app.session.as_ref().unwrap();
    let granted = live
        .call(|_, _| simsandbox_core::reading::current().granted().to_vec())
        .unwrap();
    assert_eq!(granted, vec![data.clone()]);

    // Named on the command line, the model waits for the settings.
    let mut app = SimApp::new(Some(path.into()), None, None);
    assert_eq!(app.modal, asked);
    app.set_allowed_read(&ctx, vec![data.clone()]);
    assert_eq!(app.modal, None);
    assert!(app.session.is_some());

    // An edit that names a file elsewhere waits as a draft and asks.
    std::fs::create_dir_all(root.join("other")).unwrap();
    std::fs::copy(root.join("data/wind.csv"), root.join("other/wind.csv")).unwrap();
    app.edit_at(
        Scope::Model,
        Edit::SetSetting {
            block: "w".into(),
            key: "file".into(),
            text: "../other/wind.csv".into(),
        },
    );
    assert!(app.diagram.problem().is_some());
    app.ask_after_edits();
    assert!(matches!(
        app.modal,
        Some(Modal::AllowReading { open: None, .. })
    ));
    app.answer_reading(&ctx, true);
    assert_eq!(app.diagram.problem(), None);
    assert!(app.saved_text().unwrap().contains("../other/wind.csv"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn labels_show_where_results_are_read_and_held_wires_on_the_diagram() {
    // ADR 0121: on every view and in the toolbar, with what sets them.
    let mut app = SimApp::new(None, None, None);
    let rough = r#"{"format": 1, "blocks": [
        {"name": "rough", "type": "eq.equations", "method": {"name": "euler"},
         "equations": ["dx/dt = -x", "state x = 1"]}],
        "controls": {"views": [{"type": "plot.xy", "y": ["rough.x"]}]}}"#;
    app.open_text("rough", rough);
    assert!(app.error.is_none(), "{:?}", app.error);
    let ids: Vec<u64> = app.views.tiles.iter().map(|t| t.id).collect();
    let stage = painted(&mut app, |app, ui| {
        app.view_tiles(ui, &ids, false, &mut Vec::new())
    });
    assert!(stage.contains("RealTime · Qualitative: rough"), "{stage}");
    // Agents and an ODE exchange values once a step: marked and said.
    let k = EXAMPLES.iter().position(|e| e.name.starts_with("Sheep"));
    app.open_example(k.unwrap());
    let said = painted(&mut app, |app, ui| app.overview_tab(ui));
    assert!(said.contains("2 held wires"), "{said}");
    painted(&mut app, |app, ui| app.diagram_tab(ui));
    let held = &app.diagram.shown().unwrap().held;
    assert!(held.iter().eq(["grass.grazing", "sheep.grass"]), "{held:?}");
}

#[test]
fn a_file_that_does_not_run_opens_with_its_problems_and_runs_once_they_are_solved() {
    // ADR 0125 step 2: saved unfinished, opened again, put right.
    let dir = std::env::temp_dir().join(format!("simsandbox-unfinished-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chain.ssbx.json");
    let mut app = chain();
    let text = app.saved_text().unwrap();
    let good: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut bad = good.clone();
    // An output renamed, a mistake, and settings that make no sense.
    bad["blocks"][0]["equations"] = serde_json::json!([
        "param k [1/s] = 1",
        "state pos [m] = 1",
        "dpos/dt = -k*pos [m/s]"
    ]);
    bad["blocks"][0]["params"] = serde_json::json!({"k": 1.0});
    bad["blocks"][1]["equations"][2] = "y = g*u + [m]".into();
    bad["outputs"] = serde_json::json!([{"name": "o", "from": "gone.x"}]);
    std::fs::write(&path, bad.to_string()).unwrap();
    app.open_path(&path.to_string_lossy());
    assert!(app.error.is_none(), "{:?}", app.error);
    let d = app.diagram.document().unwrap();
    assert!(d.opened);
    let paths: Vec<&str> = d.problems.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(
        paths,
        ["outputs[0].from", "blocks[1].equations", "connections[0]"]
    );
    assert!(!app.has_unsaved());
    // Nothing runs; saving writes what was opened.
    let status = app.session.as_ref().unwrap().status();
    assert!(!status.running && status.time == 0.0);
    app.save_to(&path);
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(now["blocks"], bad["blocks"]);
    assert_eq!(now["outputs"], bad["outputs"]);
    // One after another.
    app.edit_at(Scope::Model, Edit::RemoveOutput { name: "o".into() });
    let lines = good["blocks"][1]["equations"].as_array().unwrap();
    app.edit_at(
        Scope::Model,
        Edit::SetEquations {
            block: "b".into(),
            equations: lines.iter().map(|l| l.as_str().unwrap().into()).collect(),
        },
    );
    let d = app.diagram.document().unwrap();
    assert_eq!(d.problems.len(), 1, "{:?}", d.problems);
    assert_eq!(d.problems[0].place(), "a.x -> b.u");
    // A click on it selects the wire.
    let p = d.problems[0].clone();
    app.go_to_problem(&p);
    assert_eq!(
        app.diagram.canvas.selected,
        Some(crate::canvas::Selection::Wire("b.u".into()))
    );
    app.edit_at(
        Scope::Model,
        Edit::Connect {
            from: "a.pos".into(),
            to: "b.u".into(),
        },
    );
    assert!(app.diagram.problem().is_none() && app.error.is_none());
    let live = app.session.as_ref().unwrap();
    assert!(live.status().running, "it starts, as when opened working");
    assert_eq!(live.model().file.blocks.len(), 3);
    // Undone, it is again what was opened, and the run stays.
    app.undo_step(true);
    assert!(app.diagram.problem().is_some());
    // What is not a model at all is refused, and the model open stays.
    let other = dir.join("other.ssbx.json");
    std::fs::write(&other, r#"{"format": 1, "blox": []}"#).unwrap();
    app.saved_text().unwrap();
    app.mark_saved();
    app.open_path(&other.to_string_lossy());
    assert!(app.error.as_ref().unwrap().contains("blox"));
    assert!(app.diagram.problem().is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_wire_to_a_missing_port_stays_and_a_broken_block_keeps_its_ports() {
    let mut app = chain();
    let show = |app: &mut SimApp| {
        painted(app, |app, ui| app.diagram_tab(ui));
        app.diagram.shown().unwrap().clone()
    };
    show(&mut app);
    let set = |app: &mut SimApp, block: &str, lines: &[&str]| {
        app.edit_at(
            Scope::Model,
            Edit::SetEquations {
                block: block.into(),
                equations: lines.iter().map(|l| l.to_string()).collect(),
            },
        );
    };
    set(
        &mut app,
        "a",
        &[
            "param k [1/s] = 1",
            "state pos [m] = 1",
            "dpos/dt = -k*pos [m/s]",
        ],
    );
    let d = show(&mut app);
    assert_eq!(d.wires.len(), 2);
    assert!(d.broken.contains_key("b.u"), "{:?}", d.broken);
    let a = &d.nodes[d.node("a").unwrap()];
    assert!(a.outputs.iter().any(|p| p.name == "x") && a.missing.len() == 1);
    // A mistake in b: it cannot be built, its ports and wires are there.
    set(&mut app, "b", &["input u [m]", "y = u + [m]"]);
    let d = show(&mut app);
    let b = &d.nodes[d.node("b").unwrap()];
    assert!(b.error.is_some());
    let names = |p: &[simsandbox_session::diagram::Port]| -> Vec<String> {
        p.iter().map(|p| p.name.clone()).collect()
    };
    assert!(
        names(&b.inputs).contains(&"u".to_string()),
        "{:?}",
        b.inputs
    );
    assert_eq!(names(&b.outputs), ["y"]);
    assert_eq!(d.wires.len(), 2);
    // Dropped on the port there is now, and the mistake undone: it runs.
    app.undo_step(true);
    app.edit_at(
        Scope::Model,
        Edit::Connect {
            from: "a.pos".into(),
            to: "b.u".into(),
        },
    );
    assert!(app.diagram.problem().is_none());
    let d = show(&mut app);
    assert!(d.broken.is_empty() && d.nodes.iter().all(|n| n.wrong().is_none()));
}

/// Two decays in a row, run to t = 1.
fn two_decays() -> SimApp {
    let text = serde_json::json!({"format": 1, "run": {"dt": 0.01}, "blocks": [
        {"name": "a", "type": "eq.equations",
         "equations": ["param k [1/s] = 1", "state x = 2", "dx/dt = -k*x"]},
        {"name": "b", "type": "eq.equations",
         "equations": ["input u", "param r [1/s] = 1", "state y", "dy/dt = r*(u - y)"]}],
        "connections": [{"from": "a.x", "to": "b.u"}],
        "controls": {"params": {"a.k": {"slider": true}, "b.r": {"slider": true}}}});
    let mut app = SimApp::new(None, None, None);
    app.open_text("two", &text.to_string());
    assert!(app.error.is_none(), "{:?}", app.error);
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    live.call(|s, _| s.run_until(1.0)).unwrap().unwrap();
    app
}

/// The outputs `names` now.
fn states(app: &SimApp, names: &[&str]) -> Vec<f64> {
    let live = app.session.as_ref().unwrap();
    let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    let value = |s: &Session, name: &String| {
        let (block, port) = name.split_once('.').unwrap();
        let outputs = s.outputs_of(block);
        outputs
            .iter()
            .find(|o| o.0 == port)
            .map_or(f64::NAN, |o| o.1)
    };
    live.call(move |s, _| names.iter().map(|n| value(s, n)).collect())
        .unwrap()
}

fn time(app: &SimApp) -> f64 {
    let live = app.session.as_ref().unwrap();
    live.sync();
    live.status().time
}

fn slide(app: &mut SimApp, key: &str, v: f64) {
    let m = app.shown_model().unwrap();
    let r = m.params.iter().find(|r| r.key == key).unwrap().clone();
    app.apply_changes(vec![(r, v)]);
    app.session.as_ref().unwrap().sync();
}

fn param(app: &SimApp, key: &str) -> f64 {
    let live = app.session.as_ref().unwrap();
    live.sync();
    let m = live.model();
    m.params.iter().find(|r| r.key == key).unwrap().value
}

fn equations_of(block: &str, lines: &[&str]) -> Edit {
    Edit::SetEquations {
        block: block.into(),
        equations: lines.iter().map(|l| l.to_string()).collect(),
    }
}

fn edited_a() -> Edit {
    let lines = [
        "param k [1/s] = 1",
        "state x = 2",
        "state w = 5",
        "dx/dt = -k*x",
        "dw/dt = -k*w",
    ];
    equations_of("a", &lines)
}

#[test]
fn an_edit_of_a_running_model_goes_on_from_where_it_is() {
    let mut app = two_decays();
    let (t, was) = (time(&app), states(&app, &["a.x", "b.y"]));
    app.edit_at(Scope::Model, edited_a());
    assert!(app.error.is_none() && app.diagram.document().is_none());
    assert_eq!(time(&app), t);
    assert_eq!(states(&app, &["a.x", "b.y", "a.w"]), [was[0], was[1], 5.0]);
    app.poll(&egui::Context::default());
    let said: Vec<String> = app.log.entries().iter().map(|e| e.text.clone()).collect();
    assert!(
        said.iter()
            .any(|l| l.ends_with("goes on from t = 1; new: a.w")),
        "{said:?}"
    );
    // Its past is on the plots, with a mark; renamed, it goes on too.
    let marks = |app: &SimApp| app.session.as_ref().unwrap().history().marks().to_vec();
    assert_eq!(marks(&app), [t]);
    app.edit_at(
        Scope::Model,
        Edit::Rename {
            from: "a".into(),
            to: "source".into(),
        },
    );
    assert_eq!(
        states(&app, &["source.x", "b.y", "source.w"]),
        [was[0], was[1], 5.0]
    );
    assert!(app.session.as_ref().unwrap().history().len() > 100);
    // Undone, what comes back starts and the rest goes on.
    app.undo_step(true);
    app.undo_step(true);
    assert_eq!(states(&app, &["a.x", "b.y"]), was);
    assert_eq!(time(&app), t);
}

#[test]
fn held_changes_go_into_the_run_together() {
    let mut app = two_decays();
    let was = states(&app, &["a.x", "b.y"]);
    app.diagram.hold = true;
    slide(&mut app, "a.k", 3.0);
    slide(&mut app, "a.k", 4.0);
    assert_eq!((app.diagram.held_changes(), param(&app, "a.k")), (1, 1.0));
    let shown = app.shown_model().unwrap();
    assert_eq!(
        shown.params.iter().find(|r| r.key == "a.k").unwrap().value,
        4.0
    );
    app.edit_at(Scope::Model, edited_a());
    app.edit_at(
        Scope::Model,
        Edit::SetParam {
            block: "b".into(),
            param: "r".into(),
            value: 0.5,
        },
    );
    assert!(app.diagram.waits() && app.diagram.problem().is_none());
    assert_eq!((app.diagram.held_changes(), param(&app, "b.r")), (3, 1.0));
    // One that does not work is held too, and undone.
    app.edit_at(Scope::Model, equations_of("b", &["input u", "y = u +"]));
    assert!(app.diagram.problem().is_some());
    assert_eq!(app.diagram.held_changes(), 4);
    app.undo_step(true);
    assert_eq!(
        (app.diagram.held_changes(), app.diagram.problem()),
        (3, None)
    );
    // They are saved, not run.
    assert!(app.saved_text().unwrap().contains("dw/dt"));
    assert!(app
        .session
        .as_ref()
        .unwrap()
        .history()
        .resolve("a.w")
        .is_none());
    app.through_diagram(|d, registry, current| d.apply_held(registry, current));
    assert!(app.diagram.document().is_none() && app.diagram.hold);
    assert_eq!((param(&app, "a.k"), param(&app, "b.r")), (4.0, 0.5));
    assert_eq!(states(&app, &["a.x", "b.y"]), was);
    assert!((time(&app) - 1.0).abs() < 1e-9);
    // An edit after that is one change more, whichever way.
    app.undo_step(true);
    assert_eq!(app.diagram.held_changes(), 1);
}

#[test]
fn the_run_goes_on_and_is_changed_while_an_edit_is_checked() {
    let mut app = two_decays();
    app.diagram.impatient = true;
    app.edit_at(Scope::Model, edited_a());
    assert!(
        app.diagram.checking(),
        "{:?} {:?}",
        app.error,
        app.diagram.problem()
    );
    // A newer edit takes its place, and a slider and the run do not wait.
    app.edit_at(
        Scope::Model,
        Edit::Rename {
            from: "b".into(),
            to: "c".into(),
        },
    );
    slide(&mut app, "a.k", 2.5);
    slide(&mut app, "b.r", 0.25);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.run_until(1.5)).unwrap().unwrap();
    let was = states(&app, &["a.x", "b.y"]);
    let started = Instant::now();
    while app.diagram.checking() {
        app.poll(&egui::Context::default());
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        app.error.is_none() && app.diagram.document().is_none(),
        "{:?}",
        app.error
    );
    assert_eq!(states(&app, &["a.x", "c.y", "a.w"]), [was[0], was[1], 5.0]);
    assert_eq!((param(&app, "a.k"), param(&app, "c.r")), (2.5, 0.25));
    assert!((time(&app) - 1.5).abs() < 1e-9);
}

/// The offer of the document's problems with this label, and the uses
/// leading to the model it is for.
fn offer(app: &SimApp, label: &str) -> (Vec<String>, simsandbox_session::offers::Offer) {
    let d = app.diagram.document().unwrap();
    let mut all = d.problems.iter().zip(&d.offers);
    let found = all.find_map(|(p, offers)| {
        let o = offers.iter().find(|o| o.label == label)?;
        Some((p.inside.clone(), o.clone()))
    });
    found.unwrap_or_else(|| panic!("no '{label}' in {:?}", d.offers))
}

#[test]
fn an_offer_puts_a_problem_right_as_one_edit_and_the_run_goes_on() {
    // ADR 0125 point 7.
    let mut app = chain();
    app.session
        .as_ref()
        .unwrap()
        .call(|s, _| s.run_until(1.0))
        .unwrap()
        .unwrap();
    let (t, x) = (time(&app), states(&app, &["a.x"]));
    let before = model_of(&app);
    let lines = [
        "param k [1/s] = 1",
        "state pos [m] = 1",
        "dpos/dt = -k*pos [m/s]",
    ];
    app.edit_at(Scope::Model, equations("a", &lines));
    let broken = model_of(&app);
    // A button beside the problem, on the diagram and in Definitions.
    for draw in [SimApp::diagram_tab, SimApp::definitions_tab] {
        let said = painted(&mut app, draw);
        assert!(said.contains("Use a.pos for a.x"), "{said}");
    }
    let (inside, o) = offer(&app, "Use a.pos for a.x");
    app.take_offer(&inside, o.clone());
    assert!(app.error.is_none() && app.diagram.document().is_none());
    assert_eq!((time(&app), states(&app, &["a.pos"])), (t, x));
    // Gone meanwhile, it does nothing.
    let now = model_of(&app);
    app.take_offer(&inside, o);
    assert_eq!(model_of(&app), now);
    // One undo step, then the edit's own.
    app.undo_step(true);
    // (Values stay as set.)
    assert_eq!(model_of(&app).1, broken.1);
    assert!(app.diagram.problem().is_some());
    app.undo_step(true);
    assert!(app.diagram.document().is_none());
    assert_eq!(model_of(&app).1, before.1);

    // A value given to an input is selected, to be set.
    let lines = [
        "input u [m]",
        "input push [m]",
        "param g = 2",
        "y = g*u + push [m]",
    ];
    app.edit_at(Scope::Model, equations("b", &lines));
    let (inside, o) = offer(&app, "Give b.push a value");
    app.take_offer(&inside, o);
    assert!(app.diagram.document().is_none());
    assert_eq!(
        app.diagram.canvas.selected,
        Some(crate::canvas::Selection::Block("push".into()))
    );
    slide(&mut app, "push.y", 3.0);
    assert_eq!(param(&app, "push.y"), 3.0);
}

#[test]
fn an_offer_inside_a_used_model_changes_that_model() {
    let mut app = SimApp::new(None, None, None);
    let chain: serde_json::Value = serde_json::from_str(CHAIN).unwrap();
    let twice = serde_json::json!({"format": 1, "models": {"chain": {
            "blocks": chain["blocks"], "connections": chain["connections"]}},
        "blocks": [{"name": "m", "model": "chain"}, {"name": "n", "model": "chain"}]});
    app.open_text("twice", &twice.to_string());
    assert!(app.error.is_none(), "{:?}", app.error);
    app.session.as_ref().unwrap().set_running(false);
    let lines = [
        "param k [1/s] = 1",
        "state pos [m] = 1",
        "dpos/dt = -k*pos [m/s]",
    ];
    app.diagram.enter(vec!["m".into()]);
    app.through_diagram(|d, r, current| d.begin_edit(vec![equations("a", &lines)], r, current));
    // Used twice, it asks where the edit goes: into the original.
    app.through_diagram(|d, r, current| {
        d.answer_asked(simsandbox_session::edit_use::How::Original, r, current)
    });
    app.diagram.enter(Vec::new());
    let (inside, o) = offer(&app, "Use a.pos for a.x");
    assert_eq!(inside, ["m"]);
    app.take_offer(&inside, o);
    assert!(app.diagram.asking.is_none(), "answered already");
    assert!(
        app.diagram.document().is_none(),
        "{:?}",
        app.diagram.problem()
    );
    assert!(app.diagram.inside.is_empty(), "the level shown stays");
    let v: serde_json::Value = serde_json::from_str(&app.saved_text().unwrap()).unwrap();
    assert_eq!(v["models"]["chain"]["connections"][0]["from"], "a.pos");
}
